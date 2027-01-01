//! One order for those who work in the shop.

use super::Address;
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Query, ReadCtx};
use rc_db::Time;
use serde::Serialize;
use uuid::Uuid;

/// All sums are in cents of `currency`.
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderView {
    pub id: Uuid,
    pub number: String,
    pub store: Uuid,
    pub placed_at: Time,
    pub state: String,
    pub payment_status: String,
    pub fulfillment_status: String,
    pub email: String,
    pub phone: String,
    pub locale: String,
    pub address: Address,
    /// Of the customer.
    pub comment: String,
    pub currency: String,
    /// How many digits after the point it has: 2 for UAH, 0 for JPY.
    pub exponent: i16,
    /// How the customer has seen prices.
    pub prices_include_tax: bool,
    pub net_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub customer_ip: Option<String>,
    /// It is cancelled then, if it is not paid.
    pub payment_due_at: Option<Time>,
    pub lines: Vec<OrderLine>,
    pub charges: Vec<OrderCharge>,
    pub discounts: Vec<OrderDiscount>,
    pub taxes: Vec<OrderTax>,
    pub payments: Vec<OrderPayment>,
    pub shipments: Vec<OrderShipment>,
    /// The latest goes first.
    pub events: Vec<OrderEvent>,
    /// How many orders this customer has made before, by the address of mail.
    pub earlier: i64,
    /// Pass it back with every change.
    pub version: i32,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderLine {
    pub id: Uuid,
    pub variant: Uuid,
    pub product: Uuid,
    pub kind: String,
    pub sku: String,
    pub name: String,
    /// `Color: red, Size: 42`
    pub options: Vec<String>,
    pub qty: String,
    pub shipped: String,
    /// As the customer has seen it.
    pub unit_price: String,
    pub discount_minor: i64,
    pub net_minor: i64,
    pub tax_minor: i64,
    pub gross_minor: i64,
    pub media_id: Option<Uuid>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderCharge {
    /// `shipping`, `handling`, `low_order`, `payment` or `other`.
    pub kind: String,
    pub name: String,
    pub discount_minor: i64,
    pub net_minor: i64,
    pub tax_minor: i64,
    pub gross_minor: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderDiscount {
    pub label: String,
    pub code: Option<String>,
    pub amount_minor: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderTax {
    pub name: String,
    pub country: Option<String>,
    pub percent: String,
    pub base_minor: i64,
    pub amount_minor: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderPayment {
    pub id: Uuid,
    /// `core.cod` or `core.invoice`.
    pub module: String,
    pub name: String,
    pub state: String,
    pub amount_minor: i64,
    pub captured_minor: i64,
    pub refunded_minor: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderShipment {
    pub id: Uuid,
    pub state: String,
    pub carrier: String,
    pub tracking_no: String,
    pub tracking_url: String,
    pub shipped_at: Option<Time>,
    pub lines: Vec<ShippedLine>,
}
#[derive(Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct ShippedLine {
    pub line: Uuid,
    pub qty: String,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderEvent {
    pub id: Uuid,
    pub at: Time,
    /// `placed`, `paid`, `shipped`, `cancelled`, `note`, `letter` or `no_letter`.
    pub kind: String,
    pub customer_visible: bool,
    pub message: String,
    #[schema(value_type = Object)]
    pub data: serde_json::Value,
    /// Who has done it, if it was a person who works here.
    pub staff: Option<String>,
    /// `customer`, `system`, `staff` or `api`.
    pub actor: String,
}

pub struct GetOrder {
    pub id: Uuid,
}
impl Query for GetOrder {
    type Output = OrderView;
    const PERMISSION: Permission = Permission::OrderRead;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<OrderView> {
        let visible = ctx.who.actor.visible_stores(Self::PERMISSION);
        let mut db = ctx.db.acquire().await?;
        let o = sqlx::query!(
            "select o.id, o.number, o.store_id, o.state, o.payment_status, o.fulfillment_status, o.email, o.phone, o.address, o.comment, o.prices_include_tax,
                    o.net_minor, o.tax_minor, o.total_minor, o.version, o.locale as \"lang: String\", o.currency as \"money: String\", host(o.customer_ip) as ip,
                    (select exponent from currency c where c.code = o.currency) as \"exponent!\", o.placed_at as \"placed: Time\", o.payment_due_at as \"due: Time\",
                    (select count(*) from sales_order e where lower(e.email) = lower(o.email) and (e.placed_at, e.id) < (o.placed_at, o.id)
                       and ($2::uuid[] is null or e.store_id = any($2))) as \"earlier!\"
             from sales_order o where o.id = $1 and ($2::uuid[] is null or o.store_id = any($2))",
            self.id,
            visible.as_deref()
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(AppError::NotFound("order"))?;
        let lines = sqlx::query_as!(
            OrderLine,
            "select l.id, l.variant_id as variant, v.product_id as product, l.product_kind as kind, l.sku, l.name,
                    array(select x->>'name' || ': ' || (x->>'value') from jsonb_array_elements(l.options) x) as \"options!\",
                    trim_scale(l.qty)::text as \"qty!\", trim_scale(coalesce(s.qty, 0))::text as \"shipped!\", trim_scale(l.unit_price)::text as \"unit_price!\",
                    l.discount_minor, l.net_minor, l.tax_minor, l.gross_minor,
                    (select m.media_id from product_media m left join variant_media w on w.variant_id = v.id and w.media_id = m.media_id
                     where m.product_id = v.product_id order by w.media_id is null, m.position, m.media_id limit 1) as media_id
             from order_line l join variant v on v.id = l.variant_id
             left join lateral (select sum(x.qty) as qty from shipment_line x join shipment p on p.id = x.shipment_id
                                where x.order_line_id = l.id and p.state not in ('cancelled', 'failed', 'returned')) s on true
             where l.order_id = $1 order by l.position, l.id",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let charges = sqlx::query_as!(
            OrderCharge,
            "select kind, name, discount_minor, net_minor, tax_minor, gross_minor from order_charge where order_id = $1 order by position, id",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let discounts = sqlx::query_as!(
            OrderDiscount,
            "select label, code, amount_minor from order_discount where order_id = $1 order by position, id",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let taxes = sqlx::query_as!(
            OrderTax,
            "select name, country as \"country: String\", trim_scale(percent)::text as \"percent!\", sum(base_minor)::bigint as \"base_minor!\", sum(amount_minor)::bigint as \"amount_minor!\"
             from order_tax where order_id = $1 group by name, country, percent order by percent desc, name",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let payments = sqlx::query_as!(
            OrderPayment,
            "select id, module_id as module, name, state, amount_minor, captured_minor, refunded_minor from payment where order_id = $1 order by created_at, id",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let shipments = sqlx::query!(
            "select s.id, s.state, s.carrier, s.tracking_no, s.tracking_url, s.shipped_at as \"shipped_at: Time\",
                    (select coalesce(jsonb_agg(jsonb_build_object('line', x.order_line_id, 'qty', trim_scale(x.qty)::text)), '[]')
                     from shipment_line x where x.shipment_id = s.id) as \"lines!\"
             from shipment s join sub_order p on p.id = s.sub_order_id where p.order_id = $1 order by s.id",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        let events = sqlx::query_as!(
            OrderEvent,
            "select e.id, e.at as \"at: Time\", e.kind, e.customer_visible, e.message, e.data, split_part(e.actor, ':', 1) as \"actor!\",
                    (select u.name from staff_user u where e.actor = 'staff:' || u.id) as staff
             from order_event e where e.order_id = $1 order by e.at desc, e.id desc limit 500",
            o.id
        )
        .fetch_all(&mut *db)
        .await?;
        Ok(OrderView {
            shipments: shipments
                .into_iter()
                .map(|s| {
                    Ok(OrderShipment {
                        id: s.id,
                        state: s.state,
                        carrier: s.carrier,
                        tracking_no: s.tracking_no,
                        tracking_url: s.tracking_url,
                        shipped_at: s.shipped_at,
                        lines: serde_json::from_value(s.lines)?,
                    })
                })
                .collect::<Result<_>>()?,
            id: o.id,
            number: o.number,
            store: o.store_id,
            placed_at: o.placed,
            state: o.state,
            payment_status: o.payment_status,
            fulfillment_status: o.fulfillment_status,
            email: o.email,
            phone: o.phone,
            locale: o.lang,
            address: serde_json::from_value(o.address)?,
            comment: o.comment,
            currency: o.money,
            exponent: o.exponent,
            prices_include_tax: o.prices_include_tax,
            net_minor: o.net_minor,
            tax_minor: o.tax_minor,
            total_minor: o.total_minor,
            customer_ip: o.ip,
            payment_due_at: o.due,
            earlier: o.earlier,
            version: o.version,
            lines,
            charges,
            discounts,
            taxes,
            payments,
            events,
        })
    }
}
