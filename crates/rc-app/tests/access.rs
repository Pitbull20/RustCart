#![allow(clippy::unwrap_used)]
use jiff::SignedDuration;
use rc_app::access::{Actor, Mfa};
use rc_app::staff::*;
use rc_app::testing::{PASSWORD, TestApp};
use rc_app::*;
use uuid::Uuid;

async fn invite(t: &TestApp, by: &Who, email: &str, grants: Vec<RoleGrant>) -> Who {
    let (_, link) = t.app.execute(by, &InviteStaff { email: email.into(), name: email.into(), grants }).await.unwrap();
    let s = auth::use_link(&t.app, &t.anyone(), &link, PASSWORD.into(), None, None).await.unwrap();
    t.who(&s.token).await
}
async fn role(t: &TestApp, by: &Who, name: &str, permissions: &[&str]) -> RoleGrant {
    let c = SaveRole { id: None, name: name.into(), permissions: permissions.iter().map(|s| s.to_string()).collect() };
    RoleGrant { role_id: t.app.execute(by, &c).await.unwrap(), store_id: None, vendor_id: None }
}
fn code<T>(r: Result<T>) -> &'static str {
    r.map(|_| ()).unwrap_err().code()
}

#[tokio::test]
async fn owner_is_created_once() {
    let t = TestApp::new().await;
    let link = auth::setup_token(&t.app).await.unwrap().unwrap();
    let who = || Some(("a@example.com".into(), "A".into()));
    let anyone = t.anyone();
    assert_eq!(code(auth::use_link(&t.app, &anyone, &link, "short".into(), who(), None).await), "weak_password");
    let (a, b) = tokio::join!(
        auth::use_link(&t.app, &anyone, &link, PASSWORD.into(), who(), None),
        auth::use_link(&t.app, &anyone, &link, PASSWORD.into(), Some(("b@example.com".into(), "B".into())), None)
    );
    assert!(a.is_ok() != b.is_ok(), "two parallel requests, one owner");
    assert!(auth::setup_token(&t.app).await.unwrap().is_none());
}

#[tokio::test]
async fn guessing_is_slowed_down_equally_for_everyone() {
    let t = TestApp::new().await;
    t.owner().await;
    for email in ["owner@example.com", "nobody@example.com"] {
        for i in 0..5 {
            assert_eq!(code(auth::sign_in(&t.app, &t.anyone(), email, format!("wrong-{i}"), None).await), "bad_credentials");
        }
        assert_eq!(code(auth::sign_in(&t.app, &t.anyone(), email, PASSWORD.into(), None).await), "too_many_attempts", "{email}");
    }
    // The owner can still sign in from another address, so nobody can lock them out from afar.
    let elsewhere = Who { ip: Some([198, 51, 100, 7].into()), ..t.anyone() };
    auth::sign_in(&t.app, &elsewhere, "Owner@Example.com ", PASSWORD.into(), None).await.unwrap();
    t.clock.advance(SignedDuration::from_secs(31));
    auth::sign_in(&t.app, &t.anyone(), "owner@example.com", PASSWORD.into(), None).await.unwrap();
    let failed: i64 =
        sqlx::query_scalar("select count(*) from audit_log where action = 'staff.sign_in_failed'").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(failed, 10);
}

