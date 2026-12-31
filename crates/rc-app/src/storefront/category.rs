//! A category with everything that lies in it and deeper.

use super::card::Picture;
use super::shelf::{Look, Shelf, Source, shelf};
use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct CategoryPage {
    pub id: Uuid,
    pub name: String,
    pub lang: Option<String>,
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
    pub picture: Option<Picture>,
    #[serde(flatten)]
    pub shelf: Shelf,
    /// Where it lives in this language.
    pub url: String,
    /// The same page in languages that it is translated into.
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub tree: Tree,
}

/// `None` if there is no such category on show, or no such page in it.
pub async fn category(app: &App, v: &Visit, id: Uuid, asked: &Look) -> Result<Option<CategoryPage>> {
    let mut db = app.db.acquire().await?;
    let found = sqlx::query!(
        "select c.path as \"path!\", t.name, t.locale as \"locale: String\", t.description_html, t.meta_title, t.meta_description,
                m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$3::text, '') as \"alt!\",
                (select jsonb_object_agg(locale, path) from url_canonical a where a.entity_id = c.id and a.store_id = $2) as addresses,
                array(select x.id from category_on_show x where x.store_id = $2 and x.path @> array[c.id]) as \"inside!: Vec<Uuid>\"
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
    let Some(shelf) = shelf(app, &mut db, v, &Source::Categories(c.inside), asked).await? else { return Ok(None) };
    let addresses = c.addresses.map(serde_json::from_value).transpose()?.unwrap_or_default();
    Ok(Some(CategoryPage {
        id,
        name: c.name,
        lang: v.foreign(c.locale),
        description_html: c.description_html,
        meta_title: c.meta_title,
        meta_description: c.meta_description,
        picture: c.media.map(|id| Picture { id, width: c.width, height: c.height, alt: c.alt }),
        shelf,
        url: v.link(v.best_path(&addresses)),
        languages: v.links(&addresses),
        tree: Tree::load(&mut db, v, &c.path).await?,
    }))
}
