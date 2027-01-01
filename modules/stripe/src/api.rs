//! Requests to Stripe, and what its refusals mean.

use rustcart_sdk::http_client::{self, Request};
use rustcart_sdk::serde::Deserialize;
use rustcart_sdk::serde::de::DeserializeOwned;
use rustcart_sdk::serde_json::Value;
use rustcart_sdk::{ModuleError, Result, serde_json, settings};

const API: &str = "https://api.stripe.com/v1";
/// The owner may choose any version in the Dashboard; answers to us look the same until this line is changed.
const VERSION: &str = "2026-12-16.endive";
/// The host gives ten seconds to find out what has become of a payment, and that takes up to three questions.
const ASKING: u32 = 3_000;
/// Money moves in the meantime, and it is better to hear the answer than to guess.
pub const MOVING: u32 = 15_000;

/// Why Stripe has not done what it was asked for.
pub enum No {
    /// It will say the same again.
    Refused(String),
    /// Something else has been asked with this idempotency key before.
    KeyTaken,
    /// The owner has not given the key this right.
    Forbidden(String),
    /// It may have been done, or may be done next time.
    Other(ModuleError),
}
impl From<No> for ModuleError {
    fn from(no: No) -> Self {
        match no {
            No::Refused(why) => ModuleError::Rejected(why),
            No::KeyTaken => ModuleError::Temporary("Stripe has been asked for something else with the same key".into()),
            No::Forbidden(why) => ModuleError::NotConfigured(format!("Stripe does not let us in: {why}")),
            No::Other(e) => e,
        }
    }
}

#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Refusal {
    error: Explained,
}
#[derive(Deserialize, Default)]
#[serde(crate = "rustcart_sdk::serde", default)]
struct Explained {
    r#type: String,
    message: String,
}
/// Anything that comes in pages.
#[derive(Deserialize)]
#[serde(crate = "rustcart_sdk::serde")]
struct Page<T> {
    data: Vec<T>,
    #[serde(default)]
    has_more: bool,
}
pub trait Named {
    fn id(&self) -> &str;
}

pub struct Api {
    key: String,
}
impl Api {
    /// With the key of this store.
    pub fn of(store: &str) -> Result<Self> {
        let unset = |why: &str| Err(ModuleError::NotConfigured(why.into()));
        match settings::secret(store, None, "secret_key") {
            Some(key) if key.starts_with("sk_") || key.starts_with("rk_") => Ok(Api { key }),
            Some(key) if !key.is_empty() => unset("the secret key of Stripe begins with sk_ or rk_; this is another one"),
            _ => unset("the secret key of Stripe is not set"),
        }
    }
    /// No real money moves with this key.
    pub fn test(&self) -> bool {
        self.key.starts_with("sk_test_") || self.key.starts_with("rk_test_")
    }

    /// The owner has chosen what this key may do.
    pub fn restricted(&self) -> bool {
        self.key.starts_with("rk_")
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> std::result::Result<T, No> {
        self.send("GET", &format!("{API}{path}?{}", form(query)), vec![], None, ASKING)
    }
    /// Whether the key may see such things at all.
    pub fn may_see(&self, path: &str, timeout_ms: u32) -> std::result::Result<(), No> {
        self.send::<Value>("GET", &format!("{API}{path}?limit=1"), vec![], None, timeout_ms).map(|_| ())
    }
    /// `once` is the key that makes a repeated request harmless. It is not for closing a page or letting a hold go: nobody does
    /// either of them twice, and Stripe would remember a refusal that is not true any more.
    pub fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        once: Option<&str>,
        ms: u32,
    ) -> std::result::Result<T, No> {
        let mut headers = vec![("content-type".to_string(), "application/x-www-form-urlencoded".to_string())];
        headers.extend(once.map(|key| ("idempotency-key".into(), key.into())));
        self.send("POST", &format!("{API}{path}"), headers, Some(form(params).into_bytes()), ms)
    }
    /// Everything that belongs to a payment, page after page.
    pub fn all<T: DeserializeOwned + Named>(&self, path: &str, intent: &str) -> std::result::Result<Vec<T>, No> {
        let mut out: Vec<T> = vec![];
        loop {
            let after = out.last().map(|x| x.id().to_string());
            let mut query = vec![("payment_intent", intent), ("limit", "100")];
            query.extend(after.as_deref().map(|id| ("starting_after", id)));
            let page: Page<T> = self.get(path, &query)?;
            let end = !page.has_more || page.data.is_empty();
            out.extend(page.data);
            if end {
                return Ok(out);
            }
        }
    }

    fn send<T: DeserializeOwned>(
        &self,
        method: &str,
        url: &str,
        mut headers: Vec<(String, String)>,
        body: Option<Vec<u8>>,
        timeout_ms: u32,
    ) -> std::result::Result<T, No> {
        headers.push(("authorization".into(), format!("Bearer {}", self.key)));
        headers.push(("stripe-version".into(), VERSION.into()));
        let req = Request { method: method.into(), url: url.into(), headers, body, timeout_ms };
        let res = http_client::send(&req).map_err(|e| No::Other(e.into()))?;
        if let 200..=299 = res.status {
            // It has been done, but nobody knows what, so the same is asked again.
            return serde_json::from_slice(&res.body).map_err(|e| later(format!("the answer of Stripe is not clear: {e}")));
        }
        let why = serde_json::from_slice::<Refusal>(&res.body).map(|r| r.error).unwrap_or_default();
        Err(match res.status {
            _ if why.r#type == "idempotency_error" => No::KeyTaken,
            400 | 402 => No::Refused(format!("Stripe: {}", why.message)),
            401 => No::Other(ModuleError::NotConfigured(format!("Stripe does not know this key: {}", why.message))),
            403 => No::Forbidden(why.message),
            // What we have been told about by Stripe itself cannot be unknown to it.
            404 => No::Other(ModuleError::NotConfigured(format!(
                "Stripe: {}. Is the secret key of the same account, and is it a test one as before?",
                why.message
            ))),
            // 409: the same request is being done right now. 429 and 5xx: nobody knows, and repeating it is safe.
            s => later(format!("Stripe has answered {s}: {}", why.message)),
        })
    }
}
fn later(why: String) -> No {
    No::Other(ModuleError::Temporary(why))
}
fn form(params: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(params).finish()
}
