//! Orders: what they cost, who gets the last piece, and what happens to them afterwards.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::cart::{AddToCart, Place, UseCode, use_code};
use rc_app::catalog::product::DeleteProduct;
use rc_app::catalog::transfer::{self, GetImport, ImportPortion, StartImport};
use rc_app::inventory::{ListMovements, ListStock, SetStock, StockFilter};
use rc_app::order::{self, AddNote, CancelOrder, GetOrder, ListOrders, OrderFilter, OrderView, PayOrder, PlaceOrder, Placed, ShipOrder};
use rc_app::promotion::SavePromotion;
use rc_app::selling::{GetSelling, SaveSelling};
use rc_app::storefront::{self, Checkout, CheckoutPage, Form, SaveForm, Visit};
use rc_app::{Result, Who, mail, system, tax};
use serde_json::{Value, json};
use shop::{Shop, code, field, from};
use uuid::Uuid;

const POST: Uuid = Uuid::from_u128(1);
const COME: Uuid = Uuid::from_u128(2);
const CASH: Uuid = Uuid::from_u128(11);
const BANK: Uuid = Uuid::from_u128(12);
const PACK: Uuid = Uuid::from_u128(21);

/// A post that goes everywhere for 80, a pickup, cash and a bank account.
fn usual(class: Uuid) -> Value {
    let everywhere = |price: &str| json!([{ "steps": [{ "from": "0", "amounts": { "UAH": price } }] }]);
    json!({
        "ask_phone": "optional", "terms_page": null, "order_prefix": "", "tax_abroad": "home", "price_abroad": "price",
        "shippings": [
            { "id": POST, "kind": "address", "label": { "uk": "Пошта", "en": "Post" }, "tax_class": class, "tariff": { "areas": everywhere("80") }, "enabled": true },
            { "id": COME, "kind": "pickup", "label": { "uk": "Самовивіз" }, "note": { "uk": "Київ, вул. Садова, 1" }, "tax_class": class,
              "tariff": { "areas": everywhere("0") }, "enabled": true },
        ],
        "payments": [
            { "id": CASH, "kind": "cod", "label": { "uk": "Готівкою" }, "enabled": true },
            { "id": BANK, "kind": "invoice", "label": { "uk": "На рахунок" }, "instructions": { "uk": "UA12 3456" }, "hold_days": 3, "enabled": true },
        ],
        "extras": [],
    })
}
fn olena() -> Form {
    from(
        json!({ "email": "olena@example.com", "name": "Олена", "phone": "+380 67 123 45 67", "country": "UA", "city": "Київ", "line1": "Садова, 1" }),
    )
}

impl Shop {
    async fn class(&self) -> Uuid {
        self.t.app.query(&self.owner, &tax::GetTaxes).await.unwrap().classes[0].id
    }
    async fn sell(&self, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &SaveSelling { store: self.store, version: None, input: from(v) }).await
    }
    /// It sells in the usual way.
    async fn open() -> Self {
        let s = Shop::new().await;
        s.sell(usual(s.class().await)).await.unwrap();
        s.set(|x| x.country = Some(Some("UA".into()))).await;
        s
    }
    async fn thing(&self, name: &str, price: &str) -> Uuid {
        let c = self.category(name, None).await;
        self.get(self.goods(name, c, price).await).await.variants[0].id
    }
    async fn stock(&self, variant: Uuid, n: &str) {
        self.t.app.execute(&self.owner, &SetStock { variant, change: from(json!({ "on_hand": n })) }).await.unwrap();
    }
    /// A new cart with these things.
    async fn cart(&self, goods: &[(Uuid, &str)]) -> String {
        let place = Place { store: self.store, locale: "uk".into(), currency: "UAH".into() };
        let mut token: Option<String> = None;
        for (variant, qty) in goods {
            let c = AddToCart { place: place.clone(), token: token.clone(), variant: *variant, qty: qty.parse().unwrap() };
            token = self.t.app.execute(&self.t.anyone(), &c).await.unwrap().token.or(token);
        }
        token.unwrap()
    }
    async fn visit(&self) -> Visit {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.t.app, front, "uk", Some("UAH")).unwrap()
    }
    async fn page(&self, token: &str, form: &Form) -> Box<CheckoutPage> {
        self.t.app.execute(&self.t.anyone(), &SaveForm { store: self.store, token: token.into(), form: form.clone() }).await.unwrap();
        match storefront::checkout(&self.t.app, &self.visit().await, Some(token), true).await.unwrap() {
            Checkout::Page(p) => p,
            other => panic!("{other:?}"),
        }
    }
    async fn press(&self, token: &str, form: &Form, seen: &str) -> Result<Placed> {
        let c = PlaceOrder { v: self.visit().await, token: token.into(), form: form.clone(), seen: seen.into() };
        // Everybody comes from a network of their own.
        let n = token.bytes().fold(7_u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into())).to_be_bytes();
        self.t.app.execute(&Who { ip: Some([11, n[1], n[2], n[3]].into()), ..self.t.anyone() }, &c).await
    }
    async fn buy(&self, goods: &[(Uuid, &str)], form: &Form) -> Uuid {
        let token = self.cart(goods).await;
        let page = self.page(&token, form).await;
        assert!(page.problems.is_empty(), "{:?}", page.problems);
        self.press(&token, form, &page.seen).await.unwrap().order
    }
    async fn order(&self, id: Uuid) -> OrderView {
        self.t.app.query(&self.owner, &GetOrder { id }).await.unwrap()
    }
    async fn pay(&self, c: Value, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &PayOrder { id, ..from(c) }).await
    }
    async fn ship(&self, c: Value, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &ShipOrder { id, ..from(c) }).await
    }
    async fn cancel(&self, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &CancelOrder { id, reason: "Передумали".into(), ..Default::default() }).await
    }
    /// What is there and what is promised.
    async fn left(&self, variant: Uuid) -> (String, String) {
        let q = ListStock { q: String::new(), only: StockFilter::All, product: None, page: 1, limit: 100 };
        let all = self.t.app.query(&self.owner, &q).await.unwrap();
        let of = all.items.into_iter().find(|i| i.variant == variant).unwrap();
        (of.level.on_hand.unwrap(), of.level.reserved)
    }
    async fn promote(&self, input: Value) -> Uuid {
        let mut all = json!({ "name": "Знижка", "label": { "uk": "Знижка" }, "status": "active" });
        all.as_object_mut().unwrap().extend(input.as_object().unwrap().clone());
        self.t.app.execute(&self.owner, &SavePromotion { id: None, version: None, input: from(all) }).await.unwrap()
    }
    async fn type_code(&self, token: &str, code: &str) {
        let place = Place { store: self.store, locale: "uk".into(), currency: "UAH".into() };
        let c = UseCode { place, token: token.into(), code: code.into(), on: true };
        use_code(&self.t.app, &self.t.anyone(), &c).await.unwrap();
    }
    async fn list(&self, who: &Who, only: OrderFilter, q: &str) -> Vec<String> {
        let all = ListOrders { q: q.into(), only, store: None, page: 1, limit: 50 };
        self.t.app.query(who, &all).await.unwrap().items.into_iter().map(|o| o.number).collect()
    }
}
fn with(change: impl FnOnce(&mut Form)) -> Form {
    let mut f = olena();
    change(&mut f);
    f
}

// ---------- What it costs ----------

