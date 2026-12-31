//! What every template gets besides the page itself. Names here are a contract with themes.

use super::head::Head;
use super::place::Place;
use rc_app::storefront::{CategoryPage, Crumb, MenuItem, SortBy, Tree, Visit};
use serde::Serialize;

#[derive(Serialize)]
pub struct View<'a, P: Serialize> {
    pub locale: &'a str,
    /// `ltr` or `rtl`.
    pub direction: &'static str,
    pub store: Store<'a>,
    pub head: Head,
    pub menu: &'a [MenuItem],
    pub crumbs: &'a [Crumb],
    /// Empty if there is nothing to choose from.
    pub languages: Vec<Switch>,
    pub currencies: Vec<Switch>,
    /// Two currencies of the store have one sign, so prices are written with codes.
    pub ambiguous_currencies: bool,
    /// The store is not open yet, and only people who work here see it.
    pub preview: bool,
    pub page: &'a P,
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
    pub fn new(v: &'a Visit, place: &Place, tree: &'a Tree, head: Head, preview: bool, page: &'a P) -> Self {
        let codes = || v.front.currencies.iter().map(|c| c.code.as_str());
        let more_than_one = |all: Vec<Switch>| if all.len() > 1 { all } else { vec![] };
        // The address may differ in another language, and the page itself knows the way: it answers with a redirect.
        let language = |l: &rc_app::storefront::Language| Switch {
            code: l.locale.clone(),
            name: rc_theme::language_name(&l.locale),
            url: v.link_in(&l.locale, &place.path),
            current: l.locale == v.locale,
        };
        let currency = |c: &str| Switch {
            code: c.into(),
            name: c.into(),
            url: format!("?{}currency={c}", place.query.kept()),
            current: c == v.currency.code(),
        };
        View {
            locale: &v.locale,
            direction: rc_theme::direction(&v.locale),
            store: Store { name: &v.front.name, url: v.link("") },
            head,
            menu: &tree.menu,
            crumbs: &tree.crumbs,
            languages: more_than_one(v.front.languages.iter().map(language).collect()),
            currencies: more_than_one(codes().map(currency).collect()),
            ambiguous_currencies: rc_theme::same_sign(codes()),
            preview,
            page,
        }
    }
}

#[derive(Serialize)]
pub struct Listing<'a> {
    #[serde(flatten)]
    category: &'a CategoryPage,
    children: &'a [rc_app::storefront::Tile],
    sorts: Vec<Switch>,
    pages: Vec<PageLink>,
    previous: Option<String>,
    next: Option<String>,
}
/// `null` stands for a gap: 1 … 5 6 7 … 40.
#[derive(Debug, PartialEq, Serialize)]
pub struct PageLink {
    pub number: Option<i64>,
    pub url: String,
    pub current: bool,
}
impl<'a> Listing<'a> {
    pub fn new(p: &'a CategoryPage, sort: SortBy) -> Self {
        let url = |sort: SortBy, number: i64| {
            let sort = Some(sort.key()).filter(|k| !k.is_empty()).map(|k| format!("sort={k}"));
            let number = (number > 1).then(|| format!("page={number}"));
            let query = [sort, number].into_iter().flatten().collect::<Vec<_>>().join("&");
            if query.is_empty() { p.url.clone() } else { format!("{}?{query}", p.url) }
        };
        let (now, last) = (p.paging.page, p.paging.pages);
        Listing {
            category: p,
            children: &p.tree.children,
            sorts: SortBy::ALL
                .into_iter()
                .map(|s| Switch { code: s.key().into(), name: s.key().into(), url: url(s, 1), current: s == sort })
                .collect(),
            pages: numbers(now, last)
                .into_iter()
                .map(|n| PageLink { number: n, url: n.map(|n| url(sort, n)).unwrap_or_default(), current: n == Some(now) })
                .collect(),
            previous: (now > 1).then(|| url(sort, now - 1)),
            next: (now < last).then(|| url(sort, now + 1)),
        }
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
