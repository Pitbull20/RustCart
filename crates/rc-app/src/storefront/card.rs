//! Products as they look in a list.

use super::Visit;
use super::filter::Chosen;
use super::price::{Amounts, PriceTag};
use super::product::in_query;
use crate::error::Result;
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize)]
pub struct Picture {
    pub id: Uuid,
    /// In pixels. Unknown for formats that we store but do not read.
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// Empty if nobody has described it.
    pub alt: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub id: Uuid,
    pub name: String,
    /// The language of the name, if it is not the one of the page.
    pub lang: Option<String>,
    pub url: String,
    pub picture: Option<Picture>,
    /// `null`: there is no price in this currency.
    pub price: Option<PriceTag>,
    /// No variant has enough to be ordered.
    pub sold_out: bool,
}

/// In the order of `ids`. Whoever has chosen black sees black things and comes to the black variant.
pub(super) async fn cards(db: &mut PgConnection, v: &Visit, ids: &[Uuid], chosen: &Chosen) -> Result<Vec<Card>> {
    let (options, values): (Vec<Uuid>, Vec<Uuid>) = chosen.values().unzip();
    let rows = sqlx::query!(
        "select p.id as \"id!\", p.tax_class_id as \"class!\", t.name as \"name!\", t.locale as \"locale!: String\", a.path as \"address?\",
                m.id as \"media?\", m.width, m.height, coalesce(m.alt->>$3::text, '') as \"alt!\",
                pr.min as \"min?\", pr.max as \"max?\", pr.compare_at as old, c.sku as \"sku?\",
                not exists (select from variant w left join lateral variant_stock(w.id) s on true where w.product_id = p.id and w.status = 'active'
                            and (s.available is null or s.available + s.backorder >= p.min_qty)) as \"sold_out!\"
         from unnest($1::uuid[]) with ordinality i(id, n)
         join product p on p.id = i.id
         cross join lateral (select name, locale from product_translation x where x.product_id = p.id
                             order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         left join lateral (select path from url_canonical x where x.entity_id = p.id and x.store_id = $2
                            order by locale <> $3::text, locale <> $4::text, locale limit 1) a on true
         left join lateral (select w.id, w.sku from variant w where cardinality($6::uuid[]) > 0 and w.product_id = p.id and w.status = 'active'
                            and not exists (select from variant_option_value o where o.variant_id = w.id and o.option_type_id = any($6) and o.option_value_id <> all($7::uuid[]))
                            order by w.position, w.id limit 1) c on true
         left join lateral (select f.id, f.width, f.height, f.alt from product_media x join media f on f.id = x.media_id and f.kind = 'image'
                            where x.product_id = p.id and (not exists (select from variant_media y where y.product_id = p.id and y.media_id = x.media_id)
                                   or exists (select from variant_media y join variant w on w.id = y.variant_id and w.status = 'active' where y.product_id = p.id and y.media_id = x.media_id))
                            order by not exists (select from variant_media y where y.variant_id = c.id and y.media_id = x.media_id), x.position, x.media_id limit 1) m on true
         left join product_price pr on pr.product_id = p.id and pr.price_list_id = $5
         order by i.n",
        ids,
        v.front.id,
        v.locale,
        v.default_locale(),
        v.list,
        &options,
        &values
    )
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(Card {
                id: r.id,
                name: r.name,
                lang: v.foreign(r.locale),
                url: v.link(&r.address.unwrap_or_default()) + &r.sku.map(|s| format!("?sku={}", in_query(&s))).unwrap_or_default(),
                picture: r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt }),
                price: v.tag(&Amounts { min: r.min, max: r.max, old: r.old }, r.class)?,
                sold_out: r.sold_out,
            })
        })
        .collect()
}
