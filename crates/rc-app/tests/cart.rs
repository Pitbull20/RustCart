//! The cart: what gets into it, what it costs, and what the customer is told.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::cart::{AddToCart, Changed, Place, SetQuantity, UseCode, use_code};
use rc_app::catalog::product::{DeleteProduct, ProductFilter};
use rc_app::catalog::transfer::{self, Export};
use rc_app::inventory::{ListMovements, ListStock, SetStock, StockFilter, StockLevel};
use rc_app::promotion::{DeletePromotion, GetPromotion, ListCodes, MakeCodes, SavePromotion};
use rc_app::storefront::{self, CartPage, Visit};
use rc_app::{Result, system};
use serde_json::{Value, json};
use shop::{Shop, code, field, from};
use uuid::Uuid;

impl Shop {
    fn place(&self) -> Place {
        Place { store: self.store, locale: "uk".into(), currency: "UAH".into() }
    }
    async fn variant(&self, product: Uuid) -> Uuid {
        self.get(product).await.variants[0].id
    }
    async fn add(&self, token: Option<&str>, variant: Uuid, qty: &str) -> Result<Changed> {
        let c = AddToCart { place: self.place(), token: token.map(Into::into), variant, qty: qty.parse().unwrap() };
        self.t.app.execute(&self.t.anyone(), &c).await
    }
    async fn set_line(&self, token: &str, line: Uuid, qty: &str) -> Changed {
        let c = SetQuantity { place: self.place(), token: token.into(), line, qty: qty.parse().unwrap() };
        self.t.app.execute(&self.t.anyone(), &c).await.unwrap()
    }
    async fn code(&self, token: &str, code: &str, on: bool) -> Result<()> {
        let c = UseCode { place: self.place(), token: token.into(), code: code.into(), on };
        use_code(&self.t.app, &self.t.anyone(), &c).await
    }
    async fn cart_in(&self, locale: &str, currency: &str, token: &str) -> CartPage {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&self.t.app, front, locale, Some(currency)).unwrap();
        storefront::cart(&self.t.app, &v, Some(token)).await.unwrap()
    }
    async fn cart(&self, token: &str) -> Value {
        serde_json::to_value(self.cart_in("uk", "UAH", token).await).unwrap()
    }
    async fn stock(&self, variant: Uuid, change: Value) -> Result<StockLevel> {
        self.t.app.execute(&self.owner, &SetStock { variant, change: from(change) }).await
    }
    async fn promote(&self, id: Option<Uuid>, input: Value) -> Result<Uuid> {
        let mut all = json!({ "name": "Знижка", "label": { "uk": "Знижка", "en": "Discount" }, "status": "active" });
        all.as_object_mut().unwrap().extend(input.as_object().unwrap().clone());
        self.t.app.execute(&self.owner, &SavePromotion { id, version: None, input: from(all) }).await
    }
}
fn ten() -> Value {
    json!({ "kind": "percent", "percent": "10" })
}

