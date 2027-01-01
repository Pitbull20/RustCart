//! What every template gets besides the page itself. Names here are a contract with themes.

use super::head::Head;
use super::place::Place;
use rc_app::storefront::{self, Blocks, Crumb, MenuItem, MenuLink, Picked, Shelf, SortBy, Suggested, Tile, Tree, Visit};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct View<'a, P: Serialize> {
    pub locale: &'a str,
    /// `ltr` or `rtl`.
    pub direction: &'static str,
    pub store: Store<'a>,
    pub head: Head,
    pub menu: &'a [MenuItem],
    /// By places of the theme.
    pub menus: &'a BTreeMap<String, Vec<MenuLink>>,
    /// What the owner has put on this page, by places. The first page has only these.
    pub blocks: &'a Blocks,
    /// Blocks are not published yet.
    pub draft: bool,
    /// Somebody is trying a theme on, and others see another one.
    pub trial: bool,
    pub crumbs: &'a [Crumb],
    /// Empty if there is nothing to choose from.
    pub languages: Vec<Switch>,
    pub currencies: Vec<Switch>,
    /// Two currencies of the store have one sign, so prices are written with codes.
    pub ambiguous_currencies: bool,
    /// The store is not open yet, and only people who work here see it.
    pub preview: bool,
    pub search: Search<'a>,
    /// Where products are compared: `compare?p=<id>&p=<id>`.
    pub compare: String,
    pub cart: CartSign,
    pub page: &'a P,
}
/// The same on every page.
#[derive(Serialize)]
pub struct CartSign {
    /// Forms that put something into the cart go there too.
    pub url: String,
    /// How many things there are in it, as far as the browser remembers.
    pub items: i64,
}
#[derive(Serialize)]
pub struct Cart<'a> {
    #[serde(flatten)]
    pub page: &'a storefront::CartPage,
    /// What has come of the last form, if there is something to say.
    pub note: Option<&'static str>,
    pub checkout: String,
}
#[derive(Serialize)]
pub struct Checkout<'a> {
    #[serde(flatten)]
    pub page: &'a storefront::CheckoutPage,
    pub note: Option<&'static str>,
    /// Where its form goes.
    pub url: String,
    /// In the order of the alphabet. One of them is not worth a question.
    pub countries: Vec<Country>,
}
#[derive(Serialize)]
pub struct Country {
    pub code: &'static str,
    pub name: &'static str,
}
impl Country {
    pub fn named(locale: &str, codes: &[String]) -> Vec<Self> {
        let known = rc_theme::countries(locale).filter(|c| codes.iter().any(|x| x == c.0));
        known.map(|(code, name)| Country { code, name }).collect()
    }
}
#[derive(Serialize)]
pub struct Search<'a> {
    pub url: String,
    /// What has been typed, on the page with results.
    pub text: &'a str,
}
#[derive(Serialize)]
pub struct Store<'a> {
    pub name: &'a str,
    /// The first page in this language.
    pub url: String,
}
#[derive(Serialize)]
pub struct Switch {
    /// `uk` or `UAH`.
    pub code: String,
    pub name: String,
    pub url: String,
    pub current: bool,
}

impl<'a, P: Serialize> View<'a, P> {
    pub fn new(
        v: &'a Visit,
        place: &'a Place,
        head: Head,
        (tree, blocks, draft): (&'a Tree, &'a Blocks, bool),
        trial: bool,
        items: i64,
        page: &'a P,
    ) -> Self {
        let codes = || v.front.currencies.iter().map(|c| c.code.as_str());
        let more_than_one = |all: Vec<Switch>| if all.len() > 1 { all } else { vec![] };
        // The address may differ in another language, and the page itself knows the way: it answers with a redirect.
        let language = |l: &rc_app::storefront::Language| Switch {
            code: l.locale.clone(),
            name: rc_theme::language_name(&l.locale),
            url: v.link_in(&l.locale, &place.path) + &place.query.for_language(),
            current: l.locale == v.locale,
        };
        let kept = place.query.for_currency();
        let currency = |c: &str| Switch {
            code: c.into(),
            name: c.into(),
            url: format!("{kept}{}currency={c}", if kept.is_empty() { "?" } else { "&" }),
            current: c == v.currency.code(),
        };
        View {
            locale: &v.locale,
            direction: rc_theme::direction(&v.locale),
            store: Store { name: &v.front.name, url: v.link("") },
            head,
            menu: &tree.menu,
            menus: &tree.menus,
            blocks,
            draft,
            trial,
            crumbs: &tree.crumbs,
            languages: more_than_one(v.front.languages.iter().map(language).collect()),
            currencies: more_than_one(codes().map(currency).collect()),
            ambiguous_currencies: rc_theme::same_sign(codes()),
            preview: v.front.status != "live",
            compare: v.link(storefront::COMPARE),
            cart: CartSign { url: v.link(storefront::CART), items },
            search: Search { url: v.link(storefront::SEARCH), text: &place.query.words },
            page,
        }
    }
}

