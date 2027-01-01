//! The way to a provider and back. The customer pays there, and here they only press the button and see what has come of it.

use super::act;
use super::head::Site;
use crate::Web;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rc_app::order::payment::{ChangeOrder, Hook, MOST_BODY, OfCart, SaveHook, Step, TrialAnswer, of_cart};
use rc_app::order::{self, Holder, OrderShown};
use rc_app::storefront::{CHECKOUT, Price, Visit};
use rc_app::{AppError, Who};
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

/// What the page of an order says after a form. Words are in the theme.
pub const NOTES: &[&str] = &["payment_failed", "payment_later", "too_late", "too_many_attempts", "already_paid"];

#[derive(Serialize)]
pub struct Order<'a> {
    #[serde(flatten)]
    pub page: &'a OrderShown,
    pub note: Option<&'static str>,
    /// Where its buttons go.
    pub url: String,
}
/// The page between the shop and the provider. Nobody reads it for long.
#[derive(Serialize)]
pub struct Leave<'a> {
    pub number: &'a str,
    pub sum: &'a Price,
    /// An address, or a form that has to be sent.
    pub go: Option<&'a str>,
    pub form: Option<Posted<'a>>,
}
#[derive(Serialize)]
pub struct Posted<'a> {
    to: &'a str,
    fields: &'a [(String, String)],
}
impl<'a> Leave<'a> {
    pub fn new(o: &'a OrderShown, step: &'a Step) -> Option<Self> {
        let blank = Leave { number: &o.number, sum: o.due.as_ref()?, go: None, form: None };
        match step {
            Step::Nowhere => None,
            Step::Go(to) => Some(Leave { go: Some(to), ..blank }),
            Step::Form(to, fields) => Some(Leave { form: Some(Posted { to, fields }), ..blank }),
        }
    }
}
/// The page of the trial provider.
#[derive(Serialize)]
pub struct Trial<'a> {
    pub number: &'a str,
    pub sum: &'a Price,
    pub url: String,
}

pub fn address(web: &Web, v: &Visit, id: Uuid, holder: Holder) -> String {
    let token = match holder {
        Holder::Customer => order::link(&web.app, id),
        Holder::Passer => order::back_link(&web.app, id),
    };
    format!("{}/{token}", v.link(CHECKOUT))
}
/// The order that this browser has made out of its cart.
pub async fn mine(web: &Web, v: &Visit, headers: &HeaderMap) -> Result<Option<OfCart>, AppError> {
    match act::token(web, headers) {
        Some(token) => of_cart(&web.app, v.front.id, token).await,
        None => Ok(None),
    }
}

