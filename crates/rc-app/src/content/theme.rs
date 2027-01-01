//! Which theme a store wears, how it is tuned, and files of themes that have been changed in the admin panel.
//!
//! What a theme consists of and whether it can be built only `rc-theme` knows. It stands above this crate, so files
//! and values are checked before the command, by whoever has it.

use super::changed;
use super::stored;
use crate::access::{Permission, Scope};
use crate::catalog::{diff, invalid, public_pictures};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use jiff::SignedDuration;
use rc_db::Time;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use uuid::Uuid;

/// By the path inside of the theme.
pub type ThemeFiles = BTreeMap<String, String>;

// ---------- Which one, and how it is tuned ----------

pub struct ChooseTheme {
    pub store: Uuid,
    /// It has to exist and to be whole: the caller has built it a moment ago.
    pub theme: String,
}
impl Command for ChooseTheme {
    type Output = ();
    const NAME: &'static str = "theme.choose";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        changed(ctx, self.store).await?;
        let old = sqlx::query_scalar!("select theme from store where id = $1", self.store).fetch_one(&mut *ctx.db).await?;
        if old == self.theme {
            return ctx.nothing_changed();
        }
        sqlx::query!("update store set theme = $2 where id = $1", self.store, self.theme).execute(&mut *ctx.db).await?;
        let what = json!({ "theme": { "from": old, "to": self.theme } });
        ctx.audit(Self::NAME, Some(("store", self.store.to_string())), Some(what)).await
    }
}

#[derive(Debug, Default)]
pub struct Tuned {
    /// The theme that the store wears.
    pub theme: String,
    /// Only what differs from the defaults of the theme.
    pub values: Map<String, Value>,
    pub version: i32,
}
/// `theme`: of another one than the store wears now. Its values wait for it.
pub struct GetTuned {
    pub store: Uuid,
    pub theme: Option<String>,
}
impl Query for GetTuned {
    type Output = Tuned;
    const PERMISSION: Permission = Permission::ContentRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Tuned> {
        let found = sqlx::query!(
            "select s.theme, t.values as \"values?\", t.version as \"version?\" from store s
             left join theme_setting t on t.store_id = s.id and t.theme = coalesce($2, s.theme) where s.id = $1",
            self.store,
            self.theme
        )
        .fetch_optional(ctx.db)
        .await?
        .ok_or(AppError::NotFound("store"))?;
        let values = found.values.and_then(|v| if let Value::Object(v) = v { Some(v) } else { None }).unwrap_or_default();
        Ok(Tuned { theme: found.theme, values, version: found.version.unwrap_or(0) })
    }
}

pub struct TuneTheme {
    pub store: Uuid,
    pub theme: String,
    /// All that differs from the defaults: what is not here is as the theme has it.
    pub values: Map<String, Value>,
    /// Those of the values that are uploaded files.
    pub pictures: Vec<Uuid>,
    pub version: Option<i32>,
}
impl Command for TuneTheme {
    type Output = ();
    const NAME: &'static str = "theme.tune";
    const PERMISSION: Permission = Permission::ContentWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        changed(ctx, self.store).await?;
        let old = sqlx::query!("select values, version from theme_setting where store_id = $1 and theme = $2", self.store, self.theme)
            .fetch_optional(&mut *ctx.db)
            .await?;
        if self.version.is_some_and(|v| v != old.as_ref().map_or(0, |o| o.version)) {
            return Err(AppError::conflict("stale", "somebody else has changed these settings"));
        }
        let good = public_pictures(&mut *ctx.db, &self.pictures).await?;
        if let Some(id) = self.pictures.iter().find(|id| !good.contains(id)) {
            let field = self.values.iter().find(|(_, v)| v.as_str() == Some(&id.to_string())).map_or("values", |(k, _)| k);
            return Err(invalid("bad_picture", format!("values.{field}"), format!("{id} is not a public picture")));
        }
        let new = Value::Object(self.values.clone());
        let old = old.map_or_else(|| json!({}), |o| o.values);
        if new == old {
            return ctx.nothing_changed();
        }
        sqlx::query!(
            "insert into theme_setting (store_id, theme, values, version) select $1, $2, $3, look_version::int from store where id = $1
             on conflict (store_id, theme) do update set values = excluded.values, version = excluded.version",
            self.store,
            self.theme,
            new
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("delete from theme_setting_media where store_id = $1 and theme = $2", self.store, self.theme)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!(
            "insert into theme_setting_media (store_id, theme, media_id) select distinct $1::uuid, $2::text, m from unnest($3::uuid[]) m",
            self.store,
            self.theme,
            &self.pictures
        )
        .execute(&mut *ctx.db)
        .await?;
        let target = format!("{}/{}", self.store, self.theme);
        ctx.audit(Self::NAME, Some(("theme", target)), Some(diff(&old, &new).into())).await
    }
}

