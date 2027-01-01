//! Orders. An order is a copy of what has been bought and not a reference to it: a product may be renamed, and the
//! order stays as it was.
//!
//! It has three states that do not depend on each other: of the order itself, of the money and of the goods. The last
//! two are never written by hand, see [`settle`]: they follow from payments and shipments.

mod act;
mod expire;
mod list;
pub mod payment;
mod place;
mod shown;
mod view;

pub use act::{AddNote, CancelOrder, PayOrder, ShipLine, ShipOrder};
pub use expire::EXPIRE;
pub use list::{ListOrders, OrderCounts, OrderFilter, OrderPage, OrderRow};
pub use place::{PlaceOrder, Placed};
pub use shown::{
    Holder, LetterSent, LineShown, NamedSum, OrderShown, Person, ShipmentShown, SplitLetter, StepShown, back_link, happened, letter_sent,
    link, locale_of, open, shown,
};
pub use view::{
    GetOrder, OrderCharge, OrderDiscount, OrderEvent, OrderLine, OrderOperation, OrderPayment, OrderShipment, OrderTax, OrderView,
    ShippedLine,
};

use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Ctx, Event};
use crate::queue::NewJob;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

/// Where it goes and who it is for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct Address {
    /// `address`, `branch` of a post office, `pickup`, or `none` if there is nothing to bring.
    pub kind: String,
    pub name: String,
    pub company: String,
    pub tax_number: String,
    /// Two letters.
    pub country: String,
    pub region: String,
    pub city: String,
    pub postcode: String,
    /// The street, or the number of the post office.
    pub line1: String,
    pub line2: String,
}

/// The job that sends a letter, see `rc_web::letters`.
pub const LETTER: &str = "core.letter";
/// With pauses that grow it is more than a day: an owner who has mistyped the password of the mail has time to notice.
pub const LETTER_ATTEMPTS: i32 = 16;
fn letter_job(task: Value) -> NewJob {
    NewJob { max_attempts: LETTER_ATTEMPTS, ..NewJob::new(LETTER, task) }
}
/// What letters are about. Names are kept in the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Letter {
    /// To the customer.
    Placed,
    Shipped,
    Cancelled,
    Note,
    Paid,
    Refunded,
    /// To the owner.
    NewOrder,
    /// Something has happened to the money that only a person can decide about.
    Attention,
}
impl Letter {
    pub fn to_owner(self) -> bool {
        matches!(self, Letter::NewOrder | Letter::Attention)
    }
}
/// It is sent if the change is, and is not sent if the change is not. `event` says which note or parcel it is about.
async fn write_letter(ctx: &mut Ctx<'_>, order: Uuid, letter: Letter, event: Option<Uuid>) -> Result<()> {
    ctx.enqueue(letter_job(json!({ "order": order, "letter": letter, "event": event }))).await?;
    Ok(())
}

/// An order that nobody else changes until the end of the transaction.
struct Locked {
    id: Uuid,
    number: String,
    store: Uuid,
    state: String,
    payment_status: String,
    /// It is not real yet: nobody has paid, and nobody has heard of it.
    awaits_money: bool,
    exponent: u8,
}
/// Somebody else's order is the same as none.
async fn lock(ctx: &mut Ctx<'_>, id: Uuid, permission: Permission, version: Option<i32>) -> Result<Locked> {
    let o = sqlx::query!(
        "select o.number, o.store_id, o.state, o.payment_status, o.awaits_money, o.version, c.exponent
         from sales_order o join currency c on c.code = o.currency where o.id = $1 for no key update of o",
        id
    )
    .fetch_optional(&mut *ctx.db)
    .await?
    .filter(|o| ctx.who.actor.may(permission, Scope::Store(o.store_id)))
    .ok_or(AppError::NotFound("order"))?;
    if version.is_some_and(|v| v != o.version) {
        return Err(AppError::conflict("stale", "somebody else has changed this order"));
    }
    Ok(Locked {
        id,
        number: o.number,
        store: o.store_id,
        state: o.state,
        payment_status: o.payment_status,
        awaits_money: o.awaits_money,
        exponent: o.exponent as u8,
    })
}
impl Locked {
    /// What is over is not changed any more.
    fn still_open(&self) -> Result<()> {
        match self.state.as_str() {
            "cancelled" => Err(AppError::conflict("order_cancelled", "the order has been cancelled")),
            _ => Ok(()),
        }
    }
}

