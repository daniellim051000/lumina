use crate::{
    access::{Actor, ApiError, ApiResult, CONFLICT, NOT_FOUND, UNAUTHENTICATED, digest, invalid},
    pool,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::app::AppContext;
use lumina_contracts::*;
use rand::{RngCore, rngs::OsRng};
use serde_json::{Value, json};
use sqlx::{PgConnection, types::Json as DbJson};
use uuid::Uuid;
mod account;
mod auth;
mod fixtures;
mod mail;
mod projects;
pub use fixtures::seed;
pub use mail::{admit, workers};
pub fn routes() -> Router<AppContext> {
    Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/verify", post(auth::verify))
        .route("/auth/forgot", post(auth::forgot))
        .route("/auth/reset", post(auth::reset))
        .route("/auth/login", post(auth::browser))
        .route("/auth/device", post(auth::native))
        .route("/auth/logout", post(auth::logout))
        .route("/me", get(account::me).put(account::preferences))
        .route("/me/email", post(auth::email_change))
        .route("/me/password", post(auth::password_change))
        .route("/me/devices", get(account::devices))
        .route("/me/devices/{id}", delete(account::revoke))
        .route("/me/avatar", put(account::upload))
        .route("/avatars/{id}", get(account::avatar))
        .route("/me/export", get(account::export))
        .route("/me/delete", post(account::remove))
        .route("/feedback", post(account::feedback))
        .route("/projects", get(projects::list).post(projects::create))
        .route(
            "/projects/{id}",
            put(projects::update).delete(projects::remove),
        )
        .route("/projects/{id}/members/{member}", delete(projects::kick))
        .route("/projects/{id}/transfer", post(projects::transfer))
        .route("/projects/{id}/invitations", post(projects::invite))
        .route("/invitations", get(projects::invitations))
        .route("/invitations/accept", post(projects::accept))
        .route("/invitations/{id}", delete(projects::revoke))
        .route("/webhooks/resend", post(mail::webhook))
}

type Answer<T> = ApiResult<Json<T>>;
fn ok() -> Json<OkResult> {
    Json(OkResult { ok: true })
}

fn internal() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "unavailable",
        "Could not complete the request.",
    )
}

fn new_id() -> Uuid {
    Uuid::now_v7()
}

fn secret() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn email(raw: &str) -> ApiResult<String> {
    let s = raw.trim().to_lowercase();
    if s.len() > 254
        || !email_address::EmailAddress::is_valid(&s)
        || s.contains(['\r', '\n', '<', '>'])
    {
        return Err(invalid("Enter a valid email address."));
    }
    Ok(s)
}

fn timezone(s: &str) -> ApiResult<()> {
    s.parse::<chrono_tz::Tz>()
        .map(|_| ())
        .map_err(|_| invalid("Choose a valid timezone."))
}

async fn audit(
    db: &mut PgConnection,
    actor: Option<Uuid>,
    action: &str,
    subject: Uuid,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO audit_log(id,actor_id,action,subject_id) VALUES ($1,$2,$3,$4)")
        .bind(new_id())
        .bind(actor)
        .bind(action)
        .bind(subject)
        .execute(db)
        .await?;
    Ok(())
}

async fn queue(
    db: &mut PgConnection,
    email: &str,
    template: &str,
    payload: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO outbox(id,recipient,template,payload) VALUES ($1,$2,$3,$4)")
        .bind(new_id())
        .bind(email)
        .bind(template)
        .bind(payload)
        .execute(db)
        .await?;
    Ok(())
}

async fn profile(db: &mut PgConnection, id: Uuid) -> ApiResult<Profile> {
    let user = sqlx::query_scalar::<_, DbJson<Profile>>(
        "SELECT to_jsonb(p) FROM (
            SELECT id,email,name,timezone,theme,week_start,notifications,onboarded,version,
                   CASE WHEN avatar_key IS NOT NULL THEN '/api/v1/avatars/'||id END avatar_url
            FROM users WHERE id=$1
         ) p",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(user.0)
}
