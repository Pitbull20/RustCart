//! What the shop sells: categories, brands, options, attributes, products.

pub mod address;
pub mod attribute;
pub mod brand;
pub mod category;
pub mod option;
pub mod price;
pub mod product;
pub mod ready;
pub mod transfer;

use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Ctx, Event, Query, ReadCtx};
use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use uuid::Uuid;

/// A short text in several languages: `{"uk": "Колір", "en": "Colour"}`.
pub type Labels = BTreeMap<String, String>;

/// Languages of all stores together: the catalogue is common for them.
#[derive(Clone, Debug)]
pub struct Languages {
    /// Of the first store. Names in it are shown where there is no better choice.
    pub main: String,
    pub all: Vec<String>,
}
pub async fn languages(db: &mut PgConnection) -> Result<Languages> {
    let main = sqlx::query_scalar!("select default_locale as \"l!: String\" from store order by id limit 1")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(AppError::conflict("no_store", "create a store first: it decides which languages and currencies there are"))?;
    let all = sqlx::query_scalar!(
        "select locale as \"l!: String\" from store_locale group by locale order by locale <> $1, min(position), locale",
        &main as _
    )
    .fetch_all(db)
    .await?;
    Ok(Languages { main, all })
}

/// What forms of the catalogue need to know before they can be drawn.
#[derive(Serialize, utoipa::ToSchema)]
pub struct CatalogMeta {
    pub main_language: String,
    /// The main one goes first.
    pub languages: Vec<String>,
    /// Currencies that have a base price.
    pub currencies: Vec<BaseCurrency>,
    pub tax_classes: Vec<TaxClass>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct BaseCurrency {
    pub code: String,
    /// Decimal places: 2 for UAH, 0 for JPY.
    pub exponent: i16,
    pub prices_include_tax: bool,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct TaxClass {
    pub id: Uuid,
    pub name: String,
}
pub struct GetMeta;
impl Query for GetMeta {
    type Output = CatalogMeta;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<CatalogMeta> {
        let mut db = ctx.db.acquire().await?;
        let l = languages(&mut db).await?;
        Ok(CatalogMeta {
            main_language: l.main,
            languages: l.all,
            currencies: base_currencies(&mut db).await?,
            tax_classes: tax_classes(&mut db).await?,
        })
    }
}
pub(crate) async fn base_currencies(db: &mut PgConnection) -> Result<Vec<BaseCurrency>> {
    Ok(sqlx::query_as!(
        BaseCurrency,
        "select p.currency as \"code!: String\", c.exponent, p.prices_include_tax from price_list p join currency c on c.code = p.currency
         where p.kind = 'base' order by p.currency <> (select default_currency from store order by id limit 1), p.currency"
    )
    .fetch_all(db)
    .await?)
}
pub(crate) async fn tax_classes(db: &mut PgConnection) -> Result<Vec<TaxClass>> {
    Ok(sqlx::query_as!(TaxClass, "select id, name from tax_class order by code <> 'standard', name").fetch_all(db).await?)
}

// ---------- Checking what people type ----------

pub(crate) fn invalid(code: &'static str, field: impl Into<String>, detail: impl Into<String>) -> AppError {
    AppError::Invalid { code, field: Some(field.into()), detail: detail.into() }
}
/// Without spaces around, 1 to `max` characters.
pub(crate) fn text(field: impl Into<String>, v: &str, max: usize) -> Result<String> {
    let (v, field) = (v.trim(), field.into());
    if v.is_empty() {
        return Err(invalid("required", field, "cannot be empty"));
    }
    if v.chars().count() > max || v.contains('\0') {
        return Err(invalid("too_long", field, format!("up to {max} characters")));
    }
    Ok(v.into())
}
/// The same, but may be empty.
pub(crate) fn optional_text(field: impl Into<String>, v: &str, max: usize) -> Result<String> {
    if v.trim().is_empty() { Ok(String::new()) } else { text(field, v, max) }
}
/// A decimal number that is written exactly as it is stored: nothing is rounded silently.
pub(crate) fn number(field: impl Into<String>, v: &str, places: u32, max: i64) -> Result<Decimal> {
    let field = field.into();
    let n = signed_number(field.clone(), v, places, max)?;
    if n.is_sign_negative() && !n.is_zero() { Err(invalid("bad_number", field, "not below zero")) } else { Ok(n) }
}
/// The same for things that may be below zero: a fridge works at -18.
pub(crate) fn signed_number(field: impl Into<String>, v: &str, places: u32, max: i64) -> Result<Decimal> {
    let bad = || format!("a number, up to {places} decimal places");
    let n = v.trim().parse::<Decimal>().map(|n| n.normalize()).ok().filter(|n| n.scale() <= places && n.abs() <= Decimal::from(max));
    n.ok_or_else(|| invalid("bad_number", field, bad()))
}

impl Languages {
    pub(crate) fn check(&self, field: &str, locale: &str) -> Result<()> {
        if self.all.iter().any(|l| l == locale) {
            Ok(())
        } else {
            Err(invalid("unknown_language", format!("{field}.{locale}"), format!("no store speaks {locale}")))
        }
    }
    /// Languages that no store speaks any more may come back, so texts in them are kept: as they were, not new ones.
    pub(crate) fn kept<'a>(&'a self, old: &'a Labels) -> impl Iterator<Item = (&'a String, &'a String)> {
        old.iter().filter(|(l, _)| !self.all.contains(l))
    }
    /// Drops empty ones. At least one language must have a text.
    pub(crate) fn labels(&self, field: &str, given: &Labels, old: Option<&Labels>, max: usize) -> Result<Labels> {
        let mut out: Labels = old.into_iter().flat_map(|o| self.kept(o)).map(|(l, t)| (l.clone(), t.clone())).collect();
        for (locale, v) in given {
            if out.get(locale) == Some(v) {
                continue;
            }
            self.check(field, locale)?;
            let v = optional_text(format!("{field}.{locale}"), v, max)?;
            if !v.is_empty() {
                out.insert(locale.clone(), v);
            }
        }
        if out.is_empty() {
            Err(invalid("required", format!("{field}.{}", self.main), "name it at least in one language"))
        } else {
            Ok(out)
        }
    }
    /// The best label for a person who reads the main language.
    pub(crate) fn pick<'a>(&self, labels: &'a Labels) -> (&'a str, &'a str) {
        labels.get_key_value(&self.main).or_else(|| labels.iter().next()).map_or(("", ""), |(l, t)| (l, t))
    }
}
/// The API description of a map where `null` removes an entry: utoipa has no words for it.
pub(crate) fn removable<T: utoipa::ToSchema>() -> utoipa::openapi::Schema {
    map_of(utoipa::openapi::Ref::from_schema_name(T::name()).into())
}
/// The same for plain texts.
pub(crate) fn removable_text() -> utoipa::openapi::Schema {
    use utoipa::openapi::schema::{ObjectBuilder, Type};
    map_of(ObjectBuilder::new().schema_type(Type::String).into())
}
fn map_of(item: utoipa::openapi::RefOr<utoipa::openapi::Schema>) -> utoipa::openapi::Schema {
    use utoipa::openapi::schema::{ObjectBuilder, OneOfBuilder, Schema, SchemaType, Type};
    let value = OneOfBuilder::new().item(ObjectBuilder::new().schema_type(Type::Null)).item(item);
    ObjectBuilder::new()
        .schema_type(SchemaType::from_iter([Type::Object, Type::Null]))
        .additional_properties(Some(Schema::OneOf(value.build())))
        .description(Some("What is not mentioned stays as it is; `null` removes the entry."))
        .build()
        .into()
}
/// Whether people call it so: by the code, or by the label in any language.
pub(crate) fn called(code: &str, label: &Labels, text: &str) -> bool {
    let text = text.trim().to_lowercase();
    code.to_lowercase() == text || label.values().any(|v| v.trim().to_lowercase() == text)
}
pub(crate) fn read_labels(v: Value) -> Labels {
    serde_json::from_value(v).unwrap_or_default()
}

