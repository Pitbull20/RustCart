//! Pages with a text: delivery, contacts, "about us".

use crate::access::{Permission, Scope};
use crate::catalog::address::{self, Addresses, NewAddresses};
use crate::catalog::{
    Languages, announce, check_stores, diff, html, invalid, languages, no_repeats, optional_text, removable, removable_text, text,
};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

/// One line of the list.
#[derive(Serialize, utoipa::ToSchema)]
pub struct PageLine {
    pub id: Uuid,
    /// In all languages.
    #[schema(value_type = BTreeMap<String, String>)]
    pub titles: serde_json::Value,
    /// `draft` or `published`.
    pub status: String,
    pub stores: Vec<Uuid>,
    pub updated_at: Time,
}
/// All of them: nobody has hundreds.
pub struct ListPages;
impl Query for ListPages {
    type Output = Vec<PageLine>;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<PageLine>> {
        Ok(sqlx::query_as!(
            PageLine,
            "select e.id, e.status, e.updated_at,
                (select coalesce(jsonb_object_agg(locale, title), '{}') from content_translation t where t.entry_id = e.id) as \"titles!\",
                array(select store_id from content_store s where s.entry_id = e.id order by 1) as \"stores!\"
             from content_entry e where e.kind = 'page' order by e.id"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PageText {
    pub title: String,
    pub body_html: String,
    pub meta_title: String,
    pub meta_description: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct ContentPage {
    pub id: Uuid,
    /// `draft` or `published`.
    pub status: String,
    pub translations: BTreeMap<String, PageText>,
    /// In every language that has a text.
    #[schema(value_type = BTreeMap<String, String>)]
    pub addresses: Addresses,
    pub stores: Vec<Uuid>,
    /// Pass it back when saving.
    pub version: i32,
}
async fn load(db: &mut PgConnection, id: Uuid) -> Result<ContentPage> {
    let e = sqlx::query!("select status, version from content_entry where id = $1 and kind = 'page'", id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(AppError::NotFound("page"))?;
    let texts = sqlx::query!(
        "select locale as \"locale: String\", title, body_html, meta_title, meta_description from content_translation where entry_id = $1",
        id
    )
    .fetch_all(&mut *db)
    .await?;
    let stores = sqlx::query_scalar!("select store_id from content_store where entry_id = $1 order by 1", id).fetch_all(&mut *db).await?;
    Ok(ContentPage {
        id,
        status: e.status,
        translations: texts
            .into_iter()
            .map(|t| {
                let (title, body_html, meta_title, meta_description) = (t.title, t.body_html, t.meta_title, t.meta_description);
                (t.locale, PageText { title, body_html, meta_title, meta_description })
            })
            .collect(),
        addresses: address::load(db, &[id]).await?.remove(&id).unwrap_or_default(),
        stores,
        version: e.version,
    })
}
pub struct GetPage {
    pub id: Uuid,
}
impl Query for GetPage {
    type Output = ContentPage;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<ContentPage> {
        load(&mut *ctx.db.acquire().await?, self.id).await
    }
}

/// Missing fields stay as they are.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PageChanges {
    pub status: Option<String>,
    /// Languages that are not mentioned stay as they are; `null` removes one.
    #[schema(schema_with = removable::<PageText>)]
    pub translations: Option<BTreeMap<String, Option<PageText>>>,
    /// Addresses that are not mentioned stay as they are; `null` makes a new one out of the title. The old one
    /// leads to the new one.
    #[schema(schema_with = removable_text)]
    pub addresses: Option<NewAddresses>,
    pub stores: Option<Vec<Uuid>>,
}

async fn apply(ctx: &mut Ctx<'_>, l: &Languages, id: Uuid, old: Option<&ContentPage>, c: &PageChanges) -> Result<()> {
    if let Some(s) = &c.status {
        if !["draft", "published"].contains(&s.as_str()) {
            return Err(invalid("bad_value", "status", "draft or published"));
        }
        sqlx::query!("update content_entry set status = $2 where id = $1", id, s).execute(&mut *ctx.db).await?;
    }
    for (locale, t) in c.translations.iter().flatten() {
        let at = |f: &str| format!("translations.{locale}.{f}");
        let Some(t) = t else {
            sqlx::query!("delete from content_translation where entry_id = $1 and locale = $2", id, locale as _)
                .execute(&mut *ctx.db)
                .await?;
            continue;
        };
        if old.is_some_and(|o| o.translations.get(locale) == Some(t)) {
            continue;
        }
        l.check("translations", locale)?;
        sqlx::query!(
            "insert into content_translation (entry_id, locale, title, body_html, meta_title, meta_description) values ($1, $2, $3, $4, $5, $6)
             on conflict (entry_id, locale) do update set title = excluded.title, body_html = excluded.body_html,
                meta_title = excluded.meta_title, meta_description = excluded.meta_description",
            id,
            locale as _,
            text(at("title"), &t.title, 200)?,
            html(at("body_html"), &t.body_html)?,
            optional_text(at("meta_title"), &t.meta_title, 300)?,
            optional_text(at("meta_description"), &t.meta_description, 1000)?
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    if let Some(stores) = &c.stores {
        no_repeats("stores", stores)?;
        check_stores(&mut *ctx.db, "stores", stores).await?;
        sqlx::query!("delete from content_store where entry_id = $1 and store_id <> all($2)", id, stores).execute(&mut *ctx.db).await?;
        sqlx::query!("insert into content_store select $1, s from unnest($2::uuid[]) s on conflict do nothing", id, stores)
            .execute(&mut *ctx.db)
            .await?;
    }
    let now = load(&mut *ctx.db, id).await?;
    if now.translations.is_empty() {
        return Err(invalid("required", format!("translations.{}.title", l.main), "name it at least in one language"));
    }
    let names = now.translations.iter().map(|(l, t)| (l.as_str(), t.title.as_str())).collect();
    let page = address::Page { kind: address::PAGE, id, stores: &now.stores, names };
    address::keep(&mut *ctx.db, &page, &c.addresses.clone().unwrap_or_default()).await
}

/// Without `stores` it appears in all of them.
pub struct CreatePage {
    pub changes: PageChanges,
}
impl Command for CreatePage {
    type Output = Uuid;
    const NAME: &'static str = "page.create";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let l = languages(&mut *ctx.db).await?;
        let id = Uuid::now_v7();
        sqlx::query!("insert into content_entry (id, updated_at) values ($1, $2)", id, ctx.now as _).execute(&mut *ctx.db).await?;
        if self.changes.stores.is_none() {
            sqlx::query!("insert into content_store select $1, id from store", id).execute(&mut *ctx.db).await?;
        }
        apply(ctx, &l, id, None, &self.changes).await?;
        let made = serde_json::to_value(load(&mut *ctx.db, id).await?)?;
        announce(ctx, Self::NAME, ("page", id), diff(&json!({}), &made)).await?;
        Ok(id)
    }
}

pub struct UpdatePage {
    pub id: Uuid,
    pub version: Option<i32>,
    pub changes: PageChanges,
}
impl Command for UpdatePage {
    type Output = ();
    const NAME: &'static str = "page.update";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!("select id from content_entry where id = $1 for update", self.id).fetch_optional(&mut *ctx.db).await?;
        let old = load(&mut *ctx.db, self.id).await?;
        if self.version.is_some_and(|v| v != old.version) {
            return Err(AppError::conflict("stale", "somebody else has changed this page"));
        }
        let l = languages(&mut *ctx.db).await?;
        apply(ctx, &l, self.id, Some(&old), &self.changes).await?;
        let changes = diff(&serde_json::to_value(old)?, &serde_json::to_value(load(&mut *ctx.db, self.id).await?)?);
        if changes.is_empty() {
            return ctx.nothing_changed();
        }
        sqlx::query!("update content_entry set version = version + 1, updated_at = $2 where id = $1", self.id, ctx.now as _)
            .execute(&mut *ctx.db)
            .await?;
        announce(ctx, Self::NAME, ("page", self.id), changes).await
    }
}

/// Its addresses become free, and menus stop showing it.
pub struct DeletePage {
    pub id: Uuid,
}
impl Command for DeletePage {
    type Output = ();
    const NAME: &'static str = "page.delete";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = load(&mut *ctx.db, self.id).await?;
        sqlx::query!("delete from content_entry where id = $1", self.id).execute(&mut *ctx.db).await?;
        address::delete(&mut *ctx.db, self.id).await?;
        announce(ctx, Self::NAME, ("page", self.id), diff(&serde_json::to_value(old)?, &json!({}))).await
    }
}
