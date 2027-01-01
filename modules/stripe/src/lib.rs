//! Stripe: the customer pays on its page (Checkout), and the shop never sees the card.
//!
//! Only Stripe itself knows what has become of the money. Every report is made from what it says at that very moment, and
//! its messages only tell where to look. So it does not matter if one of them is lost, late, repeated or out of order.

mod api;
mod currency;
mod signature;
mod story;

use api::{Api, MOVING, No};
use rustcart_sdk::log::{self, Level};
use rustcart_sdk::payments::{
    NextStep, Offer, Operation, OperationKind as Kind, OperationState as State, PaymentCheckout, PaymentOperations, PaymentWebhooks,
    Report, StartRequest, Started, Webhook,
};
use rustcart_sdk::serde::Deserialize;
use rustcart_sdk::serde_json::{self, Value};
use rustcart_sdk::{CallContext, Lifecycle, ModuleError, Money, Result, module, read_settings, read_store_settings, settings};
use std::time::UNIX_EPOCH;
use story::{CAPTURE_KEY, INTENT_PAYMENT, Intent, PAYMENT, REFUND_KEY, Session, Story, WHOLE};

struct Stripe;
module!(Stripe: payment_checkout, payment_operations, payment_webhooks);

const METHOD: &str = "card";
/// What is asked of Stripe, and how the Dashboard calls the right to see it.
const NEEDED: &[(&str, &str)] = &[
    ("/checkout/sessions", "Checkout Sessions"),
    ("/payment_intents", "PaymentIntents"),
    ("/refunds", "Charges and Refunds"),
    ("/disputes", "Disputes"),
];
/// All of them together have to fit into the ten seconds that the host gives.
const LOOKING: u32 = 2_000;
const MARKING: u32 = 3_000;
/// The page has to open while the customer waits.
const OPENING: u32 = 12_000;
/// Stripe keeps a page open for a day at most. This is a little less, because clocks differ.
const LONGEST: u64 = (24 * 60 - 10) * 60;
/// Languages of the page. There is no Ukrainian.
const LANGUAGES: &[&str] = &[
    "bg", "cs", "da", "de", "el", "en", "en-GB", "es", "es-419", "et", "fi", "fil", "fr", "fr-CA", "hr", "hu", "id", "it", "ja", "ko",
    "lt", "lv", "ms", "mt", "nb", "nl", "pl", "pt", "pt-BR", "ro", "ru", "sk", "sl", "sv", "th", "tr", "vi", "zh", "zh-HK", "zh-TW",
];

#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Settings {
    #[serde(default)]
    capture: Capture,
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(crate = "rustcart_sdk::serde", rename_all = "lowercase")]
enum Capture {
    #[default]
    Now,
    Later,
}
fn webhook_secret(store: &str) -> Option<String> {
    settings::secret(store, None, "webhook_secret").filter(|s| !s.is_empty())
}

impl Lifecycle for Stripe {
    fn health(store_id: String) -> Result<String> {
        let api = Api::of(&store_id)?;
        read_store_settings::<Settings>(&store_id)?;
        // An ordinary key may do everything. Of a restricted one it is better to know now than when a customer has paid.
        let needed = if api.restricted() { NEEDED } else { &NEEDED[..1] };
        let mut missing = vec![];
        for (path, name) in needed {
            match api.may_see(path, LOOKING) {
                Err(No::Forbidden(_)) => missing.push(*name),
                seen => seen?,
            }
        }
        if !missing.is_empty() {
            return Err(ModuleError::NotConfigured(format!(
                "the restricted key of Stripe may not see {}. It has to write Checkout Sessions, PaymentIntents, Charges and Refunds, and to read Disputes",
                missing.join(", ")
            )));
        }
        let mut said = String::from("Stripe answers.");
        if api.test() {
            said += " This is a test key: no real money moves.";
        }
        if api.restricted() {
            said +=
                " The key may see everything that is needed. Whether it may also write, only the first payment and the first refund show.";
        }
        if webhook_secret(&store_id).is_none() {
            said += " The webhook secret is not set, so the shop has to ask Stripe itself, and news comes later than it could.";
        }
        Ok(said)
    }
}

impl PaymentCheckout for Stripe {
    fn offers(ctx: CallContext) -> Result<Vec<Offer>> {
        Api::of(&ctx.store_id)?;
        read_settings::<Settings>(&ctx)?;
        if !currency::taken(&ctx.currency) {
            return Ok(vec![]);
        }
        let min = currency::least(&ctx.currency).map(|m| Money::new(m, ctx.currency));
        Ok(vec![Offer { method: METHOD.into(), min, max: None }])
    }

