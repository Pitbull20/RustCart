//! The cart as the customer sees it: every price is counted now, and every trouble is told.

use super::card::Picture;
use super::price::Price;
use super::product::in_query;
use super::{Said, Tree, Visit};
use crate::auth::token_hash;
use crate::cart;
use crate::catalog::Labels;
use crate::error::{AppError, Result};
use crate::exec::App;
use crate::promotion::{self, CodeTrouble};
use rc_domain::quantity::Limits;
use rc_domain::quote::promotion::Refusal;
use rc_domain::quote::{self, Line, Quote, TaxPart};
use rc_domain::tax::Tax;
use rc_kernel::{Money, Quantity, Rounding, UnitPrice};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub const PATH: &str = "cart";

#[derive(Debug, Serialize)]
pub struct CartPage {
    pub lines: Vec<CartLine>,
    /// Codes that have been typed, also those that give nothing now.
    pub codes: Vec<CartCode>,
    /// Every discount on the whole cart, and those on certain goods.
    pub discounts: Vec<Discount>,
    /// Discounts that are near: a little more, and they work.
    pub hints: Vec<Hint>,
    /// Of all goods before discounts. Like all prices here, with the tax or without it, as the store shows them.
    pub full: Price,
    pub discount: Price,
    /// What is to be paid, with taxes, without delivery.
    pub total: Price,
    /// `true`: taxes are already in the prices. `null`: there are none.
    pub tax_included: Option<bool>,
    pub taxes: Vec<TaxLine>,
    /// Everything in it can be bought as it is.
    pub ready: bool,
    /// How many things there are, for the sign next to the cart.
    pub items: i64,
    /// Changes together with the cart.
    pub version: i32,
    #[serde(skip)]
    pub tree: Tree,
}
#[derive(Debug, Serialize)]
pub struct CartLine {
    pub id: Uuid,
    pub product: Uuid,
    pub variant: Uuid,
    pub name: String,
    /// The language of the name, if it is not the one of the page.
    pub lang: Option<String>,
    /// `null` if it is not on sale any more.
    pub url: Option<String>,
    pub sku: String,
    pub picture: Option<Picture>,
    pub options: Vec<OptionLine>,
    pub qty: Amount,
    pub min: Amount,
    pub step: Amount,
    /// The most that can be bought, if there is a limit.
    pub max: Option<Amount>,
    /// Of one. All three are `null` if it cannot be bought.
    pub price: Option<Price>,
    /// Of all before discounts.
    pub full: Option<Price>,
    /// And after them.
    pub total: Option<Price>,
    pub trouble: Option<Trouble>,
}
#[derive(Debug, Serialize)]
pub struct OptionLine {
    pub name: Said,
    pub value: Said,
}
/// `2`, `0.5`: without zeros that say nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Amount(pub Decimal);
impl Serialize for Amount {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0.normalize())
    }
}
/// Why a line cannot be bought as it is.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trouble {
    /// It is not sold any more, or not in this currency.
    Gone,
    Out,
    Few {
        left: Amount,
    },
    /// The owner has changed the rules since then: only by six.
    Quantity {
        nearest: Amount,
    },
}
#[derive(Debug, Serialize)]
pub struct CartCode {
    pub code: String,
    pub label: Option<Said>,
    /// What it takes off. `null` if nothing, and then there is a reason.
    pub amount: Option<Price>,
    pub why: Option<Why>,
}
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Why {
    Basket(Told),
    Code { why: CodeTrouble },
}
/// `Refusal` with amounts as they are shown.
#[derive(Debug, PartialEq, Serialize)]
pub struct Told {
    pub why: &'static str,
    pub money: Option<Price>,
    pub qty: Option<Amount>,
}
#[derive(Debug, Serialize)]
pub struct Discount {
    pub label: Said,
    pub code: Option<String>,
    pub amount: Price,
}
#[derive(Debug, Serialize)]
pub struct Hint {
    pub label: Said,
    /// Buy for so much more.
    pub left: Price,
}
#[derive(Debug, Serialize)]
pub struct TaxLine {
    pub name: String,
    pub percent: String,
    pub amount: Price,
}

