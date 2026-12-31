//! What of a category or of the results of a search fits the filters, in which order it goes, and how much there would
//! be with every other filter. No database here: see `stock`.

use super::Visit;
use super::filter::{Chosen, Range, Test};
use super::shelf::SortBy;
use super::stock::{Facet, Goods, Group, Item};
use rust_decimal::Decimal;
use std::cmp::Reverse;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Default)]
pub(super) struct Listed {
    /// Everything that fits, in its order. By name only the database can put in order: it knows all alphabets.
    pub ids: Vec<Uuid>,
    /// How many there are without filters.
    pub whole: usize,
    /// How many products there would be if only this had been chosen in its group.
    pub counts: HashMap<Facet, i64>,
    /// The least and the most of a price or of a number, whatever has been chosen in its own group.
    pub bounds: HashMap<Group, (Decimal, Decimal)>,
}

/// A group of filters with numbers instead of facets.
enum Rule {
    AnyOf(Vec<u32>),
    Number(Uuid, Range),
    Price(Range),
}
impl Rule {
    fn fits(&self, item: &Item, cost: Option<Decimal>) -> bool {
        match self {
            Rule::AnyOf(any) => has_any(&item.facets, any),
            Rule::Number(of, range) => item.numbers.iter().any(|(a, n)| a == of && range.holds(*n)),
            Rule::Price(range) => cost.is_some_and(|c| range.holds(c)),
        }
    }
}
fn has_any(have: &[u32], any: &[u32]) -> bool {
    have.iter().any(|f| any.contains(f))
}

/// Of how many conditions something fails, and which one, if it is the only one.
fn failed<T>(all: &[(Group, T)], fits: impl Fn(&T) -> bool) -> Failed {
    let mut bad = all.iter().filter(|(_, t)| !fits(t)).map(|x| x.0);
    match (bad.next(), bad.next()) {
        (None, _) => Failed::Nothing,
        (Some(g), None) => Failed::Only(g),
        _ => Failed::More,
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Failed {
    Nothing,
    Only(Group),
    More,
}
impl Failed {
    /// Whether it would be on the list if something else were chosen in this group.
    fn counts_for(self, group: Group) -> bool {
        self == Failed::Nothing || self == Failed::Only(group)
    }
}

/// `from`: places of products, each with a number that says how early it goes by itself.
pub(super) fn list(goods: &Goods, v: &Visit, from: &[(u32, f64)], chosen: &Chosen, sort: SortBy) -> Listed {
    let numbers = |all: &[Facet]| all.iter().filter_map(|f| goods.number(*f)).collect::<Vec<u32>>();
    let rule = |(group, test): &(Group, Test)| {
        let rule = match test {
            Test::AnyOf(all) => Rule::AnyOf(numbers(all)),
            Test::Number(of, range) => Rule::Number(*of, *range),
            Test::Price(range) => Rule::Price(*range),
        };
        (*group, rule)
    };
    let rules: Vec<(Group, Rule)> = chosen.tests.iter().map(rule).collect();
    let options: Vec<(Group, Vec<u32>)> = chosen.options.iter().map(|(g, all)| (*g, numbers(all))).collect();
    let groups: Vec<Group> = goods.facets().iter().map(|f| f.group()).collect();
    let mut counts = vec![0i64; groups.len()];
    let mut out = Listed::default();
    let mut rows = Vec::new();
    let mut of_variants = Vec::new();
    for (place, item) in from.iter().filter_map(|(p, n)| Some((*n, goods.item(*p)?))).filter(|x| x.1.on_sale(v.front.id, v.now)) {
        out.whole += 1;
        // Exactly what is written on the card. A price that cannot be shown is no price.
        let cost = item.prices.iter().find(|p| p.list == v.list).and_then(|p| v.price(p.amount, p.tax_class).ok()).map(|p| p.amount());
        let rest = failed(&rules, |r| r.fits(item, cost));
        // All options have to meet in one variant.
        let variant = options.is_empty() || item.variants.iter().any(|x| options.iter().all(|(_, any)| has_any(x, any)));
        if variant {
            for &f in &item.facets {
                let group = groups[f as usize];
                let apart = matches!(group, Group::Option(_)) && !options.is_empty();
                if !apart && rest.counts_for(group) {
                    counts[f as usize] += 1;
                }
            }
            let numbers = item.numbers.iter().map(|(of, n)| (Group::Attribute(*of), *n));
            for (group, n) in numbers.chain(cost.map(|c| (Group::Price, c))).filter(|x| rest.counts_for(x.0)) {
                let b = out.bounds.entry(group).or_insert((n, n));
                *b = (b.0.min(n), b.1.max(n));
            }
        }
        if rest != Failed::Nothing {
            continue;
        }
        if !options.is_empty() {
            // With red chosen, sizes are those that red things have.
            of_variants.clear();
            for x in &item.variants {
                let rest = failed(&options, |any| has_any(x, any));
                of_variants.extend(x.iter().copied().filter(|f| rest.counts_for(groups[*f as usize])));
            }
            of_variants.sort_unstable();
            of_variants.dedup();
            of_variants.iter().for_each(|f| counts[*f as usize] += 1);
        }
        if variant {
            rows.push((place, cost, item.id));
        }
    }
    // Ids grow with time. The last part makes the order the same every time.
    match sort {
        SortBy::Own => rows.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(b.2.cmp(&a.2))),
        SortBy::Newest | SortBy::Name => rows.sort_unstable_by_key(|r| Reverse(r.2)),
        SortBy::Cheapest => rows.sort_unstable_by_key(|r| (r.1.is_none(), r.1, Reverse(r.2))),
        SortBy::Dearest => rows.sort_unstable_by_key(|r| Reverse((r.1, r.2))),
    }
    out.ids = rows.into_iter().map(|r| r.2).collect();
    out.counts = goods.facets().iter().copied().zip(counts).filter(|c| c.1 > 0).collect();
    out
}