    fn start(ctx: CallContext, req: StartRequest) -> Result<Started> {
        let api = Api::of(&ctx.store_id)?;
        let later = read_settings::<Settings>(&ctx)?.capture == Capture::Later;
        if req.method != METHOD {
            return Err(ModuleError::InvalidInput(format!("there is no way to pay called {}", req.method)));
        }
        let sum = currency::theirs(&req.amount)?;
        let name: String = req.title.chars().take(250).collect();
        let (unit_amount, expires_at) = (sum.to_string(), closes_at(&req)?.to_string());
        let currency = req.amount.currency.to_ascii_lowercase();
        let mut params = vec![
            ("mode", "payment"),
            ("line_items[0][quantity]", "1"),
            ("line_items[0][price_data][currency]", currency.as_str()),
            ("line_items[0][price_data][unit_amount]", &unit_amount),
            ("line_items[0][price_data][product_data][name]", &name),
            // The customer pays exactly what the order says, and not about as much in another currency.
            ("adaptive_pricing[enabled]", "false"),
            ("success_url", &req.return_url),
            ("cancel_url", &req.return_url),
            ("client_reference_id", &req.payment_id),
            (PAYMENT, &req.payment_id),
            (INTENT_PAYMENT, &req.payment_id),
            ("payment_intent_data[description]", &name),
            ("expires_at", &expires_at),
            ("locale", language(&ctx.locale)),
        ];
        if later {
            params.push(("payment_intent_data[capture_method]", "manual"));
        }
        // If the key has been used with other parameters, somebody else may be on that page already, and nothing says that the
        // payment is over. So that is no refusal, and the shop begins another one a little later.
        let page: Page = api.post("/checkout/sessions", &params, Some(&req.idempotency_key), OPENING)?;
        if page.amount_total != Some(sum) || page.currency.as_deref() != Some(&currency) {
            let asks = format!("{:?} {:?}", page.amount_total, page.currency);
            log::write(
                Level::Error,
                "Stripe asks for another sum than the order",
                &[("stripe".into(), asks), ("session".into(), page.id.clone())],
            );
            // Nobody is sent there, and it closes by itself too.
            let _ = api.post::<Value>(&format!("/checkout/sessions/{}/expire", page.id), &[], None, 2_000);
            return Err(ModuleError::Rejected("Stripe asks for another sum than the order".into()));
        }
        let url = page.url.ok_or_else(|| ModuleError::Temporary("Stripe has not said where to pay".into()))?;
        let report = Report::of(req.payment_id, Some(page.id), !page.livemode);
        Ok(Started { step: NextStep::Redirect(url), report })
    }

    fn fetch(ctx: CallContext, payment_id: String, provider_ref: Option<String>) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        // The address of the page was lost together with its id, so nobody has paid there.
        let Some(id) = provider_ref else { return Ok(Report::of(payment_id, None, api.test())) };
        let session = Session::of(&api, &id, &payment_id)?;
        Ok(Story::read(&api, session)?.report(&payment_id))
    }
}
/// A page that has just been opened.
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Page {
    id: String,
    url: Option<String>,
    amount_total: Option<i64>,
    currency: Option<String>,
    livemode: bool,
}
/// When Stripe stops taking the money. The limit is counted from when the payment was made, which is in its id (UUIDv7), and
/// not from now: a repeated request has to be the same to the letter.
fn closes_at(req: &StartRequest) -> Result<u64> {
    let asked = humantime::parse_rfc3339(&req.expires_at).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let asked = asked.ok_or_else(|| ModuleError::InvalidInput(format!("{} is not a time", req.expires_at)))?;
    let id = req.payment_id.replace('-', "");
    let made = id.get(..12).filter(|_| id.get(12..13) == Some("7")).and_then(|ms| u64::from_str_radix(ms, 16).ok());
    Ok(made.map_or(asked, |ms| asked.min(ms / 1000 + LONGEST)))
}
fn language(locale: &str) -> &'static str {
    let locale = locale.replace('_', "-");
    let known = |l: &str| LANGUAGES.iter().find(|k| **k == l).copied();
    known(&locale).or_else(|| known(locale.split('-').next()?)).unwrap_or("auto")
}

