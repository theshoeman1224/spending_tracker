//! Turning raw statement descriptions into merchant names.
//!
//! `TRADER JOE S #552`, `SQ *BLUE BOTTLE 0042` and `PURCHASE AUTHORIZED ON 11/03 SAFEWAY
//! #1234` become `Trader Joe's`, `Blue Bottle` and `Safeway`: the built-in dictionary
//! gives known merchants a canonical name and default category; anything else gets a
//! cleaned-up, title-cased description.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use crate::transaction::Direction;

#[derive(Debug, Clone, Deserialize)]
pub struct MerchantEntry {
    pub name: String,
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    /// Seeded category name.
    pub category: String,
    #[serde(default)]
    pub direction: Option<Direction>,
}

#[derive(Deserialize)]
struct MerchantFile {
    merchant: Vec<MerchantEntry>,
}

static DICTIONARY: LazyLock<Vec<MerchantEntry>> = LazyLock::new(|| {
    toml::from_str::<MerchantFile>(include_str!("../data/merchants.toml"))
        .expect("data/merchants.toml is valid")
        .merchant
});

pub fn dictionary() -> &'static [MerchantEntry] {
    &DICTIONARY
}

/// `needle` occurs in `hay` with no letter or digit directly before or after it, so
/// "BP" matches "BP#123 MAIN" but not "BPAY".
pub fn contains_word(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let bytes = hay.as_bytes();
    let mut start = 0;
    while let Some(pos) = hay[start..].find(needle) {
        let at = start + pos;
        let end = at + needle.len();
        let before_ok = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = at + needle.len().max(1);
        if start >= hay.len() {
            break;
        }
    }
    false
}

/// Uppercase with runs of whitespace collapsed: the form all matching works on.
pub fn canonical(description: &str) -> String {
    description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// The first dictionary entry matching this description (and direction, if it has one).
pub fn lookup(description: &str, inflow: bool) -> Option<&'static MerchantEntry> {
    let hay = canonical(description);
    dictionary().iter().find(|e| {
        let direction_ok = match e.direction {
            Some(Direction::Inflow) => inflow,
            Some(Direction::Outflow) => !inflow,
            None => true,
        };
        direction_ok
            && e.patterns
                .iter()
                .any(|p| contains_word(&hay, &p.to_uppercase()))
    })
}

static PREFIXES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)^(?:
            (?:RECURRING\ )?PURCHASE\ AUTHORIZED\ ON\ \d{1,2}/\d{1,2}\ |
            (?:RECURRING\ )?PAYMENT\ AUTHORIZED\ ON\ \d{1,2}/\d{1,2}\ |
            CHECKCARD\ \d{4}\ |
            DEBIT\ CARD\ PURCHASE\ (?:-\ )?|
            POS\ (?:PURCHASE\ |DEBIT\ )?|
            DBT\ PURCHASE\ |
            SQ\ ?\*|TST\ ?\*|PAYPAL\ ?\*|PP\ ?\*|SP\ ?\*|PY\ ?\*|IC\ ?\*|BT\ ?\*|
            [A-Z]{2,4}\ ?\*
        )\s*",
    )
    .unwrap()
});
/// Words that end the useful part of a description: ACH detail markers.
static ACH_TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+(?:DES:|ID:|INDN:|CO ID:|PPD|WEB ID|ACH).*$").unwrap());

/// A token that is noise: store numbers, order codes, dates, phone numbers, URLs.
fn is_noise(token: &str) -> bool {
    let digits = token.chars().filter(char::is_ascii_digit).count();
    token.starts_with('#')
        || token.contains('*')
        || (digits > 0 && digits * 2 >= token.chars().filter(|c| c.is_ascii_alphanumeric()).count())
        || token.contains(".COM/")
        || token.starts_with("HELP.")
        || token.starts_with("WWW.")
}

/// A display name for any description: known merchants by canonical name, others
/// cleaned (prefixes, ACH tails, store numbers and codes removed) and title-cased.
pub fn merchant_name(description: &str, inflow: bool) -> String {
    if let Some(entry) = lookup(description, inflow) {
        return entry.name.clone();
    }
    normalize(description)
}

pub fn normalize(description: &str) -> String {
    let mut s = canonical(description);
    // Prefixes can stack ("POS PURCHASE SQ *BLUE BOTTLE").
    for _ in 0..3 {
        let next = PREFIXES.replace(&s, "").into_owned();
        if next == s {
            break;
        }
        s = next;
    }
    let s = ACH_TAIL.replace(&s, "").into_owned();

    // Keep words up to the first noise token (store numbers usually come right after
    // the name, with location after that).
    let mut words: Vec<&str> = Vec::new();
    for token in s.split(' ') {
        if is_noise(token) {
            if words.is_empty() {
                continue;
            }
            break;
        }
        words.push(token);
    }
    if words.is_empty() {
        return title_case(&canonical(description));
    }
    title_case(&words.join(" "))
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let lower = w.to_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_parses_and_is_ordered() {
        assert!(dictionary().len() > 50);
        assert_eq!(
            lookup("UBER EATS 8005928996", false).unwrap().name,
            "Uber Eats"
        );
        assert_eq!(
            lookup("UBER   TRIP      HELP.UBER.COM", false)
                .unwrap()
                .name,
            "Uber"
        );
        assert_eq!(
            lookup("AMZN Mktp US*AB12C34D5", false).unwrap().name,
            "Amazon"
        );
        assert_eq!(
            lookup("TRADER JOE S #552", false).unwrap().name,
            "Trader Joe's"
        );
        assert_eq!(lookup("NETFLIX.COM", false).unwrap().category, "Streaming");
    }

    #[test]
    fn whole_word_matching() {
        assert!(contains_word("BP#1234 MAIN ST", "BP"));
        assert!(!contains_word("BPAY TRANSFER", "BP"));
        assert!(!contains_word("TARGETED ADS", "TARGET"));
        assert!(contains_word("TARGET 00012345", "TARGET"));
        assert!(contains_word(
            "APPLE.COM/BILL 866-712-7753",
            "APPLE.COM/BILL"
        ));
    }

    #[test]
    fn direction_limited_entries() {
        assert_eq!(lookup("ACME CORP PAYROLL", true).unwrap().name, "Payroll");
        assert!(lookup("ACME CORP PAYROLL", false).is_none());
    }

    #[test]
    fn normalizes_unknown_merchants() {
        assert_eq!(
            normalize("SQ *BLUE BOTTLE COFFEE 0042 OAKLAND CA"),
            "Blue Bottle Coffee"
        );
        assert_eq!(normalize("TST* JOE'S PIZZA #12"), "Joe's Pizza");
        assert_eq!(
            normalize("PURCHASE AUTHORIZED ON 11/03 CORNER BAKERY 123 MAIN"),
            "Corner Bakery"
        );
        assert_eq!(
            normalize("EXAMPLE CORP DES:PAYROLL ID:XXXXX INDN:ALEX"),
            "Example Corp"
        );
        assert_eq!(
            normalize("LOCAL HARDWARE 00451 SPRINGFIELD"),
            "Local Hardware"
        );
        assert_eq!(
            normalize("12345678"),
            "12345678",
            "all noise falls back to the text"
        );
        assert_eq!(normalize("  "), "");
    }

    #[test]
    fn merchant_name_prefers_dictionary() {
        assert_eq!(
            merchant_name("PURCHASE AUTHORIZED ON 11/03 SAFEWAY #1234", false),
            "Safeway"
        );
        assert_eq!(merchant_name("SQ *BLUE BOTTLE 0042", false), "Blue Bottle");
    }
}
