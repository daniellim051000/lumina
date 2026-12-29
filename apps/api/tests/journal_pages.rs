use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use loco_rs::{app::Hooks, boot::StartMode, environment::Environment};
use lumina_api::{App, access::digest};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

struct Api {
    app: Router,
    db: PgPool,
}
struct User {
    id: Uuid,
    token: String,
}
impl Api {
    async fn boot() -> Self {
        let cfg = App::load_config(&Environment::Test).await.unwrap();
        let boot = App::boot(StartMode::ServerOnly, &Environment::Test, cfg)
            .await
            .unwrap();
        Self {
            db: lumina_api::pool(&boot.app_context).clone(),
            app: boot.router.unwrap(),
        }
    }
    async fn user(&self) -> User {
        let id = Uuid::now_v7();
        let token = Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO users(id,email,password_hash,name,timezone) VALUES($1,$2,'test','Journal fixture','Asia/Kuala_Lumpur')")
            .bind(id).bind(format!("{id}@lumina.test")).execute(&self.db).await.unwrap();
        sqlx::query("INSERT INTO devices(id,user_id,digest,name,native,expires_at) VALUES($1,$2,$3,'Test',true,now()+interval '1 hour')")
            .bind(Uuid::now_v7()).bind(id).bind(digest(&token)).execute(&self.db).await.unwrap();
        User { id, token }
    }
    async fn request(
        &self,
        u: &User,
        method: &str,
        path: &str,
        body: Value,
    ) -> axum::response::Response {
        let r = Request::builder()
            .method(method)
            .uri(format!("/api/v1/journal{path}"))
            .header("authorization", format!("Bearer {}", u.token))
            .header("x-lumina", "1")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.app.clone().oneshot(r).await.unwrap()
    }
    async fn req(&self, u: &User, method: &str, path: &str, body: Value, status: u16) -> Value {
        let res = self.request(u, method, path, body).await;
        let got = res.status().as_u16();
        let bytes = to_bytes(res.into_body(), 4 * 1024 * 1024).await.unwrap();
        assert_eq!(
            got,
            status,
            "{method} {path}: {}",
            String::from_utf8_lossy(&bytes)
        );
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn get(&self, user: &User, path: &str) -> Value {
        self.req(user, "GET", path, Value::Null, 200).await
    }
    async fn asset(&self, u: &User) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO journal_assets(id,user_id,object_key,width,height) VALUES($1,$2,$3,1,1)",
        )
        .bind(id)
        .bind(u.id)
        .bind(format!("journal/{id}"))
        .execute(&self.db)
        .await
        .unwrap();
        id
    }
}
fn write(title: &str) -> Value {
    json!({"document":lumina_contracts::JournalDocument{title:title.into(),..Default::default()},
        "tags":["journal"],"favorite":false,"locked":false})
}

#[tokio::test]
async fn versions_retries_locks_and_owner_boundary() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let path = format!("/pages/{}", Uuid::now_v7());
    let mut w = write("Opening");
    let first = api.req(&a, "PUT", &path, w.clone(), 200).await;
    assert_eq!(first["version"], 1);
    assert_eq!(api.req(&a, "PUT", &path, w.clone(), 200).await, first);
    api.req(&a, "PUT", &path, write("Second"), 409).await;
    api.req(&b, "PUT", &path, w.clone(), 404).await;
    api.req(&b, "GET", &path, Value::Null, 404).await;
    api.req(&b, "GET", &format!("{path}/history"), Value::Null, 404)
        .await;
    api.req(&b, "DELETE", &format!("{path}?version=1"), Value::Null, 404)
        .await;
    w["version"] = json!(1);
    w["locked"] = json!(true);
    api.req(&b, "PUT", &path, w.clone(), 404).await;
    api.req(&a, "PUT", &path, w.clone(), 200).await;
    api.req(&a, "PUT", &path, w.clone(), 409).await;
    w["version"] = json!(2);
    w["favorite"] = json!(true);
    api.req(&a, "PUT", &path, w.clone(), 200).await;
    assert_eq!(
        api.get(&a, "/pages?view=favorites").await["items"][0]["version"],
        3
    );
    w["version"] = json!(3);
    w["locked"] = json!(false);
    let mut altered = w.clone();
    altered["document"]["title"] = json!("Overwrite");
    api.req(&a, "PUT", &path, altered, 409).await;
    api.req(&a, "DELETE", &format!("{path}?version=3"), Value::Null, 409)
        .await;
    api.req(&a, "PUT", &path, w.clone(), 200).await;
    w["version"] = json!(4);
    w["document"]["schema_version"] = json!(2);
    api.req(&a, "PUT", &path, w.clone(), 422).await;
    w["document"]["schema_version"] = json!(1);
    w["document"]["title"] = json!("Winner");
    let (one, two) = tokio::join!(
        api.request(&a, "PUT", &path, w.clone()),
        api.request(&a, "PUT", &path, w)
    );
    assert!(matches!(
        (one.status().as_u16(), two.status().as_u16()),
        (200, 409) | (409, 200)
    ));
    assert_eq!(api.get(&a, &path).await["version"], 5);
}

