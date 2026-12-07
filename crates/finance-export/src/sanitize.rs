//! Removing personal details from transaction text while keeping what the merchant is.
//!
//! Bank descriptions mix the useful part ("TRADER JOE'S") with things that identify
//! the account holder or where they live: store numbers, city and state, card and
//! account numbers, ACH reference IDs, the names on person-to-person payments
//! ("Zelle payment to …", BofA's "INDN:"), phone numbers and emails. Each word is
//! classified; identifying ones are dropped (numbers, IDs, locations) or replaced with
//! a placeholder where the gap matters to a reader ("Zelle payment to [person]").
//! Names the user lists (their own, family, street address, employer …) are removed
//! wherever they appear.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Redaction {
    /// A term from the user's private list.
    Name,
    /// The other person in a person-to-person payment, or an ACH individual name.
    Person,
    AccountNumber,
    Email,
    Phone,
    ReferenceId,
    /// Store numbers, zip codes, check numbers and other bare numbers.
    Number,
    /// City and state.
    Location,
}

impl Redaction {
    pub const ALL: [Redaction; 8] = [
        Redaction::Name,
        Redaction::Person,
        Redaction::AccountNumber,
        Redaction::Email,
        Redaction::Phone,
        Redaction::ReferenceId,
        Redaction::Number,
        Redaction::Location,
    ];

    /// What replaces the text; `None` drops it silently.
    fn placeholder(self) -> Option<&'static str> {
        match self {
            Redaction::Name => Some("[name]"),
            Redaction::Person => Some("[person]"),
            Redaction::AccountNumber => Some("[account]"),
            Redaction::Email => Some("[email]"),
            Redaction::Phone => Some("[phone]"),
            Redaction::ReferenceId | Redaction::Number | Redaction::Location => None,
        }
    }
}

/// A piece of the original text, for showing what was removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub text: String,
    pub redaction: Option<Redaction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub text: String,
    /// The original text, split into kept and redacted pieces.
    pub segments: Vec<Segment>,
}

impl Cleaned {
    pub fn changed(&self) -> bool {
        self.segments.iter().any(|s| s.redaction.is_some())
    }

    pub fn redactions(&self) -> impl Iterator<Item = Redaction> + '_ {
        self.segments.iter().filter_map(|s| s.redaction)
    }
}

pub struct Sanitizer {
    terms: Option<Regex>,
}

const STATES: &[&str] = &[
    "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "FL", "GA", "HI", "ID", "IL", "IN", "IA", "KS",
    "KY", "LA", "ME", "MD", "MA", "MI", "MN", "MS", "MO", "MT", "NE", "NV", "NH", "NJ", "NM", "NY",
    "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD", "TN", "TX", "UT", "VT", "VA", "WA", "WV",
    "WI", "WY", "DC", "PR",
];
/// First words of multi-word city names, removed along with the rest of the city.
const CITY_PREFIXES: &[&str] = &[
    "SAN", "SANTA", "LOS", "LAS", "NEW", "SAINT", "ST", "FORT", "FT", "EL", "SALT", "PALM", "WEST",
    "EAST", "NORTH", "SOUTH", "PORT", "MOUNT", "MT", "LAKE", "GRAND", "BATON", "LITTLE", "CEDAR",
    "COLORADO", "OKLAHOMA", "KANSAS", "JERSEY", "VIRGINIA", "ANN", "BOWLING", "SIOUX",
];
const STREET_TYPES: &[&str] = &[
    "ST", "STREET", "RD", "ROAD", "AVE", "AVENUE", "BLVD", "DR", "DRIVE", "LN", "LANE", "WAY",
    "CT", "COURT", "PL", "PLACE", "TER", "TERRACE", "PKWY", "HWY", "CIR", "SQ",
];
/// Trailing words after a city and state that say nothing on their own.
const TAIL_NOISE: &[&str] = &["USA", "US", "CARD"];
const P2P: &[&str] = &[
    "ZELLE",
    "VENMO",
    "CASH APP",
    "CASHAPP",
    "SQC*",
    "APPLE CASH",
    "POPMONEY",
];

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$").unwrap());
static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{1,2}/\d{1,2}(?:/\d{2,4})?$").unwrap());
static MONEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-?\$?-?(?:\d{1,3}(?:,\d{3})+|\d+)\.\d{2}$").unwrap());
static MASKED_ACCOUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:x{2,}|\*{2,}|…|\.{3}|x-?)\d{3,6}$").unwrap());
static PHONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\+?1[-.]?)?\(?\d{3}\)?[-.]\d{3}[-.]\d{4}$").unwrap());
static PHONE_AREA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(\d{3}\)$").unwrap());
static PHONE_LOCAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{3}-\d{4}[.,;]?$").unwrap());
static ID_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:id|conf|confirmation|ref|reference|trace|seq|auth|trn|txn|tran)(?:#|:|no\.?:?|num:?)").unwrap()
});

