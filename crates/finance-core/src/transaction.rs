//! Transactions, the filters used to query them, and import batches.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Id, TransactionKind};
use crate::money::Money;

/// A transaction ready to insert (from a file import or, later, a bank connector).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTransaction {
    pub posted_date: NaiveDate,
    pub amount: Money,
    pub raw_description: String,
    pub kind: TransactionKind,
    pub external_id: Option<String>,
    pub dedupe_hash: String,
    pub bank_category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionRow {
    pub id: Id,
    pub account_id: Id,
    /// Alias if set, else the account name.
    pub account_label: String,
    pub account_kind: AccountKind,
    pub posted_date: NaiveDate,
    pub amount: Money,
    /// Cleaned description when available, else the raw one.
    pub description: String,
    pub raw_description: String,
    pub kind: TransactionKind,
    pub bank_category: Option<String>,
    pub notes: Option<String>,
    pub needs_review: bool,
    pub import_batch_id: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Money into the account (amount > 0).
    Inflow,
    /// Money out of the account (amount < 0).
    Outflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionSort {
    #[default]
    DateDesc,
    DateAsc,
    AmountDesc,
    AmountAsc,
}

/// The global filter. Every field narrows the result; empty/None means "any".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionFilter {
    /// Empty = all accounts (archived ones included, so history stays complete).
    #[serde(default)]
    pub account_ids: Vec<Id>,
    #[serde(default)]
    pub from: Option<NaiveDate>,
    #[serde(default)]
    pub to: Option<NaiveDate>,
    #[serde(default)]
    pub kinds: Vec<TransactionKind>,
    #[serde(default)]
    pub direction: Option<Direction>,
    /// Bounds on the absolute amount ("over $100" regardless of sign).
    #[serde(default)]
    pub min_amount: Option<Money>,
    #[serde(default)]
    pub max_amount: Option<Money>,
    /// Case-insensitive substring of description or notes.
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub needs_review: Option<bool>,
    #[serde(default)]
    pub import_batch_id: Option<Id>,
    #[serde(default)]
    pub sort: TransactionSort,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    100
}

impl Default for TransactionFilter {
    fn default() -> Self {
        TransactionFilter {
            account_ids: Vec::new(),
            from: None,
            to: None,
            kinds: Vec::new(),
            direction: None,
            min_amount: None,
            max_amount: None,
            search: None,
            needs_review: None,
            import_batch_id: None,
            sort: TransactionSort::default(),
            limit: default_limit(),
            offset: 0,
        }
    }
}

/// One page of results plus totals over the *whole* filtered set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionPage {
    pub rows: Vec<TransactionRow>,
    pub total_count: i64,
    pub inflow: Money,
    pub outflow: Money,
    pub net: Money,
}

/// Fields the user can edit on a transaction. `None` leaves a field unchanged;
/// `Some("")` for notes clears them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionPatch {
    #[serde(default)]
    pub kind: Option<TransactionKind>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub needs_review: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportSource {
    File,
    Connector,
    Manual,
}

impl ImportSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportSource::File => "file",
            ImportSource::Connector => "connector",
            ImportSource::Manual => "manual",
        }
    }
}

/// Metadata recorded alongside an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportMeta {
    pub source: ImportSource,
    pub file_name: Option<String>,
    pub file_sha256: Option<String>,
    pub profile: Option<String>,
    /// Data rows in the file, including skipped and unreadable ones.
    pub rows_total: i64,
    /// Rows not imported because they were blank, unreadable, or had no amount.
    pub rows_skipped: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSummary {
    pub batch_id: Id,
    pub inserted: i64,
    /// Rows already present from an earlier import (not inserted again).
    pub duplicates: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportBatch {
    pub id: Id,
    pub account_id: Id,
    pub account_label: String,
    pub source: String,
    pub file_name: Option<String>,
    pub file_sha256: Option<String>,
    pub profile: Option<String>,
    pub rows_total: i64,
    pub rows_imported: i64,
    pub rows_skipped: i64,
    /// Transactions from this batch still in the database.
    pub rows_remaining: i64,
    pub first_date: Option<NaiveDate>,
    pub last_date: Option<NaiveDate>,
    pub imported_at: DateTime<Utc>,
}
