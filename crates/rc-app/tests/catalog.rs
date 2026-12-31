//! Categories, products, bulk actions, files.

#![allow(clippy::unwrap_used)]

use rc_app::catalog::attribute::{AddAttributeChoice, AttributeChoiceInput, AttributeInput, SaveAttribute};
use rc_app::catalog::brand::{BrandChanges, DeleteBrand, SaveBrand};
use rc_app::catalog::category::*;
use rc_app::catalog::option::{AddOptionValue, ListOptions, OptionInput, OptionValueInput, SaveOption};
use rc_app::catalog::price::PriceView;
use rc_app::catalog::product::*;
use rc_app::catalog::transfer::{self, Export, GetImport, ListImportRows, StartImport};
use rc_app::staff::{InviteStaff, RoleGrant, SaveRole};
use rc_app::store::{CreateStore, UpdateStore};
use rc_app::testing::{PASSWORD, TestApp};
use rc_app::worker::Worker;
use rc_app::{AppError, Result, Who, auth, media, system};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Shop {
    t: TestApp,
    owner: Who,
    store: Uuid,
}
fn code<T>(r: Result<T>) -> &'static str {
    r.map(|_| ()).unwrap_err().code()
}
fn field<T>(r: Result<T>) -> (&'static str, String) {
    match r.map(|_| ()).unwrap_err() {
        AppError::Invalid { code, field, .. } => (code, field.unwrap()),
        e => panic!("{e}"),
    }
}
fn from<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

impl Shop {
    async fn new() -> Self {
        let t = TestApp::new().await;
        let owner = t.owner().await;
        let new =
            CreateStore { code: "main".into(), name: "Main".into(), locale: "uk".into(), currency: "UAH".into(), timezone: "UTC".into() };
        let store = t.app.execute(&owner, &new).await.unwrap();
        let more = UpdateStore {
            id: store,
            locales: Some(vec!["uk".into(), "en".into()]),
            currencies: Some(vec!["UAH".into(), "USD".into()]),
            ..Default::default()
        };
        t.app.execute(&owner, &more).await.unwrap();
        Shop { t, owner, store }
    }
    async fn category(&self, name: &str, parent: Option<Uuid>) -> Uuid {
        let changes = from(json!({ "translations": { "uk": { "name": name } } }));
        self.t.app.execute(&self.owner, &CreateCategory { parent_id: parent, changes }).await.unwrap()
    }
    async fn create(&self, v: Value) -> Result<Uuid> {
        self.t.app.execute(&self.owner, &CreateProduct { changes: from(v) }).await
    }
    async fn update(&self, id: Uuid, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &UpdateProduct { id, version: None, changes: from(v) }).await
    }
    async fn get(&self, id: Uuid) -> Product {
        self.t.app.query(&self.owner, &GetProduct { id }).await.unwrap()
    }
    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.t.db.pool).await.unwrap()
    }
    async fn picture(&self) -> Uuid {
        let png = [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &rand::random::<[u8; 8]>()].concat();
        media::upload(&self.t.app, &self.owner, "x.png", false, png.into()).await.unwrap()
    }
    /// An option with the values S, M, L.
    async fn sizes(&self) -> (Uuid, Vec<Uuid>) {
        let value = |v: &str| OptionValueInput { label: [("uk".to_string(), v.to_string())].into(), ..Default::default() };
        let input = OptionInput {
            code: Some("size".into()),
            label: [("uk".into(), "Розмір".into())].into(),
            values: ["S", "M", "L"].map(value).into(),
            ..Default::default()
        };
        let id = self.t.app.execute(&self.owner, &SaveOption { id: None, input }).await.unwrap();
        let all = self.t.app.query(&self.owner, &ListOptions).await.unwrap();
        (id, all.iter().find(|o| o.id == id).unwrap().values.iter().map(|v| v.id).collect())
    }
    async fn person(&self, email: &str, rights: &[&str]) -> Who {
        let permissions = rights.iter().map(|s| s.to_string()).collect();
        let role_id = self.t.app.execute(&self.owner, &SaveRole { id: None, name: email.into(), permissions }).await.unwrap();
        let grants = vec![RoleGrant { role_id, store_id: None, vendor_id: None }];
        let (_, link) = self.t.app.execute(&self.owner, &InviteStaff { email: email.into(), name: "P".into(), grants }).await.unwrap();
        let s = auth::use_link(&self.t.app, &self.t.anyone(), &link, PASSWORD.into(), None, None).await.unwrap();
        self.t.who(&s.token).await
    }
    /// A checked file of somebody else, so that the next one does not replace it.
    async fn person_free(&self, file: &str) -> Uuid {
        transfer::upload(&self.t.app, &Who::system(), "x.csv", file.to_string().into()).await.unwrap()
    }
    /// Reads the file, applies it with a real worker and returns the result.
    async fn import(&self, file: &str) -> transfer::ImportView {
        let id = transfer::upload(&self.t.app, &self.owner, "x.csv", file.to_string().into()).await.unwrap();
        self.t.app.execute(&self.owner, &StartImport { id }).await.unwrap();
        self.finish(id).await
    }
    async fn finish(&self, id: Uuid) -> transfer::ImportView {
        let stop = CancellationToken::new();
        let w = system::register(Worker::new(self.t.app.clone(), 4, Duration::from_secs(30)));
        let run = tokio::spawn(w.first_pause(Duration::from_millis(5)).run(stop.clone()));
        let began = Instant::now();
        let v = loop {
            let v = self.t.app.query(&self.owner, &GetImport { id }).await.unwrap();
            if v.state != "running" {
                break v;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "the import is stuck at {}", v.processed);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        stop.cancel();
        run.await.unwrap();
        v
    }
    async fn export(&self) -> String {
        let mut e = Export::new(&self.t.app, &self.owner, ProductFilter::default(), false, true).await.unwrap();
        let mut out = Vec::new();
        while let Some(part) = e.next().await.unwrap() {
            out.extend_from_slice(&part);
        }
        String::from_utf8(out).unwrap()
    }
    async fn errors(&self, id: Uuid) -> Vec<(i32, String, String)> {
        let rows = self.t.app.query(&self.owner, &ListImportRows { id, only_errors: true, after: 0 }).await.unwrap();
        let text = |e: &Value, k: &str| e[k].as_str().unwrap().to_string();
        rows.into_iter().map(|r| (r.line, text(r.error.as_ref().unwrap(), "code"), text(r.error.as_ref().unwrap(), "column"))).collect()
    }
}

// ---------- Categories ----------

