//! Blocks on pages: banners, products, texts. The theme names places for them, the owner fills these places.
//!
//! What is being prepared is a draft. Publishing makes a revision out of it, and going back is showing another one.

use super::stored::{self, Before};
use super::{changed, link::LinkTarget, optional_labels, queue};
use crate::access::{Permission, Scope};
use crate::catalog::{Labels, Languages, diff, html, invalid, languages, no_repeats, public_pictures};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use jiff::SignedDuration;
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const MOST_BLOCKS: usize = 40;
const MOST_SLIDES: usize = 10;
pub(crate) const MOST_PRODUCTS: usize = 24;
const KEPT_REVISIONS: i32 = 50;
/// Of one block of a module.
const MOST_SETTINGS: usize = 64 << 10;

/// What sort of pages a layout is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    Home,
    Category,
    Product,
    Page,
    Search,
}
impl PageKind {
    pub fn key(self) -> &'static str {
        match self {
            PageKind::Home => "home",
            PageKind::Category => "category",
            PageKind::Product => "product",
            PageKind::Page => "page",
            PageKind::Search => "search",
        }
    }
    /// Places that the theme has on such pages.
    pub fn slots(self) -> &'static [&'static str] {
        match self {
            PageKind::Home => &["main"],
            PageKind::Category => &["top", "bottom"],
            PageKind::Product | PageKind::Page | PageKind::Search => &["bottom"],
        }
    }
}

/// Blocks by the places of the theme.
pub type Slots = BTreeMap<String, Vec<Block>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Block {
    /// Made by the editor and stays the same when the block is moved.
    pub id: Uuid,
    pub content: BlockContent,
    /// Languages that it is shown in. Empty means all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locales: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Time>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlockContent {
    Text {
        #[schema(value_type = BTreeMap<String, String>)]
        html: Labels,
    },
    /// One of them is a banner.
    Slides {
        slides: Vec<Slide>,
    },
    Products {
        #[serde(default)]
        #[schema(value_type = BTreeMap<String, String>)]
        title: Labels,
        source: ProductSource,
        /// Up to 24.
        limit: usize,
    },
    Categories {
        #[serde(default)]
        #[schema(value_type = BTreeMap<String, String>)]
        title: Labels,
        /// In this order. Empty means all of the upper level.
        #[serde(default)]
        ids: Vec<Uuid>,
    },
    Module(ModuleContent),
}
/// Made by a module. If the module is off, there is nothing on the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModuleContent {
    pub module: String,
    pub block: String,
    /// By the schema of the block.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub settings: Map<String, Value>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub media_id: Uuid,
    /// For narrow screens, if the wide one is not readable there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narrow_media_id: Option<Uuid>,
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub title: Labels,
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub text: Labels,
    /// What the picture says to those who do not see it. Not needed if the title says the same.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub alt: Labels,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<LinkTarget>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProductSource {
    Newest,
    /// Those that have an old price.
    Discounted,
    /// With everything deeper.
    Category {
        id: Uuid,
    },
    /// In this order.
    Chosen {
        ids: Vec<Uuid>,
    },
}

/// With the places where they stand, by which a mistake is named.
fn pictures(slots: &Slots) -> Vec<(String, Uuid)> {
    let mut out = Vec::new();
    for (slot, n, b) in slots.iter().flat_map(|(slot, all)| all.iter().enumerate().map(move |(n, b)| (slot, n, b))) {
        let BlockContent::Slides { slides } = &b.content else { continue };
        for (i, s) in slides.iter().enumerate() {
            let at = format!("slots.{slot}.{n}.slides.{i}");
            out.push((format!("{at}.media_id"), s.media_id));
            out.extend(s.narrow_media_id.map(|id| (format!("{at}.narrow_media_id"), id)));
        }
    }
    out
}

/// How a page looks until the owner has touched it.
pub fn standard(kind: PageKind) -> Slots {
    let block = |n: u128, content| Block { id: Uuid::from_u128(n), content, locales: vec![], from: None, until: None };
    match kind {
        PageKind::Home => {
            let newest = BlockContent::Products { title: Labels::new(), source: ProductSource::Newest, limit: 12 };
            let categories = BlockContent::Categories { title: Labels::new(), ids: vec![] };
            Slots::from([("main".to_string(), vec![block(1, categories), block(2, newest)])])
        }
        _ => Slots::new(),
    }
}

