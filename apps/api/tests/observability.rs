//! Exercise the actual service and its OTLP exporter against a local, isolated collector.
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

struct Service(Child);
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn telemetry_has_route_templates_without_private_fields() {
    let collector = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&collector)
        .await;
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut process = Command::new(env!("CARGO_BIN_EXE_lumina-api"));
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("OTEL_") {
            process.env_remove(key);
        }
    }
    let mut server = Service(
        process
            .args(["start", "--no-banner", "-e", "test"])
            .env("PORT", address.port().to_string())
            .env("BINDING", "127.0.0.1")
            .env("MAIL_MODE", "mailpit")
            .env("OTEL_EXPORTER_OTLP_ENDPOINT", collector.uri())
            .env("OTEL_METRIC_EXPORT_INTERVAL", "200")
            .env("OTEL_BSP_SCHEDULE_DELAY", "200")
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    timeout(Duration::from_secs(15), async {
        loop {
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "test service exited"
            );
            if let Ok(r) = client
                .get(format!("http://{address}/health/ready"))
                .send()
                .await
                && r.status().is_success()
            {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("service readiness");
    let id = uuid::Uuid::now_v7().to_string();
    let result = client
        .put(format!(
            "http://{address}/api/v1/journal/{id}?q=private-search"
        ))
        .header("X-Lumina", "1")
        .bearer_auth("private-credential")
        .json(&serde_json::json!({"body":"private-reflection","tags":[],"version":1}))
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 401);
    timeout(Duration::from_secs(10), async {
        loop {
            let mut metrics = false;
            let mut traces = false;
            for req in collector.received_requests().await.unwrap() {
                let payload = String::from_utf8_lossy(&req.body);
                assert!(!payload.contains("private-") && !payload.contains(&id));
                if payload.contains("journal/{id}") {
                    metrics |= req.url.path() == "/v1/metrics"
                        && payload.contains("http.server.request.duration");
                    traces |= req.url.path() == "/v1/traces";
                }
            }
            if metrics && traces {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("did not receive both metrics and traces");
}
