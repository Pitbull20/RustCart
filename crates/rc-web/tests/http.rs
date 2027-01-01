//! The API as a browser and an integration see it.

#![allow(clippy::unwrap_used)]

mod site;

use axum::body::Body;
use axum::http::{Request, header};
use rc_app::settings;
use rc_app::testing::PASSWORD;
use rc_modules::testing::{FLAT_RATE, package};
use serde_json::{Value, json};
use site::{ORIGIN, Reply, Site};

#[tokio::test(flavor = "multi_thread")]
async fn session_cookie_and_forged_requests() {
    let s = Site::new().await;
    let me = s.owner().await;
    let r = s.call("", "POST", "/auth/sign-in", json!({ "email": "o@example.com", "password": PASSWORD })).await;
    let c = r.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(
        c.starts_with("__Host-rustcart=")
            && ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"].iter().all(|p| c.contains(p))
            && !c.contains("Domain"),
        "{c}"
    );
    assert_eq!(s.call(&me, "GET", "/auth/me", Value::Null).await.json()["state"], "signed_in");

    // Another site makes the browser send our cookie: with its own origin or with none.
    for origin in [Some("https://evil.example"), Some("null"), None] {
        let mut b = Request::builder().method("POST").uri("/api/admin/v1/auth/sign-out").header(header::COOKIE, &me);
        if let Some(o) = origin {
            b = b.header(header::ORIGIN, o);
        }
        let r = s.send(b.body(Body::empty()).unwrap()).await;
        assert_eq!((r.status.as_u16(), r.code().as_str()), (403, "bad_origin"), "{origin:?}");
    }
    assert_eq!(s.call(&me, "POST", "/auth/sign-out", Value::Null).await.status, 204);
    assert_eq!(s.call(&me, "GET", "/auth/me", Value::Null).await.json()["state"], "anonymous");
    assert_eq!(s.call(&me, "GET", "/staff", Value::Null).await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_are_uniform() {
    let s = Site::new().await;
    let me = s.owner().await;
    let r = s
        .call(&me, "POST", "/stores", json!({ "code": "Bad Code", "name": "x", "locale": "uk", "currency": "UAH", "timezone": "UTC" }))
        .await;
    assert_eq!((r.status.as_u16(), r.headers[header::CONTENT_TYPE].to_str().unwrap()), (422, "application/problem+json"));
    assert_eq!((r.code().as_str(), r.json()["field"].as_str()), ("bad_store_code", Some("code")));
    // Unknown fields and parameters are mistakes, not something to ignore.
    let r = s.call(&me, "POST", "/roles", json!({ "name": "x", "permissions": [], "colour": "red" })).await;
    assert!(r.status == 422 && r.json()["detail"].as_str().unwrap().contains("colour"), "{:?}", r.json());
    assert_eq!(s.call(&me, "GET", "/audit?befor=1", Value::Null).await.status, 400);
    assert_eq!(s.call(&me, "PATCH", "/stores/not-an-id", json!({})).await.status, 404);
    assert_eq!(s.call(&me, "GET", "/nothing", Value::Null).await.code(), "not_found");
    // Every answer can be found in the log.
    assert!(s.call(&me, "GET", "/staff", Value::Null).await.headers.contains_key("x-request-id"));
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_passwords_are_limited() {
    let s = Site::new().await;
    s.owner().await;
    let wrong = json!({ "email": "o@example.com", "password": "nope" });
    for _ in 0..5 {
        assert_eq!(s.call("", "POST", "/auth/sign-in", wrong.clone()).await.code(), "bad_credentials");
    }
    let r = s.call("", "POST", "/auth/sign-in", wrong).await;
    assert_eq!(r.status, 429);
    assert!(r.headers.contains_key(header::RETRY_AFTER));
}

fn form(fields: &[(&str, &[u8])]) -> (String, Vec<u8>) {
    let mut b = Vec::new();
    for (name, data) in fields {
        let file = if *name == "file" { "; filename=\"x.bin\"" } else { "" };
        b.extend_from_slice(format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\n\r\n").as_bytes());
        b.extend_from_slice(data);
        b.extend_from_slice(b"\r\n");
    }
    b.extend_from_slice(b"--B--\r\n");
    ("multipart/form-data; boundary=B".into(), b)
}
async fn upload(s: &Site, me: &str, path: &str, fields: &[(&str, &[u8])]) -> Reply {
    let (kind, body) = form(fields);
    let r = Request::builder()
        .method("POST")
        .uri(format!("/api/admin/v1{path}"))
        .header(header::COOKIE, me)
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, kind);
    s.send(r.body(Body::from(body)).unwrap()).await
}

#[tokio::test(flavor = "multi_thread")]
async fn module_is_installed_through_the_api() {
    let s = Site::new().await;
    let me = s.owner().await;
    let p = package(FLAT_RATE, |_| {});
    let r = upload(&s, &me, "/modules/inspect", &[("file", &p)]).await;
    assert_eq!((r.status.as_u16(), r.json()["signed"].as_bool()), (200, Some(false)));
    assert_eq!(upload(&s, &me, "/modules", &[("file", &p)]).await.code(), "unsigned");
    let r = upload(&s, &me, "/modules", &[("file", &p), ("allow_unsigned", b"true")]).await;
    assert_eq!((r.status.as_u16(), r.json()["state"].as_str()), (200, Some("installed")), "{:?}", r.json());
    let example: Value = serde_json::from_str(include_str!("../../../modules/flat-rate/settings.example.json")).unwrap();
    let path = "/modules/acme.flat-rate";
    // The settings of a module cannot be saved around its schema.
    assert_eq!(s.call(&me, "PUT", "/settings/module.acme.flat-rate", json!({ "values": { "zones": 5 } })).await.status, 404);
    let r = s
        .call(&me, "PUT", &format!("{path}/settings"), json!({ "values": { "currency": "UAH", "zones": [{ "countries": ["Ukraine"] }] } }))
        .await;
    assert_eq!((r.status.as_u16(), r.code().as_str()), (422, "required"));
    assert_eq!(s.call(&me, "PUT", &format!("{path}/settings"), json!({ "values": example })).await.status, 204);
    assert_eq!(s.call(&me, "POST", &format!("{path}/state"), json!({ "action": "enable" })).await.status, 204);
    assert_eq!(s.call(&me, "GET", "/modules", Value::Null).await.json()[0]["state"], "active");
    // Dangerous actions ask for the password after a while.
    s.t.clock.advance(jiff::SignedDuration::from_mins(20));
    assert_eq!(s.call(&me, "POST", &format!("{path}/state"), json!({ "action": "uninstall" })).await.code(), "confirm_required");
    assert_eq!(s.call(&me, "POST", "/auth/confirm", json!({ "password": PASSWORD })).await.status, 204);
    assert_eq!(s.call(&me, "POST", &format!("{path}/state"), json!({ "action": "uninstall" })).await.status, 204);
}

/// Twenty strangers with 64 MB each once took more than a gigabyte of memory.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_refused_before_they_are_read() {
    let s = Site::new().await;
    for path in ["/media", "/modules", "/modules/inspect", "/imports"] {
        // The body never ends: whoever tries to read it waits forever.
        let start = futures::stream::iter([Ok::<_, std::io::Error>(
            "--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"f\"\r\n\r\n",
        )]);
        let body = Body::from_stream(futures::StreamExt::chain(start, futures::stream::pending()));
        let r = Request::builder()
            .method("POST")
            .uri(format!("/api/admin/v1{path}"))
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=B");
        let r = tokio::time::timeout(std::time::Duration::from_secs(5), s.send(r.body(body).unwrap())).await;
        assert_eq!(r.expect("answered without reading").status, 401, "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_keys() {
    let s = Site::new().await;
    let me = s.owner().await;
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    let id = upload(&s, &me, "/media", &[("file", png), ("private", b"true")]).await.json()["id"].as_str().unwrap().to_string();
    let get = async |path: &str| s.send(Request::builder().uri(path).body(Body::empty()).unwrap()).await;
    assert_eq!(get(&format!("/files/{id}")).await.status, 404);
    let nothing = "/media/01890a5d-ac96-774b-bcce-b302099a8057/link";
    assert_eq!(s.call(&me, "POST", nothing, Value::Null).await.status, 404);
    let link = s.call(&me, "POST", &format!("/media/{id}/link"), Value::Null).await.json()["url"].as_str().unwrap().to_string();
    let r = get(&link).await;
    assert_eq!((r.status.as_u16(), &r.body[..], r.headers[header::CONTENT_TYPE].to_str().unwrap()), (200, &png[..], "image/png"));
    assert!(r.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("sandbox"));

    let r = s
        .call(&me, "POST", "/api-clients", json!({ "name": "ERP", "permissions": ["media.read"], "store_id": null, "expires_at": null }))
        .await;
    let key = r.json()["key"].as_str().unwrap().to_string();
    let with_key = async |method: &str, path: &str, key: &str| {
        let r =
            Request::builder().method(method).uri(format!("/api/admin/v1{path}")).header(header::AUTHORIZATION, format!("Bearer {key}"));
        s.send(r.body(Body::empty()).unwrap()).await.status.as_u16()
    };
    assert_eq!(with_key("GET", "/media", &key).await, 200);
    assert_eq!(with_key("DELETE", &format!("/media/{id}"), &key).await, 403);
    assert_eq!(with_key("GET", "/media", "rck_wrong_key").await, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn description_matches_the_router() {
    let s = Site::new().await;
    let r = s.send(Request::builder().uri("/api/admin/v1/openapi.json").body(Body::empty()).unwrap()).await;
    let doc = r.json();
    assert!(doc["openapi"].as_str().unwrap().starts_with("3.1"));
    let paths = doc["paths"].as_object().unwrap();
    assert!(paths.len() > 30);
    // Without a session every described address refuses, except those that exist for signing in.
    let open = ["/auth/sign-in", "/auth/sign-out", "/auth/me", "/auth/link", "/auth/link/use", "/auth/code"];
    for (path, methods) in paths {
        for method in methods.as_object().unwrap().keys() {
            let short = path.trim_start_matches("/api/admin/v1");
            if open.contains(&short) {
                continue;
            }
            let uri = short
                .replace("{id}", "01890a5d-ac96-774b-bcce-b302099a8057")
                .replace("{namespace}", "core.backup")
                .replace("{key}", "k")
                .replace("{source}", "s")
                .replace("{store}", "01890a5d-ac96-774b-bcce-b302099a8057")
                .replace("{slot}", "header")
                .replace("{code}", "default")
                .replace("{kind}", "home")
                .replace("{locale}", "uk");
            let uri = if short == "/themes/{code}/file" { uri + "?path=theme.toml" } else { uri };
            let body = match short {
                "/auth/confirm" => json!({ "password": "x" }),
                "/auth/password" => json!({ "old": "x", "new": "0123456789" }),
                "/auth/totp" if method == "put" => json!({ "offer": "x", "code": "1" }),
                "/staff" if method == "post" => json!({ "email": "a@b.cd", "name": "x", "grants": [] }),
                "/staff/{id}" | "/stores/{id}" => json!({}),
                "/staff/{id}/reset-access" => json!({ "drop_mfa": false }),
                "/roles" | "/roles/{id}" if method != "get" && method != "delete" => json!({ "name": "x", "permissions": [] }),
                "/api-clients" if method == "post" => json!({ "name": "x", "permissions": [] }),
                "/stores" if method == "post" => json!({ "code": "x", "name": "x", "locale": "uk", "currency": "UAH", "timezone": "UTC" }),
                "/settings/{namespace}" | "/modules/{id}/settings" if method == "put" => json!({ "values": {} }),
                "/system/failed" => json!({ "id": "x", "retry": true }),
                "/modules/{id}/state" => json!({ "action": "enable" }),
                "/modules/{id}/erase" => json!({ "confirm": "x" }),
                "/categories/{id}/move" => json!({ "parent_id": null, "before": null }),
                "/categories" | "/categories/{id}" | "/brands/{id}" | "/products/{id}" if method == "post" || method == "patch" => {
                    json!({ "changes": {} })
                }
                "/brands" | "/brands/{id}" | "/options" | "/options/{id}" | "/attributes" | "/attributes/{id}" | "/products"
                    if ["post", "put", "patch"].contains(&method.as_str()) =>
                {
                    json!({})
                }
                "/pages" if method == "post" => json!({}),
                "/pages/{id}" if method == "patch" => json!({ "changes": {} }),
                "/stores/{store}/menus/{slot}" | "/stores/{store}/layouts/{kind}" if method == "put" => json!({}),
                "/stores/{store}/layouts/{kind}/publish" | "/stores/{store}/layouts/{kind}/revert" => json!({}),
                "/stores/{store}/theme" if method == "put" => json!({ "theme": "default" }),
                "/stores/{store}/theme/{code}/settings" => json!({ "values": {} }),
                "/themes/{code}/files" if method == "patch" => json!({ "changes": {} }),
                "/themes/{code}/publish" => json!({ "version": 0 }),
                "/themes/{code}/revert" => json!({}),
                "/stores/{store}/words/{locale}" if method == "patch" => json!({ "words": { "nema": "x" } }),
                "/options/{id}/values" | "/attributes/{id}/choices" => json!({ "label": "x" }),
                "/variants/{id}/stock" if method == "put" => json!({}),
                "/promotions" if method == "post" => json!({}),
                "/promotions/{id}" if method == "put" => json!({ "promotion": {} }),
                "/promotions/{id}/codes" if method == "post" => json!({ "count": 1 }),
                "/orders/{id}/pay" | "/orders/{id}/ship" | "/orders/{id}/cancel" | "/orders/{id}/notes" => json!({}),
                "/orders/{id}/refund" | "/orders/{id}/capture" => json!({}),
                "/orders/{id}/settle-operation" => json!({ "transaction": "00000000-0000-0000-0000-000000000000", "done": true }),
                "/stores/{id}/selling" if method == "put" => json!({ "selling": rc_app::selling::SellingInput::empty() }),
                "/mail" if method == "put" => json!({ "mail": {} }),
                "/mail/test" => json!({ "store": "00000000-0000-0000-0000-000000000000", "to": "a@example.com" }),
                "/taxes/prices" => json!({ "currency": "UAH", "include_tax": true }),
                "/taxes/classes" | "/taxes/classes/{id}" if method != "delete" => json!({ "name": "x" }),
                "/taxes/rates" | "/taxes/rates/{id}" if method != "delete" => {
                    json!({ "name": "x", "country": "UA", "percent": "1", "classes": [] })
                }
                "/product-bulk" => json!({ "ids": [], "action": { "do": "delete" } }),
                _ => Value::Null,
            };
            let r = if ["/media", "/modules", "/modules/inspect", "/imports"].contains(&short) && method == "post" {
                upload(&s, "", short, &[("file", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")]).await
            } else {
                s.call("", &method.to_uppercase(), &uri, body).await
            };
            assert_eq!(r.status, 401, "{method} {short}: {}", String::from_utf8_lossy(&r.body));
        }
    }
    let _ = settings::Place::default();
}

#[tokio::test(flavor = "multi_thread")]
async fn catalogue_through_the_api() {
    let s = Site::new().await;
    let me = s.owner().await;
    assert_eq!(s.call(&me, "GET", "/catalog", Value::Null).await.code(), "no_store");
    let store = json!({ "code": "main", "name": "M", "locale": "uk", "currency": "UAH", "timezone": "UTC" });
    let store = s.call(&me, "POST", "/stores", store).await.json()["id"].as_str().unwrap().to_string();
    assert_eq!(s.call(&me, "PATCH", &format!("/stores/{store}"), json!({ "locales": ["en"] })).await.code(), "default_is_needed");
    assert_eq!(
        s.call(&me, "PATCH", &format!("/stores/{store}"), json!({ "locales": ["uk", "en"], "currencies": ["UAH", "EUR"] })).await.status,
        204
    );
    let meta = s.call(&me, "GET", "/catalog", Value::Null).await.json();
    assert_eq!(
        (&meta["languages"], &meta["currencies"][0]["code"], meta["currencies"].as_array().unwrap().len()),
        (&json!(["uk", "en"]), &json!("UAH"), 2)
    );

    let mut picture = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(800, 400, image::Rgb([9, 99, 9])).write_to(&mut picture, image::ImageFormat::Jpeg).unwrap();
    let picture = upload(&s, &me, "/media", &[("file", picture.get_ref())]).await.json()["id"].as_str().unwrap().to_string();
    assert_eq!(s.call(&me, "GET", "/media", Value::Null).await.json()[0]["width"], 800);
    let get = async |path: String| s.send(Request::builder().uri(path).body(Body::empty()).unwrap()).await;
    for _ in 0..2 {
        let small = get(format!("/files/{picture}?w=160")).await;
        assert_eq!((small.status.as_u16(), image::load_from_memory(&small.body).unwrap().width()), (200, 160));
    }
    assert_eq!(get(format!("/files/{picture}?w=161")).await.status, 422);

    let body = json!({ "translations": { "uk": { "name": "Чашка" } }, "media": [picture], "variants": [{ "sku": "CUP", "prices": { "UAH": { "amount": "99.90" } } }] });
    let id = s.call(&me, "POST", "/products", body).await.json()["id"].as_str().unwrap().to_string();
    let p = s.call(&me, "GET", &format!("/products/{id}"), Value::Null).await.json();
    assert_eq!((&p["version"], &p["variants"][0]["prices"]["UAH"]["amount"]), (&json!(1), &json!("99.9")));
    let save = async |version: i32, changes: Value| {
        s.call(&me, "PATCH", &format!("/products/{id}"), json!({ "version": version, "changes": changes })).await
    };
    assert_eq!(save(1, json!({ "status": "active", "brand_id": null })).await.status, 204);
    assert_eq!(save(1, json!({ "status": "draft" })).await.code(), "stale");
    let r = save(2, json!({ "variants": [{ "id": p["variants"][0]["id"], "sku": "CUP", "prices": { "UAH": { "amount": "-1" } } }] })).await;
    assert_eq!((r.status.as_u16(), r.json()["field"].as_str()), (422, Some("variants.0.prices.UAH.amount")));
    let list = s.call(&me, "GET", "/products?q=cup&sort=name&limit=10", Value::Null).await.json();
    assert_eq!((&list["total"], &list["items"][0]["media_id"]), (&json!(1), &json!(picture)));
    assert_eq!(s.call(&me, "GET", "/products?colour=red", Value::Null).await.status, 400);
    let size = json!({ "label": { "uk": "Розмір" }, "values": [{ "label": { "uk": "S" } }] });
    let size = s.call(&me, "POST", "/options", size).await.json()["id"].as_str().unwrap().to_string();
    let value = s.call(&me, "POST", &format!("/options/{size}/values"), json!({ "label": "M" })).await.json();
    let again = s.call(&me, "POST", &format!("/options/{size}/values"), json!({ "label": "m" })).await.json();
    assert_eq!((&value["label"]["uk"], &value["id"]), (&json!("M"), &again["id"]));
    assert_eq!(s.call(&me, "GET", &format!("/product-ids?uses={size}"), Value::Null).await.json(), json!([]));
    // Forms are written after the description, so it has to say what may be null.
    let api = serde_json::to_value(rc_web::openapi()).unwrap();
    let entry = &api["components"]["schemas"]["ProductChanges"]["properties"]["translations"]["additionalProperties"]["oneOf"];
    assert_eq!((&entry[0]["type"], &entry[1]["$ref"]), (&json!("null"), &json!("#/components/schemas/ProductText")));
    assert_eq!(s.call(&me, "GET", "/product-ids", Value::Null).await.json(), json!([id]));

    let file = s.call(&me, "GET", "/product-export?semicolon=true", Value::Null).await;
    assert!(file.headers[header::CONTENT_DISPOSITION].to_str().unwrap().ends_with(".csv\""));
    let import = upload(&s, &me, "/imports", &[("file", &file.body)]).await.json()["id"].as_str().unwrap().to_string();
    let seen = s.call(&me, "GET", &format!("/imports/{import}"), Value::Null).await.json();
    assert_eq!((&seen["state"], &seen["total"], &seen["existing"], &seen["failed"]), (&json!("ready"), &json!(1), &json!(1), &json!(0)));
    assert_eq!(s.call(&me, "GET", &format!("/imports/{import}/rows"), Value::Null).await.json()[0]["data"]["name:uk"], "Чашка");
    assert_eq!(s.call(&me, "POST", &format!("/imports/{import}/start"), Value::Null).await.status, 204);
    assert_eq!(s.call(&me, "POST", &format!("/imports/{import}/cancel"), Value::Null).await.status, 204);
}
