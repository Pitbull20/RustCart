//! What the owner puts into the shop besides products.

pub mod layout;
pub mod link;
pub mod menu;
pub mod page;
pub(crate) mod stored;
pub mod theme;
pub mod words;

use crate::catalog::{Labels, Languages};
use crate::error::{AppError, Result};
use crate::exec::Ctx;
use stored::Before;
use uuid::Uuid;

/// What a template of a module has made, without anything that could work on the page by itself.
pub fn clean_block(html: &str) -> std::result::Result<String, String> {
    crate::html::html_of_module(html)
}

/// Everybody who changes the look of the store goes one after another.
pub(crate) async fn queue(ctx: &mut Ctx<'_>, store: Uuid) -> Result<()> {
    let there = sqlx::query!("select id from store where id = $1 for no key update", store).fetch_optional(&mut *ctx.db).await?;
    there.map(|_| ()).ok_or(AppError::NotFound("store"))
}
/// Names in several languages; `before` is what has been saved already.
pub(crate) fn labels(l: &Languages, before: &Before, at: &str, given: &Labels, max: usize) -> Result<Labels> {
    let kept = given.iter().filter(|(locale, text)| !l.all.contains(locale) && before.had(locale, text));
    let kept: Labels = kept.map(|(locale, text)| (locale.clone(), text.clone())).collect();
    l.labels(at, given, Some(&kept), max)
}
/// The same, but there may be none at all.
pub(crate) fn optional_labels(l: &Languages, before: &Before, at: &str, given: &Labels, max: usize) -> Result<Labels> {
    if given.values().all(|t| t.trim().is_empty()) { Ok(Labels::new()) } else { labels(l, before, at, given, max) }
}
/// Menus, blocks or words of the store are being changed. Processes keep them in memory and compare this number.
pub(crate) async fn changed(ctx: &mut Ctx<'_>, store: Uuid) -> Result<()> {
    let done = sqlx::query!("update store set look_version = look_version + 1 where id = $1", store).execute(&mut *ctx.db).await?;
    if done.rows_affected() == 0 { Err(AppError::NotFound("store")) } else { Ok(()) }
}
