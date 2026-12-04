//! Locating the transaction table inside a file and working out its date format.

use chrono::{Datelike, NaiveDate};
use finance_core::Money;

use crate::table::Grid;

/// Tried in order; US month-first layouts come before day-first ones, so an ambiguous
/// date like 03/04/2026 is read as March 4.
pub const DATE_FORMATS: &[&str] = &[
    "%m/%d/%Y",
    "%m/%d/%y",
    "%Y-%m-%d",
    "%m-%d-%Y",
    "%m-%d-%y",
    "%Y/%m/%d",
    "%Y%m%d",
    "%b %d, %Y",
    "%d %b %Y",
    "%d-%b-%Y",
    "%d-%b-%y",
    "%d/%m/%Y",
    "%d.%m.%Y",
];

/// Parse with one format. A trailing time ("11/03/2026 12:00 AM",
/// "2026-11-03T00:00:00") is ignored. Years outside 1970–2100 are rejected, which
/// stops "%m/%d/%Y" from reading "11/03/26" as the year 26.
pub fn parse_date(value: &str, format: &str) -> Option<NaiveDate> {
    let value = value.trim();
    let candidates = [
        Some(value),
        value.split_once('T').map(|(d, _)| d),
        value.split_once(' ').map(|(d, _)| d),
    ];
    candidates
        .into_iter()
        .flatten()
        .find_map(|v| NaiveDate::parse_from_str(v, format).ok())
        .filter(|d| (1970..=2100).contains(&d.year()))
}

pub fn parse_date_any(value: &str) -> Option<NaiveDate> {
    DATE_FORMATS.iter().find_map(|f| parse_date(value, f))
}

/// The format that parses the most samples; earlier formats win ties.
pub fn detect_date_format<'a>(samples: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    let samples: Vec<&str> = samples
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect();
    let mut best: Option<(&'static str, usize)> = None;
    for &format in DATE_FORMATS {
        let hits = samples
            .iter()
            .filter(|s| parse_date(s, format).is_some())
            .count();
        if hits > 0 && best.is_none_or(|(_, b)| hits > b) {
            best = Some((format, hits));
        }
    }
    best.map(|(f, _)| f)
}

pub fn looks_like_money(value: &str) -> bool {
    value.chars().any(|c| c.is_ascii_digit()) && Money::parse(value).is_ok()
}

fn looks_like_data(row: &[String]) -> bool {
    row.iter().any(|c| parse_date_any(c).is_some())
        && row
            .iter()
            .any(|c| looks_like_money(c) && parse_date_any(c).is_none())
}

fn non_empty(row: &[String]) -> usize {
    row.iter().filter(|c| !c.is_empty()).count()
}

/// Where the table starts. `header_row` is `None` for files with no header line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLayout {
    pub header_row: Option<usize>,
    pub data_start: usize,
}

/// Scan past preamble lines (account summaries, export notes) to the header row: the
/// last mostly-text row right before the first row that looks like a transaction.
pub fn find_table(grid: &Grid) -> Option<TableLayout> {
    let first_data = grid.iter().take(60).position(|row| looks_like_data(row))?;
    let header_row = grid[..first_data]
        .iter()
        .rposition(|row| non_empty(row) >= 2)
        .filter(|&i| !looks_like_data(&grid[i]));
    // A header must sit directly above the data (blank lines between are fine).
    let header_row =
        header_row.filter(|&h| grid[h + 1..first_data].iter().all(|r| non_empty(r) == 0));
    Some(TableLayout {
        header_row,
        data_start: first_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn parses_common_formats() {
        assert_eq!(parse_date_any("11/03/2026"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("11/03/26"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("2026-11-03"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("2026-11-03T00:00:00"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("11/03/2026 12:00 AM"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("Nov 03, 2026"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("03 Nov 2026"), Some(d(2026, 11, 3)));
        assert_eq!(parse_date_any("Total"), None);
        assert_eq!(parse_date_any("12.50"), None);
    }

    #[test]
    fn detects_day_first_when_month_first_cannot_work() {
        assert_eq!(
            detect_date_format(["03/04/2026", "05/06/2026"]),
            Some("%m/%d/%Y")
        );
        assert_eq!(
            detect_date_format(["03/04/2026", "25/06/2026"]),
            Some("%d/%m/%Y")
        );
        assert_eq!(
            detect_date_format(["11/03/26", "11/04/26"]),
            Some("%m/%d/%y")
        );
    }

    fn grid(rows: &[&[&str]]) -> Grid {
        rows.iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect()
    }

    #[test]
    fn finds_header_after_preamble() {
        let g = grid(&[
            &["Description", "", "Summary Amt."],
            &["Beginning balance as of 11/01/2026", "", "1,000.00"],
            &[],
            &["Date", "Description", "Amount", "Running Bal."],
            &["11/01/2026", "Beginning balance", "", "1,000.00"],
            &["11/02/2026", "COFFEE", "-4.50", "995.50"],
        ]);
        assert_eq!(
            find_table(&g),
            Some(TableLayout {
                header_row: Some(3),
                data_start: 4
            })
        );
    }

    #[test]
    fn detects_headerless_files() {
        let g = grid(&[&["11/02/2026", "-4.50", "*", "", "COFFEE"]]);
        assert_eq!(
            find_table(&g),
            Some(TableLayout {
                header_row: None,
                data_start: 0
            })
        );
    }

    #[test]
    fn no_table() {
        assert_eq!(find_table(&grid(&[&["hello", "world"]])), None);
    }
}
