//! What a provider has told is written down, and everything that follows from it is done: here and nowhere else.

use super::act::{close_all, give_all_back};
use super::{Kind, Operation, Report, State, Step};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx};
use crate::order::place::reserve;
use crate::order::{self as order, Letter, Locked, lock, lock_goods, record, settle, tell, write_letter};
use crate::queue::NewJob;
use jiff::SignedDuration;
use rc_db::Time;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

/// The job that makes sure nobody pays what nobody waits for.
pub(super) const CLOSE: &str = "core.close_payment";

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// What is being waited for, and so when it is worth asking again: pauses in minutes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The customer has gone to pay.
    Waiting,
    /// The bank is working on something.
    Pending,
    /// Money that is held is let go in a week or a month.
    Held,
    /// It is paid. A bank may take it back for some months, and the owner may give it back in the account of the provider.
    Taken,
    Over,
}
impl Phase {
    fn pauses(self) -> &'static [i64] {
        match self {
            Phase::Waiting => &[2, 10, HOUR, DAY],
            Phase::Pending => &[2, 10, HOUR, 6 * HOUR, DAY, DAY, DAY, DAY, DAY, DAY, DAY, DAY, DAY, DAY],
            Phase::Held => &[DAY; 31],
            Phase::Taken => &[DAY, 6 * DAY, 23 * DAY, 30 * DAY, 30 * DAY, 30 * DAY],
            Phase::Over => &[],
        }
    }
}

pub(super) struct TakeReport<'a> {
    pub provider: &'a str,
    /// Whose message it is. `None`: we have asked ourselves.
    pub store: Option<Uuid>,
    pub report: &'a Report,
    /// Where the customer goes, if they have just begun to pay.
    pub step: Option<&'a Step>,
    pub by: By,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Provider,
    /// Not the provider but a person has said it, so there is nobody to tell that it has gone wrong.
    Person,
    /// Somebody is making sure at this moment that nobody pays any more, and does not have to be told to begin with it.
    Closing,
}
/// A payment as the journal knows it.
struct Purse {
    state: String,
    closed: bool,
    currency: String,
    authorized: i64,
    captured: i64,
    /// Something at the provider is not over yet.
    pending: bool,
    /// And that something is a payment and not a refund.
    paying: bool,
    check_at: Option<Time>,
    checks: i32,
}
impl Purse {
    async fn read(ctx: &mut Ctx<'_>, payment: Uuid) -> Result<Self> {
        let p = sqlx::query_as!(
            Purse,
            "select p.state, p.closed, p.currency as \"currency: String\", p.authorized_minor as authorized, p.captured_minor as captured,
                    p.check_at as \"check_at: Time\", p.checks,
                    exists (select from payment_transaction t where t.payment_id = p.id and t.state = 'pending') as \"pending!\",
                    exists (select from payment_transaction t where t.payment_id = p.id and t.state = 'pending' and t.kind in ('authorize', 'capture')) as \"paying!\"
             from payment p where p.id = $1 for update of p",
            payment
        );
        Ok(p.fetch_one(&mut *ctx.db).await?)
    }
    /// What it is now, if the customer `has_to_go` somewhere to pay.
    fn state_now(&self, closed: bool, has_to_go: bool) -> &str {
        if self.captured > 0 {
            "captured"
        } else if self.authorized > 0 {
            "authorized"
        } else if self.paying {
            "pending"
        } else if self.state == "cancelled" || (closed && self.state == "authorized") {
            "cancelled"
        } else if closed {
            "failed"
        } else if has_to_go || self.state != "created" {
            "action_required"
        } else {
            "created"
        }
    }
    fn phase(&self, closed: bool) -> Phase {
        if self.pending {
            Phase::Pending
        } else if self.captured > 0 {
            Phase::Taken
        } else if self.authorized > 0 {
            Phase::Held
        } else if !closed {
            Phase::Waiting
        } else {
            Phase::Over
        }
    }
    /// When to ask again, and how many times it has been asked about the same. `None`: enough.
    fn next_check(&self, now: Time, was: Phase, phase: Phase) -> (Option<Time>, i32) {
        let checks = if was == phase { self.checks.max(0) } else { 0 };
        match self.check_at {
            Some(t) if t > now && was == phase => (Some(t), checks),
            _ => match phase.pauses().get(checks as usize) {
                Some(m) => (Some(now + SignedDuration::from_mins(*m)), checks.saturating_add(1)),
                None => (None, checks),
            },
        }
    }
}
/// An operation that has changed something.
struct News {
    kind: Kind,
    state: State,
    minor: i64,
    note: String,
    /// Why the owner has given the money back, and whether the customer wants a letter about it.
    reason: String,
    notify: bool,
    /// The shop has asked for it.
    ours: bool,
}

