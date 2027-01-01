//! Addresses of pages. The shop makes them out of names, the owner may write their own, and whatever has once
//! been an address keeps leading to the same thing.

use super::invalid;
use crate::error::{AppError, Result, violated};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// By language, without the slash in front: `{"uk": "chorna-futbolka"}`.
pub type Addresses = BTreeMap<String, String>;
/// `null` makes a new one out of the name.
pub type NewAddresses = BTreeMap<String, Option<String>>;

pub(crate) const PRODUCT: &str = "product";
pub(crate) const CATEGORY: &str = "category";
pub(crate) const PAGE: &str = "page";
pub(crate) const BRAND: &str = "brand";

/// First parts of addresses that belong to the program, now or at the next stages.
const RESERVED: &[&str] = &[
    "admin",
    "api",
    "files",
    "health",
    "theme",
    "search",
    "cart",
    "checkout",
    "account",
    "compare",
    "brands",
    "wishlist",
    "index.php",
    "robots.txt",
    "sitemap",
    "sitemap.xml",
    "favicon.ico",
];
const MAX: usize = 200;

/// Something that has a page of its own.
pub(crate) struct Page<'a> {
    pub kind: &'static str,
    pub id: Uuid,
    pub stores: &'a [Uuid],
    /// In every language that has a text. Other languages show the text and the address of the main one.
    pub names: BTreeMap<&'a str, &'a str>,
}

/// `/Взуття/Черевики/` → `взуття/черевики`.
fn clean(field: String, typed: &str) -> Result<String> {
    let path = typed.trim().trim_matches('/').to_lowercase();
    let good = |part: &str| !part.trim_matches('.').is_empty() && part.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c));
    if path.chars().count() > MAX || !path.split('/').all(good) {
        return Err(invalid("bad_address", field, format!("letters, digits and dashes, up to {MAX}, for example black-t-shirt")));
    }
    Ok(path)
}
fn first_part(path: &str) -> &str {
    path.split('/').next().unwrap_or_default()
}
fn base(name: &str, locale: &str, kind: &str) -> String {
    match rc_kernel::slug(name, locale) {
        s if s.is_empty() => kind.into(),
        s => s,
    }
}
/// Whether the shop has made this address out of this name, maybe with a number at the end.
pub(crate) fn made_from(path: &str, name: &str, locale: &str) -> bool {
    path.strip_prefix(&base(name, locale, PRODUCT)).is_some_and(|rest| {
        let number = |n: &str| matches!(n.len(), 1 | 2) && n.bytes().all(|b| b.is_ascii_digit());
        let tail = |n: &str| n.len() == TAIL && n.bytes().all(|b| b.is_ascii_hexdigit());
        rest.is_empty() || rest.strip_prefix('-').is_some_and(|n| number(n) || tail(n))
    })
}

/// One language that has to get an address in some of the stores.
struct Need<'a> {
    locale: &'a str,
    stores: Vec<Uuid>,
    typed: bool,
    /// The first free one is taken. Written by a person, there is only one.
    candidates: Vec<String>,
}
impl Need<'_> {
    fn field(&self) -> String {
        format!("addresses.{}", self.locale)
    }
}
/// Digits of the id at the end of an address, when there are too many equal names.
const TAIL: usize = 12;
/// A thousand products may have the same name, so after twenty numbers comes something that nobody else has.
fn candidates(first: String, id: Uuid) -> Vec<String> {
    let mut all: Vec<String> = (2..=20).map(|n| format!("{first}-{n}")).collect();
    all.push(format!("{first}-{}", &id.simple().to_string()[32 - TAIL..]));
    all.insert(0, first);
    all
}

/// Gives the page an address in every store and language where it has none, and replaces those that are in `new`.
pub(crate) async fn keep(db: &mut PgConnection, page: &Page<'_>, new: &NewAddresses) -> Result<()> {
    if let Some(l) = new.iter().find(|(l, v)| v.as_ref().is_some_and(|v| !v.trim().is_empty()) && !page.names.contains_key(l.as_str())) {
        return Err(invalid("name_it_first", format!("addresses.{}", l.0), "there is no name in this language"));
    }
    if let Some(l) = new.iter().find(|(_, v)| page.stores.is_empty() && v.as_ref().is_some_and(|v| !v.trim().is_empty())) {
        return Err(invalid("not_in_a_store", format!("addresses.{}", l.0), "an address belongs to a store, and it is in none of them"));
    }
    let spoken: Vec<String> = page.names.keys().map(ToString::to_string).collect();
    sqlx::query!("delete from url_canonical where entity_id = $1 and locale::text <> all($2)", page.id, &spoken).execute(&mut *db).await?;
    let mut needs = needs(db, page, new).await?;
    needs.retain(|n| !n.stores.is_empty());
    // Somebody else may take the same address between the look and the write; then the next one is tried. Every
    // failure is somebody's success, so there are not more of them than candidates, and the last one is unique.
    for _ in 0..25 {
        if needs.is_empty() || settle(db, page, &needs).await? {
            return Ok(());
        }
    }
    Err(AppError::Unavailable("addresses are being taken faster than they are chosen".into()))
}