const MAX_HTML: usize = 200_000;
const MAX_DEPTH: usize = 100;
/// Time of cleaning grows with depth, and forty thousand blocks one inside another take seconds. No text is
/// written like that. Tags that old pages leave open are not counted.
fn too_deep(v: &str) -> bool {
    const FLAT: &[&str] = &[
        "p", "li", "td", "th", "tr", "dt", "dd", "tbody", "thead", "tfoot", "option", "br", "hr", "img", "col", "wbr", "input", "meta",
        "link",
    ];
    let mut depth = 0usize;
    for tag in v.split('<').skip(1) {
        let (closing, tag) = tag.strip_prefix('/').map_or((false, tag), |t| (true, t));
        let name: String = tag.chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        if name.is_empty() || FLAT.contains(&name.as_str()) {
            continue;
        }
        depth = if closing { depth.saturating_sub(1) } else { depth + 1 };
        if depth > MAX_DEPTH {
            return true;
        }
    }
    false
}
/// Descriptions come from people, imports and integrations, and are shown to customers as they are. Scripts,
/// frames, styles and handlers are removed once, when it is written.
pub(crate) fn html(field: impl Into<String>, v: &str) -> Result<String> {
    static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
        let mut b = ammonia::Builder::default();
        b.url_schemes(["https", "http", "mailto", "tel"].into());
        b
    });
    if v.len() > MAX_HTML {
        return Err(invalid("too_long", field, format!("up to {} KB", MAX_HTML / 1000)));
    }
    if too_deep(v) {
        return Err(invalid("too_complex", field, format!("blocks inside of blocks, up to {MAX_DEPTH} levels")));
    }
    let clean = CLEANER.clean(&v.replace('\0', "")).to_string().trim().to_string();
    // An editor leaves an empty paragraph where a person sees nothing.
    let empty = !clean.contains("<img") && ammonia::Builder::empty().clean(&clean).to_string().replace("&nbsp;", "").trim().is_empty();
    Ok(if empty { String::new() } else { clean })
}

