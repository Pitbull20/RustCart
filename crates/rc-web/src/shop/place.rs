//! What the address says: the language, the page and a few parameters.

use axum::http::Uri;
use rc_app::storefront::{Front, Look, MOST_COMPARED, SortBy, encode, plain_number};
use uuid::Uuid;

/// Nobody types more into a search field.
const MOST_LETTERS: usize = 200;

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
    /// The page, the order and filters.
    pub look: Look,
    /// What to search for.
    pub words: String,
    pub sku: Option<String>,
    /// Products to be put side by side.
    pub compare: Vec<Uuid>,
    pub currency: Option<String>,
    /// What has come of a form, see `act`.
    pub note: Option<&'static str>,
    /// The customer is on the way to a provider.
    pub pay: bool,
    /// And this is the provider that only pretends.
    pub trial: bool,
    /// Somebody has tried to order, and the page has to say what is missing.
    pub check: bool,
    /// Permission to try a theme on. Empty takes it off.
    pub theme: Option<String>,
    /// Permission to see blocks that have not been published.
    pub draft: Option<String>,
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
        let query = Query::read(uri.query().unwrap_or_default(), raw, &locale);
        Ok(Place { locale, path: path.into(), query })
    }
}
impl Query {
    fn read(text: &str, raw: String, locale: &str) -> Self {
        let mut q = Query { look: Look { page: 1, ..Default::default() }, raw, ..Default::default() };
        for (k, v) in url::form_urlencoded::parse(text.as_bytes()) {
            match k.as_ref() {
                // Something that is not a page number is a page that does not exist.
                "page" => q.look.page = v.parse().ok().filter(|n| (1..=100_000).contains(n)).unwrap_or(100_000),
                "sort" => q.look.sort = SortBy::parse(&v),
                "q" => q.words = v.trim().chars().take(MOST_LETTERS).collect(),
                "sku" => q.sku = Some(v.into_owned()),
                // Some of them may not be sold any more, so there may be a few more than fit.
                "p" => q.compare.extend(v.parse().ok().filter(|id| !q.compare.contains(id) && q.compare.len() < 2 * MOST_COMPARED)),
                "theme" => q.theme = Some(v.into_owned()),
                "note" => q.note = super::act::NOTES.iter().chain(super::pay::NOTES).find(|n| **n == v).copied(),
                "check" => q.check = true,
                "pay" => q.pay = true,
                "trial" => q.trial = true,
                "draft" => q.draft = Some(v.into_owned()),
                "currency" => q.currency = Some(v.to_uppercase()),
                // A form sends a number as the person has typed it.
                k if k.ends_with(".from") || k.ends_with(".to") => {
                    if let Some(n) = rc_theme::read_number(locale, &v) {
                        q.look.wanted.add(k, &plain_number(n));
                    }
                }
                k => q.look.wanted.add(k, &v),
            }
        }
        q
    }
    /// What has to stay when another currency is chosen. A price of 100 is another price then.
    pub fn for_currency(&self) -> String {
        self.kept(self.look.page, |key| !key.starts_with("price."))
    }
    /// And when another language is. Something else may be found there by the same words, so there may be no such page.
    pub fn for_language(&self) -> String {
        self.kept(1, |_| true)
    }
    /// `?o.color=red&page=2`, or nothing at all.
    fn kept(&self, page: i64, filter: impl Fn(&str) -> bool) -> String {
        let mut q = url::form_urlencoded::Serializer::for_suffix(String::from("?"), 1);
        if !self.words.is_empty() {
            q.append_pair("q", &self.words);
        }
        q.extend_pairs(self.sku.iter().map(|s| ("sku", s)));
        q.extend_pairs(self.compare.iter().map(|id| ("p", id.to_string())));
        q.extend_pairs(self.look.wanted.pairs().filter(|p| filter(p.0)));
        if self.look.sort != SortBy::default() {
            q.append_pair("sort", self.look.sort.key());
        }
        if page > 1 {
            q.append_pair("page", &page.to_string());
        }
        let query = q.finish();
        if query == "?" { String::new() } else { query }
    }
}
/// `//%D1%85/%2Fa/` → `х/a`. What is not text becomes a sign that no address has.
fn clean(path: &str) -> String {
    let text = percent_encoding::percent_decode_str(path).decode_utf8_lossy().replace('\0', "\u{fffd}");
    text.split('/').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}
