//! What people who work in the shop do with money that is at a provider.

use super::take::{BY_HAND, By, TakeReport, close};
use super::{Kind, Operation, Report, State};
use crate::access::{Permission, Scope};
use crate::catalog::{invalid, optional_text};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx};
use crate::order::act::minor;
use crate::order::{Letter, Locked, Step, lock, record, settle, tell, touch, write_letter};
use crate::queue::NewJob;
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

/// The job that asks a provider for what the owner wants.
pub(super) const ASK: &str = "core.ask_provider";

/// Takes the money that is held at the bank of the customer: as much as is left to pay, and the rest is let go. Whoever wants
/// less gives it back, and everybody sees why.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureOrder {
    #[serde(skip)]
    pub id: Uuid,
    pub version: Option<i32>,
}
impl Command for CaptureOrder {
    type Output = ();
    const NAME: &'static str = "order.capture";
    const PERMISSION: Permission = Permission::PaymentWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, self.version).await?;
        o.still_open()?;
        let p = sqlx::query!(
            "select p.id, least(p.authorized_minor, o.total_minor - x.got)::bigint as \"wanted!\"
             from payment p join sales_order o on o.id = p.order_id,
                  lateral (select coalesce(sum(a.captured_minor - a.charged_back_minor), 0) as got from payment a where a.order_id = o.id) x
             where o.id = $1 and p.authorized_minor > 0 and p.captured_minor = 0
               and not exists (select from payment_transaction t join payment a on a.id = t.payment_id
                               where a.order_id = o.id and t.kind = 'capture' and t.state = 'pending')
             order by p.created_at, p.id limit 1 for update of p",
            o.id
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(|| AppError::conflict("nothing_held", "no money is held, or it is being taken already"))?;
        if p.wanted <= 0 {
            return Err(AppError::conflict("already_paid", "it has been paid in another way"));
        }
        ask(ctx, p.id, "capture", p.wanted, "", false).await?;
        touch(ctx, o.id).await?;
        ctx.audit(Self::NAME, Some(("order", o.id.to_string())), Some(json!({ "number": o.number, "data": { "amount_minor": p.wanted } })))
            .await
    }
}

