//! What has become of a payment, as Stripe tells it, and the same for the shop.

use crate::api::{Api, Named};
use crate::currency::ours;
use rustcart_sdk::payments::{Operation, OperationKind as Kind, OperationState as State, Report};
use rustcart_sdk::serde::Deserialize;
use rustcart_sdk::{ModuleError, Result};
use std::collections::BTreeMap;
use std::time::{Duration, UNIX_EPOCH};

/// Our marks on things of Stripe. Only Stripe shows them to us, so nobody can slip in somebody else's payment.
pub const PAYMENT: &str = "metadata[rustcart_payment]";
pub const INTENT_PAYMENT: &str = "payment_intent_data[metadata][rustcart_payment]";
pub const REFUND_KEY: &str = "metadata[rustcart_key]";
pub const CAPTURE_KEY: &str = "metadata[rustcart_capture]";
const PAYMENT_MARK: &str = "rustcart_payment";
const KEY_MARK: &str = "rustcart_key";
const CAPTURE_MARK: &str = "rustcart_capture";
/// A session with the payment inside, and the payment with its charge.
pub const WHOLE: (&str, &str) = ("expand[]", "payment_intent.latest_charge");

type Marks = Option<BTreeMap<String, String>>;

#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Session {
    pub id: String,
    pub status: Option<String>,
    pub livemode: bool,
    metadata: Marks,
    pub payment_intent: Option<Intent>,
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Intent {
    pub id: String,
    pub status: String,
    amount: i64,
    #[serde(default)]
    amount_received: i64,
    #[serde(default)]
    amount_capturable: i64,
    currency: String,
    capture_method: Option<String>,
    cancellation_reason: Option<String>,
    latest_charge: Option<Charge>,
    metadata: Marks,
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Charge {
    id: String,
    status: String,
    created: u64,
    #[serde(default)]
    captured: bool,
    #[serde(default)]
    disputed: bool,
    failure_message: Option<String>,
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Refund {
    id: String,
    amount: i64,
    currency: String,
    status: Option<String>,
    reason: Option<String>,
    failure_reason: Option<String>,
    created: u64,
    metadata: Marks,
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
pub struct Dispute {
    id: String,
    amount: i64,
    currency: String,
    reason: Option<String>,
    #[serde(default)]
    balance_transactions: Vec<Movement>,
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Movement {
    id: String,
    amount: i64,
    created: u64,
}
impl Named for Refund {
    fn id(&self) -> &str {
        &self.id
    }
}
impl Named for Dispute {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Session {
    pub fn read(api: &Api, id: &str) -> Result<Self> {
        if !id.starts_with("cs_") || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(ModuleError::Rejected(format!("{id} is not a payment of Stripe")));
        }
        Ok(api.get(&format!("/checkout/sessions/{id}"), &[WHOLE])?)
    }
    /// The same, and it has to be about this payment: otherwise somebody else's money would be counted.
    pub fn of(api: &Api, id: &str, payment: &str) -> Result<Self> {
        let s = Self::read(api, id)?;
        if s.payment() == Some(payment) { Ok(s) } else { Err(ModuleError::Rejected(format!("{id} is about another payment"))) }
    }
    /// Whose it is. `None`: the same account takes money for something else too.
    pub fn payment(&self) -> Option<&str> {
        mark(&self.metadata, PAYMENT_MARK).filter(|id| is_uuid(id))
    }
    pub fn is(&self, status: &str) -> bool {
        self.status.as_deref() == Some(status)
    }
    pub fn holds_money(&self) -> bool {
        self.payment_intent.as_ref().is_some_and(|i| i.status == "requires_capture")
    }
}
fn mark<'a>(marks: &'a Marks, name: &str) -> Option<&'a str> {
    marks.as_ref()?.get(name).map(String::as_str)
}
fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(n, b)| if [8, 13, 18, 23].contains(&n) { b == b'-' } else { b.is_ascii_hexdigit() })
}

pub struct Story {
    pub session: Session,
    refunds: Vec<Refund>,
    disputes: Vec<Dispute>,
}
impl Story {
    /// Everything about it. Refunds are asked for even if the charge says there are none: one that the bank has sent back
    /// does not count there, and the shop has to hear of it.
    pub fn read(api: &Api, session: Session) -> Result<Self> {
        let mut s = Story::just(session);
        if let Some(i) = s.paid() {
            let (id, disputed) = (i.id.clone(), i.latest_charge.as_ref().is_some_and(|c| c.disputed));
            s.refunds = api.all("/refunds", &id)?;
            if disputed {
                s.disputes = api.all("/disputes", &id)?;
            }
        }
        Ok(s)
    }
    /// When there is nothing else to tell yet.
    pub fn just(session: Session) -> Self {
        Story { session, refunds: vec![], disputes: vec![] }
    }
    pub fn paid(&self) -> Option<&Intent> {
        self.session.payment_intent.as_ref().filter(|i| i.amount_received > 0)
    }
    pub fn has_refund(&self, key: &str) -> bool {
        self.refunds.iter().any(|r| mark(&r.metadata, KEY_MARK) == Some(key))
    }
    pub fn add(&mut self, r: Refund) {
        self.refunds.push(r);
    }

