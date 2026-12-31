//! Flat rate shipping: zones from the settings and a free shipping threshold.

use std::collections::BTreeMap;

use rustcart_sdk::log::{self, Level};
use rustcart_sdk::shipping::{Rate, RateRequest, ShippingRates};
use rustcart_sdk::{CallContext, Lifecycle, ModuleError, Money, Result, module};

const RATE_CODE: &str = "flat";

#[derive(serde::Deserialize)]
struct Settings {
    currency: String,
    zones: Vec<Zone>,
}

#[derive(serde::Deserialize)]
struct Zone {
    countries: Vec<String>,
    price_minor: i64,
    min_days: u16,
    max_days: u16,
    /// Goods total from which shipping is free. No field means no threshold.
    free_from_minor: Option<i64>,
}

/// Checks what the schema cannot express. The owner of the shop reads the errors.
fn checked(settings: Settings) -> Result<Settings> {
    let mut seen = BTreeMap::new();
    for (number, zone) in (1..).zip(&settings.zones) {
        if zone.price_minor < 0 {
            return Err(ModuleError::NotConfigured(format!(
                "Zone {number}: the price cannot be negative (price_minor = {})",
                zone.price_minor
            )));
        }
        if zone.min_days > zone.max_days {
            return Err(ModuleError::NotConfigured(format!(
                "Zone {number}: the shortest time ({} days) is longer than the longest ({} days)",
                zone.min_days, zone.max_days
            )));
        }
        for country in &zone.countries {
            if let Some(other) = seen.insert(country, number)
                && other != number
            {
                return Err(ModuleError::NotConfigured(format!(
                    "{country} is both in zone {other} and in zone {number}: keep it in one"
                )));
            }
        }
    }
    Ok(settings)
}

struct FlatRate;
module!(FlatRate: shipping_rates);

impl Lifecycle for FlatRate {
    fn health(store_id: String) -> Result<String> {
        checked(rustcart_sdk::read_store_settings(&store_id)?)?;
        Ok("ok".into())
    }
}

impl ShippingRates for FlatRate {
    fn rates(ctx: CallContext, req: RateRequest) -> Result<Vec<Rate>> {
        let settings: Settings = checked(rustcart_sdk::read_settings(&ctx)?)?;

        if ctx.currency != settings.currency {
            log::write(
                Level::Warn,
                "the currency of the cart differs from the settings, no rates",
                &[
                    ("cart".into(), ctx.currency.clone()),
                    ("settings".into(), settings.currency.clone()),
                ],
            );
            return Ok(Vec::new());
        }

        let country = &req.destination.country;
        let Some(zone) = settings.zones.iter().find(|z| z.countries.contains(country)) else {
            return Ok(Vec::new());
        };

        let free = zone
            .free_from_minor
            .is_some_and(|threshold| req.subtotal.minor >= threshold);
        let title = if ctx.locale.starts_with("uk") {
            "Доставка за фіксованою ціною"
        } else {
            "Flat rate shipping"
        };

        Ok(vec![Rate {
            code: RATE_CODE.into(),
            title: title.into(),
            price: Money::new(if free { 0 } else { zone.price_minor }, settings.currency.clone()),
            includes_tax: true,
            eta_days: Some((zone.min_days, zone.max_days)),
            input_schema: None,
        }])
    }

    fn validate(ctx: CallContext, rate_code: String, _req: RateRequest, _values: String) -> Result<()> {
        if rate_code == RATE_CODE {
            return Ok(());
        }
        let message = if ctx.locale.starts_with("uk") {
            format!("Невідомий тариф доставки: {rate_code}")
        } else {
            format!("Unknown shipping rate: {rate_code}")
        };
        Err(ModuleError::InvalidInput(message))
    }
}
