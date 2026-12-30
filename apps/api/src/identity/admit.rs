//! Create a single-use admission and queue its email on the selected database.
#[tokio::main]
async fn main() -> std::process::ExitCode {
    let Some(address) = std::env::args().nth(1) else {
        eprintln!("Usage: lumina-admit EMAIL");
        return std::process::ExitCode::FAILURE;
    };
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("Set DATABASE_URL before admitting a beta user.");
        return std::process::ExitCode::FAILURE;
    };
    let env = loco_rs::environment::Environment::from(loco_rs::environment::resolve_from_env());
    if let Err(error) = lumina_api::targets::database(&env, &url) {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    if let Ok(pool) = sqlx::PgPool::connect(&url).await
        && lumina_api::identity::admit(&pool, &address).await.is_ok()
    {
        println!("Beta invitation queued.");
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!("Could not queue invitation.");
    std::process::ExitCode::FAILURE
}