#[tokio::test]
async fn second_factor_end_to_end() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let offer = auth::offer_totp(&t.app, &owner).await.unwrap();
    let secret = decode32(&offer.secret);
    let now = |t: &TestApp| rc_infra::totp::current(&secret, t.app.now().unix());
    let on = |code: String| auth::EnableTotp { offer: offer.offer.clone(), code };
    assert_eq!(code(t.app.execute(&owner, &on("000000".into())).await), "bad_code");
    let recovery = t.app.execute(&owner, &on(now(&t))).await.unwrap();
    assert_eq!(recovery.len(), 10);

    let s = auth::sign_in(&t.app, &t.anyone(), "owner@example.com", PASSWORD.into(), None).await.unwrap();
    assert!(s.needs_code);
    let half = t.who(&s.token).await;
    assert!(matches!(half.actor, Actor::Staff { mfa: Mfa::Pending, .. }));
    assert_eq!(code(t.app.query(&half, &ListStaff).await), "unauthenticated");
    assert_eq!(
        code(t.app.execute(&half, &auth::DisableTotp).await),
        "unauthenticated",
        "the password alone cannot remove the second factor"
    );
    // The code used for switching on does not work again.
    assert_eq!(code(auth::enter_code(&t.app, &half, &now(&t)).await), "bad_code");
    t.clock.advance(SignedDuration::from_secs(30));
    auth::enter_code(&t.app, &half, &now(&t)).await.unwrap();
    t.app.query(&t.who(&s.token).await, &ListStaff).await.unwrap();

    // A recovery code works once, even in parallel.
    let s = auth::sign_in(&t.app, &t.anyone(), "owner@example.com", PASSWORD.into(), None).await.unwrap();
    let half = t.who(&s.token).await;
    let (a, b) = tokio::join!(auth::enter_code(&t.app, &half, &recovery[0]), auth::enter_code(&t.app, &half, &recovery[0]));
    assert!(a.is_ok() != b.is_ok());
    // Guessing codes is limited too. The loser of the race above has or has not taken one attempt of the five:
    // success wipes the count, and it may come before or after.
    let mut guesses = 0;
    while code(auth::enter_code(&t.app, &half, "123456").await) == "bad_code" {
        guesses += 1;
    }
    assert!((4..=5).contains(&guesses), "{guesses} guesses");
    assert_eq!(code(auth::enter_code(&t.app, &half, "123456").await), "too_many_attempts");
}
fn decode32(s: &str) -> Vec<u8> {
    let (mut out, mut buf, mut bits) = (Vec::new(), 0u32, 0);
    for c in s.bytes() {
        let v = if c.is_ascii_digit() { c - b'2' + 26 } else { c - b'A' };
        buf = (buf << 5) | u32::from(v);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

#[tokio::test]
async fn strong_rights_demand_second_factor_and_fresh_password() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    sqlx::query("delete from setting").execute(&t.db.pool).await.unwrap();
    let new_role = SaveRole { id: None, name: "x".into(), permissions: vec!["media.read".into()] };
    assert_eq!(code(t.app.execute(&owner, &new_role).await), "mfa_setup_required", "on by default");
    sqlx::query("insert into setting (namespace, key, value) values ('core.security', 'mfa_required', 'false')")
        .execute(&t.db.pool)
        .await
        .unwrap();
    t.app.execute(&owner, &new_role).await.unwrap();
    t.clock.advance(SignedDuration::from_mins(16));
    assert_eq!(code(t.app.execute(&owner, &DeleteRole { id: Uuid::nil() }).await), "confirm_required");
    let s = auth::sign_in(&t.app, &t.anyone(), "owner@example.com", PASSWORD.into(), None).await.unwrap();
    t.clock.advance(SignedDuration::from_mins(16));
    let who = t.who(&s.token).await;
    assert_eq!(code(auth::confirm(&t.app, &who, "nope".into()).await), "bad_password");
    auth::confirm(&t.app, &who, PASSWORD.into()).await.unwrap();
    assert_eq!(code(t.app.execute(&t.who(&s.token).await, &DeleteRole { id: Uuid::nil() }).await), "not_found");
}

#[tokio::test]
async fn sessions_end() {
    let t = TestApp::new().await;
    t.owner().await;
    let sign = async || auth::sign_in(&t.app, &t.anyone(), "owner@example.com", PASSWORD.into(), None).await.unwrap().token;
    let (a, b) = (sign().await, sign().await);
    auth::change_password(&t.app, &t.who(&a).await, PASSWORD.into(), "another long one".into()).await.unwrap();
    assert!(auth::authenticate(&t.app, &a).await.is_ok(), "this device stays");
    assert!(auth::authenticate(&t.app, &b).await.is_err(), "the others do not");
    t.clock.advance(SignedDuration::from_hours(11));
    auth::authenticate(&t.app, &a).await.unwrap();
    t.clock.advance(SignedDuration::from_hours(11));
    auth::authenticate(&t.app, &a).await.unwrap();
    t.clock.advance(SignedDuration::from_hours(13));
    assert!(auth::authenticate(&t.app, &a).await.is_err(), "idle for too long");
}

#[tokio::test]
async fn nobody_climbs_higher_than_they_are() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let owner_id = owner.actor.staff_id().unwrap();
    let hr = role(&t, &owner, "HR", &["staff.read", "staff.write", "media.read"]).await;
    let media = role(&t, &owner, "Media", &["media.read"]).await;
    let modules = role(&t, &owner, "Modules", &["module.manage"]).await;
    let owner_role: Uuid = sqlx::query_scalar("select id from staff_role where name = 'Owner'").fetch_one(&t.db.pool).await.unwrap();
    let manager = invite(&t, &owner, "hr@example.com", vec![hr.clone()]).await;
    let me = manager.actor.staff_id().unwrap();

    invite(&t, &manager, "photo@example.com", vec![media]).await;
    let give = |id, g: RoleGrant| UpdateStaff { id, grants: Some(vec![g]), ..Default::default() };
    assert_eq!(code(t.app.execute(&manager, &give(me, modules)).await), "cannot_delegate");
    assert_eq!(code(t.app.execute(&manager, &give(me, RoleGrant { role_id: owner_role, ..hr.clone() })).await), "cannot_delegate");
    let wide = SaveRole { id: Some(hr.role_id), name: "HR".into(), permissions: vec!["*".into()] };
    assert_eq!(code(t.app.execute(&manager, &wide).await), "cannot_delegate");
    // Taking over the owner's account would be the same as becoming the owner.
    assert_eq!(code(t.app.execute(&manager, &ResetAccess { id: owner_id, drop_mfa: true }).await), "outranks_you");
    assert_eq!(
        code(t.app.execute(&manager, &UpdateStaff { id: owner_id, disabled: Some(true), ..Default::default() }).await),
        "outranks_you"
    );
    // A key cannot be stronger than its creator either.
    let key = api_client::CreateApiClient { name: "k".into(), permissions: vec!["module.manage".into()], store_id: None, expires_at: None };
    assert_eq!(code(t.app.execute(&manager, &key).await), "denied");
}

