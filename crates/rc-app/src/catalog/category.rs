//! The tree of categories. Every category knows its whole path, so "everything inside" is one condition.

use super::address::{self, Addresses, NewAddresses};
use super::{
    Languages, announce, check_pictures, check_stores, diff, given, html, invalid, languages, no_repeats, optional_text, product,
    removable, removable_text, text,
};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

/// One line of the tree.
#[derive(Serialize, utoipa::ToSchema)]
pub struct CategoryNode {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    /// Names in all languages.
    #[schema(value_type = BTreeMap<String, String>)]
    pub names: serde_json::Value,
    /// `active` or `hidden`.
    pub status: String,
    pub media_id: Option<Uuid>,
    pub stores: Vec<Uuid>,
    /// Products that lie right here, without those in subcategories: `direct=true` in the list shows the same ones.
    /// With subcategories it would take a third of a second in a big shop.
    pub products: i64,
}
/// The whole tree as a list: parents go before children, neighbours in their order.
pub struct ListCategories;
impl Query for ListCategories {
    type Output = Vec<CategoryNode>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<CategoryNode>> {
        Ok(sqlx::query_as!(
            CategoryNode,
            "select c.id, c.parent_id, c.status, c.media_id,
                (select coalesce(jsonb_object_agg(locale, name), '{}') from category_translation t where t.category_id = c.id) as \"names!\",
                array(select store_id from category_store s where s.category_id = c.id order by 1) as \"stores!\",
                coalesce(n.n, 0) as \"products!\"
             from category c left join (select category_id, count(*) n from product_category group by 1) n on n.category_id = c.id
             order by cardinality(c.path), c.position, c.id"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CategoryText {
    pub name: String,
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Category {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub status: String,
    pub media_id: Option<Uuid>,
    pub translations: BTreeMap<String, CategoryText>,
    /// Of its page, in every language that has a text.
    #[schema(value_type = BTreeMap<String, String>)]
    pub addresses: Addresses,
    pub stores: Vec<Uuid>,
    /// Pass it back when saving.
    pub version: i32,
}
async fn load(db: &mut PgConnection, id: Uuid) -> Result<Category> {
    let c = sqlx::query!("select parent_id, status, media_id, version from category where id = $1", id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(AppError::NotFound("category"))?;
    let texts = sqlx::query!(
        "select locale as \"locale: String\", name, description_html, meta_title, meta_description from category_translation where category_id = $1",
        id
    )
    .fetch_all(&mut *db)
    .await?;
    let stores =
        sqlx::query_scalar!("select store_id from category_store where category_id = $1 order by 1", id).fetch_all(&mut *db).await?;
    Ok(Category {
        id,
        parent_id: c.parent_id,
        status: c.status,
        media_id: c.media_id,
        translations: texts
            .into_iter()
            .map(|t| {
                let (name, description_html, meta_title, meta_description) = (t.name, t.description_html, t.meta_title, t.meta_description);
                (t.locale, CategoryText { name, description_html, meta_title, meta_description })
            })
            .collect(),
        addresses: address::load(db, &[id]).await?.remove(&id).unwrap_or_default(),
        stores,
        version: c.version,
    })
}
pub struct GetCategory {
    pub id: Uuid,
}
impl Query for GetCategory {
    type Output = Category;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Category> {
        load(&mut *ctx.db.acquire().await?, self.id).await
    }
}

/// Missing fields stay as they are.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CategoryChanges {
    pub status: Option<String>,
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<Uuid>)]
    pub media_id: Option<Option<Uuid>>,
    /// Languages that are not mentioned stay as they are; `null` removes one.
    #[schema(schema_with = removable::<CategoryText>)]
    pub translations: Option<BTreeMap<String, Option<CategoryText>>>,
    /// Addresses that are not mentioned stay as they are; `null` makes a new one out of the name. The old one
    /// leads to the new one.
    #[schema(schema_with = removable_text)]
    pub addresses: Option<NewAddresses>,
    pub stores: Option<Vec<Uuid>>,
}

async fn apply(ctx: &mut Ctx<'_>, l: &Languages, id: Uuid, old: Option<&Category>, c: &CategoryChanges) -> Result<()> {
    if let Some(s) = &c.status {
        if !["active", "hidden"].contains(&s.as_str()) {
            return Err(invalid("bad_value", "status", "active or hidden"));
        }
        sqlx::query!("update category set status = $2 where id = $1", id, s).execute(&mut *ctx.db).await?;
    }
    if let Some(m) = c.media_id {
        check_pictures(&mut *ctx.db, "media_id", m.as_slice()).await?;
        sqlx::query!("update category set media_id = $2 where id = $1", id, m).execute(&mut *ctx.db).await?;
    }
    for (locale, t) in c.translations.iter().flatten() {
        let at = |f: &str| format!("translations.{locale}.{f}");
        let Some(t) = t else {
            sqlx::query!("delete from category_translation where category_id = $1 and locale = $2", id, locale as _)
                .execute(&mut *ctx.db)
                .await?;
            continue;
        };
        if old.is_some_and(|o| o.translations.get(locale) == Some(t)) {
            continue;
        }
        l.check("translations", locale)?;
        sqlx::query!(
            "insert into category_translation (category_id, locale, name, description_html, meta_title, meta_description) values ($1, $2, $3, $4, $5, $6)
             on conflict (category_id, locale) do update set name = excluded.name, description_html = excluded.description_html,
                meta_title = excluded.meta_title, meta_description = excluded.meta_description",
            id,
            locale as _,
            text(at("name"), &t.name, 200)?,
            html(at("description_html"), &t.description_html)?,
            optional_text(at("meta_title"), &t.meta_title, 300)?,
            optional_text(at("meta_description"), &t.meta_description, 1000)?
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    if let Some(stores) = &c.stores {
        no_repeats("stores", stores)?;
        check_stores(&mut *ctx.db, "stores", stores).await?;
        sqlx::query!("delete from category_store where category_id = $1 and store_id <> all($2)", id, stores).execute(&mut *ctx.db).await?;
        sqlx::query!("insert into category_store select $1, s from unnest($2::uuid[]) s on conflict do nothing", id, stores)
            .execute(&mut *ctx.db)
            .await?;
    }
    let now = load(&mut *ctx.db, id).await?;
    if now.translations.is_empty() {
        return Err(invalid("required", format!("translations.{}.name", l.main), "name it at least in one language"));
    }
    let names = now.translations.iter().map(|(l, t)| (l.as_str(), t.name.as_str())).collect();
    let page = address::Page { kind: address::CATEGORY, id, stores: &now.stores, names };
    address::keep(&mut *ctx.db, &page, &c.addresses.clone().unwrap_or_default()).await
}

/// Changes of the tree go one after another: two parallel moves could make a loop out of two correct ones.
pub(crate) async fn lock_tree(db: &mut PgConnection) -> Result<()> {
    sqlx::query!("lock table category in share row exclusive mode").execute(db).await?;
    Ok(())
}
async fn path_of(db: &mut PgConnection, id: Option<Uuid>) -> Result<Vec<Uuid>> {
    let Some(id) = id else { return Ok(Vec::new()) };
    sqlx::query_scalar!("select path from category where id = $1", id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| invalid("unknown_category", "parent_id", "no such category"))
}
fn too_deep(e: sqlx::Error) -> AppError {
    if violated(&e) == Some("category_depth") { invalid("too_deep", "parent_id", "up to 10 levels") } else { e.into() }
}

pub struct CreateCategory {
    pub parent_id: Option<Uuid>,
    pub changes: CategoryChanges,
}
impl Command for CreateCategory {
    type Output = Uuid;
    const NAME: &'static str = "category.create";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let l = languages(&mut *ctx.db).await?;
        lock_tree(&mut *ctx.db).await?;
        create(ctx, &l, self.parent_id, &self.changes).await
    }
}
/// The tree must be locked. Also used by the import, which creates categories it has not met before.
pub(crate) async fn create(ctx: &mut Ctx<'_>, l: &Languages, parent: Option<Uuid>, changes: &CategoryChanges) -> Result<Uuid> {
    let id = Uuid::now_v7();
    let mut path = path_of(&mut *ctx.db, parent).await?;
    path.push(id);
    sqlx::query!(
        "insert into category (id, parent_id, path, position)
         select $1, $2, $3, coalesce(max(position) + 1, 0) from category where parent_id is not distinct from $2",
        id,
        parent,
        &path
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(too_deep)?;
    if changes.stores.is_none() {
        sqlx::query!("insert into category_store select $1, id from store", id).execute(&mut *ctx.db).await?;
    }
    apply(ctx, l, id, None, changes).await?;
    let made = load(&mut *ctx.db, id).await?;
    announce(ctx, "category.create", ("category", id), diff(&json!({}), &serde_json::to_value(made)?)).await?;
    Ok(id)
}

pub struct UpdateCategory {
    pub id: Uuid,
    pub version: Option<i32>,
    pub changes: CategoryChanges,
}
impl Command for UpdateCategory {
    type Output = ();
    const NAME: &'static str = "category.update";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!("select id from category where id = $1 for update", self.id).fetch_optional(&mut *ctx.db).await?;
        let old = load(&mut *ctx.db, self.id).await?;
        if self.version.is_some_and(|v| v != old.version) {
            return Err(AppError::conflict("stale", "somebody else has changed this category"));
        }
        let l = languages(&mut *ctx.db).await?;
        apply(ctx, &l, self.id, Some(&old), &self.changes).await?;
        let changes = diff(&serde_json::to_value(old)?, &serde_json::to_value(load(&mut *ctx.db, self.id).await?)?);
        if changes.is_empty() {
            return ctx.nothing_changed();
        }
        sqlx::query!("update category set version = version + 1 where id = $1", self.id).execute(&mut *ctx.db).await?;
        // Products are found by names of categories, but not of hidden ones.
        if changes.keys().any(|k| k.starts_with("translations") || k == "status") {
            product::refresh_later(ctx, product::Whose { category: Some(self.id), ..Default::default() }).await?;
        }
        announce(ctx, Self::NAME, ("category", self.id), changes).await
    }
}

/// To another parent or to another place among neighbours.
pub struct MoveCategory {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    /// The neighbour to stand in front of. `None` means the last place.
    pub before: Option<Uuid>,
}
impl Command for MoveCategory {
    type Output = ();
    const NAME: &'static str = "category.move";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        lock_tree(&mut *ctx.db).await?;
        let old = sqlx::query!("select parent_id, path from category where id = $1", self.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("category"))?;
        let above = path_of(&mut *ctx.db, self.parent_id).await?;
        if above.contains(&self.id) {
            return Err(invalid("inside_itself", "parent_id", "a category cannot be moved into itself"));
        }
        if old.parent_id != self.parent_id {
            sqlx::query!(
                "update category set path = $2::uuid[] || path[$3:], parent_id = case when id = $1 then $4 else parent_id end where path @> array[$1::uuid]",
                self.id,
                &above,
                old.path.len() as i32,
                self.parent_id
            )
            .execute(&mut *ctx.db)
            .await
            .map_err(too_deep)?;
        }
        let mut order = sqlx::query_scalar!(
            "select id from category where parent_id is not distinct from $1 and id <> $2 order by position, id",
            self.parent_id,
            self.id
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        let at = match self.before {
            None => order.len(),
            Some(b) => order.iter().position(|i| *i == b).ok_or_else(|| invalid("unknown_category", "before", "not a neighbour"))?,
        };
        order.insert(at, self.id);
        let moved = sqlx::query!(
            "update category c set position = o.n - 1 from unnest($1::uuid[]) with ordinality o(id, n) where c.id = o.id and c.position <> o.n - 1",
            &order
        )
        .execute(&mut *ctx.db)
        .await?;
        if moved.rows_affected() == 0 && old.parent_id == self.parent_id {
            return ctx.nothing_changed();
        }
        let mut changes = serde_json::Map::new();
        changes.insert("position".into(), json!({ "to": at }));
        if old.parent_id != self.parent_id {
            changes.insert("parent_id".into(), json!({ "from": old.parent_id, "to": self.parent_id }));
            // Products are found by names of all categories above them.
            product::refresh_later(ctx, product::Whose { category: Some(self.id), ..Default::default() }).await?;
        }
        announce(ctx, Self::NAME, ("category", self.id), changes).await
    }
}

/// Products stay, they only stop being here.
pub struct DeleteCategory {
    pub id: Uuid,
}
impl Command for DeleteCategory {
    type Output = ();
    const NAME: &'static str = "category.delete";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        lock_tree(&mut *ctx.db).await?;
        let old = load(&mut *ctx.db, self.id).await?;
        let children = sqlx::query_scalar!("select exists (select from category where parent_id = $1) as \"e!\"", self.id)
            .fetch_one(&mut *ctx.db)
            .await?;
        if children {
            return Err(AppError::conflict("has_subcategories", "move or delete subcategories first"));
        }
        // Whoever had this category as the main one gets the next of their own.
        let orphans = sqlx::query_scalar!("delete from product_category where category_id = $1 returning product_id", self.id)
            .fetch_all(&mut *ctx.db)
            .await?;
        sqlx::query!(
            "update product_category pc set is_primary = true
             from (select distinct on (product_id) product_id, category_id from product_category
                   where product_id = any($1) and not exists (select from product_category x where x.product_id = product_category.product_id and x.is_primary)
                   order by product_id, position, category_id) n
             where pc.product_id = n.product_id and pc.category_id = n.category_id",
            &orphans
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("delete from category where id = $1", self.id).execute(&mut *ctx.db).await?;
        // Those products are not found by its name any more.
        for ids in orphans.chunks(product::PORTION) {
            product::refresh_later(ctx, product::Whose { ids: Some(ids.to_vec()), ..Default::default() }).await?;
        }
        address::delete(&mut *ctx.db, self.id).await?;
        announce(ctx, Self::NAME, ("category", self.id), diff(&serde_json::to_value(old)?, &json!({}))).await
    }
}
