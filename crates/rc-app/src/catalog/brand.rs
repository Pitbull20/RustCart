//! Brands. A name and an address are the same in all languages, what is written about a brand is not.

use super::address::{self, NewAddresses};
use super::{Languages, announce, check_pictures, diff, given, html, in_use, invalid, languages, optional_text, product, removable, text};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct BrandView {
    pub id: Uuid,
    pub name: String,
    pub media_id: Option<Uuid>,
    pub products: i64,
}
pub struct ListBrands;
impl Query for ListBrands {
    type Output = Vec<BrandView>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<BrandView>> {
        Ok(sqlx::query_as!(
            BrandView,
            "select b.id, b.name, b.media_id, coalesce(n.n, 0) as \"products!\"
             from brand b left join (select brand_id, count(*) n from product group by 1) n on n.brand_id = b.id
             order by b.name collate \"und-x-icu\""
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BrandText {
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Brand {
    pub id: Uuid,
    pub name: String,
    pub media_id: Option<Uuid>,
    pub translations: BTreeMap<String, BrandText>,
    /// Of its page, in all languages. Empty for a moment after a store or a brand has come from an older version.
    pub address: String,
    /// Pass it back when saving.
    pub version: i32,
}
async fn load(db: &mut PgConnection, id: Uuid) -> Result<Brand> {
    let b = sqlx::query!("select name, media_id, version from brand where id = $1", id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(AppError::NotFound("brand"))?;
    let texts = sqlx::query!(
        "select locale as \"locale: String\", description_html, meta_title, meta_description from brand_translation where brand_id = $1",
        id
    )
    .fetch_all(&mut *db)
    .await?;
    let addresses = address::load(db, &[id]).await?.remove(&id).unwrap_or_default();
    let text = |description_html, meta_title, meta_description| BrandText { description_html, meta_title, meta_description };
    Ok(Brand {
        id,
        name: b.name,
        media_id: b.media_id,
        translations: texts.into_iter().map(|t| (t.locale, text(t.description_html, t.meta_title, t.meta_description))).collect(),
        address: addresses.into_values().next().unwrap_or_default(),
        version: b.version,
    })
}
pub struct GetBrand {
    pub id: Uuid,
}
impl Query for GetBrand {
    type Output = Brand;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Brand> {
        load(&mut *ctx.db.acquire().await?, self.id).await
    }
}

/// Missing fields stay as they are.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BrandChanges {
    pub name: Option<String>,
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<Uuid>)]
    pub media_id: Option<Option<Uuid>>,
    /// Languages that are not mentioned stay as they are; `null` removes one.
    #[schema(schema_with = removable::<BrandText>)]
    pub translations: Option<BTreeMap<String, Option<BrandText>>>,
    /// `null` makes a new one out of the name. The old one leads to the new one.
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<String>)]
    pub address: Option<Option<String>>,
}
/// Creates a brand, or changes it if `id` is given.
#[derive(Default)]
pub struct SaveBrand {
    pub id: Option<Uuid>,
    pub version: Option<i32>,
    pub changes: BrandChanges,
}
impl Command for SaveBrand {
    type Output = Uuid;
    const NAME: &'static str = "brand.save";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let old = match self.id {
            None => None,
            Some(id) => {
                sqlx::query!("select id from brand where id = $1 for update", id).fetch_optional(&mut *ctx.db).await?;
                Some(load(&mut *ctx.db, id).await?)
            }
        };
        if let (Some(o), Some(v)) = (&old, self.version)
            && o.version != v
        {
            return Err(AppError::conflict("stale", "somebody else has changed this brand"));
        }
        let name = match (&self.changes.name, &old) {
            (Some(n), _) => text("name", n, 200)?,
            (None, Some(o)) => o.name.clone(),
            (None, None) => return Err(invalid("required", "name", "cannot be empty")),
        };
        let media = self.changes.media_id.unwrap_or(old.as_ref().and_then(|o| o.media_id));
        check_pictures(&mut *ctx.db, "media_id", media.as_slice()).await?;
        let id = self.id.unwrap_or_else(Uuid::now_v7);
        sqlx::query!(
            "insert into brand (id, name, media_id) values ($1, $2, $3)
             on conflict (id) do update set name = excluded.name, media_id = excluded.media_id",
            id,
            name,
            media
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| if violated(&e) == Some("brand_name") { invalid("name_taken", "name", "such a brand exists") } else { e.into() })?;
        let l = languages(&mut *ctx.db).await?;
        for (locale, t) in self.changes.translations.iter().flatten() {
            let before = old.as_ref().and_then(|o| o.translations.get(locale));
            write_text(ctx, &l, id, locale, before, t.as_ref()).await?;
        }
        write_address(ctx, &l, id, &name, self.changes.address.as_ref()).await?;