/// The table of docs/design/05-commerce.md, this time all of it.
#[tokio::test]
async fn an_order_is_what_the_customer_has_seen() {
    let s = Shop::open().await;
    s.tax("20").await;
    s.promote(json!({ "effect": { "kind": "amount", "amounts": { "UAH": "50" } } })).await;
    let (a, b) = (s.thing("Чашка", "149.90").await, s.thing("Лампа", "59.90").await);
    let token = s.cart(&[(a, "2"), (b, "1")]).await;
    let page = s.page(&token, &olena()).await;
    let shown = serde_json::to_value(&page).unwrap();
    assert_eq!((&shown["total"]["amount"], &shown["taxes"][0]["amount"]["amount"]), (&json!("389.70"), &json!("64.95")));
    assert_eq!((&shown["charges"][0]["label"]["text"], &shown["charges"][0]["amount"]["amount"]), (&json!("Пошта"), &json!("80.00")));
    let prices: Vec<_> = shown["shippings"].as_array().unwrap().iter().map(|o| (&o["price"]["amount"], &o["chosen"])).collect();
    assert_eq!(prices, [(&json!("80.00"), &json!(true)), (&json!("0.00"), &json!(false))]);

    let done = s.press(&token, &olena(), &page.seen).await.unwrap();
    let o = s.order(done.order).await;
    assert_eq!((o.number.as_str(), o.net_minor, o.tax_minor, o.total_minor), ("1001", 32475, 6495, 38970));
    assert_eq!(o.lines.iter().map(|l| (l.gross_minor, l.discount_minor)).collect::<Vec<_>>(), [(25813, 4167), (5157, 833)]);
    assert_eq!((o.charges[0].gross_minor, o.charges[0].tax_minor, o.taxes[0].amount_minor), (8000, 1333, 6495));
    assert_eq!((o.state.as_str(), o.payment_status.as_str(), o.fulfillment_status.as_str()), ("open", "unpaid", "unfulfilled"));
    assert_eq!((o.payments[0].module.as_str(), o.payments[0].amount_minor), ("core.cod", 38970));
    assert_eq!((o.address.city.as_str(), o.email.as_str(), o.address.kind.as_str()), ("Київ", "olena@example.com", "address"));

    // What happens to the product later does not touch it.
    let product = o.lines[0].product;
    s.update(product, json!({ "translations": { "uk": { "name": "Кухоль" } } })).await.unwrap();
    assert_eq!(s.order(done.order).await.lines[0].name, "Чашка");
    assert_eq!(code(s.t.app.execute(&s.owner, &DeleteProduct { id: product }).await), "sold");
    let another = json!({ "variants": [{ "prices": { "UAH": { "amount": "1" } } }] });
    assert_eq!(code(s.update(product, another).await), "sold", "its variant stays too");

    // The cart is an order now, and the customer begins a new one.
    assert!(
        matches!(storefront::checkout(&s.t.app, &s.visit().await, Some(&token), false).await.unwrap(), Checkout::Ordered(id) if id == done.order)
    );
    assert!(storefront::cart(&s.t.app, &s.visit().await, Some(&token)).await.unwrap().lines.is_empty());
    assert_eq!(s.count("select count(*) from checkout").await, 0, "what has been typed is in the order, and nowhere else");
    assert_eq!(s.order(s.buy(&[(b, "1")], &olena()).await).await.number, "1002");
}

#[tokio::test]
async fn nobody_pays_what_they_have_not_seen() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let token = s.cart(&[(v, "1")]).await;
    let seen = s.page(&token, &olena()).await.seen;
    // The owner has raised the price of the delivery while the customer was typing.
    let mut dear = usual(s.class().await);
    dear["shippings"][0]["tariff"]["areas"][0]["steps"][0]["amounts"]["UAH"] = "90".into();
    s.sell(dear).await.unwrap();
    assert_eq!(code(s.press(&token, &olena(), &seen).await), "quote_changed");
    let page = s.page(&token, &olena()).await;
    assert_ne!(page.seen, seen);
    // Another way to pay is another order, even for the same sum.
    assert_eq!(code(s.press(&token, &with(|f| f.payment = Some(BANK)), &page.seen).await), "quote_changed");
    assert_eq!(s.count("select count(*) from sales_order").await, 0);
    s.press(&token, &olena(), &page.seen).await.unwrap();

    // Sold to somebody else meanwhile. The order above waits for one of them.
    s.stock(v, "2").await;
    let (one, two) = (s.cart(&[(v, "1")]).await, s.cart(&[(v, "1")]).await);
    let (a, b) = (s.page(&one, &olena()).await.seen, s.page(&two, &olena()).await.seen);
    s.press(&one, &olena(), &a).await.unwrap();
    assert_eq!(code(s.press(&two, &olena(), &b).await), "cart_changed");
    assert!(matches!(storefront::checkout(&s.t.app, &s.visit().await, Some(&two), false).await.unwrap(), Checkout::NotReady));
    assert_eq!(code(s.press("nobody", &olena(), &b).await), "cart_changed");
}

#[tokio::test]
async fn the_form_says_what_is_missing() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let token = s.cart(&[(v, "1")]).await;
    let problems = async |f: Form| {
        let p = s.page(&token, &f).await;
        p.problems.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>()
    };
    assert_eq!(problems(Form::default()).await, ["city:required", "email:required", "line1:required", "name:required"]);
    assert_eq!(problems(with(|f| f.email = "olena".into())).await, ["email:bad_email"]);
    assert_eq!(problems(with(|f| f.phone = "call me".into())).await, ["phone:bad_phone"]);
    assert_eq!(problems(with(|f| (f.country, f.postcode) = ("US".into(), "".into()))).await, ["postcode:required", "region:required"]);
    // Whoever comes for it does not write where they live.
    let comes = with(|f| (f.shipping, f.city, f.line1) = (Some(COME), "".into(), "".into()));
    assert!(problems(comes.clone()).await.is_empty());
    let page = s.page(&token, &comes).await;
    assert_eq!((page.asks.place, page.sums.total.text()), ("none", "100.00".to_string()));
    assert_eq!(field(s.press(&token, &with(|f| f.name = " ".into()), "x").await), ("required", "name".into()));

    let mut strict = usual(s.class().await);
    let terms = s.t.app.execute(&s.owner, &from_page("Умови")).await.unwrap();
    (strict["ask_phone"], strict["terms_page"]) = ("needed".into(), json!(terms));
    s.sell(strict).await.unwrap();
    assert_eq!(problems(with(|f| f.phone = "".into())).await, ["phone:required"], "a draft of a page is not asked about");
    let publish = json!({ "status": "published", "stores": [s.store] });
    s.t.app.execute(&s.owner, &rc_app::content::page::UpdatePage { id: terms, version: None, changes: from(publish) }).await.unwrap();
    assert_eq!(problems(olena()).await, ["terms:terms_needed"]);
    assert_eq!(s.page(&token, &olena()).await.terms.unwrap().label, "Умови");
    assert!(problems(with(|f| f.terms = true)).await.is_empty());
}
fn from_page(title: &str) -> rc_app::content::page::CreatePage {
    rc_app::content::page::CreatePage { changes: from(json!({ "translations": { "uk": { "title": title, "body_html": "<p>…</p>" } } })) }
}

