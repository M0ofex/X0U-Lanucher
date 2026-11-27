use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error, Serialize)]
#[serde(tag = "code", content = "details", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum X0uError {
    #[error("Platform operation failed: {0}")]
    Platform(String),

    #[error("Logging initialization failed: {0}")]
    Logging(String),

    #[error("Feature not yet implemented in current phase: {0}")]
    NotImplemented(String),
}

pub type X0uResult<T> = Result<T, X0uError>;
