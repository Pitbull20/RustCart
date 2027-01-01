//! What the program tells about itself: the journal, numbers and traces.

use crate::config::{Log, Telemetry};
use metrics_exporter_prometheus::{BuildError, Matcher, PrometheusBuilder, PrometheusHandle};
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use std::time::Duration;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// Sends what is left of the traces when it is dropped.
#[derive(Default)]
pub struct Guard(Option<SdkTracerProvider>);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(p) = &self.0
            && let Err(e) = p.shutdown_with_timeout(Duration::from_secs(5))
        {
            eprintln!("the last traces are lost: {e}");
        }
    }
}

/// The level of the journal is set by `RUST_LOG`, `info` by default.
pub fn init(format: Log, telemetry: &Telemetry) -> Result<Guard, Box<dyn std::error::Error>> {
    let provider = telemetry.traces.as_ref().map(traces).transpose()?;
    // Without what the sender does itself, or every trace would make another one.
    let traced = provider.as_ref().map(|p| {
        tracing_opentelemetry::layer().with_tracer(p.tracer("rustcart")).with_filter(EnvFilter::new("info,sqlx=warn,hyper=off,reqwest=off"))
    });
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let colours = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let journal = tracing_subscriber::fmt::layer().with_ansi(colours).with_writer(std::io::stderr);
    let journal = match format {
        Log::Text => journal.with_filter(filter).boxed(),
        Log::Json => journal.json().with_filter(filter).boxed(),
    };
    // A repeated call in tests is not an error.
    let _ = tracing_subscriber::registry().with(traced).with(journal).try_init();
    Ok(Guard(provider))
}
/// A collector may live inside of another address, `https://host/otlp`.
fn receiver(collector: &url::Url) -> String {
    let mut url = collector.clone();
    url.set_path(&format!("{}/v1/traces", collector.path().trim_end_matches('/')));
    url.into()
}
fn traces(collector: &url::Url) -> Result<SdkTracerProvider, Box<dyn std::error::Error>> {
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_endpoint(receiver(collector))
        .with_timeout(Duration::from_secs(5))
        .build()?;
    let who = Resource::builder().with_service_name("rustcart").build();
    Ok(SdkTracerProvider::builder().with_batch_exporter(exporter).with_resource(who).build())
}

/// Begins to count. Without it every number costs nothing and goes nowhere.
pub fn count() -> Result<PrometheusHandle, BuildError> {
    /// From a page out of memory to a report that nobody waits for.
    const SECONDS: &[f64] = &[0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];
    PrometheusBuilder::new().set_buckets_for_metric(Matcher::Suffix("_seconds".into()), SECONDS)?.install_recorder()
}

#[cfg(test)]
mod tests {
    use super::receiver;

    #[test]
    fn a_collector_keeps_its_path() {
        for (given, asked) in [
            ("http://127.0.0.1:4318", "http://127.0.0.1:4318/v1/traces"),
            ("https://host/otlp", "https://host/otlp/v1/traces"),
            ("https://host/otlp/", "https://host/otlp/v1/traces"),
            ("https://host/otlp?token=x", "https://host/otlp/v1/traces?token=x"),
        ] {
            assert_eq!(receiver(&given.parse().unwrap()), asked);
        }
    }
}