// ---------- Files ----------

const MOST_FILES: usize = 200;
const LONGEST: usize = 300 << 10;
const MOST_TOGETHER: usize = 3 << 20;
const KEPT_REVISIONS: i32 = 30;

#[derive(Serialize, utoipa::ToSchema)]
pub struct ThemeRevision {
    pub number: i32,
    pub published_at: Time,
    /// `null` if this person is not here any more.
    pub published_by: Option<String>,
    /// Which files are not as in the folder.
    pub files: Vec<String>,
}
#[derive(Default)]
pub struct ThemeEdits {
    /// What is being prepared: all changed files, not only the last ones. `None` if it is the same as what is on show.
    pub draft: Option<ThemeFiles>,
    pub published: Option<ThemeFiles>,
    pub live: Option<i32>,
    /// The latest go first.
    pub revisions: Vec<ThemeRevision>,
    /// 0 if nobody has touched this theme yet.
    pub version: i32,
}
pub struct GetThemeEdits {
    pub theme: String,
}
impl Query for GetThemeEdits {
    type Output = ThemeEdits;
    const PERMISSION: Permission = Permission::ThemeWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<ThemeEdits> {
        let mut db = ctx.db.acquire().await?;
        let Some(e) = find(&mut db, &self.theme).await? else { return Ok(ThemeEdits::default()) };
        let revisions = sqlx::query_as!(
            ThemeRevision,
            "select r.number, r.published_at, u.name as \"published_by?\", array(select jsonb_object_keys(r.files) order by 1) as \"files!\"
             from theme_edit_revision r left join staff_user u on u.id = r.published_by where r.theme = $1 order by r.number desc",
            self.theme
        )
        .fetch_all(&mut *db)
        .await?;
        Ok(ThemeEdits { draft: e.draft.map(files), published: e.published.map(files), live: e.live, revisions, version: e.version })
    }
}
fn files(v: Value) -> ThemeFiles {
    serde_json::from_value(v).unwrap_or_default()
}
struct Edited {
    draft: Option<Value>,
    live: Option<i32>,
    published: Option<Value>,
    version: i32,
}
async fn find(db: &mut PgConnection, theme: &str) -> Result<Option<Edited>> {
    let found = sqlx::query_as!(
        Edited,
        "select e.draft, e.live, r.files as \"published?\", e.version from theme_edit e
         left join theme_edit_revision r on r.theme = e.theme and r.number = e.live where e.theme = $1",
        theme
    );
    Ok(found.fetch_optional(db).await?)
}
/// One after another, and with a look at what the person has seen.
async fn begin(ctx: &mut Ctx<'_>, theme: &str, version: Option<i32>) -> Result<Option<Edited>> {
    sqlx::query!("select single from theme_change for update").fetch_one(&mut *ctx.db).await?;
    let old = find(&mut *ctx.db, theme).await?;
    if version.is_some_and(|v| v != old.as_ref().map_or(0, |o| o.version)) {
        return Err(AppError::conflict("stale", "somebody else has changed files of this theme"));
    }
    Ok(old)
}
/// Other files have come into force, and every process has to know.
async fn announce(ctx: &mut Ctx<'_>) -> Result<()> {
    sqlx::query!("update theme_change set version = version + 1").execute(&mut *ctx.db).await?;
    Ok(())
}

