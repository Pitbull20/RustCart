//! Modules that take money, as the orders see them: [`Gateways`] of `rc-app`.

use crate::bindings::exported::payment_checkout::{NextStep, StartRequest};
use crate::bindings::exported::payment_webhooks::Webhook;
use crate::bindings::host::payment_types::{self as wit, OperationKind, OperationState};
use crate::bindings::host::types::{CallContext, ModuleError, Money};
use crate::manager::Modules;
use crate::net::check_url;
use crate::runtime::{CallError, Module, Outcome, Request};
use rc_app::Who;
use rc_app::order::payment::{
    Answer, Ask, At, Gateways, Hook, Kind, Known, Operation, Provider, Range, Report, Start, Started, State, Step, Trouble,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Settings change rarely, and the checkout is opened all the time.
const REMEMBERED: Duration = Duration::from_secs(30);

type Key = (String, Uuid, String);
type Offers = BTreeMap<String, Range>;
#[derive(Default)]
pub(crate) struct OfferMemory(Mutex<HashMap<Key, (Instant, Offers)>>);
impl OfferMemory {
    fn get(&self, key: &Key) -> Option<Offers> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(key).filter(|(at, _)| at.elapsed() < REMEMBERED).map(|(_, o)| o.clone())
    }
    fn put(&self, key: Key, offers: Offers) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key, (Instant::now(), offers));
    }
    pub fn forget(&self, module: &str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).retain(|k, _| k.0 != module);
    }
}

fn context(who: &Who, at: &At) -> CallContext {
    CallContext {
        store_id: at.store.to_string(),
        vendor_id: None,
        locale: at.locale.clone(),
        currency: at.currency.clone(),
        request_id: who.request_id.clone(),
        sandbox: false,
    }
}
fn answer<T>(done: Outcome<T>) -> Result<T, Trouble> {
    done.0.map_err(|e| match e {
        CallError::Module(ModuleError::InvalidInput(t) | ModuleError::Rejected(t)) => Trouble::Refused(t),
        CallError::Module(ModuleError::NotConfigured(t)) => Trouble::NotConfigured(t),
        CallError::Missing(what) => Trouble::Absent(what.into()),
        // It may have asked the provider before it crashed or ran out of time.
        e => Trouble::Unclear(e.to_string()),
    })
}
/// A module that has answered nonsense may have done something all the same.
fn nonsense(what: &str) -> Trouble {
    Trouble::Unclear(format!("the module has answered with {what}"))
}
fn report(r: wit::Report) -> Result<Report, Trouble> {
    Ok(Report {
        payment: r.payment_id.parse().map_err(|_| nonsense("a payment that cannot be"))?,
        reference: r.provider_ref.filter(|s| !s.is_empty()),
        operations: r.operations.into_iter().map(operation).collect(),
        closed: r.closed,
        test: r.test,
    })
}
fn operation(o: wit::Operation) -> Operation {
    Operation {
        kind: match o.kind {
            OperationKind::Authorize => Kind::Authorize,
            OperationKind::Capture => Kind::Capture,
            OperationKind::Refund => Kind::Refund,
            OperationKind::Void => Kind::Void,
            OperationKind::Chargeback => Kind::Chargeback,
            OperationKind::ChargebackReversal => Kind::ChargebackReversal,
        },
        state: match o.state {
            OperationState::Pending => State::Pending,
            OperationState::Succeeded => State::Succeeded,
            OperationState::Failed => State::Failed,
        },
        minor: o.amount.minor,
        currency: o.amount.currency,
        reference: o.provider_ref,
        key: o.idempotency_key,
        at: o.occurred_at.and_then(|t| t.parse().ok()),
        note: o.note,
    }
}