/// A page with a list of products: a category or what has been found.
#[derive(Serialize)]
pub struct Listing<'a, P: Serialize> {
    #[serde(flatten)]
    page: &'a P,
    children: &'a [Tile],
    sorts: Vec<Switch>,
    pages: Vec<PageLink>,
    previous: Option<String>,
    next: Option<String>,
    /// Filters that have been chosen, with links that take them away.
    chips: Vec<Chip<'a>>,
    /// Takes away all of them.
    clear: Option<String>,
    /// What a form with filters has to send besides them.
    kept: Vec<Hidden<'a>>,
}
/// `null` stands for a gap: 1 … 5 6 7 … 40.
#[derive(Debug, PartialEq, Serialize)]
pub struct PageLink {
    pub number: Option<i64>,
    pub url: String,
    pub current: bool,
}
#[derive(Serialize)]
struct Chip<'a> {
    #[serde(flatten)]
    picked: &'a Picked,
    url: String,
}
#[derive(Serialize)]
struct Hidden<'a> {
    name: &'static str,
    value: &'a str,
}

/// Where the list lives, and what has been asked for.
pub struct Address<'a> {
    pub url: &'a str,
    pub words: &'a str,
    pub picked: &'a [Picked],
    pub sort: SortBy,
}
impl Address<'_> {
    /// `keep` says which of the filters stay.
    fn link(&self, keep: impl Fn(&Picked) -> bool, sort: SortBy, page: i64) -> String {
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        if !self.words.is_empty() {
            q.append_pair("q", self.words);
        }
        for p in self.picked.iter().filter(|p| keep(p)) {
            q.append_pair(&p.key, &p.value);
        }
        if sort != SortBy::default() {
            q.append_pair("sort", sort.key());
        }
        if page > 1 {
            q.append_pair("page", &page.to_string());
        }
        let query = q.finish();
        if query.is_empty() { self.url.into() } else { format!("{}?{query}", self.url) }
    }
}

impl<'a, P: Serialize> Listing<'a, P> {
    pub fn new(page: &'a P, shelf: &'a Shelf, children: &'a [Tile], sorts: &[SortBy], at: Address<'a>) -> Self {
        let (now, last) = (shelf.paging.page, shelf.paging.pages);
        let to = |number: i64| at.link(|_| true, at.sort, number);
        let sort = |s: SortBy| Switch { code: s.key().into(), name: s.key().into(), url: at.link(|_| true, s, 1), current: s == at.sort };
        let chip = |p: &'a Picked| Chip { picked: p, url: at.link(|other| !std::ptr::eq(p, other), at.sort, 1) };
        let hidden = [("q", at.words), ("sort", at.sort.key())];
        Listing {
            page,
            children,
            sorts: sorts.iter().copied().map(sort).collect(),
            pages: numbers(now, last)
                .into_iter()
                .map(|n| PageLink { number: n, url: n.map(to).unwrap_or_default(), current: n == Some(now) })
                .collect(),
            previous: (now > 1).then(|| to(now - 1)),
            next: (now < last).then(|| to(now + 1)),
            chips: at.picked.iter().map(chip).collect(),
            clear: (!at.picked.is_empty()).then(|| at.link(|_| false, at.sort, 1)),
            kept: hidden.into_iter().filter(|h| !h.1.is_empty()).map(|(name, value)| Hidden { name, value }).collect(),
        }
    }
}
/// The best few, while the visitor is still typing.
#[derive(Serialize)]
pub struct Suggestions<'a> {
    #[serde(flatten)]
    found: &'a Suggested,
    /// Where all of them are.
    all: String,
}
impl<'a> Suggestions<'a> {
    pub fn new(found: &'a Suggested) -> Self {
        let at = Address { url: &found.url, words: &found.text, picked: &[], sort: SortBy::default() };
        Suggestions { found, all: at.link(|_| true, SortBy::default(), 1) }
    }
}
/// The first, the last and those around the current one.
fn numbers(now: i64, last: i64) -> Vec<Option<i64>> {
    if last < 2 {
        return vec![];
    }
    let mut out: Vec<Option<i64>> = Vec::new();
    for n in 1..=last {
        // A gap of one page is not worth a gap.
        let near = (n - now).abs() <= 1 || n == 1 || n == last || (n == 2 && now == 4) || (n == last - 1 && now == last - 3);
        match out.last() {
            _ if near => out.push(Some(n)),
            Some(Some(_)) => out.push(None),
            _ => {}
        }
    }
    out
}

#[derive(Serialize)]
pub struct Gone<'a> {
    /// Where something similar may be.
    pub instead: Option<&'a Crumb>,
}
#[derive(Serialize)]
pub struct Closed<'a> {
    locale: &'a str,
    direction: &'static str,
    store: Store<'a>,
    head: Head,
    /// `draft`, `maintenance` or `closed`.
    status: &'a str,
}
impl<'a> Closed<'a> {
    pub fn new(v: &'a Visit, head: Head) -> Self {
        let store = Store { name: &v.front.name, url: v.link("") };
        Closed { locale: &v.locale, direction: rc_theme::direction(&v.locale), store, head, status: &v.front.status }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_shortened() {
        let n = |now, last| numbers(now, last).iter().map(|n| n.map_or("…".into(), |n| n.to_string())).collect::<Vec<_>>().join(" ");
        assert_eq!(n(1, 1), "");
        assert_eq!(n(1, 3), "1 2 3");
        assert_eq!(n(1, 40), "1 2 … 40");
        assert_eq!(n(4, 40), "1 2 3 4 5 … 40", "no gap for one page");
        assert_eq!(n(20, 40), "1 … 19 20 21 … 40");
        assert_eq!(n(37, 40), "1 … 36 37 38 39 40");
    }
}