#[tokio::test]
async fn a_cart_remembers_goods_and_counts_them_anew() {
    let s = Shop::new().await;
    s.tax("20").await;
    let c = s.category("Дім", None).await;
    let (cup, lamp) = (s.goods("Чашка", c, "149.90").await, s.goods("Лампа", c, "59.90").await);
    let first = s.add(None, s.variant(cup).await, "2").await.unwrap();
    let token = first.token.clone().unwrap();
    assert_eq!((first.items, first.fewer), (2, false));
    let second = s.add(Some(&token), s.variant(lamp).await, "1").await.unwrap();
    assert_eq!((second.token, second.items), (None, 3), "the same cart");
    s.promote(None, json!({ "effect": { "kind": "amount", "amounts": { "UAH": "50" } } })).await.unwrap();
    let cart = s.cart(&token).await;
    // The example of docs/design/05-commerce.md without delivery.
    assert_eq!(
        (&cart["full"]["amount"], &cart["discount"]["amount"], &cart["total"]["amount"]),
        (&json!("359.70"), &json!("50.00"), &json!("309.70"))
    );
    assert_eq!((&cart["taxes"][0]["amount"]["amount"], &cart["tax_included"]), (&json!("51.62"), &json!(true)));
    assert_eq!((&cart["lines"][0]["full"]["amount"], &cart["lines"][0]["total"]["amount"]), (&json!("299.80"), &json!("258.13")));
    assert_eq!((&cart["lines"][0]["name"], &cart["lines"][0]["qty"], &cart["ready"]), (&json!("Чашка"), &json!("2"), &json!(true)));
    assert_eq!(cart["discounts"][0]["label"]["text"], "Знижка");
    assert_eq!(serde_json::to_value(s.cart_in("en", "UAH", &token).await).unwrap()["discounts"][0]["label"]["text"], "Discount");

    // The price has changed while the customer was thinking, and nobody has to do anything about it.
    let id = s.get(cup).await.variants[0].id;
    s.update(cup, json!({ "variants": [{ "id": id, "prices": { "UAH": { "amount": "100" } } }] })).await.unwrap();
    assert_eq!(s.cart(&token).await["total"]["amount"], "209.90");
    // In dollars it has no price.
    let dollars = serde_json::to_value(s.cart_in("uk", "USD", &token).await).unwrap();
    assert_eq!(
        (&dollars["lines"][0]["trouble"]["kind"], &dollars["total"]["amount"], &dollars["ready"]),
        (&json!("gone"), &json!("0.00"), &json!(false))
    );

    let line: Uuid = from(s.cart(&token).await["lines"][0]["id"].clone());
    assert_eq!(s.set_line(&token, line, "5").await.items, 6);
    assert_eq!(s.set_line(&token, line, "0").await.items, 1);
    assert_eq!(s.set_line(&token, line, "3").await.items, 1, "it has been taken away in another tab");
    s.t.app.execute(&s.owner, &DeleteProduct { id: lamp }).await.unwrap();
    assert_eq!(s.cart(&token).await["lines"], json!([]), "what has been deleted leaves the cart by itself");
    assert_eq!(s.cart(&"x".repeat(43)).await["lines"], json!([]), "a token that nobody has given");
}

#[tokio::test]
async fn the_owner_chooses_where_the_tax_is_rounded() {
    let s = Shop::new().await;
    s.tax("20").await;
    let c = s.category("Дім", None).await;
    let mut token: Option<String> = None;
    for n in 0..10 {
        let v = s.variant(s.goods(&format!("Гвинт {n}"), c, "0.40").await).await;
        token = s.add(token.as_deref(), v, "1").await.unwrap().token.or(token);
    }
    s.set(|x| x.show_prices_with_tax = Some(false)).await;
    let tax = async || s.cart(token.as_ref().unwrap()).await["taxes"][0]["amount"]["amount"].clone();
    assert_eq!(tax().await, "0.70", "ten times 0.066");
    s.set(|x| x.tax_rounding = Some("document".into())).await;
    assert_eq!(tax().await, "0.66");
    let bad = rc_app::store::UpdateStore { id: s.store, tax_rounding: Some("never".into()), ..Default::default() };
    assert_eq!(field(s.t.app.execute(&s.owner, &bad).await).1, "tax_rounding");
}

#[tokio::test]
async fn a_token_is_given_only_by_the_shop() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    let made_up = "made-up-by-somebody-else";
    let token = s.add(Some(made_up), v, "1").await.unwrap().token.expect("a new one");
    assert_ne!(token, made_up);
    let kept: Vec<Vec<u8>> = sqlx::query_scalar("select token_hash from cart").fetch_all(&s.t.db.pool).await.unwrap();
    assert!(kept.len() == 1 && kept[0].len() == 32 && !kept[0].windows(8).any(|w| w == &token.as_bytes()[..8]));
    // In another store it is nobody's.
    let other = s.another_store("other").await;
    let there = AddToCart { place: Place { store: other, ..s.place() }, token: Some(token.clone()), variant: v, qty: 1.into() };
    assert_eq!(code(s.t.app.execute(&s.t.anyone(), &there).await), "not_found", "and the thing is not sold there");
    // Three months later nobody is waiting for it.
    s.t.clock.advance(jiff::SignedDuration::from_hours(24 * 89));
    s.t.app.execute(&rc_app::Who::system(), &system::Cleanup).await.unwrap();
    assert_eq!(s.count("select count(*) from cart").await, 1);
    s.t.clock.advance(jiff::SignedDuration::from_hours(24 * 2));
    s.t.app.execute(&rc_app::Who::system(), &system::Cleanup).await.unwrap();
    assert_eq!(s.count("select count(*) from cart").await, 0);
}

