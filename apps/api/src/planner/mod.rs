use crate::{
    access::{Actor, ApiError, ApiResult, CONFLICT, invalid},
    pool,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use chrono::{DateTime, NaiveDate, Utc};
use loco_rs::{app::AppContext, bgworker::Queue};
use lumina_contracts::*;
use serde::Deserialize;
use sqlx::{PgConnection, PgPool, types::Json as DbJson};
use uuid::Uuid;

mod focus;
mod journal;
mod pages;
mod tasks;
mod worker;

pub fn routes() -> Router<AppContext> {
    Router::new()
        .route("/tasks", get(tasks::list).post(tasks::create))
        .route("/tasks/{id}", put(tasks::edit).delete(tasks::delete))
        .route(
            "/tasks/{id}/comments",
            get(tasks::comments).post(tasks::comment),
        )
        .route("/tasks/bulk", post(tasks::bulk))
        .route("/focus", get(focus::current).post(focus::start))
        .route("/focus/settings", put(focus::settings))
        .route("/focus/{id}/action", post(focus::action))
        .route("/focus/history", get(focus::history))
        .route("/journal", get(journal::list).post(journal::create))
        .route("/journal/markdown", post(parse_journal))
        .merge(pages::routes())
        .route("/journal/{id}", put(journal::edit).delete(journal::delete))
        .route("/mood", put(journal::mood))
        .route("/insights", get(journal::insights))
        .route_layer(axum::middleware::map_response(problem_response))
}

async fn parse_journal(
    _: Actor,
    Json(input): Json<MarkdownInput>,
) -> ApiResult<Json<JournalDocument>> {
    if input.markdown.chars().count() > 100_000 || input.markdown.contains('\0') {
        return Err(invalid("Import up to 100000 characters of Markdown."));
    }
    let doc = lumina_domain::journal::from_markdown(&input.markdown);
    lumina_domain::journal::validate(&doc).map_err(invalid)?;
    Ok(Json(doc))
}

// Axum extractor rejections otherwise return plain text and may echo input.
async fn problem_response(response: Response) -> Response {
    if response.status().is_client_error()
        && response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .is_some_and(|value| value.as_bytes().starts_with(b"text/plain"))
    {
        ApiError(
            response.status(),
            "invalid",
            "Check the path, query parameters and JSON body.",
        )
        .into_response()
    } else {
        response
    }
}

pub async fn workers(ctx: &AppContext, _: &Queue) -> loco_rs::Result<()> {
    let journal_db = pool(ctx).clone();
    tokio::spawn(async move {
        while !journal_db.is_closed() {
            if maintain_journal(&journal_db).await.is_err() {
                tracing::error!("journal maintenance failed; will retry");
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
    let db = pool(ctx).clone();
    tokio::spawn(async move {
        while !db.is_closed() {
            if worker::sweep(&db).await.is_err() {
                tracing::error!("planner sweep failed; will retry");
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
    Ok(())
}
pub use worker::{maintain_journal, sweep};

#[derive(Deserialize)]
struct Page {
    cursor: Option<Uuid>,
    q: Option<String>,
}

fn page<T>(mut items: Vec<DbJson<T>>, id: impl Fn(&T) -> &str) -> (Vec<T>, Option<String>) {
    let next = (items.len() > 50).then(|| id(&items[49]).to_owned());
    items.truncate(50);
    (items.into_iter().map(|r| r.0).collect(), next)
}

fn uuid(s: &str) -> ApiResult<Uuid> {
    s.parse().map_err(|_| invalid("Expected a UUID."))
}
fn date(s: &str) -> ApiResult<NaiveDate> {
    s.parse().map_err(|_| invalid("Expected a calendar date."))
}
fn stamp(s: &str) -> ApiResult<DateTime<Utc>> {
    s.parse()
        .map_err(|_| invalid("Expected an RFC 3339 timestamp."))
}
fn version(actual: i64, expected: Option<i64>) -> ApiResult<()> {
    if actual != expected.ok_or(invalid("Version is required."))? {
        Err(CONFLICT)
    } else {
        Ok(())
    }
}

async fn member(db: &mut PgConnection, project: Uuid, user: Uuid) -> ApiResult<()> {
    sqlx::query("SELECT 1 FROM project_members WHERE project_id=$1 AND user_id=$2 FOR KEY SHARE")
        .bind(project)
        .bind(user)
        .fetch_one(db)
        .await?;
    Ok(())
}
