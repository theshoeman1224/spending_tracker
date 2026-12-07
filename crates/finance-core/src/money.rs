//! Exact money handling. Amounts are stored as signed integer cents; floats are never used.
//!
//! Sign convention everywhere in the app: **positive = money into the account**
//! (deposits, refunds, card payments received), **negative = money out** (purchases,
//! withdrawals, fees, interest charged).

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(i64);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MoneyParseError {
    #[error("empty amount")]
    Empty,
    #[error("invalid amount: {0:?}")]
    Invalid(String),
    #[error("amount has more than 2 decimal places: {0:?}")]
    TooPrecise(String),
    #[error("amount out of range: {0:?}")]
    Overflow(String),
}

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_cents(cents: i64) -> Self {
        Money(cents)
    }

    pub const fn cents(self) -> i64 {
        self.0
    }

    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub fn abs(self) -> Self {
        Money(self.0.abs())
    }

    /// Exact conversion to a decimal number of dollars.
    pub fn to_decimal(self) -> Decimal {
        Decimal::new(self.0, 2)
    }

    /// Round a decimal dollar value to the nearest cent (banker's rounding is *not* used;
    /// lenders round half away from zero).
    pub fn from_decimal(value: Decimal) -> Option<Self> {
        value
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
            .checked_mul(Decimal::ONE_HUNDRED)?
            .to_i64()
            .map(Money)
    }

    /// Parse amounts the way bank exports write them:
    /// `1234.56`, `-1,234.56`, `$1,234.56`, `($12.00)` (accounting negative),
    /// `12.00-` (trailing minus), `+5`, `12.5`, `USD 3.00`.
    pub fn parse(input: &str) -> Result<Self, MoneyParseError> {
        let raw = input.trim();
        if raw.is_empty() {
            return Err(MoneyParseError::Empty);
        }

        let mut s = raw.to_string();
        let mut negative = false;

        if s.starts_with('(') && s.ends_with(')') {
            negative = true;
            s = s[1..s.len() - 1].to_string();
        }
        s = s.trim().to_string();
        if let Some(rest) = s.strip_suffix('-') {
            negative = !negative;
            s = rest.trim().to_string();
        }
        if let Some(rest) = s.strip_prefix('-') {
            negative = !negative;
            s = rest.trim().to_string();
        } else if let Some(rest) = s.strip_prefix('+') {
            s = rest.trim().to_string();
        }
        for prefix in ["USD", "US$", "$"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim().to_string();
            }
        }
        // A sign may also follow the currency symbol: "$-12.00".
        if let Some(rest) = s.strip_prefix('-') {
            negative = !negative;
            s = rest.trim().to_string();
        }

        let cleaned: String = s.chars().filter(|c| *c != ',').collect();
        if cleaned.is_empty() || !cleaned.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(MoneyParseError::Invalid(raw.to_string()));
        }

        let (whole, frac) = match cleaned.split_once('.') {
            Some((w, f)) => (w, f),
            None => (cleaned.as_str(), ""),
        };
        if frac.contains('.') || (whole.is_empty() && frac.is_empty()) {
            return Err(MoneyParseError::Invalid(raw.to_string()));
        }
        // Some exports pad to four places ("-84.2300"); only zeros may go past cents.
        let frac = if frac.len() > 2 && frac[2..].bytes().all(|b| b == b'0') {
            &frac[..2]
        } else {
            frac
        };
        if frac.len() > 2 {
            return Err(MoneyParseError::TooPrecise(raw.to_string()));
        }

        let whole: i64 = if whole.is_empty() {
            0
        } else {
            whole
                .parse()
                .map_err(|_| MoneyParseError::Overflow(raw.to_string()))?
        };
        let frac_cents: i64 = match frac.len() {
            0 => 0,
            1 => frac.parse::<i64>().unwrap() * 10,
            _ => frac.parse::<i64>().unwrap(),
        };

        let cents = whole
            .checked_mul(100)
            .and_then(|w| w.checked_add(frac_cents))
            .ok_or_else(|| MoneyParseError::Overflow(raw.to_string()))?;

        Ok(Money(if negative { -cents } else { cents }))
    }
}

impl FromStr for Money {
    type Err = MoneyParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Money::parse(s)
    }
}

impl fmt::Display for Money {
    /// `-$1,234.56` style.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let dollars = (abs / 100).to_string();
        let cents = abs % 100;

        let mut grouped = String::with_capacity(dollars.len() + dollars.len() / 3);
        for (i, ch) in dollars.chars().enumerate() {
            if i > 0 && (dollars.len() - i).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        write!(f, "{sign}${grouped}.{cents:02}")
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> i64 {
        Money::parse(s).unwrap().cents()
    }

    #[test]
    fn parses_bank_formats() {
        assert_eq!(p("1234.56"), 123456);
        assert_eq!(p("-1,234.56"), -123456);
        assert_eq!(p("$1,234.56"), 123456);
        assert_eq!(p("-$12.00"), -1200);
        assert_eq!(p("$-12.00"), -1200);
        assert_eq!(p("($12.00)"), -1200);
        assert_eq!(p("12.00-"), -1200);
        assert_eq!(p("+5"), 500);
        assert_eq!(p("12.5"), 1250);
        assert_eq!(p(".99"), 99);
        assert_eq!(p("USD 3.00"), 300);
        assert_eq!(p("  0.00 "), 0);
        assert_eq!(p("-84.2300"), -8423);
        assert_eq!(p("5.000"), 500);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(Money::parse(""), Err(MoneyParseError::Empty));
        assert!(matches!(
            Money::parse("abc"),
            Err(MoneyParseError::Invalid(_))
        ));
        assert!(matches!(
            Money::parse("1.2.3"),
            Err(MoneyParseError::Invalid(_))
        ));
        assert!(matches!(
            Money::parse("."),
            Err(MoneyParseError::Invalid(_))
        ));
        assert!(matches!(
            Money::parse("1.234"),
            Err(MoneyParseError::TooPrecise(_))
        ));
        assert!(matches!(
            Money::parse("99999999999999999999"),
            Err(MoneyParseError::Overflow(_))
        ));
    }

    #[test]
    fn displays_with_grouping() {
        assert_eq!(Money::from_cents(0).to_string(), "$0.00");
        assert_eq!(Money::from_cents(5).to_string(), "$0.05");
        assert_eq!(Money::from_cents(123456).to_string(), "$1,234.56");
        assert_eq!(Money::from_cents(-100000000).to_string(), "-$1,000,000.00");
        assert_eq!(Money::from_cents(99999).to_string(), "$999.99");
    }

    #[test]
    fn decimal_round_trip_rounds_half_away_from_zero() {
        assert_eq!(
            Money::from_decimal(Decimal::new(12345, 3)).unwrap().cents(),
            1235
        );
        assert_eq!(
            Money::from_decimal(Decimal::new(-12345, 3))
                .unwrap()
                .cents(),
            -1235
        );
        assert_eq!(
            Money::from_cents(-1999).to_decimal(),
            Decimal::new(-1999, 2)
        );
    }

    #[test]
    fn arithmetic_and_sum() {
        let total: Money = [100, -250, 75].into_iter().map(Money::from_cents).sum();
        assert_eq!(total.cents(), -75);
        assert_eq!((-total).cents(), 75);
        assert_eq!(total.abs().cents(), 75);
    }

    #[test]
    fn serializes_as_plain_cents() {
        assert_eq!(
            serde_json::to_string(&Money::from_cents(-4200)).unwrap(),
            "-4200"
        );
    }
}
