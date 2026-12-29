use super::*;
use axum::body::Bytes;
use loco_rs::{
    bgworker::{BackgroundWorker, Queue},
    environment::Environment,
};
use std::env;
use std::time::Duration;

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

fn render(template: &str, payload: &Value) -> Option<(&'static str, String)> {
    let subject = match template {
        "invite" => "Your Lumina invitation",
        "reset" => "Reset your Lumina password",
        "verify" => "Verify your Lumina email",
        "reminder" => {
            return Some((
                "Lumina reminder",
                "You have a task reminder. Open Lumina to see your tasks.".into(),
            ));
        }
        _ => return None,
    };
    let code = payload["code"].as_str()?;
    Some((
        subject,
        format!(
            "{subject}\n\nOpen {}/#{template}={code}\n\nOr copy this code into Lumina:\n{code}",
            crate::access::origin().trim_end_matches('/')
        ),
    ))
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
    if template == "delete_avatar" {
        let key = payload["key"].as_str().ok_or(())?;
        ctx.storage.delete(key.as_ref()).await.map_err(|_| ())?;
        return Ok(None);
    }
    let (subject, text) = render(template, payload).ok_or(())?;
    if matches!(
        ctx.environment,
        Environment::Development | Environment::Test
    ) {
        let mail = loco_rs::mailer::Email {
            from: Some("Lumina <hello@lumina.test>".into()),
            to: to.into(),
            subject: subject.into(),
            html: format!(
                "<pre>{}</pre>",
                text.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            ),
            text,
            ..Default::default()
        };
        ctx.mailer
            .as_ref()
            .ok_or(())?
            .mail(&mail)
            .await
            .map_err(|_| ())?;
        return Ok(None);
    }
    let from = env::var("MAIL_FROM").map_err(|_| ())?;
    let key = env::var("RESEND_API_KEY").map_err(|_| ())?;
    let body = json!({"from":from,"to":[to],"subject":subject,"text":text});
    resend("https://api.resend.com/emails", &key, id, body)
        .await
        .map(Some)
}

async fn resend(endpoint: &str, key: &str, id: Uuid, body: Value) -> Result<String, ()> {
    let result = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ())?
        .post(endpoint)
        .bearer_auth(key)
        .header("Idempotency-Key", id.to_string())
        .json(&body)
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
    let blocked = template != "delete_avatar"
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
    match outcome {
        Ok(provider) => {
            sqlx::query(
                "UPDATE outbox SET attempts=attempts+1,sent_at=now(),payload='{}',provider_id=$2
             WHERE id=$1",
            )
            .bind(id)
            .bind(provider)
            .execute(&mut *tx)
            .await?;
        }
        Err(()) if blocked || attempts >= 7 => {
            sqlx::query(
                "UPDATE outbox SET attempts=attempts+1,failed_at=now(),payload='{}' WHERE id=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        Err(()) => {
            sqlx::query(
                "UPDATE outbox SET attempts=attempts+1,
                    next_attempt_at=now()+make_interval(secs=>$2)
                 WHERE id=$1",
            )
            .bind(id)
            .bind((30u32 << attempts) as f64)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(true)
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
    #[test]
    fn reminder_has_no_sensitive_content() {
        let (_, body) =
            render("reminder", &json!({"task_id":"private","title":"private"})).unwrap();
        assert!(!body.contains("private"));
    }
    #[test]
    fn invitation_includes_fragment_and_code() {
        let (_, body) = render("invite", &json!({"code":"sample-code"})).unwrap();
        assert!(body.contains("#invite=sample-code"));
        assert!(body.ends_with("\nsample-code"));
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
    async fn resend_reuses_outbox_id_on_retry() {
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{header, method, path},
        };
        let mock = MockServer::start().await;
        let id = new_id();
        Mock::given(method("POST"))
            .and(path("/emails"))
            .and(header("Idempotency-Key", id.to_string()))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"receipt"})))
            .expect(2)
            .mount(&mock)
            .await;
        for _ in 0..2 {
            let result = resend(&format!("{}/emails", mock.uri()), "test", id, json!({})).await;
            assert_eq!(result.unwrap(), "receipt");
        }
    }
}
