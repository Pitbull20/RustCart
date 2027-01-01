//! How many of a thing can be bought at once.

use rust_decimal::Decimal;

/// Rules of a product together with what there is of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min: Decimal,
    /// Then by so many: `min`, `min + step`, `min + 2 × step`.
    pub step: Decimal,
    pub max: Option<Decimal>,
    /// What can still be sold. `None`: nobody counts.
    pub left: Option<Decimal>,
}
impl Limits {
    /// The nearest number that can be bought: not less than asked for, unless there are not so many. `None`: not even
    /// the least one.
    pub fn fit(&self, wanted: Decimal) -> Option<Decimal> {
        let top = match (self.max, self.left) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let steps = |upto: Decimal| upto.checked_sub(self.min)?.checked_div(self.step);
        let at = |n: Decimal| n.checked_mul(self.step)?.checked_add(self.min);
        let most = match top {
            Some(top) if top < self.min => return None,
            Some(top) => Some(steps(top)?.floor()),
            None => None,
        };
        let n = steps(wanted.max(self.min))?.ceil();
        at(most.map_or(n, |m| n.min(m)))
    }
    /// Whether exactly this many can be bought.
    pub fn allow(&self, qty: Decimal) -> bool {
        self.fit(qty) == Some(qty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }
    fn limits(min: &str, step: &str, max: Option<&str>, left: Option<&str>) -> Limits {
        Limits { min: dec(min), step: dec(step), max: max.map(dec), left: left.map(dec) }
    }

    #[test]
    fn the_nearest_possible_number_is_found() {
        let fit = |l: Limits, n: &str| l.fit(dec(n)).map(|n| n.normalize().to_string());
        let some = |s: &str| Some(s.to_string());
        let plain = limits("1", "1", None, None);
        assert_eq!((fit(plain, "3"), fit(plain, "0"), fit(plain, "2.5")), (some("3"), some("1"), some("3")));
        let sixes = limits("6", "6", Some("20"), None);
        assert_eq!((fit(sixes, "1"), fit(sixes, "7"), fit(sixes, "100")), (some("6"), some("12"), some("18")));
        let few = limits("1", "1", None, Some("2"));
        assert_eq!(
            (fit(few, "5"), fit(limits("1", "1", None, Some("0")), "1"), fit(limits("3", "1", None, Some("2")), "3")),
            (some("2"), None, None)
        );
        let cloth = limits("0.5", "0.1", None, Some("3.25"));
        assert_eq!((fit(cloth, "0.75"), fit(cloth, "9")), (some("0.8"), some("3.2")));
    }

    proptest! {
        #[test]
        fn what_is_found_can_be_bought(min in 1i64..5000, step in 1i64..3000, max in prop::option::of(1i64..100_000), left in prop::option::of(-10i64..100_000), wanted in 0i64..200_000) {
            let d = |n: i64| Decimal::new(n, 3);
            let l = Limits { min: d(min), step: d(step), max: max.map(d), left: left.map(d) };
            match l.fit(d(wanted)) {
                None => prop_assert!(max.is_some_and(|m| m < min) || left.is_some_and(|n| n < min)),
                Some(n) => {
                    prop_assert!(l.allow(n) && n >= l.min && ((n - l.min) % l.step).is_zero());
                    prop_assert!(l.max.is_none_or(|m| n <= m) && l.left.is_none_or(|x| n <= x));
                }
            }
        }
    }
}
