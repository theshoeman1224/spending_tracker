//! Encrypted SQLite persistence (SQLCipher) for the spending tracker.

mod accounts;
mod analytics;
mod categories;
mod db;
mod error;
mod loans;
mod profiles;
mod settings;
mod subscriptions;
mod transactions;
mod transfers;

pub use categories::{ApplyStats, RuleScope};
pub use db::Database;
pub use error::{StorageError, StorageResult};
pub use transfers::TRANSFER_WINDOW_DAYS;
