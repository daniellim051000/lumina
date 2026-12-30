use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Request, header},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat};
use loco_rs::{app::Hooks, boot::StartMode, config::StorageConfig, environment::Environment};
use lumina_api::{App, access::digest, journal_media::sweep, pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    io::{Cursor, Read},
    path::PathBuf,
};
use tower::ServiceExt;
use uuid::Uuid;

struct Api {
    app: Router,
    db: PgPool,
    dir: PathBuf,
}

impl Drop for Api {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct User {
    id: Uuid,
    token: String,
}

impl Api {
    async fn boot() -> Self {
        let mut cfg = App::load_config(&Environment::Test).await.unwrap();
        let StorageConfig::Local(local) = &mut cfg.storage else {
            panic!("Expected local test storage")
        };
        let dir = PathBuf::from(local.path.as_ref().unwrap()).join(Uuid::now_v7().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        local.path = Some(dir.to_string_lossy().into_owned());
        let boot = App::boot(StartMode::ServerOnly, &Environment::Test, cfg)
            .await
            .unwrap();
        Self {
            app: boot.router.unwrap(),
            db: pool(&boot.app_context).clone(),
            dir,
        }
    }

    async fn user(&self) -> User {
        let id = Uuid::now_v7();
        let token = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO users(id,email,password_hash,name,timezone)
                     VALUES($1,$2,'test','Journal fixture','UTC')",
        )
        .bind(id)
        .bind(format!("{id}@lumina.test"))
        .execute(&self.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO devices(id,user_id,digest,name,native,expires_at)
                     VALUES($1,$2,$3,'Test',true,now()+interval '1 hour')",
        )
        .bind(Uuid::now_v7())
        .bind(id)
        .bind(digest(&token))
        .execute(&self.db)
        .await
        .unwrap();
        User { id, token }
    }

    async fn request(&self, request: Request<Body>, expected: u16) -> (HeaderMap, Bytes) {
        let res = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(res.status().as_u16(), expected);
        let (parts, body) = res.into_parts();
        let bytes = to_bytes(body, 16 << 20).await.unwrap();
        (parts.headers, bytes)
    }

    async fn get(&self, user: &User, path: &str, status: u16) -> (HeaderMap, Bytes) {
        let request = Request::builder()
            .uri(format!("/api/v1{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", user.token))
            .body(Body::empty())
            .unwrap();
        let (headers, bytes) = self.request(request, status).await;
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        (headers, bytes)
    }

