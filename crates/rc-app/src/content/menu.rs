//! Menus of a store. A menu is saved as a whole; places for menus are named by the theme.

use super::stored::{self, Before};
use super::{changed, labels, link::LinkTarget};
use crate::access::{Permission, Scope};
use crate::catalog::{Labels, Languages, diff, invalid, languages};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

/// Places for menus in the theme.
pub const SLOTS: [&str; 2] = ["header", "footer"];
/// What stands there until the owner has made a menu.
pub fn standard() -> Vec<MenuLine> {
    vec![MenuLine { label: Labels::new(), target: MenuTarget::Auto(AutoTarget::Categories), children: vec![] }]
}

/// A menu goes with every page, so it cannot be endless.
const MOST_LINES: usize = 200;
const MOST_LEVELS: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MenuLine {
    /// In several languages. Without it the name of the thing itself is shown, always the current one.
    #[serde(default)]
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    pub target: MenuTarget,
    #[serde(default)]
    #[schema(no_recursion)]
    pub children: Vec<MenuLine>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(untagged)]
pub enum MenuTarget {
    Auto(AutoTarget),
    Link(LinkTarget),
}
/// Lines that the shop makes by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutoTarget {
    /// All categories of the store, two levels of them.
    Categories,
    /// A heading that leads nowhere, over its children.
    Heading,
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct MenuView {
    pub slot: String,
    pub items: Vec<MenuLine>,
    /// Lines that a newer version of the program has made and this one does not know. Saving loses them.
    pub unread: usize,
    /// Pass it back when saving.
    pub version: i32,
}
/// Only those that the owner has made. The others are as the theme has them.
pub struct ListMenus {
    pub store: Uuid,
}
impl Query for ListMenus {
    type Output = Vec<MenuView>;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<MenuView>> {
        let rows = sqlx::query!("select slot, items, version from menu where store_id = $1 order by slot", self.store);
        let rows = rows.fetch_all(ctx.db).await?;
        let view = |slot, items, version| {
            let (items, unread) = stored::lines(items);
            MenuView { slot, items, unread, version }
        };
        Ok(rows.into_iter().map(|r| view(r.slot, r.items, r.version)).collect())
    }
}

/// Everything that is wrong is named by its place: `items.2.children.0.label.uk`.
fn check(l: &Languages, before: &Before, at: &str, level: usize, given: &[MenuLine], left: &mut usize) -> Result<Vec<MenuLine>> {
    if level > MOST_LEVELS && !given.is_empty() {
        return Err(invalid("too_deep", at, format!("up to {MOST_LEVELS} levels")));
    }
    let mut out = Vec::with_capacity(given.len());
    for (n, line) in given.iter().enumerate() {
        let here = format!("{at}.{n}");
        *left = left.checked_sub(1).ok_or_else(|| invalid("too_many", "items", format!("up to {MOST_LINES} lines")))?;
        // Everything else has a name of its own, or the theme has a word for it.
        let nameless = matches!(line.target, MenuTarget::Auto(AutoTarget::Heading) | MenuTarget::Link(LinkTarget::Url { .. }));
        let empty = line.label.values().all(|t| t.trim().is_empty());
        let label = if empty && !nameless { Labels::new() } else { labels(l, before, &format!("{here}.label"), &line.label, 100)? };
        let target = match &line.target {
            MenuTarget::Link(t) => MenuTarget::Link(t.checked(&format!("{here}.target"))?),
            auto => auto.clone(),
        };
        if target == MenuTarget::Auto(AutoTarget::Categories) && !line.children.is_empty() {
            return Err(invalid("has_own_children", format!("{here}.children"), "categories go here by themselves"));
        }
        out.push(MenuLine { label, target, children: check(l, before, &format!("{here}.children"), level + 1, &line.children, left)? });
    }
    Ok(out)
}

pub struct SaveMenu {
    pub store: Uuid,
    pub slot: String,
    /// `None` forgets it, and the menu is as the theme has it. An empty one is really empty.
    pub items: Option<Vec<MenuLine>>,
    /// From the last read; 0 if there was no menu.
    pub version: Option<i32>,
}
impl Command for SaveMenu {
    type Output = ();
    const NAME: &'static str = "menu.update";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        if !SLOTS.contains(&self.slot.as_str()) {
            return Err(invalid("unknown_place", "slot", format!("the theme has {}", SLOTS.join(", "))));
        }
        // It also puts everybody who changes the look of this store in a queue.
        changed(ctx, self.store).await?;
        let old = sqlx::query!("select items, version from menu where store_id = $1 and slot = $2", self.store, self.slot)
            .fetch_optional(&mut *ctx.db)
            .await?;
        if self.version.is_some_and(|v| v != old.as_ref().map_or(0, |o| o.version)) {
            return Err(AppError::conflict("stale", "somebody else has changed this menu"));
        }
        let new = match &self.items {
            Some(given) => {
                let l = languages(&mut *ctx.db).await?;
                let before = Before::of(old.iter().map(|o| &o.items));
                Some(serde_json::to_value(check(&l, &before, "items", 1, given, &mut MOST_LINES.clone())?)?)
            }
            None => None,
        };
        let old = old.map(|o| o.items);
        if new == old {
            return ctx.nothing_changed();
        }
        let changes = diff(&json!({ "items": stored::for_log(old.as_ref()) }), &json!({ "items": stored::for_log(new.as_ref()) }));
        match &new {
            Some(items) => {
                // The number of the store only grows. One of the menu itself would begin anew after it has been
                // forgotten, and somebody with an old page open would write over a menu that they have not seen.
                sqlx::query!(
                    "insert into menu (store_id, slot, items, version) select $1, $2, $3, look_version::int from store where id = $1
                     on conflict (store_id, slot) do update set items = excluded.items, version = excluded.version",
                    self.store,
                    self.slot,
                    items
                )
                .execute(&mut *ctx.db)
                .await?;
            }
            None => {
                _ = sqlx::query!("delete from menu where store_id = $1 and slot = $2", self.store, self.slot).execute(&mut *ctx.db).await?
            }
        }
        let target = format!("{}/{}", self.store, self.slot);
        ctx.audit(Self::NAME, Some(("menu", target)), Some(changes.into())).await
    }
}
