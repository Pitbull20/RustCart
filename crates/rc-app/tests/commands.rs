#![allow(clippy::unwrap_used)]
use jiff::SignedDuration;
use rc_app::testing::TestApp;
use rc_app::*;
use serde_json::json;
use uuid::Uuid;

struct Move {
    from: Uuid,
    to: Uuid,
}
impl Command for Move {
    type Output = ();
    const NAME: &'static str = "test.move";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query("update store set name = name || '-' where id = $1").bind(self.from).execute(&mut *ctx.db).await?;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        sqlx::query("update store set name = name || '+' where id = $1").bind(self.to).execute(&mut *ctx.db).await?;
        Ok(())
    }
}
async fn store(t: &TestApp, code: &str) -> Uuid {
    let c = store::CreateStore {
        code: code.into(),
        name: code.into(),
        locale: "uk".into(),
        currency: "UAH".into(),
        timezone: "Europe/Kyiv".into(),
        country: None,
    };
    t.app.execute(&Who::system(), &c).await.unwrap()
}

#[tokio::test]
async fn deadlock_is_retried() {
    let t = TestApp::new().await;
    let (a, b) = (store(&t, "a").await, store(&t, "b").await);
    let who = Who::system();
    let (x, y) = (Move { from: a, to: b }, Move { from: b, to: a });
    let (r1, r2) = tokio::join!(t.app.execute(&who, &x), t.app.execute(&who, &y));
    r1.unwrap();
    r2.unwrap();
    let names: Vec<String> = sqlx::query_scalar("select name from store order by code").fetch_all(&t.db.pool).await.unwrap();
    assert!(names.iter().all(|n| n.len() == 3), "each store was changed exactly twice: {names:?}");
}

#[tokio::test]
async fn failed_command_leaves_no_trace() {
    let t = TestApp::new().await;
    store(&t, "a").await;
    let before: (i64, i64) =
        sqlx::query_as("select (select count(*) from audit_log), (select count(*) from event_outbox)").fetch_one(&t.db.pool).await.unwrap();
    let again = store::CreateStore {
        code: "a".into(),
        name: "x".into(),
        locale: "uk".into(),
        currency: "UAH".into(),
        timezone: "UTC".into(),
        country: None,
    };
    assert_eq!(t.app.execute(&Who::system(), &again).await.unwrap_err().code(), "code_taken");
    let after: (i64, i64) =
        sqlx::query_as("select (select count(*) from audit_log), (select count(*) from event_outbox)").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn change_audit_and_event_come_together() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let id = store(&t, "main").await;
    let c =
        store::UpdateStore {
            id, name: Some("Нова назва".into()), domains: Some(vec!["Shop.Example.com".into()]), ..Default::default()
        };
    t.app.execute(&owner, &c).await.unwrap();
    let seen = t.app.query(&owner, &store::ListStores).await.unwrap();
    assert_eq!((seen[0].name.as_str(), &seen[0].domains[..]), ("Нова назва", &["shop.example.com".to_string()][..]));
    let log =
        t.app.query(&owner, &audit::ListAudit { before: None, target: Some(("store".into(), id.to_string())), limit: 10 }).await.unwrap();
    assert_eq!((log[0].action.as_str(), log[0].actor_name.as_deref()), ("store.update", Some("Owner")));
    assert_eq!(log[0].diff.as_ref().unwrap()["name"], json!({ "from": "main", "to": "Нова назва" }));
    let events: Vec<(String, i64)> =
        sqlx::query_as("select kind, sequence from event_outbox order by id").fetch_all(&t.db.pool).await.unwrap();
    assert_eq!(events, [("store.created".to_string(), 1), ("store.updated".to_string(), 2)]);
}

