//! What leads from one product to another: brands, relations, tags, comparing.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::catalog::brand::{Brand, BrandChanges, DeleteBrand, GetBrand, SaveBrand};
use rc_app::catalog::product::{CopyProduct, DeleteProduct, Relation};
use rc_app::catalog::ready;
use rc_app::storefront::{self, BrandPage, ComparePage, Found, Look, ProductPage, SitemapPart, Target, Visit};
use rc_app::{Result, Who};
use serde_json::{Value, json};
use shop::{Shop, code, field, from};
use uuid::Uuid;

impl Shop {
    async fn visit(&self, locale: &str) -> Visit {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.t.app, front, locale, None).unwrap()
    }
    async fn save_brand(&self, id: Option<Uuid>, version: Option<i32>, v: Value) -> Result<Uuid> {
        let changes: BrandChanges = from(v);
        self.t.app.execute(&self.owner, &SaveBrand { id, version, changes }).await
    }
    async fn brand(&self, id: Uuid) -> Brand {
        self.t.app.query(&self.owner, &GetBrand { id }).await.unwrap()
    }
    async fn brand_page(&self, locale: &str, id: Uuid) -> Option<BrandPage> {
        let look = Look { page: 1, ..Default::default() };
        storefront::brand(&self.t.app, &self.visit(locale).await, id, &look).await.unwrap()
    }
    async fn brands(&self) -> Vec<(String, Vec<(String, i64)>)> {
        let p = storefront::brands(&self.t.app, &self.visit("uk").await).await.unwrap();
        p.letters.into_iter().map(|l| (l.letter, l.brands.into_iter().map(|b| (b.name, b.products)).collect())).collect()
    }
    async fn resolve(&self, path: &str) -> Option<Target> {
        storefront::resolve(&self.t.app, self.store, path).await.unwrap()
    }
    async fn page(&self, locale: &str, id: Uuid) -> ProductPage {
        match storefront::product(&self.t.app, &self.visit(locale).await, id, None, false).await.unwrap() {
            Some(Found::Page(p)) => *p,
            _ => panic!("it is on sale"),
        }
    }
    async fn compare(&self, ids: &[Uuid]) -> ComparePage {
        storefront::compare(&self.t.app, &self.visit("uk").await, ids).await.unwrap()
    }
}
fn names(all: &[storefront::Card]) -> Vec<&str> {
    all.iter().map(|c| c.name.as_str()).collect()
}

#[tokio::test]
async fn a_brand_has_a_page_with_everything_that_is_sold_of_it() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let text = json!({ "uk": { "description_html": "<p>Про нас</p><script>x</script>" } });
    let bosch = s.save_brand(None, None, json!({ "name": "Bosch", "translations": text })).await.unwrap();
    let empty = s.save_brand(None, None, json!({ "name": "Порожній" })).await.unwrap();
    let hidden = s.save_brand(None, None, json!({ "name": "Прихований" })).await.unwrap();
    let (a, b) = (s.goods("Дриль", c, "10").await, s.goods("Пила", c, "20").await);
    s.goods("Нічия", c, "30").await;
    for id in [a, b] {
        s.update(id, json!({ "brand_id": bosch })).await.unwrap();
    }
    let draft = s.goods("Чернетка", c, "5").await;
    s.update(draft, json!({ "brand_id": hidden, "status": "draft" })).await.unwrap();

    let p = s.brand_page("uk", bosch).await.unwrap();
    assert_eq!((p.url.as_str(), p.description_html.as_str(), p.all.as_str()), ("/bosch", "<p>Про нас</p>", "/brands"));
    assert_eq!(names(&p.shelf.products), ["Пила", "Дриль"], "the newest go first");
    assert!(p.shelf.filters.groups.iter().all(|g| g.kind != "brand"), "there is one brand here, and it is chosen already");
    let en = s.brand_page("en", bosch).await.unwrap();
    assert_eq!((en.url.as_str(), en.lang.as_deref()), ("/en/bosch", Some("uk")));
    assert_eq!(en.languages.len(), 2, "a name needs no translation");
    assert_eq!(s.brand_page("uk", empty).await.unwrap().shelf.paging.total, 0);
    assert_eq!(s.brands().await, [("B".to_string(), vec![("Bosch".to_string(), 2)])], "only those that something is sold of");
    assert_eq!(s.page("uk", a).await.brand.unwrap().url.as_deref(), Some("/bosch"));

    let urls = storefront::sitemap_part(&s.t.app, &s.visit("uk").await, SitemapPart::Sections).await.unwrap();
    let urls: Vec<&str> = urls.iter().map(|e| e.url.as_str()).collect();
    assert!(["/brands", "/en/brands", "/bosch", "/en/bosch"].iter().all(|u| urls.contains(u)), "{urls:?}");
    assert!(!urls.iter().any(|u| u.contains("porozhnii") || u.contains("prykhovanyi")), "{urls:?}");
}

