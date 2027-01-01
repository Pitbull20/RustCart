//! Events: from the outbox to every subscriber.

use super::{EventRecord, JobError, Lease, Of, Subscriber, Worker, backoff, guarded, storable};
use crate::error::Result;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;

const DELIVERY_ATTEMPTS: i32 = 12;

impl Worker {
    /// Copies new events to everyone who wants them.
    pub(super) async fn dispatch(&self) -> Result<u64> {
        let (mut names, mut kinds) = (Vec::new(), Vec::new());
        for (s, wanted) in &self.core {
            for k in *wanted {
                names.push(s.name());
                kinds.push(k.to_string());
            }
        }
        let done = sqlx::query!(
            r#"with batch as (
                select id, kind, aggregate_id, sequence, store_id from event_outbox
                where dispatched_at is null order by id limit 200 for update skip locked
            ), wanted as (
                select b.id, s.name, b.aggregate_id, b.sequence
                from batch b join unnest($1::text[], $2::text[]) s(name, kind) on s.kind = b.kind
                union
                select b.id, 'module:' || h.module_id, b.aggregate_id, b.sequence
                from batch b
                join module_hook h on h.capability = 'event-handler:' || b.kind and h.enabled
                     and (h.store_id is null or h.store_id = b.store_id)
                join module m on m.id = h.module_id and m.state in ('active', 'degraded')
            ), copied as (
                insert into event_delivery (event_id, subscriber, aggregate_id, sequence) select * from wanted
            )
            update event_outbox o set dispatched_at = now() from batch b where o.id = b.id"#,
            &names,
            &kinds
        )
        .execute(&self.app.db)
        .await?;
        Ok(done.rows_affected())
    }

    pub(super) async fn claim_deliveries(
        &self,
        to: &[Arc<dyn Subscriber>],
        limit: i64,
    ) -> Result<Vec<(Arc<dyn Subscriber>, EventRecord, Lease)>> {
        let known: HashMap<String, Arc<dyn Subscriber>> = to.iter().map(|s| (s.name(), s.clone())).collect();
        if known.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let names: Vec<String> = known.keys().cloned().collect();
        // An event waits while an earlier one of the same entity is unfinished for this subscriber,
        // or has not even been dispatched yet by another worker.
        let rows = sqlx::query!(
            r#"with due as (
                select c.event_id, c.subscriber from event_delivery c
                where c.status = 'pending' and c.next_attempt_at <= now() and c.subscriber = any($1)
                  and not exists (select from event_delivery p
                                  where p.subscriber = c.subscriber and p.aggregate_id = c.aggregate_id
                                    and p.status = 'pending' and p.sequence < c.sequence)
                  and not exists (select from event_outbox o
                                  where o.aggregate_id = c.aggregate_id and o.sequence < c.sequence and o.dispatched_at is null)
                order by c.next_attempt_at limit $2 for update of c skip locked
            )
            update event_delivery d set attempts = d.attempts + 1, next_attempt_at = now() + $3 * interval '1 second'
            from due, event_outbox e
            where d.event_id = due.event_id and d.subscriber = due.subscriber and e.id = d.event_id
            returning d.subscriber, d.attempts, e.id, e.kind, e.version, e.aggregate_id, e.sequence, e.store_id, e.payload, e.occurred_at"#,
            &names,
            limit,
            self.lease.as_secs_f64()
        )
        .fetch_all(&self.app.db)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let s = known.get(&r.subscriber)?.clone();
                let lease = Lease::new(Of::Delivery(r.id, r.subscriber), r.attempts);
                let event = EventRecord {
                    id: r.id,
                    kind: r.kind,
                    version: r.version,
                    aggregate_id: r.aggregate_id,
                    sequence: r.sequence,
                    store_id: r.store_id,
                    payload: r.payload,
                    occurred_at: r.occurred_at,
                };
                Some((s, event, lease))
            })
            .collect())
    }

    pub(super) async fn deliver(&self, s: Arc<dyn Subscriber>, event: EventRecord, lease: Lease) {
        // Stop before the lease runs out: afterwards another worker may start the same delivery.
        let limit = self.lease.mul_f64(0.9);
        let result = match tokio::time::timeout(limit, guarded(s.deliver(&self.app, &event, &lease))).await {
            Ok(r) => r,
            Err(_) => Err(JobError::Retry("timed out".into())),
        };
        let result = self.settle(&lease, result).await;
        let outcome = if result.is_ok() { "done" } else { "failed" };
        metrics::counter!("rustcart_deliveries_total", "subscriber" => s.name(), "result" => outcome).increment(1);
        if let Err(e) = result {
            let dead = matches!(e, JobError::Fatal(_)) || lease.attempt >= DELIVERY_ATTEMPTS;
            tracing::warn!(event = %event.id, kind = event.kind, subscriber = s.name(), attempt = lease.attempt, dead, error = %e, "delivery failed");
            let saved = sqlx::query!(
                "update event_delivery set status = case when $4 then 'dead' else 'pending' end, last_error = left($5, 2000),
                        next_attempt_at = now() + $6 * interval '1 second', finished_at = case when $4 then now() end
                 where event_id = $1 and subscriber = $2 and status = 'pending' and attempts = $3",
                event.id,
                s.name(),
                lease.attempt,
                dead,
                storable(&e),
                backoff(self.first_pause, lease.attempt)
            )
            .execute(&self.app.db)
            .await;
            if let Err(e) = saved {
                tracing::error!(error = %e, "cannot save a failed delivery, the lease will run out");
            }
        }
    }
}

/// An event that kills the worker every time must not do it forever.
pub(super) async fn give_up_deadly(db: &PgPool) -> Result<()> {
    sqlx::query!(
        "update event_delivery set status = 'dead', finished_at = now(), last_error = coalesce(last_error, 'the worker disappeared')
         where status = 'pending' and attempts >= $1 and next_attempt_at < now()",
        DELIVERY_ATTEMPTS
    )
    .execute(db)
    .await?;
    Ok(())
}
