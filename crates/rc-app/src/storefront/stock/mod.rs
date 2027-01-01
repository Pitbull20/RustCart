//! What is on sale, in memory: everything by which products are listed, filtered and counted.
//!
//! A section may have tens of thousands of products, and beside every filter there is a number of those that it would
//! leave. The database needs a tenth of a second and more for that, and here it takes a few milliseconds. The truth is
//! still in the database: before every answer it is asked what has changed since the last time, so any process sees
//! everything that has been saved by then.

mod load;

use crate::error::Result;
use load::{News, changes, load};
use rc_db::Time;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::{PoisonError, RwLock};
use uuid::Uuid;

/// Something that a product has or does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Facet {
    Brand(Uuid),
    Option { of: Uuid, value: Uuid },
    Choice { of: Uuid, choice: Uuid },
    Flag { of: Uuid, yes: bool },
}
/// Things of one kind: any of the chosen ones will do, but every group has to be satisfied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Group {
    Price,
    Brand,
    Option(Uuid),
    Attribute(Uuid),
}
impl Facet {
    pub fn group(self) -> Group {
        match self {
            Facet::Brand(_) => Group::Brand,
            Facet::Option { of, .. } => Group::Option(of),
            Facet::Choice { of, .. } | Facet::Flag { of, .. } => Group::Attribute(of),
        }
    }
}

/// One product as lists see it. Facets are their numbers in `Goods::facets`.
#[derive(Debug)]
pub(super) struct Item {
    pub id: Uuid,
    /// Including those of all variants. Each once.
    pub facets: Box<[u32]>,
    /// Values of options, for each variant that is on sale apart: red S and blue M do not make red M.
    pub variants: Box<[Box<[u32]>]>,
    /// Attributes that are numbers.
    pub numbers: Box<[(Uuid, Decimal)]>,
    pub stores: Box<[OnSale]>,
    pub prices: Box<[Cheapest]>,
    /// With its place there.
    pub categories: Box<[(Uuid, i32)]>,
    /// What languages it is described in: a bit for each of `Goods::locales`.
    pub locales: u64,
}
/// The same as it comes from the database.
#[derive(Debug, Default)]
struct Draft {
    id: Uuid,
    facets: Vec<Facet>,
    variants: Vec<(Uuid, Vec<Facet>)>,
    numbers: Vec<(Uuid, Decimal)>,
    stores: Vec<OnSale>,
    prices: Vec<Cheapest>,
    categories: Vec<(Uuid, i32)>,
    locales: Vec<String>,
}
#[derive(Debug)]
pub(super) struct OnSale {
    pub store: Uuid,
    pub from: Time,
    pub until: Option<Time>,
}
#[derive(Debug)]
pub(super) struct Cheapest {
    pub list: Uuid,
    pub amount: Decimal,
    pub tax_class: Uuid,
    /// There is an old price to show next to it.
    pub was_higher: bool,
}
impl Item {
    pub fn on_sale(&self, store: Uuid, now: Time) -> bool {
        self.stores.iter().any(|s| s.store == store && s.from <= now && s.until.is_none_or(|u| u > now))
    }
}

