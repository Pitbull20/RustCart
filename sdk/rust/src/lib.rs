//! SDK for RustCart modules: implement the traits you need and list them in [`module!`].
//! The guide with examples is `docs/module-guide.md`.

/// Bindings to what the host gives.
#[doc(hidden)]
pub mod host {
    wit_bindgen::generate!({ path: "../../wit", world: "rustcart:module/host", generate_all });
}

pub use host::rustcart::module::types::{Address, CallContext, ModuleError, Money, ParcelLine};
pub use host::rustcart::module::{access, background, catalog, db, http_client, i18n, kv, log, orders, settings, shipments};
pub use {serde, serde_json};

macro_rules! capabilities {
    ($( $module:ident $world:literal { $inline:literal } $([with $extra:literal: $path:path])? )*) => { $(
        #[doc(hidden)]
        pub mod $module {
            wit_bindgen::generate!({
                path: "../../wit",
                inline: $inline,
                world: $world,
                with: { "rustcart:module/types@0.2.0": crate::host::rustcart::module::types $(, $extra: $path)? },
                pub_export_macro: true,
                generate_all,
            });
        }
    )* };
}
capabilities! {
    lifecycle_export "rustcart:sdk/lifecycle" { "package rustcart:sdk; world lifecycle { export rustcart:module/lifecycle@0.2.0; }" }
    shipping_rates_export "rustcart:sdk/rates" { "package rustcart:sdk; world rates { export rustcart:module/shipping-rates@0.2.0; }" }
    shipping_suggest_export "rustcart:sdk/suggest" { "package rustcart:sdk; world suggest { export rustcart:module/shipping-suggest@0.2.0; }" }
    shipping_labels_export "rustcart:sdk/labels" { "package rustcart:sdk; world labels { export rustcart:module/shipping-labels@0.2.0; }" }
    shipping_tracking_export "rustcart:sdk/tracking" { "package rustcart:sdk; world tracking { export rustcart:module/shipping-tracking@0.2.0; }" }
    event_handler_export "rustcart:sdk/events" { "package rustcart:sdk; world events { export rustcart:module/event-handler@0.2.0; }" }
    scheduled_task_export "rustcart:sdk/tasks" { "package rustcart:sdk; world tasks { export rustcart:module/scheduled-task@0.2.0; }" }
    storefront_block_export "rustcart:sdk/blocks" { "package rustcart:sdk; world blocks { export rustcart:module/storefront-block@0.2.0; }" }
    admin_source_export "rustcart:sdk/admin" { "package rustcart:sdk; world admin { export rustcart:module/admin-source@0.2.0; }" }
    payment_checkout_export "rustcart:sdk/pay" { "package rustcart:sdk; world pay { export rustcart:module/payment-checkout@0.2.0; }" }
        [with "rustcart:module/payment-types@0.2.0": crate::host::rustcart::module::payment_types]
    payment_operations_export "rustcart:sdk/money" { "package rustcart:sdk; world money { export rustcart:module/payment-operations@0.2.0; }" }
        [with "rustcart:module/payment-types@0.2.0": crate::host::rustcart::module::payment_types]
    payment_webhooks_export "rustcart:sdk/hooks" { "package rustcart:sdk; world hooks { export rustcart:module/payment-webhooks@0.2.0; }" }
        [with "rustcart:module/payment-types@0.2.0": crate::host::rustcart::module::payment_types]
}

/// What every function of a module returns.
pub type Result<T> = std::result::Result<T, ModuleError>;

/// Installation and health. Both functions have a default implementation.
pub trait Lifecycle {
    /// After installing and after every update. May be called again.
    fn setup(_previous_version: Option<String>) -> Result<()> {
        Ok(())
    }
    /// Checks the settings; the owner of the shop reads the text.
    fn health(_store_id: String) -> Result<String> {
        Ok("ok".into())
    }
}
impl<T: Lifecycle> lifecycle_export::exports::rustcart::module::lifecycle::Guest for T {
    fn setup(previous_version: Option<String>) -> Result<()> {
        T::setup(previous_version)
    }
    fn health(store_id: String) -> Result<String> {
        T::health(store_id)
    }
}