#[tokio::test(flavor = "multi_thread")]
async fn tree_of_categories_never_breaks() {
    let s = Shop::new().await;
    let (app, owner) = (&s.t.app, &s.owner);
    let (a, b) = (s.category("А", None).await, s.category("Б", None).await);
    let a1 = s.category("А1", Some(a)).await;
    let a2 = s.category("А2", Some(a1)).await;
    let paths = async || -> BTreeMap<Uuid, Vec<Uuid>> {
        sqlx::query_as("select id, path from category").fetch_all(&s.t.db.pool).await.unwrap().into_iter().collect()
    };
    let go = |id, parent_id, before| MoveCategory { id, parent_id, before };
    app.execute(owner, &go(a1, Some(b), None)).await.unwrap();
    let p = paths().await;
    assert_eq!((&p[&a1], &p[&a2]), (&vec![b, a1], &vec![b, a1, a2]), "the whole branch has moved");
    assert_eq!(field(app.execute(owner, &go(b, Some(a2), None)).await), ("inside_itself", "parent_id".into()));
    assert_eq!(field(app.execute(owner, &go(b, Some(b), None)).await).0, "inside_itself");
    // Each of two moves is fine by itself, together they would make a loop.
    for _ in 0..20 {
        let (x, y) = (go(a, Some(b), None), go(b, Some(a), None));
        let (x, y) = tokio::join!(app.execute(owner, &x), app.execute(owner, &y));
        assert!(x.is_ok() != y.is_ok());
        app.execute(owner, &go(if x.is_ok() { a } else { b }, None, None)).await.unwrap();
    }
    app.execute(owner, &go(b, None, Some(a))).await.unwrap();
    let order: Vec<Uuid> =
        app.query(owner, &ListCategories).await.unwrap().iter().filter(|c| c.parent_id.is_none()).map(|c| c.id).collect();
    assert_eq!(order, [b, a]);

    let mut deep = a;
    for n in 0..9 {
        deep = s.category(&format!("рівень {n}"), Some(deep)).await;
    }
    let changes: CategoryChanges = from(json!({ "translations": { "uk": { "name": "зайва" } } }));
    assert_eq!(code(app.execute(owner, &CreateCategory { parent_id: Some(deep), changes }).await), "too_deep");
    assert_eq!(code(app.execute(owner, &go(b, Some(deep), None)).await), "too_deep", "a branch does not fit either");

    // Products of a deleted category stay and get another main one.
    let p = s.create(json!({ "translations": { "uk": { "name": "Товар" } }, "categories": [a2, b] })).await.unwrap();
    assert_eq!(code(app.execute(owner, &DeleteCategory { id: a1 }).await), "has_subcategories");
    app.execute(owner, &DeleteCategory { id: a2 }).await.unwrap();
    assert_eq!(s.get(p).await.categories, [b]);
    assert_eq!(s.count("select count(*) from product_category where is_primary").await, 1);
}

#[tokio::test]
async fn category_is_saved_by_parts() {
    let s = Shop::new().await;
    let (app, owner) = (&s.t.app, &s.owner);
    let id = s.category("Одяг", None).await;
    let save = async |version, v: Value| app.execute(owner, &UpdateCategory { id, version, changes: from(v) }).await;
    save(Some(1), json!({ "translations": { "en": { "name": " Clothes ", "description_html": "<p>x<script>evil()</script></p>" } } }))
        .await
        .unwrap();
    let c = app.query(owner, &GetCategory { id }).await.unwrap();
    assert_eq!((c.version, &c.translations["en"].name[..], &c.translations["en"].description_html[..]), (2, "Clothes", "<p>x</p>"));
    assert_eq!((c.translations["uk"].name.as_str(), &c.stores[..]), ("Одяг", &[s.store][..]));
    assert_eq!(code(save(Some(1), json!({ "status": "hidden" })).await), "stale");
    let events = s.count("select count(*) from event_outbox where kind = 'category.updated'").await;
    save(None, json!({ "status": "active", "translations": { "uk": { "name": "Одяг" } } })).await.unwrap();
    assert_eq!(app.query(owner, &GetCategory { id }).await.unwrap().version, 2, "nothing has changed");
    assert_eq!(s.count("select count(*) from event_outbox where kind = 'category.updated'").await, events);
    assert_eq!(
        field(save(None, json!({ "translations": { "fr": { "name": "x" } } })).await),
        ("unknown_language", "translations.fr".into())
    );
    assert_eq!(field(save(None, json!({ "translations": { "uk": null, "en": null } })).await), ("required", "translations.uk.name".into()));
    assert_eq!(field(save(None, json!({ "media_id": Uuid::now_v7() })).await).0, "bad_picture");
}

// ---------- Products ----------

#[tokio::test]
async fn simple_product_needs_only_a_name() {
    let s = Shop::new().await;
    assert_eq!(field(s.create(json!({})).await), ("required", "translations.uk.name".into()));
    let id = s.create(json!({ "translations": { "uk": { "name": "Чашка" } } })).await.unwrap();
    let p = s.get(id).await;
    assert_eq!((p.status.as_str(), &p.stores[..], p.variants.len(), p.version), ("draft", &[s.store][..], 1, 1));
    assert!(p.variants[0].sku.parse::<u32>().unwrap() >= 100_001);
    let kinds: Vec<String> =
        sqlx::query_scalar("select kind from event_outbox where aggregate_id = $1").bind(id).fetch_all(&s.t.db.pool).await.unwrap();
    assert_eq!(kinds, ["product.created"]);

    let variant = p.variants[0].id;
    let v = json!({ "id": variant, "sku": "CUP-1", "weight_g": "350.500", "codes": { "ean": "4820000000001" }, "prices": { "UAH": { "amount": "149.90", "compare_at": "200" } } });
    s.update(id, json!({ "variants": [v], "min_qty": "2.000", "max_qty": "10" })).await.unwrap();
    let p = s.get(id).await;
    assert_eq!((p.min_qty.as_str(), p.variants[0].weight_g.as_deref(), p.version), ("2", Some("350.5"), 2));
    assert_eq!(p.variants[0].prices["UAH"], PriceView { amount: "149.9".into(), compare_at: Some("200".into()) });
    // The same form saved again is not a change.
    s.update(id, json!({ "variants": [v], "min_qty": "2", "translations": { "uk": { "name": "Чашка" } } })).await.unwrap();
    assert_eq!(s.get(id).await.version, 2);
    let stale = UpdateProduct { id, version: Some(1), changes: from(json!({ "status": "active" })) };
    assert_eq!(code(s.t.app.execute(&s.owner, &stale).await), "stale");
    let log: Value =
        sqlx::query_scalar("select diff from audit_log where action = 'product.update'").fetch_one(&s.t.db.pool).await.unwrap();
    assert_eq!(log["variants.CUP-1"]["to"]["prices"]["UAH"]["amount"], "149.9", "{log}");

    for (bad, code, at) in [
        (json!({ "min_qty": "0" }), "bad_number", "min_qty"),
        (json!({ "max_qty": "1" }), "bad_number", "max_qty"),
        (json!({ "status": "sold" }), "bad_value", "status"),
        (json!({ "translations": { "uk": { "name": "" } } }), "required", "translations.uk.name"),
        (json!({ "translations": { "uk": null } }), "required", "translations.uk.name"),
        (json!({ "variants": [] }), "bad_variants", "variants"),
        (json!({ "variants": [{}, {}] }), "bad_variants", "variants"),
        (
            json!({ "variants": [{ "id": variant, "prices": { "UAH": { "amount": "1.0000001" } } }] }),
            "bad_number",
            "variants.0.prices.UAH.amount",
        ),
        (
            json!({ "variants": [{ "id": variant, "prices": { "UAH": { "amount": "5", "compare_at": "5" } } }] }),
            "old_price_is_lower",
            "variants.0.prices.UAH.compare_at",
        ),
        (json!({ "variants": [{ "id": variant, "prices": { "GBP": { "amount": "5" } } }] }), "unknown_currency", "variants.0.prices.GBP"),
        (json!({ "categories": [Uuid::now_v7()] }), "unknown_category", "categories"),
        (json!({ "brand_id": Uuid::now_v7() }), "unknown_brand", "brand_id"),
        (json!({ "media": [Uuid::now_v7()] }), "bad_picture", "media.0"),
    ] {
        assert_eq!(field(s.update(id, bad.clone()).await), (code, at.to_string()), "{bad}");
    }
    assert_eq!(s.get(id).await, p, "failed changes leave no trace");
    s.update(id, json!({ "translations": { "uk": { "name": "Чашка", "description_html": "<p onclick='evil()'>Гарна<script>evil()</script></p>\n" } } })).await.unwrap();
    assert_eq!(s.get(id).await.translations["uk"].description_html, "<p>Гарна</p>", "customers see it as it is");
}