#[tokio::test]
async fn delivery_follows_the_rules_of_the_owner() {
    let s = Shop::open().await;
    let class = s.class().await;
    let v = s.thing("Чашка", "100").await;
    let mut rules = usual(class);
    rules["shippings"] = json!([
        { "id": POST, "kind": "branch", "label": { "uk": "Пошта" }, "tax_class": class, "enabled": true,
          "tariff": { "free_from": { "UAH": "500" }, "areas": [
            { "countries": ["UA"], "steps": [{ "from": "0", "amounts": { "UAH": "60" } }] },
            { "countries": ["UA"], "postcodes": ["95*"], "closed": true },
            { "countries": ["PL"], "steps": [{ "from": "0", "amounts": { "UAH": "300" } }] } ] } },
        { "id": COME, "kind": "pickup", "label": { "uk": "Самовивіз" }, "tax_class": class, "enabled": false,
          "tariff": { "areas": [{ "steps": [{ "from": "0", "amounts": { "UAH": "0" } }] }] } }
    ]);
    rules["payments"][0]["when"] = json!({ "countries": ["UA"] });
    rules["extras"] = json!([
        { "id": PACK, "label": { "uk": "Мале замовлення" }, "tax_class": class, "rule": { "kind": "low_order", "amounts": { "UAH": "25" }, "when": { "below": { "UAH": "200" } } }, "enabled": true },
        { "id": Uuid::from_u128(22), "label": { "uk": "Комісія" }, "tax_class": class, "rule": { "kind": "payment", "percent": "2", "when": { "payments": [CASH] } }, "enabled": true },
    ]);
    s.sell(rules.clone()).await.unwrap();
    let token = s.cart(&[(v, "1")]).await;
    let sum = async |f: Form| s.page(&token, &f).await.sums.total.text();
    assert_eq!(sum(olena()).await, "188.20", "100 + 60 + 25 and 2 % of 160");
    assert_eq!(sum(with(|f| f.payment = Some(BANK))).await, "185.00");
    let poland = s.page(&token, &with(|f| f.country = "PL".into())).await;
    assert_eq!((poland.sums.total.text(), poland.payments.len()), ("425.00".into(), 1), "no cash there");
    assert_eq!(poland.countries, ["PL", "UA"]);
    assert_eq!(poland.asks.place, "branch");
    let nowhere = s.page(&token, &with(|f| f.postcode = "95000".into())).await;
    assert_eq!((nowhere.problems.get("shipping"), nowhere.shippings.len()), (Some(&"no_delivery"), 0));
    let five = s.cart(&[(v, "5")]).await;
    assert_eq!(s.page(&five, &with(|f| f.payment = Some(BANK))).await.sums.total.text(), "500.00", "free from five hundred on");

    // A promotion does the same, and the order remembers what the delivery would have cost.
    s.promote(json!({ "effect": { "kind": "free_delivery", "methods": [POST] } })).await;
    let cart = storefront::cart(&s.t.app, &s.visit().await, Some(&token)).await.unwrap();
    assert_eq!((cart.sums.free_delivery.unwrap().text, cart.sums.discounts.len()), ("Знижка".into(), 0));
    let o =
        s.order(s.buy(&[(v, "1")], &with(|f| (f.payment, f.postcode, f.branch) = (Some(BANK), "01001".into(), "12".into()))).await).await;
    assert_eq!((o.total_minor, o.charges[0].gross_minor, o.charges[0].discount_minor, o.discounts[0].amount_minor), (12500, 0, 6000, 6000));

    // Mistakes of the owner.
    let wrong = |path: &str, v: Value| {
        let mut r = rules.clone();
        *r.pointer_mut(path).unwrap() = v;
        r
    };
    for (path, value, says) in [
        ("/shippings/0/tariff/areas/1/postcodes", json!(["9%"]), ("bad_postcode", "shippings.0.tariff.areas.1.postcodes")),
        ("/shippings/0/tariff/areas/0/countries", json!(["Ukraine"]), ("bad_country", "shippings.0.tariff.areas.0.countries")),
        ("/shippings/0/tariff/areas/0/steps/0/from", json!("1"), ("bad_steps", "shippings.0.tariff.areas.0.steps")),
        (
            "/shippings/0/tariff/areas/0/steps/0/amounts",
            json!({ "EUR": "5" }),
            ("bad_currency", "shippings.0.tariff.areas.0.steps.0.amounts.EUR"),
        ),
        ("/shippings/0/label", json!({}), ("required", "shippings.0.label.uk")),
        ("/shippings/0/tax_class", json!(Uuid::nil()), ("unknown_tax_class", "shippings.0.tax_class")),
        ("/extras/1/rule/when/payments", json!([Uuid::nil()]), ("nothing_left", "extras.1.rule.when.payments")),
        ("/extras/0/rule/amounts", json!({ "UAH": "-5" }), ("bad_number", "extras.0.rule.amounts.UAH")),
        ("/payments/1/hold_days", json!(0), ("bad_number", "payments.1.hold_days")),
    ] {
        assert_eq!(field(s.sell(wrong(path, value)).await), (says.0, says.1.to_string()));
    }
    let now = s.t.app.query(&s.owner, &GetSelling { store: s.store }).await.unwrap();
    let old = SaveSelling { store: s.store, version: Some(now.version - 1), input: now.input.clone() };
    assert_eq!(code(s.t.app.execute(&s.owner, &old).await), "stale");
    // An id of another store is not a way into it.
    let other = s.another_store("other").await;
    let steal = SaveSelling { store: other, version: None, input: now.input };
    assert_eq!(code(s.t.app.execute(&s.owner, &steal).await), "taken");
}

#[tokio::test]
async fn the_tax_is_of_the_place_where_it_goes() {
    let s = Shop::open().await;
    s.tax("20").await;
    let class = s.class().await;
    let v = s.thing("Чашка", "120").await;
    let token = s.cart(&[(v, "1")]).await;
    let to = async |country: &str| {
        let p = s.page(&token, &with(|f| f.country = country.into())).await;
        (p.sums.total.text(), p.sums.taxes.first().map(|t| format!("{} {}", t.name, t.amount.text())))
    };
    let some = |total: &str, tax: &str| (total.to_string(), Some(tax.to_string()));
    assert_eq!(to("DE").await, some("200.00", "ПДВ 33.33"), "nothing is written about Germany, so it is like at home");
    let rate = |country: &str, name: &str, percent: &str| {
        let input = from(json!({ "name": name, "country": country, "percent": percent, "classes": [class] }));
        tax::SaveTaxRate { id: None, input }
    };
    s.t.app.execute(&s.owner, &rate("DE", "MwSt", "19")).await.unwrap();
    assert_eq!(to("DE").await, some("200.00", "MwSt 31.93"), "the same price, and another part of it is the tax");
    assert_eq!(to("UA").await, some("200.00", "ПДВ 33.33"));
    let mut net = usual(class);
    net["price_abroad"] = "net".into();
    s.sell(net.clone()).await.unwrap();
    assert_eq!(to("DE").await, some("198.33", "MwSt 31.67"), "119 + 79.33");
    assert_eq!(to("US").await, some("200.00", "ПДВ 33.33"));
    net["tax_abroad"] = "none".into();
    s.sell(net).await.unwrap();
    assert_eq!(to("US").await, ("166.67".into(), None), "100 + 66.67, and nobody is paid a tax");
    // Whoever comes for it pays as at home.
    let p = s.page(&token, &with(|f| (f.country, f.shipping) = ("US".into(), Some(COME)))).await;
    assert_eq!((p.sums.total.text(), p.sums.taxes.len()), ("120.00".into(), 1));
    let o = s.order(s.buy(&[(v, "1")], &with(|f| (f.country, f.postcode) = ("DE".into(), "10115".into()))).await).await;
    assert_eq!((o.taxes[0].country.as_deref(), o.taxes[0].percent.as_str(), o.total_minor), (Some("DE"), "19", 19833));
}

