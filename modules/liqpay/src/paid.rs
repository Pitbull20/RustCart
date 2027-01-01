//! A payment as LiqPay tells it, and the same for the shop.

use crate::api::{Api, explained, text};
use crate::journal::{Back, Journal, Refund, State as Known};
use crate::money;
use rustcart_sdk::payments::{Operation, OperationKind as Kind, OperationState as State, Report};
use rustcart_sdk::serde_json::Value;
use rustcart_sdk::{ModuleError, Money, Result};
use std::time::{Duration, UNIX_EPOCH};

/// The customer is still on the way through the page, or has to do something before any money moves.
const PAYING: &[&str] = &[
    "3ds_verify",
    "captcha_verify",
    "cvv_verify",
    "ivr_verify",
    "mp_verify",
    "otp_verify",
    "p24_verify",
    "password_verify",
    "phone_verify",
    "pin_verify",
    "senderapp_verify",
    "wait_qr",
    "wait_sender",
    "cash_wait",
    "invoice_wait",
    "prepared",
    "try_again",
];
/// `wait_compensation`: LiqPay passes the money on once a day. `wait_reserve`: it keeps the money for a refund that the shop has
/// asked for before, maybe of another order. In both cases this customer has paid, and nothing else is needed.
const TAKEN: &[&str] = &["success", "wait_compensation", "wait_reserve"];

pub struct Paid {
    status: String,
    pub minor: i64,
    pub currency: String,
    /// The money was to be held first.
    hold: bool,
    /// And then it was taken. Its documentation promises this only in messages.
    completed: bool,
    /// How much has gone back, all refunds together. This too.
    returned: Option<i64>,
    /// How much has left the customer and how much has come to the shop.
    moved: Vec<i64>,
    at: Option<String>,
    why: String,
}
/// Where the money is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// With the customer, who may still pay.
    Nowhere,
    /// It has left the customer, or is about to, and the shop does not have it yet.
    OnTheWay,
    Held,
    Taken,
    LetGo,
    /// With the customer, and it stays there.
    Refused,
}
/// How much of a payment the shop has got. If LiqPay contradicts itself, it is the least that it may be.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Got {
    minor: i64,
    sure: bool,
}

impl Paid {
    pub fn read(v: &Value) -> Result<Self> {
        let unclear = |why: String| Err(ModuleError::Temporary(why));
        let sum = |key: &str| money::minor(&text(v, key));
        let (status, currency) = (text(v, "status"), text(v, "currency"));
        if status.is_empty() {
            return unclear("LiqPay does not say what has become of the payment".into());
        }
        let minor = match text(v, "amount") {
            s if s.is_empty() => 0,
            s => match money::minor(&s) {
                Some(minor) => minor,
                None => return unclear(format!("LiqPay has named a sum that is not clear: {s}")),
            },
        };
        let moved = [("amount_debit", "currency_debit", "commission_debit"), ("amount_credit", "currency_credit", "commission_credit")];
        let moved = moved.into_iter().filter(|(_, c, _)| text(v, c) == currency).filter_map(|(amount, _, commission)| {
            let (amount, commission) = (sum(amount).filter(|a| *a > 0)?, sum(commission).unwrap_or(0));
            // The commission may be added to one of them or taken from the other.
            Some(if (amount - minor).abs() == commission { minor } else { amount })
        });
        let failed = !text(v, "err_code").is_empty() || !text(v, "err_description").is_empty();
        Ok(Paid {
            minor,
            hold: text(v, "action") == "hold" || status == "hold_wait",
            completed: !text(v, "completion_date").is_empty(),
            returned: sum("refund_amount"),
            moved: moved.collect(),
            at: time(&text(v, "end_date")).or_else(|| time(&text(v, "create_date"))),
            why: if failed { explained(v) } else { String::new() },
            status,
            currency,
        })
    }

