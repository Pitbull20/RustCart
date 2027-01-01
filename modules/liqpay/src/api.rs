//! Requests to LiqPay, signatures, and what its answers mean.

use crate::money;
use crate::paid::Paid;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustcart_sdk::http_client::{self, Request};
use rustcart_sdk::serde::Deserialize;
use rustcart_sdk::serde_json::{self, Value, json};
use rustcart_sdk::{ModuleError, Result, read_store_settings, settings};
use sha3::{Digest, Sha3_256};

const API: &str = "https://www.liqpay.ua/api/request";
const VERSION: u32 = 7;
const ASKING: u32 = 5_000;
/// It is better to hear the answer about money than to guess. With a question before and after it fits into the half a minute
/// that the host gives.
const MOVING: u32 = 15_000;

/// The owner has to do something about it.
const SETTINGS: &[&str] = &[
    "invalid_signature",
    "err_signature",
    "public_key_not_found",
    "err_access",
    "err_auth",
    "err_api_ip",
    "err_blocked",
    "shop_blocked",
    "shop_not_active",
];
/// With these, and with those above, nothing has been done: the payment is not in the right state, or the sum is wrong.
/// Everything else, known or not, may come after the money has moved: 90 is "a general error during processing", and with
/// 9868 and 9872 it is the bank that has not confirmed.
const REFUSALS: &[&str] = &[
    "payment_err_status",
    "payment_err_type",
    "err_amount_hold",
    "err_limit_amount",
    "err_payment_amount_limit",
    "amount_limit",
    "wrong_amount_currency",
    "9867",
];

/// What LiqPay says when it is asked to move money.
pub enum Said {
    Done,
    /// It will happen when there is money for it.
    Agreed,
    No(String),
    Unclear(String),
}

#[derive(Deserialize, Default)]
#[serde(crate = "rustcart_sdk::serde", default)]
struct Settings {
    public_key: String,
    capture: String,
}
pub struct Api {
    public: String,
    private: String,
    /// Money is held first, and taken later.
    pub later: bool,
}
impl Api {
    /// With the keys of this store.
    pub fn of(store: &str) -> Result<Self> {
        let s: Settings = read_store_settings(store)?;
        let private = settings::secret(store, None, "private_key").unwrap_or_default();
        if s.public_key.is_empty() || private.is_empty() {
            return Err(ModuleError::NotConfigured("the keys of LiqPay are not set".into()));
        }
        Ok(Api { public: s.public_key, private, later: s.capture == "later" })
    }
    pub fn test(&self) -> bool {
        self.public.starts_with("sandbox_")
    }
    /// How the shop calls a payment: our id, which LiqPay knows as `order_id`, and whose keys it was made with.
    pub fn reference(&self, payment: &str) -> String {
        format!("{payment}@{}", self.public)
    }
    /// Another account of LiqPay knows nothing of this payment, and it would look as if nobody had ever paid.
    pub fn same_account(&self, reference: Option<&str>) -> Result<()> {
        match reference.and_then(|r| r.split_once('@')) {
            Some((_, public)) if public != self.public => Err(ModuleError::NotConfigured(format!(
                "this payment was made with the public key {public}, and now there is {}. Only with the old keys can LiqPay say what has become of it",
                self.public
            ))),
            _ => Ok(()),
        }
    }

    /// Two fields that LiqPay wants everywhere: what we say, and the proof that it is us.
    pub fn sealed(&self, mut params: Value) -> (String, String) {
        params["version"] = VERSION.into();
        params["public_key"] = self.public.as_str().into();
        let data = STANDARD.encode(params.to_string());
        let signature = sign(&self.private, &data);
        (data, signature)
    }
    /// What LiqPay has sent, if it is from LiqPay. The signature is of `data` exactly as it has come.
    pub fn opened(&self, data: &str, signature: &str) -> Result<Value> {
        if !same(sign(&self.private, data).as_bytes(), signature.as_bytes()) {
            return Err(ModuleError::Rejected("the signature is wrong".into()));
        }
        Ok(STANDARD.decode(data).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default())
    }