#[tokio::test]
async fn variants_are_a_set_of_combinations() {
    let s = Shop::new().await;
    let (size, v) = s.sizes().await;
    let (pic, other) = (s.picture().await, s.picture().await);
    let base = json!({ "translations": { "uk": { "name": "Футболка" } }, "options": [size], "media": [pic, other],
        "variants": [{ "sku": "T-S", "values": [v[0]], "media": [other] }, { "sku": "T-M", "values": [v[1]] }] });
    let id = s.create(base).await.unwrap();
    let p = s.get(id).await;
    let (a, b) = (p.variants[0].id, p.variants[1].id);
    assert_eq!((&p.variants[0].media[..], p.options.clone()), (&[other][..], vec![size]));

    // SKUs change places in one save.
    let swap = json!([{ "id": a, "sku": "T-M", "values": [v[0]] }, { "id": b, "sku": "T-S", "values": [v[1]] }]);
    s.update(id, json!({ "variants": swap })).await.unwrap();
    assert_eq!(s.get(id).await.variants.iter().map(|v| v.sku.clone()).collect::<Vec<_>>(), ["T-M", "T-S"]);
    // So do the combinations themselves.
    let swap = json!([{ "id": a, "sku": "T-M", "values": [v[1]] }, { "id": b, "sku": "T-S", "values": [v[0]] }]);
    s.update(id, json!({ "variants": swap })).await.unwrap();

    let another = s.create(json!({ "translations": { "uk": { "name": "Інша" } }, "variants": [{ "sku": "BUSY" }] })).await.unwrap();
    for (bad, code, at) in [
        (json!([{ "values": [v[0]] }, { "values": [v[0]] }]), "same_combination", "variants.1.values"),
        (json!([{ "values": [] }]), "bad_combination", "variants.0.values"),
        (json!([{ "values": [v[0], v[1]] }]), "bad_combination", "variants.0.values"),
        (json!([{ "sku": "x", "values": [v[0]] }, { "sku": "X", "values": [v[1]] }]), "sku_taken", "variants.1.sku"),
        (json!([{ "sku": "ok", "values": [v[0]] }, { "sku": "busy", "values": [v[1]] }]), "sku_taken", "variants.1.sku"),
        (json!([{ "id": s.get(another).await.variants[0].id, "values": [v[0]] }]), "unknown_variant", "variants.0.id"),
        (json!([{ "values": [v[0]], "media": [Uuid::now_v7()] }]), "bad_picture", "variants.0.media.0"),
    ] {
        assert_eq!(field(s.update(id, json!({ "variants": bad.clone() })).await), (code, at.to_string()), "{bad}");
    }
    assert_eq!(field(s.update(id, json!({ "options": [] })).await), ("required", "variants".into()));
    // Back to a simple product.
    s.update(id, json!({ "options": [], "variants": [{ "id": a, "sku": "T" }] })).await.unwrap();
    let p = s.get(id).await;
    assert_eq!((p.options.len(), p.variants.len(), p.variants[0].id), (0, 1, a));

    // Neither a value nor a picture disappears from under a product.
    s.update(id, json!({ "options": [size], "variants": [{ "id": a, "values": [v[2]] }] })).await.unwrap();
    let keep = |ids: &[Uuid]| {
        ids.iter().map(|i| OptionValueInput { id: Some(*i), label: [("uk".into(), "x".into())].into(), ..Default::default() }).collect()
    };
    let less = OptionInput { label: [("uk".into(), "Розмір".into())].into(), values: keep(&v[..2]), ..Default::default() };
    assert_eq!(code(s.t.app.execute(&s.owner, &SaveOption { id: Some(size), input: less }).await), "value_in_use");
    assert_eq!(code(s.t.app.execute(&s.owner, &media::DeleteMedia { id: pic }).await), "media_in_use");
}

#[tokio::test]
async fn attributes_have_types() {
    let s = Shop::new().await;
    let make = async |code: &str, kind: &str, choices: &[&str]| {
        let label = |t: &str| [("uk".to_string(), t.to_string())].into();
        let input = AttributeInput {
            code: Some(code.into()),
            kind: Some(kind.into()),
            label: label(code),
            choices: choices.iter().map(|c| AttributeChoiceInput { label: label(c), ..Default::default() }).collect(),
            ..Default::default()
        };
        s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap()
    };
    let (text, power, material) =
        (make("care", "text", &[]).await, make("power", "number", &[]).await, make("material", "enum", &["Бавовна", "Льон"]).await);
    let made = make("made", "date", &[]).await;
    let choices: Vec<Uuid> = sqlx::query_scalar("select id from attribute_choice order by position").fetch_all(&s.t.db.pool).await.unwrap();
    let id = s
        .create(json!({ "translations": { "uk": { "name": "Річ" } }, "attributes": {
        text.to_string(): { "kind": "text", "value": { "uk": "Прати окремо", "en": "" } },
        power.to_string(): { "kind": "number", "value": "750.50" },
        material.to_string(): { "kind": "enum", "value": choices } } }))
        .await
        .unwrap();
    let p = s.get(id).await;
    assert_eq!(p.attributes[&power], AttributeValue::Number("750.5".into()));
    assert_eq!(p.attributes[&text], AttributeValue::Text([("uk".into(), "Прати окремо".into())].into()));
    s.update(id, json!({ "attributes": { power.to_string(): null } })).await.unwrap();
    let p = s.get(id).await;
    assert!(
        !p.attributes.contains_key(&power) && p.attributes[&material] == AttributeValue::Enum(choices.clone()),
        "others are not touched"
    );
    for (a, bad, code) in [
        (power, json!({ "kind": "bool", "value": true }), "bad_value"),
        (power, json!({ "kind": "number", "value": "багато" }), "bad_number"),
        (made, json!({ "kind": "date", "value": "0000-01-01" }), "bad_date"),
        (made, json!({ "kind": "date", "value": "2026-02-30" }), "bad_date"),
        (material, json!({ "kind": "enum", "value": [Uuid::now_v7()] }), "unknown_value"),
        (Uuid::now_v7(), json!({ "kind": "bool", "value": true }), "unknown_attribute"),
    ] {
        assert_eq!(field(s.update(id, json!({ "attributes": { a.to_string(): bad } })).await).0, code);
    }
    let change = AttributeInput { kind: Some("text".into()), label: [("uk".into(), "x".into())].into(), ..Default::default() };
    assert_eq!(code(s.t.app.execute(&s.owner, &SaveAttribute { id: Some(power), input: change }).await), "kind_is_final");
}