    async fn change(
        &self,
        user: &User,
        method: &str,
        path: &str,
        body: Value,
        status: u16,
    ) -> Value {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/journal/{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", user.token))
            .header("X-Lumina", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (_, bytes) = self.request(request, status).await;
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn upload(&self, user: &User, mime: &str, body: Vec<u8>, status: u16) -> Value {
        let req = Request::post("/api/v1/journal/assets")
            .header(header::AUTHORIZATION, format!("Bearer {}", user.token))
            .header("X-Lumina", "1")
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(body))
            .unwrap();
        let (_, bytes) = self.request(req, status).await;
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn asset(&self, user: &User) -> Uuid {
        let value = self
            .upload(user, "image/png", encoded(ImageFormat::Png), 200)
            .await;
        value["id"].as_str().unwrap().parse().unwrap()
    }

    async fn page(&self, user: &User, doc: Option<Value>) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO entries(id,user_id,body,document,version,created_at)
            VALUES($1,$2,'# Old source',$3,7,'2026-12-01T00:00:00Z')",
        )
        .bind(id)
        .bind(user.id)
        .bind(doc)
        .execute(&self.db)
        .await
        .unwrap();
        id
    }

    async fn key(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT object_key FROM journal_assets WHERE id=$1")
            .bind(id)
            .fetch_one(&self.db)
            .await
            .unwrap()
    }
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(7, 5)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

fn document(asset: Uuid) -> Value {
    let mut doc: Value =
        serde_json::from_str(include_str!("../../../contracts/fixtures/journal-v1.json")).unwrap();
    doc["cover_id"] = json!(asset);
    doc["blocks"][3]["asset_id"] = json!(asset.to_string().to_uppercase());
    doc
}

// Cross-module coverage for the public UI workflow, not direct fixture writes.
#[tokio::test]
async fn rich_pages_keep_owned_images_across_restore_and_export_until_purge() {
    let api = Api::boot().await;
    let owner = api.user().await;
    let other = api.user().await;
    let photo = api.asset(&owner).await;
    let linked = Uuid::now_v7();
    let id = Uuid::now_v7();
    let path = format!("pages/{id}");
    let target = api
        .change(
            &owner,
            "POST",
            "markdown",
            json!({"markdown":"# Return trip\n\nTake the ferry."}),
            200,
        )
        .await;
    let write = |doc: Value, version: Option<i64>| json!({"document":doc,"tags":["ferry"],"favorite":false,"locked":false,"version":version});
    api.change(
        &owner,
        "PUT",
        &format!("pages/{linked}"),
        write(target.clone(), None),
        200,
    )
    .await;
    let mut page = document(photo);
    page["blocks"][1]["content"][2]["page_id"] = json!(linked);
    let created = api
        .change(&owner, "PUT", &path, write(page.clone(), None), 200)
        .await;
    assert_eq!(created["links"][0]["id"], json!(linked));
    let mut renamed = target.clone();
    renamed["title"] = json!("The evening crossing");
    api.change(
        &owner,
        "PUT",
        &format!("pages/{linked}"),
        write(renamed, Some(1)),
        200,
    )
    .await;
    let (_, bytes) = api
        .get(&owner, &format!("/journal/{path}/export?format=md"), 200)
        .await;
    assert!(String::from_utf8_lossy(&bytes).contains(&format!(
        "[The evening crossing](lumina://journal/{linked})"
    )));
    let read = |field: &str| format!("/journal/{path}/{field}");
    let get_photo = format!("/journal/assets/{photo}");
    api.get(&other, &read("export?format=zip"), 404).await;
    api.get(&other, &get_photo, 404).await;
    api.change(&owner, "PUT", &path, write(target, Some(1)), 200)
        .await;
    let (_, bytes) = api.get(&owner, &read("history"), 200).await;
    let history: Value = serde_json::from_slice(&bytes).unwrap();
    let revision = history["items"][0]["id"].as_str().unwrap();
    let restored = api
        .change(
            &owner,
            "POST",
            &format!("{path}/history/{revision}"),
            json!({"version":2}),
            200,
        )
        .await;
    assert_eq!(restored["document"]["cover_id"], json!(photo));
    assert_eq!(restored["document"]["blocks"][4]["kind"], "table");
    let (_, data) = api.get(&owner, &read("export?format=zip"), 200).await;
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    assert_eq!(
        archive.len(),
        2,
        "a cover reused in the page should only be exported once"
    );
    let mut image = vec![];
    archive
        .by_name(&format!("assets/{photo}.png"))
        .unwrap()
        .read_to_end(&mut image)
        .unwrap();
    assert_eq!(
        image.as_slice(),
        api.get(&owner, &get_photo, 200).await.1.as_ref()
    );
    api.change(
        &owner,
        "DELETE",
        &format!("{path}?version=3"),
        Value::Null,
        200,
    )
    .await;
    api.get(&owner, &read("export?format=zip"), 404).await;
    api.get(&owner, &get_photo, 200).await;
    api.change(
        &owner,
        "DELETE",
        &format!("{path}/purge?version=4"),
        Value::Null,
        200,
    )
    .await;
    api.get(&owner, &get_photo, 404).await;
}

#[tokio::test]
async fn formats_are_normalized_private_and_owner_only() {
    let api = Api::boot().await;
    let owner = api.user().await;
    let other = api.user().await;
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
        let mut data = encoded(format);
        if format == ImageFormat::Jpeg {
            data.splice(2..2, b"\xff\xfe\x00\x09private".iter().copied());
        }
        let asset = api.upload(&owner, format.to_mime_type(), data, 200).await;
        let id: Uuid = asset["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(asset, json!({"id":id,"width":7,"height":5}));
        let key = api.key(id).await;
        assert!(key.starts_with("journal/") && !key.contains(&id.to_string()));
        assert!(api.dir.join(&key).is_file());
        let url = format!("/journal/assets/{id}");
        let (headers, bytes) = api.get(&owner, &url, 200).await;
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Png);
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 7);
        assert!(!bytes.windows(7).any(|w| w == b"private"));
        api.get(&other, &url, 404).await;
        api.request(
            Request::get(format!("/api/v1{url}"))
                .body(Body::empty())
                .unwrap(),
            401,
        )
        .await;
        let armed: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM outbox WHERE payload->>'key'=$1)")
                .bind(key)
                .fetch_one(&api.db)
                .await
                .unwrap();
        assert!(!armed);
    }
}