/// «Pay» has been pressed.
pub async fn begin(web: &Web, who: &Who, v: &Visit, id: Uuid, holder: Holder) -> Result<Response, AppError> {
    let page = address(web, v, id, holder);
    let site = Site::new(&web.config.public_url, v.front.domain.as_deref());
    // The same address whatever language is being looked at: a provider refuses the same request with other words in it.
    let back = v.link_in(&order::locale_of(&web.app, id).await?, &format!("{CHECKOUT}/{}", order::back_link(&web.app, id)));
    let back = site.full(&back);
    match web.till.begin(who, id, &back).await {
        Ok(Step::Nowhere) => Ok(act::to(&page)),
        // Not straight there: browsers do not let a form of this page lead to another site.
        Ok(_) => Ok(act::to(&format!("{page}?pay"))),
        Err(e) if e.code() == "nothing_to_pay" => Ok(act::to(&page)),
        Err(e) => match NOTES.iter().find(|n| **n == e.code()) {
            Some(n) => Ok(act::to(&format!("{page}?note={n}"))),
            None => Err(e),
        },
    }
}
/// A button on the page of an order.
pub async fn act(
    web: &Web,
    who: &Who,
    v: &Visit,
    (id, holder): (Uuid, Holder),
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Response, AppError> {
    let form: HashMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
    // Somebody may have kept the address of an order of another store.
    if order::shown(&web.app, id, None).await?.store != v.front.id {
        return Err(AppError::NotFound("order"));
    }
    let page = address(web, v, id, holder);
    let trial = match form.get("do").map(String::as_str) {
        Some("pay") => return begin(web, who, v, id, holder).await,
        Some("change") => {
            let Some(token) = act::token(web, headers) else { return Ok(act::to(&page)) };
            return match web.app.execute(who, &ChangeOrder { store: v.front.id, order: id, token: token.into() }).await {
                Ok(()) => Ok(act::to(&v.link(CHECKOUT))),
                Err(e) if e.code() == "already_paid" => Ok(act::to(&format!("{page}?note=already_paid"))),
                Err(e) => Err(e),
            };
        }
        Some("trial-pay") => TrialAnswer::Pay,
        Some("trial-decline") => TrialAnswer::Decline,
        Some("trial-later") => TrialAnswer::Later,
        _ => return Ok(act::to(&page)),
    };
    web.till.trial(id, trial).await?;
    Ok(act::to(&address(web, v, id, Holder::Passer)))
}

/// A provider tells something. It gets an answer as soon as that is written down: whoever waits too long sends it again.
pub async fn hook(
    State(web): State<Web>,
    crate::session::Me(who): crate::session::Me,
    crate::error::Path((provider, store)): crate::error::Path<(String, Uuid)>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if body.len() > MOST_BODY {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    // Names are in lower case already.
    let headers = headers.iter().filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_string()))).collect();
    let hook = Hook { headers, query: uri.query().unwrap_or_default().into(), body: body.to_vec() };
    match web.app.execute(&who, &SaveHook { provider, store, hook }).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(AppError::NotFound(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            tracing::error!(error = %e, "a message of a provider has not been kept");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
/// Some providers send the customer back with a form, and then browsers say that it comes from another site. Nothing is
/// read from it: the same page is asked for in the usual way.
pub fn came_back(uri: &Uri) -> Option<Response> {
    let (rest, token) = uri.path().rsplit_once('/')?;
    // `//checkout/…` would be the address of another site.
    let ours = !uri.path().starts_with("//")
        && rest.rsplit('/').next() == Some(CHECKOUT)
        && token.len() == 96
        && token.bytes().all(|b| b.is_ascii_hexdigit());
    ours.then(|| act::to(uri.path()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_has_words_for_everything() {
        let theme = rc_theme::Theme::standard().unwrap();
        let texts = theme.texts("uk");
        let steps = ["placed", "paid", "authorized", "processing", "refunded", "revived", "shipped", "cancelled"];
        let owner = [
            "money-left",
            "overpaid",
            "chargeback",
            "hold-lost",
            "refund-failed",
            "refund-unclear",
            "capture-failed",
            "capture-unclear",
            "payment-unclear",
        ];
        for key in NOTES
            .iter()
            .map(|n| format!("pay-{n}"))
            .chain(steps.map(|s| format!("step-{s}")))
            .chain(owner.iter().flat_map(|o| [format!("mail-{o}-subject"), format!("mail-{o}")]))
        {
            let key = key.replace('_', "-");
            assert!(texts.get(key.as_str()).is_some_and(|t| t.1 == "uk"), "{key}");
        }
    }
    #[test]
    fn only_the_page_of_an_order_may_be_come_back_to() {
        let at = |path: String| came_back(&path.parse().unwrap()).is_some();
        assert!(at(format!("/checkout/{}", "ab".repeat(48))) && at(format!("/en/checkout/{}?x=1", "ab".repeat(48))));
        for path in [
            format!("//evil.example/checkout/{}", "ab".repeat(48)),
            "/checkout".to_string(),
            format!("/cart/{}", "ab".repeat(48)),
            format!("/checkout/{}", "xy".repeat(48)),
            "/checkout/1".into(),
        ] {
            assert!(!at(path.clone()), "{path}");
        }
    }
}
