//! LiqPay of PrivatBank: the customer pays on its page, and the shop never sees the card.
//!
//! Every report is made from what LiqPay says at that very moment, and from what it has said before and may not say again: see
//! [`journal`].

mod api;
mod journal;
mod money;
mod paid;

use api::{Api, Said, text};
use journal::{Capture, Refund, State as Known, clock};
use paid::{Paid, refund_name, refused, too_late};
use rustcart_sdk::payments::{
    NextStep, Offer, OperationKind as Kind, PaymentCheckout, PaymentOperations, PaymentWebhooks, Report, StartRequest, Started, Webhook,
};
use rustcart_sdk::serde::Deserialize;
use rustcart_sdk::serde_json::{self, json};
use rustcart_sdk::{CallContext, Lifecycle, ModuleError, Money, Result, module};

struct LiqPay;
module!(LiqPay: payment_checkout, payment_operations, payment_webhooks);

const METHOD: &str = "card";
const PAGE: &str = "https://www.liqpay.ua/api/3/checkout";
/// LiqPay does not take longer addresses.
const LONGEST_ADDRESS: usize = 510;

impl Lifecycle for LiqPay {
    fn health(store_id: String) -> Result<String> {
        let api = Api::of(&store_id)?;
        // There is no such order, and LiqPay says so only to those whose keys are right.
        api.ask("rustcart-health")?;
        Ok(if api.test() { "LiqPay answers. These are test keys: no real money moves." } else { "LiqPay answers." }.into())
    }
}

impl PaymentCheckout for LiqPay {
    fn offers(ctx: CallContext) -> Result<Vec<Offer>> {
        Api::of(&ctx.store_id)?;
        let taken = money::CURRENCIES.contains(&ctx.currency.as_str());
        Ok(if taken { vec![Offer { method: METHOD.into(), min: None, max: None }] } else { vec![] })
    }

    /// Nothing is sent from here: the browser brings LiqPay a form that we have signed. The same order gives the same form, and
    /// LiqPay does not take money twice for one `order_id`.
    fn start(ctx: CallContext, req: StartRequest) -> Result<Started> {
        let api = Api::of(&ctx.store_id)?;
        let bad = |why: String| Err(ModuleError::InvalidInput(why));
        if req.method != METHOD {
            return bad(format!("there is no way to pay called {}", req.method));
        }
        if !money::CURRENCIES.contains(&req.amount.currency.as_str()) || req.amount.minor <= 0 {
            return bad(format!("LiqPay does not take {} {}", req.amount.minor, req.amount.currency));
        }
        if req.webhook_url.len() > LONGEST_ADDRESS || req.return_url.len() > LONGEST_ADDRESS {
            return bad("the address of the shop is too long for LiqPay".into());
        }
        let (data, signature) = api.sealed(json!({
            "action": if api.later { "hold" } else { "pay" },
            "amount": money::number(req.amount.minor)?,
            "currency": req.amount.currency,
            "description": req.title,
            "order_id": req.payment_id,
            "expired_date": closes_at(&req.expires_at)?,
            "language": if ctx.locale.starts_with("uk") { "uk" } else { "en" },
            "result_url": req.return_url,
            "server_url": req.webhook_url,
        }));
        let report = nobody_has_paid(&api, &req.payment_id);
        Ok(Started { step: NextStep::PostForm((PAGE.into(), vec![("data".into(), data), ("signature".into(), signature)])), report })
    }

    fn fetch(ctx: CallContext, payment_id: String, provider_ref: Option<String>) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        api.same_account(provider_ref.as_deref())?;
        match api.ask(&payment_id)? {
            Some(p) => told(&ctx, &api, &payment_id, &p),
            None => Ok(nobody_has_paid(&api, &payment_id)),
        }
    }
}
fn nobody_has_paid(api: &Api, payment: &str) -> Report {
    Report::of(payment, Some(api.reference(payment)), api.test())
}
/// `2026-12-30T10:00:00.5Z` to `2026-12-30 10:00:00`
fn closes_at(time: &str) -> Result<String> {
    let at = humantime::parse_rfc3339(time).map_err(|_| ModuleError::InvalidInput(format!("{time} is not a time")))?;
    Ok(humantime::format_rfc3339_seconds(at).to_string().replace('T', " ").replace('Z', ""))
}
/// Everything that is known about a payment after LiqPay has said this.
fn told(ctx: &CallContext, api: &Api, payment: &str, p: &Paid) -> Result<Report> {
    let (j, ()) = journal::change(&ctx.store_id, payment, |j| p.teach(j, api.test()))?;
    p.report(api, payment, &j)
}
/// The shop knows of this payment, so LiqPay has to know it too.
fn paid(api: &Api, payment: &str, reference: &str, amount: &Money) -> Result<Paid> {
    api.same_account(Some(reference))?;
    let p = api.ask(payment)?.ok_or_else(|| {
        ModuleError::NotConfigured("LiqPay does not know this payment. Are these the keys of the shop that it was made with?".into())
    })?;
    if p.currency != amount.currency || amount.minor <= 0 {
        return Err(ModuleError::InvalidInput(format!("it was paid in {}, and not in {}", p.currency, amount.currency)));
    }
    Ok(p)
}