#[tokio::test]
async fn a_brand_keeps_its_address() {
    let s = Shop::new().await;
    s.category("Bosch", None).await;
    let id = s.save_brand(None, None, json!({ "name": "Bosch" })).await.unwrap();
    assert_eq!(s.brand(id).await.address, "bosch-2", "the category was first");
    s.save_brand(Some(id), None, json!({ "address": "Bosch-Tools" })).await.unwrap();
    s.save_brand(Some(id), None, json!({ "name": "Bosch GmbH" })).await.unwrap();
    assert_eq!(s.brand(id).await.address, "bosch-tools", "it does not follow the name");
    assert_eq!(s.resolve("bosch-2").await, Some(Target::Brand(id)), "the old one still leads here");
    for (typed, why) in [("bosch", "address_taken"), ("brands", "address_reserved"), ("a b", "bad_address")] {
        assert_eq!(field(s.save_brand(Some(id), None, json!({ "address": typed })).await), (why, "address".to_string()));
    }

    let seen = s.brand(id).await.version;
    s.save_brand(Some(id), Some(seen), json!({ "translations": { "en": { "meta_title": "Tools" } } })).await.unwrap();
    assert_eq!(code(s.save_brand(Some(id), Some(seen), json!({ "name": "X" })).await), "stale");
    s.save_brand(Some(id), None, json!({ "translations": { "en": { "meta_title": "" } } })).await.unwrap();
    assert!(s.brand(id).await.translations.is_empty(), "nothing is written there any more");
    let version = s.brand(id).await.version;
    s.save_brand(Some(id), None, json!({ "name": "Bosch GmbH", "address": "bosch-tools" })).await.unwrap();
    assert_eq!(s.brand(id).await.version, version, "nothing has changed");

    s.t.app.execute(&s.owner, &DeleteBrand { id }).await.unwrap();
    assert_eq!(s.resolve("bosch-tools").await, None);
    assert_eq!(s.count("select count(*) from url_path where entity_kind = 'brand'").await, 0);
}

#[tokio::test]
async fn brands_come_to_new_stores_and_from_older_versions() {
    let s = Shop::new().await;
    s.work().await;
    let id = s.save_brand(None, None, json!({ "name": "Сорока" })).await.unwrap();
    let other = s.another_store("second").await;
    s.work().await;
    assert_eq!(storefront::resolve(&s.t.app, other, "soroka").await.unwrap(), Some(Target::Brand(id)));
    // As the previous version does it.
    let old = Uuid::now_v7();
    sqlx::query("insert into brand (id, name) values ($1, 'Давній')").bind(old).execute(&s.t.db.pool).await.unwrap();
    assert_eq!(s.brand(old).await.address, "");
    assert_eq!(ready::mend(&s.t.app, &Who::system()).await.unwrap(), 1);
    assert_eq!(s.brand(old).await.address, "davnii");
    assert_eq!(ready::mend(&s.t.app, &Who::system()).await.unwrap(), 0);
}

#[tokio::test]
async fn a_product_leads_to_others() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let phone = s.goods("Телефон", c, "100").await;
    let mut others = Vec::new();
    for name in ["Чохол", "Скло", "Інший телефон", "Знятий"] {
        others.push(s.goods(name, c, "10").await);
    }
    let [case, glass, similar, gone] = others[..] else { panic!() };
    let relations = json!({ "accessory": [glass, case, gone], "related": [similar], "upsell": [similar] });
    s.update(phone, json!({ "relations": relations })).await.unwrap();
    s.update(gone, json!({ "status": "archived" })).await.unwrap();
    let p = s.page("uk", phone).await;
    assert_eq!((names(&p.accessories), names(&p.related)), (vec!["Скло", "Чохол"], vec!["Інший телефон"]), "in the order of the owner");
    assert!(s.page("uk", case).await.related.is_empty(), "it leads one way");

    s.update(phone, json!({ "relations": { "accessory": [case] } })).await.unwrap();
    let now = s.get(phone).await.relations;
    assert_eq!((&now[&Relation::Accessory], &now[&Relation::Upsell]), (&vec![case], &vec![similar]), "the rest stays");
    for (ids, why) in
        [(vec![phone], ("itself", "relations.related")), (vec![similar, Uuid::nil()], ("unknown_product", "relations.related.1"))]
    {
        assert_eq!(field(s.update(phone, json!({ "relations": { "related": ids } })).await), (why.0, why.1.to_string()));
    }
    assert_eq!(code(s.update(phone, json!({ "relations": { "related": [similar, similar] } })).await), "repeated");

    let copy = s.t.app.execute(&s.owner, &CopyProduct { id: phone }).await.unwrap();
    assert_eq!(s.get(copy).await.relations, s.get(phone).await.relations);
    s.t.app.execute(&s.owner, &DeleteProduct { id: similar }).await.unwrap();
    assert!(!s.get(phone).await.relations.contains_key(&Relation::Related));
}

