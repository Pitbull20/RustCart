//! A category with everything that lies in it and deeper.

use super::card::{Card, Picture, cards};
use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use sqlx::{PgConnection, QueryBuilder, Row};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    /// As the owner has put them, then the newest.
    #[default]
    Own,
    Newest,
    Cheapest,
    Dearest,
    Name,
}
impl SortBy {
    pub const ALL: [SortBy; 5] = [SortBy::Own, SortBy::Newest, SortBy::Cheapest, SortBy::Dearest, SortBy::Name];
    /// As it is written in an address. Empty for the usual one.
    pub fn key(self) -> &'static str {
        match self {
            SortBy::Own => "",
            SortBy::Newest => "new",
            SortBy::Cheapest => "price",
            SortBy::Dearest => "-price",
            SortBy::Name => "name",
        }
    }
    pub fn parse(key: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.key() == key).unwrap_or_default()
    }
}

#[derive(Debug, Serialize)]
pub struct Paging {
    /// From 1.
    pub page: i64,
    pub pages: i64,
    pub total: i64,
}
#[derive(Debug, Serialize)]
pub struct CategoryPage {
    pub id: Uuid,
    pub name: String,
    pub lang: Option<String>,
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
    pub picture: Option<Picture>,
    pub products: Vec<Card>,
    pub paging: Paging,
    /// Where it lives in this language.
    pub url: String,
    /// The same page in languages that it is translated into.
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub tree: Tree,
}

pub const PER_PAGE: i64 = 24;

/// `None` if there is no such category on show, or no such page in it.
pub async fn category(app: &App, v: &Visit, id: Uuid, sort: SortBy, page: i64) -> Result<Option<CategoryPage>> {
    let mut db = app.db.acquire().await?;
    let found = sqlx::query!(
        "select c.path as \"path!\", t.name, t.locale as \"locale: String\", t.description_html, t.meta_title, t.meta_description,
                m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$3::text, '') as \"alt!\",
                (select jsonb_object_agg(locale, path) from url_canonical a where a.entity_id = c.id and a.store_id = $2) as addresses
         from category_on_show c
         cross join lateral (select * from category_translation x where x.category_id = c.id
                             order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         left join media m on m.id = c.media_id
         where c.id = $1 and c.store_id = $2",
        id,
        v.front.id,
        v.locale,
        v.default_locale()
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(c) = found else { return Ok(None) };
    let (ids, total) = products(&mut db, v, id, sort, (page - 1) * PER_PAGE).await?;
    if ids.is_empty() && page != 1 {
        return Ok(None);
    }
    let addresses = c.addresses.map(serde_json::from_value).transpose()?.unwrap_or_default();
    Ok(Some(CategoryPage {
        id,
        name: c.name,
        lang: v.foreign(c.locale),
        description_html: c.description_html,
        meta_title: c.meta_title,
        meta_description: c.meta_description,
        picture: c.media.map(|id| Picture { id, width: c.width, height: c.height, alt: c.alt }),
        products: cards(&mut db, v, &ids).await?,
        paging: Paging { page, pages: (total + PER_PAGE - 1).div_euclid(PER_PAGE).max(1), total },
        url: v.link(v.best_path(&addresses)),
        languages: v.links(&addresses),
        tree: Tree::load(&mut db, v, &c.path).await?,
    }))
}

/// One page of products and how many there are in all.
async fn products(db: &mut PgConnection, v: &Visit, category: Uuid, sort: SortBy, skip: i64) -> Result<(Vec<Uuid>, i64)> {
    // Everything here comes from indexes alone: a big category has tens of thousands of products.
    let mut b = QueryBuilder::new(
        "with shown as materialized (select l.product_id as id, min(l.position) as position from category_listing l where l.store_id = ",
    );
    b.push_bind(v.front.id).push(" and l.category_id in (select c.id from category_on_show c where c.store_id = ").push_bind(v.front.id);
    b.push(" and c.path @> array[").push_bind(category).push("]) and l.available_from <= ").push_bind(v.now);
    b.push(" and (l.available_until is null or l.available_until > ").push_bind(v.now);
    b.push(") group by 1) select s.id, (select count(*) from shown) from shown s");
    let order = match sort {
        SortBy::Own => "s.position, s.id desc",
        SortBy::Newest => "s.id desc",
        SortBy::Cheapest | SortBy::Dearest => {
            b.push(" left join product_price m on m.product_id = s.id and m.price_list_id = ").push_bind(v.list);
            let cost = push_cost(&mut b, v);
            if sort == SortBy::Cheapest { &format!("{cost} nulls last, s.id desc") } else { &format!("{cost} desc nulls last, s.id desc") }
        }
        SortBy::Name => {
            b.push(" left join product_translation t on t.product_id = s.id and t.locale = ").push_bind(&v.locale);
            // Asked only for those that have no name in this language: `coalesce` stops at the first answer.
            b.push(" cross join lateral (select coalesce(t.name, (select d.name from product_translation d where d.product_id = s.id and d.locale = ");
            b.push_bind(v.default_locale()).push("), '') as name) n");
            "n.name collate \"und-x-icu\", s.id"
        }
    };
    b.push(format!(" order by {order} limit {PER_PAGE} offset ")).push_bind(skip);
    let rows = b.build().persistent(false).fetch_all(db).await?;
    let total = rows.first().map(|r| r.try_get(1)).transpose()?.unwrap_or(0);
    Ok((rows.iter().map(|r| r.try_get(0)).collect::<Result<_, _>>()?, total))
}
/// What to compare prices by. Products of different tax classes are compared by what the visitor pays.
fn push_cost(b: &mut QueryBuilder<sqlx::Postgres>, v: &Visit) -> &'static str {
    let (classes, factors) = v.factors();
    if factors.is_empty() {
        return "m.min";
    }
    b.push(" left join unnest(").push_bind(classes).push("::uuid[], ").push_bind(factors);
    b.push("::numeric[]) f(class, factor) on f.class = m.tax_class_id");
    "m.min * coalesce(f.factor, 1)"
}
