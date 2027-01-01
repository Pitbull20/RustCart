//! What is in a cart and what it costs, counted now. The cart, the checkout and the order itself ask the same
//! functions, so a customer never pays anything else than they have seen.

use super::card::Picture;
use super::cart::{Amount, CartLine, OptionLine, Trouble};
use super::price::Price;
use super::product::in_query;
use super::{Said, Visit};
use crate::catalog::Labels;
use crate::error::{AppError, Result};
use crate::promotion;
use rc_domain::quantity::Limits;
use rc_domain::quote::promotion::Refusal;
use rc_domain::quote::{self, ChargeKind, Goods, Line, Quote, TaxPart};
use rc_domain::tax::{self, Same, Tax};
use rc_kernel::{Money, Quantity, Rounding, UnitPrice};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub(crate) struct Row {
    pub line: CartLine,
    pub class: Uuid,
    /// As the owner has written it. `None` if it cannot be bought at all: the customer will pay only for the rest.
    pub amount: Option<Decimal>,
    /// `physical`, `digital` or `service`.
    pub kind: String,
    pub weight_g: Option<Decimal>,
    brand: Option<Uuid>,
    categories: Vec<Uuid>,
}
pub(crate) struct Basket {
    pub rows: Vec<Row>,
    pub promotions: promotion::Found,
}
#[derive(Deserialize)]
struct OptionRow {
    name: Labels,
    value: Labels,
}

impl Basket {
    /// `customer` is known only in the checkout: some promotions work once for each.
    pub async fn read(db: &mut PgConnection, v: &Visit, cart: Uuid, codes: &[String], customer: Option<&str>) -> Result<Self> {
        let rows = rows(db, v, cart).await?;
        let promotions =
            if rows.is_empty() { promotion::Found::default() } else { promotion::find(db, v.front.id, codes, customer, v.now).await? };
        Ok(Basket { rows, promotions })
    }
    pub fn empty() -> Self {
        Basket { rows: vec![], promotions: promotion::Found::default() }
    }
    /// Everything in it can be bought as it is.
    pub fn ready(&self) -> bool {
        !self.rows.is_empty() && self.rows.iter().all(|r| r.line.trouble.is_none())
    }
    pub fn goods(&self, v: &Visit, rates: &Rates) -> Result<Goods> {
        let mut lines = Vec::new();
        for r in &self.rows {
            let Some(amount) = r.amount else { continue };
            lines.push(Line {
                id: r.line.id,
                product: r.line.product,
                brand: r.brand,
                categories: r.categories.clone(),
                unit: rates.price(v, amount, r.class)?.unit(),
                qty: Quantity::new(r.line.qty.0).map_err(AppError::internal)?,
                taxes: rates.parts(r.class),
            });
        }
        let rules = quote::Rules { currency: v.currency, shown: v.wanted, rounding: Rounding::HalfUp, tax_by: v.front.tax_by };
        // A price of a trillion times a thousand: the cart cannot be counted, and the page says so instead of lying.
        quote::price_goods(rules, &lines, &self.promotions.rules).map_err(AppError::internal)
    }
    /// Lines with their prices, as they are shown.
    pub fn lines(self, v: &Visit, rates: &Rates, q: &Quote) -> Result<Vec<CartLine>> {
        let one = |r: Row| {
            let of = q.lines.iter().find(|l| l.id == r.line.id);
            Ok(CartLine {
                price: r.amount.map(|a| rates.price(v, a, r.class)).transpose()?,
                full: of.map(|l| v.money(l.full)).transpose()?,
                total: of.map(|l| v.money(l.left)).transpose()?,
                ..r.line
            })
        };
        self.rows.into_iter().map(one).collect()
    }
}

// ---------- Taxes ----------

#[derive(Clone)]
pub(crate) struct NamedTax {
    pub name: String,
    pub country: String,
    pub part: TaxPart,
}
/// Taxes of one country, by the classes of goods.
#[derive(Clone)]
pub(crate) struct Rates {
    by_class: HashMap<Uuid, Vec<NamedTax>>,
    same: Same,
}
impl Rates {
    /// `to` is where the goods go. While it is not known, they are of the country of the store.
    pub async fn load(db: &mut PgConnection, v: &Visit, to: Option<&str>) -> Result<Self> {
        let all = sqlx::query!(
            "with s as (select country, tax_abroad from store where id = $1),
                  -- Whoever has written at least one rate for a country has thought about it, even if the rate is zero.
                  own as (select exists (select from tax_rate r join zone_rule z on z.zone_id = r.zone_id where z.country::text = $2) as e),
                  place as (select case when $2::text is null or $2 = s.country::text then s.country::text when own.e then $2
                                        when s.tax_abroad = 'home' then s.country::text end as country from s, own)
             select t.tax_class_id as class, r.id, r.name, r.percent, place.country as \"country!\"
             from place, tax_rule t join tax_rate r on r.id = t.tax_rate_id
             where exists (select from zone_rule z where z.zone_id = r.zone_id and z.country::text = place.country and z.region_id is null
                           and z.postcode_from is null and not z.is_exclusion)
             order by r.percent desc, r.id",
            v.front.id,
            to
        );
        let mut by_class: HashMap<Uuid, Vec<NamedTax>> = HashMap::new();
        for r in all.fetch_all(db).await? {
            let part = TaxPart { id: r.id, percent: r.percent };
            by_class.entry(r.class).or_default().push(NamedTax { name: r.name, country: r.country, part });
        }
        Ok(Rates { by_class, same: v.front.price_abroad })
    }
    pub fn parts(&self, class: Uuid) -> Vec<TaxPart> {
        self.by_class.get(&class).into_iter().flatten().map(|t| t.part.clone()).collect()
    }
    pub fn named(&self, id: Uuid) -> Option<&NamedTax> {
        self.by_class.values().flatten().find(|t| t.part.id == id)
    }
    fn any(&self) -> bool {
        self.by_class.values().flatten().any(|t| !t.part.percent.is_zero())
    }
    /// What is written in the catalogue, as this customer pays it.
    pub fn price(&self, v: &Visit, amount: Decimal, class: Uuid) -> Result<Price> {
        let there = self.by_class.get(&class).into_iter().flatten().map(|t| t.part.percent).sum();
        let written = UnitPrice::new(amount, v.currency).map_err(AppError::internal)?;
        tax::away(written, v.percent(class), there, v.written, v.wanted, self.same).map(Price::from).map_err(AppError::internal)
    }
    /// The same for something that is paid for once.
    pub fn once(&self, v: &Visit, amount: Decimal, class: Uuid) -> Result<Money> {
        let one = Quantity::new(Decimal::ONE).map_err(AppError::internal)?;
        self.price(v, amount, class)?.unit().extend(one, Rounding::HalfUp).map_err(AppError::internal)
    }
}