#[tokio::test]
async fn tags_lead_to_a_search() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let (a, b) = (s.goods("Лампа", c, "10").await, s.goods("Плед", c, "20").await);
    for id in [a, b] {
        s.update(id, json!({ "tags": { "uk": ["подарунок мамі", " Подарунок  мамі", "затишок"] } })).await.unwrap();
    }
    s.update(b, json!({ "tags": { "uk": ["тепло"], "en": ["cosy & warm"] } })).await.unwrap();
    assert_eq!(s.get(a).await.tags["uk"], ["затишок", "подарунок мамі"]);
    let p = s.page("uk", a).await;
    assert_eq!(p.tags[1].url, "/search?q=%D0%BF%D0%BE%D0%B4%D0%B0%D1%80%D1%83%D0%BD%D0%BE%D0%BA%20%D0%BC%D0%B0%D0%BC%D1%96");
    let en = s.page("en", a).await;
    assert_eq!((en.tags.len(), en.tags[0].lang.as_deref()), (2, Some("uk")), "there are none in English");
    assert_eq!(s.page("en", b).await.tags[0].url, "/en/search?q=cosy%20%26%20warm");
    let look = Look { page: 1, ..Default::default() };
    let found = storefront::results(&s.t.app, &s.visit("uk").await, "подарунок мамі", &look).await.unwrap().unwrap();
    assert_eq!(names(&found.shelf.products), ["Лампа"], "the other one has lost this tag");
    assert_eq!(code(s.update(a, json!({ "tags": { "de": ["x"] } })).await), "unknown_language");
    s.update(b, json!({ "tags": { "uk": [], "en": [] } })).await.unwrap();
    assert!(s.get(b).await.tags.is_empty());
}

#[tokio::test]
async fn products_stand_side_by_side() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let attribute = async |code: &str, kind: &str, comparable: bool| -> Uuid {
        let input = from(json!({ "code": code, "kind": kind, "label": { "uk": code }, "unit": "", "comparable": comparable }));
        s.t.app.execute(&s.owner, &rc_app::catalog::attribute::SaveAttribute { id: None, input }).await.unwrap()
    };
    let (power, silent) = (attribute("power", "number", true).await, attribute("silent", "bool", true).await);
    let secret = attribute("secret", "number", false).await;
    let mut ids = Vec::new();
    for n in 0..7 {
        let id = s.goods(&format!("Товар {n}"), c, "10").await;
        let attributes = json!({ power: { "kind": "number", "value": (n * 100 + 1).to_string() }, silent: { "kind": "bool", "value": true },
                                 secret: { "kind": "number", "value": "1" } });
        s.update(id, json!({ "attributes": attributes })).await.unwrap();
        ids.push(id);
    }
    s.update(ids[1], json!({ "attributes": { silent: null }, "status": "archived" })).await.unwrap();

    let p = s.compare(&[ids[0], ids[1], Uuid::nil(), ids[2]]).await;
    assert_eq!(p.products.iter().map(|x| x.card.name.as_str()).collect::<Vec<_>>(), ["Товар 0", "Товар 2"], "only what is on sale");
    assert_eq!(p.products[0].url, format!("/compare?p={}", ids[2]), "without it");
    let rows: Vec<(&str, bool)> = p.rows.iter().map(|r| (r.name.text.as_str(), r.differs)).collect();
    assert_eq!(rows, [("power", true), ("silent", false)], "and only what the owner lets compare");
    assert_eq!(p.rows[0].values.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
    assert_eq!(p.more.len(), 4, "the rest of the category, without the archived one");
    assert!(p.more.iter().all(|m| m.url.starts_with(&format!("/compare?p={}&p={}&p=", ids[0], ids[2]))));

    let full = s.compare(&[ids[0], ids[2], ids[3], ids[4], ids[5]]).await;
    assert_eq!((full.products.len(), full.more.len()), (4, 0), "there is no room for more");
    let nothing = s.compare(&[]).await;
    assert!(nothing.products.is_empty() && nothing.rows.is_empty() && nothing.more.is_empty());
}