#[tokio::test]
async fn price_is_a_right_of_its_own_and_has_a_history() {
    let s = Shop::new().await;
    let editor = s.person("editor@example.com", &["catalog.read", "catalog.write"]).await;
    let id = s.create(json!({ "translations": { "uk": { "name": "Чай" } }, "variants": [{ "sku": "TEA", "prices": { "UAH": { "amount": "100" } } }] })).await.unwrap();
    let v = s.get(id).await.variants[0].id;
    let by = async |who: &Who, price: &str, sku: &str| {
        let changes = from(json!({ "variants": [{ "id": v, "sku": sku, "prices": { "UAH": { "amount": price } } }] }));
        s.t.app.execute(who, &UpdateProduct { id, version: None, changes }).await
    };
    by(&editor, "100.00", "TEA-1").await.unwrap();
    assert_eq!(code(by(&editor, "1", "TEA-1").await), "denied");
    // Removing a variant and making it anew would wipe its price, and exchanging combinations would exchange prices.
    let (size, x) = s.sizes().await;
    let two = json!({ "translations": { "uk": { "name": "Дві ціни" } }, "options": [size], "variants": [
        { "sku": "P-S", "values": [x[0]], "prices": { "UAH": { "amount": "100" } } }, { "sku": "P-L", "values": [x[2]], "prices": { "UAH": { "amount": "900" } } }] });
    let two = s.create(two).await.unwrap();
    let as_editor =
        async |v: Value| s.t.app.execute(&editor, &UpdateProduct { id: two, version: None, changes: from(json!({ "variants": v })) }).await;
    let price = |a: &str| json!({ "UAH": { "amount": a } });
    assert_eq!(code(as_editor(json!([{ "sku": "P-S", "values": [x[0]] }, { "sku": "P-L", "values": [x[2]] }])).await), "denied");
    assert_eq!(code(as_editor(json!([{ "sku": "P-S", "values": [x[0]], "prices": price("100") }])).await), "denied");
    assert_eq!(
        code(as_editor(json!([{ "sku": "P-L", "values": [x[0]], "prices": price("900") }, { "sku": "P-S", "values": [x[2]], "prices": price("100") }])).await),
        "denied"
    );
    // Without ids the same SKUs are the same variants, so prices and their history stay.
    let before = s.get(two).await;
    as_editor(json!([{ "sku": "p-s", "values": [x[0]], "prices": price("100") }, { "sku": "P-L", "values": [x[2]], "prices": price("900.00") }, { "sku": "P-M", "values": [x[1]] }])).await.unwrap();
    let after = s.get(two).await;
    assert_eq!((after.variants.len(), after.variants[0].id, after.variants[1].id), (3, before.variants[0].id, before.variants[1].id));
    assert_eq!(
        code(s.t.app.execute(&editor, &UpdateProduct { id, version: None, changes: from(json!({ "variants": [{ "id": v }] })) }).await),
        "denied",
        "removing is a change too"
    );
    // A copy made by the editor has no prices, otherwise it would be a way to set them.
    let copy = s.t.app.execute(&editor, &CopyProduct { id }).await.unwrap();
    assert!(s.get(copy).await.variants[0].prices.is_empty());
    s.t.clock.advance(jiff::SignedDuration::from_hours(1));
    by(&s.owner, "80", "TEA-1").await.unwrap();
    s.t.clock.advance(jiff::SignedDuration::from_hours(1));
    s.update(id, json!({ "variants": [{ "id": v, "sku": "TEA-1" }] })).await.unwrap();
    let history: Vec<Option<String>> =
        sqlx::query_scalar("select trim_scale(amount)::text from price_history where variant_id = $1 order by effective_from")
            .bind(v)
            .fetch_all(&s.t.db.pool)
            .await
            .unwrap();
    assert_eq!(history, [Some("100".into()), Some("80".into()), None]);
}

#[tokio::test]
async fn list_finds_and_pages_without_gaps() {
    let s = Shop::new().await;
    let clothes = s.category("Одяг", None).await;
    let shirts = s.category("Футболки", Some(clothes)).await;
    let brand =
        s.t.app
            .execute(&s.owner, &SaveBrand { id: None, changes: BrandChanges { name: Some("Ґава 100%".into()), media_id: None } })
            .await
            .unwrap();
    for n in 0..25 {
        // Equal names check that pages hold on ids, not on names only.
        let name = if n < 10 { "Однакова".to_string() } else { format!("Товар {n}") };
        s.create(json!({ "translations": { "uk": { "name": name }, "en": { "name": format!("Thing {n}") } }, "categories": if n % 5 == 0 { vec![shirts] } else { vec![] },
            "brand_id": (n % 2 == 0).then_some(brand), "status": if n == 24 { "archived" } else { "active" },
            "variants": [{ "sku": format!("SKU_{n:03}"), "codes": { "ean": format!("48200{n:03}") }, "prices": { "UAH": { "amount": n.to_string() } } }] }))
        .await
        .unwrap();
    }
    let list = async |filter: Value, sort: Sort, cursor: Option<String>, limit: i64| {
        s.t.app.query(&s.owner, &ListProducts { filter: from(filter), sort, cursor, limit }).await.unwrap()
    };
    for sort in [Sort::Newest, Sort::Updated, Sort::Name] {
        let (mut seen, mut cursor) = (Vec::new(), None);
        loop {
            let page = list(json!({}), sort, cursor, 7).await;
            assert_eq!((page.total, page.total_is_partial), (24, false));
            seen.extend(page.items.into_iter().map(|i| i.id));
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        let mut unique = seen.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!((seen.len(), unique.len()), (24, 24), "{sort:?}");
    }
    let found = async |filter: Value| list(filter, Sort::Name, None, 100).await.items.len();
    assert_eq!(found(json!({ "category": clothes })).await, 5, "with everything inside");
    assert_eq!(found(json!({ "category": clothes, "direct": true })).await, 0, "as the tree counts them");
    assert_eq!(found(json!({ "category": shirts, "direct": true })).await, 5);
    assert_eq!(found(json!({ "uncategorized": true })).await, 19);
    assert_eq!(found(json!({ "status": "archived" })).await, 1);
    assert_eq!(found(json!({ "q": "thing 12" })).await, 1, "another language");
    assert_eq!(found(json!({ "q": "ТОВАР ґава" })).await, 7, "a name and a brand together");
    assert_eq!(found(json!({ "q": "4820007" })).await, 0);
    assert_eq!(found(json!({ "q": "48200007" })).await, 1);
    assert_eq!(found(json!({ "q": "100%" })).await, 12, "a per cent sign is just a sign");
    assert_eq!(found(json!({ "q": "SKU_003" })).await, 1);
    assert_eq!(found(json!({ "q": "S%3" })).await, 0);
    let row = &list(json!({ "q": "SKU_012" }), Sort::Newest, None, 5).await.items[0];
    assert_eq!(
        (row.title.as_str(), row.brand.as_deref(), row.prices["UAH"].min.as_str(), row.variants),
        ("Товар 12", Some("Ґава 100%"), "12", 1)
    );
    let bad = ListProducts { filter: Default::default(), sort: Sort::Name, cursor: Some("x".into()), limit: 5 };
    assert_eq!(code(s.t.app.query(&s.owner, &bad).await), "bad_cursor");
    // The number of what is found is the same whether it fits on one page or not.
    for (q, limit, all) in
        [("SKU_003", 50, 1), ("нічого такого", 50, 0), ("Thing", 24, 24), ("Thing", 23, 24), ("Th", 24, 24), ("Th", 23, 24)]
    {
        let page = list(json!({ "q": q }), Sort::Newest, None, limit).await;
        assert_eq!((page.total, page.next.is_some()), (all, all > limit), "{q}, {limit}");
    }
    let of_names = list(json!({}), Sort::Name, None, 5).await.next;
    let mixed = ListProducts { filter: Default::default(), sort: Sort::Updated, cursor: of_names, limit: 5 };
    assert_eq!(code(s.t.app.query(&s.owner, &mixed).await), "bad_cursor");

    // Renaming a brand reaches its products in the background.
    s.t.app
        .execute(&s.owner, &SaveBrand { id: Some(brand), changes: BrandChanges { name: Some("Сорока".into()), media_id: None } })
        .await
        .unwrap();
    let stop = CancellationToken::new();
    let run = tokio::spawn(system::register(Worker::new(s.t.app.clone(), 2, Duration::from_secs(5))).run(stop.clone()));
    let began = Instant::now();
    while found(json!({ "q": "сорока" })).await != 12 {
        assert!(began.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    stop.cancel();
    run.await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &DeleteBrand { id: brand }).await), "brand_in_use");
}

