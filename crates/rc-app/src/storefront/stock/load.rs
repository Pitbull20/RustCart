//! From the database to the memory.

use super::{Cheapest, Draft, Facet, OnSale};
use crate::error::{AppError, Result};
use sqlx::PgConnection;
use std::collections::HashMap;
use uuid::Uuid;

/// Numbers of transactions, see `product_change`.
pub(super) struct News {
    /// All transactions with smaller numbers have finished.
    pub horizon: u64,
    pub changed: Vec<(Uuid, u64)>,
}
/// Since `from`, or nothing but the horizon and what is after it already.
///
/// Asked before the data itself is read: what changes in between will be in the news of the next time.
pub(super) async fn changes(db: &mut PgConnection, from: Option<u64>) -> Result<News> {
    let rows = sqlx::query!(
        "select h.horizon::text as \"horizon!\", c.product_id as \"product_id?\", c.changed::text as changed
         from (select pg_snapshot_xmin(pg_current_snapshot()) as horizon) h
         left join product_change c on c.changed >= coalesce($1::text::xid8, h.horizon)",
        from.map(|n| n.to_string())
    )
    .fetch_all(db)
    .await?;
    let number = |n: &str| n.parse::<u64>().map_err(AppError::internal);
    let horizon = rows.first().map_or(Ok(0), |r| number(&r.horizon))?;
    let changed = rows.iter().filter_map(|r| Some((r.product_id?, r.changed.as_deref()?)));
    Ok(News { horizon, changed: changed.map(|(id, n)| Ok((id, number(n)?))).collect::<Result<_>>()? })
}

pub(super) async fn all(db: &mut PgConnection) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar!("select id from product where status = 'active' order by id").fetch_all(db).await?)
}

/// Those of them that are on sale somewhere.
pub(super) async fn load(db: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<Draft>> {
    let mut drafts: HashMap<Uuid, Draft> = HashMap::with_capacity(ids.len());
    let rows = sqlx::query!(
        "select s.product_id, s.store_id, s.available_from, s.available_until, p.brand_id,
                array(select t.locale::text from product_translation t where t.product_id = p.id) as \"locales!\"
         from product_store s join product p on p.id = s.product_id where s.product_id = any($1) and p.status = 'active'",
        ids
    );
    for r in rows.fetch_all(&mut *db).await? {
        let d = drafts.entry(r.product_id).or_insert_with(|| Draft { id: r.product_id, locales: r.locales, ..Default::default() });
        d.stores.push(OnSale { store: r.store_id, from: r.available_from, until: r.available_until });
        d.facets = r.brand_id.map(Facet::Brand).into_iter().collect();
    }
    let rows = sqlx::query!("select product_id, category_id, position from product_category where product_id = any($1)", ids);
    for r in rows.fetch_all(&mut *db).await? {
        if let Some(d) = drafts.get_mut(&r.product_id) {
            d.categories.push((r.category_id, r.position));
        }
    }
    let rows = sqlx::query!(
        "select product_id, price_list_id, min, tax_class_id, coalesce(compare_at > min, false) as \"was_higher!\" from product_price where product_id = any($1)",
        ids
    );
    for r in rows.fetch_all(&mut *db).await? {
        if let Some(d) = drafts.get_mut(&r.product_id) {
            d.prices.push(Cheapest { list: r.price_list_id, amount: r.min, tax_class: r.tax_class_id, was_higher: r.was_higher });
        }
    }
    let rows = sqlx::query!(
        "select product_id, attribute_id, choice_id, value_number, value_bool from product_attribute
         where product_id = any($1) and num_nonnulls(choice_id, value_number, value_bool) > 0",
        ids
    );
    for r in rows.fetch_all(&mut *db).await? {
        let (Some(d), of) = (drafts.get_mut(&r.product_id), r.attribute_id) else { continue };
        d.numbers.extend(r.value_number.map(|n| (of, n)));
        d.facets.extend(r.choice_id.map(|choice| Facet::Choice { of, choice }));
        d.facets.extend(r.value_bool.map(|yes| Facet::Flag { of, yes }));
    }
    let rows = sqlx::query!(
        "select o.product_id, o.variant_id, o.option_type_id, o.option_value_id from variant_option_value o
         join variant v on v.id = o.variant_id and v.status = 'active' where o.product_id = any($1) order by o.variant_id",
        ids
    );
    for r in rows.fetch_all(&mut *db).await? {
        let Some(d) = drafts.get_mut(&r.product_id) else { continue };
        let facet = Facet::Option { of: r.option_type_id, value: r.option_value_id };
        match d.variants.last_mut() {
            Some((variant, all)) if *variant == r.variant_id => all.push(facet),
            _ => d.variants.push((r.variant_id, vec![facet])),
        }
        if !d.facets.contains(&facet) {
            d.facets.push(facet);
        }
    }
    Ok(drafts.into_values().collect())
}
