use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use std::sync::Arc;

static HASH_SLOTS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(4)));

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let permit = HASH_SLOTS
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| internal())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|_| internal())?
}

pub(super) async fn hash(pass: String) -> ApiResult<String> {
    if pass.chars().count() < 10 || pass.len() > 1024 {
        return Err(invalid(
            "Use a password of at least 10 characters, up to 1024 bytes.",
        ));
    }
    blocking(move || {
        Argon2::default()
            .hash_password(pass.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|_| internal())
    })
    .await
}

async fn password_matches(pass: String, encoded: String) -> ApiResult<bool> {
    if pass.len() > 1024 {
        return Ok(false);
    }
    blocking(move || {
        let h = PasswordHash::new(&encoded).map_err(|_| internal())?;
        match Argon2::default().verify_password(pass.as_bytes(), &h) {
            Ok(()) => Ok(true),
            Err(argon2::password_hash::Error::Password) => Ok(false),
            Err(_) => Err(internal()),
        }
    })
    .await
}

pub(super) async fn rate(ctx: &AppContext, op: &str, key: &str) -> ApiResult<()> {
    let n: i32 = sqlx::query_scalar(
        "INSERT INTO rate_limits(bucket,hits,resets_at) VALUES ($1,1,now()+interval '15 minutes')
         ON CONFLICT(bucket) DO UPDATE SET
            hits=CASE WHEN rate_limits.resets_at<=now() THEN 1
                      ELSE least(rate_limits.hits+1,1000) END,
            resets_at=CASE WHEN rate_limits.resets_at<=now() THEN excluded.resets_at
                           ELSE rate_limits.resets_at END
         RETURNING hits",
    )
    .bind(format!("{op}-{}", URL_SAFE_NO_PAD.encode(digest(key))))
    .fetch_one(pool(ctx))
    .await?;
    if n > 12 {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit",
            "Try again later.",
        ));
    }
    Ok(())
}

async fn issue(db: &mut PgConnection, id: Uuid, addr: &str, purpose: &str) -> ApiResult<()> {
    let code = secret();
    sqlx::query(
        "INSERT INTO account_tokens(digest,user_id,purpose,email,expires_at)
         VALUES ($1,$2,$3,$4,now()+CASE WHEN $3='reset' THEN interval '30 minutes'
                                         ELSE interval '24 hours' END)
         ON CONFLICT(user_id,purpose) DO UPDATE SET
            digest=excluded.digest,email=excluded.email,expires_at=excluded.expires_at",
    )
    .bind(digest(&code))
    .bind(id)
    .bind(purpose)
    .bind(addr)
    .execute(&mut *db)
    .await?;
    queue(
        db,
        addr,
        if purpose == "reset" {
            "reset"
        } else {
            "verify"
        },
        json!({"code":code,"account":id}),
    )
    .await
}

pub async fn register(
    State(ctx): State<AppContext>,
    Json(v): Json<Registration>,
) -> Answer<OkResult> {
    let addr = email(&v.email)?;
    timezone(&v.timezone)?;
    rate(&ctx, "register", &addr).await?;
    let mut tx = pool(&ctx).begin().await?;
    // Lock the inviter before spending a reservation so an expiry cannot race a
    // simultaneous reservation. A project code still needs explicit acceptance.
    sqlx::query(
        "SELECT id FROM users WHERE id=(
            SELECT inviter_id FROM invitations WHERE digest=$1 AND email=$2
         ) FOR UPDATE",
    )
    .bind(digest(&v.invitation))
    .bind(&addr)
    .fetch_optional(&mut *tx)
    .await?;
    let (invite, project, inviter, new_account): (Uuid, Option<Uuid>, Option<Uuid>, bool) =
        sqlx::query_as(
            "SELECT id,project_id,inviter_id,new_user FROM invitations i WHERE digest=$1
             AND email=$2 AND (project_id IS NULL OR new_user) AND NOT EXISTS (SELECT FROM
             audit_log WHERE subject_id=i.id AND action='account.register') AND expires_at>clock_timestamp()
             AND accepted_at IS NULL AND revoked_at IS NULL FOR UPDATE",
        )
        .bind(digest(&v.invitation))
        .bind(&addr)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(invalid("Invitation unavailable."))?;
    let id = new_id();
    let encoded = hash(v.password).await?;
    sqlx::query("INSERT INTO users(id,email,password_hash,name,timezone) VALUES ($1,$2,$3,$4,$5)")
        .bind(id)
        .bind(&addr)
        .bind(encoded)
        .bind(v.name.trim())
        .bind(v.timezone)
        .execute(&mut *tx)
        .await?;
    if project.is_none() {
        sqlx::query("UPDATE invitations SET accepted_at=now() WHERE id=$1")
            .bind(invite)
            .execute(&mut *tx)
            .await?;
    }
    if new_account && inviter.is_some() {
        audit(&mut tx, inviter, "invitation.admitted", invite).await?;
    }
    audit(&mut tx, Some(id), "account.register", invite).await?;
    issue(&mut tx, id, &addr, "verify").await?;
    tx.commit().await?;
    Ok(ok())
}

