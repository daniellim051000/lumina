use super::*;

pub(super) async fn list(
    State(ctx): State<AppContext>,
    actor: Actor,
) -> ApiResult<Json<JournalTemplates>> {
    let mut items = domain::built_in_templates();
    let rows = sqlx::query_scalar::<_, DbJson<JournalTemplate>>(
        "SELECT to_jsonb(t) || jsonb_build_object('built_in',false)
        FROM journal_templates t WHERE user_id=$1 ORDER BY updated_at DESC,id DESC",
    )
    .bind(actor.user_id)
    .fetch_all(pool(&ctx))
    .await?;
    items.extend(rows.into_iter().map(|r| r.0));
    Ok(Json(JournalTemplates { items }))
}

fn private_id(id: Uuid) -> ApiResult<()> {
    if id.is_nil()
        || domain::built_in_templates()
            .iter()
            .any(|t| t.id == id.to_string())
    {
        return Err(NOT_FOUND);
    }
    Ok(())
}

pub(super) async fn save(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<JournalTemplateInput>,
) -> ApiResult<Json<JournalTemplate>> {
    private_id(id)?;
    let user = actor.user_id;
    let name = input.name.trim();
    if name.is_empty() || name.contains('\0') || name.chars().count() > 150 {
        return Err(invalid("Use a template name of 1 to 150 characters."));
    }
    let refs = validate(&input.document, &input.tags)?;
    let mut tx = pool(&ctx).begin().await?;
    let saved = if let Some(expected) = input.version {
        let (actual,DbJson(old))=sqlx::query_as::<_,(i64,DbJson<JournalDocument>)>(
            "SELECT version,document FROM journal_templates WHERE user_id=$1 AND id=$2 FOR NO KEY UPDATE")
            .bind(user).bind(id).fetch_one(&mut *tx).await?;
        if actual != expected || old.schema_version != 1 {
            return Err(CONFLICT);
        }
        authorize(&mut tx, user, refs, Some(&old), false).await?;
        sqlx::query_scalar("UPDATE journal_templates SET name=$3,document=$4,tags=$5,
            updated_at=clock_timestamp(),version=version+1 WHERE user_id=$1 AND id=$2 RETURNING version")
            .bind(user).bind(id).bind(name).bind(DbJson(&input.document)).bind(&input.tags)
            .fetch_one(&mut *tx).await?
    } else {
        authorize(&mut tx, user, refs, None, false).await?;
        let result = sqlx::query(
            "INSERT INTO journal_templates(user_id,id,name,document,tags)
            VALUES($1,$2,$3,$4,$5) ON CONFLICT (id) DO NOTHING",
        )
        .bind(user)
        .bind(id)
        .bind(name)
        .bind(DbJson(&input.document))
        .bind(&input.tags)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            let same = sqlx::query_scalar::<_, bool>(
                "SELECT version=1 AND name=$3 AND document=$4 AND tags=$5
                FROM journal_templates WHERE user_id=$1 AND id=$2",
            )
            .bind(user)
            .bind(id)
            .bind(name)
            .bind(DbJson(&input.document))
            .bind(&input.tags)
            .fetch_one(&mut *tx)
            .await?;
            if !same {
                return Err(CONFLICT);
            }
        }
        1
    };
    tx.commit().await?;
    Ok(Json(JournalTemplate {
        id: id.to_string(),
        name: name.into(),
        document: input.document,
        tags: input.tags,
        built_in: false,
        version: saved,
    }))
}

pub(super) async fn delete(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> ApiResult<Json<OkResult>> {
    private_id(id)?;
    let mut tx = pool(&ctx).begin().await?;
    let actual = sqlx::query_scalar(
        "SELECT version FROM journal_templates WHERE user_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(actor.user_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    version(actual, Some(v.version))?;
    sqlx::query("DELETE FROM journal_templates WHERE user_id=$1 AND id=$2")
        .bind(actor.user_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(OkResult { ok: true }))
}
