//! Reading transactions out of a statement's text lines.
//!
//! Generic rules that fit most US bank and card statements:
//!
//! - A transaction line starts with a date ("11/03", "11/03/26", "Nov 3"), sometimes
//!   two (transaction and posting date), and ends with one or more amounts. When
//!   several amounts trail a line, the later ones are running balances.
//! - Dates usually omit the year. It comes from the statement period, with care for
//!   December charges on a January statement.
//! - Whether an amount is money in or out comes from, in order: a "CR" mark, the
//!   column it sits under ("Deposits" / "Withdrawals"), the section it is in
//!   ("Deposits and other additions", "Purchases"), and finally the printed sign.
//!   Card statements print charges as positive numbers, so for cards and loans the
//!   printed sign is flipped.
//! - An indented line with no date or amount right below a transaction continues its
//!   description.
//! - The opening and closing balances are read so the import can be checked against
//!   the statement's own totals.

use std::sync::LazyLock;

use chrono::{Datelike, Duration, NaiveDate};
use finance_core::{AccountKind, Money};
use regex::Regex;

use crate::detect::parse_date;
use crate::pdf_text::{Line, Word};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatementRow {
    pub page: u32,
    pub date: Option<NaiveDate>,
    /// The date as printed, for rows whose date couldn't be resolved.
    pub date_text: String,
    pub description: String,
    /// Signed: positive is money into the account. `None` when the line had no amount.
    pub amount: Option<Money>,
    pub section: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Statement {
    pub rows: Vec<StatementRow>,
    pub period: Option<(NaiveDate, NaiveDate)>,
    pub opening_balance: Option<Money>,
    pub closing_balance: Option<Money>,
    /// No year anywhere in the document; dates were placed relative to today.
    pub year_guessed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    In,
    Out,
    /// A heading that resets the direction ("Account activity").
    Mixed,
    /// Summary tables whose dated lines aren't transactions ("Daily ledger balances").
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnKind {
    In,
    Out,
    Amount,
    Balance,
}

#[derive(Debug, Clone, Copy)]
struct Column {
    kind: ColumnKind,
    x0: f64,
    x1: f64,
}

/// A printed amount: the words it spans and its value as printed.
#[derive(Debug, Clone, Copy)]
struct Printed {
    value: Money,
    credit_mark: bool,
    x0: f64,
    x1: f64,
}

const MONTHS: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\(?[-+]?\$?[-+]?(?:\d{1,3}(?:,\d{3})+|\d+)\.\d{2}\)?-?$").unwrap()
});
static SHORT_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,2})/(\d{1,2})(?:/(\d{4}|\d{2}))?$").unwrap());
const FULL_DATE: &str = r"(?:\d{1,2}/\d{1,2}/(?:\d{4}|\d{2})\b|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+\d{1,2},?\s+\d{4})";
static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)({FULL_DATE})\s*(?:-|–|—|to|through|thru)\s*({FULL_DATE})"
    ))
    .unwrap()
});
static ANY_FULL_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){FULL_DATE}")).unwrap());

const OPENING_LABELS: &[&str] = &[
    "beginning balance",
    "previous balance",
    "opening balance",
    "starting balance",
    "balance forward",
    "previous statement balance",
    "balance last statement",
];
const CLOSING_LABELS: &[&str] = &[
    "ending balance",
    "new balance",
    "closing balance",
    "balance this statement",
    "new statement balance",
];

