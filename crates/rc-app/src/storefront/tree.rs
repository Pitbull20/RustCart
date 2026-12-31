//! Categories around the visitor: the menu, the way here and what is inside.

use super::Visit;
use super::card::Picture;
use super::links::{Mentioned, MenuLink, Things, mentioned, menus, things};
use crate::error::Result;
use serde::Serialize;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize)]
pub struct Crumb {
    pub name: String,
    /// The language of the name, if it is not the one of the page.
    pub lang: Option<String>,
    pub url: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Tile {
    pub name: String,
    pub lang: Option<String>,
    pub url: String,
    pub picture: Option<Picture>,
}
#[derive(Clone, Debug, Serialize)]
pub struct MenuItem {
    #[serde(flatten)]
    pub tile: Tile,
    /// The visitor is here or somewhere inside.
    pub here: bool,
    pub children: Vec<Tile>,
    /// There are others inside, too many for a menu.
    pub more: bool,
}
/// The menu goes with every page, and some shops have thousands of categories.
const ROOTS: i32 = 40;
const INSIDE: i32 = 10;

#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// Two upper levels.
    pub menu: Vec<MenuItem>,
    /// From the root to the category itself. Empty if it is not on show.
    pub crumbs: Vec<Crumb>,
    pub children: Vec<Tile>,
    /// By places of the theme.
    pub menus: BTreeMap<String, Vec<MenuLink>>,
    /// What menus and blocks lead to.
    pub(super) things: Things,
}
impl Tree {
    /// `here` is the whole path of a category, or the page itself: a menu marks it.
    pub(super) async fn load(db: &mut PgConnection, v: &Visit, here: &[Uuid]) -> Result<Tree> {
        let rows = sqlx::query!(
            "select c.id as \"id!\", c.parent_id, c.path as \"path!\", t.name as \"name!\", t.locale as \"locale!: String\", a.path as \"address?\",
                    m.id as \"media?\", m.width, m.height, coalesce(m.alt->>$2::text, '') as \"alt!\"
             from (select *, row_number() over (partition by cardinality(path), parent_id order by position, id) as n from category_on_show
                   where store_id = $1 and (cardinality(path) <= 2 or id = any($4) or parent_id = $5)) c
             cross join lateral (select name, locale from category_translation x where x.category_id = c.id
                                 order by locale <> $2::text, locale <> $3::text, locale limit 1) t
             left join lateral (select path from url_canonical x where x.entity_id = c.id and x.store_id = $1
                                order by locale <> $2::text, locale <> $3::text, locale limit 1) a on true
             left join media m on m.id = c.media_id
             where c.id = any($4) or c.parent_id = $5 or c.n <= case cardinality(c.path) when 1 then $6 else $7 + 1 end
             order by cardinality(c.path), c.position, c.id",
            v.front.id,
            v.locale,
            v.default_locale(),
            here,
            here.last().copied(),
            ROOTS,
            INSIDE
        )
        .fetch_all(&mut *db)
        .await?;
        let mut tree = Tree::default();
        // Ids of the menu, in the same order.
        let mut roots: Vec<Uuid> = Vec::new();
        for r in rows {
            let tile = Tile {
                name: r.name,
                lang: v.foreign(r.locale),
                url: v.link(&r.address.unwrap_or_default()),
                picture: r.media.map(|id| Picture { id, width: r.width, height: r.height, alt: r.alt }),
            };
            if here.contains(&r.id) {
                tree.crumbs.push(Crumb { name: tile.name.clone(), lang: tile.lang.clone(), url: tile.url.clone() });
            }
            if r.parent_id.is_some() && r.parent_id == here.last().copied() {
                tree.children.push(tile.clone());
            }
            match r.path[..] {
                [id] => {
                    roots.push(id);
                    tree.menu.push(MenuItem { here: here.first() == Some(&id), tile, children: vec![], more: false });
                }
                [root, _] => {
                    if let Some(m) = roots.iter().position(|x| *x == root).and_then(|n| tree.menu.get_mut(n)) {
                        m.more = m.children.len() as i32 == INSIDE;
                        if !m.more {
                            m.children.push(tile);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut asked = Mentioned::default();
        mentioned(&v.front.look.menus, &mut asked.pages);
        v.arranged.mentioned(&mut asked);
        tree.things = things(db, v, &asked).await?;
        tree.menus = menus(v, &tree.things, &tree.menu, here);
        Ok(tree)
    }
}
