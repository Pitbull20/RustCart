//! From which places the goods of an order are taken.

use rust_decimal::Decimal;
use std::cmp::Reverse;

/// A place where a thing lies.
#[derive(Clone, Copy, Debug)]
pub struct Shelf {
    /// What is there and has not been promised to anybody. Less than nothing if somebody has counted fewer than are sold.
    pub free: Decimal,
    /// How many more may be sold before they come.
    pub backorder: Decimal,
}
impl Shelf {
    fn most(&self) -> Decimal {
        self.free.saturating_add(self.backorder)
    }
}

/// How many to take from which of them. The owner's favourite goes first. `None` if all of them together have fewer.
///
/// As few parcels as possible, and what is already there before what is still to come.
pub fn pick(shelves: &[Shelf], wanted: Decimal) -> Option<Vec<(usize, Decimal)>> {
    for has in [|s: &Shelf| s.free, Shelf::most] {
        if let Some(n) = shelves.iter().position(|s| has(s) >= wanted) {
            return Some(vec![(n, wanted)]);
        }
        let mut order: Vec<(usize, Decimal)> = shelves.iter().map(has).enumerate().filter(|s| s.1 > Decimal::ZERO).collect();
        order.sort_by_key(|(n, there)| (Reverse(*there), *n));
        let (mut out, mut left) = (Vec::new(), wanted);
        for (n, there) in order {
            let now = there.min(left);
            out.push((n, now));
            left = left.saturating_sub(now);
            if left <= Decimal::ZERO {
                return Some(out);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn shelf(free: i64, backorder: i64) -> Shelf {
        Shelf { free: free.into(), backorder: backorder.into() }
    }
    fn picked(shelves: &[Shelf], wanted: i64) -> Option<Vec<(usize, i64)>> {
        use rust_decimal::prelude::ToPrimitive;
        pick(shelves, wanted.into()).map(|p| p.into_iter().map(|(n, q)| (n, q.to_i64().unwrap())).collect())
    }

    #[test]
    fn one_parcel_is_better_than_two() {
        let two = [shelf(3, 0), shelf(10, 0)];
        assert_eq!(picked(&two, 3), Some(vec![(0, 3)]), "the favourite one");
        assert_eq!(picked(&two, 5), Some(vec![(1, 5)]), "the only one that has all of them");
        assert_eq!(picked(&two, 12), Some(vec![(1, 10), (0, 2)]));
        assert_eq!(picked(&two, 14), None);
        assert_eq!(picked(&[], 1), None);
    }

    #[test]
    fn what_is_there_goes_before_what_will_come() {
        assert_eq!(picked(&[shelf(0, 9), shelf(1, 0)], 1), Some(vec![(1, 1)]));
        assert_eq!(picked(&[shelf(0, 9), shelf(1, 0)], 2), Some(vec![(0, 2)]));
        assert_eq!(picked(&[shelf(-2, 3), shelf(0, 0)], 2), None, "two of them are promised already");
    }

    proptest! {
        #[test]
        fn nothing_is_taken_from_where_it_is_not(all in prop::collection::vec((-5i64..20, 0i64..10), 0..6), wanted in 1i64..40) {
            let shelves: Vec<Shelf> = all.iter().map(|(f, b)| shelf(*f, *b)).collect();
            let most: i64 = all.iter().map(|(f, b)| (f + b).max(0)).sum();
            let found = picked(&shelves, wanted);
            prop_assert_eq!(found.is_some(), most >= wanted);
            let found = found.unwrap_or_default();
            prop_assert!(found.iter().all(|(n, q)| *q > 0 && *q <= all[*n].0 + all[*n].1));
            prop_assert!(found.is_empty() || found.iter().map(|p| p.1).sum::<i64>() == wanted);
        }
    }
}
