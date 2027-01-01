//! Prices as they are shown. All of them go through here, so none can forget about the tax.

use super::Visit;
use crate::error::{AppError, Result};
use rc_domain::tax;
use rc_kernel::UnitPrice;
use rust_decimal::Decimal;
use serde::Serialize;
use serde::ser::SerializeStruct;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price(UnitPrice);
impl Price {
    /// What has been paid, and not what something costs.
    pub(crate) fn paid(m: rc_kernel::Money) -> Result<Self> {
        let amount = Decimal::new(m.minor(), m.currency().exponent().into());
        UnitPrice::new(amount, m.currency()).map(Price).map_err(AppError::internal)
    }
    /// `149.90`: not less places than the currency has.
    pub fn text(&self) -> String {
        let places = self.0.amount().scale().max(self.0.currency().exponent().into());
        format!("{:.1$}", self.0.amount(), places as usize)
    }
    pub(super) fn unit(&self) -> UnitPrice {
        self.0
    }
    pub(crate) fn amount(&self) -> Decimal {
        self.0.amount()
    }
    pub fn currency(&self) -> String {
        self.0.currency().to_string()
    }
}
impl From<UnitPrice> for Price {
    fn from(p: UnitPrice) -> Self {
        Price(p)
    }
}
/// `{"amount": "149.90", "currency": "UAH"}`
impl Serialize for Price {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_struct("Price", 2)?;
        m.serialize_field("amount", &self.text())?;
        m.serialize_field("currency", self.0.currency().code())?;
        m.end()
    }
}

/// What is written next to a product.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PriceTag {
    pub price: Price,
    /// Variants cost differently, and this is the cheapest one.
    pub from: bool,
    /// The dearest one, if they differ.
    pub up_to: Option<Price>,
    /// The old price, crossed out. Only if it is really higher after all recalculations.
    pub old: Option<Price>,
}

/// Rows of the database about prices of one product or variant.
#[derive(Debug, Default)]
pub(super) struct Amounts {
    pub min: Option<Decimal>,
    pub max: Option<Decimal>,
    pub old: Option<Decimal>,
}
impl Visit {
    pub(super) fn price(&self, amount: Decimal, class: Uuid) -> Result<Price> {
        let written = UnitPrice::new(amount, self.currency).map_err(AppError::internal)?;
        tax::shown(written, self.percent(class), self.written, self.wanted).map(Price).map_err(AppError::internal)
    }
    /// `None` if there is no price in this currency.
    pub(super) fn tag(&self, a: &Amounts, class: Uuid) -> Result<Option<PriceTag>> {
        let Some(min) = a.min else { return Ok(None) };
        let price = self.price(min, class)?;
        let up_to = a.max.filter(|m| *m > min).map(|m| self.price(m, class)).transpose()?.filter(|p| *p != price);
        let old = a.old.map(|o| self.price(o, class)).transpose()?.filter(|o| o.0.amount() > price.0.amount());
        Ok(Some(PriceTag { price, from: up_to.is_some(), up_to, old }))
    }
}
