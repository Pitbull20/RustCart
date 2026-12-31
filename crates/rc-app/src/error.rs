use crate::access::Permission;

pub type Result<T, E = AppError> = std::result::Result<T, E>;

/// What went wrong, from the caller's point of view. `code` is stable and translated by clients;
/// `detail` is an English explanation for developers and logs.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{detail}")]
    Invalid { code: &'static str, field: Option<String>, detail: String },
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{detail}")]
    Conflict { code: &'static str, detail: String },
    #[error("sign in first")]
    Unauthenticated,
    #[error("missing permission {}", .0.key())]
    Denied(Permission),
    #[error("this account must turn on two-factor authentication first")]
    MfaSetupRequired,
    #[error("enter the password again to do this")]
    ConfirmRequired,
    #[error("too many attempts, retry in {retry_after} s")]
    TooMany { retry_after: i64 },
    /// Something outside of us is down; retrying later makes sense.
    #[error("{0}")]
    Unavailable(String),
    #[error("internal error: {0}")]
    Internal(Box<dyn std::error::Error + Send + Sync>),
}

impl AppError {
    pub fn invalid(code: &'static str, field: impl Into<Option<&'static str>>, detail: impl Into<String>) -> Self {
        AppError::Invalid { code, field: field.into().map(Into::into), detail: detail.into() }
    }
    pub fn conflict(code: &'static str, detail: impl Into<String>) -> Self {
        AppError::Conflict { code, detail: detail.into() }
    }
    pub fn internal(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        AppError::Internal(e.into())
    }

    pub fn code(&self) -> &'static str {
        match self {
            AppError::Invalid { code, .. } | AppError::Conflict { code, .. } => code,
            AppError::NotFound(_) => "not_found",
            AppError::Unauthenticated => "unauthenticated",
            AppError::Denied(_) => "denied",
            AppError::MfaSetupRequired => "mfa_setup_required",
            AppError::ConfirmRequired => "confirm_required",
            AppError::TooMany { .. } => "too_many_attempts",
            AppError::Unavailable(_) => "unavailable",
            AppError::Internal(_) => "internal",
        }
    }

    /// The cause is in what has been given, not in the shop: the next item may well succeed. Values that only the
    /// database knows to be impossible count too, or one cell would stop a whole import.
    pub(crate) fn is_about_data(&self) -> bool {
        match self {
            AppError::Invalid { .. } | AppError::Conflict { .. } | AppError::NotFound(_) | AppError::Denied(_) => true,
            AppError::Internal(e) => e
                .downcast_ref::<sqlx::Error>()
                .and_then(|e| e.as_database_error()?.code())
                .is_some_and(|c| c.starts_with("22") || c.starts_with("23")),
            _ => false,
        }
    }

    /// Serialization failure or deadlock: the database asks to run the transaction again.
    pub(crate) fn is_retryable(&self) -> bool {
        matches!(self, AppError::Internal(e) if e.downcast_ref::<sqlx::Error>().is_some_and(retryable))
    }
}

fn retryable(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(|d| d.code()).is_some_and(|c| c == "40001" || c == "40P01")
}

/// Name of the violated constraint, if that is what the error is about.
pub fn violated(e: &sqlx::Error) -> Option<&str> {
    e.as_database_error()?.constraint()
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(Box::new(e))
    }
}
impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Internal(Box::new(e))
    }
}
impl From<rc_infra::keyring::KeyError> for AppError {
    fn from(e: rc_infra::keyring::KeyError) -> Self {
        AppError::Internal(Box::new(e))
    }
}
impl From<rc_infra::files::FileError> for AppError {
    fn from(e: rc_infra::files::FileError) -> Self {
        match e {
            rc_infra::files::FileError::NotFound => AppError::NotFound("file"),
            e => AppError::Unavailable(e.to_string()),
        }
    }
}