// ---------- Checking ----------

fn check(l: &Languages, before: &Before, kind: PageKind, given: &Slots) -> Result<Slots> {
    if let Some(strange) = given.keys().find(|s| !kind.slots().contains(&s.as_str())) {
        return Err(invalid("unknown_place", format!("slots.{strange}"), format!("the theme has {}", kind.slots().join(", "))));
    }
    if given.values().map(Vec::len).sum::<usize>() > MOST_BLOCKS {
        return Err(invalid("too_many", "slots", format!("up to {MOST_BLOCKS} blocks on a page")));
    }
    let ids: Vec<Uuid> = given.values().flatten().map(|b| b.id).collect();
    no_repeats("slots", &ids)?;
    let mut out = Slots::new();
    for (slot, blocks) in given.iter().filter(|(_, blocks)| !blocks.is_empty()) {
        let one = |(n, b): (usize, &Block)| check_block(l, before, &format!("slots.{slot}.{n}"), b);
        out.insert(slot.clone(), blocks.iter().enumerate().map(one).collect::<Result<_>>()?);
    }
    Ok(out)
}
fn check_block(l: &Languages, before: &Before, at: &str, b: &Block) -> Result<Block> {
    if let (Some(from), Some(until)) = (b.from, b.until)
        && from >= until
    {
        return Err(invalid("bad_dates", format!("{at}.until"), "it has to end after it begins"));
    }
    for locale in b.locales.iter().filter(|x| !before.had("locales", x)) {
        l.check(&format!("{at}.locales"), locale)?;
    }
    Ok(Block { content: check_content(l, before, at, &b.content)?, ..b.clone() })
}
fn check_content(l: &Languages, before: &Before, at: &str, c: &BlockContent) -> Result<BlockContent> {
    Ok(match c {
        BlockContent::Text { html: given } => {
            let mut clean = Labels::new();
            for (locale, text) in given {
                if !before.had(locale, text) {
                    l.check(&format!("{at}.html"), locale)?;
                }
                clean.insert(locale.clone(), html(format!("{at}.html.{locale}"), text)?);
            }
            clean.retain(|_, text| !text.is_empty());
            if clean.is_empty() {
                return Err(invalid("required", format!("{at}.html.{}", l.main), "write something at least in one language"));
            }
            BlockContent::Text { html: clean }
        }
        BlockContent::Slides { slides } => {
            if slides.is_empty() {
                return Err(invalid("required", format!("{at}.slides"), "add at least one picture"));
            }
            if slides.len() > MOST_SLIDES {
                return Err(invalid("too_many", format!("{at}.slides"), format!("up to {MOST_SLIDES} pictures")));
            }
            let one = |(n, s): (usize, &Slide)| check_slide(l, before, &format!("{at}.slides.{n}"), s);
            BlockContent::Slides { slides: slides.iter().enumerate().map(one).collect::<Result<_>>()? }
        }
        BlockContent::Products { title, source, limit } => {
            if !(1..=MOST_PRODUCTS).contains(limit) {
                return Err(invalid("bad_number", format!("{at}.limit"), format!("1 to {MOST_PRODUCTS}")));
            }
            if let ProductSource::Chosen { ids } = source {
                check_ids(&format!("{at}.source.ids"), ids, false)?;
            }
            BlockContent::Products {
                title: optional_labels(l, before, &format!("{at}.title"), title, 200)?,
                source: source.clone(),
                limit: *limit,
            }
        }
        BlockContent::Categories { title, ids } => {
            check_ids(&format!("{at}.ids"), ids, true)?;
            BlockContent::Categories { title: optional_labels(l, before, &format!("{at}.title"), title, 200)?, ids: ids.clone() }
        }
        // What the settings mean only the module knows, so they are checked by whoever has it.
        BlockContent::Module(m) => {
            let name = |s: &str| !s.is_empty() && s.len() <= 50 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
            if !name(&m.module) || !name(&m.block) {
                return Err(invalid("bad_value", format!("{at}.block"), "for example acme.faq and faq"));
            }
            let size = serde_json::to_string(&m.settings)?.len();
            if size > MOST_SETTINGS {
                return Err(invalid("too_long", format!("{at}.settings"), format!("up to {} KB", MOST_SETTINGS >> 10)));
            }
            c.clone()
        }
    })
}
fn check_ids(field: &str, ids: &[Uuid], may_be_empty: bool) -> Result<()> {
    if ids.is_empty() && !may_be_empty {
        return Err(invalid("required", field, "choose at least one"));
    }
    if ids.len() > MOST_PRODUCTS {
        return Err(invalid("too_many", field, format!("up to {MOST_PRODUCTS}")));
    }
    no_repeats(field, ids)
}
fn check_slide(l: &Languages, before: &Before, at: &str, s: &Slide) -> Result<Slide> {
    let link = s.link.as_ref().map(|t| t.checked(&format!("{at}.link"))).transpose()?;
    let words = |field: &str, given, max| optional_labels(l, before, &format!("{at}.{field}"), given, max);
    let (title, alt, text) = (words("title", &s.title, 200)?, words("alt", &s.alt, 300)?, words("text", &s.text, 500)?);
    // A link that says nothing is a dead end for a screen reader.
    if link.is_some() && title.is_empty() && alt.is_empty() {
        return Err(invalid("required", format!("{at}.alt.{}", l.main), "say in words where the picture leads to"));
    }
    Ok(Slide { title, alt, link, text, ..s.clone() })
}

