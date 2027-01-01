//! A page of products with everything around it: filters, their counts, the number of pages.

use super::Visit;
use super::card::{Card, cards};
use super::filter::{Chosen, Filters, Wanted, filters};
use super::listing::{Listed, list};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use sqlx::PgConnection;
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

/// What has been asked for in the address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub wanted: Wanted,
    pub sort: SortBy,
    /// From 1.
    pub page: i64,
}
#[derive(Debug, Serialize)]
pub struct Paging {
    pub page: i64,
    pub pages: i64,
    pub total: i64,
}
#[derive(Debug, Serialize)]
pub struct Shelf {
    pub products: Vec<Card>,
    pub paging: Paging,
    pub filters: Filters,
}

pub const PER_PAGE: i64 = 24;

/// Where products come from.
pub(super) enum Source {
    Categories(Vec<Uuid>),
    Brand(Uuid),
    /// With ranks: the bigger, the better.
    Found(Vec<(Uuid, f32)>),
}
/// Everything that fits, in the right order. `Stock::catch_up` goes before it.
pub(super) fn listed(app: &App, v: &Visit, from: &Source, chosen: &Chosen, sort: SortBy) -> Listed {
    app.stock.look(|goods| {
        let places = match from {
            Source::Categories(ids) => goods.in_categories(ids),
            Source::Brand(id) => goods.of_brand(*id),
            Source::Found(ranks) => goods.found(ranks),
        };
        list(goods, v, &places, chosen, sort)
    })
}
/// `None` if there is no such page.
pub(super) async fn shelf(app: &App, db: &mut PgConnection, v: &Visit, from: &Source, look: &Look) -> Result<Option<Shelf>> {
    let chosen = Chosen::read(&mut *db, &look.wanted).await?;
    app.stock.catch_up(&mut *db).await?;
    let found = listed(app, v, from, &chosen, look.sort);
    fill(db, v, &chosen, &found, look).await
}
pub(super) async fn fill(db: &mut PgConnection, v: &Visit, chosen: &Chosen, found: &Listed, look: &Look) -> Result<Option<Shelf>> {
    let (total, skip) = (found.ids.len() as i64, (look.page - 1) * PER_PAGE);
    if skip > 0 && skip >= total {
        return Ok(None);
    }
    let ids = match look.sort {
        SortBy::Name => by_name(&mut *db, v, &found.ids, skip).await?,
        _ => found.ids.iter().skip(skip as usize).take(PER_PAGE as usize).copied().collect(),
    };
    Ok(Some(Shelf {
        products: cards(&mut *db, v, &ids, chosen).await?,
        paging: Paging { page: look.page, pages: (total + PER_PAGE - 1).div_euclid(PER_PAGE).max(1), total },
        filters: filters(db, v, chosen, found).await?,
    }))
}
async fn by_name(db: &mut PgConnection, v: &Visit, ids: &[Uuid], skip: i64) -> Result<Vec<Uuid>> {
    // The second name is asked only for those that have none in this language: `coalesce` stops at the first answer.
    let page = sqlx::query_scalar!(
        "select s.id as \"id!\" from unnest($1::uuid[]) s(id) left join product_translation t on t.product_id = s.id and t.locale = $2
         cross join lateral (select coalesce(t.name, (select d.name from product_translation d where d.product_id = s.id and d.locale = $3), '') as name) n
         order by n.name collate \"und-x-icu\", s.id limit $4 offset $5",
        ids,
        v.locale as _,
        v.default_locale() as _,
        PER_PAGE,
        skip
    );
    Ok(page.fetch_all(db).await?)
}
