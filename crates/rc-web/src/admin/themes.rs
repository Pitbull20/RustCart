//! Themes: which one a store wears, how it is tuned, and its files.

use super::{Answer, DONE, Done};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::content::theme::{
    self, AllEdits, ChooseTheme, EditTheme, GetThemeEdits, GetTuned, PublishTheme, ShowThemeRevision, ThemeRevision, TuneTheme,
};
use rc_app::store::ListStores;
use rc_app::{AppError, Permission, Scope, Who};
use rc_theme::Layer;
use rc_theme::files::{TEXTS, allowed};
use rc_theme::manifest::{Kind, Setting};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_themes))
        .routes(routes!(store_theme, choose_theme))
        .routes(routes!(tune_theme))
        .routes(routes!(theme_files, edit_theme))
        .routes(routes!(theme_file))
        .routes(routes!(publish_theme))
        .routes(routes!(revert_theme))
}

#[derive(Serialize, ToSchema)]
struct ThemeLine {
    code: String,
    /// Empty if the theme cannot be read.
    name: String,
    version: String,
    description: String,
    /// Why it cannot be put on.
    problem: Option<String>,
}
/// Folders of themes, the standard one first.
#[utoipa::path(get, path = "/themes", responses((status = 200, body = Vec<ThemeLine>)))]
async fn list_themes(State(web): State<Web>, Me(who): Me) -> Answer<Vec<ThemeLine>> {
    web.app.authorize(&who, Permission::ContentRead, Scope::Filtered, false).await?;
    let line = |f: rc_theme::Found| {
        let rc_theme::Found { code, name, version, description, problem } = f;
        ThemeLine { code, name, version, description, problem }
    };
    let edits = theme::in_force(&web.app).await?;
    Ok(Json(web.themes.list(&edits).into_iter().map(line).collect()))
}

