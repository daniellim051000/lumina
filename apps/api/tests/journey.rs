//! Real worker, API, local Postgres and Mailpit. Runs separately from request-level tests
//! because it consumes the test outbox. No hosted credentials or Internet access required.
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn inbox(client: &Client, address: &str, subject: &str) -> String {
    let mail = "http://127.0.0.1:8025/api/v1";
    timeout(Duration::from_secs(60), async {
        loop {
            let search: Value = client
                .get(format!("{mail}/search"))
                .query(&[("query", format!("to:{address}"))])
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(row) = search["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["Subject"] == subject)
            {
                let id = row["ID"].as_str().unwrap();
                let msg: Value = client
                    .get(format!("{mail}/message/{id}"))
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                assert_eq!(msg["To"][0]["Address"], address);
                assert!(!msg["HTML"].as_str().unwrap().is_empty());
                break msg["Text"].as_str().unwrap().to_string();
            }
            sleep(Duration::from_millis(600)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Mailpit did not receive {subject}"))
}

fn code<'a>(text: &'a str, action: &str) -> &'a str {
    let needle = format!("#{action}=");
    let value = text
        .lines()
        .find_map(|line| line.split_once(&needle).map(|(_, value)| value))
        .expect("mail must include its action link");
    assert!(
        !value.is_empty() && text.lines().any(|line| line == value),
        "missing or inconsistent copyable code"
    );
    value
}

async fn json_response(req: RequestBuilder) -> Value {
    req.header("X-Lumina", "1")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires a dedicated local test DB and Mailpit, run just journey"]
async fn account_to_reminder_and_two_device_focus() {
    let db = std::env::var("TEST_DATABASE_URL").unwrap();
    let url = url::Url::parse(&db).unwrap();
    assert!(
        matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
            && url.path().ends_with("_test")
            && url.query().is_none()
    );
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let root = format!("http://{addr}/api/v1");
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_lumina-api"))
            .args(["start", "--server-and-worker", "--no-banner", "-e", "test"])
            .env("PORT", addr.port().to_string())
            .env("BINDING", "127.0.0.1")
            .env("MAIL_MODE", "mailpit")
            .env("MAILPIT_HOST", "127.0.0.1")
            .env_remove("OTEL_EXPORTER_OTLP_ENDPOINT")
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    timeout(Duration::from_secs(12), async {
        loop {
            assert!(server.0.try_wait().unwrap().is_none());
            if let Ok(r) = client
                .get(format!("http://{addr}/health/ready"))
                .send()
                .await
                && r.status().is_success()
            {
                break;
            }
            sleep(Duration::from_millis(80)).await;
        }
    })
    .await
    .unwrap();
    let email = format!("journey-{}@lumina.test", Uuid::now_v7());
    let credentials = json!({"email":email,"password":Uuid::now_v7().to_string()});
    assert!(
        Command::new(env!("CARGO_BIN_EXE_lumina-admit"))
            .env("DATABASE_URL", db)
            .env("LOCO_ENV", "test")
            .arg(&email)
            .status()
            .unwrap()
            .success()
    );
    let invite = inbox(&client, &email, "Your Lumina invitation").await;
    let mut reg = credentials.clone();
    reg["invitation"] = json!(code(&invite, "invite"));
    reg["name"] = json!("Test reader");
    reg["timezone"] = json!("Asia/Kuala_Lumpur");
    json_response(client.post(format!("{root}/auth/register")).json(&reg)).await;
    let verification = inbox(&client, &email, "Verify your Lumina email").await;
    json_response(
        client
            .post(format!("{root}/auth/verify"))
            .json(&json!({"token":code(&verification,"verify")})),
    )
    .await;
    let browser = client
        .post(format!("{root}/auth/login"))
        .header("X-Lumina", "1")
        .json(&credentials)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let cookie = browser.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let native = json_response(
        client
            .post(format!("{root}/auth/device"))
            .json(&credentials),
    )
    .await;
    let bearer = native["bearer"].as_str().unwrap();
    let mut stream = client
        .get(format!("{root}/events"))
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    stream.chunk().await.unwrap().unwrap();
    let task=json_response(client.post(format!("{root}/tasks")).header("Cookie",&cookie)
        .json(&json!({"title":"Private fixture","notes":"","priority":1,"completed":false,"labels":[],"recurrence":"none","reminder_at":chrono::Utc::now().to_rfc3339()}))).await;
    let event = timeout(Duration::from_secs(10), stream.chunk())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&event).contains("refresh"));
    drop(stream);
    let tasks = json_response(client.get(format!("{root}/tasks")).bearer_auth(bearer)).await;
    assert_eq!(tasks["items"][0]["id"], task["id"]);
    let focus = json_response(
        client
            .post(format!("{root}/focus"))
            .header("Cookie", &cookie)
            .json(&json!({"kind":"work","request_id":Uuid::now_v7(),"task_id":task["id"]})),
    )
    .await;
    let id = focus["session"]["id"].as_str().unwrap();
    json_response(
        client
            .post(format!("{root}/focus/{id}/action"))
            .bearer_auth(bearer)
            .json(&json!({"action":"pause","version":focus["session"]["version"]})),
    )
    .await;
    let synced = json_response(
        client
            .get(format!("{root}/focus"))
            .header("Cookie", &cookie),
    )
    .await;
    assert_eq!(synced["session"]["status"], "paused");
    let reminder = inbox(&client, &email, "Lumina reminder").await;
    assert!(!reminder.contains("Private fixture"));
    json_response(
        client
            .post(format!("{root}/me/delete"))
            .bearer_auth(bearer)
            .json(&json!({"password":credentials["password"]})),
    )
    .await;
    assert_eq!(
        client
            .get(format!("{root}/me"))
            .header("Cookie", cookie)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}
