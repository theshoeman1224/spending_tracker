//! Domain types and pure (I/O-free) logic for the spending tracker.

pub mod classify;
pub mod import;
pub mod model;
pub mod money;
pub mod transaction;

pub use classify::infer_kind;
pub use import::{AmountSpec, ColumnMapping, ImportProfile};
pub use model::{
    Account, AccountInput, AccountKind, Id, Institution, TransactionKind, UnknownVariant,
    ValidationError,
};
pub use money::{Money, MoneyParseError};
pub use transaction::{
    Direction, ImportBatch, ImportMeta, ImportSource, ImportSummary, NewTransaction,
    TransactionFilter, TransactionPage, TransactionPatch, TransactionRow, TransactionSort,
};
