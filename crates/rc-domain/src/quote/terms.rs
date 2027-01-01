//! What the owner has written about delivery, ways to pay and charges, and what it comes to for one basket.

use super::promotion::{Amounts, amount};
use super::{ChargeKind, part};
use rc_kernel::{Currency, Money, MoneyError, Rounding};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where it goes.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    pub country: &'a str,
    /// As it has been typed, or empty.
    pub postcode: &'a str,
}
/// What the basket is like.
#[derive(Clone, Copy, Debug)]
pub struct Parcel {
    /// Of goods after discounts, as the store shows prices.
    pub total: Money,
    /// In kilograms. What nobody has weighed weighs nothing.
    pub weight: Decimal,
    pub items: Decimal,
}
/// What has been chosen so far.
#[derive(Clone, Copy, Debug, Default)]
pub struct Chosen {
    pub shipping: Option<Uuid>,
    pub payment: Option<Uuid>,
}

/// When something is offered. Everything has to be true, and what is not named does not matter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct When {
    /// Goods after discounts cost this much or more, by currencies.
    #[schema(value_type = BTreeMap<String, String>)]
    pub from: Amounts,
    /// And less than this.
    #[schema(value_type = BTreeMap<String, String>)]
    pub below: Amounts,
    pub countries: Vec<String>,
    /// Only with one of these ways of delivery.
    pub shippings: Vec<Uuid>,
    /// Only with one of these ways to pay.
    pub payments: Vec<Uuid>,
}
impl When {
    /// An amount that is not written in this currency limits nothing.
    pub fn fits(&self, total: Money, to: Target, chosen: Chosen) -> Result<bool, MoneyError> {
        let limit = |all: &Amounts| amount(all, total.currency());
        let one_of = |all: &[Uuid], id: Option<Uuid>| all.is_empty() || id.is_some_and(|id| all.contains(&id));
        Ok(limit(&self.from)?.is_none_or(|m| total.minor() >= m.minor())
            && limit(&self.below)?.is_none_or(|m| total.minor() < m.minor())
            && (self.countries.is_empty() || self.countries.iter().any(|c| c == to.country))
            && one_of(&self.shippings, chosen.shipping)
            && one_of(&self.payments, chosen.payment))
    }
}