/// Files run in the browser of everybody who works here, at the address of the admin panel. So whoever writes them can
/// do whatever the owner can, and has to prove who they are.
pub struct EditTheme {
    pub theme: String,
    /// On top of what is being prepared. `None` returns the file of the folder.
    pub changes: BTreeMap<String, Option<String>>,
    pub version: Option<i32>,
}
impl Command for EditTheme {
    type Output = ();
    const NAME: &'static str = "theme.edit";
    const PERMISSION: Permission = Permission::ThemeWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = begin(ctx, &self.theme, self.version).await?;
        let (draft, published) = old.map_or((None, None), |o| (o.draft, o.published));
        let base = draft.clone().or_else(|| published.clone());
        let mut all = base.clone().map(files).unwrap_or_default();
        for (path, text) in &self.changes {
            match text {
                Some(t) if t.len() > LONGEST || t.contains('\0') => {
                    return Err(invalid("too_long", format!("changes.{path}"), format!("up to {} KB", LONGEST >> 10)));
                }
                Some(t) => _ = all.insert(path.clone(), t.clone()),
                None => _ = all.remove(path),
            }
        }
        if all.len() > MOST_FILES || all.values().map(String::len).sum::<usize>() > MOST_TOGETHER {
            return Err(invalid("too_many", "changes", format!("up to {MOST_FILES} files and {} MB", MOST_TOGETHER >> 20)));
        }
        let new = serde_json::to_value(&all)?;
        // Nothing but what is on show already.
        let new = (new != published.clone().unwrap_or_else(|| json!({}))).then_some(new);
        if new == draft {
            return ctx.nothing_changed();
        }
        sqlx::query!(
            "insert into theme_edit (theme, draft) values ($1, $2) on conflict (theme) do update set draft = excluded.draft, version = theme_edit.version + 1",
            self.theme,
            new
        )
        .execute(&mut *ctx.db)
        .await?;
        let changes = diff(&stored::for_log(base.as_ref()), &serde_json::to_value(&all)?);
        ctx.audit(Self::NAME, Some(("theme", self.theme.clone())), Some(changes.into())).await
    }
}

/// Shows the draft to everybody. Whether it can be built has been checked before.
pub struct PublishTheme {
    pub theme: String,
    /// Required: what has been checked is what has to be published.
    pub version: i32,
}
impl Command for PublishTheme {
    type Output = i32;
    const NAME: &'static str = "theme.publish";
    const PERMISSION: Permission = Permission::ThemeWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<i32> {
        let nothing = || AppError::conflict("nothing_to_publish", "there is no draft");
        let old = begin(ctx, &self.theme, Some(self.version)).await?.ok_or_else(nothing)?;
        let draft = old.draft.ok_or_else(nothing)?;
        let number = sqlx::query_scalar!(
            "insert into theme_edit_revision (theme, number, files, published_at, published_by)
             select $1, coalesce(max(number), 0) + 1, $2, $3, $4 from theme_edit_revision where theme = $1 returning number",
            self.theme,
            draft,
            ctx.now as _,
            ctx.who.actor.staff_id()
        )
        .fetch_one(&mut *ctx.db)
        .await?;
        sqlx::query!("update theme_edit set draft = null, live = $2, version = version + 1 where theme = $1", self.theme, number)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!("delete from theme_edit_revision where theme = $1 and number <= $2", self.theme, number - KEPT_REVISIONS)
            .execute(&mut *ctx.db)
            .await?;
        announce(ctx).await?;
        let what = json!({ "revision": { "from": old.live, "to": number } });
        ctx.audit(Self::NAME, Some(("theme", self.theme.clone())), Some(what)).await?;
        Ok(number)
    }
}

