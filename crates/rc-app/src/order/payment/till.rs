//! Talks to providers, and lets [`TakeReport`] write down what they say. No transaction is open meanwhile.

use super::act::ASK;
use super::begin::{BeginPayment, Begun, Step};
use super::hook::{self, FinishHook, UNDERSTAND};
use super::take::{CLOSE, TakeReport, needless};
use super::trial::{TRIAL, Trial, TrialAnswer};
use super::{Ask, At, Gateways, Hook, Kind, Known, Operation, Range, Report, State, Trouble};
use crate::access::{Permission, Scope, Who};
use crate::catalog::Labels;
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use crate::order::expire::{EXPIRE, ExpireOrder};
use crate::order::{Letter, Step as Happened, lock, record, settle, write_letter};
use crate::queue::NewJob;
use crate::selling::{PaymentKind, PaymentMethod};
use crate::storefront::Visit;
use crate::worker::{Job, JobError, Worker};
use futures::{StreamExt, TryStreamExt};
use jiff::SignedDuration;
use rc_db::Time;
use rc_kernel::Money;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use url::Url;
use uuid::Uuid;

/// Every minute: whose payments have been silent for too long.
pub const CHECKS: &str = "core.check_payments";
/// And this asks about one of them.
const CHECK: &str = "core.check_payment";
/// An order waits a little longer than it has promised if nobody can say whether it has been paid.
const PATIENCE: SignedDuration = SignedDuration::from_hours(1);

/// Somebody who takes money, as the owner chooses them.
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Provider {
    pub id: String,
    #[schema(value_type = BTreeMap<String, String>)]
    pub name: Labels,
    #[schema(value_type = BTreeMap<String, BTreeMap<String, String>>)]
    pub methods: BTreeMap<String, Labels>,
    /// It wants to be told where to send its messages.
    pub listens: bool,
}
#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct Choice {
    #[serde(flatten)]
    pub provider: Provider,
    /// Why nobody can pay with it in this store yet.
    pub trouble: Option<String>,
    /// Where it sends messages about this store.
    pub hook: String,
}

/// What can be paid with now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offers(BTreeMap<String, BTreeMap<String, Range>>);
impl Offers {
    pub(crate) fn take(&self, m: &PaymentMethod, sum: Money) -> bool {
        m.kind != PaymentKind::Module
            || m.provider.as_ref().and_then(|p| self.0.get(p)?.get(&m.method)).is_some_and(|range| range.holds(sum))
    }
}

#[derive(Clone)]
pub struct Till {
    app: App,
    modules: Arc<dyn Gateways>,
    /// With a slash at the end.
    site: String,
}
impl Till {
    pub fn new(app: App, modules: Arc<dyn Gateways>, public_url: &Url) -> Self {
        Till { app, modules, site: public_url.to_string() }
    }
    pub fn sends_to(&self, provider: &str) -> Vec<String> {
        self.of(provider).sends_to(provider)
    }
    fn of(&self, provider: &str) -> &dyn Gateways {
        if provider == TRIAL { &Trial } else { &*self.modules }
    }