#[tokio::test]
async fn upload_body_limit_is_local_and_bad_images_are_rejected() {
    let api = Api::boot().await;
    let user = api.user().await;
    let png = encoded(ImageFormat::Png);
    let post = || Request::post("/api/v1/journal/assets").header(header::CONTENT_TYPE, "image/png");
    let auth = format!("Bearer {}", user.token);
    api.request(
        post()
            .header("X-Lumina", "1")
            .body(Body::from(png.clone()))
            .unwrap(),
        401,
    )
    .await;
    api.request(
        post()
            .header(header::AUTHORIZATION, &auth)
            .body(Body::from(png.clone()))
            .unwrap(),
        403,
    )
    .await;
    api.request(
        post()
            .header("X-Lumina", "1")
            .header(header::AUTHORIZATION, &auth)
            .header(header::ORIGIN, "https://untrusted.invalid")
            .body(Body::from(png.clone()))
            .unwrap(),
        403,
    )
    .await;
    for (mime, data) in [
        ("image/svg+xml", b"<svg/>".to_vec()),
        ("image/png", b"<html/>".to_vec()),
        ("image/jpeg", png.clone()),
        ("image/png", png[..16].to_vec()),
        (
            "image/webp",
            b"RIFF\xff\xff\xff\xffWEBPVP8X\xff\xff\xff\xff".to_vec(),
        ),
    ] {
        api.upload(&user, mime, data, 422).await;
    }
    let mut wide = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(8193, 1)
        .write_to(&mut wide, ImageFormat::Png)
        .unwrap();
    api.upload(&user, "image/png", wide.into_inner(), 422).await;
    let mut full = png;
    full.resize(10 << 20, 0);
    api.upload(&user, "image/png", full.clone(), 200).await;
    full.push(0);
    api.upload(&user, "image/png", full, 413).await;
    let req = Request::put("/api/v1/me/avatar")
        .header("X-Lumina", "1")
        .header(header::AUTHORIZATION, auth)
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(vec![0; (2 << 20) + 1]))
        .unwrap();
    api.request(req, 413).await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM journal_assets WHERE user_id=$1")
        .bind(user.id)
        .fetch_one(&api.db)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn export_rechecks_ownership_removes_unavailable_links_and_bundles_only_current_images() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let own = api.page(&a, None).await;
    let foreign = api.page(&b, None).await;
    let asset = api.asset(&a).await;
    let cover = api.asset(&a).await;
    let _unused = api.asset(&a).await;
    let mut doc = document(asset);
    doc["title"] = json!("../../A secret\r\nX-Foo: \"bar\"");
    doc["cover_id"] = json!(cover.to_string().to_uppercase());
    doc["blocks"][1]["content"][2]["page_id"] = json!(foreign);
    doc["blocks"][2]["children"][0]["content"][0]["page_id"] = json!(own);
    let id = api.page(&a, Some(doc)).await;
    let path = format!("/journal/pages/{id}/export");
    api.get(&b, &path, 404).await;
    api.get(&b, &format!("{path}?format=zip"), 404).await;
    api.request(
        Request::get(format!("/api/v1{path}"))
            .body(Body::empty())
            .unwrap(),
        401,
    )
    .await;
    let (_, bad) = api.get(&a, &format!("{path}?format=secret"), 400).await;
    assert!(!String::from_utf8_lossy(&bad).contains("secret"));
    let (headers, md) = api.get(&a, &format!("{path}?format=md"), 200).await;
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "text/markdown; charset=utf-8"
    );
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"journal-2026-12-01-000000.md\""
    );
    let text = std::str::from_utf8(&md).unwrap();
    assert!(text.contains("A secret") && !text.contains("Old source"));
    assert!(text.contains(&format!("lumina://journal/{own}")));
    assert!(text.contains("Return trip") && !text.contains(&foreign.to_string()));
    let (headers, bytes) = api.get(&a, &format!("{path}?format=zip"), 200).await;
    assert_eq!(headers[header::CONTENT_TYPE], "application/zip");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 3);
    let mut body = Vec::new();
    zip.by_name("journal-2026-12-01-000000.md")
        .unwrap()
        .read_to_end(&mut body)
        .unwrap();
    assert_eq!(body, md);
    for id in [cover, asset] {
        let name = format!("assets/{id}.png");
        assert!(text.contains(&format!("]({name})")));
        let mut data = Vec::new();
        zip.by_name(&name).unwrap().read_to_end(&mut data).unwrap();
        assert_eq!(
            data,
            api.get(&a, &format!("/journal/assets/{id}"), 200).await.1
        );
    }
    sqlx::query("UPDATE entries SET deleted_at=now() WHERE id=ANY($1)")
        .bind(vec![id, own])
        .execute(&api.db)
        .await
        .unwrap();
    api.get(&a, &path, 404).await;
    api.get(&a, &format!("{path}?format=zip"), 404).await;
}