struct Token {
    start: usize,
    end: usize,
}

impl Sanitizer {
    /// `private_terms`: names, addresses and anything else to remove wherever it
    /// appears. Matched case-insensitively as whole words; two-word names also match
    /// reversed ("SMITH JOHN", "SMITH, JOHN") and run together ("JOHNSMITH").
    pub fn new(private_terms: &[String]) -> Self {
        let mut variants: Vec<String> = Vec::new();
        for term in private_terms {
            let words: Vec<String> = term
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|w| !w.is_empty())
                .map(regex::escape)
                .collect();
            if words.iter().map(String::len).sum::<usize>() < 2 {
                continue;
            }
            variants.push(words.join(r"[\s,.]+"));
            if words.len() >= 2 {
                variants.push(words.concat());
                if words.len() == 2 {
                    variants.push(format!(r"{}[\s,.]+{}", words[1], words[0]));
                }
            }
        }
        variants.sort_by_key(|v| std::cmp::Reverse(v.len()));
        variants.dedup();
        let terms = (!variants.is_empty())
            .then(|| Regex::new(&format!("(?i)(?:{})", variants.join("|"))).expect("escaped"));
        Sanitizer { terms }
    }

    /// Byte ranges where a private term appears as a whole word.
    pub fn term_spans(&self, text: &str) -> Vec<(usize, usize)> {
        let Some(re) = &self.terms else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut pos = 0;
        while pos <= text.len() {
            let Some(m) = re.find_at(text, pos) else {
                break;
            };
            let before = text[..m.start()].chars().next_back();
            let after = text[m.end()..].chars().next();
            let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            if boundary(before) && boundary(after) && m.end() > m.start() {
                out.push((m.start(), m.end()));
                pos = m.end();
            } else {
                // Retry one character later.
                pos = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
            }
        }
        out
    }

    /// Only the private-term pass, for user-made names (categories, tags).
    pub fn clean_terms_only(&self, text: &str) -> Cleaned {
        let spans = self.term_spans(text);
        let tokens = tokenize(text);
        let marks: Vec<Option<Redaction>> = tokens
            .iter()
            .map(|t| {
                spans
                    .iter()
                    .any(|&(s, e)| s < t.end && t.start < e)
                    .then_some(Redaction::Name)
            })
            .collect();
        assemble(text, &tokens, &marks)
    }

    pub fn clean(&self, text: &str) -> Cleaned {
        let tokens = tokenize(text);
        let words: Vec<&str> = tokens.iter().map(|t| &text[t.start..t.end]).collect();
        let upper: Vec<String> = words.iter().map(|w| w.to_uppercase()).collect();
        let mut marks: Vec<Option<Redaction>> = vec![None; tokens.len()];

        // 1. The user's private terms.
        for (s, e) in self.term_spans(text) {
            for (i, t) in tokens.iter().enumerate() {
                if s < t.end && t.start < e {
                    marks[i] = Some(Redaction::Name);
                }
            }
        }

        // 2. Emails and phone numbers ("(800) 555-0100" is two words).
        for i in 0..tokens.len() {
            let w = trim_punct(words[i]);
            if EMAIL.is_match(w) {
                marks[i].get_or_insert(Redaction::Email);
            } else if PHONE.is_match(w) {
                marks[i].get_or_insert(Redaction::Phone);
            } else if i + 1 < tokens.len()
                && PHONE_AREA.is_match(words[i])
                && PHONE_LOCAL.is_match(words[i + 1])
            {
                marks[i].get_or_insert(Redaction::Phone);
                marks[i + 1].get_or_insert(Redaction::Phone);
            }
        }

        // 3. Reference IDs ("ID:XXXXX", "Conf# a1b2c3", "CO ID: …") and ACH individual
        //    names ("INDN:JOHN SMITH CO ID:…").
        let mut i = 0;
        while i < tokens.len() {
            let u = &upper[i];
            if u.starts_with("INDN:") {
                marks[i].get_or_insert(Redaction::Person);
                let mut j = i + 1;
                while j < tokens.len() && !upper[j].contains(':') && upper[j] != "CO" && j - i <= 4
                {
                    marks[j].get_or_insert(Redaction::Person);
                    j += 1;
                }
                i = j;
                continue;
            }
            if ID_MARKER.is_match(u) {
                marks[i].get_or_insert(Redaction::ReferenceId);
                // A bare marker: the value is the next word.
                let bare = ID_MARKER.find(u).is_some_and(|m| m.end() == u.len());
                if bare && i + 1 < tokens.len() {
                    marks[i + 1].get_or_insert(Redaction::ReferenceId);
                }
                if i > 0 && ["CO", "WEB", "PPD", "CCD", "TEL"].contains(&upper[i - 1].as_str()) {
                    marks[i - 1].get_or_insert(Redaction::ReferenceId);
                }
                i += if bare { 2 } else { 1 };
                continue;
            }
            // Unit numbers: "APT 4", "STE 200", "UNIT B12".
            if ["APT", "APT.", "UNIT", "STE", "STE.", "SUITE"].contains(&u.as_str())
                && words
                    .get(i + 1)
                    .is_some_and(|n| n.chars().any(|c| c.is_ascii_digit()) || n.len() <= 2)
            {
                marks[i].get_or_insert(Redaction::Location);
                marks[i + 1].get_or_insert(Redaction::Location);
                i += 2;
                continue;
            }
            if u == "REF"
                && words
                    .get(i + 1)
                    .is_some_and(|n| n.starts_with('#') || n.chars().any(|c| c.is_ascii_digit()))
            {
                marks[i].get_or_insert(Redaction::ReferenceId);
                marks[i + 1].get_or_insert(Redaction::ReferenceId);
                i += 2;
                continue;
            }
            i += 1;
        }

        // 4. The other person in a person-to-person payment.
        let joined = upper.join(" ");
        if let Some(p2p_at) = P2P.iter().filter_map(|k| joined.find(k)).min() {
            let first = token_at(&upper, p2p_at);
            // "… payment to NAME", "… from NAME"
            if let Some(k) = (first..tokens.len()).find(|&k| upper[k] == "TO" || upper[k] == "FROM")
            {
                mark_person_run(&mut marks, &upper, k + 1);
            }
            // "VENMO *NAME", "CASH APP*NAME"
            for k in first..tokens.len() {
                if upper[k].ends_with('*') && k + 1 < tokens.len() {
                    mark_person_run(&mut marks, &upper, k + 1);
                    break;
                }
            }
            // Chase: "Zelle Transfer Conf# T0ABC123; Smith, John"
            if let Some(k) = (first..tokens.len()).find(|&k| upper[k].ends_with(';')) {
                for mark in marks.iter_mut().skip(k + 1) {
                    mark.get_or_insert(Redaction::Person);
                }
            }
        }

        // 5. Street addresses: a house number, up to three words, a street type.
        for i in 0..tokens.len() {
            let w = trim_punct(words[i]);
            let house = (1..=6).contains(&w.len())
                && w.chars().next().is_some_and(|c| c.is_ascii_digit())
                && w.chars().filter(|c| !c.is_ascii_digit()).count() <= 1;
            if !house || marks[i].is_some() {
                continue;
            }
            if let Some(j) = (i + 1..tokens.len().min(i + 5))
                .find(|&j| STREET_TYPES.contains(&trim_punct(&upper[j])))
            {
                if (i..=j).all(|k| marks[k].is_none()) {
                    for mark in &mut marks[i..=j] {
                        *mark = Some(Redaction::Location);
                    }
                }
            }
        }

        // 6. Numbers and codes.
        for i in 0..tokens.len() {
            if marks[i].is_some() {
                continue;
            }
            marks[i] = classify_code(trim_punct(words[i]));
        }

        // 7. City and state at the end ("SHELL OIL 57444 SPRINGFIELD IL", "… IL USA").
        let kept: Vec<usize> = (0..tokens.len()).filter(|&i| marks[i].is_none()).collect();
        let mut end = kept.len();
        while end > 0 && {
            let u = trim_punct(&upper[kept[end - 1]]);
            TAIL_NOISE.contains(&u) || DATE.is_match(u)
        } {
            end -= 1;
        }
        if end >= 2 {
            let state_word = trim_punct(words[kept[end - 1]]);
            let is_state = state_word.len() == 2
                && state_word.chars().all(|c| c.is_ascii_uppercase())
                && STATES.contains(&state_word);
            let city = trim_punct(&upper[kept[end - 2]]);
            // The city sits right before the state, with nothing removed in between.
            // A state code right after an ordinary word that can't be a city ("ENDING
            // IN") is just a word.
            // Zip codes between them don't count ("SAN FRANCISCO 94103 CA").
            let between_ok = |a: usize, b: usize| {
                (a + 1..b)
                    .all(|k| matches!(marks[k], Some(Redaction::Number | Redaction::Location)))
            };
            let adjacent = between_ok(kept[end - 2], kept[end - 1]);
            let city_ok = adjacent
                && city
                    .chars()
                    .all(|c| c.is_alphabetic() || ".-'/&".contains(c))
                && city.chars().any(char::is_alphabetic)
                && city != "ENDING";
            if is_state && (city_ok || !adjacent) {
                let mut from = end - 1;
                if end >= 3 && city_ok {
                    from = end - 2;
                    if end >= 4
                        && between_ok(kept[end - 3], kept[end - 2])
                        && CITY_PREFIXES.contains(&trim_punct(&upper[kept[end - 3]]))
                    {
                        from = end - 3;
                    }
                }
                for &k in &kept[from..] {
                    marks[k] = Some(Redaction::Location);
                }
            }
        }

        assemble(text, &tokens, &marks)
    }
}

