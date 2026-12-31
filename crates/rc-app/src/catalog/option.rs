//! What variants of a product differ in: colour, size. Types are common for all products, so a filter by
//! colour works across the whole shop.

use super::{Labels, Languages, announce, check_pictures, code, diff, in_use, invalid, languages, read_labels};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct OptionType {
    pub id: Uuid,
    pub code: String,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    /// `buttons`, `select`, `swatch` or `image`.
    pub display: String,
    pub values: Vec<OptionValue>,
    /// How many products have it.
    pub products: i64,
    /// Pass it back when saving.
    pub version: i32,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct OptionValue {
    pub id: Uuid,
    pub code: String,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    /// `#rrggbb`
    pub swatch: Option<String>,
    pub media_id: Option<Uuid>,
}
/// `None` means all of them. Counting products takes a tenth of a second in a big shop, so only lists do it.
pub(crate) async fn load(db: &mut PgConnection, id: Option<Uuid>, count: bool) -> Result<Vec<OptionType>> {
    let mut values = sqlx::query!(
        "select id, option_type_id, code, label, swatch, media_id from option_value where $1::uuid is null or option_type_id = $1
         order by option_type_id, position, id",
        id
    )
    .fetch_all(&mut *db)
    .await?;
    let types = sqlx::query!(
        "select t.id, t.code, t.label, t.display, t.version, (select count(*) from product_option p where p.option_type_id = t.id and $2) as \"products!\"
         from option_type t where $1::uuid is null or t.id = $1 order by t.code",
        id,
        count
    )
    .fetch_all(db)
    .await?;
    Ok(types
        .into_iter()
        .map(|t| OptionType {
            id: t.id,
            code: t.code,
            label: read_labels(t.label),
            display: t.display,
            products: t.products,
            version: t.version,
            values: values
                .extract_if(.., |v| v.option_type_id == t.id)
                .map(|v| OptionValue { id: v.id, code: v.code, label: read_labels(v.label), swatch: v.swatch, media_id: v.media_id })
                .collect(),
        })
        .collect())
}
pub struct ListOptions;
impl Query for ListOptions {
    type Output = Vec<OptionType>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<OptionType>> {
        load(&mut *ctx.db.acquire().await?, None, true).await
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OptionInput {
    /// Made from the label if empty.
    pub code: Option<String>,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    /// `buttons` if empty.
    pub display: Option<String>,
    /// All values in their order. A value without `id` is new; one that is not here is removed.
    pub values: Vec<OptionValueInput>,
    /// From the last read; protects from overwriting somebody else's changes.
    pub version: Option<i32>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OptionValueInput {
    pub id: Option<Uuid>,
    pub code: Option<String>,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    pub swatch: Option<String>,
    pub media_id: Option<Uuid>,
}
const MAX_VALUES: usize = 1000;

/// Creates a type, or changes it if `id` is given.
pub struct SaveOption {
    pub id: Option<Uuid>,
    pub input: OptionInput,
}
impl Command for SaveOption {
    type Output = Uuid;
    const NAME: &'static str = "option.save";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        save(ctx, self.id, &self.input).await
    }
}
async fn save(ctx: &mut Ctx<'_>, given_id: Option<Uuid>, i: &OptionInput) -> Result<Uuid> {
    // Codes are checked against the list, so savers of options go one after another.
    sqlx::query!("lock table option_type in share row exclusive mode").execute(&mut *ctx.db).await?;
    let l = languages(&mut *ctx.db).await?;
    let old = match given_id {
        None => None,
        Some(id) => Some(load(&mut *ctx.db, Some(id), false).await?.pop().ok_or(AppError::NotFound("option"))?),
    };
    if let (Some(v), Some(o)) = (i.version, &old)
        && v != o.version
    {
        return Err(AppError::conflict("stale", "somebody else has changed this option"));
    }
    let label = l.labels("label", &i.label, old.as_ref().map(|o| &o.label), 100)?;
    let display = i.display.as_deref().or(old.as_ref().map(|o| o.display.as_str())).unwrap_or("buttons");
    if !["buttons", "select", "swatch", "image"].contains(&display) {
        return Err(invalid("bad_value", "display", "buttons, select, swatch or image"));
    }
    if i.values.len() > MAX_VALUES {
        return Err(invalid("too_many", "values", format!("up to {MAX_VALUES} values")));
    }
    let code_of_type = match (&i.code, &old) {
        (None, Some(o)) => o.code.clone(),
        (typed, _) => {
            let taken = sqlx::query_scalar!("select code from option_type where $1::uuid is null or id <> $1", given_id)
                .fetch_all(&mut *ctx.db)
                .await?;
            code(typed.as_deref(), l.pick(&label), &taken)?
        }
    };
    let id = given_id.unwrap_or_else(Uuid::now_v7);
    sqlx::query!(
        "insert into option_type (id, code, label, display) values ($1, $2, $3, $4)
         on conflict (id) do update set code = excluded.code, label = excluded.label, display = excluded.display",
        id,
        code_of_type,
        json!(label),
        display
    )
    .execute(&mut *ctx.db)
    .await?;

    let known = old.as_ref().map(|o| &o.values[..]).unwrap_or_default();
    let kept: Vec<Uuid> = i.values.iter().filter_map(|v| v.id).collect();
    super::no_repeats("values", &kept)?;
    if let Some(n) = i.values.iter().position(|v| v.id.is_some_and(|id| !known.iter().any(|k| k.id == id))) {
        return Err(invalid("unknown_value", format!("values.{n}"), "no such value in this option"));
    }
    sqlx::query!("delete from option_value where option_type_id = $1 and id <> all($2)", id, &kept)
        .execute(&mut *ctx.db)
        .await
        .map_err(in_use("value_in_use", "some variants have a value that you are removing"))?;
    let mut codes: Vec<String> = known.iter().filter(|k| kept.contains(&k.id)).map(|k| k.code.clone()).collect();
    for (n, v) in i.values.iter().enumerate() {
        let at = |f: &str| format!("values.{n}.{f}");
        let before = v.id.and_then(|id| known.iter().find(|k| k.id == id));
        let label = l.labels(&at("label"), &v.label, before.map(|b| &b.label), 100)?;
        let swatch = v.swatch.as_deref().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        if swatch.as_ref().is_some_and(|s| s.len() != 7 || !s.starts_with('#') || !s[1..].bytes().all(|b| b.is_ascii_hexdigit())) {
            return Err(invalid("bad_color", at("swatch"), "for example #ff8800"));
        }
        check_pictures(&mut *ctx.db, &at("media_id"), v.media_id.as_slice()).await?;
        let own = match (&v.code, before) {
            (None, Some(b)) => b.code.clone(),
            (typed, _) => {
                codes.retain(|c| before.is_none_or(|b| *c != b.code));
                code(typed.as_deref(), l.pick(&label), &codes).map_err(|e| match e {
                    AppError::Invalid { code, detail, .. } => invalid(code, at("code"), detail),
                    e => e,
                })?
            }
        };
        codes.push(own.clone());
        sqlx::query!(
            "insert into option_value (id, option_type_id, code, label, swatch, media_id, position) values ($1, $2, $3, $4, $5, $6, $7)
             on conflict (id) do update set code = excluded.code, label = excluded.label, swatch = excluded.swatch,
                media_id = excluded.media_id, position = excluded.position",
            v.id.unwrap_or_else(Uuid::now_v7),
            id,
            own,
            json!(label),
            swatch,
            v.media_id,
            n as i32
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    let made = load(&mut *ctx.db, Some(id), false).await?.pop();
    let changes = diff(&by_code(old.as_ref()), &by_code(made.as_ref()));
    if changes.is_empty() {
        ctx.nothing_changed()?;
    } else {
        sqlx::query!("update option_type set version = version + 1 where id = $1 and $2", id, given_id.is_some())
            .execute(&mut *ctx.db)
            .await?;
        let action = if given_id.is_none() { "option.create" } else { "option.update" };
        if old.is_some() {
            // Names of values are a part of what products are found by.
            super::product::refresh_later(ctx, super::product::Whose { uses: Some(id), ..Default::default() }).await?;
        }
        announce(ctx, action, ("option", id), changes).await?;
    }
    Ok(id)
}
/// Adds one value without touching the others, or finds the one that is already called so.
pub struct AddOptionValue {
    pub option: Uuid,
    /// In the main language.
    pub label: String,
}
impl Command for AddOptionValue {
    type Output = OptionValue;
    const NAME: &'static str = "option.add_value";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<OptionValue> {
        let l = languages(&mut *ctx.db).await?;
        let (v, new) = add_value(ctx, &l, self.option, &self.label).await?;
        if !new {
            ctx.nothing_changed()?;
        }
        Ok(v)
    }
}
/// Adds one value at the end, or finds the one that is already there (then `false`). For the import: it must not touch other
/// values, because a person may be editing them at this very moment.
pub(crate) async fn add_value(ctx: &mut Ctx<'_>, l: &Languages, option: Uuid, text: &str) -> Result<(OptionValue, bool)> {
    sqlx::query!("select id from option_type where id = $1 for update", option).fetch_optional(&mut *ctx.db).await?;
    let t = load(&mut *ctx.db, Some(option), false).await?.pop().ok_or(AppError::NotFound("option"))?;
    if let Some(v) = t.values.iter().find(|v| super::called(&v.code, &v.label, text)) {
        return Ok((v.clone(), false));
    }
    if t.values.len() >= MAX_VALUES {
        return Err(invalid("too_many", "values", format!("up to {MAX_VALUES} values")));
    }
    let label = l.labels("label", &[(l.main.clone(), text.to_string())].into(), None, 100)?;
    let codes: Vec<String> = t.values.iter().map(|v| v.code.clone()).collect();
    let v = OptionValue { id: Uuid::now_v7(), code: code(None, l.pick(&label), &codes)?, label, swatch: None, media_id: None };
    sqlx::query!(
        "insert into option_value (id, option_type_id, code, label, position) values ($1, $2, $3, $4, $5)",
        v.id,
        option,
        v.code,
        json!(v.label),
        t.values.len() as i32
    )
    .execute(&mut *ctx.db)
    .await?;
    sqlx::query!("update option_type set version = version + 1 where id = $1", option).execute(&mut *ctx.db).await?;
    announce(ctx, "option.update", ("option", option), diff(&json!({}), &json!({ "values": { v.code.clone(): v.label } }))).await?;
    Ok((v, true))
}
/// Values under their codes: in the log it is clear which one has changed.
fn by_code(t: Option<&OptionType>) -> serde_json::Value {
    let Some(t) = t else { return json!({}) };
    let values: serde_json::Map<_, _> = t
        .values
        .iter()
        .enumerate()
        .map(|(n, v)| (v.code.clone(), json!({ "label": v.label, "swatch": v.swatch, "media_id": v.media_id, "position": n })))
        .collect();
    json!({ "code": t.code, "label": t.label, "display": t.display, "values": values })
}

pub struct DeleteOption {
    pub id: Uuid,
}
impl Command for DeleteOption {
    type Output = ();
    const NAME: &'static str = "option.delete";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = load(&mut *ctx.db, Some(self.id), false).await?.pop().ok_or(AppError::NotFound("option"))?;
        sqlx::query!("delete from option_type where id = $1", self.id)
            .execute(&mut *ctx.db)
            .await
            .map_err(in_use("option_in_use", "some products have this option"))?;
        announce(ctx, Self::NAME, ("option", self.id), diff(&by_code(Some(&old)), &json!({}))).await
    }
}