    fn place(&self, j: &Journal, test: bool) -> Place {
        let taken = j.taken || !j.refunds.is_empty() || j.capture.as_ref().is_some_and(|c| c.done);
        match self.status.as_str() {
            "hold_wait" if !taken => Place::Held,
            s if TAKEN.contains(&s) => Place::Taken,
            "sandbox" if test => Place::Taken,
            "reversed" if !taken && (self.hold || j.held.is_some()) => Place::LetGo,
            "reversed" => Place::Taken,
            // Refunds may bring statuses of their own, and a hold may be called one for some seconds more.
            _ if taken => Place::Taken,
            "failure" | "error" => Place::Refused,
            s if PAYING.contains(&s) => Place::Nowhere,
            _ => Place::OnTheWay,
        }
    }
    /// What the owner has to know about money that is on its way.
    fn news(&self) -> String {
        match self.status.as_str() {
            "processing" | "wait_secure" => String::new(),
            "wait_accept" => {
                "the customer has paid, but LiqPay has not approved this shop yet: finish that in its cabinet, or the money goes back"
                    .into()
            }
            "wait_card" => "the customer has paid, but LiqPay does not know where to send the money: say it in its cabinet".into(),
            "wait_lc" => "the customer has paid by a letter of credit, and LiqPay keeps the money until the goods are delivered".into(),
            s => format!("LiqPay says something unknown: '{s}'. Look for this payment in its cabinet"),
        }
    }
    pub fn held(&self, j: &Journal) -> bool {
        self.place(j, false) == Place::Held
    }
    /// It is called a hold, whatever we know about it.
    pub fn called_hold(&self) -> bool {
        self.status == "hold_wait"
    }
    /// LiqPay has answered that it is done, and its `status` is late.
    pub fn becomes(&mut self, status: &str) {
        self.status = status.into();
    }

    fn got(&self, j: &Journal) -> Got {
        let Some(held) = j.held.or(self.hold.then_some(self.minor)) else { return Got { minor: self.minor, sure: true } };
        // A hold may have been taken in part, and `amount` may go on naming all of it.
        let named = self.moved.first().copied().unwrap_or(self.minor);
        let agree = self.moved.iter().all(|m| *m == named) && (self.minor == named || self.minor == held);
        let least = self.moved.iter().copied().chain([self.minor]).min().unwrap_or(0);
        match &j.capture {
            Some(c) if c.done => {
                let same = agree && (named == c.minor || (self.moved.is_empty() && self.minor == held));
                Got { minor: if same { c.minor } else { least.min(c.minor) }, sure: same }
            }
            // We have asked for a part and do not know the answer, and LiqPay names all of it: that may be the old sum.
            Some(c) if c.minor < held && named == held => Got { minor: c.minor, sure: false },
            _ => Got { minor: if agree { named } else { least }, sure: agree },
        }
    }
    /// How much can be given back.
    pub fn refundable(&self, j: &Journal, test: bool) -> i64 {
        if self.place(j, test) == Place::Taken { self.got(j).minor } else { 0 }
    }

    /// What is worth remembering, because LiqPay may not say it again.
    pub fn remember(&self, j: &mut Journal) {
        if self.minor > 0 && (self.hold || j.held.is_some()) {
            j.taken |= (self.completed && !self.called_hold()) || TAKEN.contains(&self.status.as_str());
            j.held.get_or_insert(self.minor);
        }
        j.returned = j.returned.max(self.returned.unwrap_or(0));
    }
    /// The same, and what follows from it.
    pub fn teach(&self, j: &mut Journal, test: bool) {
        self.remember(j);
        let place = self.place(j, test);
        if place == Place::Nowhere && j.coming {
            j.lost += 1;
        }
        j.coming = place == Place::OnTheWay || (j.coming && place != Place::Nowhere);
        if place != Place::Taken {
            return;
        }
        let got = self.got(j).minor;
        let (rest, reversed) = (j.held.map_or(0, |held| held - got), self.status == "reversed");
        let back = match j.returned {
            0 if reversed => Back::Something,
            0 => Back::Nothing,
            total if rest == 0 => Back::Exactly(total),
            // That is the part of the hold that nobody has taken.
            total if total == rest && !reversed => Back::Nothing,
            // And here nobody can tell whether it is counted in.
            _ => Back::Something,
        };
        j.learn(back, got);
    }

