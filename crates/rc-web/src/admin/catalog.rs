//! What products are made of: categories, brands, options, attributes.

use super::{Answer, Created, DONE, Done};
use crate::error::{Json, Path};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::catalog::attribute::{
    AddAttributeChoice, Attribute, AttributeChoice, AttributeInput, DeleteAttribute, ListAttributes, SaveAttribute,
};
use rc_app::catalog::brand::{Brand, BrandChanges, BrandView, DeleteBrand, GetBrand, ListBrands, SaveBrand};
use rc_app::catalog::category::{
    Category, CategoryChanges, CategoryNode, CreateCategory, DeleteCategory, GetCategory, ListCategories, MoveCategory, UpdateCategory,
};
use rc_app::catalog::option::{AddOptionValue, DeleteOption, ListOptions, OptionInput, OptionType, OptionValue, SaveOption};
use rc_app::catalog::{CatalogMeta, GetMeta};
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(catalog_meta))
        .routes(routes!(list_categories, create_category))
        .routes(routes!(get_category, update_category, delete_category))
        .routes(routes!(move_category))
        .routes(routes!(list_brands, create_brand))
        .routes(routes!(get_brand, update_brand, delete_brand))
        .routes(routes!(list_options, create_option))
        .routes(routes!(update_option, delete_option))
        .routes(routes!(add_option_value))
        .routes(routes!(list_attributes, create_attribute))
        .routes(routes!(update_attribute, delete_attribute))
        .routes(routes!(add_attribute_choice))
}

/// Languages, currencies and tax classes that forms of the catalogue are drawn from.
#[utoipa::path(get, path = "/catalog", responses((status = 200, body = CatalogMeta), (status = 409, body = Problem)))]
async fn catalog_meta(State(web): State<Web>, Me(who): Me) -> Answer<CatalogMeta> {
    Ok(Json(web.app.query(&who, &GetMeta).await?))
}

// ---------- Categories ----------

