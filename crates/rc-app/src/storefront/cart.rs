//! The cart as the customer sees it: every price is counted now, and every trouble is told.

use super::basket::{Basket, Rates, Sums};
use super::card::Picture;
use super::price::Price;
use super::{Said, Tree, Visit};
use crate::auth::token_hash;
use crate::cart;
use crate::error::{AppError, Result};
use crate::exec::App;
use crate::promotion::{self, CodeTrouble};
use rc_domain::quote::promotion::Refusal;
use rc_domain::quote::{self, Quote};
use rc_kernel::Money;
use rust_decimal::Decimal;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

pub const PATH: &str = "cart";

#[derive(Debug, Serialize)]
pub struct CartPage {
    pub lines: Vec<CartLine>,
    /// Codes that have been typed, also those that give nothing now.
    pub codes: Vec<CartCode>,
    /// Without delivery: where it goes is not known yet.
    #[serde(flatten)]
    pub sums: Sums,
    /// Everything in it can be bought as it is.
    pub ready: bool,
    /// How many things there are, for the sign next to the cart.
    pub items: i64,
    /// Changes together with the cart.
    pub version: i32,
    /// Orders are taken: the owner has written how they are delivered and paid.
    pub open: bool,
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
/// An empty cart is a page too. A token that is not known is the same as none, and so is a cart that has become an order.
pub async fn cart(app: &App, v: &Visit, token: Option<&str>) -> Result<CartPage> {
    let mut db = app.db.acquire().await?;
    let found = match token {
        Some(t) => {
            sqlx::query!(
                "select id, codes, version from cart where token_hash = $1 and store_id = $2 and order_id is null",
                &token_hash(t)[..],
                v.front.id
            )
            .fetch_optional(&mut *db)
            .await?
        }
        None => None,
    };
    let (basket, codes, version, items) = match found {
        Some(c) => (Basket::read(&mut db, v, c.id, &c.codes, None).await?, c.codes, c.version, cart::items(&mut db, c.id).await?),
        None => (Basket::empty(), vec![], 0, 0),
    };
    let rates = Rates::load(&mut db, v, None).await?;
    let counted = quote::tax_and_total(basket.goods(v, &rates)?).map_err(AppError::internal)?;
    let open = sqlx::query_scalar!("select exists (select from payment_method where store_id = $1 and enabled) as \"e!\"", v.front.id);
    Ok(CartPage {
        ready: basket.ready(),
        codes: codes.into_iter().map(|code| typed(v, code, &basket.promotions, &counted)).collect::<Result<_>>()?,
        sums: Sums::new(v, &basket.promotions, &rates, &BTreeMap::new(), &counted)?,
        lines: basket.lines(v, &rates, &counted)?,
        items,
        version,
        open: open.fetch_one(&mut *db).await?,
        tree: Tree::load(&mut db, v, &[]).await?,
    })
}
pub(super) fn typed(v: &Visit, code: String, promotions: &promotion::Found, q: &Quote) -> Result<CartCode> {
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
        Some(Refusal::OtherDelivery) => Told { why: "other_delivery", money: None, qty: None },
        // It works, but there is nothing to take off yet.
        None if q.waiting.iter().any(|w| of(&w.code)) => Told { why: "free_delivery", money: None, qty: None },
        // Another one is better, or the same discount has come by another code.
        Some(Refusal::Better) | None => Told { why: "better", money: None, qty: None },
    };
    Ok(CartCode { label: refused.and_then(|r| name(&r.promotion)), amount: None, why: Some(Why::Basket(told)), code })
}

impl Visit {
    /// What is paid, as it is shown.
    pub(super) fn money(&self, m: Money) -> Result<Price> {
        Price::paid(m)
    }
}