/// What to do with a request of the shop, by what is written in the journal.
enum Turn {
    Ours,
    /// It has been done or sent already, or there is nothing to do.
    Over,
    TooMuch,
    /// Taking a hold and letting it go at once would give the customer money that the shop counts as its own.
    Busy,
}

impl PaymentOperations for LiqPay {
    /// A hold is taken only once, whole or in part, and then it is no hold any more. So as long as it is one, asking again is safe.
    fn capture(
        ctx: CallContext,
        payment_id: String,
        provider_ref: String,
        amount: Money,
        idempotency_key: String,
        _again: bool,
    ) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        let (store, key, minor) = (&ctx.store_id, idempotency_key, amount.minor);
        let mut p = paid(&api, &payment_id, &provider_ref, &amount)?;
        let now = clock();
        let (_, turn) = journal::change(store, &payment_id, |j| {
            p.teach(j, api.test());
            if !p.held(j) {
                return Turn::Over;
            }
            if j.being_let_go(now) {
                return Turn::Busy;
            }
            if minor > p.minor {
                return Turn::TooMuch;
            }
            // Before it is sent: a message about it may come sooner than the answer, and it has to be known whose it is.
            j.capture = Some(Capture { key: key.clone(), minor, at: now, done: false });
            Turn::Ours
        })?;
        match turn {
            Turn::Over => {}
            Turn::Busy => return Err(ModuleError::Temporary("the hold is being let go at this very moment".into())),
            Turn::TooMuch => return Err(ModuleError::Rejected("it is more than is held".into())),
            Turn::Ours => {
                let said = api.act("hold_completion", &payment_id, minor)?;
                if let Ok(Some(after)) = api.ask(&payment_id) {
                    p = after;
                }
                match said {
                    Said::Done => {
                        journal::change(store, &payment_id, |j| j.capture.iter_mut().for_each(|c| c.done = true))?;
                    }
                    Said::No(why) => {
                        journal::change(store, &payment_id, |j| j.capture = None)?;
                        if p.called_hold() {
                            return Err(ModuleError::Rejected(why));
                        }
                    }
                    Said::Unclear(why) if p.called_hold() => return Err(ModuleError::Temporary(why)),
                    Said::Agreed if p.called_hold() => return Err(ModuleError::Temporary("LiqPay has not taken the money yet".into())),
                    // The answer is not clear, but it is a payment now.
                    Said::Unclear(_) | Said::Agreed => {}
                }
            }
        }
        let mut report = told(&ctx, &api, &payment_id, &p)?;
        if !report.operations.iter().any(|o| o.kind == Kind::Capture && o.idempotency_key.as_ref() == Some(&key)) {
            report.operations.push(too_late(amount, &key));
        }
        Ok(report)
    }

    /// Whether it is asked `again` does not matter: what has been sent is in the journal, and that is more than the shop knows.
    fn refund(
        ctx: CallContext,
        payment_id: String,
        provider_ref: String,
        amount: Money,
        idempotency_key: String,
        _again: bool,
    ) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        let (store, key, minor) = (&ctx.store_id, idempotency_key.as_str(), amount.minor);
        let mut p = paid(&api, &payment_id, &provider_ref, &amount)?;
        let (mut j, turn) = journal::change(store, &payment_id, |j| {
            p.teach(j, api.test());
            if j.refund(key).is_some() {
                return Turn::Over;
            }
            if !j.make_room(p.refundable(j, api.test()), minor) {
                return Turn::TooMuch;
            }
            j.refunds.push(Refund::sent(key, minor));
            Turn::Ours
        })?;
        if let Turn::Ours = turn {
            let said = api.act("refund", &payment_id, minor)?;
            if !matches!(said, Said::Done) {
                p = api.ask(&payment_id).ok().flatten().unwrap_or(p);
            }
            (j, _) = journal::change(store, &payment_id, |j| {
                if let Some(r) = j.refund(key).filter(|r| r.state == Known::Sent) {
                    match &said {
                        Said::Done => r.becomes(Known::Done, ""),
                        Said::Agreed => r.becomes(Known::Agreed, ""),
                        Said::No(why) => r.becomes(Known::Refused, why),
                        Said::Unclear(why) => r.becomes(Known::Sent, why),
                    }
                }
                p.teach(j, api.test());
            })?;
        }
        let mut report = p.report(&api, &payment_id, &j)?;
        if let Turn::TooMuch = turn {
            let why = if j.unknown() {
                "LiqPay says that money has gone back already, and not how much. Look for this payment in its cabinet"
            } else {
                "LiqPay does not have so much of this payment: some of it has been given back or has not been taken"
            };
            report.operations.push(refused(Kind::Refund, amount, refund_name(key), key, why));
        }
        Ok(report)
    }

    /// LiqPay cannot close a page that nobody has paid on: it closes by itself at the time that was given to it. So that is not
    /// said to be closed, and money that comes until then is told as usual.
    fn void(ctx: CallContext, payment_id: String, provider_ref: Option<String>, _idempotency_key: String, release: bool) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        api.same_account(provider_ref.as_deref())?;
        let Some(mut p) = api.ask(&payment_id)? else { return Ok(nobody_has_paid(&api, &payment_id)) };
        let (store, now) = (&ctx.store_id, clock());
        let (_, turn) = journal::change(store, &payment_id, |j| {
            p.teach(j, api.test());
            if !release || !p.held(j) {
                return Turn::Over;
            }
            if j.being_taken(now) {
                return Turn::Busy;
            }
            j.let_go = Some(now);
            Turn::Ours
        })?;
        match turn {
            Turn::Busy => return Err(ModuleError::Temporary("the money is being taken at this very moment".into())),
            Turn::Over | Turn::TooMuch => {}
            // A hold is let go by the same `refund`, and only once: after that there is nothing to give back. But if the owner
            // takes it in the cabinet at this very moment, this is a refund indeed. So what has become of it is asked anew,
            // and if LiqPay says that the money was taken, now or in a message later, it is told as taken and given back.
            Turn::Ours => {
                let said = api.act("refund", &payment_id, p.minor)?;
                let after = api.ask(&payment_id);
                match said {
                    Said::Done => {
                        p = after.ok().flatten().unwrap_or(p);
                        if p.called_hold() {
                            p.becomes("reversed");
                        }
                    }
                    said => {
                        p = after?.unwrap_or(p);
                        if p.called_hold() {
                            return Err(ModuleError::Temporary(match said {
                                Said::No(why) => {
                                    journal::change(store, &payment_id, |j| j.let_go = None)?;
                                    why
                                }
                                Said::Unclear(why) => why,
                                _ => "LiqPay has not let the money go yet".into(),
                            }));
                        }
                    }
                }
            }
        }
        told(&ctx, &api, &payment_id, &p)
    }
}