/// In a partial update a missing field means "leave it", and `null` means "remove".
pub fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Those of them that exist, are pictures and can be shown to everybody.
pub(crate) async fn public_pictures(db: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<Uuid>> {
    let good = sqlx::query_scalar!("select id from media where id = any($1) and kind = 'image' and visibility = 'public'", ids);
    Ok(good.fetch_all(db).await?)
}
pub(crate) async fn check_pictures(db: &mut PgConnection, field: &str, ids: &[Uuid]) -> Result<()> {
    let good = public_pictures(db, ids).await?;
    match ids.iter().position(|i| !good.contains(i)) {
        None => Ok(()),
        Some(i) if ids.len() == 1 => Err(invalid("bad_picture", field, format!("{} is not a public picture", ids[i]))),
        Some(i) => Err(invalid("bad_picture", format!("{field}.{i}"), format!("{} is not a public picture", ids[i]))),
    }
}
pub(crate) async fn check_stores(db: &mut PgConnection, field: &str, ids: &[Uuid]) -> Result<()> {
    let known = sqlx::query_scalar!("select id from store where id = any($1)", ids).fetch_all(db).await?;
    if ids.iter().all(|i| known.contains(i)) { Ok(()) } else { Err(invalid("unknown_store", field, "no such store")) }
}

/// A code that is not taken yet: from what the person typed, or from the name.
pub(crate) fn code(typed: Option<&str>, name: (&str, &str), taken: &[String]) -> Result<String> {
    if let Some(c) = typed.map(str::trim).filter(|c| !c.is_empty()) {
        let ok = c.len() <= 60 && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b));
        return if !ok {
            Err(invalid("bad_code_format", "code", "lowercase Latin letters, digits, dashes and underscores, up to 60"))
        } else if taken.iter().any(|t| t == c) {
            Err(invalid("name_taken", "code", format!("{c} is already used")))
        } else {
            Ok(c.into())
        };
    }
    let (locale, name) = name;
    let base = match rc_kernel::slug(name, locale) {
        s if s.is_empty() => "item".to_string(),
        s => s.chars().take(50).collect(),
    };
    Ok((1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|c| !taken.contains(c)).unwrap_or(base))
}

/// Replaces the order of a list by the order in which ids are given.
pub(crate) fn no_repeats<T: PartialEq + Copy>(field: &str, ids: &[T]) -> Result<()> {
    if (1..ids.len()).any(|i| ids[..i].contains(&ids[i])) { Err(invalid("repeated", field, "the same thing twice")) } else { Ok(()) }
}

// ---------- What has changed ----------

const MAX_CHANGES: usize = 200;
const MAX_SHOWN: usize = 200;