    /// For the checkout. A provider that is out of order is left out, and the others go on selling.
    pub async fn offers(&self, v: &Visit) -> Result<Offers> {
        let wanted = sqlx::query_scalar!(
            "select distinct provider as \"p!\" from payment_method where store_id = $1 and kind = 'module' and enabled",
            v.front.id
        );
        let mut all = BTreeMap::new();
        for provider in wanted.fetch_all(&self.app.db).await? {
            let at = At { store: v.front.id, locale: v.locale.clone(), currency: v.currency.code().into() };
            match self.of(&provider).offers(&provider, &at).await {
                Ok(methods) => drop(all.insert(provider, methods)),
                Err(e) => tracing::warn!(provider, error = %e, "nobody can pay with it now"),
            }
        }
        Ok(Offers(all))
    }
    /// For the owner, who wants to know what is missing.
    pub async fn choices(&self, who: &Who, store: Uuid) -> Result<Vec<Choice>> {
        self.app.authorize(who, Permission::StoreRead, Scope::Store(store), false).await?;
        let currency = sqlx::query_scalar!("select default_currency as \"c!: String\" from store where id = $1", store);
        let currency = currency.fetch_optional(&self.app.db).await?.ok_or(AppError::NotFound("store"))?;
        let at = At { store, locale: "en".into(), currency };
        let mut out = Vec::new();
        for provider in self.modules.providers().into_iter().chain(Trial.providers()) {
            let trouble = match self.of(&provider.id).offers(&provider.id, &at).await {
                Ok(o) if o.is_empty() => Some(format!("it does not take {}", at.currency)),
                Ok(_) => None,
                Err(e) => Some(e.to_string()),
            };
            out.push(Choice { hook: format!("{}hooks/{}/{store}", self.site, provider.id), trouble, provider });
        }
        Ok(out)
    }

    /// The customer wants to pay. `back` is where they return, without anything secret in it.
    pub async fn begin(&self, who: &Who, order: Uuid, back: &str) -> Result<Step> {
        let begun = self.app.execute(who, &BeginPayment { order, back, site: &self.site }).await?;
        let (provider, at, start) = match begun {
            Begun::Again(step) => return Ok(step),
            Begun::Start { provider, at, start } => (provider, at, start),
        };
        match self.of(&provider).start(&provider, &at, &start).await {
            Ok(s) => {
                let report = Report { payment: start.payment, ..s.report };
                self.write(&provider, None, &report, Some(&s.step)).await?;
                Ok(s.step)
            }
            Err(Trouble::Refused(why)) => {
                tracing::error!(provider, payment = %start.payment, why, "the provider does not take a payment");
                let failed = Operation {
                    kind: Kind::Capture,
                    state: State::Failed,
                    minor: start.minor,
                    currency: at.currency,
                    reference: start.key,
                    key: None,
                    at: None,
                    note: why.clone(),
                };
                let report = Report { operations: vec![failed], closed: true, ..Report::nothing_new(start.payment) };
                self.write(&provider, None, &report, None).await?;
                Err(AppError::conflict("payment_failed", why))
            }
            Err(e) => {
                tracing::error!(provider, payment = %start.payment, error = %e, "a payment could not be begun");
                Err(AppError::conflict("payment_later", e.to_string()))
            }
        }
    }

    /// Somebody looks at the order, and maybe there is news. Not more often than once in ten seconds.
    pub async fn look(&self, order: Uuid) -> Result<()> {
        let quiet = self.app.now() - SignedDuration::from_secs(10);
        let silent = sqlx::query_scalar!(
            "select id from payment where order_id = $1 and check_at is not null and (asked_at is null or asked_at < $2) order by created_at desc, id desc limit 1",
            order,
            quiet as _
        );
        match silent.fetch_optional(&self.app.db).await? {
            Some(p) => self.check(p).await,
            None => Ok(()),
        }
    }
    /// The owner does not want to wait.
    pub async fn look_now(&self, who: &Who, order: Uuid) -> Result<()> {
        let all = self.app.execute(who, &super::CheckPayment { id: order }).await?;
        futures::stream::iter(all).map(|p| self.check(p)).buffer_unordered(5).try_collect::<()>().await
    }
    async fn check(&self, payment: Uuid) -> Result<()> {
        if !self.app.execute(&Who::system(), &Asking { payment }).await? {
            return Ok(());
        }
        let Some((provider, at, known)) = self.known(payment).await? else { return Ok(()) };
        match self.of(&provider).fetch(&provider, &at, &known).await {
            Ok(r) => self.write(&provider, None, &Report { payment, ..r }, None).await,
            Err(e) => {
                tracing::warn!(provider, %payment, error = %e, "the provider does not say what has become of a payment");
                self.app.execute(&Who::system(), &AskLater { payment }).await
            }
        }
    }
    async fn known(&self, payment: Uuid) -> Result<Option<(String, At, Known)>> {
        let p = sqlx::query!(
            "select p.module_id, p.provider_ref, p.amount_minor, p.currency as \"currency: String\", o.store_id, o.locale as \"locale: String\"
             from payment p join sales_order o on o.id = p.order_id where p.id = $1",
            payment
        );
        Ok(p.fetch_optional(&self.app.db).await?.map(|p| {
            let at = At { store: p.store_id, locale: p.locale, currency: p.currency.clone() };
            (p.module_id, at, Known { id: payment, reference: p.provider_ref, minor: p.amount_minor, currency: p.currency })
        }))
    }
    async fn write(&self, provider: &str, store: Option<Uuid>, report: &Report, step: Option<&Step>) -> Result<()> {
        self.app.execute(&Who::system(), &TakeReport { provider, store, report, step, by_hand: false }).await
    }

