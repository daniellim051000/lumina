use super::*;
const PROJECTS: &str = "
    SELECT to_jsonb(p) || jsonb_build_object('members', (
        SELECT jsonb_agg(jsonb_build_object(
            'id',u.id, 'name',u.name,
            'avatar_url',CASE WHEN avatar_key IS NOT NULL THEN '/api/v1/avatars/'||u.id END
        ) ORDER BY u.name,u.id)
        FROM users u JOIN project_members m ON m.user_id=u.id WHERE m.project_id=p.id
    ))
    FROM projects p JOIN project_members self ON self.project_id=p.id
    WHERE self.user_id=$1 AND ($2::uuid IS NULL OR p.id=$2)
    ORDER BY p.created_at,p.id";

async fn project(db: &mut PgConnection, user: Uuid, id: Uuid) -> ApiResult<Project> {
    Ok(sqlx::query_scalar::<_, DbJson<Project>>(PROJECTS)
        .bind(user)
        .bind(id)
        .fetch_one(db)
        .await?
        .0)
}

// A registration spends a slot permanently, even if its project is later deleted.
// A pending reservation stops counting when spent, expired, revoked or accepted.
async fn invites_left(db: &mut PgConnection, user: Uuid) -> ApiResult<i32> {
    let available = sqlx::query_scalar(
        "WITH spent AS (
            SELECT subject_id FROM audit_log WHERE actor_id=$1 AND action='invitation.admitted'
         ), reserved AS (
            SELECT id FROM invitations i
            WHERE inviter_id=$1 AND new_user AND accepted_at IS NULL AND revoked_at IS NULL
              AND expires_at>now() AND NOT EXISTS (SELECT FROM spent WHERE subject_id=i.id)
         )
         SELECT greatest(0,5-(SELECT count(*) FROM spent)-(SELECT count(*) FROM reserved))::int",
    )
    .bind(user)
    .fetch_one(db)
    .await?;
    Ok(available)
}

async fn owner(db: &mut PgConnection, actor: Uuid, id: Uuid) -> ApiResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT version FROM projects WHERE owner_id=$1 AND id=$2 FOR UPDATE")
            .bind(actor)
            .bind(id)
            .fetch_one(db)
            .await?,
    )
}

pub async fn list(a: Actor, State(ctx): State<AppContext>) -> Answer<Projects> {
    let mut db = pool(&ctx).acquire().await?;
    let items = sqlx::query_scalar::<_, DbJson<Project>>(PROJECTS)
        .bind(a.user_id)
        .bind(None::<Uuid>)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|x| x.0)
        .collect();
    Ok(Json(Projects {
        items,
        invites_left: invites_left(&mut db, a.user_id).await?,
    }))
}

