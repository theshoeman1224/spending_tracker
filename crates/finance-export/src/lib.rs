//! Sanitized reports for AI analysis.
//!
//! [`build`] turns the user's data into a Markdown report plus a transactions CSV with
//! accounts renamed by type ("Card A"), descriptions cleaned by the [`Sanitizer`] and
//! amounts kept exact. A leak scan then runs over the finished text; any finding
//! blocks the export. Building is pure: nothing is written here.

mod report;
pub mod sanitize;
pub mod scan;

use chrono::NaiveDate;
use finance_core::{Account, Id, LoanDetail, OverviewSummary, Subscription, TransactionRow};
use serde::{Deserialize, Serialize};

pub use report::account_aliases;
pub use sanitize::{Cleaned, Redaction, Sanitizer, Segment};
pub use scan::{luhn_valid, scan, Finding, FindingKind};

/// What goes into a report. `accounts` lists every account so aliases stay the same
/// whatever is selected; `selected_accounts` (empty = all) narrows the report.
#[derive(Debug, Clone)]
pub struct ExportInput {
    pub today: NaiveDate,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub accounts: Vec<Account>,
    pub selected_accounts: Vec<Id>,
    /// Oldest first.
    pub transactions: Vec<TransactionRow>,
    pub overview: OverviewSummary,
    pub subscriptions: Vec<Subscription>,
    pub loans: Vec<LoanDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOptions {
    /// Names, addresses and anything else to remove wherever it appears.
    #[serde(default)]
    pub private_terms: Vec<String>,
    /// Bank names ("Chase") next to account aliases.
    #[serde(default = "yes")]
    pub include_institutions: bool,
    /// Put the transactions CSV inside the report as well, so one paste has it all.
    #[serde(default = "yes")]
    pub embed_transactions: bool,
}

fn yes() -> bool {
    true
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            private_terms: Vec::new(),
            include_institutions: true,
            embed_transactions: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RedactionCount {
    pub kind: Redaction,
    /// Transactions with at least one redaction of this kind.
    pub transactions: usize,
}

/// One distinct description and what it became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RedactionExample {
    pub segments: Vec<Segment>,
    pub result: String,
    /// Transactions with this description.
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportBundle {
    pub report_md: String,
    pub transactions_csv: String,
    pub transaction_count: usize,
    pub account_count: usize,
    pub first_date: Option<NaiveDate>,
    pub last_date: Option<NaiveDate>,
    pub redaction_counts: Vec<RedactionCount>,
    /// Changed descriptions, most frequent first (at most [`MAX_EXAMPLES`]).
    pub examples: Vec<RedactionExample>,
    pub changed_descriptions: usize,
    /// Leak-scan results. Any finding blocks saving or copying.
    pub findings: Vec<Finding>,
}

pub const MAX_EXAMPLES: usize = 500;
pub const REPORT_FILE: &str = "report.md";
pub const CSV_FILE: &str = "transactions.csv";

pub fn build(input: &ExportInput, options: &ExportOptions) -> ExportBundle {
    let sanitizer = Sanitizer::new(&options.private_terms);
    let mut bundle = report::build(input, options, &sanitizer);
    let mut findings = scan(REPORT_FILE, &bundle.report_md, &sanitizer);
    findings.extend(scan(CSV_FILE, &bundle.transactions_csv, &sanitizer));
    bundle.findings = findings;
    bundle
}
