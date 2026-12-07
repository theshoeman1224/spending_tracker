//! Finding recurring charges (subscriptions and regular bills) in transaction history,
//! and summarizing one for display.
//!
//! Detection works per merchant. If all of a merchant's charges arrive on a regular
//! cadence, they form one series whatever the amounts (a utility bill that varies).
//! Otherwise the charges are split into groups of similar amounts, and a group counts
//! only if it is regular *and* its price is stable. That finds an Amazon Prime fee among
//! ordinary Amazon orders, and two separate Apple subscriptions, while weekly grocery
//! runs (irregular, varying amounts) are left alone.

use std::collections::BTreeMap;

use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{string_enum, Id};
use crate::money::Money;

string_enum!(
    /// How often a recurring charge repeats.
    Cadence, "cadence" {
        Weekly => "weekly",
        Biweekly => "biweekly",
        Monthly => "monthly",
        Quarterly => "quarterly",
        Semiannual => "semiannual",
        Annual => "annual",
    }
);

impl Cadence {
    /// Typical days between charges, and how far off a single interval may be.
    fn days_and_tolerance(self) -> (f64, f64) {
        match self {
            Cadence::Weekly => (7.0, 1.0),
            Cadence::Biweekly => (14.0, 2.0),
            Cadence::Monthly => (30.44, 4.0),
            Cadence::Quarterly => (91.3, 8.0),
            Cadence::Semiannual => (182.6, 12.0),
            Cadence::Annual => (365.25, 16.0),
        }
    }

    pub fn days(self) -> f64 {
        self.days_and_tolerance().0
    }

    /// Fewest charges that establish this cadence.
    fn min_charges(self) -> usize {
        match self {
            Cadence::Weekly | Cadence::Biweekly => 4,
            Cadence::Monthly | Cadence::Quarterly => 3,
            Cadence::Semiannual | Cadence::Annual => 2,
        }
    }

    /// The date one period after `d` (calendar months for monthly and longer).
    pub fn advance(self, d: NaiveDate) -> NaiveDate {
        let months = |n| d.checked_add_months(Months::new(n)).unwrap_or(d);
        match self {
            Cadence::Weekly => d + Days::new(7),
            Cadence::Biweekly => d + Days::new(14),
            Cadence::Monthly => months(1),
            Cadence::Quarterly => months(3),
            Cadence::Semiannual => months(6),
            Cadence::Annual => months(12),
        }
    }

    /// Charges per year.
    pub fn per_year(self) -> i64 {
        match self {
            Cadence::Weekly => 52,
            Cadence::Biweekly => 26,
            Cadence::Monthly => 12,
            Cadence::Quarterly => 4,
            Cadence::Semiannual => 2,
            Cadence::Annual => 1,
        }
    }
}

/// One outflow considered for detection. `amount` is positive (money spent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charge {
    pub transaction_id: Id,
    pub date: NaiveDate,
    pub amount: Money,
    /// Merchant display name; charges are grouped by it case-insensitively.
    pub merchant: String,
}

/// A recurring series found in the history, oldest charge first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedSeries {
    pub merchant: String,
    pub cadence: Cadence,
    pub transaction_ids: Vec<Id>,
    /// The most recent charge's amount.
    pub latest_amount: Money,
}

/// Charges within this fraction of a group's typical amount join that group.
const AMOUNT_TOLERANCE: f64 = 0.2;

pub fn detect(charges: &[Charge]) -> Vec<DetectedSeries> {
    let mut by_merchant: BTreeMap<String, Vec<&Charge>> = BTreeMap::new();
    for c in charges {
        if c.amount.is_positive() && !c.merchant.trim().is_empty() {
            by_merchant
                .entry(c.merchant.to_lowercase())
                .or_default()
                .push(c);
        }
    }

    let mut found = Vec::new();
    for mut group in by_merchant.into_values() {
        group.sort_by_key(|c| (c.date, c.transaction_id));
        let clusters: Vec<_> = amount_clusters(&group)
            .into_iter()
            .filter(|c| stable_amounts(c))
            .filter_map(|c| latest_run(&c).map(|(run, cadence)| series(run, cadence)))
            .collect();
        let covered: usize = clusters.iter().map(|s| s.transaction_ids.len()).sum();
        // Price groups that explain every charge win (two Apple plans billed two weeks
        // apart are two monthly series, not one biweekly one). Otherwise the merchant's
        // history may still be one regular bill with a varying amount.
        if covered < group.len() {
            if let Some((run, cadence)) = latest_run(&group) {
                if run.len() > covered {
                    found.push(series(run, cadence));
                    continue;
                }
            }
        }
        found.extend(clusters);
    }
    found.sort_by(|a, b| {
        a.merchant
            .cmp(&b.merchant)
            .then(a.transaction_ids.cmp(&b.transaction_ids))
    });
    found
}

