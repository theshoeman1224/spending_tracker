//! Domain types and pure (I/O-free) logic for the spending tracker.

pub mod category;
pub mod classify;
pub mod import;
pub mod loan;
pub mod merchant;
pub mod model;
pub mod money;
pub mod subscription;
pub mod transaction;

pub use category::{
    Categorization, Categorizer, Category, CategoryInput, CategorySource, MatchMode, Rule,
    RuleError, RuleInput, Tag, TxContext,
};
pub use classify::infer_kind;
pub use import::{AmountSpec, ColumnMapping, ImportProfile};
pub use loan::{
    AppliedPayment, Loan, LoanDetail, LoanError, LoanInput, LoanPayment, LoanProgress, LoanTerms,
    Projection, ScheduleRow, WhatIf,
};
pub use model::{
    Account, AccountInput, AccountKind, Id, Institution, TransactionKind, UnknownVariant,
    ValidationError,
};
pub use money::{Money, MoneyParseError};
pub use subscription::{
    Cadence, DetectStats, PriceChange, SeriesStats, Subscription, SubscriptionStatus,
};
pub use transaction::{
    BalancePoint, CategoryTotal, Direction, ImportBatch, ImportMeta, ImportSource, ImportSummary,
    MerchantTotal, MonthlyFlow, NewTransaction, OverviewSummary, TransactionFilter,
    TransactionPage, TransactionPatch, TransactionRow, TransactionSort,
};