// ---------- Who is first ----------

/// A criterion of the stage.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_hundred_people_want_the_last_one() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let mut carts = Vec::new();
    for _ in 0..200 {
        carts.push(s.cart(&[(v, "1")]).await);
    }
    let seen = s.page(&carts[0], &olena()).await.seen;
    let all = futures::future::join_all(carts.iter().map(async |t| s.press(t, &olena_of(t), &seen).await)).await;
    let won = all.iter().filter(|r| r.is_ok()).count();
    let others: Vec<_> = all.into_iter().filter_map(|r| r.err()).map(|e| e.code()).collect();
    assert_eq!((won, others.len()), (1, 199));
    assert!(others.iter().all(|c| *c == "cart_changed"), "{others:?}");
    assert_eq!(s.left(v).await, ("1".into(), "1".into()));
    assert_eq!(s.count("select count(*) from sales_order").await, 1);
}
/// Everybody has an address of their own.
fn olena_of(token: &str) -> Form {
    let name: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
    with(|f| f.email = format!("{name}@example.com"))
}

/// So is this one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_last_coupon_and_the_button_pressed_twice() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let ten = json!({ "kind": "percent", "percent": "10" });
    let id = s.promote(json!({ "effect": ten, "requires_code": true, "code": "TEN", "limit_total": 1 })).await;
    let mut carts = Vec::new();
    for _ in 0..40 {
        let t = s.cart(&[(v, "1")]).await;
        s.type_code(&t, "TEN").await;
        carts.push(t);
    }
    let seen = s.page(&carts[0], &olena()).await.seen;
    let all = futures::future::join_all(carts.iter().map(async |t| s.press(t, &olena_of(t), &seen).await)).await;
    assert_eq!(all.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(all.iter().filter_map(|r| r.as_ref().err()).all(|e| e.code() == "quote_changed"));
    assert_eq!(s.count("select used_total::bigint from promotion").await, 1);
    // The others see why, and may buy for the full price.
    let loser = carts.iter().zip(&all).find(|(_, r)| r.is_err()).unwrap().0;
    let page = s.page(loser, &olena()).await;
    assert_eq!((page.sums.total.text(), serde_json::to_value(&page.codes[0].why).unwrap()), ("180.00".into(), json!({ "why": "used_up" })));
    // A cancelled order gives it back, and only once.
    let winner = all.iter().find_map(|r| r.as_ref().ok()).unwrap().order;
    s.cancel(winner).await.unwrap();
    assert_eq!(code(s.cancel(winner).await), "order_cancelled");
    assert_eq!(s.count("select used_total::bigint from promotion").await, 0);
    assert_eq!(s.count("select sum(used) from promotion_usage").await, 0);
    let _ = id;

    // Twenty presses of one button.
    s.stock(v, "50").await;
    let token = s.cart(&[(v, "2")]).await;
    let (form, seen) = (olena(), s.page(&token, &olena()).await.seen);
    let all = futures::future::join_all((0..20).map(|_| s.press(&token, &form, &seen))).await;
    let orders: Vec<Placed> = all.into_iter().map(|r| r.unwrap()).collect();
    assert!(orders.iter().all(|o| o.order == orders[0].order) && orders.iter().filter(|o| !o.again).count() == 1);
    assert_eq!(s.left(v).await, ("50".into(), "2".into()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn orders_of_the_same_goods_do_not_lock_each_other() {
    let s = Shop::open().await;
    let goods = [s.thing("Чашка", "100").await, s.thing("Лампа", "50").await, s.thing("Миска", "20").await];
    for v in goods {
        s.stock(v, "1000").await;
    }
    s.promote(json!({ "effect": { "kind": "percent", "percent": "10" }, "limit_total": 1000 })).await;
    let one = async |n: usize| {
        let mut order = goods.to_vec();
        order.rotate_left(n % 3);
        let id = s.buy(&order.iter().map(|v| (*v, "1")).collect::<Vec<_>>(), &olena_of(&format!("n{n}"))).await;
        match n % 3 {
            0 => s.cancel(id).await.unwrap(),
            1 => s.ship(json!({}), id).await.unwrap(),
            _ => {}
        }
    };
    futures::future::join_all((0..60).map(one)).await;
    for v in goods {
        assert_eq!(s.left(v).await, ("980".into(), "20".into()), "twenty are sent, twenty are waiting, twenty have come back");
    }
    assert_eq!(s.count("select count(distinct number) from sales_order").await, 60);
    assert_eq!(s.count("select used_total::bigint from promotion").await, 40);
}

/// A file takes goods in its own order, and a product its variants in the order that people see.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_waits_in_a_circle_with_a_file_of_stock() {
    let s = Shop::open().await;
    let mut goods = vec![];
    for n in 0..6 {
        goods.push(s.thing(&format!("Чашка {n}"), "100").await);
        s.stock(goods[n], "1000").await;
    }
    let mut skus = vec![];
    for v in goods.iter().rev() {
        skus.push(sqlx::query_scalar::<_, String>("select sku from variant where id = $1").bind(v).fetch_one(&s.t.db.pool).await.unwrap());
    }
    let orders = futures::future::join_all((0..40).map(async |n: usize| {
        let all: Vec<_> = goods.iter().map(|v| (*v, "1")).collect();
        let id = s.buy(&all, &olena_of(&format!("n{n}"))).await;
        if n % 2 == 0 {
            s.cancel(id).await.unwrap();
        }
    }));
    let files = async {
        for n in 0..12 {
            let lines: String = skus.iter().map(|sku| format!("{sku},{}\n", 1000 + n)).collect();
            let run = transfer::upload(&s.t.app, &s.owner, "x.csv", format!("sku,stock\n{lines}").into()).await.unwrap();
            s.t.app.execute(&s.owner, &StartImport { id: run }).await.unwrap();
            while s.t.app.query(&s.owner, &GetImport { id: run }).await.unwrap().state == "running" {
                s.t.app.execute(&Who::system(), &ImportPortion { run }).await.unwrap();
            }
        }
    };
    tokio::join!(orders, files);
    for v in goods {
        assert_eq!(s.left(v).await, ("1011".into(), "20".into()));
    }
}

#[tokio::test]
async fn a_promotion_knows_its_customers() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    s.promote(json!({ "effect": { "kind": "percent", "percent": "10" }, "limit_per_customer": 1 })).await;
    let sum = async |email: &str| {
        let token = s.cart(&[(v, "1")]).await;
        s.page(&token, &with(|f| f.email = email.into())).await.sums.total.text()
    };
    assert_eq!(sum("olena@example.com").await, "170.00");
    s.buy(&[(v, "1")], &olena()).await;
    assert_eq!([sum("Olena@Example.com ").await, sum("taras@example.com").await], ["180.00", "170.00"]);
    let kept: Vec<String> = sqlx::query_scalar("select customer_key from promotion_usage").fetch_all(&s.t.db.pool).await.unwrap();
    assert!(kept.len() == 1 && !kept[0].contains("olena"));
}

// ---------- Afterwards ----------

#[tokio::test]
async fn goods_and_money_go_their_own_ways() {
    let s = Shop::open().await;
    let (a, b) = (s.thing("Чашка", "100").await, s.thing("Лампа", "50").await);
    s.stock(a, "10").await;
    let id = s.buy(&[(a, "3"), (b, "1")], &olena()).await;
    assert_eq!(s.left(a).await, ("10".into(), "3".into()));
    let o = s.order(id).await;
    let (first, second) = (o.lines[0].id, o.lines[1].id);

    assert_eq!(field(s.ship(json!({ "lines": [{ "line": first, "qty": "4" }] }), id).await).0, "too_much");
    assert_eq!(field(s.ship(json!({ "tracking_url": "javascript:alert(1)" }), id).await).0, "bad_url");
    let part = json!({ "version": o.version, "lines": [{ "line": first, "qty": "2" }], "carrier": "Пошта", "tracking_no": "59000" });
    s.ship(part.clone(), id).await.unwrap();
    assert_eq!(code(s.ship(part, id).await), "stale", "pressed twice");
    assert_eq!(s.left(a).await, ("8".into(), "1".into()));
    let o = s.order(id).await;
    assert_eq!((o.fulfillment_status.as_str(), o.lines[0].shipped.as_str(), o.state.as_str()), ("partial", "2", "open"));
    assert_eq!(code(s.cancel(id).await), "already_shipped");
    s.ship(json!({}), id).await.unwrap();
    assert_eq!(s.order(id).await.fulfillment_status, "fulfilled");
    assert_eq!(code(s.ship(json!({}), id).await), "nothing_to_ship");
    assert_eq!(s.left(a).await, ("7".into(), "0".into()));
    let moved = s.t.app.query(&s.owner, &ListMovements { variant: a }).await.unwrap();
    assert_eq!(
        moved.iter().map(|m| (m.delta.as_str(), m.reason.as_str(), m.note.as_str())).collect::<Vec<_>>()[..2],
        [("-1", "sale", "1001"), ("-2", "sale", "1001")]
    );
    assert_eq!(s.count("select count(*) from stock_level where on_hand < 0").await, 0, "nobody counts lamps");
    let _ = second;

    assert_eq!(field(s.pay(json!({ "amount": "500" }), id).await).0, "too_much");
    assert_eq!(field(s.pay(json!({ "amount": "0" }), id).await).0, "bad_number");
    s.pay(json!({ "amount": "100.50", "note": "Платіжка 7" }), id).await.unwrap();
    assert_eq!(s.order(id).await.payment_status, "partially_paid");
    s.pay(json!({}), id).await.unwrap();
    let o = s.order(id).await;
    assert_eq!((o.payment_status.as_str(), o.state.as_str(), o.payments[0].captured_minor), ("paid", "completed", 43000));
    assert_eq!(code(s.pay(json!({}), id).await), "already_paid");
    let kinds: Vec<&str> = o.events.iter().rev().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["placed", "shipped", "shipped", "paid", "note", "paid"]);
    assert_eq!(o.events[0].staff.as_deref(), Some("Owner"));
}

