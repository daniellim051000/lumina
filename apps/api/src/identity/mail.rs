use super::*;
use axum::body::Bytes;
use loco_rs::{
    bgworker::{BackgroundWorker, Queue},
    environment::Environment,
};
use std::env;
use std::time::Duration;

mod templates;
use templates::render;

pub async fn admit(db: &sqlx::PgPool, address: &str) -> ApiResult<()> {
    let address = email(address)?;
    let code = secret();
    let id = new_id();
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO invitations(id,email,digest,expires_at) VALUES($1,$2,$3,now()+interval
             '7 days')",
    )
    .bind(id)
    .bind(&address)
    .bind(digest(&code))
    .execute(&mut *tx)
    .await?;
    queue(&mut tx, &address, "invite", json!({"code":code})).await?;
    audit(&mut tx, None, "beta.admit", id).await?;
    tx.commit().await?;
    Ok(())
}

struct Outbox(AppContext);
#[async_trait::async_trait]
impl BackgroundWorker<()> for Outbox {
    fn build(ctx: &AppContext) -> Self {
        Self(ctx.clone())
    }
    async fn perform(&self, (): ()) -> loco_rs::Result<()> {
        let db = pool(&self.0);
        for sql in [
            "DELETE FROM rate_limits WHERE resets_at<=now()",
            "DELETE FROM devices WHERE expires_at<=now()",
            "DELETE FROM account_tokens WHERE expires_at<=now()",
        ] {
            sqlx::query(sql)
                .execute(db)
                .await
                .map_err(|_| loco_rs::Error::Message("Identity cleanup unavailable".into()))?;
        }
        for _ in 0..32 {
            if !process(&self.0)
                .await
                .map_err(|_| loco_rs::Error::Message("Outbox unavailable".into()))?
            {
                break;
            }
        }
        Ok(())
    }
}

pub async fn workers(ctx: &AppContext, q: &Queue) -> loco_rs::Result<()> {
    q.register(Outbox::build(ctx)).await?;
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_secs(10));
        loop {
            timer.tick().await;
            if Outbox::perform_later_unique(&ctx, (), "lumina-outbox".into())
                .await
                .is_err()
            {
                tracing::warn!("Could not dispatch outbox worker");
            }
        }
    });
    Ok(())
}

fn allowed(list: &str, addr: &str) -> bool {
    list.split(',').any(|s| s.trim().eq_ignore_ascii_case(addr))
}

async fn deliver(
    ctx: &AppContext,
    id: Uuid,
    to: &str,
    template: &str,
    payload: &Value,
) -> Result<Option<String>, ()> {
    if is_object_cleanup(template) {
        let key = payload["key"].as_str().ok_or(())?;
        ctx.storage.delete(key.as_ref()).await.map_err(|_| ())?;
        return Ok(None);
    }
    let local = matches!(
        ctx.environment,
        Environment::Development | Environment::Test
    );
    let from = if local {
        "Lumina <hello@lumina.test>".into()
    } else {
        env::var("MAIL_FROM").map_err(|_| ())?
    };
    let mail = render(template, payload, from, to).ok_or(())?;
    if local {
        ctx.mailer
            .as_ref()
            .ok_or(())?
            .mail(&mail)
            .await
            .map_err(|_| ())?;
        return Ok(None);
    }
    let key = env::var("RESEND_API_KEY").map_err(|_| ())?;
    resend("https://api.resend.com/emails", &key, id, &mail)
        .await
        .map(Some)
}

async fn resend(
    endpoint: &str,
    key: &str,
    id: Uuid,
    mail: &loco_rs::mailer::Email,
) -> Result<String, ()> {
    let result = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ())?
        .post(endpoint)
        .bearer_auth(key)
        .header("Idempotency-Key", id.to_string())
        .json(&json!({
            "from": mail.from, "to": [mail.to], "subject": mail.subject,
            "text": mail.text, "html": mail.html
        }))
        .send()
        .await
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?
        .json::<Value>()
        .await
        .map_err(|_| ())?;
    Ok(result["id"].as_str().ok_or(())?.into())
}

// A code can be superseded or revoked while an earlier delivery is retrying.
async fn current_code(
    db: &mut PgConnection,
    template: &str,
    recipient: &str,
    payload: &Value,
) -> ApiResult<bool> {
    let sql = match template {
        "invite" => {
            "SELECT EXISTS(SELECT FROM invitations
                     WHERE digest=$1 AND email=$2 AND expires_at>now()
                       AND revoked_at IS NULL AND accepted_at IS NULL)"
        }
        "verify" | "reset" => {
            "SELECT EXISTS(SELECT FROM account_tokens
                              WHERE digest=$1 AND email=$2 AND expires_at>now())"
        }
        _ => return Ok(true),
    };
    let Some(code) = payload["code"].as_str() else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(sql)
        .bind(digest(code))
        .bind(recipient)
        .fetch_one(db)
        .await?)
}

