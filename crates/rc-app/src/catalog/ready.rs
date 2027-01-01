//! What the storefront reads instead of looking through the whole catalogue: `product_price`, words for the search and
//! addresses. Every command keeps them right. An older version of the program knew nothing of them, and it may have
//! worked with this very database a moment ago: after a rollback, or while an upgrade was going on. So every start
//! of the program looks for what has fallen behind.

use super::address::{BRAND, CATEGORY, NewAddresses, PRODUCT, Page, keep};
use super::{languages, product, read_labels};
use crate::access::{Permission, Scope, Who};
use crate::error::Result;
use crate::exec::{App, Command, Ctx};
use crate::queue::{self, NewJob};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) async fn refresh(db: &mut PgConnection, ids: &[Uuid]) -> Result<()> {
    prices(&mut *db, ids).await?;
    changed(db, ids).await
}
/// Tells every process that these products are not what they were: see `storefront::stock`.
pub(crate) async fn changed(db: &mut PgConnection, ids: &[Uuid]) -> Result<()> {
    sqlx::query!(
        "insert into product_change (product_id, changed) select id, pg_current_xact_id() from unnest($1::uuid[]) id order by id
         on conflict (product_id) do update set changed = excluded.changed",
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
    // Numbers of transactions begin anew in a database that has been restored from a copy. Those of the old one are of
    // the future here, and would look like news forever.
    sqlx::query!("delete from product_change where changed >= pg_snapshot_xmax(pg_current_snapshot())").execute(&app.db).await?;
    crate::content::layout::forget_orphans(&app.db).await?;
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
        "with prices as (select x.price_list_id, v.product_id, min(x.amount) as min, max(x.amount) as max,
                                (array_agg(x.compare_at order by x.amount, v.position, v.id))[1] as compare_at, p.tax_class_id
                         from product p join variant v on v.product_id = p.id join price x on x.variant_id = v.id and x.min_qty = 1
                         where v.status = 'active' group by x.price_list_id, v.product_id, p.id)
         select product_id from (table prices except table product_price) c
         union select product_id from (table product_price except table prices) d
         union select s.product_id from product_store s join product_translation t using (product_id)
               where not exists (select from url_canonical u where u.entity_id = s.product_id and u.store_id = s.store_id and u.locale = t.locale)
         union select t.product_id from product_translation t join product p on p.id = t.product_id
               left join product_words w on w.product_id = t.product_id and w.locale = t.locale where w.version is distinct from p.version
         order by 1"
    )
    .fetch_all(&mut *quiet)
    .await?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let brands = sqlx::query_scalar!(
        "select id from brand b where exists (select from store s where not exists (select from url_canonical u where u.entity_id = b.id and u.store_id = s.id))"
    )
    .fetch_all(&mut *quiet)
    .await?;
    quiet.commit().await?;
    if !categories.is_empty() {
        app.execute(who, &MendPortion { ids: categories.clone(), kind: CATEGORY }).await?;
    }
    for (kind, all) in [(PRODUCT, &products), (BRAND, &brands)] {
        for ids in all.chunks(PORTION) {
            app.execute(who, &MendPortion { ids: ids.to_vec(), kind }).await?;
        }
    }
    Ok(categories.len() + products.len() + brands.len())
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
        let ids = &self.ids;
        match self.kind {
            CATEGORY => super::category::lock_tree(&mut *ctx.db).await?,
            BRAND => {
                _ = sqlx::query!("select id from brand where id = any($1) order by id for update", ids).fetch_all(&mut *ctx.db).await?
            }
            _ => _ = sqlx::query!("select id from product where id = any($1) order by id for update", ids).fetch_all(&mut *ctx.db).await?,
        }
        let l = languages(&mut *ctx.db).await?;
        let pages = sqlx::query!(
            "select e.id as \"id!\", array(select store_id from page_store where entity_id = e.id) as \"stores!: Vec<Uuid>\",
                    coalesce((select jsonb_object_agg(locale, name) from category_translation where category_id = e.id),
                             (select jsonb_object_agg(locale, name) from product_translation where product_id = e.id),
                             (select jsonb_build_object(coalesce((select locale::text from url_canonical where entity_id = b.id limit 1), $2::text), b.name)
                              from brand b where b.id = e.id)) as names
             from unnest($1::uuid[]) e(id)",
            ids,
            l.main
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        for p in &pages {
            let names = p.names.clone().map(read_labels).unwrap_or_default();
            let names = names.iter().map(|(l, n)| (l.as_str(), n.as_str())).collect();
            keep(&mut *ctx.db, &Page { kind: self.kind, id: p.id, stores: &p.stores, names }, &NewAddresses::new()).await?;
        }
        if self.kind == PRODUCT {
            product::refresh(&mut *ctx.db, &l.main, &self.ids).await?;
            crate::search::refresh(&mut *ctx.db, &l.main, &self.ids).await?;
        }
        Ok(())
    }
}
