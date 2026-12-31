//! Money. Two different types, because their precision differs:
//! `UnitPrice` is a price per unit, up to six decimal places (a screw at 0.0375 UAH);
//! `Money` is what actually gets paid, a whole number of the currency's minor units.
//!
//! There is only one way from one to the other: [`UnitPrice::extend`]. There are deliberately no `+` and `-`
//! operators: `checked_add` returns an error on mismatched currencies and on overflow, and it cannot be missed.
#![deny(clippy::float_arithmetic, clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use serde::ser::SerializeStruct;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MoneyError {
    #[error("different currencies: {0} and {1}")]
    CurrencyMismatch(Currency, Currency),
    #[error("amount is too large")]
    Overflow,
    #[error("a currency is three uppercase Latin letters and 0 to 4 decimal places")]
    BadCurrency,
    #[error("too many decimal places")]
    TooPrecise,
}

/// A currency together with its number of decimal places: without that, "100" means nothing.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Currency {
    code: [u8; 3],
    exponent: u8,
}
impl Currency {
    /// `exponent` comes from the `currency` table: JPY 0, UAH 2, KWD 3.
    pub fn new(code: &str, exponent: u8) -> Result<Self, MoneyError> {
        match <[u8; 3]>::try_from(code.as_bytes()) {
            Ok(code) if code.iter().all(u8::is_ascii_uppercase) && exponent <= 4 => Ok(Currency { code, exponent }),
            _ => Err(MoneyError::BadCurrency),
        }
    }
    pub fn code(&self) -> &str {
        std::str::from_utf8(&self.code).unwrap_or_default()
    }
    pub fn exponent(&self) -> u8 {
        self.exponent
    }
}
impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}
impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    minor: i64,
    currency: Currency,
}

impl Money {
    pub fn new(minor: i64, currency: Currency) -> Self {
        Money { minor, currency }
    }
    pub fn zero(currency: Currency) -> Self {
        Money { minor: 0, currency }
    }
    pub fn minor(&self) -> i64 {
        self.minor
    }
    pub fn currency(&self) -> Currency {
        self.currency
    }
    pub fn is_zero(&self) -> bool {
        self.minor == 0
    }

    fn with(self, other: Money, op: fn(i64, i64) -> Option<i64>) -> Result<Money, MoneyError> {
        if self.currency != other.currency {
            return Err(MoneyError::CurrencyMismatch(self.currency, other.currency));
        }
        Ok(Money { minor: op(self.minor, other.minor).ok_or(MoneyError::Overflow)?, ..self })
    }
    pub fn checked_add(self, other: Money) -> Result<Money, MoneyError> {
        self.with(other, i64::checked_add)
    }
    pub fn checked_sub(self, other: Money) -> Result<Money, MoneyError> {
        self.with(other, i64::checked_sub)
    }
    pub fn checked_neg(self) -> Result<Money, MoneyError> {
        Ok(Money { minor: self.minor.checked_neg().ok_or(MoneyError::Overflow)?, ..self })
    }
    pub fn sum(currency: Currency, items: impl IntoIterator<Item = Money>) -> Result<Money, MoneyError> {
        items.into_iter().try_fold(Money::zero(currency), Money::checked_add)
    }