fn series(charges: &[&Charge], cadence: Cadence) -> DetectedSeries {
    let last = charges.last().expect("non-empty series");
    DetectedSeries {
        merchant: last.merchant.clone(),
        cadence,
        transaction_ids: charges.iter().map(|c| c.transaction_id).collect(),
        latest_amount: last.amount,
    }
}

/// The regular series in these date-sorted charges: all of them, or else the latest
/// run that starts after a break of more than two periods (a subscription cancelled
/// and restarted, or an unrelated old charge at the same merchant).
fn latest_run<'a, 'b>(charges: &'b [&'a Charge]) -> Option<(&'b [&'a Charge], Cadence)> {
    if let Some(cadence) = regular_cadence(charges) {
        return Some((charges, cadence));
    }
    (1..charges.len()).find_map(|start| {
        let run = &charges[start..];
        let cadence = regular_cadence(run)?;
        let (days, tol) = cadence.days_and_tolerance();
        let gap = (charges[start].date - charges[start - 1].date).num_days() as f64;
        (gap > 2.0 * days + 1.5 * tol).then_some((run, cadence))
    })
}

/// The cadence these date-sorted charges follow, if any. Every interval must be one
/// period (or, at most once per four charges, two periods: a skipped or missing charge).
fn regular_cadence(charges: &[&Charge]) -> Option<Cadence> {
    if charges.len() < 2 {
        return None;
    }
    let intervals: Vec<f64> = charges
        .windows(2)
        .map(|w| (w[1].date - w[0].date).num_days() as f64)
        .collect();
    let mut sorted = intervals.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];

    let cadence = *Cadence::ALL.iter().find(|c| {
        let (days, tol) = c.days_and_tolerance();
        (median - days).abs() <= tol
    })?;
    if charges.len() < cadence.min_charges() {
        return None;
    }
    let (days, tol) = cadence.days_and_tolerance();
    let mut doubles = 0;
    for i in &intervals {
        if (i - days).abs() <= tol {
            continue;
        }
        if (i - 2.0 * days).abs() <= tol * 1.5 {
            doubles += 1;
            continue;
        }
        return None;
    }
    (doubles <= charges.len() / 4).then_some(cadence)
}

/// Split date-sorted charges into groups of similar amounts (each group stays
/// date-sorted).
fn amount_clusters<'a>(charges: &[&'a Charge]) -> Vec<Vec<&'a Charge>> {
    let mut by_amount: Vec<&Charge> = charges.to_vec();
    by_amount.sort_by_key(|c| c.amount);
    let mut clusters: Vec<Vec<&Charge>> = Vec::new();
    for c in by_amount {
        match clusters.last_mut() {
            Some(cluster)
                if (c.amount.cents() as f64)
                    <= cluster[0].amount.cents() as f64 * (1.0 + AMOUNT_TOLERANCE) + 100.0 =>
            {
                cluster.push(c)
            }
            _ => clusters.push(vec![c]),
        }
    }
    for cluster in &mut clusters {
        cluster.sort_by_key(|c| (c.date, c.transaction_id));
    }
    clusters
}

/// A subscription's price: identical charges, with at most one price change per four.
fn stable_amounts(charges: &[&Charge]) -> bool {
    let changes = charges
        .windows(2)
        .filter(|w| w[0].amount != w[1].amount)
        .count();
    changes <= (charges.len() / 4).max(1) && charges.len() >= 2
}

// ---- Display summary -----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionStatus {
    /// The next charge isn't overdue.
    Active,
    /// The expected charge hasn't arrived (cancelled, card changed, or not imported yet).
    Late,
    /// No charge for well over a period: most likely cancelled.
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceChange {
    pub date: NaiveDate,
    pub from: Money,
    pub to: Money,
}

/// Facts about a series computed from its charges, as of `today`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeriesStats {
    pub amount: Money,
    pub average: Money,
    pub monthly_cost: Money,
    pub yearly_cost: Money,
    pub first_date: NaiveDate,
    pub last_date: NaiveDate,
    pub next_expected: NaiveDate,
    pub charge_count: i64,
    pub total_spent: Money,
    pub status: SubscriptionStatus,
    /// First charged within the last three periods.
    pub is_new: bool,
    /// Every change in price, oldest first.
    pub price_changes: Vec<PriceChange>,
}

