//! Addresses of pages: where they come from, and that none is ever lost or shared.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::catalog::category::{DeleteCategory, GetCategory};
use rc_app::catalog::product::{BulkEdit, CopyProduct, DeleteProduct, UpdateProduct};
use rc_app::catalog::ready;
use rc_app::store::UpdateStore;
use rc_app::storefront::{self, Look, Visit};
use rc_app::{Who, tax};
use serde_json::{Value, json};
use shop::{Shop, code, field, from};
use uuid::Uuid;

impl Shop {
    async fn named(&self, name: &str) -> Uuid {
        self.create(json!({ "status": "active", "translations": { "uk": { "name": name } } })).await.unwrap()
    }
    async fn address(&self, id: Uuid) -> String {
        self.get(id).await.addresses["uk"].clone()
    }
    /// What the address leads to in the first store.
    async fn owner_of(&self, path: &str) -> Option<Uuid> {
        sqlx::query_scalar("select entity_id from url_path where store_id = $1 and path = $2")
            .bind(self.store)
            .bind(path)
            .fetch_optional(&self.t.db.pool)
            .await
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_gets_an_address_of_its_own() {
    let s = Shop::new().await;
    let a = s.create(json!({ "translations": { "uk": { "name": "Чорна футболка" }, "en": { "name": "Black T-shirt" } } })).await.unwrap();
    assert_eq!(json!(s.get(a).await.addresses), json!({ "uk": "chorna-futbolka", "en": "black-t-shirt" }));
    assert_eq!(s.address(s.named("Чорна футболка").await).await, "chorna-futbolka-2");
    // A category and a product are different things with one name.
    let c = s.category("Чорна футболка", None).await;
    let c = s.t.app.query(&s.owner, &GetCategory { id: c }).await.unwrap();
    assert_eq!(c.addresses["uk"], "chorna-futbolka-3");
    // In another language it would open something else for those who follow a link to a page without a translation.
    let e = s.create(json!({ "translations": { "en": { "name": "Chorna futbolka" } } })).await.unwrap();
    assert_eq!(s.get(e).await.addresses["en"], "chorna-futbolka-4");
    // Names that have no letters or belong to the shop itself.
    assert_eq!(s.address(s.named("★★★").await).await, "product");
    assert_eq!(s.address(s.named("Admin").await).await, "admin-2");
    assert_eq!(s.address(s.named("EN").await).await, "en-2", "the prefix of a language");
    let many: Vec<_> = futures(25, async |_| s.address(s.named("Однакова назва").await).await).await;
    let mut unique = many.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), many.len(), "{many:?}");
}
async fn futures<T>(n: usize, f: impl AsyncFn(usize) -> T) -> Vec<T> {
    let mut all = Vec::new();
    for portion in (0..n).collect::<Vec<_>>().chunks(8) {
        all.extend(futures::future::join_all(portion.iter().map(|i| f(*i))).await);
    }
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn old_addresses_keep_leading_to_the_same_thing() {
    let s = Shop::new().await;
    let a = s.named("Лампа").await;
    s.update(a, json!({ "translations": { "uk": { "name": "Торшер" } } })).await.unwrap();
    assert_eq!(s.address(a).await, "lampa", "a new name does not break links");
    s.update(a, json!({ "addresses": { "uk": " /Світло/Торшер/ " } })).await.unwrap();
    assert_eq!(s.address(a).await, "світло/торшер");
    s.update(a, json!({ "addresses": { "uk": null } })).await.unwrap();
    assert_eq!(s.address(a).await, "torsher");
    for old in ["lampa", "світло/торшер", "torsher"] {
        assert_eq!(s.owner_of(old).await, Some(a), "{old}");
    }
    // Back to where it was: its own old address is not somebody else's.
    s.update(a, json!({ "addresses": { "uk": "lampa" } })).await.unwrap();
    assert_eq!(s.address(a).await, "lampa");

    let b = s.named("Лампа").await;
    assert_eq!(s.address(b).await, "lampa-2");
    assert_eq!(field(s.update(b, json!({ "addresses": { "uk": "lampa" } })).await), ("address_taken", "addresses.uk".into()));
    s.update(b, json!({ "addresses": { "uk": "torsher" } })).await.unwrap();
    assert_eq!(s.owner_of("torsher").await, Some(b), "nobody uses it, and the owner has decided");
    for (typed, why) in [("a b", "bad_address"), ("admin/x", "address_reserved"), ("en", "address_reserved"), ("..", "bad_address")] {
        assert_eq!(field(s.update(b, json!({ "addresses": { "uk": typed } })).await).0, why, "{typed}");
    }
    assert_eq!(field(s.update(b, json!({ "addresses": { "en": "lamp" } })).await), ("name_it_first", "addresses.en".into()));

    s.t.app.execute(&s.owner, &DeleteProduct { id: b }).await.unwrap();
    assert_eq!((s.owner_of("lampa-2").await, s.owner_of("torsher").await), (None, None));
    let c = s.category("Світло", None).await;
    s.t.app.execute(&s.owner, &DeleteCategory { id: c }).await.unwrap();
    assert_eq!(s.owner_of("svitlo").await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_follows_its_name() {
    let s = Shop::new().await;
    let a = s.named("Футболка").await;
    let copy = s.t.app.execute(&s.owner, &CopyProduct { id: a }).await.unwrap();
    assert_eq!(s.address(copy).await, "futbolka-2");
    s.update(copy, json!({ "translations": { "uk": { "name": "Футболка синя" } } })).await.unwrap();
    assert_eq!(s.address(copy).await, "futbolka-synia");
    s.update(copy, json!({ "addresses": { "uk": "blue" } })).await.unwrap();
    s.update(copy, json!({ "translations": { "uk": { "name": "Футболка зелена" } } })).await.unwrap();
    assert_eq!(s.address(copy).await, "blue", "a person has written it");
}

#[tokio::test(flavor = "multi_thread")]
async fn languages_and_stores_come_and_go() {
    let s = Shop::new().await;
    let a = s.named("Лампа").await;
    s.update(a, json!({ "translations": { "en": { "name": "Lamp" } } })).await.unwrap();
    assert_eq!(s.get(a).await.addresses["en"], "lamp");
    s.update(a, json!({ "translations": { "en": null } })).await.unwrap();
    assert_eq!(json!(s.get(a).await.addresses), json!({ "uk": "lampa" }));
    assert_eq!(s.owner_of("lamp").await, Some(a), "links to it still work");

    let second = s.another_store("second").await;
    let add = BulkEdit { ids: vec![a], action: from(json!({ "do": "add_stores", "stores": [second] })) };
    assert_eq!(s.t.app.execute(&s.owner, &add).await.unwrap().changed, 1);
    let there: String = sqlx::query_scalar("select path from url_canonical where store_id = $1 and entity_id = $2")
        .bind(second)
        .bind(a)
        .fetch_one(&s.t.db.pool)
        .await
        .unwrap();
    assert_eq!(there, "lampa", "the same as in the first one");

    // A language would hide the page that stands where its prefix has to be.
    let more = |l: &str| UpdateStore { id: s.store, locales: Some(vec!["uk".into(), "en".into(), l.into()]), ..Default::default() };
    s.named("DE").await;
    assert_eq!(field(s.t.app.execute(&s.owner, &more("de")).await).0, "prefix_taken");
    s.t.app.execute(&s.owner, &more("pl")).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn people_who_save_at_once_do_not_share_an_address() {
    let s = Shop::new().await;
    let (a, b) = (s.named("Перший").await, s.named("Другий").await);
    for n in 0..15 {
        let want = |id| UpdateProduct { id, version: None, changes: from(json!({ "addresses": { "uk": format!("same-{n}") } })) };
        let (first, second) = (want(a), want(b));
        let (x, y) = tokio::join!(s.t.app.execute(&s.owner, &first), s.t.app.execute(&s.owner, &second));
        assert!(x.is_ok() != y.is_ok(), "one of them has to win");
        assert_eq!(code(if x.is_ok() { y } else { x }), "address_taken");
    }
}
/// One page goes back to its old address at the moment when another one takes it over.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_comes_back_into_use_is_not_lost() {
    let s = Shop::new().await;
    let (a, b) = (s.named("Перший").await, s.named("Другий").await);
    for n in 0..15 {
        let old = format!("old-{n}");
        s.update(a, json!({ "addresses": { "uk": old } })).await.unwrap();
        s.update(a, json!({ "addresses": { "uk": format!("new-{n}") } })).await.unwrap();
        let want = |id| UpdateProduct { id, version: None, changes: from(json!({ "addresses": { "uk": old } })) };
        let (first, second) = (want(a), want(b));
        let (x, y) = tokio::join!(s.t.app.execute(&s.owner, &first), s.t.app.execute(&s.owner, &second));
        assert!(x.is_ok() != y.is_ok(), "one of them has to win: {x:?} {y:?}");
        assert_eq!(s.owner_of(&old).await, Some(if x.is_ok() { a } else { b }));
        assert!(s.get(a).await.addresses.contains_key("uk") && s.get(b).await.addresses.contains_key("uk"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_carries_addresses() {
    let s = Shop::new().await;
    let a = s.named("Лампа").await;
    let file = s.export().await;
    assert!(file.lines().next().unwrap().contains("address:uk,address:en"), "{file}");
    let v = s.import(&file).await;
    assert_eq!((v.unchanged, v.updated, v.failed), (1, 0, 0));
    let sku = &s.get(a).await.variants[0].sku;
    let v = s.import(&format!("sku,Адреса\n{sku},svitlo/lampa-1.html\n")).await;
    assert_eq!((v.updated, s.address(a).await.as_str()), (1, "svitlo/lampa-1.html"));
    let v = s.import(&format!("sku,address\n{sku},-\n")).await;
    assert_eq!((v.updated, s.address(a).await.as_str()), (1, "lampa"));
    let v = s.import(&format!("sku,address\n{sku},cart\n")).await;
    assert_eq!(s.errors(v.id).await, [(2, "address_reserved".into(), "address:uk".into())]);
}

/// A page may live in several stores under different addresses. The form shows the store where it is now.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_has_left_a_store_does_not_hold_its_address() {
    let s = Shop::new().await;
    let second = s.another_store("second").await;
    let a = s.named("Лампа").await;
    s.update(a, json!({ "stores": [second] })).await.unwrap();
    s.update(a, json!({ "addresses": { "uk": "other" } })).await.unwrap();
    assert_eq!(s.address(a).await, "other", "of the store where it is, not of the one it has left");
    let records = "select count(*) from audit_log where action = 'product.update' and diff ? 'addresses.uk'";
    assert_eq!(s.count(records).await, 1);
    s.update(a, json!({ "addresses": { "uk": "lampa" } })).await.unwrap();
    assert_eq!((s.address(a).await.as_str(), s.count(records).await), ("lampa", 2));

    let b = s.named("Інше").await;
    s.update(b, json!({ "stores": [s.store], "addresses": { "uk": "lampa" } })).await.unwrap();
    assert_eq!(s.owner_of("lampa").await, Some(b), "in the first store it led nowhere");
    s.update(a, json!({ "stores": [s.store, second] })).await.unwrap();
    let path = "select path from url_canonical where entity_id = $1 and store_id = $2";
    let there: String = sqlx::query_scalar(path).bind(a).bind(s.store).fetch_one(&s.t.db.pool).await.unwrap();
    assert_eq!(there, "lampa-2", "and now it comes back as a newcomer");

    let nowhere = json!({ "stores": [], "translations": { "uk": { "name": "Ніде" } }, "addresses": { "uk": "nowhere" } });
    assert_eq!(field(s.create(nowhere).await), ("not_in_a_store", "addresses.uk".into()), "not lost silently");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_language_takes_its_prefix_from_old_addresses_only() {
    let s = Shop::new().await;
    let speak =
        |store, l: &[&str]| UpdateStore { id: store, locales: Some(l.iter().map(|l| l.to_string()).collect()), ..Default::default() };
    let a = s.named("DE").await;
    assert_eq!(field(s.t.app.execute(&s.owner, &speak(s.store, &["uk", "en", "de"])).await).0, "prefix_taken");
    s.update(a, json!({ "addresses": { "uk": "german/lamp" } })).await.unwrap();
    s.t.app.execute(&s.owner, &speak(s.store, &["uk", "en", "de"])).await.unwrap();
    assert_eq!(s.owner_of("de").await, None);

    // An address that is good in one store may be impossible in another.
    let b = s.named("Лампа").await;
    s.update(b, json!({ "stores": [s.store], "addresses": { "uk": "fr/lampe" } })).await.unwrap();
    let second = s.another_store("second").await;
    s.t.app.execute(&s.owner, &speak(second, &["uk", "fr"])).await.unwrap();
    s.update(b, json!({ "stores": [s.store, second] })).await.unwrap();
    let path = "select path from url_canonical where entity_id = $1 and store_id = $2";
    let there: String = sqlx::query_scalar(path).bind(b).bind(second).fetch_one(&s.t.db.pool).await.unwrap();
    assert_eq!(there, "lampa");

    for (n, l) in ["pl", "cs", "sk", "ro", "bg", "lt", "lv", "et"].into_iter().enumerate() {
        let want = UpdateProduct { id: a, version: None, changes: from(json!({ "addresses": { "uk": l } })) };
        let more = speak(s.store, &["uk", "en", l]);
        let (page, language) = tokio::join!(s.t.app.execute(&s.owner, &want), s.t.app.execute(&s.owner, &more));
        assert!(page.is_ok() != language.is_ok(), "{l}: the page would be hidden by the language");
        s.update(a, json!({ "addresses": { "uk": format!("free-{n}") } })).await.unwrap();
        s.t.app.execute(&s.owner, &speak(s.store, &["uk", "en"])).await.unwrap();
    }
}

/// An older version of the program knows nothing of what the storefront reads, and it may work with the same
/// database after a rollback.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_older_version_has_changed_is_mended() {
    let s = Shop::new().await;
    let c = s.category("Світло", None).await;
    let (a, b) = (s.goods("Лампа", c, "10").await, s.goods("Торшер", c, "20").await);
    let mend = async || ready::mend(&s.t.app, &Who::system()).await.unwrap();
    assert_eq!(mend().await, 0, "there is nothing to do after our own commands");
    let old = format!(
        "update price set amount = 15 where variant_id = (select id from variant where product_id = '{a}');
         update product set status = 'archived' where id = '{b}';
         delete from url_canonical; delete from url_path;"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(old)).execute(&s.t.db.pool).await.unwrap();
    assert_eq!(mend().await, 3);
    assert_eq!((s.owner_of("lampa").await, s.owner_of("torsher").await, s.owner_of("svitlo").await), (Some(a), Some(b), Some(c)));
    let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
    let v = Visit::new(&s.t.app, front, "uk", None).unwrap();
    let page = storefront::category(&s.t.app, &v, c, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap();
    assert_eq!(page.shelf.products.iter().map(|p| p.id).collect::<Vec<_>>(), [a]);
    assert_eq!(s.count("select min::int8 from product_price order by min limit 1").await, 15);
    assert_eq!(mend().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn taxes_are_kept_by_country() {
    let s = Shop::new().await;
    let get = async || s.t.app.query(&s.owner, &tax::GetTaxes).await.unwrap();
    let standard = get().await.classes[0].id;
    let rate = |country: &str, percent: &str, classes: Value| tax::SaveTaxRate {
        id: None,
        input: from(json!({ "name": "ПДВ", "country": country, "percent": percent, "classes": classes })),
    };
    let id = s.t.app.execute(&s.owner, &rate("UA", "20", json!([standard]))).await.unwrap();
    s.t.app.execute(&s.owner, &rate("UA", "7.5", json!([]))).await.unwrap();
    let t = get().await;
    assert_eq!(t.rates.iter().map(|r| (r.country.as_str(), r.percent.as_str())).collect::<Vec<_>>(), [("UA", "20"), ("UA", "7.5")]);
    assert_eq!(s.count("select count(*) from zone").await, 1, "one country is one zone");
    for (country, percent, classes, wrong) in [
        ("ua", "20", json!([]), "country"),
        ("UA", "-1", json!([]), "percent"),
        ("UA", "1000", json!([]), "percent"),
        ("UA", "20", json!([Uuid::nil()]), "classes"),
    ] {
        assert_eq!(field(s.t.app.execute(&s.owner, &rate(country, percent, classes)).await).1, wrong);
    }
    // The log says what has changed, and saving the same again is not news.
    let change = |percent: &str| tax::SaveTaxRate { id: Some(id), input: rate("UA", percent, json!([standard])).input };
    s.t.app.execute(&s.owner, &change("999.999")).await.unwrap_err();
    s.t.app.execute(&s.owner, &change("21")).await.unwrap();
    s.t.app.execute(&s.owner, &change("21")).await.unwrap();
    let log: Vec<Value> = sqlx::query_scalar("select diff from audit_log where action = 'tax_rate.save' and target_id = $1 order by id")
        .bind(id.to_string())
        .fetch_all(&s.t.db.pool)
        .await
        .unwrap();
    assert_eq!((log.len(), &log[1]), (2, &json!({ "percent": { "from": "20", "to": "21" } })));
    s.t.app.execute(&s.owner, &tax::DeleteTaxRate { id }).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &tax::DeleteTaxRate { id }).await), "not_found");

    let books = s.t.app.execute(&s.owner, &tax::SaveTaxClass { id: None, name: "Книги".into() }).await.unwrap();
    let p = s.named("Кобзар").await;
    s.update(p, json!({ "tax_class_id": books })).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &tax::DeleteTaxClass { id: books }).await), "tax_class_in_use");
    assert_eq!(code(s.t.app.execute(&s.owner, &tax::DeleteTaxClass { id: standard }).await), "standard_tax_class");

    let editor = s.person("editor@example.com", &["catalog.write", "catalog.read", "setting.read", "price.write"]).await;
    assert_eq!(code(s.t.app.execute(&editor, &tax::SetPricesIncludeTax { currency: "UAH".into(), include: false }).await), "denied");
    s.t.app.execute(&s.owner, &tax::SetPricesIncludeTax { currency: "UAH".into(), include: false }).await.unwrap();
    assert!(!get().await.prices.iter().find(|p| p.code == "UAH").unwrap().prices_include_tax);
}
