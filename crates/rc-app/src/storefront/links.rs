//! What menus and banners lead to. Things are looked up by their ids every time, so a renamed one is renamed
//! everywhere, and what is hidden or deleted is not there.

use super::card::Picture;
use super::tree::MenuItem;
use super::{Said, Visit};
use crate::content::link::LinkTarget;
use crate::content::menu::{self, AutoTarget, MenuLine, MenuTarget};
use crate::error::Result;
use serde::Serialize;
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// A thing that has a page and is on show now.
#[derive(Clone, Debug)]
pub(super) struct Thing {
    pub name: String,
    pub lang: Option<String>,
    pub url: String,
    pub picture: Option<Picture>,
    /// For a category that products are taken from: it and everything deeper that is on show.
    pub inside: Vec<Uuid>,
}
/// Everything that menus and blocks of one page mention, read at once.
#[derive(Clone, Debug, Default)]
pub(super) struct Things {
    pages: HashMap<Uuid, Thing>,
    pictures: HashMap<Uuid, Picture>,
}
impl Things {
    pub fn get(&self, id: &Uuid) -> Option<&Thing> {
        self.pages.get(id)
    }
    pub fn picture(&self, id: &Uuid) -> Option<&Picture> {
        self.pictures.get(id)
    }
}
#[derive(Default)]
pub(super) struct Mentioned {
    /// Categories, products and pages.
    pub pages: Vec<Uuid>,
    pub pictures: Vec<Uuid>,
    /// Categories that products are taken from.
    pub sources: Vec<Uuid>,
}

/// Those of them that a visitor may see, whatever they are.
pub(super) async fn things(db: &mut PgConnection, v: &Visit, m: &Mentioned) -> Result<Things> {
    let mut out = Things::default();
    if m.pages.is_empty() && m.pictures.is_empty() && m.sources.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query!(
        "select x.id as \"id!\", x.kind as \"kind!\", x.name as \"name!\", x.locale as \"locale!\", a.path as \"address?\",
                m.id as \"media?\", m.width as \"width?\", m.height as \"height?\", coalesce(m.alt->>$2::text, '') as \"alt!\",
                case when x.id = any($6) then array(select i.id from category_on_show i where i.store_id = $1 and i.path @> array[x.id]) end as \"inside?: Vec<Uuid>\"
         from (select c.id, 'page' as kind, c.media_id, t.name, t.locale::text from category_on_show c
               cross join lateral (select name, locale from category_translation x where x.category_id = c.id
                                   order by locale <> $2::text, locale <> $3::text, locale limit 1) t
               where c.store_id = $1 and (c.id = any($4) or c.id = any($6))
               union all
               select p.id, 'page', null, t.name, t.locale::text from product p join product_store s on s.product_id = p.id and s.store_id = $1
               cross join lateral (select name, locale from product_translation x where x.product_id = p.id
                                   order by locale <> $2::text, locale <> $3::text, locale limit 1) t
               where p.id = any($4) and p.status = 'active' and s.available_from <= $7 and (s.available_until is null or s.available_until > $7)
               union all
               select e.id, 'page', null, t.title, t.locale::text from content_entry e join content_store s on s.entry_id = e.id and s.store_id = $1
               cross join lateral (select title, locale from content_translation x where x.entry_id = e.id
                                   order by locale <> $2::text, locale <> $3::text, locale limit 1) t
               where e.id = any($4) and e.status = 'published'
               union all
               select f.id, 'picture', f.id, '', $2 from media f where f.id = any($5) and f.kind = 'image' and f.visibility = 'public') x
         left join lateral (select path from url_canonical u where x.kind = 'page' and u.entity_id = x.id and u.store_id = $1
                            order by locale <> $2::text, locale <> $3::text, locale limit 1) a on true
         left join media m on m.id = x.media_id",
        v.front.id,
        v.locale,
        v.default_locale(),
        &m.pages,
        &m.pictures,
        &m.sources,
        v.now
    )
    .fetch_all(db)
    .await?;
    for r in rows {
        let picture = r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt });
        if r.kind == "picture" {
            out.pictures.extend(picture.map(|p| (r.id, p)));
            continue;
        }
        let url = v.link(&r.address.unwrap_or_default());
        out.pages.insert(r.id, Thing { name: r.name, lang: v.foreign(r.locale), url, picture, inside: r.inside.unwrap_or_default() });
    }
    Ok(out)
}

