//! Orders, how a store sells, and the mail.

use super::{Answer, At, DONE, Done};
use crate::error::{Json, Path, Query};
use crate::letters::Post;
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::mail::{GetMail, MailInput, MailView, SaveMail};
use rc_app::order::payment::{CaptureOrder, Choice, RefundOrder, SettleOperation};
use rc_app::order::{AddNote, CancelOrder, GetOrder, ListOrders, OrderFilter, OrderPage, OrderView, PayOrder, ShipOrder};
use rc_app::selling::{GetSelling, ListShippingNames, SaveSelling, Selling, SellingInput, ShippingName};
use rc_app::{Permission, Scope};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_orders))
        .routes(routes!(get_order))
        .routes(routes!(pay_order))
        .routes(routes!(ship_order))
        .routes(routes!(cancel_order))
        .routes(routes!(refund_order))
        .routes(routes!(settle_operation))
        .routes(routes!(capture_order))
        .routes(routes!(check_payment))
        .routes(routes!(list_payment_providers))
        .routes(routes!(add_order_note))
        .routes(routes!(get_selling, save_selling))
        .routes(routes!(list_shipping_methods))
        .routes(routes!(get_mail, save_mail))
        .routes(routes!(test_mail))
}

// ---------- Orders ----------

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct OrderQuery {
    /// A number, a name, an address of mail, digits of a phone.
    q: Option<String>,
    #[param(inline)]
    only: Option<OrderFilter>,
    store: Option<Uuid>,
    page: Option<i64>,
    limit: Option<i64>,
}
/// The latest go first.
#[utoipa::path(get, path = "/orders", params(OrderQuery), responses((status = 200, body = OrderPage)))]
async fn list_orders(State(web): State<Web>, Me(who): Me, Query(q): Query<OrderQuery>) -> Answer<OrderPage> {
    let list = ListOrders {
        q: q.q.unwrap_or_default(),
        only: q.only.unwrap_or_default(),
        store: q.store,
        page: q.page.unwrap_or(1),
        limit: q.limit.unwrap_or(50),
    };
    Ok(Json(web.app.query(&who, &list).await?))
}
#[utoipa::path(get, path = "/orders/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = OrderView), (status = 404, body = Problem)))]
async fn get_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<OrderView> {
    Ok(Json(web.app.query(&who, &GetOrder { id }).await?))
}
/// The money has come: a courier has brought it, or it is on the bank account.
#[utoipa::path(post, path = "/orders/{id}/pay", request_body = PayOrder, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn pay_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PayOrder>) -> Done {
    web.app.execute(&who, &PayOrder { id, ..b }).await?;
    DONE
}
/// Writes down a parcel and takes its goods off the stock. Without `lines` it is everything that is left.
#[utoipa::path(post, path = "/orders/{id}/ship", request_body = ShipOrder, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn ship_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<ShipOrder>) -> Done {
    web.app.execute(&who, &ShipOrder { id, ..b }).await?;
    DONE
}
/// Gives money back: through the provider that has taken it, or by hand if that was cash or a bank account. A provider is
/// asked in the background, and the operation stays `pending` until it has answered.
#[utoipa::path(post, path = "/orders/{id}/refund", request_body = RefundOrder, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn refund_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<RefundOrder>) -> Done {
    web.app.execute(&who, &RefundOrder { id, ..b }).await?;
    DONE
}
/// For what a provider has not said anything clear about, a refund or taking the money: somebody has looked there and knows.
#[utoipa::path(post, path = "/orders/{id}/settle-operation", request_body = SettleOperation, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn settle_operation(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<SettleOperation>) -> Done {
    web.app.execute(&who, &SettleOperation { id, ..b }).await?;
    DONE
}
/// Takes the money that is held at the bank of the customer.
#[utoipa::path(post, path = "/orders/{id}/capture", request_body = CaptureOrder, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn capture_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<CaptureOrder>) -> Done {
    web.app.execute(&who, &CaptureOrder { id, ..b }).await?;
    DONE
}
/// Asks the provider now what has become of the payments of this order.
#[utoipa::path(post, path = "/orders/{id}/check-payment", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn check_payment(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.till.look_now(&who, id).await?;
    DONE
}
/// Who can take money in this store, and what keeps the others from it.
#[utoipa::path(get, path = "/stores/{id}/payment-providers", params(("id" = Uuid, Path)), responses((status = 200, body = Vec<Choice>), (status = 404, body = Problem)))]
async fn list_payment_providers(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>) -> Answer<Vec<Choice>> {
    Ok(Json(web.till.choices(&who, store).await?))
}
/// Only while nothing has been sent. Its goods can be sold to others again.
#[utoipa::path(post, path = "/orders/{id}/cancel", request_body = CancelOrder, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn cancel_order(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<CancelOrder>) -> Done {
    web.app.execute(&who, &CancelOrder { id, ..b }).await?;
    DONE
}
#[utoipa::path(post, path = "/orders/{id}/notes", request_body = AddNote, params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn add_order_note(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<AddNote>) -> Done {
    web.app.execute(&who, &AddNote { id, ..b }).await?;
    DONE
}