// ---------- Reading ----------

/// Which pages: all of a kind, or one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Whereabouts {
    pub store: Uuid,
    pub kind: PageKind,
    pub entity: Option<Uuid>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct LayoutLine {
    pub kind: PageKind,
    pub entity_id: Option<Uuid>,
    /// Names of the thing in all languages, if it is a layout of one.
    #[schema(value_type = BTreeMap<String, String>)]
    pub names: Value,
    /// There is something that has not been published.
    pub has_draft: bool,
    /// The revision on show. `null`: as the theme has it.
    pub live: Option<i32>,
}
pub struct ListLayouts {
    pub store: Uuid,
}
impl Query for ListLayouts {
    type Output = Vec<LayoutLine>;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<LayoutLine>> {
        let rows = sqlx::query!(
            "select l.page_kind, l.entity_id, l.draft is not null as \"has_draft!\", l.live,
                    coalesce((select jsonb_object_agg(locale, name) from category_translation where category_id = l.entity_id),
                             (select jsonb_object_agg(locale, name) from product_translation where product_id = l.entity_id),
                             (select jsonb_object_agg(locale, title) from content_translation where entry_id = l.entity_id), '{}') as \"names!\"
             from page_layout l where l.store_id = $1 and (l.draft is not null or l.live is not null) order by l.page_kind, l.entity_id nulls first",
            self.store
        );
        // A kind of pages that a newer version has is not for this one.
        let known = |kind: String| serde_json::from_value(Value::String(kind)).ok();
        let mut lines = Vec::new();
        for r in rows.fetch_all(ctx.db).await? {
            if let Some(kind) = known(r.page_kind) {
                lines.push(LayoutLine { kind, entity_id: r.entity_id, names: r.names, has_draft: r.has_draft, live: r.live });
            }
        }
        Ok(lines)
    }
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct Revision {
    pub number: i32,
    pub published_at: Time,
    /// `null` if this person is not here any more.
    pub published_by: Option<String>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct LayoutView {
    /// What is being prepared; `null` if it is the same as what is on show.
    #[schema(value_type = Option<BTreeMap<String, Vec<Block>>>)]
    pub draft: Option<Slots>,
    /// What visitors see; `null`: as the theme has it.
    #[schema(value_type = Option<BTreeMap<String, Vec<Block>>>)]
    pub published: Option<Slots>,
    pub live: Option<i32>,
    /// What stands there while this layout has nothing of its own: blocks of all such pages, or those of the theme.
    #[schema(value_type = BTreeMap<String, Vec<Block>>)]
    pub standard: Slots,
    /// `standard` is what the owner has made for all pages of the kind.
    pub common: bool,
    /// Blocks that a newer version of the program has made and this one does not know. Saving loses them.
    pub unread: usize,
    /// The latest go first.
    pub revisions: Vec<Revision>,
    /// Pass it back when changing something. 0 if nobody has touched it yet.
    pub version: i32,
}
pub struct GetLayout(pub Whereabouts);
impl Query for GetLayout {
    type Output = LayoutView;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.0.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<LayoutView> {
        let mut db = ctx.db.acquire().await?;
        let common = match self.0.entity {
            Some(_) => find(&mut db, Whereabouts { entity: None, ..self.0 }).await?.and_then(|c| c.published),
            None => None,
        };
        let mut out = LayoutView {
            draft: None,
            published: None,
            live: None,
            common: common.is_some(),
            standard: common.map_or_else(|| standard(self.0.kind), |c| stored::slots(c).0),
            unread: 0,
            revisions: vec![],
            version: 0,
        };
        let Some(l) = find(&mut db, self.0).await? else { return Ok(out) };
        out.revisions = sqlx::query_as!(
            Revision,
            "select r.number, r.published_at, u.name as \"published_by?\" from page_layout_revision r left join staff_user u on u.id = r.published_by
             where r.layout_id = $1 order by r.number desc",
            l.id
        )
        .fetch_all(&mut *db)
        .await?;
        (out.live, out.version) = (l.live, l.version);
        // The editor begins with the draft if there is one, so it is what may lose something.
        if let Some((published, unread)) = l.published.map(stored::slots) {
            (out.published, out.unread) = (Some(published), unread);
        }
        if let Some((draft, unread)) = l.draft.map(stored::slots) {
            (out.draft, out.unread) = (Some(draft), unread);
        }
        Ok(out)
    }
}
struct Found {
    id: Uuid,
    draft: Option<Value>,
    live: Option<i32>,
    published: Option<Value>,
    version: i32,
}
async fn find(db: &mut PgConnection, at: Whereabouts) -> Result<Option<Found>> {
    Ok(sqlx::query_as!(
        Found,
        "select l.id, l.draft, l.live, r.blocks as \"published?\", l.version
         from page_layout l left join page_layout_revision r on r.layout_id = l.id and r.number = l.live
         where l.store_id = $1 and l.page_kind = $2 and l.entity_id is not distinct from $3",
        at.store,
        at.kind.key(),
        at.entity
    )
    .fetch_optional(db)
    .await?)
}

// ---------- A look at the draft ----------

const PURPOSE: &str = "layout-draft";
const PREVIEW_LIVES: SignedDuration = SignedDuration::from_hours(7 * 24);

/// A part of an address by which anybody sees the draft for a week: the owner may want to show it to a friend.
pub fn sign_preview(app: &App, at: Whereabouts) -> String {
    let until = (app.now() + PREVIEW_LIVES).unix();
    format!("{until}.{}", hex::encode(app.keys.sign(PURPOSE, &format!("{}|{until}", target(at)))))
}
/// What a person with a signature sees.
pub struct Preview {
    /// `None`: there is neither a draft nor anything of one's own on show.
    pub slots: Option<Slots>,
    /// It has not been published yet. Afterwards the same link shows what everybody sees.
    pub draft: bool,
    /// The signature is for this very page and not for all pages of the kind, so the page itself may be a draft too.
    pub exact: bool,
}
/// `None` if the signature is not for this page, or is too old.
pub async fn preview(app: &App, at: Whereabouts, signature: &str) -> Result<Option<Preview>> {
    let Some((until, sign)) = signature.split_once('.') else { return Ok(None) };
    let (Ok(until), Ok(sign)) = (until.parse::<i64>(), hex::decode(sign)) else { return Ok(None) };
    if until <= app.now().unix() {
        return Ok(None);
    }
    for at in [at, Whereabouts { entity: None, ..at }] {
        if app.keys.verify(PURPOSE, &format!("{}|{until}", target(at)), &sign) {
            let found = find(&mut *app.db.acquire().await?, at).await?;
            let draft = found.as_ref().is_some_and(|f| f.draft.is_some());
            let slots = found.and_then(|f| f.draft.or(f.published)).map(|v| stored::slots(v).0);
            return Ok(Some(Preview { slots, draft, exact: at.entity.is_some() }));
        }
    }
    Ok(None)
}

// ---------- Changing ----------

/// Until the end of the transaction nobody can delete it, so blocks do not stay without their page.
async fn check_entity(db: &mut PgConnection, at: Whereabouts) -> Result<()> {
    let Some(id) = at.entity else { return Ok(()) };
    let there = match at.kind {
        PageKind::Category => sqlx::query_scalar!("select id from category where id = $1 for key share", id).fetch_optional(db).await?,
        PageKind::Product => sqlx::query_scalar!("select id from product where id = $1 for key share", id).fetch_optional(db).await?,
        PageKind::Page => sqlx::query_scalar!("select id from content_entry where id = $1 for key share", id).fetch_optional(db).await?,
        PageKind::Home | PageKind::Search => None,
    };
    there.map(|_| ()).ok_or_else(|| invalid("unknown_page", "entity_id", "there is no such page"))
}
/// Takes a place in the queue of the store and reads what there is.
async fn begin(ctx: &mut Ctx<'_>, at: Whereabouts, version: Option<i32>) -> Result<Option<Found>> {
    queue(ctx, at.store).await?;
    let old = find(&mut *ctx.db, at).await?;
    if version.is_some_and(|v| v != old.as_ref().map_or(0, |o| o.version)) {
        return Err(AppError::conflict("stale", "somebody else has changed these blocks"));
    }
    Ok(old)
}
/// After every change: files that somebody sees or prepares cannot be deleted.
async fn hold_pictures(db: &mut PgConnection, layout: Uuid) -> Result<()> {
    let rows = sqlx::query_scalar!(
        "select x as \"x!\" from page_layout l left join page_layout_revision r on r.layout_id = l.id and r.number = l.live
         cross join lateral unnest(array[l.draft, r.blocks]) x where l.id = $1 and x is not null",
        layout
    )
    .fetch_all(&mut *db)
    .await?;
    let ids: BTreeSet<Uuid> = rows.iter().flat_map(stored::pictures).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    sqlx::query!("delete from page_layout_media where layout_id = $1 and media_id <> all($2)", layout, &ids).execute(&mut *db).await?;
    sqlx::query!(
        "insert into page_layout_media (layout_id, media_id) select $1, id from media where id = any($2) on conflict do nothing",
        layout,
        &ids
    )
    .execute(db)
    .await?;
    Ok(())
}
fn target(at: Whereabouts) -> String {
    let entity = at.entity.map(|e| format!("/{e}")).unwrap_or_default();
    format!("{}/{}{entity}", at.store, at.kind.key())
}

/// Visitors see nothing of it until it is published.
pub struct SaveDraft {
    pub at: Whereabouts,
    /// `None` throws it away.
    pub slots: Option<Slots>,
    pub version: Option<i32>,
}
impl Command for SaveDraft {
    type Output = ();
    const NAME: &'static str = "layout.draft";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.at.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = begin(ctx, self.at, self.version).await?;
        let mut new = None;
        if let Some(given) = &self.slots {
            check_entity(&mut *ctx.db, self.at).await?;
            let before = Before::of(old.iter().flat_map(|o| o.draft.iter().chain(&o.published)));
            let slots = check(&languages(&mut *ctx.db).await?, &before, self.at.kind, given)?;
            let shown = pictures(&slots);
            let good = public_pictures(&mut *ctx.db, &shown.iter().map(|p| p.1).collect::<Vec<_>>()).await?;
            if let Some((at, id)) = shown.iter().find(|p| !good.contains(&p.1)) {
                return Err(invalid("bad_picture", at.clone(), format!("{id} is not a public picture")));
            }
            new = Some(serde_json::to_value(slots)?);
        }
        let (before, published) = old.as_ref().map_or((None, None), |o| (o.draft.clone(), o.published.clone()));
        // Going back to what is on show by hand is the same as throwing the draft away.
        let new = new.filter(|n| Some(n) != published.as_ref());
        if new == before {
            return ctx.nothing_changed();
        }
        let id = old.map_or_else(Uuid::now_v7, |o| o.id);
        sqlx::query!(
            "insert into page_layout (id, store_id, page_kind, entity_id, draft) values ($1, $2, $3, $4, $5)
             on conflict (id) do update set draft = excluded.draft, version = page_layout.version + 1",
            id,
            self.at.store,
            self.at.kind.key(),
            self.at.entity,
            new
        )
        .execute(&mut *ctx.db)
        .await?;
        hold_pictures(&mut *ctx.db, id).await?;
        let log = |v: Option<&Value>| json!({ "slots": stored::for_log(v) });
        let changes = diff(&log(before.as_ref().or(published.as_ref())), &log(new.as_ref()));
        ctx.audit(Self::NAME, Some(("layout", target(self.at))), Some(changes.into())).await
    }
}

/// Shows the draft to everybody.
pub struct PublishLayout {
    pub at: Whereabouts,
    pub version: Option<i32>,
}
impl Command for PublishLayout {
    type Output = i32;
    const NAME: &'static str = "layout.publish";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.at.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<i32> {
        let old = begin(ctx, self.at, self.version).await?;
        let nothing = || AppError::conflict("nothing_to_publish", "there is no draft");
        let old = old.ok_or_else(nothing)?;
        let draft = old.draft.ok_or_else(nothing)?;
        changed(ctx, self.at.store).await?;
        let number = sqlx::query_scalar!(
            "insert into page_layout_revision (layout_id, number, blocks, published_at, published_by)
             select $1, coalesce(max(number), 0) + 1, $2, $3, $4 from page_layout_revision where layout_id = $1 returning number",
            old.id,
            draft,
            ctx.now as _,
            ctx.who.actor.staff_id()
        )
        .fetch_one(&mut *ctx.db)
        .await?;
        sqlx::query!("update page_layout set draft = null, live = $2, version = version + 1 where id = $1", old.id, number)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!("delete from page_layout_revision where layout_id = $1 and number <= $2", old.id, number - KEPT_REVISIONS)
            .execute(&mut *ctx.db)
            .await?;
        hold_pictures(&mut *ctx.db, old.id).await?;
        let what = json!({ "revision": { "from": old.live, "to": number } });
        ctx.audit(Self::NAME, Some(("layout", target(self.at))), Some(what)).await?;
        Ok(number)
    }
}

