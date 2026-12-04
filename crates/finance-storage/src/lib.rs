//! Encrypted SQLite persistence (SQLCipher) for the spending tracker.

mod accounts;
mod db;
mod error;
mod profiles;
mod transactions;

pub use db::Database;
pub use error::{StorageError, StorageResult};
