//! The list of products in the admin UI: any filter, stable pages, and the same number of queries for ten
//! products and for a hundred thousand.

use crate::access::{Permission, Scope};
use crate::catalog::invalid;
use crate::error::Result;
use crate::exec::{Query, ReadCtx};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use rc_db::Time;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Empty means everything.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProductFilter {
    /// Words of a name in any language, a SKU, a barcode, a brand. All words must be there.
    pub q: Option<String>,
    /// `draft`, `active` or `archived`. Without it archived products are not shown.
    pub status: Option<String>,
    /// Together with everything inside.
    pub category: Option<Uuid>,
    /// `true`: only those right in the `category`, without what lies in subcategories.
    pub direct: Option<bool>,
    /// `true`: only those that are in no category.
    pub uncategorized: Option<bool>,
    pub brand: Option<Uuid>,
    /// Sold in this store.
    pub store: Option<Uuid>,
    /// Those that have this option, value of an option, attribute or choice of an attribute.
    pub uses: Option<Uuid>,
}

/// Adds conditions for the table `product p`.
fn push_filter(b: &mut QueryBuilder<Postgres>, f: &ProductFilter) {
    match f.status.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => b.push(" and p.status = ").push_bind(s.to_string()),
        None => b.push(" and p.status <> 'archived'"),
    };
    if let Some(brand) = f.brand {
        b.push(" and p.brand_id = ").push_bind(brand);
    }
    if let Some(category) = f.category {
        let inside =
            " and p.id in (select pc.product_id from product_category pc join category c on c.id = pc.category_id where c.path @> array[";
        match f.direct {
            Some(true) => {
                b.push(" and p.id in (select product_id from product_category where category_id = ").push_bind(category).push(")")
            }
            _ => b.push(inside).push_bind(category).push("])"),
        };
    }
    if f.uncategorized == Some(true) {
        b.push(" and not exists (select from product_category pc where pc.product_id = p.id)");
    }
    if let Some(store) = f.store {
        b.push(" and exists (select from product_store s where s.product_id = p.id and s.store_id = ").push_bind(store).push(")");
    }
    if let Some(uses) = f.uses {
        b.push(" and p.id in (select product_id from product_option where option_type_id = ").push_bind(uses);
        b.push(" union all select product_id from variant_option_value where option_value_id = ").push_bind(uses);
        b.push(" union all select product_id from product_attribute where attribute_id = ").push_bind(uses);
        b.push(" union all select product_id from product_attribute where choice_id = ").push_bind(uses).push(")");
    }
    for word in f.q.as_deref().unwrap_or_default().split_whitespace().take(10) {
        let escaped = word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_").replace('\0', "");
        b.push(" and p.search_text ilike ").push_bind(format!("%{escaped}%"));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// The newest first.
    #[default]
    Newest,
    /// Recently changed first.
    Updated,
    /// By name, as the alphabet of its language says.
    Name,
}

pub struct ListProducts {
    pub filter: ProductFilter,
    pub sort: Sort,
    /// `next` of the previous page.
    pub cursor: Option<String>,
    pub limit: i64,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ProductPage {
    pub items: Vec<ProductRow>,
    /// Pass it as `cursor` to get the next page. `null` on the last one.
    pub next: Option<String>,
    /// How many there are in all, but not more than 10000.
    pub total: i64,
    /// There are more than `total`.
    pub total_is_partial: bool,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ProductRow {
    pub id: Uuid,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub brand: Option<String>,
    /// The first picture.
    pub media_id: Option<Uuid>,
    /// Of the first variant.
    pub sku: String,
    pub variants: i64,
    /// By currency.
    pub prices: BTreeMap<String, PriceRange>,
    /// In how many stores it is sold.
    pub stores: i64,
    pub updated_at: Time,
    pub version: i32,
}
#[derive(Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PriceRange {
    pub min: String,
    pub max: String,
}

const COUNT_UP_TO: i64 = 10_000;

/// The place where the previous page has ended: the order, the value it was sorted by, and the id for those that are equal.
#[derive(Serialize, Deserialize)]
struct Cursor(Sort, String, Uuid);
impl Cursor {
    fn read(s: &str) -> Option<Self> {
        serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(s).ok()?).ok()
    }
    fn write(&self) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).unwrap_or_default())
    }
}

