//! From the cart to the letter: as a browser without scripts sees it, and as the owner does.

#![allow(clippy::unwrap_used)]

mod site;

use axum::http::header;
use rc_app::testing::PASSWORD;
use rc_app::worker::Worker;
use rc_web::letters::Post;
use serde_json::{Value, json};
use site::{ORIGIN, Reply, Site, cookie};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

const POST: &str = "00000000-0000-0000-0000-000000000001";
const COME: &str = "00000000-0000-0000-0000-000000000002";
const CASH: &str = "00000000-0000-0000-0000-000000000011";
const BANK: &str = "00000000-0000-0000-0000-000000000012";
const TRY: &str = "00000000-0000-0000-0000-000000000013";

struct Shop {
    s: Site,
    me: String,
    store: String,
    variant: String,
}
impl Shop {
    async fn new() -> Self {
        let s = Site::new().await;
        let me = s.owner().await;
        let new = json!({ "code": "main", "name": "Дім <і> двір", "locale": "uk", "currency": "UAH", "timezone": "Europe/Kyiv", "country": "UA" });
        let store = s.call(&me, "POST", "/stores", new).await.id();
        let open = json!({ "status": "live", "locales": ["uk", "en"] });
        assert_eq!(s.call(&me, "PATCH", &format!("/stores/{store}"), open).await.status, 204);
        let product = json!({ "status": "active", "translations": { "uk": { "name": "Чашка <b>" }, "en": { "name": "Cup" } },
                              "variants": [{ "sku": "CUP", "prices": { "UAH": { "amount": "149.90" } } }] });
        s.call(&me, "POST", "/products", product).await.id();
        let variant = s.call(&me, "GET", "/stock", Value::Null).await.json()["items"][0]["variant"].as_str().unwrap().to_string();
        let class = s.call(&me, "GET", "/taxes", Value::Null).await.json()["classes"][0]["id"].clone();
        let shop = Shop { s, me, store, variant };
        let areas =
            |price: &str| json!({ "areas": [{ "countries": ["UA", "PL"], "steps": [{ "from": "0", "amounts": { "UAH": price } }] }] });
        let selling = json!({
            "ask_phone": "needed", "terms_page": null, "order_prefix": "UA-", "tax_abroad": "home", "price_abroad": "price", "extras": [],
            "shippings": [
                { "id": POST, "kind": "address", "label": { "uk": "Кур'єр" }, "note": { "uk": "1–3 дні" }, "tax_class": class, "tariff": areas("80"), "enabled": true },
                { "id": COME, "kind": "pickup", "label": { "uk": "Самовивіз" }, "note": { "uk": "Садова, 1" }, "tax_class": class,
                  "tariff": { "areas": [{ "steps": [{ "from": "0", "amounts": { "UAH": "0" } }] }] }, "enabled": true },
            ],
            "payments": [
                { "id": CASH, "kind": "cod", "label": { "uk": "Готівкою" }, "enabled": true },
                { "id": BANK, "kind": "invoice", "label": { "uk": "На рахунок" }, "instructions": { "uk": "UA12 <3456>\nПризначення: чашка" }, "hold_days": 3, "enabled": true },
                { "id": TRY, "kind": "module", "provider": "core.trial", "method": "card", "label": { "uk": "Карткою" }, "enabled": true },
            ],
        });
        let r = shop.s.call(&shop.me, "PUT", &format!("/stores/{}/selling", shop.store), json!({ "selling": selling })).await;
        assert_eq!(r.status, 204, "{}", r.text());
        shop
    }
    /// A browser with a cup in its cart.
    async fn cup(&self) -> String {
        let r = self.s.post(ORIGIN, "/cart", "", &format!("do=add&variant={}&qty=1", self.variant)).await;
        r.headers.get_all(header::SET_COOKIE).iter().map(|c| c.to_str().unwrap().split(';').next().unwrap()).collect::<Vec<_>>().join("; ")
    }
    async fn get(&self, path: &str, cookies: &str) -> Reply {
        self.s.get("shop.example.com", path, cookies).await
    }
    async fn send(&self, cookies: &str, form: &[(&str, &str)]) -> Reply {
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
        self.s.post(ORIGIN, "/checkout", cookies, &body).await
    }
    async fn order(&self, n: usize) -> Value {
        let all = self.s.call(&self.me, "GET", "/orders", Value::Null).await.json();
        self.s.call(&self.me, "GET", &format!("/orders/{}", all["items"][n]["id"].as_str().unwrap()), Value::Null).await.json()
    }
    async fn letters(&self) {
        let post = Post {
            themes: rc_theme::Themes::new(Some(self.s.t.dir().join("themes"))).unwrap(),
            public_url: format!("{ORIGIN}/").parse().unwrap(),
        };
        let stop = CancellationToken::new();
        let w = post.register(Worker::new(self.s.t.app.clone(), 2, Duration::from_secs(30))).first_pause(Duration::from_millis(5));
        let run = tokio::spawn(w.run(stop.clone()));
        let began = Instant::now();
        let waiting = "select count(*) from job where kind = 'core.letter' and status in ('queued', 'running')";
        while sqlx::query_scalar::<_, i64>(waiting).fetch_one(&self.s.t.db.pool).await.unwrap() > 0 {
            assert!(began.elapsed() < Duration::from_secs(30));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.cancel();
        run.await.unwrap();
    }
}
fn olena<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut all = vec![
        ("name", "Олена <b>"),
        ("phone", "+380 67 123 45 67"),
        ("email", "olena@example.com"),
        ("country", "UA"),
        ("city", "Київ"),
        ("line1", "Садова, 1"),
    ];
    all.retain(|f| !more.iter().any(|m| m.0 == f.0));
    all.extend(more);
    all
}
fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    text.split_once(from).unwrap_or_else(|| panic!("no {from} in {text}")).1.split(to).next().unwrap()
}
fn seen(html: &str) -> String {
    between(html, "name=\"seen\" value=\"", "\"").into()
}

