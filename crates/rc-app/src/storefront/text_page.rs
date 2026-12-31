//! A page with a text that the owner has written.

use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct TextPage {
    pub id: Uuid,
    pub name: String,
    /// The language of the text, if it is not the one of the page.
    pub lang: Option<String>,
    pub body_html: String,
    pub meta_title: String,
    pub meta_description: String,
    /// Nobody sees it but those who work here.
    pub draft: bool,
    /// Where it lives in this language.
    pub url: String,
    /// The same page in languages that it is translated into.
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub tree: Tree,
}

/// `drafts`: whether the visitor may see what has not been published yet.
pub async fn text_page(app: &App, v: &Visit, id: Uuid, drafts: bool) -> Result<Option<TextPage>> {
    let mut db = app.db.acquire().await?;
    let found = sqlx::query!(
        "select e.status, t.title, t.locale as \"locale: String\", t.body_html, t.meta_title, t.meta_description,
                (select jsonb_object_agg(locale, path) from url_canonical a where a.entity_id = e.id and a.store_id = $2) as addresses
         from content_entry e join content_store s on s.entry_id = e.id and s.store_id = $2
         cross join lateral (select * from content_translation x where x.entry_id = e.id
                             order by locale <> $3::text, locale <> $4::text, locale limit 1) t
         where e.id = $1 and e.kind = 'page' and (e.status = 'published' or $5)",
        id,
        v.front.id,
        v.locale,
        v.default_locale(),
        drafts
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(p) = found else { return Ok(None) };
    let addresses = p.addresses.map(serde_json::from_value).transpose()?.unwrap_or_default();
    Ok(Some(TextPage {
        id,
        name: p.title,
        lang: v.foreign(p.locale),
        body_html: p.body_html,
        meta_title: p.meta_title,
        meta_description: p.meta_description,
        draft: p.status == "draft",
        url: v.link(v.best_path(&addresses)),
        languages: v.links(&addresses),
        tree: Tree::load(&mut db, v, &[id]).await?,
    }))
}
