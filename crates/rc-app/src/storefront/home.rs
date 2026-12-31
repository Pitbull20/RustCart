//! The first page. Blocks that the owner arranges come with the editor of layouts.

use super::card::{Card, cards};
use super::filter::Chosen;
use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct HomePage {
    /// What has appeared lately.
    pub newest: Vec<Card>,
    #[serde(skip)]
    pub tree: Tree,
}

/// The menu alone, for pages that have nothing else.
pub async fn menu(app: &App, v: &Visit) -> Result<Tree> {
    Tree::load(&mut *app.db.acquire().await?, v, &[]).await
}

pub async fn home(app: &App, v: &Visit) -> Result<HomePage> {
    let mut db = app.db.acquire().await?;
    let ids = sqlx::query_scalar!(
        "select p.id from product p join product_store s on s.product_id = p.id and s.store_id = $1
         where p.status = 'active' and s.available_from <= $2 and (s.available_until is null or s.available_until > $2) order by p.id desc limit 12",
        v.front.id,
        v.now
    )
    .fetch_all(&mut *db)
    .await?;
    Ok(HomePage { newest: cards(&mut db, v, &ids, &Chosen::default()).await?, tree: Tree::load(&mut db, v, &[]).await? })
}
