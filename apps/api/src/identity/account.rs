use super::*;
use axum::body::Bytes;
use std::io::Cursor;
pub async fn me(a: Actor, State(ctx): State<AppContext>) -> Answer<Profile> {
    let mut db = pool(&ctx).acquire().await?;
    Ok(Json(profile(&mut db, a.user_id).await?))
}

pub async fn preferences(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<Preferences>,
) -> Answer<Profile> {
    timezone(&v.timezone)?;
    let mut tx = pool(&ctx).begin().await?;
    let changed = sqlx::query(
        "UPDATE users SET name=$2,timezone=$3,theme=$4,week_start=$5,
            notifications=$6,onboarded=$7,version=version+1
         WHERE id=$1 AND version=$8",
    )
    .bind(a.user_id)
    .bind(v.name.trim())
    .bind(v.timezone)
    .bind(v.theme)
    .bind(v.week_start)
    .bind(v.notifications)
    .bind(v.onboarded)
    .bind(v.version)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(CONFLICT);
    }
    let user = profile(&mut tx, a.user_id).await?;
    tx.commit().await?;
    Ok(Json(user))
}

pub async fn devices(a: Actor, State(ctx): State<AppContext>) -> Answer<Devices> {
    let items = sqlx::query_scalar::<_, DbJson<Device>>(
        "SELECT to_jsonb(d) FROM (SELECT id,name,created_at,last_seen_at,id=$2 AS current
             FROM devices WHERE user_id=$1 AND expires_at>now() ORDER BY last_seen_at DESC)d",
    )
    .bind(a.user_id)
    .bind(a.device_id)
    .fetch_all(pool(&ctx))
    .await?
    .into_iter()
    .map(|x| x.0)
    .collect();
    Ok(Json(Devices { items }))
}

pub async fn revoke(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("DELETE FROM devices WHERE id=$1 AND user_id=$2 RETURNING id")
        .bind(id)
        .bind(a.user_id)
        .fetch_one(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "session.revoke", id).await?;
    tx.commit().await?;
    Ok(ok())
}

pub async fn feedback(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<FeedbackInput>,
) -> Answer<IdResult> {
    if v.category.trim().is_empty()
        || v.category.len() > 80
        || v.body.trim().is_empty()
        || v.body.len() > 10000
    {
        return Err(invalid(
            "Enter a feedback category and up to 10000 bytes of feedback.",
        ));
    }
    auth::rate(&ctx, "feedback", &a.user_id.to_string()).await?;
    let id = new_id();
    sqlx::query("INSERT INTO feedback(id,user_id,category,body) VALUES ($1,$2,$3,$4)")
        .bind(id)
        .bind(a.user_id)
        .bind(v.category.trim())
        .bind(v.body.trim())
        .execute(pool(&ctx))
        .await?;
    Ok(Json(IdResult { id: id.to_string() }))
}

fn normalize_image(data: Bytes, format: image::ImageFormat) -> ApiResult<Bytes> {
    let error = || invalid("Choose a PNG or JPEG image up to 2048 pixels on each side.");
    let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| error())?.thumbnail(512, 512);
    let mut encoded = Cursor::new(Vec::new());
    img.write_to(&mut encoded, image::ImageFormat::Png)
        .map_err(|_| error())?;
    Ok(Bytes::from(encoded.into_inner()))
}