pub(crate) fn read(lines: &[Line], account: AccountKind, today: NaiveDate) -> Statement {
    let texts: Vec<String> = lines.iter().map(Line::text).collect();
    let period = find_period(&texts);
    let anchor = period
        .map(|(_, end)| end)
        .or_else(|| latest_full_date(&texts));
    let mut st = Statement {
        period,
        opening_balance: find_balance(lines, OPENING_LABELS),
        closing_balance: find_balance(lines, CLOSING_LABELS),
        year_guessed: anchor.is_none(),
        rows: Vec::new(),
    };
    let anchor = anchor.unwrap_or(today);

    let mut flow: Option<Flow> = None;
    let mut section: Option<String> = None;
    let mut columns: Vec<Column> = Vec::new();
    // The last transaction, while the lines below it may continue its description.
    struct Open {
        row: usize,
        page: u32,
        y: f64,
        desc_x0: f64,
        amount_x0: f64,
        continued: usize,
    }
    let mut open: Option<Open> = None;

    for line in lines {
        let words = &line.words;
        if words.is_empty() {
            continue;
        }

        if let Some((date, used)) = leading_date(words) {
            open = None;
            if flow == Some(Flow::Ignore) {
                continue;
            }
            // A posting date often follows the transaction date.
            let start = used + leading_date(&words[used..]).map_or(0, |(_, n)| n);
            let (amounts, end) = trailing_amounts(&words[start..]);
            let end = start + end;
            let mut description = join(&words[start..end]);
            if !description.chars().any(char::is_alphabetic) {
                match check_number(&description) {
                    Some(n) => description = format!("Check #{n}"),
                    None => continue, // e.g. "11/01 1,234.56 11/12 2,345.67" balance grids
                }
            }
            if is_balance_line(&description) {
                continue;
            }
            let in_table = matches!(flow, Some(Flow::In | Flow::Out))
                || columns
                    .iter()
                    .any(|c| matches!(c.kind, ColumnKind::In | ColumnKind::Out));
            let amount =
                pick_amount(&amounts, &columns).map(|(p, col)| signed(p, col, flow, account));
            if amount.is_none() && !amounts.is_empty() {
                continue; // only a balance figure: not a transaction
            }
            if amount.is_none() && !in_table {
                continue;
            }
            st.rows.push(StatementRow {
                page: line.page,
                date: date.resolve(anchor),
                date_text: date.text.clone(),
                description,
                amount,
                section: section.clone(),
            });
            open = Some(Open {
                row: st.rows.len() - 1,
                page: line.page,
                y: line.y,
                desc_x0: words.get(start).map_or(f64::MAX, |w| w.x0),
                amount_x0: amounts.first().map_or(f64::MAX, |a| a.x0),
                continued: 0,
            });
            continue;
        }

        // Rows of checks: "1042 10/12 150.00 1043* 10/15 75.00".
        if flow != Some(Flow::Ignore) {
            let checks = check_rows(words);
            if !checks.is_empty() {
                open = None;
                for (n, date, printed) in checks {
                    st.rows.push(StatementRow {
                        page: line.page,
                        date: date.resolve(anchor),
                        date_text: date.text,
                        description: format!("Check #{n}"),
                        amount: Some(signed(printed, None, Some(Flow::Out), account)),
                        section: section.clone(),
                    });
                }
                continue;
            }
        }

        let has_money = words.iter().any(|w| is_money(&w.text));
        let text = join(words);

        if let Some(o) = &mut open {
            let continues = !has_money
                && o.continued < 2
                && line.page == o.page
                && line.y - o.y > 0.0
                && line.y - o.y <= 1.9 * line.size
                && words[0].x0 >= o.desc_x0 - 1.0
                && words[0].x0 < o.amount_x0
                && text.chars().any(char::is_alphabetic);
            if continues {
                let row = &mut st.rows[o.row];
                row.description.push(' ');
                row.description.push_str(&text);
                o.continued += 1;
                o.y = line.y;
                continue;
            }
        }
        open = None;
        if has_money {
            continue;
        }

        if let Some(cols) = column_header(words) {
            columns = cols;
            continue;
        }
        if words.len() <= 6 {
            if let Some(f) = section_flow(&text) {
                flow = Some(f);
                section = match f {
                    Flow::In | Flow::Out => Some(section_title(&text)),
                    Flow::Mixed | Flow::Ignore => None,
                };
            }
        }
    }
    st
}

fn join(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_money(text: &str) -> bool {
    MONEY.is_match(text)
}

/// A date at the start of a line, and how many words it took.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LooseDate {
    month: u32,
    day: u32,
    year: Option<i32>,
    text: String,
}

