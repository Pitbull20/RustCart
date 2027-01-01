//! Brands: a page of each with everything that is sold of it, and a list of all.

use super::card::Picture;
use super::shelf::{Look, Shelf, Source, shelf};
use super::{Tree, Visit};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Where the list of all brands is.
pub const PATH: &str = "brands";

#[derive(Debug, Serialize)]
pub struct BrandPage {
    pub id: Uuid,
    pub name: String,
    /// The language of the description, if it is not the one of the page.
    pub lang: Option<String>,
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
    pub picture: Option<Picture>,
    #[serde(flatten)]
    pub shelf: Shelf,
    pub url: String,
    /// Where all brands are.
    pub all: String,
    /// The same page in every language of the store: a name of a brand needs no translation.
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub tree: Tree,
}

/// `None` if there is no such brand, or no such page in it.
pub async fn brand(app: &App, v: &Visit, id: Uuid, asked: &Look) -> Result<Option<BrandPage>> {
    let mut db = app.db.acquire().await?;
    let found = sqlx::query!(
        "select b.name, t.locale::text as \"locale?\", coalesce(t.description_html, '') as \"description_html!\",
                coalesce(t.meta_title, '') as \"meta_title!\", coalesce(t.meta_description, '') as \"meta_description!\",
                m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$3::text, '') as \"alt!\",
                (select path from url_canonical a where a.entity_id = b.id and a.store_id = $2 limit 1) as address
         from brand b left join media m on m.id = b.media_id
         left join lateral (select * from brand_translation x where x.brand_id = b.id
                            order by locale <> $3::text, locale <> $4::text, locale limit 1) t on true
         where b.id = $1",
        id,
        v.front.id,
        v.locale,
        v.default_locale()
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(b) = found else { return Ok(None) };
    // It is found by its address, so there is one.
    let Some(address) = b.address else { return Ok(None) };
    let Some(mut shelf) = shelf(app, &mut db, v, &Source::Brand(id), asked).await? else { return Ok(None) };
    shelf.filters.groups.retain(|g| g.kind != "brand");
    Ok(Some(BrandPage {
        id,
        name: b.name,
        lang: b.locale.and_then(|l| v.foreign(l)),
        description_html: b.description_html,
        meta_title: b.meta_title,
        meta_description: b.meta_description,
        picture: b.media.map(|id| Picture { id, width: b.width, height: b.height, alt: b.alt }),
        shelf,
        url: v.link(&address),
        all: v.link(PATH),
        languages: v.everywhere(&address),
        tree: Tree::load(&mut db, v, &[id]).await?,
    }))
}

#[derive(Debug, Serialize)]
pub struct BrandsPage {
    /// In the order of the alphabet.
    pub letters: Vec<Letter>,
    pub total: usize,
    pub url: String,
    pub languages: BTreeMap<String, String>,
    #[serde(skip)]
    pub tree: Tree,
}
#[derive(Debug, Serialize)]
pub struct Letter {
    /// `#` for names that begin with something else.
    pub letter: String,
    pub brands: Vec<BrandTile>,
}
#[derive(Debug, Serialize)]
pub struct BrandTile {
    pub name: String,
    pub url: String,
    pub picture: Option<Picture>,
    /// How many of its products are on sale here.
    pub products: i64,
}

/// Only those that something is sold of here.
pub async fn brands(app: &App, v: &Visit) -> Result<BrandsPage> {
    let mut db = app.db.acquire().await?;
    app.stock.catch_up(&mut db).await?;
    let (ids, counts): (Vec<Uuid>, Vec<i64>) = app.stock.look(|goods| goods.brands(v.front.id, v.now)).into_iter().unzip();
    let rows = sqlx::query!(
        "select b.name, x.n as \"n!\", a.path, m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$3::text, '') as \"alt!\"
         from unnest($1::uuid[], $4::int8[]) x(id, n) join brand b on b.id = x.id left join media m on m.id = b.media_id
         cross join lateral (select path from url_canonical u where u.entity_id = b.id and u.store_id = $2 limit 1) a
         order by b.name collate \"und-x-icu\", b.id",
        &ids,
        v.front.id,
        v.locale,
        &counts
    )
    .fetch_all(&mut *db)
    .await?;
    let total = rows.len();
    let mut letters: Vec<Letter> = Vec::new();
    for r in rows {
        let letter = first_letter(&r.name);
        let tile = BrandTile {
            url: v.link(&r.path),
            picture: r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt }),
            name: r.name,
            products: r.n,
        };
        // Signs may stand on both sides of letters, and there is one group for all of them.
        match letters.iter_mut().find(|l| l.letter == letter) {
            Some(l) => l.brands.push(tile),
            None => letters.push(Letter { letter, brands: vec![tile] }),
        }
    }
    Ok(BrandsPage { letters, total, url: v.link(PATH), languages: v.everywhere(PATH), tree: Tree::load(&mut db, v, &[]).await? })
}
fn first_letter(name: &str) -> String {
    match name.chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().collect(),
        _ => "#".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::first_letter;

    #[test]
    fn brands_stand_under_letters() {
        assert_eq!(["bosch", "їжак", "3M", "«Рута»", ""].map(first_letter), ["B", "Ї", "#", "#", "#"]);
    }
}