#[tokio::test]
async fn settings_are_checked_versioned_and_inherited() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let id = store(&t, "main").await;
    let put = |ns: &str, store: Option<Uuid>, v: serde_json::Value, expected| settings::PutSettings {
        namespace: ns.into(),
        place: settings::Place { store, vendor: None },
        values: v.as_object().unwrap().clone(),
        expected_version: expected,
    };
    let core = |ns: &str, v: serde_json::Value| settings::PutCoreSettings {
        namespace: ns.into(),
        values: v.as_object().unwrap().clone(),
        expected_version: None,
    };
    for (ns, v, code) in [
        ("core.backup", json!({ "kep": 3 }), "unknown_setting"),
        ("core.backup", json!({ "keep": 0 }), "bad_value"),
        ("core.backup", json!({ "schedule": "every day" }), "bad_value"),
        ("nonsense", json!({ "a": 1 }), "unknown_setting"),
    ] {
        assert_eq!(t.app.execute(&owner, &core(ns, v)).await.unwrap_err().code(), code);
    }
    let bypass = put("core.security", None, json!({ "mfa_required": false }), None);
    assert_eq!(t.app.execute(&owner, &bypass).await.unwrap_err().code(), "unknown_setting", "protection is not an ordinary setting");
    let ns = "module.acme.x";
    t.app.execute(&owner, &put(ns, None, json!({ "a": 1, "b": 1 }), Some(0))).await.unwrap();
    t.app.execute(&owner, &put(ns, Some(id), json!({ "a": 2 }), Some(0))).await.unwrap();
    let place = settings::Place { store: Some(id), vendor: None };
    let v = t.app.query(&owner, &settings::GetSettings { namespace: ns.into(), place }).await.unwrap();
    assert_eq!(
        (v.effective.clone(), v.own.clone()),
        (json!({ "a": 2, "b": 1 }).as_object().unwrap().clone(), json!({ "a": 2 }).as_object().unwrap().clone())
    );
    // Two people save from the same page: the second one learns about it.
    let (x, y) = (put(ns, Some(id), json!({ "a": 3 }), Some(v.version)), put(ns, Some(id), json!({ "c": 4 }), Some(v.version)));
    let (r1, r2) = tokio::join!(t.app.execute(&owner, &x), t.app.execute(&owner, &y));
    assert_eq!([r1.is_ok(), r2.is_ok()].iter().filter(|x| **x).count(), 1);
    // One value is removed and another changed: a sum of counters would not notice.
    t.app.execute(&owner, &put(ns, Some(id), json!({ "a": 5, "z": 1 }), None)).await.unwrap();
    let before = t.app.query(&owner, &settings::GetSettings { namespace: ns.into(), place }).await.unwrap().version;
    t.app.execute(&owner, &put(ns, Some(id), json!({ "a": 6, "z": null }), None)).await.unwrap();
    assert_eq!(t.app.execute(&owner, &put(ns, Some(id), json!({ "a": 7 }), Some(before))).await.unwrap_err().code(), "stale");
    // Removing a value brings the inherited one back.
    t.app.execute(&owner, &put(ns, Some(id), json!({ "a": null }), None)).await.unwrap();
    assert_eq!(settings::effective(&t.db.pool, ns, place).await.unwrap()["a"], 1);
}

#[tokio::test]
async fn secrets_survive_key_rotation_and_never_show() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let place = settings::Place::default();
    let nothing = settings::PutSettings { namespace: "module.acme.x".into(), place, values: Default::default(), expected_version: None };
    let c = settings::PutSettingsWithSecrets { settings: nothing, secrets: vec![("token".into(), Some("s3cret".into()))] };
    t.app.execute(&owner, &c).await.unwrap();
    assert_eq!(secrets::read_secret(&t.db.pool, &t.app.keys, "module.acme.x", place, "token").await.unwrap().as_deref(), Some("s3cret"));
    let page = t.app.query(&owner, &settings::GetSettings { namespace: "module.acme.x".into(), place }).await.unwrap();
    assert_eq!(page.secrets, ["token"]);
    let everywhere: String = sqlx::query_scalar(
        "select coalesce(string_agg(a::text, ''), '') || (select string_agg(s::text, '') from secret s) from audit_log a",
    )
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    assert!(!everywhere.contains("s3cret"));
    // Moving the row to another module does not move the secret.
    sqlx::query("update secret set namespace = 'module.evil.y'").execute(&t.db.pool).await.unwrap();
    assert!(secrets::read_secret(&t.db.pool, &t.app.keys, "module.evil.y", place, "token").await.is_err());
}

#[tokio::test]
async fn uploads_are_judged_by_content() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let png = bytes::Bytes::from_static(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    for bad in [&b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>"[..], b"<html>", b"", b"MZ\x90\0"] {
        assert_eq!(media::upload(&t.app, &owner, "x.png", false, bytes::Bytes::from_static(bad)).await.unwrap_err().code(), "bad_type");
    }
    let id = media::upload(&t.app, &owner, "../../etc/фото.png", true, png.clone()).await.unwrap();
    assert_eq!(t.app.query(&owner, &media::ListMedia { before: None, limit: 10 }).await.unwrap()[0].original_name, "фото.png");
    // Private: only with a fresh signature.
    assert!(media::locate(&t.app, id, None).await.is_err());
    let (until, sig) = media::sign(&t.app, id, SignedDuration::from_mins(5));
    assert_eq!(t.app.files.get(&media::locate(&t.app, id, Some((until, &sig))).await.unwrap().key).await.unwrap(), png);
    assert!(media::locate(&t.app, id, Some((until + 1, &sig))).await.is_err());
    t.clock.advance(SignedDuration::from_mins(6));
    assert!(media::locate(&t.app, id, Some((until, &sig))).await.is_err());
}