impl LooseDate {
    /// Without a year: the most recent such date no later than a month after the
    /// statement's end (statements list nothing after their closing date, but a
    /// fallback anchor may be a little early).
    fn resolve(&self, anchor: NaiveDate) -> Option<NaiveDate> {
        if let Some(y) = self.year {
            let y = if y < 100 { 2000 + y } else { y };
            return NaiveDate::from_ymd_opt(y, self.month, self.day);
        }
        let this = NaiveDate::from_ymd_opt(anchor.year(), self.month, self.day);
        match this {
            Some(d) if d <= anchor + Duration::days(31) => Some(d),
            _ => NaiveDate::from_ymd_opt(anchor.year() - 1, self.month, self.day),
        }
    }
}

fn month_number(word: &str) -> Option<u32> {
    let w = word.trim_end_matches('.').to_ascii_lowercase();
    if w.len() < 3 || !w.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    MONTHS
        .iter()
        .position(|m| w.starts_with(m) && (w.len() == 3 || m_full(m).starts_with(&w)))
        .map(|i| i as u32 + 1)
}

fn m_full(prefix: &str) -> &'static str {
    match prefix {
        "jan" => "january",
        "feb" => "february",
        "mar" => "march",
        "apr" => "april",
        "may" => "may",
        "jun" => "june",
        "jul" => "july",
        "aug" => "august",
        "sep" => "september",
        "oct" => "october",
        "nov" => "november",
        _ => "december",
    }
}

fn leading_date(words: &[Word]) -> Option<(LooseDate, usize)> {
    let first = words.first()?;
    if let Some(c) = SHORT_DATE.captures(&first.text) {
        let month: u32 = c[1].parse().ok()?;
        let day: u32 = c[2].parse().ok()?;
        let year = c.get(3).and_then(|y| y.as_str().parse().ok());
        return ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| {
            (
                LooseDate {
                    month,
                    day,
                    year,
                    text: first.text.clone(),
                },
                1,
            )
        });
    }
    let month = month_number(&first.text)?;
    let day: u32 = words.get(1)?.text.trim_end_matches(',').parse().ok()?;
    if !(1..=31).contains(&day) {
        return None;
    }
    let year = words
        .get(2)
        .filter(|w| w.text.len() == 4)
        .and_then(|w| w.text.parse::<i32>().ok())
        .filter(|y| (1970..=2100).contains(y));
    let used = if year.is_some() { 3 } else { 2 };
    Some((
        LooseDate {
            month,
            day,
            year,
            text: join(&words[..used]),
        },
        used,
    ))
}

/// Amounts at the end of a line (up to three), left to right, and the index where
/// they start. Handles a detached "$" or sign and a trailing "CR".
fn trailing_amounts(words: &[Word]) -> (Vec<Printed>, usize) {
    let mut out: Vec<Printed> = Vec::new();
    let mut i = words.len();
    while i > 0 && out.len() < 3 {
        let mut credit_mark = false;
        let mut j = i;
        if words[j - 1].text.eq_ignore_ascii_case("CR") && j >= 2 {
            credit_mark = true;
            j -= 1;
        }
        let w = &words[j - 1];
        let (text, attached_cr) = match w.text.to_ascii_uppercase().strip_suffix("CR") {
            Some(_) => (&w.text[..w.text.len() - 2], true),
            None => (w.text.as_str(), false),
        };
        if !is_money(text) {
            break;
        }
        let Ok(mut value) = Money::parse(text) else {
            break;
        };
        let mut x0 = w.x0;
        let x1 = words[i - 1].x1;
        j -= 1;
        // "- $500.00", "$ 12.00", "-$ 5.00"
        while j > 0 && matches!(words[j - 1].text.as_str(), "$" | "-" | "+" | "-$" | "+$") {
            if words[j - 1].text.starts_with('-') {
                value = -value;
            }
            x0 = words[j - 1].x0;
            j -= 1;
        }
        out.push(Printed {
            value,
            credit_mark: credit_mark || attached_cr,
            x0,
            x1,
        });
        i = j;
    }
    out.reverse();
    (out, i)
}

