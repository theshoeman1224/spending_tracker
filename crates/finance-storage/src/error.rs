//! Storage errors. Each says what went wrong; `Invalid` also carries how to fix it,
//! because the app shows both to the user (see docs/errors.md).

use finance_core::{LoanError, RuleError, UnknownVariant, ValidationError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("the database key is wrong, or the file is not a finance database")]
    WrongKey,
    #[error("{entity} {id} not found")]
    NotFound { entity: &'static str, id: i64 },
    #[error(transparent)]
    Validation(#[from] ValidationError),
    /// Something the user entered or chose can't be accepted. `message` says what is
    /// wrong, `fix` what to change (when the message alone doesn't make it obvious).
    #[error("{message}")]
    Invalid {
        message: String,
        fix: Option<String>,
    },
    /// Stored data breaks an assumption the code relies on: a bug, not user error.
    #[error("internal error: {0}")]
    Bug(String),
    #[error("stored data is invalid: {0}")]
    Corrupt(#[from] UnknownVariant),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
}

impl StorageError {
    pub fn invalid(message: impl Into<String>) -> Self {
        StorageError::Invalid {
            message: message.into(),
            fix: None,
        }
    }

    pub fn invalid_fix(message: impl Into<String>, fix: impl Into<String>) -> Self {
        StorageError::Invalid {
            message: message.into(),
            fix: Some(fix.into()),
        }
    }
}

impl From<LoanError> for StorageError {
    fn from(e: LoanError) -> Self {
        let fix = match e {
            LoanError::Principal => "Enter the amount you borrowed, from your loan paperwork.",
            LoanError::Rate => "Enter the APR as a percentage, for example 6.5.",
            LoanError::Term => "Enter the term in months, for example 360 for 30 years.",
            LoanError::Negative => "Enter zero or a positive amount.",
            LoanError::PaymentTooSmall { .. } => {
                "Check the monthly payment against your loan paperwork, or leave it blank to \
                 use the standard payment for these terms."
            }
        };
        StorageError::invalid_fix(e.to_string(), fix)
    }
}

impl From<RuleError> for StorageError {
    fn from(e: RuleError) -> Self {
        let fix = match e {
            RuleError::EmptyMatch => "Enter the text that transaction descriptions should match.",
            RuleError::BadRegex(_) => {
                "Correct the pattern, or change “Match” to “contains” to match plain text."
            }
            RuleError::NoAction => {
                "Choose at least one thing for the rule to set: a category, type, merchant \
                 name or tag."
            }
        };
        StorageError::invalid_fix(e.to_string(), fix)
    }
}

pub type StorageResult<T> = Result<T, StorageError>;
