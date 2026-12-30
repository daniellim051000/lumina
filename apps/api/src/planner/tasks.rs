use super::*;

// Both the page and single-row lookup use the same project boundary.
macro_rules! readable {
    () => {
        "((t.project_id IS NULL AND t.created_by=$1) OR EXISTS (
            SELECT 1 FROM project_members m WHERE m.project_id=t.project_id AND m.user_id=$1
        ))"
    };
}

// Shared rows can survive account deletion. The wire model requires a UUID.
macro_rules! task_json {
    () => {
        "to_jsonb(t) || jsonb_build_object(
            'created_by', coalesce(t.created_by,'00000000-0000-0000-0000-000000000000'::uuid),
            'created_at', to_char(t.created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
        )"
    };
}

pub(super) async fn list(
    State(ctx): State<AppContext>,
    actor: Actor,
    Query(params): Query<Page>,
) -> ApiResult<Json<Tasks>> {
    let rows = sqlx::query_scalar(concat!(
        "SELECT ",
        task_json!(),
        " FROM tasks t WHERE ",
        readable!(),
        " AND ($2::uuid IS NULL OR id<$2)
          AND (coalesce($3,'')='' OR to_tsvector('simple',title || ' ' || notes)
               @@ websearch_to_tsquery('simple',$3))
          ORDER BY id DESC LIMIT 51"
    ))
    .bind(actor.user_id)
    .bind(params.cursor)
    .bind(params.q)
    .fetch_all(pool(&ctx))
    .await?;
    let (items, next_cursor) = page(rows, |t: &Task| &t.id);
    Ok(Json(Tasks { items, next_cursor }))
}

// Hold the task and its membership through the caller's transaction. Scope cannot change.
pub(super) async fn locked(db: &mut PgConnection, user: Uuid, id: Uuid) -> ApiResult<Task> {
    let DbJson(task): DbJson<Task> = sqlx::query_scalar(concat!(
        "SELECT ",
        task_json!(),
        " FROM tasks t WHERE id=$2 AND ",
        readable!(),
        " FOR UPDATE"
    ))
    .bind(user)
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if let Some(project) = &task.project_id {
        member(db, uuid(project)?, user).await?;
    }
    Ok(task)
}

struct TaskFields {
    project: Option<Uuid>,
    assignee: Option<Uuid>,
    parent: Option<Uuid>,
    scheduled: Option<NaiveDate>,
    due: Option<NaiveDate>,
    reminder: Option<DateTime<Utc>>,
}
impl TaskFields {
    fn parse(input: &TaskInput) -> ApiResult<Self> {
        let fields = Self {
            project: input.project_id.as_deref().map(uuid).transpose()?,
            assignee: input.assignee_id.as_deref().map(uuid).transpose()?,
            parent: input.parent_id.as_deref().map(uuid).transpose()?,
            scheduled: input.scheduled_on.as_deref().map(date).transpose()?,
            due: input.due_on.as_deref().map(date).transpose()?,
            reminder: input.reminder_at.as_deref().map(stamp).transpose()?,
        };
        if input.title.trim().is_empty() {
            return Err(invalid("Enter a task title."));
        }
        if fields.assignee.is_some() && fields.project.is_none() {
            return Err(invalid("Assignment requires a project."));
        }
        if let (Some(start), Some(due)) = (fields.scheduled, fields.due)
            && start > due
        {
            return Err(invalid("The scheduled date cannot be after the due date."));
        }
        Ok(fields)
    }
}

pub(super) async fn create(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(input): Json<TaskInput>,
) -> ApiResult<Json<Task>> {
    let fields = TaskFields::parse(&input)?;
    let mut tx = pool(&ctx).begin().await?;
    if let Some(project) = fields.project {
        member(&mut tx, project, actor.user_id).await?;
    }
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tasks(id,created_by,title,notes,project_id,assignee_id,parent_id,labels,priority,scheduled_on,due_on,reminder_at,recurrence,completed,completed_at,in_progress)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,CASE WHEN $14 THEN now() END,$15)")
        .bind(id)
        .bind(actor.user_id)
        .bind(input.title)
        .bind(input.notes)
        .bind(fields.project)
        .bind(fields.assignee)
        .bind(fields.parent)
        .bind(input.labels)
        .bind(input.priority)
        .bind(fields.scheduled)
        .bind(fields.due)
        .bind(fields.reminder)
        .bind(input.recurrence)
        .bind(input.completed)
        .bind(!input.completed && input.in_progress.unwrap_or(false))
        .execute(&mut *tx).await?;
    if input.completed {
        next_occurrence(&mut tx, id, actor.user_id).await?;
    }
    let task = locked(&mut tx, actor.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(task))
}