async fn process(ctx: &AppContext) -> ApiResult<bool> {
    let mut tx = pool(ctx).begin().await?;
    let Some((id, to, template, payload, attempts, suppressed)) =
        sqlx::query_as::<_, (Uuid, String, String, Value, i32, bool)>(
            "SELECT id,recipient,template,payload,attempts,EXISTS(SELECT FROM suppressed_emails
             WHERE email=recipient) FROM outbox WHERE next_attempt_at<=now() AND failed_at
             IS NULL AND sent_at IS NULL ORDER BY next_attempt_at,id LIMIT 1 FOR UPDATE SKIP
             LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(false);
    };
    let blocked = !is_object_cleanup(&template)
        && (suppressed
            || !current_code(&mut tx, &template, &to, &payload).await?
            || (ctx.environment.to_string() == "staging"
                && !allowed(&env::var("STAGING_RECIPIENTS").unwrap_or_default(), &to)));
    let outcome = if blocked {
        Err(())
    } else {
        tokio::time::timeout(
            Duration::from_secs(12),
            deliver(ctx, id, &to, &template, &payload),
        )
        .await
        .unwrap_or(Err(()))
    };
    record_attempt(&mut tx, id, &template, attempts, blocked, outcome).await?;
    tx.commit().await?;
    Ok(true)
}

fn is_object_cleanup(template: &str) -> bool {
    matches!(template, "delete_avatar" | "delete_journal_asset")
}

async fn record_attempt(
    db: &mut PgConnection,
    id: Uuid,
    template: &str,
    attempts: i32,
    blocked: bool,
    outcome: Result<Option<String>, ()>,
) -> ApiResult<()> {
    let count = attempts.saturating_add(1);
    match outcome {
        Ok(provider) => {
            sqlx::query(
                "UPDATE outbox SET attempts=$3,sent_at=now(),payload='{}',provider_id=$2
                 WHERE id=$1",
            )
            .bind(id)
            .bind(provider)
            .bind(count)
            .execute(db)
            .await?;
        }
        Err(()) if !is_object_cleanup(template) && (blocked || count >= 8) => {
            sqlx::query("UPDATE outbox SET attempts=$2,failed_at=now(),payload='{}' WHERE id=$1")
                .bind(id)
                .bind(count)
                .execute(db)
                .await?;
        }
        Err(()) => {
            // The payload is the only durable reference to an obsolete object.
            // Keep retrying at most once per hour after exponential backoff.
            let retry_seconds = (30u32 << attempts.clamp(0, 7)).min(3600);
            if count >= 8 {
                tracing::warn!(
                    outbox_id = %id,
                    attempts = count,
                    retry_seconds,
                    "Object deletion repeatedly failed. Check storage availability and delete permissions. Cleanup will retry."
                );
            }
            sqlx::query(
                "UPDATE outbox SET attempts=$3,
                    next_attempt_at=now()+make_interval(secs=>$2)
                 WHERE id=$1",
            )
            .bind(id)
            .bind(f64::from(retry_seconds))
            .bind(count)
            .execute(db)
            .await?;
        }
    }
    Ok(())
}

pub async fn webhook(
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    raw: Bytes,
) -> Answer<OkResult> {
    let secret = env::var("RESEND_WEBHOOK_SECRET").map_err(|_| UNAUTHENTICATED)?;
    let id = verified_id(&headers, &raw, &secret)?;
    record_event(&ctx, id, &raw).await
}

fn verified_id<'a>(headers: &'a HeaderMap, raw: &[u8], secret: &str) -> ApiResult<&'a str> {
    let mut signed = HeaderMap::new();
    for (source, target) in [
        ("svix-id", "webhook-id"),
        ("svix-timestamp", "webhook-timestamp"),
        ("svix-signature", "webhook-signature"),
    ] {
        signed.insert(target, headers.get(source).ok_or(UNAUTHENTICATED)?.clone());
    }
    standardwebhooks::Webhook::new(secret)
        .map_err(|_| internal())?
        .verify(raw, &signed)
        .map_err(|_| UNAUTHENTICATED)?;
    headers["svix-id"].to_str().map_err(|_| UNAUTHENTICATED)
}

