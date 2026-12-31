//! Nova Post: branches, rates, labels, tracking.
use rustcart_sdk::shipping::{Label, Rate, RateRequest, ShippingLabels, ShippingRates, ShippingSuggest, ShippingTracking, Tracking};
use rustcart_sdk::{
    CallContext, Lifecycle, ModuleError, Money, ParcelLine, Result, http_client, kv, module, post_json,
    read_secret, read_settings, shipments,
};
use serde::Deserialize;
use serde_json::{Value, json};

struct NovaPost;
module!(NovaPost: shipping_rates, shipping_suggest, shipping_labels, shipping_tracking);

const API: &str = "https://api.novaposhta.ua/v2.0/json/";
const WAREHOUSE: &str = "warehouse";
const COURIER: &str = "courier";

#[derive(Deserialize)]
struct Settings {
    sender_city_ref: String,
    sender_ref: String,
    sender_address_ref: String,
    sender_contact_ref: String,
    sender_phone: String,
    /// Weight of goods that have none.
    #[serde(default = "default_weight")]
    default_weight_g: f64,
}
fn default_weight() -> f64 {
    500.0
}

#[derive(Deserialize)]
struct Reply {
    success: bool,
    #[serde(default)]
    data: Vec<Value>,
    #[serde(default)]
    errors: Vec<String>,
}

fn call(key: &str, model: &str, method: &str, properties: Value) -> Result<Vec<Value>> {
    let body = json!({ "apiKey": key, "modelName": model, "calledMethod": method, "methodProperties": properties });
    let reply: Reply = post_json(API, &body, 3000)?;
    if reply.success { Ok(reply.data) } else { Err(ModuleError::Rejected(reply.errors.join("; "))) }
}