#[derive(Default)]
pub(super) struct Goods {
    /// A product keeps its place while it lives.
    items: Vec<Option<Item>>,
    places: HashMap<Uuid, u32>,
    free: Vec<u32>,
    categories: HashMap<Uuid, HashMap<u32, i32>>,
    facets: Vec<Facet>,
    numbers: HashMap<Facet, u32>,
    locales: Vec<String>,
    /// How many products are described in each set of languages.
    described: HashMap<u64, usize>,
}
impl Goods {
    pub fn item(&self, place: u32) -> Option<&Item> {
        self.items.get(place as usize)?.as_ref()
    }
    pub fn facets(&self) -> &[Facet] {
        &self.facets
    }
    /// `None` if no product has ever had it.
    pub fn number(&self, f: Facet) -> Option<u32> {
        self.numbers.get(&f).copied()
    }
    /// Each product once, with the best place that it has in these categories.
    pub fn in_categories(&self, ids: &[Uuid]) -> Vec<(u32, f64)> {
        let all = ids.iter().filter_map(|c| self.categories.get(c)).flatten();
        let mut all: Vec<(u32, i32)> = all.map(|(p, position)| (*p, *position)).collect();
        all.sort_unstable();
        all.dedup_by_key(|x| x.0);
        all.into_iter().map(|(p, position)| (p, position.into())).collect()
    }
    /// They have no order of their own.
    pub fn of_brand(&self, id: Uuid) -> Vec<(u32, f64)> {
        let Some(facet) = self.number(Facet::Brand(id)) else { return vec![] };
        let of_it = |(place, item): (usize, &Option<Item>)| item.as_ref()?.facets.contains(&facet).then_some((place as u32, 0.0));
        self.items.iter().enumerate().filter_map(of_it).collect()
    }
    /// Those that something is on sale of here, and how many things.
    pub fn brands(&self, store: Uuid, now: Time) -> Vec<(Uuid, i64)> {
        let mut counts: HashMap<Uuid, i64> = HashMap::new();
        for i in self.items.iter().flatten().filter(|i| i.on_sale(store, now)) {
            let of = i.facets.iter().filter_map(|f| if let Facet::Brand(b) = self.facets[*f as usize] { Some(b) } else { None });
            of.for_each(|b| *counts.entry(b).or_default() += 1);
        }
        counts.into_iter().collect()
    }
    /// Others of the same categories.
    pub fn neighbours(&self, id: Uuid, store: Uuid, now: Time, limit: usize) -> Vec<Uuid> {
        let Some(item) = self.places.get(&id).and_then(|p| self.item(*p)) else { return vec![] };
        let categories: Vec<Uuid> = item.categories.iter().map(|c| c.0).collect();
        self.first_of(&categories, store, now, limit + 1).into_iter().filter(|x| *x != id).take(limit).collect()
    }
    /// The latest ones that are on sale here. Ids grow with time.
    pub fn newest(&self, store: Uuid, now: Time, limit: usize, fits: impl Fn(&Item) -> bool) -> Vec<Uuid> {
        let mut best: BinaryHeap<Reverse<Uuid>> = BinaryHeap::with_capacity(limit + 1);
        for i in self.items.iter().flatten() {
            if (best.len() < limit || best.peek().is_some_and(|worst| i.id > worst.0)) && i.on_sale(store, now) && fits(i) {
                best.push(Reverse(i.id));
                if best.len() > limit {
                    best.pop();
                }
            }
        }
        best.into_sorted_vec().into_iter().map(|r| r.0).collect()
    }
    /// The same order as in the category itself.
    pub fn first_of(&self, categories: &[Uuid], store: Uuid, now: Time, limit: usize) -> Vec<Uuid> {
        let here = self.in_categories(categories).into_iter().filter_map(|(p, n)| Some((n, self.item(p)?)));
        let mut all: Vec<(f64, Uuid)> = here.filter(|x| x.1.on_sale(store, now)).map(|(n, i)| (n, i.id)).collect();
        let earlier = |a: &(f64, Uuid), b: &(f64, Uuid)| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1));
        // There may be tens of thousands, and only a few are needed.
        if all.len() > limit {
            all.select_nth_unstable_by(limit, earlier);
            all.truncate(limit);
        }
        all.sort_unstable_by(earlier);
        all.into_iter().map(|x| x.1).collect()
    }
    /// Those of them that can be bought here now.
    pub fn on_sale(&self, ids: &[Uuid], store: Uuid, now: Time, limit: usize) -> Vec<Uuid> {
        let there = |id: &&Uuid| self.places.get(id).and_then(|p| self.item(*p)).is_some_and(|i| i.on_sale(store, now));
        ids.iter().filter(there).take(limit).copied().collect()
    }
    /// The better the rank, the earlier the place.
    pub fn found(&self, ranks: &[(Uuid, f32)]) -> Vec<(u32, f64)> {
        ranks.iter().filter_map(|(id, rank)| Some((*self.places.get(id)?, -f64::from(*rank)))).collect()
    }

    /// Products that are described in none of these languages, and the languages that they are described in. They are
    /// shown in their own.
    pub fn foreign(&self, locales: &[String]) -> (Vec<Uuid>, Vec<String>) {
        let known = |l: &String| self.locales.iter().position(|x| x == l);
        let ours = locales.iter().filter_map(known).fold(0u64, |all, n| all | 1 << n);
        let theirs = self.described.iter().filter(|(l, n)| *l & ours == 0 && **n > 0).fold(0, |all, (l, _)| all | l);
        if theirs == 0 {
            return Default::default();
        }
        let products = self.items.iter().flatten().filter(|i| i.locales & ours == 0).map(|i| i.id).collect();
        (products, self.locales.iter().enumerate().filter(|(n, _)| theirs & 1 << n != 0).map(|(_, l)| l.clone()).collect())
    }

    fn remove(&mut self, id: Uuid) {
        let Some(place) = self.places.remove(&id) else { return };
        self.free.push(place);
        let Some(item) = self.items[place as usize].take() else { return };
        if let Some(n) = self.described.get_mut(&item.locales) {
            *n -= 1;
        }
        for (c, _) in &item.categories {
            if let Some(all) = self.categories.get_mut(c) {
                all.remove(&place);
            }
        }
    }
    fn put(&mut self, new: Draft) {
        self.remove(new.id);
        let place = self.free.pop().unwrap_or_else(|| {
            self.items.push(None);
            self.items.len() as u32 - 1
        });
        self.places.insert(new.id, place);
        for (c, position) in &new.categories {
            self.categories.entry(*c).or_default().insert(place, *position);
        }
        let mut number = |f: &Facet| {
            *self.numbers.entry(*f).or_insert_with(|| {
                self.facets.push(*f);
                self.facets.len() as u32 - 1
            })
        };
        let mut item = Item {
            id: new.id,
            facets: new.facets.iter().map(&mut number).collect(),
            variants: new.variants.iter().map(|(_, all)| all.iter().map(&mut number).collect()).collect(),
            numbers: new.numbers.into(),
            stores: new.stores.into(),
            prices: new.prices.into(),
            categories: new.categories.into(),
            locales: 0,
        };
        for l in new.locales {
            let known = self.locales.iter().position(|x| *x == l);
            let n = known.unwrap_or_else(|| {
                self.locales.push(l);
                self.locales.len() - 1
            });
            // Nobody sells in more than 64 languages.
            item.locales |= 1u64.checked_shl(n as u32).unwrap_or_default();
        }
        *self.described.entry(item.locales).or_default() += 1;
        self.items[place as usize] = Some(item);
    }
}

