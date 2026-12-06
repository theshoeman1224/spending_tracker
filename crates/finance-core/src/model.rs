//! Domain types shared by storage, importers, export and the UI layer.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::money::Money;

pub type Id = i64;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("unknown {kind}: {value:?}")]
pub struct UnknownVariant {
    pub kind: &'static str,
    pub value: String,
}

/// Generates a string-backed enum with `as_str`, `FromStr`, `Display`, `ALL` and
/// snake_case serde, so the DB, the JSON API and the UI all use the same spellings.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident, $label:literal { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ::serde::Serialize, ::serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = $crate::model::UnknownVariant;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($text => Ok($name::$variant),)+
                    other => Err($crate::model::UnknownVariant { kind: $label, value: other.to_string() }),
                }
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}
pub(crate) use string_enum;

string_enum!(
    /// What sort of account this is; drives sign interpretation and which views show it.
    AccountKind, "account kind" {
        Checking => "checking",
        Savings => "savings",
        CreditCard => "credit_card",
        Loan => "loan",
        Investment => "investment",
        Cash => "cash",
    }
);

impl AccountKind {
    /// Liabilities carry a balance owed (credit cards, loans).
    pub fn is_liability(self) -> bool {
        matches!(self, AccountKind::CreditCard | AccountKind::Loan)
    }
}

string_enum!(
    /// Classification of a single transaction.
    TransactionKind, "transaction kind" {
        Purchase => "purchase",
        Deposit => "deposit",
        Withdrawal => "withdrawal",
        Transfer => "transfer",
        Payment => "payment",
        Interest => "interest",
        Fee => "fee",
        Refund => "refund",
        Other => "other",
    }
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Institution {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: Id,
    pub institution_id: Option<Id>,
    pub institution_name: Option<String>,
    pub name: String,
    pub kind: AccountKind,
    /// Last four digits only. Full account numbers are never stored.
    pub last4: Option<String>,
    /// Short display / export alias such as "Amex Gold".
    pub alias: Option<String>,
    pub currency: String,
    pub opening_balance: Money,
    pub opening_date: Option<NaiveDate>,
    pub archived: bool,
    pub created_at: DateTime<Utc>,
    /// Opening balance plus every transaction posted after `opening_date`
    /// (all transactions when there is no opening date).
    pub current_balance: Money,
    pub transaction_count: i64,
    pub last_transaction_date: Option<NaiveDate>,
}

/// Input for creating or fully updating an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInput {
    /// Existing institution, or `None` to use / create `institution_name`.
    pub institution_id: Option<Id>,
    pub institution_name: Option<String>,
    pub name: String,
    pub kind: AccountKind,
    pub last4: Option<String>,
    pub alias: Option<String>,
    #[serde(default = "default_currency")]
    pub currency: String,
    #[serde(default)]
    pub opening_balance: Money,
    pub opening_date: Option<NaiveDate>,
}

fn default_currency() -> String {
    "USD".to_string()
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("account name is required")]
    EmptyName,
    #[error("last4 must be exactly 4 digits")]
    BadLast4,
    #[error("currency must be a 3-letter ISO code")]
    BadCurrency,
}

impl AccountInput {
    /// Trim fields, drop empty optionals, and check invariants.
    pub fn normalized(mut self) -> Result<Self, ValidationError> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            return Err(ValidationError::EmptyName);
        }
        self.institution_name = non_empty(self.institution_name);
        self.alias = non_empty(self.alias);
        self.last4 = non_empty(self.last4);
        if let Some(l4) = &self.last4 {
            if l4.len() != 4 || !l4.chars().all(|c| c.is_ascii_digit()) {
                return Err(ValidationError::BadLast4);
            }
        }
        self.currency = self.currency.trim().to_ascii_uppercase();
        if self.currency.len() != 3 || !self.currency.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(ValidationError::BadCurrency);
        }
        Ok(self)
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> AccountInput {
        AccountInput {
            institution_id: None,
            institution_name: Some("  Chase ".into()),
            name: " Sapphire ".into(),
            kind: AccountKind::CreditCard,
            last4: Some("1234".into()),
            alias: Some("".into()),
            currency: "usd".into(),
            opening_balance: Money::ZERO,
            opening_date: None,
        }
    }

    #[test]
    fn enum_round_trips() {
        for k in AccountKind::ALL {
            assert_eq!(k.as_str().parse::<AccountKind>().unwrap(), *k);
            assert_eq!(
                serde_json::to_string(k).unwrap(),
                format!("\"{}\"", k.as_str())
            );
        }
        for k in TransactionKind::ALL {
            assert_eq!(k.as_str().parse::<TransactionKind>().unwrap(), *k);
        }
        assert!("bogus".parse::<AccountKind>().is_err());
    }

    #[test]
    fn normalizes_input() {
        let n = input().normalized().unwrap();
        assert_eq!(n.name, "Sapphire");
        assert_eq!(n.institution_name.as_deref(), Some("Chase"));
        assert_eq!(n.alias, None);
        assert_eq!(n.currency, "USD");
    }

    #[test]
    fn rejects_bad_input() {
        let mut i = input();
        i.name = "   ".into();
        assert_eq!(i.normalized(), Err(ValidationError::EmptyName));

        let mut i = input();
        i.last4 = Some("4111111111111111".into());
        assert_eq!(i.normalized(), Err(ValidationError::BadLast4));

        let mut i = input();
        i.currency = "dollars".into();
        assert_eq!(i.normalized(), Err(ValidationError::BadCurrency));
    }
}