#[tokio::test]
async fn nobody_puts_more_into_a_cart_than_there_is() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    let token = s.add(None, v, "500").await.unwrap().token.unwrap();
    s.stock(v, json!({ "on_hand": "3" })).await.unwrap();
    assert_eq!(s.cart(&token).await["lines"][0]["trouble"], json!({ "kind": "few", "left": "3" }));
    assert_eq!(s.cart(&token).await["ready"], false);
    let line: Uuid = from(s.cart(&token).await["lines"][0]["id"].clone());
    assert_eq!(s.set_line(&token, line, "10").await, Changed { items: 3, fewer: true, token: None });
    assert!(s.cart(&token).await["lines"][0]["trouble"].is_null());
    assert!(s.add(Some(&token), v, "1").await.unwrap().fewer, "there are three, and all of them are here already");
    s.stock(v, json!({ "on_hand": "3", "backorder": "2" })).await.unwrap();
    assert_eq!(
        s.add(Some(&token), v, "9").await.unwrap(),
        Changed { items: 5, fewer: true, token: None },
        "two may be sold before they come"
    );
    s.stock(v, json!({ "on_hand": "0", "backorder": "0" })).await.unwrap();
    assert_eq!(s.cart(&token).await["lines"][0]["trouble"], json!({ "kind": "out" }));
    assert_eq!(code(s.add(Some(&token), v, "1").await), "out_of_stock");
    s.stock(v, json!({})).await.unwrap();
    assert!(s.cart(&token).await["lines"][0]["trouble"].is_null(), "nobody counts them any more");

    // By six, and not more than a dozen.
    let eggs = json!({ "status": "active", "categories": [c], "translations": { "uk": { "name": "Яйця" } }, "min_qty": "6", "qty_step": "6", "max_qty": "12",
                       "variants": [{ "prices": { "UAH": { "amount": "5" } } }] });
    let eggs = s.variant(s.create(eggs).await.unwrap()).await;
    assert_eq!(s.add(Some(&token), eggs, "1").await.unwrap().items, 11);
    assert_eq!(s.add(Some(&token), eggs, "1").await.unwrap().items, 17, "seven are twelve");
    assert!(s.add(Some(&token), eggs, "1").await.unwrap().fewer);
}

#[tokio::test]
async fn the_journal_knows_where_everything_has_gone() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    let level = s.stock(v, json!({ "on_hand": "10", "reason": "receipt", "note": "Перша партія" })).await.unwrap();
    assert_eq!((level.on_hand.as_deref(), level.available.as_deref()), (Some("10"), Some("10")));
    assert_eq!(s.stock(v, json!({ "delta": "-2.5" })).await.unwrap().on_hand.as_deref(), Some("7.5"));
    assert_eq!(code(s.stock(v, json!({ "on_hand": "5", "seen": "10" })).await), "stale", "somebody has taken two of them since then");
    s.stock(v, json!({ "on_hand": "5", "seen": "7.5" })).await.unwrap();
    s.stock(v, json!({ "on_hand": "5" })).await.unwrap();
    // Not counted for a while, and then counted again.
    assert_eq!(s.stock(v, json!({})).await.unwrap().on_hand, None);
    assert_eq!(s.stock(v, json!({ "on_hand": "7" })).await.unwrap().on_hand.as_deref(), Some("7"));
    let all = s.t.app.query(&s.owner, &ListMovements { variant: v }).await.unwrap();
    let all: Vec<(&str, &str, &str)> = all.iter().map(|m| (m.delta.as_str(), m.reason.as_str(), m.note.as_str())).collect();
    assert_eq!(all, [("2", "correction", ""), ("-2.5", "correction", ""), ("-2.5", "correction", ""), ("10", "receipt", "Перша партія")]);
    assert_eq!(field(s.stock(v, json!({ "on_hand": "-1" })).await).1, "on_hand");
    assert_eq!(code(s.stock(Uuid::nil(), json!({ "on_hand": "1" })).await), "not_found");

    let w = s.variant(s.goods("Миска", c, "10").await).await;
    s.stock(w, json!({ "on_hand": "0" })).await.unwrap();
    s.goods("Ложка", c, "10").await;
    let list = async |q: &str, only| {
        let p = s.t.app.query(&s.owner, &ListStock { q: q.into(), only, product: None, page: 1, limit: 50 }).await.unwrap();
        assert_eq!(p.total as usize, p.items.len());
        p.items.into_iter().map(|r| r.title).collect::<Vec<_>>()
    };
    assert_eq!(list("", StockFilter::All).await, ["Ложка", "Миска", "Чашка"]);
    assert_eq!((list("", StockFilter::Out).await, list("", StockFilter::Uncounted).await), (vec!["Миска".into()], vec!["Ложка".into()]));
    assert_eq!((list("чаш", StockFilter::All).await, list("", StockFilter::Few).await.len()), (vec!["Чашка".into()], 0));
    let clerk = s.person("clerk@example.com", &["stock.read"]).await;
    let c = SetStock { variant: v, change: from(json!({ "on_hand": "1" })) };
    assert_eq!(code(s.t.app.execute(&clerk, &c).await), "denied");
}

