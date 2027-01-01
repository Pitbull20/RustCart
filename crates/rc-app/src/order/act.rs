//! What people who work in the shop do with an order.

use super::{Letter, Locked, Step, lock, lock_goods, payment, record, release, settle, tell, write_letter};
use crate::access::{Permission, Scope};
use crate::catalog::{invalid, number, optional_text, text};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx};
use crate::inventory::main_location;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

/// The money has come.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PayOrder {
    #[serde(skip)]
    pub id: Uuid,
    pub version: Option<i32>,
    /// All that is left, if it is not written.
    pub amount: Option<String>,
    /// For those who work here: the number of a bank document.
    pub note: String,
    /// Write to the customer.
    pub notify: bool,
}
impl Command for PayOrder {
    type Output = ();
    const NAME: &'static str = "order.pay";
    const PERMISSION: Permission = Permission::PaymentWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, self.version).await?;
        o.still_open()?;
        let note = optional_text("note", &self.note, 500)?;
        let (p, left) = by_hand(ctx, o.id).await?;
        let amount = match &self.amount {
            Some(a) => minor("amount", a, &o)?,
            None => left,
        };
        if amount > left {
            return Err(invalid("too_much", "amount", "it is more than is left to pay"));
        }
        let (kind, id) = ctx.who.actor.audit();
        sqlx::query!(
            "insert into payment_transaction (id, payment_id, origin, kind, state, amount_minor, idempotency_key, actor, occurred_at)
             values ($1, $2, 'core', 'capture', 'succeeded', $3, $1::uuid::text, $4, $5)",
            Uuid::now_v7(),
            p,
            amount,
            id.map_or(kind.to_string(), |id| format!("{kind}:{id}")),
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("update payment set state = 'captured' where id = $1 and captured_minor >= amount_minor", p)
            .execute(&mut *ctx.db)
            .await?;
        // Somebody may still have the page of the bank open, and would pay all of it once more.
        payment::close_all(ctx, &o, None).await?;
        let step = Step { kind: "paid", customer_visible: true, message: "", data: json!({ "amount_minor": amount }) };
        let event = record(ctx, o.id, step).await?;
        if !note.is_empty() {
            record(ctx, o.id, Step { kind: "note", customer_visible: false, message: &note, data: json!({}) }).await?;
        }
        settle(ctx, o.id).await?;
        // An order that was waiting for a card becomes real, and that letter says everything.
        if !payment::confirm(ctx, &o).await? && self.notify {
            write_letter(ctx, o.id, Letter::Paid, Some(event)).await?;
        }
        tell(ctx, &o, Self::NAME, "order.paid", json!({ "amount_minor": amount })).await
    }
}
/// Cash or a bank account of this order, and how much of the whole sum is left. If it was to be paid by card, there is none
/// of them yet.
async fn by_hand(ctx: &mut Ctx<'_>, order: Uuid) -> Result<(Uuid, i64)> {
    let left = sqlx::query_scalar!(
        "select (o.total_minor - coalesce((select sum(p.captured_minor - p.charged_back_minor) from payment p where p.order_id = o.id), 0))::bigint as \"left!\"
         from sales_order o where o.id = $1",
        order
    );
    let left = left.fetch_one(&mut *ctx.db).await?;
    if left <= 0 {
        return Err(AppError::conflict("already_paid", "there is nothing left to pay"));
    }
    let there = sqlx::query_scalar!(
        "select id from payment where order_id = $1 and module_id in ('core.cod', 'core.invoice') and amount_minor - captured_minor >= $2
         order by created_at, id limit 1 for update",
        order,
        left
    );
    if let Some(p) = there.fetch_optional(&mut *ctx.db).await? {
        return Ok((p, left));
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "insert into payment (id, order_id, module_id, name, currency, amount_minor, state, created_at)
         select $2, id, 'core.invoice', '', currency, $3, 'pending', $4 from sales_order where id = $1",
        order,
        id,
        left,
        ctx.now as _
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok((id, left))
}
pub(super) fn minor(field: &str, text: &str, o: &Locked) -> Result<i64> {
    let n = number(field, text, o.exponent.into(), 1_000_000_000_000)?;
    let shift = Decimal::from(10_i64.pow(o.exponent.into()));
    let minor = n.checked_mul(shift).and_then(|m| m.to_i64()).filter(|m| *m > 0);
    minor.ok_or_else(|| invalid("bad_number", field, "more than zero"))
}

/// The goods have gone, or the customer has come for them.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ShipOrder {
    #[serde(skip)]
    pub id: Uuid,
    pub version: Option<i32>,
    /// Everything that is left, if it is empty.
    pub lines: Vec<ShipLine>,
    /// Who brings it, as the customer knows them.
    pub carrier: String,
    pub tracking_no: String,
    /// Where the customer can look where it is.
    pub tracking_url: String,
    pub notify: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ShipLine {
    pub line: Uuid,
    pub qty: String,
}
struct Sent {
    line: Uuid,
    variant: Uuid,
    qty: Decimal,
    counted: bool,
}
impl Command for ShipOrder {
    type Output = ();
    const NAME: &'static str = "order.ship";
    const PERMISSION: Permission = Permission::OrderWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, self.version).await?;
        o.still_open()?;
        let (carrier, tracking_no) = (optional_text("carrier", &self.carrier, 100)?, optional_text("tracking_no", &self.tracking_no, 100)?);
        let url = self.tracking_url.trim();
        if !url.is_empty() && (url.len() > 1000 || !url::Url::parse(url).is_ok_and(|u| ["https", "http"].contains(&u.scheme()))) {
            return Err(invalid("bad_url", "tracking_url", "https://…"));
        }
        lock_goods(&mut *ctx.db, o.id).await?;
        let sent = self.what(ctx, o.id).await?;
        let (shipment, part) = (Uuid::now_v7(), part(ctx, o.id).await?);
        sqlx::query!(
            "insert into shipment (id, sub_order_id, carrier, tracking_no, tracking_url, state, shipped_at) values ($1, $2, $3, $4, $5, 'in_transit', $6)",
            shipment,
            part,
            carrier,
            tracking_no,
            url,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        for s in &sent {
            sqlx::query!(
                "insert into shipment_line (shipment_id, sub_order_id, order_line_id, qty) values ($1, $2, $3, $4)",
                shipment,
                part,
                s.line,
                s.qty as Decimal
            )
            .execute(&mut *ctx.db)
            .await?;
            take(ctx, &o, s).await?;
        }
        let data = json!({ "shipment": shipment });
        let event = record(ctx, o.id, Step { kind: "shipped", customer_visible: true, message: "", data }).await?;
        settle(ctx, o.id).await?;
        if self.notify {
            write_letter(ctx, o.id, Letter::Shipped, Some(event)).await?;
        }
        tell(ctx, &o, Self::NAME, "order.shipped", json!({ "shipment": shipment })).await
    }
}
impl ShipOrder {
    /// Checks that so many are still here.
    async fn what(&self, ctx: &mut Ctx<'_>, order: Uuid) -> Result<Vec<Sent>> {
        let all = sqlx::query!(
            "select l.id, l.variant_id, v.track_stock,
                    l.qty - coalesce((select sum(x.qty) from shipment_line x join shipment s on s.id = x.shipment_id
                                      where x.order_line_id = l.id and s.state not in ('cancelled', 'failed', 'returned')), 0) as \"left!\"
             from order_line l join variant v on v.id = l.variant_id where l.order_id = $1 and l.product_kind = 'physical' order by l.position, l.id",
            order
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        let mut asked: BTreeMap<Uuid, Decimal> = BTreeMap::new();
        for (n, l) in self.lines.iter().enumerate() {
            let at = format!("lines.{n}.qty");
            let qty = number(at.clone(), &l.qty, 3, 1_000_000_000)?;
            let left = all.iter().find(|a| a.id == l.line).map(|a| a.left).ok_or(AppError::NotFound("line of the order"))?;
            if qty > left {
                return Err(invalid("too_much", at, format!("there are only {} left to send", left.normalize())));
            }
            if asked.insert(l.line, qty).is_some() {
                return Err(invalid("repeated", at, "the same thing twice"));
            }
        }
        let sent: Vec<Sent> = all
            .into_iter()
            .map(|a| {
                let qty = if self.lines.is_empty() { a.left } else { asked.get(&a.id).copied().unwrap_or_default() };
                Sent { line: a.id, variant: a.variant_id, qty, counted: a.track_stock }
            })
            .filter(|s| s.qty > Decimal::ZERO)
            .collect();
        if sent.is_empty() { Err(AppError::conflict("nothing_to_ship", "everything has been sent already")) } else { Ok(sent) }
    }
}
async fn part(ctx: &mut Ctx<'_>, order: Uuid) -> Result<Uuid> {
    Ok(sqlx::query_scalar!("select id from sub_order where order_id = $1 order by id limit 1", order).fetch_one(&mut *ctx.db).await?)
}
/// What was promised is not there any more, and the journal says where it has gone.
async fn take(ctx: &mut Ctx<'_>, o: &Locked, s: &Sent) -> Result<()> {
    let held = sqlx::query!(
        "select r.location_id, r.qty from stock_reservation r join stock_location p on p.id = r.location_id
         where r.order_line_id = $1 order by p.priority desc, p.id",
        s.line
    )
    .fetch_all(&mut *ctx.db)
    .await?;
    let (mut left, mut from) = (s.qty, Vec::new());
    for h in held {
        let now = h.qty.min(left);
        if now <= Decimal::ZERO {
            break;
        }
        if now == h.qty {
            sqlx::query!("delete from stock_reservation where order_line_id = $1 and location_id = $2", s.line, h.location_id)
                .execute(&mut *ctx.db)
                .await?;
        } else {
            sqlx::query!(
                "update stock_reservation set qty = qty - $3 where order_line_id = $1 and location_id = $2",
                s.line,
                h.location_id,
                now as Decimal
            )
            .execute(&mut *ctx.db)
            .await?;
        }
        from.push((h.location_id, now));
        left = left.saturating_sub(now);
    }
    if !s.counted {
        return Ok(());
    }
    // It has been counted only since the order was made.
    if left > Decimal::ZERO {
        from.push((main_location(&mut *ctx.db, s.variant).await?, left));
    }
    let (kind, id) = ctx.who.actor.audit();
    let actor = id.map_or(kind.to_string(), |id| format!("{kind}:{id}"));
    for (place, qty) in from {
        sqlx::query!(
            "insert into stock_level (variant_id, location_id, on_hand) values ($1, $2, -$3::numeric)
             on conflict (variant_id, location_id) do update set on_hand = stock_level.on_hand + excluded.on_hand",
            s.variant,
            place,
            qty as Decimal
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!(
            "insert into stock_movement (id, variant_id, location_id, delta, reason, note, ref_kind, ref_id, actor, at)
             values ($1, $2, $3, -$4::numeric, 'sale', $5, 'order', $6, $7, $8)",
            Uuid::now_v7(),
            s.variant,
            place,
            qty as Decimal,
            o.number,
            o.id,
            actor,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    Ok(())
}

/// Nothing has been sent yet, and nothing will be.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CancelOrder {
    #[serde(skip)]
    pub id: Uuid,
    pub version: Option<i32>,
    /// The customer sees it.
    pub reason: String,
    pub notify: bool,
    /// Give back everything that has been paid.
    pub refund: bool,
}
impl Command for CancelOrder {
    type Output = ();
    const NAME: &'static str = "order.cancel";
    const PERMISSION: Permission = Permission::OrderWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, self.version).await?;
        let reason = optional_text("reason", &self.reason, 500)?;
        if self.refund && !ctx.who.actor.may(Permission::PaymentWrite, Scope::Store(o.store)) {
            return Err(AppError::Denied(Permission::PaymentWrite));
        }
        cancel(ctx, &o, &reason, if self.refund { json!({ "refund": true }) } else { json!({}) }, self.notify).await?;
        if self.refund {
            payment::give_all_back(ctx, &o, &reason, self.notify).await?;
        }
        if o.awaits_money {
            // Nobody has heard of it.
            return ctx.audit(Self::NAME, Some(("order", o.id.to_string())), Some(json!({ "number": o.number }))).await;
        }
        tell(ctx, &o, Self::NAME, "order.cancelled", json!({})).await
    }
}
pub(super) async fn cancel(ctx: &mut Ctx<'_>, o: &Locked, reason: &str, data: serde_json::Value, notify: bool) -> Result<()> {
    o.still_open()?;
    let sent = sqlx::query_scalar!(
        "select exists (select from shipment s join sub_order p on p.id = s.sub_order_id
                        where p.order_id = $1 and s.state not in ('cancelled', 'failed', 'returned')) as \"e!\"",
        o.id
    );
    if sent.fetch_one(&mut *ctx.db).await? {
        return Err(AppError::conflict("already_shipped", "a part of it has been sent already"));
    }
    release(&mut *ctx.db, o.id).await?;
    sqlx::query!(
        "update payment set state = 'cancelled', version = version + 1 where order_id = $1 and captured_minor = 0 and authorized_minor = 0 and state in ('created', 'action_required', 'pending')",
        o.id
    )
    .execute(&mut *ctx.db)
    .await?;
    sqlx::query!("update sales_order set state = 'cancelled', payment_due_at = null where id = $1", o.id).execute(&mut *ctx.db).await?;
    payment::close_all(ctx, o, None).await?;
    let event = record(ctx, o.id, Step { kind: "cancelled", customer_visible: true, message: reason, data }).await?;
    settle(ctx, o.id).await?;
    if notify && !o.awaits_money {
        write_letter(ctx, o.id, Letter::Cancelled, Some(event)).await?;
    }
    Ok(())
}

/// A word about the order: for those who work here, or for the customer, who gets it by mail.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AddNote {
    #[serde(skip)]
    pub id: Uuid,
    pub text: String,
    pub to_customer: bool,
}
impl Command for AddNote {
    type Output = ();
    const NAME: &'static str = "order.note";
    const PERMISSION: Permission = Permission::OrderWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, None).await?;
        let words = text("text", &self.text, 2000)?;
        let step = Step { kind: "note", customer_visible: self.to_customer, message: &words, data: json!({}) };
        let event = record(ctx, o.id, step).await?;
        if self.to_customer {
            write_letter(ctx, o.id, Letter::Note, Some(event)).await?;
        }
        ctx.audit(Self::NAME, Some(("order", o.id.to_string())), Some(json!({ "number": o.number, "to_customer": self.to_customer }))).await
    }
}
