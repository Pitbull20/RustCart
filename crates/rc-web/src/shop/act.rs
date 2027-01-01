//! Forms of the shop: what goes into the cart and what is done there. They are plain forms, so everything works
//! without scripts; a script sends the same and shows a part of the same answer.

use super::place::Place;
use crate::Web;
use crate::session::cookie;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rc_app::cart::{self, AddToCart, Changed, SetQuantity, UseCode, use_code};
use rc_app::storefront::{self, CartPage, Visit};
use rc_app::{AppError, Who};
use rust_decimal::Decimal;
use std::collections::HashMap;
use uuid::Uuid;

/// How long the browser keeps the cart. The shop itself keeps it as long.
const AGE: i64 = cart::KEPT.as_secs();
/// How many things there are in it, for the sign on every page: it is not worth a question to the database. Scripts read
/// it too, to notice that a page from the memory of the browser is old.
const SIGN: &str = "cart_items";

fn name(web: &Web) -> &'static str {
    if web.config.secure() { "__Host-cart" } else { "cart" }
}
pub fn token<'a>(web: &Web, headers: &'a HeaderMap) -> Option<&'a str> {
    cookie(headers, name(web)).filter(|t| t.len() < 100)
}
pub fn items(headers: &HeaderMap) -> i64 {
    cookie(headers, SIGN).and_then(|n| n.parse().ok()).unwrap_or(0).clamp(0, 9999)
}
fn set(web: &Web, r: &mut Response, name: &str, value: &str) {
    let secure = if web.config.secure() { "; Secure" } else { "" };
    let hidden = if name == SIGN { "" } else { " HttpOnly;" };
    let age = if value.is_empty() { 0 } else { AGE };
    if let Ok(c) = HeaderValue::from_str(&format!("{name}={value}; Path=/;{hidden} SameSite=Lax; Max-Age={age}{secure}")) {
        r.headers_mut().append(header::SET_COOKIE, c);
    }
}
/// What was written there may be old: the cart has been changed in another browser, or is not there any more.
pub fn correct_sign(web: &Web, headers: &HeaderMap, page: &CartPage, r: &mut Response) {
    if items(headers) != page.items {
        set(web, r, SIGN, &page.items.to_string());
    }
}

/// What the page with the cart says after a form. Words are in the theme, and only these names are let through.
pub const NOTES: &[&str] = &[
    "fewer",
    "out_of_stock",
    "not_found",
    "cart_is_full",
    "unknown_code",
    "code_not_yet",
    "code_is_over",
    "code_used_up",
    "too_many_codes",
    "too_many_attempts",
    "bad_number",
];

/// A form has been sent to the address of the cart.
pub async fn act(web: &Web, who: &Who, v: &Visit, place: &Place, headers: &HeaderMap, body: &[u8]) -> Result<Response, AppError> {
    let form: HashMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
    let here = cart::Place { store: v.front.id, locale: v.locale.clone(), currency: v.currency.code().into() };
    let token = token(web, headers).map(str::to_string);
    let (changed, note) = match change(web, who, &form, here, token.as_deref(), &place.locale).await {
        Ok(c) => (c.clone(), c.and_then(|c| c.fewer.then_some("fewer"))),
        // Everything that a customer can do something about is told on the page; the rest is our own trouble.
        Err(e) => match NOTES.iter().find(|n| **n == e.code()) {
            Some(n) => (None, Some(*n)),
            None => return Err(e),
        },
    };
    let to = v.link(storefront::CART) + &note.map(|n| format!("?note={n}")).unwrap_or_default();
    let mut r = (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    if let Some(c) = changed {
        // An old one is written again too: the browser has to keep it as long as the shop does, from the last change.
        if let Some(t) = c.token.as_deref().or(token.as_deref().filter(|_| c.items > 0)) {
            set(web, &mut r, name(web), t);
        }
        set(web, &mut r, SIGN, &c.items.to_string());
    }
    Ok(r)
}
async fn change(
    web: &Web,
    who: &Who,
    form: &HashMap<String, String>,
    place: cart::Place,
    token: Option<&str>,
    locale: &str,
) -> Result<Option<Changed>, AppError> {
    let text = |k: &str| form.get(k).map(|v| v.trim()).unwrap_or_default();
    let id = |k: &str| text(k).parse::<Uuid>().map_err(|_| AppError::NotFound("product"));
    // As the person has typed it: `1,5`. An empty field is one.
    let qty = || match text("qty") {
        "" => Ok(Decimal::ONE),
        // A field for numbers sends `1.125` in any language, and a person who types it in German means a thousand.
        q => q
            .parse()
            .ok()
            .filter(|_| !q.contains(','))
            .or_else(|| rc_theme::read_number(locale, q))
            .filter(|n| n.scale() <= 3 && *n < Decimal::from(1_000_000))
            .ok_or_else(|| AppError::invalid("bad_number", "qty", "how many?")),
    };
    let app = &web.app;
    Ok(match (text("do"), token) {
        ("add", _) => {
            Some(app.execute(who, &AddToCart { place, token: token.map(Into::into), variant: id("variant")?, qty: qty()? }).await?)
        }
        // Without a cart there is nothing to change, and the page will show an empty one.
        (_, None) => None,
        ("set", Some(t)) => Some(app.execute(who, &SetQuantity { place, token: t.into(), line: id("line")?, qty: qty()? }).await?),
        ("remove", Some(t)) => {
            Some(app.execute(who, &SetQuantity { place, token: t.into(), line: id("line")?, qty: Decimal::ZERO }).await?)
        }
        (what @ ("code" | "drop-code"), Some(t)) if !text("code").is_empty() => {
            use_code(app, who, &UseCode { place, token: t.into(), code: text("code").into(), on: what == "code" }).await?;
            None
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_has_words_for_everything() {
        let theme = rc_theme::Theme::standard().unwrap();
        let texts = theme.texts("uk");
        let codes = ["min_total", "min_qty", "no_goods", "currency", "better", "nothing_left", "unknown", "not_yet", "over", "used_up"];
        for key in NOTES.iter().map(|n| format!("cart-{n}")).chain(codes.map(|c| format!("code-{c}"))) {
            let key = key.replace('_', "-");
            assert!(texts.get(key.as_str()).is_some_and(|t| t.1 == "uk"), "{key}");
        }
    }
}