/// Shows what has already been on show once, or files of the folder. The draft is thrown away.
pub struct ShowThemeRevision {
    pub theme: String,
    pub number: Option<i32>,
    pub version: Option<i32>,
}
impl Command for ShowThemeRevision {
    type Output = ();
    const NAME: &'static str = "theme.revert";
    const PERMISSION: Permission = Permission::ThemeWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let Some(old) = begin(ctx, &self.theme, self.version).await? else {
            return if self.number.is_none() { ctx.nothing_changed() } else { Err(AppError::NotFound("revision")) };
        };
        if old.live == self.number && old.draft.is_none() {
            return ctx.nothing_changed();
        }
        if let Some(n) = self.number {
            sqlx::query_scalar!("select number from theme_edit_revision where theme = $1 and number = $2", self.theme, n)
                .fetch_optional(&mut *ctx.db)
                .await?
                .ok_or(AppError::NotFound("revision"))?;
        }
        sqlx::query!("update theme_edit set draft = null, live = $2, version = version + 1 where theme = $1", self.theme, self.number)
            .execute(&mut *ctx.db)
            .await?;
        announce(ctx).await?;
        let what = json!({ "revision": { "from": old.live, "to": self.number } });
        ctx.audit(Self::NAME, Some(("theme", self.theme.clone())), Some(what)).await
    }
}

// ---------- In memory ----------

/// By the code of the theme: a number that never means anything else, and changed files.
pub type AllEdits = HashMap<String, (i64, ThemeFiles)>;
/// Everything that is in force, for all themes. One for the whole process.
#[derive(Default)]
pub struct InForce(Mutex<Option<(i64, Arc<AllEdits>)>>);
impl InForce {
    /// `version` has been read together with the store.
    pub(crate) async fn get(&self, db: &PgPool, version: i64) -> Result<Arc<AllEdits>> {
        if let Some((_, all)) = self.0.lock().unwrap_or_else(PoisonError::into_inner).as_ref().filter(|x| x.0 == version) {
            return Ok(all.clone());
        }
        let rows = sqlx::query!(
            "select r.theme, r.number, r.files from theme_edit e join theme_edit_revision r on r.theme = e.theme and r.number = e.live"
        )
        .fetch_all(db)
        .await?;
        let all: Arc<AllEdits> = Arc::new(rows.into_iter().map(|r| (r.theme, (r.number.into(), files(r.files)))).collect());
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if now.as_ref().is_none_or(|x| x.0 <= version) {
            *now = Some((version, all.clone()));
        }
        Ok(all)
    }
}
/// For the admin panel, which has no store at hand.
pub async fn in_force(app: &App) -> Result<Arc<AllEdits>> {
    let version = sqlx::query_scalar!("select version from theme_change").fetch_one(&app.db).await?;
    app.theme_edits.get(&app.db, version).await
}
/// The same with the draft of one theme instead of what everybody sees. For those who look at it before publishing.
pub async fn with_draft(app: &App, all: &AllEdits, theme: &str) -> Result<AllEdits> {
    let mut all = all.clone();
    if let Some(e) = find(&mut *app.db.acquire().await?, theme).await?
        && let Some(draft) = e.draft
    {
        // Below zero, so it is never taken for a revision.
        all.insert(theme.into(), (-i64::from(e.version), files(draft)));
    }
    Ok(all)
}

// ---------- Trying on ----------

const PURPOSE: &str = "theme-preview";
const PREVIEW_LIVES: SignedDuration = SignedDuration::from_hours(24);

/// Lets anybody see a store in this theme, together with its draft, for a day.
pub fn sign_trial(app: &App, store: Uuid, theme: &str) -> String {
    let until = (app.now() + PREVIEW_LIVES).unix();
    format!("{theme}.{until}.{}", hex::encode(app.keys.sign(PURPOSE, &format!("{store}|{theme}|{until}"))))
}
/// The code of the theme, if the signature is right.
pub fn trial(app: &App, store: Uuid, signature: &str) -> Option<String> {
    let mut parts = signature.splitn(3, '.');
    let (theme, until, sign) = (parts.next()?, parts.next()?.parse::<i64>().ok()?, hex::decode(parts.next()?).ok()?);
    let good = until > app.now().unix() && app.keys.verify(PURPOSE, &format!("{store}|{theme}|{until}"), &sign);
    good.then(|| theme.to_string())
}
