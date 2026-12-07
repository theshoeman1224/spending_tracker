//! Data types describing how a statement file maps onto transactions. Parsing lives in
//! `finance-importers`; these are here so storage and the UI can share them.

use serde::{Deserialize, Serialize};

/// Which columns (by header name) hold which fields. Header names are matched
/// case-insensitively. Files without a header row get synthetic names "Column 1", ….
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMapping {
    pub date: String,
    pub description: String,
    pub amount: AmountSpec,
    #[serde(default)]
    pub external_id: Option<String>,
    /// The bank's own category column, kept as a hint for categorization.
    #[serde(default)]
    pub category: Option<String>,
    /// chrono format string; `None` = detect from the data.
    #[serde(default)]
    pub date_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AmountSpec {
    /// One signed amount column. `negate` flips it for banks that show purchases as
    /// positive numbers (Amex, Discover, Apple Card …), so money out ends up negative.
    Single {
        column: String,
        #[serde(default)]
        negate: bool,
    },
    /// Separate money-out / money-in columns (Capital One, Citi …).
    DebitCredit { debit: String, credit: String },
    /// An amount whose direction comes from another column ("Debit" / "Credit"), as in
    /// Capital One 360 exports. The amount's own sign is ignored, so this reads the
    /// same whether the bank prints magnitudes or signed numbers.
    Directed {
        column: String,
        direction: String,
        /// Direction values meaning money in / money out, compared case-insensitively.
        inflow: Vec<String>,
        outflow: Vec<String>,
    },
}

impl AmountSpec {
    pub fn columns(&self) -> Vec<&str> {
        match self {
            AmountSpec::Single { column, .. } => vec![column],
            AmountSpec::DebitCredit { debit, credit } => vec![debit, credit],
            AmountSpec::Directed {
                column, direction, ..
            } => vec![column, direction],
        }
    }
}

/// A known file layout. Built-in profiles ship with the app; saving a mapping in the
/// import wizard creates a user profile, which wins over a built-in on ties.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportProfile {
    /// `builtin:<slug>` or `user:<db id>`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub institution: Option<String>,
    /// Header names that must all be present for this profile to match.
    pub signature: Vec<String>,
    pub mapping: ColumnMapping,
}

impl ImportProfile {
    pub fn is_user(&self) -> bool {
        self.id.starts_with("user:")
    }
}