impl PaymentOperations for Stripe {
    fn capture(
        ctx: CallContext,
        payment_id: String,
        provider_ref: String,
        amount: Money,
        idempotency_key: String,
        _again: bool,
    ) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        let sum = currency::theirs(&amount)?.to_string();
        let mut session = Session::of(&api, &provider_ref, &payment_id)?;
        if let Some(i) = session.payment_intent.take_if(|i| i.status == "requires_capture") {
            // Whose it is has to be written there before the money moves. Without it the money is taken all the same.
            match api.post::<Value>(&format!("/payment_intents/{}", i.id), &[(CAPTURE_KEY, &idempotency_key)], None, MARKING) {
                Ok(_) | Err(No::Refused(_)) => {}
                Err(e) => return Err(e.into()),
            }
            let params = [("amount_to_capture", sum.as_str()), ("expand[]", "latest_charge")];
            match api.post::<Intent>(&format!("/payment_intents/{}/capture", i.id), &params, Some(&idempotency_key), MOVING) {
                Ok(taken) => {
                    session.payment_intent = Some(taken);
                    let mut report = Story::just(session).report(&payment_id);
                    // Stripe has done it for this key, so it is ours even if the mark has not been accepted.
                    let taken = report.operations.iter_mut().filter(|o| o.kind == Kind::Capture);
                    taken.for_each(|o| o.idempotency_key = Some(idempotency_key.clone()));
                    return Ok(report);
                }
                // Somebody has been quicker, or Stripe does not like the sum.
                Err(No::Refused(why)) => {
                    session = Session::of(&api, &provider_ref, &payment_id)?;
                    if session.holds_money() {
                        return Err(ModuleError::Rejected(why));
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        if session.payment_intent.as_ref().is_some_and(|i| i.is_on_the_way()) {
            return Err(ModuleError::Temporary("Stripe is still busy with this payment".into()));
        }
        let mut report = Story::read(&api, session)?.report(&payment_id);
        answer(&mut report, amount, idempotency_key);
        Ok(report)
    }

    fn refund(
        ctx: CallContext,
        payment_id: String,
        provider_ref: String,
        amount: Money,
        idempotency_key: String,
        _again: bool,
    ) -> Result<Report> {
        // Stripe recognizes the key, and a refund also has a mark, so it is the same how often it is asked.
        let api = Api::of(&ctx.store_id)?;
        let sum = currency::theirs(&amount)?.to_string();
        let session = Session::of(&api, &provider_ref, &payment_id)?;
        let mut story = Story::read(&api, session)?;
        let Some(intent) = story.paid().map(|i| i.id.clone()) else {
            return Err(ModuleError::Rejected("nothing has been paid, so there is nothing to give back".into()));
        };
        // Stripe forgets idempotency keys after a day, and the shop may come back later than that. The mark stays for good.
        if !story.has_refund(&idempotency_key) {
            let params = [("payment_intent", intent.as_str()), ("amount", &sum), (REFUND_KEY, &idempotency_key)];
            story.add(api.post("/refunds", &params, Some(&idempotency_key), MOVING)?);
        }
        Ok(story.report(&payment_id))
    }

    fn void(ctx: CallContext, payment_id: String, provider_ref: Option<String>, _idempotency_key: String, release: bool) -> Result<Report> {
        let api = Api::of(&ctx.store_id)?;
        // Nobody has got the address of the page, so nobody can pay there, and it closes by itself.
        let Some(id) = provider_ref else { return Ok(Report { closed: true, ..Report::of(payment_id, None, api.test()) }) };
        let mut session = Session::of(&api, &id, &payment_id)?;
        let refused = if session.is("open") {
            match api.post(&format!("/checkout/sessions/{id}/expire"), &[WHOLE], None, MOVING) {
                Ok(closed) => {
                    session = closed;
                    None
                }
                Err(No::Refused(why)) => Some(why),
                Err(e) => return Err(e.into()),
            }
        } else if let Some(i) = session.payment_intent.as_ref().filter(|i| i.can_be_dropped(release)) {
            match api.post(&format!("/payment_intents/{}/cancel", i.id), &[("expand[]", "latest_charge")], None, MOVING) {
                Ok(dropped) => {
                    session.payment_intent = Some(dropped);
                    None
                }
                Err(No::Refused(why)) => Some(why),
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        if let Some(why) = refused {
            // Most likely somebody has paid at this very moment, and then that is the answer.
            session = Session::of(&api, &id, &payment_id)?;
            if session.is("open") || session.payment_intent.as_ref().is_some_and(|i| i.can_be_dropped(release)) {
                return Err(ModuleError::Temporary(why));
            }
        }
        Ok(Story::read(&api, session)?.report(&payment_id))
    }
}
impl Intent {
    /// The customer has a slip and has not paid it yet, or the money is held and nobody wants it.
    fn can_be_dropped(&self, release: bool) -> bool {
        ["requires_action", "requires_confirmation"].contains(&self.status.as_str()) || (release && self.status == "requires_capture")
    }
}
/// The shop has to hear what has become of the capture that it has asked for, even if somebody else was quicker.
fn answer(report: &mut Report, amount: Money, key: String) {
    if report.operations.iter().any(|o| o.kind == Kind::Capture && o.idempotency_key.as_ref() == Some(&key)) {
        return;
    }
    report.operations.push(Operation {
        kind: Kind::Capture,
        state: State::Failed,
        amount,
        provider_ref: format!("refused-{key}"),
        idempotency_key: Some(key),
        occurred_at: None,
        note: "the money is not held any more: it has been taken or let go already".into(),
    });
}

impl PaymentWebhooks for Stripe {
    fn receive(ctx: CallContext, hook: Webhook) -> Result<Vec<Report>> {
        let secret = webhook_secret(&ctx.store_id).ok_or_else(|| ModuleError::NotConfigured("the webhook secret is not set".into()))?;
        if !signature::genuine(&secret, hook.header("stripe-signature").unwrap_or_default(), &hook.body) {
            return Err(ModuleError::Rejected("the signature is wrong".into()));
        }
        let Ok(event) = serde_json::from_slice::<Value>(&hook.body) else { return Ok(vec![]) };
        let about = &event["data"]["object"];
        let kind = about["object"].as_str().unwrap_or_default();
        // Most events of an account that sells something else too end here, without a question.
        if ["checkout.session", "payment_intent"].contains(&kind) && about["metadata"]["rustcart_payment"].is_null() {
            return Ok(vec![]);
        }
        let api = Api::of(&ctx.store_id)?;
        let text = |v: &Value| v.as_str().map(str::to_string);
        let session = match kind {
            "checkout.session" => match text(&about["id"]) {
                Some(id) => Some(Session::read(&api, &id)?),
                None => None,
            },
            "payment_intent" => session_of(&api, text(&about["id"]))?,
            "charge" | "refund" | "dispute" => session_of(&api, text(&about["payment_intent"]))?,
            _ => None,
        };
        let Some(session) = session else { return Ok(vec![]) };
        let Some(payment) = session.payment().map(str::to_string) else { return Ok(vec![]) };
        Ok(vec![Story::read(&api, session)?.report(&payment)])
    }
}
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Found {
    data: Vec<Session>,
}
/// The page where this payment was made. `None`: it was made in another way, so it is not ours.
fn session_of(api: &Api, intent: Option<String>) -> Result<Option<Session>> {
    let Some(intent) = intent else { return Ok(None) };
    let query = [("payment_intent", intent.as_str()), ("limit", "1"), ("expand[]", "data.payment_intent.latest_charge")];
    Ok(api.get::<Found>("/checkout/sessions", &query)?.data.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(payment_id: &str, expires_at: &str) -> StartRequest {
        StartRequest {
            payment_id: payment_id.into(),
            method: METHOD.into(),
            amount: Money::new(100, "UAH"),
            title: String::new(),
            expires_at: expires_at.into(),
            return_url: String::new(),
            webhook_url: String::new(),
            idempotency_key: String::new(),
        }
    }

    #[test]
    fn page_closes_in_time_and_within_a_day() {
        // Made at 2026-01-01T00:00:00Z.
        let id = "019b76da-a800-7000-8000-000000000000";
        let closes = |at: &str| closes_at(&request(id, at)).unwrap();
        let midnight = 1_767_225_600;
        assert_eq!(closes("2026-01-01T00:45:00Z"), midnight + 45 * 60);
        assert_eq!(closes("2026-01-01T00:45:00.123456789Z"), midnight + 45 * 60);
        assert_eq!(closes("2026-01-02T00:00:00Z"), midnight + LONGEST, "a clock that is fast does not spoil it");
        assert_eq!(closes_at(&request("not-a-uuid", "2026-01-02T00:00:00Z")).unwrap(), midnight + 24 * 3600);
        assert!(closes_at(&request(id, "tomorrow")).is_err());
    }
    #[test]
    fn language_is_known_or_left_to_the_browser() {
        for (ours, theirs) in
            [("uk", "auto"), ("en", "en"), ("en_GB", "en-GB"), ("pt-BR", "pt-BR"), ("de-AT", "de"), ("", "auto"), ("x", "auto")]
        {
            assert_eq!(language(ours), theirs, "{ours}");
        }
    }
}
