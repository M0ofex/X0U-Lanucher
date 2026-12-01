use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error, Serialize)]
#[serde(tag = "code", content = "details", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum X0uError {
    #[error("Platform operation failed: {0}")]
    Platform(String),

    #[error("Logging initialization failed: {0}")]
    Logging(String),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("Network request failed: {0}")]
    Network(String),

    #[error("Integrity verification failed: {0}")]
    Integrity(String),

    #[error("Java runtime error: {0}")]
    Java(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Credential store error: {0}")]
    CredentialStore(String),

    #[error("Authentication error: {0}")]
    Auth(String),

    #[error("Feature not yet implemented in current phase: {0}")]
    NotImplemented(String),
}

pub type X0uResult<T> = Result<T, X0uError>;
