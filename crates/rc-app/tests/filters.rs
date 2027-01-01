//! Filters of the storefront: what is left, and the numbers beside every filter.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::catalog::attribute::{AttributeInput, ListAttributes, SaveAttribute};
use rc_app::catalog::brand::{BrandChanges, SaveBrand};
use rc_app::catalog::option::{ListOptions, OptionInput, SaveOption};
use rc_app::storefront::{self, Look, Shelf, SortBy, Visit, Wanted};
use serde_json::{Value, json};
use shop::{Shop, from};
use uuid::Uuid;

fn wanted(pairs: &[(String, String)]) -> Wanted {
    let mut w = Wanted::default();
    pairs.iter().for_each(|(k, v)| w.add(k, v));
    w
}
/// `o.color=red|brand=bosch`
fn pairs(text: &str) -> Vec<(String, String)> {
    text.split('|').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
}

/// A shop with things that differ in everything.
struct Tools {
    s: Shop,
    category: Uuid,
    brands: Vec<Uuid>,
    /// Ids of the option and of its values.
    color: (Uuid, Vec<Uuid>),
    size: (Uuid, Vec<Uuid>),
    material: (Uuid, Vec<Uuid>),
    cordless: Uuid,
    power: Uuid,
}
const COLORS: [&str; 3] = ["red", "blue", "green"];
const SIZES: [&str; 3] = ["s", "m", "l"];
const MATERIALS: [&str; 3] = ["steel", "oak", "glass"];

impl Tools {
    async fn new() -> Self {
        let s = Shop::new().await;
        let category = s.category("Усе", None).await;
        let mut brands = vec![];
        for name in ["Bosch", "Black & Decker"] {
            let changes = BrandChanges { name: Some(name.into()), ..Default::default() };
            brands.push(s.t.app.execute(&s.owner, &SaveBrand { id: None, version: None, changes }).await.unwrap());
        }
        let color = Self::option(&s, "color", &COLORS).await;
        let size = Self::option(&s, "size", &SIZES).await;
        let choices: Vec<Value> = MATERIALS.iter().map(|m| json!({ "code": m, "label": { "uk": m } })).collect();
        let material = Self::attribute(&s, json!({ "code": "material", "kind": "enum", "choices": choices })).await;
        let cordless = Self::attribute(&s, json!({ "code": "cordless", "kind": "bool" })).await;
        let power = Self::attribute(&s, json!({ "code": "power", "kind": "number", "unit": "W" })).await;
        let all = s.t.app.query(&s.owner, &ListAttributes).await.unwrap();
        let choices = all.iter().find(|a| a.id == material).unwrap().choices.iter().map(|c| c.id).collect();
        Tools { s, category, brands, color, size, material: (material, choices), cordless, power }
    }
    async fn option(s: &Shop, code: &str, values: &[&str]) -> (Uuid, Vec<Uuid>) {
        let values: Vec<Value> = values.iter().map(|v| json!({ "code": v, "label": { "uk": v } })).collect();
        let input: OptionInput = from(json!({ "code": code, "label": { "uk": code }, "values": values }));
        let id = s.t.app.execute(&s.owner, &SaveOption { id: None, input }).await.unwrap();
        let all = s.t.app.query(&s.owner, &ListOptions).await.unwrap();
        (id, all.iter().find(|o| o.id == id).unwrap().values.iter().map(|v| v.id).collect())
    }
    async fn attribute(s: &Shop, mut input: Value) -> Uuid {
        input["label"] = json!({ "uk": input["code"] });
        input["filterable"] = true.into();
        let input: AttributeInput = from(input);
        s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap()
    }
    async fn add(&self, t: &Thing) -> Uuid {
        let mut attributes = serde_json::Map::new();
        if !t.materials.is_empty() {
            let ids: Vec<Uuid> = t.materials.iter().map(|m| self.material.1[*m]).collect();
            attributes.insert(self.material.0.to_string(), json!({ "kind": "enum", "value": ids }));
        }
        if let Some(c) = t.cordless {
            attributes.insert(self.cordless.to_string(), json!({ "kind": "bool", "value": c }));
        }
        if let Some(p) = t.power {
            attributes.insert(self.power.to_string(), json!({ "kind": "number", "value": p.to_string() }));
        }
        let varies = t.variants[0].kind.is_some();
        let variants: Vec<Value> = t
            .variants
            .iter()
            .map(|x| {
                let options = x.kind.map(|(c, z)| vec![self.color.1[c], self.size.1[z]]).unwrap_or_default();
                json!({ "values": options, "status": if x.shown { "active" } else { "hidden" }, "prices": { "UAH": { "amount": x.price.to_string() } } })
            })
            .collect();
        let new = json!({
            "status": "active", "categories": [self.category], "brand_id": t.brand.map(|b| self.brands[b]), "attributes": attributes,
            "options": if varies { vec![self.color.0, self.size.0] } else { vec![] }, "variants": variants,
            "translations": { "uk": { "name": "Річ" } },
        });
        self.s.create(new).await.unwrap()
    }
    async fn visit(&self) -> Visit {
        let front = storefront::find(&self.s.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.s.t.app, front, "uk", Some("UAH")).unwrap()
    }
    async fn shelf(&self, chosen: &[(String, String)]) -> Shelf {
        let look = Look { wanted: wanted(chosen), sort: SortBy::Cheapest, page: 1 };
        storefront::category(&self.s.t.app, &self.visit().await, self.category, &look).await.unwrap().unwrap().shelf
    }
    /// `o.color: red 2, blue* 1; price: 10–20`
    async fn panel(&self, chosen: &str) -> String {
        let shelf = self.shelf(&pairs(chosen)).await;
        let groups = shelf.filters.groups.iter().map(|g| {
            let mark = |chosen| if chosen { "*" } else { "" };
            let values = g.values.iter().map(|v| format!("{}{} {}", v.value, mark(v.chosen), v.count));
            let range = g.range.iter().map(|r| format!("{}–{}", r.low, r.high));
            format!("{}: {}", g.key, values.chain(range).collect::<Vec<_>>().join(", "))
        });
        groups.collect::<Vec<_>>().join("; ")
    }
}

