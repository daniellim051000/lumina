use axum::{
    Json,
    extract::{FromRequestParts, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use loco_rs::app::AppContext;
use lumina_contracts::Problem;
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub &'static str, pub &'static str);
pub type ApiResult<T> = Result<T, ApiError>;
pub const UNAUTHENTICATED: ApiError = ApiError(
    StatusCode::UNAUTHORIZED,
    "unauthenticated",
    "Sign in to continue.",
);
pub const NOT_FOUND: ApiError = ApiError(StatusCode::NOT_FOUND, "not_found", "Item unavailable.");
pub const CONFLICT: ApiError = ApiError(
    StatusCode::CONFLICT,
    "conflict",
    "This has changed. Refresh before saving.",
);
pub fn invalid(message: &'static str) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, "invalid", message)
}
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => NOT_FOUND,
            sqlx::Error::Database(ref e) if e.is_unique_violation() => CONFLICT,
            sqlx::Error::Database(ref e)
                if e.is_check_violation() || e.is_foreign_key_violation() =>
            {
                invalid("Invalid or unavailable value.")
            }
            _ => {
                // Don't include the SQL error detail: Postgres sometimes embeds the offending row.
                tracing::error!(db_code=?error.as_database_error().and_then(|e|e.code()),"database operation failed");
                Self(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "database_error",
                    "Could not complete the request.",
                )
            }
        }
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(Problem {
                code: self.1.into(),
                message: self.2.into(),
            }),
        )
            .into_response()
    }
}
pub fn origin() -> String {
    std::env::var("APP_ORIGIN").unwrap_or_else(|_| "http://localhost:5318".into())
}
pub fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub user_id: Uuid,
    pub device_id: Uuid,
}

fn token(headers: &HeaderMap) -> Option<(&str, bool)> {
    if let Some(auth) = headers.get(header::AUTHORIZATION) {
        return Some((auth.to_str().ok()?.strip_prefix("Bearer ")?, true));
    }
    let cookie = headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|v| v.trim().strip_prefix("lumina_session="))?;
    Some((cookie, false))
}
impl FromRequestParts<AppContext> for Actor {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, ctx: &AppContext) -> ApiResult<Self> {
        let (raw, native) = token(&parts.headers).ok_or(UNAUTHENTICATED)?;
        let pool = crate::pool(ctx);
        let (user_id, device_id) = sqlx::query_as::<_, (Uuid, Uuid)>(
            "SELECT user_id, id FROM devices WHERE digest=$1 AND native=$2 AND expires_at>now()",
        )
        .bind(digest(raw))
        .bind(native)
        .fetch_optional(pool)
        .await?
        .ok_or(UNAUTHENTICATED)?;
        sqlx::query("UPDATE devices SET last_seen_at=now() WHERE id=$1 AND last_seen_at<now()-interval '5 minutes'")
            .bind(device_id).execute(pool).await?;
        Ok(Self { user_id, device_id })
    }
}

fn mutation_allowed(headers: &HeaderMap, allowed: &str) -> bool {
    // A browser must preflight this header. Explicitly reject foreign origins, even on same-site subdomains.
    let origin = headers.get(header::ORIGIN);
    headers.get("x-lumina").is_some_and(|v| v == "1") && origin.is_none_or(|v| v == allowed)
}

pub async fn browser_guard(req: Request, next: Next) -> Response {
    if !req.method().is_safe()
        && req.uri().path() != "/webhooks/resend"
        && !mutation_allowed(req.headers(), &origin())
    {
        return ApiError(StatusCode::FORBIDDEN, "origin", "Invalid request origin.")
            .into_response();
    }
    let start = std::time::Instant::now();
    let route = req
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_default();
    let method = req.method().clone();
    let finish = crate::telemetry::request(method.as_str(), &route);
    let mut response = next.run(req).await;
    finish(response.status().as_u16(), start.elapsed());
    tracing::info!(route,%method,elapsed_ms=start.elapsed().as_millis(),status=response.status().as_u16(),"request");
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsafe_requests_require_preflight_and_matching_origin() {
        let mut h = HeaderMap::new();
        let url = "https://app.example.test";
        assert!(!mutation_allowed(&h, url));
        h.insert("x-lumina", HeaderValue::from_static("1"));
        assert!(mutation_allowed(&h, url));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://other.example.test"),
        );
        assert!(!mutation_allowed(&h, url));
        h.insert(header::ORIGIN, HeaderValue::from_static(url));
        assert!(mutation_allowed(&h, url));
    }
    #[test]
    fn never_fall_back_to_cookie_on_invalid_bearer() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; lumina_session=abc; x=2"),
        );
        assert_eq!(token(&h), Some(("abc", false)));
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic x"));
        assert_eq!(token(&h), None);
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer def"),
        );
        assert_eq!(token(&h), Some(("def", true)));
    }
}
