//! Pages, menus, blocks and own words.

use super::{Answer, Created, DONE, Done};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::shop::guests::Stage;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::content::layout::{
    BlockContent, GetLayout, LayoutLine, LayoutView, ListLayouts, PageKind, PublishLayout, SaveDraft, ShowRevision, Slots, Whereabouts,
    sign_preview,
};
use rc_app::content::menu::{self, ListMenus, MenuLine, MenuView, SaveMenu};
use rc_app::content::page::{ContentPage, CreatePage, DeletePage, GetPage, ListPages, PageChanges, PageLine, UpdatePage};
use rc_app::content::theme::{self, GetTuned};
use rc_app::content::words::{GetWords, SaveWords};
use rc_app::{AppError, Permission, Scope, Who};
use rc_modules::ModuleBlock;
use rc_theme::{BadText, Theme};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_pages, create_page))
        .routes(routes!(get_page, update_page, delete_page))
        .routes(routes!(list_menus))
        .routes(routes!(save_menu))
        .routes(routes!(list_layouts))
        .routes(routes!(get_layout, save_draft))
        .routes(routes!(publish_layout))
        .routes(routes!(show_revision))
        .routes(routes!(module_blocks))
        .routes(routes!(get_words, save_words))
}

// ---------- Pages ----------

#[utoipa::path(get, path = "/pages", responses((status = 200, body = Vec<PageLine>)))]
async fn list_pages(State(web): State<Web>, Me(who): Me) -> Answer<Vec<PageLine>> {
    Ok(Json(web.app.query(&who, &ListPages).await?))
}
/// Without `stores` it appears in all of them.
#[utoipa::path(post, path = "/pages", request_body = PageChanges, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_page(State(web): State<Web>, Me(who): Me, Json(changes): Json<PageChanges>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &CreatePage { changes }).await? }))
}
#[utoipa::path(get, path = "/pages/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = ContentPage), (status = 404, body = Problem)))]
async fn get_page(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<ContentPage> {
    Ok(Json(web.app.query(&who, &GetPage { id }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchPage {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    changes: PageChanges,
}
#[utoipa::path(patch, path = "/pages/{id}", request_body = PatchPage, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_page(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchPage>) -> Done {
    web.app.execute(&who, &UpdatePage { id, version: b.version, changes: b.changes }).await?;
    DONE
}
#[utoipa::path(delete, path = "/pages/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn delete_page(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeletePage { id }).await?;
    DONE
}

// ---------- Menus ----------

#[derive(Serialize, ToSchema)]
struct Menus {
    /// Places that the theme has.
    slots: Vec<String>,
    /// Those that the owner has made.
    menus: Vec<MenuView>,
    /// What stands in the other places.
    standard: Vec<MenuLine>,
}
#[utoipa::path(get, path = "/stores/{store}/menus", params(("store" = Uuid, Path)), responses((status = 200, body = Menus)))]
async fn list_menus(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>) -> Answer<Menus> {
    let menus = web.app.query(&who, &ListMenus { store }).await?;
    Ok(Json(Menus { slots: menu::SLOTS.map(String::from).to_vec(), menus, standard: menu::standard() }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutMenu {
    /// `null` forgets it, and the menu is as the theme has it.
    items: Option<Vec<MenuLine>>,
    /// From the last read; 0 if there was no menu.
    version: Option<i32>,
}
#[utoipa::path(put, path = "/stores/{store}/menus/{slot}", request_body = PutMenu, params(("store" = Uuid, Path), ("slot" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn save_menu(State(web): State<Web>, Me(who): Me, Path((store, slot)): Path<(Uuid, String)>, Json(b): Json<PutMenu>) -> Done {
    web.app.execute(&who, &SaveMenu { store, slot, items: b.items, version: b.version }).await?;
    DONE
}

// ---------- Blocks ----------

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
struct Entity {
    /// A category, a product or a page. Nothing means all pages of the kind.
    entity: Option<Uuid>,
}
#[utoipa::path(get, path = "/stores/{store}/layouts", params(("store" = Uuid, Path)), responses((status = 200, body = Vec<LayoutLine>)))]
async fn list_layouts(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>) -> Answer<Vec<LayoutLine>> {
    Ok(Json(web.app.query(&who, &ListLayouts { store }).await?))
}
#[derive(Serialize, ToSchema)]
struct Layout {
    #[serde(flatten)]
    layout: LayoutView,
    /// Places that the theme has on such pages.
    slots: Vec<String>,
    /// Goes to the address of the page as `?draft=…` and shows the draft to anybody for a week.
    preview: String,
}
#[utoipa::path(get, path = "/stores/{store}/layouts/{kind}", params(("store" = Uuid, Path), ("kind" = PageKind, Path), Entity), responses((status = 200, body = Layout)))]
async fn get_layout(
    State(web): State<Web>,
    Me(who): Me,
    Path((store, kind)): Path<(Uuid, PageKind)>,
    Query(q): Query<Entity>,
) -> Answer<Layout> {
    let at = Whereabouts { store, kind, entity: q.entity };
    let layout = web.app.query(&who, &GetLayout(at)).await?;
    let slots = kind.slots().iter().map(ToString::to_string).collect();
    Ok(Json(Layout { layout, slots, preview: sign_preview(&web.app, at) }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutDraft {
    /// `null` throws the draft away.
    #[schema(value_type = Option<BTreeMap<String, Vec<rc_app::content::layout::Block>>>)]
    slots: Option<Slots>,
    version: Option<i32>,
}
/// Blocks that running modules offer.
#[utoipa::path(get, path = "/stores/{store}/module-blocks", params(("store" = Uuid, Path)), responses((status = 200, body = Vec<ModuleBlock>)))]
async fn module_blocks(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>) -> Answer<Vec<ModuleBlock>> {
    web.app.authorize(&who, Permission::ContentRead, Scope::Store(store), false).await?;
    Ok(Json(web.modules.blocks()))
}
/// Settings of every block of a module by its own schema.
fn check_modules(web: &Web, slots: &Slots) -> std::result::Result<(), AppError> {
    for (slot, n, b) in slots.iter().flat_map(|(slot, all)| all.iter().enumerate().map(move |(n, b)| (slot, n, b))) {
        let BlockContent::Module(m) = &b.content else { continue };
        web.modules.check_block(&m.module, &m.block, &m.settings).map_err(|e| match e {
            AppError::Invalid { code, field, detail } => {
                let at = field.map(|f| format!(".{f}")).unwrap_or_default();
                AppError::Invalid { code, field: Some(format!("slots.{slot}.{n}.settings{at}")), detail }
            }
            e => e,
        })?;
    }
    Ok(())
}
/// Visitors see nothing of it until it is published.
#[utoipa::path(put, path = "/stores/{store}/layouts/{kind}", request_body = PutDraft, params(("store" = Uuid, Path), ("kind" = PageKind, Path), Entity), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn save_draft(
    State(web): State<Web>,
    Me(who): Me,
    Path((store, kind)): Path<(Uuid, PageKind)>,
    Query(q): Query<Entity>,
    Json(b): Json<PutDraft>,
) -> Done {
    if let Some(slots) = &b.slots {
        web.app.authorize(&who, Permission::ContentWrite, Scope::Store(store), false).await?;
        check_modules(&web, slots)?;
    }
    web.app.execute(&who, &SaveDraft { at: Whereabouts { store, kind, entity: q.entity }, slots: b.slots, version: b.version }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Publish {
    version: Option<i32>,
}
/// Shows the draft to everybody.
#[utoipa::path(post, path = "/stores/{store}/layouts/{kind}/publish", request_body = Publish, params(("store" = Uuid, Path), ("kind" = PageKind, Path), Entity), responses((status = 204), (status = 409, body = Problem)))]
async fn publish_layout(
    State(web): State<Web>,
    Me(who): Me,
    Path((store, kind)): Path<(Uuid, PageKind)>,
    Query(q): Query<Entity>,
    Json(b): Json<Publish>,
) -> Done {
    web.app.execute(&who, &PublishLayout { at: Whereabouts { store, kind, entity: q.entity }, version: b.version }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Revert {
    /// `null`: as the theme has it.
    revision: Option<i32>,
    version: Option<i32>,
}
/// Shows what has already been on show once. The draft is thrown away.
#[utoipa::path(post, path = "/stores/{store}/layouts/{kind}/revert", request_body = Revert, params(("store" = Uuid, Path), ("kind" = PageKind, Path), Entity), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn show_revision(
    State(web): State<Web>,
    Me(who): Me,
    Path((store, kind)): Path<(Uuid, PageKind)>,
    Query(q): Query<Entity>,
    Json(b): Json<Revert>,
) -> Done {
    let at = Whereabouts { store, kind, entity: q.entity };
    web.app.execute(&who, &ShowRevision { at, number: b.revision, version: b.version }).await?;
    DONE
}

// ---------- Words ----------

/// The theme that the store wears: it is what words belong to.
async fn worn(web: &Web, who: &Who, store: Uuid) -> std::result::Result<Theme, Problem> {
    let code = web.app.query(who, &GetTuned { store, theme: None }).await?.theme;
    Ok(web.themes.get(&code, &*theme::in_force(&web.app).await?, false).0)
}

#[derive(Serialize, ToSchema)]
struct Word {
    key: String,
    /// The text of the theme.
    theme: String,
    /// The language that it is really in: the theme may not speak the one that has been asked for.
    theme_locale: String,
    /// What the owner has written instead.
    own: Option<String>,
    /// If it is a text of a module and not of the theme.
    module: Option<String>,
}
/// Templates and texts of modules that have blocks.
fn stages(web: &Web) -> BTreeMap<String, Arc<Stage>> {
    let all = web.modules.blocks().into_iter().map(|b| b.module);
    all.filter_map(|m| Some((m.clone(), web.wardrobe.stage(web, &m)?))).collect()
}
/// Every text of the theme together with what the owner has written instead. Texts of modules go after them, with the
/// module in front of the key: `acme.faq/title`.
#[utoipa::path(get, path = "/stores/{store}/words/{locale}", params(("store" = Uuid, Path), ("locale" = String, Path)), responses((status = 200, body = Vec<Word>)))]
async fn get_words(State(web): State<Web>, Me(who): Me, Path((store, locale)): Path<(Uuid, String)>) -> Answer<Vec<Word>> {
    let mut own = web.app.query(&who, &GetWords { store, locale: locale.clone() }).await?;
    let theme = worn(&web, &who, store).await?;
    let word = |(key, (text, really)): (&str, (&str, &str))| Word {
        key: key.into(),
        theme: text.into(),
        theme_locale: really.into(),
        own: own.remove(key),
        module: None,
    };
    let mut all: Vec<Word> = theme.texts(&locale).into_iter().map(word).collect();
    for (module, stage) in stages(&web) {
        all.extend(stage.guest.texts(&locale).into_iter().map(|(key, (text, really))| {
            let key = format!("{module}/{key}");
            Word { theme: text.into(), theme_locale: really.into(), own: own.remove(&key), module: Some(module.clone()), key }
        }));
    }
    Ok(Json(all))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchWords {
    /// `null` returns the text of the theme. Keys that are not mentioned stay as they are.
    #[schema(value_type = BTreeMap<String, Option<String>>)]
    words: BTreeMap<String, Option<String>>,
}
#[utoipa::path(patch, path = "/stores/{store}/words/{locale}", request_body = PatchWords, params(("store" = Uuid, Path), ("locale" = String, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn save_words(State(web): State<Web>, Me(who): Me, Path((store, locale)): Path<(Uuid, String)>, Json(b): Json<PatchWords>) -> Done {
    // What the theme has is not for strangers either.
    web.app.authorize(&who, Permission::ContentWrite, Scope::Store(store), false).await?;
    let (theme, stages) = (worn(&web, &who, store).await?, stages(&web));
    for (key, value) in b.words.iter().filter_map(|(k, v)| Some((k, v.as_deref()?.trim()))).filter(|w| !w.1.is_empty()) {
        let checked = match key.split_once('/') {
            Some((module, key)) => stages.get(module).map_or(Err(BadText::Unknown), |s| s.guest.check_text(key, value)),
            None => theme.check_text(key, value),
        };
        let (code, detail) = match checked {
            Ok(()) => continue,
            Err(BadText::Unknown) => ("unknown_text", format!("there is no text \"{key}\"")),
            Err(BadText::Broken) => ("broken_words", "braces do not close, or a choice has no usual form marked with *".into()),
            Err(BadText::Strange(what)) => ("strange_text", format!("{{ {what} }} is not given to this text")),
        };
        return Err(AppError::Invalid { code, field: Some(format!("words.{key}")), detail }.into());
    }
    web.app.execute(&who, &SaveWords { store, locale, words: b.words }).await?;
    DONE
}
