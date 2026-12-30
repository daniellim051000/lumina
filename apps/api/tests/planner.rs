use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use loco_rs::{app::Hooks, boot::StartMode, environment::Environment};
use lumina_api::{App, access::digest};
use lumina_contracts::{Entries, Focus, FocusHistory, Insights, Tasks};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

// Sweeps claim due rows globally, including fixtures created by other tests.
static SWEEP_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
        sqlx::query("INSERT INTO users(id,email,password_hash,name,timezone) VALUES($1,$2,'test','Planner fixture','Asia/Kuala_Lumpur')")
            .bind(id).bind(format!("{id}@lumina.test")).execute(&self.db).await.unwrap();
        sqlx::query("INSERT INTO devices(id,user_id,digest,name,native,expires_at) VALUES($1,$2,$3,'Test',true,now()+interval '1 hour')")
            .bind(Uuid::now_v7()).bind(id).bind(digest(&token)).execute(&self.db).await.unwrap();
        User { id, token }
    }
    async fn req(&self, u: &User, method: &str, path: &str, body: Value, status: u16) -> Value {
        let (got, result) = self.send(u, method, path, body).await;
        assert_eq!(got, status, "{method} {path}: {result}");
        result
    }
    async fn send(&self, u: &User, method: &str, path: &str, body: Value) -> (u16, Value) {
        let r = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header("authorization", format!("Bearer {}", u.token))
            .header("x-lumina", "1")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(r).await.unwrap();
        let got = res.status().as_u16();
        let bytes = to_bytes(res.into_body(), 4 * 1024 * 1024).await.unwrap();
        (got, serde_json::from_slice(&bytes).unwrap())
    }
    async fn project(&self, a: &User, b: &User) -> Uuid {
        let mut tx = self.db.begin().await.unwrap();
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO projects(id,owner_id,name) VALUES($1,$2,'Test project')")
            .bind(id)
            .bind(a.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO project_members VALUES($1,$2),($1,$3)")
            .bind(id)
            .bind(a.id)
            .bind(b.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }
}
fn task() -> Value {
    json!({"title":"Read","notes":"Glossary","completed":false,"labels":["home"],"priority":1,"recurrence":"none"})
}

#[tokio::test]
async fn task_progress_upgrade_preserves_legacy_rows_and_reverses() {
    use migration::{Migrator, MigratorTrait};
    use sea_orm::{ConnectionTrait, Database, TransactionTrait};

    let cfg = App::load_config(&Environment::Test).await.unwrap();
    let db = Database::connect(cfg.database.uri).await.unwrap();
    // Exercise the actual migrator without changing the schema used by other tests.
    let tx = db.begin().await.unwrap();
    let schema = format!("progress_{}", Uuid::now_v7().simple());
    tx.execute_unprepared(&format!(
        "CREATE SCHEMA {schema}; SET LOCAL search_path TO {schema}"
    ))
    .await
    .unwrap();
    Migrator::up(&tx, Some(3)).await.unwrap();
    tx.execute_unprepared(
        "INSERT INTO users(id,email,password_hash,name) VALUES(gen_random_uuid(),'legacy@lumina.test','test','Legacy');
         INSERT INTO tasks(id,title,created_by,completed,completed_at,version)
         SELECT gen_random_uuid(),'Legacy',id,done,CASE WHEN done THEN now() END,7
         FROM users CROSS JOIN (VALUES(true),(false)) AS states(done);
         CREATE TABLE originals AS SELECT id,to_jsonb(t) AS data FROM tasks t;"
    ).await.unwrap();
    Migrator::up(&tx, Some(1)).await.unwrap();
    tx.execute_unprepared(
        "DO $$ BEGIN
            IF (SELECT count(*) FROM tasks t JOIN originals o USING(id)
                WHERE t.in_progress IS FALSE AND to_jsonb(t)-'in_progress'=o.data) <> 2 THEN
                RAISE EXCEPTION 'Upgrade changed legacy task data';
            END IF;
            UPDATE tasks SET in_progress=true WHERE NOT completed;
            BEGIN
                UPDATE tasks SET in_progress=true WHERE completed;
                RAISE EXCEPTION 'Accepted conflicting task states';
            EXCEPTION WHEN check_violation THEN NULL;
            END;
            BEGIN
                UPDATE tasks SET in_progress=NULL;
                RAISE EXCEPTION 'Accepted null task progress';
            EXCEPTION WHEN not_null_violation THEN NULL;
            END;
        END $$;",
    )
    .await
    .unwrap();
    Migrator::down(&tx, Some(1)).await.unwrap();
    tx.execute_unprepared(
        "DO $$ BEGIN
            IF (SELECT count(*) FROM tasks t JOIN originals o USING(id) WHERE to_jsonb(t)=o.data) <> 2 THEN
                RAISE EXCEPTION 'Rollback changed legacy task data';
            END IF;
        END $$;"
    ).await.unwrap();
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn task_progress_legacy_edits_dates_and_scope() {
    let api = Api::boot().await;
    let owner = api.user().await;
    let other = api.user().await;
    let project = api.project(&owner, &other).await;
    let mut input = task();
    input["scheduled_on"] = json!("2027-01-02");
    input["due_on"] = json!("2027-01-01");
    api.req(&owner, "POST", "/tasks", input.clone(), 422).await;
    input["due_on"] = input["scheduled_on"].clone();
    let created = api.req(&owner, "POST", "/tasks", input.clone(), 200).await;
    let path = format!("/tasks/{}", created["id"].as_str().unwrap());
    assert_eq!(created["in_progress"], false);
    let stamp = created["created_at"].as_str().unwrap();
    let instant = chrono::DateTime::parse_from_rfc3339(stamp).unwrap();
    assert_eq!(instant.offset().local_minus_utc(), 0);

    input["version"] = json!(1);
    input["in_progress"] = json!(true);
    api.req(&other, "PUT", &path, input.clone(), 404).await;
    input["project_id"] = json!(project);
    api.req(&owner, "PUT", &path, input.clone(), 422).await;
    input["project_id"] = Value::Null;
    input["due_on"] = json!("2027-01-01");
    api.req(&owner, "PUT", &path, input.clone(), 422).await;
    input["due_on"] = Value::Null;
    let active = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(active["in_progress"], true);

    input.as_object_mut().unwrap().remove("in_progress");
    input["title"] = json!("From an older client");
    api.req(&owner, "PUT", &path, input.clone(), 409).await;
    input["version"] = json!(2);
    let edited = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(edited["in_progress"], true);
    assert_eq!(edited["created_at"], stamp);
    assert_eq!(
        api.req(&owner, "GET", "/tasks", Value::Null, 200).await["items"],
        json!([edited])
    );
    assert_eq!(
        api.req(&other, "GET", "/tasks", Value::Null, 200).await["items"],
        json!([])
    );

    input["version"] = json!(3);
    input["completed"] = json!(true);
    let done = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(done["in_progress"], false);
    assert!(done["completed_at"].is_string());
    input["version"] = json!(4);
    input["completed"] = json!(false);
    let reopened = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(reopened["in_progress"], false);
    assert!(reopened["completed_at"].is_null());

    input["completed"] = json!(true);
    input["in_progress"] = json!(true);
    input["version"] = json!(5);
    let done = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(done["in_progress"], false);
    input["completed"] = json!(false);
    input["version"] = json!(6);
    let resumed = api.req(&owner, "PUT", &path, input.clone(), 200).await;
    assert_eq!(resumed["in_progress"], true);
    assert!(resumed["completed_at"].is_null());
    input["version"] = json!(7);
    input["in_progress"] = json!(false);
    let todo = api.req(&owner, "PUT", &path, input, 200).await;
    assert_eq!(todo["in_progress"], false);
    assert_eq!(todo["created_at"], stamp);
}

#[tokio::test]
async fn concurrent_bulk_completions_transfer_recurrence_once() {
    let api = Api::boot().await;
    let owner = api.user().await;
    let member = api.user().await;
    let project = api.project(&owner, &member).await;
    let mut input = task();
    input["project_id"] = json!(project);
    input["in_progress"] = json!(true);
    input["recurrence"] = json!("daily");
    input["due_on"] = json!("2027-01-01");
    let active = api.req(&owner, "POST", "/tasks", input, 200).await;
    assert_eq!(active["in_progress"], true);
    let id = &active["id"];
    let bulk =
        |version, completed| json!({"tasks":[{"id":id,"version":version}],"completed":completed});
    // A bulk reopen leaves an already open task's progress and version untouched.
    api.req(&member, "POST", "/tasks/bulk", bulk(1, false), 200)
        .await;
    let before = api.req(&member, "GET", "/tasks", Value::Null, 200).await;
    assert_eq!(before["items"][0], active);
    let (a, b) = tokio::join!(
        api.send(&owner, "POST", "/tasks/bulk", bulk(1, true)),
        api.send(&member, "POST", "/tasks/bulk", bulk(1, true))
    );
    let mut results = [a, b];
    results.sort_by_key(|r| r.0);
    assert_eq!(results[0].0, 200);
    assert_eq!(results[1].0, 409);
    assert_eq!(results[1].1["code"], "conflict");
    let after = api.req(&member, "GET", "/tasks", Value::Null, 200).await;
    let rows = after["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let done = rows.iter().find(|t| t["id"] == *id).unwrap();
    assert_eq!(done["completed"], true);
    assert_eq!(done["in_progress"], false);
    assert_eq!(done["recurrence"], "none");
    assert_eq!(done["created_at"], active["created_at"]);
    let next = rows.iter().find(|t| t["id"] != *id).unwrap();
    assert_eq!(next["completed"], false);
    assert_eq!(next["in_progress"], false);
    assert_eq!(next["recurrence"], "daily");
    assert_eq!(next["due_on"], "2027-01-02");
    assert!(next["created_at"].is_string());

    api.req(&owner, "POST", "/tasks/bulk", bulk(2, false), 200)
        .await;
    let reopened = api.req(&member, "GET", "/tasks", Value::Null, 200).await;
    let old = reopened["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == *id)
        .unwrap();
    assert_eq!(old["in_progress"], false);
    assert_eq!(old["completed"], false);
    assert!(old["completed_at"].is_null());
    api.req(&member, "POST", "/tasks/bulk", bulk(3, true), 200)
        .await;
    let final_list = api.req(&owner, "GET", "/tasks", Value::Null, 200).await;
    let rows = final_list["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.contains(next));
}

#[tokio::test]
async fn completed_creation_clears_progress_on_both_occurrences() {
    let api = Api::boot().await;
    let user = api.user().await;
    let mut input = task();
    input["completed"] = json!(true);
    input["in_progress"] = json!(true);
    input["recurrence"] = json!("weekly");
    let created = api.req(&user, "POST", "/tasks", input, 200).await;
    assert_eq!(created["completed"], true);
    assert_eq!(created["in_progress"], false);
    assert_eq!(created["recurrence"], "none");
    let all: Tasks =
        serde_json::from_value(api.req(&user, "GET", "/tasks", Value::Null, 200).await).unwrap();
    assert_eq!(all.items.len(), 2);
    let open = all.items.iter().find(|t| !t.completed).unwrap();
    assert_eq!(open.in_progress, Some(false));
    assert_eq!(open.recurrence, "weekly");
}

#[tokio::test]
async fn shared_tasks_bulk_conflicts_recurrence_and_permission_loss() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let outsider = api.user().await;
    let project = api.project(&a, &b).await;
    let mut i = task();
    i["project_id"] = json!(project);
    i["assignee_id"] = json!(b.id);
    i["scheduled_on"] = json!("2028-01-31");
    i["recurrence"] = json!("monthly");
    i["in_progress"] = json!(true);
    api.req(&outsider, "POST", "/tasks", i.clone(), 404).await;
    let t = api.req(&a, "POST", "/tasks", i.clone(), 200).await;
    let id = t["id"].as_str().unwrap();
    let url = format!("/tasks/{id}");
    let comments = format!("{url}/comments");
    api.req(&b, "POST", &comments, json!({"body":"Discuss"}), 200)
        .await;
    assert_eq!(
        api.req(&a, "GET", &comments, Value::Null, 200).await["items"][0]["author"]["id"],
        b.id.to_string()
    );
    api.req(&outsider, "GET", &comments, Value::Null, 404).await;
    let mut child = task();
    child["parent_id"] = json!(id);
    api.req(&a, "POST", "/tasks", child.clone(), 422).await;
    child["project_id"] = json!(project);
    let child = api.req(&b, "POST", "/tasks", child, 200).await;
    let bulk =
        json!({"tasks":[{"id":id,"version":1},{"id":child["id"],"version":9}],"completed":true});
    api.req(&a, "POST", "/tasks/bulk", bulk, 409).await;
    let unchanged = api.req(&b, "GET", "/tasks", Value::Null, 200).await;
    assert!(unchanged["items"].as_array().unwrap().contains(&t));
    let mut personal = task();
    personal["version"] = json!(1);
    api.req(&a, "PUT", &url, personal, 422).await;
    i["version"] = json!(1);
    i["completed"] = json!(true);
    let result = api.req(&b, "PUT", &url, i.clone(), 200).await;
    assert_eq!(result["version"], 2);
    assert_eq!(result["in_progress"], false);
    api.req(&b, "PUT", &url, i.clone(), 409).await;
    api.req(&outsider, "PUT", &url, i, 404).await;
    let tasks: Tasks = serde_json::from_value(
        api.req(&a, "GET", "/tasks?q=glossary", Value::Null, 200)
            .await,
    )
    .unwrap();
    assert_eq!(tasks.items.len(), 3);
    assert!(
        tasks
            .items
            .iter()
            .any(|t| t.scheduled_on.as_deref() == Some("2028-02-29")
                && !t.completed
                && t.in_progress == Some(false))
    );
    let focus = api
        .req(
            &b,
            "POST",
            "/focus",
            json!({"kind":"work","request_id":Uuid::now_v7(),"task_id":id}),
            200,
        )
        .await;
    assert_eq!(focus["session"]["task_id"], id);
    sqlx::query("DELETE FROM project_members WHERE project_id=$1 AND user_id=$2")
        .bind(project)
        .bind(b.id)
        .execute(&api.db)
        .await
        .unwrap();
    assert!(api.req(&b, "GET", "/focus", Value::Null, 200).await["session"]["task_id"].is_null());
    assert_eq!(
        api.req(&b, "GET", "/tasks", Value::Null, 200).await["items"],
        json!([])
    );
    let reopen = json!({"tasks":[{"id":id,"version":2}],"completed":false});
    api.req(&b, "POST", "/tasks/bulk", reopen, 404).await;
    api.req(&b, "DELETE", &format!("{url}?version=2"), Value::Null, 404)
        .await;
    api.req(
        &outsider,
        "POST",
        "/focus",
        json!({"kind":"work","request_id":Uuid::now_v7(),"task_id":id}),
        404,
    )
    .await;
    api.req(&a, "DELETE", &format!("{url}?version=1"), Value::Null, 409)
        .await;
    api.req(&a, "DELETE", &format!("{url}?version=2"), Value::Null, 200)
        .await;
}

#[tokio::test]
async fn journal_search_versioned_changes_mood_and_local_day() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let entry = api
        .req(
            &a,
            "POST",
            "/journal",
            json!({"body":"**Clementine**","tags":["today"]}),
            200,
        )
        .await;
    let uri = format!("/journal/{}", entry["id"].as_str().unwrap());
    api.req(
        &a,
        "POST",
        "/journal",
        json!({"body":"<script>bad()</script>","tags":[]}),
        422,
    )
    .await;
    let private: Entries = serde_json::from_value(
        api.req(&b, "GET", "/journal?q=clementine", Value::Null, 200)
            .await,
    )
    .unwrap();
    assert!(private.items.is_empty());
    let entries: Entries = serde_json::from_value(
        api.req(&a, "GET", "/journal?q=clementine", Value::Null, 200)
            .await,
    )
    .unwrap();
    assert_eq!(entries.items.len(), 1);
    let body = json!({"body":"Changed","tags":[],"version":1});
    api.req(&b, "PUT", &uri, body.clone(), 404).await;
    api.req(&a, "PUT", &uri, body.clone(), 200).await;
    api.req(&a, "PUT", &uri, body, 409).await;
    api.req(&a, "DELETE", &format!("{uri}?version=1"), Value::Null, 409)
        .await;
    api.req(&a, "DELETE", &format!("{uri}?version=2"), Value::Null, 200)
        .await;
    let today = lumina_domain::day_at(chrono::Utc::now(), "Asia/Kuala_Lumpur")
        .unwrap()
        .to_string();
    api.req(&a, "PUT", "/mood", json!({"date":today,"score":11}), 422)
        .await;
    for score in [3, 7] {
        api.req(&a, "PUT", "/mood", json!({"date":today,"score":score}), 200)
            .await;
    }
    let insights: Insights =
        serde_json::from_value(api.req(&a, "GET", "/insights", Value::Null, 200).await).unwrap();
    assert_eq!(insights.days.len(), 30);
    assert_eq!(insights.days[29].date, today);
    assert_eq!(insights.days[29].mood, Some(7));
    assert!(api.req(&b, "GET", "/insights", Value::Null, 200).await["days"][29]["mood"].is_null());
}

#[tokio::test]
async fn timer_retries_breaks_worker_expiry_and_single_reminder() {
    let _guard = SWEEP_TEST.lock().await;
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let mut settings = api.req(&a, "GET", "/focus", Value::Null, 200).await["settings"].clone();
    settings["presets"][0]["work_seconds"] = json!(60);
    api.req(&a, "PUT", "/focus/settings", settings.clone(), 200)
        .await;
    api.req(&a, "PUT", "/focus/settings", settings, 409).await;
    let start = json!({"kind":"work","request_id":Uuid::now_v7()});
    let (one, two) = tokio::join!(
        api.req(&a, "POST", "/focus", start.clone(), 200),
        api.req(&a, "POST", "/focus", start.clone(), 200)
    );
    assert_eq!(one["session"]["id"], two["session"]["id"]);
    let id = one["session"]["id"].as_str().unwrap();
    let action = format!("/focus/{id}/action");
    let pause = json!({"action":"pause","version":1});
    api.req(&b, "POST", &action, pause.clone(), 404).await;
    for _ in 0..2 {
        assert_eq!(
            api.req(&a, "POST", &action, pause.clone(), 200).await["session"]["version"],
            2
        );
    }
    api.req(
        &a,
        "POST",
        &action,
        json!({"action":"skip","version":1}),
        409,
    )
    .await;
    api.req(
        &a,
        "POST",
        &action,
        json!({"action":"resume","version":2}),
        200,
    )
    .await;
    sqlx::query("UPDATE focus_sessions SET started_at=now()-interval '3 hours', ends_at=now()-interval '2 hours' WHERE id=$1")
        .bind(Uuid::parse_str(id).unwrap())
        .execute(&api.db).await.unwrap();
    let mut i = task();
    i["reminder_at"] = json!("2000-01-01T00:00:00Z");
    let t = api.req(&a, "POST", "/tasks", i, 200).await;
    let (first, second) = tokio::join!(
        lumina_api::planner::sweep(&api.db),
        lumina_api::planner::sweep(&api.db)
    );
    first.unwrap();
    second.unwrap();
    let sent: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE template='reminder' AND payload->>'task_id'=$1 AND recipient=$2")
        .bind(t["id"].as_str().unwrap()).bind(format!("{}@lumina.test",a.id)).fetch_one(&api.db).await.unwrap();
    assert_eq!(sent, 1);
    let idle: Focus =
        serde_json::from_value(api.req(&a, "POST", "/focus", start, 200).await).unwrap();
    assert!(idle.session.is_none());
    for (kind, act) in [
        ("short_break", "skip"),
        ("long_break", "reset"),
        ("work", "cancel"),
    ] {
        let f = api
            .req(
                &a,
                "POST",
                "/focus",
                json!({"kind":kind,"request_id":Uuid::now_v7()}),
                200,
            )
            .await;
        let path = format!("/focus/{}/action", f["session"]["id"].as_str().unwrap());
        api.req(&a, "POST", &path, json!({"action":act,"version":1}), 200)
            .await;
    }
    let history: FocusHistory =
        serde_json::from_value(api.req(&a, "GET", "/focus/history", Value::Null, 200).await)
            .unwrap();
    assert_eq!(history.items.len(), 4);
    assert_eq!(
        history
            .items
            .iter()
            .filter(|s| s.status == "completed")
            .count(),
        1
    );
    let insights: Insights =
        serde_json::from_value(api.req(&a, "GET", "/insights", Value::Null, 200).await).unwrap();
    assert_eq!(
        insights.days.iter().map(|d| d.focus_seconds).sum::<i64>(),
        60
    );
    assert_eq!(insights.days.iter().map(|d| d.sessions).sum::<i64>(), 1);
}

#[tokio::test]
async fn keyset_pagination_is_private_and_stable_across_insertions() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let ids: Vec<Uuid> = (0..54).map(|_| Uuid::now_v7()).collect();
    sqlx::query(
        "INSERT INTO tasks(id,created_by,title) SELECT id,$1,'page' FROM unnest($2::uuid[]) id",
    )
    .bind(a.id)
    .bind(ids)
    .execute(&api.db)
    .await
    .unwrap();
    api.req(&b, "POST", "/tasks", task(), 200).await;
    let first: Tasks =
        serde_json::from_value(api.req(&a, "GET", "/tasks", Value::Null, 200).await).unwrap();
    assert_eq!(first.items.len(), 50);
    api.req(&a, "POST", "/tasks", task(), 200).await;
    let next = format!("/tasks?cursor={}", first.next_cursor.unwrap());
    let last: Tasks =
        serde_json::from_value(api.req(&a, "GET", &next, Value::Null, 200).await).unwrap();
    assert_eq!(last.items.len(), 4);
    assert!(last.next_cursor.is_none());
    assert!(
        last.items
            .iter()
            .all(|t| first.items.iter().all(|s| s.id != t.id))
    );
}

#[tokio::test]
async fn membership_revocation_serializes_with_task_creation() {
    let api = Api::boot().await;
    let owner = api.user().await;
    let member = api.user().await;
    let project = api.project(&owner, &member).await;
    let mut revoke = api.db.begin().await.unwrap();
    sqlx::query("DELETE FROM project_members WHERE project_id=$1 AND user_id=$2")
        .bind(project)
        .bind(member.id)
        .execute(&mut *revoke)
        .await
        .unwrap();

    let mut input = task();
    input["project_id"] = json!(project);
    let create = api.req(&member, "POST", "/tasks", input, 404);
    tokio::pin!(create);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut create)
            .await
            .is_err()
    );
    revoke.commit().await.unwrap();
    create.await;
    let tasks: Tasks =
        serde_json::from_value(api.req(&owner, "GET", "/tasks", Value::Null, 200).await).unwrap();
    assert!(tasks.items.is_empty());
}