#[tokio::test]
async fn goods_that_began_to_be_counted_later() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "2")], &olena()).await;
    // The owner has counted everything on the shelf, together with what this order waits for.
    s.stock(v, "5").await;
    s.ship(json!({}), id).await.unwrap();
    assert_eq!(s.left(v).await, ("3".into(), "0".into()));
    // And the other way round: nobody counts any more, and nothing stays promised.
    let id = s.buy(&[(v, "1")], &olena()).await;
    s.t.app.execute(&s.owner, &SetStock { variant: v, change: from(json!({})) }).await.unwrap();
    s.ship(json!({}), id).await.unwrap();
    assert_eq!(s.count("select count(*) from stock_reservation").await, 0);
    assert_eq!(s.count("select sum(reserved)::bigint from stock_level").await, 0);
}

#[tokio::test]
async fn an_order_that_nobody_pays_for_gives_its_goods_back() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "3").await;
    let bank = with(|f| f.payment = Some(BANK));
    let (late, paid, cash) = (s.buy(&[(v, "1")], &bank).await, s.buy(&[(v, "1")], &bank).await, s.buy(&[(v, "1")], &olena()).await);
    s.pay(json!({}), paid).await.unwrap();
    assert!(s.order(late).await.payment_due_at.is_some() && s.order(cash).await.payment_due_at.is_none());
    s.t.clock.advance(jiff::SignedDuration::from_hours(71));
    assert_eq!(order::expire(&s.t.app, &Who::system()).await.unwrap(), 0);
    // Until the end of that day, wherever in it the order was made.
    s.t.clock.advance(jiff::SignedDuration::from_hours(25));
    assert_eq!(order::expire(&s.t.app, &Who::system()).await.unwrap(), 1);
    assert_eq!(order::expire(&s.t.app, &Who::system()).await.unwrap(), 0);
    let states = [s.order(late).await.state, s.order(paid).await.state, s.order(cash).await.state];
    assert_eq!(states, ["cancelled", "open", "open"]);
    assert_eq!(s.left(v).await, ("3".into(), "2".into()));
    assert_eq!(code(s.pay(json!({}), late).await), "order_cancelled");
    // The address that it came from is forgotten after a while, and the order is not.
    assert!(s.order(cash).await.customer_ip.is_some());
    s.t.clock.advance(jiff::SignedDuration::from_hours(24 * 90));
    s.t.app.execute(&Who::system(), &system::Cleanup).await.unwrap();
    assert!(s.order(cash).await.customer_ip.is_none());
}

#[tokio::test]
async fn what_costs_nothing_is_not_paid_for() {
    let s = Shop::open().await;
    let v = s.thing("Зразок", "0").await;
    let free = with(|f| (f.shipping, f.payment) = (Some(COME), Some(CASH)));
    let token = s.cart(&[(v, "1")]).await;
    assert!(s.page(&token, &free).await.payments.is_empty());
    let id = s.buy(&[(v, "1")], &free).await;
    let o = s.order(id).await;
    assert_eq!((o.payment_status.as_str(), o.payments.len(), o.state.as_str()), ("paid", 0, "open"));
    s.ship(json!({}), id).await.unwrap();
    assert_eq!(s.order(id).await.state, "completed");

    // A service is not brought.
    let c = s.category("Послуги", None).await;
    let service = json!({ "kind": "service", "status": "active", "categories": [c], "translations": { "uk": { "name": "Порада" } },
                          "variants": [{ "prices": { "UAH": { "amount": "500" } } }] });
    let v = s.get(s.create(service).await.unwrap()).await.variants[0].id;
    let token = s.cart(&[(v, "1")]).await;
    let page = s.page(&token, &Form { email: "a@example.com".into(), name: "А".into(), ..Default::default() }).await;
    assert!(page.problems.is_empty() && !page.delivery && page.shippings.is_empty() && page.countries.len() > 200);
    let gift = json!({ "kind": "service", "status": "active", "categories": [c], "translations": { "uk": { "name": "Подарунок" } },
                       "variants": [{ "prices": { "UAH": { "amount": "0" } } }] });
    let gift = s.get(s.create(gift).await.unwrap()).await.variants[0].id;
    assert_eq!(s.order(s.buy(&[(gift, "1")], &olena()).await).await.state, "completed", "nothing to pay and nothing to bring");
    let id = s.buy(&[(v, "1")], &olena()).await;
    assert_eq!(s.order(id).await.fulfillment_status, "not_required");
    s.pay(json!({}), id).await.unwrap();
    assert_eq!(s.order(id).await.state, "completed");
}