/// `charges` are (date, positive amount); any order.
pub fn stats(
    charges: &[(NaiveDate, Money)],
    cadence: Cadence,
    today: NaiveDate,
) -> Option<SeriesStats> {
    let mut charges = charges.to_vec();
    charges.sort_by_key(|(d, _)| *d);
    let (first_date, _) = *charges.first()?;
    let (last_date, amount) = *charges.last()?;
    let total: Money = charges.iter().map(|(_, a)| *a).sum();
    let n = charges.len() as i64;
    let next_expected = cadence.advance(last_date);
    let period = cadence.days();

    // A few days' grace for posting delays; ended after two missed periods.
    let grace = (period / 4.0).clamp(3.0, 20.0) as u64;
    let status = if today <= next_expected + Days::new(grace) {
        SubscriptionStatus::Active
    } else if (today - last_date).num_days() as f64 <= period * 2.0 + grace as f64 {
        SubscriptionStatus::Late
    } else {
        SubscriptionStatus::Ended
    };

    let yearly = amount.cents() * cadence.per_year();
    Some(SeriesStats {
        amount,
        average: Money::from_cents((total.cents() as f64 / n as f64).round() as i64),
        monthly_cost: Money::from_cents((yearly as f64 / 12.0).round() as i64),
        yearly_cost: Money::from_cents(yearly),
        first_date,
        last_date,
        next_expected,
        charge_count: n,
        total_spent: total,
        status,
        is_new: (today - first_date).num_days() as f64 <= period * 3.0 + grace as f64,
        price_changes: charges
            .windows(2)
            .filter(|w| w[0].1 != w[1].1)
            .map(|w| PriceChange {
                date: w[1].0,
                from: w[0].1,
                to: w[1].1,
            })
            .collect(),
    })
}