        let now = load(&mut *ctx.db, id).await?;
        let before = old.as_ref().map_or(Ok(json!({})), serde_json::to_value)?;
        let changes = diff(&before, &serde_json::to_value(&now)?);
        if changes.is_empty() {
            ctx.nothing_changed()?;
            return Ok(id);
        }
        if let Some(o) = &old {
            sqlx::query!("update brand set version = version + 1 where id = $1", id).execute(&mut *ctx.db).await?;
            if o.name != now.name {
                // The brand is a part of what products are found by, and there may be thousands of them.
                product::refresh_later(ctx, product::Whose { brand: Some(id), ..Default::default() }).await?;
            }
        }
        let action = if old.is_none() { "brand.create" } else { "brand.update" };
        announce(ctx, action, ("brand", id), changes).await?;
        Ok(id)
    }
}
async fn write_text(
    ctx: &mut Ctx<'_>,
    l: &Languages,
    id: Uuid,
    locale: &str,
    before: Option<&BrandText>,
    new: Option<&BrandText>,
) -> Result<()> {
    if before == new {
        return Ok(());
    }
    let Some(t) = new.filter(|t| **t != BrandText::default()) else {
        sqlx::query!("delete from brand_translation where brand_id = $1 and locale = $2", id, locale as _).execute(&mut *ctx.db).await?;
        return Ok(());
    };
    l.check("translations", locale)?;
    let at = |f: &str| format!("translations.{locale}.{f}");
    sqlx::query!(
        "insert into brand_translation (brand_id, locale, description_html, meta_title, meta_description) values ($1, $2, $3, $4, $5)
         on conflict (brand_id, locale) do update set description_html = excluded.description_html, meta_title = excluded.meta_title,
            meta_description = excluded.meta_description",
        id,
        locale as _,
        html(at("description_html"), &t.description_html)?,
        optional_text(at("meta_title"), &t.meta_title, 300)?,
        optional_text(at("meta_description"), &t.meta_description, 1000)?
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(())
}
/// It is kept under one language, and all others fall back to it.
async fn write_address(ctx: &mut Ctx<'_>, l: &Languages, id: Uuid, name: &str, new: Option<&Option<String>>) -> Result<()> {
    // The main language may have changed since then, and the address should not.
    let kept = sqlx::query_scalar!("select locale as \"l!: String\" from url_canonical where entity_id = $1 limit 1", id)
        .fetch_optional(&mut *ctx.db)
        .await?;
    let locale = kept.unwrap_or_else(|| l.main.clone());
    let stores = sqlx::query_scalar!("select id from store").fetch_all(&mut *ctx.db).await?;
    let new: NewAddresses = new.map(|a| (locale.clone(), a.clone())).into_iter().collect();
    let page = address::Page { kind: address::BRAND, id, stores: &stores, names: [(locale.as_str(), name)].into() };
    address::keep(&mut *ctx.db, &page, &new).await.map_err(|e| match e {
        AppError::Invalid { code, field: Some(_), detail } => invalid(code, "address", detail),
        e => e,
    })
}

pub struct DeleteBrand {
    pub id: Uuid,
}
impl Command for DeleteBrand {
    type Output = ();
    const NAME: &'static str = "brand.delete";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let name = sqlx::query_scalar!("delete from brand where id = $1 returning name", self.id)
            .fetch_optional(&mut *ctx.db)
            .await
            .map_err(in_use("brand_in_use", "some products are of this brand"))?
            .ok_or(AppError::NotFound("brand"))?;
        address::delete(&mut *ctx.db, self.id).await?;
        announce(ctx, Self::NAME, ("brand", self.id), diff(&json!({ "name": name }), &json!({}))).await
    }
}