/// Gives money back: through the one who has taken it, or by hand if that was cash or a bank account.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RefundOrder {
    #[serde(skip)]
    pub id: Uuid,
    pub version: Option<i32>,
    /// Which one, if there have been several. Otherwise the latest that has money.
    pub payment: Option<Uuid>,
    /// All that is left, if it is not written.
    pub amount: Option<String>,
    /// The customer sees it.
    pub reason: String,
    pub notify: bool,
}
impl Command for RefundOrder {
    type Output = ();
    const NAME: &'static str = "order.refund";
    const PERMISSION: Permission = Permission::PaymentWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // A cancelled order too: that is when it is needed most.
        let o = lock(ctx, self.id, Self::PERMISSION, self.version).await?;
        let reason = optional_text("reason", &self.reason, 500)?;
        let p = sqlx::query!(
            "select id, left_minor as \"left!\" from (
                select p.id, p.created_at, p.captured_minor - p.charged_back_minor - coalesce((select sum(t.amount_minor) from payment_transaction t
                       where t.payment_id = p.id and t.kind = 'refund' and t.state <> 'failed'), 0)::bigint as left_minor
                from payment p where p.order_id = $1 and ($2::uuid is null or p.id = $2)) x
             where left_minor > 0 order by created_at desc, id desc limit 1",
            o.id,
            self.payment
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(|| AppError::conflict("nothing_to_refund", "there is no money to give back"))?;
        let amount = match &self.amount {
            Some(a) => minor("amount", a, &o)?,
            None => p.left,
        };
        if amount > p.left {
            return Err(invalid("too_much", "amount", "it is more than is left"));
        }
        give_back(ctx, &o, p.id, amount, &reason, self.notify).await
    }
}
/// Everything that has been paid, when the order is cancelled.
pub(in crate::order) async fn give_all_back(ctx: &mut Ctx<'_>, o: &Locked, reason: &str, notify: bool) -> Result<()> {
    let all = sqlx::query!(
        "select id, left_minor as \"left!\" from (
            select p.id, p.captured_minor - p.charged_back_minor - coalesce((select sum(t.amount_minor) from payment_transaction t
                   where t.payment_id = p.id and t.kind = 'refund' and t.state <> 'failed'), 0)::bigint as left_minor
            from payment p where p.order_id = $1) x
         where left_minor > 0 order by id",
        o.id
    );
    for p in all.fetch_all(&mut *ctx.db).await? {
        give_back(ctx, o, p.id, p.left, reason, notify).await?;
    }
    Ok(())
}
async fn give_back(ctx: &mut Ctx<'_>, o: &Locked, payment: Uuid, amount: i64, reason: &str, notify: bool) -> Result<()> {
    let by_hand = ask(ctx, payment, "refund", amount, reason, notify).await?;
    let data = json!({ "amount_minor": amount, "payment": payment });
    if !by_hand {
        // It is written as done when it is.
        record(ctx, o.id, Step { kind: "refund_asked", customer_visible: false, message: reason, data: data.clone() }).await?;
        touch(ctx, o.id).await?;
        return ctx.audit("order.refund", Some(("order", o.id.to_string())), Some(json!({ "number": o.number, "data": data }))).await;
    }
    let event = record(ctx, o.id, Step { kind: "refunded", customer_visible: false, message: reason, data: data.clone() }).await?;
    settle(ctx, o.id).await?;
    if notify {
        write_letter(ctx, o.id, Letter::Refunded, Some(event)).await?;
    }
    tell(ctx, o, "order.refund", "order.refunded", data).await
}
/// Writes what is wanted into the journal, so that nobody asks for the same money twice, and leaves it to the worker.
/// `true` if there is nobody to ask: a person does it by hand and says so.
async fn ask(ctx: &mut Ctx<'_>, payment: Uuid, kind: &str, amount: i64, reason: &str, notify: bool) -> Result<bool> {
    let by_hand = sqlx::query_scalar!("select module_id in ('core.cod', 'core.invoice') as \"e!\" from payment where id = $1", payment)
        .fetch_one(&mut *ctx.db)
        .await?;
    let (id, actor) = (Uuid::now_v7(), ctx.who.actor.audit());
    sqlx::query!(
        "insert into payment_transaction (id, payment_id, origin, kind, state, amount_minor, idempotency_key, actor, reason, notify, occurred_at)
         values ($1, $2, 'core', $3, $4, $5, $1::uuid::text, $6, $7, $8, $9)",
        id,
        payment,
        kind,
        if by_hand { "succeeded" } else { "pending" },
        amount,
        actor.1.map_or(actor.0.to_string(), |id| format!("{}:{id}", actor.0)),
        reason,
        notify,
        ctx.now as _
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(|e| match violated(&e) {
        Some("payment_refund_limit" | "payment_capture_limit") => invalid("too_much", "amount", "it is more than is left"),
        _ => e.into(),
    })?;
    if !by_hand {
        // For as long as a day: a provider that does not work at night works in the morning.
        ctx.enqueue(NewJob { max_attempts: 16, priority: 50, ..NewJob::new(ASK, json!({ "transaction": id })) }).await?;
    }
    Ok(by_hand)
}

/// A provider has not said clearly whether money has gone back or has been taken. Somebody has looked there and knows.
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SettleOperation {
    #[serde(skip)]
    pub id: Uuid,
    pub transaction: Uuid,
    /// It has been done, or will be. Otherwise it can be tried again.
    pub done: bool,
}
impl Command for SettleOperation {
    type Output = ();
    const NAME: &'static str = "order.settle_operation";
    const PERMISSION: Permission = Permission::PaymentWrite;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let o = lock(ctx, self.id, Self::PERMISSION, None).await?;
        let t = sqlx::query!(
            "select t.kind, t.amount_minor, t.provider_ref, t.occurred_at as \"at: Time\", t.origin = 'core' as \"ours!\", p.id, p.module_id, p.currency as \"currency: String\"
             from payment_transaction t join payment p on p.id = t.payment_id
             where t.id = $2 and p.order_id = $1 and t.state = 'pending' and (t.kind = 'refund' or (t.kind = 'capture' and t.origin = 'core'))",
            o.id,
            self.transaction
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(|| AppError::conflict("settled", "it has become clear meanwhile"))?;
        // The provider may have told of it already, and not that it was ours. If these were two after all, the shop counts too
        // little as given back, and the provider refuses what is too much; the other way round a customer would get too little.
        let told = sqlx::query!(
            "select provider_ref as \"reference!\", amount_minor from payment_transaction
             where payment_id = $1 and kind = $2 and origin = 'provider' and state <> 'failed' and provider_ref is not null and $5
               and (kind = 'capture' or (amount_minor = $3 and occurred_at > $4::timestamptz - interval '5 minutes'))
             order by occurred_at desc, id desc limit 1",
            t.id,
            t.kind,
            t.amount_minor,
            t.at as _,
            self.done && t.ours
        );
        let told = told.fetch_optional(&mut *ctx.db).await?;
        let minor = told.as_ref().map_or(t.amount_minor, |x| x.amount_minor);
        let operation = Operation {
            kind: if t.kind == "refund" { Kind::Refund } else { Kind::Capture },
            state: if self.done { State::Succeeded } else { State::Failed },
            minor,
            currency: t.currency,
            reference: told.map(|x| x.reference).or(t.provider_ref).unwrap_or_else(|| format!("{BY_HAND}{}", self.transaction)),
            key: t.ours.then(|| self.transaction.to_string()),
            at: None,
            note: String::new(),
        };
        let report = Report { operations: vec![operation], ..Report::nothing_new(t.id) };
        TakeReport { provider: &t.module_id, store: None, report: &report, step: None, by: By::Person }.run(ctx).await?;
        let data = json!({ "number": o.number, "data": { "amount_minor": minor, "done": self.done } });
        ctx.audit(Self::NAME, Some(("order", o.id.to_string())), Some(data)).await
    }
}

/// Payments of an order that are worth asking about now.
pub struct CheckPayment {
    pub id: Uuid,
}
impl Command for CheckPayment {
    type Output = Vec<Uuid>;
    const NAME: &'static str = "order.check_payment";
    const PERMISSION: Permission = Permission::PaymentWrite;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Vec<Uuid>> {
        let o = lock(ctx, self.id, Self::PERMISSION, None).await?;
        let all = sqlx::query_scalar!(
            "update payment set asked_at = null where order_id = $1 and module_id not in ('core.cod', 'core.invoice') returning id",
            o.id
        );
        Ok(all.fetch_all(&mut *ctx.db).await?)
    }
}

/// Nobody has to pay at a provider any more: the order has been cancelled, or the money has come in another way. Whether that is
/// so for each of them is decided when its turn comes, see [`needless`](super::take::needless).
pub(in crate::order) async fn close_all(ctx: &mut Ctx<'_>, o: &Locked, except: Option<Uuid>) -> Result<()> {
    let open = sqlx::query_scalar!(
        "select id from payment where order_id = $1 and module_id not in ('core.cod', 'core.invoice') and captured_minor = 0
           and (not closed or authorized_minor > 0) and id is distinct from $2",
        o.id,
        except
    );
    for p in open.fetch_all(&mut *ctx.db).await? {
        close(ctx, p).await?;
    }
    Ok(())
}