// Always lock the account before its tokens. Recovery, verification and
// password changes can otherwise acquire these locks in opposite order.
async fn consume(
    db: &mut PgConnection,
    code: &str,
    purposes: &[&str],
) -> ApiResult<(Uuid, String, String)> {
    let digest = digest(code);
    let user: Uuid = sqlx::query_scalar(
        "SELECT u.id FROM users u JOIN account_tokens t ON t.user_id=u.id
         WHERE t.digest=$1 AND t.purpose=ANY($2) AND t.expires_at>now()
         FOR UPDATE OF u",
    )
    .bind(&digest)
    .bind(purposes)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(invalid("Code unavailable."))?;
    sqlx::query_as(
        "DELETE FROM account_tokens WHERE digest=$1 AND user_id=$2 AND expires_at>clock_timestamp()
         RETURNING user_id,email,purpose",
    )
    .bind(digest)
    .bind(user)
    .fetch_optional(db)
    .await?
    .ok_or(invalid("Code unavailable."))
}

pub async fn verify(State(ctx): State<AppContext>, Json(v): Json<Code>) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    let (id, addr, purpose) = consume(&mut tx, &v.token, &["verify", "change_email"]).await?;
    // consume holds the account lock. Queue the notice to its previous address
    // in this transaction so it is only delivered if the new address commits.
    let action = if purpose == "change_email" {
        let previous: String = sqlx::query_scalar("SELECT email FROM users WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        queue(&mut tx, &previous, "email_changed", json!({})).await?;
        invalidate(&mut tx, id).await?;
        "account.email"
    } else {
        "account.verify"
    };
    sqlx::query("UPDATE users SET verified_at=now(),email=$2,version=version+1 WHERE id=$1")
        .bind(id)
        .bind(addr)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(id), action, id).await?;
    tx.commit().await?;
    Ok(ok())
}

pub async fn forgot(State(ctx): State<AppContext>, Json(v): Json<EmailInput>) -> Answer<OkResult> {
    let addr = email(&v.email)?;
    rate(&ctx, "forgot", &addr).await?;
    let mut tx = pool(&ctx).begin().await?;
    if let Some((id, verified)) = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT id,verified_at IS NOT NULL FROM users WHERE email=$1 FOR UPDATE",
    )
    .bind(&addr)
    .fetch_optional(&mut *tx)
    .await?
    {
        issue(
            &mut tx,
            id,
            &addr,
            if verified { "reset" } else { "verify" },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(ok())
}

async fn invalidate(db: &mut PgConnection, id: Uuid) -> ApiResult<()> {
    sqlx::query("DELETE FROM devices WHERE user_id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM account_tokens WHERE user_id=$1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

async fn replace_password(db: &mut PgConnection, id: Uuid, pass: String) -> ApiResult<()> {
    sqlx::query("UPDATE users SET password_hash=$2 WHERE id=$1")
        .bind(id)
        .bind(hash(pass).await?)
        .execute(&mut *db)
        .await?;
    invalidate(db, id).await?;
    audit(db, Some(id), "account.password", id).await
}

pub async fn reset(State(ctx): State<AppContext>, Json(v): Json<Reset>) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    let (id, _, _) = consume(&mut tx, &v.token, &["reset"]).await?;
    replace_password(&mut tx, id, v.password).await?;
    tx.commit().await?;
    Ok(ok())
}

pub async fn password_change(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<PasswordChange>,
) -> Answer<OkResult> {
    rate(&ctx, "confirm", &a.user_id.to_string()).await?;
    let mut tx = pool(&ctx).begin().await?;
    confirm(&mut tx, a.user_id, v.current_password).await?;
    replace_password(&mut tx, a.user_id, v.new_password).await?;
    tx.commit().await?;
    Ok(ok())
}

pub(super) async fn confirm(db: &mut PgConnection, id: Uuid, password: String) -> ApiResult<()> {
    let encoded = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(db)
        .await?;
    if !password_matches(password, encoded).await? {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "incorrect_password",
            "Your current password is incorrect. Please try again.",
        ));
    }
    Ok(())
}

