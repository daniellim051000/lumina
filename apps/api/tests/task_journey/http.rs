use loco_rs::environment::Environment;
use lumina_api::{identity, targets};
use lumina_contracts::{Credentials, Login, Profile, Task, Tasks};
use reqwest::{Client, Method, RequestBuilder, Response, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

const ORIGIN: &str = "http://localhost:5318";

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Api {
    _server: Server,
    client: Client,
    root: String,
    db: PgPool,
}

impl Api {
    pub async fn start() -> Self {
        let db = std::env::var("TEST_DATABASE_URL").unwrap();
        targets::database(&Environment::Test, &db).unwrap();
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();
        // Server only. Leave outbox delivery and other background jobs stopped.
        let mut server = Server(
            Command::new(env!("CARGO_BIN_EXE_lumina-api"))
                .args(["start", "--no-banner", "-e", "test"])
                .env("PORT", addr.port().to_string())
                .env("BINDING", "127.0.0.1")
                .env("APP_ORIGIN", ORIGIN)
                .env("DATABASE_URL", &db)
                .env("MAIL_MODE", "mailpit")
                .env("MAILPIT_HOST", "127.0.0.1")
                .env_remove("OTEL_EXPORTER_OTLP_ENDPOINT")
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        timeout(Duration::from_secs(20), async {
            loop {
                assert!(
                    server.0.try_wait().unwrap().is_none(),
                    "API exited during startup"
                );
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
        .expect("API did not become ready");
        Self {
            _server: server,
            client,
            root: format!("http://{addr}/api/v1"),
            db: PgPool::connect(&db).await.unwrap(),
        }
    }

    async fn code(&self, email: &str, template: &str) -> String {
        sqlx::query_scalar("SELECT payload->>'code' FROM outbox WHERE recipient=$1 AND template=$2")
            .bind(email)
            .bind(template)
            .fetch_one(&self.db)
            .await
            .unwrap()
    }

    fn auth(&self, action: &str) -> RequestBuilder {
        self.client
            .post(format!("{}/auth/{action}", self.root))
            .header(header::ORIGIN, ORIGIN)
            .header("X-Lumina", "1")
    }

    pub async fn register(&self, project: Option<(&Session<'_>, &str)>) -> Credentials {
        let credentials = Credentials {
            email: format!("tasks-{}@lumina.test", Uuid::now_v7()),
            password: Uuid::now_v7().to_string(),
        };
        let email = &credentials.email;
        if let Some((owner, id)) = project {
            ok(owner.post(
                &format!("/projects/{id}/invitations"),
                json!({"email":email}),
            ))
            .await;
        } else {
            identity::admit(&self.db, email).await.unwrap();
        }
        let invitation = self.code(email, "invite").await;
        ok(self.auth("register").json(&json!({
            "name":"Task tester", "timezone":"Asia/Kuala_Lumpur", "email":email,
            "password":credentials.password, "invitation":invitation
        })))
        .await;
        let token = self.code(email, "verify").await;
        ok(self.auth("verify").json(&json!({"token":token}))).await;
        credentials
    }

    pub async fn web(&self, credentials: &Credentials) -> Session<'_> {
        let response = ok(self.auth("login").json(credentials)).await;
        let cookie = response.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        assert!(cookie.starts_with("lumina_session="));
        let login: Login = response.json().await.unwrap();
        assert!(login.bearer.is_none());
        Session {
            api: self,
            user: login.user,
            auth: Auth::Web(cookie),
        }
    }

    pub async fn mac(&self, credentials: &Credentials) -> Session<'_> {
        let login: Login = ok(self.auth("device").json(credentials))
            .await
            .json()
            .await
            .unwrap();
        Session {
            api: self,
            user: login.user,
            auth: Auth::Mac(login.bearer.unwrap()),
        }
    }
}

enum Auth {
    Web(String),
    Mac(String),
}

pub struct Session<'a> {
    api: &'a Api,
    pub user: Profile,
    auth: Auth,
}

impl Session<'_> {
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let req = self
            .api
            .client
            .request(method, format!("{}{path}", self.api.root));
        match &self.auth {
            Auth::Web(cookie) => req
                .header(header::COOKIE, cookie)
                .header(header::ORIGIN, ORIGIN),
            Auth::Mac(token) => req.bearer_auth(token),
        }
    }

    pub fn post(&self, path: &str, body: Value) -> RequestBuilder {
        self.request(Method::POST, path)
            .header("X-Lumina", "1")
            .json(&body)
    }

    pub fn put(&self, id: &str, body: Value) -> RequestBuilder {
        self.request(Method::PUT, &format!("/tasks/{id}"))
            .header("X-Lumina", "1")
            .json(&body)
    }

    pub async fn accept(&self) {
        let token = self.api.code(&self.user.email, "invite").await;
        ok(self.post("/invitations/accept", json!({"token":token}))).await;
    }

    pub async fn tasks(&self) -> Vec<Task> {
        let page: Tasks = ok(self.request(Method::GET, "/tasks"))
            .await
            .json()
            .await
            .unwrap();
        assert!(page.next_cursor.is_none());
        page.items
    }

    pub async fn task(&self, id: &str) -> Task {
        self.tasks()
            .await
            .into_iter()
            .find(|t| t.id == id)
            .expect("task missing on readback")
    }

    pub async fn events(&self) -> Events {
        let response = ok(self.request(Method::GET, "/events")).await;
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        let mut events = Events {
            response,
            pending: Vec::new(),
        };
        events.refresh().await; // Consume the immediate heartbeat before the mutation.
        events
    }
}

pub async fn ok(req: RequestBuilder) -> Response {
    req.send().await.unwrap().error_for_status().unwrap()
}

pub async fn rejected(req: RequestBuilder, status: u16) {
    let response = req.send().await.unwrap();
    assert_eq!(response.status(), status, "{}", response.url());
}

pub struct Events {
    response: Response,
    pending: Vec<u8>,
}

impl Events {
    pub async fn refresh(&mut self) {
        // HTTP chunks can split or combine events. Fail before the next 30s heartbeat.
        timeout(Duration::from_secs(5), async {
            loop {
                if let Some(end) = self.pending.windows(2).position(|w| w == b"\n\n") {
                    assert_eq!(&self.pending[..end], b"data: refresh");
                    self.pending.drain(..end + 2);
                    return;
                }
                let chunk = self
                    .response
                    .chunk()
                    .await
                    .unwrap()
                    .expect("SSE disconnected");
                self.pending.extend_from_slice(&chunk);
            }
        })
        .await
        .expect("missing SSE invalidation");
    }
}