/// Which changes are already in the memory. Transactions do not finish in the order in which they begin, so it is not
/// enough to remember the last one: everything before `horizon` has finished and is here, and what is here of the
/// rest is listed.
#[derive(Default)]
struct Seen {
    horizon: u64,
    later: HashMap<Uuid, u64>,
}
impl Seen {
    fn has(&self, (id, change): &(Uuid, u64)) -> bool {
        self.later.get(id) == Some(change)
    }
    fn add(&mut self, news: &News) {
        self.later.extend(news.changed.iter().copied());
        self.horizon = self.horizon.max(news.horizon);
        self.later.retain(|_, change| *change >= self.horizon);
    }
}

/// One for the whole process.
#[derive(Default)]
pub struct Stock {
    /// `None` until somebody has asked for the first time.
    memory: RwLock<Option<(Goods, Seen)>>,
    /// For those who bring news.
    turn: tokio::sync::Mutex<()>,
}
impl Stock {
    /// What there is as of the last `catch_up`.
    pub(super) fn look<T>(&self, f: impl FnOnce(&Goods) -> T) -> T {
        let nothing = Goods::default();
        let memory = self.memory.read().unwrap_or_else(PoisonError::into_inner);
        f(memory.as_ref().map_or(&nothing, |m| &m.0))
    }
    /// Brings in everything that has been committed by now.
    pub(super) async fn catch_up(&self, db: &mut PgConnection) -> Result<()> {
        if let Some(horizon) = self.horizon() {
            let news = changes(&mut *db, Some(horizon)).await?;
            if self.knows(&news) {
                return Ok(());
            }
        }
        // Others wait: what is being read now is what they need as well.
        let _turn = self.turn.lock().await;
        let news = changes(&mut *db, self.horizon()).await?;
        if self.horizon().is_none() {
            let goods = everything(db).await?;
            let mut seen = Seen::default();
            seen.add(&news);
            self.write(|m| *m = Some((goods, seen)));
            return Ok(());
        }
        let ids = self.unseen(&news);
        let items = load(db, &ids).await?;
        self.write(|m| {
            if let Some((goods, seen)) = m {
                ids.iter().for_each(|id| goods.remove(*id));
                items.into_iter().for_each(|i| goods.put(i));
                seen.add(&news);
            }
        });
        Ok(())
    }
    /// Whether there is nothing to read.
    fn knows(&self, news: &News) -> bool {
        let nothing = self.unseen(news).is_empty();
        // After a long transaction the same changes would be read before every answer until the next one.
        if nothing && !news.changed.is_empty() && self.horizon().is_some_and(|h| news.horizon > h) {
            self.write(|m| m.iter_mut().for_each(|(_, seen)| seen.add(news)));
        }
        nothing
    }
    fn write(&self, f: impl FnOnce(&mut Option<(Goods, Seen)>)) {
        f(&mut self.memory.write().unwrap_or_else(PoisonError::into_inner));
    }
    fn horizon(&self) -> Option<u64> {
        self.memory.read().unwrap_or_else(PoisonError::into_inner).as_ref().map(|m| m.1.horizon)
    }
    fn unseen(&self, news: &News) -> Vec<Uuid> {
        let memory = self.memory.read().unwrap_or_else(PoisonError::into_inner);
        let new = |c: &&(Uuid, u64)| memory.as_ref().is_none_or(|m| !m.1.has(c));
        news.changed.iter().filter(new).map(|c| c.0).collect()
    }
}
async fn everything(db: &mut PgConnection) -> Result<Goods> {
    const PORTION: usize = 5000;
    let mut goods = Goods::default();
    for ids in load::all(&mut *db).await?.chunks(PORTION) {
        load(&mut *db, ids).await?.into_iter().for_each(|i| goods.put(i));
    }
    Ok(goods)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u128, category: u128, brand: u128) -> Draft {
        Draft {
            id: Uuid::from_u128(n),
            facets: vec![Facet::Brand(Uuid::from_u128(brand))],
            categories: vec![(Uuid::from_u128(category), n as i32)],
            locales: vec![if n == 3 { "pl" } else { "uk" }.into()],
            ..Default::default()
        }
    }

    #[test]
    fn products_in_other_languages_are_known() {
        let mut g = Goods::default();
        (1..=3).for_each(|n| g.put(item(n, 100, 7)));
        let foreign = |g: &Goods, l: &[&str]| g.foreign(&l.iter().map(|l| l.to_string()).collect::<Vec<_>>());
        assert_eq!(foreign(&g, &["en", "uk"]), (vec![Uuid::from_u128(3)], vec!["pl".to_string()]));
        assert_eq!(foreign(&g, &["pl", "uk"]), (vec![], vec![]));
        assert_eq!(foreign(&g, &["en"]).0.len(), 3);
        g.remove(Uuid::from_u128(3));
        assert_eq!(foreign(&g, &["uk"]), (vec![], vec![]));
    }

    #[test]
    fn places_are_used_again() {
        let mut g = Goods::default();
        let here = |g: &Goods, c| g.in_categories(&[Uuid::from_u128(c)]).len();
        for n in 1..=3 {
            g.put(item(n, 100, 7));
        }
        g.put(item(2, 200, 8));
        assert_eq!((here(&g, 100), here(&g, 200), g.items.len()), (2, 1, 3), "moved, not copied");
        g.remove(Uuid::from_u128(1));
        g.put(item(4, 100, 7));
        assert_eq!((here(&g, 100), g.items.len(), g.facets.len()), (2, 3, 2));
        assert_eq!(g.in_categories(&[Uuid::from_u128(100), Uuid::from_u128(200)]).len(), 3);
    }

    #[test]
    fn what_is_known_is_not_read_twice() {
        let a = Uuid::from_u128(1);
        let stock = Stock::default();
        let mut seen = Seen::default();
        seen.add(&News { horizon: 10, changed: vec![(a, 12)] });
        stock.write(|m| *m = Some((Goods::default(), seen)));
        // The transaction that has held everything has ended, and nothing new has come.
        assert!(stock.knows(&News { horizon: 13, changed: vec![(a, 12)] }));
        assert_eq!(stock.horizon(), Some(13));
        assert!(!stock.knows(&News { horizon: 14, changed: vec![(a, 13)] }));
        assert_eq!(stock.horizon(), Some(13), "until it has been read");
    }

    #[test]
    fn a_change_is_forgotten_only_when_nothing_earlier_can_come() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut seen = Seen::default();
        // Transaction 10 is still running, and 12 has finished.
        seen.add(&News { horizon: 10, changed: vec![(a, 12)] });
        assert!(seen.has(&(a, 12)) && !seen.has(&(a, 13)) && !seen.has(&(b, 10)));
        seen.add(&News { horizon: 13, changed: vec![(a, 12), (b, 10)] });
        assert!(seen.later.is_empty() && seen.horizon == 13);
    }
}
