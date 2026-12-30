use super::*;
use lumina_domain::{default_presets, remaining, transition, valid_settings};

// Serialize starts, settings replacements, and transitions per user. The partial unique
// index additionally enforces one open timer if a worker or another caller races.
async fn prepare(db: &mut PgConnection, user: Uuid) -> ApiResult<(FocusSettings, DateTime<Utc>)> {
    sqlx::query("INSERT INTO focus_settings(user_id,presets) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(user)
        .bind(DbJson(default_presets()))
        .execute(&mut *db)
        .await?;
    let DbJson(settings) =
        sqlx::query_scalar("SELECT to_jsonb(s) FROM focus_settings s WHERE user_id=$1 FOR UPDATE")
            .bind(user)
            .fetch_one(&mut *db)
            .await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("UPDATE focus_sessions SET status='completed',completed_at=ends_at,ends_at=NULL,remaining_seconds=0,version=version+1
        WHERE user_id=$1 AND status='active' AND ends_at<=$2")
        .bind(user)
        .bind(now)
        .execute(db).await?;
    Ok((settings, now))
}

// A member can leave a project with an active timer and a private history.
// Filter the reference on every response, including retries.
macro_rules! visible_session {
    () => {
        "to_jsonb(f) || jsonb_build_object('task_id',(
            SELECT t.id FROM tasks t WHERE t.id=f.task_id AND (
                (t.project_id IS NULL AND t.created_by=f.user_id)
                OR EXISTS (
                    SELECT 1 FROM project_members m
                    WHERE m.project_id=t.project_id AND m.user_id=f.user_id
                )
            )
        ))"
    };
}

