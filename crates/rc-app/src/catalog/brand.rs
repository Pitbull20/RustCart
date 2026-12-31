//! Brands.

use super::{announce, check_pictures, diff, given, in_use, invalid, product, text};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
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

#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BrandChanges {
    pub name: Option<String>,
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<Uuid>)]
    pub media_id: Option<Option<Uuid>>,
}
/// Creates a brand, or changes it if `id` is given.
pub struct SaveBrand {
    pub id: Option<Uuid>,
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
            Some(id) => Some(
                sqlx::query!("select name, media_id from brand where id = $1 for update", id)
                    .fetch_optional(&mut *ctx.db)
                    .await?
                    .ok_or(AppError::NotFound("brand"))?,
            ),
        };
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
        let before = old.as_ref().map_or(json!({}), |o| json!({ "name": o.name, "media_id": o.media_id }));
        let changes = diff(&before, &json!({ "name": name, "media_id": media }));
        if changes.is_empty() {
            ctx.nothing_changed()?;
            return Ok(id);
        }
        if old.is_some_and(|o| o.name != name) {
            // The brand is a part of what products are found by, and there may be thousands of them.
            product::refresh_later(ctx, product::Whose { brand: Some(id), ..Default::default() }).await?;
        }
        let action = if self.id.is_none() { "brand.create" } else { "brand.update" };
        announce(ctx, action, ("brand", id), changes).await?;
        Ok(id)
    }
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
        announce(ctx, Self::NAME, ("brand", self.id), diff(&json!({ "name": name }), &json!({}))).await
    }
}
