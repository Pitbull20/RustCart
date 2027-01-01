//! How well the storefront is searched. The catalogue and the queries were made by somebody who had not seen how the
//! search works: `tuning.json` was used while it was being written, `control.json` was opened when it was ready.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::catalog::attribute::{AttributeInput, SaveAttribute};
use rc_app::catalog::brand::{BrandChanges, SaveBrand};
use rc_app::storefront::{self, Look, Visit};
use serde::Deserialize;
use serde_json::{Value, json};
use shop::{Shop, from};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(Deserialize)]
struct Asked {
    q: String,
    locale: String,
    expect: Vec<String>,
    kind: String,
}
fn read<T: serde::de::DeserializeOwned>(file: &str) -> T {
    let path = format!("{}/tests/search/{file}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).expect(&path)).expect(&path)
}

/// Ids of products by their names in the files.
async fn fill(s: &Shop) -> HashMap<Uuid, String> {
    let (mut categories, mut brands, mut attributes) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut out = HashMap::new();
    for p in read::<Vec<Value>>("catalog") {
        let category = p["category"]["uk"].as_str().unwrap().to_string();
        if !categories.contains_key(&category) {
            let id = s.category(&category, None).await;
            s.update_category(id, json!({ "translations": { "en": { "name": p["category"]["en"] } } })).await.unwrap();
            categories.insert(category.clone(), id);
        }
        let mut brand = None;
        if let Some(name) = p["brand"].as_str() {
            if !brands.contains_key(name) {
                let changes = BrandChanges { name: Some(name.into()), ..Default::default() };
                brands.insert(name.to_string(), s.t.app.execute(&s.owner, &SaveBrand { id: None, version: None, changes }).await.unwrap());
            }
            brand = brands.get(name);
        }
        let mut values = BTreeMap::new();
        for a in p["attributes"].as_array().unwrap() {
            let name = a["name"]["uk"].as_str().unwrap().to_string();
            if !attributes.contains_key(&name) {
                let input = AttributeInput { kind: Some("text".into()), label: from(a["name"].clone()), ..Default::default() };
                attributes.insert(name.clone(), s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap());
            }
            values.insert(attributes[&name].to_string(), json!({ "kind": "text", "value": a["value"] }));
        }
        let text = |l: &str| json!({ "name": p["name"][l], "summary": p["summary"][l] });
        let new = json!({ "status": "active", "categories": [categories[&category]], "brand_id": brand, "attributes": values,
                          "translations": { "uk": text("uk"), "en": text("en") }, "variants": [{ "sku": p["sku"], "prices": {} }] });
        out.insert(s.create(new).await.unwrap(), p["id"].as_str().unwrap().to_string());
    }
    out
}

/// The share of queries that have a right product among the first five, and those that do not.
async fn measure(s: &Shop, ids: &HashMap<Uuid, String>, file: &str) -> f64 {
    let all = read::<Vec<Asked>>(file);
    let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
    let mut by_kind: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    let mut good = 0;
    for a in &all {
        let v = Visit::new(&s.t.app, front.clone(), &a.locale, None).unwrap();
        let found = storefront::results(&s.t.app, &v, &a.q, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap().shelf;
        let first: Vec<&str> = found.products.iter().take(5).map(|p| ids[&p.id].as_str()).collect();
        let right = first.iter().any(|f| a.expect.iter().any(|e| e == f));
        let n = by_kind.entry((a.locale.clone(), a.kind.clone())).or_default();
        n.1 += 1;
        if right {
            good += 1;
            n.0 += 1;
        } else if std::env::var("SHOW").is_ok() {
            println!(
                "  {} {:9} «{}» wants {:?}, has {} of {}: {:?}",
                a.locale,
                a.kind,
                a.q,
                &a.expect[..a.expect.len().min(3)],
                first.len(),
                found.paging.total,
                first
            );
        }
    }
    println!("{file}: {good} of {}", all.len());
    for ((locale, kind), (n, of)) in by_kind {
        println!("  {locale} {kind:10} {n} of {of}");
    }
    good as f64 / all.len() as f64
}

#[tokio::test(flavor = "multi_thread")]
async fn people_find_what_they_have_meant() {
    let s = Shop::new().await;
    let ids = fill(&s).await;
    for file in ["tuning", "control"] {
        let share = measure(&s, &ids, file).await;
        // The goal is 0.9. It was 0.975 for `control` when it was opened, and it should not get much worse unnoticed.
        assert!(share >= 0.95, "{file}: {share}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_name_is_found_and_the_old_one_is_not() {
    let s = Shop::new().await;
    let (above, category) = (s.category("Інструменти", None).await, s.category("Дрилі", None).await);
    let brand = async |id, name: &str| {
        let changes = BrandChanges { name: Some(name.into()), ..Default::default() };
        s.t.app.execute(&s.owner, &SaveBrand { id, version: None, changes }).await.unwrap()
    };
    let attribute = async |id: Option<Uuid>, name: &str| {
        let mut choice = json!({ "code": "oak", "label": { "uk": name } });
        if let Some(id) = id {
            let all = s.t.app.query(&s.owner, &rc_app::catalog::attribute::ListAttributes).await.unwrap();
            choice["id"] = json!(all.iter().find(|a| a.id == id).unwrap().choices[0].id);
        }
        let input: AttributeInput = from(json!({ "kind": "enum", "label": { "uk": "Матеріал" }, "choices": [choice] }));
        s.t.app.execute(&s.owner, &SaveAttribute { id, input }).await.unwrap()
    };
    let (bosch, material) = (brand(None, "Зубр").await, attribute(None, "Дуб").await);
    let oak = s.t.app.query(&s.owner, &rc_app::catalog::attribute::ListAttributes).await.unwrap()[0].choices[0].id;
    let id = s.goods("Модель 7", category, "10").await;
    let values = json!({ material.to_string(): { "kind": "enum", "value": [oak] } });
    s.update(id, json!({ "brand_id": bosch, "attributes": values })).await.unwrap();
    let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
    let v = Visit::new(&s.t.app, front, "uk", None).unwrap();
    let found = async |q: &str| {
        s.work().await;
        storefront::results(&s.t.app, &v, q, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap().shelf.paging.total
    };
    for q in ["зубр", "дуб", "дрилі"] {
        assert_eq!(found(q).await, 1, "{q}");
    }
    brand(Some(bosch), "Вепр").await;
    attribute(Some(material), "Ясен").await;
    s.update_category(category, json!({ "translations": { "uk": { "name": "Перфоратори" } } })).await.unwrap();
    for (old, new) in [("зубр", "вепр"), ("дуб", "ясен"), ("дрилі", "перфоратор")] {
        assert_eq!((found(old).await, found(new).await), (0, 1), "{old} → {new}");
    }
    assert_eq!(found("інструменти").await, 0);
    let into = rc_app::catalog::category::MoveCategory { id: category, parent_id: Some(above), before: None };
    s.t.app.execute(&s.owner, &into).await.unwrap();
    assert_eq!(found("інструменти").await, 1, "names of all categories above");
    s.update_category(above, json!({ "translations": { "uk": { "name": "Майстерня" } } })).await.unwrap();
    assert_eq!((found("інструменти").await, found("майстерня").await), (0, 1));

    // Mistakes in short words, where almost no letters stand as they should.
    s.goods("Чашка біла", above, "10").await;
    for typed in ["чшака", "чашкк", "ашка", "чажка", "чажок"] {
        assert_eq!(found(typed).await, 1, "{typed}");
    }

    // What an older version has changed is found out at the next start.
    let old = "update product_translation set name = 'Шуруповерт' where name = 'Модель 7';
               update product set version = version + 1 where title = 'Модель 7'";
    sqlx::raw_sql(old).execute(&s.t.db.pool).await.unwrap();
    sqlx::query("insert into product_change values (gen_random_uuid(), '9999999999999')").execute(&s.t.db.pool).await.unwrap();
    assert_eq!(rc_app::catalog::ready::mend(&s.t.app, &rc_app::Who::system()).await.unwrap(), 1);
    assert_eq!((found("модель").await, found("шуруповерт").await), (0, 1));
    assert_eq!(s.count("select count(*) from product_change where changed > '999999999999'").await, 0, "numbers of another database");
}

/// How many products are found, and whether some of the words have been given up.
async fn found(s: &Shop, locale: &str, q: &str) -> (i64, bool) {
    s.work().await;
    let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
    let v = Visit::new(&s.t.app, front, locale, None).unwrap();
    let r = storefront::results(&s.t.app, &v, q, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap();
    (r.shelf.paging.total, r.loose)
}

#[tokio::test(flavor = "multi_thread")]
async fn no_word_can_break_the_index() {
    let s = Shop::new().await;
    let c = s.category("Різне", None).await;
    for name in ["Магніт Ь", "Ь", "ь ' \\ '' :*", "«Магніт» & | ! ( <->", "Ma\u{306}gnet ــ"] {
        s.goods(name, c, "10").await;
    }
    assert_eq!(found(&s, "uk", "магніт ь").await, (2, false));
    assert_eq!(found(&s, "uk", "магніт").await, (2, false));
    for q in ["ь", "'", "\\", "& | !", "<->", ":*", "магніт' | 'x", "%", "_", &"щ".repeat(5000), &"а ".repeat(3000)] {
        found(&s, "uk", q).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_number_does_not_stand_for_the_word_beside_it() {
    let s = Shop::new().await;
    let c = s.category("Для дому", None).await;
    for name in ["Лампа 15 Вт", "Чайник 15 л", "Чохол XL", "Чохол XXL"] {
        s.goods(name, c, "10").await;
    }
    assert_eq!(found(&s, "uk", "iphone 15").await, (0, false), "nobody has asked for lamps");
    assert_eq!(found(&s, "uk", "xfqybr 15").await, (1, false), "the wrong layout");
    assert_eq!(found(&s, "uk", "купити чайник").await, (1, true));
    assert_eq!(found(&s, "uk", "15").await, (2, false), "unless there is nothing else");
    assert_eq!(found(&s, "uk", "чохол xl").await, (1, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_gone_is_not_found() {
    let s = Shop::new().await;
    let (all, sale) = (s.category("Одяг", None).await, s.category("Розпродаж", None).await);
    let id = s.goods("Футблка чорна", all, "10").await;
    s.update(id, json!({ "categories": [all, sale] })).await.unwrap();
    assert_eq!(found(&s, "uk", "розпродаж").await.0, 1);
    s.update_category(sale, json!({ "status": "hidden" })).await.unwrap();
    assert_eq!(found(&s, "uk", "розпродаж").await.0, 0, "names of hidden categories are not for strangers");
    s.update_category(sale, json!({ "status": "active" })).await.unwrap();
    assert_eq!(found(&s, "uk", "розпродаж").await.0, 1);
    s.t.app.execute(&s.owner, &rc_app::catalog::category::DeleteCategory { id: sale }).await.unwrap();
    assert_eq!(found(&s, "uk", "розпродаж").await.0, 0);

    // The mistake was in the name. Now it is only in the query, and it is forgiven.
    s.update(id, json!({ "translations": { "uk": { "name": "Футболка чорна" } } })).await.unwrap();
    for q in ["футблка", "футблка чорна", "футболка"] {
        assert_eq!(found(&s, "uk", q).await, (1, false), "{q}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_product_without_a_translation_is_found_in_its_own_language() {
    let s = Shop::new().await;
    let c = s.category("Чайники", None).await;
    let brand =
        s.t.app
            .execute(
                &s.owner,
                &SaveBrand { id: None, version: None, changes: BrandChanges { name: Some("Tepluk".into()), ..Default::default() } },
            )
            .await
            .unwrap();
    for (name, sku) in [("Чайник", "TWK-7403"), ("Чашка", "CUP-1")] {
        let id = s.goods(name, c, "10").await;
        let variant = s.get(id).await.variants[0].id;
        s.update(id, json!({ "brand_id": brand, "variants": [{ "id": variant, "sku": sku }] })).await.unwrap();
    }
    // A shop where nobody speaks Ukrainian. One of the products has been translated.
    s.t.app
        .execute(&s.owner, &rc_app::store::UpdateStore { id: s.store, locales: Some(vec!["pl".into(), "uk".into()]), ..Default::default() })
        .await
        .unwrap();
    let cup = "insert into product_translation (product_id, locale, name) select id, 'pl', 'Kubek' from product where title = 'Чашка';
               update product set version = version + 1 where title = 'Чашка'; delete from store_locale where locale <> 'pl'";
    sqlx::raw_sql(cup).execute(&s.t.db.pool).await.unwrap();
    rc_app::catalog::ready::mend(&s.t.app, &rc_app::Who::system()).await.unwrap();
    for (q, n) in [("TWK-7403", 1), ("чайник", 1), ("tepluk", 2), ("kubek", 1), ("CUP-1", 1)] {
        assert_eq!(found(&s, "pl", q).await.0, n, "{q}");
    }
}
