//! Jobs: taking, doing, finishing, rescuing.

use super::{Job, JobError, JobHandler, Lease, MODULE_TASK, Of, Worker, backoff, guarded, storable};
use crate::error::Result;
use sqlx::{PgConnection, PgPool};
use tracing::Instrument;
use uuid::Uuid;

impl Worker {
    /// `module = None` takes jobs of the core.
    pub(super) async fn claim_jobs(&self, module: Option<&str>, limit: i64) -> Result<Vec<(JobHandler, Job, Lease)>> {
        if self.jobs.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let kinds: Vec<String> = self.jobs.keys().filter(|k| (k.as_str() == MODULE_TASK) == module.is_some()).cloned().collect();
        let rows = sqlx::query!(
            r#"update job set status = 'running', attempts = attempts + 1, locked_by = $1, locked_until = now() + $2 * interval '1 second'
               where id in (
                   select id from job j where status = 'queued' and run_at <= now() and kind = any($3)
                     and ($5::text is null or payload->>'module' = $5)
                     and (unique_key is null or not exists (
                         select from job r where r.kind = j.kind and r.unique_key = j.unique_key and r.status = 'running'))
                   order by priority, run_at limit $4 for update skip locked)
               returning id, kind, payload, attempts"#,
            self.id,
            self.lease.as_secs_f64(),
            &kinds,
            limit,
            module
        )
        .fetch_all(&self.app.db)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let h = self.jobs.get(&r.kind)?.clone();
                let lease = Lease::new(Of::Job(r.id), r.attempts);
                Some((h, Job { id: r.id, kind: r.kind, payload: r.payload, attempt: r.attempts }, lease))
            })
            .collect())
    }

    pub(super) async fn perform(&self, handler: JobHandler, job: Job, lease: Lease) {
        let (began, kind) = (std::time::Instant::now(), job.kind.clone());
        let span = tracing::info_span!("job", kind, id = %job.id);
        let result = self.attempt(handler, job, lease).instrument(span).await;
        metrics::counter!("rustcart_jobs_total", "kind" => kind.clone(), "result" => result).increment(1);
        metrics::histogram!("rustcart_job_seconds", "kind" => kind).record(began.elapsed());
    }
    /// What has become of it, in a word.
    async fn attempt(&self, handler: JobHandler, job: Job, lease: Lease) -> &'static str {
        // Both are polled together. Waiting for the renewal inside the loop once stopped the job itself, and
        // since the job's own transaction may hold the very row being renewed, both waited forever.
        let result = tokio::select! {
            r = guarded(handler(&self.app, &job, &lease)) => r,
            _ = self.keep_lease(&job, &lease) => {
                tracing::warn!(job = %job.id, kind = job.kind, "lease lost, giving up");
                return "lost";
            }
        };
        if let Err(e) = self.settle(&lease, result).await {
            let fatal = matches!(e, JobError::Fatal(_));
            tracing::warn!(job = %job.id, kind = job.kind, attempt = job.attempt, fatal, error = %e, "job failed");
            let saved = async {
                let mut db = self.app.db.acquire().await?;
                put_back(&mut db, job.id, lease.attempt, fatal, &storable(&e), backoff(self.first_pause, lease.attempt)).await
            };
            if let Err(e) = saved.await {
                tracing::error!(error = %e, "cannot save a failed job, the lease will run out");
            }
            return "failed";
        }
        "done"
    }

    /// Prolongs the lease while the job runs. Returns only if somebody else has taken the job.
    pub(super) async fn keep_lease(&self, job: &Job, lease: &Lease) {
        let mut renew = tokio::time::interval(self.lease / 3);
        renew.tick().await;
        loop {
            renew.tick().await;
            let still_mine = sqlx::query_scalar!(
                "with mine as (
                    update job set locked_until = now() + $3 * interval '1 second' where id = $1 and attempts = $2 and status = 'running' returning id)
                 select exists (select from mine) or exists (select from job where id = $1 and attempts = $2) as \"yes!\"",
                job.id,
                lease.attempt,
                self.lease.as_secs_f64()
            )
            .fetch_one(&self.app.db)
            .await;
            // A failed query is not a reason to give up: the lease has two more chances.
            if matches!(still_mine, Ok(false)) {
                return;
            }
        }
    }
}

/// Returns a job to the queue, or gives it up. If an equal job has been queued meanwhile, it will do the
/// work: two of them cannot wait at once.
async fn put_back(db: &mut PgConnection, id: Uuid, attempt: i32, fatal: bool, error: &str, pause: f64) -> Result<()> {
    sqlx::query!(
        "update job j set status = c.status, finished_at = case when c.status <> 'queued' then now() end,
            run_at = now() + $5 * interval '1 second', last_error = left($4, 2000), locked_by = null, locked_until = null
         from (select id, case when $3 or attempts >= max_attempts then 'dead'
                               when exists (select from job q where q.kind = w.kind and q.unique_key = w.unique_key and q.status = 'queued') then 'done'
                               else 'queued' end as status
               from job w where id = $1) c
         where j.id = c.id and j.attempts = $2 and j.status = 'running'",
        id,
        attempt,
        fatal,
        error,
        pause
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Takes back jobs of dead workers. One by one: two equal ones may have been running at the same time.
pub(super) async fn recover(db: &PgPool) -> Result<()> {
    let mut tx = db.begin().await?;
    let lost = sqlx::query!(
        "select id, attempts from job where status = 'running' and locked_until < now() order by id limit 1000 for update skip locked"
    )
    .fetch_all(&mut *tx)
    .await?;
    for j in &lost {
        put_back(&mut tx, j.id, j.attempts, false, "the worker disappeared", 0.0).await?;
    }
    tx.commit().await?;
    if !lost.is_empty() {
        tracing::warn!(jobs = lost.len(), "took over jobs of a dead worker");
    }
    Ok(())
}
