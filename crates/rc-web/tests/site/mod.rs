//! The whole web layer on a real database, without a network.

#![allow(dead_code)]

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use rc_app::auth;
use rc_app::order::payment::Till;
use rc_app::testing::{PASSWORD, TestApp};
use rc_modules::testing::plain;
use rc_web::{Options, Web};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

pub const ORIGIN: &str = "https://shop.example.com";

pub struct Site {
    pub t: TestApp,
    pub router: Router,
    pub modules: rc_modules::Modules,
}
pub struct Reply {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub body: Vec<u8>,
}
impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// Of what has just been created.
    pub fn id(&self) -> String {
        self.json()["id"].as_str().unwrap_or_else(|| panic!("{}", self.text())).into()
    }
    pub fn location(&self) -> &str {
        self.headers.get(header::LOCATION).map_or("", |l| l.to_str().unwrap())
    }
    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().into()
    }
}
impl Site {
    pub async fn new() -> Self {
        let t = TestApp::new().await;
        let modules = plain(&t).await;
        let config = Arc::new(Options { public_url: format!("{ORIGIN}/").parse().unwrap(), trusted_proxies: vec![], version: "0" });
        let till = Till::new(t.app.clone(), Arc::new(modules.clone()), &config.public_url);
        let router = rc_web::router(Web {
            app: t.app.clone(),
            till,
            modules: modules.clone(),
            config,
            themes: rc_theme::Themes::new(Some(t.dir().join("themes"))).unwrap(),
            wardrobe: Default::default(),
        });
        Site { t, router, modules }
    }
    pub async fn send(&self, r: Request<Body>) -> Reply {
        let r = self.router.clone().oneshot(r).await.unwrap();
        let (status, headers) = (r.status(), r.headers().clone());
        Reply { status, headers, body: r.into_body().collect().await.unwrap().to_bytes().to_vec() }
    }
    pub async fn call(&self, cookie: &str, method: &str, path: &str, body: Value) -> Reply {
        let mut b = Request::builder()
            .method(method)
            .uri(format!("/api/admin/v1{path}"))
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, ORIGIN);
        let body = if body.is_null() {
            Body::empty()
        } else {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        };
        self.send(b.body(body).unwrap()).await
    }
    /// Opens a page of the storefront.
    pub async fn get(&self, host: &str, path: &str, cookie: &str) -> Reply {
        let r = Request::builder().uri(path).header(header::HOST, host).header(header::COOKIE, cookie);
        self.send(r.body(Body::empty()).unwrap()).await
    }
    /// Sends a form of the storefront, as a browser does without scripts.
    pub async fn post(&self, origin: &str, path: &str, cookie: &str, form: &str) -> Reply {
        let host = origin.split_once("://").unwrap().1;
        let r = Request::builder()
            .method("POST")
            .uri(path)
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .header(header::COOKIE, cookie);
        self.send(r.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Body::from(form.to_string())).unwrap()).await
    }
    /// Goes through the setup link like a real owner.
    pub async fn owner(&self) -> String {
        let token = auth::setup_token(&self.t.app).await.unwrap().unwrap();
        assert_eq!(self.call("", "POST", "/auth/link", json!({ "token": token })).await.json()["kind"], "setup");
        let r = self
            .call("", "POST", "/auth/link/use", json!({ "token": token, "password": PASSWORD, "email": "o@example.com", "name": "O" }))
            .await;
        assert_eq!(r.status, 200);
        sqlx::query("insert into setting (namespace, key, value) values ('core.security', 'mfa_required', 'false')")
            .execute(&self.t.db.pool)
            .await
            .unwrap();
        cookie(&r)
    }
}
pub fn cookie(r: &Reply) -> String {
    r.headers[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().into()
}
