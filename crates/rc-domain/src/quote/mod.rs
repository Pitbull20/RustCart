//! What a basket costs. The same functions answer the cart, the checkout and the admin panel, so they cannot disagree.
//!
//! The order of steps is fixed: the price of a line, discounts on goods, discounts on the whole order, delivery and
//! other charges, taxes, the sum. Every step takes what the one before it has made, and none of them asks a database or
//! a clock.
//!
//! Everything is counted in prices as the store shows them, with the tax or without it. So a line in the cart is
//! always the price next to the product times the quantity, to the last cent.

mod charge;
mod discount;
pub mod promotion;
pub mod terms;
mod total;

use crate::tax::Tax;
pub use charge::add_charges;
pub use discount::price_goods;
use promotion::{Promotion, Refusal};
use rc_kernel::{Currency, Money, MoneyError, Quantity, Rounding, UnitPrice};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
pub use total::tax_and_total;
use uuid::Uuid;

/// The rules by which this store counts.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub currency: Currency,
    /// How the store shows prices: with the tax inside or without it.
    pub shown: Tax,
    pub rounding: Rounding,
    pub tax_by: TaxBy,
}
/// Where the tax is rounded. Countries want different things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaxBy {
    Line,
    /// Once for everything with the same rates; then it is divided between lines.
    Document,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub id: Uuid,
    pub product: Uuid,
    pub brand: Option<Uuid>,
    /// Together with all sections above them.
    pub categories: Vec<Uuid>,
    /// As the store shows it.
    pub unit: UnitPrice,
    pub qty: Quantity,
    pub taxes: Vec<TaxPart>,
}
/// One tax on a line.
#[derive(Clone, Debug, PartialEq)]
pub struct TaxPart {
    pub id: Uuid,
    pub percent: Decimal,
}

/// What is paid for besides goods.
#[derive(Clone, Debug)]
pub struct Charge {
    /// The way of delivery, or the rule of the owner that it comes from.
    pub id: Uuid,
    pub kind: ChargeKind,
    /// As the store shows it.
    pub amount: Money,
    pub taxes: Vec<TaxPart>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChargeKind {
    Shipping,
    Handling,
    LowOrder,
    Payment,
    Other,
}

/// After discounts, before taxes.
#[derive(Clone, Debug)]
pub struct Goods {
    pub rules: Rules,
    pub lines: Vec<PricedLine>,
    pub charges: Vec<PricedCharge>,
    pub applied: Vec<Applied>,
    pub refused: Vec<Refused>,
    /// Promotions that make the delivery free. They wait until it is known what it costs.
    pub waiting: Vec<FreeDelivery>,
}
impl Goods {
    /// What all goods cost after discounts, as the store shows prices. Conditions of the owner look at it.
    pub fn left(&self) -> Result<Money, MoneyError> {
        sum(self.rules.currency, self.lines.iter().map(|l| l.left))
    }
}
#[derive(Clone, Debug)]
pub struct PricedCharge {
    pub id: Uuid,
    pub kind: ChargeKind,
    pub taxes: Vec<TaxPart>,
    pub full: Money,
    /// Not the same only if a promotion has made the delivery free.
    pub left: Money,
}
#[derive(Clone, Debug, PartialEq)]
pub struct FreeDelivery {
    pub promotion: Uuid,
    pub code: Option<String>,
    /// Empty: any way of delivery.
    pub methods: Vec<Uuid>,
}
#[derive(Clone, Debug)]
pub struct PricedLine {
    pub id: Uuid,
    pub taxes: Vec<TaxPart>,
    /// The price times the quantity.
    pub full: Money,
    /// By numbers in `Goods::applied`.
    pub discounts: Vec<(usize, Money)>,
    /// What is left to pay.
    pub left: Money,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub promotion: Uuid,
    /// The code that has switched it on.
    pub code: Option<String>,
    pub amount: Money,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub promotion: Uuid,
    pub code: Option<String>,
    pub why: Refusal,
}

/// The whole calculation.
#[derive(Clone, Debug)]
pub struct Quote {
    pub lines: Vec<QuotedLine>,
    pub charges: Vec<QuotedCharge>,
    pub applied: Vec<Applied>,
    pub refused: Vec<Refused>,
    /// They will take off the delivery as soon as somebody chooses it.
    pub waiting: Vec<FreeDelivery>,
    /// Of all goods before discounts, as the store shows prices.
    pub full: Money,
    /// Together with the delivery that has become free.
    pub discount: Money,
    pub net: Money,
    pub tax: Money,
    pub gross: Money,
    /// Every tax once.
    pub taxes: Vec<TaxSum>,
}
#[derive(Clone, Debug)]
pub struct QuotedLine {
    pub id: Uuid,
    pub full: Money,
    pub discounts: Vec<(usize, Money)>,
    pub left: Money,
    pub net: Money,
    pub tax: Money,
    pub gross: Money,
    /// In the order of `Line::taxes`. Together they are exactly `tax`.
    pub taxes: Vec<Money>,
}
#[derive(Clone, Debug)]
pub struct QuotedCharge {
    pub id: Uuid,
    pub kind: ChargeKind,
    pub full: Money,
    pub left: Money,
    pub net: Money,
    pub tax: Money,
    pub gross: Money,
    pub taxes: Vec<Money>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TaxSum {
    pub id: Uuid,
    pub percent: Decimal,
    /// What it is taken from, without any taxes.
    pub base: Money,
    pub amount: Money,
}

/// All steps one after another, while nobody knows where it goes.
pub fn quote(rules: Rules, lines: &[Line], promotions: &[Promotion]) -> Result<Quote, MoneyError> {
    tax_and_total(price_goods(rules, lines, promotions)?)
}

/// A share of an amount, rounded to whole cents.
fn part(of: Money, numerator: Decimal, denominator: Decimal, rounding: Rounding) -> Result<Money, MoneyError> {
    use rust_decimal::prelude::ToPrimitive;
    let exact = Decimal::from(of.minor()).checked_mul(numerator).and_then(|v| v.checked_div(denominator)).ok_or(MoneyError::Overflow)?;
    let minor = exact.round_dp_with_strategy(0, rounding.into()).to_i64().ok_or(MoneyError::Overflow)?;
    Ok(Money::new(minor, of.currency()))
}
fn sum(currency: Currency, all: impl IntoIterator<Item = Money>) -> Result<Money, MoneyError> {
    Money::sum(currency, all)
}
fn least(a: Money, b: Money) -> Money {
    if a.minor() <= b.minor() { a } else { b }
}
/// For `Money::allocate`. Amounts here are never below zero.
fn weight(m: Money) -> u64 {
    m.minor().unsigned_abs()
}

#[cfg(test)]
mod tests;