#[tokio::test(flavor = "multi_thread")]
async fn people_who_count_at_once_do_not_lose_each_others_work() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    s.stock(v, json!({ "on_hand": "100" })).await.unwrap();
    let one = || s.stock(v, json!({ "delta": "-1" }));
    assert!(futures::future::join_all((0..40).map(|_| one())).await.iter().all(|r| r.is_ok()));
    assert_eq!(s.count("select on_hand::bigint from stock_level").await, 60);
    assert_eq!(s.count("select sum(delta)::bigint from stock_movement").await, 60);
    // Twenty clicks on one button, and a cart that has just been born.
    let token = s.add(None, v, "1").await.unwrap().token.unwrap();
    let add = || s.add(Some(&token), v, "1");
    assert!(futures::future::join_all((0..20).map(|_| add())).await.iter().all(|r| r.is_ok()));
    assert_eq!(s.cart(&token).await["items"], 21);
}

#[tokio::test]
async fn a_code_works_or_tells_why_not() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "100").await).await;
    let token = s.add(None, v, "1").await.unwrap().token.unwrap();
    let min = json!({ "min_total": { "UAH": "150" } });
    let id = s.promote(None, json!({ "effect": ten(), "requires_code": true, "code": "Літо-10", "conditions": min })).await.unwrap();
    assert_eq!(s.cart(&token).await["total"]["amount"], "100.00", "without the code it does nothing");
    assert_eq!(code(s.code(&token, "нема", true).await), "unknown_code");
    s.code(&token, " літо-10 ", true).await.unwrap();
    let cart = s.cart(&token).await;
    assert_eq!((&cart["codes"][0]["why"]["why"], &cart["codes"][0]["why"]["money"]["amount"]), (&json!("min_total"), &json!("50.00")));
    s.add(Some(&token), v, "1").await.unwrap();
    let cart = s.cart(&token).await;
    assert_eq!(
        (&cart["total"]["amount"], &cart["codes"][0]["amount"]["amount"], &cart["codes"][0]["why"]),
        (&json!("180.00"), &json!("20.00"), &Value::Null)
    );
    assert_eq!(cart["codes"][0]["code"], "літо-10", "as the customer has typed it");

    // The owner changes his mind while the code is in the cart.
    let day = |n: i64| (s.t.app.now() + jiff::SignedDuration::from_hours(24 * n)).to_string();
    let rest = json!({ "effect": ten(), "requires_code": true, "code": "Літо-10" });
    for (change, why) in
        [(json!({ "starts_at": day(1) }), "not_yet"), (json!({ "ends_at": day(-1) }), "over"), (json!({ "status": "draft" }), "unknown")]
    {
        let mut all = rest.clone();
        all.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        s.promote(Some(id), all).await.unwrap();
        let cart = s.cart(&token).await;
        assert_eq!((&cart["codes"][0]["why"]["why"], &cart["total"]["amount"]), (&json!(why), &json!("200.00")));
    }
    s.promote(Some(id), rest).await.unwrap();
    // Of two codes that do not work together the better one works, and the customer sees it.
    s.promote(
        None,
        json!({ "effect": { "kind": "amount", "amounts": { "UAH": "30" } }, "requires_code": true, "code": "ТРИДЦЯТЬ", "alone": true }),
    )
    .await
    .unwrap();
    s.promote(None, json!({ "effect": ten(), "requires_code": true, "code": "ДЕСЯТЬ", "alone": true })).await.unwrap();
    s.code(&token, "ТРИДЦЯТЬ", true).await.unwrap();
    s.code(&token, "десять", true).await.unwrap();
    s.code(&token, "літо-10", false).await.unwrap();
    let cart = s.cart(&token).await;
    assert_eq!((&cart["total"]["amount"], &cart["codes"][1]["why"]["why"]), (&json!("170.00"), &json!("better")));
}

