//! Events, jobs and the schedule. Any number of workers may run side by side.
//!
//! * Work is *leased*, not locked: no transaction stays open while a handler talks to the network.
//!   A worker that dies simply lets the lease run out.
//! * Effects in our database happen exactly once: finishing the job is part of the same transaction,
//!   see [`App::execute_leased`]. Effects outside happen at least once, so handlers pass the job id
//!   along as an idempotency key.

mod deliveries;
mod jobs;
mod lease;
mod modules;
mod schedule;

pub use lease::Lease;
pub use modules::{MODULE_TASK, ModuleWork, RunningModules};
pub use schedule::{next_run, schedule};

use crate::access::Who;
use crate::error::{AppError, Result};
use crate::exec::App;
use crate::queue::CHANNEL;
use futures::FutureExt;
use futures::future::BoxFuture;
use lease::Of;
use modules::Slots;
use rc_db::Time;
use serde_json::Value;
use sqlx::postgres::PgListener;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// Try again later.
    #[error("{0}")]
    Retry(String),
    /// Trying again is pointless: goes straight to `dead` and to the owner's attention.
    #[error("{0}")]
    Fatal(String),
}
impl From<AppError> for JobError {
    fn from(e: AppError) -> Self {
        match e {
            AppError::Invalid { .. } | AppError::NotFound(_) | AppError::Denied(_) => JobError::Fatal(e.to_string()),
            _ => JobError::Retry(e.to_string()),
        }
    }
}
impl From<sqlx::Error> for JobError {
    fn from(e: sqlx::Error) -> Self {
        JobError::Retry(e.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub kind: String,
    pub payload: Value,
    pub attempt: i32,
}

#[derive(Debug, Clone)]
pub struct EventRecord {
    pub id: Uuid,
    pub kind: String,
    pub version: i16,
    pub aggregate_id: Uuid,
    pub sequence: i64,
    pub store_id: Option<Uuid>,
    pub payload: Value,
    pub occurred_at: Time,
}

type JobHandler = Arc<dyn for<'a> Fn(&'a App, &'a Job, &'a Lease) -> BoxFuture<'a, Result<(), JobError>> + Send + Sync>;

/// Someone who reacts to events. `name` is stored with every delivery, so it must never change.
pub trait Subscriber: Send + Sync {
    fn name(&self) -> String;
    fn deliver<'a>(&'a self, app: &'a App, event: &'a EventRecord, lease: &'a Lease) -> BoxFuture<'a, Result<(), JobError>>;
}

pub struct Worker {
    app: App,
    id: String,
    concurrency: usize,
    lease: Duration,
    jobs: HashMap<String, JobHandler>,
    core: Vec<(Arc<dyn Subscriber>, &'static [&'static str])>,
    modules: RunningModules,
    slots: Arc<Slots>,
    first_pause: Duration,
}

impl Worker {
    pub fn new(app: App, concurrency: usize, lease: Duration) -> Self {
        let id = format!("{}-{}", std::process::id(), &Uuid::new_v4().simple().to_string()[..8]);
        Worker {
            app,
            id,
            // One slot always stays for the core, see `feed`.
            concurrency: concurrency.max(2),
            lease,
            jobs: HashMap::new(),
            core: Vec::new(),
            modules: RunningModules::default(),
            slots: Arc::default(),
            first_pause: Duration::from_secs(5),
        }
    }