// Transfer the schedule to a fresh open occurrence. Reopening and completing the old row
// cannot generate a second successor. Calendar arithmetic clamps month ends.
async fn next_occurrence(db: &mut PgConnection, id: Uuid, user: Uuid) -> ApiResult<()> {
    let inserted = sqlx::query("WITH source AS (
        SELECT t.*,u.timezone,
            CASE t.recurrence
              WHEN 'daily' THEN interval '1 day'
              WHEN 'weekly' THEN interval '7 days'
              WHEN 'monthly' THEN interval '1 month'
            END AS step
        FROM tasks t JOIN users u ON u.id=coalesce(t.assignee_id,t.created_by,$3) WHERE t.id=$1 AND recurrence<>'none')
        INSERT INTO tasks(id,created_by,project_id,assignee_id,parent_id,title,notes,labels,priority,scheduled_on,due_on,reminder_at,recurrence)
        SELECT $2,created_by,project_id,assignee_id,parent_id,title,notes,labels,priority,
        (CASE WHEN scheduled_on IS NULL AND due_on IS NULL THEN (now() AT TIME ZONE timezone)::date ELSE scheduled_on END + step)::date,
        (due_on+step)::date, ((reminder_at AT TIME ZONE timezone)+step) AT TIME ZONE timezone,recurrence FROM source")
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(user)
        .execute(&mut *db).await?;
    if inserted.rows_affected() > 0 {
        sqlx::query("UPDATE tasks SET recurrence='none' WHERE id=$1")
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(super) async fn edit(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<TaskInput>,
) -> ApiResult<Json<Task>> {
    let fields = TaskFields::parse(&input)?;
    let mut tx = pool(&ctx).begin().await?;
    let old = locked(&mut tx, actor.user_id, id).await?;
    version(old.version, input.version)?;
    if old.project_id.as_deref().map(uuid).transpose()? != fields.project {
        return Err(invalid("A task's project cannot change."));
    }
    sqlx::query("UPDATE tasks SET title=$2,notes=$3,assignee_id=$4,parent_id=$5,labels=$6,priority=$7,
        scheduled_on=$8,due_on=$9,reminder_at=$10,recurrence=$11,completed=$12,in_progress=$13,
        completed_at=CASE WHEN $12 THEN coalesce(completed_at,now()) END,version=version+1 WHERE id=$1")
        .bind(id)
        .bind(input.title)
        .bind(input.notes)
        .bind(fields.assignee)
        .bind(fields.parent)
        .bind(input.labels)
        .bind(input.priority)
        .bind(fields.scheduled)
        .bind(fields.due)
        .bind(fields.reminder)
        .bind(input.recurrence)
        .bind(input.completed)
        .bind(!input.completed && input.in_progress.or(old.in_progress).unwrap_or(false))
        .execute(&mut *tx).await?;
    if input.completed && !old.completed {
        next_occurrence(&mut tx, id, actor.user_id).await?;
    }
    let task = locked(&mut tx, actor.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(task))
}

pub(super) async fn delete(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> ApiResult<Json<OkResult>> {
    let mut tx = pool(&ctx).begin().await?;
    version(
        locked(&mut tx, actor.user_id, id).await?.version,
        Some(v.version),
    )?;
    sqlx::query("DELETE FROM tasks WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(OkResult { ok: true }))
}

pub(super) async fn bulk(
    State(ctx): State<AppContext>,
    actor: Actor,
    Json(input): Json<BulkTasks>,
) -> ApiResult<Json<OkResult>> {
    let mut tasks = input
        .tasks
        .into_iter()
        .map(|t| Ok((uuid(&t.id)?, t.version)))
        .collect::<ApiResult<Vec<_>>>()?;
    tasks.sort_unstable();
    if tasks.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(invalid("Duplicate task."));
    }
    let mut tx = pool(&ctx).begin().await?;
    for (id, v) in tasks {
        let old = locked(&mut tx, actor.user_id, id).await?;
        version(old.version, Some(v))?;
        if old.completed == input.completed {
            continue;
        }
        sqlx::query(
            "UPDATE tasks SET completed=$2,in_progress=false,
            completed_at=CASE WHEN $2 THEN now() END,version=version+1 WHERE id=$1",
        )
        .bind(id)
        .bind(input.completed)
        .execute(&mut *tx)
        .await?;
        if input.completed {
            next_occurrence(&mut tx, id, actor.user_id).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(OkResult { ok: true }))
}

macro_rules! comment_json {
    () => {
        "SELECT jsonb_build_object(
            'id',c.id, 'body',c.body, 'created_at',c.created_at,
            'author',jsonb_build_object(
                'id',coalesce(u.id,'00000000-0000-0000-0000-000000000000'::uuid),
                'name',coalesce(u.name,'Deleted member'),
                'avatar_url',CASE WHEN u.avatar_key IS NOT NULL THEN '/api/v1/avatars/'||u.id END
            )
         ) FROM comments c LEFT JOIN users u ON u.id=c.author_id "
    };
}

async fn shared_task(db: &mut PgConnection, actor: Actor, id: Uuid) -> ApiResult<()> {
    if locked(db, actor.user_id, id).await?.project_id.is_none() {
        return Err(invalid("Comments require a shared project task."));
    }
    Ok(())
}

pub(super) async fn comments(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Comments>> {
    let mut tx = pool(&ctx).begin().await?;
    shared_task(&mut tx, actor, id).await?;
    let rows = sqlx::query_scalar::<_, DbJson<Comment>>(concat!(
        comment_json!(),
        "WHERE c.task_id=$1 ORDER BY c.created_at,c.id"
    ))
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Comments {
        items: rows.into_iter().map(|r| r.0).collect(),
    }))
}

pub(super) async fn comment(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<TextInput>,
) -> ApiResult<Json<Comment>> {
    let mut tx = pool(&ctx).begin().await?;
    shared_task(&mut tx, actor, id).await?;
    if input.body.trim().is_empty() {
        return Err(invalid("Enter a comment."));
    }
    let key = Uuid::now_v7();
    sqlx::query("INSERT INTO comments(id,task_id,author_id,body) VALUES($1,$2,$3,$4)")
        .bind(key)
        .bind(id)
        .bind(actor.user_id)
        .bind(input.body)
        .execute(&mut *tx)
        .await?;
    let DbJson(row) = sqlx::query_scalar(concat!(comment_json!(), "WHERE c.id=$1"))
        .bind(key)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(row))
}
