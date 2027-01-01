//! Orders that nobody has paid in time give their goods back.

use super::act::cancel;
use super::{emit, lock};
use crate::access::{Permission, Scope, Who};
use crate::error::Result;
use crate::exec::{App, Command, Ctx};
use serde_json::json;
use uuid::Uuid;

/// The job that looks for them.
pub const EXPIRE: &str = "core.expire_orders";

struct ExpireOrder {
    id: Uuid,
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
        emit(ctx, o.id, &o.number, o.store, "order.cancelled").await?;
        Ok(true)
    }
}
/// How many have been cancelled. One that cannot be does not keep the others.
pub async fn expire(app: &App, who: &Who) -> Result<usize> {
    let late = sqlx::query_scalar!(
        "select o.id from sales_order o where state = 'open' and payment_status = 'unpaid' and payment_due_at <= $1
           and not exists (select from sub_order p join shipment s on s.sub_order_id = p.id where p.order_id = o.id)
         order by payment_due_at limit 500",
        app.now() as _
    )
    .fetch_all(&app.db)
    .await?;
    let mut done = 0;
    for id in late {
        match app.execute(who, &ExpireOrder { id }).await {
            Ok(cancelled) => done += usize::from(cancelled),
            Err(e) => tracing::error!(order = %id, error = %e, "an order that is not paid cannot be cancelled"),
        }
    }
    Ok(done)
}