#[tokio::test]
async fn nobody_guesses_codes_for_long() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let token = s.add(None, s.variant(s.goods("Чашка", c, "100").await).await, "1").await.unwrap().token.unwrap();
    s.promote(None, json!({ "effect": ten(), "requires_code": true, "code": "GOOD" })).await.unwrap();
    for _ in 0..40 {
        s.code(&token, "GOOD", true).await.expect("a code that is there is not a guess");
    }
    let mut last = "";
    for n in 0..40 {
        last = code(s.code(&token, &format!("TRY{n}"), true).await);
        if last == "too_many_attempts" {
            return assert!(n >= 29, "{n}");
        }
    }
    panic!("forty guesses in a row: {last}");
}

#[tokio::test]
async fn promotions_are_for_what_the_owner_has_chosen() {
    let s = Shop::new().await;
    let (home, garden) = (s.category("Дім", None).await, s.category("Сад", None).await);
    let inside = s.category("Посуд", Some(home)).await;
    let (cup, spade) = (s.variant(s.goods("Чашка", inside, "100").await).await, s.variant(s.goods("Лопата", garden, "100").await).await);
    let token = s.add(None, cup, "1").await.unwrap().token.unwrap();
    s.add(Some(&token), spade, "1").await.unwrap();
    let total = async || s.cart(&token).await["total"]["amount"].as_str().unwrap().to_string();
    let of_home = json!({ "effect": { "kind": "percent", "percent": "50" }, "conditions": { "goods": { "categories": [home] } } });
    let id = s.promote(None, of_home).await.unwrap();
    assert_eq!(total().await, "150.00", "what lies deeper belongs to the category too");
    let other = s.another_store("other").await;
    s.promote(Some(id), json!({ "effect": ten(), "stores": [other] })).await.unwrap();
    assert_eq!(total().await, "200.00", "only in another store");
    s.promote(Some(id), json!({ "effect": ten(), "conditions": { "min_total": { "UAH": "250" } } })).await.unwrap();
    let cart = s.cart(&token).await;
    assert_eq!((&cart["hints"][0]["left"]["amount"], &cart["total"]["amount"]), (&json!("50.00"), &json!("200.00")));

    for (bad, why) in [
        (json!({ "effect": { "kind": "percent", "percent": "101" } }), ("bad_percent", "effect.percent")),
        (json!({ "effect": { "kind": "free", "take": 2, "free": 2 } }), ("bad_number", "effect.take")),
        (json!({ "effect": { "kind": "amount", "amounts": { "EUR": "5" } } }), ("bad_currency", "effect.amounts.EUR")),
        (json!({ "effect": { "kind": "amount", "amounts": {} } }), ("required", "effect.amounts")),
        (
            json!({ "effect": ten(), "conditions": { "goods": { "products": [Uuid::nil()] } } }),
            ("unknown_thing", "conditions.goods.products.0"),
        ),
        (json!({ "effect": ten(), "requires_code": true }), ("required", "code")),
        (json!({ "effect": ten(), "requires_code": true, "code": "a b" }), ("bad_promo_code", "code")),
        (json!({ "effect": ten(), "label": {} }), ("required", "label.uk")),
        (json!({}), ("required", "effect")),
    ] {
        let (code, at) = field(s.promote(None, bad.clone()).await);
        assert_eq!((code, at.as_str()), why, "{bad}");
    }
    let one = s.promote(None, json!({ "effect": ten(), "requires_code": true, "code": "X1" })).await.unwrap();
    assert_eq!(
        field(s.promote(None, json!({ "effect": ten(), "requires_code": true, "code": "x1" })).await),
        ("promo_code_taken", "code".into())
    );
    // A thousand cards for parcels, each for one order.
    let made = s.t.app.execute(&s.owner, &MakeCodes { promotion: one, count: 1000, prefix: "GIFT-".into() }).await.unwrap();
    assert!(made.len() == 1000 && made.iter().all(|c| c.len() == 13 && c.starts_with("GIFT-")));
    let p = s.t.app.query(&s.owner, &GetPromotion { id: one }).await.unwrap();
    assert_eq!((p.input.code.as_deref(), p.more_codes, p.version), (Some("X1"), 1000, 1));
    assert_eq!(s.t.app.query(&s.owner, &ListCodes { promotion: one }).await.unwrap().len(), 1001);
    s.code(&token, &made[7].to_lowercase(), true).await.unwrap();
    assert_eq!(s.cart(&token).await["total"]["amount"], "180.00");
    s.t.app.execute(&s.owner, &DeletePromotion { id: one }).await.unwrap();
    assert_eq!(s.cart(&token).await["codes"][0]["why"]["why"], "unknown");
}