pub async fn upload(
    a: Actor,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    data: Bytes,
) -> Answer<Profile> {
    let format = match headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        Some("image/png") => image::ImageFormat::Png,
        Some("image/jpeg") => image::ImageFormat::Jpeg,
        _ => return Err(invalid("Choose a PNG or JPEG image.")),
    };
    auth::rate(&ctx, "avatar", &a.user_id.to_string()).await?;
    let bytes = tokio::task::spawn_blocking(move || normalize_image(data, format))
        .await
        .map_err(|_| internal())??;
    let key = format!("avatars/{}.png", new_id());
    // A failed upload or database commit must not strand an object. Arm cleanup
    // before touching storage, and cancel it in the same commit as the pointer.
    let cleanup = new_id();
    sqlx::query(
        "INSERT INTO outbox(id,recipient,template,payload,next_attempt_at)
         VALUES ($1,'','delete_avatar',$2,now()+interval '15 minutes')",
    )
    .bind(cleanup)
    .bind(json!({"key":key}))
    .execute(pool(&ctx))
    .await?;
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("DELETE FROM outbox WHERE id=$1 AND sent_at IS NULL RETURNING id")
        .bind(cleanup)
        .fetch_one(&mut *tx)
        .await?;
    let old: Option<String> =
        sqlx::query_scalar("SELECT avatar_key FROM users WHERE id=$1 FOR UPDATE")
            .bind(a.user_id)
            .fetch_one(&mut *tx)
            .await?;
    ctx.storage
        .upload(key.as_ref(), &bytes)
        .await
        .map_err(|_| internal())?;
    sqlx::query("UPDATE users SET avatar_key=$2,version=version+1 WHERE id=$1")
        .bind(a.user_id)
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    if let Some(key) = old {
        queue(&mut tx, "", "delete_avatar", json!({"key":key})).await?;
    }
    let user = profile(&mut tx, a.user_id).await?;
    tx.commit().await?;
    Ok(Json(user))
}

pub async fn avatar(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let key: String = sqlx::query_scalar(
        "SELECT avatar_key FROM users WHERE id=$1 AND avatar_key IS NOT NULL AND (id=$2
             OR EXISTS(SELECT FROM project_members x JOIN project_members y USING(project_id)
             WHERE x.user_id=$1 AND y.user_id=$2))",
    )
    .bind(id)
    .bind(a.user_id)
    .fetch_one(pool(&ctx))
    .await?;
    let bytes: Vec<u8> = ctx
        .storage
        .download(key.as_ref())
        .await
        .map_err(|_| internal())?;
    Ok(([(header::CONTENT_TYPE, "image/png")], bytes).into_response())
}