// ---------- Of a store ----------

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
struct Which {
    /// Another theme than the store wears: it may be tuned before it is put on.
    theme: Option<String>,
}
#[derive(Serialize, ToSchema)]
struct StoreTheme {
    /// What the store wears.
    worn: String,
    /// What the rest is about.
    code: String,
    /// Fields of the form, as `theme.toml` describes them.
    #[schema(value_type = Vec<Object>)]
    settings: Vec<Setting>,
    /// Only what differs from the defaults.
    #[schema(value_type = Object)]
    values: Map<String, Value>,
    /// Pass it back when saving.
    version: i32,
    /// Goes to the address of the shop as `?theme=…` and lets anybody see it in this theme for a day.
    trial: String,
    /// The theme cannot be built, and the last version that could is shown.
    problem: Option<String>,
}
#[utoipa::path(get, path = "/stores/{store}/theme", params(("store" = Uuid, Path), Which), responses((status = 200, body = StoreTheme)))]
async fn store_theme(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>, Query(q): Query<Which>) -> Answer<StoreTheme> {
    let tuned = web.app.query(&who, &GetTuned { store, theme: q.theme.clone() }).await?;
    let code = q.theme.unwrap_or_else(|| tuned.theme.clone());
    let (t, problem) = web.themes.get(&code, &*theme::in_force(&web.app).await?, false);
    // Those that the theme does not have any more are kept in the database until the next saving, but are not shown.
    let known = |name: &String, v: &Value| t.settings().iter().any(|s| s.name == *name && s.fits(v));
    let values = tuned.values.into_iter().filter(|(k, v)| known(k, v)).collect();
    let trial = theme::sign_trial(&web.app, store, &code);
    Ok(Json(StoreTheme { worn: tuned.theme, settings: t.settings().to_vec(), values, version: tuned.version, trial, problem, code }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutOn {
    theme: String,
}
/// All visitors see the store in it at once.
#[utoipa::path(put, path = "/stores/{store}/theme", request_body = PutOn, params(("store" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn choose_theme(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>, Json(b): Json<PutOn>) -> Done {
    web.app.authorize(&who, Permission::ContentWrite, Scope::Store(store), false).await?;
    whole(&web, &b.theme, &*theme::in_force(&web.app).await?, false)?;
    web.app.execute(&who, &ChooseTheme { store, theme: b.theme }).await?;
    DONE
}
/// The theme can be built as it is now.
fn whole(web: &Web, code: &str, edits: &AllEdits, draft: bool) -> Result<rc_theme::Theme, AppError> {
    match web.themes.get(code, edits, draft) {
        (theme, None) => Ok(theme),
        (_, Some(problem)) => Err(AppError::Invalid { code: "broken_theme", field: Some("theme".into()), detail: problem }),
    }
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Tune {
    /// All that has to differ from the defaults. What is not mentioned is as the theme has it.
    #[schema(value_type = Object)]
    values: Map<String, Value>,
    version: Option<i32>,
}
#[utoipa::path(put, path = "/stores/{store}/theme/{code}/settings", request_body = Tune, params(("store" = Uuid, Path), ("code" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn tune_theme(State(web): State<Web>, Me(who): Me, Path((store, code)): Path<(Uuid, String)>, Json(b): Json<Tune>) -> Done {
    web.app.authorize(&who, Permission::ContentWrite, Scope::Store(store), false).await?;
    let t = whole(&web, &code, &*theme::in_force(&web.app).await?, false)?;
    let (mut values, mut pictures) = (Map::new(), Vec::new());
    for (name, v) in b.values {
        let wrong = |code, detail: String| AppError::Invalid { code, field: Some(format!("values.{name}")), detail };
        let s =
            t.settings().iter().find(|s| s.name == name).ok_or_else(|| wrong("unknown_setting", "the theme has no such setting".into()))?;
        if !s.fits(&v) {
            return Err(wrong("bad_value", format!("{v} does not fit")).into());
        }
        if v == s.default() {
            continue;
        }
        if s.kind == Kind::Picture {
            pictures.extend(v.as_str().and_then(|id| id.parse::<Uuid>().ok()));
        }
        values.insert(name, v);
    }
    web.app.execute(&who, &TuneTheme { store, theme: code, values, pictures, version: b.version }).await?;
    DONE
}

// ---------- Files ----------

#[derive(Serialize, ToSchema)]
struct ThemeFile {
    path: String,
    bytes: usize,
    /// The theme whose file is in use: a parent if this one does not cover it.
    from: String,
    /// Changed in the admin panel, and everybody sees it.
    changed: bool,
    /// Changed in the draft.
    drafted: bool,
    /// Pictures and fonts are changed only in the folder.
    text: bool,
}
#[derive(Serialize, ToSchema)]
struct FilesOfTheme {
    files: Vec<ThemeFile>,
    has_draft: bool,
    /// The draft cannot be built, so it cannot be published.
    problem: Option<String>,
    live: Option<i32>,
    revisions: Vec<ThemeRevision>,
    /// Pass it back when changing something. 0 if nobody has touched it yet.
    version: i32,
    /// Stores that will be seen in another way after publishing.
    stores: Vec<Uuid>,
}
/// Files of the theme and of those that it is made of.
#[utoipa::path(get, path = "/themes/{code}/files", params(("code" = String, Path)), responses((status = 200, body = FilesOfTheme), (status = 404, body = Problem)))]
async fn theme_files(State(web): State<Web>, Me(who): Me, Path(code): Path<String>) -> Answer<FilesOfTheme> {
    let own = web.app.query(&who, &GetThemeEdits { theme: code.clone() }).await?;
    let edits = theme::with_draft(&web.app, &*theme::in_force(&web.app).await?, &code).await?;
    let layers = layers(&web, &code, &edits)?;
    let published = own.published.unwrap_or_default();
    let drafted = |path: &str| own.draft.as_ref().is_some_and(|d| d.get(path) != published.get(path));
    let mut files: BTreeMap<&str, ThemeFile> = BTreeMap::new();
    for Layer { code: from, files: all } in &layers {
        for (path, data) in all {
            // Every theme has its own manifest, and there is nothing to inherit in it.
            if path == "theme.toml" && *from != code {
                continue;
            }
            let own = *from == code;
            let (changed, drafted) = (own && published.contains_key(path), own && drafted(path));
            files.insert(
                path,
                ThemeFile { path: path.clone(), bytes: data.len(), from: from.clone(), changed, drafted, text: is_text(path) },
            );
        }
    }
    let has_draft = own.draft.is_some();
    let problem = if has_draft { web.themes.get(&code, &edits, true).1 } else { None };
    let mut stores = Vec::new();
    for s in web.app.query(&who, &ListStores).await.unwrap_or_default() {
        let worn = web.app.query(&who, &GetTuned { store: s.id, theme: None }).await?.theme;
        if web.themes.chain(&worn, &edits).is_ok_and(|all| all.contains(&code)) {
            stores.push(s.id);
        }
    }
    let files = files.into_values().collect();
    Ok(Json(FilesOfTheme { files, has_draft, problem, live: own.live, revisions: own.revisions, version: own.version, stores }))
}
fn is_text(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| TEXTS.contains(&extension))
}
fn layers(web: &Web, code: &str, edits: &AllEdits) -> Result<Vec<Layer>, AppError> {
    web.themes.layers(code, edits).map_err(|e| match e {
        rc_theme::ThemeError::Files(_) => AppError::NotFound("theme"),
        e => AppError::Invalid { code: "broken_theme", field: Some("theme".into()), detail: e.to_string() },
    })
}
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
struct OnePath {
    path: String,
}
#[derive(Serialize, ToSchema)]
struct FileText {
    /// As it is in the draft, or as everybody sees it.
    text: String,
    /// What is there without changes made in the admin panel: of the folder, or of the parent.
    original: Option<String>,
    /// The theme that `text` is of.
    from: String,
    /// Pass it back when saving.
    version: i32,
}
#[utoipa::path(get, path = "/themes/{code}/file", params(("code" = String, Path), OnePath), responses((status = 200, body = FileText), (status = 404, body = Problem)))]
async fn theme_file(State(web): State<Web>, Me(who): Me, Path(code): Path<String>, Query(q): Query<OnePath>) -> Answer<FileText> {
    // Before the text: if somebody saves in between, the text is newer than the number, and saving is refused.
    let version = web.app.query(&who, &GetThemeEdits { theme: code.clone() }).await?.version;
    let live = theme::in_force(&web.app).await?;
    let mut untouched = (*live).clone();
    untouched.remove(&code);
    let find = |edits: &AllEdits| -> Result<Option<(String, String)>, AppError> {
        let from = |l: &Layer| Some((l.code.clone(), String::from_utf8_lossy(l.files.get(&q.path)?).into_owned()));
        Ok(layers(&web, &code, edits)?.iter().rev().find_map(from))
    };
    let not_found = AppError::NotFound("file");
    let (from, text) = find(&theme::with_draft(&web.app, &live, &code).await?)?.filter(|_| is_text(&q.path)).ok_or(not_found)?;
    Ok(Json(FileText { text, original: find(&untouched)?.map(|x| x.1), from, version }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct EditFiles {
    /// By path. `null` returns the file of the folder. Files that are not mentioned stay as they are.
    #[schema(value_type = BTreeMap<String, Option<String>>)]
    changes: BTreeMap<String, Option<String>>,
    version: Option<i32>,
}
/// Goes to the draft. Asks for the password: files run in browsers of those who work here.
#[utoipa::path(patch, path = "/themes/{code}/files", request_body = EditFiles, params(("code" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn edit_theme(State(web): State<Web>, Me(who): Me, Path(code): Path<String>, Json(b): Json<EditFiles>) -> Done {
    known(&web, &who, &code).await?;
    if let Some(path) = b.changes.keys().find(|p| !allowed(p) || !is_text(p)) {
        let detail = "for example pages/home.html or assets/mine.css".into();
        return Err(AppError::Invalid { code: "bad_path", field: Some(format!("changes.{path}")), detail }.into());
    }
    web.app.execute(&who, &EditTheme { theme: code, changes: b.changes, version: b.version }).await?;
    DONE
}
async fn known(web: &Web, who: &Who, code: &str) -> Result<(), AppError> {
    web.app.authorize(who, Permission::ThemeWrite, Scope::All, false).await?;
    if web.themes.exists(code) { Ok(()) } else { Err(AppError::NotFound("theme")) }
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PublishFiles {
    version: i32,
}
/// Shows the draft to everybody, if it can be built.
#[utoipa::path(post, path = "/themes/{code}/publish", request_body = PublishFiles, params(("code" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn publish_theme(State(web): State<Web>, Me(who): Me, Path(code): Path<String>, Json(b): Json<PublishFiles>) -> Done {
    known(&web, &who, &code).await?;
    let edits = theme::with_draft(&web.app, &*theme::in_force(&web.app).await?, &code).await?;
    whole(&web, &code, &edits, true)?;
    web.app.execute(&who, &PublishTheme { theme: code, version: b.version }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct RevertFiles {
    /// `null`: files of the folder, without any changes.
    revision: Option<i32>,
    version: Option<i32>,
}
/// Shows what has already been on show once. The draft is thrown away.
#[utoipa::path(post, path = "/themes/{code}/revert", request_body = RevertFiles, params(("code" = String, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn revert_theme(State(web): State<Web>, Me(who): Me, Path(code): Path<String>, Json(b): Json<RevertFiles>) -> Done {
    known(&web, &who, &code).await?;
    web.app.execute(&who, &ShowThemeRevision { theme: code, number: b.revision, version: b.version }).await?;
    DONE
}