/// A mail server that keeps what it is given. `no@` is refused for ever, and the first letter to `later@` for a while.
async fn mail_server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (port, kept) = (listener.local_addr().unwrap().port(), Arc::new(Mutex::new(Vec::new())));
    let box_ = kept.clone();
    tokio::spawn(async move {
        let mut late = false;
        while let Ok((socket, _)) = listener.accept().await {
            let (read, mut write) = socket.into_split();
            let mut lines = BufReader::new(read).lines();
            let (mut letter, mut data) = (String::new(), false);
            write.write_all(b"220 test\r\n").await.unwrap();
            while let Ok(Some(line)) = lines.next_line().await {
                let answer = match () {
                    () if data && line == "." => {
                        data = false;
                        box_.lock().unwrap().push(std::mem::take(&mut letter));
                        "250 kept"
                    }
                    () if data => {
                        letter.push_str(&line);
                        letter.push('\n');
                        continue;
                    }
                    () if line.starts_with("RCPT") && line.contains("no@") => "550 5.1.1 nobody here",
                    () if line.starts_with("RCPT") && line.contains("later@") && !std::mem::replace(&mut late, true) => "451 come later",
                    () if line.starts_with("RCPT") => {
                        letter.push_str(&line);
                        letter.push('\n');
                        "250 ok"
                    }
                    () if line == "DATA" => {
                        data = true;
                        "354 go on"
                    }
                    () if line == "QUIT" => break,
                    () => "250 ok",
                };
                write.write_all(format!("{answer}\r\n").as_bytes()).await.unwrap();
            }
        }
    });
    (port, kept)
}
/// The plain part of a letter.
fn words(letter: &str) -> String {
    plain_part(letter).replace("\r\n", "\n")
}
fn plain_part(letter: &str) -> String {
    use base64::Engine;
    let part = letter.split("text/plain").nth(1).unwrap().split("\n--").next().unwrap();
    let (head, body) = part.split_once("\n\n").unwrap();
    if head.contains("base64") {
        return String::from_utf8(base64::engine::general_purpose::STANDARD.decode(body.replace(['\n', '\r'], "")).unwrap()).unwrap();
    }
    assert!(head.contains("quoted-printable"), "{head}");
    let (mut out, body) = (Vec::new(), body.replace("=\n", ""));
    let mut rest = body.as_bytes();
    while let Some((b, more)) = rest.split_first() {
        rest = more;
        if *b == b'=' {
            out.push(u8::from_str_radix(std::str::from_utf8(&rest[..2]).unwrap(), 16).unwrap());
            rest = &rest[2..];
        } else {
            out.push(*b);
        }
    }
    String::from_utf8(out).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_order_is_made_by_plain_forms() {
    let shop = Shop::new().await;
    assert_eq!(shop.get("/checkout", "").await.location(), "/cart", "there is nothing to order");
    let mine = shop.cup().await;
    assert!(shop.get("/cart", &mine).await.text().contains("href=\"/checkout\""));
    let r = shop.get("/checkout", &mine).await;
    let html = r.text();
    assert_eq!((r.status.as_u16(), r.headers[header::CACHE_CONTROL].to_str().unwrap()), (200, "no-store"));
    assert!(
        html.contains("noindex") && html.contains("Кур&#39;єр") && html.contains("229,90") && html.contains("Чашка &lt;b&gt;"),
        "{html}"
    );
    let (poland, ukraine) = (html.find("<option value=\"PL\"").unwrap(), html.find("<option value=\"UA\" selected").unwrap());
    assert!(poland < ukraine && html.matches("<option").count() == 2, "П goes before У, and there is nothing else");
    assert!(!html.contains("role=\"alert\""), "nobody has done anything wrong yet");

    // Everything that is missing is said at once, and what has been typed stays.
    let r = shop.send(&mine, &[("do", "place"), ("name", "Олена"), ("email", "olena"), ("seen", &seen(&html))]).await;
    assert_eq!((r.status.as_u16(), r.location()), (303, "/checkout?check=1"));
    let html = shop.get("/checkout?check=1", &mine).await.text();
    assert!(
        html.contains("value=\"Олена\"")
            && html.contains("href=\"#f-city\"")
            && html.contains("id=\"w-phone\"")
            && html.contains("перевірте адресу"),
        "{html}"
    );

    // Whoever comes for it is not asked where they live.
    let r = shop.send(&mine, &olena(&[("do", "count"), ("shipping", COME), ("payment", BANK)])).await;
    assert_eq!(r.location(), "/checkout#delivery");
    let html = shop.get("/checkout", &mine).await.text();
    assert!(!html.contains("name=\"city\"") && html.contains("149,90") && !html.contains("229,90") && html.contains("Садова, 1"), "{html}");
    let form = olena(&[("do", "place"), ("shipping", COME), ("payment", BANK), ("comment", "Подзвоніть <i>")]);
    // The address is not on the page now, and the shop has not forgotten it: the customer may change their mind.
    let back = shop.send(&mine, &[("do", "count"), ("shipping", POST)]).await;
    assert_eq!(back.location(), "/checkout#delivery");
    let again = shop.get("/checkout", &mine).await.text();
    assert!(again.contains("name=\"city\"") && again.contains("value=\"Київ\"") && again.contains("value=\"Садова, 1\""), "{again}");
    shop.send(&mine, &olena(&[("do", "count"), ("shipping", COME), ("payment", BANK)])).await;
    let old: Vec<_> = form.iter().copied().chain([("seen", "another")]).collect();
    assert_eq!(shop.send(&mine, &old).await.location(), "/checkout?note=quote_changed");
    assert!(shop.get("/checkout?note=quote_changed", &mine).await.text().contains("Сума змінилася"));
    let stamp = seen(&html);
    let good: Vec<_> = form.iter().copied().chain([("seen", stamp.as_str())]).collect();
    let r = shop.send(&mine, &good).await;
    let page = r.location().to_string();
    assert!(page.starts_with("/checkout/") && page.len() > 100, "{page}");
    let all: Vec<&str> = r.headers.get_all(header::SET_COOKIE).iter().map(|c| c.to_str().unwrap()).collect();
    assert!(
        all.iter().any(|c| c.starts_with("__Host-cart=;") && c.contains("Max-Age=0")) && all.iter().any(|c| c.starts_with("cart_items=0")),
        "{all:?}"
    );
    // The button has been pressed twice, or the page is asked for again.
    assert_eq!(shop.send(&mine, &good).await.location(), page);
    assert_eq!(shop.get("/checkout", &mine).await.location(), page);

    let r = shop.get(&page, "").await;
    let html = r.text();
    assert_eq!((r.status.as_u16(), r.headers[header::CACHE_CONTROL].to_str().unwrap()), (200, "no-store"));
    assert!(
        html.contains("Замовлення № UA-1001")
            && html.contains("UA12 &lt;3456&gt;")
            && html.contains("Олена &lt;b&gt;")
            && html.contains("noindex"),
        "{html}"
    );
    assert!(shop.get(&format!("/en{page}"), "").await.text().contains("Order No. UA-1001"), "in the language of whoever looks");
    let wrong = format!("{}{}", &page[..page.len() - 1], if page.ends_with('0') { 1 } else { 0 });
    for bad in [&wrong, "/checkout/x", "/checkout/"] {
        let r = shop.get(bad, "").await;
        assert!(r.status == 404 || r.status == 301, "{bad}: {}", r.status);
    }
    let forged = axum::http::Request::builder()
        .method("POST")
        .uri("/checkout")
        .header(header::HOST, "shop.example.com")
        .header(header::ORIGIN, "https://evil.example");
    assert_eq!(shop.s.send(forged.body(axum::body::Body::from("do=place")).unwrap()).await.code(), "bad_origin");

    let o = shop.order(0).await;
    assert_eq!((&o["number"], &o["total_minor"], &o["comment"]), (&json!("UA-1001"), &json!(14990), &json!("Подзвоніть <i>")));
    // Another store does not show it.
    let other = json!({ "code": "other", "name": "Інший", "locale": "uk", "currency": "UAH", "timezone": "UTC" });
    let other = shop.s.call(&shop.me, "POST", "/stores", other).await.id();
    shop.s.call(&shop.me, "PATCH", &format!("/stores/{other}"), json!({ "status": "live", "domains": ["other.example"] })).await;
    assert_eq!(shop.s.get("other.example", &page, "").await.status, 404);
}

/// The way to a provider and back, without a single script.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_is_paid_with_by_plain_forms() {
    let shop = Shop::new().await;
    let mine = shop.cup().await;
    let way = [("shipping", POST), ("payment", TRY)];
    shop.send(&mine, &olena(&[&way[..], &[("do", "count")]].concat())).await;
    let stamp = seen(&shop.get("/checkout", &mine).await.text());
    let form = olena(&[&way[..], &[("do", "place"), ("seen", &stamp)]].concat());
    let press = async |path: &str, cookies: &str, what: &str| shop.s.post(ORIGIN, path, cookies, &format!("do={what}")).await;

    let r = shop.send(&mine, &form).await;
    let on_the_way = r.location().to_string();
    let page = on_the_way.strip_suffix("?pay").unwrap().to_string();
    assert!(r.headers.get(header::SET_COOKIE).is_none(), "the cart is still there, if they come back");
    let r = shop.get(&on_the_way, &mine).await;
    let html = r.text();
    assert_eq!(r.headers[header::CACHE_CONTROL].to_str().unwrap(), "no-store");
    let there = between(&html, "http-equiv=\"refresh\" content=\"0;url=", "\"").replace("&#x2f;", "/");
    assert!(there.starts_with(&format!("{ORIGIN}/checkout/")) && there.ends_with("?trial"), "{there}");
    assert!(!there.contains(&page[10..]), "the provider does not get the link of the customer");

    // Going back in the browser leads to the order, and not to an empty cart.
    assert_eq!(shop.get("/checkout", &mine).await.location(), page);
    assert_eq!(shop.get("/cart", &mine).await.location(), page);
    let html = shop.get(&page, &mine).await.text();
    assert!(html.contains("Лишилось оплатити") && html.contains("value=\"pay\"") && html.contains("value=\"change\""), "{html}");
    assert!(!shop.get(&page, "").await.text().contains("value=\"change\""), "another browser has no cart to go back to");

    // The bank says no, and the customer tries again.
    let trial = there.strip_prefix(ORIGIN).unwrap();
    let back = trial.strip_suffix("?trial").unwrap();
    let html = shop.get(trial, &mine).await.text();
    assert!(html.contains("Пробна оплата") && html.contains("229,90"), "{html}");
    assert_eq!(press(back, &mine, "trial-decline").await.location(), back);
    assert_eq!(shop.get(back, &mine).await.location(), page, "this browser has made the order");
    assert!(shop.get(&page, &mine).await.text().contains("value=\"pay\""));
    assert_eq!(press(&page, &mine, "pay").await.location(), on_the_way);
    assert_eq!(press(back, &mine, "trial-pay").await.location(), back);
    // Some providers send people back with a form of their own.
    let from_bank = axum::http::Request::builder().method("POST").uri(back).header(header::HOST, "shop.example.com");
    let r = shop.s.send(from_bank.header(header::ORIGIN, "https://bank.example").body(axum::body::Body::from("status=ok")).unwrap()).await;
    assert_eq!((r.status.as_u16(), r.location()), (303, back));

    // A stranger with that link learns nothing about the customer.
    let html = shop.get(back, "").await.text();
    assert!(html.contains("UA-1001") && html.contains("пробна оплата") && !html.contains("Олена") && !html.contains("Садова"), "{html}");
    let r = shop.get(&page, &mine).await;
    assert!(r.text().contains("Дякуємо, замовлення прийнято") && r.text().contains("Олена"), "{}", r.text());
    let cookies: Vec<&str> = r.headers.get_all(header::SET_COOKIE).iter().map(|c| c.to_str().unwrap()).collect();
    assert!(cookies.iter().any(|c| c.starts_with("__Host-cart=;")), "now the cart is not needed any more: {cookies:?}");
    // There is nowhere to go any more.
    for old in [&on_the_way, trial] {
        assert_eq!(shop.get(old, "").await.location(), old.split('?').next().unwrap());
    }
    assert_eq!(press(&page, "", "pay").await.location(), page);
    let o = shop.order(0).await;
    assert_eq!((&o["payment_status"], &o["payments"][1]["test"], &o["awaits_money"]), (&json!("paid"), &json!(true), &json!(false)));

    // A newer version may have written something that this one has no words for.
    let id: uuid::Uuid = o["id"].as_str().unwrap().parse().unwrap();
    let strange = "insert into order_event (id, order_id, kind, customer_visible, actor) values ($1, $2, 'teleported', true, 'system')";
    sqlx::query(strange).bind(uuid::Uuid::now_v7()).bind(id).execute(&shop.s.t.db.pool).await.unwrap();
    assert_eq!(shop.get(&page, "").await.status, 200);

    // Another one goes back to the cart, and everything that they have typed is still there.
    let mine = shop.cup().await;
    shop.send(&mine, &olena(&[&way[..], &[("do", "count")]].concat())).await;
    let stamp = seen(&shop.get("/checkout", &mine).await.text());
    let r = shop.send(&mine, &olena(&[&way[..], &[("do", "place"), ("seen", &stamp)]].concat())).await;
    let page = r.location().strip_suffix("?pay").unwrap().to_string();
    assert_eq!(press(&page, "", "change").await.location(), page, "nobody else can do it");
    assert_eq!(press(&page, &mine, "change").await.location(), "/checkout");
    let html = shop.get("/checkout", &mine).await.text();
    assert!(html.contains("value=\"Олена &lt;b&gt;\"") && html.contains("value=\"Садова, 1\""), "{html}");
    assert!(shop.get(&page, &mine).await.text().contains("Замовлення скасовано"));
}
#[tokio::test(flavor = "multi_thread")]
async fn letters_about_money() {
    let shop = Shop::new().await;
    let (port, kept) = mail_server().await;
    let mail = json!({ "mail": { "host": "127.0.0.1", "port": port, "security": "none", "from": "shop@example.com", "notify": "owner@example.com" } });
    assert_eq!(shop.s.call(&shop.me, "PUT", "/mail", mail).await.status, 204);
    let mine = shop.cup().await;
    let way = [("shipping", POST), ("payment", TRY)];
    shop.send(&mine, &olena(&[&way[..], &[("do", "count")]].concat())).await;
    let stamp = seen(&shop.get("/checkout", &mine).await.text());
    let r = shop.send(&mine, &olena(&[&way[..], &[("do", "place"), ("seen", &stamp)]].concat())).await;
    let page = r.location().strip_suffix("?pay").unwrap().to_string();
    shop.letters().await;
    assert!(kept.lock().unwrap().is_empty(), "nobody has paid yet, so nobody hears of it");
    shop.s.post(ORIGIN, &page, &mine, "do=trial-pay").await;
    let take = async || {
        shop.letters().await;
        let all: Vec<String> = std::mem::take(&mut *kept.lock().unwrap());
        all.into_iter().partition::<Vec<_>, _>(|l| l.contains("RCPT TO:<olena@example.com>"))
    };
    let (customer, owner) = take().await;
    assert_eq!((customer.len(), owner.len()), (1, 1), "one letter says everything");
    let text = words(&customer[0]);
    assert!(text.contains("Дякуємо, замовлення прийнято") && !text.contains("До сплати"), "{text}");

    let id: uuid::Uuid = shop.order(0).await["id"].as_str().unwrap().parse().unwrap();
    for (kind, told) in [
        ("money_left", "вже було скасовано"),
        ("chargeback", "оскаржив платіж"),
        ("refund_failed", "Платіжна система відмовила"),
        ("refund_unclear", "Не повертайте вдруге"),
        ("overpaid", "Поверніть зайве"),
        ("hold_lost", "Банк відпустив їх"),
        ("capture_failed", "Банк відмовив"),
        ("capture_unclear", "не відповіла"),
        ("payment_unclear", "Минуло багато днів"),
        ("refunded", "Повернули 50"),
    ] {
        let event = uuid::Uuid::now_v7();
        let happened = "insert into order_event (id, order_id, kind, message, data, actor) values ($1, $2, $3, 'Чому <так>', '{\"amount_minor\": 5000}', 'system')";
        sqlx::query(happened).bind(event).bind(id).bind(kind).execute(&shop.s.t.db.pool).await.unwrap();
        let letter = if kind == "refunded" { "refunded" } else { "attention" };
        let job = "insert into job (id, kind, payload, run_at) values (gen_random_uuid(), 'core.letter', $1, now())";
        let task = json!({ "order": id, "letter": letter, "event": event });
        sqlx::query(job).bind(task).execute(&shop.s.t.db.pool).await.unwrap();
        let (customer, owner) = take().await;
        let (one, none, to) =
            if kind == "refunded" { (customer, owner, page.clone()) } else { (owner, customer, format!("/admin/orders/{id}")) };
        assert!(one.len() == 1 && none.is_empty(), "{kind}");
        let text = words(&one[0]);
        assert!(text.contains(told) && text.contains("50\u{a0}₴") && text.contains("Чому <так>") && text.contains(&to), "{kind}: {text}");
        assert!(text.contains("UA-1001") || one[0].contains("Subject"), "{kind}");
    }
    // Two owners get a letter each, and both of them learn what it is about.
    let two = json!({ "mail": { "host": "127.0.0.1", "port": port, "security": "none", "from": "shop@example.com", "notify": "owner@example.com, second@example.com" } });
    assert_eq!(shop.s.call(&shop.me, "PUT", "/mail", two).await.status, 204);
    let event = sqlx::query_scalar::<_, uuid::Uuid>("select id from order_event where kind = 'chargeback'")
        .fetch_one(&shop.s.t.db.pool)
        .await
        .unwrap();
    let job = "insert into job (id, kind, payload, run_at) values (gen_random_uuid(), 'core.letter', $1, now())";
    sqlx::query(job).bind(json!({ "order": id, "letter": "attention", "event": event })).execute(&shop.s.t.db.pool).await.unwrap();
    let (_, owners) = take().await;
    assert!(owners.len() == 2 && owners.iter().all(|l| words(l).contains("оскаржив платіж")), "{}", owners.len());
}
#[tokio::test(flavor = "multi_thread")]
async fn messages_of_providers_need_no_browser() {
    let shop = Shop::new().await;
    let send = async |path: String, body: Vec<u8>| {
        // Some of them say who they are in a way that is not ours.
        let r = axum::http::Request::builder().method("POST").uri(path).header(header::AUTHORIZATION, "Bearer theirs");
        let r = r.header(header::HOST, "shop.example.com");
        shop.s.send(r.body(axum::body::Body::from(body)).unwrap()).await.status.as_u16()
    };
    let at = |provider: &str| format!("/hooks/{provider}/{}", shop.store);
    assert_eq!(send(at("nobody.here"), vec![]).await, 404);
    assert_eq!(send(at("core.trial"), b"do=pay".to_vec()).await, 404);
    assert_eq!(send(at("nobody.here"), vec![0; 300 << 10]).await, 413);
    assert_eq!(shop.get(&at("nobody.here"), "").await.status, 405);
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_go_to_the_customer_and_to_the_owner() {
    let shop = Shop::new().await;
    let buy = async |more: &[(&str, &str)]| {
        let mine = shop.cup().await;
        let mut form = olena(more);
        shop.send(&mine, &form).await;
        let stamp = seen(&shop.get("/checkout", &mine).await.text());
        form.extend([("do", "place"), ("seen", stamp.as_str())]);
        let r = shop.send(&mine, &form).await;
        assert!(r.location().starts_with("/checkout/"), "{}", r.location());
        r.location().to_string()
    };
    let history = async |n: usize| {
        let o = shop.order(n).await;
        o["events"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    // Nobody has said yet how to send letters: the order is there all the same, and its history says so.
    buy(&[]).await;
    shop.letters().await;
    assert_eq!(history(0).await, ["no_letter", "placed"]);

    let (port, kept) = mail_server().await;
    let mail = json!({ "mail": { "host": "127.0.0.1", "port": port, "security": "none", "from": "shop@example.com", "notify": "owner@example.com" } });
    assert_eq!(shop.s.call(&shop.me, "PUT", "/mail", mail).await.status, 204);
    let r = shop.s.call(&shop.me, "POST", "/mail/test", json!({ "store": shop.store, "to": "owner@example.com" })).await;
    assert_eq!((r.status.as_u16(), &r.json()["trouble"]), (200, &Value::Null));
    assert!(words(&kept.lock().unwrap().remove(0)).contains("Листи з магазину доходять"));
    let r = shop.s.call(&shop.me, "POST", "/mail/test", json!({ "store": shop.store, "to": "no@example.com" })).await;
    assert!(r.json()["trouble"].as_str().unwrap().contains("nobody here"), "{}", r.text());
    // The store gets a server of its own that does not work, and what is common for all is still tried itself.
    let broken = json!({ "mail": { "host": "127.0.0.1", "port": 1, "security": "none" } });
    let of_store = format!("/mail?store={}", shop.store);
    assert_eq!(shop.s.call(&shop.me, "PUT", &of_store, broken).await.status, 204);
    for (common, comes) in [(true, true), (false, false)] {
        let test = json!({ "store": shop.store, "common": common, "to": "owner@example.com" });
        let r = shop.s.call(&shop.me, "POST", "/mail/test", test).await;
        assert_eq!(r.json()["trouble"].is_null(), comes, "{}", r.text());
    }
    kept.lock().unwrap().clear();
    assert_eq!(shop.s.call(&shop.me, "PUT", &of_store, json!({ "mail": {} })).await.status, 204);

    let page = buy(&[("payment", BANK)]).await;
    shop.letters().await;
    let all: Vec<String> = std::mem::take(&mut *kept.lock().unwrap());
    let (mine, owner): (Vec<_>, Vec<_>) = all.iter().partition(|l| l.contains("RCPT TO:<olena@example.com>"));
    assert_eq!((mine.len(), owner.len()), (1, 1));
    let text = words(mine[0]);
    assert!(
        text.contains("UA12 <3456>\nПризначення: чашка\n") && text.contains("Чашка <b> 149,90") && text.contains("Разом 229,90"),
        "{text}"
    );
    assert!(text.contains(&format!("{ORIGIN}{page}")), "{text}");
    assert!(mine[0].contains("Reply-To: owner@example.com") && !mine[0].contains("{{"), "{}", mine[0]);
    let id = shop.order(0).await["id"].as_str().unwrap().to_string();
    assert!(words(owner[0]).contains(&format!("{ORIGIN}/admin/orders/{id}")) && owner[0].contains("Reply-To: olena@example.com"));
    assert_eq!(history(0).await.iter().filter(|k| *k == "letter").count(), 2);

    // Everything that the customer is told about.
    let act = async |what: &str, body: Value| {
        let r = shop.s.call(&shop.me, "POST", &format!("/orders/{id}/{what}"), body).await;
        assert_eq!(r.status, 204, "{}", r.text());
        shop.letters().await;
        let all = std::mem::take(&mut *kept.lock().unwrap());
        all.iter().map(|l| words(l)).collect::<Vec<_>>()
    };
    assert!(act("notes", json!({ "text": "Підозріло", "to_customer": false })).await.is_empty());
    assert!(act("notes", json!({ "text": "Уже пакуємо\nй чекаємо", "to_customer": true })).await[0].contains("Уже пакуємо"));
    assert!(act("pay", json!({ "notify": true })).await[0].contains("Отримали оплату 229,90"));
    let parcel = json!({ "carrier": "Пошта", "tracking_no": "590001", "tracking_url": "https://track.example/590001", "notify": true });
    let sent = act("ship", parcel).await;
    assert!(sent[0].contains("Пошта: 590001 https://track.example/590001") && !sent[0].contains("До сплати"), "{}", sent[0]);
    let html = shop.get(&page, "").await.text();
    assert!(
        html.contains("Замовлення виконано") && html.contains("590001") && html.contains("Уже пакуємо") && !html.contains("Підозріло"),
        "{html}"
    );

    // A mailbox that does not exist is said in the order at once, and a server that is busy is asked again.
    buy(&[("email", "no@example.com")]).await;
    buy(&[("email", "later@example.com")]).await;
    shop.letters().await;
    assert!(history(0).await.iter().filter(|k| *k == "letter").count() == 2, "{:?}", history(0).await);
    let refused = shop.order(1).await["events"].as_array().unwrap().iter().find(|e| e["kind"] == "letter_refused").cloned().unwrap();
    assert!(refused["message"].as_str().unwrap().contains("nobody here") && refused["data"]["to"] == "no@example.com", "{refused}");
    assert_eq!(history(1).await.iter().filter(|k| *k == "letter").count(), 1, "the owner has got his");

    // Two people are told about orders, and one of them does not work here any more.
    let two = json!({ "mail": { "host": "127.0.0.1", "port": port, "security": "none", "from": "shop@example.com", "notify": "no@example.com, second@example.com" } });
    assert_eq!(shop.s.call(&shop.me, "PUT", "/mail", two).await.status, 204);
    kept.lock().unwrap().clear();
    buy(&[("payment", BANK)]).await;
    shop.letters().await;
    let all = std::mem::take(&mut *kept.lock().unwrap());
    assert!(all.len() == 2 && all.iter().any(|l| l.contains("RCPT TO:<second@example.com>")));
    assert_eq!(history(0).await.iter().filter(|k| *k == "letter_refused").count(), 1);

    // In the language of the order.
    let mine = shop.cup().await;
    let form = olena(&[("shipping", COME)]);
    let body = |f: &[(&str, &str)]| url::form_urlencoded::Serializer::new(String::new()).extend_pairs(f).finish();
    shop.s.post(ORIGIN, "/en/checkout", &mine, &body(&form)).await;
    let stamp = seen(&shop.get("/en/checkout", &mine).await.text());
    let form: Vec<_> = form.into_iter().chain([("do", "place"), ("seen", stamp.as_str())]).collect();
    assert!(shop.s.post(ORIGIN, "/en/checkout", &mine, &body(&form)).await.location().starts_with("/en/checkout/"));
    kept.lock().unwrap().clear();
    shop.letters().await;
    let all = std::mem::take(&mut *kept.lock().unwrap());
    let text = words(all.iter().find(|l| l.contains("RCPT TO:<olena@example.com>")).unwrap());
    assert!(text.contains("Thank you, we have your order") && text.contains("Cup") && text.contains("/en/checkout/"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_theme_may_change_letters() {
    let shop = Shop::new().await;
    let dir = shop.s.t.dir().join("themes/mine");
    std::fs::create_dir_all(dir.join("mail")).unwrap();
    std::fs::create_dir_all(dir.join("pages")).unwrap();
    std::fs::write(dir.join("theme.toml"), "name = \"Mine\"\nversion = \"1\"").unwrap();
    std::fs::write(dir.join("mail/test.html"), "{% extends \"default:mail/test.html\" %}{% block main %}<p>Моє</p>{% endblock %}").unwrap();
    let r = shop.s.call(&shop.me, "PUT", &format!("/stores/{}/theme", shop.store), json!({ "theme": "mine" })).await;
    assert_eq!(r.status, 204, "{}", r.text());
    let (port, kept) = mail_server().await;
    let mail = json!({ "mail": { "host": "127.0.0.1", "port": port, "security": "none", "from": "shop@example.com" } });
    shop.s.call(&shop.me, "PUT", "/mail", mail).await;
    let test = async || {
        shop.s.call(&shop.me, "POST", "/mail/test", json!({ "store": shop.store, "to": "o@example.com" })).await;
        words(&kept.lock().unwrap().pop().unwrap())
    };
    assert_eq!(test().await.lines().last().unwrap(), "Моє");
    // A mistake in it does not leave the customer without a letter.
    std::fs::write(dir.join("mail/test.html"), "{% extends \"default:mail/test.html\" %}{% block main %}{{ nothing.here }}{% endblock %}")
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(test().await.contains("Листи з магазину доходять"));
}

/// Somebody who works in one store of several. The panel shows what they may do there, and nothing that would be refused.
#[tokio::test(flavor = "multi_thread")]
async fn rights_in_one_store_are_known_by_its_name() {
    let shop = Shop::new().await;
    let role = json!({ "name": "Продавець", "permissions": ["store.read", "order.read", "order.write"] });
    let role = shop.s.call(&shop.me, "POST", "/roles", role).await.id();
    let grants = json!([{ "role_id": role, "store_id": shop.store, "vendor_id": null }]);
    let r = shop.s.call(&shop.me, "POST", "/staff", json!({ "email": "s@example.com", "name": "S", "grants": grants })).await;
    let link = r.json()["link"].as_str().unwrap().to_string();
    let token = link.split('#').next_back().unwrap();
    let r = shop.s.call("", "POST", "/auth/link/use", json!({ "token": token, "password": PASSWORD })).await;
    let me = shop.s.call(&cookie(&r), "GET", "/auth/me", Value::Null).await.json();
    assert_eq!((&me["everywhere"], me["by_store"].as_object().unwrap().len()), (&json!([]), 1));
    assert_eq!(me["by_store"][&shop.store], json!(["order.read", "order.write", "store.read"]));
}
