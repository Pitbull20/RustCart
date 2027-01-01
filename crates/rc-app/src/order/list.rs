//! The list of orders.

use crate::access::{Permission, Scope};
use crate::error::Result;
use crate::exec::{Query, ReadCtx};
use rc_db::Time;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderFilter {
    #[default]
    All,
    /// Something has to be done about them.
    Open,
    /// Paid, or to be paid when they come, and not sent yet.
    ToShip,
    /// The money is expected now: it has to come first, or the goods have gone already.
    Unpaid,
    Completed,
    Cancelled,
    /// There is more money than there should be: somebody has paid twice, or for an order that is cancelled.
    MoneyLeft,
}
pub struct ListOrders {
    /// A number, a name, an address of mail, digits of a phone.
    pub q: String,
    pub only: OrderFilter,
    pub store: Option<Uuid>,
    pub page: i64,
    pub limit: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderPage {
    pub items: Vec<OrderRow>,
    pub total: i64,
    pub counts: OrderCounts,
}
/// How much work there is, whatever is being looked for.
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderCounts {
    pub to_ship: i64,
    pub unpaid: i64,
    pub money_left: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct OrderRow {
    pub id: Uuid,
    pub number: String,
    pub store: Uuid,
    pub placed_at: Time,
    pub name: String,
    pub email: String,
    pub total_minor: i64,
    pub currency: String,
    /// How many digits after the point it has: 2 for UAH, 0 for JPY.
    pub exponent: i16,
    /// `open`, `completed` or `cancelled`.
    pub state: String,
    /// `unpaid`, `pending`, `authorized`, `partially_paid`, `paid`, `overpaid`, `partially_refunded` or `refunded`.
    pub payment_status: String,
    /// The customer has gone to pay and has not paid yet. Most of those who leave there never come back.
    pub awaits_money: bool,
    /// No real money has been paid.
    pub test: bool,
    /// `unfulfilled`, `partial`, `fulfilled` or `not_required`.
    pub fulfillment_status: String,
    /// How it is paid, as the customer has seen it.
    pub payment: Option<String>,
    pub shipping: Option<String>,
    /// `address`, `branch`, `pickup` or `none`.
    pub place: String,
    pub lines: i64,
}

impl Query for ListOrders {
    type Output = OrderPage;
    const PERMISSION: Permission = Permission::OrderRead;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<OrderPage> {
        let visible = ctx.who.actor.visible_stores(Self::PERMISSION);
        let mut words: Vec<String> = self.q.split_whitespace().take(10).map(like).collect();
        // The index is asked about one of them, the one that says the most.
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        let first = if words.is_empty() { None } else { Some(words.remove(0)) };
        let only = match self.only {
            OrderFilter::All => "",
            OrderFilter::Open => "open",
            OrderFilter::ToShip => "to_ship",
            OrderFilter::Unpaid => "unpaid",
            OrderFilter::Completed => "completed",
            OrderFilter::Cancelled => "cancelled",
            OrderFilter::MoneyLeft => "money_left",
        };
        let limit = self.limit.clamp(1, 200);
        // A plan that suits all filters at once reads every order there is, so each list gets a plan of its own.
        let mut db = ctx.db.begin_with("begin read only; set local plan_cache_mode = force_custom_plan").await?;
        let items = sqlx::query_as!(
            OrderRow,
            "select o.id, o.number, o.store_id as store, o.placed_at as \"placed_at: Time\", coalesce(o.address->>'name', '') as \"name!\", o.email, o.total_minor,
                    o.currency as \"currency: String\", (select exponent from currency c where c.code = o.currency) as \"exponent!\", coalesce(o.address->>'kind', '') as \"place!\", o.state, o.payment_status, o.fulfillment_status, o.awaits_money,
                    exists (select from payment p where p.order_id = o.id and p.test and p.captured_minor + p.authorized_minor > 0) as \"test!\",
                    (select name from payment p where p.order_id = o.id order by p.created_at, p.id limit 1) as payment,
                    (select name from order_charge c where c.order_id = o.id and c.kind = 'shipping' limit 1) as shipping,
                    (select count(*) from order_line l where l.order_id = o.id) as \"lines!\"
             from sales_order o
             where ($1::uuid[] is null or o.store_id = any($1)) and ($2::uuid is null or o.store_id = $2) and ($7::text is null or o.search_text ilike $7) and o.search_text ilike all($3)
               and case $4 when 'open' then o.state = 'open'
                           when 'to_ship' then o.state = 'open' and o.fulfillment_status in ('unfulfilled', 'partial') and (o.payment_status not in ('unpaid', 'pending', 'partially_paid', 'refunded')
                                or exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))
                           when 'unpaid' then o.state = 'open' and o.payment_status in ('unpaid', 'pending', 'partially_paid') and (o.fulfillment_status not in ('unfulfilled', 'partial')
                                or not exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))
                           when 'completed' then o.state = 'completed' when 'cancelled' then o.state = 'cancelled'
                           when 'money_left' then (o.payment_status = 'overpaid' or (o.state = 'cancelled' and o.payment_status in ('authorized', 'partially_paid', 'paid', 'partially_refunded'))) else true end
             order by o.placed_at desc, o.id desc limit $5 offset $6",
            visible.as_deref(),
            self.store,
            &words,
            only,
            limit,
            (self.page.max(1) - 1).saturating_mul(limit),
            first
        )
        .fetch_all(&mut *db)
        .await?;
        let total = sqlx::query_scalar!(
            "select count(*) as \"n!\" from sales_order o
             where ($1::uuid[] is null or o.store_id = any($1)) and ($2::uuid is null or o.store_id = $2) and ($5::text is null or o.search_text ilike $5) and o.search_text ilike all($3)
               and case $4 when 'open' then o.state = 'open'
                           when 'to_ship' then o.state = 'open' and o.fulfillment_status in ('unfulfilled', 'partial') and (o.payment_status not in ('unpaid', 'pending', 'partially_paid', 'refunded')
                                or exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))
                           when 'unpaid' then o.state = 'open' and o.payment_status in ('unpaid', 'pending', 'partially_paid') and (o.fulfillment_status not in ('unfulfilled', 'partial')
                                or not exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))
                           when 'completed' then o.state = 'completed' when 'cancelled' then o.state = 'cancelled'
                           when 'money_left' then (o.payment_status = 'overpaid' or (o.state = 'cancelled' and o.payment_status in ('authorized', 'partially_paid', 'paid', 'partially_refunded'))) else true end",
            visible.as_deref(),
            self.store,
            &words,
            only,
            first
        )
        .fetch_one(&mut *db)
        .await?;
        // Only among those that are open, and there are never many of them.
        let n = sqlx::query!(
            "select count(*) filter (where o.fulfillment_status in ('unfulfilled', 'partial') and (o.payment_status not in ('unpaid', 'pending', 'partially_paid', 'refunded')
                        or exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))) as \"to_ship!\",
                    count(*) filter (where o.payment_status in ('unpaid', 'pending', 'partially_paid') and (o.fulfillment_status not in ('unfulfilled', 'partial')
                                or not exists (select from payment p where p.order_id = o.id and p.module_id = 'core.cod'))) as \"unpaid!\"
             from sales_order o where o.state = 'open' and ($1::uuid[] is null or o.store_id = any($1)) and ($2::uuid is null or o.store_id = $2)",
            visible.as_deref(),
            self.store
        )
        .fetch_one(&mut *db)
        .await?;
        // They have an index of their own.
        let money_left = sqlx::query_scalar!(
            "select count(*) as \"n!\" from sales_order o where (o.payment_status = 'overpaid' or (o.state = 'cancelled' and o.payment_status in ('authorized', 'partially_paid', 'paid', 'partially_refunded')))
               and ($1::uuid[] is null or o.store_id = any($1)) and ($2::uuid is null or o.store_id = $2)",
            visible.as_deref(),
            self.store
        )
        .fetch_one(&mut *db)
        .await?;
        Ok(OrderPage { items, total, counts: OrderCounts { to_ship: n.to_ship, unpaid: n.unpaid, money_left } })
    }
}
/// `+380 (67) 123` is looked for as `38067123`, because a phone is kept by its digits.
fn like(word: &str) -> String {
    let digits: String = word.chars().filter(char::is_ascii_digit).collect();
    let phone = digits.len() >= 3 && word.chars().all(|c| c.is_ascii_digit() || "+-().".contains(c));
    let word = if phone { digits } else { word.to_lowercase() };
    format!("%{}%", word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_").replace('\0', ""))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_phone_is_found_however_it_is_written() {
        assert_eq!([super::like("+38(067)"), super::like("UA-1001"), super::like("50%")], ["%38067%", "%ua-1001%", "%50\\%%"]);
        assert_eq!(super::like("1001-2"), "%10012%");
    }
}
