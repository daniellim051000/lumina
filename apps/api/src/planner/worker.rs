use super::*;

/// Claims are committed with the outbox insert so crashes leave a due task retriable.
/// The audit event survives payload redaction by the mailer. Keep the reminder itself
/// on the task so the next recurring occurrence retains its local reminder time.
pub async fn sweep(db: &PgPool) -> ApiResult<()> {
    sqlx::query(
        "WITH due AS (
             SELECT id FROM focus_sessions WHERE status='active' AND ends_at<=now()
             ORDER BY ends_at LIMIT 256 FOR UPDATE SKIP LOCKED
         )
         UPDATE focus_sessions f
         SET status='completed', remaining_seconds=0, completed_at=ends_at, ends_at=NULL, version=version+1
         FROM due WHERE f.id=due.id",
    )
    .execute(db)
    .await?;

    let mut tx = db.begin().await?;
    let tasks = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(
        "SELECT id, coalesce(assignee_id,created_by), project_id
         FROM tasks t
         WHERE NOT completed AND reminder_at<=now() AND coalesce(assignee_id,created_by) IS NOT NULL
           AND NOT EXISTS (
               SELECT 1 FROM audit_log l WHERE l.subject_id=t.id AND l.action='reminder_queued'
                 AND l.actor_id=coalesce(t.assignee_id,t.created_by) AND l.created_at>=t.reminder_at
           )
           AND (project_id IS NULL OR EXISTS (
               SELECT 1 FROM project_members m WHERE m.project_id=t.project_id
                 AND m.user_id=coalesce(t.assignee_id,t.created_by)
           ))
         ORDER BY reminder_at,id LIMIT 100 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (task, user, project) in tasks {
        if let Some(project) = project {
            let membership = sqlx::query(
                "SELECT 1 FROM project_members WHERE project_id=$1 AND user_id=$2 FOR KEY SHARE SKIP LOCKED",
            )
            .bind(project)
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;
            if membership.is_none() {
                continue;
            }
        }

        // A competing sweep can commit after our first statement's snapshot but
        // before it locks the task. Recheck the claim under a fresh snapshot.
        sqlx::query(
            "WITH claimed AS (
                 INSERT INTO audit_log(id,actor_id,action,subject_id)
                 SELECT $1,$2,'reminder_queued',t.id FROM tasks t WHERE t.id=$3
                   AND NOT EXISTS (
                       SELECT 1 FROM audit_log l WHERE l.subject_id=t.id AND l.action='reminder_queued'
                         AND l.actor_id=$2 AND l.created_at>=t.reminder_at
                   )
                 RETURNING id,actor_id,subject_id
             )
             INSERT INTO outbox(id,recipient,template,payload)
             SELECT c.id,u.email,'reminder',jsonb_build_object('task_id',c.subject_id)
             FROM claimed c JOIN users u ON u.id=c.actor_id",
        )
        .bind(Uuid::now_v7())
        .bind(user)
        .bind(task)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
