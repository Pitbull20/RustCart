//! Orders that nobody has paid in time give their goods back.

use super::act::cancel;
use super::{emit, lock};
use crate::access::{Permission, Scope};
use crate::error::Result;
use crate::exec::{Command, Ctx};
use serde_json::json;
use uuid::Uuid;

/// The job that looks for them.
pub const EXPIRE: &str = "core.expire_orders";

/// See [`super::payment::Till::expire`].
pub(super) struct ExpireOrder {
    pub id: Uuid,
}
impl Command for ExpireOrder {
    type Output = bool;
    const NAME: &'static str = "order.expire";
    const PERMISSION: Permission = Permission::System;
    // The history of the order says it.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<bool> {
        let o = lock(ctx, self.id, Self::PERMISSION, None).await?;
        // Somebody may have paid while this one was waiting.
        let late = sqlx::query_scalar!(
            "select state = 'open' and payment_status = 'unpaid' and payment_due_at <= $2 as \"late?\" from sales_order where id = $1",
            o.id,
            ctx.now as _
        );
        if !late.fetch_one(&mut *ctx.db).await?.unwrap_or(false) || o.payment_status != "unpaid" {
            return Ok(false);
        }
        cancel(ctx, &o, "", json!({ "late": true }), true).await?;
        // Nobody has heard of an order that was never paid.
        if !o.awaits_money {
            emit(ctx, o.id, &o.number, o.store, "order.cancelled").await?;
        }
        Ok(true)
    }
}