#[tokio::test]
async fn the_page_of_an_order_is_only_for_its_customer() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &with(|f| (f.payment, f.shipping) = (Some(BANK), Some(COME)))).await;
    let token = order::link(&s.t.app, id);
    assert_eq!(order::open(&s.t.app, &token), Some(id));
    let other = s.buy(&[(v, "1")], &olena()).await;
    let forged = format!("{}{}", other.simple(), &token[32..]);
    for bad in [&forged, &token[..32], "", "ї", &token[1..], &format!("{token}0")] {
        assert_eq!(order::open(&s.t.app, bad), None, "{bad}");
    }
    let o = order::shown(&s.t.app, id, None).await.unwrap();
    assert_eq!((o.number.as_str(), o.total.text(), o.due.unwrap().text()), ("1001", "100.00".into(), "100.00".into()));
    assert_eq!((o.instructions.unwrap().text.as_str(), o.shipping_note.unwrap().text.as_str()), ("UA12 3456", "Київ, вул. Садова, 1"));
    assert!(o.due_on.is_some());
    s.t.app.execute(&s.owner, &AddNote { id, text: "Підозрілий".into(), to_customer: false }).await.unwrap();
    s.t.app.execute(&s.owner, &AddNote { id, text: "Вже пакуємо".into(), to_customer: true }).await.unwrap();
    s.pay(json!({}), id).await.unwrap();
    let o = order::shown(&s.t.app, id, Some("en")).await.unwrap();
    assert_eq!(
        o.steps.iter().map(|e| (e.kind.as_str(), e.message.as_str())).collect::<Vec<_>>(),
        [("placed", ""), ("note", "Вже пакуємо"), ("paid", "")]
    );
    assert!(o.instructions.is_none() && o.due.is_none() && o.person.is_some());
    assert_eq!(o.shipping_note.unwrap().lang.as_deref(), Some("uk"));
    s.t.clock.advance(jiff::SignedDuration::from_hours(24 * 61));
    assert!(order::shown(&s.t.app, id, None).await.unwrap().person.is_none(), "links get into other hands");
}

#[tokio::test]
async fn orders_are_found_and_belong_to_stores() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let bank = with(|f| f.payment = Some(BANK));
    s.buy(&[(v, "1")], &olena()).await;
    let second = s.buy(&[(v, "1")], &bank).await;
    let third = s.buy(&[(v, "1")], &with(|f| (f.name, f.email, f.phone) = ("Taras".into(), "t@example.com".into(), "".into()))).await;
    s.cancel(third).await.unwrap();
    use OrderFilter::*;
    assert_eq!(s.list(&s.owner, All, "").await, ["1003", "1002", "1001"]);
    assert_eq!(s.list(&s.owner, ToShip, "").await, ["1001"], "nobody sends what has to be paid first");
    assert_eq!(s.list(&s.owner, Unpaid, "").await, ["1002"], "the first one is paid to the courier, who has not gone yet");
    assert_eq!(s.list(&s.owner, Cancelled, "").await, ["1003"]);
    for (q, found) in [("олена", 2), ("067 123", 2), ("+38067", 2), ("T@EXAMPLE", 1), ("1002", 1), ("1002 олена", 1), ("%", 0)] {
        assert_eq!(s.list(&s.owner, All, q).await.len(), found, "{q}");
    }
    assert_eq!(s.order(second).await.earlier, 1);
    s.pay(json!({}), second).await.unwrap();
    assert_eq!(s.list(&s.owner, ToShip, "").await, ["1002", "1001"]);
    let first = s.t.app.query(&s.owner, &ListOrders { q: "1001".into(), only: All, store: None, page: 1, limit: 1 }).await.unwrap();
    s.ship(json!({}), first.items[0].id).await.unwrap();
    assert_eq!(s.list(&s.owner, Unpaid, "").await, ["1001"], "and now his money is expected");

    // Somebody who works only in another store.
    let other = s.another_store("other").await;
    let stranger = s.person("other@example.com", &["order.read", "order.write"]).await;
    sqlx::query("update staff_grant set store_id = $1 where user_id = $2")
        .bind(other)
        .bind(stranger.actor.staff_id())
        .execute(&s.t.db.pool)
        .await
        .unwrap();
    let link = rc_app::auth::sign_in(&s.t.app, &s.t.anyone(), "other@example.com", rc_app::testing::PASSWORD.into(), None).await.unwrap();
    let stranger = s.t.who(&link.token).await;
    assert!(s.list(&stranger, All, "").await.is_empty());
    assert_eq!(code(s.t.app.query(&stranger, &GetOrder { id: second }).await.map(|_| ())), "not_found");
    assert_eq!(code(s.t.app.execute(&stranger, &CancelOrder { id: second, ..Default::default() }).await), "not_found");
    let packer = s.person("packer@example.com", &["order.read", "order.write"]).await;
    assert_eq!(
        code(s.t.app.execute(&packer, &PayOrder { id: second, ..Default::default() }).await),
        "denied",
        "whoever packs does not count money"
    );
    s.t.app.execute(&packer, &ShipOrder { id: second, ..Default::default() }).await.unwrap();
}

/// What a reviewer has found: each of these was a mistake of the server, or goods and money that went astray.
#[tokio::test]
async fn a_part_can_be_sent_when_there_are_fewer_than_promised() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "5").await;
    let id = s.buy(&[(v, "5")], &olena()).await;
    // Three of them are broken, as it turns out.
    s.stock(v, "2").await;
    let line = s.order(id).await.lines[0].id;
    s.ship(json!({ "lines": [{ "line": line, "qty": "2" }] }), id).await.unwrap();
    assert_eq!(s.left(v).await, ("0".into(), "3".into()));
    s.cancel(s.buy(&[(s.thing("Лампа", "1").await, "1")], &olena()).await).await.unwrap();
}

#[tokio::test]
async fn whoever_begins_to_count_does_not_sell_twice() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let (waits, sent, gone) = (s.buy(&[(v, "2")], &olena()).await, s.buy(&[(v, "3")], &olena()).await, s.buy(&[(v, "1")], &olena()).await);
    let line = s.order(sent).await.lines[0].id;
    s.ship(json!({ "lines": [{ "line": line, "qty": "1" }] }), sent).await.unwrap();
    s.cancel(gone).await.unwrap();
    s.stock(v, "5").await;
    assert_eq!(s.left(v).await, ("5".into(), "4".into()), "two wait, and two of three are still here");
    let place = Place { store: s.store, locale: "uk".into(), currency: "UAH".into() };
    let add = AddToCart { place, token: None, variant: v, qty: 5.into() };
    assert_eq!(s.t.app.execute(&s.t.anyone(), &add).await.unwrap().items, 1);
    // Counted once more, and fewer than are sold: it is a shortage and not a mistake.
    s.t.app.execute(&s.owner, &SetStock { variant: v, change: from(json!({})) }).await.unwrap();
    s.stock(v, "1").await;
    assert_eq!(s.left(v).await, ("1".into(), "4".into()));
    s.cancel(waits).await.unwrap();
    assert_eq!(s.left(v).await, ("1".into(), "2".into()));
}