    /// The visitor of the trial page has pressed something.
    pub async fn trial(&self, order: Uuid, answer: TrialAnswer) -> Result<()> {
        let open = sqlx::query_scalar!(
            "select id from payment where order_id = $1 and module_id = $2 and not closed and captured_minor = 0 order by created_at desc, id desc limit 1",
            order,
            TRIAL
        );
        let Some(payment) = open.fetch_optional(&self.app.db).await? else { return Ok(()) };
        let Some((provider, _, known)) = self.known(payment).await? else { return Ok(()) };
        self.write(&provider, None, &Trial::answer(&known, answer), None).await
    }

    /// Makes sure that nobody pays any more, or learns that somebody has paid.
    async fn close(&self, payment: Uuid) -> std::result::Result<(), JobError> {
        let Some((provider, at, known)) = self.known(payment).await? else { return Ok(()) };
        let clear = |r: std::result::Result<Report, Trouble>| r.map_err(|e| JobError::Retry(format!("{provider}: {e}")));
        // They may have paid a moment ago, and money that is held would be let go together with the page.
        let report = clear(self.of(&provider).fetch(&provider, &at, &known).await)?;
        self.write(&provider, None, &Report { payment, ..report }, None).await?;
        if !needless(&mut *self.app.db.acquire().await.map_err(AppError::from)?, payment, self.app.now()).await? {
            return Ok(());
        }
        let key = format!("{payment}-close");
        let report = clear(self.of(&provider).ask(&provider, &at, &known, Ask::Void, &key).await)?;
        Ok(self.write(&provider, None, &Report { payment, ..report }, None).await?)
    }
    /// What the owner has asked for. The same key goes with every attempt.
    async fn ask(&self, job: &Job) -> std::result::Result<(), JobError> {
        let id = id(job, "transaction")?;
        let Some(w) = self.app.execute(&Who::system(), &Asked { transaction: id }).await? else { return Ok(()) };
        let Some((provider, at, known)) = self.known(w.payment).await? else { return Ok(()) };
        let ask = match w.kind {
            Kind::Capture => Ask::Capture { minor: w.minor, again: w.again },
            _ => Ask::Refund { minor: w.minor, again: w.again },
        };
        let key = id.to_string();
        let report = match self.of(&provider).ask(&provider, &at, &known, ask, &key).await {
            Ok(r) => Report { payment: w.payment, ..r },
            Err(Trouble::Refused(note)) => {
                // Maybe because somebody has done it in the account of the provider, and that is no reason to alarm anybody.
                if let Ok(r) = self.of(&provider).fetch(&provider, &at, &known).await {
                    self.write(&provider, None, &Report { payment: w.payment, ..r }, None).await?;
                }
                let (currency, reference) = (at.currency, key.clone());
                let failed =
                    Operation { kind: w.kind, state: State::Failed, minor: w.minor, currency, reference, key: Some(key), at: None, note };
                Report { operations: vec![failed], ..Report::nothing_new(w.payment) }
            }
            Err(e) => {
                if job.attempt >= 16 {
                    let nobody = NobodyKnows { payment: w.payment, kind: w.kind, minor: w.minor, why: e.to_string() };
                    self.app.execute(&Who::system(), &nobody).await?;
                }
                return Err(JobError::Retry(format!("{provider}: {e}")));
            }
        };
        if !report.operations.iter().any(|o| o.key.as_deref() == Some(&id.to_string())) {
            tracing::error!(provider, transaction = %id, "the provider has not said what has become of what it was asked for");
        }
        Ok(self.write(&provider, None, &report, None).await?)
    }
    async fn understand(&self, job: &Job) -> std::result::Result<(), JobError> {
        let event = id(job, "event")?;
        let e = sqlx::query!(
            "select module_id, store_id, headers, query, body from provider_event where id = $1 and state = 'received'",
            event
        );
        let Some(e) = e.fetch_optional(&self.app.db).await? else { return Ok(()) };
        let hook = Hook { headers: serde_json::from_value(e.headers).map_err(AppError::from)?, query: e.query, body: e.body };
        let at = At { store: e.store_id, locale: "en".into(), currency: String::new() };
        let done = match self.of(&e.module_id).receive(&e.module_id, &at, &hook).await {
            Ok(reports) => {
                for r in &reports {
                    self.write(&e.module_id, Some(e.store_id), r, None).await?;
                }
                Ok(())
            }
            Err(Trouble::Refused(why)) => {
                tracing::warn!(provider = e.module_id, why, "a message that is not believed");
                Err(why)
            }
            // It is switched off. The message waits for it, see `check_silent`.
            Err(Trouble::Absent(_)) => return Ok(()),
            Err(e) => return Err(JobError::Retry(e.to_string())),
        };
        Ok(self.app.execute(&Who::system(), &FinishHook { event, done }).await?)
    }