#[tokio::test]
async fn private_task_references_and_extractor_errors() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let t = api.req(&a, "POST", "/tasks", task(), 200).await;
    let id = t["id"].as_str().unwrap();
    api.req(
        &b,
        "POST",
        "/focus",
        json!({"task_id":id,"request_id":Uuid::now_v7(),"kind":"work"}),
        404,
    )
    .await;
    api.req(
        &b,
        "GET",
        &format!("/tasks/{id}/comments"),
        Value::Null,
        404,
    )
    .await;
    assert_ne!(
        api.req(&a, "GET", "/tasks?cursor=invalid", Value::Null, 400)
            .await["code"],
        Value::Null
    );
    assert_ne!(
        api.req(&a, "POST", "/tasks", json!({}), 422).await["code"],
        Value::Null
    );
}

#[tokio::test]
async fn insights_assign_completions_to_the_users_calendar_date() {
    let api = Api::boot().await;
    let actor = api.user().await;
    let today = lumina_domain::day_at(chrono::Utc::now(), "Asia/Kuala_Lumpur").unwrap();
    let yesterday = today.pred_opt().unwrap();
    // Both instants fall on the same UTC date, one on each side of local midnight.
    sqlx::query("INSERT INTO tasks(id,created_by,title,completed,completed_at)
        SELECT id,$1,'local midnight',true,(($2::date::timestamp AT TIME ZONE 'Asia/Kuala_Lumpur') + delta)
        FROM (VALUES ($3::uuid,interval '-1 second'), ($4::uuid,interval '0 seconds')) AS samples(id,delta)")
        .bind(actor.id).bind(today).bind(Uuid::now_v7()).bind(Uuid::now_v7()).execute(&api.db).await.unwrap();
    let insights: Insights =
        serde_json::from_value(api.req(&actor, "GET", "/insights", Value::Null, 200).await)
            .unwrap();
    assert_eq!(insights.days[28].date, yesterday.to_string());
    assert_eq!(insights.days[28].completed, 1);
    assert_eq!(insights.days[29].completed, 1);
}

#[tokio::test]
async fn reminders_follow_assignment_and_survive_mail_cleanup() {
    let _guard = SWEEP_TEST.lock().await;
    let api = Api::boot().await;
    let owner = api.user().await;
    let assignee = api.user().await;
    let project = api.project(&owner, &assignee).await;
    let mut input = task();
    input["project_id"] = json!(project);
    input["assignee_id"] = json!(assignee.id);
    input["reminder_at"] = json!("2001-05-12T09:30:00Z");
    let task = api.req(&owner, "POST", "/tasks", input, 200).await;
    let id = task["id"].as_str().unwrap();
    lumina_api::planner::sweep(&api.db).await.unwrap();
    let recipient = format!("{}@lumina.test", assignee.id);
    let payload: Value = sqlx::query_scalar(
        "UPDATE outbox SET sent_at=now() WHERE template='reminder' AND recipient=$1 RETURNING payload",
    )
    .bind(&recipient)
    .fetch_one(&api.db)
    .await
    .unwrap();
    assert_eq!(payload, json!({"task_id":id}));
    sqlx::query("UPDATE outbox SET payload='{}' WHERE recipient=$1")
        .bind(&recipient)
        .execute(&api.db)
        .await
        .unwrap();
    lumina_api::planner::sweep(&api.db).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE recipient=$1")
        .bind(&recipient)
        .fetch_one(&api.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let bulk = json!({"tasks":[{"id":id,"version":1}],"completed":true});
    api.req(&assignee, "POST", "/tasks/bulk", bulk.clone(), 200)
        .await;
    api.req(&owner, "POST", "/tasks/bulk", bulk, 409).await;
    let insights: Insights = serde_json::from_value(
        api.req(&assignee, "GET", "/insights", Value::Null, 200)
            .await,
    )
    .unwrap();
    assert_eq!(insights.days[29].completed, 1);
}

#[tokio::test]
async fn explicit_completion_counts_elapsed_work_and_rejects_stale_actions() {
    let api = Api::boot().await;
    let actor = api.user().await;
    let start = json!({"kind":"work","request_id":Uuid::now_v7()});
    let open = api.req(&actor, "POST", "/focus", start, 200).await;
    let id = open["session"]["id"].as_str().unwrap();
    let path = format!("/focus/{id}/action");
    sqlx::query(
        "UPDATE focus_sessions SET started_at=now()-interval '10 seconds',
          ends_at=now()+(duration_seconds-10)*interval '1 second' WHERE id=$1",
    )
    .bind(Uuid::parse_str(id).unwrap())
    .execute(&api.db)
    .await
    .unwrap();
    for _ in 0..2 {
        let result = api
            .req(
                &actor,
                "POST",
                &path,
                json!({"action":"complete","version":1}),
                200,
            )
            .await;
        assert!(result["session"].is_null());
        assert_eq!(result["cycle"], 1);
    }
    api.req(
        &actor,
        "POST",
        &path,
        json!({"action":"skip","version":1}),
        409,
    )
    .await;
    let insights: Insights =
        serde_json::from_value(api.req(&actor, "GET", "/insights", Value::Null, 200).await)
            .unwrap();
    assert_eq!(insights.days[29].sessions, 1);
    assert!((10..=15).contains(&insights.days[29].focus_seconds));
}
