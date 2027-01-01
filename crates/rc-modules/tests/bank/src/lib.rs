//! A bank that wants a form, for the browser tests: modules for real banks ask them whether the keys are right, and tests
//! must not do that. It never takes any money.

use rustcart_sdk::payments::{NextStep, Offer, PaymentCheckout, Report, StartRequest, Started};
use rustcart_sdk::{CallContext, Lifecycle, Result, module};

struct Bank;
module!(Bank: payment_checkout);
impl Lifecycle for Bank {}

impl PaymentCheckout for Bank {
    fn offers(_ctx: CallContext) -> Result<Vec<Offer>> {
        Ok(vec![Offer { method: "card".into(), min: None, max: None }])
    }
    fn start(ctx: CallContext, req: StartRequest) -> Result<Started> {
        // «Steal» is a method that leads to where the owner has not agreed to send anybody.
        let host = if req.title.contains("steal") { "evil.example.com" } else { "bank.example.com" };
        let fields = [
            ("payment", req.payment_id.clone()),
            ("sum", format!("{} {}", req.amount.minor, req.amount.currency)),
            ("title", req.title),
            ("language", ctx.locale),
            ("back", req.return_url),
            ("news", req.webhook_url),
            ("html", "\"><script>alert(1)</script>".into()),
        ];
        let fields = fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let step = NextStep::PostForm((format!("https://{host}/pay"), fields));
        Ok(Started { step, report: Report::of(req.payment_id, None, true) })
    }
    fn fetch(_ctx: CallContext, payment_id: String, _provider_ref: Option<String>) -> Result<Report> {
        Ok(Report::of(payment_id, None, true))
    }
}