#[tokio::test]
async fn a_spreadsheet_knows_how_many_there_are() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let (_, sizes) = s.sizes().await;
    let one = |n: usize, sku: &str| json!({ "sku": sku, "values": [sizes[n]], "prices": { "UAH": { "amount": "10" } } });
    let option = s.t.app.query(&s.owner, &rc_app::catalog::option::ListOptions).await.unwrap()[0].id;
    let shirt = json!({ "status": "active", "categories": [c], "translations": { "uk": { "name": "Футболка" } }, "options": [option], "variants": [one(0, "T-S"), one(1, "T-M"), one(2, "T-L")] });
    let shirt = s.create(shirt).await.unwrap();
    let r = s.import("артикул,залишок\nT-M,7\nT-L,\"2,5\"\n").await;
    assert_eq!((r.updated, r.unchanged, r.failed), (1, 0, 0), "nothing else has changed, but this has");
    assert_eq!(s.import("sku,stock\nT-M,7\n").await.unchanged, 1);
    let level = async |n: usize| {
        let p =
            s.t.app
                .query(&s.owner, &ListStock { q: String::new(), only: StockFilter::All, product: Some(shirt), page: 1, limit: 50 })
                .await
                .unwrap();
        p.items[n].level.on_hand.clone()
    };
    assert_eq!([level(0).await, level(1).await, level(2).await], [None, Some("7".into()), Some("2.5".into())]);
    let file = s.export().await;
    let titles: Vec<&str> = file.lines().next().unwrap().split(',').collect();
    let at = titles.iter().position(|t| *t == "stock").unwrap();
    let cells: Vec<&str> = file.lines().skip(1).map(|l| l.split(',').nth(at).unwrap()).collect();
    assert_eq!(cells, ["", "7", "2.5"], "{file}");
    assert_eq!(s.import(&file).await.unchanged, 1, "a file that nobody has touched changes nothing");
    // A dash takes the count away, a word is a mistake in its own line.
    assert_eq!(s.import("sku,stock\nT-M,-\n").await.updated, 1);
    assert_eq!(level(1).await, None);
    let r = s.import("sku,stock\nT-S,1\nT-L,-5\n").await;
    assert_eq!((r.failed, s.errors(r.id).await[1].clone()), (2, (3, "bad_number".into(), "stock".into())), "{:?}", s.errors(r.id).await);
    assert_eq!(s.count("select count(*) from stock_movement where reason = 'import'").await, 2);
}

#[tokio::test]
async fn nobody_writes_over_what_they_have_not_seen() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    // Both have opened a thing that nobody was counting.
    s.stock(v, json!({ "on_hand": "5", "seen": null })).await.unwrap();
    assert_eq!(code(s.stock(v, json!({ "on_hand": "50", "seen": null })).await), "stale");
    assert_eq!(code(s.stock(v, json!({ "on_hand": null, "seen": "6" })).await), "stale");
    assert_eq!(s.stock(v, json!({ "on_hand": "7", "seen": "5.0" })).await.unwrap().on_hand.as_deref(), Some("7"));
    // Below zero nobody writes by hand, but what is there already does not stand in the way.
    s.stock(v, json!({ "delta": "-9" })).await.unwrap();
    assert_eq!(s.stock(v, json!({ "on_hand": "-2", "seen": "-2", "backorder": "4" })).await.unwrap().available.as_deref(), Some("-2"));
    assert_eq!(field(s.stock(v, json!({ "on_hand": "-3" })).await), ("bad_number", "on_hand".into()));
    assert_eq!(s.import(&s.export().await).await.unchanged, 1);
}

