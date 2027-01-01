//! Shared by tests and measurements: packages, a cart, a stand-in for Nova Post.

use crate::compile::{Cache, Compiler};
use crate::host::{Commerce, NoCommerce, ShipmentData};
use crate::net::Upstream;
use crate::{Address, CallContext, InstallOptions, Modules, Money, Package, ParcelLine, RateRequest, Shares, pack};
use bytes::Bytes;
use futures::future::BoxFuture;
use rc_app::App;
use rc_app::testing::TestApp;
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NOVA_POST: &str = "modules/nova-post";
pub const FLAT_RATE: &str = "modules/flat-rate";
pub const FAQ: &str = "modules/faq";
pub const STRIPE: &str = "modules/stripe";
pub const LIQPAY: &str = "modules/liqpay";
/// Small, so that tests can fill it.
pub const TABLES: u64 = 20 << 20;
pub const BANK: &str = "crates/rc-modules/tests/bank";
pub const HOSTILE: &str = "crates/rc-modules/tests/hostile";

/// Files of a module from its source folder and from `RUSTCART_WASM`, where `tests/build.sh` puts components.
pub fn files(dir: &str) -> BTreeMap<String, Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(dir);
    let wasm = PathBuf::from(std::env::var("RUSTCART_WASM").expect("RUSTCART_WASM: run crates/rc-modules/tests/build.sh first"));
    let name = dir.rsplit('/').next().unwrap_or_default().replace('-', "_");
    let mut out = BTreeMap::new();
    let mut add = |name: &str, path: PathBuf| {
        if let Ok(data) = std::fs::read(&path) {
            out.insert(name.to_string(), data);
        }
    };
    add("module.wasm", wasm.join(format!("{name}.wasm")));
    add("module.toml", root.join("module.toml"));
    add("settings.schema.json", root.join("settings.schema.json"));
    for sub in ["migrations", "locales", "templates", "blocks"] {
        for f in std::fs::read_dir(root.join(sub)).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            add(&format!("{sub}/{n}"), f.path());
        }
    }
    assert!(out.contains_key("module.wasm"), "{name}.wasm is not built");
    out
}
/// The same module with another version and other changes.
pub fn package(dir: &str, change: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) -> Bytes {
    let mut f = files(dir);
    change(&mut f);
    pack(&f, None).expect("package").into()
}
pub fn edit(f: &mut BTreeMap<String, Vec<u8>>, name: &str, from: &str, to: &str) {
    let text = String::from_utf8(f[name].clone()).expect("text");
    assert!(text.contains(from), "{name} has no {from}");
    f.insert(name.into(), text.replace(from, to).into_bytes());
}
/// Agrees to everything the package asks for.
pub fn trust(p: &Bytes) -> InstallOptions {
    InstallOptions { accept: Package::open(p).expect("package").manifest.permissions.keys(), allow_unsigned: true }
}

pub async fn modules(t: &TestApp, upstream: Upstream, commerce: Arc<dyn Commerce>) -> Modules {
    build(t.app.clone(), t.db.options.clone(), upstream, commerce).await
}
async fn build(app: App, db: PgConnectOptions, upstream: Upstream, commerce: Arc<dyn Commerce>) -> Modules {
    // Compiled code is shared by all tests, otherwise each of them would compile the same again.
    let cache = Cache::new(std::env::temp_dir().join("rustcart-test-cache"), Compiler::Here).expect("cache");
    Modules::new(app, db, cache, upstream, commerce, Shares { memory: Some(256 << 20), tables: Some(TABLES) }).await.expect("modules")
}
pub async fn plain(t: &TestApp) -> Modules {
    over(t.app.clone(), t.db.options.clone()).await
}
/// The same over any database.
pub async fn over(app: App, db: PgConnectOptions) -> Modules {
    build(app, db, Upstream::canned(|_, b| nova_post_reply(b).to_string().into_bytes()), Arc::new(NoCommerce)).await
}

pub fn ctx() -> CallContext {
    CallContext {
        store_id: "".into(),
        vendor_id: None,
        locale: "uk".into(),
        currency: "UAH".into(),
        request_id: "r1".into(),
        sandbox: false,
    }
}
pub fn address() -> Address {
    Address {
        country: "UA".into(),
        region: None,
        city: "Львів".into(),
        postcode: "79000".into(),
        line1: "вул. Городоцька, 1".into(),
        line2: "".into(),
        recipient: "Олена Тестова".into(),
        phone: Some("380500000000".into()),
        extra: json!({ "city_ref": "city-lviv" }).to_string(),
    }
}
pub fn line(n: usize) -> ParcelLine {
    ParcelLine {
        line_id: format!("l{n}"),
        variant_id: format!("v{n}"),
        sku: format!("SKU-{n}"),
        name: format!("Item {n}"),
        quantity: "2".into(),
        unit_price: Money { minor: 25_000, currency: "UAH".into() },
        weight_g: Some("350.5".into()),
        dimensions_mm: None,
    }
}
pub fn cart(lines: usize) -> RateRequest {
    RateRequest {
        origin: None,
        destination: address(),
        lines: (0..lines).map(line).collect(),
        subtotal: Money { minor: 50_000 * lines as i64, currency: "UAH".into() },
    }
}
pub fn nova_post_settings() -> Value {
    json!({ "api_key": "test-key", "sender_city_ref": "city-kyiv", "sender_ref": "s", "sender_address_ref": "a", "sender_contact_ref": "c", "sender_phone": "380440000000" })
}

/// One shipment, `sh1`.
pub struct OneShipment(pub Arc<ShipmentData>);
impl Default for OneShipment {
    fn default() -> Self {
        OneShipment(Arc::new(ShipmentData {
            id: "sh1".into(),
            order_id: "o1".into(),
            vendor_id: "v1".into(),
            state: "pending".into(),
            origin: None,
            destination: address(),
            lines: vec![line(1)],
            rate_code: "warehouse".into(),
            rate_values: json!({ "warehouse_ref": "wh-1" }).to_string(),
            cash_on_delivery: Some(Money { minor: 50_000, currency: "UAH".into() }),
            tracking_no: None,
        }))
    }
}
impl Commerce for OneShipment {
    fn shipment<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Option<Arc<ShipmentData>>> {
        Box::pin(async move { (id == self.0.id).then(|| self.0.clone()) })
    }
}

/// Answers in the format of Nova Post, reproduced from its documentation. The real API is never called.
pub fn nova_post_reply(body: &[u8]) -> Value {
    let q: Value = serde_json::from_slice(body).unwrap_or_default();
    let p = &q["methodProperties"];
    let data = match q["calledMethod"].as_str().unwrap_or_default() {
        "getCities" => json!([{ "Ref": "city-lviv", "Description": "Львів" }]),
        "getWarehouses" => json!([{ "Ref": "wh-1", "Description": "Відділення №1: вул. Городоцька, 359" }]),
        "getDocumentPrice" => {
            json!([{ "AssessedCost": p["Cost"], "Cost": if p["ServiceType"] == "WarehouseDoors" { "105.50" } else { "70" } }])
        }
        "getStatusDocuments" => {
            json!([{ "StatusCode": "9", "Status": "Відправлення отримано", "TrackingUpdateDate": "2026-12-30T10:00:00Z" }])
        }
        _ => return json!({ "success": false, "data": [], "errors": ["Method not found"] }),
    };
    json!({ "success": true, "data": data, "errors": [] })
}
