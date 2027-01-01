//! What a product leads to: other products and tags.

use super::Product;
use crate::catalog::{Languages, invalid, no_repeats, text};
use crate::error::Result;
use crate::exec::Ctx;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

/// Why another product is offered. The page of a product shows the first two, the cart shows the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// Something similar.
    Related,
    /// Goes together with this one.
    Accessory,
    /// Better and dearer.
    Upsell,
    /// Is often bought with it.
    CrossSell,
}
impl Relation {
    const ALL: [Relation; 4] = [Relation::Related, Relation::Accessory, Relation::Upsell, Relation::CrossSell];
    pub(crate) fn key(self) -> &'static str {
        match self {
            Relation::Related => "related",
            Relation::Accessory => "accessory",
            Relation::Upsell => "upsell",
            Relation::CrossSell => "cross_sell",
        }
    }
    pub(crate) fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }
}
pub type Relations = BTreeMap<Relation, Vec<Uuid>>;
/// By language.
pub type Tags = BTreeMap<String, Vec<String>>;

const MAX_RELATED: usize = 50;
const MAX_TAGS: usize = 30;

pub(super) async fn write_relations(ctx: &mut Ctx<'_>, old: &Product, new: &Relations) -> Result<()> {
    for (kind, ids) in new {
        if ids == old.relations.get(kind).map_or(&[][..], Vec::as_slice) {
            continue;
        }
        let field = format!("relations.{}", kind.key());
        no_repeats(&field, ids)?;
        if ids.len() > MAX_RELATED {
            return Err(invalid("too_many", field, format!("up to {MAX_RELATED} products")));
        }
        if ids.contains(&old.id) {
            return Err(invalid("itself", field, "a product cannot lead to itself"));
        }
        // Locked, so that nobody deletes them between this look and the write.
        let there = sqlx::query_scalar!("select id from product where id = any($1) order by id for key share", ids);
        let there = there.fetch_all(&mut *ctx.db).await?;
        if let Some(n) = ids.iter().position(|id| !there.contains(id)) {
            return Err(invalid("unknown_product", format!("{field}.{n}"), "no such product"));
        }
        sqlx::query!("delete from product_relation where product_id = $1 and kind = $2 and related_id <> all($3)", old.id, kind.key(), ids)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!(
            "insert into product_relation (product_id, kind, related_id, position) select $1, $2, r, n - 1 from unnest($3::uuid[]) with ordinality x(r, n)
             on conflict (product_id, kind, related_id) do update set position = excluded.position",
            old.id,
            kind.key(),
            ids
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    Ok(())
}

pub(super) async fn write_tags(ctx: &mut Ctx<'_>, l: &Languages, old: &Product, new: &Tags) -> Result<()> {
    for (locale, typed) in new {
        let before = old.tags.get(locale).map_or(&[][..], Vec::as_slice);
        if typed == before {
            continue;
        }
        let field = format!("tags.{locale}");
        if !typed.is_empty() {
            l.check("tags", locale)?;
        }
        let tags = tidy(&field, typed)?;
        if tags.len() > MAX_TAGS {
            return Err(invalid("too_many", field, format!("up to {MAX_TAGS} tags")));
        }
        sqlx::query!("delete from product_tag where product_id = $1 and locale = $2 and tag <> all($3)", old.id, locale as _, &tags)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!(
            "insert into product_tag (product_id, locale, tag) select $1, $2, t from unnest($3::text[]) t on conflict do nothing",
            old.id,
            locale as _,
            &tags
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    Ok(())
}
/// `" Для  дому"`, `"для дому"` → `"Для дому"`.
fn tidy(field: &str, typed: &[String]) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (n, t) in typed.iter().enumerate() {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() && seen.insert(t.to_lowercase()) {
            out.push(text(format!("{field}.{n}"), &t, 60)?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_tidied_up() {
        let t = |all: &[&str]| tidy("tags.uk", &all.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(t(&[" Для  дому", "для дому", "", "літо"]).unwrap(), ["Для дому", "літо"]);
        assert!(t(&[&"x".repeat(61)]).is_err());
    }
    #[test]
    fn relations_are_called_the_same_everywhere() {
        for r in Relation::ALL {
            assert_eq!(serde_json::to_value(r).unwrap(), r.key());
            assert_eq!(Relation::parse(r.key()), Some(r));
        }
    }
}
