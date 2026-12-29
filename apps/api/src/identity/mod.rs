use axum::Router;
use loco_rs::{Result, app::AppContext, bgworker::Queue};
pub fn routes() -> Router<AppContext> {
    Router::new()
}
pub async fn workers(_ctx: &AppContext, _q: &Queue) -> Result<()> {
    Ok(())
}
pub async fn seed(_ctx: &AppContext) -> Result<()> {
    Err(loco_rs::Error::Message(
        "No development fixtures installed".into(),
    ))
}
