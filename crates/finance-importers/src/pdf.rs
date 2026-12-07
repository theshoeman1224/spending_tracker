//! PDF statements: the text layer → a transactions grid for the regular import
//! pipeline, plus what the statement says about itself (period, balances) so the
//! import can be checked against the statement's own totals.

use chrono::NaiveDate;
use finance_core::{AccountKind, AmountSpec, ColumnMapping, Money};
use serde::Serialize;

use crate::table::Grid;
use crate::{pdf_text, statement, ImportError};

pub const PDF_PROFILE_ID: &str = "pdf:generic";
pub const PDF_PROFILE_NAME: &str = "PDF statement";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PdfSummary {
    pub pages: u32,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    /// As printed: the amount owed, for cards and loans.
    pub opening_balance: Option<Money>,
    pub closing_balance: Option<Money>,
    /// The net change the balances imply, in this app's sign (positive = money into
    /// the account; paying down a card is positive).
    pub statement_net: Option<Money>,
    /// The net of the rows read, after any sign flip the user chose.
    pub parsed_net: Money,
    /// No year anywhere in the statement: dates were placed relative to today.
    pub year_guessed: bool,
}

pub(crate) fn is_pdf(file_name: &str, bytes: &[u8]) -> bool {
    bytes.starts_with(b"%PDF")
        || file_name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("pdf"))
}

/// The columns of the grid built from a statement.
pub(crate) fn mapping() -> ColumnMapping {
    ColumnMapping {
        date: "Date".into(),
        description: "Description".into(),
        amount: AmountSpec::Single {
            column: "Amount".into(),
            negate: false,
        },
        external_id: None,
        category: None,
        date_format: Some("%Y-%m-%d".into()),
    }
}

pub(crate) fn read(
    bytes: &[u8],
    account: AccountKind,
    today: NaiveDate,
) -> Result<(Grid, PdfSummary), ImportError> {
    let text = pdf_text::extract(bytes)?;
    if text.lines.is_empty() {
        return Err(ImportError::Unsupported(
            "this PDF has no text in it, so it's probably a scan. Download the statement \
             from the bank's website instead (or its CSV export)"
                .into(),
        ));
    }
    let st = statement::read(&text.lines, account, today);
    if st.rows.is_empty() {
        return Err(ImportError::NoPdfTransactions);
    }

    let mut grid: Grid = vec![["Date", "Description", "Amount", "Page", "Section"]
        .map(String::from)
        .to_vec()];
    grid.extend(st.rows.iter().map(|r| {
        vec![
            r.date
                .map_or_else(|| r.date_text.clone(), |d| d.format("%Y-%m-%d").to_string()),
            r.description.clone(),
            r.amount.map(money_text).unwrap_or_default(),
            format!("p. {}", r.page),
            r.section.clone().unwrap_or_default(),
        ]
    }));

    let statement_net = match (st.opening_balance, st.closing_balance) {
        (Some(open), Some(close)) if account.is_liability() => Some(open - close),
        (Some(open), Some(close)) => Some(close - open),
        _ => None,
    };
    Ok((
        grid,
        PdfSummary {
            pages: text.pages,
            period_start: st.period.map(|(s, _)| s),
            period_end: st.period.map(|(_, e)| e),
            opening_balance: st.opening_balance,
            closing_balance: st.closing_balance,
            statement_net,
            parsed_net: Money::ZERO,
            year_guessed: st.year_guessed,
        },
    ))
}

/// Plain "-1234.56", which the import pipeline reads back exactly.
fn money_text(m: Money) -> String {
    let c = m.cents();
    let sign = if c < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", c.abs() / 100, c.abs() % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_text_round_trips() {
        for c in [0, 5, -5, 1234, -123_456, 100] {
            let m = Money::from_cents(c);
            assert_eq!(Money::parse(&money_text(m)).unwrap(), m);
        }
    }

    #[test]
    fn detects_pdfs_by_name_or_magic() {
        assert!(is_pdf("Statement.PDF", b""));
        assert!(is_pdf("download", b"%PDF-1.7"));
        assert!(!is_pdf("a.csv", b"Date,Amount"));
    }
}