    /// Splits an amount in proportion to the weights so that the parts add up to exactly that amount: a discount
    /// across lines, shipping across shipments. Leftover cents go to those with the largest remainder, and on a tie
    /// to the earlier ones, so the result is always the same. If all weights are zero, splits evenly.
    pub fn allocate(self, weights: &[u64]) -> Vec<Money> {
        if weights.is_empty() {
            return Vec::new();
        }
        let equal = vec![1u64; weights.len()];
        let total: u128 = weights.iter().map(|w| u128::from(*w)).sum();
        let (weights, total) = if total == 0 { (&equal[..], weights.len() as u128) } else { (weights, total) };
        let amount = u128::from(self.minor.unsigned_abs());

        // amount <= 2^63, weight < 2^64: the product always fits in u128, and total is not zero.
        #[allow(clippy::arithmetic_side_effects)]
        let mut parts: Vec<(usize, u128, u128)> =
            weights.iter().enumerate().map(|(i, w)| (i, amount * u128::from(*w) / total, amount * u128::from(*w) % total)).collect();
        let given: u128 = parts.iter().map(|p| p.1).sum();
        let left = usize::try_from(amount.saturating_sub(given)).unwrap_or(0);
        parts.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        for p in parts.iter_mut().take(left) {
            p.1 = p.1.saturating_add(1);
        }
        parts.sort_by_key(|p| p.0);
        parts
            .into_iter()
            .map(|(_, share, _)| {
                // Through i128, because i64::MIN has no positive counterpart.
                let share = i128::try_from(share).unwrap_or(i128::MAX);
                let signed = if self.minor < 0 { share.saturating_neg() } else { share };
                Money { minor: i64::try_from(signed).unwrap_or(self.minor), ..self }
            })
            .collect()
    }
}
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", Decimal::new(self.minor, u32::from(self.currency.exponent)), self.currency)
    }
}
impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
/// `{"minor": 14990, "currency": "UAH"}`. Cannot be read back: only the database knows the number of places.
impl Serialize for Money {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_struct("Money", 2)?;
        m.serialize_field("minor", &self.minor)?;
        m.serialize_field("currency", self.currency.code())?;
        m.end()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// Half away from zero: 0.125 → 0.13. The usual choice for receipts.
    HalfUp,
    /// Half to even: 0.125 → 0.12. Does not accumulate error.
    HalfEven,
}
impl From<Rounding> for RoundingStrategy {
    fn from(r: Rounding) -> Self {
        match r {
            Rounding::HalfUp => RoundingStrategy::MidpointAwayFromZero,
            Rounding::HalfEven => RoundingStrategy::MidpointNearestEven,
        }
    }
}

fn fits(value: Decimal, digits: u32) -> Result<Decimal, MoneyError> {
    let v = value.normalize();
    if v.scale() <= digits { Ok(v) } else { Err(MoneyError::TooPrecise) }
}

/// Quantity: pieces, meters, kilograms. Up to three decimal places, like `numeric(14,3)` in the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quantity(Decimal);
impl Quantity {
    pub fn new(value: Decimal) -> Result<Self, MoneyError> {
        if value.abs() >= Decimal::from(100_000_000_000_i64) {
            return Err(MoneyError::Overflow);
        }
        fits(value, 3).map(Quantity)
    }
    pub fn value(&self) -> Decimal {
        self.0
    }
}

