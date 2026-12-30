//! Check database destinations before Loco opens the pool or starts auto-migration.
use loco_rs::{
    Error, Result,
    config::{Config, QueueConfig},
    environment::Environment,
};
use url::Url;

fn rejected() -> Error {
    Error::Message("Check the PostgreSQL target. Development must use loopback/lumina_v2, tests require a loopback *_test database, and hosted connections require sslmode=verify-full. Do not set PGHOSTADDR or PGSERVICE.".into())
}

pub fn database(env: &Environment, uri: &str) -> Result<()> {
    if ["PGHOSTADDR", "PGSERVICE"]
        .iter()
        .any(|k| std::env::var_os(k).is_some())
    {
        return Err(rejected());
    }
    let url = Url::parse(uri).map_err(|_| rejected())?;
    let db = url.path().trim_start_matches('/');
    if !matches!(url.scheme(), "postgres" | "postgresql")
        || url.host_str().is_none()
        || url.fragment().is_some()
        || db.is_empty()
        || !db
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err(rejected());
    }
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let ok = match env {
        Environment::Development => loopback && db == "lumina_v2" && url.query().is_none(),
        Environment::Test => loopback && db.ends_with("_test") && url.query().is_none(),
        Environment::Production | Environment::Any(_)
            if matches!(env.to_string().as_str(), "production" | "staging") =>
        {
            let mut tls = false;
            for (key, value) in url.query_pairs() {
                match key.as_ref() {
                    "sslmode" if value == "verify-full" && !tls => tls = true,
                    "sslrootcert" | "application_name" if !value.is_empty() => {}
                    _ => return Err(rejected()),
                }
            }
            !loopback && tls && !url.host_str().unwrap_or_default().contains('%')
        }
        _ => false,
    };
    if !ok {
        return Err(rejected());
    }
    Ok(())
}

pub fn validate(env: &Environment, cfg: &Config) -> Result<()> {
    database(env, &cfg.database.uri)?;
    let Some(QueueConfig::Postgres(queue)) = &cfg.queue else {
        return Err(rejected());
    };
    database(env, &queue.uri)?;
    if cfg.database.uri != queue.uri
        || cfg.database.dangerously_recreate
        || cfg.database.dangerously_truncate
        || queue.dangerously_flush
    {
        return Err(rejected());
    }
    if matches!(env, Environment::Development | Environment::Test) {
        if let Some(smtp) = cfg.mailer.as_ref().and_then(|m| m.smtp.as_ref())
            && (!matches!(smtp.host.as_str(), "localhost" | "127.0.0.1" | "::1")
                || smtp.port != 1025)
        {
            return Err(Error::Message(
                "Local mail must go to loopback Mailpit on port 1025.".into(),
            ));
        }
    } else if cfg.database.auto_migrate {
        return Err(Error::Message(
            "Use a separate migration job in hosted environments.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_databases_are_isolated() {
        let dev = "postgres://db:pass@127.0.0.1:55433/lumina_v2";
        let test = "postgresql://db:pass@localhost/lumina_identity_test";
        assert!(database(&Environment::Development, dev).is_ok());
        assert!(database(&Environment::Test, test).is_ok());
        assert!(database(&Environment::Test, dev).is_err());
        assert!(database(&Environment::Development, test).is_err());
        for uri in [
            "postgres://db.example/lumina_v2",
            "postgres://db.example/lumina_test",
            "postgres://localhost/lumina_v2?host=remote",
            "postgres://localhost/lumina_test?dbname=production",
            "postgres://localhost/lumina_db",
            "postgres://localhost.example/lumina_test",
        ] {
            for env in [Environment::Development, Environment::Test] {
                assert!(database(&env, uri).is_err());
            }
        }
    }
    #[test]
    fn hosted_connections_require_unambiguous_tls() {
        for env in [Environment::Production, Environment::Any("staging".into())] {
            let base = "postgres://db.example/lumina";
            assert!(
                database(
                    &env,
                    &format!("{base}?sslmode=verify-full&sslrootcert=/etc/postgres/ca.pem")
                )
                .is_ok()
            );
            for suffix in [
                "",
                "?sslmode=require",
                "?sslmode=verify-ca",
                "?sslmode=verify-full&ssl-mode=disable",
                "?sslmode=verify-full&host=localhost",
            ] {
                assert!(database(&env, &format!("{base}{suffix}")).is_err());
            }
        }
    }
}
