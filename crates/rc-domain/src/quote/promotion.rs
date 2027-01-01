//! Discounts as the owner describes them. A coupon is only one of the ways to switch a promotion on.

use super::Line;
use rc_kernel::{Currency, Money, MoneyError, Quantity, Rounding, UnitPrice};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Amounts by currencies: a hundred hryvnias are not a hundred euros.
pub type Amounts = BTreeMap<String, Decimal>;

/// One that may work in this basket. Whether its dates and its limits allow it has been checked before.
#[derive(Clone, Debug)]
pub struct Promotion {
    pub id: Uuid,
    /// What the customer has typed, if it is switched on by a code.
    pub code: Option<String>,
    /// Those with a higher one go first.
    pub priority: i32,
    /// Of all with the same one only the best works.
    pub exclusive_group: Option<String>,
    pub conditions: Conditions,
    pub effect: Effect,
}

/// Everything has to be true. What is not named does not matter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Conditions {
    /// Of all goods in the basket before discounts, by currencies.
    #[schema(value_type = BTreeMap<String, String>)]
    pub min_total: Amounts,
    /// How many of the goods that it is for.
    #[schema(value_type = Option<String>)]
    pub min_qty: Option<Decimal>,
    /// What it is for. Empty: everything.
    pub goods: Selection,
    /// And what it is never for.
    pub except: Selection,
}
/// Any of these.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Selection {
    pub products: Vec<Uuid>,
    /// With everything inside of them.
    pub categories: Vec<Uuid>,
    pub brands: Vec<Uuid>,
}
impl Selection {
    pub fn is_empty(&self) -> bool {
        self.products.is_empty() && self.categories.is_empty() && self.brands.is_empty()
    }
    fn has(&self, l: &Line) -> bool {
        self.products.contains(&l.product)
            || l.brand.is_some_and(|b| self.brands.contains(&b))
            || l.categories.iter().any(|c| self.categories.contains(c))
    }
}
impl Conditions {
    pub(super) fn is_for(&self, l: &Line) -> bool {
        (self.goods.is_empty() || self.goods.has(l)) && !self.except.has(l)
    }
    /// Discounts on certain goods are counted before those on everything.
    pub(super) fn is_for_all(&self) -> bool {
        self.goods.is_empty() && self.except.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// Ten percent off.
    Percent {
        #[schema(value_type = String)]
        percent: Decimal,
    },
    /// A hundred off everything that it is for, together.
    Amount {
        #[schema(value_type = BTreeMap<String, String>)]
        amounts: Amounts,
    },
    /// Fifty off every piece.
    Each {
        #[schema(value_type = BTreeMap<String, String>)]
        amounts: Amounts,
    },
    /// Three for the price of two: of every `take` pieces `free` are free, and these are the cheapest ones.
    Free { take: u32, free: u32 },
    /// The delivery costs nothing. It works together with everything else.
    FreeDelivery {
        /// Ways of delivery that it is for. Empty: any.
        #[serde(default)]
        methods: Vec<Uuid>,
    },
}

/// Why it does not work, in words that the customer can do something about.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Refusal {
    /// There is nothing in the basket that it is for.
    NoGoods,
    /// The basket is too small by so much.
    MinTotal { left: Money },
    /// There are too few of these goods.
    MinQty { left: Decimal },
    /// It has no amount in this currency.
    Currency,
    /// Another one gives more, and they do not work together.
    Better,
    /// Others have made the goods free already.
    NothingLeft,
    /// It pays for another way of delivery.
    OtherDelivery,
}

/// The whole amount in cents, if there is one in this currency.
pub(super) fn amount(all: &Amounts, currency: Currency) -> Result<Option<Money>, MoneyError> {
    let Some(a) = all.get(currency.code()) else { return Ok(None) };
    let one = Quantity::new(Decimal::ONE)?;
    UnitPrice::new(*a, currency)?.extend(one, Rounding::HalfUp).map(Some)
}
