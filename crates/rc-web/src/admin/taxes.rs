//! Tax rates and classes, and whether prices are written with the tax inside.

use super::{Answer, Created, DONE, Done};
use crate::error::{Json, Path};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::tax::*;
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(get_taxes))
        .routes(routes!(set_prices))
        .routes(routes!(create_rate))
        .routes(routes!(update_rate, delete_rate))
        .routes(routes!(create_class))
        .routes(routes!(update_class, delete_class))
}

#[utoipa::path(get, path = "/taxes", responses((status = 200, body = Taxes)))]
async fn get_taxes(State(web): State<Web>, Me(who): Me) -> Answer<Taxes> {
    Ok(Json(web.app.query(&who, &GetTaxes).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PricesTax {
    currency: String,
    include_tax: bool,
}
/// Says how prices in this currency are written in the catalogue. Amounts themselves do not change.
#[utoipa::path(put, path = "/taxes/prices", request_body = PricesTax, responses((status = 204), (status = 422, body = Problem)))]
async fn set_prices(State(web): State<Web>, Me(who): Me, Json(b): Json<PricesTax>) -> Done {
    web.app.execute(&who, &SetPricesIncludeTax { currency: b.currency, include: b.include_tax }).await?;
    DONE
}

/// Rates of one country add up if a class belongs to several of them.
#[utoipa::path(post, path = "/taxes/rates", request_body = TaxRateInput, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_rate(State(web): State<Web>, Me(who): Me, Json(input): Json<TaxRateInput>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SaveTaxRate { id: None, input }).await? }))
}
#[utoipa::path(put, path = "/taxes/rates/{id}", request_body = TaxRateInput, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn update_rate(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(input): Json<TaxRateInput>) -> Done {
    web.app.execute(&who, &SaveTaxRate { id: Some(id), input }).await?;
    DONE
}
#[utoipa::path(delete, path = "/taxes/rates/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn delete_rate(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteTaxRate { id }).await?;
    DONE
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct TaxClassInput {
    name: String,
}
#[utoipa::path(post, path = "/taxes/classes", request_body = TaxClassInput, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_class(State(web): State<Web>, Me(who): Me, Json(b): Json<TaxClassInput>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &SaveTaxClass { id: None, name: b.name }).await? }))
}
#[utoipa::path(put, path = "/taxes/classes/{id}", request_body = TaxClassInput, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn update_class(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<TaxClassInput>) -> Done {
    web.app.execute(&who, &SaveTaxClass { id: Some(id), name: b.name }).await?;
    DONE
}
/// The standard class stays: new products get it.
#[utoipa::path(delete, path = "/taxes/classes/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_class(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteTaxClass { id }).await?;
    DONE
}