#[tokio::test]
async fn somebody_always_stays_owner() {
    let t = TestApp::new().await;
    let a = t.owner().await;
    let id = a.actor.staff_id().unwrap();
    let off = |id| UpdateStaff { id, disabled: Some(true), ..Default::default() };
    assert_eq!(code(t.app.execute(&a, &off(id)).await), "last_owner");
    let owner_role: Uuid = sqlx::query_scalar("select id from staff_role where name = 'Owner'").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(code(t.app.execute(&a, &SaveRole { id: Some(owner_role), name: "Owner".into(), permissions: vec![] }).await), "last_owner");
    let b = invite(&t, &a, "b@example.com", vec![RoleGrant { role_id: owner_role, store_id: None, vendor_id: None }]).await;
    // Two owners remove each other at the same moment.
    let (off_a, off_b) = (off(id), off(b.actor.staff_id().unwrap()));
    let (x, y) = tokio::join!(t.app.execute(&a, &off_b), t.app.execute(&b, &off_a));
    assert!(x.is_ok() != y.is_ok());
}

#[tokio::test]
async fn store_manager_sees_one_store_and_disabled_sees_nothing() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let mut ids = Vec::new();
    for code in ["a", "b"] {
        let c = store::CreateStore {
            code: code.into(),
            name: code.into(),
            locale: "uk".into(),
            currency: "UAH".into(),
            timezone: "UTC".into(),
            country: None,
        };
        ids.push(t.app.execute(&owner, &c).await.unwrap());
    }
    let r = role(&t, &owner, "Manager", &["store.read", "store.write"]).await;
    let m = invite(&t, &owner, "m@example.com", vec![RoleGrant { store_id: Some(ids[0]), ..r }]).await;
    let seen: Vec<_> = t.app.query(&m, &store::ListStores).await.unwrap().iter().map(|s| s.id).collect();
    assert_eq!(seen, [ids[0]]);
    let rename = |id| store::UpdateStore { id, name: Some("x".into()), ..Default::default() };
    t.app.execute(&m, &rename(ids[0])).await.unwrap();
    assert_eq!(code(t.app.execute(&m, &rename(ids[1])).await), "denied");
    assert_eq!(code(t.app.query(&m, &audit::ListAudit { before: None, target: None, limit: 1 }).await), "denied");

    let s = auth::sign_in(&t.app, &t.anyone(), "m@example.com", PASSWORD.into(), None).await.unwrap();
    t.app.execute(&owner, &UpdateStaff { id: m.actor.staff_id().unwrap(), disabled: Some(true), ..Default::default() }).await.unwrap();
    assert!(auth::authenticate(&t.app, &s.token).await.is_err());
    assert_eq!(code(auth::sign_in(&t.app, &t.anyone(), "m@example.com", PASSWORD.into(), None).await), "bad_credentials");
}

