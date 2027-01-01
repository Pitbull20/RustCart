//! Numbers for Prometheus, on an address of their own.

use crate::{Result, VERSION, backup};
use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use metrics::gauge;
use rc_app::{App, Who, system};
use rc_infra::Config;
use std::time::Duration;

/// The database may be what is broken, and the rest of the numbers is needed even more then.
const PATIENCE: Duration = Duration::from_secs(2);

/// Nothing if the owner has not asked for it.
pub async fn serve(app: &App, config: &Config) -> Result {
    let Some(address) = config.telemetry.metrics else { return Ok(()) };
    let handle = rc_infra::telemetry::count()?;
    gauge!("rustcart_info", "version" => VERSION).set(1.0);
    let listener = tokio::net::TcpListener::bind(address).await.map_err(|e| {
        format!("telemetry.metrics {address}: {e}. A worker on the same machine needs an address of its own, RUSTCART__TELEMETRY__METRICS")
    })?;
    tracing::info!(address = %listener.local_addr()?, "metrics");
    // Times are kept one by one until somebody looks at them, and nobody may be looking.
    let upkeep = handle.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            upkeep.run_upkeep();
        }
    });
    let app = app.clone();
    let page = move || async move {
        let up = tokio::time::timeout(PATIENCE, look(&app)).await.is_ok_and(|r| r.is_ok());
        gauge!("rustcart_database_up").set(if up { 1.0 } else { 0.0 });
        (StatusCode::OK, [("content-type", "text/plain; version=0.0.4; charset=utf-8")], handle.render())
    };
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, Router::new().route("/metrics", get(page))).await {
            tracing::error!(error = %e, "metrics have stopped");
        }
    });
    Ok(())
}

/// What is not counted by itself but asked for.
async fn look(app: &App) -> Result {
    let idle = app.db.num_idle();
    gauge!("rustcart_database_connections", "state" => "idle").set(idle as f64);
    gauge!("rustcart_database_connections", "state" => "busy").set(f64::from(app.db.size()) - idle as f64);
    let h = app.query(&Who::system(), &system::GetHealth).await?;
    gauge!("rustcart_jobs_waiting").set(h.jobs_waiting as f64);
    gauge!("rustcart_oldest_job_wait_seconds").set(h.oldest_wait as f64);
    gauge!("rustcart_events_waiting").set(h.events_waiting as f64);
    gauge!("rustcart_failed_for_good").set(h.failed.len() as f64);
    for m in h.modules {
        let up = if m.state == "active" { 1.0 } else { 0.0 };
        gauge!("rustcart_module_up", "module" => m.id).set(up);
    }
    if let Some(age) = backup::age_of_last_checked(app).await? {
        gauge!("rustcart_backup_age_seconds").set(age.as_secs_f64());
    }
    Ok(())
}
