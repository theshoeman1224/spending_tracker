//! Fixed-rate installment loans: the amortization schedule from the terms, how actual
//! payments split into interest, principal and escrow, and payoff projections.
//!
//! Interest accrues once per period at the monthly rate (APR ÷ 12) on the outstanding
//! balance and is rounded to the cent, as lenders' schedules do. A payment made up to
//! 15 days before a due date counts toward that due date.

use chrono::{Datelike, Days, Months, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::Id;
use crate::money::Money;

/// Payments this many days early still count for the coming due date.
const EARLY_DAYS: u64 = 15;
/// No schedule runs longer than this (100 years), whatever the inputs.
const MAX_PERIODS: u32 = 1200;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LoanError {
    #[error("the amount borrowed must be more than zero")]
    Principal,
    #[error("the interest rate must be between 0% and 100%")]
    Rate,
    #[error("the term must be between 1 and 600 months")]
    Term,
    #[error("payment and escrow amounts can't be negative")]
    Negative,
    #[error("a payment of {payment} doesn't cover the {interest} of monthly interest, so the loan would never be paid off")]
    PaymentTooSmall { payment: Money, interest: Money },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanTerms {
    /// Amount originally borrowed (positive).
    pub principal: Money,
    /// APR as a percentage, e.g. `6.375`.
    #[serde(with = "rust_decimal::serde::str")]
    pub annual_rate: Decimal,
    pub term_months: u32,
    pub first_payment_date: NaiveDate,
    /// Monthly principal + interest. `None` uses the standard amortized payment.
    #[serde(default)]
    pub payment: Option<Money>,
    /// Monthly escrow (property tax, insurance) collected with each payment.
    #[serde(default)]
    pub escrow: Money,
}

impl LoanTerms {
    pub fn validate(&self) -> Result<(), LoanError> {
        if !self.principal.is_positive() {
            return Err(LoanError::Principal);
        }
        if self.annual_rate.is_sign_negative() || self.annual_rate >= Decimal::ONE_HUNDRED {
            return Err(LoanError::Rate);
        }
        if !(1..=600).contains(&self.term_months) {
            return Err(LoanError::Term);
        }
        if self.escrow.is_negative() || self.payment.is_some_and(|p| !p.is_positive()) {
            return Err(LoanError::Negative);
        }
        // The schedule must actually pay the loan off.
        self.schedule().map(|_| ())
    }

    fn monthly_rate(&self) -> Decimal {
        self.annual_rate / Decimal::from(1200)
    }

    /// Principal + interest per month.
    pub fn payment_pi(&self) -> Money {
        self.payment
            .unwrap_or_else(|| standard_payment(self.principal, self.annual_rate, self.term_months))
    }

    /// The scheduled monthly amount including escrow.
    pub fn total_payment(&self) -> Money {
        self.payment_pi() + self.escrow
    }

    /// One period before the first payment: when the money was borrowed.
    pub fn origination_date(&self) -> NaiveDate {
        self.first_payment_date
            .checked_sub_months(Months::new(1))
            .unwrap_or(self.first_payment_date)
    }

    pub fn due_date(&self, period: u32) -> NaiveDate {
        // Anchored on the first date so the 31st doesn't drift to the 28th for good.
        self.first_payment_date
            .checked_add_months(Months::new(period))
            .unwrap_or(self.first_payment_date)
    }

    /// The full original schedule.
    pub fn schedule(&self) -> Result<Vec<ScheduleRow>, LoanError> {
        amortize(&Amortize {
            balance: self.principal,
            monthly_rate: self.monthly_rate(),
            payment_pi: self.payment_pi(),
            extra: Money::ZERO,
            escrow: self.escrow,
            dates: &|i| self.due_date(i),
            term: Some(self.term_months),
        })
    }
}

/// The level monthly payment that pays `principal` off over `months` at `annual_rate`%.
pub fn standard_payment(principal: Money, annual_rate: Decimal, months: u32) -> Money {
    let n = months.max(1);
    let p = principal.to_decimal();
    let r = annual_rate / Decimal::from(1200);
    if r.is_zero() {
        return Money::from_decimal(p / Decimal::from(n)).unwrap_or(principal);
    }
    let mut f = Decimal::ONE;
    let growth = Decimal::ONE + r;
    for _ in 0..n {
        f *= growth;
    }
    Money::from_decimal(p * r * f / (f - Decimal::ONE)).unwrap_or(principal)
}

fn interest_on(balance: Money, monthly_rate: Decimal) -> Money {
    Money::from_decimal(balance.to_decimal() * monthly_rate).unwrap_or(Money::ZERO)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub number: u32,
    pub date: NaiveDate,
    /// Everything paid this period: interest + principal + escrow.
    pub payment: Money,
    pub interest: Money,
    pub principal: Money,
    pub escrow: Money,
    /// Balance left after this payment.
    pub balance: Money,
}

struct Amortize<'a> {
    balance: Money,
    monthly_rate: Decimal,
    payment_pi: Money,
    extra: Money,
    escrow: Money,
    dates: &'a dyn Fn(u32) -> NaiveDate,
    /// Clear whatever is left (rounding cents) on this period.
    term: Option<u32>,
}

fn amortize(a: &Amortize<'_>) -> Result<Vec<ScheduleRow>, LoanError> {
    let mut balance = a.balance;
    let mut rows = Vec::new();
    let mut n = 0;
    while balance.is_positive() && n < MAX_PERIODS {
        let interest = interest_on(balance, a.monthly_rate);
        let pay = a.payment_pi + a.extra;
        if pay <= interest {
            return Err(LoanError::PaymentTooSmall {
                payment: pay,
                interest,
            });
        }
        let mut principal = pay - interest;
        // Final period: pay exactly what's left (also sweeps rounding cents).
        if principal >= balance || (balance - principal).cents() < 100 || a.term == Some(n + 1) {
            principal = balance;
        }
        balance -= principal;
        rows.push(ScheduleRow {
            number: n + 1,
            date: (a.dates)(n),
            payment: interest + principal + a.escrow,
            interest,
            principal,
            escrow: a.escrow,
            balance,
        });
        n += 1;
    }
    Ok(rows)
}

// ---- Actual payments -----------------------------------------------------------------

/// A payment found in the user's transactions (`amount` positive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanPayment {
    pub transaction_id: Id,
    pub date: NaiveDate,
    pub amount: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedPayment {
    pub transaction_id: Id,
    pub date: NaiveDate,
    pub amount: Money,
    pub interest: Money,
    pub principal: Money,
    pub escrow: Money,
    pub balance_after: Money,
}

/// Split payments (any order) into escrow, interest and principal, oldest first.
///
/// A payment of at least 90% of the scheduled amount is a regular payment and covers
/// escrow first; smaller ones (extra principal) skip escrow. Interest owed is paid next,
/// and the rest reduces the balance.
pub fn apply_payments(terms: &LoanTerms, payments: &[LoanPayment]) -> Vec<AppliedPayment> {
    let mut payments = payments.to_vec();
    payments.sort_by_key(|p| (p.date, p.transaction_id));
    let rate = terms.monthly_rate();
    let regular = terms.total_payment().cents() * 9 / 10;

    let mut balance = terms.principal;
    let mut interest_owed = Money::ZERO;
    let mut accrued_periods = 0;
    let mut out = Vec::with_capacity(payments.len());
    for p in payments {
        while accrued_periods < MAX_PERIODS
            && terms.due_date(accrued_periods) <= p.date + Days::new(EARLY_DAYS)
        {
            interest_owed += interest_on(balance, rate);
            accrued_periods += 1;
        }
        let escrow = if p.amount.cents() >= regular {
            terms.escrow.min(p.amount)
        } else {
            Money::ZERO
        };
        let interest = interest_owed.min(p.amount - escrow);
        interest_owed -= interest;
        let principal = (p.amount - escrow - interest).min(balance);
        balance -= principal;
        out.push(AppliedPayment {
            transaction_id: p.transaction_id,
            date: p.date,
            amount: p.amount,
            interest,
            principal,
            escrow,
            balance_after: balance,
        });
    }
    out
}

/// When a loan would be paid off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projection {
    pub payoff_date: NaiveDate,
    /// Payments left, counting the next one.
    pub months: u32,
    pub total_interest: Money,
}