async fn record_event(ctx: &AppContext, id: &str, raw: &[u8]) -> Answer<OkResult> {
    let event: Value = serde_json::from_slice(raw).map_err(|_| invalid("Invalid event."))?;
    let kind = event["type"]
        .as_str()
        .ok_or(invalid("Missing event type."))?;
    let provider = event["data"]["email_id"]
        .as_str()
        .ok_or(invalid("Missing email ID."))?;
    let mut tx = pool(ctx).begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO delivery_events(event_id,provider_id,event_type) VALUES($1,$2,$3)
             ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(provider)
    .bind(kind)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() > 0
        && matches!(
            kind,
            "email.bounced" | "email.complained" | "email.suppressed"
        )
    {
        for addr in event["data"]["to"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let addr = email(addr)?;
            sqlx::query("INSERT INTO suppressed_emails(email) VALUES($1) ON CONFLICT DO NOTHING")
                .bind(addr)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist_exact_match() {
        assert!(allowed(
            " One@lumina.test ,two@lumina.test",
            "one@lumina.test"
        ));
        assert!(!allowed("someone@lumina.test", "one@lumina.test"));
    }

    #[tokio::test]
    async fn avatar_deletion_retains_the_key_until_success_even_after_many_failures() {
        let url = env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL for outbox tests");
        let db = sqlx::PgPool::connect(&url)
            .await
            .expect("connect to test database");
        let mut tx = db.begin().await.unwrap();
        let id = new_id();
        let payload = json!({"key":format!("avatars/{}.png",new_id())});
        sqlx::query(
            "INSERT INTO outbox(id,recipient,template,payload) VALUES ($1,'','delete_avatar',$2)",
        )
        .bind(id)
        .bind(&payload)
        .execute(&mut *tx)
        .await
        .unwrap();
        for (attempts, delay) in [
            (0, 30),
            (1, 60),
            (6, 1920),
            (7, 3600),
            (8, 3600),
            (64, 3600),
            (i32::MAX, 3600),
        ] {
            record_attempt(&mut tx, id, "delete_avatar", attempts, false, Err(()))
                .await
                .unwrap();
            let retained: bool = sqlx::query_scalar(
                "SELECT sent_at IS NULL AND failed_at IS NULL AND payload=$2
                        AND attempts=$3 AND next_attempt_at=now()+make_interval(secs=>$4)
                 FROM outbox WHERE id=$1",
            )
            .bind(id)
            .bind(&payload)
            .bind(attempts.saturating_add(1))
            .bind(f64::from(delay))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert!(
                retained,
                "lost cleanup or miscalculated delay after {attempts} attempts"
            );
        }
        record_attempt(&mut tx, id, "delete_avatar", i32::MAX, false, Ok(None))
            .await
            .unwrap();
        let cleared: bool = sqlx::query_scalar(
            "SELECT sent_at IS NOT NULL AND failed_at IS NULL AND payload='{}'
             FROM outbox WHERE id=$1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(cleared);
        tx.rollback().await.unwrap();
    }

    #[test]
    fn signature_covers_id_timestamp_and_raw_bytes() {
        let secret = base64::engine::general_purpose::STANDARD.encode([7; 32]);
        let signer = standardwebhooks::Webhook::new(&secret).unwrap();
        let mut headers = HeaderMap::new();
        let now = chrono::Utc::now().timestamp();
        let raw = br#"{"type":"email.bounced"}"#;
        headers.insert("svix-id", "event".parse().unwrap());
        for ts in [now, now - 600] {
            headers.insert("svix-timestamp", ts.to_string().parse().unwrap());
            let sig = signer.sign("event", ts, raw).unwrap();
            headers.insert("svix-signature", sig.parse().unwrap());
            assert_eq!(verified_id(&headers, raw, &secret).is_ok(), ts == now);
            assert!(verified_id(&headers, b"{}", &secret).is_err());
        }
    }

    #[tokio::test]
    async fn resend_preserves_both_message_parts_and_reuses_outbox_id_on_retry() {
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{body_json, header, method, path},
        };
        let mock = MockServer::start().await;
        let id = new_id();
        let mail = render(
            "verify",
            &json!({"code":"sample-code"}),
            "hello@lumina.test".into(),
            "user@lumina.test",
        )
        .unwrap();
        Mock::given(method("POST"))
            .and(path("/emails"))
            .and(header("Idempotency-Key", id.to_string()))
            .and(body_json(json!({
                "from":"hello@lumina.test","to":["user@lumina.test"],
                "subject":mail.subject,"text":mail.text,"html":mail.html
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"receipt"})))
            .expect(2)
            .mount(&mock)
            .await;
        for _ in 0..2 {
            let result = resend(&format!("{}/emails", mock.uri()), "test", id, &mail).await;
            assert_eq!(result.unwrap(), "receipt");
        }
    }
}
