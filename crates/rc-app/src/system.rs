//! The health page and housekeeping.

use crate::access::{Permission, Scope};
use crate::catalog;
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use crate::queue;
use crate::settings::{Place, effective};
use jiff::SignedDuration;
use rc_db::Time;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct Health {
    pub jobs_waiting: i64,
    /// Age of the oldest job that should have started already, in seconds. Growing means no worker is running.
    pub oldest_wait: i64,
    pub events_waiting: i64,
    pub failed: Vec<Failed>,
    pub modules: Vec<ModuleState>,
    pub last_backup: Option<BackupView>,
    pub schedules: Vec<ScheduleView>,
}
/// A job or a delivery that ran out of attempts and waits for a person.
#[derive(Serialize, utoipa::ToSchema)]
pub struct Failed {
    /// Pass it to `retry`.
    pub id: String,
    pub what: String,
    pub attempts: i32,
    pub error: Option<String>,
    pub at: Option<Time>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ModuleState {
    pub id: String,
    pub state: String,
    pub last_error: Option<String>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct BackupView {
    pub started_at: Time,
    pub status: String,
    pub bytes: Option<i64>,
    pub verified_at: Option<Time>,
    pub error: Option<String>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ScheduleView {
    pub kind: String,
    pub module_id: Option<String>,
    pub cron: String,
    pub next_run_at: Time,
    pub last_run_at: Option<Time>,
}

pub async fn ping(app: &App) -> Result<()> {
    sqlx::query("select 1").execute(&app.db).await?;
    Ok(())
}

pub struct GetHealth;
impl Query for GetHealth {
    type Output = Health;
    const PERMISSION: Permission = Permission::SystemRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Health> {
        let jobs = sqlx::query!(
            "select count(*) as \"n!\", coalesce(extract(epoch from now() - min(run_at)), 0)::bigint as \"age!\" from job j where status = 'queued' and run_at <= now()
               and (kind <> 'module.task' or exists (select from module m where m.id = j.payload->>'module' and m.state in ('active', 'degraded')))"
        )
        .fetch_one(ctx.db)
        .await?;
        let events_waiting = sqlx::query_scalar!(
            "select (select count(*) from event_outbox where dispatched_at is null) + (select count(*) from event_delivery where status = 'pending') as \"n!\""
        )
        .fetch_one(ctx.db)
        .await?;
        let failed = sqlx::query_as!(
            Failed,
            "select * from (
                select 'job:' || id as \"id!\", kind as \"what!\", attempts as \"attempts!\", last_error as error, finished_at as at from job where status = 'dead'
                union all
                select 'event:' || d.event_id || ':' || d.subscriber, e.kind || ' → ' || d.subscriber, d.attempts, d.last_error, d.finished_at
                from event_delivery d join event_outbox e on e.id = d.event_id where d.status = 'dead'
             ) x order by 5 desc nulls last limit 100"
        )
        .fetch_all(ctx.db)
        .await?;
        Ok(Health {
            jobs_waiting: jobs.n,
            oldest_wait: jobs.age,
            events_waiting,
            failed,
            modules: sqlx::query_as!(ModuleState, "select id, state, last_error from module where state <> 'uninstalled' order by id")
                .fetch_all(ctx.db)
                .await?,
            last_backup: sqlx::query_as!(
                BackupView,
                "select started_at, status, bytes, verified_at, error from backup_run order by id desc limit 1"
            )
            .fetch_optional(ctx.db)
            .await?,
            schedules: sqlx::query_as!(
                ScheduleView,
                "select kind, module_id, cron, next_run_at, last_run_at from schedule where enabled order by next_run_at"
            )
            .fetch_all(ctx.db)
            .await?,
        })
    }
}

/// Gives a failed job or delivery a fresh set of attempts, or drops it.
pub struct ResolveFailed {
    pub id: String,
    pub retry: bool,
}
impl Command for ResolveFailed {
    type Output = ();
    const NAME: &'static str = "system.resolve_failed";
    const PERMISSION: Permission = Permission::SystemManage;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let bad = || AppError::NotFound("failed work");
        let n = if let Some(id) = self.id.strip_prefix("job:") {
            let id: Uuid = id.parse().map_err(|_| bad())?;
            sqlx::query!(
                "update job j set status = case when $2 and not exists
                        (select from job q where q.kind = j.kind and q.unique_key = j.unique_key and q.status = 'queued') then 'queued' else 'done' end,
                    attempts = 0, run_at = now(), finished_at = now()
                 where id = $1 and status = 'dead'",
                id,
                self.retry
            )
            .execute(&mut *ctx.db)
            .await?
        } else {
            let (id, subscriber) = self.id.strip_prefix("event:").and_then(|r| r.split_once(':')).ok_or_else(bad)?;
            let id: Uuid = id.parse().map_err(|_| bad())?;
            sqlx::query!(
                "update event_delivery set status = case when $3 then 'pending' else 'done' end, attempts = 0, next_attempt_at = now()
                 where event_id = $1 and subscriber = $2 and status = 'dead'",
                id,
                subscriber,
                self.retry
            )
            .execute(&mut *ctx.db)
            .await?
        };
        if n.rows_affected() == 0 {
            return Err(bad());
        }
        queue::wake(&mut *ctx.db).await?;
        ctx.audit(Self::NAME, Some(("work", self.id.clone())), Some(json!({ "retry": self.retry }))).await
    }
}

/// Deletes what nobody needs any more. Runs daily.
pub struct Cleanup;
impl Command for Cleanup {
    type Output = ();
    const NAME: &'static str = "system.cleanup";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let keep = effective(&mut *ctx.db, "core.audit", Place::default()).await?["keep_days"].as_i64().unwrap_or(730);
        let (now, month) = (ctx.now, ctx.now - SignedDuration::from_hours(24 * 30));
        sqlx::query!("delete from session where expires_at < $1", now).execute(&mut *ctx.db).await?;
        sqlx::query!("delete from auth_token where expires_at < $1", now).execute(&mut *ctx.db).await?;
        sqlx::query!(
            "delete from auth_throttle where updated_at < case when key like 'known:%' then $2::timestamptz else $1::timestamptz end",
            now - SignedDuration::from_hours(24 * 2),
            now - SignedDuration::from_hours(24 * 90)
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("delete from job where status = 'done' and finished_at < $1", now - SignedDuration::from_hours(24 * 7))
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!("delete from module_log where at < $1", month).execute(&mut *ctx.db).await?;
        // Lines of a file are needed while somebody may look at the errors.
        sqlx::query!("delete from import_run where created_at < $1 and state <> 'running'", month).execute(&mut *ctx.db).await?;
        sqlx::query!("delete from module_kv where expires_at < $1", now).execute(&mut *ctx.db).await?;
        sqlx::query!("delete from audit_log where at < $1", now - SignedDuration::from_hours(24 * keep)).execute(&mut *ctx.db).await?;
        crate::cart::forget_old(ctx).await?;
        crate::storefront::checkout::forget_old(ctx).await?;
        // Where an order came from matters only while somebody may ask whether it is a fraud.
        sqlx::query!(
            "update sales_order set customer_ip = null where customer_ip is not null and placed_at < $1",
            now - SignedDuration::from_hours(24 * 90)
        )
        .execute(&mut *ctx.db)
        .await?;
        // Deliveries go together with the event. Unfinished ones keep it.
        sqlx::query!(
            "delete from event_outbox e where dispatched_at < $1 and not exists (select from event_delivery d where d.event_id = e.id and d.status <> 'done')",
            month
        )
        .execute(&mut *ctx.db)
        .await?;
        Ok(())
    }
}

/// Schedules that every installation has. Called when a process starts.
pub async fn ensure_schedules(app: &App) -> Result<()> {
    let mut db = app.db.acquire().await?;
    crate::worker::schedule(&mut db, "core.cleanup", None, "17 4 * * *", "UTC").await?;
    crate::worker::schedule(&mut db, crate::order::EXPIRE, None, "*/10 * * * *", "UTC").await?;
    crate::settings::schedule_backup(&mut db).await
}

/// Adds the core's own job handlers.
pub fn register(w: crate::worker::Worker) -> crate::worker::Worker {
    w.job("core.cleanup", |app, _, lease| {
        Box::pin(async move { Ok(app.execute_leased(&crate::worker::who(lease), &Cleanup, lease).await?) })
    })
    .job(crate::order::EXPIRE, |app, _, lease| {
        Box::pin(async move {
            let cancelled = crate::order::expire(app, &crate::worker::who(lease)).await?;
            if cancelled > 0 {
                tracing::info!(cancelled, "orders that nobody has paid in time");
            }
            Ok(())
        })
    })
    .job(catalog::product::REFRESH, |app, job, lease| {
        Box::pin(async move {
            let whose = serde_json::from_value(job.payload.clone()).map_err(AppError::from)?;
            let mut portion = catalog::product::RefreshPortion { whose, after: None };
            loop {
                portion.after = app.execute(&crate::worker::who(lease), &portion).await?;
                if portion.after.is_none() {
                    return Ok(());
                }
            }
        })
    })
    .job(catalog::ready::MEND, |app, _, lease| {
        Box::pin(async move {
            let mended = catalog::ready::mend(app, &crate::worker::who(lease)).await?;
            if mended > 0 {
                tracing::info!(mended, "the storefront had fallen behind the catalogue");
            }
            Ok(())
        })
    })
    .job(catalog::transfer::IMPORT, |app, job, lease| {
        Box::pin(async move {
            let Some(run) = job.payload["run"].as_str().and_then(|r| r.parse().ok()) else { return Ok(()) };
            Ok(app.execute_leased(&crate::worker::who(lease), &catalog::transfer::ImportPortion { run }, lease).await?)
        })
    })
    .job("core.delete_file", |app, job, _| {
        Box::pin(async move {
            let key = job.payload["key"].as_str().unwrap_or_default();
            app.files.delete(key).await.map_err(AppError::from)?;
            Ok(crate::thumbnail::delete(app, key).await?)
        })
    })
}
