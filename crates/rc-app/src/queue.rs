//! Background jobs. A job is enqueued in the same transaction as the change that needs it.
//!
//! Own code instead of `apalis`: it can enqueue inside a foreign transaction, but cannot finish a job
//! atomically with its effect, deduplicate only waiting jobs or keep events of an entity in order.

use crate::error::Result;
use jiff::SignedDuration;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub const CHANNEL: &str = "rustcart_work";

#[derive(Clone, Debug)]
pub struct NewJob {
    pub kind: String,
    pub payload: Value,
    /// While an equal job is waiting, another one is not added. One that is already running does not
    /// count: the data may have changed after it was read.
    pub unique_key: Option<String>,
    pub delay: SignedDuration,
    /// Less is sooner.
    pub priority: i16,
    pub max_attempts: i32,
}
impl NewJob {
    pub fn new(kind: impl Into<String>, payload: Value) -> Self {
        NewJob { kind: kind.into(), payload, unique_key: None, delay: SignedDuration::ZERO, priority: 100, max_attempts: 10 }
    }
    pub fn unique(mut self, key: impl Into<String>) -> Self {
        self.unique_key = Some(key.into());
        self
    }
}

/// `None` means an equal job is already waiting.
pub async fn enqueue(db: &mut PgConnection, job: NewJob) -> Result<Option<Uuid>> {
    let id = sqlx::query_scalar!(
        "insert into job (id, kind, payload, unique_key, run_at, priority, max_attempts)
         values ($1, $2, $3, $4, now() + $5 * interval '1 millisecond', $6, $7)
         on conflict (kind, unique_key) where unique_key is not null and status = 'queued' do nothing
         returning id",
        Uuid::now_v7(),
        job.kind,
        job.payload,
        job.unique_key,
        job.delay.as_millis() as f64,
        job.priority,
        job.max_attempts
    )
    .fetch_optional(&mut *db)
    .await?;
    wake(db).await?;
    Ok(id)
}

/// Only a hint for the worker to look now rather than within a second. Losing it changes nothing.
pub(crate) async fn wake(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select pg_notify($1, '')").bind(CHANNEL).execute(db).await?;
    Ok(())
}