impl PaymentWebhooks for LiqPay {
    fn receive(ctx: CallContext, hook: Webhook) -> Result<Vec<Report>> {
        let api = Api::of(&ctx.store_id)?;
        let Some(Sealed { data, signature }) = sealed(&hook.body) else {
            return Err(ModuleError::Rejected("there is no signature".into()));
        };
        let message = api.opened(&data, &signature)?;
        let order = text(&message, "order_id");
        // The same account may take money for something else too.
        if !is_uuid(&order) {
            return Ok(vec![]);
        }
        // Messages come twice and in any order, and this one may have waited for a day, so what has become of the payment is
        // asked anew. But some things are promised only in messages, and those are kept.
        let Some(p) = api.ask(&order)? else { return Ok(vec![]) };
        if let Ok(said) = Paid::read(&message) {
            journal::change(&ctx.store_id, &order, |j| said.remember(j))?;
        }
        Ok(vec![told(&ctx, &api, &order, &p)?])
    }
}
#[derive(Deserialize, Default, Debug, PartialEq)]
#[serde(crate = "rustcart_sdk::serde", default)]
struct Sealed {
    data: String,
    signature: String,
}
/// The documentation does not say whether it is a form or JSON.
fn sealed(body: &[u8]) -> Option<Sealed> {
    let mut s = Sealed::default();
    if body.trim_ascii_start().starts_with(b"{") {
        s = serde_json::from_slice(body).ok()?;
    } else {
        for (k, v) in form_urlencoded::parse(body) {
            // Base64 has no spaces: that is a plus that somebody has not encoded.
            let v = v.replace(' ', "+");
            match k.as_ref() {
                "data" => s.data = v,
                "signature" => s.signature = v,
                _ => {}
            }
        }
    }
    (!s.data.is_empty() && !s.signature.is_empty()).then_some(s)
}
fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(n, b)| if [8, 13, 18, 23].contains(&n) { b == b'-' } else { b.is_ascii_hexdigit() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_is_read_however_it_comes() {
        let expected = Some(Sealed { data: "a+b/c=".into(), signature: "d+e=".into() });
        for body in ["data=a%2Bb%2Fc%3D&signature=d%2Be%3D", "data=a+b/c=&signature=d+e=", r#" {"data":"a+b/c=","signature":"d+e="}"#] {
            assert_eq!(sealed(body.as_bytes()), expected, "{body}");
        }
        for body in ["", "data=a", "signature=a", "{}", "{", r#"{"data":"a"}"#, "\u{0}"] {
            assert_eq!(sealed(body.as_bytes()), None, "{body}");
        }
    }
    #[test]
    fn time_is_written_as_liqpay_wants() {
        assert_eq!(closes_at("2026-12-30T10:00:00Z").unwrap(), "2026-12-30 10:00:00");
        assert_eq!(closes_at("2026-12-30T10:00:00.987654321Z").unwrap(), "2026-12-30 10:00:00");
        assert!(closes_at("2026-12-30 10:00").is_err());
    }
}