#[tokio::test]
async fn api_keys() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let c = api_client::CreateApiClient {
        name: "ERP".into(),
        permissions: vec!["store.read".into(), "module.manage".into()],
        store_id: None,
        expires_at: None,
    };
    let (id, key) = t.app.execute(&owner, &c).await.unwrap();
    let who = Who { actor: api_client::authenticate(&t.app, &t.anyone(), &key).await.unwrap(), ..t.anyone() };
    t.app.query(&who, &store::ListStores).await.unwrap();
    assert_eq!(code(t.app.query(&who, &ListStaff).await), "denied");
    assert_eq!(
        code(t.app.authorize(&who, Permission::ModuleManage, Scope::All, true).await),
        "denied",
        "irreversible things need a person"
    );
    let mut wrong = key.clone();
    wrong.pop();
    assert!(api_client::authenticate(&t.app, &t.anyone(), &wrong).await.is_err());
    sqlx::query("update api_client set ip_allow = '{10.0.0.0/8}'").execute(&t.db.pool).await.unwrap();
    assert!(api_client::authenticate(&t.app, &t.anyone(), &key).await.is_err());
    sqlx::query("update api_client set ip_allow = '{192.0.2.0/24}'").execute(&t.db.pool).await.unwrap();
    assert!(api_client::authenticate(&t.app, &t.anyone(), &key).await.is_ok());
    t.app.execute(&owner, &api_client::RevokeApiClient { id }).await.unwrap();
    assert!(api_client::authenticate(&t.app, &t.anyone(), &key).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_volley_of_guesses_is_limited_too() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let volley: Vec<_> = (0..40)
        .map(|i| {
            let (app, who) = (t.app.clone(), t.anyone());
            tokio::spawn(async move { code(auth::sign_in(&app, &who, "owner@example.com", format!("wrong-{i}"), None).await) })
        })
        .collect();
    let mut checked = 0;
    for v in volley {
        checked += i32::from(v.await.unwrap() == "bad_credentials");
    }
    assert_eq!(checked, 5);

    sqlx::query("update staff_user set totp_secret = $1").bind(t.app.keys.seal_blob("x", b"x")).execute(&t.db.pool).await.unwrap();
    let volley: Vec<_> = (0..40)
        .map(|i| {
            let (app, who) = (t.app.clone(), owner.clone());
            tokio::spawn(async move { code(auth::enter_code(&app, &who, &format!("{i:06}")).await) })
        })
        .collect();
    let mut refused = 0;
    for v in volley {
        refused += i32::from(v.await.unwrap() == "too_many_attempts");
    }
    assert_eq!(refused, 35);
}

