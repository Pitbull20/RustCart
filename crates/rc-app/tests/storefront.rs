//! What a visitor sees, and what they must not see.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::catalog::attribute::{AttributeChoiceInput, AttributeInput, SaveAttribute};
use rc_app::catalog::price::PriceView;
use rc_app::content::layout::PageKind;
use rc_app::storefront::{self, BlockShown, Card, CategoryPage, Found, Look, PriceTag, ProductPage, SitemapPart, SortBy, Target, Visit};
use rc_app::tax;
use serde_json::{Value, json};
use shop::{Shop, from};
use std::collections::BTreeMap;
use uuid::Uuid;

impl Shop {
    async fn visit(&self, locale: &str, currency: &str) -> Visit {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.t.app, front, locale, Some(currency)).unwrap()
    }
    async fn product(&self, id: Uuid, sku: Option<&str>) -> Option<ProductPage> {
        match storefront::product(&self.t.app, &self.visit("uk", "UAH").await, id, sku, false).await.unwrap() {
            Some(Found::Page(p)) => Some(*p),
            _ => None,
        }
    }
    async fn list(&self, category: Uuid, sort: SortBy, page: i64) -> Option<CategoryPage> {
        let look = Look { sort, page, ..Default::default() };
        storefront::category(&self.t.app, &self.visit("uk", "UAH").await, category, &look).await.unwrap()
    }
    /// On the first page, as it is until the owner has touched it.
    async fn newest(&self) -> Vec<Card> {
        let mut v = self.visit("uk", "UAH").await;
        v.arrange(PageKind::Home, None, None);
        let tree = storefront::menu(&self.t.app, &v).await.unwrap();
        let blocks = storefront::blocks(&self.t.app, &v, &tree).await.unwrap();
        let shown = blocks.into_values().flatten().find_map(|b| match b.content {
            BlockShown::Products { products, .. } => Some(products),
            _ => None,
        });
        shown.unwrap_or_default()
    }
    async fn names(&self, category: Uuid, sort: SortBy) -> Vec<String> {
        self.list(category, sort, 1).await.unwrap().shelf.products.into_iter().map(|c| c.name).collect()
    }
}
/// `100.00`, `від 100.00`, `100.00 (120.00)`
fn tag(t: Option<&PriceTag>) -> String {
    let Some(t) = t else { return "—".into() };
    let from = if t.from { "від " } else { "" };
    let old = t.old.as_ref().map(|o| format!(" ({})", o.text())).unwrap_or_default();
    format!("{from}{}{old}", t.price.text())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_is_found_by_its_domain() {
    let s = Shop::new().await;
    let find = async |host: &str, main| storefront::find(&s.t.app, host, main).await.unwrap().map(|f| (f.id, f.domain));
    assert_eq!(find("shop.example", true).await, Some((s.store, None)), "a store without a domain lives where the shop itself does");
    assert_eq!(find("shop.example", false).await, None);
    let second = s.another_store("second").await;
    assert_eq!(find("shop.example", true).await.unwrap().0, s.store, "the first one");
    s.set(|x| x.domains = Some(vec!["one.example".into(), "old.example".into()])).await;
    assert_eq!(find("old.example", false).await, Some((s.store, Some("one.example".into()))));
    assert_eq!(find("shop.example", true).await.unwrap().0, second);

    let v = s.visit("xx", "XXX").await;
    assert_eq!((v.locale.as_str(), v.currency.code()), ("uk", "UAH"), "what the store does not have is not a mistake");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_is_on_sale_here_is_shown() {
    let s = Shop::new().await;
    let root = s.category("Одяг", None).await;
    let inside = s.category("Футболки", Some(root)).await;
    let a = s.goods("Біла", inside, "100").await;
    let second = s.another_store("second").await;
    for (name, changes) in [
        ("Чернетка", json!({ "status": "draft" })),
        ("Архів", json!({ "status": "archived" })),
        ("Ніде", json!({ "stores": [] })),
        ("В іншому магазині", json!({ "stores": [second] })),
    ] {
        let id = s.goods(name, inside, "100").await;
        s.update(id, changes).await.unwrap();
        assert!(s.product(id, None).await.is_none(), "{name}");
    }
    let (early, late) = (s.goods("Ще рано", inside, "100").await, s.goods("Вже пізно", inside, "100").await);
    let dates = "update product_store set available_from = now() + $2 * interval '1 day', available_until = now() + $3 * interval '1 day' where product_id = $1";
    for (id, from, until) in [(early, 1, 2), (late, -2, -1)] {
        sqlx::query(dates).bind(id).bind(from).bind(until).execute(&s.t.db.pool).await.unwrap();
        // There is no command for dates yet, so what follows from them has to be asked for.
        let refresh = rc_app::catalog::product::RefreshPortion { whose: Default::default(), after: None };
        s.t.app.execute(&rc_app::Who::system(), &refresh).await.unwrap();
        assert!(s.product(id, None).await.is_none());
    }
    assert_eq!(s.names(root, SortBy::Own).await, ["Біла"], "with everything deeper, each once");
    s.update(a, json!({ "categories": [inside, root] })).await.unwrap();
    assert_eq!(s.list(root, SortBy::Own, 1).await.unwrap().shelf.paging.total, 1);
    let v = s.visit("uk", "UAH").await;
    assert_eq!(s.newest().await.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Біла"]);
    let entries = async |p| storefront::sitemap_part(&s.t.app, &v, p).await.unwrap().into_iter().map(|e| e.url).collect::<Vec<_>>();
    assert_eq!(entries(SitemapPart::Products { after: None }).await, ["/bila"]);
    assert_eq!(entries(SitemapPart::Sections).await, ["/", "/en/", "/odiah", "/futbolky"]);

    // A draft is shown to those who work here, and an archived one says goodbye.
    let draft = s.goods("Нова", inside, "1").await;
    s.update(draft, json!({ "status": "draft" })).await.unwrap();
    let look = async |id, staff| storefront::product(&s.t.app, &v, id, None, staff).await.unwrap();
    assert!(look(draft, false).await.is_none());
    assert!(matches!(look(draft, true).await, Some(Found::Page(p)) if p.hidden.as_deref() == Some("draft")));
    s.update(draft, json!({ "status": "archived" })).await.unwrap();
    assert!(matches!(look(draft, false).await, Some(Found::Gone { tree }) if tree.crumbs.last().unwrap().name == "Футболки"));

    // A hidden category takes away everything below it, but not the products themselves.
    s.update_category(root, json!({ "status": "hidden" })).await.unwrap();
    assert!(s.list(root, SortBy::Own, 1).await.is_none() && s.list(inside, SortBy::Own, 1).await.is_none());
    let p = s.product(a, None).await.unwrap();
    assert!(p.crumbs().is_empty());
    assert!(storefront::menu(&s.t.app, &v).await.unwrap().menu.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_are_sorted_and_cut_into_pages() {
    let s = Shop::new().await;
    let c = s.category("Усе", None).await;
    for (name, price) in [("Їжак", "30"), ("Абрикос", "20"), ("Яблуко", "10"), ("Ґудзик", "40")] {
        s.goods(name, c, price).await;
    }
    s.create(json!({ "status": "active", "categories": [c], "translations": { "uk": { "name": "Без ціни" } } })).await.unwrap();
    assert_eq!(s.names(c, SortBy::Newest).await[..2], ["Без ціни", "Ґудзик"]);
    assert_eq!(s.names(c, SortBy::Cheapest).await, ["Яблуко", "Абрикос", "Їжак", "Ґудзик", "Без ціни"]);
    assert_eq!(s.names(c, SortBy::Dearest).await, ["Ґудзик", "Їжак", "Абрикос", "Яблуко", "Без ціни"], "without a price always last");
    assert_eq!(s.names(c, SortBy::Name).await, ["Абрикос", "Без ціни", "Ґудзик", "Їжак", "Яблуко"], "as the Ukrainian alphabet says");
    for n in 0..20 {
        s.goods(&format!("Ще {n}"), c, "5").await;
    }
    let (first, second) = (s.list(c, SortBy::Own, 1).await.unwrap(), s.list(c, SortBy::Own, 2).await.unwrap());
    assert_eq!(
        (first.shelf.products.len(), second.shelf.products.len(), second.shelf.paging.pages, second.shelf.paging.total),
        (24, 1, 2, 25)
    );
    assert!(first.shelf.products.iter().all(|p| p.id != second.shelf.products[0].id));
    assert!(s.list(c, SortBy::Own, 3).await.is_none(), "there is no such page");
    let empty = s.category("Порожня", None).await;
    assert_eq!(s.list(empty, SortBy::Own, 1).await.unwrap().shelf.paging.total, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn prices_are_shown_with_the_tax_of_the_country() {
    let s = Shop::new().await;
    let c = s.category("Усе", None).await;
    let (size, v) = s.sizes().await;
    let id = s.goods("Проста", c, "100").await;
    let old = PriceView { amount: "100".into(), compare_at: Some("150".into()) };
    s.update(id, json!({ "variants": [{ "id": s.get(id).await.variants[0].id, "prices": { "UAH": old, "USD": { "amount": "2.5" } } }] }))
        .await
        .unwrap();
    let price = |uah: &str| json!({ "UAH": { "amount": uah } });
    let many = s
        .create(
            json!({ "status": "active", "categories": [c], "options": [size], "translations": { "uk": { "name": "Різна" } }, "variants": [
            { "sku": "S", "values": [v[0]], "prices": price("240") },
            { "sku": "M", "values": [v[1]], "prices": price("120") },
            { "sku": "HID", "values": [v[2]], "prices": price("1"), "status": "hidden" }] }),
        )
        .await
        .unwrap();
    let shown = async || {
        let list = s.list(c, SortBy::Own, 1).await.unwrap();
        list.shelf.products.iter().map(|p| tag(p.price.as_ref())).collect::<Vec<_>>()
    };
    assert_eq!(shown().await, ["від 120.00", "100.00 (150.00)"]);
    assert_eq!(s.product(id, None).await.unwrap().tax_included, None, "no country, no tax");

    s.tax("20").await;
    assert_eq!(shown().await, ["від 120.00", "100.00 (150.00)"], "written with the tax, shown with the tax");
    assert_eq!(s.product(id, None).await.unwrap().tax_included, Some(true));
    s.set(|x| x.show_prices_with_tax = Some(false)).await;
    assert_eq!(shown().await, ["від 100.00", "83.33 (125.00)"]);
    s.set(|x| x.country = Some(None)).await;
    assert_eq!(shown().await, ["від 120.00", "100.00 (150.00)"], "nobody knows the tax any more");
    s.set(|x| x.country = Some(Some("UA".into()))).await;
    s.t.app.execute(&s.owner, &tax::SetPricesIncludeTax { currency: "UAH".into(), include: false }).await.unwrap();
    assert_eq!(shown().await, ["від 120.00", "100.00 (150.00)"]);
    s.set(|x| x.show_prices_with_tax = Some(true)).await;
    assert_eq!(shown().await, ["від 144.00", "120.00 (180.00)"]);
    let p = s.product(many, Some("s")).await.unwrap();
    assert_eq!((tag(p.chosen.as_ref().unwrap().price.as_ref()), tag(p.price.as_ref())), ("288.00".into(), "від 144.00".into()));

    // The old price that has become the same after rounding is not an old price.
    s.t.app.execute(&s.owner, &tax::SetPricesIncludeTax { currency: "UAH".into(), include: true }).await.unwrap();
    s.set(|x| x.show_prices_with_tax = Some(false)).await;
    let penny = s.goods("Дрібниця", c, "0.03").await;
    let same = json!({ "variants": [{ "id": s.get(penny).await.variants[0].id, "prices": { "UAH": { "amount": "0.03", "compare_at": "0.04" } } }] });
    s.update(penny, same).await.unwrap();
    assert_eq!(shown().await[0], "0.03", "0.025 and 0.0333");
    s.t.app.execute(&s.owner, &rc_app::catalog::product::DeleteProduct { id: penny }).await.unwrap();
    s.t.app.execute(&s.owner, &tax::SetPricesIncludeTax { currency: "UAH".into(), include: false }).await.unwrap();
    s.set(|x| x.show_prices_with_tax = Some(true)).await;

    // Another currency is another price, and other rules about the tax.
    let usd =
        storefront::category(&s.t.app, &s.visit("uk", "USD").await, c, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap();
    assert_eq!(usd.shelf.products.iter().map(|p| tag(p.price.as_ref())).collect::<Vec<_>>(), ["—", "2.50"]);

    // Of two classes the dearer is the one that costs more, not the one with the bigger number in the catalogue.
    let books = s.t.app.execute(&s.owner, &tax::SaveTaxClass { id: None, name: "Книги".into() }).await.unwrap();
    let book = s.goods("Книга", c, "110").await;
    s.update(book, json!({ "tax_class_id": books })).await.unwrap();
    assert_eq!(s.names(c, SortBy::Cheapest).await, ["Книга", "Проста", "Різна"], "110 without a tax, 120 and 144 with it");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_variant_is_chosen_by_links() {
    let s = Shop::new().await;
    let (size, v) = s.sizes().await;
    let value = |l: &str, swatch: &str| from(json!({ "label": { "uk": l }, "swatch": swatch }));
    let colour = rc_app::catalog::option::OptionInput {
        label: [("uk".into(), "Колір".into())].into(),
        display: from(json!("swatch")),
        values: vec![value("Чорний", "#000000"), value("Білий", "#ffffff")],
        ..Default::default()
    };
    let colour = s.t.app.execute(&s.owner, &rc_app::catalog::option::SaveOption { id: None, input: colour }).await.unwrap();
    let all = s.t.app.query(&s.owner, &rc_app::catalog::option::ListOptions).await.unwrap();
    let c: Vec<Uuid> = all.iter().find(|o| o.id == colour).unwrap().values.iter().map(|x| x.id).collect();
    let (black, white, common) = (s.picture().await, s.picture().await, s.picture().await);
    let variant = |sku: &str, c: Uuid, z: Uuid, m: Uuid| json!({ "sku": sku, "values": [c, z], "media": [m], "prices": { "UAH": { "amount": "10" } } });
    let id = s
        .create(json!({ "status": "active", "options": [colour, size], "media": [common, black, white], "translations": { "uk": { "name": "Футболка" } }, "variants": [
            variant("BLACK-S", c[0], v[0], black), variant("BLACK/M", c[0], v[1], black), variant("WHITE-S", c[1], v[0], white)] }))
        .await
        .unwrap();
    let p = s.product(id, None).await.unwrap();
    let links = |p: &ProductPage| {
        let of = |x: &storefront::ChoiceValue| format!("{}{}{}", if x.chosen { "*" } else { "" }, if x.exists { "" } else { "?" }, x.url);
        p.choices.iter().map(|c| c.values.iter().map(of).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    assert_eq!(links(&p), [["*/futbolka", "/futbolka?sku=WHITE-S"], ["*/futbolka", "/futbolka?sku=BLACK%2FM"]]);
    assert_eq!(p.pictures.len(), 3, "all of them until something is chosen");
    let p = s.product(id, Some("black/m")).await.unwrap();
    assert_eq!(links(&p), [["*/futbolka?sku=BLACK%2FM", "?/futbolka?sku=WHITE-S"], ["/futbolka", "*/futbolka?sku=BLACK%2FM"]]);
    assert_eq!(p.pictures.iter().map(|x| x.id).collect::<Vec<_>>(), [black, common], "its own first, then those that suit everybody");
    assert_eq!(p.choices[1].chosen.text, "M");
    assert_eq!(s.product(id, Some("NO-SUCH")).await.unwrap().chosen.unwrap().sku, "BLACK-S");

    // A hidden variant takes its pictures with it, everywhere.
    let mut variants = serde_json::to_value(s.get(id).await.variants).unwrap();
    for v in variants.as_array_mut().unwrap() {
        if v["sku"] != "WHITE-S" {
            v["status"] = json!("hidden");
        }
    }
    s.update(id, json!({ "media": [black, common, white], "variants": variants })).await.unwrap();
    let p = s.product(id, None).await.unwrap();
    assert_eq!(p.pictures.iter().map(|x| x.id).collect::<Vec<_>>(), [common, white]);
    assert_eq!(s.newest().await[0].picture.as_ref().unwrap().id, common);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_translated_is_shown_in_the_main_language() {
    let s = Shop::new().await;
    let c = s.category("Одяг", None).await;
    let a = s.goods("Шапка", c, "1").await;
    let en = s.visit("en", "UAH").await;
    let list = storefront::category(&s.t.app, &en, c, &Look { page: 1, ..Default::default() }).await.unwrap().unwrap();
    assert_eq!((list.name.as_str(), list.lang.as_deref(), list.url.as_str()), ("Одяг", Some("uk"), "/en/odiah"));
    assert_eq!((list.shelf.products[0].url.as_str(), list.shelf.products[0].lang.as_deref()), ("/en/shapka", Some("uk")));
    assert_eq!(json!(list.languages), json!({ "uk": "/odiah" }), "there is no English page yet");
    s.update(a, json!({ "translations": { "en": { "name": "Hat" } } })).await.unwrap();
    let Some(Found::Page(p)) = storefront::product(&s.t.app, &en, a, None, false).await.unwrap() else { panic!() };
    assert_eq!((p.name.as_str(), p.lang, p.url.as_str()), ("Hat", None, "/en/hat"));
    assert_eq!(json!(p.languages), json!({ "uk": "/shapka", "en": "/en/hat" }));
    for path in ["hat", "shapka"] {
        assert_eq!(storefront::resolve(&s.t.app, s.store, path).await.unwrap(), Some(Target::Product(a)));
    }

    let choice = |uk: &str, en: &str| AttributeChoiceInput {
        label: BTreeMap::from([("uk".into(), uk.into()), ("en".into(), en.into())]),
        ..Default::default()
    };
    let attribute = async |kind: &str, label: &str, choices: Vec<AttributeChoiceInput>| {
        let input = AttributeInput {
            kind: Some(kind.into()),
            label: [("uk".into(), label.into())].into(),
            unit: "г".into(),
            choices,
            ..Default::default()
        };
        s.t.app.execute(&s.owner, &SaveAttribute { id: None, input }).await.unwrap()
    };
    let (text, number, one) = (
        attribute("text", "Догляд", vec![]).await,
        attribute("number", "Вага", vec![]).await,
        attribute("enum", "Матеріал", vec![choice("Вовна", "Wool"), choice("Льон", "Linen")]).await,
    );
    let ids = s.t.app.query(&s.owner, &rc_app::catalog::attribute::ListAttributes).await.unwrap();
    let ids: Vec<Uuid> = ids.iter().find(|a| a.id == one).unwrap().choices.iter().map(|c| c.id).collect();
    let values = json!({ text.to_string(): { "kind": "text", "value": { "uk": "Не прати" } }, number.to_string(): { "kind": "number", "value": "1250.50" },
                         one.to_string(): { "kind": "enum", "value": ids } });
    s.update(a, json!({ "attributes": values })).await.unwrap();
    let Some(Found::Page(p)) = storefront::product(&s.t.app, &en, a, None, false).await.unwrap() else { panic!() };
    let seen: Vec<Value> = p.attributes.iter().map(|a| json!([a.name.text, a.name.lang, a.values])).collect();
    assert_eq!(
        json!(seen),
        json!([
            ["Догляд", "uk", [{ "kind": "text", "value": { "text": "Не прати", "lang": "uk" } }]],
            ["Вага", "uk", [{ "kind": "number", "value": "1250.5" }]],
            ["Матеріал", "uk", [{ "kind": "text", "value": { "text": "Wool", "lang": null } }, { "kind": "text", "value": { "text": "Linen", "lang": null } }]]
        ])
    );
}

/// Lists are read from what is kept ready in memory and in tables. Whatever happens to products, it has to be the same
/// as if it were made anew.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_kept_ready_follows_every_change() {
    let s = Shop::new().await;
    let second = s.another_store("second").await;
    sqlx::query("insert into store_domain (host, store_id) values ('second.example', $1)")
        .bind(second)
        .execute(&s.t.db.pool)
        .await
        .unwrap();
    let (a, b) = (s.category("А", None).await, s.category("Б", None).await);
    let lists = async |app: &rc_app::App| {
        let mut out = Vec::new();
        for (host, category) in [("shop.example", a), ("shop.example", b), ("second.example", a), ("second.example", b)] {
            let front = storefront::find(app, host, true).await.unwrap().unwrap();
            let v = Visit::new(app, front, "uk", None).unwrap();
            let page = storefront::category(app, &v, category, &Look { page: 1, ..Default::default() }).await.unwrap();
            out.push(page.map(|p| json!(p.shelf)));
        }
        out
    };
    let wrong = async |after: &str| {
        let files = rc_infra::Files::local(s.t.dir()).unwrap();
        let fresh = rc_app::App::new(s.t.db.pool.clone(), s.t.clock.clone(), rc_infra::Keyring::generate(), files);
        assert_eq!(lists(&s.t.app).await, lists(&fresh).await, "{after}");
        let prices = "select count(*) from (select x.price_list_id, v.product_id, min(x.amount) lo, max(x.amount) hi, p.tax_class_id,
                                                   (array_agg(x.compare_at order by x.amount, v.position))[1] as old
                         from product p join variant v on v.product_id = p.id join price x on x.variant_id = v.id where v.status = 'active' group by 1, 2, 5) w
                      full join product_price p on (p.price_list_id, p.product_id) = (w.price_list_id, w.product_id)
                      where (p.min, p.max, p.compare_at, p.tax_class_id) is distinct from (w.lo, w.hi, w.old, w.tax_class_id)";
        assert_eq!(s.count(prices).await, 0, "{after}");
        assert_eq!(rc_app::catalog::ready::mend(&s.t.app, &rc_app::Who::system()).await.unwrap(), 0, "{after}");
    };
    wrong("nothing").await;
    let mut all = Vec::new();
    for n in 0..5 {
        all.push(s.goods(&format!("Товар {n}"), a, "10").await);
    }
    wrong("create").await;
    assert_eq!(lists(&s.t.app).await[0].as_ref().unwrap()["paging"]["total"], 5);
    for action in [
        json!({ "do": "remove_stores", "stores": [second] }),
        json!({ "do": "add_stores", "stores": [second] }),
        json!({ "do": "add_categories", "categories": [b] }),
        json!({ "do": "change_prices", "currency": "UAH", "percent": "50", "round_to": "1" }),
        json!({ "do": "change_prices", "currency": "UAH", "percent": "-20", "round_to": "1", "cross_out": true }),
        json!({ "do": "remove_categories", "categories": [a] }),
        json!({ "do": "set_status", "status": "archived" }),
        json!({ "do": "set_status", "status": "active" }),
        json!({ "do": "remove_stores", "stores": [s.store] }),
    ] {
        let edit = rc_app::catalog::product::BulkEdit { ids: all[..3].to_vec(), action: from(action.clone()) };
        let r = s.t.app.execute(&s.owner, &edit).await.unwrap();
        assert!(r.failed.is_empty() && r.changed == 3, "{action}");
        wrong(&action.to_string()).await;
    }
    let class = s.t.app.execute(&s.owner, &tax::SaveTaxClass { id: None, name: "Книги".into() }).await.unwrap();
    s.update(all[3], json!({ "tax_class_id": class })).await.unwrap();
    wrong("another tax class").await;
    let sku = s.get(all[4]).await.variants[0].sku.clone();
    s.import(&format!("sku,price,categories\n{sku},77,Б; В\n,5,А\n")).await;
    wrong("import").await;
    s.t.app.execute(&s.owner, &rc_app::catalog::product::CopyProduct { id: all[0] }).await.unwrap();
    wrong("copy").await;
    s.t.app.execute(&s.owner, &rc_app::catalog::category::DeleteCategory { id: b }).await.unwrap();
    wrong("a category is gone").await;
    let shown = lists(&s.t.app).await[0].as_ref().unwrap()["paging"]["total"].as_i64().unwrap();
    s.t.app.execute(&s.owner, &rc_app::catalog::product::DeleteProduct { id: all[3] }).await.unwrap();
    assert_eq!(lists(&s.t.app).await[0].as_ref().unwrap()["paging"]["total"], shown - 1);
    wrong("a product is gone").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_menu_stays_small_in_a_big_shop() {
    let s = Shop::new().await;
    let first = s.category("Перша", None).await;
    for n in 0..12 {
        s.category(&format!("Усередині {n}"), Some(first)).await;
    }
    for n in 0..45 {
        s.category(&format!("Ще {n}"), None).await;
    }
    let menu = storefront::menu(&s.t.app, &s.visit("uk", "UAH").await).await.unwrap().menu;
    assert_eq!((menu.len(), menu[0].children.len(), menu[0].more, menu[1].more), (40, 10, true, false));
    assert_eq!(menu[0].children[0].name, "Усередині 0", "the first ones, as the owner has put them");
    let here = s.list(first, SortBy::Own, 1).await.unwrap().tree;
    assert_eq!((here.children.len(), here.menu[0].children.len()), (12, 10), "the page of the category itself has all of them");
}