/// Where a link leads and how the thing there is called. `None` if there is nothing any more.
pub(super) struct Way {
    pub url: String,
    /// Empty for addresses: they have no names.
    pub name: String,
    pub lang: Option<String>,
}
pub(super) fn way(v: &Visit, things: &Things, target: &LinkTarget) -> Option<Way> {
    match target {
        LinkTarget::Home => Some(Way { url: v.link(""), name: String::new(), lang: None }),
        LinkTarget::Url { url } => Some(Way { url: url.clone(), name: String::new(), lang: None }),
        other => {
            let t = things.get(&other.id()?)?;
            Some(Way { url: t.url.clone(), name: t.name.clone(), lang: t.lang.clone() })
        }
    }
}

// ---------- Menus ----------

/// A line of a menu, ready for the theme.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MenuLink {
    /// Empty if the owner has not named it: the theme has words for `home` and `categories`.
    pub text: String,
    pub lang: Option<String>,
    /// `null` for a heading.
    pub url: Option<String>,
    /// `home`, `categories`, `heading`, `link`.
    pub kind: &'static str,
    /// The visitor is here or somewhere inside.
    pub here: bool,
    pub children: Vec<MenuLink>,
    /// There are others inside, too many for a menu.
    pub more: bool,
}
/// Everything that menus of this store mention.
pub(super) fn mentioned(menus: &HashMap<String, Vec<MenuLine>>, out: &mut Vec<Uuid>) {
    fn walk(lines: &[MenuLine], out: &mut Vec<Uuid>) {
        for l in lines {
            if let MenuTarget::Link(t) = &l.target {
                out.extend(t.id());
            }
            walk(&l.children, out);
        }
    }
    menus.values().for_each(|m| walk(m, out));
}
/// `here`: ids of what the visitor is looking at and of everything above it.
pub(super) fn menus(v: &Visit, things: &Things, categories: &[MenuItem], here: &[Uuid]) -> BTreeMap<String, Vec<MenuLink>> {
    let standard = menu::standard();
    let one = |slot: &str| {
        let lines = v.front.look.menus.get(slot).unwrap_or(&standard);
        (slot.to_string(), lines.iter().filter_map(|l| line(v, things, categories, here, l)).collect())
    };
    menu::SLOTS.into_iter().map(one).collect()
}
fn line(v: &Visit, things: &Things, categories: &[MenuItem], here: &[Uuid], l: &MenuLine) -> Option<MenuLink> {
    let children: Vec<MenuLink> = l.children.iter().filter_map(|c| line(v, things, categories, here, c)).collect();
    // In this very language. The name of the thing itself, or the word of the theme, is better than a foreign one.
    let own = v.own(&l.label);
    let mut out = MenuLink { text: own.text, lang: own.lang, url: None, kind: "link", here: false, children, more: false };
    match &l.target {
        MenuTarget::Auto(AutoTarget::Heading) => {
            Said { text: out.text, lang: out.lang } = v.pick(&l.label);
            out.kind = "heading";
        }
        MenuTarget::Auto(AutoTarget::Categories) => {
            out.kind = "categories";
            out.children = categories.iter().map(MenuLink::from).collect();
        }
        MenuTarget::Link(t) => {
            // What was under a thing that is gone goes together with it: nobody can say where else it belongs.
            let way = way(v, things, t)?;
            match t {
                LinkTarget::Home => out.kind = "home",
                LinkTarget::Url { .. } => Said { text: out.text, lang: out.lang } = v.pick(&l.label),
                _ if out.text.is_empty() => (out.text, out.lang) = (way.name, way.lang),
                _ => {}
            }
            out.here = t.id().is_some_and(|id| here.contains(&id));
            out.url = Some(way.url);
        }
    }
    // A heading or a list with nothing under it is a door into a wall.
    (out.url.is_some() || !out.children.is_empty()).then_some(out)
}
impl From<&MenuItem> for MenuLink {
    fn from(m: &MenuItem) -> Self {
        let link = |t: &super::Tile, here, children, more| MenuLink {
            text: t.name.clone(),
            lang: t.lang.clone(),
            url: Some(t.url.clone()),
            kind: "link",
            here,
            children,
            more,
        };
        link(&m.tile, m.here, m.children.iter().map(|c| link(c, false, vec![], false)).collect(), m.more)
    }
}