#[tokio::test]
async fn bulk_action_fails_only_where_it_fails() {
    let s = Shop::new().await;
    let c = s.category("Акції", None).await;
    let mut ids = Vec::new();
    for n in 0..4 {
        ids.push(s.create(json!({ "translations": { "uk": { "name": format!("Т{n}") } }, "variants": [{ "sku": format!("B{n}"), "prices": { "UAH": { "amount": "99.90" } } }] })).await.unwrap());
    }
    let ghost = Uuid::now_v7();
    let bulk =
        async |who: &Who, ids: &[Uuid], action: Value| s.t.app.execute(who, &BulkEdit { ids: ids.into(), action: from(action) }).await;
    let r = bulk(&s.owner, &[ids[0], ghost, ids[1]], json!({ "do": "add_categories", "categories": [c] })).await.unwrap();
    assert_eq!((r.changed, r.unchanged, r.failed.len(), r.failed[0].id, &r.failed[0].title[..]), (2, 0, 1, ghost, ""));
    let r = bulk(&s.owner, &ids, json!({ "do": "add_categories", "categories": [c] })).await.unwrap();
    assert_eq!((r.changed, r.unchanged), (2, 2));
    let r = bulk(&s.owner, &ids, json!({ "do": "change_prices", "currency": "UAH", "percent": "-15", "round_to": "1", "cross_out": true }))
        .await
        .unwrap();
    assert_eq!(r.changed, 4);
    assert_eq!(s.get(ids[3]).await.variants[0].prices["UAH"], PriceView { amount: "85".into(), compare_at: Some("99.9".into()) });
    let r = bulk(&s.owner, &ids, json!({ "do": "set_brand", "brand_id": ghost })).await.unwrap();
    assert_eq!((r.changed, r.failed.len(), &r.failed[0].code[..]), (0, 4, "unknown_brand"));
    let mut names: Vec<&str> = r.failed.iter().map(|f| f.title.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Т0", "Т1", "Т2", "Т3"]);
    let editor = s.person("e@example.com", &["catalog.read", "catalog.write"]).await;
    let r = bulk(&editor, &ids, json!({ "do": "change_prices", "currency": "UAH", "percent": "10", "round_to": "1" })).await.unwrap();
    assert_eq!((r.changed, &r.failed[0].code[..]), (0, "denied"));
    // A coarse step would make cheap things free, so they stay as they are and are named.
    s.update(ids[0], json!({ "variants": [{ "sku": "B0", "prices": { "UAH": { "amount": "4.40" } } }] })).await.unwrap();
    let r =
        bulk(&s.owner, &ids[..2], json!({ "do": "change_prices", "currency": "UAH", "percent": "-10", "round_to": "10" })).await.unwrap();
    assert_eq!((r.changed, r.failed.len(), &r.failed[0].code[..]), (1, 1, "rounding_is_too_coarse"));
    assert_eq!(s.get(ids[0]).await.variants[0].prices["UAH"].amount, "4.4");
    assert!(serde_json::from_value::<BulkAction>(json!({ "do": "set_brand" })).is_err(), "forgetting the brand must not remove it");
    // Two people at once, the same products in different order.
    let mut back = ids.clone();
    back.reverse();
    let (x, y) = tokio::join!(
        bulk(&s.owner, &ids, json!({ "do": "set_status", "status": "active" })),
        bulk(&s.owner, &back, json!({ "do": "set_status", "status": "archived" }))
    );
    assert_eq!((x.unwrap().changed, y.unwrap().changed), (4, 4));
    let r = bulk(&s.owner, &ids[..2], json!({ "do": "delete" })).await.unwrap();
    assert_eq!((r.changed, s.count("select count(*) from product").await), (2, 2));
}

// ---------- Files ----------

#[tokio::test(flavor = "multi_thread")]
async fn file_that_goes_out_and_in_changes_nothing() {
    let s = Shop::new().await;
    let (size, v) = s.sizes().await;
    let (clothes, odd) = (s.category("Одяг", None).await, s.category("Кава; чай > інше", None).await);
    // Two categories with the same name can be told apart only by their ids.
    let (twin, twin2) = (s.category("Новинки", Some(clothes)).await, s.category("Новинки", Some(clothes)).await);
    let label = |t: &str| [("uk".to_string(), t.to_string())].into();
    let choices = ["Бавовна", "Льон; тонкий"].map(|c| AttributeChoiceInput { label: label(c), ..Default::default() }).into();
    let input = AttributeInput {
        code: Some("material".into()),
        kind: Some("enum".into()),
        label: label("Матеріал"),
        choices,
        ..Default::default()
    };
    let material = s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap();
    let choice: Vec<Uuid> = sqlx::query_scalar("select id from attribute_choice order by position").fetch_all(&s.t.db.pool).await.unwrap();
    let input = AttributeInput { code: Some("care".into()), kind: Some("text".into()), label: label("Догляд"), ..Default::default() };
    let care = s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap();
    let mut ids = Vec::new();
    ids.push(s.create(json!({ "translations": { "uk": { "name": "=1+1", "summary": "-", "description_html": "<p>Перший рядок</p>\n<p>\"Другий\", і; ще</p>\n" }, "en": { "name": "Shirt" } },
        "categories": [twin2, odd, twin], "options": [size], "status": "active",
        "attributes": { material.to_string(): { "kind": "enum", "value": choice }, care.to_string(): { "kind": "text", "value": { "uk": "- не прати", "en": "do not wash" } } },
        "variants": [{ "sku": "-S", "values": [v[0]], "prices": { "UAH": { "amount": "1.234", "compare_at": "120" }, "USD": { "amount": "2.5" } }, "codes": { "ean": "0001", "mpn": "-" } },
                     { "sku": "+M", "values": [v[1]], "weight_g": "200", "status": "hidden" }] })).await.unwrap());
    ids.push(s.create(json!({ "translations": { "uk": { "name": "Проста" } }, "kind": "service", "stores": [] })).await.unwrap());
    let mut before = Vec::new();
    for id in &ids {
        before.push(s.get(*id).await);
    }
    let file = s.export().await;
    assert!(file.starts_with('\u{feff}') && file.contains("'=1+1") && file.contains("'+M"), "{file}");
    let r = s.import(&file).await;
    assert_eq!((r.created, r.updated, r.unchanged, r.failed), (0, 0, 2, 0), "{:?}", s.errors(r.id).await);
    for (id, p) in ids.iter().zip(before) {
        assert_eq!(s.get(*id).await, p);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn file_creates_updates_and_explains() {
    let s = Shop::new().await;
    s.sizes().await;
    let r = s
        .import(
            "product;sku;name;categories;brand;option:size;price;status;code:ean\n\
             shirt;TS-S;Футболка;Одяг > Футболки; ;S;199,90;active;111\n\
             shirt;TS-XL;;;;XL;219,90;;222\n\
             ;CUP;Чашка;\"Посуд; Акції\";Гончар;;50;active;\n\
             ;PLATE;Тарілка;посуд;гончар;;70;;\n\
             ;NONAME;;;Нікому не відомий;;5;;\n\
             ;BAD;Погана;;;;дорого;;\n",
        )
        .await;
    assert_eq!((r.created, r.updated, r.failed, r.total, r.processed), (3, 0, 2, 6, 6));
    assert_eq!(s.errors(r.id).await, [(6, "required".into(), "name:uk".into()), (7, "bad_number".into(), "price:UAH".into())]);
    let one = async |q: &str| {
        let l = ListProducts { filter: from(json!({ "q": q })), sort: Sort::Newest, cursor: None, limit: 5 };
        s.get(s.t.app.query(&s.owner, &l).await.unwrap().items[0].id).await
    };
    let shirt = one("TS-XL").await;
    assert_eq!((shirt.variants.len(), shirt.variants[1].prices["UAH"].amount.as_str()), (2, "219.9"));
    let names: Vec<String> = sqlx::query_scalar("select name from category_translation order by 1").fetch_all(&s.t.db.pool).await.unwrap();
    assert_eq!(names, ["Акції", "Одяг", "Посуд", "Футболки"], "created once, case does not matter");
    let brands: Vec<String> = sqlx::query_scalar("select name from brand").fetch_all(&s.t.db.pool).await.unwrap();
    assert_eq!(brands, ["Гончар"], "the brand of a refused product is gone with it");
    assert_eq!(s.count("select count(*) from option_value").await, 4, "XL is new");

    // A list of prices: lines of one product stand apart, and nothing else changes.
    let r = s.import("sku,price\nTS-S,150\ncup,-\nTS-XL,160\nNEW,1").await;
    assert_eq!((r.created, r.updated, r.failed), (0, 2, 1));
    let shirt = one("TS-S").await;
    assert_eq!(shirt.variants.iter().map(|v| v.prices["UAH"].amount.as_str()).collect::<Vec<_>>(), ["150", "160"]);
    assert_eq!((shirt.version, shirt.translations["uk"].name.as_str()), (2, "Футболка"));
    let cup = one("CUP").await;
    assert!(cup.variants[0].prices.is_empty() && cup.brand_id.is_some(), "a dash removes, an absent column does not");
}

/// The worker dies in the middle: counters, products and the place to continue from stay together.
#[tokio::test(flavor = "multi_thread")]
async fn interrupted_import_goes_on_from_the_same_place() {
    let s = Shop::new().await;
    let mut file = String::from("sku,name,price\n");
    for n in 0..450 {
        file += &format!("I{n:04},Товар {n},{}\n", n + 1);
    }
    let id = transfer::upload(&s.t.app, &s.owner, "x.csv", file.into()).await.unwrap();
    s.t.app.execute(&s.owner, &StartImport { id }).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &StartImport { id }).await), "already_started");
    // Each portion is first cut off in the middle, as if the process had died, and then done to the end.
    let portion = transfer::ImportPortion { run: id };
    for _ in 0..2 {
        let cut = tokio::time::timeout(Duration::from_millis(60), s.t.app.execute(&Who::system(), &portion)).await;
        assert!(cut.is_err(), "too fast to be interrupted");
        s.t.app.execute(&Who::system(), &portion).await.unwrap();
    }
    let half = s.t.app.query(&s.owner, &GetImport { id }).await.unwrap();
    assert_eq!((half.processed, half.created, s.count("select count(*) from product").await), (200, 200, 200));
    let r = s.finish(id).await;
    assert_eq!((r.state.as_str(), r.created, r.failed, r.processed), ("done", 450, 0, 450));
    assert_eq!((s.count("select count(*) from product").await, s.count("select count(*) from variant").await), (450, 450));
    assert_eq!(s.count("select count(*) from event_outbox where kind = 'product.created'").await, 450);
}