// ---------- How a store sells ----------

#[utoipa::path(get, path = "/stores/{id}/selling", params(("id" = Uuid, Path)), responses((status = 200, body = Selling), (status = 404, body = Problem)))]
async fn get_selling(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>) -> Answer<Selling> {
    Ok(Json(web.app.query(&who, &GetSelling { store }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutSelling {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    selling: SellingInput,
}
/// Replaces everything: ways of delivery, ways to pay and charges that are not here are deleted.
#[utoipa::path(put, path = "/stores/{id}/selling", request_body = PutSelling, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn save_selling(State(web): State<Web>, Me(who): Me, Path(store): Path<Uuid>, Json(b): Json<PutSelling>) -> Done {
    web.app.execute(&who, &SaveSelling { store, version: b.version, input: b.selling }).await?;
    DONE
}
/// Names only, for promotions that are for some of them.
#[utoipa::path(get, path = "/shipping-methods", responses((status = 200, body = Vec<ShippingName>)))]
async fn list_shipping_methods(State(web): State<Web>, Me(who): Me) -> Answer<Vec<ShippingName>> {
    Ok(Json(web.app.query(&who, &ListShippingNames).await?))
}

// ---------- Mail ----------

#[utoipa::path(get, path = "/mail", params(At), responses((status = 200, body = MailView)))]
async fn get_mail(State(web): State<Web>, Me(who): Me, Query(q): Query<At>) -> Answer<MailView> {
    Ok(Json(web.app.query(&who, &GetMail { store: q.store }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PutMail {
    version: Option<i64>,
    mail: MailInput,
    /// Without it the one that is there stays. An empty one is forgotten.
    password: Option<String>,
}
#[utoipa::path(put, path = "/mail", request_body = PutMail, params(At), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn save_mail(State(web): State<Web>, Me(who): Me, Query(q): Query<At>, Json(b): Json<PutMail>) -> Done {
    web.app.execute(&who, &SaveMail { store: q.store, input: b.mail, password: b.password, version: b.version }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct TestMail {
    /// Whose letter it is.
    store: Uuid,
    /// Try the settings that are common for all stores, and not those of this one.
    #[serde(default)]
    common: bool,
    to: String,
}
#[derive(Serialize, ToSchema)]
struct TestedMail {
    /// What the mail server has answered, if it did not take the letter.
    trouble: Option<String>,
}
/// Sends a letter at once, with what has been saved.
#[utoipa::path(post, path = "/mail/test", request_body = TestMail, responses((status = 200, body = TestedMail), (status = 409, body = Problem)))]
async fn test_mail(State(web): State<Web>, Me(who): Me, Json(b): Json<TestMail>) -> Answer<TestedMail> {
    let scope = if b.common { Scope::All } else { Scope::Store(b.store) };
    web.app.authorize(&who, Permission::SecretWrite, scope, false).await?;
    let post = Post { themes: web.themes.clone(), public_url: web.config.public_url.clone() };
    Ok(Json(TestedMail { trouble: post.test(&web.app, b.store, b.common, b.to.trim()).await?.err() }))
}
