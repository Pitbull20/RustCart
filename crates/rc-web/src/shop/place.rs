//! What the address says: the language, the page and a few parameters.

use axum::http::Uri;
use rc_app::storefront::{Front, encode};

#[derive(Debug, Default, PartialEq)]
pub struct Place {
    pub locale: String,
    /// Without the prefix of the language. Parts of it are never empty, so it cannot begin with a slash and become
    /// the address of another site in a link.
    pub path: String,
    pub query: Query,
}
/// Unknown parameters are not a mistake here: advertising systems add their own to every link.
#[derive(Debug, Default, PartialEq)]
pub struct Query {
    pub page: i64,
    pub sort: String,
    pub sku: Option<String>,
    pub currency: Option<String>,
    /// All of it, with the question mark, to be kept in redirects.
    pub raw: String,
}

impl Place {
    /// `Err` is the address where the visitor should have gone.
    pub fn read(front: &Front, uri: &Uri) -> Result<Self, String> {
        let raw = uri.query().filter(|q| !q.is_empty()).map(|q| format!("?{q}")).unwrap_or_default();
        let whole = uri.path();
        let rest = clean(whole);
        let (first, inside) = rest.split_once('/').unwrap_or((&rest, ""));
        let language = front.languages.iter().find(|l| !l.prefix.is_empty() && l.prefix.eq_ignore_ascii_case(first));
        // `/en` and `/EN/` are the first page in English, `/x/` is `/x`, `//x` is `/x`.
        let (prefix, path) = match language {
            Some(l) => (format!("/{}/", l.prefix), inside),
            None => ("/".to_string(), &rest[..]),
        };
        let right = format!("{prefix}{}", encode(path));
        // What is not even text leads nowhere, and there is nothing to correct in it.
        if right != whole && !path.contains(char::REPLACEMENT_CHARACTER) {
            return Err(format!("{right}{raw}"));
        }
        let locale = language.or(front.languages.first()).map(|l| l.locale.clone()).unwrap_or_default();
        Ok(Place { locale, path: path.into(), query: Query::read(uri.query().unwrap_or_default(), raw) })
    }
}
impl Query {
    fn read(text: &str, raw: String) -> Self {
        let mut q = Query { page: 1, raw, ..Default::default() };
        for (k, v) in url::form_urlencoded::parse(text.as_bytes()) {
            match k.as_ref() {
                // Something that is not a page number is a page that does not exist.
                "page" => q.page = v.parse().ok().filter(|n| (1..=100_000).contains(n)).unwrap_or(100_000),
                "sort" => q.sort = v.into_owned(),
                "sku" => q.sku = Some(v.into_owned()),
                "currency" => q.currency = Some(v.to_uppercase()),
                _ => {}
            }
        }
        q
    }
    /// What has to stay when another currency is chosen: `page=2&`.
    pub fn kept(&self) -> String {
        let is_currency = |p: &str| url::form_urlencoded::parse(p.as_bytes()).next().is_some_and(|(k, _)| k == "currency");
        let rest = self.raw.trim_start_matches('?').split('&').filter(|p| !p.is_empty() && !is_currency(p));
        rest.map(|p| format!("{p}&")).collect()
    }
}
/// `//%D1%85/%2Fa/` → `х/a`. What is not text becomes a sign that no address has.
fn clean(path: &str) -> String {
    let text = percent_encoding::percent_decode_str(path).decode_utf8_lossy().replace('\0', "\u{fffd}");
    text.split('/').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}
