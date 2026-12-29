use super::*;
use crate::access::NOT_FOUND;
use lumina_domain::journal::{self as domain, References};

mod history;
mod templates;

pub(super) fn routes() -> Router<AppContext> {
    Router::new()
        .route("/journal/pages", get(list))
        .route("/journal/pages/{id}", get(detail).put(save).delete(trash))
        .route("/journal/pages/{id}/restore", post(restore))
        .route("/journal/pages/{id}/purge", axum::routing::delete(purge))
        .route("/journal/pages/{id}/history", get(history::list))
        .route(
            "/journal/pages/{id}/history/{revision}",
            get(history::detail).post(history::restore),
        )
        .route("/journal/templates", get(templates::list))
        .route(
            "/journal/templates/{id}",
            put(templates::save).delete(templates::delete),
        )
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum View {
    #[default]
    All,
    Favorites,
    Trash,
}

#[derive(Deserialize)]
struct Timeline {
    cursor: Option<String>,
    q: Option<String>,
    #[serde(default)]
    view: View,
}

// Carry both sort keys so moving or purging the last row doesn't break pagination.
fn cursor(value: Option<&str>) -> ApiResult<(Option<DateTime<Utc>>, Option<Uuid>)> {
    let Some(value) = value else {
        return Ok((None, None));
    };
    let error = || invalid("Invalid cursor.");
    let (time, id) = value.split_once('.').ok_or_else(error)?;
    let time = time
        .parse()
        .ok()
        .and_then(DateTime::from_timestamp_micros)
        .ok_or_else(error)?;
    Ok((Some(time), Some(uuid(id)?)))
}

fn next_cursor<T>(
    rows: &mut Vec<DbJson<T>>,
    key: impl Fn(&T) -> (&str, &str),
) -> ApiResult<Option<String>> {
    if rows.len() <= 50 {
        return Ok(None);
    }
    rows.truncate(50);
    let (time, id) = key(&rows[49]);
    Ok(Some(format!("{}.{id}", stamp(time)?.timestamp_micros())))
}

async fn list(
    State(ctx): State<AppContext>,
    actor: Actor,
    Query(params): Query<Timeline>,
) -> ApiResult<Json<JournalSummaries>> {
    let (time, id) = cursor(params.cursor.as_deref())?;
    let q = params.q.as_deref().unwrap_or_default().trim();
    if q.contains('\0') {
        return Err(invalid("Invalid search."));
    }
    // Join runs within each block so a style change in the middle of a word
    // neither breaks search nor adds Markdown punctuation to the excerpt.
    let mut rows = sqlx::query_scalar::<_, DbJson<JournalSummary>>(
        "SELECT to_jsonb(s) FROM (
            SELECT id,coalesce(document->>'title','') AS title,document->>'icon' AS icon,
                left(CASE WHEN document IS NULL THEN body ELSE coalesce(plain,'') END,200) AS excerpt,
                tags,favorite,locked,created_at,updated_at,deleted_at,version
            FROM entries CROSS JOIN LATERAL (
                SELECT string_agg((SELECT string_agg(span->>'text','')
                    FROM jsonb_array_elements(content) span), ' ') AS plain
                FROM jsonb_path_query(document,'strict $.** ? (exists(@.content)).content') content
            ) text_content
            WHERE user_id=$1 AND (deleted_at IS NOT NULL)=$2
              AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days')
              AND (NOT $3 OR favorite)
              AND ($4::timestamptz IS NULL OR (created_at,id)<($4,$5))
              AND ($6='' OR strpos(lower(document->>'title'),lower($6))>0
                OR strpos(lower(body),lower($6))>0 OR strpos(lower(plain),lower($6))>0
                OR EXISTS (SELECT FROM unnest(tags) tag WHERE strpos(lower(tag),lower($6))>0))
            ORDER BY created_at DESC,id DESC LIMIT 51
         ) s ORDER BY created_at DESC,id DESC",
    )
    .bind(actor.user_id)
    .bind(matches!(params.view,View::Trash))
    .bind(matches!(params.view,View::Favorites))
    .bind(time)
    .bind(id)
    .bind(q)
    .fetch_all(pool(&ctx)).await?;
    let next_cursor = next_cursor(&mut rows, |r| (&r.created_at, &r.id))?;
    Ok(Json(JournalSummaries {
        items: rows.into_iter().map(|r| r.0).collect(),
        next_cursor,
    }))
}

