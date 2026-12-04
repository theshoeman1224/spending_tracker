//! Domain types and pure (I/O-free) logic for the spending tracker.

pub mod model;
pub mod money;

pub use model::{
    Account, AccountInput, AccountKind, Id, Institution, TransactionKind, UnknownVariant,
    ValidationError,
};
pub use money::{Money, MoneyParseError};
