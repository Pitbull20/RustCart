//! Taxes in prices.

use rc_kernel::{MoneyError, UnitPrice};
use rust_decimal::{Decimal, RoundingStrategy};

/// Whether a price has the tax inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tax {
    Included,
    Excluded,
}
impl Tax {
    pub fn included(yes: bool) -> Self {
        if yes { Tax::Included } else { Tax::Excluded }
    }
}

/// The price as it is shown to a visitor. `percent` is the sum of all rates.
///
/// A price that does not have to be recalculated is shown exactly as it is written. A recalculated one gets as many
/// decimal places as money has, or as many as the owner has used: a screw at 0.0375 does not become 0.05.
pub fn shown(price: UnitPrice, percent: Decimal, written: Tax, wanted: Tax) -> Result<UnitPrice, MoneyError> {
    if written == wanted || percent.is_zero() {
        return Ok(price);
    }
    let factor = percent.checked_div(Decimal::ONE_HUNDRED).and_then(|p| p.checked_add(Decimal::ONE)).ok_or(MoneyError::Overflow)?;
    let amount = match wanted {
        Tax::Included => price.amount().checked_mul(factor),
        Tax::Excluded => price.amount().checked_div(factor),
    };
    let places = price.amount().scale().max(price.currency().exponent().into());
    let rounded = amount.ok_or(MoneyError::Overflow)?.round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero);
    UnitPrice::new(rounded, price.currency())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rc_kernel::Currency;

    fn price(text: &str, currency: &str, exponent: u8) -> UnitPrice {
        UnitPrice::new(text.parse().unwrap(), Currency::new(currency, exponent).unwrap()).unwrap()
    }
    fn show(text: &str, percent: i64, written: Tax, wanted: Tax) -> String {
        shown(price(text, "UAH", 2), percent.into(), written, wanted).unwrap().amount().to_string()
    }

    #[test]
    fn tax_is_added_or_taken_away_only_when_needed() {
        use Tax::*;
        assert_eq!(show("149.90", 20, Included, Included), "149.9", "as written");
        assert_eq!(show("149.90", 20, Excluded, Included), "179.88");
        assert_eq!(show("120", 20, Included, Excluded), "100");
        assert_eq!(show("10.01", 20, Excluded, Included), "12.01", "12.012");
        assert_eq!(show("10", 0, Excluded, Included), "10");
        assert_eq!(show("0.0375", 20, Excluded, Included), "0.045", "small prices keep their precision");
        assert_eq!(shown(price("1999", "JPY", 0), 10.into(), Excluded, Included).unwrap().amount().to_string(), "2199", "2198.9");
    }

    proptest! {
        #[test]
        fn there_and_back_is_not_further_than_one_step(cents in 0i64..100_000_000, percent in 0i64..100) {
            let p = UnitPrice::new(Decimal::new(cents, 2), Currency::new("UAH", 2).unwrap()).unwrap();
            let with = shown(p, percent.into(), Tax::Excluded, Tax::Included).unwrap();
            prop_assert!(with.amount() >= p.amount());
            let back = shown(with, percent.into(), Tax::Included, Tax::Excluded).unwrap();
            prop_assert!((back.amount() - p.amount()).abs() <= Decimal::new(1, 2));
        }

        #[test]
        fn a_dearer_thing_never_looks_cheaper(a in 0i64..10_000_000, b in 0i64..10_000_000, percent in 0i64..100) {
            let p = |c: i64| UnitPrice::new(Decimal::new(c, 2), Currency::new("UAH", 2).unwrap()).unwrap();
            let s = |c: i64| shown(p(c), percent.into(), Tax::Excluded, Tax::Included).unwrap().amount();
            prop_assert_eq!(a <= b, s(a) <= s(b) && a <= b);
        }
    }
}