pub mod shipping {
    use crate::{CallContext, Result};
    pub use crate::shipping_labels_export::exports::rustcart::module::shipping_labels::{Guest as ShippingLabels, Label};
    pub use crate::shipping_rates_export::exports::rustcart::module::shipping_rates::{Rate, RateRequest};
    pub use crate::shipping_suggest_export::exports::rustcart::module::shipping_suggest::Guest as ShippingSuggest;
    pub use crate::shipping_tracking_export::exports::rustcart::module::shipping_tracking::{Guest as ShippingTracking, Tracking};

    pub trait ShippingRates {
        /// Rates for the cart. An empty list means "we do not deliver there".
        fn rates(ctx: CallContext, req: RateRequest) -> Result<Vec<Rate>>;
        /// Checks the chosen rate and the filled-in fields before the order is placed.
        fn validate(_ctx: CallContext, _rate_code: String, _req: RateRequest, _values: String) -> Result<()> {
            Ok(())
        }
    }
    impl<T: ShippingRates> crate::shipping_rates_export::exports::rustcart::module::shipping_rates::Guest for T {
        fn rates(ctx: CallContext, req: RateRequest) -> Result<Vec<Rate>> {
            T::rates(ctx, req)
        }
        fn validate(ctx: CallContext, rate_code: String, req: RateRequest, values: String) -> Result<()> {
            T::validate(ctx, rate_code, req, values)
        }
    }
}
pub mod payments {
    pub use crate::host::rustcart::module::payment_types::{Operation, OperationKind, OperationState, Report};
    pub use crate::payment_checkout_export::exports::rustcart::module::payment_checkout::{
        Guest as PaymentCheckout, NextStep, Offer, StartRequest, Started,
    };
    pub use crate::payment_operations_export::exports::rustcart::module::payment_operations::Guest as PaymentOperations;
    pub use crate::payment_webhooks_export::exports::rustcart::module::payment_webhooks::{Guest as PaymentWebhooks, Webhook};

    impl Report {
        /// The payment is there, and nothing has happened to it yet.
        pub fn of(payment_id: impl Into<String>, provider_ref: Option<String>, test: bool) -> Self {
            Report { payment_id: payment_id.into(), provider_ref, operations: vec![], closed: false, test }
        }
    }
    impl Webhook {
        /// Names of headers come in lower case.
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str())
        }
    }
}
pub mod events {
    pub use crate::event_handler_export::exports::rustcart::module::event_handler::{Event, Guest as EventHandler};
}
pub mod tasks {
    pub use crate::scheduled_task_export::exports::rustcart::module::scheduled_task::Guest as ScheduledTask;
}
pub mod blocks {
    pub use crate::storefront_block_export::exports::rustcart::module::storefront_block::{BlockOutput, Guest as StorefrontBlock};
    use crate::{Result, serde_json};

    /// Shows `data` by `templates/<template>` of the package and remembers it for so many seconds.
    pub fn show(template: &str, data: &impl crate::serde::Serialize, cache_seconds: u32) -> Result<BlockOutput> {
        Ok(BlockOutput { template: template.into(), data: serde_json::to_string(data)?, cache_seconds, cache_tags: vec![] })
    }
}
pub mod admin {
    pub use crate::admin_source_export::exports::rustcart::module::admin_source::Guest as AdminSource;
}