/// Words split on whitespace and after '*' ("MKTPL*ZX81Q" → "MKTPL*", "ZX81Q").
fn tokenize(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push(Token { start: s, end: i });
            }
        } else {
            if start.is_none() {
                start = Some(i);
            }
            if c == '*' {
                out.push(Token {
                    start: start.take().unwrap(),
                    end: i + 1,
                });
            }
        }
    }
    if let Some(s) = start {
        out.push(Token {
            start: s,
            end: text.len(),
        });
    }
    out
}

fn trim_punct(w: &str) -> &str {
    w.trim_matches(|c: char| {
        matches!(
            c,
            ',' | ';' | '(' | ')' | '[' | ']' | '"' | '\'' | '.' | ':'
        )
    })
}

/// Index of the token containing byte offset `at` of the space-joined words.
fn token_at(upper: &[String], at: usize) -> usize {
    let mut pos = 0;
    for (i, u) in upper.iter().enumerate() {
        if at < pos + u.len() + 1 {
            return i;
        }
        pos += u.len() + 1;
    }
    upper.len().saturating_sub(1)
}

/// A name: up to four words, stopping at numbers, IDs and connecting words.
fn mark_person_run(marks: &mut [Option<Redaction>], upper: &[String], from: usize) {
    const STOP: &[&str] = &["ON", "FOR", "VIA", "-", "CONF#", "REF", "ID", "WEB", "MEMO"];
    for k in from..upper.len().min(from + 4) {
        let u = upper[k].as_str();
        if marks[k].is_some()
            || STOP.contains(&u)
            || u.chars().any(|c| c.is_ascii_digit())
            || ID_MARKER.is_match(u)
        {
            break;
        }
        marks[k] = Some(Redaction::Person);
        if u.ends_with(';') {
            break;
        }
    }
}

