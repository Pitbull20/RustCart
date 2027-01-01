//! Messages of providers. First they are kept, then they are understood.

use crate::access::{Permission, Scope};
use crate::auth::throttle;
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx};
use crate::queue::NewJob;
use serde_json::json;
use uuid::Uuid;

/// The job that understands one.
pub(super) const UNDERSTAND: &str = "core.provider_event";
pub const MOST_BODY: usize = 256 << 10;
/// Nobody knows yet whether they are real, so they may not fill the disk.
const MOST_WAITING: i64 = 5_000;

pub struct SaveHook {
    pub provider: String,
    pub store: Uuid,
    pub hook: super::Hook,
}
impl Command for SaveHook {
    type Output = ();
    const NAME: &'static str = "payment.hook";
    const PERMISSION: Permission = Permission::Anyone;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // A module that is switched off for an hour still hears everything afterwards.
        let known = sqlx::query_scalar!(
            "select exists (select from module where id = $1 and state <> 'uninstalled') and exists (select from store where id = $2) as \"e!\"",
            self.provider,
            self.store
        );
        if !known.fetch_one(&mut *ctx.db).await? {
            return Err(AppError::NotFound("address"));
        }
        throttle::hooks(&mut *ctx.db, ctx.who, ctx.now).await?;
        let waiting = sqlx::query_scalar!(
            "select count(*) as \"n!\" from (select from provider_event where state = 'received' and module_id = $1 and store_id = $2 limit $3) x",
            self.provider,
            self.store,
            MOST_WAITING
        );
        if waiting.fetch_one(&mut *ctx.db).await? >= MOST_WAITING {
            return Err(AppError::Unavailable("too many messages wait already".into()));
        }
        let id = Uuid::now_v7();
        // No provider has our cookies, so somebody has sent them by mistake.
        let headers: Vec<_> = self.hook.headers.iter().filter(|h| h.0 != "cookie").collect();
        sqlx::query!(
            "insert into provider_event (id, module_id, store_id, headers, query, body, received_at) values ($1, $2, $3, $4, $5, $6, $7)",
            id,
            self.provider,
            self.store,
            serde_json::to_value(headers)?,
            self.hook.query,
            self.hook.body,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        ctx.enqueue(job(id)).await?;
        Ok(())
    }
}

pub(super) fn job(event: Uuid) -> NewJob {
    NewJob::new(UNDERSTAND, json!({ "event": event })).unique(event.to_string())
}

/// `Err` is why it has not been believed.
pub(super) struct FinishHook {
    pub event: Uuid,
    pub done: std::result::Result<(), String>,
}
impl Command for FinishHook {
    type Output = ();
    const NAME: &'static str = "payment.hook_done";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!(
            // Nobody needs a forgery, and a hundred thousand of them would fill the disk.
            "update provider_event set state = $2, error = left($3, 1000), processed_at = $4, body = case when $2 = 'rejected' then '' else body end
             where id = $1 and state = 'received'",
            self.event,
            if self.done.is_ok() { "processed" } else { "rejected" },
            self.done.as_ref().err(),
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        Ok(())
    }
}
/// There are names and addresses in them.
pub(crate) async fn forget_old(ctx: &mut Ctx<'_>) -> Result<()> {
    let days = |n: i64| ctx.now - jiff::SignedDuration::from_hours(24 * n);
    sqlx::query!(
        "delete from provider_event where received_at < $1 or (received_at < $2 and state = 'rejected')",
        days(30) as _,
        days(7) as _
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(())
}