struct Row {
    line: CartLine,
    class: Uuid,
    brand: Option<Uuid>,
    categories: Vec<Uuid>,
    unit: Option<Price>,
}
#[derive(Deserialize)]
struct OptionRow {
    name: Labels,
    value: Labels,
}

/// An empty cart is a page too. A token that is not known is the same as none.
pub async fn cart(app: &App, v: &Visit, token: Option<&str>) -> Result<CartPage> {
    let mut db = app.db.acquire().await?;
    let found = match token {
        Some(t) => {
            sqlx::query!("select id, codes, version from cart where token_hash = $1 and store_id = $2", &token_hash(t)[..], v.front.id)
                .fetch_optional(&mut *db)
                .await?
        }
        None => None,
    };
    let (rows, codes, version, items) = match found {
        Some(c) => (rows(&mut db, v, c.id).await?, c.codes, c.version, cart::items(&mut db, c.id).await?),
        None => (vec![], vec![], 0, 0),
    };
    let promotions = if rows.is_empty() {
        promotion::Found { rules: vec![], labels: BTreeMap::new(), troubles: vec![] }
    } else {
        promotion::find(&mut db, v.front.id, &codes, v.now).await?
    };
    let taxes = taxes(&mut db, v, &rows).await?;
    let counted = count(v, &rows, &promotions, &taxes)?;
    let mut lines: Vec<CartLine> = Vec::with_capacity(rows.len());
    for r in rows {
        let of = counted.lines.iter().find(|l| l.id == r.line.id);
        let (full, total) = (of.map(|l| v.money(l.full)).transpose()?, of.map(|l| v.money(l.left)).transpose()?);
        lines.push(CartLine { price: r.unit, full, total, ..r.line });
    }
    let label = |id: &Uuid| promotions.labels.get(id).map(|l| v.pick(l)).unwrap_or_default();
    let discounts = counted
        .applied
        .iter()
        .map(|a| Ok(Discount { label: label(&a.promotion), code: a.code.clone(), amount: v.money(a.amount)? }))
        .collect::<Result<_>>()?;
    let mut hints = Vec::new();
    for r in counted.refused.iter().filter(|r| r.code.is_none()) {
        if let Refusal::MinTotal { left } = r.why {
            hints.push(Hint { label: label(&r.promotion), left: v.money(left)? });
        }
    }
    let codes = codes.into_iter().map(|code| typed(v, code, &promotions, &counted)).collect::<Result<_>>()?;
    let taxed = taxes.values().flatten().any(|t| !t.part.percent.is_zero());
    Ok(CartPage {
        ready: !lines.is_empty() && lines.iter().all(|l| l.trouble.is_none()),
        codes,
        discounts,
        hints,
        full: v.money(counted.full)?,
        discount: v.money(counted.discount)?,
        total: v.money(counted.gross)?,
        tax_included: taxed.then_some(v.wanted == Tax::Included),
        taxes: counted
            .taxes
            .iter()
            .map(|t| {
                let name = taxes.values().flatten().find(|x| x.part.id == t.id).map(|x| x.name.clone()).unwrap_or_default();
                Ok(TaxLine { name, percent: t.percent.normalize().to_string(), amount: v.money(t.amount)? })
            })
            .collect::<Result<_>>()?,
        lines,
        items,
        version,
        tree: Tree::load(&mut db, v, &[]).await?,
    })
}
fn typed(v: &Visit, code: String, promotions: &promotion::Found, q: &Quote) -> Result<CartCode> {
    if let Some((_, why)) = promotions.troubles.iter().find(|t| t.0 == code) {
        return Ok(CartCode { code, label: None, amount: None, why: Some(Why::Code { why: *why }) });
    }
    let name = |id: &Uuid| promotions.labels.get(id).map(|l| v.pick(l));
    let of = |c: &Option<String>| c.as_ref() == Some(&code);
    if let Some(a) = q.applied.iter().find(|a| of(&a.code)) {
        return Ok(CartCode { label: name(&a.promotion), amount: Some(v.money(a.amount)?), why: None, code });
    }
    let refused = q.refused.iter().find(|r| of(&r.code));
    let told = match refused.map(|r| &r.why) {
        Some(Refusal::MinTotal { left }) => Told { why: "min_total", money: Some(v.money(*left)?), qty: None },
        Some(Refusal::MinQty { left }) => Told { why: "min_qty", money: None, qty: Some(Amount(*left)) },
        Some(Refusal::NoGoods) => Told { why: "no_goods", money: None, qty: None },
        Some(Refusal::Currency) => Told { why: "currency", money: None, qty: None },
        Some(Refusal::NothingLeft) => Told { why: "nothing_left", money: None, qty: None },
        // Another one is better, or the same discount has come by another code.
        Some(Refusal::Better) | None => Told { why: "better", money: None, qty: None },
    };
    Ok(CartCode { label: refused.and_then(|r| name(&r.promotion)), amount: None, why: Some(Why::Basket(told)), code })
}

