//! One PostgreSQL listener per process. Notifications only invalidate client caches.
//! Re-fetching always goes through resource authorization, including after a reconnect.
use crate::access::Actor;
use axum::{
    Extension, Router,
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
    routing::get,
};
use loco_rs::app::AppContext;
use sqlx::{PgPool, postgres::PgListener};
use std::{convert::Infallible, time::Duration};
use tokio::sync::broadcast;
use uuid::Uuid;

type Bus = broadcast::Sender<Uuid>;
pub fn routes(pool: PgPool) -> Router<AppContext> {
    let (tx, _) = broadcast::channel(512);
    tokio::spawn(listen(pool, tx.clone()));
    Router::new()
        .route("/events", get(stream))
        .layer(Extension(tx))
}
async fn listen(pool: PgPool, tx: Bus) {
    while !pool.is_closed() {
        if let Ok(mut listener) = PgListener::connect_with(&pool).await
            && listener.listen("lumina_change").await.is_ok()
        {
            while let Ok(note) = listener.recv().await {
                if let Ok(user) = note.payload().parse() {
                    let _ = tx.send(user);
                }
            }
        }
        tracing::warn!("lost database change stream; reconnecting");
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn stream(
    actor: Actor,
    State(ctx): State<AppContext>,
    Extension(bus): Extension<Bus>,
) -> impl axum::response::IntoResponse {
    let mut updates = bus.subscribe();
    let pool = crate::pool(&ctx).clone();
    let stream = async_stream::stream! {
        let mut heartbeat=tokio::time::interval(Duration::from_secs(30));
        loop{
            tokio::select!{
                _=heartbeat.tick()=>{},
                msg=updates.recv()=>match msg{
                    Ok(id) if id!=actor.user_id=>continue,
                    Err(broadcast::error::RecvError::Closed)=>break,
                    _=>{}
                }
            }
            if !matches!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM devices WHERE id=$1 AND expires_at>now())")
                .bind(actor.device_id).fetch_one(&pool).await,Ok(true)){break;}
            yield Ok::<_,Infallible>(Event::default().data("refresh"));
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::default())
}