/// Says what the module can do: `rustcart_sdk::module!(MyModule: shipping_rates, event_handler);`
/// `Lifecycle` is always there.
#[macro_export]
macro_rules! module {
    ($ty:ident : $($cap:ident),+ $(,)?) => {
        $crate::lifecycle_export::export!($ty with_types_in $crate::lifecycle_export);
        $( $crate::__capability!($cap $ty); )+
    };
}
#[doc(hidden)]
#[macro_export]
macro_rules! __capability {
    (shipping_rates $ty:ident) => { $crate::shipping_rates_export::export!($ty with_types_in $crate::shipping_rates_export); };
    (shipping_suggest $ty:ident) => { $crate::shipping_suggest_export::export!($ty with_types_in $crate::shipping_suggest_export); };
    (shipping_labels $ty:ident) => { $crate::shipping_labels_export::export!($ty with_types_in $crate::shipping_labels_export); };
    (shipping_tracking $ty:ident) => { $crate::shipping_tracking_export::export!($ty with_types_in $crate::shipping_tracking_export); };
    (event_handler $ty:ident) => { $crate::event_handler_export::export!($ty with_types_in $crate::event_handler_export); };
    (scheduled_task $ty:ident) => { $crate::scheduled_task_export::export!($ty with_types_in $crate::scheduled_task_export); };
    (storefront_block $ty:ident) => { $crate::storefront_block_export::export!($ty with_types_in $crate::storefront_block_export); };
    (payment_checkout $ty:ident) => { $crate::payment_checkout_export::export!($ty with_types_in $crate::payment_checkout_export); };
    (payment_operations $ty:ident) => { $crate::payment_operations_export::export!($ty with_types_in $crate::payment_operations_export); };
    (payment_webhooks $ty:ident) => { $crate::payment_webhooks_export::export!($ty with_types_in $crate::payment_webhooks_export); };
    (admin_source $ty:ident) => { $crate::admin_source_export::export!($ty with_types_in $crate::admin_source_export); };
}

// ---------- Conveniences ----------

impl Money {
    /// `minor` is in the smallest units: 7000 is 70.00 UAH.
    pub fn new(minor: i64, currency: impl Into<String>) -> Self {
        Money { minor, currency: currency.into() }
    }
}
impl From<serde_json::Error> for ModuleError {
    fn from(e: serde_json::Error) -> Self {
        ModuleError::Internal(format!("JSON: {e}"))
    }
}
impl From<http_client::HttpError> for ModuleError {
    fn from(e: http_client::HttpError) -> Self {
        use http_client::HttpError::*;
        match e {
            Denied(m) => ModuleError::Internal(format!("network access denied: {m}")),
            Timeout => ModuleError::Temporary("the service did not answer in time".into()),
            Network(m) => ModuleError::Temporary(m),
            TooLarge => ModuleError::Rejected("the answer of the service is too large".into()),
        }
    }
}

/// Settings for the current store and vendor.
pub fn read_settings<T: serde::de::DeserializeOwned>(ctx: &CallContext) -> Result<T> {
    parse_settings(&settings::get(&ctx.store_id, ctx.vendor_id.as_deref()))
}
/// The same where there is no context: in `Lifecycle::health`.
pub fn read_store_settings<T: serde::de::DeserializeOwned>(store_id: &str) -> Result<T> {
    parse_settings(&settings::get(store_id, None))
}
fn parse_settings<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|e| ModuleError::NotConfigured(format!("settings: {e}")))
}
/// A secret from the settings; `NotConfigured` if the owner has not entered it.
pub fn read_secret(ctx: &CallContext, key: &str) -> Result<String> {
    settings::secret(&ctx.store_id, ctx.vendor_id.as_deref(), key).ok_or_else(|| ModuleError::NotConfigured(format!("{key} is not set")))
}
/// POSTs JSON and parses the answer. 5xx and 429 become `Temporary`, other failures `Rejected`.
pub fn post_json<T: serde::de::DeserializeOwned>(url: &str, body: &serde_json::Value, timeout_ms: u32) -> Result<T> {
    let res = http_client::send(&http_client::Request {
        method: "POST".into(),
        url: url.into(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: Some(serde_json::to_vec(body)?),
        timeout_ms,
    })?;
    match res.status {
        200..=299 => Ok(serde_json::from_slice(&res.body)?),
        429 | 500..=599 => Err(ModuleError::Temporary(format!("the service answered {}", res.status))),
        s => Err(ModuleError::Rejected(format!("the service answered {s}"))),
    }
}