/// Price per unit. Up to six decimal places, like `numeric(20,6)` in the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitPrice {
    amount: Decimal,
    currency: Currency,
}
impl UnitPrice {
    pub fn new(amount: Decimal, currency: Currency) -> Result<Self, MoneyError> {
        if amount.abs() >= Decimal::from(100_000_000_000_000_i64) {
            return Err(MoneyError::Overflow);
        }
        Ok(UnitPrice { amount: fits(amount, 6)?, currency })
    }
    pub fn amount(&self) -> Decimal {
        self.amount
    }
    pub fn currency(&self) -> Currency {
        self.currency
    }
    /// Price × quantity → line total. Rounding happens here and nowhere else.
    pub fn extend(&self, quantity: Quantity, rounding: Rounding) -> Result<Money, MoneyError> {
        let exponent = u32::from(self.currency.exponent);
        let minor = self
            .amount
            .checked_mul(quantity.0)
            .and_then(|v| v.checked_mul(Decimal::from(10_u32.pow(exponent))))
            .ok_or(MoneyError::Overflow)?
            .round_dp_with_strategy(0, rounding.into())
            .to_i64()
            .ok_or(MoneyError::Overflow)?;
        Ok(Money { minor, currency: self.currency })
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cur(code: &str, exponent: u8) -> Currency {
        Currency::new(code, exponent).unwrap()
    }
    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn rounds_once_by_currency() {
        let cases = [
            ("0.0375", "100", "UAH", 2, Rounding::HalfUp, 375),
            ("0.125", "1", "UAH", 2, Rounding::HalfUp, 13),
            ("0.125", "1", "UAH", 2, Rounding::HalfEven, 12),
            ("-0.125", "1", "UAH", 2, Rounding::HalfUp, -13),
            ("199.9", "0.755", "UAH", 2, Rounding::HalfUp, 15092),
            ("150", "3", "JPY", 0, Rounding::HalfUp, 450),
            ("1.2345", "2", "KWD", 3, Rounding::HalfUp, 2469),
        ];
        for (price, qty, code, exp, rounding, minor) in cases {
            let got = UnitPrice::new(dec(price), cur(code, exp)).unwrap().extend(Quantity::new(dec(qty)).unwrap(), rounding).unwrap();
            assert_eq!(got.minor(), minor, "{price} × {qty} {code}");
        }
    }

    #[test]
    fn refuses_to_mix_or_overflow() {
        let (uah, eur) = (cur("UAH", 2), cur("EUR", 2));
        assert_eq!(Money::new(1, uah).checked_add(Money::new(1, eur)), Err(MoneyError::CurrencyMismatch(uah, eur)));
        assert_eq!(Money::new(i64::MAX, uah).checked_add(Money::new(1, uah)), Err(MoneyError::Overflow));
        assert_eq!(Money::new(i64::MIN, uah).checked_neg(), Err(MoneyError::Overflow));
        assert_eq!(UnitPrice::new(dec("0.1234567"), uah), Err(MoneyError::TooPrecise));
        assert!(UnitPrice::new(dec("0.1200000"), uah).is_ok(), "trailing zeros add no precision");
        assert_eq!(Quantity::new(dec("1.0001")), Err(MoneyError::TooPrecise));
        assert!(Currency::new("uah", 2).is_err() && Currency::new("UAHH", 2).is_err());
    }

    #[test]
    fn shows_and_serializes() {
        assert_eq!(Money::new(14990, cur("UAH", 2)).to_string(), "149.90 UAH");
        assert_eq!(Money::new(-5, cur("UAH", 2)).to_string(), "-0.05 UAH");
        assert_eq!(serde_json::to_string(&Money::new(14990, cur("UAH", 2))).unwrap(), r#"{"minor":14990,"currency":"UAH"}"#);
    }

    #[test]
    fn allocation_examples() {
        let split = |minor, w: &[u64]| Money::new(minor, cur("UAH", 2)).allocate(w).iter().map(Money::minor).collect::<Vec<_>>();
        assert_eq!(split(100, &[1, 1, 1]), [34, 33, 33]);
        assert_eq!(split(-100, &[1, 1, 1]), [-34, -33, -33]);
        assert_eq!(split(5, &[0, 0]), [3, 2]);
        assert_eq!(split(5, &[0, 1]), [0, 5]);
        assert_eq!(split(5, &[]), Vec::<i64>::new());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        /// However you split, no cent vanishes or appears, and each share is less than one cent off the exact one.
        #[test]
        fn allocation_never_loses_a_cent(minor in prop_oneof![9 => any::<i64>(), 1 => Just(i64::MIN), 1 => Just(i64::MAX)], weights in prop::collection::vec(any::<u64>(), 1..40)) {
            let whole = Money::new(minor, cur("UAH", 2));
            let parts = whole.allocate(&weights);
            prop_assert_eq!(parts.iter().map(|p| i128::from(p.minor())).sum::<i128>(), i128::from(minor));
            let total: u128 = weights.iter().map(|w| u128::from(*w)).sum();
            #[allow(clippy::manual_checked_ops)]
            if total > 0 {
                for (p, w) in parts.iter().zip(&weights) {
                    let floor = u128::from(minor.unsigned_abs()) * u128::from(*w) / total;
                    let got = u128::from(p.minor().unsigned_abs());
                    prop_assert!(got == floor || got == floor + 1);
                    prop_assert!(p.minor() == 0 || (p.minor() < 0) == (minor < 0));
                }
            }
        }

        #[test]
        fn addition_is_reversible(a in any::<i64>(), b in any::<i64>()) {
            let c = cur("EUR", 2);
            if let Ok(sum) = Money::new(a, c).checked_add(Money::new(b, c)) {
                prop_assert_eq!(sum.checked_sub(Money::new(b, c)).unwrap().minor(), a);
            }
        }
    }
}