/// Payoff from `balance` with payments starting on `next_due`.
pub fn project(
    terms: &LoanTerms,
    balance: Money,
    next_due: NaiveDate,
    extra_monthly: Money,
) -> Result<Option<Projection>, LoanError> {
    let rows = amortize(&Amortize {
        balance,
        monthly_rate: terms.monthly_rate(),
        payment_pi: terms.payment_pi(),
        extra: extra_monthly,
        escrow: Money::ZERO,
        dates: &|i| {
            next_due
                .checked_add_months(Months::new(i))
                .unwrap_or(next_due)
        },
        term: None,
    })?;
    Ok(rows.last().map(|last| Projection {
        payoff_date: last.date,
        months: rows.len() as u32,
        total_interest: rows.iter().map(|r| r.interest).sum(),
    }))
}

/// Where a loan stands today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanProgress {
    pub payment_pi: Money,
    pub total_payment: Money,
    pub schedule: Vec<ScheduleRow>,
    pub payments: Vec<AppliedPayment>,
    /// Estimated balance after the payments found.
    pub balance: Money,
    /// Balance the original schedule expects by today.
    pub scheduled_balance: Money,
    pub principal_paid: Money,
    pub interest_paid: Money,
    pub interest_paid_this_year: Money,
    pub escrow_paid: Money,
    /// Scheduled payments due on or before today.
    pub payments_due: i64,
    pub payments_made: i64,
    pub next_due: Option<NaiveDate>,
    /// Total interest over the original schedule.
    pub original_interest: Money,
    /// Payoff at the scheduled payment from the current balance.
    pub payoff: Option<Projection>,
}

