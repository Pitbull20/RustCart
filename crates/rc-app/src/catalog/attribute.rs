//! Attributes describe a product but do not make variants: material, power, compatibility. They have types,
//! so "power from 500 to 800 W" is a filter, not a search in a text.

use super::{Labels, Languages, announce, code, diff, in_use, invalid, languages, optional_text, read_labels};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Attribute {
    pub id: Uuid,
    pub code: String,
    /// `text`, `number`, `bool`, `date` or `enum`. Cannot be changed.
    pub kind: String,
    /// For numbers: `W`, `cm`.
    pub unit: String,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    pub filterable: bool,
    pub comparable: bool,
    /// For `enum`.
    pub choices: Vec<AttributeChoice>,
    /// How many products have it.
    pub products: i64,
    /// Pass it back when saving.
    pub version: i32,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct AttributeChoice {
    pub id: Uuid,
    pub code: String,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
}
/// `None` means all of them. Counting products takes a tenth of a second in a big shop, so only lists do it.
pub(crate) async fn load(db: &mut PgConnection, id: Option<Uuid>, count: bool) -> Result<Vec<Attribute>> {
    let mut choices = sqlx::query!(
        "select id, attribute_id, code, label from attribute_choice where $1::uuid is null or attribute_id = $1 order by attribute_id, position, id",
        id
    )
    .fetch_all(&mut *db)
    .await?;
    let all = sqlx::query!(
        "select a.id, a.code, a.kind, a.unit, a.label, a.filterable, a.comparable, a.version, coalesce(n.n, 0) as \"products!\"
         from attribute a left join (select attribute_id, count(distinct product_id) n from product_attribute where $2 group by 1) n on n.attribute_id = a.id
         where $1::uuid is null or a.id = $1 order by a.position, a.id",
        id,
        count
    )
    .fetch_all(db)
    .await?;
    Ok(all
        .into_iter()
        .map(|a| Attribute {
            id: a.id,
            code: a.code,
            kind: a.kind,
            unit: a.unit,
            label: read_labels(a.label),
            filterable: a.filterable,
            comparable: a.comparable,
            products: a.products,
            version: a.version,
            choices: choices
                .extract_if(.., |c| c.attribute_id == a.id)
                .map(|c| AttributeChoice { id: c.id, code: c.code, label: read_labels(c.label) })
                .collect(),
        })
        .collect())
}
pub struct ListAttributes;
impl Query for ListAttributes {
    type Output = Vec<Attribute>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<Attribute>> {
        load(&mut *ctx.db.acquire().await?, None, true).await
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AttributeInput {
    /// Made from the label if empty.
    pub code: Option<String>,
    /// Only for a new one: values of other products would lose their meaning.
    pub kind: Option<String>,
    pub unit: String,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
    pub filterable: bool,
    pub comparable: bool,
    /// All choices in their order. One without `id` is new; one that is not here is removed.
    pub choices: Vec<AttributeChoiceInput>,
    /// From the last read; protects from overwriting somebody else's changes.
    pub version: Option<i32>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AttributeChoiceInput {
    pub id: Option<Uuid>,
    pub code: Option<String>,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub label: Labels,
}
const MAX_CHOICES: usize = 2000;

/// Creates an attribute, or changes it if `id` is given.
pub struct SaveAttribute {
    pub id: Option<Uuid>,
    pub input: AttributeInput,
}
impl Command for SaveAttribute {
    type Output = Uuid;
    const NAME: &'static str = "attribute.save";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        save(ctx, self.id, &self.input).await
    }
}
async fn save(ctx: &mut Ctx<'_>, given_id: Option<Uuid>, i: &AttributeInput) -> Result<Uuid> {
    // Codes are checked against the list, so savers of attributes go one after another.
    sqlx::query!("lock table attribute in share row exclusive mode").execute(&mut *ctx.db).await?;
    let l = languages(&mut *ctx.db).await?;
    let old = match given_id {
        None => None,
        Some(id) => Some(load(&mut *ctx.db, Some(id), false).await?.pop().ok_or(AppError::NotFound("attribute"))?),
    };
    if let (Some(v), Some(o)) = (i.version, &old)
        && v != o.version
    {
        return Err(AppError::conflict("stale", "somebody else has changed this attribute"));
    }
    let kind = match (i.kind.as_deref(), &old) {
        (Some(k), Some(o)) if k != o.kind => {
            return Err(invalid("kind_is_final", "kind", "the type cannot be changed, make a new attribute"));
        }
        (_, Some(o)) => o.kind.clone(),
        (k, None) => k.unwrap_or("text").to_string(),
    };
    if !["text", "number", "bool", "date", "enum"].contains(&kind.as_str()) {
        return Err(invalid("bad_value", "kind", "text, number, bool, date or enum"));
    }
    if (kind != "enum" && !i.choices.is_empty()) || i.choices.len() > MAX_CHOICES {
        return Err(invalid("too_many", "choices", format!("choices are for enum, up to {MAX_CHOICES}")));
    }
    let label = l.labels("label", &i.label, old.as_ref().map(|o| &o.label), 100)?;
    let own_code = match (&i.code, &old) {
        (None, Some(o)) => o.code.clone(),
        (typed, _) => {
            let taken = sqlx::query_scalar!("select code from attribute where $1::uuid is null or id <> $1", given_id)
                .fetch_all(&mut *ctx.db)
                .await?;
            code(typed.as_deref(), l.pick(&label), &taken)?
        }
    };
    let id = given_id.unwrap_or_else(Uuid::now_v7);
    sqlx::query!(
        "insert into attribute (id, code, kind, unit, label, filterable, comparable, position)
         values ($1, $2, $3, $4, $5, $6, $7, (select coalesce(max(position) + 1, 0) from attribute))
         on conflict (id) do update set code = excluded.code, unit = excluded.unit, label = excluded.label,
            filterable = excluded.filterable, comparable = excluded.comparable",
        id,
        own_code,
        kind,
        optional_text("unit", &i.unit, 20)?,
        json!(label),
        i.filterable,
        i.comparable
    )
    .execute(&mut *ctx.db)
    .await?;

    let known = old.as_ref().map(|o| &o.choices[..]).unwrap_or_default();
    let kept: Vec<Uuid> = i.choices.iter().filter_map(|v| v.id).collect();
    super::no_repeats("choices", &kept)?;
    if let Some(n) = i.choices.iter().position(|v| v.id.is_some_and(|id| !known.iter().any(|k| k.id == id))) {
        return Err(invalid("unknown_value", format!("choices.{n}"), "no such choice in this attribute"));
    }
    sqlx::query!("delete from attribute_choice where attribute_id = $1 and id <> all($2)", id, &kept)
        .execute(&mut *ctx.db)
        .await
        .map_err(in_use("value_in_use", "some products have a value that you are removing"))?;
    let mut codes: Vec<String> = known.iter().filter(|k| kept.contains(&k.id)).map(|k| k.code.clone()).collect();
    for (n, v) in i.choices.iter().enumerate() {
        let before = v.id.and_then(|id| known.iter().find(|k| k.id == id));
        let label = l.labels(&format!("choices.{n}.label"), &v.label, before.map(|b| &b.label), 200)?;
        let own = match (&v.code, before) {
            (None, Some(b)) => b.code.clone(),
            (typed, _) => {
                codes.retain(|c| before.is_none_or(|b| *c != b.code));
                code(typed.as_deref(), l.pick(&label), &codes).map_err(|e| match e {
                    AppError::Invalid { code, detail, .. } => invalid(code, format!("choices.{n}.code"), detail),
                    e => e,
                })?
            }
        };
        codes.push(own.clone());
        sqlx::query!(
            "insert into attribute_choice (id, attribute_id, code, label, position) values ($1, $2, $3, $4, $5)
             on conflict (id) do update set code = excluded.code, label = excluded.label, position = excluded.position",
            v.id.unwrap_or_else(Uuid::now_v7),
            id,
            own,
            json!(label),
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
        sqlx::query!("update attribute set version = version + 1 where id = $1 and $2", id, given_id.is_some())
            .execute(&mut *ctx.db)
            .await?;
        let action = if given_id.is_none() { "attribute.create" } else { "attribute.update" };
        if old.is_some() {
            // Names of values are a part of what products are found by.
            super::product::refresh_later(ctx, super::product::Whose { uses: Some(id), ..Default::default() }).await?;
        }
        announce(ctx, action, ("attribute", id), changes).await?;
    }
    Ok(id)
}
/// Adds one choice without touching the others, or finds the one that is already called so.
pub struct AddAttributeChoice {
    pub attribute: Uuid,
    /// In the main language.
    pub label: String,
}
impl Command for AddAttributeChoice {
    type Output = AttributeChoice;
    const NAME: &'static str = "attribute.add_choice";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<AttributeChoice> {
        let l = languages(&mut *ctx.db).await?;
        let (c, new) = add_choice(ctx, &l, self.attribute, &self.label).await?;
        if !new {
            ctx.nothing_changed()?;
        }
        Ok(c)
    }
}
/// Adds one choice at the end, or finds the one that is already there. See `option::add_value`.
pub(crate) async fn add_choice(ctx: &mut Ctx<'_>, l: &Languages, attribute: Uuid, text: &str) -> Result<(AttributeChoice, bool)> {
    sqlx::query!("select id from attribute where id = $1 for update", attribute).fetch_optional(&mut *ctx.db).await?;
    let a = load(&mut *ctx.db, Some(attribute), false).await?.pop().ok_or(AppError::NotFound("attribute"))?;
    if let Some(c) = a.choices.iter().find(|c| super::called(&c.code, &c.label, text)) {
        return Ok((c.clone(), false));
    }
    if a.choices.len() >= MAX_CHOICES {
        return Err(invalid("too_many", "choices", format!("up to {MAX_CHOICES} choices")));
    }
    let label = l.labels("label", &[(l.main.clone(), text.to_string())].into(), None, 200)?;
    let codes: Vec<String> = a.choices.iter().map(|c| c.code.clone()).collect();
    let c = AttributeChoice { id: Uuid::now_v7(), code: code(None, l.pick(&label), &codes)?, label };
    sqlx::query!(
        "insert into attribute_choice (id, attribute_id, code, label, position) values ($1, $2, $3, $4, $5)",
        c.id,
        attribute,
        c.code,
        json!(c.label),
        a.choices.len() as i32
    )
    .execute(&mut *ctx.db)
    .await?;
    sqlx::query!("update attribute set version = version + 1 where id = $1", attribute).execute(&mut *ctx.db).await?;
    announce(ctx, "attribute.update", ("attribute", attribute), diff(&json!({}), &json!({ "choices": { c.code.clone(): c.label } })))
        .await?;
    Ok((c, true))
}

fn by_code(a: Option<&Attribute>) -> serde_json::Value {
    let Some(a) = a else { return json!({}) };
    let choices: serde_json::Map<_, _> =
        a.choices.iter().enumerate().map(|(n, c)| (c.code.clone(), json!({ "label": c.label, "position": n }))).collect();
    json!({ "code": a.code, "kind": a.kind, "unit": a.unit, "label": a.label, "filterable": a.filterable, "comparable": a.comparable, "choices": choices })
}

pub struct DeleteAttribute {
    pub id: Uuid,
}
impl Command for DeleteAttribute {
    type Output = ();
    const NAME: &'static str = "attribute.delete";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = load(&mut *ctx.db, Some(self.id), false).await?.pop().ok_or(AppError::NotFound("attribute"))?;
        sqlx::query!("delete from attribute where id = $1", self.id)
            .execute(&mut *ctx.db)
            .await
            .map_err(in_use("attribute_in_use", "some products have this attribute"))?;
        announce(ctx, Self::NAME, ("attribute", self.id), diff(&by_code(Some(&old)), &json!({}))).await
    }
}