    /// Cancels orders that nobody has paid in time, and says how many. One that cannot be does not keep the others.
    pub async fn expire(&self, who: &Who) -> Result<usize> {
        let late = sqlx::query!(
            "select o.id, o.payment_due_at as \"due!: Time\",
                    array(select p.id from payment p where p.order_id = o.id and p.module_id not in ('core.cod', 'core.invoice') and not p.closed and p.state <> 'created') as \"open!\"
             from sales_order o where state = 'open' and payment_status = 'unpaid' and payment_due_at <= $1
               and not exists (select from sub_order p join shipment s on s.sub_order_id = p.id where p.order_id = o.id)
             order by payment_due_at limit 500",
            self.app.now() as _
        )
        .fetch_all(&self.app.db)
        .await?;
        // One bank that does not answer must not keep everybody else waiting.
        let all = futures::stream::iter(late.into_iter().map(|o| self.expire_one(who, o.id, o.due, o.open))).buffer_unordered(8);
        Ok(all.filter(|cancelled| futures::future::ready(*cancelled)).count().await)
    }
    async fn expire_one(&self, who: &Who, id: Uuid, due: Time, open: Vec<Uuid>) -> bool {
        for p in open {
            // Somebody may be typing the number of the card right now, so first that page is closed.
            if let Err(e) = self.close(p).await
                && self.app.now() < due + PATIENCE
            {
                tracing::warn!(order = %id, error = %e, "nobody knows whether it has been paid, so it waits");
                return false;
            }
        }
        let done = self.app.execute(who, &ExpireOrder { id }).await;
        done.unwrap_or_else(|e| {
            tracing::error!(order = %id, error = %e, "an order that is not paid cannot be cancelled");
            false
        })
    }
    async fn check_silent(&self) -> Result<()> {
        let silent = sqlx::query_scalar!("select id from payment where check_at <= $1 order by check_at limit 500", self.app.now() as _);
        let mut db = self.app.db.acquire().await?;
        for p in silent.fetch_all(&mut *db).await? {
            crate::queue::enqueue(&mut db, NewJob::new(CHECK, json!({ "payment": p })).unique(p.to_string())).await?;
        }
        // Messages that came while the module was switched off, or that it could not understand for some hours.
        let now = self.app.now();
        let kept = sqlx::query_scalar!(
            "select e.id from provider_event e join module m on m.id = e.module_id and m.state in ('active', 'degraded')
             where e.state = 'received' and e.received_at between $1 and $2 and not exists (select from job j
                where j.kind = $3 and j.unique_key = e.id::text and (j.status in ('queued', 'running') or (j.status = 'dead' and j.finished_at > $4)))
             order by e.received_at limit 500",
            (now - SignedDuration::from_hours(24 * 29)) as _,
            (now - SignedDuration::from_mins(2)) as _,
            UNDERSTAND,
            (now - SignedDuration::from_hours(6)) as _
        );
        for e in kept.fetch_all(&mut *db).await? {
            crate::queue::enqueue(&mut db, hook::job(e)).await?;
        }
        Ok(())
    }

