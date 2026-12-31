//! What the storefront reads instead of looking through the whole catalogue: `category_listing`, `product_price` and
//! addresses. Every command keeps them right. An older version of the program knew nothing of them, and it may have
//! worked with this very database a moment ago: after a rollback, or while an upgrade was going on. So every start
//! of the program looks for what has fallen behind.

use super::address::{CATEGORY, NewAddresses, PRODUCT, Page, keep};
use super::{languages, product, read_labels};
use crate::access::{Permission, Scope, Who};
use crate::error::Result;
use crate::exec::{App, Command, Ctx};
use crate::queue::{self, NewJob};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) async fn refresh(db: &mut PgConnection, ids: &[Uuid]) -> Result<()> {
    listing(&mut *db, ids).await?;
    prices(db, ids).await
}
/// Where the storefront shows it.
async fn listing(db: &mut PgConnection, ids: &[Uuid]) -> Result<()> {
    sqlx::query!(
        "with want as (select s.store_id, c.category_id, p.id, c.position, s.available_from, s.available_until
                       from product p join product_store s on s.product_id = p.id join product_category c on c.product_id = p.id
                       where p.id = any($1) and p.status = 'active'),
              gone as (delete from category_listing l where l.product_id = any($1)
                       and not exists (select from want w where w.store_id = l.store_id and w.category_id = l.category_id and w.id = l.product_id))
         insert into category_listing as l select * from want
         on conflict (store_id, category_id, product_id) do update
           set position = excluded.position, available_from = excluded.available_from, available_until = excluded.available_until
           where (l.position, l.available_from, l.available_until) is distinct from (excluded.position, excluded.available_from, excluded.available_until)",
        ids
    )
    .execute(db)
    .await?;
    Ok(())
}
async fn prices(db: &mut PgConnection, ids: &[Uuid]) -> Result<()> {
    sqlx::query!(
        "with want as (select x.price_list_id, v.product_id, min(x.amount) as min, max(x.amount) as max,
                              (array_agg(x.compare_at order by x.amount, v.position, v.id))[1] as compare_at, p.tax_class_id
                       from product p join variant v on v.product_id = p.id join price x on x.variant_id = v.id and x.min_qty = 1
                       where p.id = any($1) and v.status = 'active' group by x.price_list_id, v.product_id, p.id),
              gone as (delete from product_price p where p.product_id = any($1)
                       and not exists (select from want w where w.price_list_id = p.price_list_id and w.product_id = p.product_id))
         insert into product_price as p select * from want
         on conflict (price_list_id, product_id) do update
           set min = excluded.min, max = excluded.max, compare_at = excluded.compare_at, tax_class_id = excluded.tax_class_id
           where (p.min, p.max, p.compare_at, p.tax_class_id) is distinct from (excluded.min, excluded.max, excluded.compare_at, excluded.tax_class_id)",
        ids
    )
    .execute(db)
    .await?;
    Ok(())
}

pub const MEND: &str = "catalog.mend";
pub async fn mend_later(app: &App) -> Result<()> {
    queue::enqueue(&mut *app.db.acquire().await?, NewJob::new(MEND, json!({})).unique("all")).await.map(|_| ())
}
/// Finds what has fallen behind and brings it in line. Returns how many things there were.
pub async fn mend(app: &App, who: &Who) -> Result<usize> {
    const PORTION: usize = 200;
    // Nobody waits for it, so it does not need all processors. Besides, processes that share the work need shared
    // memory, and in a container there may be too little of it.
    let mut quiet = app.db.begin().await?;
    sqlx::query("set local max_parallel_workers_per_gather = 0").execute(&mut *quiet).await?;
    let categories = sqlx::query_scalar!(
        "select distinct s.category_id from category_store s join category_translation t using (category_id)
         where not exists (select from url_canonical u where u.entity_id = s.category_id and u.store_id = s.store_id and u.locale = t.locale)"
    )
    .fetch_all(&mut *quiet)
    .await?;
    let products = sqlx::query_scalar!(
        "with listing as (select s.store_id, c.category_id, p.id as product_id, c.position, s.available_from, s.available_until
                          from product p join product_store s on s.product_id = p.id join product_category c on c.product_id = p.id where p.status = 'active'),
              prices as (select x.price_list_id, v.product_id, min(x.amount) as min, max(x.amount) as max,
                                (array_agg(x.compare_at order by x.amount, v.position, v.id))[1] as compare_at, p.tax_class_id
                         from product p join variant v on v.product_id = p.id join price x on x.variant_id = v.id and x.min_qty = 1
                         where v.status = 'active' group by x.price_list_id, v.product_id, p.id)
         select product_id from (table listing except table category_listing) a
         union select product_id from (table category_listing except table listing) b
         union select product_id from (table prices except table product_price) c
         union select product_id from (table product_price except table prices) d
         union select s.product_id from product_store s join product_translation t using (product_id)
               where not exists (select from url_canonical u where u.entity_id = s.product_id and u.store_id = s.store_id and u.locale = t.locale)
         order by 1"
    )
    .fetch_all(&mut *quiet)
    .await?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    quiet.commit().await?;
    if !categories.is_empty() {
        app.execute(who, &MendPortion { ids: categories.clone(), kind: CATEGORY }).await?;
    }
    for ids in products.chunks(PORTION) {
        app.execute(who, &MendPortion { ids: ids.to_vec(), kind: PRODUCT }).await?;
    }
    Ok(categories.len() + products.len())
}

/// Repeating is harmless, so a portion does not remember whether it has been done.
struct MendPortion {
    ids: Vec<Uuid>,
    kind: &'static str,
}
impl Command for MendPortion {
    type Output = ();
    const NAME: &'static str = "catalog.mend";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // Locked first: somebody may be saving one of them right now.
        if self.kind == CATEGORY {
            super::category::lock_tree(&mut *ctx.db).await?;
        } else {
            sqlx::query!("select id from product where id = any($1) order by id for update", &self.ids).fetch_all(&mut *ctx.db).await?;
        }
        let pages = sqlx::query!(
            "select e.id as \"id!\", array(select store_id from page_store where entity_id = e.id) as \"stores!: Vec<Uuid>\",
                    coalesce((select jsonb_object_agg(locale, name) from category_translation where category_id = e.id),
                             (select jsonb_object_agg(locale, name) from product_translation where product_id = e.id)) as names
             from unnest($1::uuid[]) e(id)",
            &self.ids
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        for p in &pages {
            let names = p.names.clone().map(read_labels).unwrap_or_default();
            let names = names.iter().map(|(l, n)| (l.as_str(), n.as_str())).collect();
            keep(&mut *ctx.db, &Page { kind: self.kind, id: p.id, stores: &p.stores, names }, &NewAddresses::new()).await?;
        }
        if self.kind == PRODUCT {
            let l = languages(&mut *ctx.db).await?;
            product::refresh(&mut *ctx.db, &l.main, &self.ids).await?;
        }
        Ok(())
    }
}
