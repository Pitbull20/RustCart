//! Errors as RFC 9457 `application/problem+json`.

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rc_app::AppError;
use serde::Serialize;

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Problem {
    pub status: u16,
    /// Stable; clients translate it.
    pub code: String,
    /// In English, for developers.
    pub detail: String,
    /// Which field is wrong, if it is about one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip)]
    retry_after: Option<i64>,
}
impl Problem {
    fn new(status: StatusCode, code: &str, detail: impl Into<String>) -> Self {
        Problem { status: status.as_u16(), code: code.into(), detail: detail.into(), field: None, retry_after: None }
    }
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "there is nothing here")
    }
    pub fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "something went wrong, the details are in the server log")
    }
    pub fn forbidden(code: &str, detail: &str) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, detail)
    }
}
impl From<AppError> for Problem {
    fn from(e: AppError) -> Self {
        use StatusCode as S;
        let status = match &e {
            AppError::Invalid { .. } => S::UNPROCESSABLE_ENTITY,
            AppError::NotFound(_) => S::NOT_FOUND,
            AppError::Conflict { .. } => S::CONFLICT,
            AppError::Unauthenticated => S::UNAUTHORIZED,
            AppError::Denied(_) | AppError::MfaSetupRequired | AppError::ConfirmRequired => S::FORBIDDEN,
            AppError::TooMany { .. } => S::TOO_MANY_REQUESTS,
            AppError::Unavailable(_) => S::SERVICE_UNAVAILABLE,
            AppError::Internal(e) => {
                tracing::error!(error = %e, "internal error");
                return Self::internal();
            }
        };
        let mut p = Self::new(status, e.code(), e.to_string());
        match e {
            AppError::Invalid { field, .. } => p.field = field,
            AppError::TooMany { retry_after } => p.retry_after = Some(retry_after),
            _ => {}
        }
        p
    }
}
impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut r = (status, axum::Json(&self)).into_response();
        r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/problem+json"));
        if let Some(s) = self.retry_after {
            r.headers_mut().insert(header::RETRY_AFTER, s.into());
        }
        r
    }
}

/// `Json`, `Query` and `Path` that report mistakes in our format. Unknown fields are mistakes too:
/// input types carry `deny_unknown_fields`.
#[derive(axum::extract::FromRequest)]
#[from_request(via(axum::Json), rejection(Problem))]
pub struct Json<T>(pub T);
#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(Problem))]
pub struct Query<T>(pub T);
#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(Problem))]
pub struct Path<T>(pub T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        axum::Json(self.0).into_response()
    }
}
impl From<JsonRejection> for Problem {
    fn from(e: JsonRejection) -> Self {
        Self::new(e.status(), "bad_request", e.body_text())
    }
}
impl From<QueryRejection> for Problem {
    fn from(e: QueryRejection) -> Self {
        Self::new(e.status(), "bad_request", e.body_text())
    }
}
impl From<PathRejection> for Problem {
    fn from(_: PathRejection) -> Self {
        Self::not_found()
    }
}