pub async fn create(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<ProjectInput>,
) -> Answer<Project> {
    if v.version.is_some() {
        return Err(invalid("Omit version on creation."));
    }
    let mut tx = pool(&ctx).begin().await?;
    let id = new_id();
    sqlx::query("INSERT INTO projects(id,owner_id,name,color) VALUES ($1,$2,$3,$4)")
        .bind(id)
        .bind(a.user_id)
        .bind(v.name.trim())
        .bind(v.color)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO project_members VALUES ($1,$2)")
        .bind(id)
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "project.create", id).await?;
    let p = project(&mut tx, a.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

pub async fn update(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(v): Json<ProjectInput>,
) -> Answer<Project> {
    let mut tx = pool(&ctx).begin().await?;
    if Some(owner(&mut tx, a.user_id, id).await?) != v.version {
        return Err(CONFLICT);
    }
    sqlx::query("UPDATE projects SET name=$2,color=$3,version=version+1 WHERE id=$1")
        .bind(id)
        .bind(v.name.trim())
        .bind(v.color)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "project.update", id).await?;
    let p = project(&mut tx, a.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

pub async fn remove(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    if owner(&mut tx, a.user_id, id).await? != v.version {
        return Err(CONFLICT);
    }
    sqlx::query("DELETE FROM projects WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "project.delete", id).await?;
    tx.commit().await?;
    Ok(ok())
}

pub async fn kick(
    a: Actor,
    State(ctx): State<AppContext>,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    let owner: Uuid = sqlx::query_scalar(
        "SELECT owner_id FROM projects WHERE id=$1 AND EXISTS(SELECT FROM project_members
             WHERE project_id=$1 AND user_id=$2) FOR UPDATE",
    )
    .bind(id)
    .bind(a.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if owner == member || (a.user_id != owner && a.user_id != member) {
        return Err(NOT_FOUND);
    }
    sqlx::query("DELETE FROM project_members WHERE project_id=$1 AND user_id=$2 RETURNING user_id")
        .bind(id)
        .bind(member)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE invitations SET revoked_at=now() WHERE project_id=$1 AND email=(SELECT
             email FROM users WHERE id=$2) AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(member)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE projects SET version=version+1 WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "member.remove", member).await?;
    tx.commit().await?;
    Ok(ok())
}

pub async fn transfer(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(v): Json<MemberInput>,
) -> Answer<Project> {
    let member = Uuid::parse_str(&v.user_id).map_err(|_| invalid("Invalid member."))?;
    let mut tx = pool(&ctx).begin().await?;
    owner(&mut tx, a.user_id, id).await?;
    if member == a.user_id {
        return Err(invalid("Choose another project member."));
    }
    sqlx::query(
        "UPDATE projects SET owner_id=$2,version=version+1 WHERE id=$1 AND EXISTS(SELECT
             FROM project_members WHERE project_id=$1 AND user_id=$2) RETURNING id",
    )
    .bind(id)
    .bind(member)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE invitations SET revoked_at=now() WHERE project_id=$1 AND accepted_at
             IS NULL AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit(&mut tx, Some(a.user_id), "project.transfer", id).await?;
    let p = project(&mut tx, a.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

pub async fn invite(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Json(v): Json<EmailInput>,
) -> Answer<Invitation> {
    let addr = email(&v.email)?;
    auth::rate(&ctx, "invite", &a.user_id.to_string()).await?;
    // Serialize reservations per inviter, including invites to different projects.
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE")
        .bind(a.user_id)
        .fetch_one(&mut *tx)
        .await?;
    owner(&mut tx, a.user_id, id).await?;
    let existing = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email=$1")
        .bind(&addr)
        .fetch_optional(&mut *tx)
        .await?;
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM project_members WHERE project_id=$1 AND user_id=$2)
             OR EXISTS(SELECT FROM invitations WHERE project_id=$1 AND email=$3 AND revoked_at
             IS NULL AND accepted_at IS NULL AND expires_at>now())",
    )
    .bind(id)
    .bind(existing)
    .bind(&addr)
    .fetch_one(&mut *tx)
    .await?
    {
        return Err(CONFLICT);
    }
    if existing.is_none() && invites_left(&mut tx, a.user_id).await? == 0 {
        return Err(invalid("Invitation allowance used."));
    }
    let code = secret();
    let invite = new_id();
    let expires: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "INSERT INTO invitations(id,project_id,inviter_id,email,digest,new_user,expires_at)
             VALUES ($1,$2,$3,$4,$5,$6,now()+interval '7 days') RETURNING expires_at",
    )
    .bind(invite)
    .bind(id)
    .bind(a.user_id)
    .bind(&addr)
    .bind(digest(&code))
    .bind(existing.is_none())
    .fetch_one(&mut *tx)
    .await?;
    queue(&mut tx, &addr, "invite", json!({"code":code})).await?;
    audit(&mut tx, Some(a.user_id), "invitation.create", invite).await?;
    let name = sqlx::query_scalar("SELECT name FROM projects WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(Invitation {
        id: invite.to_string(),
        project_id: id.to_string(),
        project_name: name,
        email: addr,
        expires_at: expires.to_rfc3339(),
    }))
}

pub async fn invitations(a: Actor, State(ctx): State<AppContext>) -> Answer<Invitations> {
    let rows = sqlx::query_scalar::<_, DbJson<Invitation>>(
        "SELECT to_jsonb(r) FROM (SELECT i.id,i.project_id,p.name project_name,i.email,i.expires_at
             FROM invitations i JOIN projects p ON p.id=i.project_id WHERE (p.owner_id=$1
             OR i.email=(SELECT email FROM users WHERE id=$1)) AND accepted_at IS NULL AND
             revoked_at IS NULL AND expires_at>now() ORDER BY i.created_at)r",
    )
    .bind(a.user_id)
    .fetch_all(pool(&ctx))
    .await?;
    Ok(Json(Invitations {
        items: rows.into_iter().map(|x| x.0).collect(),
    }))
}

pub async fn accept(
    a: Actor,
    State(ctx): State<AppContext>,
    Json(v): Json<Code>,
) -> Answer<Project> {
    let mut tx = pool(&ctx).begin().await?;
    let addr: String = sqlx::query_scalar(
        "SELECT email FROM users WHERE id=$1 AND verified_at IS NOT NULL FOR SHARE",
    )
    .bind(a.user_id)
    .fetch_one(&mut *tx)
    .await?;
    let code = digest(&v.token);
    let id: Uuid = sqlx::query_scalar(
        "SELECT p.id FROM projects p JOIN invitations i ON i.project_id=p.id
         WHERE i.digest=$1 AND i.email=$2 FOR UPDATE OF p",
    )
    .bind(&code)
    .bind(&addr)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE invitations SET accepted_at=now()
         WHERE digest=$1 AND email=$2 AND expires_at>clock_timestamp()
           AND accepted_at IS NULL AND revoked_at IS NULL RETURNING id",
    )
    .bind(code)
    .bind(addr)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO project_members VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(a.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE projects SET version=version+1 WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit(&mut tx, Some(a.user_id), "invitation.accept", id).await?;
    let p = project(&mut tx, a.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

pub async fn revoke(
    a: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
) -> Answer<OkResult> {
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query(
        "UPDATE invitations i SET revoked_at=now() FROM projects p WHERE i.id=$1 AND
             p.id=i.project_id AND (p.owner_id=$2 OR i.email=(SELECT email FROM users WHERE
             id=$2)) AND accepted_at IS NULL AND revoked_at IS NULL RETURNING i.id",
    )
    .bind(id)
    .bind(a.user_id)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, Some(a.user_id), "invitation.revoke", id).await?;
    tx.commit().await?;
    Ok(ok())
}