fn count(v: &Visit, rows: &[Row], promotions: &promotion::Found, taxes: &HashMap<Uuid, Vec<NamedTax>>) -> Result<Quote> {
    let mut lines = Vec::new();
    for r in rows {
        let Some(unit) = r.unit else { continue };
        lines.push(Line {
            id: r.line.id,
            product: r.line.product,
            brand: r.brand,
            categories: r.categories.clone(),
            unit: unit.unit(),
            qty: Quantity::new(r.line.qty.0).map_err(AppError::internal)?,
            taxes: taxes.get(&r.class).into_iter().flatten().map(|t| t.part.clone()).collect(),
        });
    }
    let rules = quote::Rules { currency: v.currency, shown: v.wanted, rounding: Rounding::HalfUp, tax_by: v.front.tax_by };
    // A price of a trillion times a thousand: the cart cannot be counted, and the page says so instead of lying.
    quote::quote(rules, &lines, &promotions.rules).map_err(AppError::internal)
}

struct NamedTax {
    name: String,
    part: TaxPart,
}
/// Of the country of the store: where the customer lives is not known yet.
async fn taxes(db: &mut PgConnection, v: &Visit, rows: &[Row]) -> Result<HashMap<Uuid, Vec<NamedTax>>> {
    let classes: Vec<Uuid> = rows.iter().map(|r| r.class).collect();
    let mut out: HashMap<Uuid, Vec<NamedTax>> = HashMap::new();
    if classes.is_empty() {
        return Ok(out);
    }
    let all = sqlx::query!(
        "select t.tax_class_id as class, r.id, r.name, r.percent from tax_rule t join tax_rate r on r.id = t.tax_rate_id join store s on s.id = $2
         where t.tax_class_id = any($1)
           and exists (select from zone_rule z where z.zone_id = r.zone_id and z.country = s.country and z.region_id is null and z.postcode_from is null and not z.is_exclusion)
         order by r.percent desc, r.id",
        &classes,
        v.front.id
    );
    for r in all.fetch_all(db).await? {
        out.entry(r.class).or_default().push(NamedTax { name: r.name, part: TaxPart { id: r.id, percent: r.percent } });
    }
    Ok(out)
}

