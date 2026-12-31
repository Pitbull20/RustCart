//! Jobs by the clock.

use super::MODULE_TASK;
use crate::error::{AppError, Result};
use crate::queue::{self, NewJob};
use croner::parser::{CronParser, Seconds, Year};
use jiff::tz::TimeZone;
use rc_db::Time;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Next run strictly after `after`, in the schedule's own time zone.
pub fn next_run(cron: &str, timezone: &str, after: Time) -> Result<Time> {
    let bad = |e: String| AppError::invalid("bad_schedule", "cron", e);
    let tz = TimeZone::get(timezone).map_err(|_| bad(format!("unknown time zone {timezone}")))?;
    // Five fields only. With a year a schedule ends one day, and with seconds it fires every second.
    let parser = CronParser::builder().seconds(Seconds::Disallowed).year(Year::Disallowed).build();
    let cron = parser.parse(cron).map_err(|e| bad(e.to_string()))?;
    let next = cron.find_next_occurrence(&after.0.to_zoned_datetime(tz), false).map_err(|e| bad(e.to_string()))?;
    Ok(next.timestamp().into())
}

/// Creates or updates a schedule. An unchanged one keeps its next run.
pub async fn schedule(db: &mut PgConnection, kind: &str, module: Option<&str>, cron: &str, timezone: &str) -> Result<()> {
    let next = next_run(cron, timezone, Time::now())?;
    sqlx::query!(
        "insert into schedule (id, kind, module_id, cron, timezone, next_run_at) values ($1, $2, $3, $4, $5, $6)
         on conflict (kind, module_id) do update set cron = excluded.cron, timezone = excluded.timezone, next_run_at = excluded.next_run_at, enabled = true
         where (schedule.cron, schedule.timezone) is distinct from (excluded.cron, excluded.timezone)",
        Uuid::now_v7(),
        kind,
        module,
        cron,
        timezone,
        next
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Turns due schedules into jobs. Runs missed while the shop was down collapse into one.
pub(super) async fn tick(db: &PgPool) -> Result<()> {
    let mut tx = db.begin().await?;
    let due = sqlx::query!(
        "select id, kind, module_id, cron, timezone from schedule where enabled and next_run_at <= now() for update skip locked"
    )
    .fetch_all(&mut *tx)
    .await?;
    for s in due {
        // One schedule that has no next run must not stop the others.
        let next = match next_run(&s.cron, &s.timezone, Time::now()) {
            Ok(n) => n,
            Err(e) => {
                tracing::error!(kind = s.kind, module = s.module_id, cron = s.cron, error = %e, "the schedule is switched off");
                sqlx::query!("update schedule set enabled = false where id = $1", s.id).execute(&mut *tx).await?;
                continue;
            }
        };
        let job = match &s.module_id {
            Some(m) => NewJob::new(MODULE_TASK, json!({ "module": m, "task": s.kind })),
            None => NewJob::new(&s.kind, json!({})),
        };
        queue::enqueue(&mut tx, job.unique(format!("schedule:{}", s.id))).await?;
        sqlx::query!("update schedule set next_run_at = $2, last_run_at = now() where id = $1", s.id, next).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