    /// What has become of a payment. `None`: nobody has tried to pay yet.
    pub fn ask(&self, order: &str) -> Result<Option<Paid>> {
        let r = self.request(json!({ "action": "status", "order_id": order }), ASKING)?;
        let code = text(&r, "err_code");
        if ["payment_not_found", "err_payment_not_found"].contains(&code.as_str()) {
            return Ok(None);
        }
        // A payment that has failed and a question that has failed look alike, but only the first one is about an order.
        if text(&r, "order_id") == order {
            return Paid::read(&r).map(Some);
        }
        let why = explained(&r);
        Err(if SETTINGS.contains(&code.as_str()) { ModuleError::NotConfigured(why) } else { ModuleError::Temporary(why) })
    }
    /// Asks to move money: `refund` or `hold_completion`. LiqPay does not recognize a repeated request.
    pub fn act(&self, action: &str, order: &str, minor: i64) -> Result<Said> {
        let amount = money::number(minor)?;
        let r = match self.request(json!({ "action": action, "order_id": order, "amount": amount }), MOVING) {
            Ok(r) => r,
            Err(ModuleError::Temporary(why) | ModuleError::Rejected(why)) => return Ok(Said::Unclear(why)),
            // It has never left.
            Err(e) => return Err(e),
        };
        let (status, code) = (text(&r, "status"), text(&r, "err_code"));
        Ok(if text(&r, "result") == "error" || ["error", "failure"].contains(&status.as_str()) {
            let sure = SETTINGS.contains(&code.as_str()) || REFUSALS.contains(&code.as_str());
            if sure { Said::No(explained(&r)) } else { Said::Unclear(explained(&r)) }
        } else if text(&r, "wait_amount") == "true" {
            Said::Agreed
        } else if ["success", "reversed"].contains(&status.as_str()) {
            Said::Done
        } else {
            Said::Unclear(format!("LiqPay has answered with the status '{status}'"))
        })
    }

    fn request(&self, params: Value, timeout_ms: u32) -> Result<Value> {
        let (data, signature) = self.sealed(params);
        let body = form_urlencoded::Serializer::new(String::new()).append_pair("data", &data).append_pair("signature", &signature).finish();
        let headers = vec![("content-type".into(), "application/x-www-form-urlencoded".into())];
        let res =
            http_client::send(&Request { method: "POST".into(), url: API.into(), headers, body: Some(body.into_bytes()), timeout_ms })?;
        serde_json::from_slice(&res.body)
            .map_err(|_| ModuleError::Temporary(format!("LiqPay has answered {} and nothing clear", res.status)))
    }
}

/// Examples in the documentation still use SHA-1, but the text there says SHA3-256, and that is what works.
fn sign(private: &str, data: &str) -> String {
    let hash = Sha3_256::new().chain_update(private).chain_update(data).chain_update(private).finalize();
    STANDARD.encode(hash)
}
/// Takes the same time wherever the difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && std::hint::black_box(a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y))) == 0
}
/// The same field comes now as a text and now as a number.
pub fn text(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
pub fn explained(v: &Value) -> String {
    match (text(v, "err_description"), text(v, "err_code")) {
        (why, code) if why.is_empty() => format!("LiqPay: {}", if code.is_empty() { "an answer that is not clear" } else { &code }),
        (why, code) => format!("LiqPay: {why} ({code})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "a4825234f4bae72a0be04eafe9e8e2bada209255";
    const DATA: &str = "eyJwdWJsaWNfa2V5IjoiaTAwMDAwMDAwIiwidmVyc2lvbiI6NywiYWN0aW9uIjoicGF5IiwiYW1vdW50IjoiMyIsImN1cnJlbmN5IjoiVUFIIiwiZGVzY3JpcHRpb24iOiJ0ZXN0Iiwib3JkZXJfaWQiOiIwMDAwMDEifQ==";
    const SIGNATURE: &str = "0adgJ8F2Ds5HCVkcz4AlmdLMRoIJf7IxsL3QmeFRz/s=";

    fn api() -> Api {
        Api { public: "i00000000".into(), private: KEY.into(), later: false }
    }

    #[test]
    fn signature_is_the_one_from_the_documentation() {
        assert_eq!(sign(KEY, DATA), SIGNATURE);
        let said = api().opened(DATA, SIGNATURE).unwrap();
        assert_eq!((text(&said, "order_id"), text(&said, "amount"), text(&said, "version")), ("000001".into(), "3".into(), "7".into()));
        for (data, signature) in
            [(DATA, ""), (DATA, &SIGNATURE[1..]), (DATA, "1adgJ8F2Ds5HCVkcz4AlmdLMRoIJf7IxsL3QmeFRz/s="), (&DATA[4..], SIGNATURE)]
        {
            assert!(api().opened(data, signature).is_err());
        }
    }
    #[test]
    fn what_is_sealed_can_be_opened_and_has_no_private_key() {
        let (data, signature) = api().sealed(json!({ "amount": money::number(734).unwrap() }));
        let said = api().opened(&data, &signature).unwrap();
        assert_eq!(said.to_string(), r#"{"amount":7.34,"public_key":"i00000000","version":7}"#);
    }
}