    pub fn register(&self, w: Worker) -> Worker {
        macro_rules! job {
            ($w:expr, $kind:expr, |$me:ident, $job:ident, $lease:ident| $work:expr) => {{
                let me = self.clone();
                $w.job($kind, move |_, $job, $lease| {
                    let $me = me.clone();
                    Box::pin(async move { $work })
                })
            }};
        }
        let w = job!(w, EXPIRE, |me, _job, lease| {
            let cancelled = me.expire(&crate::worker::who(lease)).await?;
            if cancelled > 0 {
                tracing::info!(cancelled, "orders that nobody has paid in time");
            }
            Ok(())
        });
        let w = job!(w, CHECKS, |me, _job, _lease| Ok(me.check_silent().await?));
        let w = job!(w, CHECK, |me, job, _lease| Ok(me.check(id(job, "payment")?).await?));
        let w = job!(w, CLOSE, |me, job, _lease| me.close(id(job, "payment")?).await);
        let w = job!(w, ASK, |me, job, _lease| me.ask(job).await);
        job!(w, UNDERSTAND, |me, job, _lease| me.understand(job).await)
    }
}
fn id(job: &Job, what: &str) -> std::result::Result<Uuid, JobError> {
    let id = job.payload.get(what).and_then(Value::as_str).and_then(|s| s.parse().ok());
    id.ok_or_else(|| JobError::Fatal(format!("no {what} in the job")))
}

/// Stores that are open and give their goods for money that does not exist.
pub async fn on_trial(app: &App) -> Result<Vec<String>> {
    let all = sqlx::query_scalar!(
        "select distinct s.code from payment_method m join store s on s.id = m.store_id where m.provider = $1 and m.enabled and s.status = 'live' order by 1",
        TRIAL
    );
    Ok(all.fetch_all(&app.db).await?)
}