#[tokio::test]
async fn legacy_export_and_unknown_format_versions_are_read_only() {
    let api = Api::boot().await;
    let user = api.user().await;
    let legacy = api.page(&user, None).await;
    let path = format!("/journal/pages/{legacy}/export");
    let (_, md) = api.get(&user, &path, 200).await;
    assert_eq!(&md[..], b"# Old source");
    let mut doc = document(api.asset(&user).await);
    doc["schema_version"] = json!(2);
    let id = api.page(&user, Some(doc.clone())).await;
    for format in ["md", "zip"] {
        api.get(
            &user,
            &format!("/journal/pages/{id}/export?format={format}"),
            422,
        )
        .await;
    }
    let stored: (i64, Value) = sqlx::query_as("SELECT version,document FROM entries WHERE id=$1")
        .bind(id)
        .fetch_one(&api.db)
        .await
        .unwrap();
    assert_eq!(stored, (7, doc));
    let legacy_unchanged: bool =
        sqlx::query_scalar("SELECT document IS NULL AND version=7 FROM entries WHERE id=$1")
            .bind(legacy)
            .fetch_one(&api.db)
            .await
            .unwrap();
    assert!(legacy_unchanged);
}

#[tokio::test]
async fn account_data_includes_private_history_templates_links_and_portable_pngs() {
    let api = Api::boot().await;
    let user = api.user().await;
    let other = api.user().await;
    let foreign = api.asset(&other).await;
    api.page(&other, Some(document(foreign))).await;
    let target = api.page(&user, None).await;
    let asset = api.asset(&user).await;
    // Exercise Base64 carry across several filesystem chunks.
    let mut pixels = image::RgbImage::new(128, 128);
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), pixels.as_mut());
    let mut out = Cursor::new(Vec::new());
    pixels.write_to(&mut out, ImageFormat::Png).unwrap();
    let second = api.upload(&user, "image/png", out.into_inner(), 200).await;
    let mut doc = document(asset);
    doc["blocks"][1]["content"][2]["page_id"] = json!(target);
    let page = api.page(&user, Some(doc.clone())).await;
    sqlx::query("INSERT INTO journal_links(user_id,source_id,target_id) VALUES ($1,$2,$3)")
        .bind(user.id)
        .bind(page)
        .bind(target)
        .execute(&api.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO journal_revisions(id,user_id,entry_id,document,tags,version,favorite,locked)
        VALUES(gen_random_uuid(),$1,$2,$3,'{}',5,true,false)",
    )
    .bind(user.id)
    .bind(page)
    .bind(&doc)
    .execute(&api.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO journal_templates(id,user_id,name,document) VALUES(gen_random_uuid(),$1,'My starter',$2)")
        .bind(user.id).bind(&doc).execute(&api.db).await.unwrap();
    let (_, data) = api.get(&user, "/me/export", 200).await;
    for forbidden in [
        "object_key",
        "journal/",
        &other.id.to_string(),
        &foreign.to_string(),
    ] {
        assert!(!std::str::from_utf8(&data).unwrap().contains(forbidden));
    }
    let export: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(export["entries"].as_array().unwrap().len(), 2);
    assert_eq!(export["journal_revisions"][0]["version"], 5);
    assert_eq!(export["journal_templates"][0]["document"], doc);
    assert_eq!(export["journal_links"][0]["target_id"], json!(target));
    let assets = export["journal_assets"].as_array().unwrap();
    assert_eq!(assets.len(), 2);
    for id in [json!(asset), second["id"].clone()] {
        let record = assets.iter().find(|a| a["id"] == id).unwrap();
        let bytes = STANDARD
            .decode(record["png_base64"].as_str().unwrap())
            .unwrap();
        let uri = format!("/journal/assets/{}", id.as_str().unwrap());
        assert_eq!(bytes, api.get(&user, &uri, 200).await.1);
    }
    let key = api.key(asset).await;
    sqlx::query("DELETE FROM users WHERE id=$1")
        .bind(user.id)
        .execute(&api.db)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox WHERE template='delete_journal_asset' AND payload->>'key'=$1",
    )
    .bind(key)
    .fetch_one(&api.db)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn sweep_skips_inflight_attachments_and_rechecks_references_before_queueing_once() {
    let api = Api::boot().await;
    let user = api.user().await;
    let attached = api.asset(&user).await;
    let stale = api.asset(&user).await;
    let fresh = api.asset(&user).await;
    let key = api.key(stale).await;
    sqlx::query("UPDATE journal_assets SET orphaned_at=now()-interval '25 hours' WHERE id=ANY($1)")
        .bind(vec![attached, stale])
        .execute(&api.db)
        .await
        .unwrap();
    let mut writer = api.db.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO journal_templates(id,user_id,name,document)
        VALUES(gen_random_uuid(),$1,'Saved during sweep',$2)",
    )
    .bind(user.id)
    .bind(document(attached))
    .execute(&mut *writer)
    .await
    .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), sweep(&api.db))
        .await
        .unwrap()
        .unwrap();
    writer.commit().await.unwrap();
    api.get(&user, &format!("/journal/assets/{stale}"), 404)
        .await;
    // Model an inconsistent old orphan marker. The surviving reference wins.
    sqlx::query("UPDATE journal_assets SET orphaned_at=now()-interval '25 hours' WHERE id=$1")
        .bind(attached)
        .execute(&api.db)
        .await
        .unwrap();
    tokio::try_join!(sweep(&api.db), sweep(&api.db)).unwrap();
    for id in [attached, fresh] {
        api.get(&user, &format!("/journal/assets/{id}"), 200).await;
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE template='delete_journal_asset' AND sent_at IS NULL AND payload->>'key'=$1")
        .bind(key).fetch_one(&api.db).await.unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn storage_failure_rolls_back_asset_and_keeps_cleanup_durable() {
    let api = Api::boot().await;
    let user = api.user().await;
    // A file where the directory must be makes the local driver fail.
    std::fs::write(api.dir.join("journal"), b"blocked").unwrap();
    let start = Uuid::now_v7();
    let err = api
        .upload(&user, "image/png", encoded(ImageFormat::Png), 500)
        .await;
    assert!(!err.to_string().contains("journal/"));
    let queued: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM outbox WHERE id>$1 AND template='delete_journal_asset'
         AND sent_at IS NULL AND payload->>'key' LIKE 'journal/%.png' AND next_attempt_at>now())
         AND NOT EXISTS(SELECT FROM journal_assets WHERE user_id=$2)",
    )
    .bind(start)
    .bind(user.id)
    .fetch_one(&api.db)
    .await
    .unwrap();
    assert!(queued);
}

