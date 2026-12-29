//! OTLP/HTTP is opt-in. Only bounded route templates and aggregate values leave the service.
use opentelemetry::{
    KeyValue, global,
    metrics::Histogram,
    trace::{Span, SpanKind, Status, Tracer},
};
use opentelemetry_otlp::{MetricExporter, SpanExporter};
use opentelemetry_sdk::{Resource, metrics::SdkMeterProvider, trace::SdkTracerProvider};
use sqlx::PgPool;
use std::{sync::LazyLock, time::Duration};

pub struct Providers(SdkTracerProvider, SdkMeterProvider);

impl Providers {
    pub fn start() -> loco_rs::Result<Option<Self>> {
        if !enabled() {
            return Ok(None);
        }
        let resource = Resource::builder()
            .with_service_name("lumina-api")
            .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
            .build();
        let spans = SpanExporter::builder()
            .with_http()
            .build()
            .map_err(|_| loco_rs::Error::Message("Check OTLP trace configuration".into()))?;
        let metrics = MetricExporter::builder()
            .with_http()
            .build()
            .map_err(|_| loco_rs::Error::Message("Check OTLP metrics configuration".into()))?;
        let traces = SdkTracerProvider::builder()
            .with_resource(resource.clone())
            .with_batch_exporter(spans)
            .build();
        let meters = SdkMeterProvider::builder()
            .with_resource(resource)
            .with_periodic_exporter(metrics)
            .build();
        global::set_tracer_provider(traces.clone());
        global::set_meter_provider(meters.clone());
        Ok(Some(Self(traces, meters)))
    }
    pub fn shutdown(self) {
        if self.0.shutdown().is_err() {
            tracing::warn!("trace flush failed");
        }
        if self.1.shutdown().is_err() {
            tracing::warn!("metric flush failed");
        }
    }
}

fn enabled() -> bool {
    std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").is_ok_and(|s| !s.is_empty())
}

static DURATION: LazyLock<Histogram<f64>> = LazyLock::new(|| {
    global::meter("lumina.http")
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .build()
});

pub fn request(method: &str, route: &str) -> impl FnOnce(u16, Duration) {
    let tracer = global::tracer("lumina.http");
    let mut span = tracer
        .span_builder(format!("{method} {route}"))
        .with_kind(SpanKind::Server)
        .start(&tracer);
    let method = method.to_owned();
    let route = route.to_owned();
    move |status, elapsed| {
        let fields = [
            KeyValue::new("http.request.method", method),
            KeyValue::new("http.route", route),
            KeyValue::new("http.response.status_code", i64::from(status)),
        ];
        DURATION.record(elapsed.as_secs_f64(), &fields);
        span.set_attributes(fields);
        if status >= 500 {
            span.set_status(Status::error("Server error"));
        }
        span.end();
    }
}

pub fn observe_queue(db: PgPool) {
    if !enabled() {
        return;
    }
    let meter = global::meter("lumina.worker");
    let waiting = meter.i64_gauge("lumina.mail.pending").build();
    let oldest = meter.f64_gauge("lumina.mail.oldest").with_unit("s").build();
    let failed = meter.i64_gauge("lumina.mail.failed_24h").build();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        while !db.is_closed() {
            tick.tick().await;
            let row = sqlx::query_as::<_, (i64, f64, i64)>(
                "SELECT count(*),coalesce(extract(epoch FROM now()-min(created_at)),0)::float8,
                    (SELECT count(*) FROM outbox WHERE failed_at>=now()-interval '1 day')
                 FROM outbox WHERE sent_at IS NULL AND failed_at IS NULL",
            )
            .fetch_one(&db)
            .await;
            if let Ok((size, age, failures)) = row {
                waiting.record(size, &[]);
                oldest.record(age, &[]);
                failed.record(failures, &[]);
            } else {
                tracing::warn!("could not collect outbox metrics");
            }
        }
    });
}