#[tokio::test]
async fn legacy_conversion_preserves_source_and_prevents_loss() {
    let api = Api::boot().await;
    let u = api.user().await;
    let raw = "# Early **morning**\n\n海風";
    let old = api
        .req(&u, "POST", "", json!({"body":raw,"tags":["day"]}), 200)
        .await;
    let id = old["id"].as_str().unwrap();
    let page = format!("/pages/{id}");
    let first = api.get(&u, &page).await;
    for key in ["id", "version", "tags", "created_at", "updated_at"] {
        assert_eq!(first[key], old[key]);
    }
    assert_eq!(first["document"]["blocks"][0]["kind"], "h1");
    assert_eq!(api.get(&u, &page).await, first);
    api.req(
        &u,
        "PUT",
        &format!("/{id}"),
        json!({"version":1,"body":"lost","tags":[]}),
        409,
    )
    .await;
    let mut w = write("Changed");
    w["version"] = json!(1);
    api.req(&u, "PUT", &page, w, 200).await;
    assert_eq!(api.get(&u, "").await["items"][0]["body"], "# Changed");
    let original: String =
        sqlx::query_scalar("SELECT original_markdown FROM entries WHERE user_id=$1")
            .bind(u.id)
            .fetch_one(&api.db)
            .await
            .unwrap();
    assert_eq!(original, raw);
}

