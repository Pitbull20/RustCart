//! Installing, updating, going back, removing and returning without losing data.

#![allow(clippy::unwrap_used)]

use rc_app::settings::Place;
use rc_app::testing::TestApp;
use rc_app::worker::Worker;
use rc_app::{AppError, Result, Who, store};
use rc_modules::net::Upstream;
use rc_modules::testing::*;
use rc_modules::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

fn code<T>(r: Result<T>) -> &'static str {
    r.map(|_| ()).unwrap_err().code()
}
async fn ask(m: &Modules, source: &str, query: &str) -> String {
    m.get("evil.hostile").expect("running").admin_fetch(&Who::system(), ctx(), source.into(), query.into()).await.0.unwrap()
}
fn version(v: &str) -> impl FnOnce(&mut BTreeMap<String, Vec<u8>>) {
    let v = format!("version = \"{v}\"");
    move |f| edit(f, "module.toml", "version = \"6.6.6\"", &v)
}

#[tokio::test(flavor = "multi_thread")]
async fn whole_life_without_losing_data() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let p = package(HOSTILE, |_| {});

    // Nothing is installed without consent.
    let asks = m.inspect(&owner, &p).await.unwrap().asks;
    assert!(asks.iter().any(|a| a.key == "net:api.novaposhta.ua" && !a.granted), "{asks:?}");
    assert_eq!(code(m.install(&owner, p.clone(), InstallOptions { allow_unsigned: true, ..Default::default() }).await), "consent_required");
    assert_eq!(code(m.install(&owner, p.clone(), InstallOptions { allow_unsigned: false, ..trust(&p) }).await), "unsigned");
    assert!(m.list(&owner).await.unwrap().is_empty());

    assert_eq!(m.install(&owner, p.clone(), trust(&p)).await.unwrap().state, "active");
    ask(&m, "sql", "insert into note values (1, 'kept')").await;
    ask(&m, "kv-set", "slot").await;
    m.put_settings(&owner, "evil.hostile", Place::default(), Default::default(), None).await.unwrap();

    // An update asks only for what is new.
    let wider = package(HOSTILE, |f| {
        version("7.0.0")(f);
        edit(f, "module.toml", "\"internal.example.com\"]", "\"internal.example.com\", \"new.example.com\"]");
        f.insert("migrations/0002_more.sql".into(), b"alter table note add extra text not null default 'x'".to_vec());
    });
    let asks = m.inspect(&owner, &wider).await.unwrap().asks;
    assert_eq!(asks.iter().filter(|a| !a.granted).map(|a| a.key.as_str()).collect::<Vec<_>>(), ["net:new.example.com"]);
    let some = InstallOptions { accept: vec!["net:new.example.com".into()], allow_unsigned: true };
    let v = m.install(&owner, wider, some).await.unwrap();
    assert_eq!((v.version.as_str(), v.previous_version.as_deref()), ("7.0.0", Some("6.6.6")));
    assert!(ask(&m, "sql", "select body, extra from note").await.contains("kept"));

    // Broken updates change nothing.
    ask(&m, "kv-set", "fail-setup").await;
    let next = package(HOSTILE, version("7.1.0"));
    assert_eq!(code(m.install(&owner, next.clone(), trust(&next)).await), "setup_failed");
    let broken = package(HOSTILE, |f| {
        version("7.2.0")(f);
        f.insert("migrations/0003_bad.sql".into(), b"create table broken (a int); select nonsense;".to_vec());
    });
    // 0002 of the previous version is missing here, which is fine: it has already been applied.
    assert_eq!(code(m.install(&owner, broken.clone(), trust(&broken)).await), "migration_failed");
    assert_eq!(m.list(&owner).await.unwrap()[0].version, "7.0.0");
    assert!(ask(&m, "sql", "select body from note").await.contains("kept"), "the old version works, half of the migration is not applied");
    assert!(!ask(&m, "sql", "select * from broken").await.starts_with("ok"));
    ask(&m, "kv-delete", "fail-setup").await;

    // Back to the previous version.
    let v = m.rollback(&owner, "evil.hostile").await.unwrap();
    assert_eq!((v.version.as_str(), v.previous_version), ("6.6.6", None));
    assert!(ask(&m, "sql", "select body from note").await.contains("kept"));

    // Uninstalled and returned.
    assert_eq!(code(m.erase(&owner, "evil.hostile", "evil.hostile").await), "still_installed");
    m.uninstall(&owner, "evil.hostile").await.unwrap();
    assert!(m.get("evil.hostile").is_none());
    let left: i64 =
        sqlx::query_scalar("select (select count(*) from module_hook) + (select count(*) from schedule where module_id is not null)")
            .fetch_one(&t.db.pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    assert_eq!(m.enable(&owner, "evil.hostile").await.unwrap().state, "active");
    assert!(ask(&m, "sql", "select body from note").await.contains("kept"));
    assert!(ask(&m, "kv-get", "slot").await.contains('1'));

    // Erased for good, and only by typing the name.
    m.uninstall(&owner, "evil.hostile").await.unwrap();
    assert_eq!(code(m.erase(&owner, "evil.hostile", "evil").await), "wrong_name");
    m.erase(&owner, "evil.hostile", "evil.hostile").await.unwrap();
    let traces: i64 = sqlx::query_scalar(
        "select (select count(*) from module) + (select count(*) from module_package) + (select count(*) from module_kv) + (select count(*) from secret)
              + (select count(*) from pg_namespace where nspname like 'mod\\_%') + (select count(*) from pg_roles where shobj_description(oid, 'pg_authid') = $1 || ' evil.hostile')",
    )
    .bind(&t.db.name)
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    assert_eq!(traces, 0);
    assert!(t.app.files.list().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_first_installation_leaves_nothing() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let broken = [
        ("migration_failed", package(HOSTILE, |f| drop(f.insert("migrations/0002_x.sql".into(), b"select nonsense".to_vec())))),
        (
            "migration_failed",
            package(HOSTILE, |f| drop(f.insert("migrations/0002_x.sql".into(), b"alter table note enable row level security".to_vec()))),
        ),
        ("bad_module", package(HOSTILE, |f| drop(f.insert("module.wasm".into(), b"\0asm\x0d\0\x01\0garbage".to_vec())))),
        // Declares what the component does not have.
        ("bad_module", package(HOSTILE, |f| edit(f, "module.toml", "[provides]", "[provides]\nshipping-rates = {}"))),
    ];
    for (why, p) in broken {
        assert_eq!(code(m.install(&owner, p.clone(), trust(&p)).await), why);
        let left: i64 = sqlx::query_scalar("select (select count(*) from module) + (select count(*) from module_package) + (select count(*) from pg_namespace where nspname like 'mod\\_%')")
            .fetch_one(&t.db.pool)
            .await
            .unwrap();
        assert_eq!((left, t.app.files.list().await.unwrap().len()), (0, 0), "{why}");
    }
    let p = package(HOSTILE, |_| {});
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn publisher_cannot_be_replaced() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let make = |v: &str, key: Option<&[u8; 32]>| -> bytes::Bytes {
        let mut f = files(HOSTILE);
        version(v)(&mut f);
        pack(&f, key).unwrap().into()
    };
    let p = make("1.0.0", Some(&[1; 32]));
    m.install(&owner, p.clone(), InstallOptions { allow_unsigned: false, ..trust(&p) }).await.unwrap();
    for other in [make("1.1.0", Some(&[2; 32])), make("1.1.0", None)] {
        assert_eq!(code(m.install(&owner, other.clone(), trust(&other)).await), "other_publisher");
    }
    assert_eq!(code(m.install(&owner, p.clone(), trust(&p)).await), "not_newer");
    let p = make("1.1.0", Some(&[1; 32]));
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nova_post_from_the_spike_works() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let mock = mock::NovaPost::default();
    let m = modules(&t, mock.clone().start().await, Arc::new(OneShipment::default())).await;
    let p = package(NOVA_POST, |_| {});
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();

    // Settings are checked by the module's schema, the key becomes a secret.
    let set = |v: Value| v.as_object().unwrap().clone();
    let place = Place::default();
    let mut wrong = nova_post_settings();
    wrong["sender_phone"] = json!("044 123");
    match m.put_settings(&owner, "acme.nova-post", place, set(wrong), None).await.unwrap_err() {
        rc_app::AppError::Invalid { code, field, .. } => assert_eq!((code, field.as_deref()), ("bad_value", Some("sender_phone"))),
        e => panic!("{e}"),
    }
    assert_eq!(code(m.put_settings(&owner, "acme.nova-post", place, set(json!({ "sendr_ref": "x" })), None).await), "unknown_setting");
    m.put_settings(&owner, "acme.nova-post", place, set(nova_post_settings()), None).await.unwrap();
    let plain: i64 =
        sqlx::query_scalar("select count(*) from setting where value::text like '%test-key%'").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(plain, 0);

    let np = m.get("acme.nova-post").unwrap();
    let who = Who::system();
    let rates = np.rates(&who, ctx(), cart(3)).await.0.unwrap();
    assert_eq!(rates.iter().map(|r| (r.code.as_str(), r.price.minor)).collect::<Vec<_>>(), [("warehouse", 7000), ("courier", 10550)]);
    assert!(
        np.suggest(&who, ctx(), "warehouse".into(), "1".into(), r#"{"city_ref":"city-lviv"}"#.into()).await.0.unwrap().contains("wh-1")
    );
    assert_eq!(np.track(&who, ctx(), "1".into()).await.0.unwrap()[0].state, "delivered");
    let e = np.validate(&who, ctx(), "warehouse".into(), cart(1), "{}".into()).await.0.unwrap_err();
    assert!(matches!(e, CallError::Module(ModuleError::InvalidInput(_))));

    // The service has created the document but its answer was lost: the second try finds the first document.
    *mock.lose_replies.lock().unwrap() = 1;
    let e = np.create_label(&who, ctx(), "sh1".into(), "key-1".into()).await.0.unwrap_err();
    assert!(matches!(e, CallError::Module(ModuleError::Temporary(_))), "{e}");
    let label = np.create_label(&who, ctx(), "sh1".into(), "key-1".into()).await.0.unwrap();
    assert!(label.document.starts_with(b"%PDF"));
    let docs = mock.documents.lock().unwrap().clone();
    assert_eq!((docs.len(), docs[0]["RecipientName"].as_str()), (1, Some("Олена Тестова")));

    // Reading the key is recorded once, not on every call.
    let reads: i64 = sqlx::query_scalar("select count(*) from audit_log where action = 'secret.read'").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(reads, 1);
}

async fn until(what: &str, mut ok: impl AsyncFnMut() -> bool) {
    let began = Instant::now();
    while !ok().await {
        assert!(began.elapsed() < Duration::from_secs(20), "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn events_and_tasks_reach_the_module() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let p = package(HOSTILE, |_| {});
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
    let c = store::CreateStore {
        code: "a".into(),
        name: "a".into(),
        locale: "uk".into(),
        currency: "UAH".into(),
        timezone: "UTC".into(),
        country: None,
    };
    let id = t.app.execute(&owner, &c).await.unwrap();
    let stop = CancellationToken::new();
    let w = m.register(Worker::new(t.app.clone(), 4, Duration::from_secs(10)).first_pause(Duration::from_millis(20)));
    let run = tokio::spawn(w.run(stop.clone()));

    // The first event fails for a while, the next ones wait for it.
    ask(&m, "kv-set", "fail-events").await;
    for name in ["b", "c", "d"] {
        t.app.execute(&owner, &store::UpdateStore { id, name: Some(name.into()), ..Default::default() }).await.unwrap();
    }
    until("the first delivery fails", async || {
        sqlx::query_scalar::<_, i64>("select count(*) from event_delivery where attempts >= 2").fetch_one(&t.db.pool).await.unwrap() == 1
    })
    .await;
    assert!(ask(&m, "sql", "select count(*) from note").await.contains("Integer(0)"));
    ask(&m, "kv-delete", "fail-events").await;
    until("all events arrive", async || ask(&m, "sql", "select count(*) from note").await.contains("Integer(3)")).await;

    // Own tasks: by request and by schedule.
    assert_eq!(ask(&m, "enqueue", "later").await, "Ok(())");
    until("the task has run", async || ask(&m, "kv-get", "ran:later").await.contains("\\\"n\\\":1")).await;
    sqlx::query("update schedule set next_run_at = now() where module_id is not null").execute(&t.db.pool).await.unwrap();
    until("the schedule has fired", async || ask(&m, "kv-get", "ran:tick").await != "None").await;

    // A module may publish only under its own name.
    assert_eq!(ask(&m, "publish", "thing.done").await, "Ok(())");
    assert!(ask(&m, "publish", "Order Placed").await.starts_with("Err"));
    let kinds: Vec<String> = sqlx::query_scalar("select kind from event_outbox where aggregate_kind = 'module' order by id")
        .fetch_all(&t.db.pool)
        .await
        .unwrap();
    assert_eq!(kinds, ["module.installed", "evil.hostile/thing.done"]);

    // Another process notices the change by itself.
    let other = plain(&t).await;
    assert!(other.get("evil.hostile").is_some());
    m.disable(&owner, "evil.hostile").await.unwrap();
    other.refresh().await.unwrap();
    assert!(other.get("evil.hostile").is_none());
    stop.cancel();
    run.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn installing_needs_rights_and_happens_one_at_a_time() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let p = package(FLAT_RATE, |_| {});
    assert_eq!(code(m.install(&t.anyone(), p.clone(), trust(&p)).await), "unauthenticated");
    let (a, b) = tokio::join!(m.install(&owner, p.clone(), trust(&p)), m.install(&owner, p.clone(), trust(&p)));
    assert!(a.is_ok() != b.is_ok());
    // Without settings the module waits, with them it starts.
    let row = &m.list(&owner).await.unwrap()[0];
    assert_eq!(row.state, "installed");
    assert!(row.last_error.as_deref().unwrap().contains("not configured"));
    assert_eq!(code(m.enable(&owner, "acme.flat-rate").await), "not_ready");
    let example: Value = serde_json::from_str(include_str!("../../../modules/flat-rate/settings.example.json")).unwrap();
    m.put_settings(&owner, "acme.flat-rate", Place::default(), example.as_object().unwrap().clone(), None).await.unwrap();
    m.enable(&owner, "acme.flat-rate").await.unwrap();
    let rates = m.get("acme.flat-rate").unwrap().rates(&Who::system(), ctx(), cart(1)).await.0.unwrap();
    assert_eq!(rates[0].price.minor, 7000);
}

mod mock {
    use super::*;
    use axum::Json;
    use axum::extract::State;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    pub struct NovaPost {
        pub documents: Arc<Mutex<Vec<Value>>>,
        /// How many times to create a document and "lose" the answer.
        pub lose_replies: Arc<Mutex<u32>>,
    }
    impl NovaPost {
        pub async fn start(self) -> Upstream {
            async fn api(State(m): State<NovaPost>, body: bytes::Bytes) -> Json<Value> {
                let q: Value = serde_json::from_slice(&body).unwrap_or_default();
                match q["calledMethod"].as_str().unwrap_or_default() {
                    "save" => {
                        let doc = {
                            let mut docs = m.documents.lock().unwrap();
                            let n = docs.len() + 1;
                            let mut doc = q["methodProperties"].clone();
                            doc["IntDocNumber"] = json!(format!("2045000000000{n}"));
                            doc["Ref"] = json!(format!("doc-{n}"));
                            docs.push(doc.clone());
                            doc
                        };
                        let lose = std::mem::replace(&mut *m.lose_replies.lock().unwrap(), 0) > 0;
                        if lose {
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                        Json(json!({ "success": true, "data": [doc], "errors": [] }))
                    }
                    "getDocumentList" => Json(json!({ "success": true, "data": *m.documents.lock().unwrap(), "errors": [] })),
                    _ => Json(nova_post_reply(&body)),
                }
            }
            let app = axum::Router::new()
                .route("/api.novaposhta.ua/v2.0/json/", axum::routing::post(api))
                .route("/my.novaposhta.ua/{*rest}", axum::routing::get(|| async { "%PDF-1.4 test" }))
                .with_state(self);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Upstream::mock(base)
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_secrets_are_saved_together_or_not_at_all() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let p = package(NOVA_POST, |_| {});
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
    let id = m.list(&owner).await.unwrap()[0].id.clone();
    let values = nova_post_settings().as_object().unwrap().clone();
    let stale = m.put_settings(&owner, &id, Default::default(), values.clone(), Some(12345)).await;
    assert_eq!(code(stale), "stale");
    let secrets = async || {
        sqlx::query_scalar::<_, i64>("select count(*) from secret where namespace like 'module.%'").fetch_one(&t.db.pool).await.unwrap()
    };
    assert_eq!(secrets().await, 0);
    m.put_settings(&owner, &id, Default::default(), values, Some(0)).await.unwrap();
    assert_eq!(secrets().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_of_a_store_return_to_the_common_ones() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    let schema = |more: &str| {
        format!(
            r#"{{ "type": "object", "additionalProperties": false, "required": ["currency", "token"],
                 "properties": {{ "currency": {{ "type": "string", "pattern": "^[A-Z]{{3}}$" }}, "token": {{ "type": "string", "minLength": 3, "x-secret": true }}{more} }} }}"#
        )
    };
    let pack = |v: &str, more: &str| {
        package(FLAT_RATE, |f| {
            edit(f, "module.toml", "version = \"0.1.0\"", &format!("version = \"{v}\""));
            f.insert("settings.schema.json".into(), schema(more).into_bytes());
        })
    };
    let p = pack("5.0.0", r#", "old": { "type": "integer" }"#);
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
    let id = "acme.flat-rate";
    let store: uuid::Uuid = sqlx::query_scalar(
        "insert into store (id, code, name, default_locale, default_currency) values (gen_random_uuid(), 'a', 'A', 'uk', 'UAH') returning id",
    )
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    let common = Place::default();
    let own = Place { store: Some(store), vendor: None };
    let put = async |place, v: serde_json::Value| m.put_settings(&owner, id, place, v.as_object().unwrap().clone(), None).await;
    let field = |r: Result<()>| match r.unwrap_err() {
        AppError::Invalid { code, field, .. } => (code, field.unwrap()),
        e => panic!("{e}"),
    };

    // A required secret is as good as any other required field, and its rules are checked too.
    assert_eq!(field(put(common, json!({ "currency": "UAH", "old": 1 })).await), ("required", "token".to_string()));
    assert_eq!(field(put(common, json!({ "currency": "UAH", "token": "x" })).await), ("bad_value", "token".to_string()));
    put(common, json!({ "currency": "UAH", "old": 1, "token": "secret" })).await.unwrap();
    put(common, json!({ "currency": "USD" })).await.unwrap();

    put(own, json!({ "currency": "EUR" })).await.unwrap();
    put(own, json!({ "currency": null })).await.unwrap();
    let ns = format!("module.{id}");
    assert_eq!(rc_app::settings::effective(&t.db.pool, &ns, own).await.unwrap()["currency"], "USD");
    assert_eq!(
        field(put(common, json!({ "currency": null })).await),
        ("required", "currency".to_string()),
        "there is nothing to return to"
    );

    // The next version knows nothing about `old`: that must not block saving, and the value can be removed.
    let p = pack("6.0.0", "");
    m.install(&owner, p.clone(), trust(&p)).await.unwrap();
    put(common, json!({ "currency": "PLN" })).await.unwrap();
    assert_eq!(field(put(common, json!({ "old": 2 })).await), ("unknown_setting", "old".to_string()));
    put(common, json!({ "old": null })).await.unwrap();
    assert!(rc_app::settings::effective(&t.db.pool, &ns, common).await.unwrap().get("old").is_none());
}

#[test]
fn secret_inside_a_group_is_refused() {
    let with = |schema: serde_json::Value| {
        let mut f = files(FLAT_RATE);
        f.insert("settings.schema.json".into(), schema.to_string().into_bytes());
        rc_modules::pack(&f, None).map(|b| Package::open(&b).map(|_| ()))
    };
    let secret = json!({ "type": "string", "x-secret": true });
    let group = json!({ "type": "object", "properties": { "api": { "type": "object", "properties": { "key": secret } } } });
    let number = json!({ "type": "object", "properties": { "key": { "type": "integer", "x-secret": true } } });
    for bad in [group, number] {
        let said = match with(bad.clone()) {
            Ok(r) => r.unwrap_err(),
            Err(e) => e,
        };
        assert!(said.contains("top level only"), "{bad}: {said}");
    }
    with(json!({ "type": "object", "properties": { "key": secret } })).unwrap().unwrap();
}
