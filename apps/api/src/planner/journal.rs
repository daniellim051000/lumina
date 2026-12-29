use super::*;

pub(super) fn check_tags(tags: &[String]) -> ApiResult<()> {
    if tags.iter().any(|s| s.contains('\0')) {
        return Err(invalid("Invalid tag."));
    }
    Ok(())
}

// Store Markdown source as text. Require HTML-looking markup to be escaped so
// importing the entry into a renderer that permits raw HTML stays predictable.
fn check_body(body: &str) -> ApiResult<()> {
    if body.is_empty() || body.contains('\0') || body.chars().count() > 100_000 {
        return Err(invalid("Write between 1 and 100000 characters."));
    }
    if body.split('<').skip(1).any(starts_html) {
        return Err(invalid("Use Markdown or escape literal HTML with &lt;."));
    }
    Ok(())
}

// A CommonMark autolink such as <https://example.test> or <me@example.test>
// has a colon or an at-sign after the prefix, unlike an HTML tag.
fn starts_html(tail: &str) -> bool {
    if tail.starts_with(['!', '?']) {
        return true;
    }
    let name = tail.strip_prefix('/').unwrap_or(tail).as_bytes();
    if !name.first().is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    name.iter()
        .find(|byte| !(byte.is_ascii_alphanumeric() || **byte == b'-'))
        .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'))
}

pub(super) async fn list(
    State(ctx): State<AppContext>,
    actor: Actor,
    Query(params): Query<Page>,
) -> ApiResult<Json<Entries>> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(e) FROM (
        SELECT id,body,tags,version,created_at,updated_at FROM entries
        WHERE user_id=$1 AND deleted_at IS NULL AND ($2::uuid IS NULL OR id<$2)
        AND (coalesce($3,'')='' OR to_tsvector('simple',body) @@ websearch_to_tsquery('simple',$3))
        ORDER BY id DESC LIMIT 51) e ORDER BY id DESC",
    )
    .bind(actor.user_id)
    .bind(params.cursor)
    .bind(params.q)
    .fetch_all(pool(&ctx))
    .await?;
    let (items, next_cursor) = page(rows, |e: &Entry| &e.id);
    Ok(Json(Entries { items, next_cursor }))
}

pub(super) async fn create(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(input): Json<EntryInput>,
) -> ApiResult<Json<Entry>> {
    check_body(&input.body)?;
    check_tags(&input.tags)?;
    let DbJson(row) = sqlx::query_scalar(
        "INSERT INTO entries(id,user_id,body,tags) VALUES($1,$2,$3,$4) RETURNING to_jsonb(entries)",
    )
    .bind(Uuid::now_v7())
    .bind(actor.user_id)
    .bind(input.body)
    .bind(input.tags)
    .fetch_one(pool(&ctx))
    .await?;
    Ok(Json(row))
}

async fn check_version(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    v: Option<i64>,
) -> ApiResult<()> {
    let (stored, upgraded) = sqlx::query_as::<_, (i64, bool)>(
        "SELECT version,document IS NOT NULL OR locked FROM entries
            WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_one(db)
    .await?;
    version(stored, v)?;
    if upgraded {
        return Err(CONFLICT);
    }
    Ok(())
}

pub(super) async fn edit(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<EntryInput>,
) -> ApiResult<Json<Entry>> {
    check_body(&input.body)?;
    check_tags(&input.tags)?;
    let mut tx = pool(&ctx).begin().await?;
    check_version(&mut tx, actor.user_id, id, input.version).await?;
    let DbJson(row) = sqlx::query_scalar("UPDATE entries SET body=$2,tags=$3,updated_at=now(),version=version+1 WHERE id=$1 AND user_id=$4 RETURNING to_jsonb(entries)")
        .bind(id)
        .bind(input.body)
        .bind(input.tags)
        .bind(actor.user_id)
        .fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(row))
}

pub(super) async fn delete(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> ApiResult<Json<OkResult>> {
    pages::trash(State(ctx), actor, Path(id), Query(v)).await
}

pub(super) async fn mood(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(input): Json<Mood>,
) -> ApiResult<Json<Mood>> {
    sqlx::query("INSERT INTO moods(user_id,date,score) VALUES($1,$2,$3) ON CONFLICT(user_id,date) DO UPDATE SET score=EXCLUDED.score")
        .bind(actor.user_id)
        .bind(date(&input.date)?)
        .bind(input.score)
        .execute(pool(&ctx)).await?;
    Ok(Json(input))
}

pub(super) async fn insights(
    State(ctx): State<AppContext>,
    actor: Actor,
) -> ApiResult<Json<Insights>> {
    // Use the deadline as the completion instant even if the worker has been offline.
    let rows = sqlx::query_scalar::<_,DbJson<DaySummary>>("WITH account AS (SELECT timezone,(now() AT TIME ZONE timezone)::date AS today FROM users WHERE id=$1),
        days AS (SELECT today-n AS date FROM account,generate_series(0,29) n),
        task_days AS (SELECT (completed_at AT TIME ZONE timezone)::date AS date,count(*) AS completed FROM tasks t,account
            WHERE completed_at>=((today-29)::timestamp AT TIME ZONE timezone) AND coalesce(assignee_id,created_by)=$1
            AND (project_id IS NULL OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id=t.project_id AND m.user_id=$1)) GROUP BY 1),
        finished AS (SELECT coalesce(completed_at,ends_at) AS ended,
            CASE WHEN status='active' THEN duration_seconds ELSE duration_seconds-remaining_seconds END AS seconds FROM focus_sessions
            WHERE user_id=$1 AND kind='work' AND (status='completed' OR status='active' AND ends_at<=now())),
        focus_days AS (SELECT (ended AT TIME ZONE timezone)::date AS date,sum(seconds) AS focus_seconds,count(*) AS sessions
            FROM finished,account WHERE ended>=((today-29)::timestamp AT TIME ZONE timezone) GROUP BY 1)
        SELECT jsonb_build_object('date',d.date,'completed',coalesce(t.completed,0),'focus_seconds',coalesce(f.focus_seconds,0),
            'sessions',coalesce(f.sessions,0),'mood',m.score)
        FROM days d LEFT JOIN task_days t USING(date) LEFT JOIN focus_days f USING(date) LEFT JOIN moods m ON m.user_id=$1 AND m.date=d.date ORDER BY d.date")
        .bind(actor.user_id)
        .fetch_all(pool(&ctx)).await?;
    Ok(Json(Insights {
        days: rows.into_iter().map(|r| r.0).collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_accepts_markdown_autolinks_and_rejects_markup() {
        assert!(check_body("Read <https://example.test> or email <me@example.test>.").is_ok());
        assert!(check_body("2 < 3 and a<b").is_ok());
        for markup in ["<a href='/'>link</a>", "</div>", "<!--comment-->", "<br/>"] {
            assert!(check_body(markup).is_err());
        }
    }
}