#[tokio::test]
async fn revision_intervals_restore_and_trash_are_versioned() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let path = format!("/pages/{}", Uuid::now_v7());
    let history = format!("{path}/history");
    let mut w = write("First");
    api.req(&a, "PUT", &path, w.clone(), 200).await;
    for (version, title) in [(1, "Second"), (2, "Third")] {
        w["version"] = json!(version);
        w["document"]["title"] = json!(title);
        api.req(&a, "PUT", &path, w.clone(), 200).await;
    }
    let revisions = api.get(&a, &history).await;
    assert_eq!(revisions["items"].as_array().unwrap().len(), 1);
    let initial = &revisions["items"][0];
    assert_eq!(initial["version"], 1);
    let revision = format!("{history}/{}", initial["id"].as_str().unwrap());
    api.req(&b, "GET", &revision, Value::Null, 404).await;
    api.req(&b, "POST", &revision, json!({"version":3}), 404)
        .await;
    api.req(&a, "POST", &revision, json!({"version":1}), 409)
        .await;
    assert_eq!(api.get(&a, &revision).await["document"]["title"], "First");
    sqlx::query(
        "UPDATE journal_revisions SET created_at=now()-interval '6 minutes' WHERE user_id=$1",
    )
    .bind(a.id)
    .execute(&api.db)
    .await
    .unwrap();
    w["version"] = json!(3);
    w["document"]["title"] = json!("Fourth");
    api.req(&a, "PUT", &path, w, 200).await;
    assert_eq!(api.get(&a, &history).await["items"][0]["title"], "Third");
    let restored = api
        .req(&a, "POST", &revision, json!({"version":4}), 200)
        .await;
    assert_eq!(restored["document"]["title"], "First");
    assert_eq!(restored["version"], 5);
    assert_eq!(api.get(&a, &history).await["items"][0]["title"], "Fourth");
    api.req(
        &a,
        "DELETE",
        &format!("{path}/purge?version=5"),
        Value::Null,
        409,
    )
    .await;
    api.req(&a, "DELETE", &format!("{path}?version=4"), Value::Null, 409)
        .await;
    api.req(&a, "DELETE", &format!("{path}?version=5"), Value::Null, 200)
        .await;
    assert_eq!(api.get(&a, &history).await["items"][0]["version"], 5);
    assert_eq!(api.get(&a, "/pages").await["items"], json!([]));
    assert_eq!(api.get(&a, "").await["items"], json!([]));
    assert_eq!(
        api.get(&a, "/pages?view=trash").await["items"][0]["version"],
        6
    );
    assert_eq!(api.get(&b, "/pages?view=trash").await["items"], json!([]));
    let undo = format!("{path}/restore");
    api.req(&a, "POST", &undo, json!({"version":5}), 409).await;
    api.req(&b, "POST", &undo, json!({"version":6}), 404).await;
    api.req(&a, "POST", &revision, json!({"version":6}), 409)
        .await;
    api.req(
        &b,
        "DELETE",
        &format!("{path}/purge?version=6"),
        Value::Null,
        404,
    )
    .await;
    api.req(
        &a,
        "DELETE",
        &format!("{path}/purge?version=5"),
        Value::Null,
        409,
    )
    .await;
    let active = api.req(&a, "POST", &undo, json!({"version":6}), 200).await;
    assert_eq!(active["version"], 7);
    assert!(active["deleted_at"].is_null());
    assert_eq!(api.get(&a, &history).await["items"][0]["version"], 6);
}

#[tokio::test]
async fn links_are_live_private_and_survive_a_missing_target() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let target = Uuid::now_v7();
    let dest = format!("/pages/{target}");
    let path = format!("/pages/{}", Uuid::now_v7());
    let mut w = write("Links");
    w["document"]["blocks"] = json!([{"id":Uuid::now_v7(),"kind":"paragraph","content":[{"text":"Go","marks":[],"page_id":target}],"children":[]}]);
    let mut destination = write("Target");
    api.req(&a, "PUT", &dest, destination.clone(), 200).await;
    api.req(&b, "PUT", &path, w.clone(), 404).await;
    let linked = api.req(&a, "PUT", &path, w.clone(), 200).await;
    assert_eq!(linked["links"][0]["title"], "Target");
    assert_eq!(api.get(&a, &dest).await["backlinks"][0]["title"], "Links");
    destination["document"]["title"] = json!("Updated");
    destination["document"]["icon"] = json!("🌤️");
    destination["version"] = json!(1);
    api.req(&a, "PUT", &dest, destination, 200).await;
    let latest = api.get(&a, &path).await;
    assert_eq!(
        latest["links"][0],
        json!({"id":target,"title":"Updated","icon":"🌤️"})
    );
    w["version"] = json!(1);
    let mut foreign = w.clone();
    let other = Uuid::now_v7();
    api.req(&b, "PUT", &format!("/pages/{other}"), write("Private"), 200)
        .await;
    foreign["document"]["blocks"][0]["content"][0]["page_id"] = json!(other);
    api.req(&a, "PUT", &path, foreign, 404).await;
    assert_eq!(api.get(&a, &path).await, latest);
    assert_eq!(
        api.get(&b, &format!("/pages/{other}")).await["backlinks"],
        json!([])
    );
    api.req(&a, "DELETE", &format!("{dest}?version=2"), Value::Null, 200)
        .await;
    assert_eq!(api.get(&a, &path).await["links"], json!([]));
    w["document"]["title"] = json!("Still editable");
    api.req(&a, "PUT", &path, w.clone(), 200).await;
    api.req(
        &a,
        "POST",
        &format!("{dest}/restore"),
        json!({"version":3}),
        200,
    )
    .await;
    assert_eq!(
        api.get(&a, &dest).await["backlinks"][0]["title"],
        "Still editable"
    );
    api.req(&a, "DELETE", &format!("{dest}?version=4"), Value::Null, 200)
        .await;
    api.req(
        &a,
        "DELETE",
        &format!("{dest}/purge?version=5"),
        Value::Null,
        200,
    )
    .await;
    w["version"] = json!(2);
    w["document"]["title"] = json!("Dangling");
    let saved = api.req(&a, "PUT", &path, w, 200).await;
    assert_eq!(saved["links"], json!([]));
    assert_eq!(
        saved["document"]["blocks"][0]["content"][0]["page_id"],
        json!(target)
    );
}

