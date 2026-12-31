//! Own words instead of those of the theme: "Buy" may be "Order", and a language that the theme does not speak is
//! translated the same way.
//!
//! Whether a text is written correctly only the theme knows, so it is checked before the command, by whoever has it.

use super::changed;
use crate::access::{Permission, Scope};
use crate::catalog::invalid;
use crate::error::Result;
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_kernel::Locale;
use serde_json::{Map, json};
use std::collections::BTreeMap;
use uuid::Uuid;

const LONGEST: usize = 2000;
const MOST_AT_ONCE: usize = 1000;

/// By key.
pub type Words = BTreeMap<String, String>;

pub struct GetWords {
    pub store: Uuid,
    pub locale: String,
}
impl Query for GetWords {
    type Output = Words;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Words> {
        let rows = sqlx::query!("select key, value from text_override where store_id = $1 and locale::text = $2", self.store, self.locale);
        Ok(rows.fetch_all(ctx.db).await?.into_iter().map(|r| (r.key, r.value)).collect())
    }
}

pub struct SaveWords {
    pub store: Uuid,
    pub locale: String,
    /// `None` returns the text of the theme. Keys that are not mentioned stay as they are.
    pub words: BTreeMap<String, Option<String>>,
}
impl Command for SaveWords {
    type Output = ();
    const NAME: &'static str = "words.update";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        changed(ctx, self.store).await?;
        self.locale.parse::<Locale>().map_err(|_| invalid("bad_locale", "locale", "for example uk or pt-BR"))?;
        if self.words.len() > MOST_AT_ONCE {
            return Err(invalid("too_many", "words", format!("up to {MOST_AT_ONCE} at once")));
        }
        if let Some((key, _)) = self.words.iter().find(|(_, v)| v.as_ref().is_some_and(|v| v.chars().count() > LONGEST || v.contains('\0')))
        {
            return Err(invalid("too_long", format!("words.{key}"), format!("up to {LONGEST} characters")));
        }
        let keys: Vec<String> = self.words.keys().cloned().collect();
        let old: Words = sqlx::query!(
            "select key, value from text_override where store_id = $1 and locale::text = $2 and key = any($3)",
            self.store,
            self.locale,
            &keys
        )
        .fetch_all(&mut *ctx.db)
        .await?
        .into_iter()
        .map(|r| (r.key, r.value))
        .collect();
        let (mut keys, mut values, mut gone, mut changes) = (Vec::new(), Vec::new(), Vec::new(), Map::new());
        for (key, value) in &self.words {
            // An empty button is never what a person wants.
            let new = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
            let before = old.get(key).map(String::as_str);
            if new == before {
                continue;
            }
            changes.insert(key.clone(), json!({ "from": before, "to": new }));
            match new {
                Some(v) => {
                    keys.push(key.clone());
                    values.push(v.to_string());
                }
                None => gone.push(key.clone()),
            }
        }
        if changes.is_empty() {
            return ctx.nothing_changed();
        }
        sqlx::query!(
            "delete from text_override where store_id = $1 and locale::text = $2 and key = any($3)",
            self.store,
            self.locale,
            &gone
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!(
            "insert into text_override (store_id, locale, key, value) select $1, $2, k, v from unnest($3::text[], $4::text[]) x(k, v)
             on conflict (store_id, locale, key) do update set value = excluded.value",
            self.store,
            self.locale as _,
            &keys,
            &values
        )
        .execute(&mut *ctx.db)
        .await?;
        ctx.audit(Self::NAME, Some(("words", format!("{}/{}", self.store, self.locale))), Some(changes.into())).await
    }
}
