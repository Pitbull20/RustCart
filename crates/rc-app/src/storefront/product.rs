//! The page of a product. A variant is chosen by its SKU in the address, so everything works by plain links.

use super::card::{Card, Picture, cards};
use super::cart::Amount;
use super::filter::Chosen as Filtered;
use super::price::{Amounts, PriceTag};
use super::{Crumb, Said, Tree, Visit};
use crate::catalog::product::Relation;
use crate::catalog::read_labels;
use crate::error::Result;
use crate::exec::App;
use rc_domain::quantity::Limits;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct ProductPage {
    pub id: Uuid,
    pub name: String,
    /// The language of all texts, if it is not the one of the page.
    pub lang: Option<String>,
    pub summary: String,
    /// Safe to be shown as it is: scripts have been removed when it was written.
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
    pub brand: Option<BrandLink>,
    /// Only people who work here can see it: `draft`, `archived`, or `active` outside its dates.
    pub hidden: Option<String>,
    /// No variant has enough to be ordered.
    pub sold_out: bool,
    pub pictures: Vec<Picture>,
    pub videos: Vec<Uuid>,
    pub choices: Vec<Choice>,
    /// `null` if all variants are hidden.
    pub chosen: Option<Chosen>,
    /// From the cheapest variant to the dearest one.
    pub price: Option<PriceTag>,
    /// `true` or `false` says that prices have the tax inside or not, `null` that there is no tax.
    pub tax_included: Option<bool>,
    pub attributes: Vec<AttributeLine>,
    /// Words to look for something similar by.
    pub tags: Vec<Tag>,
    /// What the owner offers together with it, and only what can be bought now.
    pub accessories: Vec<Card>,
    pub related: Vec<Card>,
    /// Where to put it next to others.
    pub compare: String,
    /// Where it lives in this language.
    pub url: String,
    /// The same page in languages that it is translated into.
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub variants: usize,
    #[serde(skip)]
    pub tree: Tree,
}
#[derive(Debug, Serialize)]
pub struct BrandLink {
    pub name: String,
    pub url: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Tag {
    pub text: String,
    pub lang: Option<String>,
    /// The search for it.
    pub url: String,
}
/// An option: colour, size.
#[derive(Debug, Serialize)]
pub struct Choice {
    pub name: Said,
    /// `buttons`, `select`, `swatch` or `image`.
    pub display: String,
    /// The name of the chosen value.
    pub chosen: Said,
    pub values: Vec<ChoiceValue>,
}
#[derive(Debug, Serialize)]
pub struct ChoiceValue {
    pub name: Said,
    /// `#ff0000`
    pub swatch: Option<String>,
    pub picture: Option<Uuid>,
    /// The nearest variant with this value.
    pub url: String,
    pub chosen: bool,
    /// Together with the other chosen values. Otherwise the link changes them too.
    pub exists: bool,
}
#[derive(Debug, Serialize)]
pub struct Chosen {
    pub id: Uuid,
    pub sku: String,
    pub price: Option<PriceTag>,
    pub stock: Availability,
    /// How many can be put into the cart at once. `null` if it cannot be bought.
    pub buy: Option<Buy>,
    /// `ean`, `mpn`, …
    pub codes: BTreeMap<String, String>,
}
/// What is said about how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Availability {
    /// There are enough, or nobody counts them.
    In,
    Few {
        left: Amount,
    },
    /// There are none, but they can be ordered already.
    Order,
    Out,
}
impl Availability {
    /// `None`: nobody counts.
    fn new(left: Option<Decimal>, backorder: Decimal) -> Self {
        const FEW: Decimal = Decimal::from_parts(5, 0, 0, false, 0);
        match left {
            None => Availability::In,
            Some(n) if n > FEW => Availability::In,
            Some(n) if n > Decimal::ZERO => Availability::Few { left: Amount(n) },
            Some(n) if n.saturating_add(backorder) > Decimal::ZERO => Availability::Order,
            Some(_) => Availability::Out,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Buy {
    pub min: Amount,
    pub step: Amount,
    pub max: Option<Amount>,
}
#[derive(Debug, Serialize)]
pub struct AttributeLine {
    pub name: Said,
    pub unit: String,
    pub values: Vec<AttributeText>,
}
/// Numbers and dates are written in the way of the language by the theme.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum AttributeText {
    Text(Said),
    Number(String),
    Bool(bool),
    Date(String),
}

pub enum Found {
    Page(Box<ProductPage>),
    /// It is not sold any more. What it was is not said: maybe it has never been on sale. The last crumb is where to
    /// look for something similar.
    Gone {
        tree: Tree,
    },
}

/// `staff` lets those who work here look at what is not on sale yet.
pub async fn product(app: &App, v: &Visit, id: Uuid, sku: Option<&str>, staff: bool) -> Result<Option<Found>> {
    let mut db = app.db.acquire().await?;
    let found = sqlx::query!(
        "select p.status, p.tax_class_id, p.min_qty, p.qty_step, p.max_qty, b.name as \"brand?\", t.name, t.locale as \"locale: String\", t.summary, t.description_html, t.meta_title, t.meta_description,
                p.status = 'active' and s.available_from <= $5 and (s.available_until is null or s.available_until > $5) as \"on_sale!\",
                (select jsonb_object_agg(locale, path) from url_canonical a where a.entity_id = p.id and a.store_id = $2) as addresses,
                (select path from url_canonical a where a.entity_id = b.id and a.store_id = $2 limit 1) as brand_address,
                (select jsonb_object_agg(locale, tags) from (select locale, jsonb_agg(tag order by tag collate \"und-x-icu\", tag) as tags
                                                             from product_tag g where g.product_id = p.id group by locale) g) as tags,
                (select jsonb_object_agg(kind, ids) from (
                    select r.kind, jsonb_agg(r.related_id order by r.position, r.related_id) as ids from product_relation r
                    join product o on o.id = r.related_id and o.status = 'active'
                    join product_store d on d.product_id = o.id and d.store_id = $2 and d.available_from <= $5 and (d.available_until is null or d.available_until > $5)
                    where r.product_id = p.id and r.kind in ('related', 'accessory') group by r.kind) r) as relations,
                (select c.path from product_category pc join category_on_show c on c.id = pc.category_id and c.store_id = $2
                 where pc.product_id = p.id order by pc.is_primary desc, cardinality(c.path) desc, c.position, c.id limit 1) as category
         from product p join product_store s on s.product_id = p.id and s.store_id = $2 left join brand b on b.id = p.brand_id
         cross join lateral (select * from product_translation x where x.product_id = p.id
                             order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         where p.id = $1",
        id,
        v.front.id,
        v.locale,
        v.default_locale(),
        v.now
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(p) = found else { return Ok(None) };
    let tree = Tree::load(&mut db, v, p.category.as_deref().unwrap_or_default()).await?;
    if !p.on_sale && !staff {
        return Ok((p.status == "archived").then_some(Found::Gone { tree }));
    }
    let addresses = p.addresses.map(serde_json::from_value).transpose()?.unwrap_or_default();
    let url = v.link(v.best_path(&addresses));
    let variants = variants(&mut db, v, id).await?;
    let wanted = sku.and_then(|s| variants.iter().position(|x| x.sku.to_lowercase() == s.to_lowercase()));
    let limits =
        |x: &Variant| Limits { min: p.min_qty, step: p.qty_step, max: p.max_qty, left: x.left.map(|n| n.saturating_add(x.backorder)) };
    // Without a SKU it is the first one that can be bought: one size that has run out is not the whole product.
    let open = |x: &Variant| x.amount.is_some() && limits(x).fit(p.min_qty).is_some();
    let first = variants.iter().position(open).or((!variants.is_empty()).then_some(0)).map(|n| &variants[n]);
    let now = wanted.map(|n| &variants[n]).or(first);
    // Three pieces of what is sold by six are the same as none.
    let stock = |x: &Variant| limits(x).fit(p.min_qty).map_or(Availability::Out, |_| Availability::new(x.left, x.backorder));
    let (pictures, videos) =
        media(&mut db, v, id, now.filter(|x| wanted.is_some() || x.id != variants[0].id), wanted.is_some(), &variants).await?;
    let amounts = Amounts {
        min: variants.iter().filter_map(|x| x.amount).min(),
        max: variants.iter().filter_map(|x| x.amount).max(),
        old: variants.iter().filter(|x| x.amount.is_some()).min_by_key(|x| x.amount).and_then(|x| x.old),
    };
    let chosen = now.map(|x| {
        let price = v.tag(&Amounts { min: x.amount, max: None, old: x.old }, p.tax_class_id)?;
        let limits = limits(x);
        let max = || limits.fit(Decimal::from(1_000_000)).filter(|_| limits.max.is_some() || limits.left.is_some()).map(Amount);
        // Whoever works here may look at what is not on sale yet, but not buy it.
        let can = p.on_sale && price.is_some() && limits.fit(limits.min).is_some();
        let buy = can.then(|| Buy { min: Amount(limits.min), step: Amount(limits.step), max: max() });
        let stock = stock(x);
        Ok::<_, crate::AppError>(Chosen { id: x.id, sku: x.sku.clone(), price, stock, buy, codes: x.codes.clone() })
    });
    let (accessories, related) = offered(&mut db, v, p.relations).await?;
    Ok(Some(Found::Page(Box::new(ProductPage {
        id,
        name: p.name,
        lang: v.foreign(p.locale),
        summary: p.summary,
        description_html: p.description_html,
        meta_title: p.meta_title,
        meta_description: p.meta_description,
        brand: p.brand.map(|name| BrandLink { name, url: p.brand_address.map(|a| v.link(&a)) }),
        hidden: (!p.on_sale).then_some(p.status),
        pictures,
        videos,
        choices: match (now, first) {
            (Some(now), Some(first)) => choices(&mut db, v, id, &url, &variants, (now, first)).await?,
            _ => vec![],
        },
        sold_out: variants.iter().all(|x| stock(x) == Availability::Out),
        chosen: chosen.transpose()?,
        price: v.tag(&amounts, p.tax_class_id)?,
        tax_included: (!v.percent(p.tax_class_id).is_zero()).then(|| v.wanted == rc_domain::tax::Tax::Included),
        attributes: attributes(&mut db, v, &[id], false).await?.into_iter().map(|a| a.line).collect(),
        tags: p.tags.map(serde_json::from_value).transpose()?.map(|t| tags(v, t)).unwrap_or_default(),
        accessories,
        related,
        compare: format!("{}?p={id}", v.link(super::COMPARE)),
        url,
        languages: v.links(&addresses),
        variants: variants.len(),
        tree,
    }))))
}
impl ProductPage {
    pub fn crumbs(&self) -> &[Crumb] {
        &self.tree.crumbs
    }
}

struct Variant {
    id: Uuid,
    sku: String,
    /// By option.
    values: HashMap<Uuid, Uuid>,
    amount: Option<Decimal>,
    old: Option<Decimal>,
    /// `None`: nobody counts them.
    left: Option<Decimal>,
    backorder: Decimal,
    codes: BTreeMap<String, String>,
}
async fn variants(db: &mut PgConnection, v: &Visit, product: Uuid) -> Result<Vec<Variant>> {
    let rows = sqlx::query!(
        "select w.id, w.sku, p.amount as \"amount?\", p.compare_at as old,
                s.available as \"left?\", coalesce(s.backorder, 0) as \"backorder!\",
                (select jsonb_object_agg(option_type_id, option_value_id) from variant_option_value o where o.variant_id = w.id) as values,
                (select jsonb_object_agg(kind, value) from variant_code c where c.variant_id = w.id) as codes
         from variant w left join price p on p.variant_id = w.id and p.price_list_id = $2 and p.min_qty = 1
         left join lateral variant_stock(w.id) s on true
         where w.product_id = $1 and w.status = 'active' order by w.position, w.id",
        product,
        v.list
    );
    rows.fetch_all(db)
        .await?
        .into_iter()
        .map(|r| {
            Ok(Variant {
                id: r.id,
                sku: r.sku,
                values: r.values.map(serde_json::from_value).transpose()?.unwrap_or_default(),
                amount: r.amount,
                old: r.old,
                left: r.left,
                backorder: r.backorder,
                codes: r.codes.map(serde_json::from_value).transpose()?.unwrap_or_default(),
            })
        })
        .collect()
}

async fn choices(
    db: &mut PgConnection,
    v: &Visit,
    product: Uuid,
    url: &str,
    all: &[Variant],
    (now, first): (&Variant, &Variant),
) -> Result<Vec<Choice>> {
    let used: Vec<Uuid> = all.iter().flat_map(|x| x.values.values().copied()).collect();
    let rows = sqlx::query!(
        "select t.id as option, t.label as option_label, t.display, x.id, x.label, x.swatch, x.media_id
         from product_option o join option_type t on t.id = o.option_type_id join option_value x on x.option_type_id = t.id and x.id = any($2)
         where o.product_id = $1 order by o.position, t.id, x.position, x.id",
        product,
        &used
    )
    .fetch_all(db)
    .await?;
    let mut out: Vec<Choice> = Vec::new();
    let mut last = None;
    for r in rows {
        if last.replace(r.option) != Some(r.option) {
            out.push(Choice { name: v.pick(&read_labels(r.option_label)), display: r.display, chosen: Said::default(), values: vec![] });
        }
        // How many of the other chosen values it keeps. The first of the best is the one that the owner has put higher.
        let kept = |x: &&Variant| now.values.iter().filter(|(o, value)| **o != r.option && x.values.get(*o) == Some(*value)).count();
        let nearest = all.iter().filter(|x| x.values.get(&r.option) == Some(&r.id)).rev().max_by_key(kept);
        let (Some(choice), Some(nearest)) = (out.last_mut(), nearest) else { continue };
        let name = v.pick(&read_labels(r.label));
        let chosen = now.values.get(&r.option) == Some(&r.id);
        if chosen {
            choice.chosen.clone_from(&name);
        }
        // The first variant is what the page shows without any SKU.
        let query = if first.id == nearest.id { String::new() } else { format!("?sku={}", in_query(&nearest.sku)) };
        choice.values.push(ChoiceValue {
            name,
            swatch: r.swatch,
            picture: r.media_id,
            url: format!("{url}{query}"),
            chosen,
            exists: kept(&nearest) + 1 >= now.values.len(),
        });
    }
    Ok(out)
}
pub(super) fn in_query(text: &str) -> String {
    super::visit::encode(text).replace('/', "%2F")
}

/// With a chosen variant: its own pictures first, then the common ones. Without it: everything.
async fn media(
    db: &mut PgConnection,
    v: &Visit,
    product: Uuid,
    chosen: Option<&Variant>,
    only: bool,
    all: &[Variant],
) -> Result<(Vec<Picture>, Vec<Uuid>)> {
    let rows = sqlx::query!(
        "select m.id, m.kind, m.width, m.height, coalesce(m.alt->>$2::text, '') as \"alt!\",
                array(select variant_id from variant_media x where x.product_id = $1 and x.media_id = m.id) as \"of!\"
         from product_media p join media m on m.id = p.media_id where p.product_id = $1 order by p.position, m.id",
        product,
        v.locale
    )
    .fetch_all(db)
    .await?;
    let (mut own, mut common, mut videos) = (vec![], vec![], vec![]);
    for r in rows {
        // Of variants that are hidden, and of nothing else: it is hidden together with them.
        if !r.of.is_empty() && !all.iter().any(|x| r.of.contains(&x.id)) {
            continue;
        }
        let picture = Picture { id: r.id, width: r.width, height: r.height, alt: r.alt };
        match chosen {
            _ if r.kind == "video" => videos.push(r.id),
            Some(c) if r.of.contains(&c.id) => own.push(picture),
            Some(_) if only && !r.of.is_empty() => {}
            _ => common.push(picture),
        }
    }
    own.append(&mut common);
    Ok((own, videos))
}

/// At most so many of each kind.
const OFFERED: usize = 12;
/// Accessories and similar things, read together.
async fn offered(db: &mut PgConnection, v: &Visit, relations: Option<serde_json::Value>) -> Result<(Vec<Card>, Vec<Card>)> {
    let mut all: HashMap<String, Vec<Uuid>> = relations.map(serde_json::from_value).transpose()?.unwrap_or_default();
    let mut take = |kind: Relation| all.remove(kind.key()).unwrap_or_default().into_iter().take(OFFERED).collect::<Vec<_>>();
    let (accessories, related) = (take(Relation::Accessory), take(Relation::Related));
    let ids: Vec<Uuid> = accessories.iter().chain(&related).copied().collect();
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let mut shown = cards(db, v, &ids, &Filtered::default()).await?;
    let rest = shown.split_off(accessories.len().min(shown.len()));
    Ok((shown, rest))
}
/// In the language of the visitor, or in the main one: a mixture of languages would look like a mistake.
fn tags(v: &Visit, mut all: BTreeMap<String, Vec<String>>) -> Vec<Tag> {
    let found = all.remove_entry(&v.locale).or_else(|| all.remove_entry(v.default_locale()));
    let Some((locale, tags)) = found else { return vec![] };
    let lang = v.foreign(locale);
    let tag = |text: String| Tag { url: format!("{}?q={}", v.link(super::SEARCH), in_query(&text)), lang: lang.clone(), text };
    tags.into_iter().map(tag).collect()
}

/// An attribute of one of several products.
pub(super) struct Of {
    pub product: Uuid,
    /// The attribute itself.
    pub id: Uuid,
    pub line: AttributeLine,
}
/// Attributes go in their order, and values of one attribute for all products stand together.
pub(super) async fn attributes(db: &mut PgConnection, v: &Visit, products: &[Uuid], comparable: bool) -> Result<Vec<Of>> {
    let rows = sqlx::query!(
        "select p.product_id, a.id, a.label, a.unit, trim_scale(p.value_number)::text as number, p.value_bool as flag, p.value_date::text as date, c.label as \"choice?\", x.texts as \"texts?\"
         from product_attribute p join attribute a on a.id = p.attribute_id left join attribute_choice c on c.id = p.choice_id
         left join lateral (select jsonb_object_agg(q.locale, q.value_text) as texts, min(q.locale::text) as first from product_attribute q
                            where q.product_id = p.product_id and q.attribute_id = p.attribute_id and q.value_text is not null) x on p.value_text is not null
         where p.product_id = any($1) and (a.comparable or not $2) and (p.value_text is null or p.locale = x.first)
         order by a.position, a.id, p.product_id, c.position, c.id",
        products,
        comparable
    )
    .fetch_all(db)
    .await?;
    let mut out: Vec<Of> = Vec::new();
    let mut last = None;
    for r in rows {
        if last.replace((r.id, r.product_id)) != Some((r.id, r.product_id)) {
            let line = AttributeLine { name: v.pick(&read_labels(r.label)), unit: r.unit, values: vec![] };
            out.push(Of { product: r.product_id, id: r.id, line });
        }
        let value = match (r.number, r.flag, r.date, r.choice, r.texts) {
            (Some(n), ..) => AttributeText::Number(n),
            (_, Some(b), ..) => AttributeText::Bool(b),
            (_, _, Some(d), ..) => AttributeText::Date(d),
            (.., Some(c), _) => AttributeText::Text(v.pick(&read_labels(c))),
            (.., Some(t)) => AttributeText::Text(v.pick(&read_labels(t))),
            _ => continue,
        };
        if let Some(a) = out.last_mut() {
            a.line.values.push(value);
        }
    }
    Ok(out)
}
