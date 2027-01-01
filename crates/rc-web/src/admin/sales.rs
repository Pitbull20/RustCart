//! How much there is and what is cheaper: stock and promotions.

use super::{Answer, Created, DONE, Done};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::inventory::{ListMovements, ListStock, SetStock, StockChange, StockFilter, StockLevel, StockMovement, StockPage};
use rc_app::promotion::{
    CodeRow, DeletePromotion, GetPromotion, ListCodes, ListPromotions, MakeCodes, Promotion, PromotionInput, PromotionRow, SavePromotion,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_stock))
        .routes(routes!(set_stock))
        .routes(routes!(list_movements))
        .routes(routes!(list_promotions, create_promotion))
        .routes(routes!(get_promotion, update_promotion, delete_promotion))
        .routes(routes!(list_codes, make_codes))
}

// ---------- Stock ----------

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct StockQuery {
    /// Words of a name in any language, a SKU, a barcode.
    q: Option<String>,
    #[param(inline)]
    only: Option<StockFilter>,
    product: Option<Uuid>,
    page: Option<i64>,
    limit: Option<i64>,
}
#[utoipa::path(get, path = "/stock", params(StockQuery), responses((status = 200, body = StockPage)))]
async fn list_stock(State(web): State<Web>, Me(who): Me, Query(q): Query<StockQuery>) -> Answer<StockPage> {
    let (q, only, product) = (q.q.unwrap_or_default(), q.only.unwrap_or_default(), (q.product, q.page, q.limit));
    let (product, page, limit) = (product.0, product.1.unwrap_or(1), product.2.unwrap_or(50));
    Ok(Json(web.app.query(&who, &ListStock { q, only, product, page, limit }).await?))
}
/// Writes how many there are. Every change is kept in the journal.
#[utoipa::path(put, path = "/variants/{id}/stock", request_body = StockChange, params(("id" = Uuid, Path)), responses((status = 200, body = StockLevel), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn set_stock(State(web): State<Web>, Me(who): Me, Path(variant): Path<Uuid>, Json(change): Json<StockChange>) -> Answer<StockLevel> {
    Ok(Json(web.app.execute(&who, &SetStock { variant, change }).await?))
}
#[utoipa::path(get, path = "/variants/{id}/stock/movements", params(("id" = Uuid, Path)), responses((status = 200, body = Vec<StockMovement>)))]
async fn list_movements(State(web): State<Web>, Me(who): Me, Path(variant): Path<Uuid>) -> Answer<Vec<StockMovement>> {
    Ok(Json(web.app.query(&who, &ListMovements { variant }).await?))
}

// ---------- Promotions ----------

#[utoipa::path(get, path = "/promotions", responses((status = 200, body = Vec<PromotionRow>)))]
async fn list_promotions(State(web): State<Web>, Me(who): Me) -> Answer<Vec<PromotionRow>> {
    Ok(Json(web.app.query(&who, &ListPromotions).await?))
}
#[utoipa::path(post, path = "/promotions", request_body = PromotionInput, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_promotion(State(web): State<Web>, Me(who): Me, Json(input): Json<PromotionInput>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SavePromotion { id: None, version: None, input }).await? }))
}
#[utoipa::path(get, path = "/promotions/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = Promotion), (status = 404, body = Problem)))]
async fn get_promotion(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<Promotion> {
    Ok(Json(web.app.query(&who, &GetPromotion { id }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutPromotion {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    promotion: PromotionInput,
}
/// Replaces everything in it.
#[utoipa::path(put, path = "/promotions/{id}", request_body = PutPromotion, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_promotion(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PutPromotion>) -> Done {
    web.app.execute(&who, &SavePromotion { id: Some(id), version: b.version, input: b.promotion }).await?;
    DONE
}
/// Only one that no order has. Others go to the archive.
#[utoipa::path(delete, path = "/promotions/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_promotion(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeletePromotion { id }).await?;
    DONE
}
#[utoipa::path(get, path = "/promotions/{id}/codes", params(("id" = Uuid, Path)), responses((status = 200, body = Vec<CodeRow>)))]
async fn list_codes(State(web): State<Web>, Me(who): Me, Path(promotion): Path<Uuid>) -> Answer<Vec<CodeRow>> {
    Ok(Json(web.app.query(&who, &ListCodes { promotion }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewCodes {
    /// Up to 10000 at once.
    count: u32,
    #[serde(default)]
    prefix: String,
}
/// Makes many codes, each for one order.
#[utoipa::path(post, path = "/promotions/{id}/codes", request_body = NewCodes, params(("id" = Uuid, Path)), responses((status = 200, body = Vec<String>), (status = 422, body = Problem)))]
async fn make_codes(State(web): State<Web>, Me(who): Me, Path(promotion): Path<Uuid>, Json(b): Json<NewCodes>) -> Answer<Vec<String>> {
    Ok(Json(web.app.execute(&who, &MakeCodes { promotion, count: b.count, prefix: b.prefix }).await?))
}
