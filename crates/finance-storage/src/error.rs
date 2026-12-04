use finance_core::{UnknownVariant, ValidationError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("the database key is wrong, or the file is not a finance database")]
    WrongKey,
    #[error("{entity} {id} not found")]
    NotFound { entity: &'static str, id: i64 },
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error("{0}")]
    Invalid(String),
    #[error("stored data is invalid: {0}")]
    Corrupt(#[from] UnknownVariant),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
}

pub type StorageResult<T> = Result<T, StorageError>;