#[derive(Clone, Debug, Default)]
struct Thing {
    brand: Option<usize>,
    materials: Vec<usize>,
    cordless: Option<bool>,
    power: Option<i32>,
    variants: Vec<Kind>,
}
#[derive(Clone, Debug)]
struct Kind {
    /// Color and size.
    kind: Option<(usize, usize)>,
    price: i32,
    shown: bool,
}
impl Thing {
    fn plain(price: i32) -> Self {
        Thing { variants: vec![Kind { kind: None, price, shown: true }], ..Default::default() }
    }
    fn of(kinds: &[(usize, usize)], price: i32) -> Self {
        Thing { variants: kinds.iter().map(|k| Kind { kind: Some(*k), price, shown: true }).collect(), ..Default::default() }
    }
    /// What filters should do, written in the simplest way.
    fn fits(&self, chosen: &[(String, String)]) -> bool {
        let of = |key: &str| chosen.iter().filter(|c| c.0 == key).map(|c| c.1.as_str()).collect::<Vec<_>>();
        let any = |key: &str, have: &[&str]| of(key).is_empty() || of(key).iter().any(|w| have.contains(w));
        let within = |key: &str, n: Option<i32>| {
            let end = |e: &str| of(&format!("{key}.{e}")).first().map(|t| t.parse::<i32>().unwrap());
            match (end("from"), end("to")) {
                (None, None) => true,
                (low, high) => n.is_some_and(|n| low.is_none_or(|l| n >= l) && high.is_none_or(|h| n <= h)),
            }
        };
        let shown = || self.variants.iter().filter(|x| x.shown);
        let brand: Vec<&str> = self.brand.map(|b| ["bosch", "black & decker"][b]).into_iter().collect();
        let materials: Vec<&str> = self.materials.iter().map(|m| MATERIALS[*m]).collect();
        let cordless: Vec<&str> = self.cordless.map(|c| if c { "yes" } else { "no" }).into_iter().collect();
        let variant = |x: &Kind| match x.kind {
            Some((c, z)) => any("o.color", &[COLORS[c]]) && any("o.size", &[SIZES[z]]),
            None => of("o.color").is_empty() && of("o.size").is_empty(),
        };
        any("brand", &brand)
            && any("a.material", &materials)
            && any("a.cordless", &cordless)
            && within("a.power", self.power)
            && within("price", shown().map(|x| x.price).min())
            && (shown().any(variant) || (of("o.color").is_empty() && of("o.size").is_empty()))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filter_shows_what_it_would_give() {
    let t = Tools::new().await;
    assert_eq!(t.panel("").await, "", "nothing to filter");
    // Red S and blue M do not make red M.
    let both = t.add(&Thing { brand: Some(0), power: Some(500), ..Thing::of(&[(0, 0), (1, 1)], 10) }).await;
    t.add(&Thing { brand: Some(1), power: Some(800), ..Thing::of(&[(1, 0)], 20) }).await;
    t.add(&Thing { brand: Some(1), materials: vec![0, 1], ..Thing::plain(30) }).await;
    assert_eq!(
        t.panel("").await,
        "price: 10–30; brand: Black & Decker 2, Bosch 1; o.color: red 1, blue 2; o.size: s 2, m 1; a.material: steel 1, oak 1; a.power: 500–800"
    );
    // The chosen group shows what else there is, the others show what is left.
    assert_eq!(t.panel("o.color=red").await, "o.color: red* 1, blue 2", "everything else is the same for one product");
    assert_eq!(
        t.panel("o.color=red|o.size=m").await,
        "o.color: red* 0, blue 1; o.size: s 1, m* 0",
        "nothing is left, and there is a way out"
    );
    assert_eq!(
        t.panel("brand=BOSCH|brand=black & decker|price.from=15").await,
        "price: 10–30; brand: Black & Decker* 2, Bosch* 0; o.color: blue 1; o.size: s 1; a.material: steel 1, oak 1"
    );
    let shelf = t.shelf(&pairs("o.color=red|price.to=20.5|brand=nobody|o.shape=round|a.power.from=much")).await;
    let picked: Vec<String> = shelf.filters.picked.iter().map(|p| format!("{}={}", p.key, p.value)).collect();
    assert_eq!(
        (shelf.paging.total, picked),
        (1, vec!["price.to=20.5".to_string(), "o.color=red".into()]),
        "what does not exist is not a filter"
    );

    // The numbers follow every change.
    t.s.update(both, json!({ "brand_id": null, "attributes": { t.power.to_string(): null } })).await.unwrap();
    assert_eq!(t.panel("o.color=red").await, "o.color: red* 1, blue 2");
    assert!(!t.panel("").await.contains("Bosch"), "nothing has it any more");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_attribute_becomes_a_filter_when_the_owner_wants() {
    let t = Tools::new().await;
    for m in [0, 1] {
        t.add(&Thing { materials: vec![m], ..Thing::plain(10) }).await;
    }
    assert_eq!(t.panel("").await, "a.material: steel 1, oak 1");
    let switch = async |on: bool| {
        let all = t.s.t.app.query(&t.s.owner, &ListAttributes).await.unwrap();
        let mut input = json!(all.iter().find(|a| a.id == t.material.0).unwrap());
        for extra in ["id", "products", "version"] {
            input.as_object_mut().unwrap().remove(extra);
        }
        input["filterable"] = on.into();
        t.s.t.app.execute(&t.s.owner, &SaveAttribute { id: Some(t.material.0), input: from(input) }).await.unwrap();
        t.s.work().await;
        t.panel("a.material=oak").await
    };
    assert_eq!(switch(false).await, "", "neither shown nor applied");
    assert_eq!(switch(true).await, "a.material: steel 1, oak* 1");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_process_sees_what_has_been_saved() {
    let t = Tools::new().await;
    let a = t.add(&Thing::plain(10)).await;
    let b = t.add(&Thing::plain(20)).await;
    let db = &t.s.t.db.pool;
    // Another process over the same database.
    let files = rc_infra::Files::local(t.s.t.dir()).unwrap();
    let other = rc_app::App::new(db.clone(), t.s.t.clock.clone(), rc_infra::Keyring::generate(), files);
    let v = t.visit().await;
    let total = async |look: &Look| {
        let mut out = vec![];
        for app in [&t.s.t.app, &other] {
            out.push(storefront::category(app, &v, t.category, look).await.unwrap().unwrap().shelf.paging.total);
        }
        assert_eq!(out[0], out[1]);
        out[0]
    };
    let look = Look { page: 1, ..Default::default() };
    assert_eq!(total(&look).await, 2);

    // A transaction that has begun earlier ends later, and what it has changed is not lost.
    let hide = "with p as (update product set status = $2 where id = $1 returning id)
                insert into product_change select id, pg_current_xact_id() from p on conflict (product_id) do update set changed = excluded.changed";
    let mut slow = db.begin().await.unwrap();
    sqlx::query(hide).bind(a).bind("draft").execute(&mut *slow).await.unwrap();
    t.s.update(b, json!({ "status": "draft" })).await.unwrap();
    assert_eq!(total(&look).await, 1);
    t.add(&Thing::plain(30)).await;
    assert_eq!(total(&look).await, 2, "while it is still going on");
    slow.commit().await.unwrap();
    assert_eq!(total(&look).await, 1);
    // One that has changed its mind changes nothing.
    let mut never = db.begin().await.unwrap();
    sqlx::query(hide).bind(a).bind("active").execute(&mut *never).await.unwrap();
    assert_eq!(total(&look).await, 1);
    never.rollback().await.unwrap();
    assert_eq!(total(&look).await, 1);
    t.s.t.app.execute(&t.s.owner, &rc_app::catalog::product::DeleteProduct { id: b }).await.unwrap();
    t.s.update(b, json!({ "status": "active" })).await.unwrap_err();
    t.s.update(a, json!({ "status": "active" })).await.unwrap();
    assert_eq!(total(&look).await, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_shows_the_variant_that_has_been_chosen() {
    let t = Tools::new().await;
    let id = t.add(&Thing::of(&[(0, 0), (1, 0), (1, 1)], 10)).await;
    let (red, blue) = (t.s.picture().await, t.s.picture().await);
    let before = t.s.get(id).await;
    let variants: Vec<Value> =
        before.variants.iter().zip([red, blue, blue]).map(|(v, m)| json!({ "id": v.id, "values": v.values, "media": [m] })).collect();
    t.s.update(id, json!({ "media": [red, blue], "variants": variants })).await.unwrap();
    let card = async |chosen: &str| {
        let card = t.shelf(&pairs(chosen)).await.products.remove(0);
        (card.picture.unwrap().id, card.url.split_once('?').map(|u| u.1.to_string()))
    };
    let skus: Vec<String> = t.s.get(id).await.variants.iter().map(|v| format!("sku={}", v.sku)).collect();
    assert_eq!(card("").await, (red, None));
    assert_eq!(card("o.color=red").await, (red, Some(skus[0].clone())));
    assert_eq!(card("o.color=blue").await, (blue, Some(skus[1].clone())));
    assert_eq!(card("o.color=blue|o.size=m").await, (blue, Some(skus[2].clone())));
    assert_eq!(card("o.size=m|o.size=s").await, (red, Some(skus[0].clone())), "the first one that fits");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_price_is_compared_as_it_is_written_on_the_card() {
    let s = Shop::new().await;
    let c = s.category("Гвинти", None).await;
    for (name, price) in [("М4", "0.0425"), ("М3", "0.0375"), ("М5", "0.05")] {
        s.goods(name, c, price).await;
    }
    let names = async |filter: &str| {
        let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&s.t.app, front, "uk", Some("UAH")).unwrap();
        let look = Look { wanted: wanted(&pairs(filter)), sort: SortBy::Cheapest, page: 1 };
        let shelf = storefront::category(&s.t.app, &v, c, &look).await.unwrap().unwrap().shelf;
        shelf.products.iter().map(|p| format!("{} {}", p.name, p.price.as_ref().unwrap().price.text())).collect::<Vec<_>>().join(", ")
    };
    assert_eq!(names("").await, "М3 0.0375, М4 0.0425, М5 0.05");
    assert_eq!(names("price.to=0.0375").await, "М3 0.0375");
    assert_eq!(names("price.from=0.04|price.to=0.0425").await, "М4 0.0425");
}

/// A chain of numbers that is the same every time.
struct Chance(u64);
impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
    fn maybe(&mut self) -> bool {
        self.below(2) == 0
    }
    fn thing(&mut self) -> Thing {
        let mut kinds: Vec<(usize, usize)> = (0..self.below(5)).map(|_| (self.below(3), self.below(3))).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let price = |c: &mut Self| 10 * (1 + c.below(6) as i32);
        let mut variants: Vec<Kind> =
            kinds.into_iter().map(|k| Kind { kind: Some(k), price: price(self), shown: self.below(4) > 0 }).collect();
        if variants.is_empty() {
            variants.push(Kind { kind: None, price: price(self), shown: true });
        }
        variants[0].shown = true;
        Thing {
            brand: Some(self.below(3)).filter(|b| *b < 2),
            materials: (0..3).filter(|_| self.below(3) == 0).collect(),
            cordless: self.maybe().then(|| self.maybe()),
            power: self.maybe().then(|| 100 * (1 + self.below(5) as i32)),
            variants,
        }
    }
    fn chosen(&mut self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let sets: [(&str, &[&str]); 5] = [
            ("brand", &["bosch", "black & decker"]),
            ("o.color", &COLORS),
            ("o.size", &SIZES),
            ("a.material", &MATERIALS),
            ("a.cordless", &["yes", "no"]),
        ];
        for (key, values) in sets {
            if self.below(3) == 0 {
                out.extend(values.iter().filter(|_| self.maybe()).map(|v| (key.to_string(), v.to_string())));
            }
        }
        for (key, step) in [("price", 10), ("a.power", 100)] {
            if self.below(4) == 0 {
                let low = self.below(4);
                out.push((format!("{key}.from"), (low * step).to_string()));
                if self.maybe() {
                    out.push((format!("{key}.to"), ((low + self.below(4)) * step).to_string()));
                }
            }
        }
        out
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn numbers_are_the_same_as_counted_one_by_one() {
    let t = Tools::new().await;
    let mut chance = Chance(20261231);
    let things: Vec<Thing> = (0..60).map(|_| chance.thing()).collect();
    for x in &things {
        t.add(x).await;
    }
    let (mut checked, mut both_options) = (0, 0);
    for _ in 0..150 {
        let chosen = chance.chosen();
        let shelf = t.shelf(&chosen).await;
        let count = |chosen: &[(String, String)]| things.iter().filter(|x| x.fits(chosen)).count() as i64;
        assert_eq!(shelf.paging.total, count(&chosen), "{chosen:?}");
        both_options += usize::from(["o.color", "o.size"].iter().all(|k| chosen.iter().any(|c| c.0 == *k)));
        for g in &shelf.filters.groups {
            for v in &g.values {
                let mut other: Vec<_> = chosen.iter().filter(|c| c.0 != g.key).cloned().collect();
                other.push((g.key.clone(), v.value.to_lowercase()));
                assert_eq!(v.count, count(&other), "{} {} with {chosen:?}", g.key, v.value);
                assert_eq!(v.chosen, chosen.contains(other.last().unwrap()), "{} {} with {chosen:?}", g.key, v.value);
                checked += 1;
            }
        }
    }
    assert!(checked > 500 && both_options > 5, "{checked} numbers, {both_options} times with two options");
}