/// Only one asks at a time: a customer, the owner and the clock may all want to know at once.
struct Asking {
    payment: Uuid,
}
impl Command for Asking {
    type Output = bool;
    const NAME: &'static str = "payment.asking";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<bool> {
        let mine = sqlx::query!(
            "update payment set asked_at = $2 where id = $1 and (asked_at is null or asked_at <= $3)",
            self.payment,
            ctx.now as _,
            (ctx.now - SignedDuration::from_secs(5)) as _
        );
        Ok(mine.execute(&mut *ctx.db).await?.rows_affected() == 1)
    }
}
struct AskLater {
    payment: Uuid,
}
impl Command for AskLater {
    type Output = ();
    const NAME: &'static str = "payment.ask_later";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // Until nothing can happen to it any more, and that is some months.
        sqlx::query!(
            "update payment set check_at = case
                when created_at < $2::timestamptz - interval '130 days' then null
                when created_at < $2::timestamptz - interval '1 day' then $2::timestamptz + interval '6 hours'
                when created_at < $2::timestamptz - interval '1 hour' then $2::timestamptz + interval '1 hour'
                else $2::timestamptz + interval '5 minutes' end
             where id = $1 and check_at <= $2",
            self.payment,
            ctx.now as _
        )
        .execute(&mut *ctx.db)
        .await?;
        // Two weeks ago somebody has paid, and since then nobody says anything. A person has to look.
        let forgotten = sqlx::query_scalar!(
            "select p.order_id from payment p where p.id = $1
               and (p.authorized_minor > 0 or exists (select from payment_transaction t where t.payment_id = p.id and t.state = 'pending'))
               and (select max(t.occurred_at) from payment_transaction t where t.payment_id = p.id) < $2::timestamptz - interval '14 days'
               and not exists (select from order_event e where e.order_id = p.order_id and e.kind = 'payment_unclear' and e.data->>'payment' = p.id::text)",
            self.payment,
            ctx.now as _
        );
        if let Some(of) = forgotten.fetch_optional(&mut *ctx.db).await? {
            let o = lock(ctx, of, Self::PERMISSION, None).await?;
            let data = json!({ "amount_minor": 0, "payment": self.payment });
            let event = record(ctx, o.id, Happened { kind: "payment_unclear", customer_visible: false, message: "", data }).await?;
            write_letter(ctx, o.id, Letter::Attention, Some(event)).await?;
        }
        Ok(())
    }
}
/// Written down before the question leaves: if the process dies then, the next one knows that it may have been heard.
struct Asked {
    transaction: Uuid,
}
struct Wanted {
    payment: Uuid,
    kind: Kind,
    minor: i64,
    again: bool,
}
impl Command for Asked {
    type Output = Option<Wanted>;
    const NAME: &'static str = "payment.asked";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Option<Wanted>> {
        let of = sqlx::query_scalar!(
            "select p.order_id from payment_transaction t join payment p on p.id = t.payment_id where t.id = $1",
            self.transaction
        );
        let Some(of) = of.fetch_optional(&mut *ctx.db).await? else { return Ok(None) };
        let o = lock(ctx, of, Self::PERMISSION, None).await?;
        let t = sqlx::query!(
            "select payment_id, kind, amount_minor, asked_at as \"asked_at: Time\" from payment_transaction
             where id = $1 and state = 'pending' and provider_ref is null for update",
            self.transaction
        );
        let Some(t) = t.fetch_optional(&mut *ctx.db).await? else { return Ok(None) };
        let (kind, again) = (if t.kind == "capture" { Kind::Capture } else { Kind::Refund }, t.asked_at.is_some());
        if kind == Kind::Capture && o.state == "cancelled" && !again {
            // Nobody sells anything here any more, and the bank has not heard of it yet.
            sqlx::query!(
                "update payment_transaction set state = 'failed', error = 'the order has been cancelled' where id = $1",
                self.transaction
            )
            .execute(&mut *ctx.db)
            .await?;
            settle(ctx, o.id).await?;
            return Ok(None);
        }
        sqlx::query!("update payment_transaction set asked_at = coalesce(asked_at, $2) where id = $1", self.transaction, ctx.now as _)
            .execute(&mut *ctx.db)
            .await?;
        Ok(Some(Wanted { payment: t.payment_id, kind, minor: t.amount_minor, again }))
    }
}
/// A whole day of asking has brought no answer, so a person has to look.
struct NobodyKnows {
    payment: Uuid,
    kind: Kind,
    minor: i64,
    why: String,
}
impl Command for NobodyKnows {
    type Output = ();
    const NAME: &'static str = "payment.nobody_knows";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let of = sqlx::query_scalar!("select order_id from payment where id = $1", self.payment).fetch_one(&mut *ctx.db).await?;
        let o = lock(ctx, of, Self::PERMISSION, None).await?;
        let why: String = self.why.chars().filter(|c| !c.is_control()).take(500).collect();
        let data = json!({ "amount_minor": self.minor, "payment": self.payment });
        let kind = if self.kind == Kind::Capture { "capture_unclear" } else { "refund_unclear" };
        let event = record(ctx, o.id, Happened { kind, customer_visible: false, message: &why, data }).await?;
        write_letter(ctx, o.id, Letter::Attention, Some(event)).await
    }
}