async fn needs<'a>(db: &mut PgConnection, page: &Page<'a>, new: &NewAddresses) -> Result<Vec<Need<'a>>> {
    let mut now: HashMap<String, Vec<(Uuid, String)>> = HashMap::new();
    for r in sqlx::query!(
        "select store_id, locale as \"locale: String\", path from url_canonical where entity_id = $1 order by store_id",
        page.id
    )
    .fetch_all(db)
    .await?
    {
        now.entry(r.locale).or_default().push((r.store_id, r.path));
    }
    page.names
        .iter()
        .map(|(locale, name)| {
            let now = now.get(*locale).map(Vec::as_slice).unwrap_or_default();
            // This one is shown in the form, for all stores at once. See `load`.
            let shown = now.iter().find(|n| page.stores.contains(&n.0)).or(now.first()).map(|n| &n.1);
            let without = || page.stores.iter().copied().filter(|s| !now.iter().any(|n| n.0 == *s)).collect::<Vec<_>>();
            let typed = match new.get(*locale) {
                Some(Some(v)) if !v.trim().is_empty() => Some(clean(format!("addresses.{locale}"), v)?).filter(|v| Some(v) != shown),
                _ => None,
            };
            let renew = matches!(new.get(*locale), Some(v) if v.as_ref().is_none_or(|v| v.trim().is_empty()));
            let from_name = || candidates(base(name, locale, page.kind), page.id);
            let (stores, candidates) = match (&typed, renew) {
                (Some(t), _) => (page.stores.to_vec(), vec![t.clone()]),
                (None, true) => (page.stores.to_vec(), from_name()),
                // The same as in other stores. There it may be impossible: `/de/…` in a store that speaks German.
                (None, false) => {
                    (without(), shown.map(|s| candidates(s.clone(), page.id)).into_iter().flatten().chain(from_name()).collect())
                }
            };
            Ok(Need { locale, stores, typed: typed.is_some(), candidates })
        })
        .collect()
}