/// Shows what has already been on show once. The draft is thrown away: it was made out of something else.
pub struct ShowRevision {
    pub at: Whereabouts,
    /// `None`: as the theme has it.
    pub number: Option<i32>,
    pub version: Option<i32>,
}
impl Command for ShowRevision {
    type Output = ();
    const NAME: &'static str = "layout.revert";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.at.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let Some(old) = begin(ctx, self.at, self.version).await? else {
            return if self.number.is_none() { ctx.nothing_changed() } else { Err(AppError::NotFound("revision")) };
        };
        if old.live == self.number && old.draft.is_none() {
            return ctx.nothing_changed();
        }
        if let Some(n) = self.number {
            sqlx::query_scalar!("select number from page_layout_revision where layout_id = $1 and number = $2", old.id, n)
                .fetch_optional(&mut *ctx.db)
                .await?
                .ok_or(AppError::NotFound("revision"))?;
        }
        changed(ctx, self.at.store).await?;
        sqlx::query!("update page_layout set draft = null, live = $2, version = version + 1 where id = $1", old.id, self.number)
            .execute(&mut *ctx.db)
            .await?;
        hold_pictures(&mut *ctx.db, old.id).await?;
        let what = json!({ "revision": { "from": old.live, "to": self.number } });
        ctx.audit(Self::NAME, Some(("layout", target(self.at))), Some(what)).await
    }
}

/// An older version deletes a category or a product and knows nothing of its blocks. They would be listed without a
/// name and hold their pictures forever.
pub(crate) async fn forget_orphans(db: &PgPool) -> Result<()> {
    sqlx::query!(
        "delete from page_layout l where l.entity_id is not null and not exists (select from category where id = l.entity_id)
           and not exists (select from product where id = l.entity_id) and not exists (select from content_entry where id = l.entity_id)"
    )
    .execute(db)
    .await?;
    Ok(())
}
/// When the thing itself is deleted, its page has nothing to be laid out on.
pub(crate) async fn forget(db: &mut PgConnection, entity: Uuid) -> Result<()> {
    sqlx::query!("delete from page_layout where entity_id = $1", entity).execute(db).await?;
    Ok(())
}
