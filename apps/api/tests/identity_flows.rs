use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
};
use loco_rs::{
    app::{AppContext, Hooks},
    environment::Environment,
    storage::{Storage, drivers},
};
use lumina_api::{App, identity, pool};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;
const PASSWORD: &str = "LocalTestPassword42!";
struct AppTest {
    router: Router,
    ctx: AppContext,
}
impl AppTest {
    async fn new() -> Self {
        let env = Environment::Test;
        let cfg = App::load_config(&env).await.unwrap();
        let url = std::env::var("TEST_DATABASE_URL")
            .expect("Set TEST_DATABASE_URL for integration tests");
        let db = sea_orm::Database::connect(url)
            .await
            .expect("connect to test database");
        let ctx = AppContext::builder(env, db, cfg)
            .storage(Storage::single(drivers::mem::new()).into())
            .build();
        let router = App::before_routes(&ctx)
            .await
            .unwrap()
            .with_state(ctx.clone());
        Self { router, ctx }
    }
    async fn raw(
        &self,
        method: &str,
        path: &str,
        token: &str,
        mime: &str,
        body: Vec<u8>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header("X-Lumina", "1")
            .header("content-type", mime);
        if !token.is_empty() {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = self
            .router
            .clone()
            .oneshot(req.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        (
            parts.status,
            parts.headers,
            to_bytes(body, 4 << 20).await.unwrap().to_vec(),
        )
    }
    async fn call(&self, m: &str, path: &str, token: &str, body: Value, status: u16) -> Value {
        let (code, _, bytes) = self
            .raw(
                m,
                path,
                token,
                "application/json",
                body.to_string().into_bytes(),
            )
            .await;
        assert_eq!(code.as_u16(), status, "{m} {path}");
        serde_json::from_slice(&bytes).unwrap()
    }
    async fn code(&self, to: &str, template: &str) -> String {
        sqlx::query_scalar(
            "SELECT payload->>'code' FROM outbox WHERE recipient=$1 AND template=$2
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(to)
        .bind(template)
        .fetch_one(pool(&self.ctx))
        .await
        .unwrap()
    }
    async fn register(&self, addr: &str, invite: &str) {
        let reg = json!({"email":addr,"name":"Test member","timezone":"Asia/Kuala_Lumpur","password":PASSWORD,"invitation":invite});
        self.call("POST", "/auth/register", "", reg, 200).await;
        let creds = json!({"email":addr,"password":PASSWORD});
        self.call("POST", "/auth/device", "", creds, 403).await;
        let code = self.code(addr, "verify").await;
        self.call("POST", "/auth/verify", "", json!({"token":code}), 200)
            .await;
        self.call("POST", "/auth/verify", "", json!({"token":code}), 422)
            .await;
    }
    async fn login(&self, addr: &str, password: &str) -> (String, String) {
        let result = self
            .call(
                "POST",
                "/auth/device",
                "",
                json!({"email":addr,"password":password}),
                200,
            )
            .await;
        assert_eq!(result["user"]["theme"], "system");
        (
            result["bearer"].as_str().unwrap().into(),
            result["user"]["id"].as_str().unwrap().into(),
        )
    }
    async fn user(&self) -> (String, String, String) {
        let addr = address();
        identity::admit(pool(&self.ctx), &addr).await.unwrap();
        self.register(&addr, &self.code(&addr, "invite").await)
            .await;
        let (token, id) = self.login(&addr, PASSWORD).await;
        (addr, token, id)
    }
}
fn address() -> String {
    format!("{}@lumina.test", Uuid::now_v7())
}

#[tokio::test]
async fn failed_reauthentication_keeps_the_session_and_queues_no_email() {
    let app = AppTest::new().await;
    let (addr, token, _) = app.user().await;
    let replacement = address();
    let missing_password = app
        .raw(
            "POST",
            "/me/email",
            &token,
            "application/json",
            json!({"email":replacement}).to_string().into_bytes(),
        )
        .await;
    assert_eq!(missing_password.0, StatusCode::UNPROCESSABLE_ENTITY);
    for (path, body) in [
        (
            "/me/email",
            json!({"email":replacement, "password":"wrong"}),
        ),
        (
            "/me/password",
            json!({"current_password":"wrong","new_password":"NewTestPassword42!"}),
        ),
        ("/me/delete", json!({"password":"wrong"})),
    ] {
        let problem = app.call("POST", path, &token, body, 422).await;
        assert_eq!(problem["code"], "incorrect_password");
        assert_eq!(
            app.call("GET", "/me", &token, Value::Null, 200).await["email"],
            addr
        );
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM account_tokens WHERE email=$1)
             OR EXISTS(SELECT FROM outbox WHERE recipient=$1 OR (recipient=$2 AND template='email_changed'))",
    )
    .bind(&replacement)
    .bind(&addr)
    .fetch_one(pool(&app.ctx))
    .await
    .unwrap();
    assert!(!pending);
    for path in ["/auth/device", "/auth/login"] {
        let problem = app
            .call(
                "POST",
                path,
                "",
                json!({"email":addr,"password":"wrong"}),
                401,
            )
            .await;
        assert_eq!(problem["code"], "unauthenticated");
    }
}

#[tokio::test]
async fn profile_sessions_and_recovery() {
    let app = AppTest::new().await;
    let (addr, token, id) = app.user().await;
    let profile = app.call("GET", "/me", &token, Value::Null, 200).await;
    assert_eq!(profile["id"], id);
    let mut prefs = profile.clone();
    prefs["theme"] = json!("dark");
    prefs["week_start"] = json!(0);
    app.call("PUT", "/me", &token, prefs.clone(), 200).await;
    app.call("PUT", "/me", &token, prefs, 409).await;
    let dev = app
        .call("GET", "/me/devices", &token, Value::Null, 200)
        .await;
    assert_eq!(dev["items"][0]["current"], true);
    let (s, h, b) = app
        .raw(
            "POST",
            "/auth/login",
            "",
            "application/json",
            json!({"email":addr.to_uppercase(),"password":PASSWORD})
                .to_string()
                .into_bytes(),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(serde_json::from_slice::<Value>(&b).unwrap()["bearer"].is_null());
    let cookie = h[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly"));
    let cookie = cookie.split(';').next().unwrap();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/me")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    app.call(
        "POST",
        "/feedback",
        &token,
        json!({"category":"idea","body":"Make my mornings easier."}),
        200,
    )
    .await;
    let export = app
        .call("GET", "/me/export", &token, Value::Null, 200)
        .await;
    assert_eq!(export["feedback"][0]["category"], "idea");
    assert!(export["tasks"].as_array().unwrap().is_empty());
    assert!(export["profile"].get("password_hash").is_none());
    let device = dev["items"][0]["id"].as_str().unwrap();
    app.call(
        "DELETE",
        &format!("/me/devices/{device}"),
        &token,
        Value::Null,
        200,
    )
    .await;
    app.call("GET", "/me", &token, Value::Null, 401).await;
    let unknown = app
        .call("POST", "/auth/forgot", "", json!({"email":address()}), 200)
        .await;
    assert_eq!(
        app.call("POST", "/auth/forgot", "", json!({"email":addr}), 200)
            .await,
        unknown
    );
    let reset = app.code(&addr, "reset").await;
    let new = "LocalChangedPassword42!";
    for status in [200, 422] {
        app.call(
            "POST",
            "/auth/reset",
            "",
            json!({"password":new,"token":reset}),
            status,
        )
        .await;
    }
    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/me")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let login = app
        .call(
            "POST",
            "/auth/device",
            "",
            json!({"email":addr,"password":new}),
            200,
        )
        .await;
    let token = login["bearer"].as_str().unwrap();
    let replacement = address();
    app.call(
        "POST",
        "/me/email",
        token,
        json!({"email":replacement,"password":new}),
        200,
    )
    .await;
    assert_eq!(
        app.call("GET", "/me", token, Value::Null, 200).await["email"],
        addr
    );
    let notices = "SELECT recipient,payload FROM outbox
                   WHERE template='email_changed' AND recipient IN ($1,$2)";
    let before = sqlx::query(notices)
        .bind(&addr)
        .bind(&replacement)
        .fetch_all(pool(&app.ctx))
        .await
        .unwrap();
    assert!(before.is_empty());
    let verification = app.code(&replacement, "verify").await;
    for status in [200, 422] {
        app.call(
            "POST",
            "/auth/verify",
            "",
            json!({"token":verification}),
            status,
        )
        .await;
    }
    let after = sqlx::query_as::<_, (String, Value)>(notices)
        .bind(&addr)
        .bind(&replacement)
        .fetch_all(pool(&app.ctx))
        .await
        .unwrap();
    assert_eq!(after, vec![(addr, json!({}))]);
    app.call("GET", "/me", token, Value::Null, 401).await;
    let login = app
        .call(
            "POST",
            "/auth/device",
            "",
            json!({"email":replacement,"password":new}),
            200,
        )
        .await;
    let token = login["bearer"].as_str().unwrap();
    app.call(
        "POST",
        "/me/password",
        token,
        json!({"current_password":new,"new_password":PASSWORD}),
        200,
    )
    .await;
    app.call("GET", "/me", token, Value::Null, 401).await;
    let login = app
        .call(
            "POST",
            "/auth/device",
            "",
            json!({"email":replacement,"password":PASSWORD}),
            200,
        )
        .await;
    app.call(
        "POST",
        "/auth/logout",
        login["bearer"].as_str().unwrap(),
        Value::Null,
        200,
    )
    .await;
}
#[tokio::test]
async fn team_quota_and_explicit_transfer_before_account_deletion() {
    let app = AppTest::new().await;
    let (_, owner, owner_id) = app.user().await;
    let p = app
        .call(
            "POST",
            "/projects",
            &owner,
            json!({"name":"Fieldwork","color":"#007D73"}),
            200,
        )
        .await;
    let id = p["id"].as_str().unwrap();
    let path = format!("/projects/{id}");
    let (_, outsider, _) = app.user().await;
    app.call(
        "PUT",
        &path,
        &outsider,
        json!({"name":"No","color":"#000000","version":1}),
        404,
    )
    .await;
    let avatar = format!("/avatars/{owner_id}");
    assert_eq!(
        app.raw("PUT", "/me/avatar", &owner, "image/png", vec![0; 20])
            .await
            .0,
        422
    );
    let mut data = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(3, 3)
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    assert_eq!(
        app.raw("PUT", "/me/avatar", &owner, "image/png", data.into_inner())
            .await
            .0,
        200
    );
    assert_eq!(
        app.raw("GET", &avatar, &outsider, "image/png", vec![])
            .await
            .0,
        404
    );
    let mut group = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let addr = address();
        let router = app.router.clone();
        let owner = owner.clone();
        let path = path.clone();
        group.spawn(async move {
            let response = router
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1{path}/invitations"))
                        .header("X-Lumina", "1")
                        .header(header::CONTENT_TYPE, "application/json")
                        .header(header::AUTHORIZATION, format!("Bearer {owner}"))
                        .body(Body::from(json!({"email":addr}).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            (addr, response.status())
        });
    }
    let mut admitted = vec![];
    while let Some(row) = group.join_next().await {
        let (addr, status) = row.unwrap();
        if status.is_success() {
            admitted.push(addr)
        } else {
            assert_eq!(status, 422)
        }
    }
    assert_eq!(admitted.len(), 5);
    let addr = &admitted[0];
    let invite = app.code(addr, "invite").await;
    app.register(addr, &invite).await;
    let (member, member_id) = app.login(addr, PASSWORD).await;
    assert!(
        app.call("GET", "/projects", &member, Value::Null, 200)
            .await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    app.call(
        "POST",
        "/invitations/accept",
        &outsider,
        json!({"token":invite}),
        404,
    )
    .await;
    app.call(
        "POST",
        "/invitations/accept",
        &member,
        json!({"token":invite}),
        200,
    )
    .await;
    app.call(
        "POST",
        "/invitations/accept",
        &member,
        json!({"token":invite}),
        404,
    )
    .await;
    assert_eq!(
        app.raw("GET", &avatar, &member, "image/png", vec![])
            .await
            .0,
        200
    );
    let pending = app
        .call("GET", "/invitations", &owner, Value::Null, 200)
        .await;
    let revoke = pending["items"][0]["id"].as_str().unwrap();
    app.call(
        "DELETE",
        &format!("/invitations/{revoke}"),
        &owner,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(
        app.call("GET", "/projects", &owner, Value::Null, 200).await["invites_left"],
        1
    );
    let expire = pending["items"][1]["id"].as_str().unwrap();
    sqlx::query("UPDATE invitations SET expires_at=now()-interval '1 minute' WHERE id=$1")
        .bind(Uuid::parse_str(expire).unwrap())
        .execute(pool(&app.ctx))
        .await
        .unwrap();
    assert_eq!(
        app.call("GET", "/projects", &owner, Value::Null, 200).await["invites_left"],
        2
    );
    let task = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO tasks(id,created_by,project_id,title,assignee_id)
         VALUES($1,$2,$3,'Shared task',$2)",
    )
    .bind(task)
    .bind(Uuid::parse_str(&owner_id).unwrap())
    .bind(Uuid::parse_str(id).unwrap())
    .execute(pool(&app.ctx))
    .await
    .unwrap();
    app.call(
        "POST",
        "/projects",
        &owner,
        json!({"name":"Solo project","color":"#006D63"}),
        200,
    )
    .await;
    let before = app
        .call("GET", "/me/export", &owner, Value::Null, 200)
        .await;
    let rejected = app
        .call(
            "POST",
            "/me/delete",
            &owner,
            json!({"password":PASSWORD}),
            409,
        )
        .await;
    assert_eq!(rejected["code"], "owner_transfer_required");
    assert!(
        rejected["message"]
            .as_str()
            .unwrap()
            .contains("transfer ownership")
    );
    let retained = app
        .call("GET", "/me/export", &owner, Value::Null, 200)
        .await;
    assert_eq!(retained, before);
    let shared = app
        .call("GET", "/projects", &member, Value::Null, 200)
        .await;
    assert_eq!(shared["items"][0]["owner_id"], owner_id);
    assert_eq!(shared["items"][0]["members"].as_array().unwrap().len(), 2);
    assert_eq!(
        app.raw("GET", &avatar, &member, "image/png", vec![])
            .await
            .0,
        200
    );
    app.call(
        "POST",
        &format!("{path}/transfer"),
        &owner,
        json!({"user_id":member_id}),
        200,
    )
    .await;
    app.call(
        "POST",
        "/me/delete",
        &owner,
        json!({"password":PASSWORD}),
        200,
    )
    .await;
    app.call("GET", "/me", &owner, Value::Null, 401).await;
    let after = app
        .call("GET", "/projects", &member, Value::Null, 200)
        .await;
    assert_eq!(after["items"][0]["owner_id"], member_id);
    assert_eq!(after["items"][0]["members"].as_array().unwrap().len(), 1);
    let preserved: bool = sqlx::query_scalar(
        "SELECT created_by IS NULL AND assignee_id IS NULL AND title='Shared task'
         AND project_id=$2 FROM tasks WHERE id=$1",
    )
    .bind(task)
    .bind(Uuid::parse_str(id).unwrap())
    .fetch_one(pool(&app.ctx))
    .await
    .unwrap();
    assert!(preserved);
    app.call(
        "DELETE",
        &format!("{path}?version=1"),
        &member,
        Value::Null,
        409,
    )
    .await;
    let version = after["items"][0]["version"].as_i64().unwrap();
    app.call(
        "DELETE",
        &format!("{path}?version={version}"),
        &member,
        Value::Null,
        200,
    )
    .await;
}

#[tokio::test]
async fn transfer_and_revocation_remove_access() {
    let app = AppTest::new().await;
    let (_, owner, owner_id) = app.user().await;
    let (address, member, member_id) = app.user().await;
    let project = app
        .call(
            "POST",
            "/projects",
            &owner,
            json!({"name":"Shared work","color":"#002244"}),
            200,
        )
        .await;
    let path = format!("/projects/{}", project["id"].as_str().unwrap());
    app.call(
        "POST",
        &format!("{path}/invitations"),
        &owner,
        json!({"email":address}),
        200,
    )
    .await;
    assert_eq!(
        app.call("GET", "/projects", &owner, Value::Null, 200).await["invites_left"],
        5
    );
    let code = app.code(&address, "invite").await;
    app.call(
        "POST",
        "/invitations/accept",
        &member,
        json!({"token":code}),
        200,
    )
    .await;
    app.call(
        "DELETE",
        &format!("{path}/members/{owner_id}"),
        &member,
        Value::Null,
        404,
    )
    .await;
    let result = app
        .call(
            "POST",
            &format!("{path}/transfer"),
            &owner,
            json!({"user_id":member_id}),
            200,
        )
        .await;
    assert_eq!(result["owner_id"], member_id);
    let task = Uuid::now_v7();
    let session = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO tasks(id,created_by,project_id,title) VALUES($1,$2,$3,'Shared focus task')",
    )
    .bind(task)
    .bind(Uuid::parse_str(&member_id).unwrap())
    .bind(Uuid::parse_str(project["id"].as_str().unwrap()).unwrap())
    .execute(pool(&app.ctx))
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO focus_sessions(id,user_id,task_id,kind,status,duration_seconds,remaining_seconds)
         VALUES ($1,$2,$3,'work','completed',1500,0)",
    )
    .bind(session)
    .bind(Uuid::parse_str(&owner_id).unwrap())
    .bind(task)
    .execute(pool(&app.ctx))
    .await
    .unwrap();
    let before = app
        .call("GET", "/me/export", &owner, Value::Null, 200)
        .await;
    assert_eq!(before["focus_sessions"][0]["task_id"], task.to_string());
    app.call(
        "POST",
        &format!("{path}/invitations"),
        &owner,
        json!({"email":address}),
        404,
    )
    .await;
    app.call(
        "DELETE",
        &format!("{path}/members/{owner_id}"),
        &member,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(
        app.call("GET", "/projects", &owner, Value::Null, 200).await["items"],
        json!([])
    );
    let after = app
        .call("GET", "/me/export", &owner, Value::Null, 200)
        .await;
    assert_eq!(after["focus_sessions"][0]["id"], session.to_string());
    assert_eq!(after["focus_sessions"][0]["duration_seconds"], 1500);
    assert!(after["focus_sessions"][0]["task_id"].is_null());
    assert!(!after.to_string().contains(&task.to_string()));
    app.call(
        "POST",
        "/invitations/accept",
        &member,
        json!({"token":code}),
        404,
    )
    .await;
    let current = app
        .call("GET", "/projects", &member, Value::Null, 200)
        .await;
    let input = json!({"name":"Updated project","color":"#445566","version":current["items"][0]["version"]});
    app.call("PUT", &path, &member, input.clone(), 200).await;
    app.call("PUT", &path, &member, input, 409).await;
}

#[tokio::test]
async fn admission_rate_limit_and_expiry() {
    let app = AppTest::new().await;
    let addr = address();
    let body = json!({"email":addr,"name":"Test","timezone":"UTC","password":PASSWORD,"invitation":"invalid"});
    app.call("POST", "/auth/register", "", body, 422).await;
    let email = json!({"email":addr});
    for _ in 0..12 {
        app.call("POST", "/auth/forgot", "", email.clone(), 200)
            .await;
    }
    app.call("POST", "/auth/forgot", "", email, 429).await;
    let (_, token, id) = app.user().await;
    let db = pool(&app.ctx);
    let id = Uuid::parse_str(&id).unwrap();
    let encoded: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap();
    assert!(encoded.starts_with("$argon2id$"));
    let stored: Vec<u8> = sqlx::query_scalar(
        "UPDATE devices SET expires_at=now()-interval '1 minute' WHERE user_id=$1 RETURNING digest",
    )
    .bind(id)
    .fetch_one(db)
    .await
    .unwrap();
    assert!(stored == lumina_api::access::digest(&token));
    app.call("GET", "/me", &token, Value::Null, 401).await;
}
