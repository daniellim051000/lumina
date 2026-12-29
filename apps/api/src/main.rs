#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    let providers = tokio::task::spawn_blocking(lumina_api::telemetry::Providers::start)
        .await
        .map_err(|_| loco_rs::Error::Message("Telemetry startup failed".into()))??;
    let result = loco_rs::cli::main::<lumina_api::App, migration::Migrator>().await;
    if let Some(providers) = providers {
        let _ = tokio::task::spawn_blocking(move || providers.shutdown()).await;
    }
    result
}
