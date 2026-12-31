//! Products as they look in a list.

use super::Visit;
use super::price::{Amounts, PriceTag};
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
}

/// In the order of `ids`.
pub(super) async fn cards(db: &mut PgConnection, v: &Visit, ids: &[Uuid]) -> Result<Vec<Card>> {
    let rows = sqlx::query!(
        "select p.id as \"id!\", p.tax_class_id as \"class!\", t.name as \"name!\", t.locale as \"locale!: String\", a.path as \"address?\",
                m.id as \"media?\", m.width, m.height, coalesce(m.alt->>$3::text, '') as \"alt!\",
                pr.min as \"min?\", pr.max as \"max?\", pr.compare_at as old
         from unnest($1::uuid[]) with ordinality i(id, n)
         join product p on p.id = i.id
         cross join lateral (select name, locale from product_translation x where x.product_id = p.id
                             order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         left join lateral (select path from url_canonical x where x.entity_id = p.id and x.store_id = $2
                            order by locale <> $3::text, locale <> $4::text, locale limit 1) a on true
         left join lateral (select f.id, f.width, f.height, f.alt from product_media x join media f on f.id = x.media_id and f.kind = 'image'
                            where x.product_id = p.id and (not exists (select from variant_media y where y.product_id = p.id and y.media_id = x.media_id)
                                   or exists (select from variant_media y join variant w on w.id = y.variant_id and w.status = 'active' where y.product_id = p.id and y.media_id = x.media_id))
                            order by x.position, x.media_id limit 1) m on true
         left join product_price pr on pr.product_id = p.id and pr.price_list_id = $5
         order by i.n",
        ids,
        v.front.id,
        v.locale,
        v.default_locale(),
        v.list
    )
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(Card {
                id: r.id,
                name: r.name,
                lang: v.foreign(r.locale),
                url: v.link(&r.address.unwrap_or_default()),
                picture: r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt }),
                price: v.tag(&Amounts { min: r.min, max: r.max, old: r.old }, r.class)?,
            })
        })
        .collect()
}
