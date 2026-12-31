//! Products, orders and shipments.

use super::State;
use crate::bindings::host::types::{Address, Money, ParcelLine};
use crate::bindings::host::{catalog, orders, shipments};
use futures::future::BoxFuture;
use std::sync::Arc;
use wasmtime::component::Resource;
use wasmtime::{Error, Result};

pub struct Product;
pub struct VariantItem;
pub struct Order;
pub struct Shipment(pub Arc<ShipmentData>);

#[derive(Clone)]
pub struct ShipmentData {
    pub id: String,
    pub order_id: String,
    pub vendor_id: String,
    pub state: String,
    pub origin: Option<Address>,
    pub destination: Address,
    pub lines: Vec<ParcelLine>,
    pub rate_code: String,
    pub rate_values: String,
    pub cash_on_delivery: Option<Money>,
    pub tracking_no: Option<String>,
}

/// Products, orders and shipments. Their tables come at stages E2 and E3, so for now an ordinary
/// installation answers "not found", and tests put their own data here.
pub trait Commerce: Send + Sync {
    fn shipment<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Option<Arc<ShipmentData>>>;
}
pub struct NoCommerce;
impl Commerce for NoCommerce {
    fn shipment<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Option<Arc<ShipmentData>>> {
        Box::pin(async { None })
    }
}

impl shipments::Host for State {
    async fn get(&mut self, id: String) -> Result<std::result::Result<Resource<Shipment>, shipments::AccessError>> {
        self.charge()?;
        if self.env.manifest.permissions.shipments.is_none() {
            return Ok(Err(shipments::AccessError::Denied));
        }
        let env = self.env.clone();
        match env.commerce.shipment(&id).await {
            Some(s) => Ok(Ok(self.hand_out(Shipment(s))?)),
            None => Ok(Err(shipments::AccessError::NotFound)),
        }
    }
    fn set_tracking(&mut self, _id: String, _no: String, _url: Option<String>) -> Result<std::result::Result<(), shipments::AccessError>> {
        self.charge()?;
        Ok(Err(shipments::AccessError::Denied))
    }
    fn set_state(&mut self, _id: String, _state: String, _note: String) -> Result<std::result::Result<(), shipments::AccessError>> {
        self.charge()?;
        Ok(Err(shipments::AccessError::Denied))
    }
}
impl shipments::HostShipment for State {
    fn id(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.id.clone())
    }
    fn order_id(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.order_id.clone())
    }
    fn vendor_id(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.vendor_id.clone())
    }
    fn state(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.state.clone())
    }
    fn origin(&mut self, r: Resource<Shipment>) -> Result<Option<Address>> {
        Ok(self.shipment(&r)?.origin.clone())
    }
    fn destination(&mut self, r: Resource<Shipment>) -> Result<Option<Address>> {
        let s = self.shipment(&r)?;
        Ok(self.env.manifest.permissions.pii.is_some().then(|| s.destination.clone()))
    }
    fn lines(&mut self, r: Resource<Shipment>) -> Result<Vec<ParcelLine>> {
        Ok(self.shipment(&r)?.lines.clone())
    }
    fn rate_code(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.rate_code.clone())
    }
    fn rate_values(&mut self, r: Resource<Shipment>) -> Result<String> {
        Ok(self.shipment(&r)?.rate_values.clone())
    }
    fn cash_on_delivery(&mut self, r: Resource<Shipment>) -> Result<Option<Money>> {
        Ok(self.shipment(&r)?.cash_on_delivery.clone())
    }
    fn tracking_no(&mut self, r: Resource<Shipment>) -> Result<Option<String>> {
        Ok(self.shipment(&r)?.tracking_no.clone())
    }
    fn drop(&mut self, r: Resource<Shipment>) -> Result<()> {
        self.table.delete(r)?;
        Ok(())
    }
}

// The catalogue and orders come at stages E2 and E3: the interfaces are there, access is closed.
impl catalog::Host for State {
    fn get_products(&mut self, _ids: Vec<String>) -> Result<std::result::Result<Vec<Resource<Product>>, catalog::AccessError>> {
        self.charge()?;
        Ok(Err(catalog::AccessError::Denied))
    }
    fn list_products(
        &mut self,
        _f: String,
        _c: Option<String>,
        _l: u32,
    ) -> Result<std::result::Result<catalog::Page, catalog::AccessError>> {
        self.charge()?;
        Ok(Err(catalog::AccessError::Denied))
    }
    fn set_metafield(
        &mut self,
        _k: String,
        _o: String,
        _key: String,
        _v: Option<String>,
    ) -> Result<std::result::Result<(), catalog::AccessError>> {
        self.charge()?;
        Ok(Err(catalog::AccessError::Denied))
    }
}
macro_rules! not_yet {
    ($trait:path, $res:ty; $($f:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => {
        impl $trait for State {
            $(fn $f(&mut self, _: Resource<$res> $(, $a: $t)*) -> Result<$r> { $(let _ = $a;)* Err(Error::msg("not available yet")) })*
            fn drop(&mut self, _: Resource<$res>) -> Result<()> { Ok(()) }
        }
    };
}
not_yet!(catalog::HostProduct, Product;
    id() -> String; kind() -> String; vendor_id() -> String; name(locale: String) -> String;
    url(locale: String) -> Option<String>; category_ids() -> Vec<String>;
    variants() -> Vec<Resource<VariantItem>>; metafield(key: String) -> Option<String>;);
not_yet!(catalog::HostVariantItem, VariantItem;
    id() -> String; sku() -> String; code(kind: String) -> Option<String>; available() -> String;
    price(currency: String) -> Option<i64>;);
not_yet!(orders::HostOrder, Order;
    id() -> String; number() -> String; state() -> String; payment_status() -> String;
    currency() -> String; total_minor() -> i64; document() -> String;);
impl orders::Host for State {
    fn get(&mut self, _id: String) -> Result<std::result::Result<Resource<Order>, orders::AccessError>> {
        self.charge()?;
        Ok(Err(orders::AccessError::Denied))
    }
    fn add_event(&mut self, _id: String, _m: String, _v: bool) -> Result<std::result::Result<(), orders::AccessError>> {
        self.charge()?;
        Ok(Err(orders::AccessError::Denied))
    }
}