async fn rows(db: &mut PgConnection, v: &Visit, cart: Uuid) -> Result<Vec<Row>> {
    let found = sqlx::query!(
        "select l.id, l.qty, l.variant_id, w.sku, p.id as product, p.tax_class_id, p.brand_id, p.min_qty, p.qty_step, p.max_qty,
                t.name, t.locale as \"locale: String\", a.path as \"address?\",
                m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$2::text, '') as \"alt!\",
                w.status = 'active' and p.status = 'active' and exists (select from product_store o where o.product_id = p.id and o.store_id = $4
                    and o.available_from <= $6 and (o.available_until is null or o.available_until > $6)) as \"on_sale!\",
                r.amount as \"amount?\", s.available + s.backorder as \"left?\",
                array(select distinct x from product_category c join category g on g.id = c.category_id, unnest(g.path) x where c.product_id = p.id) as \"categories!\",
                (select coalesce(jsonb_agg(jsonb_build_object('name', ot.label, 'value', ov.label) order by po.position, ot.id), '[]')
                 from variant_option_value vo join option_type ot on ot.id = vo.option_type_id join option_value ov on ov.id = vo.option_value_id
                 join product_option po on po.product_id = p.id and po.option_type_id = ot.id where vo.variant_id = w.id) as \"options!\"
         from cart_line l join variant w on w.id = l.variant_id join product p on p.id = w.product_id
         cross join lateral (select name, locale from product_translation x where x.product_id = p.id
                             order by locale <> $2::text, locale <> $3::text, locale limit 1) t
         left join lateral (select path from url_canonical x where x.entity_id = p.id and x.store_id = $4
                            order by locale <> $2::text, locale <> $3::text, locale limit 1) a on true
         left join lateral (select f.id, f.width, f.height, f.alt from product_media x join media f on f.id = x.media_id and f.kind = 'image'
                            where x.product_id = p.id and (not exists (select from variant_media y where y.product_id = p.id and y.media_id = x.media_id)
                                                           or exists (select from variant_media y where y.variant_id = w.id and y.media_id = x.media_id))
                            order by not exists (select from variant_media y where y.variant_id = w.id and y.media_id = x.media_id), x.position, x.media_id limit 1) m on true
         left join price r on r.variant_id = w.id and r.price_list_id = $5 and r.min_qty = 1
         left join lateral variant_stock(w.id) s on true
         where l.cart_id = $1 order by l.id",
        cart,
        v.locale,
        v.default_locale(),
        v.front.id,
        v.list,
        v.now as _
    )
    .fetch_all(db)
    .await?;
    let mut out = Vec::with_capacity(found.len());
    for r in found {
        let amount = r.amount.filter(|_| r.on_sale);
        let unit = amount.map(|a| v.price(a, r.tax_class_id)).transpose()?;
        let limits = Limits { min: r.min_qty, step: r.qty_step, max: r.max_qty, left: r.left };
        let trouble = match limits.fit(r.qty) {
            _ if unit.is_none() => Some(Trouble::Gone),
            None => Some(Trouble::Out),
            Some(n) if n == r.qty => None,
            Some(n) if r.left.is_some_and(|left| left < r.qty) => Some(Trouble::Few { left: Amount(n) }),
            Some(n) => Some(Trouble::Quantity { nearest: Amount(n) }),
        };
        let options: Vec<OptionRow> = serde_json::from_value(r.options)?;
        out.push(Row {
            class: r.tax_class_id,
            brand: r.brand_id,
            categories: r.categories,
            // What cannot be bought at all is not in the sum: the customer will pay only for the rest.
            unit: unit.filter(|_| trouble != Some(Trouble::Out)),
            line: CartLine {
                id: r.id,
                product: r.product,
                variant: r.variant_id,
                name: r.name,
                lang: v.foreign(r.locale),
                url: unit.and(r.address).map(|a| format!("{}?sku={}", v.link(&a), in_query(&r.sku))),
                sku: r.sku,
                picture: r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt }),
                options: options.into_iter().map(|o| OptionLine { name: v.pick(&o.name), value: v.pick(&o.value) }).collect(),
                qty: Amount(r.qty),
                min: Amount(r.min_qty),
                step: Amount(r.qty_step),
                max: limits.fit(Decimal::from(1_000_000)).filter(|_| r.max_qty.is_some() || r.left.is_some()).map(Amount),
                price: None,
                full: None,
                total: None,
                trouble,
            },
        });
    }
    Ok(out)
}

impl Visit {
    /// What is paid, as it is shown.
    pub(super) fn money(&self, m: Money) -> Result<Price> {
        let amount = Decimal::new(m.minor(), m.currency().exponent().into());
        UnitPrice::new(amount, m.currency()).map(Price::from).map_err(AppError::internal)
    }
}
