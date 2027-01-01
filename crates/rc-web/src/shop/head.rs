//! What search engines and social networks read: titles, the one right address, other languages, structured data.

use rc_app::storefront::{
    Availability, BrandPage, BrandsPage, CategoryPage, Look, Picture, Price, PriceTag, ProductPage, SortBy, TextPage, Visit,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;

/// Where the store lives.
pub struct Site {
    /// `https://shop.example.com`, without a slash at the end.
    pub origin: String,
}
impl Site {
    /// All stores stand behind one proxy, so the scheme and the port are the same for all of them.
    pub fn new(public: &Url, domain: Option<&str>) -> Self {
        let origin = match domain {
            Some(d) => format!("{}://{d}{}", public.scheme(), public.port().map(|p| format!(":{p}")).unwrap_or_default()),
            None => public.origin().ascii_serialization(),
        };
        Site { origin }
    }
    pub fn full(&self, link: &str) -> String {
        format!("{}{link}", self.origin)
    }
    fn picture(&self, p: &Picture) -> String {
        self.full(&format!("/files/{}?w=960", p.id))
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Head {
    pub title: String,
    pub description: String,
    /// The one right address of this page. `null` for pages that should not be found.
    pub canonical: Option<String>,
    pub languages: Vec<Translation>,
    pub noindex: bool,
    pub picture: Option<String>,
    /// JSON-LD.
    pub structured: Option<Value>,
}
#[derive(Debug, Serialize)]
pub struct Translation {
    pub locale: String,
    pub url: String,
}

fn or<'a>(first: &'a str, second: &'a str) -> &'a str {
    if first.is_empty() { second } else { first }
}
/// `Чорна футболка — My shop`, unless the owner has written the whole title.
fn title(v: &Visit, meta: &str, name: &str) -> String {
    match (meta, name) {
        ("", name) => format!("{name} — {}", v.front.name),
        (meta, _) => meta.into(),
    }
}
/// A page that is shown in another language for want of a translation is the same page as the original.
fn canonical<'a>(v: &Visit, url: &'a str, languages: &'a BTreeMap<String, String>) -> &'a str {
    let best = languages.get(&v.locale).or_else(|| languages.get(v.default_locale())).or_else(|| languages.values().next());
    best.map_or(url, String::as_str)
}
fn translations(v: &Visit, site: &Site, languages: &BTreeMap<String, String>) -> Vec<Translation> {
    if languages.len() < 2 {
        return vec![];
    }
    let one = |locale: &str, url: &str| Translation { locale: locale.into(), url: site.full(url) };
    let default = languages.get(v.default_locale()).map(|url| one("x-default", url));
    languages.iter().map(|(l, url)| one(l, url)).chain(default).collect()
}
fn crumbs(v: &Visit, site: &Site, all: &[rc_app::storefront::Crumb]) -> Value {
    let first = (v.front.name.clone(), site.full(&v.link("")));
    let all = std::iter::once(first).chain(all.iter().map(|c| (c.name.clone(), site.full(&c.url)))).enumerate();
    let items: Vec<Value> =
        all.map(|(n, (name, url))| json!({ "@type": "ListItem", "position": n + 1, "name": name, "item": url })).collect();
    json!({ "@type": "BreadcrumbList", "itemListElement": items })
}
fn graph(all: Vec<Value>) -> Option<Value> {
    Some(json!({ "@context": "https://schema.org", "@graph": all }))
}

/// For pages that have nothing to be found by. Templates give them titles.
pub fn plain(v: &Visit) -> Head {
    Head { title: v.front.name.clone(), noindex: true, ..Default::default() }
}

pub fn home(v: &Visit, site: &Site) -> Head {
    let links = v.front.languages.iter().map(|l| (l.locale.clone(), v.link_in(&l.locale, ""))).collect();
    let url = site.full(&v.link(""));
    Head {
        title: v.front.name.clone(),
        languages: translations(v, site, &links),
        structured: graph(vec![
            json!({ "@type": "WebSite", "name": v.front.name, "url": url }),
            json!({ "@type": "Organization", "name": v.front.name, "url": site.full("/") }),
        ]),
        canonical: Some(url),
        ..Default::default()
    }
}

/// A page with a list of products. With filters it is a part of the same page, and there are millions of such parts.
fn listing(v: &Visit, site: &Site, url: &str, languages: &BTreeMap<String, String>, look: &Look) -> Head {
    let filtered = !look.wanted.is_empty();
    let number = look.page;
    let page = if number > 1 && !filtered { format!("?page={number}") } else { String::new() };
    Head {
        canonical: Some(site.full(canonical(v, url, languages)) + &page),
        languages: if number > 1 || filtered { vec![] } else { translations(v, site, languages) },
        // The same products in another order are not another page.
        noindex: filtered || look.sort != SortBy::default(),
        ..Default::default()
    }
}
pub fn category(v: &Visit, site: &Site, p: &CategoryPage, look: &Look) -> Head {
    Head {
        title: title(v, &p.meta_title, &p.name),
        description: p.meta_description.clone(),
        picture: p.picture.as_ref().map(|x| site.picture(x)),
        structured: graph(vec![crumbs(v, site, &p.tree.crumbs)]),
        ..listing(v, site, &p.url, &p.languages, look)
    }
}
pub fn brand(v: &Visit, site: &Site, p: &BrandPage, look: &Look) -> Head {
    let head = listing(v, site, &p.url, &p.languages, look);
    Head {
        title: title(v, &p.meta_title, &p.name),
        description: p.meta_description.clone(),
        picture: p.picture.as_ref().map(|x| site.picture(x)),
        // The address of a brand stays when there is nothing to sell, but nobody has to come to an empty shelf.
        noindex: head.noindex || (p.shelf.paging.total == 0 && p.description_html.is_empty()),
        ..head
    }
}
/// The theme gives it a title.
pub fn brands(v: &Visit, site: &Site, p: &BrandsPage) -> Head {
    Head {
        title: v.front.name.clone(),
        canonical: Some(site.full(&p.url)),
        languages: translations(v, site, &p.languages),
        noindex: p.total == 0,
        ..Default::default()
    }
}

pub fn text_page(v: &Visit, site: &Site, p: &TextPage) -> Head {
    Head {
        title: title(v, &p.meta_title, &p.name),
        description: p.meta_description.clone(),
        canonical: Some(site.full(canonical(v, &p.url, &p.languages))),
        languages: translations(v, site, &p.languages),
        noindex: p.draft,
        ..Default::default()
    }
}

/// Anybody can make any number of such pages, with any words in the title.
pub fn results(v: &Visit, text: &str) -> Head {
    Head { title: if text.is_empty() { v.front.name.clone() } else { title(v, "", text) }, ..plain(v) }
}

pub fn product(v: &Visit, site: &Site, p: &ProductPage) -> Head {
    let url = site.full(canonical(v, &p.url, &p.languages));
    Head {
        title: title(v, &p.meta_title, &p.name),
        description: or(&p.meta_description, &p.summary).into(),
        languages: translations(v, site, &p.languages),
        noindex: p.hidden.is_some(),
        picture: p.pictures.first().map(|x| site.picture(x)),
        structured: graph(vec![thing(site, p, &url), crumbs(v, site, p.crumbs())]),
        canonical: Some(url),
    }
}
fn thing(site: &Site, p: &ProductPage, url: &str) -> Value {
    let mut t = json!({ "@type": "Product", "name": p.name, "url": url });
    let mut set = |key: &str, value: Option<Value>| {
        if let (Some(o), Some(v)) = (t.as_object_mut(), value) {
            o.insert(key.into(), v);
        }
    };
    set("description", Some(or(&p.meta_description, &p.summary)).filter(|d| !d.is_empty()).map(Into::into));
    set("brand", p.brand.as_ref().map(|b| json!({ "@type": "Brand", "name": b.name })));
    set("image", Some(p.pictures.iter().take(10).map(|x| site.picture(x)).collect::<Vec<_>>()).filter(|a| !a.is_empty()).map(Into::into));
    if let Some(c) = &p.chosen {
        set("sku", Some(c.sku.clone().into()));
        let code = |kind: &str| c.codes.get(kind).cloned();
        let gtin = ["gtin", "ean", "upc", "jan"].into_iter().find_map(code);
        set("gtin", gtin.filter(|g| matches!(g.len(), 8 | 12..=14) && g.bytes().all(|b| b.is_ascii_digit())).map(Into::into));
        set("mpn", code("mpn").map(Into::into));
    }
    set("offers", p.price.as_ref().map(|t| offers(t, p, url)));
    t
}
/// Search engines show it next to the link, and punish for promising what is not there.
fn availability(p: &ProductPage, of_all: bool) -> &'static str {
    match p.chosen.as_ref().map(|c| c.stock) {
        // This one has run out, others have not.
        Some(Availability::Out) if of_all && !p.sold_out => "https://schema.org/InStock",
        Some(Availability::In) => "https://schema.org/InStock",
        Some(Availability::Few { .. }) => "https://schema.org/LimitedAvailability",
        Some(Availability::Order) => "https://schema.org/BackOrder",
        Some(Availability::Out) | None => "https://schema.org/OutOfStock",
    }
}
fn offers(t: &PriceTag, p: &ProductPage, url: &str) -> Value {
    let text = |p: &Price| p.text();
    match &t.up_to {
        None => {
            json!({ "@type": "Offer", "url": url, "price": text(&t.price), "priceCurrency": t.price.currency(), "availability": availability(p, false) })
        }
        Some(max) => json!({
            "@type": "AggregateOffer", "url": url, "lowPrice": text(&t.price), "highPrice": text(max),
            "priceCurrency": t.price.currency(), "offerCount": p.variants, "availability": availability(p, true),
        }),
    }
}
