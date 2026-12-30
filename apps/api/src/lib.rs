use async_trait::async_trait;
use axum::{
    Router,
    extract::{DefaultBodyLimit, State},
    routing::get,
};
use loco_rs::{
    Result,
    app::{AppContext, Hooks},
    bgworker::Queue,
    boot::{BootResult, StartMode, create_app},
    config::Config,
    controller::AppRoutes,
    environment::Environment,
    task::Tasks,
};
use sqlx::PgPool;
use std::path::Path;
use tower_http::cors::CorsLayer;

pub mod access;
pub mod changes;
pub mod identity;
pub mod journal_media;
pub mod planner;
pub mod targets;
pub mod telemetry;

pub fn pool(ctx: &AppContext) -> &PgPool {
    ctx.db.get_postgres_connection_pool()
}

pub struct App;
#[async_trait]
impl Hooks for App {
    fn app_name() -> &'static str {
        "lumina"
    }
    fn app_version() -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
    async fn boot(mode: StartMode, env: &Environment, cfg: Config) -> Result<BootResult> {
        targets::validate(env, &cfg)?;
        create_app::<Self, migration::Migrator>(mode, env, cfg).await
    }
    async fn load_config(env: &Environment) -> Result<Config> {
        let mut cfg = env.load()?;
        targets::validate(env, &cfg)?;
        if !matches!(env, Environment::Development | Environment::Test) {
            for name in [
                "RESEND_API_KEY",
                "RESEND_WEBHOOK_SECRET",
                "MAIL_FROM",
                "APP_ORIGIN",
                "S3_BUCKET",
                "S3_REGION",
            ] {
                if std::env::var(name).unwrap_or_default().trim().is_empty() {
                    return Err(loco_rs::Error::Message(format!("Missing {name}")));
                }
            }
            if !url::Url::parse(&access::origin()).is_ok_and(|u| {
                u.scheme() == "https" && u.origin().ascii_serialization() == access::origin()
            }) || std::env::var("MAIL_MODE").as_deref() != Ok("resend")
                || (env.to_string() == "staging"
                    && std::env::var("STAGING_RECIPIENTS")
                        .unwrap_or_default()
                        .trim()
                        .is_empty())
            {
                return Err(loco_rs::Error::Message(
                    "Hosted deployments require HTTPS, Resend, and a staging recipient allowlist"
                        .into(),
                ));
            }
        } else if std::env::var("MAIL_MODE").is_ok_and(|s| s != "mailpit") {
            return Err(loco_rs::Error::Message(
                "Local environments require Mailpit".into(),
            ));
        }
        if matches!(env, Environment::Development)
            && std::env::var("LUMINA_NATIVE").as_deref() != Ok("1")
            && let Ok(endpoint) = std::env::var("S3_ENDPOINT")
        {
            use loco_rs::config::{AwsStorageConfig, StorageConfig};
            let endpoint_url = url::Url::parse(&endpoint)
                .map_err(|_| loco_rs::Error::Message("Invalid S3_ENDPOINT".into()))?;
            if !matches!(
                endpoint_url.host_str(),
                Some("localhost" | "127.0.0.1" | "storage")
            ) {
                return Err(loco_rs::Error::Message(
                    "Development requires a local object store".into(),
                ));
            }
            cfg.storage = StorageConfig::Aws(AwsStorageConfig {
                bucket: "lumina-local".into(),
                region: "us-east-1".into(),
                endpoint: Some(endpoint),
                access_key_id: std::env::var("S3_ACCESS_KEY").ok(),
                secret_access_key: std::env::var("S3_SECRET_KEY").ok(),
                session_token: None,
            });
        }
        Ok(cfg)
    }
    async fn before_routes(ctx: &AppContext) -> Result<Router<AppContext>> {
        use axum::http::{HeaderValue, Method, header};
        let origin: HeaderValue = access::origin()
            .parse()
            .map_err(|_| loco_rs::Error::Message("Invalid APP_ORIGIN".into()))?;
        let cors = CorsLayer::new()
            .allow_origin(origin)
            .allow_credentials(true)
            .allow_headers([
                header::CONTENT_TYPE,
                header::AUTHORIZATION,
                header::HeaderName::from_static("x-lumina"),
            ])
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ]);
        let v1 = Router::new()
            .merge(identity::routes())
            .merge(planner::routes())
            .merge(journal_media::routes())
            .merge(changes::routes(pool(ctx).clone()))
            .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
            .layer(axum::middleware::from_fn(access::browser_guard))
            .layer(cors);
        Ok(Router::new()
            .route("/health/live", get(|| async { "ok" }))
            .route("/health/ready", get(ready))
            .nest("/api/v1", v1))
    }
    fn routes(_ctx: &AppContext) -> AppRoutes {
        AppRoutes::empty()
    }
    async fn connect_workers(ctx: &AppContext, q: &Queue) -> Result<()> {
        telemetry::observe_queue(pool(ctx).clone());
        identity::workers(ctx, q).await?;
        journal_media::workers(pool(ctx).clone());
        planner::workers(ctx, q).await
    }
    fn register_tasks(_: &mut Tasks) {}
    async fn truncate(_: &AppContext) -> Result<()> {
        Err(loco_rs::Error::Message(
            "Database truncation disabled".to_string(),
        ))
    }
    async fn seed(ctx: &AppContext, _: &Path) -> Result<()> {
        targets::validate(&ctx.environment, &ctx.config)?;
        if !matches!(
            ctx.environment,
            Environment::Development | Environment::Test
        ) {
            return Err(loco_rs::Error::Message(
                "Seeding restricted to local databases".into(),
            ));
        }
        identity::seed(ctx).await
    }
}

async fn ready(State(ctx): State<AppContext>) -> axum::http::StatusCode {
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        sqlx::query("SELECT 1 FROM users LIMIT 0").execute(pool(&ctx)),
    )
    .await;
    if matches!(result, Ok(Ok(_))) {
        axum::http::StatusCode::OK
    } else {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    }
}