    pub fn job<F>(mut self, kind: &str, f: F) -> Self
    where
        F: for<'a> Fn(&'a App, &'a Job, &'a Lease) -> BoxFuture<'a, Result<(), JobError>> + Send + Sync + 'static,
    {
        self.jobs.insert(kind.into(), Arc::new(f));
        self
    }
    /// `kinds` lists event kinds the subscriber wants.
    pub fn subscriber(mut self, s: Arc<dyn Subscriber>, kinds: &'static [&'static str]) -> Self {
        self.core.push((s, kinds));
        self
    }
    pub fn modules(mut self, m: RunningModules) -> Self {
        self.modules = m;
        self
    }

    /// The pause after the first failure; every next one is twice as long.
    pub fn first_pause(mut self, d: Duration) -> Self {
        self.first_pause = d;
        self
    }

    /// Runs until cancelled, then lets the current work finish.
    pub async fn run(self, stop: CancellationToken) {
        let me = Arc::new(self);
        let mut running: JoinSet<()> = JoinSet::new();
        let mut hints = me.listen().await;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tracing::info!(worker = me.id, concurrency = me.concurrency, "worker started");
        loop {
            tokio::select! {
                _ = stop.cancelled() => break,
                _ = tick.tick() => {
                    // Independent of each other: trouble with one schedule must not stop the rescue of jobs.
                    if let Err(e) = schedule::tick(&me.app.db).await {
                        tracing::error!(error = %e, "cannot process the schedule");
                    }
                    if let Err(e) = jobs::recover(&me.app.db).await {
                        tracing::error!(error = %e, "cannot take over work of dead workers");
                    }
                    if let Err(e) = deliveries::give_up_deadly(&me.app.db).await {
                        tracing::error!(error = %e, "cannot give up deadly events");
                    }
                }
                _ = hint(&mut hints) => {}
                Some(_) = running.join_next() => {}
            }
            while running.try_join_next().is_some() {}
            if let Err(e) = me.clone().feed(&mut running).await {
                tracing::error!(error = %e, "worker cannot take work");
            }
        }
        tracing::info!(worker = me.id, left = running.len(), "worker is finishing");
        let _ = tokio::time::timeout(Duration::from_secs(25), async { while running.join_next().await.is_some() {} }).await;
    }

    async fn listen(&self) -> Option<PgListener> {
        let mut l = PgListener::connect_with(&self.app.db).await.ok()?;
        l.listen(CHANNEL).await.ok()?;
        Some(l)
    }

    /// Fills free slots. The core goes first. A module gets at most a quarter of all slots and all modules
    /// together at most a half: forty tasks that do nothing but sleep must not stop the shop's own work.
    async fn feed(self: Arc<Self>, running: &mut JoinSet<()>) -> Result<()> {
        while self.dispatch().await? > 0 {}
        let core: Vec<Arc<dyn Subscriber>> = self.core.iter().map(|c| c.0.clone()).collect();
        loop {
            let before = running.len();
            let free = |running: &JoinSet<()>| self.concurrency.saturating_sub(running.len());
            self.start_deliveries(&core, free(running), None, running).await?;
            self.start_jobs(None, free(running), running).await?;
            for m in self.modules.all() {
                let own = (self.concurrency / 4).max(1).saturating_sub(self.slots.used(&m.id));
                let all = (self.concurrency / 2).saturating_sub(self.slots.total());
                let room = free(running).min(own).min(all);
                if room == 0 {
                    continue;
                }
                let first = running.len();
                self.start_deliveries(m.subscriber.as_slice(), room, Some(&m.id), running).await?;
                self.start_jobs(Some(&m.id), room - (running.len() - first), running).await?;
            }
            if running.len() == before || free(running) == 0 {
                return Ok(());
            }
        }
    }

    async fn start_deliveries(
        self: &Arc<Self>,
        to: &[Arc<dyn Subscriber>],
        limit: usize,
        module: Option<&str>,
        running: &mut JoinSet<()>,
    ) -> Result<()> {
        for (subscriber, event, lease) in self.claim_deliveries(to, limit as i64).await? {
            let (me, slot) = (self.clone(), module.map(|m| self.slots.take(m)));
            running.spawn(async move {
                let _slot = slot;
                me.deliver(subscriber, event, lease).await
            });
        }
        Ok(())
    }
    async fn start_jobs(self: &Arc<Self>, module: Option<&str>, limit: usize, running: &mut JoinSet<()>) -> Result<()> {
        for (handler, job, lease) in self.claim_jobs(module, limit as i64).await? {
            let (me, slot) = (self.clone(), module.map(|m| self.slots.take(m)));
            running.spawn(async move {
                let _slot = slot;
                me.perform(handler, job, lease).await
            });
        }
        Ok(())
    }

    /// Finishes work whose handler did not do it in its own transaction.
    async fn settle(&self, lease: &Lease, result: Result<(), JobError>) -> Result<(), JobError> {
        result?;
        if !lease.is_settled() {
            let mut db = self.app.db.acquire().await?;
            lease.complete(&mut db).await?;
        }
        Ok(())
    }
}

/// 5 s, 10 s, 20 s … up to 6 hours, plus up to 20 % so that failed work does not come back in one wave.
fn backoff(first: Duration, attempt: i32) -> f64 {
    let base = first.as_secs_f64() * 2f64.powi(attempt.clamp(1, 20) - 1);
    base.min(6.0 * 3600.0) * rand::random_range(1.0..1.2)
}

/// A panic is a failure like any other. Without this the attempt would never be counted.
async fn guarded(work: BoxFuture<'_, Result<(), JobError>>) -> Result<(), JobError> {
    match std::panic::AssertUnwindSafe(work).catch_unwind().await {
        Ok(r) => r,
        Err(p) => {
            let text = p.downcast_ref::<String>().cloned().or(p.downcast_ref::<&str>().map(ToString::to_string));
            Err(JobError::Retry(format!("panicked: {}", text.unwrap_or_default())))
        }
    }
}

/// PostgreSQL cannot hold a zero byte. If the error could not be saved, the attempt would not be counted.
fn storable(e: &JobError) -> String {
    e.to_string().replace('\0', "")
}

async fn hint(l: &mut Option<PgListener>) {
    match l {
        // Reconnects by itself; on an error the one-second tick keeps the queue moving.
        Some(l) => {
            if l.recv().await.is_err() {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
        None => std::future::pending().await,
    }
}

/// Who the background work acts as.
pub fn who(lease: &Lease) -> Who {
    Who { request_id: lease.key(), ..Who::system() }
}