#[tokio::test]
async fn import_needs_rights() {
    let s = Shop::new().await;
    let editor = s.person("ed@example.com", &["catalog.read", "catalog.write"]).await;
    let reader = s.person("r@example.com", &["catalog.read"]).await;
    let upload = async |who: &Who, file: &'static str| transfer::upload(&s.t.app, who, "x.csv", file.into()).await;
    assert_eq!(code(upload(&reader, "sku,name\n1,2").await), "denied");
    let id = upload(&editor, "sku,name,price\n1,2,3").await.unwrap();
    assert_eq!(code(s.t.app.execute(&editor, &StartImport { id }).await), "denied", "the price column needs the right to prices");
    let id = upload(&editor, "sku,name\n1,2").await.unwrap();
    s.t.app.execute(&editor, &StartImport { id }).await.unwrap();
    assert!(Export::new(&s.t.app, &reader, ProductFilter::default(), true, false).await.is_ok());
    assert_eq!(code(Export::new(&s.t.app, &s.t.anyone(), ProductFilter::default(), true, true).await.map(|_| ())), "unauthenticated");
}

/// A language that the store does not speak any more may come back.
#[tokio::test(flavor = "multi_thread")]
async fn removed_language_keeps_its_texts_and_disturbs_nobody() {
    let s = Shop::new().await;
    let both = |uk: &str, en: &str| -> BTreeMap<String, String> { [("uk".to_string(), uk.to_string()), ("en".into(), en.into())].into() };
    let input = |values: Vec<OptionValueInput>, label| OptionInput { code: Some("size".into()), label, values, ..Default::default() };
    let first = vec![OptionValueInput { label: both("Малий", "Small"), ..Default::default() }];
    let size = s.t.app.execute(&s.owner, &SaveOption { id: None, input: input(first, both("Розмір", "Size")) }).await.unwrap();
    let care =
        AttributeInput { code: Some("care".into()), kind: Some("text".into()), label: both("Догляд", "Care"), ..Default::default() };
    let care = s.t.app.execute(&s.owner, &SaveAttribute { id: None, input: care }).await.unwrap();
    let option = async || s.t.app.query(&s.owner, &ListOptions).await.unwrap().remove(0);
    let small = option().await.values[0].id;
    let id = s.create(json!({ "translations": { "uk": { "name": "Футболка" }, "en": { "name": "Shirt" } }, "options": [size],
        "attributes": { care.to_string(): { "kind": "text", "value": { "uk": "Прати", "en": "Wash" } } }, "variants": [{ "sku": "R-S", "values": [small] }] })).await.unwrap();
    s.t.app.execute(&s.owner, &UpdateStore { id: s.store, locales: Some(vec!["uk".into()]), ..Default::default() }).await.unwrap();

    // Forms send back what they have read, or only what they show. Neither loses the other language.
    let o = option().await;
    let same = OptionValueInput { id: Some(small), label: o.values[0].label.clone(), ..Default::default() };
    s.t.app.execute(&s.owner, &SaveOption { id: Some(size), input: input(vec![same], o.label.clone()) }).await.unwrap();
    let only = |t: &str| [("uk".to_string(), t.to_string())].into();
    let shown = OptionValueInput { id: Some(small), label: only("Маленький"), ..Default::default() };
    s.t.app.execute(&s.owner, &SaveOption { id: Some(size), input: input(vec![shown], only("Розмір")) }).await.unwrap();
    let o = option().await;
    assert_eq!((&o.label, &o.values[0].label), (&both("Розмір", "Size"), &both("Маленький", "Small")));
    let p = s.get(id).await;
    s.update(id, json!({ "translations": p.translations, "attributes": p.attributes })).await.unwrap();
    assert_eq!(
        field(s.update(id, json!({ "translations": { "en": { "name": "Another" } } })).await).0,
        "unknown_language",
        "new texts are for living languages"
    );

    let copy = s.get(s.t.app.execute(&s.owner, &CopyProduct { id }).await.unwrap()).await;
    assert_eq!((copy.translations["en"].name.as_str(), &copy.attributes), ("Shirt", &p.attributes));
    let r = s.import("sku,attribute:care,option:size,name\nR-S,Не прати,,\nR-NEW,,Великий,Нова").await;
    assert_eq!((r.updated, r.created, r.failed), (1, 1, 0), "{:?}", s.errors(r.id).await);
    assert_eq!(s.get(id).await.attributes[&care], AttributeValue::Text(both("Не прати", "Wash")));
    assert_eq!(option().await.values.len(), 2);
}

