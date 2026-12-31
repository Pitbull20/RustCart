//! Who does what, and until when.

use crate::error::{AppError, Result};
use sqlx::PgConnection;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

/// The right to finish one attempt of a job or a delivery.
#[derive(Debug)]
pub struct Lease {
    of: Of,
    pub(super) attempt: i32,
    settled: AtomicBool,
}
#[derive(Debug)]
pub(super) enum Of {
    Job(Uuid),
    Delivery(Uuid, String),
}
impl Lease {
    pub(super) fn new(of: Of, attempt: i32) -> Self {
        Lease { of, attempt, settled: AtomicBool::new(false) }
    }
    /// Stable across attempts: use it as an idempotency key for the outside world.
    pub fn key(&self) -> String {
        match &self.of {
            Of::Job(id) => format!("job:{id}"),
            Of::Delivery(id, subscriber) => format!("event:{id}:{subscriber}"),
        }
    }
    /// Marks the work done inside the caller's transaction. Fails if someone else has taken it over,
    /// and then the whole transaction must be rolled back.
    pub async fn complete(&self, db: &mut PgConnection) -> Result<()> {
        let rows = match &self.of {
            Of::Job(id) => {
                sqlx::query!(
                    "update job set status = 'done', finished_at = now(), locked_by = null, locked_until = null, last_error = null
                     where id = $1 and status = 'running' and attempts = $2",
                    id,
                    self.attempt
                )
                .execute(db)
                .await?
            }
            Of::Delivery(id, subscriber) => {
                sqlx::query!(
                    "update event_delivery set status = 'done', finished_at = now(), last_error = null
                     where event_id = $1 and subscriber = $2 and status = 'pending' and attempts = $3",
                    id,
                    subscriber,
                    self.attempt
                )
                .execute(db)
                .await?
            }
        };
        if rows.rows_affected() == 1 { Ok(()) } else { Err(AppError::conflict("lease_lost", "another worker has taken this over")) }
    }
    pub(crate) fn settled(&self) {
        self.settled.store(true, Ordering::Release);
    }
    pub(super) fn is_settled(&self) -> bool {
        self.settled.load(Ordering::Acquire)
    }
}