#[tokio::test]
async fn nobody_locks_the_owner_out_from_afar() {
    let t = TestApp::new().await;
    t.owner().await;
    let from = |ip: &str| Who { ip: Some(ip.parse().unwrap()), ..t.anyone() };
    let sign_in = async |ip: &str| auth::sign_in(&t.app, &from(ip), "owner@example.com", PASSWORD.into(), None).await;
    sign_in("2001:db8:1:1::7").await.unwrap();
    // Somebody has been guessing this account's password from all over the world, and from a neighbour's address.
    sqlx::query(
        "insert into auth_throttle (key, failures, blocked_until)
         select k, 500, now() + interval '1 hour' from unnest(array['sign-in-account:owner@example.com', 'sign-in-address:2001:db8:1:1::/64']) k
         on conflict (key) do update set failures = 500, blocked_until = excluded.blocked_until",
    )
    .execute(&t.db.pool)
    .await
    .unwrap();
    sign_in("2001:db8:1:1::8").await.unwrap();
    assert_eq!(code(sign_in("2001:db8:1:2::8").await), "too_many_attempts", "an unknown network waits");
}

#[tokio::test]
async fn an_old_link_does_not_open_new_rights() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let hr = role(&t, &owner, "HR", &["staff.read", "staff.write"]).await;
    let manager = invite(&t, &owner, "hr@example.com", vec![hr.clone()]).await;
    let weak = invite(&t, &owner, "weak@example.com", vec![]).await.actor.staff_id().unwrap();
    let link = t.app.execute(&manager, &ResetAccess { id: weak, drop_mfa: true }).await.unwrap();
    let owner_role: Uuid = sqlx::query_scalar("select id from staff_role where name = 'Owner'").fetch_one(&t.db.pool).await.unwrap();
    let all = Some(vec![RoleGrant { role_id: owner_role, store_id: None, vendor_id: None }]);
    t.app.execute(&owner, &UpdateStaff { id: weak, grants: all, ..Default::default() }).await.unwrap();
    let used = auth::use_link(&t.app, &t.anyone(), &link, "another password".into(), None, None).await;
    assert_eq!(code(used), "not_found", "the manager has kept a copy of the link");
    // A link made by somebody who may give such rights works.
    let link = t.app.execute(&owner, &ResetAccess { id: weak, drop_mfa: true }).await.unwrap();
    auth::use_link(&t.app, &t.anyone(), &link, "another password".into(), None, None).await.unwrap();
}

#[tokio::test]
async fn protection_is_not_switched_off_by_a_weak_right() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let weak = role(&t, &owner, "Settings", &["setting.read", "setting.write"]).await;
    let strong = role(&t, &owner, "System", &["system.manage"]).await;
    let (weak, strong) = (invite(&t, &owner, "a@example.com", vec![weak]).await, invite(&t, &owner, "b@example.com", vec![strong]).await);
    let off = settings::PutCoreSettings {
        namespace: "core.security".into(),
        values: serde_json::json!({ "mfa_required": false }).as_object().unwrap().clone(),
        expected_version: None,
    };
    assert_eq!(code(t.app.execute(&weak, &off).await), "denied");
    sqlx::query("delete from setting").execute(&t.db.pool).await.unwrap();
    assert_eq!(code(t.app.execute(&strong, &off).await), "mfa_setup_required");
}

#[tokio::test]
async fn keys_of_those_who_left_are_visible() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let r = role(&t, &owner, "Integrator", &["api_client.write", "media.read", "staff.read"]).await;
    let person = invite(&t, &owner, "gone@example.com", vec![r]).await;
    let key = api_client::CreateApiClient { name: "ERP".into(), permissions: vec!["media.read".into()], store_id: None, expires_at: None };
    t.app.execute(&person, &key).await.unwrap();
    let seen = async || t.app.query(&owner, &api_client::ListApiClients).await.unwrap().remove(0);
    let name = seen().await.created_by.unwrap();
    assert!(!name.is_empty() && !seen().await.creator_left);
    t.app.execute(&owner, &UpdateStaff { id: person.actor.staff_id().unwrap(), disabled: Some(true), ..Default::default() }).await.unwrap();
    assert!(seen().await.creator_left);
}