    pub fn report(&self, api: &Api, payment: &str, j: &Journal) -> Result<Report> {
        let place = self.place(j, api.test());
        if self.minor == 0 && [Place::Held, Place::Taken, Place::LetGo].contains(&place) {
            return Err(ModuleError::Temporary("LiqPay does not say how much has been paid".into()));
        }
        // LiqPay has one payment for an order, whatever the customer tries, and for the shop a failed operation is over. So what
        // comes after «try again» has a name of its own.
        let name = |attempt: u32| if attempt == 0 { payment.to_string() } else { format!("{payment}-{attempt}") };
        let op = |kind, state, minor, note: &str| Operation {
            kind,
            state,
            amount: Money::new(minor, self.currency.clone()),
            provider_ref: name(j.lost),
            idempotency_key: None,
            occurred_at: self.at.clone(),
            note: note.into(),
        };
        let hold = self.hold || j.held.is_some();
        let main = if hold { Kind::Authorize } else { Kind::Capture };
        let held = j.held.unwrap_or(self.minor);
        let mut all = match place {
            Place::Nowhere => vec![],
            Place::OnTheWay => vec![op(main, State::Pending, self.minor, &self.news())],
            Place::Refused => vec![op(main, State::Failed, self.minor, &self.why)],
            Place::Held => vec![op(Kind::Authorize, State::Succeeded, held, "")],
            Place::LetGo => vec![op(Kind::Authorize, State::Succeeded, held, ""), op(Kind::Void, State::Succeeded, held, "")],
            Place::Taken => {
                let got = self.got(j);
                let mut all = vec![];
                if hold {
                    all.push(op(Kind::Authorize, State::Succeeded, held, ""));
                }
                if got.sure && hold {
                    all.push(op(Kind::Void, State::Succeeded, held - got.minor, ""));
                }
                let note =
                    if got.sure { "" } else { "LiqPay names different sums for this payment. Look in its cabinet how much was taken" };
                let key = j.capture.as_ref().filter(|c| !got.sure || c.done || c.minor == got.minor).map(|c| c.key.clone());
                let state = if got.sure { State::Succeeded } else { State::Pending };
                all.push(Operation { idempotency_key: key, ..op(Kind::Capture, state, got.minor, note) });
                all.extend(self.refunds(payment, j));
                all
            }
        };
        // What was on its way is not any more. If nobody said so, the shop would wait for it, and not let them pay anew.
        for attempt in 0..j.lost {
            let note = "LiqPay has asked the customer to try again";
            all.push(Operation { provider_ref: name(attempt), ..op(main, State::Failed, self.minor, note) });
        }
        // What the shop has asked for and somebody else was quicker. It hears that whoever asks.
        if let (Some(c), Place::Taken | Place::LetGo) = (&j.capture, place)
            && !all.iter().any(|o| o.kind == Kind::Capture && o.idempotency_key.as_ref() == Some(&c.key))
        {
            all.push(too_late(Money::new(c.minor, self.currency.clone()), &c.key));
        }
        // Nothing has been let go, or a payment that has failed so early that it has no sum.
        all.retain(|o| o.amount.minor > 0);
        let closed = !matches!(place, Place::Nowhere | Place::OnTheWay);
        Ok(Report { operations: all, closed, ..Report::of(payment, Some(api.reference(payment)), api.test()) })
    }
    /// LiqPay does not name refunds, so the names are ours: by the key of the shop, or by the number of a refund in the cabinet.
    fn refunds(&self, payment: &str, j: &Journal) -> Vec<Operation> {
        let mut cabinet = 0;
        let tell = |r: &Refund| Operation {
            kind: Kind::Refund,
            state: match r.state {
                // The shop has already written the last one down as failed, and does not listen.
                Known::Sent | Known::Agreed | Known::GivenUp => State::Pending,
                Known::Done => State::Succeeded,
                Known::Refused => State::Failed,
            },
            amount: Money::new(r.minor, self.currency.clone()),
            provider_ref: match &r.key {
                Some(key) => refund_name(key),
                None => {
                    cabinet += 1;
                    format!("cabinet-{cabinet}-{payment}")
                }
            },
            idempotency_key: r.key.clone(),
            occurred_at: None,
            note: note(r),
        };
        j.refunds.iter().map(tell).collect()
    }
}
fn note(r: &Refund) -> String {
    match (r.state, &r.key) {
        (Known::Done, _) => String::new(),
        (Known::Refused, _) => r.why.clone(),
        (Known::Agreed, _) => "LiqPay has agreed, and will send the money as soon as new payments to the shop cover the sum".into(),
        (_, None) => "LiqPay says that money has gone back, and not how much. Look for this payment in its cabinet".into(),
        (_, Some(_)) => format!(
            "{}. It is not asked for again, because LiqPay could give the money back twice. Look for this payment in the cabinet of LiqPay and say in the order what you have found.",
            r.why
        ),
    }
}
pub fn refund_name(key: &str) -> String {
    format!("refund-{key}")
}
pub fn too_late(amount: Money, key: &str) -> Operation {
    let why = "the money is not held any more: it has been taken or let go already";
    refused(Kind::Capture, amount, format!("refused-{key}"), key, why)
}
pub fn refused(kind: Kind, amount: Money, provider_ref: String, key: &str, why: &str) -> Operation {
    let (key, note) = (Some(key.to_string()), why.to_string());
    Operation { kind, state: State::Failed, amount, provider_ref, idempotency_key: key, occurred_at: None, note }
}
/// Milliseconds since 1970, as a text.
fn time(ms: &str) -> Option<String> {
    let at = UNIX_EPOCH.checked_add(Duration::from_millis(ms.parse().ok().filter(|ms| *ms > 0)?))?;
    // Later than the year 9999 is not a time, and writing it down would be a crash.
    (ms.len() <= 13).then(|| humantime::format_rfc3339_seconds(at).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Capture;
    use rustcart_sdk::serde_json::json;

    fn hold(amount: &str, debit: &str, credit: &str) -> Paid {
        let v = json!({ "status": "success", "action": "hold", "amount": amount, "currency": "UAH", "amount_debit": debit,
                        "currency_debit": "UAH", "amount_credit": credit, "currency_credit": "UAH", "commission_credit": "0.25" });
        Paid::read(&v).unwrap()
    }
    fn got(p: &Paid, capture: Option<(i64, bool)>) -> (i64, bool) {
        let capture = capture.map(|(minor, done)| Capture { key: "k".into(), minor, at: 0, done });
        let got = p.got(&Journal { held: Some(1_000), capture, ..Journal::default() });
        (got.minor, got.sure)
    }

    #[test]
    fn sum_of_a_hold_is_what_everything_agrees_on() {
        for (p, capture, expected) in [
            (hold("10", "10", "10"), None, (1_000, true)),
            (hold("10", "10", "9.75"), None, (1_000, true)),
            (hold("6", "6", "6"), None, (600, true)),
            (hold("10", "6", "6"), None, (600, true)),
            (hold("10", "", ""), None, (1_000, true)),
            (hold("10", "10", "6"), None, (600, false)),
            (hold("6", "10", "10"), None, (600, false)),
            // All of it was asked for.
            (hold("10", "10", "10"), Some((1_000, true)), (1_000, true)),
            (hold("10", "10", "10"), Some((1_000, false)), (1_000, true)),
            (hold("10", "6", "6"), Some((1_000, true)), (600, false)),
            (hold("10", "6", "6"), Some((1_000, false)), (600, true)),
            // A part.
            (hold("10", "6", "6"), Some((600, true)), (600, true)),
            (hold("10", "", ""), Some((600, true)), (600, true)),
            (hold("10", "10", "10"), Some((600, true)), (600, false)),
            (hold("10", "10", "10"), Some((600, false)), (600, false)),
            (hold("10", "", ""), Some((600, false)), (600, false)),
        ] {
            assert_eq!(got(&p, capture), expected, "{} {:?} {capture:?}", p.minor, p.moved);
        }
    }
    #[test]
    fn sums_in_another_currency_say_nothing() {
        let v = json!({ "status": "success", "action": "hold", "amount": "10", "currency": "USD", "amount_debit": "410", "currency_debit": "UAH" });
        assert!(Paid::read(&v).unwrap().moved.is_empty());
        assert!(Paid::read(&json!({ "amount": "10" })).is_err(), "no status is no news");
    }
}