impl Command for TakeReport<'_> {
    type Output = ();
    const NAME: &'static str = "payment.report";
    const PERMISSION: Permission = Permission::System;
    // The history of the order says it.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let r = self.report;
        let of = sqlx::query_scalar!(
            "select p.order_id from payment p join sales_order o on o.id = p.order_id
             where p.id = $1 and p.module_id = $2 and ($3::uuid is null or o.store_id = $3)",
            r.payment,
            self.provider,
            self.store
        );
        let Some(of) = of.fetch_optional(&mut *ctx.db).await? else {
            // The same account may take money for something else too.
            tracing::info!(provider = self.provider, payment = %r.payment, "news about a payment that is not ours");
            return Ok(());
        };
        // Whoever may run this may see the order.
        let o = lock(ctx, of, Permission::Anyone, None).await?;
        let was = Purse::read(ctx, r.payment).await?;
        let (mut news, mut changed) = (Vec::new(), false);
        // First what has our key: a report names them in any order, and somebody else's refund of the same sum must not be taken
        // for ours. But a refusal is the last thing to believe: maybe another line says that it has been done after all.
        let mut all: Vec<&Operation> = r.operations.iter().collect();
        all.sort_by_key(|x| (x.key.is_none() || x.state == State::Failed, x.key.is_some()));
        for x in all {
            match self.write(ctx, &was, x).await? {
                Written::Nothing => {}
                Written::Quietly => changed = true,
                Written::News(n) => news.push(n),
            }
        }
        news.extend(self.nothing_was_taken(ctx).await?);
        let now = Purse::read(ctx, r.payment).await?;
        // A page that has just been opened is open, even if nobody has waited for it and another payment has begun meanwhile.
        let closed = r.closed || (was.closed && self.step.is_none());
        let state = now.state_now(closed, self.step.is_some()).to_string();
        let (before, phase) = (was.phase(was.closed), now.phase(closed));
        let (check_at, checks) = now.next_check(ctx.now, before, phase);
        sqlx::query!(
            "update payment set state = $2, closed = $3, provider_ref = coalesce(provider_ref, $4), step = coalesce($5, step), test = test or $6,
                    check_at = $7, checks = $8, asked_at = case when $9 then $10 when $5::jsonb is null then asked_at end where id = $1",
            r.payment,
            state,
            closed,
            r.reference,
            self.step.map(serde_json::to_value).transpose()?,
            r.test,
            check_at as _,
            checks,
            // A bank that has just said that it is thinking says the same a second later.
            now.pending,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        if check_at.is_none() && was.check_at.is_some() && [Phase::Pending, Phase::Held].contains(&phase) {
            nobody_knows(ctx, &o, r.payment).await?;
        }
        if news.is_empty() && !changed && state == was.state {
            let open = phase == Phase::Waiting || (now.authorized > 0 && now.captured == 0);
            if open && self.by == By::Provider && needless(&mut *ctx.db, r.payment, ctx.now).await?.is_some() {
                // It has been asked to close or to let go, and has not. Money of a customer must not be forgotten there.
                close_after(ctx, r.payment, SignedDuration::from_hours(1)).await?;
            }
            return Ok(());
        }
        let status = settle(ctx, o.id).await?;
        if status == "unpaid" && now.captured == 0 {
            // The bank has thought it over, or has let the money go. There is a day to pay in another way, and then the goods
            // can be sold to others: an order without an end would hold them for ever.
            sqlx::query!(
                "update sales_order set payment_due_at = $2 where id = $1 and payment_due_at is null and state = 'open'",
                o.id,
                (ctx.now + SignedDuration::from_hours(24)) as _
            )
            .execute(&mut *ctx.db)
            .await?;
        }
        self.follow(ctx, &o, &was, &now, (&state, &status), news).await?;
        if now.authorized > 0 && now.captured == 0 && self.by == By::Provider && needless(&mut *ctx.db, r.payment, ctx.now).await?.is_some()
        {
            close(ctx, r.payment).await?;
        }
        if status == "overpaid" && o.payment_status != "overpaid" && self.by != By::Person {
            attention(ctx, &o, step("overpaid", false, "", self.about(now.captured.saturating_sub(was.captured)))).await?;
        }
        Ok(())
    }
}
impl TakeReport<'_> {
    async fn write(&self, ctx: &mut Ctx<'_>, was: &Purse, x: &Operation) -> Result<Written> {
        let payment = self.report.payment;
        if x.minor <= 0 || x.currency != was.currency || x.reference.is_empty() {
            tracing::error!(provider = self.provider, %payment, operation = ?x, "an operation that cannot be true");
            return Ok(Written::Nothing);
        }
        let at = x.at.filter(|t| *t < ctx.now).unwrap_or(ctx.now);
        let note: String = x.note.chars().filter(|c| !c.is_control()).take(500).collect();
        // By our key first: an operation that we have asked for has no name at the provider until it answers. Then by its name.
        // What has neither may still be the one that a person has found in the account of the provider, or a capture that has
        // been asked for: a hold is taken only once, whoever was quicker.
        let found = sqlx::query!(
            "select id, state, amount_minor, reason, notify, said, coalesce(starts_with(provider_ref, $7), false) as \"by_hand!\", origin = 'core' as \"ours!\", coalesce(provider_ref = $3, false) as \"named!\"
             from payment_transaction
             where payment_id = $1 and kind = $2 and (provider_ref = $3 or idempotency_key = $4
                   or ($4::text is null and $5 <> 'failed' and origin = 'core' and state <> 'failed' and coalesce(starts_with(provider_ref, $7), true)
                       and (kind = 'capture' or (state = 'succeeded' and amount_minor = $6))))
             order by idempotency_key = $4 desc nulls last, provider_ref = $3 desc nulls last, occurred_at, id",
            payment,
            x.kind.key(),
            x.reference,
            x.key,
            x.state.key(),
            x.minor,
            BY_HAND
        );
        let mut found = found.fetch_all(&mut *ctx.db).await?.into_iter();
        let Some(old) = found.next() else {
            sqlx::query!(
                "insert into payment_transaction (id, payment_id, origin, kind, state, amount_minor, provider_ref, error, actor, occurred_at)
                 values ($1, $2, 'provider', $3, $4, $5, $6, nullif($7, ''), $8, $9)",
                Uuid::now_v7(),
                payment,
                x.kind.key(),
                x.state.key(),
                x.minor,
                x.reference,
                note,
                format!("module:{}", self.provider),
                at as _
            )
            .execute(&mut *ctx.db)
            .await?;
            let (kind, state, minor) = (x.kind, x.state, x.minor);
            return Ok(Written::News(News { kind, state, minor, note, reason: String::new(), notify: false, ours: false }));
        };
        let same = old.state == x.state.key();
        // What is over does not begin again. Only a refund may come back from the bank after everybody thought it was done, if it is
        // the very same one, and a person may have been wrong.
        let comes_back = matches!(x.kind, Kind::Refund | Kind::Void);
        let undone =
            old.state == "succeeded" && x.state == State::Failed && ((old.said && (old.named || old.by_hand)) || (comes_back && old.named));
        if (!same && old.state != "pending" && x.state == State::Pending) || (old.state == "succeeded" && !same && !undone) {
            return Ok(Written::Nothing);
        }
        let confirmed = old.said && self.by != By::Person;
        if same && old.named && !confirmed {
            return Ok(Written::Nothing);
        }
        // It was told without our key before, and now it turns out to be ours. Sums are counted by the update below.
        let twin = found.find(|t| t.named);
        if let Some(t) = &twin {
            sqlx::query!("delete from payment_transaction where id = $1", t.id).execute(&mut *ctx.db).await?;
        }
        // What is done under this name does not become undone because it turns out to be ours.
        let done = twin.as_ref().filter(|t| t.state == "succeeded" && !(x.state == State::Failed && comes_back));
        let (state, minor) = done.map_or((x.state.key(), x.minor), |t| ("succeeded", t.amount_minor));
        sqlx::query!(
            "update payment_transaction set provider_ref = $3, state = $2, error = nullif($5, ''), said = $8,
                    amount_minor = case when state = $2 and not $7 then amount_minor else $4 end,
                    occurred_at = case when state = $2 then occurred_at else $6 end
             where id = $1",
            old.id,
            state,
            x.reference,
            minor,
            note,
            at as _,
            old.said || twin.is_some(),
            self.by == By::Person && x.state == State::Succeeded && done.is_none()
        )
        .execute(&mut *ctx.db)
        .await?;
        let (reason, notify, ours) = (old.reason, old.notify, old.ours);
        if same || done.is_some() || twin.as_ref().is_some_and(|t| t.state == x.state.key()) {
            if !same && notify && x.kind == Kind::Refund && state == "succeeded" {
                // The history has it already, and the customer still waits for the letter that was promised.
                let event = sqlx::query!(
                    "select e.id, e.order_id from order_event e join payment p on p.order_id = e.order_id
                     where p.id = $1 and e.kind = 'refunded' and e.data->>'payment' = $1::uuid::text order by e.at desc, e.id desc limit 1",
                    payment
                );
                if let Some(event) = event.fetch_optional(&mut *ctx.db).await? {
                    write_letter(ctx, event.order_id, Letter::Refunded, Some(event.id)).await?;
                }
            }
            return Ok(Written::Quietly);
        }
        Ok(Written::News(News { kind: x.kind, state: x.state, minor: x.minor, note, reason, notify, ours }))
    }
    /// If the hold is over, all of it, nobody has taken the money and nobody will, whatever a person has said.
    async fn nothing_was_taken(&self, ctx: &mut Ctx<'_>) -> Result<Vec<News>> {
        let wrong = sqlx::query!(
            "update payment_transaction c set state = 'failed', said = false, error = 'the hold is over, and nobody has taken the money'
             where c.payment_id = $1 and c.kind = 'capture' and c.origin = 'core' and (c.state = 'pending' or (c.state = 'succeeded' and c.said))
               and (select sum(case t.kind when 'authorize' then t.amount_minor else -t.amount_minor end) from payment_transaction t
                    where t.payment_id = $1 and t.kind in ('authorize', 'void') and t.state = 'succeeded') <= 0
             returning c.amount_minor, c.error as \"error!\"",
            self.report.payment
        );
        let wrong = wrong.fetch_all(&mut *ctx.db).await?.into_iter();
        let news = |x: (i64, String)| News {
            kind: Kind::Capture,
            state: State::Failed,
            minor: x.0,
            note: x.1,
            reason: String::new(),
            notify: false,
            ours: true,
        };
        Ok(wrong.map(|w| news((w.amount_minor, w.error))).collect())
    }
    fn about(&self, minor: i64) -> serde_json::Value {
        json!({ "amount_minor": minor, "payment": self.report.payment, "test": self.report.test })
    }

    /// The history, letters, and what happens to the order. `what` has become of the payment and of the money of the order.
    async fn follow(&self, ctx: &mut Ctx<'_>, o: &Locked, was: &Purse, now: &Purse, what: (&str, &str), news: Vec<News>) -> Result<()> {
        let about = |minor: i64| self.about(minor);
        let ((state, status), cancelled) = (what, o.state == "cancelled");
        let got = now.captured.saturating_sub(was.captured);
        // Modules have heard of this order, so they may hear of its money.
        let mut known = !o.awaits_money;
        if got > 0 {
            let event = record(ctx, o.id, step("paid", true, "", about(got))).await?;
            // Everybody hears that there is an order before they hear that it is paid, and nobody of one that never was.
            if cancelled {
                let asked = news.iter().any(|n| n.ours && (n.kind, n.state) == (Kind::Capture, State::Succeeded));
                known |= self.late(ctx, o, Late::Taken { got, asked }).await?;
            } else {
                if !confirm(ctx, o).await? {
                    write_letter(ctx, o.id, Letter::Paid, Some(event)).await?;
                }
                known = true;
            }
            if known {
                tell(ctx, o, "order.pay", "order.paid", json!({ "amount_minor": got })).await?;
            }
            // Another page where the same order can be paid may still be open.
            close_all(ctx, o, Some(self.report.payment)).await?;
        } else if now.authorized > 0 && was.authorized == 0 && now.captured == 0 {
            record(ctx, o.id, step("authorized", false, "", about(now.authorized))).await?;
            if cancelled {
                known |= self.late(ctx, o, Late::Held).await?;
            } else {
                confirm(ctx, o).await?;
                known = true;
                close_all(ctx, o, Some(self.report.payment)).await?;
            }
        } else if state == "pending" && was.state != "pending" {
            record(ctx, o.id, step("processing", false, "", about(0))).await?;
            if !cancelled {
                confirm(ctx, o).await?;
                known = true;
            }
        }
        // Nobody has to stop packing what is paid, or look after money that nobody wants any more.
        let settled = cancelled || ["paid", "overpaid", "authorized"].contains(&status);
        // Two letters about one thing are one too many.
        let not_taken = news.iter().any(|n| n.ours && (n.kind, n.state) == (Kind::Capture, State::Failed));
        for n in news {
            match (n.kind, n.state) {
                (Kind::Refund, State::Succeeded) => {
                    let event = record(ctx, o.id, step("refunded", false, &n.reason, about(n.minor))).await?;
                    if known {
                        tell(ctx, o, "order.refund", "order.refunded", json!({ "amount_minor": n.minor })).await?;
                    }
                    if n.notify {
                        write_letter(ctx, o.id, Letter::Refunded, Some(event)).await?;
                    }
                }
                (Kind::Refund, State::Failed) | (Kind::Capture, State::Failed) if n.ours || n.kind == Kind::Refund => {
                    let what = if n.kind == Kind::Refund { "refund_failed" } else { "capture_failed" };
                    let gone = step(what, false, &n.note, about(n.minor));
                    // If the money is there all the same, that is no trouble. Only while it is held somebody has to try once more.
                    let trouble = n.kind == Kind::Refund || !settled || (!cancelled && now.authorized > 0 && now.captured == 0);
                    if self.by == By::Person || !trouble {
                        record(ctx, o.id, gone).await?;
                    } else {
                        attention(ctx, o, gone).await?;
                    }
                }
                (Kind::Chargeback, State::Succeeded) => attention(ctx, o, step("chargeback", false, &n.note, about(n.minor))).await?,
                (Kind::ChargebackReversal, State::Succeeded) => {
                    record(ctx, o.id, step("chargeback_won", false, &n.note, about(n.minor))).await?;
                }
                // The bank has let it go by itself, and somebody may be packing the goods.
                (Kind::Void, State::Succeeded) if !settled && !not_taken && was.authorized > 0 => {
                    attention(ctx, o, step("hold_lost", false, &n.note, about(n.minor))).await?;
                }
                (Kind::Void, State::Succeeded) => {
                    record(ctx, o.id, step("let_go", false, &n.note, about(n.minor))).await?;
                }
                (Kind::Capture | Kind::Authorize, State::Failed) => {
                    record(ctx, o.id, step("payment_failed", false, &n.note, about(n.minor))).await?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The order was cancelled, and then the money came. If that was because nobody paid, and everything can be taken again,
    /// the customer gets what they have paid for. Otherwise it goes back, or a person decides. `true` if there is an order again.
    async fn late(&self, ctx: &mut Ctx<'_>, o: &Locked, what: Late) -> Result<bool> {
        let how = sqlx::query!(
            "select coalesce(data->>'late', '') = 'true' as \"late!\", coalesce(data->>'refund', '') = 'true' as \"refund!\", message
             from order_event where order_id = $1 and kind = 'cancelled' order by at desc, id desc limit 1",
            o.id
        );
        let how = how.fetch_optional(&mut *ctx.db).await?;
        // The owner has said so when they cancelled it, or has asked for this money before and does not want it any more.
        if let (Late::Taken { asked, .. }, Some(h)) = (&what, &how)
            && (*asked || h.refund)
        {
            give_all_back(ctx, o, &h.message, false).await?;
            return Ok(false);
        }
        if !how.is_some_and(|h| h.late) || !take_again(ctx, o.id).await? {
            // What is only held is let go.
            if let Late::Taken { got, .. } = &what {
                let got = *got;
                attention(ctx, o, step("money_left", false, "", self.about(got))).await?;
            }
            return Ok(false);
        }
        sqlx::query!("update sales_order set state = 'open', payment_due_at = null where id = $1", o.id).execute(&mut *ctx.db).await?;
        settle(ctx, o.id).await?;
        let event = record(ctx, o.id, step("revived", false, "", json!({}))).await?;
        if !confirm(ctx, o).await? {
            // They have been told that it was cancelled.
            let (letter, event) = if let Late::Held = what { (Letter::Placed, None) } else { (Letter::Paid, Some(event)) };
            write_letter(ctx, o.id, letter, event).await?;
            order::emit(ctx, o.id, &o.number, o.store, "order.reopened").await?;
        }
        Ok(true)
    }
}
/// What has come after the order was cancelled.
enum Late {
    Taken {
        got: i64,
        /// By a request of the shop.
        asked: bool,
    },
    Held,
}
/// What has become of an operation in the journal.
enum Written {
    Nothing,
    /// The journal is clearer now, and there is nothing to tell anybody.
    Quietly,
    News(News),
}
/// The name of an operation that a person has found at the provider, until the provider says how it is called.
pub(super) const BY_HAND: &str = "by-hand-";

/// Whether nobody needs this payment any more: the order is off, or its time is over, or it has been paid in another way. A page
/// that is still open would take all of the sum once more. Money that is held stays as long as anything is left to pay with it.
/// If so, says how much the shop knows to be held: only that may be let go, and not what somebody is paying at this moment.
pub(super) async fn needless(db: &mut PgConnection, payment: Uuid, now: Time) -> Result<Option<i64>> {
    let needless = sqlx::query_scalar!(
        "select p.authorized_minor
         from payment p join sales_order o on o.id = p.order_id,
              lateral (select coalesce(sum(a.counts_minor), 0) as got,
                              coalesce(sum(a.authorized_minor) filter (where a.captured_minor = 0), 0) as held,
                              coalesce(sum(a.authorized_minor) filter (where a.captured_minor = 0 and (a.created_at, a.id) < (p.created_at, p.id)), 0) as before
                       from payment a where a.order_id = o.id and a.id <> p.id) x
         where p.id = $1 and p.captured_minor = 0 and (not p.closed or p.authorized_minor > 0) and (o.state = 'cancelled'
                or (o.payment_status = 'unpaid' and o.payment_due_at <= $2)
                or case when p.authorized_minor = 0 then x.got > 0 or x.held > 0 else x.got + x.before >= o.total_minor end)",
        payment,
        now as _
    );
    Ok(needless.fetch_optional(db).await?)
}
/// Somebody has paid, and for weeks nobody can say what has become of it. A person has to look, and one letter about it is enough.
pub(super) async fn nobody_knows(ctx: &mut Ctx<'_>, o: &Locked, payment: Uuid) -> Result<()> {
    let told = sqlx::query_scalar!(
        "select exists (select from order_event where order_id = $1 and kind = 'payment_unclear' and data->>'payment' = $2::uuid::text) as \"t!\"",
        o.id,
        payment
    );
    if told.fetch_one(&mut *ctx.db).await? {
        return Ok(());
    }
    attention(ctx, o, step("payment_unclear", false, "", json!({ "amount_minor": 0, "payment": payment }))).await
}

fn step<'a>(kind: &'static str, customer_visible: bool, message: &'a str, data: serde_json::Value) -> order::Step<'a> {
    order::Step { kind, customer_visible, message, data }
}
/// The goods and the promotions of a cancelled order, all together or none of them.
async fn take_again(ctx: &mut Ctx<'_>, id: Uuid) -> Result<bool> {
    lock_goods(&mut *ctx.db, id).await?;
    sqlx::query("savepoint take_again").execute(&mut *ctx.db).await?;
    let taken = async {
        reserve(ctx, id).await?;
        let used = sqlx::query!("update promotion_redemption set state = 'applied' where order_id = $1 and state = 'released'", id);
        used.execute(&mut *ctx.db).await.map_err(|e| match violated(&e) {
            Some(c) if c.starts_with("promotion") => AppError::conflict("used_up", "the promotion has been used up"),
            _ => e.into(),
        })?;
        Ok(())
    };
    match taken.await {
        Ok(()) => Ok(true),
        Err(AppError::Conflict { .. }) => {
            sqlx::query("rollback to savepoint take_again").execute(&mut *ctx.db).await?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}
/// The order is real from now on, and everybody may hear of it. `false` if they have heard already.
pub(in crate::order) async fn confirm(ctx: &mut Ctx<'_>, o: &Locked) -> Result<bool> {
    let first = sqlx::query!("update sales_order set awaits_money = false where id = $1 and awaits_money", o.id);
    if first.execute(&mut *ctx.db).await?.rows_affected() == 0 {
        return Ok(false);
    }
    write_letter(ctx, o.id, Letter::Placed, None).await?;
    write_letter(ctx, o.id, Letter::NewOrder, None).await?;
    order::emit(ctx, o.id, &o.number, o.store, "order.placed").await?;
    Ok(true)
}
/// The owner hears of it even if nobody opens the order.
async fn attention(ctx: &mut Ctx<'_>, o: &Locked, step: order::Step<'_>) -> Result<()> {
    let event = record(ctx, o.id, step).await?;
    write_letter(ctx, o.id, Letter::Attention, Some(event)).await
}
/// After this change nobody waits for this payment any more.
pub(super) async fn close(ctx: &mut Ctx<'_>, payment: Uuid) -> Result<()> {
    close_after(ctx, payment, SignedDuration::ZERO).await
}
async fn close_after(ctx: &mut Ctx<'_>, payment: Uuid, delay: SignedDuration) -> Result<()> {
    ctx.enqueue(NewJob { delay, ..NewJob::new(CLOSE, json!({ "payment": payment })).unique(payment.to_string()) }).await?;
    Ok(())
}