#[tokio::test]
async fn templates_and_purge_respect_shared_and_history_only_images() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let items = api.get(&a, "/templates").await["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 6);
    let builtin = format!("/templates/{}", items[0]["id"].as_str().unwrap());
    let template = format!("/templates/{}", Uuid::now_v7());
    let page = format!("/pages/{}", Uuid::now_v7());
    let historical = api.asset(&a).await;
    let shared = api.asset(&a).await;
    let direct = api.asset(&a).await;
    let unrelated = api.asset(&a).await;
    let mut w = write("Images");
    w["document"]["cover_id"] = json!(historical);
    api.req(&b, "PUT", &page, w.clone(), 404).await;
    api.req(&a, "PUT", &page, w.clone(), 200).await;
    w["document"]["cover_id"] = json!(shared);
    let mut t = json!({"name":"Sample","document":w["document"],"tags":[]});
    api.req(&a, "PUT", &builtin, t.clone(), 404).await;
    api.req(
        &a,
        "DELETE",
        &format!("{builtin}?version=1"),
        Value::Null,
        404,
    )
    .await;
    api.req(&b, "PUT", &template, t.clone(), 404).await;
    api.req(&a, "PUT", &template, t.clone(), 200).await;
    assert_eq!(
        api.get(&a, "/templates").await["items"][6]["name"],
        "Sample"
    );
    assert_eq!(api.get(&b, "/templates").await["items"], items);
    t["version"] = json!(1);
    t["name"] = json!("Changed");
    api.req(&b, "PUT", &template, t.clone(), 404).await;
    api.req(&a, "PUT", &template, t.clone(), 200).await;
    api.req(&a, "PUT", &template, t, 409).await;
    w["version"] = json!(1);
    w["document"]["blocks"] =
        json!([{"id":Uuid::now_v7(),"kind":"image","asset_id":direct,"content":[],"children":[]}]);
    api.req(&a, "PUT", &page, w, 200).await;
    api.req(&a, "DELETE", &format!("{page}?version=2"), Value::Null, 200)
        .await;
    api.req(
        &a,
        "DELETE",
        &format!("{page}/purge?version=3"),
        Value::Null,
        200,
    )
    .await;
    api.req(&a, "GET", &page, Value::Null, 404).await;
    let left: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM journal_assets WHERE user_id=$1 ORDER BY id")
            .bind(a.id)
            .fetch_all(&api.db)
            .await
            .unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.contains(&shared) && left.contains(&unrelated));
    for id in [direct, historical] {
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM outbox WHERE template='delete_journal_asset' AND payload->>'key'=$1")
            .bind(format!("journal/{id}")).fetch_one(&api.db).await.unwrap();
        assert_eq!(count, 1);
    }
    api.req(
        &b,
        "DELETE",
        &format!("{template}?version=2"),
        Value::Null,
        404,
    )
    .await;
    api.req(
        &a,
        "DELETE",
        &format!("{template}?version=1"),
        Value::Null,
        409,
    )
    .await;
    api.req(
        &a,
        "DELETE",
        &format!("{template}?version=2"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(api.get(&a, "/templates").await["items"], items);
}

#[tokio::test]
async fn summaries_and_history_use_stable_created_at_keysets() {
    let api = Api::boot().await;
    let user = api.user().await;
    let other = api.user().await;
    let id = Uuid::now_v7();
    let page = format!("/pages/{id}");
    let mut w = write("Willow");
    w["document"]["blocks"] = json!([{"id":Uuid::now_v7(),"kind":"paragraph","content":[{"text":"Rain","marks":[]},{"text":"fall","marks":["bold"]}],"children":[]}]);
    w["tags"] = json!(["100%", "Palm"]);
    api.req(&user, "PUT", &page, w, 200).await;
    // All 51 older entries share a timestamp, regardless of their random IDs.
    sqlx::query(
        "INSERT INTO entries(id,user_id,body,document,created_at)
        SELECT gen_random_uuid(),$1,'Earlier',$2,now()-interval '1 day' FROM generate_series(1,51)",
    )
    .bind(user.id)
    .bind(write("Earlier")["document"].clone())
    .execute(&api.db)
    .await
    .unwrap();
    for q in ["wIlLow", "rainfall", "PALM", "%25"] {
        let search = format!("/pages?q={q}");
        let found = api.get(&user, &search).await;
        assert_eq!(found["items"].as_array().unwrap().len(), 1);
        assert_eq!(found["items"][0]["id"], json!(id));
        assert_eq!(found["items"][0]["excerpt"], "Rainfall");
        assert_eq!(api.get(&other, &search).await["items"], json!([]));
    }
    let first = api.get(&user, "/pages").await;
    let items = first["items"].as_array().unwrap();
    assert_eq!(items.len(), 50);
    assert_eq!(items[0]["id"], json!(id));
    assert!(
        items
            .iter()
            .all(|s| s.get("document").is_none() && s.get("body").is_none())
    );
    let cursor = first["next_cursor"].as_str().unwrap();
    api.req(
        &user,
        "PUT",
        &format!("/pages/{}", Uuid::now_v7()),
        write("Newer"),
        200,
    )
    .await;
    let second = api.get(&user, &format!("/pages?cursor={cursor}")).await;
    assert_eq!(second["items"].as_array().unwrap().len(), 2);
    assert!(second["next_cursor"].is_null());
    assert!(items[49]["id"].as_str() > second["items"][0]["id"].as_str());
    sqlx::query(
        "INSERT INTO journal_revisions(id,user_id,entry_id,document,tags,version,favorite,locked)
        SELECT gen_random_uuid(),user_id,id,document,tags,n,favorite,locked
        FROM entries,generate_series(1,51) n WHERE user_id=$1 AND id=$2",
    )
    .bind(user.id)
    .bind(id)
    .execute(&api.db)
    .await
    .unwrap();
    let history = format!("{page}/history");
    let first = api.get(&user, &history).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 50);
    let cursor = first["next_cursor"].as_str().unwrap();
    let last = api.get(&user, &format!("{history}?cursor={cursor}")).await;
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert!(last["next_cursor"].is_null());
    assert!(first["items"][49]["id"].as_str() > last["items"][0]["id"].as_str());
}

