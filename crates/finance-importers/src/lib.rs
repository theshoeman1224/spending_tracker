//! Statement file parsing: CSV/TSV/Excel bytes → normalized transactions.
//!
//! The pipeline is stateless: the UI previews with [`parse`], adjusts the mapping if
//! needed, then sends the same bytes + mapping back to commit. Nothing about a file is
//! kept between calls.

mod detect;
mod profiles;
mod table;

use std::collections::HashMap;

use chrono::NaiveDate;
use finance_core::{
    infer_kind, AccountKind, AmountSpec, ColumnMapping, ImportProfile, Money, NewTransaction,
    TransactionKind,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

pub use detect::DATE_FORMATS;
pub use profiles::{builtin_profiles, guess_mapping, match_profile};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("the file is empty")]
    Empty,
    #[error("unsupported file: {0}")]
    Unsupported(String),
    #[error("could not read the file: {0}")]
    Malformed(String),
    #[error("no transaction table found: no row has both a date and an amount")]
    NoTable,
    #[error("column {0:?} is not in this file")]
    MissingColumn(String),
    #[error("could not recognize the dates in column {0:?}; pick the date format manually")]
    UnknownDateFormat(String),
}

pub struct ParseRequest<'a> {
    pub file_name: &'a str,
    pub bytes: &'a [u8],
    pub account_kind: AccountKind,
    pub user_profiles: &'a [ImportProfile],
    /// Use this mapping instead of profile matching / guessing.
    pub mapping: Option<ColumnMapping>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingSource {
    Profile,
    Guessed,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParsedRow {
    /// 1-based line/row number in the file, for pointing users at problems.
    pub line: usize,
    pub posted_date: NaiveDate,
    pub amount: Money,
    pub description: String,
    pub external_id: Option<String>,
    pub bank_category: Option<String>,
    pub kind: TransactionKind,
    pub dedupe_hash: String,
}

impl ParsedRow {
    pub fn to_new_transaction(&self) -> NewTransaction {
        NewTransaction {
            posted_date: self.posted_date,
            amount: self.amount,
            raw_description: self.description.clone(),
            kind: self.kind,
            external_id: self.external_id.clone(),
            dedupe_hash: self.dedupe_hash.clone(),
            bank_category: self.bank_category.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowIssue {
    pub line: usize,
    pub message: String,
    /// The row's cells, joined, so the user can recognize it.
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParsedFile {
    pub file_sha256: String,
    pub headers: Vec<String>,
    pub has_header: bool,
    /// First few raw data rows, for the column-mapping UI.
    pub sample_rows: Vec<Vec<String>>,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub mapping_source: MappingSource,
    /// `None` when no mapping could be guessed; the user must map columns.
    pub mapping: Option<ColumnMapping>,
    pub date_format: Option<String>,
    /// Data rows in the file (after the header), excluding fully blank lines.
    pub data_rows: usize,
    pub rows: Vec<ParsedRow>,
    pub skipped: Vec<RowIssue>,
    pub errors: Vec<RowIssue>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn parse(req: ParseRequest<'_>) -> Result<ParsedFile, ImportError> {
    let grid = table::read_grid(req.file_name, req.bytes)?;
    let layout = detect::find_table(&grid).ok_or(ImportError::NoTable)?;

    let width = grid[layout.data_start..]
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    let (headers, has_header) = match layout.header_row {
        Some(h) => {
            let mut headers = grid[h].clone();
            // Name blank or extra header cells so every column is addressable.
            headers.resize(width.max(headers.len()), String::new());
            for (i, name) in headers.iter_mut().enumerate() {
                if name.is_empty() {
                    *name = format!("Column {}", i + 1);
                }
            }
            (headers, true)
        }
        None => ((1..=width).map(|i| format!("Column {i}")).collect(), false),
    };

    // (line number, cells) for each non-blank data row.
    let data: Vec<(usize, Vec<String>)> = grid
        .into_iter()
        .enumerate()
        .skip(layout.data_start)
        .filter(|(_, row)| row.iter().any(|c| !c.is_empty()))
        .map(|(i, row)| (i + 1, row))
        .collect();
    let cells: Vec<Vec<String>> = data.iter().map(|(_, r)| r.clone()).collect();

    let (mapping, source, profile) = match req.mapping {
        Some(m) => (Some(m), MappingSource::Manual, None),
        None => match match_profile(&headers, req.user_profiles) {
            Some(p) => (Some(p.mapping.clone()), MappingSource::Profile, Some(p)),
            None => (
                guess_mapping(&headers, &cells, req.account_kind),
                MappingSource::Guessed,
                None,
            ),
        },
    };

    let mut parsed = ParsedFile {
        file_sha256: sha256_hex(req.bytes),
        sample_rows: cells.iter().take(5).cloned().collect(),
        headers,
        has_header,
        profile_id: profile.map(|p| p.id.clone()),
        profile_name: profile.map(|p| p.name.clone()),
        mapping_source: source,
        mapping: None,
        date_format: None,
        data_rows: data.len(),
        rows: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
    };
    let Some(mapping) = mapping else {
        return Ok(parsed);
    };

    apply_mapping(&mut parsed, &mapping, &data, req.account_kind)?;
    parsed.mapping = Some(mapping);
    Ok(parsed)
}

fn column(headers: &[String], name: &str) -> Result<usize, ImportError> {
    profiles::find_column(headers, name).ok_or_else(|| ImportError::MissingColumn(name.into()))
}

enum Amount {
    Single { col: usize, negate: bool },
    DebitCredit { debit: usize, credit: usize },
}

fn apply_mapping(
    out: &mut ParsedFile,
    mapping: &ColumnMapping,
    data: &[(usize, Vec<String>)],
    account: AccountKind,
) -> Result<(), ImportError> {
    let headers = &out.headers;
    let date_col = column(headers, &mapping.date)?;
    let desc_col = column(headers, &mapping.description)?;
    let ext_col = mapping
        .external_id
        .as_deref()
        .map(|c| column(headers, c))
        .transpose()?;
    let cat_col = mapping
        .category
        .as_deref()
        .map(|c| column(headers, c))
        .transpose()?;
    let amount = match &mapping.amount {
        AmountSpec::Single { column: c, negate } => Amount::Single {
            col: column(headers, c)?,
            negate: *negate,
        },
        AmountSpec::DebitCredit { debit, credit } => Amount::DebitCredit {
            debit: column(headers, debit)?,
            credit: column(headers, credit)?,
        },
    };

    let date_format = match &mapping.date_format {
        Some(f) => f.clone(),
        None => detect::detect_date_format(data.iter().map(|(_, r)| cell(r, date_col)))
            .ok_or_else(|| ImportError::UnknownDateFormat(mapping.date.clone()))?
            .to_string(),
    };

    for (line, row) in data {
        let issue = |message: String| RowIssue {
            line: *line,
            message,
            text: row_text(row),
        };

        let date_text = cell(row, date_col);
        if date_text.is_empty() {
            out.skipped.push(issue("no date".into()));
            continue;
        }
        let Some(date) = detect::parse_date(date_text, &date_format) else {
            out.errors
                .push(issue(format!("unreadable date {date_text:?}")));
            continue;
        };

        let amount = match amount {
            Amount::Single { col, negate } => {
                let text = cell(row, col);
                if text.is_empty() {
                    out.skipped.push(issue("no amount".into()));
                    continue;
                }
                match parse_amount(text) {
                    Ok(m) if negate => -m,
                    Ok(m) => m,
                    Err(e) => {
                        out.errors.push(issue(e));
                        continue;
                    }
                }
            }
            Amount::DebitCredit { debit, credit } => {
                let (d, c) = (cell(row, debit), cell(row, credit));
                if d.is_empty() && c.is_empty() {
                    out.skipped.push(issue("no amount".into()));
                    continue;
                }
                let d = if d.is_empty() {
                    Ok(Money::ZERO)
                } else {
                    parse_amount(d)
                };
                let c = if c.is_empty() {
                    Ok(Money::ZERO)
                } else {
                    parse_amount(c)
                };
                match (d, c) {
                    // Some banks write debits as negatives; take magnitudes either way.
                    (Ok(d), Ok(c)) => c.abs() - d.abs(),
                    (Err(e), _) | (_, Err(e)) => {
                        out.errors.push(issue(e));
                        continue;
                    }
                }
            }
        };

        let description = collapse_ws(cell(row, desc_col));
        let description = if description.is_empty() {
            "(no description)".to_string()
        } else {
            description
        };
        let optional = |col: Option<usize>| {
            col.map(|c| collapse_ws(cell(row, c)))
                .filter(|s| !s.is_empty())
        };

        out.rows.push(ParsedRow {
            line: *line,
            posted_date: date,
            amount,
            kind: infer_kind(account, amount, &description),
            description,
            external_id: optional(ext_col),
            bank_category: optional(cat_col),
            dedupe_hash: String::new(),
        });
    }

    assign_dedupe_hashes(&mut out.rows);
    out.date_format = Some(date_format);
    Ok(())
}

/// Fingerprint each row so re-importing a file (or an overlapping one) never duplicates
/// a transaction. Rows with an institution id hash that id. Otherwise the hash covers
/// date, amount and description plus an occurrence index, so two genuinely identical
/// purchases on the same day both survive, while a second import of the same day maps
/// onto the same two hashes.
fn assign_dedupe_hashes(rows: &mut [ParsedRow]) {
    let mut seen: HashMap<String, u32> = HashMap::new();
    for row in rows {
        let basis = match &row.external_id {
            Some(id) => format!("ext|{id}"),
            None => format!(
                "row|{}|{}|{}",
                row.posted_date,
                row.amount.cents(),
                row.description.to_uppercase()
            ),
        };
        let n = seen.entry(basis.clone()).or_insert(0);
        let key = format!("{basis}|{n}");
        *n += 1;
        row.dedupe_hash = sha256_hex(key.as_bytes());
    }
}

fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map(String::as_str).unwrap_or("")
}

fn parse_amount(text: &str) -> Result<Money, String> {
    Money::parse(text).map_err(|_| format!("unreadable amount {text:?}"))
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn row_text(row: &[String]) -> String {
    let text = row
        .iter()
        .filter(|c| !c.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" | ");
    match text.char_indices().nth(120) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}