#[tokio::test]
async fn a_price_that_depends_on_the_postcode_asks_for_it() {
    let s = Shop::open().await;
    let class = s.class().await;
    let v = s.thing("Чашка", "100").await;
    let steps = |price: &str| json!([{ "from": "0", "amounts": { "UAH": price } }]);
    let mut rules = usual(class);
    rules["shippings"][0]["tariff"]["areas"] = json!([{ "countries": ["UA"], "postcodes": ["79*"], "steps": steps("60") }]);
    s.sell(rules.clone()).await.unwrap();
    let token = s.cart(&[(v, "1")]).await;
    // There is a pickup, and the customer still learns that there is a courier too.
    let page = s.page(&token, &olena()).await;
    assert_eq!((page.asks.postcode_first, page.asks.postcode, page.shippings.len()), (true, "optional", 1));
    rules["shippings"][1]["enabled"] = false.into();
    s.sell(rules.clone()).await.unwrap();
    let page = s.page(&token, &olena()).await;
    assert_eq!((page.asks.postcode, page.problems["shipping"]), ("needed", "needs_postcode"));
    let page = s.page(&token, &with(|f| f.postcode = "79005".into())).await;
    assert!(page.problems.is_empty() && page.sums.total.text() == "160.00", "{:?}", page.problems);
    // Where it does not go, it does not go without a postcode either, and the dearer part does not look cheaper.
    rules["shippings"][0]["tariff"]["areas"] =
        json!([{ "countries": ["UA"], "steps": steps("60") }, { "countries": ["UA"], "postcodes": ["95*"], "closed": true }]);
    s.sell(rules.clone()).await.unwrap();
    let page = s.page(&token, &olena()).await;
    assert_eq!(page.problems.get("postcode"), Some(&"required"));
    assert_eq!(field(s.press(&token, &olena(), &page.seen).await), ("required", "postcode".into()));
    assert_eq!(s.page(&token, &with(|f| f.postcode = "95000".into())).await.problems["shipping"], "no_delivery");
    for areas in [
        json!([{ "countries": ["UA"], "steps": steps("1") }, { "countries": ["PL", "UA"], "steps": steps("2") }]),
        json!([{ "steps": steps("1") }, { "steps": steps("2") }]),
    ] {
        rules["shippings"][0]["tariff"]["areas"] = areas;
        assert_eq!(field(s.sell(rules.clone()).await), ("repeated", "shippings.0.tariff.areas.1.countries".into()));
    }
}

/// Only when something depends on it: in many countries people do not know their postcode, and a shop that insists loses them.
#[tokio::test]
async fn a_postcode_that_changes_nothing_is_not_insisted_on() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let steps = |price: &str| json!([{ "from": "0", "amounts": { "UAH": price } }]);
    let mut rules = usual(s.class().await);
    // The post costs the same everywhere, and a courier knows postcodes, but comes only for a large order.
    rules["shippings"][1] = rules["shippings"][0].clone();
    rules["shippings"][0]["kind"] = "branch".into();
    rules["shippings"][1]["id"] = COME.to_string().into();
    rules["shippings"][1]["tariff"]["areas"] =
        json!([{ "countries": ["UA"], "steps": steps("60") }, { "countries": ["UA"], "postcodes": ["95*"], "closed": true }]);
    rules["shippings"][1]["when"] = json!({ "from": { "UAH": "500" } });
    s.sell(rules).await.unwrap();
    let post = with(|f| (f.shipping, f.branch) = (Some(POST), "12".into()));
    let token = s.cart(&[(v, "1")]).await;
    let page = s.page(&token, &post).await;
    assert_eq!((page.asks.postcode, page.asks.postcode_first, page.shippings.len()), ("no", false, 1));
    assert!(page.problems.is_empty(), "{:?}", page.problems);

    let token = s.cart(&[(v, "5")]).await;
    let page = s.page(&token, &post).await;
    assert_eq!((page.asks.postcode, page.asks.postcode_first, page.shippings.len()), ("optional", true, 2));
    assert!(page.problems.is_empty(), "{:?}", page.problems);
    let courier = |code: &str| with(|f| (f.shipping, f.postcode) = (Some(COME), code.into()));
    for code in ["", "-", " . "] {
        let page = s.page(&token, &courier(code)).await;
        assert_eq!((page.asks.postcode, page.problems.get("postcode")), ("needed", Some(&"required")), "{code:?}");
    }
    let page = s.page(&token, &courier("95000")).await;
    assert_eq!((page.shippings.len(), page.form.shipping), (1, Some(POST)), "a courier does not go there, and the post does");
}

/// The form keeps everything that has been typed, and a parcel takes only what belongs to it.
#[tokio::test]
async fn a_post_office_has_no_apartment() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let mut rules = usual(s.class().await);
    let mut office = rules["shippings"][0].clone();
    (office["id"], office["kind"]) = (Uuid::from_u128(3).to_string().into(), "branch".into());
    rules["shippings"].as_array_mut().unwrap().push(office);
    s.sell(rules).await.unwrap();
    let home = |f: &mut Form| (f.line2, f.postcode) = ("кв. 5".into(), "01001".into());
    let token = s.cart(&[(v, "1")]).await;
    let to_office = |f: &mut Form| {
        home(f);
        f.shipping = Some(Uuid::from_u128(3));
    };
    let page = s.page(&token, &with(to_office)).await;
    assert_eq!(page.problems.keys().collect::<Vec<_>>(), [&"branch"], "a street is not a post office");
    let of = async |f: Form| serde_json::to_value(s.order(s.buy(&[(v, "1")], &f).await).await.address).unwrap();
    let a = of(with(|f| {
        to_office(f);
        (f.city, f.branch) = ("Львів".into(), "12".into());
    }))
    .await;
    assert_eq!((&a["line1"], &a["city"]), (&json!("12"), &json!("Львів")));
    assert!(a["line2"].as_str().unwrap_or_default().is_empty() && a["postcode"].as_str().unwrap_or_default().is_empty(), "{a}");
    let a = of(with(|f| {
        home(f);
        f.branch = "12".into();
    }))
    .await;
    assert_eq!((&a["line1"], &a["line2"], &a["postcode"]), (&json!("Садова, 1"), &json!("кв. 5"), &json!("01001")));
    // There are no postcodes in the Emirates.
    let a = of(with(|f| {
        home(f);
        (f.country, f.region) = ("AE".into(), "Dubai".into());
    }))
    .await;
    assert!(a["postcode"].as_str().unwrap_or_default().is_empty(), "{a}");
}

#[tokio::test]
async fn an_order_keeps_what_it_was_made_with() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let bank = with(|f| (f.payment, f.shipping) = (Some(BANK), Some(COME)));
    let id = s.buy(&[(v, "1")], &bank).await;
    let mut other = usual(s.class().await);
    other["shippings"].as_array_mut().unwrap().truncate(1);
    other["payments"].as_array_mut().unwrap().truncate(1);
    s.sell(other).await.unwrap();
    assert_eq!(
        s.count("select count(*) from sales_order where version = 1 and shipping_method_id is not null").await,
        1,
        "nobody rewrites it"
    );
    let o = order::shown(&s.t.app, id, None).await.unwrap();
    assert_eq!((o.instructions.unwrap().text.as_str(), o.shipping_note.unwrap().text.as_str()), ("UA12 3456", "Київ, вул. Садова, 1"));

    // The word of a promotion that somebody has used goes to another one.
    let effect = json!({ "kind": "percent", "percent": "10" });
    let first = s.promote(json!({ "effect": effect, "requires_code": true, "code": "TEN" })).await;
    let token = s.cart(&[(v, "1")]).await;
    s.type_code(&token, "TEN").await;
    let seen = s.page(&token, &olena()).await.seen;
    let used = s.press(&token, &olena(), &seen).await.unwrap().order;
    let over = json!({ "name": "x", "label": { "uk": "x" }, "status": "archived", "requires_code": true, "code": "", "effect": effect });
    s.t.app.execute(&s.owner, &SavePromotion { id: Some(first), version: None, input: from(over) }).await.unwrap();
    s.promote(json!({ "effect": effect, "requires_code": true, "code": "TEN" })).await;
    assert_eq!(s.order(used).await.discounts[0].code.as_deref(), Some("TEN"));
    s.cancel(used).await.unwrap();
}

