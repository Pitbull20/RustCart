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

/// What stays the same when a customer lives where other taxes are. It matters only for prices with the tax inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Same {
    /// What the customer pays, whatever part of it goes to the state.
    Price,
    /// What is left to the shop.
    Net,
}
/// The same price for somebody who pays `there` percent instead of the `home` ones that are in the catalogue.
pub fn away(price: UnitPrice, home: Decimal, there: Decimal, written: Tax, wanted: Tax, same: Same) -> Result<UnitPrice, MoneyError> {
    if home == there || wanted == Tax::Excluded || same == Same::Price {
        return shown(price, home, written, wanted);
    }
    let whole = |percent: Decimal| percent.checked_add(Decimal::ONE_HUNDRED).ok_or(MoneyError::Overflow);
    let net = match written {
        Tax::Excluded => Some(price.amount()),
        Tax::Included => price.amount().checked_mul(Decimal::ONE_HUNDRED).and_then(|p| p.checked_div(whole(home).ok()?)),
    };
    let amount = net.and_then(|n| n.checked_mul(whole(there).ok()?)).and_then(|p| p.checked_div(Decimal::ONE_HUNDRED));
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

    #[test]
    fn a_price_goes_abroad() {
        use Tax::*;
        let to = |there: i64, written, wanted, same| {
            away(price("120", "UAH", 2), 20.into(), there.into(), written, wanted, same).unwrap().amount().normalize().to_string()
        };
        assert_eq!(to(19, Included, Included, Same::Price), "120", "the customer pays what is written");
        assert_eq!(to(19, Included, Included, Same::Net), "119", "100 and 19 %");
        assert_eq!(to(0, Included, Included, Same::Net), "100", "nobody pays the tax of a country that the goods leave");
        assert_eq!((to(19, Included, Excluded, Same::Price), to(19, Included, Excluded, Same::Net)), ("100".into(), "100".into()));
        assert_eq!(to(19, Excluded, Included, Same::Net), "142.8", "120 and 19 %");
        assert_eq!(to(20, Included, Included, Same::Net), "120");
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