fn text(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// "70" or "70.50" to minor units, without floats.
fn to_minor(amount: &str) -> Result<i64> {
    let bad = || ModuleError::Internal(format!("cannot read the amount {amount}"));
    let (whole, frac) = amount.split_once('.').unwrap_or((amount, ""));
    let whole: i64 = whole.parse().map_err(|_| bad())?;
    let frac: i64 = format!("{frac:0<2}")[..2].parse().map_err(|_| bad())?;
    whole.checked_mul(100).and_then(|w| w.checked_add(frac)).ok_or_else(bad)
}

/// Minor units to "70" or "70.50".
fn to_text(minor: i64) -> String {
    if minor % 100 == 0 { (minor / 100).to_string() } else { format!("{}.{:02}", minor / 100, minor % 100) }
}

/// The price of "2" or "1.5" pieces, rounded to a minor unit, without floats.
fn times(price: i64, quantity: &str) -> Result<i64> {
    let bad = || ModuleError::Internal(format!("cannot read the quantity {quantity}"));
    let (whole, frac) = quantity.split_once('.').unwrap_or((quantity, ""));
    let one = 10i128.checked_pow(frac.len() as u32).ok_or_else(bad)?;
    let pieces: i128 = format!("{whole}{frac}").parse().map_err(|_| bad())?;
    let total = i128::from(price).checked_mul(pieces).ok_or_else(bad)?;
    ((total + one / 2) / one).try_into().map_err(|_| bad())
}

fn weight_kg(lines: &[ParcelLine], default_g: f64) -> f64 {
    let grams: f64 = lines
        .iter()
        .map(|l| {
            let q: f64 = l.quantity.parse().unwrap_or(1.0);
            q * l.weight_g.as_deref().and_then(|w| w.parse().ok()).unwrap_or(default_g)
        })
        .sum();
    (grams / 1000.0).max(0.1)
}

fn value(values: &str, key: &str) -> Option<String> {
    let v: Value = serde_json::from_str(values).ok()?;
    v[key].as_str().filter(|s| !s.is_empty()).map(Into::into)
}

fn city_ref(key: &str, extra: &str, city: &str) -> Result<Option<String>> {
    if let Some(r) = value(extra, "city_ref") {
        return Ok(Some(r));
    }
    let found = call(key, "Address", "getCities", json!({ "FindByString": city, "Limit": "1" }))?;
    Ok(found.first().map(|c| text(c, "Ref")))
}

impl Lifecycle for NovaPost {}

impl ShippingRates for NovaPost {
    fn rates(ctx: CallContext, req: RateRequest) -> Result<Vec<Rate>> {
        if req.destination.country != "UA" {
            return Ok(vec![]);
        }
        let s: Settings = read_settings(&ctx)?;
        let key = read_secret(&ctx, "api_key")?;
        let Some(city) = city_ref(&key, &req.destination.extra, &req.destination.city)? else {
            return Ok(vec![]);
        };
        let weight = weight_kg(&req.lines, s.default_weight_g);
        let mut rates = Vec::new();
        for (code, title, service) in [
            (WAREHOUSE, "Нова пошта, відділення", "WarehouseWarehouse"),
            (COURIER, "Нова пошта, кур'єр", "WarehouseDoors"),
        ] {
            let price = call(&key, "InternetDocument", "getDocumentPrice", json!({
                "CitySender": s.sender_city_ref,
                "CityRecipient": city,
                "Weight": format!("{weight:.3}"),
                "ServiceType": service,
                "Cost": to_text(req.subtotal.minor),
                "CargoType": "Cargo",
                "SeatsAmount": "1",
            }))?;
            let Some(first) = price.first() else { continue };
            rates.push(Rate {
                code: code.into(),
                title: title.into(),
                price: Money::new(to_minor(&text(first, "Cost"))?, "UAH"),
                includes_tax: true,
                eta_days: Some((1, 3)),
                input_schema: (code == WAREHOUSE).then(|| json!({
                    "type": "object",
                    "required": ["warehouse_ref"],
                    "properties": { "warehouse_ref": { "type": "string", "title": "Відділення", "x-suggest": "warehouse" } }
                }).to_string()),
            });
        }
        Ok(rates)
    }

    fn validate(_ctx: CallContext, rate_code: String, _req: RateRequest, values: String) -> Result<()> {
        if rate_code == WAREHOUSE && value(&values, "warehouse_ref").is_none() {
            return Err(ModuleError::InvalidInput("Оберіть відділення Нової пошти".into()));
        }
        Ok(())
    }
}

impl ShippingSuggest for NovaPost {
    fn suggest(ctx: CallContext, field: String, query: String, values: String) -> Result<String> {
        let key = read_secret(&ctx, "api_key")?;
        let found = match field.as_str() {
            "city" => call(&key, "Address", "getCities", json!({ "FindByString": query, "Limit": "20" }))?,
            "warehouse" => {
                let city = value(&values, "city_ref")
                    .ok_or_else(|| ModuleError::InvalidInput("choose the city first".into()))?;
                call(&key, "Address", "getWarehouses", json!({ "CityRef": city, "FindByString": query, "Limit": "20" }))?
            }
            other => return Err(ModuleError::InvalidInput(format!("unknown field {other}"))),
        };
        let items: Vec<Value> =
            found.iter().map(|w| json!({ "value": text(w, "Ref"), "label": text(w, "Description") })).collect();
        Ok(Value::Array(items).to_string())
    }
}

impl ShippingLabels for NovaPost {
    fn create(ctx: CallContext, shipment_id: String, idempotency_key: String) -> Result<Label> {
        let s: Settings = read_settings(&ctx)?;
        let key = read_secret(&ctx, "api_key")?;
        let slot = format!("label:{idempotency_key}");
        // Nova Post has no idempotency key, so we take a slot first, and after a failure
        // look the document up by our own number.
        let first_try = kv::compare_and_set(None, &slot, None, b"started").map_err(ModuleError::Internal)?;
        let saved = if first_try { None } else { find_document(&key, &idempotency_key)? };
        let doc = match saved {
            Some(doc) => doc,
            None => create_document(&s, &key, &shipment_id, &idempotency_key)?,
        };
        let (number, reference) = (text(&doc, "IntDocNumber"), text(&doc, "Ref"));
        let pdf = http_client::send(&http_client::Request {
            method: "GET".into(),
            url: format!("https://my.novaposhta.ua/orders/printMarking100x100/orders[]/{reference}/type/pdf/apiKey/{key}"),
            headers: vec![],
            body: None,
            timeout_ms: 3000,
        })?;
        if pdf.status != 200 {
            return Err(ModuleError::Temporary(format!("printing the label: {}", pdf.status)));
        }
        Ok(Label {
            tracking_url: Some(format!("https://novaposhta.ua/tracking/?cargo_number={number}")),
            tracking_no: number,
            mime: "application/pdf".into(),
            document: pdf.body,
        })
    }

    fn cancel(ctx: CallContext, tracking_no: String) -> Result<()> {
        let key = read_secret(&ctx, "api_key")?;
        call(&key, "InternetDocument", "delete", json!({ "DocumentRefs": tracking_no })).map(|_| ())
    }
}

impl ShippingTracking for NovaPost {
    fn track(ctx: CallContext, tracking_no: String) -> Result<Vec<Tracking>> {
        let key = read_secret(&ctx, "api_key")?;
        let docs = json!({ "Documents": [{ "DocumentNumber": tracking_no }] });
        Ok(call(&key, "TrackingDocument", "getStatusDocuments", docs)?
            .iter()
            .map(|d| Tracking {
                state: match text(d, "StatusCode").as_str() {
                    "1" => "ready",
                    "9" | "10" | "11" => "delivered",
                    "102" | "103" | "108" => "returned",
                    _ => "in_transit",
                }
                .into(),
                note: text(d, "Status"),
                at: text(d, "TrackingUpdateDate"),
            })
            .collect())
    }
}

fn find_document(key: &str, our_number: &str) -> Result<Option<Value>> {
    let list = call(key, "InternetDocument", "getDocumentList", json!({ "InfoRegClientBarcodes": our_number }))?;
    Ok(list.into_iter().find(|d| text(d, "InfoRegClientBarcodes") == our_number))
}

fn create_document(s: &Settings, key: &str, shipment_id: &str, our_number: &str) -> Result<Value> {
    let shipment = shipments::get(shipment_id)
        .map_err(|e| ModuleError::InvalidInput(format!("shipment: {e:?}")))?;
    let to = shipment.destination().ok_or_else(|| {
        ModuleError::NotConfigured("the module has no access to the recipient's name and phone".into())
    })?;
    let lines = shipment.lines();
    let values = shipment.rate_values();
    let city = city_ref(key, &to.extra, &to.city)?
        .ok_or_else(|| ModuleError::InvalidInput(format!("Nova Post does not know the city {}", to.city)))?;
    let total = lines.iter().map(|l| times(l.unit_price.minor, &l.quantity)).sum::<Result<i64>>()?;
    let mut doc = json!({
        "PayerType": "Recipient",
        "PaymentMethod": "Cash",
        "CargoType": "Cargo",
        "SeatsAmount": "1",
        "Weight": format!("{:.3}", weight_kg(&lines, s.default_weight_g)),
        "Cost": to_text(total),
        "Description": lines.first().map(|l| l.name.as_str()).unwrap_or("Товар"),
        "CitySender": s.sender_city_ref,
        "Sender": s.sender_ref,
        "SenderAddress": s.sender_address_ref,
        "ContactSender": s.sender_contact_ref,
        "SendersPhone": s.sender_phone,
        "CityRecipient": city,
        "RecipientName": to.recipient,
        "RecipientsPhone": to.phone.unwrap_or_default(),
        "ServiceType": if shipment.rate_code() == WAREHOUSE { "WarehouseWarehouse" } else { "WarehouseDoors" },
        "InfoRegClientBarcodes": our_number,
    });
    match value(&values, "warehouse_ref") {
        Some(w) => doc["RecipientAddress"] = json!(w),
        None => doc["RecipientAddressName"] = json!(to.line1),
    }
    if let Some(cod) = shipment.cash_on_delivery() {
        doc["BackwardDeliveryData"] = json!([{ "CargoType": "Money", "RedeliveryString": to_text(cod.minor) }]);
    }
    call(key, "InternetDocument", "save", doc)?
        .into_iter()
        .next()
        .ok_or_else(|| ModuleError::Temporary("Nova Post did not return the document".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kopecks_are_not_lost() {
        assert_eq!((to_text(7000), to_text(7050), to_text(5)), ("70".into(), "70.50".into(), "0.05".into()));
        assert_eq!(times(1999, "2").unwrap(), 3998);
        assert_eq!(times(1999, "1.5").unwrap(), 2999);
        assert_eq!(times(1000, "0.250").unwrap(), 250);
        assert!(times(1, "many").is_err() && times(i64::MAX, "2").is_err());
    }
}