#[tokio::test]
async fn maintenance_backfills_late_writes_and_expires_trash_and_history() {
    use lumina_api::planner::maintain_journal;
    let api = Api::boot().await;
    let user = api.user().await;
    let db = &api.db;
    let id = Uuid::now_v7();
    let page = format!("/pages/{id}");
    let asset = api.asset(&user).await;
    let mut w = write("Old");
    w["document"]["cover_id"] = json!(asset);
    api.req(&user, "PUT", &page, w, 200).await;
    api.req(
        &user,
        "DELETE",
        &format!("{page}?version=1"),
        Value::Null,
        200,
    )
    .await;
    sqlx::query("UPDATE entries SET deleted_at=now()-interval '31 days' WHERE id=$1")
        .bind(id)
        .execute(db)
        .await
        .unwrap();
    api.req(
        &user,
        "POST",
        &format!("{page}/restore"),
        json!({"version":2}),
        404,
    )
    .await;

    let active = format!("/pages/{}", Uuid::now_v7());
    api.req(&user, "PUT", &active, write("Before"), 200).await;
    let mut w = write("After");
    w["version"] = json!(1);
    api.req(&user, "PUT", &active, w, 200).await;
    sqlx::query(
        "UPDATE journal_revisions SET created_at=now()-interval '31 days' WHERE user_id=$1",
    )
    .bind(user.id)
    .execute(db)
    .await
    .unwrap();
    assert_eq!(
        api.get(&user, &format!("{active}/history")).await["items"],
        json!([])
    );
    maintain_journal(db).await.unwrap();
    let cleaned: bool = sqlx::query_scalar(
        "SELECT
        NOT EXISTS(SELECT FROM journal_revisions WHERE user_id=$1)
        AND NOT EXISTS(SELECT FROM entries WHERE user_id=$1 AND deleted_at IS NOT NULL)
        AND NOT EXISTS(SELECT FROM journal_assets WHERE user_id=$1)",
    )
    .bind(user.id)
    .fetch_one(db)
    .await
    .unwrap();
    assert!(cleaned);
    let legacy = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO entries(id,user_id,body,tags,created_at,updated_at,version)
        VALUES($1,$2,'**Late**',ARRAY['first'],'2025-12-01','2025-12-02',7)",
    )
    .bind(legacy)
    .bind(user.id)
    .execute(db)
    .await
    .unwrap();
    let (first, second) = tokio::join!(maintain_journal(db), maintain_journal(db));
    first.unwrap();
    second.unwrap();
    let converted = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(e) FROM entries e WHERE id=$1
        AND user_id=$2 AND original_markdown=body AND body='**Late**' AND tags=ARRAY['first']
        AND version=7 AND created_at='2025-12-01' AND updated_at='2025-12-02'",
    )
    .bind(legacy)
    .bind(user.id)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(
        converted["document"]["blocks"][0]["content"][0]["marks"],
        json!(["bold"])
    );
    maintain_journal(db).await.unwrap();
    assert_eq!(
        api.get(&user, &format!("/pages/{legacy}")).await["document"],
        converted["document"]
    );
}