#[tokio::test]
async fn the_last_day_to_pay_is_a_whole_day() {
    let s = Shop::open().await;
    s.set(|x| x.timezone = Some("Europe/Kyiv".into())).await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &with(|f| f.payment = Some(BANK))).await;
    let (due, day, placed): (String, String, String) = sqlx::query_as(
        "select to_char(payment_due_at at time zone 'Europe/Kyiv', 'HH24:MI:SS'), to_char(payment_due_at at time zone 'Europe/Kyiv', 'YYYY-MM-DD'),
                to_char((placed_at at time zone 'Europe/Kyiv')::date + 3, 'YYYY-MM-DD') from sales_order where id = $1",
    )
    .bind(id)
    .fetch_one(&s.t.db.pool)
    .await
    .unwrap();
    assert_eq!((due.as_str(), &day), ("23:59:59", &placed));
    assert_eq!(order::shown(&s.t.app, id, None).await.unwrap().due_on.as_deref(), Some(day.as_str()));
}

#[tokio::test]
async fn numbers_do_not_meet_and_are_found() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let mut rules = usual(s.class().await);
    let mut prefix = async |p: &str| {
        rules["order_prefix"] = p.into();
        s.sell(rules.clone()).await.unwrap();
    };
    s.buy(&[(v, "1")], &olena()).await;
    sqlx::query("update sales_order set number = '11002'").execute(&s.t.db.pool).await.unwrap();
    prefix("1").await;
    assert_eq!(s.order(s.buy(&[(v, "1")], &olena()).await).await.number, "11003", "11002 has been given already");
    prefix("2027-").await;
    assert_eq!(s.order(s.buy(&[(v, "1")], &olena()).await).await.number, "2027-1004");
    for q in ["2027-1004", "20271004", "1004"] {
        assert_eq!(s.list(&s.owner, OrderFilter::All, q).await, ["2027-1004"], "{q}");
    }
}

#[tokio::test]
async fn strange_forms_do_no_harm() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let token = s.cart(&[(v, "1")]).await;
    for email in ["olena@gmail.com.", "olena@gmail,com", "olena..k@gmail.com", "<olena@gmail.com>"] {
        assert_eq!(s.page(&token, &with(|f| f.email = email.into())).await.problems.get("email"), Some(&"bad_email"), "{email}");
    }
    assert_eq!(s.page(&token, &with(|f| f.country = "U\0".into())).await.form.country, "UA", "something that is not a country");
    // The country is a part of what has been seen.
    let (ua, pl) = (
        s.page(&token, &olena()).await.seen,
        s.page(&token, &with(|f| (f.country, f.postcode) = ("PL".into(), "00-950".into()))).await.seen,
    );
    assert_ne!(ua, pl);

    // A store where people only come themselves still has a country, and a way to pay that is only for it.
    let mut rules = usual(s.class().await);
    rules["shippings"][0]["enabled"] = false.into();
    rules["payments"][0]["when"] = json!({ "countries": ["UA"] });
    s.sell(rules).await.unwrap();
    assert_eq!(s.page(&token, &olena()).await.payments.len(), 2);
}

/// The database itself does not let an order go out of its sums, whatever else the transaction does.
#[tokio::test]
async fn an_order_always_adds_up() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &olena()).await;
    for sql in [
        "update order_line set net_minor = net_minor + 1, gross_minor = gross_minor + 1",
        "update sales_order set version = version + 1; update order_line set net_minor = net_minor + 1, gross_minor = gross_minor + 1",
        "update order_line set net_minor = net_minor + 1, gross_minor = gross_minor + 1; update sales_order set comment = 'x'",
    ] {
        let mut tx = s.t.db.pool.begin().await.unwrap();
        sqlx::raw_sql(sql).execute(&mut *tx).await.unwrap();
        assert!(tx.commit().await.is_err(), "{sql}");
    }
    assert_eq!(s.order(id).await.total_minor, 18000);
}

#[tokio::test]
async fn a_program_does_not_empty_the_shelves() {
    let s = Shop::open().await;
    let v = s.thing("Чашка", "100").await;
    let mut last = "";
    for n in 0..25 {
        let token = s.cart(&[(v, "1")]).await;
        let seen = s.page(&token, &olena()).await.seen;
        if let Err(e) = s.press(&token, &olena(), &seen).await {
            last = e.code();
            assert_eq!(n, 20);
            break;
        }
    }
    assert_eq!(last, "too_many_attempts");
}

// ---------- Letters ----------

#[tokio::test]
async fn a_password_of_one_server_is_not_sent_to_another() {
    let s = Shop::open().await;
    let save = async |store: Option<Uuid>, input: Value, password: Option<&str>| {
        let c = mail::SaveMail { store, input: from(input), password: password.map(Into::into), version: None };
        s.t.app.execute(&s.owner, &c).await
    };
    assert!(mail::load(&s.t.app, Some(s.store)).await.unwrap().is_none());
    let ours = json!({ "host": "smtp.example.com", "user": "shop", "from": "shop@example.com", "notify": "a@example.com; b@example.com" });
    save(None, ours.clone(), Some("secret")).await.unwrap();
    let m = mail::load(&s.t.app, Some(s.store)).await.unwrap().unwrap();
    assert_eq!((m.server.port, m.server.login.unwrap().1, m.notify.len()), (465, "secret".to_string(), 2));
    let mut theirs = ours.clone();
    theirs["host"] = "evil.example".into();
    assert_eq!(field(save(None, theirs.clone(), None).await), ("password_again", "password".into()));
    // A store with a server of its own does not borrow the password either.
    save(Some(s.store), theirs, None).await.unwrap();
    let m = mail::load(&s.t.app, Some(s.store)).await.unwrap().unwrap();
    assert_eq!((m.server.host.as_str(), m.server.login.unwrap().1.as_str()), ("evil.example", ""));
    save(Some(s.store), json!({ "from": "other@example.com" }), None).await.unwrap();
    let m = mail::load(&s.t.app, Some(s.store)).await.unwrap().unwrap();
    assert_eq!(
        (m.server.host.as_str(), m.from.as_str(), m.server.login.unwrap().1.as_str()),
        ("smtp.example.com", "other@example.com", "secret")
    );
    for (k, v, says) in [("host", "a b", "host"), ("from", "shop", "from"), ("notify", "x", "notify"), ("security", "maybe", "security")] {
        let mut bad = ours.clone();
        bad[k] = v.into();
        assert_eq!(field(save(None, bad, Some("x")).await).1, says);
    }
    let view = s.t.app.query(&s.owner, &mail::GetMail { store: None }).await.unwrap();
    assert!(view.ready && view.has_password && !serde_json::to_string(&view).unwrap().contains("secret"));
    save(None, json!({}), None).await.unwrap();
    assert_eq!(s.count("select count(*) from secret").await, 0, "without a server the password is not kept");
}