/// A check number standing in for a description: "1042", "1043*".
fn check_number(text: &str) -> Option<&str> {
    let n = text.trim_end_matches(['*', '^']).trim();
    (3..=7)
        .contains(&n.len())
        .then_some(n)
        .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
}

/// Lines that are nothing but (check number, date, amount) groups.
fn check_rows(words: &[Word]) -> Vec<(String, LooseDate, Printed)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let Some(n) = check_number(&words[i].text) else {
            return Vec::new();
        };
        let Some((date, used)) = leading_date(&words[i + 1..]) else {
            return Vec::new();
        };
        let after = i + 1 + used;
        let Some(w) = words.get(after).filter(|w| is_money(&w.text)) else {
            return Vec::new();
        };
        let Ok(value) = Money::parse(&w.text) else {
            return Vec::new();
        };
        out.push((
            n.to_string(),
            date,
            Printed {
                value,
                credit_mark: false,
                x0: w.x0,
                x1: w.x1,
            },
        ));
        i = after + 1;
    }
    out
}

fn is_balance_line(description: &str) -> bool {
    let d = description.to_lowercase();
    d.contains("balance")
        && [
            "beginning",
            "ending",
            "previous",
            "new balance",
            "opening",
            "closing",
            "forward",
            "daily",
        ]
        .iter()
        .any(|k| d.contains(k))
}

fn column_kind(word: &str) -> Option<ColumnKind> {
    let w = word.to_lowercase();
    if w.contains("balance") {
        Some(ColumnKind::Balance)
    } else if w.contains("deposit") || w.contains("credit") || w.contains("addition") {
        Some(ColumnKind::In)
    } else if w.contains("withdrawal") || w.contains("debit") || w.contains("subtraction") {
        Some(ColumnKind::Out)
    } else if w.contains("amount") {
        Some(ColumnKind::Amount)
    } else {
        None
    }
}

/// A table heading such as "Date Description Deposits Withdrawals Balance": no amounts,
/// and either a "Date" heading with at least one amount heading or two different
/// amount headings.
fn column_header(words: &[Word]) -> Option<Vec<Column>> {
    if words.len() > 14 || leading_date(words).is_some() {
        return None;
    }
    let cols: Vec<Column> = words
        .iter()
        .filter_map(|w| {
            column_kind(&w.text).map(|kind| Column {
                kind,
                x0: w.x0,
                x1: w.x1,
            })
        })
        .collect();
    let has_date = words
        .iter()
        .any(|w| w.text.to_lowercase().starts_with("date"));
    let mut kinds: Vec<ColumnKind> = Vec::new();
    for c in &cols {
        if !kinds.contains(&c.kind) {
            kinds.push(c.kind);
        }
    }
    let distinct = kinds.len();
    ((has_date && !cols.is_empty()) || distinct >= 2).then_some(cols)
}

/// The column an amount sits under: amounts are right-aligned (or centered) under
/// their heading, so compare both edges and centers.
fn column_of(p: &Printed, columns: &[Column]) -> Option<ColumnKind> {
    let center = (p.x0 + p.x1) / 2.0;
    columns
        .iter()
        .map(|c| {
            let d = (p.x1 - c.x1)
                .abs()
                .min((center - (c.x0 + c.x1) / 2.0).abs());
            (d, c.kind)
        })
        .filter(|(d, _)| *d <= 60.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, k)| k)
}

/// The transaction amount among a line's trailing amounts, skipping running balances.
fn pick_amount(amounts: &[Printed], columns: &[Column]) -> Option<(Printed, Option<ColumnKind>)> {
    let placed: Vec<(Printed, Option<ColumnKind>)> = amounts
        .iter()
        .map(|p| (*p, column_of(p, columns)))
        .collect();
    if placed.iter().any(|(_, k)| k.is_some()) {
        if let Some(found) = placed.iter().find(|(_, k)| {
            matches!(
                k,
                Some(ColumnKind::In | ColumnKind::Out | ColumnKind::Amount)
            )
        }) {
            return Some(*found);
        }
        // Everything sits under "Balance": a balance-only line.
        if placed.iter().all(|(_, k)| *k == Some(ColumnKind::Balance)) {
            return None;
        }
    }
    // No usable headings: the first amount is the transaction, later ones balances.
    placed.first().map(|(p, _)| (*p, None))
}

