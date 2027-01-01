//! Several products side by side. What to compare is written in the address, so it needs neither an account nor a
//! cookie, and a friend sees the same by the link.

use super::card::{Card, cards};
use super::filter::Chosen;
use super::product::{AttributeText, attributes};
use super::{Said, Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

pub const PATH: &str = "compare";
/// More do not fit on a screen.
pub const MOST: usize = 4;
/// What else of the same kind may be added.
const OFFERED: usize = 8;

#[derive(Debug, Serialize)]
pub struct ComparePage {
    pub products: Vec<Compared>,
    pub rows: Vec<Row>,
    /// Products of the same categories, with a link that adds one. Empty if there is no room.
    pub more: Vec<Compared>,
    pub most: usize,
    #[serde(skip)]
    pub tree: Tree,
}
#[derive(Debug, Serialize)]
pub struct Compared {
    pub card: Card,
    pub brand: Option<String>,
    /// The same page without it, or with it.
    pub url: String,
}
#[derive(Debug, Serialize)]
pub struct Row {
    pub name: Said,
    pub unit: String,
    /// For every product in the same order. Empty if nobody has written it down.
    pub values: Vec<Vec<AttributeText>>,
    pub differs: bool,
}

/// The first ones of those that are on sale here.
pub async fn compare(app: &App, v: &Visit, asked: &[Uuid]) -> Result<ComparePage> {
    let mut db = app.db.acquire().await?;
    app.stock.catch_up(&mut db).await?;
    let (ids, offered) = app.stock.look(|goods| {
        let ids = goods.on_sale(asked, v.front.id, v.now, MOST);
        let offered = match ids.first() {
            Some(first) if ids.len() < MOST => goods.neighbours(*first, v.front.id, v.now, OFFERED + MOST),
            _ => vec![],
        };
        (ids, offered)
    });
    let offered: Vec<Uuid> = offered.into_iter().filter(|o| !ids.contains(o)).take(OFFERED).collect();
    let all: Vec<Uuid> = ids.iter().chain(&offered).copied().collect();
    let brands: HashMap<Uuid, String> =
        sqlx::query!("select p.id, b.name from product p join brand b on b.id = p.brand_id where p.id = any($1)", &all)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .map(|r| (r.id, r.name))
            .collect();
    let mut cards: HashMap<Uuid, Card> = cards(&mut db, v, &all, &Chosen::default()).await?.into_iter().map(|c| (c.id, c)).collect();
    let mut rows: Vec<(Uuid, Row)> = Vec::new();
    for a in attributes(&mut db, v, &ids, true).await? {
        let Some(n) = ids.iter().position(|id| *id == a.product) else { continue };
        if rows.last().is_none_or(|r| r.0 != a.id) {
            let values = ids.iter().map(|_| vec![]).collect();
            rows.push((a.id, Row { name: a.line.name, unit: a.line.unit, values, differs: false }));
        }
        if let Some((_, row)) = rows.last_mut() {
            row.values[n] = a.line.values;
        }
    }
    let rows = rows.into_iter().map(|(_, r)| Row { differs: r.values.windows(2).any(|w| w[0] != w[1]), ..r }).collect();
    let mut shown = |id: &Uuid, url: String| Some(Compared { card: cards.remove(id)?, brand: brands.get(id).cloned(), url });
    let without = |id: &Uuid| ids.iter().filter(|x| *x != id).copied().collect::<Vec<_>>();
    let with = |id: &Uuid| ids.iter().chain([id]).copied().collect::<Vec<_>>();
    Ok(ComparePage {
        products: ids.iter().filter_map(|id| shown(id, address(v, &without(id)))).collect(),
        more: offered.iter().filter_map(|id| shown(id, address(v, &with(id)))).collect(),
        rows,
        most: MOST,
        tree: Tree::load(&mut db, v, &[]).await?,
    })
}
fn address(v: &Visit, ids: &[Uuid]) -> String {
    let query: Vec<String> = ids.iter().map(|id| format!("p={id}")).collect();
    if query.is_empty() { v.link(PATH) } else { format!("{}?{}", v.link(PATH), query.join("&")) }
}
