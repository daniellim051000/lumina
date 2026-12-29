use crate::{
    access::{Actor, ApiError, ApiResult, NOT_FOUND, invalid},
    pool,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use loco_rs::{
    app::AppContext,
    storage::{Storage, stream::BytesStream},
};
use lumina_contracts::JournalAsset;
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

mod export;
mod normalize;
pub(crate) use export::account_assets;

const UPLOAD_LIMIT: usize = 10 * 1024 * 1024;

pub(crate) fn routes() -> Router<AppContext> {
    Router::new()
        // Loco and the API router install outer DefaultBodyLimit layers.
        // This inner override runs last, only for this bytes extractor.
        .route(
            "/journal/assets",
            post(upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route("/journal/assets/{id}", get(image))
        .route("/journal/pages/{id}/export", get(export::page))
        .route_layer(axum::middleware::map_response(redact_rejection))
}

async fn redact_rejection(response: Response) -> Response {
    // Extractor errors can include arbitrary path/query input.
    if response.status().is_client_error()
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"text/plain"))
    {
        ApiError(response.status(), "invalid", "Check the path and query.").into_response()
    } else {
        response
    }
}

fn unavailable() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "unavailable",
        "Could not complete the request.",
    )
}

async fn upload(
    actor: Actor,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<Json<JournalAsset>> {
    // Bound buffered bodies and normalized PNGs waiting on slow storage,
    // in addition to the smaller limit on active image decoders.
    static UPLOADS: Semaphore = Semaphore::const_new(8);
    let _slot = UPLOADS.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "Try uploading again shortly.",
        )
    })?;
    let data = tokio::time::timeout(Duration::from_secs(120), Bytes::from_request(request, &ctx))
        .await
        .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "timeout", "Upload timed out."))?
        .map_err(|err| ApiError(err.status(), "invalid", "Choose an image up to 10 MiB."))?;
    let (width, height, png) = normalize::png(&headers, data).await?;
    let id = Uuid::now_v7();
    let name = uuid::Builder::from_random_bytes(rand::random()).into_uuid();
    let key = format!("journal/{name}.png");
    let cleanup = Uuid::now_v7();
    let db = pool(&ctx);

    // Commit a recovery record before writing any bytes. Lock it through
    // upload and retire it atomically with publication of the asset. Even a
    // cancelled request or a crash leaves either a pointer or a cleanup job.
    sqlx::query(
        "INSERT INTO outbox(id,recipient,template,payload,next_attempt_at)
         VALUES ($1,'','delete_journal_asset',$2,now()+interval '15 minutes')",
    )
    .bind(cleanup)
    .bind(json!({"key":key}))
    .execute(db)
    .await?;
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM outbox WHERE id=$1 AND sent_at IS NULL RETURNING id")
        .bind(cleanup)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO journal_assets(id,user_id,object_key,width,height) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(&key)
    .bind(width)
    .bind(height)
    .execute(&mut *tx)
    .await?;
    tokio::time::timeout(
        Duration::from_secs(60),
        ctx.storage.upload(key.as_ref(), &png),
    )
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?;
    tx.commit().await?;
    Ok(Json(JournalAsset {
        id: id.to_string(),
        width,
        height,
    }))
}

// Never pass through a path supplied by a client or an unexpected value
// from storage metadata, even if it has the SQL-enforced journal/ prefix.
fn valid_key(key: &str) -> bool {
    key.strip_prefix("journal/")
        .and_then(|s| s.strip_suffix(".png"))
        .is_some_and(|s| s.len() == 36 && Uuid::parse_str(s).is_ok())
}

async fn open(storage: &Storage, key: &str) -> ApiResult<BytesStream> {
    if !valid_key(key) {
        return Err(NOT_FOUND);
    }
    storage
        .download_stream(key.as_ref())
        .await
        .map_err(|_| unavailable())
}

async fn image(
    actor: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let key: String =
        sqlx::query_scalar("SELECT object_key FROM journal_assets WHERE user_id=$1 AND id=$2")
            .bind(actor.user_id)
            .bind(id)
            .fetch_one(pool(&ctx))
            .await?;
    let body = open(&ctx.storage, &key).await?.into_body();
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CONTENT_DISPOSITION, "inline"),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "same-origin",
            ),
        ],
        body,
    )
        .into_response())
}

pub(crate) fn workers(db: PgPool) {
    tokio::spawn(async move {
        while !db.is_closed() {
            if sweep(&db).await.is_err() {
                tracing::error!("Journal asset cleanup failed. Will retry.");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

pub async fn sweep(db: &PgPool) -> ApiResult<()> {
    let mut tx = db.begin().await?;
    // Writers touch the asset row before adding references. Skip in-flight
    // writes, then check again with a fresh snapshot under the row lock.
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM journal_assets a WHERE orphaned_at <= now()-interval '24 hours'
         AND NOT EXISTS (SELECT FROM journal_asset_refs r WHERE r.user_id=a.user_id AND r.asset_id=a.id)
         ORDER BY orphaned_at,id LIMIT 256 FOR UPDATE SKIP LOCKED"
    ).fetch_all(&mut *tx).await?;
    if !ids.is_empty() {
        sqlx::query(
            "DELETE FROM journal_assets a WHERE id=ANY($1) AND orphaned_at <= now()-interval '24 hours'
             AND NOT EXISTS (SELECT FROM journal_asset_refs r WHERE r.user_id=a.user_id AND r.asset_id=a.id)"
        ).bind(ids).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