impl Query for ListProducts {
    type Output = ProductPage;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<ProductPage> {
        let limit = self.limit.clamp(1, 200);
        let mut db = ctx.db.acquire().await?;
        let (by, order) = match self.sort {
            Sort::Newest => ("''", "p.id desc"),
            Sort::Updated => {
                ("to_char(p.updated_at at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')", "p.updated_at desc, p.id desc")
            }
            Sort::Name => ("p.title", "p.title collate \"und-x-icu\", p.id"),
        };
        let mut b = QueryBuilder::new("");
        let words = self.filter.q.as_deref().is_some_and(|q| q.split_whitespace().any(|w| w.chars().count() > 2));
        if words {
            // Words are found first and sorted after. Left alone, the planner walks through the alphabet instead and
            // hopes to meet fifty matches soon, but all T-shirts stand together near its end.
            b.push("with p as materialized (select p.id, p.title, p.updated_at from product p where true");
            push_filter(&mut b, &self.filter);
            b.push(format!(") select p.id, {by} as place, (select count(*) from p) from p where true"));
        } else {
            b.push(format!("select p.id, {by} as place, null::bigint from product p where true"));
            push_filter(&mut b, &self.filter);
        }
        if let Some(c) = &self.cursor {
            let Cursor(_, place, id) = Cursor::read(c)
                .filter(|c| c.0 == self.sort && (c.0 != Sort::Updated || c.1.parse::<Time>().is_ok()))
                .ok_or_else(|| invalid("bad_cursor", "cursor", "take it from the previous page"))?;
            match self.sort {
                Sort::Newest => b.push(" and p.id < ").push_bind(id),
                Sort::Updated => {
                    b.push(" and (p.updated_at, p.id) < (").push_bind(place).push("::text::timestamptz, ").push_bind(id).push(")")
                }
                Sort::Name => {
                    b.push(" and (p.title collate \"und-x-icu\", p.id) > (").push_bind(place).push("::text, ").push_bind(id).push(")")
                }
            };
        }
        b.push(format!(" order by {order} limit ")).push_bind(limit + 1);
        let rows_found = b.build().persistent(false).fetch_all(&mut *db).await?;
        let counted: Option<i64> = rows_found.first().map(|r| r.try_get(2)).transpose()?.flatten();
        let total = match counted {
            Some(n) => n,
            // Everything is already here, and looking through the whole shop once more would double the time.
            None if self.cursor.is_none() && rows_found.len() as i64 <= limit => rows_found.len() as i64,
            None => count(&mut db, &self.filter).await?,
        };
        let mut found: Vec<(Uuid, String)> =
            rows_found.iter().map(|r| Ok::<_, sqlx::Error>((r.try_get(0)?, r.try_get(1)?))).collect::<Result<_, _>>()?;
        let more = found.len() as i64 > limit;
        found.truncate(limit as usize);
        let next = found.last().filter(|_| more).map(|(id, place)| Cursor(self.sort, place.clone(), *id).write());
        let ids: Vec<Uuid> = found.into_iter().map(|f| f.0).collect();
        Ok(ProductPage { items: rows(&mut db, &ids).await?, next, total: total.min(COUNT_UP_TO), total_is_partial: total > COUNT_UP_TO })
    }
}

/// Up to one more than is shown: enough to know that there are more.
async fn count(db: &mut PgConnection, filter: &ProductFilter) -> Result<i64> {
    let mut b = QueryBuilder::new("select count(*) from (select from product p where true");
    push_filter(&mut b, filter);
    b.push(" limit ").push_bind(COUNT_UP_TO + 1).push(") x");
    Ok(b.build_query_scalar().persistent(false).fetch_one(db).await?)
}

async fn rows(db: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<ProductRow>> {
    let mut all: HashMap<Uuid, ProductRow> = sqlx::query!(
        "select p.id as \"id!\", p.title as \"title!\", p.kind as \"kind!\", p.status as \"status!\", p.updated_at as \"updated_at!\", p.version as \"version!\", b.name as \"brand?\",
                (select m.media_id from product_media m join media x on x.id = m.media_id and x.kind = 'image'
                   where m.product_id = p.id order by m.position, m.media_id limit 1) as media_id,
                (select sku from variant v where v.product_id = p.id order by position, id limit 1) as sku,
                (select count(*) from variant v where v.product_id = p.id) as \"variants!\",
                (select count(*) from product_store s where s.product_id = p.id) as \"stores!\"
         from product p left join brand b on b.id = p.brand_id where p.id = any($1)",
        ids
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|r| {
        let row = ProductRow {
            id: r.id,
            title: r.title,
            kind: r.kind,
            status: r.status,
            brand: r.brand,
            media_id: r.media_id,
            sku: r.sku.unwrap_or_default(),
            variants: r.variants,
            prices: BTreeMap::new(),
            stores: r.stores,
            updated_at: r.updated_at,
            version: r.version,
        };
        (r.id, row)
    })
    .collect();
    let prices = sqlx::query!(
        "select v.product_id, l.currency as \"currency!: String\", trim_scale(min(p.amount))::text as \"min!\", trim_scale(max(p.amount))::text as \"max!\"
         from variant v join price p on p.variant_id = v.id and p.min_qty = 1 join price_list l on l.id = p.price_list_id and l.kind = 'base'
         where v.product_id = any($1) group by 1, 2",
        ids
    );
    for p in prices.fetch_all(db).await? {
        if let Some(row) = all.get_mut(&p.product_id) {
            row.prices.insert(p.currency, PriceRange { min: p.min, max: p.max });
        }
    }
    Ok(ids.iter().filter_map(|id| all.remove(id)).collect())
}

/// Ids of everything that matches: for "select all" before a bulk action.
pub struct ProductIds {
    pub filter: ProductFilter,
}
impl Query for ProductIds {
    type Output = Vec<Uuid>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<Uuid>> {
        matching(&mut *ctx.db.acquire().await?, &self.filter, None, i64::MAX).await
    }
}
/// In the order of creation, so that work on all of them can go on from any place.
pub(crate) async fn matching(db: &mut PgConnection, filter: &ProductFilter, after: Option<Uuid>, limit: i64) -> Result<Vec<Uuid>> {
    let mut b = QueryBuilder::new("select p.id from product p where true");
    push_filter(&mut b, filter);
    if let Some(a) = after {
        b.push(" and p.id > ").push_bind(a);
    }
    b.push(" order by p.id limit ").push_bind(limit);
    Ok(b.build_query_scalar().persistent(false).fetch_all(db).await?)
}