    pub fn report(&self, payment: &str) -> Report {
        let mut operations = self.session.payment_intent.as_ref().map(|i| self.payment(i)).unwrap_or_default();
        operations.extend(self.refunds.iter().filter_map(Refund::tell));
        operations.extend(self.disputes.iter().flat_map(Dispute::tell));
        let over = match self.session.status.as_deref() {
            Some("expired") => true,
            Some("complete") => self.session.payment_intent.as_ref().is_some_and(|i| !i.is_on_the_way()),
            _ => false,
        };
        Report { operations, closed: over, ..Report::of(payment, Some(self.session.id.clone()), !self.session.livemode) }
    }
    /// The payment itself. Its operations are called by its own id, because it is paid only once whatever the customer tries.
    fn payment(&self, i: &Intent) -> Vec<Operation> {
        let charge = i.latest_charge.as_ref();
        let at = charge.map(|c| time(c.created));
        let why = charge.and_then(|c| c.failure_message.clone()).or_else(|| i.cancellation_reason.clone()).unwrap_or_default();
        let op = |kind, state, amount| Operation { occurred_at: at.clone(), ..operation(kind, state, amount, &i.currency, &i.id) };
        let later = i.capture_method.as_deref() == Some("manual");
        let main = if later { Kind::Authorize } else { Kind::Capture };
        let complete = self.session.is("complete");
        match i.status.as_str() {
            "succeeded" if later => {
                let mut all = vec![
                    op(Kind::Authorize, State::Succeeded, i.amount),
                    // When exactly, Stripe does not say here. If the shop has asked for it, everybody who hears of it has to
                    // know that: the message may be quicker than the answer.
                    Operation {
                        occurred_at: None,
                        idempotency_key: mark(&i.metadata, CAPTURE_MARK).map(Into::into),
                        ..op(Kind::Capture, State::Succeeded, i.amount_received)
                    },
                ];
                if i.amount_received < i.amount {
                    let rest = op(Kind::Void, State::Succeeded, i.amount - i.amount_received);
                    all.push(Operation { occurred_at: None, ..rest });
                }
                all
            }
            "succeeded" => vec![op(main, State::Succeeded, i.amount_received)],
            "requires_capture" => vec![op(main, State::Succeeded, i.amount_capturable)],
            _ if complete && i.is_on_the_way() => vec![op(main, State::Pending, i.amount)],
            "canceled" if charge.is_some_and(|c| c.status == "succeeded" && !c.captured) => vec![
                op(Kind::Authorize, State::Succeeded, i.amount),
                Operation {
                    occurred_at: None,
                    note: i.cancellation_reason.clone().unwrap_or_default(),
                    ..op(Kind::Void, State::Succeeded, i.amount)
                },
            ],
            // The bank has thought it over, and it is a no. It has the same id as what was on the way.
            "canceled" | "requires_payment_method" if complete => vec![Operation { note: why, ..op(main, State::Failed, i.amount) }],
            // The customer may try another card on the same page, so this is one attempt and not the end.
            _ => match charge {
                Some(c) if c.status == "failed" => {
                    vec![Operation { note: why, provider_ref: c.id.clone(), ..op(main, State::Failed, i.amount) }]
                }
                _ => vec![],
            },
        }
    }
}
impl Intent {
    /// The customer has done everything, and the money is not there yet: a transfer, or a slip that is paid in a shop.
    pub fn is_on_the_way(&self) -> bool {
        ["processing", "requires_action", "requires_confirmation"].contains(&self.status.as_str())
    }
}
impl Refund {
    fn tell(&self) -> Option<Operation> {
        // The rest of a hold that somebody has taken in part. Older versions of Stripe call it a refund, but nobody had paid it.
        if self.reason.as_deref() == Some("partial_capture") {
            return None;
        }
        let state = match self.status.as_deref() {
            Some("succeeded") => State::Succeeded,
            Some("failed" | "canceled") => State::Failed,
            _ => State::Pending,
        };
        Some(Operation {
            idempotency_key: mark(&self.metadata, KEY_MARK).map(Into::into),
            occurred_at: Some(time(self.created)),
            note: self.failure_reason.clone().unwrap_or_default(),
            ..operation(Kind::Refund, state, self.amount, &self.currency, &self.id)
        })
    }
}
impl Dispute {
    /// Only what has moved. A question of the bank (`warning_…`) takes nothing yet, and after an appeal the money may go away
    /// and come back more than once. Movements are in the currency of the account, so the sum is that of the dispute.
    fn tell(&self) -> Vec<Operation> {
        let moved = self.balance_transactions.iter().filter(|m| m.amount != 0);
        let tell = |m: &Movement| Operation {
            occurred_at: Some(time(m.created)),
            note: format!("{} {}", self.id, self.reason.as_deref().unwrap_or_default()),
            ..operation(
                if m.amount < 0 { Kind::Chargeback } else { Kind::ChargebackReversal },
                State::Succeeded,
                self.amount,
                &self.currency,
                &m.id,
            )
        };
        moved.map(tell).collect()
    }
}
fn operation(kind: Kind, state: State, amount: i64, currency: &str, id: &str) -> Operation {
    let amount = ours(amount, currency);
    Operation { kind, state, amount, provider_ref: id.into(), idempotency_key: None, occurred_at: None, note: String::new() }
}
fn time(unix: u64) -> String {
    humantime::format_rfc3339_seconds(UNIX_EPOCH + Duration::from_secs(unix)).to_string()
}