/// A detected subscription as the Subscriptions page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub id: Id,
    pub merchant: String,
    pub cadence: Cadence,
    /// Hidden by the user ("not a subscription"); stays hidden on re-scans.
    pub dismissed: bool,
    pub category_name: Option<String>,
    pub account_labels: Vec<String>,
    #[serde(flatten)]
    pub stats: SeriesStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DetectStats {
    pub found: i64,
    pub new: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    struct Builder(Vec<Charge>);
    impl Builder {
        fn add(&mut self, merchant: &str, date: &str, cents: i64) -> &mut Self {
            let id = self.0.len() as Id + 1;
            self.0.push(Charge {
                transaction_id: id,
                date: d(date),
                amount: Money::from_cents(cents),
                merchant: merchant.into(),
            });
            self
        }
        fn monthly(
            &mut self,
            merchant: &str,
            start: &str,
            months: u32,
            cents: impl Fn(u32) -> i64,
        ) -> &mut Self {
            let start = d(start);
            for i in 0..months {
                let date = start.checked_add_months(Months::new(i)).unwrap();
                self.add(merchant, &date.to_string(), cents(i));
            }
            self
        }
    }

    fn found(b: &Builder) -> Vec<(String, Cadence, usize, i64)> {
        detect(&b.0)
            .into_iter()
            .map(|s| {
                (
                    s.merchant,
                    s.cadence,
                    s.transaction_ids.len(),
                    s.latest_amount.cents(),
                )
            })
            .collect()
    }

    #[test]
    fn monthly_with_price_change_and_varying_bill() {
        let mut b = Builder(vec![]);
        b.monthly(
            "Netflix",
            "2026-01-15",
            8,
            |i| if i < 5 { 1549 } else { 1799 },
        );
        // A utility bill: monthly, but the amount swings with the season.
        b.monthly("City Power", "2026-01-03", 6, |i| {
            [8800, 12050, 9900, 6400, 5100, 7300][i as usize]
        });
        assert_eq!(
            found(&b),
            [
                ("City Power".into(), Cadence::Monthly, 6, 7300),
                ("Netflix".into(), Cadence::Monthly, 8, 1799),
            ]
        );
    }

    #[test]
    fn subscription_among_ordinary_purchases() {
        let mut b = Builder(vec![]);
        b.monthly("Amazon", "2026-01-02", 6, |_| 1499);
        for (date, cents) in [
            ("2026-01-09", 2399),
            ("2026-02-20", 6412),
            ("2026-02-21", 899),
            ("2026-04-11", 15430),
        ] {
            b.add("Amazon", date, cents);
        }
        // Two Apple subscriptions at different prices.
        b.monthly("Apple", "2026-01-20", 5, |_| 99);
        b.monthly("Apple", "2026-01-05", 5, |_| 1099);
        assert_eq!(
            found(&b),
            [
                ("Amazon".into(), Cadence::Monthly, 6, 1499),
                ("Apple".into(), Cadence::Monthly, 5, 99),
                ("Apple".into(), Cadence::Monthly, 5, 1099),
            ]
        );
    }

    #[test]
    fn restarted_after_a_break() {
        let mut b = Builder(vec![]);
        // One charge last year, then six months in a row with a price rise.
        b.add("Netflix", "2025-12-16", 1549);
        b.monthly(
            "Netflix",
            "2026-06-15",
            6,
            |i| if i < 4 { 1549 } else { 1799 },
        );
        // Three months off, then back: the latest run counts.
        b.add("Gym", "2026-01-10", 3000);
        b.monthly("Gym", "2026-04-10", 3, |_| 3000);
        assert_eq!(
            found(&b),
            [
                ("Gym".into(), Cadence::Monthly, 3, 3000),
                ("Netflix".into(), Cadence::Monthly, 6, 1799),
            ]
        );
    }

    #[test]
    fn ignores_irregular_and_too_short_histories() {
        let mut b = Builder(vec![]);
        // Grocery runs: roughly weekly, but irregular and varying.
        for (date, cents) in [
            ("2026-03-01", 6412),
            ("2026-03-06", 8120),
            ("2026-03-15", 5530),
            ("2026-03-20", 7710),
            ("2026-03-29", 6005),
            ("2026-04-03", 9150),
        ] {
            b.add("Trader Joe's", date, cents);
        }
        b.monthly("Spotify", "2026-01-01", 2, |_| 1199); // only two charges
        b.add("Zero", "2026-01-01", 0); // not money out
        assert!(found(&b).is_empty(), "{:?}", found(&b));
    }

    #[test]
    fn other_cadences_and_one_missed_charge() {
        let mut b = Builder(vec![]);
        b.add("Domain Host", "2024-06-10", 2000)
            .add("Domain Host", "2025-06-11", 2000);
        for day in [
            "2026-01-02",
            "2026-01-09",
            "2026-01-16",
            "2026-01-23",
            "2026-01-30",
        ] {
            b.add("Car Wash Club", day, 1000);
        }
        // Monthly gym with March missing.
        for date in [
            "2026-01-05",
            "2026-02-05",
            "2026-04-05",
            "2026-05-05",
            "2026-06-05",
        ] {
            b.add("Gym", date, 4000);
        }
        assert_eq!(
            found(&b),
            [
                ("Car Wash Club".into(), Cadence::Weekly, 5, 1000),
                ("Domain Host".into(), Cadence::Annual, 2, 2000),
                ("Gym".into(), Cadence::Monthly, 5, 4000),
            ]
        );
    }

    #[test]
    fn stats_status_and_costs() {
        let charges: Vec<(NaiveDate, Money)> = [
            ("2026-08-15", 1549),
            ("2026-09-15", 1549),
            ("2026-10-15", 1799),
        ]
        .iter()
        .map(|(dt, c)| (d(dt), Money::from_cents(*c)))
        .collect();
        let s = stats(&charges, Cadence::Monthly, d("2026-11-01")).unwrap();
        assert_eq!(s.next_expected, d("2026-11-15"));
        assert_eq!(s.status, SubscriptionStatus::Active);
        assert_eq!(s.monthly_cost.cents(), 1799);
        assert_eq!(s.yearly_cost.cents(), 21588);
        assert_eq!(s.average.cents(), 1632);
        assert!(s.is_new);
        assert_eq!(
            s.price_changes,
            [PriceChange {
                date: d("2026-10-15"),
                from: Money::from_cents(1549),
                to: Money::from_cents(1799)
            }]
        );

        let late = stats(&charges, Cadence::Monthly, d("2026-11-30")).unwrap();
        assert_eq!(late.status, SubscriptionStatus::Late);
        let ended = stats(&charges, Cadence::Monthly, d("2027-02-01")).unwrap();
        assert_eq!(ended.status, SubscriptionStatus::Ended);
        assert!(!ended.is_new);

        let annual = stats(
            &[(d("2026-03-01"), Money::from_cents(12000))],
            Cadence::Annual,
            d("2026-06-01"),
        )
        .unwrap();
        assert_eq!(annual.monthly_cost.cents(), 1000);
        assert_eq!(Cadence::Monthly.advance(d("2026-01-31")), d("2026-02-28"));
    }
}
