//! Categories, tags, rules and the categorization pipeline.
//!
//! Order of precedence for a transaction's category:
//! 1. set manually by the user (never overwritten by re-running rules),
//! 2. the user's rules, by priority,
//! 3. its type: interest and fees have fixed categories,
//! 4. the built-in merchant dictionary,
//! 5. the bank's own category label from the export.
//!
//! Transfers and card payments get no category unless a rule gives them one: moving
//! money between accounts isn't spending.

use std::collections::HashMap;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::merchant;
use crate::model::{string_enum, Id, TransactionKind};
use crate::money::Money;
use crate::transaction::Direction;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: Id,
    pub parent_id: Option<Id>,
    pub name: String,
    pub is_income: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryInput {
    pub parent_id: Option<Id>,
    pub name: String,
    #[serde(default)]
    pub is_income: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: Id,
    pub name: String,
}

string_enum!(
    /// How a rule's text is compared with a transaction's description.
    MatchMode, "match mode" {
        Contains => "contains",
        StartsWith => "starts_with",
        Equals => "equals",
        Regex => "regex",
    }
);

string_enum!(
    /// Where a transaction's category came from.
    CategorySource, "category source" {
        Manual => "manual",
        Rule => "rule",
        Kind => "kind",
        Merchant => "merchant",
        Bank => "bank",
    }
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub match_text: String,
    pub match_mode: MatchMode,
    /// Only transactions in this account.
    #[serde(default)]
    pub account_id: Option<Id>,
    #[serde(default)]
    pub direction: Option<Direction>,
    /// Bounds on the absolute amount.
    #[serde(default)]
    pub min_amount: Option<Money>,
    #[serde(default)]
    pub max_amount: Option<Money>,
    #[serde(default)]
    pub set_category_id: Option<Id>,
    #[serde(default)]
    pub set_kind: Option<TransactionKind>,
    #[serde(default)]
    pub set_merchant: Option<String>,
    #[serde(default)]
    pub add_tag_id: Option<Id>,
}