pub fn progress(
    terms: &LoanTerms,
    payments: &[LoanPayment],
    today: NaiveDate,
) -> Result<LoanProgress, LoanError> {
    let schedule = terms.schedule()?;
    let applied = apply_payments(terms, payments);
    let balance = applied.last().map_or(terms.principal, |p| p.balance_after);
    let sum = |f: fn(&AppliedPayment) -> Money| applied.iter().map(f).sum::<Money>();

    let due: Vec<&ScheduleRow> = schedule.iter().filter(|r| r.date <= today).collect();
    // The next due date after the later of today and the last payment's covered period.
    let last_paid = applied.last().map(|p| p.date + Days::new(EARLY_DAYS));
    let after = last_paid.map_or(today, |d| d.max(today));
    let next_due = balance
        .is_positive()
        .then(|| {
            (0..MAX_PERIODS)
                .map(|i| terms.due_date(i))
                .find(|d| *d > after)
        })
        .flatten();
    let payoff = match next_due {
        Some(d) => project(terms, balance, d, Money::ZERO)?,
        None => None,
    };

    Ok(LoanProgress {
        payment_pi: terms.payment_pi(),
        total_payment: terms.total_payment(),
        scheduled_balance: due.last().map_or(terms.principal, |r| r.balance),
        payments_due: due.len() as i64,
        payments_made: applied.len() as i64,
        principal_paid: sum(|p| p.principal),
        interest_paid: sum(|p| p.interest),
        escrow_paid: sum(|p| p.escrow),
        interest_paid_this_year: applied
            .iter()
            .filter(|p| p.date.year() == today.year())
            .map(|p| p.interest)
            .sum(),
        original_interest: schedule.iter().map(|r| r.interest).sum(),
        balance,
        next_due,
        payoff,
        schedule,
        payments: applied,
    })
}

/// The effect of paying more: an extra amount every month and/or a one-time lump sum now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatIf {
    pub baseline: Option<Projection>,
    pub scenario: Option<Projection>,
    pub interest_saved: Money,
    pub months_saved: i64,
}

pub fn what_if(
    progress: &LoanProgress,
    terms: &LoanTerms,
    extra_monthly: Money,
    lump_sum: Money,
) -> Result<WhatIf, LoanError> {
    if extra_monthly.is_negative() || lump_sum.is_negative() {
        return Err(LoanError::Negative);
    }
    let Some(next_due) = progress.next_due else {
        return Ok(WhatIf {
            baseline: None,
            scenario: None,
            interest_saved: Money::ZERO,
            months_saved: 0,
        });
    };
    let baseline = progress.payoff.clone();
    let remaining = progress.balance - lump_sum.min(progress.balance);
    let scenario = project(terms, remaining, next_due, extra_monthly)?;
    let (b_interest, b_months) = baseline
        .as_ref()
        .map_or((Money::ZERO, 0), |p| (p.total_interest, p.months));
    let (s_interest, s_months) = scenario
        .as_ref()
        .map_or((Money::ZERO, 0), |p| (p.total_interest, p.months));
    Ok(WhatIf {
        interest_saved: b_interest - s_interest,
        months_saved: b_months as i64 - s_months as i64,
        baseline,
        scenario,
    })
}