/// The whole tree as a list: parents go before children, neighbours in their order.
#[utoipa::path(get, path = "/categories", responses((status = 200, body = Vec<CategoryNode>)))]
async fn list_categories(State(web): State<Web>, Me(who): Me) -> Answer<Vec<CategoryNode>> {
    Ok(Json(web.app.query(&who, &ListCategories).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewCategory {
    parent_id: Option<Uuid>,
    changes: CategoryChanges,
}
/// Without `stores` it appears in all of them.
#[utoipa::path(post, path = "/categories", request_body = NewCategory, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_category(State(web): State<Web>, Me(who): Me, Json(b): Json<NewCategory>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &CreateCategory { parent_id: b.parent_id, changes: b.changes }).await? }))
}
#[utoipa::path(get, path = "/categories/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = Category), (status = 404, body = Problem)))]
async fn get_category(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<Category> {
    Ok(Json(web.app.query(&who, &GetCategory { id }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchCategory {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    changes: CategoryChanges,
}
#[utoipa::path(patch, path = "/categories/{id}", request_body = PatchCategory, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_category(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchCategory>) -> Done {
    web.app.execute(&who, &UpdateCategory { id, version: b.version, changes: b.changes }).await?;
    DONE
}
/// Products stay. Subcategories have to be moved or deleted first.
#[utoipa::path(delete, path = "/categories/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_category(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteCategory { id }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Move {
    /// `null` is the top level.
    parent_id: Option<Uuid>,
    /// The neighbour to stand in front of; `null` is the last place.
    before: Option<Uuid>,
}
#[utoipa::path(post, path = "/categories/{id}/move", request_body = Move, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn move_category(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<Move>) -> Done {
    web.app.execute(&who, &MoveCategory { id, parent_id: b.parent_id, before: b.before }).await?;
    DONE
}

// ---------- Brands ----------

#[utoipa::path(get, path = "/brands", responses((status = 200, body = Vec<BrandView>)))]
async fn list_brands(State(web): State<Web>, Me(who): Me) -> Answer<Vec<BrandView>> {
    Ok(Json(web.app.query(&who, &ListBrands).await?))
}
#[utoipa::path(post, path = "/brands", request_body = BrandChanges, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_brand(State(web): State<Web>, Me(who): Me, Json(changes): Json<BrandChanges>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SaveBrand { changes, ..Default::default() }).await? }))
}
#[utoipa::path(get, path = "/brands/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = Brand), (status = 404, body = Problem)))]
async fn get_brand(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<Brand> {
    Ok(Json(web.app.query(&who, &GetBrand { id }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchBrand {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    changes: BrandChanges,
}
#[utoipa::path(patch, path = "/brands/{id}", request_body = PatchBrand, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_brand(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchBrand>) -> Done {
    web.app.execute(&who, &SaveBrand { id: Some(id), version: b.version, changes: b.changes }).await?;
    DONE
}
#[utoipa::path(delete, path = "/brands/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_brand(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteBrand { id }).await?;
    DONE
}

// ---------- Options ----------

#[utoipa::path(get, path = "/options", responses((status = 200, body = Vec<OptionType>)))]
async fn list_options(State(web): State<Web>, Me(who): Me) -> Answer<Vec<OptionType>> {
    Ok(Json(web.app.query(&who, &ListOptions).await?))
}
#[utoipa::path(post, path = "/options", request_body = OptionInput, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_option(State(web): State<Web>, Me(who): Me, Json(input): Json<OptionInput>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SaveOption { id: None, input }).await? }))
}
#[utoipa::path(put, path = "/options/{id}", request_body = OptionInput, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_option(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(input): Json<OptionInput>) -> Done {
    web.app.execute(&who, &SaveOption { id: Some(id), input }).await?;
    DONE
}
#[utoipa::path(delete, path = "/options/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_option(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteOption { id }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewLabel {
    /// In the main language.
    label: String,
}
/// Adds one value without touching the others. If there is one with this name or code already, returns it.
#[utoipa::path(post, path = "/options/{id}/values", request_body = NewLabel, params(("id" = Uuid, Path)), responses((status = 200, body = OptionValue), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn add_option_value(State(web): State<Web>, Me(who): Me, Path(option): Path<Uuid>, Json(b): Json<NewLabel>) -> Answer<OptionValue> {
    Ok(Json(web.app.execute(&who, &AddOptionValue { option, label: b.label }).await?))
}

// ---------- Attributes ----------

#[utoipa::path(get, path = "/attributes", responses((status = 200, body = Vec<Attribute>)))]
async fn list_attributes(State(web): State<Web>, Me(who): Me) -> Answer<Vec<Attribute>> {
    Ok(Json(web.app.query(&who, &ListAttributes).await?))
}
#[utoipa::path(post, path = "/attributes", request_body = AttributeInput, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_attribute(State(web): State<Web>, Me(who): Me, Json(input): Json<AttributeInput>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SaveAttribute { id: None, input }).await? }))
}
#[utoipa::path(put, path = "/attributes/{id}", request_body = AttributeInput, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_attribute(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(input): Json<AttributeInput>) -> Done {
    web.app.execute(&who, &SaveAttribute { id: Some(id), input }).await?;
    DONE
}
#[utoipa::path(delete, path = "/attributes/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_attribute(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteAttribute { id }).await?;
    DONE
}
/// Adds one choice without touching the others. If there is one with this name or code already, returns it.
#[utoipa::path(post, path = "/attributes/{id}/choices", request_body = NewLabel, params(("id" = Uuid, Path)), responses((status = 200, body = AttributeChoice), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn add_attribute_choice(
    State(web): State<Web>,
    Me(who): Me,
    Path(attribute): Path<Uuid>,
    Json(b): Json<NewLabel>,
) -> Answer<AttributeChoice> {
    Ok(Json(web.app.execute(&who, &AddAttributeChoice { attribute, label: b.label }).await?))
}