#[tokio::test]
async fn options_are_not_overwritten_by_an_old_form() {
    let s = Shop::new().await;
    let (size, v) = s.sizes().await;
    let label = |t: &str| -> BTreeMap<String, String> { [("uk".to_string(), t.to_string())].into() };
    let form = |version, names: &[(&str, Option<Uuid>)]| OptionInput {
        label: label("Розмір"),
        values: names.iter().map(|(n, id)| OptionValueInput { id: *id, label: label(n), ..Default::default() }).collect(),
        version,
        ..Default::default()
    };
    let old = [("S", Some(v[0])), ("M", Some(v[1])), ("L", Some(v[2]))];
    let more = [&old[..], &[("XL", None)]].concat();
    s.t.app.execute(&s.owner, &SaveOption { id: Some(size), input: form(Some(1), &more) }).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &SaveOption { id: Some(size), input: form(Some(1), &old) }).await), "stale");
    assert_eq!(s.count("select count(*) from option_value").await, 4);
}

/// The price in the shop and the last line of its history are the same, whoever comes first.
#[tokio::test(flavor = "multi_thread")]
async fn history_of_prices_follows_the_order_of_changes() {
    let s = Shop::new().await;
    let id = s
        .create(
            json!({ "translations": { "uk": { "name": "Чай" } }, "variants": [{ "sku": "TEA", "prices": { "UAH": { "amount": "1" } } }] }),
        )
        .await
        .unwrap();
    // All commands of one second have the same time in tests, which is the worst case.
    let all: Vec<_> = (2..30)
        .map(|n| {
            let (app, who) = (s.t.app.clone(), s.owner.clone());
            let changes = from(json!({ "variants": [{ "sku": "TEA", "prices": { "UAH": { "amount": n.to_string() } } }] }));
            tokio::spawn(async move { app.execute(&who, &UpdateProduct { id, version: None, changes }).await })
        })
        .collect();
    for a in all {
        a.await.unwrap().unwrap();
    }
    let (last, lines): (String, i64) =
        sqlx::query_as("select (array_agg(trim_scale(amount)::text order by effective_from desc))[1], count(*) from price_history")
            .fetch_one(&s.t.db.pool)
            .await
            .unwrap();
    assert_eq!((last, lines), (s.get(id).await.variants[0].prices["UAH"].amount.clone(), 29));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_save_and_one_of_them_learns_about_it() {
    let s = Shop::new().await;
    let id = s.create(json!({ "translations": { "uk": { "name": "Спільний" } } })).await.unwrap();
    for version in 1..15 {
        let save = |name: &str| UpdateProduct {
            id,
            version: Some(version),
            changes: from(json!({ "translations": { "uk": { "name": format!("{name} {version}") } } })),
        };
        let (a, b) = (save("А"), save("Б"));
        let (a, b) = tokio::join!(s.t.app.execute(&s.owner, &a), s.t.app.execute(&s.owner, &b));
        assert!(a.is_ok() != b.is_ok(), "version {version}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_of_one_product_find_each_other_anywhere() {
    let s = Shop::new().await;
    s.sizes().await;
    let mut file = String::from("product,sku,name,option:size,price\nshirt,SH-S,Футболка,S,1\n");
    for n in 0..250 {
        file += &format!(",F{n},Інший {n},,{}\n", n + 1);
    }
    file += "shirt,SH-M,,M,2\nbad,BAD-S,Зламана,S,1\nbad,BAD-M,,M,дорого\n";
    let r = s.import(&file).await;
    assert_eq!((r.created, r.updated, r.failed), (251, 1, 2), "{:?}", s.errors(r.id).await);
    assert_eq!(s.count("select count(*) from product_translation where name = 'Футболка'").await, 1);
    assert_eq!(s.count("select count(*) from variant where sku like 'SH-%'").await, 2);
    // Half of a product would be worse than nothing: the corrected line alone would make a second one.
    assert_eq!(s.errors(r.id).await, [(254, "neighbour_failed".into(), "".into()), (255, "bad_number".into(), "price:UAH".into())]);
    assert_eq!(s.count("select count(*) from variant where sku like 'BAD-%'").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn trouble_with_one_item_does_not_reach_the_next() {
    let s = Shop::new().await;
    let label: BTreeMap<String, String> = [("uk".to_string(), "Дата".to_string())].into();
    let date = AttributeInput { code: Some("made".into()), kind: Some("date".into()), label, ..Default::default() };
    s.t.app.execute(&s.owner, &SaveAttribute { id: None, input: date }).await.unwrap();
    // The brand of the first product is gone together with it, and the second one needs the same brand.
    let r = s
        .import("sku,name,brand,attribute:made,meta_title:en\nA,Перший,Новий,0000-01-01,\nB,Другий,Новий,2026-01-02,\nC,Третій,,,Third")
        .await;
    assert_eq!((r.created, r.failed), (1, 2));
    assert_eq!(s.errors(r.id).await, [(2, "bad_date".into(), "attribute:made".into()), (4, "required".into(), "name:en".into())]);
    assert_eq!(s.count("select count(*) from product p join brand b on b.id = p.brand_id").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_import_runs_and_a_stuck_one_can_go_on() {
    let s = Shop::new().await;
    for _ in 0..5 {
        let (a, b) = (s.person_free("sku,name\nA,1").await, s.person_free("sku,name\nB,2").await);
        let (x, y) = (StartImport { id: a }, StartImport { id: b });
        let (x, y) = tokio::join!(s.t.app.execute(&s.owner, &x), s.t.app.execute(&s.owner, &y));
        assert!(x.is_ok() != y.is_ok());
        let run = if x.is_ok() { a } else { b };
        // An error of the shop has used up all attempts.
        sqlx::query("update job set status = 'dead' where status = 'queued'").execute(&s.t.db.pool).await.unwrap();
        assert_eq!(s.t.app.query(&s.owner, &GetImport { id: run }).await.unwrap().state, "stuck");
        s.t.app.execute(&s.owner, &StartImport { id: run }).await.unwrap();
        assert_eq!(s.finish(run).await.state, "done");
        sqlx::query("delete from import_run").execute(&s.t.db.pool).await.unwrap();
    }
}

/// Lines are read by a thousand, and the thousandth is in the middle of a product. Its name is in the last line.
#[tokio::test(flavor = "multi_thread")]
async fn a_product_is_never_cut_in_half() {
    let s = Shop::new().await;
    s.sizes().await;
    let mut file = String::from("product,sku,name,option:size\n");
    for p in 0..70 {
        for v in 0..15 {
            file += &format!("p{p},P{p}-{v},{},R{v}\n", if v == 14 { format!("Товар {p}") } else { String::new() });
        }
    }
    let r = s.import(&file).await;
    assert_eq!((r.created, r.updated, r.failed), (70, 0, 0), "{:?}", s.errors(r.id).await);
    assert_eq!(s.count("select count(*) from variant").await, 1050);
}

/// Whoever corrects the file looks at the line that is named, not at the first line of the product.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_is_shown_at_its_own_line() {
    let s = Shop::new().await;
    s.sizes().await;
    s.import("sku,name\nTAKEN,Інший").await;
    let file = "product,sku,name,option:size,option:color,price,old_price,summary:en\n\
        a,A-S,Перший,S,,1,,\na,A-M,,M,,,5,\na,A-L,,L,,3,,\n\
        b,B-S,Другий,S,,1,,\nb,B-M,,M,Синій,2,,\n\
        c,C-S,Третій,S,,1,,\nc,C-M,,M,,2,,\nc,C-2,,M,,3,,\n\
        d,D-S,Четвертий,S,,1,,\nd,D-M,,M,,2,,No name\n";
    let r = s.import(file).await;
    let at: Vec<_> = s.errors(r.id).await.into_iter().filter(|e| e.1 != "neighbour_failed").map(|e| (e.0, e.1)).collect();
    assert_eq!((r.created, r.failed), (0, 10));
    assert_eq!(at.iter().map(|e| e.0).collect::<Vec<_>>(), [3, 6, 9, 10], "{at:?}");
}

/// Before an option can be removed, somebody has to find who still has it.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_in_use_can_be_found_and_added_to() {
    let s = Shop::new().await;
    let (size, v) = s.sizes().await;
    let label = |t: &str| -> BTreeMap<String, String> { [("uk".to_string(), t.to_string())].into() };
    let material = AttributeInput {
        code: Some("material".into()),
        kind: Some("enum".into()),
        label: label("Матеріал"),
        choices: vec![AttributeChoiceInput { label: label("Льон"), ..Default::default() }],
        ..Default::default()
    };
    let material = s.t.app.execute(&s.owner, &SaveAttribute { id: None, input: material }).await.unwrap();
    let add_value = async |t: &str| s.t.app.execute(&s.owner, &AddOptionValue { option: size, label: t.into() }).await;
    let add_choice = async |t: &str| s.t.app.execute(&s.owner, &AddAttributeChoice { attribute: material, label: t.into() }).await;
    let (xl, wool) = (add_value("XL").await.unwrap(), add_choice("Вовна").await.unwrap());
    let log = s.count("select count(*) from audit_log").await;
    assert_eq!(
        (add_value(" xl ").await.unwrap(), add_choice("вовна").await.unwrap()),
        (xl.clone(), wool.clone()),
        "the same one, not another"
    );
    assert_eq!(s.count("select count(*) from audit_log").await, log, "finding is not a change");
    assert_eq!(
        (field(add_value(" ").await).0, code(s.t.app.execute(&s.owner, &AddOptionValue { option: material, label: "S".into() }).await)),
        ("required", "not_found")
    );
    assert_eq!(s.count("select version::bigint from option_type").await, 2, "an open form learns about it");

    let a = s.create(json!({ "translations": { "uk": { "name": "А" } }, "options": [size], "variants": [{ "values": [v[0]] }, { "values": [xl.id] }] })).await.unwrap();
    let b = s
        .create(json!({ "translations": { "uk": { "name": "Б" } }, "options": [size], "variants": [{ "values": [v[0]] }],
        "attributes": { material.to_string(): { "kind": "enum", "value": [wool.id] } } }))
        .await
        .unwrap();
    s.create(json!({ "translations": { "uk": { "name": "В" } } })).await.unwrap();
    for (what, who) in [(size, vec![a, b]), (v[0], vec![a, b]), (xl.id, vec![a]), (v[1], vec![]), (material, vec![b]), (wool.id, vec![b])] {
        let filter = ProductFilter { uses: Some(what), ..Default::default() };
        assert_eq!(s.t.app.query(&s.owner, &ProductIds { filter }).await.unwrap(), who);
    }
}