/// What a way of delivery costs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Tariff {
    pub by: Basis,
    /// Where it goes. The most exact one counts: a postcode, then a country, then the rest of the world.
    pub areas: Vec<Area>,
    /// Costs nothing from this sum of goods after discounts on.
    #[schema(value_type = BTreeMap<String, String>)]
    pub free_from: Amounts,
    /// In kilograms. Nothing heavier is taken.
    #[schema(value_type = Option<String>)]
    pub max_weight: Option<Decimal>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// The same for any parcel.
    #[default]
    Flat,
    /// Steps are in kilograms.
    Weight,
    /// Steps are in pieces.
    Items,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Area {
    /// Empty: everywhere that no other area names.
    pub countries: Vec<String>,
    /// Only these postcodes of the countries: `79000`, all that begin so: `79*`, from one to another: `01001..04999`.
    pub postcodes: Vec<String>,
    /// It does not go there, although it goes to the rest of the country.
    pub closed: bool,
    /// From the lowest. The first one begins with zero.
    pub steps: Vec<Step>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Step {
    /// From so many kilograms or pieces on.
    #[schema(value_type = String)]
    pub from: Decimal,
    #[schema(value_type = BTreeMap<String, String>)]
    pub amounts: Amounts,
    /// For each one above `from`, besides the amount.
    #[schema(value_type = BTreeMap<String, String>)]
    pub per_unit: Amounts,
}

impl Tariff {
    /// Written in the same way as prices of goods. `None` if it does not go there, or not in this currency.
    pub fn price(&self, parcel: &Parcel, to: Target) -> Result<Option<Decimal>, MoneyError> {
        let currency = parcel.total.currency();
        if self.too_heavy(parcel) {
            return Ok(None);
        }
        let Some(area) = self.area(to).filter(|a| !a.closed) else { return Ok(None) };
        let value = match self.by {
            Basis::Flat => Decimal::ZERO,
            Basis::Weight => parcel.weight,
            Basis::Items => parcel.items,
        };
        let Some(step) = area.steps.iter().filter(|s| s.from <= value).max_by_key(|s| s.from) else { return Ok(None) };
        let Some(fixed) = step.amounts.get(currency.code()) else { return Ok(None) };
        if amount(&self.free_from, currency)?.is_some_and(|m| parcel.total.minor() >= m.minor()) {
            return Ok(Some(Decimal::ZERO));
        }
        let more = step.per_unit.get(currency.code()).copied().unwrap_or_default();
        let more = value.checked_sub(step.from).and_then(|v| v.checked_mul(more)).ok_or(MoneyError::Overflow)?;
        // A metre and a quarter of cloth by its weight has more decimal places than a price may have.
        let price = fixed.checked_add(more).ok_or(MoneyError::Overflow)?;
        Ok(Some(price.round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero)))
    }
    fn too_heavy(&self, parcel: &Parcel) -> bool {
        self.max_weight.is_some_and(|m| parcel.weight > m)
    }
    fn area(&self, to: Target) -> Option<&Area> {
        let mut code = plain(to.postcode);
        // `94103-1234` is a house in `94103`.
        if to.country == "US" && code.len() == 9 && code.is_ascii() {
            code.truncate(5);
        }
        let exact = |a: &&Area| match () {
            () if !a.countries.iter().any(|c| c == to.country) => u8::from(a.countries.is_empty() && a.postcodes.is_empty()),
            () if a.postcodes.is_empty() => 2,
            () if !code.is_empty() && a.postcodes.iter().any(|p| covers(p, &code)) => 3,
            () => 0,
        };
        // Of two that are equally exact the first one, as the owner sees them.
        self.areas.iter().rev().filter(|a| exact(a) > 0).max_by_key(exact)
    }
    /// Whether anything for this parcel in this country depends on the postcode: then it has to be known before the price is.
    pub fn by_postcode(&self, parcel: &Parcel, country: &str) -> bool {
        !self.too_heavy(parcel) && self.areas.iter().any(|a| !a.postcodes.is_empty() && a.countries.iter().any(|c| c == country))
    }
    /// Countries that it goes to. `None`: all of them.
    pub fn countries(&self) -> Option<Vec<&str>> {
        let open = || self.areas.iter().filter(|a| !a.closed);
        if open().any(|a| a.countries.is_empty()) {
            return None;
        }
        Some(open().flat_map(|a| a.countries.iter().map(String::as_str)).collect())
    }
}

/// `sw1a 1aa`, `00-950` → `SW1A1AA`, `00950`: people write them in many ways.
fn plain(postcode: &str) -> String {
    postcode.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect()
}
fn covers(pattern: &str, code: &str) -> bool {
    if let Some((a, b)) = pattern.split_once("..") {
        let (a, b) = (plain(a), plain(b));
        // Letters and digits stand in the same places, so the order of texts is the order of postcodes.
        return a.len() == code.len() && a.as_str() <= code && code <= b.as_str();
    }
    match pattern.strip_suffix('*') {
        Some(start) => code.starts_with(&plain(start)),
        None => plain(pattern) == code,
    }
}
/// Whether the owner has written something that means postcodes.
pub fn good_postcode(pattern: &str) -> bool {
    let whole = |p: &str| !plain(p).is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-');
    match pattern.split_once("..") {
        Some((a, b)) => whole(a) && whole(b) && plain(a).len() == plain(b).len() && plain(a) <= plain(b),
        None => whole(pattern.strip_suffix('*').unwrap_or(pattern)),
    }
}

/// Packing, a small order, a way to pay that costs money.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub kind: ChargeKind,
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub amounts: Amounts,
    /// Of goods after discounts together with their delivery.
    #[serde(default)]
    #[schema(value_type = String)]
    pub percent: Decimal,
    #[serde(default)]
    pub when: When,
}
impl Extra {
    /// Both parts: the written amount, which is like prices of goods, and the percent, which is already as it is shown.
    /// `None` if it is not for this basket, or there is no amount in its currency.
    pub fn price(&self, of: Money, currency: Currency, rounding: Rounding) -> Result<Option<(Decimal, Money)>, MoneyError> {
        let fixed = self.amounts.get(currency.code()).copied();
        if fixed.is_none() && (self.percent.is_zero() || !self.amounts.is_empty()) {
            return Ok(None);
        }
        Ok(Some((fixed.unwrap_or_default(), part(of, self.percent, Decimal::ONE_HUNDRED, rounding)?)))
    }
}