/// A loan's terms, attached to an account of kind `loan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loan {
    pub id: Id,
    pub account_id: Id,
    pub account_label: String,
    pub terms: LoanTerms,
    /// Payments from other accounts are transactions whose description contains this.
    pub payment_match: Option<String>,
    /// The loan account has imported transactions of its own (statements), so its
    /// balance comes from those rather than from the estimate.
    pub has_statements: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanInput {
    /// Attach to this existing loan account...
    #[serde(default)]
    pub account_id: Option<Id>,
    /// ...or create a loan account with this name.
    #[serde(default)]
    pub account_name: Option<String>,
    #[serde(default)]
    pub institution_name: Option<String>,
    pub terms: LoanTerms,
    #[serde(default)]
    pub payment_match: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanDetail {
    pub loan: Loan,
    pub progress: LoanProgress,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn m(c: i64) -> Money {
        Money::from_cents(c)
    }
    fn terms(principal: i64, rate: &str, months: u32, first: &str) -> LoanTerms {
        LoanTerms {
            principal: m(principal),
            annual_rate: Decimal::from_str(rate).unwrap(),
            term_months: months,
            first_payment_date: d(first),
            payment: None,
            escrow: Money::ZERO,
        }
    }

    #[test]
    fn standard_payments_match_known_values() {
        assert_eq!(
            standard_payment(m(20_000_000), Decimal::from_str("6.5").unwrap(), 360),
            m(126_414)
        );
        assert_eq!(
            standard_payment(m(2_500_000), Decimal::from(5), 60),
            m(47_178)
        );
        assert_eq!(standard_payment(m(1_000_000), Decimal::ZERO, 3), m(333_333));
    }

    #[test]
    fn schedule_pays_off_exactly_on_term() {
        let t = terms(20_000_000, "6.5", 360, "2026-02-01");
        let s = t.schedule().unwrap();
        assert_eq!(s.len(), 360);
        assert_eq!(s[0].interest, m(108_333)); // 200,000 × 6.5% ÷ 12
        assert_eq!(s[0].principal, m(18_081));
        assert_eq!(s.last().unwrap().balance, Money::ZERO);
        assert_eq!(s.last().unwrap().date, d("2056-01-01"));
        let interest: Money = s.iter().map(|r| r.interest).sum();
        assert!(
            (25_508_000..25_510_000).contains(&interest.cents()),
            "{interest}"
        );

        let zero = terms(1_000_000, "0", 3, "2026-01-31").schedule().unwrap();
        let principals: Vec<_> = zero.iter().map(|r| r.principal.cents()).collect();
        assert_eq!(principals, [333_333, 333_333, 333_334]);
        assert_eq!(zero[1].date, d("2026-02-28"));
        assert_eq!(zero[2].date, d("2026-03-31"));
    }

    #[test]
    fn validation() {
        let ok = terms(2_500_000, "5", 60, "2026-01-01");
        assert_eq!(ok.validate(), Ok(()));
        assert_eq!(
            LoanTerms {
                principal: Money::ZERO,
                ..ok.clone()
            }
            .validate(),
            Err(LoanError::Principal)
        );
        assert_eq!(
            LoanTerms {
                term_months: 0,
                ..ok.clone()
            }
            .validate(),
            Err(LoanError::Term)
        );
        assert_eq!(
            LoanTerms {
                annual_rate: Decimal::from(100),
                ..ok.clone()
            }
            .validate(),
            Err(LoanError::Rate)
        );
        let tiny = LoanTerms {
            payment: Some(m(5_000)),
            ..ok
        };
        assert!(matches!(
            tiny.validate(),
            Err(LoanError::PaymentTooSmall { .. })
        ));
    }

    #[test]
    fn on_time_payments_track_the_schedule() {
        let mut t = terms(2_500_000, "5", 60, "2026-01-15");
        t.escrow = m(10_000);
        let schedule = t.schedule().unwrap();
        // Six payments, each a few days early, of P&I + escrow.
        let payments: Vec<LoanPayment> = (0..6)
            .map(|i| LoanPayment {
                transaction_id: i as Id + 1,
                date: t.due_date(i) - Days::new(3),
                amount: t.total_payment(),
            })
            .collect();
        let applied = apply_payments(&t, &payments);
        for (a, s) in applied.iter().zip(&schedule) {
            assert_eq!(
                (a.interest, a.principal, a.escrow, a.balance_after),
                (s.interest, s.principal, s.escrow, s.balance)
            );
        }

        let p = progress(&t, &payments, d("2026-06-20")).unwrap();
        assert_eq!(p.payments_due, 6);
        assert_eq!(p.payments_made, 6);
        assert_eq!(p.balance, schedule[5].balance);
        assert_eq!(p.scheduled_balance, schedule[5].balance);
        assert_eq!(p.escrow_paid, m(60_000));
        assert_eq!(p.next_due, Some(d("2026-07-15")));
        let payoff = p.payoff.unwrap();
        assert_eq!((payoff.months, payoff.payoff_date), (54, d("2030-12-15")));
        assert_eq!(p.interest_paid + payoff.total_interest, p.original_interest);
    }

    #[test]
    fn extra_principal_and_what_if() {
        let t = terms(2_500_000, "5", 60, "2026-01-15");
        let mut payments: Vec<LoanPayment> = (0..3)
            .map(|i| LoanPayment {
                transaction_id: i + 1,
                date: t.due_date(i as u32),
                amount: t.payment_pi(),
            })
            .collect();
        // A one-off $1,000 toward principal mid-month: no interest or escrow taken.
        payments.push(LoanPayment {
            transaction_id: 9,
            date: d("2026-03-25"),
            amount: m(100_000),
        });
        let applied = apply_payments(&t, &payments);
        let extra = applied.iter().find(|a| a.transaction_id == 9).unwrap();
        assert_eq!((extra.interest, extra.principal), (Money::ZERO, m(100_000)));

        let p = progress(&t, &payments, d("2026-04-01")).unwrap();
        assert!(p.balance < p.scheduled_balance, "ahead of schedule");
        let w = what_if(&p, &t, m(10_000), Money::ZERO).unwrap();
        assert!(
            w.months_saved > 0 && w.interest_saved.is_positive(),
            "{w:?}"
        );
        let none = what_if(&p, &t, Money::ZERO, Money::ZERO).unwrap();
        assert_eq!((none.months_saved, none.interest_saved), (0, Money::ZERO));
        let paid_off = what_if(&p, &t, Money::ZERO, p.balance).unwrap();
        assert_eq!(paid_off.scenario, None);
        assert_eq!(paid_off.interest_saved, p.payoff.unwrap().total_interest);
    }

    #[test]
    fn missed_payment_accrues_interest() {
        let t = terms(1_200_000, "12", 12, "2026-01-01");
        // January paid, February skipped, March pays double.
        let payments = [
            LoanPayment {
                transaction_id: 1,
                date: d("2026-01-01"),
                amount: t.payment_pi(),
            },
            LoanPayment {
                transaction_id: 2,
                date: d("2026-03-01"),
                amount: t.payment_pi() + t.payment_pi(),
            },
        ];
        let a = apply_payments(&t, &payments);
        let s = t.schedule().unwrap();
        // Two months of interest are owed at March; the second accrues on the higher
        // (unreduced) balance, so the March payment's interest exceeds the schedule's.
        assert_eq!(
            a[1].interest,
            s[0].balance.mul_interest() + s[0].balance.mul_interest()
        );
        assert!(a[1].balance_after > s[2].balance);
    }

    trait OnePercent {
        fn mul_interest(self) -> Money;
    }
    impl OnePercent for Money {
        fn mul_interest(self) -> Money {
            Money::from_decimal(self.to_decimal() / Decimal::ONE_HUNDRED).unwrap()
        }
    }
}
