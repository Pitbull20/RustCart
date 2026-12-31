//! Base prices: the ones written in the product itself, one for each currency of the shop.

use super::{invalid, number};
use crate::error::Result;
use rc_db::Time;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Amounts are strings: `"149.90"`. JSON numbers would pass through binary fractions on their way.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PriceView {
    pub amount: String,
    /// The old price that is crossed out next to it.
    #[serde(default)]
    pub compare_at: Option<String>,
}
/// Prices by currency.
pub type Prices = BTreeMap<String, PriceView>;

/// Every currency of the shop has a base list; called when a store begins to sell in it.
pub(crate) async fn ensure_list(db: &mut PgConnection, currency: &str) -> Result<()> {
    sqlx::query!(
        "insert into price_list (id, code, name, kind, currency) values ($1, 'base-' || lower($2::text), 'Base ' || $2::text, 'base', $2::text)
         on conflict do nothing",
        Uuid::now_v7(),
        currency
    )
    .execute(db)
    .await?;
    Ok(())
}
/// Base lists by currency.
pub(crate) async fn lists(db: &mut PgConnection) -> Result<BTreeMap<String, Uuid>> {
    Ok(sqlx::query!("select currency as \"currency: String\", id from price_list where kind = 'base'")
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|r| (r.currency, r.id))
        .collect())
}

/// One new price. `None` removes it.
pub(crate) struct NewPrice {
    pub variant: Uuid,
    pub list: Uuid,
    pub price: Option<(Decimal, Option<Decimal>)>,
}
pub(crate) fn parse(at: &str, p: &PriceView) -> Result<(Decimal, Option<Decimal>)> {
    const MAX: i64 = 10_000_000_000_000;
    let amount = number(format!("{at}.amount"), &p.amount, 6, MAX)?;
    let old =
        p.compare_at.as_deref().filter(|c| !c.trim().is_empty()).map(|c| number(format!("{at}.compare_at"), c, 6, MAX)).transpose()?;
    if old.is_some_and(|o| o <= amount) {
        return Err(invalid("old_price_is_lower", format!("{at}.compare_at"), "the crossed out price must be higher"));
    }
    Ok((amount, old))
}

/// The only place that writes base prices, so the history cannot be forgotten.
pub(crate) async fn set(db: &mut PgConnection, now: Time, prices: &[NewPrice]) -> Result<()> {
    let variants: Vec<Uuid> = prices.iter().map(|p| p.variant).collect();
    let lists: Vec<Uuid> = prices.iter().map(|p| p.list).collect();
    let amounts: Vec<Option<Decimal>> = prices.iter().map(|p| p.price.map(|x| x.0)).collect();
    let old: Vec<Option<Decimal>> = prices.iter().map(|p| p.price.and_then(|x| x.1)).collect();
    // A crossed out price is a promise of the owner, not a price, so changing it alone is not history.
    // `now` is when the command began. Another one may have begun later and finished earlier, so a new line
    // always goes after the last one.
    sqlx::query!(
        "insert into price_history (variant_id, price_list_id, min_qty, amount, effective_from)
         select n.v, n.l, 1, n.a, greatest($4::timestamptz, h.last + interval '1 microsecond')
         from unnest($1::uuid[], $2::uuid[], $3::numeric[]) n(v, l, a)
         left join price p on p.variant_id = n.v and p.price_list_id = n.l and p.min_qty = 1
         left join lateral (select max(effective_from) as last from price_history x
                            where x.variant_id = n.v and x.price_list_id = n.l and x.min_qty = 1) h on true
         where p.amount is distinct from n.a",
        &variants,
        &lists,
        &amounts as _,
        now
    )
    .execute(&mut *db)
    .await?;
    sqlx::query!(
        "delete from price p using unnest($1::uuid[], $2::uuid[], $3::numeric[]) n(v, l, a)
         where p.variant_id = n.v and p.price_list_id = n.l and p.min_qty = 1 and n.a is null",
        &variants,
        &lists,
        &amounts as _
    )
    .execute(&mut *db)
    .await?;
    sqlx::query!(
        "insert into price (variant_id, price_list_id, amount, compare_at)
         select v, l, a, o from unnest($1::uuid[], $2::uuid[], $3::numeric[], $4::numeric[]) n(v, l, a, o) where a is not null
         on conflict (variant_id, price_list_id, min_qty) do update set amount = excluded.amount, compare_at = excluded.compare_at
         where (price.amount, price.compare_at) is distinct from (excluded.amount, excluded.compare_at)",
        &variants,
        &lists,
        &amounts as _,
        &old as _
    )
    .execute(db)
    .await?;
    Ok(())
}