/// Differences between two versions as a flat list for the audit log: `{"price.UAH": {"from": …, "to": …}}`.
/// Long texts are cut: the log says who changed the description, not keeps all its versions.
pub(crate) fn diff(from: &Value, to: &Value) -> serde_json::Map<String, Value> {
    fn short(v: &Value) -> Value {
        match v {
            Value::String(s) if s.chars().count() > MAX_SHOWN => format!("{}…", s.chars().take(MAX_SHOWN).collect::<String>()).into(),
            v => v.clone(),
        }
    }
    fn walk(path: &str, a: &Value, b: &Value, out: &mut serde_json::Map<String, Value>) {
        if a == b || out.len() >= MAX_CHANGES {
            return;
        }
        if let (Value::Object(x), Value::Object(y)) = (a, b) {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let deeper = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                walk(&deeper, x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), out);
            }
            return;
        }
        out.insert(path.into(), json!({ "from": short(a), "to": short(b) }));
    }
    let mut out = serde_json::Map::new();
    walk("", from, to, &mut out);
    out
}

/// Audit and event of a change together. `fields` are the first parts of changed paths.
pub(crate) async fn announce(
    ctx: &mut Ctx<'_>,
    action: &'static str,
    entity: (&'static str, Uuid),
    changes: serde_json::Map<String, Value>,
) -> Result<()> {
    let mut fields: Vec<&str> = changes.keys().map(|k| k.split('.').next().unwrap_or_default()).collect();
    fields.sort_unstable();
    fields.dedup();
    let payload = json!({ "fields": fields });
    ctx.audit(action, Some((entity.0, entity.1.to_string())), Some(changes.into())).await?;
    let kind = match action.rsplit('.').next() {
        Some("create") => "created",
        Some("delete") => "deleted",
        _ => "updated",
    };
    ctx.emit(Event { kind: format!("{}.{kind}", entity.0).into(), entity, store: None, payload }).await
}

/// "Still in use" out of a foreign key violation.
pub(crate) fn in_use(code: &'static str, detail: &'static str) -> impl Fn(sqlx::Error) -> AppError {
    move |e| if violated(&e).is_some_and(|c| c.ends_with("_fkey")) { AppError::conflict(code, detail) } else { e.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_lose_everything_that_runs() {
        let clean = |s: &str| html("x", s).unwrap();
        assert_eq!(clean("<p onclick=\"evil()\">Hi<script>evil()</script></p>"), "<p>Hi</p>");
        assert_eq!(clean("<img src=\"/files/1\" onerror=\"evil()\" alt=\"x\">"), "<img src=\"/files/1\" alt=\"x\">");
        assert!(!clean("<a href=\"javascript:evil()\">x</a>").contains("javascript"));
        assert!(!clean("<iframe src=\"https://evil.example\"></iframe><style>*{}</style>").contains('<'));
        assert_eq!(clean("<p>&nbsp;</p><p><br></p>"), "", "what looks empty is empty");
        assert_eq!(clean("  <p>x</p>\n"), "<p>x</p>", "otherwise saving the same again would be a change");
        assert!(html("x", &"x".repeat(MAX_HTML + 1)).is_err());
        assert!(html("x", &"<div>".repeat(5000)).is_err() && html("x", &"<ul><li>".repeat(500)).is_err());
        assert!(html("x", &"<p>старий опис без закритих тегів<br>".repeat(500)).is_ok());
    }

    #[test]
    fn numbers_are_exact() {
        let n = |s: &str| number("x", s, 2, 1000).map(|d| d.to_string()).ok();
        assert_eq!((n("149.90"), n(" 5 "), n("0")), (Some("149.9".into()), Some("5".into()), Some("0".into())));
        for bad in ["-1", "1.005", "1001", "1e3x", "", "NaN", "1,5"] {
            assert_eq!(n(bad), None, "{bad}");
        }
    }

    #[test]
    fn diff_is_flat_and_short() {
        let long = "я".repeat(500);
        let d = diff(&json!({ "a": 1, "b": { "x": 1, "y": 2 }, "t": "" }), &json!({ "a": 1, "b": { "x": 5 }, "t": long }));
        assert_eq!(d.keys().collect::<Vec<_>>(), ["b.x", "b.y", "t"]);
        assert_eq!(d["b.y"], json!({ "from": 2, "to": null }));
        assert!(d["t"]["to"].as_str().unwrap().chars().count() == MAX_SHOWN + 1);
    }

    #[test]
    fn codes_are_unique() {
        let taken = ["color".to_string(), "kolir".into()];
        assert_eq!(code(None, ("uk", "Колір"), &taken).unwrap(), "kolir-2");
        assert_eq!(code(Some("size"), ("uk", "Колір"), &taken).unwrap(), "size");
        assert!(code(Some("color"), ("uk", "Колір"), &taken).is_err() && code(Some("Bad Code"), ("uk", "x"), &taken).is_err());
    }
}
