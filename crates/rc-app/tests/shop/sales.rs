//! How things are sold, for tests of orders and of payments.

#![allow(dead_code)]

use crate::shop::{Shop, from};
use rc_app::cart::{AddToCart, Place, UseCode, use_code};
use rc_app::inventory::{ListStock, SetStock, StockFilter};
use rc_app::order::payment::{Offers, Till};
use rc_app::order::{CancelOrder, GetOrder, ListOrders, OrderFilter, OrderView, PayOrder, PlaceOrder, Placed, ShipOrder};
use rc_app::promotion::SavePromotion;
use rc_app::selling::SaveSelling;
use rc_app::storefront::{self, Checkout, CheckoutPage, Form, SaveForm, Visit};
use rc_app::worker::Worker;
use rc_app::{Result, Who, tax};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const POST: Uuid = Uuid::from_u128(1);
pub const COME: Uuid = Uuid::from_u128(2);
pub const CASH: Uuid = Uuid::from_u128(11);
pub const BANK: Uuid = Uuid::from_u128(12);
pub const PACK: Uuid = Uuid::from_u128(21);

/// A post that goes everywhere for 80, a pickup, cash and a bank account.
pub fn usual(class: Uuid) -> Value {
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
pub fn olena() -> Form {
    from(
        json!({ "email": "olena@example.com", "name": "Олена", "phone": "+380 67 123 45 67", "country": "UA", "city": "Київ", "line1": "Садова, 1" }),
    )
}

impl Shop {
    pub async fn class(&self) -> Uuid {
        self.t.app.query(&self.owner, &tax::GetTaxes).await.unwrap().classes[0].id
    }
    pub async fn sell(&self, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &SaveSelling { store: self.store, version: None, input: from(v) }).await
    }
    /// It sells in the usual way.
    pub async fn open() -> Self {
        let s = Shop::new().await;
        s.sell(usual(s.class().await)).await.unwrap();
        s.set(|x| x.country = Some(Some("UA".into()))).await;
        s
    }
    pub async fn thing(&self, name: &str, price: &str) -> Uuid {
        let c = self.category(name, None).await;
        self.get(self.goods(name, c, price).await).await.variants[0].id
    }
    pub async fn stock(&self, variant: Uuid, n: &str) {
        self.t.app.execute(&self.owner, &SetStock { variant, change: from(json!({ "on_hand": n })) }).await.unwrap();
    }
    pub fn till(&self) -> Till {
        Till::new(self.t.app.clone(), self.bank.clone(), &"https://shop.example/".parse().unwrap())
    }
    pub async fn offers(&self) -> Offers {
        self.till().offers(&self.visit().await).await.unwrap()
    }
    /// Does everything that waits to be done now: what was asked of providers and what they have told.
    pub async fn settle(&self) {
        let (stop, app) = (CancellationToken::new(), self.t.app.clone());
        let w = self.till().register(Worker::new(app, 4, Duration::from_secs(30))).first_pause(Duration::from_millis(10));
        let run = tokio::spawn(w.run(stop.clone()));
        let waits = "select count(*) from job where (status = 'running' or status = 'queued' and run_at < now() + interval '1 minute') and kind like 'core.%' and kind <> 'core.letter'";
        for _ in 0..1500 {
            if self.count(waits).await == 0 {
                break;
            }
            // A worker looks for what has to be repeated once in a second, and a test has no time.
            sqlx::query("select pg_notify($1, '')").bind(rc_app::queue::CHANNEL).execute(&self.t.db.pool).await.unwrap();
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.cancel();
        run.await.unwrap();
        assert_eq!(self.count(waits).await, 0, "something is never done");
    }
    /// Letters that wait to be sent, by what they are about.
    pub async fn letters(&self, order: Uuid) -> Vec<String> {
        let all = "select payload->>'letter' from job where kind = 'core.letter' and payload->>'order' = $1 order by id";
        sqlx::query_scalar(all).bind(order.to_string()).fetch_all(&self.t.db.pool).await.unwrap()
    }
    /// A new cart with these things.
    pub async fn cart(&self, goods: &[(Uuid, &str)]) -> String {
        let place = Place { store: self.store, locale: "uk".into(), currency: "UAH".into() };
        let mut token: Option<String> = None;
        for (variant, qty) in goods {
            let c = AddToCart { place: place.clone(), token: token.clone(), variant: *variant, qty: qty.parse().unwrap() };
            token = self.t.app.execute(&self.t.anyone(), &c).await.unwrap().token.or(token);
        }
        token.unwrap()
    }
    pub async fn visit(&self) -> Visit {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.t.app, front, "uk", Some("UAH")).unwrap()
    }
    pub async fn page(&self, token: &str, form: &Form) -> Box<CheckoutPage> {
        self.t.app.execute(&self.t.anyone(), &SaveForm { store: self.store, token: token.into(), form: form.clone() }).await.unwrap();
        match storefront::checkout(&self.t.app, &self.visit().await, Some(token), true, &self.offers().await).await.unwrap() {
            Checkout::Page(p) => p,
            other => panic!("{other:?}"),
        }
    }
    pub async fn press(&self, token: &str, form: &Form, seen: &str) -> Result<Placed> {
        let c =
            PlaceOrder { v: self.visit().await, token: token.into(), form: form.clone(), seen: seen.into(), offers: self.offers().await };
        // Everybody comes from a network of their own.
        let n = token.bytes().fold(7_u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into())).to_be_bytes();
        self.t.app.execute(&Who { ip: Some([11, n[1], n[2], n[3]].into()), ..self.t.anyone() }, &c).await
    }
    pub async fn buy(&self, goods: &[(Uuid, &str)], form: &Form) -> Uuid {
        let token = self.cart(goods).await;
        let page = self.page(&token, form).await;
        assert!(page.problems.is_empty(), "{:?}", page.problems);
        self.press(&token, form, &page.seen).await.unwrap().order
    }
    pub async fn order(&self, id: Uuid) -> OrderView {
        self.t.app.query(&self.owner, &GetOrder { id }).await.unwrap()
    }
    pub async fn pay(&self, c: Value, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &PayOrder { id, ..from(c) }).await
    }
    pub async fn ship(&self, c: Value, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &ShipOrder { id, ..from(c) }).await
    }
    pub async fn cancel(&self, id: Uuid) -> Result<()> {
        self.t.app.execute(&self.owner, &CancelOrder { id, reason: "Передумали".into(), ..Default::default() }).await
    }
    /// What is there and what is promised.
    pub async fn left(&self, variant: Uuid) -> (String, String) {
        let q = ListStock { q: String::new(), only: StockFilter::All, product: None, page: 1, limit: 100 };
        let all = self.t.app.query(&self.owner, &q).await.unwrap();
        let of = all.items.into_iter().find(|i| i.variant == variant).unwrap();
        (of.level.on_hand.unwrap(), of.level.reserved)
    }
    pub async fn promote(&self, input: Value) -> Uuid {
        let mut all = json!({ "name": "Знижка", "label": { "uk": "Знижка" }, "status": "active" });
        all.as_object_mut().unwrap().extend(input.as_object().unwrap().clone());
        self.t.app.execute(&self.owner, &SavePromotion { id: None, version: None, input: from(all) }).await.unwrap()
    }
    pub async fn type_code(&self, token: &str, code: &str) {
        let place = Place { store: self.store, locale: "uk".into(), currency: "UAH".into() };
        let c = UseCode { place, token: token.into(), code: code.into(), on: true };
        use_code(&self.t.app, &self.t.anyone(), &c).await.unwrap();
    }
    pub async fn list(&self, who: &Who, only: OrderFilter, q: &str) -> Vec<String> {
        let all = ListOrders { q: q.into(), only, store: None, page: 1, limit: 50 };
        self.t.app.query(who, &all).await.unwrap().items.into_iter().map(|o| o.number).collect()
    }
}
pub fn with(change: impl FnOnce(&mut Form)) -> Form {
    let mut f = olena();
    change(&mut f);
    f
}