async fn snapshot(
    db: &mut PgConnection,
    user: Uuid,
    settings: FocusSettings,
    now: DateTime<Utc>,
) -> ApiResult<Json<Focus>> {
    let mut session = sqlx::query_scalar::<_, DbJson<FocusSession>>(concat!(
        "SELECT ",
        visible_session!(),
        " FROM focus_sessions f WHERE user_id=$1 AND status IN ('active','paused')"
    ))
    .bind(user)
    .fetch_optional(&mut *db)
    .await?
    .map(|r| r.0);
    if let Some(s) = &mut session
        && let Some(end) = &s.ends_at
    {
        s.remaining_seconds = remaining(stamp(end)?, now);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM focus_sessions WHERE user_id=$1 AND kind='work' AND status='completed'
        AND completed_at>coalesce((SELECT max(completed_at) FROM focus_sessions WHERE user_id=$1 AND status='completed' AND kind='long_break'),'-infinity')")
        .bind(user)
        .fetch_one(db).await?;
    Ok(Json(Focus {
        session,
        settings,
        server_time: now.to_rfc3339(),
        cycle: count.min(i32::MAX as i64) as i32,
    }))
}

pub(super) async fn current(State(ctx): State<AppContext>, actor: Actor) -> ApiResult<Json<Focus>> {
    let mut tx = pool(&ctx).begin().await?;
    let (settings, now) = prepare(&mut tx, actor.user_id).await?;
    let result = snapshot(&mut tx, actor.user_id, settings, now).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn settings(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(mut input): Json<FocusSettings>,
) -> ApiResult<Json<Focus>> {
    if !valid_settings(&input) {
        return Err(invalid(
            "Check the selected preset, durations and interval.",
        ));
    }
    let mut tx = pool(&ctx).begin().await?;
    let (settings, now) = prepare(&mut tx, actor.user_id).await?;
    version(settings.version, Some(input.version))?;
    input.version = sqlx::query_scalar("UPDATE focus_settings SET presets=$2,selected=$3,version=version+1 WHERE user_id=$1 RETURNING version")
        .bind(actor.user_id)
        .bind(DbJson(&input.presets))
        .bind(input.selected)
        .fetch_one(&mut *tx).await?;
    let result = snapshot(&mut tx, actor.user_id, input, now).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn start(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(input): Json<FocusStart>,
) -> ApiResult<Json<Focus>> {
    let key = uuid(&input.request_id)?;
    let task = input.task_id.as_deref().map(uuid).transpose()?;
    let mut tx = pool(&ctx).begin().await?;
    let (settings, now) = prepare(&mut tx, actor.user_id).await?;
    let preset = settings
        .presets
        .get(settings.selected as usize)
        .ok_or(invalid("Select a valid preset."))?;
    let seconds = match input.kind.as_str() {
        "work" => preset.work_seconds,
        "short_break" => preset.short_seconds,
        "long_break" => preset.long_seconds,
        _ => return Err(invalid("Unknown timer kind.")),
    };
    let existing = sqlx::query_as::<_, (Option<Uuid>, String)>(
        "SELECT task_id,kind FROM focus_sessions WHERE user_id=$1 AND request_id=$2",
    )
    .bind(actor.user_id)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((old_task, kind)) = existing {
        if old_task != task || kind != input.kind {
            return Err(CONFLICT);
        }
    } else {
        if let Some(id) = task {
            tasks::locked(&mut tx, actor.user_id, id).await?;
        }
        sqlx::query("INSERT INTO focus_sessions(id,user_id,task_id,request_id,kind,status,duration_seconds,remaining_seconds,started_at,ends_at)
            VALUES($1,$2,$3,$4,$5,'active',$6,$6,$7,$8)")
        .bind(Uuid::now_v7())
        .bind(actor.user_id)
        .bind(task)
        .bind(key)
        .bind(input.kind)
        .bind(seconds)
        .bind(now)
        .bind(now+chrono::Duration::seconds(i64::from(seconds)))
        .execute(&mut *tx).await?;
    }
    let result = snapshot(&mut tx, actor.user_id, settings, now).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn action(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<FocusAction>,
) -> ApiResult<Json<Focus>> {
    let mut tx = pool(&ctx).begin().await?;
    let (settings, now) = prepare(&mut tx, actor.user_id).await?;
    let (status, current_version, stored, end): (String, i64, i32, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status,version,remaining_seconds,ends_at FROM focus_sessions WHERE id=$1 AND user_id=$2 FOR UPDATE")
        .bind(id)
        .bind(actor.user_id)
        .fetch_one(&mut *tx).await?;
    let target = match input.action.as_str() {
        "pause" => "paused",
        "resume" => "active",
        "cancel" | "reset" => "cancelled",
        "complete" => "completed",
        "skip" => "skipped",
        _ => return Err(invalid("Unknown timer action.")),
    };
    if !(input.version > 0
        && input.version.checked_add(1) == Some(current_version)
        && status == target)
    {
        if current_version != input.version || transition(&status, &input.action).is_none() {
            // Persist any expiry discovered in prepare, even when rejecting a stale action.
            tx.commit().await?;
            return Err(CONFLICT);
        }
        let left = end.map_or(stored, |e| remaining(e, now));
        let deadline =
            (target == "active").then(|| now + chrono::Duration::seconds(i64::from(left)));
        sqlx::query("UPDATE focus_sessions SET status=$2,remaining_seconds=$3,ends_at=$4,
            completed_at=CASE WHEN $2 IN ('completed','skipped','cancelled') THEN $5::timestamptz END,version=version+1 WHERE id=$1")
        .bind(id)
        .bind(target)
        .bind(left)
        .bind(deadline)
        .bind(now)
        .execute(&mut *tx).await?;
    }
    let result = snapshot(&mut tx, actor.user_id, settings, now).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn history(
    State(ctx): State<AppContext>,
    actor: Actor,
    Query(params): Query<Page>,
) -> ApiResult<Json<FocusHistory>> {
    let mut tx = pool(&ctx).begin().await?;
    prepare(&mut tx, actor.user_id).await?;
    let rows = sqlx::query_scalar(concat!(
        "SELECT ",
        visible_session!(),
        " FROM focus_sessions f WHERE user_id=$1 AND status NOT IN ('active','paused')
        AND ($2::uuid IS NULL OR id<$2) ORDER BY id DESC LIMIT 51"
    ))
    .bind(actor.user_id)
    .bind(params.cursor)
    .fetch_all(&mut *tx)
    .await?;
    let (items, next_cursor) = page(rows, |s: &FocusSession| &s.id);
    tx.commit().await?;
    Ok(Json(FocusHistory { items, next_cursor }))
}