#[tokio::test]
async fn concurrent_cover_swaps_preserve_both_snapshots() {
    let api = Api::boot().await;
    let user = api.user().await;
    let left = format!("/pages/{}", Uuid::now_v7());
    let right = format!("/pages/{}", Uuid::now_v7());
    let first = api.asset(&user).await;
    let second = api.asset(&user).await;
    let mut a = write("A");
    let mut b = write("B");
    a["document"]["cover_id"] = json!(first);
    b["document"]["cover_id"] = json!(second);
    api.req(&user, "PUT", &left, a.clone(), 200).await;
    api.req(&user, "PUT", &right, b.clone(), 200).await;
    a["version"] = json!(1);
    b["version"] = json!(1);
    a["document"]["cover_id"] = json!(second);
    b["document"]["cover_id"] = json!(first);
    let (l, r) = tokio::join!(
        api.req(&user, "PUT", &left, a, 200),
        api.req(&user, "PUT", &right, b, 200)
    );
    assert_eq!(l["document"]["cover_id"], json!(second));
    assert_eq!(r["document"]["cover_id"], json!(first));
    for (page, cover) in [(left, first), (right, second)] {
        let history = format!("{page}/history");
        let revisions = api.get(&user, &history).await;
        let revision = format!(
            "{history}/{}",
            revisions["items"][0]["id"].as_str().unwrap()
        );
        assert_eq!(
            api.get(&user, &revision).await["document"]["cover_id"],
            json!(cover)
        );
    }
    let counts: Vec<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM journal_asset_refs WHERE user_id=$1 GROUP BY asset_id",
    )
    .bind(user.id)
    .fetch_all(&api.db)
    .await
    .unwrap();
    assert_eq!(counts, [2, 2]);
}