#[tokio::test]
async fn invalid_storage_paths_and_unowned_asset_references_fail_closed() {
    let api = Api::boot().await;
    let a = api.user().await;
    let b = api.user().await;
    let id = api.asset(&a).await;
    let page = api.page(&a, Some(document(id))).await;
    // Ownership is enforced for both covers and nested assets by the DB.
    let wrong_owner = sqlx::query(
        "INSERT INTO entries(id,user_id,body,document)
        VALUES(gen_random_uuid(),$1,'',$2)",
    )
    .bind(b.id)
    .bind(document(id))
    .execute(&api.db)
    .await
    .unwrap_err();
    assert!(
        wrong_owner
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    let original = api.key(id).await;
    sqlx::query("UPDATE journal_assets SET object_key=$2 WHERE id=$1")
        .bind(id)
        .bind(format!("journal/../{id}.png"))
        .execute(&api.db)
        .await
        .unwrap();
    std::fs::write(api.dir.join(format!("{id}.png")), b"private").unwrap();
    api.get(&a, &format!("/journal/assets/{id}"), 404).await;
    api.get(&a, &format!("/journal/pages/{page}/export?format=zip"), 404)
        .await;
    sqlx::query("UPDATE journal_assets SET object_key=$2 WHERE id=$1")
        .bind(id)
        .bind(original)
        .execute(&api.db)
        .await
        .unwrap();
    let (_, bytes) = api.get(&a, "/journal/assets/not-a-private-id", 400).await;
    assert!(!String::from_utf8_lossy(&bytes).contains("private"));
}