/// Chooses and writes. `false` if somebody was faster.
async fn settle(db: &mut PgConnection, page: &Page<'_>, needs: &[Need<'_>]) -> Result<bool> {
    let wanted: Vec<String> = needs.iter().flat_map(|n| n.candidates.iter().cloned()).collect();
    // While languages of these stores are being changed, their prefixes are not known yet.
    sqlx::query!("select id from store where id = any($1) order by id for key share", page.stores).fetch_all(&mut *db).await?;
    // An address of something that is not in the store any more leads nowhere, so it does not count.
    let taken = sqlx::query!(
        "select p.store_id, p.path, exists (select from url_canonical c where c.entity_id = p.entity_id and c.store_id = p.store_id and c.path = p.path)
                  and exists (select from page_store s where s.entity_id = p.entity_id and s.store_id = p.store_id) as \"in_use!\"
         from url_path p where p.store_id = any($1) and p.path = any($2) and p.entity_id <> $3",
        page.stores,
        &wanted,
        page.id
    )
    .fetch_all(&mut *db)
    .await?;
    let prefixes: HashSet<String> =
        sqlx::query_scalar!("select url_prefix from store_locale where store_id = any($1) and url_prefix <> ''", page.stores)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect();
    let reserved = |path: &str| RESERVED.contains(&first_part(path)) || prefixes.contains(first_part(path));

    let (mut stores, mut locales, mut paths) = (Vec::new(), Vec::new(), Vec::new());
    let (mut freed_stores, mut freed_paths) = (Vec::new(), Vec::new());
    for n in needs {
        let of_others = |path: &String| taken.iter().filter(|t| t.path == *path && n.stores.contains(&t.store_id)).collect::<Vec<_>>();
        let path = if n.typed {
            let path = &n.candidates[0];
            if reserved(path) {
                return Err(invalid("address_reserved", n.field(), format!("/{} belongs to the shop itself", first_part(path))));
            }
            let others = of_others(path);
            if others.iter().any(|t| t.in_use) {
                return Err(invalid("address_taken", n.field(), format!("/{path} already leads to another page")));
            }
            // An old address of something else, and now a person has decided what it should mean.
            freed_stores.extend(others.iter().map(|t| t.store_id));
            freed_paths.extend(others.iter().map(|t| t.path.clone()));
            path
        } else {
            let free = n.candidates.iter().find(|c| !reserved(c) && of_others(c).is_empty());
            free.ok_or_else(|| AppError::conflict("address_taken", "no free address"))?
        };
        for s in &n.stores {
            stores.push(*s);
            locales.push(n.locale.to_string());
            paths.push(path.clone());
        }
    }
    if !freed_paths.is_empty() {
        // Of those who are not in the store any more.
        sqlx::query!(
            "delete from url_canonical c using unnest($1::uuid[], $2::text[]) f(s, p) where c.store_id = f.s and c.path = f.p and c.entity_id <> $3
               and not exists (select from page_store s where s.entity_id = c.entity_id and s.store_id = c.store_id)",
            &freed_stores,
            &freed_paths,
            page.id
        )
        .execute(&mut *db)
        .await?;
        sqlx::query!(
            "delete from url_path p using unnest($1::uuid[], $2::text[]) f(s, p) where p.store_id = f.s and p.path = f.p and p.entity_id <> $3",
            &freed_stores,
            &freed_paths,
            page.id
        )
        .execute(&mut *db)
        .await
        // Its page has gone back to it a moment ago.
        .map_err(|e| match violated(&e) {
            Some("url_canonical_path") => invalid("address_taken", "addresses", "it has just come into use again"),
            _ => e.into(),
        })?;
    }
    let strangers = sqlx::query_scalar!(
        "with want as (select distinct s, p from unnest($1::uuid[], $2::text[]) x(s, p)),
              new as (insert into url_path (store_id, path, entity_kind, entity_id) select s, p, $3, $4 from want on conflict (store_id, path) do nothing returning 1)
         select (select count(*) from want) - (select count(*) from new)
              - (select count(*) from want join url_path u on u.store_id = s and u.path = p and u.entity_id = $4) as \"n!\"",
        &stores,
        &paths,
        page.kind,
        page.id
    )
    .fetch_one(&mut *db)
    .await?;
    if strangers > 0 {
        return Ok(false);
    }
    sqlx::query!(
        "insert into url_canonical (entity_id, store_id, locale, path) select $1, s, l, p from unnest($2::uuid[], $3::text[], $4::text[]) x(s, l, p)
         on conflict (entity_id, store_id, locale) do update set path = excluded.path",
        page.id,
        &stores,
        &locales,
        &paths
    )
    .execute(db)
    .await?;
    Ok(true)
}

pub(crate) async fn delete(db: &mut PgConnection, id: Uuid) -> Result<()> {
    crate::content::layout::forget(&mut *db, id).await?;
    sqlx::query!("delete from url_canonical where entity_id = $1", id).execute(&mut *db).await?;
    sqlx::query!("delete from url_path where entity_id = $1", id).execute(db).await?;
    Ok(())
}
/// For forms and files. Stores may differ, then those of the first one where it is now are meant.
pub(crate) async fn load(db: &mut PgConnection, ids: &[Uuid]) -> Result<HashMap<Uuid, Addresses>> {
    let mut all: HashMap<Uuid, Addresses> = HashMap::new();
    for r in sqlx::query!(
        "select entity_id, locale as \"locale: String\", path from url_canonical c where entity_id = any($1)
         order by not exists (select from page_store s where s.entity_id = c.entity_id and s.store_id = c.store_id), store_id",
        ids
    )
    .fetch_all(db)
    .await?
    {
        all.entry(r.entity_id).or_default().entry(r.locale).or_insert(r.path);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses_are_tidied_up() {
        let c = |s: &str| clean("x".into(), s).ok();
        assert_eq!(c(" /Shoes/Boots/ ").as_deref(), Some("shoes/boots"));
        assert_eq!(c("Взуття").as_deref(), Some("взуття"));
        assert_eq!(c("old-page.html").as_deref(), Some("old-page.html"));
        for bad in ["a b", "a//b", "../x", ".", "a?b=1", "https://x.com/a", "a%20b", &"x".repeat(201)] {
            assert_eq!(c(bad), None, "{bad}");
        }
    }

    #[test]
    fn own_addresses_are_told_from_typed_ones() {
        assert!(made_from("chorna-futbolka", "Чорна футболка", "uk") && made_from("chorna-futbolka-2", "Чорна футболка", "uk"));
        assert!(made_from("chorna-futbolka-01a2ccdd0f9b", "Чорна футболка", "uk"));
        for typed in ["chorna-futbolka-xl", "chorna-futbolka-bed", "tshirt", "chorna-futbolka-2027"] {
            assert!(!made_from(typed, "Чорна футболка", "uk"), "{typed}");
        }
    }
}
