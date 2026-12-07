//! A last check over the finished files, independent of how they were built: anything
//! that looks like a card or account number, an email, a phone number, a masked account
//! number, or one of the user's private terms blocks the export.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::Sanitizer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    AccountNumber,
    MaskedAccount,
    PrivateTerm,
    Email,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub file: String,
    /// 1-based.
    pub line: usize,
    pub kind: FindingKind,
    pub text: String,
    /// The line, shortened around the match.
    pub context: String,
}

/// Long digit runs, even glued to letters ("REF4111…"), and numbers written in card
/// groups ("4111 1111 1111 1111", Amex "3782 822463 10005"). Group 1 is the number.
static LONG_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|\D)(\d{12,}|\d{4}[ -]\d{4}[ -]\d{4}[ -]\d{1,7}|\d{4}[ -]\d{6}[ -]\d{4,5})(?:\D|$)",
    )
    .unwrap()
});
static MASKED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\bx{2,}|\*{2,}|…|\bending in|\bacct\.?|\baccount|\bcard)[ #:]{0,3}\d{4}\b")
        .unwrap()
});
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static PHONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(\d{3}\)\s?\d{3}-\d{4}\b|\b\d{3}[-.]\d{3}[-.]\d{4}\b").unwrap());

/// The Luhn checksum card numbers carry.
pub fn luhn_valid(digits: &str) -> bool {
    let digits: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if digits.len() < 12 {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 1 {
                let d2 = d * 2;
                if d2 > 9 {
                    d2 - 9
                } else {
                    d2
                }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

pub fn scan(file: &str, text: &str, sanitizer: &Sanitizer) -> Vec<Finding> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut add = |kind: FindingKind, start: usize, end: usize| {
            let from = line[..start]
                .char_indices()
                .rev()
                .nth(30)
                .map_or(0, |(i, _)| i);
            let to = line[end..]
                .char_indices()
                .nth(30)
                .map_or(line.len(), |(i, _)| end + i);
            out.push(Finding {
                file: file.to_string(),
                line: n + 1,
                kind,
                text: line[start..end].to_string(),
                context: format!(
                    "{}{}{}",
                    if from > 0 { "…" } else { "" },
                    &line[from..to],
                    if to < line.len() { "…" } else { "" }
                ),
            });
        };
        for c in LONG_NUMBER.captures_iter(line) {
            let m = c.get(1).expect("group 1 always takes part");
            add(FindingKind::AccountNumber, m.start(), m.end());
        }
        for m in MASKED.find_iter(line) {
            add(FindingKind::MaskedAccount, m.start(), m.end());
        }
        for m in EMAIL.find_iter(line) {
            add(FindingKind::Email, m.start(), m.end());
        }
        for m in PHONE.find_iter(line) {
            add(FindingKind::Phone, m.start(), m.end());
        }
        for (s, e) in sanitizer.term_spans(line) {
            add(FindingKind::PrivateTerm, s, e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, terms: &[&str]) -> Vec<FindingKind> {
        let terms: Vec<String> = terms.iter().map(|t| t.to_string()).collect();
        scan("f", text, &Sanitizer::new(&terms))
            .into_iter()
            .map(|f| f.kind)
            .collect()
    }

    #[test]
    fn luhn() {
        assert!(luhn_valid("4111111111111111"));
        assert!(luhn_valid("3782 822463 10005"));
        assert!(!luhn_valid("4111111111111112"));
        assert!(!luhn_valid("1234"));
    }

    #[test]
    fn flags_leaks() {
        use FindingKind::*;
        assert_eq!(
            kinds("paid 4111 1111 1111 1111 today", &[]),
            [AccountNumber]
        );
        assert_eq!(kinds("ref 000123456789012", &[]), [AccountNumber]);
        assert_eq!(kinds("REF4111111111111111X", &[]), [AccountNumber]);
        assert_eq!(kinds("Amex 3782-822463-10005", &[]), [AccountNumber]);
        assert_eq!(kinds("card ending in 4821", &[]), [MaskedAccount]);
        assert_eq!(kinds("XXXX4821 autopay", &[]), [MaskedAccount]);
        assert_eq!(kinds("mail me@example.com", &[]), [Email]);
        assert_eq!(kinds("call (800) 555-0100", &[]), [Phone]);
        assert_eq!(
            kinds("Gift for Alex Example", &["Alex Example"]),
            [PrivateTerm]
        );
    }

    #[test]
    fn report_shaped_text_is_clean() {
        let text = "2026-11-03,Card A,-1234567.89,purchase,Groceries,Trader Joe's,TRADER JOE S\n\
                    | 2026-11 | $4,100.00 | $1,234.56 |\n\
                    Period: 2026-01-01 – 2026-12-31\n\
                    | Card A | Credit card | Chase | 412 | -$1,061.03 |";
        assert!(kinds(text, &["Alex Example"]).is_empty());
    }

    #[test]
    fn context_is_trimmed_around_the_match() {
        let line = format!("{}4111111111111111{}", "a".repeat(80), "b".repeat(80));
        let f = &scan("f", &line, &Sanitizer::new(&[]))[0];
        assert!(f.context.starts_with('…') && f.context.ends_with('…'));
        assert!(f.context.contains("4111111111111111"));
        assert!(f.context.len() < 100);
    }
}