#[tokio::test]
async fn only_things_run_out() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let book = s.goods("Книжка", c, "10").await;
    let v = s.variant(book).await;
    s.stock(v, json!({ "on_hand": "0" })).await.unwrap();
    assert_eq!(code(s.add(None, v, "1").await), "out_of_stock");
    s.update(book, json!({ "kind": "digital" })).await.unwrap();
    assert!(s.add(None, v, "1").await.is_ok(), "a file never runs out");
    assert_eq!(field(s.stock(v, json!({ "on_hand": "3" })).await), ("not_counted", "on_hand".into()));
    // Other programs write a zero next to files too.
    let sku = s.get(book).await.variants[0].sku.clone();
    let r = s.import(&format!("sku,stock\n{sku},0\n")).await;
    assert_eq!((r.failed, r.unchanged), (0, 1));
    assert!(s.add(None, v, "1").await.is_ok());
    let line = s.export().await.lines().nth(1).unwrap().to_string();
    assert!(!line.contains(",0,"), "{line}");
    // It was a slip of the finger, and there are still none of them.
    s.update(book, json!({ "kind": "physical" })).await.unwrap();
    assert_eq!(code(s.add(None, v, "1").await), "out_of_stock");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_first_ones_to_count_share_one_place() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let mut all = Vec::new();
    for n in 0..12 {
        all.push(s.variant(s.goods(&format!("Гвинт {n}"), c, "1").await).await);
    }
    sqlx::query("delete from stock_location").execute(&s.t.db.pool).await.unwrap();
    let set = |v| s.stock(v, json!({ "on_hand": "1" }));
    futures::future::try_join_all(all.into_iter().map(set)).await.unwrap();
    assert_eq!(s.count("select count(*) from stock_location").await, 1);
}

#[tokio::test]
async fn codes_on_paper_stay_valid() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let token = s.add(None, s.variant(s.goods("Чашка", c, "100").await).await, "1").await.unwrap().token.unwrap();
    let by_code = json!({ "effect": ten(), "requires_code": true, "code": "Spaß10" });
    let id = s.promote(None, by_code.clone()).await.unwrap();
    for typed in ["spaß10", "SPASS10"] {
        s.code(&token, typed, true).await.unwrap();
        assert_eq!(s.cart(&token).await["total"]["amount"], "90.00", "{typed}");
        s.code(&token, typed, false).await.unwrap();
    }
    let paper = s.t.app.execute(&s.owner, &MakeCodes { promotion: id, count: 5, prefix: String::new() }).await.unwrap();
    // For a week it is for everybody, and the form has no code then.
    for _ in 0..3 {
        s.promote(Some(id), json!({ "effect": ten() })).await.unwrap();
    }
    s.promote(Some(id), by_code).await.unwrap();
    let all = s.t.app.query(&s.owner, &ListCodes { promotion: id }).await.unwrap();
    assert_eq!(all.iter().map(|c| c.code.clone()).collect::<Vec<_>>(), [vec!["Spaß10".to_string()], paper].concat());
    let p = s.t.app.query(&s.owner, &GetPromotion { id }).await.unwrap();
    assert_eq!((p.input.code.as_deref(), p.more_codes), (Some("Spaß10"), 5));
    assert_eq!(field(s.promote(Some(id), json!({ "effect": ten(), "priority": 1001 })).await).1, "priority");

    // One that works by itself does not stop because somebody else has used up the code that is typed here.
    s.promote(Some(id), json!({ "effect": ten() })).await.unwrap();
    sqlx::query("update promotion_code set used_total = 1, limit_total = 1").execute(&s.t.db.pool).await.unwrap();
    sqlx::query("update cart set codes = '{Spaß10}'").execute(&s.t.db.pool).await.unwrap();
    assert_eq!(s.cart(&token).await["total"]["amount"], "90.00");
    // Only an empty field gives the code away to another promotion.
    let another = json!({ "effect": ten(), "requires_code": true, "code": "SPASS10" });
    assert_eq!(field(s.promote(None, another.clone()).await).0, "promo_code_taken");
    s.promote(Some(id), json!({ "effect": ten(), "code": "" })).await.unwrap();
    s.promote(None, another).await.unwrap();
}

#[tokio::test]
async fn a_program_cannot_fill_the_shop_with_carts() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "100").await).await;
    let token = s.add(None, v, "1").await.unwrap().token.unwrap();
    sqlx::query("update auth_throttle set failures = 300 where key like 'carts:%'").execute(&s.t.db.pool).await.unwrap();
    assert_eq!(code(s.add(None, v, "1").await), "too_many_attempts");
    assert_eq!(s.count("select count(*) from cart").await, 1);
    assert_eq!(s.add(Some(&token), v, "1").await.unwrap().items, 2, "who has a cart already does not notice");
    sqlx::query("update auth_throttle set updated_at = updated_at - interval '10 minutes'").execute(&s.t.db.pool).await.unwrap();
    assert!(s.add(None, v, "1").await.is_ok(), "a little later");
}