/// Numbers, card numbers and reference codes; `None` keeps the word.
fn classify_code(w: &str) -> Option<Redaction> {
    if w.is_empty() || DATE.is_match(w) || MONEY.is_match(w) {
        return None;
    }
    if MASKED_ACCOUNT.is_match(w) {
        return Some(Redaction::AccountNumber);
    }
    let digits = w.chars().filter(char::is_ascii_digit).count();
    let letters = w.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 {
        return match digits {
            12..=19 => Some(Redaction::AccountNumber),
            20.. => Some(Redaction::ReferenceId),
            3.. => Some(Redaction::Number),
            1.. if w.starts_with('#') => Some(Redaction::Number),
            _ => None,
        };
    }
    if digits >= 4 || (digits >= 3 && w.len() >= 6) {
        return Some(Redaction::ReferenceId);
    }
    None
}

/// The cleaned text and the original split into pieces.
fn assemble(text: &str, tokens: &[Token], marks: &[Option<Redaction>]) -> Cleaned {
    fn push(segments: &mut Vec<Segment>, s: &str, r: Option<Redaction>) {
        if s.is_empty() {
            return;
        }
        match segments.last_mut() {
            Some(last) if last.redaction == r => last.text.push_str(s),
            _ => segments.push(Segment {
                text: s.to_string(),
                redaction: r,
            }),
        }
    }
    let mut segments: Vec<Segment> = Vec::new();
    let mut out = String::new();
    let mut last_placeholder: Option<&str> = None;
    let mut prev_end = 0;
    for (t, mark) in tokens.iter().zip(marks) {
        let gap = &text[prev_end..t.start];
        // A gap between two words removed for the same reason belongs to the removal.
        let joins = mark.is_some() && segments.last().is_some_and(|s| s.redaction == *mark);
        push(&mut segments, gap, if joins { *mark } else { None });
        push(&mut segments, &text[t.start..t.end], *mark);
        prev_end = t.end;

        match mark {
            None => {
                if !gap.is_empty() {
                    out.push(' ');
                }
                out.push_str(&text[t.start..t.end]);
                last_placeholder = None;
            }
            Some(r) => {
                if let Some(p) = r.placeholder() {
                    if last_placeholder != Some(p) {
                        if !out.is_empty() && !gap.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(p);
                        last_placeholder = Some(p);
                    }
                }
            }
        }
    }
    if prev_end < text.len() {
        push(&mut segments, &text[prev_end..], None);
    }

    let mut cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let trimmed = cleaned
            .trim_end_matches([' ', '-', ',', ';', '#', '*', ':', '/'])
            .to_string();
        if trimmed == cleaned {
            break;
        }
        cleaned = trimmed;
    }
    if cleaned.is_empty() && !text.trim().is_empty() {
        cleaned = "[redacted]".into();
    }
    Cleaned {
        text: cleaned,
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        Sanitizer::new(&[]).clean(text).text
    }

    #[test]
    fn keeps_merchants_drops_store_numbers_and_locations() {
        let cases = [
            (
                "TRADER JOE S #552 SPRINGFIELD IL         11/02",
                "TRADER JOE S",
            ),
            ("SHELL OIL 57444 SPRINGFIELD IL", "SHELL OIL"),
            ("STARBUCKS STORE 00812 SAN FRANCISCO CA", "STARBUCKS STORE"),
            ("UBER *TRIP HELP.UBER.COM CA", "UBER *TRIP"),
            ("AMAZON MKTPL*ZX81Q AMZN.COM/BILL WA", "AMAZON MKTPL*ZX81Q"),
            ("AMZN Mktp US*2K4AB1C23", "AMZN Mktp US"),
            ("NETFLIX.COM", "NETFLIX.COM"),
            ("SPOTIFY USA", "SPOTIFY USA"),
            ("7-ELEVEN 35812", "7-ELEVEN"),
            ("Monthly Maintenance Fee", "Monthly Maintenance Fee"),
            ("Check #1042", "Check"),
            (
                "Purchase authorized on 11/01 Coffee Corner Springfield IL S000000000 Card 0000",
                "Purchase authorized on 11/01 Coffee Corner",
            ),
            (
                "CHECKCARD 1001 TRADER JOE'S #552 SPRINGFIELD IL 24000000000000000000001",
                "CHECKCARD TRADER JOE'S",
            ),
            ("PAYMENT - THANK YOU", "PAYMENT - THANK YOU"),
            ("TARGET 00012345 NEW YORK NY", "TARGET"),
            ("RENT 12 ELM RD APT 4", "RENT"),
            (
                "UBER *TRIP HELP.UBER.COM 1455 MARKET ST SAN FRANCISCO 94103 CA USA",
                "UBER *TRIP HELP.UBER.COM",
            ),
            ("SUITE B OFFICE RENT", "OFFICE RENT"),
        ];
        for (raw, want) in cases {
            assert_eq!(clean(raw), want, "{raw}");
        }
    }

    #[test]
    fn removes_people_ids_and_contact_details() {
        let cases = [
            (
                "EXAMPLE CORP DES:PAYROLL ID:XXXXX INDN:ALEX EXAMPLE CO ID:XXXXX PPD",
                "EXAMPLE CORP DES:PAYROLL [person] PPD",
            ),
            (
                "Zelle payment to SAMPLE FRIEND Conf# a1b2c3",
                "Zelle payment to [person]",
            ),
            (
                "Zelle payment from Sam Q Friend for rent",
                "Zelle payment from [person] for rent",
            ),
            (
                "Zelle Transfer Conf# T0ABC123; Smith, John",
                "Zelle Transfer [person]",
            ),
            ("VENMO *JOHN SMITH", "VENMO *[person]"),
            ("CASH APP*SAM FRIEND 4871 CA", "CASH APP*[person]"),
            (
                "VENMO PAYMENT 1023456789 WEB ID: 3264681992",
                "VENMO PAYMENT",
            ),
            (
                "Online Banking payment to CRD 0000 Confirmation# 12345",
                "Online Banking payment to CRD",
            ),
            (
                "Online Transfer From Savings Ref #IB0Q2",
                "Online Transfer From Savings",
            ),
            ("PAYMENT FROM 4111111111111111", "PAYMENT FROM [account]"),
            ("XXXX1234 PAYMENT", "[account] PAYMENT"),
            (
                "Call (800) 555-0100 or 800-555-0199",
                "Call [phone] or [phone]",
            ),
            ("Refund to someone@example.com", "Refund to [email]"),
            (
                "ACH DEPOSIT INTERNET TRANSFER FROM ACCOUNT ENDING IN 0000",
                "ACH DEPOSIT INTERNET TRANSFER FROM ACCOUNT ENDING IN",
            ),
        ];
        for (raw, want) in cases {
            assert_eq!(clean(raw), want, "{raw}");
        }
    }

    #[test]
    fn private_terms_match_whole_words_in_any_order() {
        let s = Sanitizer::new(&["Alex Example".into(), "100 Main St".into(), "x".into()]);
        assert_eq!(
            s.clean("TRANSFER TO EXAMPLE ALEX").text,
            "TRANSFER TO [name]"
        );
        assert_eq!(
            s.clean("TRANSFER TO EXAMPLE, ALEX").text,
            "TRANSFER TO [name]"
        );
        assert_eq!(s.clean("PAYPAL *ALEXEXAMPLE").text, "PAYPAL *[name]");
        assert_eq!(s.clean("Rent for 100 main st.").text, "Rent for [name]");
        // Not inside other words, and one-letter terms are ignored.
        assert_eq!(s.clean("ALEXANDER EXAMPLES").text, "ALEXANDER EXAMPLES");
        assert_eq!(
            s.clean_terms_only("Gifts for Alex Example").text,
            "Gifts for [name]"
        );
    }

    #[test]
    fn segments_rebuild_the_original() {
        let s = Sanitizer::new(&["Sam Friend".into()]);
        for raw in [
            "Zelle payment to SAM FRIEND Conf# a1b2c3",
            "  SHELL OIL 57444 SPRINGFIELD IL ",
            "AMZN Mktp US*2K4AB1C23",
        ] {
            let c = s.clean(raw);
            let rebuilt: String = c.segments.iter().map(|g| g.text.as_str()).collect();
            assert_eq!(rebuilt, raw);
            assert!(c.changed());
        }
        let c = s.clean("Zelle payment to SAM FRIEND Conf# a1b2c3");
        assert_eq!(
            c.segments
                .iter()
                .map(|g| (g.text.as_str(), g.redaction))
                .collect::<Vec<_>>(),
            [
                ("Zelle payment to ", None),
                ("SAM FRIEND", Some(Redaction::Name)),
                (" ", None),
                ("Conf# a1b2c3", Some(Redaction::ReferenceId)),
            ]
        );
    }

    /// No card- or account-length number survives, however it is written.
    #[test]
    fn no_long_number_survives() {
        let long_digits = Regex::new(r"\d(?:[ -]?\d){8,}").unwrap();
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let s = Sanitizer::new(&[]);
        for _ in 0..2000 {
            let len = 12 + (next() % 8) as usize;
            let n: String = (0..len)
                .map(|_| char::from(b'0' + (next() % 10) as u8))
                .collect();
            let grouped: String = n
                .as_bytes()
                .chunks(4)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join(if next() % 2 == 0 { " " } else { "-" });
            let forms = [
                n.clone(),
                grouped,
                format!("#{n}"),
                format!("REF{n}"),
                format!("x{}", &n[n.len() - 4..]),
                format!("ACCT:{n}"),
                format!("({n})"),
            ];
            for f in forms {
                let text = format!("PAYMENT TO CARD {f} THANK YOU");
                let out = s.clean(&text).text;
                assert!(!long_digits.is_match(&out), "{text} -> {out}");
                assert!(!out.contains(&n[n.len() - 4..]), "{text} -> {out}");
            }
        }
    }
}