fn default_priority() -> i64 {
    100
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: Id,
    #[serde(flatten)]
    pub input: RuleInput,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RuleError {
    #[error("the text to match is required")]
    EmptyMatch,
    #[error("invalid regular expression: {0}")]
    BadRegex(String),
    #[error("a rule needs at least one action (category, type, merchant name or tag)")]
    NoAction,
}

impl RuleInput {
    pub fn normalized(mut self) -> Result<Self, RuleError> {
        self.match_text = self.match_text.trim().to_string();
        if self.match_text.is_empty() {
            return Err(RuleError::EmptyMatch);
        }
        self.name = self
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        self.set_merchant = self
            .set_merchant
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        if self.set_category_id.is_none()
            && self.set_kind.is_none()
            && self.set_merchant.is_none()
            && self.add_tag_id.is_none()
        {
            return Err(RuleError::NoAction);
        }
        compile_matcher(&self)?;
        Ok(self)
    }
}

enum Matcher {
    Text(String),
    Regex(Regex),
}

fn compile_matcher(rule: &RuleInput) -> Result<Matcher, RuleError> {
    Ok(match rule.match_mode {
        MatchMode::Regex => Matcher::Regex(
            RegexBuilder::new(&rule.match_text)
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()
                .map_err(|e| RuleError::BadRegex(e.to_string()))?,
        ),
        _ => Matcher::Text(merchant::canonical(&rule.match_text)),
    })
}

struct CompiledRule {
    rule: Rule,
    matcher: Matcher,
}

impl CompiledRule {
    fn text_matches(&self, text: &str) -> bool {
        match (&self.matcher, self.rule.input.match_mode) {
            (Matcher::Regex(re), _) => re.is_match(text),
            (Matcher::Text(t), MatchMode::Contains) => text.contains(t.as_str()),
            (Matcher::Text(t), MatchMode::StartsWith) => text.starts_with(t.as_str()),
            (Matcher::Text(t), _) => text == t,
        }
    }

    fn matches(&self, tx: &TxContext<'_>, canonical_desc: &str, canonical_merchant: &str) -> bool {
        let r = &self.rule.input;
        if r.account_id.is_some_and(|a| a != tx.account_id) {
            return false;
        }
        match r.direction {
            Some(Direction::Inflow) if !tx.amount.is_positive() => return false,
            Some(Direction::Outflow) if !tx.amount.is_negative() => return false,
            _ => {}
        }
        let abs = tx.amount.abs();
        if r.min_amount.is_some_and(|m| abs < m.abs())
            || r.max_amount.is_some_and(|m| abs > m.abs())
        {
            return false;
        }
        // Match either the raw description or the cleaned merchant name.
        self.text_matches(canonical_desc) || self.text_matches(canonical_merchant)
    }
}

/// What the categorizer needs to know about a transaction.
#[derive(Debug, Clone)]
pub struct TxContext<'a> {
    pub account_id: Id,
    pub amount: Money,
    pub raw_description: &'a str,
    pub kind: TransactionKind,
    pub bank_category: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Categorization {
    pub merchant: String,
    pub category: Option<(Id, CategorySource)>,
    /// Set only when a rule changes the type.
    pub kind: Option<TransactionKind>,
    pub tag_ids: Vec<Id>,
}

pub struct Categorizer {
    rules: Vec<CompiledRule>,
    by_name: HashMap<String, Id>,
}

impl Categorizer {
    /// Disabled rules are dropped; the rest run in priority order (lowest first).
    pub fn new(mut rules: Vec<Rule>, categories: &[Category]) -> Result<Self, RuleError> {
        rules.retain(|r| r.input.enabled);
        rules.sort_by_key(|r| (r.input.priority, r.id));
        let rules = rules
            .into_iter()
            .map(|rule| {
                Ok(CompiledRule {
                    matcher: compile_matcher(&rule.input)?,
                    rule,
                })
            })
            .collect::<Result<_, RuleError>>()?;
        let by_name = categories
            .iter()
            .map(|c| (c.name.to_lowercase(), c.id))
            .collect();
        Ok(Categorizer { rules, by_name })
    }

    /// Whether any enabled rule matches (used to preview a rule's reach).
    pub fn any_rule_matches(&self, tx: &TxContext<'_>) -> bool {
        let canonical_desc = merchant::canonical(tx.raw_description);
        let auto_merchant = merchant::merchant_name(tx.raw_description, tx.amount.is_positive());
        let canonical_merchant = merchant::canonical(&auto_merchant);
        self.rules
            .iter()
            .any(|r| r.matches(tx, &canonical_desc, &canonical_merchant))
    }

    fn named(&self, name: &str) -> Option<Id> {
        self.by_name.get(&name.to_lowercase()).copied()
    }

    pub fn categorize(&self, tx: &TxContext<'_>) -> Categorization {
        let inflow = tx.amount.is_positive();
        let canonical_desc = merchant::canonical(tx.raw_description);
        let dict = merchant::lookup(tx.raw_description, inflow);
        let auto_merchant = dict
            .map(|e| e.name.clone())
            .unwrap_or_else(|| merchant::normalize(tx.raw_description));
        let canonical_merchant = merchant::canonical(&auto_merchant);

        // Each action comes from the first matching rule that sets it; tags accumulate.
        let mut merchant_name = None;
        let mut rule_category = None;
        let mut kind = None;
        let mut tag_ids = Vec::new();
        for r in self
            .rules
            .iter()
            .filter(|r| r.matches(tx, &canonical_desc, &canonical_merchant))
        {
            let i = &r.rule.input;
            merchant_name = merchant_name.or_else(|| i.set_merchant.clone());
            rule_category = rule_category.or(i.set_category_id);
            kind = kind.or(i.set_kind);
            if let Some(t) = i.add_tag_id {
                if !tag_ids.contains(&t) {
                    tag_ids.push(t);
                }
            }
        }

        let effective_kind = kind.unwrap_or(tx.kind);
        let category = if let Some(id) = rule_category {
            Some((id, CategorySource::Rule))
        } else if matches!(
            effective_kind,
            TransactionKind::Transfer | TransactionKind::Payment
        ) {
            None
        } else if let Some(id) = self.kind_category(effective_kind, inflow) {
            Some((id, CategorySource::Kind))
        } else if let Some(id) = dict.and_then(|e| self.named(&e.category)) {
            Some((id, CategorySource::Merchant))
        } else {
            tx.bank_category
                .and_then(bank_category_to_seeded)
                .and_then(|name| self.named(name))
                .map(|id| (id, CategorySource::Bank))
        };

        Categorization {
            merchant: merchant_name.unwrap_or(auto_merchant),
            category,
            kind,
            tag_ids,
        }
    }

    fn kind_category(&self, kind: TransactionKind, inflow: bool) -> Option<Id> {
        match kind {
            TransactionKind::Interest if inflow => self.named("Interest income"),
            TransactionKind::Interest => self.named("Interest charges"),
            TransactionKind::Fee => self.named("Fees & charges"),
            _ => None,
        }
    }
}

/// Translate a bank's category label (Chase, Capital One, Discover, Apple Card …) to a
/// seeded category name.
pub fn bank_category_to_seeded(label: &str) -> Option<&'static str> {
    let l = label.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    Some(if has(&["grocer", "supermarket"]) {
        "Groceries"
    } else if has(&[
        "restaurant",
        "dining",
        "food & drink",
        "food and drink",
        "fast food",
    ]) {
        "Restaurants & takeout"
    } else if has(&["gas", "fuel"]) {
        "Gas & fuel"
    } else if has(&["airfare", "airline", "flight"]) {
        "Flights"
    } else if has(&["lodging", "hotel"]) {
        "Lodging"
    } else if has(&["travel"]) {
        "Other travel"
    } else if has(&["entertainment"]) {
        "Entertainment"
    } else if has(&["phone", "cable", "internet"]) {
        "Phone & internet"
    } else if has(&["utilities", "bills"]) {
        "Utilities"
    } else if has(&["pharmac", "drug"]) {
        "Pharmacy"
    } else if has(&["health", "medical"]) {
        "Medical"
    } else if has(&["automotive", "auto "]) {
        "Auto & maintenance"
    } else if has(&["merchandise", "shopping"]) {
        "General merchandise"
    } else if has(&["home"]) {
        "Home & garden"
    } else if has(&["education"]) {
        "Education"
    } else if has(&["gift", "donation", "charit"]) {
        "Gifts & donations"
    } else if has(&["personal"]) {
        "Personal care"
    } else if has(&["fee"]) {
        "Fees & charges"
    } else if has(&["insurance"]) {
        "Insurance"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn categories() -> Vec<Category> {
        [
            "Groceries",
            "Restaurants & takeout",
            "Streaming",
            "Rideshare & taxi",
            "Interest charges",
            "Fees & charges",
            "Paycheck",
            "Gas & fuel",
            "Coffee",
            "Interest income",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| Category {
            id: i as Id + 1,
            parent_id: None,
            name: n.to_string(),
            is_income: false,
        })
        .collect()
    }

    fn id(name: &str) -> Id {
        categories()
            .into_iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
    }

    fn tx(desc: &str, cents: i64, kind: TransactionKind) -> TxContext<'_> {
        TxContext {
            account_id: 1,
            amount: Money::from_cents(cents),
            raw_description: desc,
            kind,
            bank_category: None,
        }
    }

    fn rule(id: Id, text: &str, mode: MatchMode) -> Rule {
        Rule {
            id,
            input: RuleInput {
                name: None,
                priority: 100,
                enabled: true,
                match_text: text.into(),
                match_mode: mode,
                account_id: None,
                direction: None,
                min_amount: None,
                max_amount: None,
                set_category_id: None,
                set_kind: None,
                set_merchant: None,
                add_tag_id: None,
            },
        }
    }

    #[test]
    fn dictionary_kind_and_bank_fallbacks() {
        let c = Categorizer::new(vec![], &categories()).unwrap();
        let r = c.categorize(&tx("NETFLIX.COM", -1549, TransactionKind::Purchase));
        assert_eq!(r.merchant, "Netflix");
        assert_eq!(
            r.category,
            Some((id("Streaming"), CategorySource::Merchant))
        );

        let r = c.categorize(&tx(
            "PURCHASE INTEREST CHARGE",
            -1834,
            TransactionKind::Interest,
        ));
        assert_eq!(
            r.category,
            Some((id("Interest charges"), CategorySource::Kind))
        );

        let r = c.categorize(&tx(
            "AUTOMATIC PAYMENT - THANK",
            125000,
            TransactionKind::Payment,
        ));
        assert_eq!(r.category, None, "payments are not spending");

        let mut t = tx("LOCAL MARKET 0042", -2210, TransactionKind::Purchase);
        t.bank_category = Some("Groceries");
        let r = c.categorize(&t);
        assert_eq!(r.merchant, "Local Market");
        assert_eq!(r.category, Some((id("Groceries"), CategorySource::Bank)));

        let r = c.categorize(&tx("ACME CORP PAYROLL", 310000, TransactionKind::Deposit));
        assert_eq!(r.category, Some((id("Paycheck"), CategorySource::Merchant)));

        let r = c.categorize(&tx("MYSTERY VENDOR", -100, TransactionKind::Purchase));
        assert_eq!(r.category, None);
    }

    #[test]
    fn rules_win_and_accumulate() {
        let mut coffee = rule(1, "blue bottle", MatchMode::Contains);
        coffee.input.set_category_id = Some(id("Coffee"));
        coffee.input.set_merchant = Some("Blue Bottle Coffee".into());
        let mut tag = rule(2, "^SQ \\*", MatchMode::Regex);
        tag.input.add_tag_id = Some(7);
        tag.input.set_category_id = Some(id("Groceries")); // lower priority than rule 1
        tag.input.priority = 200;
        let c = Categorizer::new(vec![tag, coffee], &categories()).unwrap();

        let r = c.categorize(&tx("SQ *BLUE BOTTLE 0042", -650, TransactionKind::Purchase));
        assert_eq!(r.merchant, "Blue Bottle Coffee");
        assert_eq!(r.category, Some((id("Coffee"), CategorySource::Rule)));
        assert_eq!(r.tag_ids, vec![7]);
    }

    #[test]
    fn rule_conditions() {
        let mut big = rule(1, "AMAZON", MatchMode::Contains);
        big.input.min_amount = Some(Money::from_cents(-10_000)); // magnitude
        big.input.direction = Some(Direction::Outflow);
        big.input.account_id = Some(1);
        big.input.add_tag_id = Some(3);
        let c = Categorizer::new(vec![big], &categories()).unwrap();

        assert_eq!(
            c.categorize(&tx("AMZN Mktp US*1", -15_000, TransactionKind::Purchase))
                .tag_ids,
            vec![3],
            "matches via the merchant name Amazon"
        );
        assert!(c
            .categorize(&tx("AMAZON", -5_000, TransactionKind::Purchase))
            .tag_ids
            .is_empty());
        assert!(c
            .categorize(&tx("AMAZON", 15_000, TransactionKind::Refund))
            .tag_ids
            .is_empty());
        let mut other_account = tx("AMAZON", -15_000, TransactionKind::Purchase);
        other_account.account_id = 2;
        assert!(c.categorize(&other_account).tag_ids.is_empty());
    }

    #[test]
    fn rule_can_reclassify_transfers() {
        let mut venmo = rule(1, "VENMO", MatchMode::StartsWith);
        venmo.input.set_kind = Some(TransactionKind::Purchase);
        let c = Categorizer::new(vec![venmo], &categories()).unwrap();
        let r = c.categorize(&tx("VENMO PAYMENT 1234", -2000, TransactionKind::Payment));
        assert_eq!(r.kind, Some(TransactionKind::Purchase));
    }

    #[test]
    fn disabled_rules_and_validation() {
        let mut off = rule(1, "NETFLIX", MatchMode::Equals);
        off.input.set_category_id = Some(id("Coffee"));
        off.input.enabled = false;
        let c = Categorizer::new(vec![off], &categories()).unwrap();
        assert_eq!(
            c.categorize(&tx("NETFLIX", -1, TransactionKind::Purchase))
                .category
                .unwrap()
                .1,
            CategorySource::Merchant
        );

        assert_eq!(
            rule(1, "  ", MatchMode::Contains).input.normalized(),
            Err(RuleError::EmptyMatch)
        );
        assert_eq!(
            rule(1, "x", MatchMode::Contains).input.normalized(),
            Err(RuleError::NoAction)
        );
        let mut bad = rule(1, "(unclosed", MatchMode::Regex);
        bad.input.add_tag_id = Some(1);
        assert!(matches!(
            bad.input.normalized(),
            Err(RuleError::BadRegex(_))
        ));
    }

    #[test]
    fn bank_labels() {
        assert_eq!(
            bank_category_to_seeded("Food & Drink"),
            Some("Restaurants & takeout")
        );
        assert_eq!(
            bank_category_to_seeded("Gas/Automotive"),
            Some("Gas & fuel")
        );
        assert_eq!(
            bank_category_to_seeded("Bills & Utilities"),
            Some("Utilities")
        );
        assert_eq!(bank_category_to_seeded("Payment/Credit"), None);
    }
}