fn signed(
    p: Printed,
    column: Option<ColumnKind>,
    flow: Option<Flow>,
    account: AccountKind,
) -> Money {
    let magnitude = p.value.abs();
    if p.credit_mark {
        return magnitude;
    }
    match column {
        Some(ColumnKind::In) => return magnitude,
        Some(ColumnKind::Out) => return -magnitude,
        _ => {}
    }
    match flow {
        Some(Flow::In) => magnitude,
        // A card's "Purchases" section can still list a return as a negative number.
        Some(Flow::Out) if account.is_liability() => -p.value,
        Some(Flow::Out) => -magnitude,
        _ if account.is_liability() => -p.value,
        _ => p.value,
    }
}

fn section_flow(text: &str) -> Option<Flow> {
    let t = text.to_lowercase();
    if !t.chars().any(char::is_alphabetic) {
        return None;
    }
    const IGNORE: &[&str] = &[
        "daily balance",
        "daily ledger balance",
        "daily ending balance",
        "balance summary",
        "interest charge calculation",
        "year-to-date",
        "year to date",
        "account summary",
        "summary of account",
    ];
    const IN: &[&str] = &["deposit", "credits", "addition", "refunds"];
    const OUT: &[&str] = &[
        "withdrawal",
        "debits",
        "subtraction",
        "purchase",
        "checks",
        "fees",
        "fee",
        "interest charged",
        "cash advance",
        "balance transfer",
        "charges",
    ];
    const MIXED: &[&str] = &[
        "account activity",
        "transaction detail",
        "transaction history",
        "transactions",
    ];
    if IGNORE.iter().any(|k| t.contains(k)) {
        return Some(Flow::Ignore);
    }
    let has = |list: &[&str]| {
        list.iter().any(|k| {
            t.split(|c: char| !c.is_alphanumeric() && c != '-')
                .any(|w| w.starts_with(k))
                || (k.contains(' ') && t.contains(k))
        })
    };
    match (has(IN), has(OUT)) {
        (true, false) => Some(Flow::In),
        (false, true) => Some(Flow::Out),
        (true, true) => Some(Flow::Mixed),
        (false, false) => MIXED.iter().any(|k| t.contains(k)).then_some(Flow::Mixed),
    }
}