#[tokio::test]
async fn one_size_that_has_run_out_is_not_the_whole_product() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let (option, sizes) = s.sizes().await;
    let photos = [s.picture().await, s.picture().await, s.picture().await];
    let one =
        |n: usize, sku: &str| json!({ "sku": sku, "values": [sizes[n]], "media": [photos[n]], "prices": { "UAH": { "amount": "10" } } });
    let shirt = json!({ "status": "active", "categories": [c], "translations": { "uk": { "name": "Футболка" } }, "options": [option], "media": photos, "variants": [one(0, "T-S"), one(1, "T-M"), one(2, "T-L")] });
    let shirt = s.create(shirt).await.unwrap();
    let variants: Vec<Uuid> = s.get(shirt).await.variants.iter().map(|v| v.id).collect();
    let page = async |sku: Option<&str>| {
        let front = storefront::find(&s.t.app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&s.t.app, front, "uk", None).unwrap();
        let Some(storefront::Found::Page(p)) = storefront::product(&s.t.app, &v, shirt, sku, false).await.unwrap() else { panic!() };
        serde_json::to_value(*p).unwrap()
    };
    let links = |p: &Value| {
        p["choices"][0]["values"].as_array().unwrap().iter().map(|v| v["url"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!((page(None).await["chosen"]["sku"].clone(), links(&page(None).await)[0].contains('?')), (json!("T-S"), false));
    s.stock(variants[0], json!({ "on_hand": "0" })).await.unwrap();
    let p = page(None).await;
    assert_eq!((&p["chosen"]["sku"], &p["sold_out"]), (&json!("T-M"), &json!(false)));
    let seen = |p: &Value| p["pictures"].as_array().unwrap().iter().map(|x| from(x["id"].clone())).collect::<Vec<Uuid>>();
    assert_eq!(seen(&p), [photos[1], photos[0], photos[2]], "the price and the picture are of the same one, and the rest is there too");
    assert_eq!(seen(&page(Some("T-S")).await), [photos[0]]);
    let to = links(&p);
    assert!(to[0].ends_with("?sku=T-S") && !to[1].contains('?'), "the address without a SKU is of the one that is shown there: {to:?}");
    assert_eq!(page(Some("T-S")).await["chosen"]["stock"]["state"], "out", "but who asks for it learns the truth");
    for v in &variants[1..] {
        s.stock(*v, json!({ "on_hand": "0" })).await.unwrap();
    }
    let p = page(None).await;
    assert_eq!((&p["chosen"]["sku"], &p["sold_out"]), (&json!("T-S"), &json!(true)));

    // Two are left, and it is sold by three.
    s.stock(variants[1], json!({ "on_hand": "2" })).await.unwrap();
    assert_eq!(page(Some("T-M")).await["chosen"]["stock"]["state"], "few");
    s.update(shirt, json!({ "min_qty": "3" })).await.unwrap();
    let p = page(Some("T-M")).await;
    assert_eq!((&p["chosen"]["stock"]["state"], &p["chosen"]["buy"], &p["sold_out"]), (&json!("out"), &Value::Null, &json!(true)));
}

#[tokio::test]
async fn a_file_has_only_what_its_reader_may_see() {
    let s = Shop::new().await;
    let c = s.category("Дім", None).await;
    let v = s.variant(s.goods("Чашка", c, "10").await).await;
    s.stock(v, json!({ "on_hand": "42" })).await.unwrap();
    let manager = s.person("m@example.com", &["catalog.read", "catalog.write", "price.write"]).await;
    let mut e = Export::new(&s.t.app, &manager, ProductFilter::default(), false, false).await.unwrap();
    let file = String::from_utf8(e.next().await.unwrap().unwrap().to_vec()).unwrap();
    assert!(!file.contains("stock") && !file.contains("42"), "{file}");
    let id = transfer::upload(&s.t.app, &manager, "x.csv", file.into()).await.unwrap();
    s.t.app.execute(&manager, &transfer::StartImport { id }).await.unwrap();
    assert_eq!(s.finish(id).await.unchanged, 1);
}