// Caller holds the entry lock. Conversion is a storage migration, not an edit.
pub(super) async fn convert(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    body: &str,
) -> ApiResult<()> {
    let doc = domain::from_markdown(body);
    domain::validate(&doc).map_err(invalid)?;
    sqlx::query(
        "UPDATE entries SET original_markdown=coalesce(original_markdown,body),document=$3
                 WHERE user_id=$1 AND id=$2 AND document IS NULL",
    )
    .bind(user)
    .bind(id)
    .bind(DbJson(doc))
    .execute(db)
    .await?;
    Ok(())
}

// NO KEY UPDATE serializes writers while still allowing concurrent links from other pages.
async fn lock_active(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    expected: i64,
    allow_locked: bool,
) -> ApiResult<()> {
    let (actual, deleted, locked, legacy) = sqlx::query_as::<_, (i64, bool, bool, Option<String>)>(
        "SELECT version,deleted_at IS NOT NULL,locked,CASE WHEN document IS NULL THEN body END
         FROM entries WHERE user_id=$1 AND id=$2
           AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days')
         FOR NO KEY UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if actual != expected || deleted || (locked && !allow_locked) {
        return Err(CONFLICT);
    }
    if let Some(body) = legacy {
        convert(db, user, id, &body).await?;
    }
    Ok(())
}

// A purge must exclude new foreign keys before taking any asset locks.
async fn lock_trash(db: &mut PgConnection, user: Uuid, id: Uuid, expected: i64) -> ApiResult<()> {
    let (actual, trashed) = sqlx::query_as::<_, (i64, bool)>(
        "SELECT version,deleted_at IS NOT NULL FROM entries WHERE user_id=$1 AND id=$2
            AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days') FOR UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_one(db)
    .await?;
    if !trashed || actual != expected {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn read(db: &mut PgConnection, user: Uuid, id: Uuid) -> ApiResult<Json<JournalPage>> {
    let DbJson(page) = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM (
            SELECT id,document,tags,favorite,locked,version,created_at,updated_at,deleted_at,
                coalesce((SELECT jsonb_agg(jsonb_build_object(
                    'id',e.id,'title',coalesce(e.document->>'title',''),'icon',e.document->>'icon') ORDER BY e.id)
                    FROM journal_links l JOIN entries e ON e.user_id=l.user_id AND e.id=l.target_id
                    WHERE l.user_id=$1 AND l.source_id=$2 AND e.deleted_at IS NULL),'[]') AS links,
                coalesce((SELECT jsonb_agg(jsonb_build_object(
                    'id',e.id,'title',coalesce(e.document->>'title',''),'icon',e.document->>'icon') ORDER BY e.id)
                    FROM journal_links l JOIN entries e ON e.user_id=l.user_id AND e.id=l.source_id
                    WHERE l.user_id=$1 AND l.target_id=$2 AND e.deleted_at IS NULL),'[]') AS backlinks
            FROM entries WHERE user_id=$1 AND id=$2 AND (deleted_at IS NULL OR deleted_at>now()-interval '30 days')
        ) p",
    )
    .bind(user)
    .bind(id)
    .fetch_one(db).await?;
    Ok(Json(page))
}

async fn detail(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<JournalPage>> {
    let mut tx = pool(&ctx).begin().await?;
    let user = actor.user_id;
    if let Some(body) = sqlx::query_scalar::<_, String>(
        "SELECT body FROM entries
        WHERE user_id=$1 AND id=$2 AND document IS NULL FOR NO KEY UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    {
        convert(&mut tx, user, id, &body).await?;
    }
    let page = read(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(page)
}

fn validate(doc: &JournalDocument, tags: &[String]) -> ApiResult<References> {
    journal::check_tags(tags)?;
    domain::validate(doc).map_err(invalid)
}

// Never resolve an ID across owners. A previously authorized target may be in
// trash or have since been purged. Retain its inline text without a live link.
async fn authorize(
    db: &mut PgConnection,
    user: Uuid,
    mut refs: References,
    previous: Option<&JournalDocument>,
    from_revision: bool,
) -> ApiResult<Vec<Uuid>> {
    let old = previous
        .map(domain::validate)
        .transpose()
        .map_err(invalid)?
        .unwrap_or_default();
    let mut links = Vec::new();
    if !refs.links.is_empty() {
        let found = sqlx::query_as::<_, (Uuid, bool)>(
            "SELECT id,deleted_at IS NULL FROM entries
             WHERE user_id=$1 AND id=ANY($2) ORDER BY id FOR KEY SHARE",
        )
        .bind(user)
        .bind(Vec::from_iter(refs.links.iter().copied()))
        .fetch_all(&mut *db)
        .await?;
        for (id, active) in found {
            // Keep existing edges through trash so undo restores backlinks.
            links.push(id);
            if active {
                refs.links.remove(&id);
            }
        }
        if !from_revision && !refs.links.is_subset(&old.links) {
            return Err(NOT_FOUND);
        }
    }
    // Snapshots and the document trigger both touch assets. Acquire the union
    // in one order before either trigger runs, including when two pages swap covers.
    refs.assets.extend(old.assets);
    if !refs.assets.is_empty() {
        let assets = Vec::from_iter(refs.assets);
        let owned = sqlx::query(
            "SELECT id FROM journal_assets WHERE user_id=$1 AND id=ANY($2) ORDER BY id FOR UPDATE",
        )
        .bind(user)
        .bind(&assets)
        .fetch_all(db)
        .await?;
        if owned.len() != assets.len() {
            return Err(NOT_FOUND);
        }
    }
    Ok(links)
}

async fn index_links(db: &mut PgConnection, user: Uuid, id: Uuid, links: &[Uuid]) -> ApiResult<()> {
    sqlx::query(
        "DELETE FROM journal_links WHERE user_id=$1 AND source_id=$2 AND NOT (target_id=ANY($3))",
    )
    .bind(user)
    .bind(id)
    .bind(links)
    .execute(&mut *db)
    .await?;
    if !links.is_empty() {
        sqlx::query(
            "INSERT INTO journal_links(user_id,source_id,target_id)
            SELECT $1,$2,target FROM unnest($3::uuid[]) target ON CONFLICT DO NOTHING",
        )
        .bind(user)
        .bind(id)
        .bind(links)
        .execute(db)
        .await?;
    }
    Ok(())
}

// The row lock is held through snapshot, projection, link indexing and response.
async fn replace(
    db: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    input: &JournalWrite,
    restoring: bool,
) -> ApiResult<()> {
    let DbJson(old) = sqlx::query_scalar::<_, DbJson<JournalWrite>>(
        "SELECT to_jsonb(w) FROM (SELECT document,tags,favorite,locked,version FROM entries
            WHERE user_id=$1 AND id=$2) w",
    )
    .bind(user)
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    let refs = validate(&input.document, &input.tags)?;
    let changed = old.document != input.document;
    if old.document.schema_version != 1
        || (old.locked && (restoring || changed || old.tags != input.tags))
    {
        return Err(CONFLICT);
    }
    if !restoring && &old == input {
        return Ok(());
    }
    let links = if changed {
        authorize(db, user, refs, Some(&old.document), restoring).await?
    } else {
        Vec::new()
    };
    if changed || old.tags != input.tags || restoring {
        history::snapshot(db, user, id, restoring).await?;
    }
    if changed {
        sqlx::query(
            "UPDATE entries SET document=$3,body=$4,tags=$5,favorite=$6,locked=$7,
            version=version+1,updated_at=clock_timestamp() WHERE user_id=$1 AND id=$2",
        )
        .bind(user)
        .bind(id)
        .bind(DbJson(&input.document))
        .bind(domain::to_markdown(&input.document))
        .bind(&input.tags)
        .bind(input.favorite)
        .bind(input.locked)
        .execute(&mut *db)
        .await?;
        index_links(db, user, id, &links).await?;
    } else {
        // Avoid rewriting the document and firing its asset trigger for a star or lock.
        sqlx::query(
            "UPDATE entries SET tags=$3,favorite=$4,locked=$5,version=version+1,
            updated_at=clock_timestamp() WHERE user_id=$1 AND id=$2",
        )
        .bind(user)
        .bind(id)
        .bind(&input.tags)
        .bind(input.favorite)
        .bind(input.locked)
        .execute(db)
        .await?;
    }
    Ok(())
}

async fn save(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<JournalWrite>,
) -> ApiResult<Json<JournalPage>> {
    if id.is_nil() {
        return Err(invalid("Choose a page ID."));
    }
    let user = actor.user_id;
    let mut tx = pool(&ctx).begin().await?;
    if let Some(expected) = input.version {
        lock_active(&mut tx, user, id, expected, true).await?;
        replace(&mut tx, user, id, &input, false).await?;
    } else {
        let refs = validate(&input.document, &input.tags)?;
        let links = authorize(&mut tx, user, refs, None, false).await?;
        let result = sqlx::query(
            "INSERT INTO entries(user_id,id,document,body,tags,favorite,locked)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT (id) DO NOTHING",
        )
        .bind(user)
        .bind(id)
        .bind(DbJson(&input.document))
        .bind(domain::to_markdown(&input.document))
        .bind(&input.tags)
        .bind(input.favorite)
        .bind(input.locked)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            // A retried create can only observe its own identical initial version.
            let same = sqlx::query_scalar::<_, bool>(
                "SELECT version=1 AND deleted_at IS NULL AND document IS NOT DISTINCT FROM $3
                 AND tags=$4 AND favorite=$5 AND locked=$6 FROM entries WHERE user_id=$1 AND id=$2",
            )
            .bind(user)
            .bind(id)
            .bind(DbJson(&input.document))
            .bind(&input.tags)
            .bind(input.favorite)
            .bind(input.locked)
            .fetch_one(&mut *tx)
            .await?;
            if !same {
                return Err(CONFLICT);
            }
        } else {
            index_links(&mut tx, user, id, &links).await?;
        }
    }
    let result = read(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn trash(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> ApiResult<Json<OkResult>> {
    let user = actor.user_id;
    let mut tx = pool(&ctx).begin().await?;
    lock_active(&mut tx, user, id, v.version, false).await?;
    history::snapshot(&mut tx, user, id, true).await?;
    sqlx::query(
        "UPDATE entries SET deleted_at=now(),updated_at=now(),version=version+1
        WHERE user_id=$1 AND id=$2",
    )
    .bind(user)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(OkResult { ok: true }))
}

async fn restore(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(v): Json<Version>,
) -> ApiResult<Json<JournalPage>> {
    let user = actor.user_id;
    let mut tx = pool(&ctx).begin().await?;
    lock_trash(&mut tx, user, id, v.version).await?;
    history::snapshot(&mut tx, user, id, true).await?;
    sqlx::query(
        "UPDATE entries SET deleted_at=NULL,updated_at=now(),version=version+1
         WHERE user_id=$1 AND id=$2",
    )
    .bind(user)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let result = read(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(result)
}

async fn purge(
    State(ctx): State<AppContext>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(v): Query<Version>,
) -> ApiResult<Json<OkResult>> {
    let mut tx = pool(&ctx).begin().await?;
    lock_trash(&mut tx, actor.user_id, id, v.version).await?;
    remove(&mut tx, actor.user_id, id).await?;
    tx.commit().await?;
    Ok(Json(OkResult { ok: true }))
}

// Lock only assets attached to this page or its history. After cascading
// deletes, a fresh statement sees any concurrent copy committed before our lock.
pub(super) async fn remove(db: &mut PgConnection, user: Uuid, id: Uuid) -> ApiResult<()> {
    let assets = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM journal_assets WHERE user_id=$1 AND id IN (
        SELECT asset_id FROM journal_asset_refs WHERE user_id=$1 AND entry_id=$2
        UNION ALL SELECT r.asset_id FROM journal_asset_refs r JOIN journal_revisions v
          ON v.user_id=r.user_id AND v.id=r.revision_id WHERE v.user_id=$1 AND v.entry_id=$2
        ) ORDER BY id FOR UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    sqlx::query("DELETE FROM entries WHERE user_id=$1 AND id=$2 AND deleted_at IS NOT NULL")
        .bind(user)
        .bind(id)
        .execute(&mut *db)
        .await?;
    if !assets.is_empty() {
        sqlx::query(
            "DELETE FROM journal_assets a WHERE user_id=$1 AND id=ANY($2)
            AND orphaned_at IS NOT NULL AND NOT EXISTS (
              SELECT FROM journal_asset_refs r WHERE r.user_id=a.user_id AND r.asset_id=a.id)",
        )
        .bind(user)
        .bind(assets)
        .execute(db)
        .await?;
    }
    Ok(())
}
