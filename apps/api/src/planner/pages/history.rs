use super::*;

pub(super) async fn snapshot(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    force: bool,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO journal_revisions(id,user_id,entry_id,document,tags,version,favorite,locked)
        SELECT $3,user_id,id,document,tags,version,favorite,locked FROM entries
        WHERE user_id=$1 AND id=$2 AND ($4 OR NOT EXISTS (
            SELECT FROM journal_revisions WHERE user_id=$1 AND entry_id=$2
                AND created_at>now()-interval '5 minutes'))
        ON CONFLICT (entry_id,version) DO NOTHING",
    )
    .bind(user)
    .bind(id)
    .bind(Uuid::now_v7())
    .bind(force)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn list(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(params): Query<Timeline>,
) -> ApiResult<Json<JournalHistory>> {
    let (time, key) = cursor(params.cursor.as_deref())?;
    sqlx::query(
        "SELECT 1 FROM entries WHERE user_id=$1 AND id=$2
        AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days')",
    )
    .bind(actor.user_id)
    .bind(id)
    .fetch_one(pool(&ctx))
    .await?;
    let mut rows = sqlx::query_scalar::<_, DbJson<JournalRevision>>(
        "SELECT to_jsonb(r) FROM (
        SELECT id,version,created_at,document->>'title' AS title FROM journal_revisions
        WHERE user_id=$1 AND entry_id=$2 AND created_at>now()-interval '30 days'
        AND ($3::timestamptz IS NULL OR (created_at,id)<($3,$4))
        ORDER BY created_at DESC,id DESC LIMIT 51) r ORDER BY created_at DESC,id DESC",
    )
    .bind(actor.user_id)
    .bind(id)
    .bind(time)
    .bind(key)
    .fetch_all(pool(&ctx))
    .await?;
    let next_cursor = next_cursor(&mut rows, |r| (&r.created_at, &r.id))?;
    Ok(Json(JournalHistory {
        items: rows.into_iter().map(|r| r.0).collect(),
        next_cursor,
    }))
}

async fn revision(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    key: Uuid,
) -> ApiResult<JournalWrite> {
    let DbJson(write) = sqlx::query_scalar(
        "SELECT to_jsonb(r) FROM (
        SELECT document,tags,favorite,locked,version FROM journal_revisions
        WHERE user_id=$1 AND entry_id=$2 AND id=$3 AND created_at>now()-interval '30 days'
        AND EXISTS (SELECT FROM entries WHERE user_id=$1 AND id=$2
            AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days'))) r",
    )
    .bind(user)
    .bind(id)
    .bind(key)
    .fetch_one(db)
    .await?;
    Ok(write)
}

pub(super) async fn detail(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path((id, key)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<JournalWrite>> {
    let mut db = pool(&ctx).acquire().await?;
    Ok(Json(revision(&mut db, actor.user_id, id, key).await?))
}

pub(super) async fn restore(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path((id, key)): Path<(Uuid, Uuid)>,
    Json(v): Json<Version>,
) -> ApiResult<Json<JournalPage>> {
    let user = actor.user_id;
    let mut tx = pool(&ctx).begin().await?;
    lock_active(&mut tx, user, id, v.version, false).await?;
    let write = revision(&mut tx, user, id, key).await?;
    replace(&mut tx, user, id, &write, true).await?;
    let page = read(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(page)
}
