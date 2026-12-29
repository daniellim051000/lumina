#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    loco_rs::cli::main::<lumina_api::App, migration::Migrator>().await
}