impl Modules {
    fn pays(&self, id: &str) -> Result<Arc<Module>, Trouble> {
        self.get(id).ok_or_else(|| Trouble::Absent(id.into()))
    }
    fn step(m: &Module, step: NextStep) -> Result<Step, Trouble> {
        let allowed = &m.env.manifest.permissions.send_to;
        let checked = |to: String| match check_url(&to, allowed) {
            Ok(_) => Ok(to),
            Err(why) => {
                // Whatever waits at that address, nobody will pay there. The owner finds the reason in the order too.
                m.complain(&format!("customers cannot be sent there: {why}"));
                Err(Trouble::Refused(format!("customers cannot be sent there: {why}")))
            }
        };
        Ok(match step {
            NextStep::None => Step::Nowhere,
            NextStep::Redirect(to) => Step::Go(checked(to)?),
            NextStep::PostForm((to, fields)) => Step::Form(checked(to)?, fields),
        })
    }
}
impl Gateways for Modules {
    fn providers(&self) -> Vec<Provider> {
        let all = self.running().into_iter().filter(|m| !m.env.manifest.payment.is_empty());
        let mut all: Vec<Provider> = all
            .map(|m| Provider {
                id: m.env.manifest.id.clone(),
                name: m.env.manifest.name.clone(),
                methods: m.env.manifest.payment.iter().map(|p| (p.code.clone(), p.title.clone())).collect(),
                listens: m.env.manifest.provides.contains_key("payment-webhooks"),
            })
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }
    fn sends_to(&self, provider: &str) -> Vec<String> {
        self.get(provider).map(|m| m.env.manifest.permissions.send_to.clone()).unwrap_or_default()
    }
    fn offers<'a>(&'a self, provider: &'a str, at: &'a At) -> Answer<'a, Offers> {
        Box::pin(async move {
            let m = self.pays(provider)?;
            let key = (provider.to_string(), at.store, at.currency.clone());
            if let Some(known) = self.offer_memory().get(&key) {
                return Ok(known);
            }
            let who = Who::system();
            let offers = answer(m.offers(&who, context(&who, at)).await)?;
            // A limit in another currency says nothing about this one.
            let limit = |m: Option<Money>| m.filter(|m| m.currency == at.currency).map(|m| m.minor);
            let known = |code: &str| m.env.manifest.payment.iter().any(|p| p.code == code);
            let offers = offers.into_iter().filter(|o| known(&o.method));
            let offers: Offers = offers.map(|o| (o.method, Range { min: limit(o.min), max: limit(o.max) })).collect();
            self.offer_memory().put(key, offers.clone());
            Ok(offers)
        })
    }
    fn start<'a>(&'a self, provider: &'a str, at: &'a At, s: &'a Start) -> Answer<'a, Started> {
        Box::pin(async move {
            let (m, who) = (self.pays(provider)?, Who::system());
            let req = StartRequest {
                payment_id: s.payment.to_string(),
                method: s.method.clone(),
                amount: Money { minor: s.minor, currency: at.currency.clone() },
                title: s.title.clone(),
                expires_at: s.expires_at.to_string(),
                return_url: s.back.clone(),
                webhook_url: s.hook.clone(),
                idempotency_key: s.key.clone(),
            };
            let started = answer(m.start_payment(&who, context(&who, at), req).await)?;
            Ok(Started { step: Self::step(&m, started.step)?, report: report(started.report)? })
        })
    }
    fn fetch<'a>(&'a self, provider: &'a str, at: &'a At, p: &'a Known) -> Answer<'a, Report> {
        Box::pin(async move {
            let (m, who) = (self.pays(provider)?, Who::system());
            report(answer(m.fetch_payment(&who, context(&who, at), p.id.to_string(), p.reference.clone()).await)?)
        })
    }
    fn ask<'a>(&'a self, provider: &'a str, at: &'a At, p: &'a Known, ask: Ask, key: &'a str) -> Answer<'a, Report> {
        Box::pin(async move {
            let (m, who) = (self.pays(provider)?, Who::system());
            let ctx = context(&who, at);
            let known = p.reference.clone();
            let request = |minor, again| {
                // Nobody can give back what was never paid, and asking once more will not change it.
                let known = p.reference.clone().ok_or_else(|| Trouble::Refused("the provider has never heard of this payment".into()))?;
                let amount = Money { minor, currency: at.currency.clone() };
                Ok::<_, Trouble>(Request { payment: p.id.to_string(), known, amount, key: key.to_string(), again })
            };
            report(answer(match ask {
                Ask::Capture { minor, again } => m.capture(&who, ctx, request(minor, again)?).await,
                Ask::Refund { minor, again } => m.refund(&who, ctx, request(minor, again)?).await,
                Ask::Void { release } => m.void(&who, ctx, p.id.to_string(), known, key.to_string(), release).await,
            })?)
        })
    }
    fn receive<'a>(&'a self, provider: &'a str, at: &'a At, hook: &'a Hook) -> Answer<'a, Vec<Report>> {
        Box::pin(async move {
            let (m, who) = (self.pays(provider)?, Who::system());
            let hook = Webhook { headers: hook.headers.clone(), query: hook.query.clone(), body: hook.body.clone() };
            answer(m.receive(&who, context(&who, at), hook).await)?.into_iter().map(report).collect()
        })
    }
}
