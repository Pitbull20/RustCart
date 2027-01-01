//! How many things there are. The number is changed only here and by orders, and every change leaves a line in the
//! journal, so the owner can always find out where a thing has gone.

use crate::access::{Permission, Scope};
use crate::catalog::{announce, diff, invalid, number, optional_text, read_labels, signed_number};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_db::Time;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::HashMap;
use uuid::Uuid;

/// As many as `numeric(14,3)` holds and nobody has.
const MOST: i64 = 10_000_000_000;

/// Of one variant, in all places together.
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct StockLevel {
    /// `null`: nobody counts them, and it is always on sale.
    pub on_hand: Option<String>,
    /// Promised to customers, but not sent yet.
    pub reserved: String,
    /// What can still be sold.
    pub available: Option<String>,
    /// How many may be sold before they come.
    pub backorder: String,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct StockRow {
    pub variant: Uuid,
    pub product: Uuid,
    pub title: String,
    pub sku: String,
    /// Values of options by languages, in the order of options.
    #[schema(value_type = Vec<std::collections::BTreeMap<String, String>>)]
    pub options: Vec<crate::catalog::Labels>,
    pub media_id: Option<Uuid>,
    #[serde(flatten)]
    pub level: StockLevel,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StockFilter {
    #[default]
    All,
    /// Nothing is left.
    Out,
    /// Five or less.
    Few,
    /// Promised more than there is.
    Short,
    Uncounted,
}
pub struct ListStock {
    /// Words of a name in any language, a SKU, a barcode.
    pub q: String,
    pub only: StockFilter,
    pub product: Option<Uuid>,
    pub page: i64,
    pub limit: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct StockPage {
    pub items: Vec<StockRow>,
    pub total: i64,
}
impl Query for ListStock {
    type Output = StockPage;
    const PERMISSION: Permission = Permission::StockRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<StockPage> {
        let words: Vec<String> = self
            .q
            .split_whitespace()
            .take(10)
            .map(|w| format!("%{}%", w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_").replace('\0', "")))
            .collect();
        let only = match self.only {
            StockFilter::All => "",
            StockFilter::Out => "out",
            StockFilter::Few => "few",
            StockFilter::Short => "short",
            StockFilter::Uncounted => "uncounted",
        };
        // As many as one product may have.
        let limit = self.limit.clamp(1, 500);
        let rows = sqlx::query!(
            "with f as materialized (
                select v.id, v.product_id, v.sku, v.position, p.title, v.track_stock, s.on_hand, s.reserved, s.backorder
                from variant v join product p on p.id = v.product_id
                left join lateral (select sum(l.on_hand) as on_hand, sum(l.reserved) as reserved, sum(l.backorder_limit) as backorder
                                   from stock_level l where l.variant_id = v.id) s on true
                where p.status <> 'archived' and p.kind = 'physical' and ($2::uuid is null or p.id = $2)
                  and not exists (select from unnest($1::text[]) w where p.search_text not ilike w)
                  and case $3 when 'out' then v.track_stock and coalesce(s.on_hand - s.reserved, 0) <= 0
                              when 'few' then v.track_stock and coalesce(s.on_hand - s.reserved, 0) between 0.001 and 5
                              when 'short' then v.track_stock and s.reserved > s.on_hand
                              when 'uncounted' then not v.track_stock else true end)
             select f.id as \"id!\", f.product_id as \"product!\", f.sku as \"sku!\", f.title as \"title!\", f.track_stock as \"counted!\",
                    trim_scale(coalesce(f.on_hand, 0))::text as \"on_hand!\", trim_scale(coalesce(f.reserved, 0))::text as \"reserved!\",
                    trim_scale(coalesce(f.on_hand - f.reserved, 0))::text as \"available!\", trim_scale(coalesce(f.backorder, 0))::text as \"backorder!\",
                    (select coalesce(jsonb_agg(x.label order by o.position, o.option_type_id), '[]') from variant_option_value y
                     join option_value x on x.id = y.option_value_id join product_option o on o.product_id = f.product_id and o.option_type_id = y.option_type_id
                     where y.variant_id = f.id) as \"options!\",
                    (select m.media_id from product_media m left join variant_media w on w.variant_id = f.id and w.media_id = m.media_id
                     where m.product_id = f.product_id order by w.media_id is null, m.position, m.media_id limit 1) as media_id,
                    (select count(*) from f) as \"total!\"
             from f order by f.title collate \"und-x-icu\", f.product_id, f.position, f.id limit $4 offset $5",
            &words,
            self.product,
            only,
            limit,
            (self.page.clamp(1, 100_000) - 1) * limit
        )
        .fetch_all(ctx.db)
        .await?;
        let total = rows.first().map_or(0, |r| r.total);
        let items = rows.into_iter().map(|r| StockRow {
            variant: r.id,
            product: r.product,
            title: r.title,
            sku: r.sku,
            options: r.options.as_array().into_iter().flatten().cloned().map(read_labels).collect(),
            media_id: r.media_id,
            level: StockLevel {
                on_hand: r.counted.then_some(r.on_hand),
                reserved: r.reserved,
                available: r.counted.then_some(r.available),
                backorder: r.backorder,
            },
        });
        Ok(StockPage { items: items.collect(), total })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Somebody has counted them.
    #[default]
    Correction,
    /// New ones have come.
    Receipt,
    Import,
}
impl Reason {
    fn key(self) -> &'static str {
        match self {
            Reason::Correction => "correction",
            Reason::Receipt => "receipt",
            Reason::Import => "import",
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct StockChange {
    /// How many there are. `null`: do not count them any more.
    pub on_hand: Option<String>,
    /// Or how many have come or gone: `-2`.
    pub delta: Option<String>,
    /// What the person has seen in `on_hand`, also `null`. If it has changed since then, nothing is written over it.
    #[serde(deserialize_with = "crate::catalog::given", skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub seen: Option<Option<String>>,
    pub backorder: Option<String>,
    pub reason: Reason,
    pub note: String,
}
/// What is counted in one place for now. Several places come together with orders, which have to choose one.
pub struct SetStock {
    pub variant: Uuid,
    pub change: StockChange,
}
impl Command for SetStock {
    type Output = StockLevel;
    const NAME: &'static str = "stock.set";
    const PERMISSION: Permission = Permission::StockWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<StockLevel> {
        Ok(set(ctx, self.variant, &self.change).await?.0)
    }
}
/// `true` if something has really changed.
pub(crate) async fn set(ctx: &mut Ctx<'_>, variant: Uuid, c: &StockChange) -> Result<(StockLevel, bool)> {
    // `was` is there even if nobody has been counting for a while.
    let (before, was) = level(&mut *ctx.db, variant, true).await?;
    if let Some(seen) = &c.seen
        && before.on_hand.as_deref().map(decimal) != seen.as_deref().map(decimal)
    {
        return Err(AppError::conflict("stale", "the number has changed since you have seen it"));
    }
    let now = match (&c.on_hand, &c.delta) {
        (Some(_), Some(_)) => return Err(invalid("bad_value", "delta", "either the number or the change")),
        // Nobody minds if there are fewer than nothing for a while: the next count will put it right. Until then the same
        // number comes back from a form or a file where something else has been changed.
        (Some(n), None) => {
            Some(signed_number("on_hand", n, 3, MOST).and_then(|m| if m == was { Ok(m) } else { number("on_hand", n, 3, MOST) })?)
        }
        (None, Some(d)) => Some(was.saturating_add(signed_number("delta", d, 3, MOST)?)),
        (None, None) => None,
    };
    let backorder = c.backorder.as_deref().map(|b| number("backorder", b, 3, MOST)).transpose()?;
    let note = optional_text("note", &c.note, 500)?;
    let switched = sqlx::query!("update variant set track_stock = $2 where id = $1 and track_stock <> $2", variant, now.is_some())
        .execute(&mut *ctx.db)
        .await?
        .rows_affected();
    if let Some(now) = now {
        let place = main_location(&mut *ctx.db, variant).await?;
        let delta = now.saturating_sub(was);
        sqlx::query!(
            "insert into stock_level (variant_id, location_id, on_hand, backorder_limit) values ($1, $2, $3, coalesce($4, 0))
             on conflict (variant_id, location_id) do update set on_hand = stock_level.on_hand + excluded.on_hand, backorder_limit = coalesce($4, stock_level.backorder_limit)",
            variant,
            place,
            delta as Decimal,
            backorder as Option<Decimal>
        )
        .execute(&mut *ctx.db)
        .await?;
        if !delta.is_zero() {
            let (kind, id) = ctx.who.actor.audit();
            let actor = id.map_or(kind.to_string(), |id| format!("{kind}:{id}"));
            sqlx::query!(
                "insert into stock_movement (id, variant_id, location_id, delta, reason, note, actor, at) values ($1, $2, $3, $4, $5, $6, $7, $8)",
                Uuid::now_v7(),
                variant,
                place,
                delta as Decimal,
                c.reason.key(),
                note,
                actor,
                ctx.now as _
            )
            .execute(&mut *ctx.db)
            .await?;
        }
    }
    if switched > 0 && now.is_some() {
        promise(&mut *ctx.db, variant).await?;
    }
    let (after, _) = level(&mut *ctx.db, variant, false).await?;
    let changes = diff(&serde_json::to_value(&before)?, &serde_json::to_value(&after)?);
    let changed = !changes.is_empty();
    if changed {
        announce(ctx, SetStock::NAME, ("stock", variant), changes).await?;
    } else {
        ctx.nothing_changed()?;
    }
    Ok((after, changed))
}
/// Somebody has begun to count, and some of what lies on the shelf is already sold: orders wait for it. Otherwise it would
/// be sold once more.
async fn promise(db: &mut PgConnection, variant: Uuid) -> Result<()> {
    let place = main_location(&mut *db, variant).await?;
    sqlx::query("select set_config('rustcart.old_promise', 'on', true)").execute(&mut *db).await?;
    sqlx::query!(
        "insert into stock_reservation (order_line_id, location_id, variant_id, qty)
         select l.id, $2, $1, l.qty - s.sent - r.held from order_line l join sales_order o on o.id = l.order_id and o.state = 'open'
         cross join lateral (select coalesce(sum(x.qty), 0) as sent from shipment_line x join shipment p on p.id = x.shipment_id
                             where x.order_line_id = l.id and p.state not in ('cancelled', 'failed', 'returned')) s
         cross join lateral (select coalesce(sum(h.qty), 0) as held from stock_reservation h where h.order_line_id = l.id) r
         where l.variant_id = $1 and l.product_kind = 'physical' and l.qty - s.sent - r.held > 0
         on conflict (order_line_id, location_id) do update set qty = stock_reservation.qty + excluded.qty",
        variant,
        place
    )
    .execute(&mut *db)
    .await?;
    sqlx::query("select set_config('rustcart.old_promise', '', true)").execute(db).await?;
    Ok(())
}
fn decimal(text: &str) -> Decimal {
    text.trim().parse().unwrap_or_default()
}
/// `lock`: others who change the same one wait. Orders do the same, so nothing is sold twice.
async fn level(db: &mut PgConnection, variant: Uuid, lock: bool) -> Result<(StockLevel, Decimal)> {
    if lock {
        sqlx::query!("select id from variant where id = $1 for no key update", variant).fetch_optional(&mut *db).await?;
    }
    let r = sqlx::query!(
        "select v.track_stock, trim_scale(coalesce(sum(l.on_hand), 0))::text as \"on_hand!\", trim_scale(coalesce(sum(l.reserved), 0))::text as \"reserved!\",
                trim_scale(coalesce(sum(l.on_hand - l.reserved), 0))::text as \"available!\", trim_scale(coalesce(sum(l.backorder_limit), 0))::text as \"backorder!\"
         from variant v left join stock_level l on l.variant_id = v.id where v.id = $1 group by v.id",
        variant
    )
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("variant"))?;
    let there = decimal(&r.on_hand);
    let level = StockLevel {
        on_hand: r.track_stock.then_some(r.on_hand),
        reserved: r.reserved,
        available: r.track_stock.then_some(r.available),
        backorder: r.backorder,
    };
    Ok((level, there))
}
/// The first place of whoever sells it. Only things have places: a file or a service cannot run out.
pub(crate) async fn main_location(db: &mut PgConnection, variant: Uuid) -> Result<Uuid> {
    let of = sqlx::query!("select p.vendor_id, p.kind from variant v join product p on p.id = v.product_id where v.id = $1", variant)
        .fetch_one(&mut *db)
        .await?;
    if of.kind != "physical" {
        return Err(invalid("not_counted", "on_hand", "only physical things are counted"));
    }
    let first = sqlx::query_scalar!(
        "select id from stock_location where vendor_id = $1 order by enabled desc, priority desc, id limit 1",
        of.vendor_id
    );
    if let Some(id) = first.fetch_optional(&mut *db).await? {
        return Ok(id);
    }
    // With the id of the vendor: if two people begin to count at once, the second one finds the place of the first.
    sqlx::query!("insert into stock_location (id, vendor_id, name) values ($1, $1, 'Main') on conflict (id) do nothing", of.vendor_id)
        .execute(db)
        .await?;
    Ok(of.vendor_id)
}

/// How many there are of every variant of these products that is counted.
pub(crate) async fn counted(db: &mut PgConnection, products: &[Uuid]) -> Result<HashMap<Uuid, String>> {
    let rows = sqlx::query!(
        "select v.id, trim_scale(coalesce((select sum(on_hand) from stock_level l where l.variant_id = v.id), 0))::text as \"n!\"
         from variant v join product p on p.id = v.product_id and p.kind = 'physical' where p.id = any($1) and v.track_stock",
        products
    );
    Ok(rows.fetch_all(db).await?.into_iter().map(|r| (r.id, r.n)).collect())
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct StockMovement {
    pub at: Time,
    pub delta: String,
    /// `sale`, `return`, `receipt`, `correction`, `transfer` or `import`.
    pub reason: String,
    pub note: String,
    /// Who has done it, if it was a person.
    pub staff: Option<String>,
}
/// The latest ones first.
pub struct ListMovements {
    pub variant: Uuid,
}
impl Query for ListMovements {
    type Output = Vec<StockMovement>;
    const PERMISSION: Permission = Permission::StockRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<StockMovement>> {
        Ok(sqlx::query_as!(
            StockMovement,
            "select m.at as \"at!: Time\", trim_scale(m.delta)::text as \"delta!\", m.reason, m.note,
                    (select u.name from staff_user u where m.actor = 'staff:' || u.id) as staff
             from stock_movement m where m.variant_id = $1 order by m.at desc, m.id desc limit 100",
            self.variant
        )
        .fetch_all(ctx.db)
        .await?)
    }
}