// ---------- Sums ----------

/// The same in the cart, in the checkout and in letters. All prices are with the tax or without it, as the store shows.
#[derive(Debug, Serialize)]
pub struct Sums {
    /// Every discount on the whole cart, and those on certain goods.
    pub discounts: Vec<Discount>,
    /// Discounts that are near: a little more, and they work.
    pub hints: Vec<Hint>,
    /// What makes the delivery free as soon as it is chosen.
    pub free_delivery: Option<Said>,
    /// Of all goods before discounts.
    pub full: Price,
    pub discount: Price,
    /// Delivery and everything else that is not goods. None while it is not known where they go.
    pub charges: Vec<ChargeLine>,
    /// What is to be paid, with taxes.
    pub total: Price,
    /// `true`: taxes are already in the prices. `null`: there are none.
    pub tax_included: Option<bool>,
    pub taxes: Vec<TaxLine>,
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
pub struct ChargeLine {
    pub kind: ChargeKind,
    pub label: Said,
    /// Before a promotion that makes it free, see `discounts`.
    pub amount: Price,
}
#[derive(Debug, Serialize)]
pub struct TaxLine {
    pub name: String,
    pub percent: String,
    pub amount: Price,
}

impl Sums {
    /// `charges` are names of everything that is not goods.
    pub(super) fn new(v: &Visit, found: &promotion::Found, rates: &Rates, charges: &BTreeMap<Uuid, Said>, q: &Quote) -> Result<Self> {
        let label = |id: &Uuid| found.labels.get(id).map(|l| v.pick(l)).unwrap_or_default();
        let discount = |a: &quote::Applied| Ok(Discount { label: label(&a.promotion), code: a.code.clone(), amount: v.money(a.amount)? });
        let mut hints = Vec::new();
        for r in q.refused.iter().filter(|r| r.code.is_none()) {
            if let Refusal::MinTotal { left } = r.why {
                hints.push(Hint { label: label(&r.promotion), left: v.money(left)? });
            }
        }
        let charge = |c: &quote::QuotedCharge| {
            Ok(ChargeLine { kind: c.kind, label: charges.get(&c.id).cloned().unwrap_or_default(), amount: v.money(c.full)? })
        };
        let tax = |t: &quote::TaxSum| {
            let name = rates.named(t.id).map(|x| x.name.clone()).unwrap_or_default();
            Ok(TaxLine { name, percent: t.percent.normalize().to_string(), amount: v.money(t.amount)? })
        };
        Ok(Sums {
            discounts: q.applied.iter().map(discount).collect::<Result<_>>()?,
            hints,
            free_delivery: q.waiting.first().map(|w| label(&w.promotion)),
            full: v.money(q.full)?,
            discount: v.money(q.discount)?,
            charges: q.charges.iter().map(charge).collect::<Result<_>>()?,
            total: v.money(q.gross)?,
            tax_included: rates.any().then_some(v.wanted == Tax::Included),
            taxes: q.taxes.iter().map(tax).collect::<Result<_>>()?,
        })
    }
}

async fn rows(db: &mut PgConnection, v: &Visit, cart: Uuid) -> Result<Vec<Row>> {
    let found = sqlx::query!(
        "select l.id, l.qty, l.variant_id, w.sku, w.weight_g, p.id as product, p.kind, p.tax_class_id, p.brand_id, p.min_qty, p.qty_step, p.max_qty,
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
        let limits = Limits { min: r.min_qty, step: r.qty_step, max: r.max_qty, left: r.left };
        let trouble = match limits.fit(r.qty) {
            _ if amount.is_none() => Some(Trouble::Gone),
            None => Some(Trouble::Out),
            Some(n) if n == r.qty => None,
            Some(n) if r.left.is_some_and(|left| left < r.qty) => Some(Trouble::Few { left: Amount(n) }),
            Some(n) => Some(Trouble::Quantity { nearest: Amount(n) }),
        };
        let options: Vec<OptionRow> = serde_json::from_value(r.options)?;
        out.push(Row {
            class: r.tax_class_id,
            kind: r.kind,
            weight_g: r.weight_g,
            brand: r.brand_id,
            categories: r.categories,
            amount: amount.filter(|_| trouble != Some(Trouble::Out)),
            line: CartLine {
                id: r.id,
                product: r.product,
                variant: r.variant_id,
                name: r.name,
                lang: v.foreign(r.locale),
                url: amount.and(r.address).map(|a| format!("{}?sku={}", v.link(&a), in_query(&r.sku))),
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