/// "WITHDRAWALS AND OTHER SUBTRACTIONS - continued" → "Withdrawals and other subtractions".
fn section_title(text: &str) -> String {
    let t = text.trim();
    let t = t
        .strip_suffix("(continued)")
        .or_else(|| t.strip_suffix("- continued"))
        .or_else(|| t.strip_suffix("continued"))
        .or_else(|| t.strip_suffix("(CONTINUED)"))
        .or_else(|| t.strip_suffix("- CONTINUED"))
        .or_else(|| t.strip_suffix("CONTINUED"))
        .unwrap_or(t)
        .trim()
        .trim_end_matches(['-', ':'])
        .trim();
    if t.chars().any(char::is_lowercase) {
        return t.to_string();
    }
    let lower = t.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn parse_full_date(text: &str) -> Option<NaiveDate> {
    if text.contains('/') {
        return ["%m/%d/%Y", "%m/%d/%y"]
            .iter()
            .find_map(|f| parse_date(text, f));
    }
    let cleaned: String = text
        .replace(['.', ','], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut parts = cleaned.split(' ');
    let month = month_number(parts.next()?)?;
    let day: u32 = parts.next()?.parse().ok()?;
    let year: i32 = parts.next()?.parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, day).filter(|d| (1970..=2100).contains(&d.year()))
}

/// The statement period: two full dates joined by "-", "to" or "through", a few weeks
/// to a quarter apart.
fn find_period(texts: &[String]) -> Option<(NaiveDate, NaiveDate)> {
    texts.iter().find_map(|t| {
        PERIOD.captures_iter(t).find_map(|c| {
            let start = parse_full_date(&c[1])?;
            let end = parse_full_date(&c[2])?;
            let days = (end - start).num_days();
            (6..=100).contains(&days).then_some((start, end))
        })
    })
}

fn latest_full_date(texts: &[String]) -> Option<NaiveDate> {
    texts
        .iter()
        .flat_map(|t| {
            ANY_FULL_DATE
                .find_iter(t)
                .filter_map(|m| parse_full_date(m.as_str()))
        })
        .max()
}

/// The first amount after any of `labels` ("New Balance $1,234.56"). Reading after the
/// label, not the line's last amount, matters when two summary columns share a line.
fn find_balance(lines: &[Line], labels: &[&str]) -> Option<Money> {
    lines.iter().find_map(|line| {
        let lower: Vec<String> = line.words.iter().map(|w| w.text.to_lowercase()).collect();
        labels.iter().find_map(|label| {
            let parts: Vec<&str> = label.split(' ').collect();
            let at = lower.windows(parts.len()).position(|w| {
                w.iter()
                    .zip(&parts)
                    .all(|(a, b)| a.trim_end_matches(':') == *b)
            })?;
            let rest = &line.words[at + parts.len()..];
            // Skip "on October 31, 2026" and the like, but not into another label.
            rest.iter().enumerate().take(6).find_map(|(i, w)| {
                if !is_money(&w.text) {
                    return None;
                }
                let value = Money::parse(&w.text).ok()?;
                let negative =
                    i > 0 && rest[i - 1].text.starts_with('-') && !is_money(&rest[i - 1].text);
                Some(if negative { -value } else { value })
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECKING: AccountKind = AccountKind::Checking;
    const CARD: AccountKind = AccountKind::CreditCard;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Lines from (x, text) cells; words inside a cell are 5pt per char apart.
    fn page(rows: &[&[(f64, &str)]]) -> Vec<Line> {
        rows.iter()
            .enumerate()
            .map(|(i, cells)| {
                let mut words = Vec::new();
                for (x, text) in cells.iter() {
                    let mut x = *x;
                    for w in text.split(' ') {
                        let width = w.len() as f64 * 5.0;
                        words.push(Word {
                            text: w.to_string(),
                            x0: x,
                            x1: x + width,
                        });
                        x += width + 3.0;
                    }
                }
                Line {
                    page: 1,
                    y: 50.0 + i as f64 * 12.0,
                    size: 9.0,
                    words,
                }
            })
            .collect()
    }

    /// Right-aligned at `right`.
    fn r(right: f64, text: &str) -> (f64, &str) {
        (right - text.len() as f64 * 5.0, text)
    }

    fn amounts(st: &Statement) -> Vec<i64> {
        st.rows.iter().map(|r| r.amount.unwrap().cents()).collect()
    }

    #[test]
    fn card_statement_with_year_rollover() {
        let lines = page(&[
            &[(20.0, "Opening/Closing Date 12/16/25 - 01/15/26")],
            &[(20.0, "Previous Balance"), r(300.0, "$1,250.00")],
            &[
                (20.0, "New Balance"),
                r(300.0, "$1,061.03"),
                (320.0, "Minimum Payment Due $35.00"),
            ],
            &[(20.0, "ACCOUNT ACTIVITY")],
            &[
                (20.0, "Date of Transaction"),
                (90.0, "Merchant Name or Transaction Description"),
                r(400.0, "$ Amount"),
            ],
            &[(20.0, "PAYMENTS AND OTHER CREDITS")],
            &[
                (20.0, "01/02"),
                (90.0, "Payment Thank You - Web"),
                r(400.0, "-1,250.00"),
            ],
            &[(20.0, "PURCHASE")],
            &[(20.0, "12/28"), (90.0, "NETFLIX.COM"), r(400.0, "15.49")],
            &[
                (20.0, "01/03"),
                (90.0, "AMAZON MKTPL*AB12C"),
                r(400.0, "42.10"),
            ],
            &[(90.0, "AMZN.COM/BILL WA")],
            &[
                (20.0, "01/05"),
                (90.0, "RETURN: SHOE STORE"),
                r(400.0, "-20.00"),
            ],
        ]);
        let st = read(&lines, CARD, today());
        assert_eq!(st.period, Some((d(2025, 12, 16), d(2026, 1, 15))));
        assert_eq!(st.opening_balance, Some(Money::from_cents(125_000)));
        assert_eq!(st.closing_balance, Some(Money::from_cents(106_103)));
        assert_eq!(amounts(&st), [125_000, -1549, -4210, 2000]);
        assert_eq!(st.rows[1].date, Some(d(2025, 12, 28)));
        assert_eq!(st.rows[2].date, Some(d(2026, 1, 3)));
        assert_eq!(
            st.rows[2].description,
            "AMAZON MKTPL*AB12C AMZN.COM/BILL WA"
        );
        assert_eq!(
            st.rows[0].section.as_deref(),
            Some("Payments and other credits")
        );
    }

    #[test]
    fn checking_sections_checks_and_balance_tables() {
        let lines = page(&[
            &[(20.0, "for October 1, 2026 to October 31, 2026")],
            &[
                (20.0, "Beginning balance on October 1, 2026"),
                r(300.0, "$2,500.00"),
            ],
            &[
                (20.0, "Ending balance on October 31, 2026"),
                r(300.0, "$4,195.01"),
            ],
            &[(20.0, "Deposits and other additions")],
            &[(20.0, "Date"), (60.0, "Description"), r(400.0, "Amount")],
            &[
                (20.0, "10/15/26"),
                (60.0, "ACME CORP DES:PAYROLL"),
                r(400.0, "2,000.00"),
            ],
            &[
                (20.0, "Total deposits and other additions"),
                r(400.0, "$2,000.00"),
            ],
            &[(20.0, "Withdrawals and other subtractions")],
            &[
                (20.0, "10/03/26"),
                (60.0, "CHECKCARD 1002 GROCERY"),
                r(400.0, "-54.99"),
            ],
            &[(20.0, "Checks")],
            &[(20.0, "10/12/26"), (60.0, "1042"), r(400.0, "-150.00")],
            &[
                (20.0, "1043*"),
                (60.0, "10/20"),
                r(140.0, "100.00"),
                (200.0, "1044"),
                (240.0, "10/22"),
                r(320.0, "0.00"),
            ],
            &[(20.0, "Service fees")],
            &[
                (20.0, "10/31/26"),
                (60.0, "Monthly Maintenance Fee"),
                r(400.0, "-12.00"),
            ],
            &[(20.0, "Daily ledger balances")],
            &[
                (20.0, "10/01"),
                r(120.0, "2,500.00"),
                (160.0, "10/03"),
                r(260.0, "2,445.01"),
            ],
        ]);
        let st = read(&lines, CHECKING, today());
        assert_eq!(st.period, Some((d(2026, 10, 1), d(2026, 10, 31))));
        assert_eq!(st.opening_balance, Some(Money::from_cents(250_000)));
        assert_eq!(amounts(&st), [200_000, -5499, -15_000, -10_000, 0, -1200]);
        let descs: Vec<&str> = st.rows.iter().map(|r| r.description.as_str()).collect();
        assert_eq!(descs[2], "Check #1042");
        assert_eq!(descs[3], "Check #1043");
        assert_eq!(
            st.rows[0].section.as_deref(),
            Some("Deposits and other additions")
        );
    }

    #[test]
    fn debit_credit_columns_and_running_balance() {
        let lines = page(&[
            &[(20.0, "Statement Period: 11/01/2026 - 11/30/2026")],
            &[
                (300.0, "Deposits/"),
                (380.0, "Withdrawals/"),
                (460.0, "Ending daily"),
            ],
            &[
                (20.0, "Date"),
                (60.0, "Description"),
                r(340.0, "Credits"),
                r(420.0, "Debits"),
                r(500.0, "balance"),
            ],
            &[
                (20.0, "11/02"),
                (60.0, "Online Transfer From Savings"),
                r(340.0, "500.00"),
                r(500.0, "1,500.00"),
            ],
            &[(20.0, "11/04"), (60.0, "Coffee Shop"), r(420.0, "4.50")],
            &[
                (20.0, "11/05"),
                (60.0, "Rent Payment"),
                r(420.0, "1,200.00"),
                r(500.0, "295.50"),
            ],
            &[(60.0, "Ref 00123 Landlord LLC")],
        ]);
        let st = read(&lines, CHECKING, today());
        assert_eq!(amounts(&st), [50_000, -450, -120_000]);
        assert_eq!(
            st.rows[2].description,
            "Rent Payment Ref 00123 Landlord LLC"
        );
    }

    #[test]
    fn signed_amount_column_and_cr_marks() {
        let lines = page(&[
            &[
                (20.0, "Nov 3, 2026"),
                (90.0, "Payroll"),
                r(300.0, "1,000.00"),
                r(380.0, "1,000.00"),
            ],
            &[
                (20.0, "Nov 4, 2026"),
                (90.0, "Coffee"),
                r(300.0, "-4.50"),
                r(380.0, "995.50"),
            ],
            &[
                (20.0, "Nov 5"),
                (90.0, "Refund"),
                r(300.0, "4.50"),
                (305.0, "CR"),
            ],
            &[(20.0, "11/06"), (90.0, "Wire fee"), r(300.0, "(25.00)")],
        ]);
        let st = read(&lines, CHECKING, today());
        assert_eq!(amounts(&st), [100_000, -450, 450, -2500]);
        // "Nov 5" takes its year from the full dates elsewhere in the document.
        assert!(!st.year_guessed);
        assert_eq!(st.rows[2].date, Some(d(2026, 11, 5)));
    }

    #[test]
    fn dates_without_any_year_use_today() {
        let lines = page(&[&[(20.0, "12/20"), (90.0, "Coffee"), r(300.0, "-4.50")]]);
        let st = read(&lines, CHECKING, d(2027, 1, 3));
        assert!(st.year_guessed);
        assert_eq!(st.rows[0].date, Some(d(2026, 12, 20)));
    }

    #[test]
    fn dated_lines_without_amount_are_reported_only_inside_tables() {
        let lines = page(&[
            &[(20.0, "10/01/2026 through 10/31/2026 summary")],
            &[(20.0, "Withdrawals")],
            &[(20.0, "10/03"), (60.0, "PENDING HOLD")],
        ]);
        let st = read(&lines, CHECKING, today());
        assert_eq!(st.rows.len(), 1);
        assert_eq!(st.rows[0].amount, None);
        assert_eq!(st.rows[0].description, "PENDING HOLD");
    }

    #[test]
    fn money_and_dates_tokens() {
        for ok in [
            "12.50",
            "-12.50",
            "$1,234.56",
            "(5.00)",
            "-$5.00",
            "$-5.00",
            "5.00-",
            "1234.56",
        ] {
            assert!(is_money(ok), "{ok}");
        }
        for bad in ["12", "1,23.45", "2026", "11/03", "12.5", "ABC"] {
            assert!(!is_money(bad), "{bad}");
        }
        assert_eq!(month_number("Sept."), Some(9));
        assert_eq!(month_number("December"), Some(12));
        assert_eq!(month_number("Decimal"), None);
        assert_eq!(month_number("Mayor"), None);
        assert_eq!(parse_full_date("Sept. 30, 2026"), Some(d(2026, 9, 30)));
        assert_eq!(
            section_title("WITHDRAWALS AND OTHER SUBTRACTIONS - continued"),
            "Withdrawals and other subtractions"
        );
    }
}