pub async fn export(a: Actor, State(ctx): State<AppContext>) -> ApiResult<Response> {
    use loco_rs::storage::stream::BytesStream;
    use tokio::sync::Semaphore;

    // Bound the number of read snapshots a slow client can hold open.
    static DOWNLOADS: Semaphore = Semaphore::const_new(4);
    let permit = DOWNLOADS.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "Try downloading again shortly.",
        )
    })?;
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let profile = profile(&mut tx, a.user_id).await?;
    let sections = [
        (
            "tasks",
            "SELECT to_jsonb(t) FROM tasks t WHERE created_by=$1 AND (project_id IS NULL
             OR project_id IN (SELECT project_id FROM project_members WHERE user_id=$1))",
        ),
        (
            "comments",
            "SELECT to_jsonb(c) FROM comments c JOIN tasks t ON t.id=c.task_id WHERE author_id=$1
             AND (t.project_id IS NULL OR t.project_id IN (SELECT project_id FROM project_members
             WHERE user_id=$1))",
        ),
        (
            "projects",
            "SELECT to_jsonb(p) FROM projects p JOIN project_members m ON m.project_id=p.id
             WHERE m.user_id=$1",
        ),
        (
            "entries",
            "SELECT to_jsonb(e)-'journal_preview' FROM entries e WHERE user_id=$1",
        ),
        (
            "journal_revisions",
            "SELECT to_jsonb(r) FROM journal_revisions r WHERE user_id=$1",
        ),
        (
            "journal_templates",
            "SELECT to_jsonb(t) FROM journal_templates t WHERE user_id=$1",
        ),
        (
            "journal_links",
            "SELECT to_jsonb(l) FROM journal_links l WHERE user_id=$1",
        ),
        ("moods", "SELECT to_jsonb(m) FROM moods m WHERE user_id=$1"),
        (
            "focus_sessions",
            "SELECT to_jsonb(f) || jsonb_build_object('task_id', t.id)
             FROM focus_sessions f
             LEFT JOIN tasks t ON t.id=f.task_id AND (
                 (t.project_id IS NULL AND t.created_by=$1)
                 OR EXISTS (SELECT FROM project_members m
                            WHERE m.project_id=t.project_id AND m.user_id=$1)
             )
             WHERE f.user_id=$1",
        ),
        (
            "focus_settings",
            "SELECT to_jsonb(s) FROM focus_settings s WHERE user_id=$1",
        ),
        (
            "feedback",
            "SELECT to_jsonb(f) FROM feedback f WHERE user_id=$1",
        ),
    ];
    // Keep the private storage key separate from the serialized fields.
    let assets = sqlx::query_as(
        "SELECT jsonb_build_object('id',id,'width',width,'height',height,'created_at',created_at),
                object_key FROM journal_assets WHERE user_id=$1 ORDER BY id",
    )
    .bind(a.user_id)
    .fetch_all(&mut *tx)
    .await?;
    // Pages and especially revisions can be much larger than the old
    // Markdown-only export. Serialize one row at a time, then release
    // the database snapshot before streaming the binary objects.
    let body = BytesStream::from_body_stream(async_stream::try_stream! {
        let interrupted = |_| std::io::Error::other("Account download interrupted");
        yield Bytes::from_static(br#"{"profile":"#);
        yield Bytes::from(serde_json::to_vec(&profile)?);
        for (key, query) in sections {
            yield Bytes::from(format!(r#","{key}":["#));
            let rows = sqlx::query_scalar::<_, Value>(query).bind(a.user_id).fetch(&mut *tx);
            let mut first = true;
            for await row in rows {
                let mut data = Vec::new();
                if !first {
                    data.push(b',');
                }
                first = false;
                serde_json::to_writer(&mut data, &row.map_err(interrupted)?)?;
                yield Bytes::from(data);
            }
            yield Bytes::from_static(b"]");
        }
        tx.commit().await.map_err(interrupted)?;
        drop(permit);
        yield Bytes::from_static(br#","journal_assets":["#);
        for await chunk in crate::journal_media::account_assets(ctx.storage, assets) {
            yield chunk?;
        }
        yield Bytes::from_static(b"]}");
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=lumina-export.json",
            ),
        ],
        body.into_body(),
    )
        .into_response())
}

pub async fn remove(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<Confirm>,
) -> Answer<OkResult> {
    auth::rate(&ctx, "confirm", &a.user_id.to_string()).await?;
    let mut tx = pool(&ctx).begin().await?;
    auth::confirm(&mut tx, a.user_id, v.password).await?;
    // Membership writes lock the project first. Check members in a fresh snapshot
    // after acquiring those locks, including invites accepted while we waited.
    let owned = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM projects WHERE owner_id=$1 ORDER BY id FOR UPDATE",
    )
    .bind(a.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let has_shared_projects: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM project_members WHERE project_id=ANY($1) AND user_id<>$2)",
    )
    .bind(&owned)
    .bind(a.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_shared_projects {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "owner_transfer_required",
            "Before deleting your account, transfer ownership of each shared project to another member or delete the project.",
        ));
    }
    sqlx::query("DELETE FROM projects WHERE id=ANY($1) AND owner_id=$2")
        .bind(&owned)
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM tasks WHERE created_by=$1 AND project_id IS NULL")
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM outbox WHERE recipient=(SELECT email FROM users WHERE id=$1)
         OR (template='verify' AND recipient IN (
             SELECT email FROM account_tokens WHERE user_id=$1 AND purpose='change_email'
         ) AND payload->>'account'=$1::uuid::text)",
    )
    .bind(a.user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM invitations WHERE email=(SELECT email FROM users WHERE id=$1)")
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "account.delete", a.user_id).await?;
    let key: Option<String> =
        sqlx::query_scalar("DELETE FROM users WHERE id=$1 RETURNING avatar_key")
            .bind(a.user_id)
            .fetch_one(&mut *tx)
            .await?;
    if let Some(key) = key {
        queue(&mut tx, "", "delete_avatar", json!({"key":key})).await?;
    }
    tx.commit().await?;
    Ok(ok())
}