/// One step of the history. Customers see only what is meant for them.
struct Step<'a> {
    kind: &'static str,
    customer_visible: bool,
    message: &'a str,
    data: Value,
}
async fn record(ctx: &mut Ctx<'_>, order: Uuid, step: Step<'_>) -> Result<Uuid> {
    let (kind, id) = ctx.who.actor.audit();
    let actor = match (&ctx.who.actor, id) {
        (crate::access::Actor::Anonymous, _) => "customer".to_string(),
        (_, Some(id)) => format!("{kind}:{id}"),
        (_, None) => kind.to_string(),
    };
    let event = Uuid::now_v7();
    sqlx::query!(
        "insert into order_event (id, order_id, kind, customer_visible, message, data, actor, at) values ($1, $2, $3, $4, $5, $6, $7, $8)",
        event,
        order,
        step.kind,
        step.customer_visible,
        step.message,
        step.data,
        actor,
        ctx.now as _
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(event)
}
/// For the audit log and for modules. Without anything personal: whoever may see the order asks for it.
async fn tell(ctx: &mut Ctx<'_>, o: &Locked, action: &str, event: &'static str, data: Value) -> Result<()> {
    ctx.audit(action, Some(("order", o.id.to_string())), Some(json!({ "number": o.number, "data": data }))).await?;
    emit(&mut *ctx, o.id, &o.number, o.store, event).await
}
async fn emit(ctx: &mut Ctx<'_>, id: Uuid, number: &str, store: Uuid, event: &'static str) -> Result<()> {
    ctx.emit(Event { kind: event.into(), entity: ("order", id), store: Some(store), payload: json!({ "number": number }) }).await
}

/// Brings the states of the money, of the goods and of the order itself in line with payments and shipments. Returns what it
/// says about the money now.
async fn settle(ctx: &mut Ctx<'_>, id: Uuid) -> Result<String> {
    let status = sqlx::query_scalar!(
        "with money as (select coalesce(sum(captured_minor - charged_back_minor), 0) as got, coalesce(sum(refunded_minor), 0) as back,
                               coalesce(sum(counts_minor), 0) as counts,
                               -- What has been taken is not held any more, even if a bank takes it back later.
                               coalesce(sum(authorized_minor) filter (where captured_minor = 0), 0) as held,
                               exists (select from payment p join payment_transaction t on t.payment_id = p.id
                                       where p.order_id = $1 and t.state = 'pending' and t.kind in ('authorize', 'capture')) as paying
                        from payment where order_id = $1),
              goods as (select coalesce(sum(l.qty), 0) as wanted, coalesce(sum(s.qty), 0) as sent from order_line l
                        left join lateral (select sum(x.qty) as qty from shipment_line x join shipment p on p.id = x.shipment_id
                                           where x.order_line_id = l.id and p.state not in ('cancelled', 'failed', 'returned')) s on true
                        where l.order_id = $1 and l.product_kind = 'physical'),
              now as (select case when o.total_minor = 0 and m.got = 0 then 'paid'
                                  -- All of it is there, whether a part has come in cash or has gone back.
                                  when m.held > 0 and m.counts < o.total_minor and m.counts + m.held >= o.total_minor then 'authorized'
                                  when m.back > 0 and m.back >= m.got then 'refunded'
                                  -- Somebody has paid twice, and the second sum has gone back: that is simply paid.
                                  when m.back > 0 and m.got - m.back > o.total_minor then 'overpaid'
                                  when m.back > 0 and m.got - m.back = o.total_minor then 'paid'
                                  when m.back > 0 then 'partially_refunded'
                                  when m.got > o.total_minor then 'overpaid'
                                  when m.got = o.total_minor then 'paid'
                                  when m.got > 0 then 'partially_paid'
                                  when m.paying then 'pending'
                                  else 'unpaid' end as payment,
                             case when g.wanted = 0 then 'not_required' when g.sent >= g.wanted then 'fulfilled' when g.sent > 0 then 'partial'
                                  else 'unfulfilled' end as fulfillment
                      from sales_order o, money m, goods g where o.id = $1)
         update sales_order o set payment_status = now.payment, fulfillment_status = now.fulfillment, version = version + 1, updated_at = $2,
                payment_due_at = case when now.payment = 'unpaid' then payment_due_at end,
                state = case when o.state not in ('open', 'completed') then o.state
                             when now.payment in ('paid', 'overpaid') and now.fulfillment in ('fulfilled', 'not_required') then 'completed'
                             when o.state = 'completed' and now.payment in ('partially_refunded', 'refunded') then 'completed' else 'open' end
         from now where o.id = $1 returning o.payment_status",
        id,
        ctx.now as _
    );
    Ok(status.fetch_one(&mut *ctx.db).await?)
}
/// Something has been asked for, and everybody who has seen the order before that has to look at it again.
async fn touch(ctx: &mut Ctx<'_>, id: Uuid) -> Result<()> {
    sqlx::query!("update sales_order set version = version + 1, updated_at = $2 where id = $1", id, ctx.now as _)
        .execute(&mut *ctx.db)
        .await?;
    Ok(())
}

/// Whoever changes how many goods there are takes them in the same order, so nobody waits for each other in a circle.
async fn lock_goods(db: &mut PgConnection, order: Uuid) -> Result<()> {
    let all = sqlx::query!(
        "select v.id from variant v where v.id in (select variant_id from order_line where order_id = $1) order by v.id for no key update",
        order
    );
    all.fetch_all(db).await?;
    Ok(())
}
/// Gives back what the order has held: goods to others, a use of a promotion to others too. Doing it twice changes nothing.
async fn release(db: &mut PgConnection, order: Uuid) -> Result<()> {
    lock_goods(&mut *db, order).await?;
    sqlx::query!("delete from stock_reservation where order_line_id in (select id from order_line where order_id = $1)", order)
        .execute(&mut *db)
        .await?;
    sqlx::query!("update promotion_redemption set state = 'released' where order_id = $1 and state = 'applied'", order).execute(db).await?;
    Ok(())
}