pub async fn email_change(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<Credentials>,
) -> Answer<OkResult> {
    rate(&ctx, "confirm", &a.user_id.to_string()).await?;
    let mut tx = pool(&ctx).begin().await?;
    confirm(&mut tx, a.user_id, v.password).await?;
    let addr = email(&v.email)?;
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM users WHERE email=$1)")
        .bind(&addr)
        .fetch_one(&mut *tx)
        .await?
    {
        issue(&mut tx, a.user_id, &addr, "change_email").await?;
    }
    tx.commit().await?;
    Ok(ok())
}

pub async fn browser(
    State(ctx): State<AppContext>,
    Json(v): Json<Credentials>,
) -> ApiResult<Response> {
    login(ctx, v, false).await
}

pub async fn native(
    State(ctx): State<AppContext>,
    Json(v): Json<Credentials>,
) -> ApiResult<Response> {
    login(ctx, v, true).await
}

fn cookie(raw: &str, age: i64) -> String {
    format!(
        "lumina_session={raw}; HttpOnly; SameSite=Lax; Path=/; Max-Age={age}{}",
        if crate::access::origin().starts_with("https://") {
            "; Secure"
        } else {
            ""
        }
    )
}

async fn login(ctx: AppContext, v: Credentials, native: bool) -> ApiResult<Response> {
    let addr = email(&v.email)?;
    rate(&ctx, "login", &addr).await?;
    let mut tx = pool(&ctx).begin().await?;
    let row = sqlx::query_as::<_, (Uuid, String, bool)>(
        "SELECT id,password_hash,verified_at IS NOT NULL FROM users WHERE email=$1 FOR SHARE",
    )
    .bind(addr)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, encoded, verified)) = row else {
        // Keep unknown accounts on the same bounded password-work path.
        drop(tx);
        hash(secret()).await?;
        return Err(UNAUTHENTICATED);
    };
    if !password_matches(v.password, encoded).await? {
        return Err(UNAUTHENTICATED);
    }
    if !verified {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "unverified",
            "Verify your email to sign in.",
        ));
    }
    let token = secret();
    let device = new_id();
    sqlx::query(
        "INSERT INTO devices(id,user_id,digest,name,native,expires_at)
         VALUES ($1,$2,$3,$4,$5,now()+interval '30 days')",
    )
    .bind(device)
    .bind(id)
    .bind(digest(&token))
    .bind(if native { "Mac" } else { "Browser" })
    .bind(native)
    .execute(&mut *tx)
    .await?;
    let user = profile(&mut tx, id).await?;
    audit(&mut tx, Some(id), "session.create", device).await?;
    tx.commit().await?;
    let mut res = Json(Login {
        user,
        bearer: native.then(|| token.clone()),
    })
    .into_response();
    if !native {
        res.headers_mut().insert(
            header::SET_COOKIE,
            cookie(&token, 2592000).parse().map_err(|_| internal())?,
        );
    }
    Ok(res)
}

pub async fn logout(a: Actor, State(ctx): State<AppContext>) -> ApiResult<Response> {
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("DELETE FROM devices WHERE id=$1 AND user_id=$2")
        .bind(a.device_id)
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "session.logout", a.device_id).await?;
    tx.commit().await?;
    Ok(([(header::SET_COOKIE, cookie("", 0))], ok()).into_response())
}
