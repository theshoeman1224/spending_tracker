//! The numbers behind the Overview page.

use std::collections::HashMap;

use chrono::{Datelike, Months, NaiveDate};
use finance_core::{
    BalancePoint, CategoryTotal, Id, MerchantTotal, Money, MonthlyFlow, OverviewSummary,
    TransactionFilter,
};
use rusqlite::params_from_iter;
use rusqlite::types::Value;

use crate::db::Database;
use crate::error::StorageResult;
use crate::transactions::where_clause;

/// Positive spending contribution of a row: outflows that are real spending, minus
/// refunds. Matched transfers and card payments contribute nothing.
const SPEND: &str = "(CASE WHEN t.transfer_pair_id IS NULL AND (
        (t.kind IN ('purchase', 'withdrawal', 'fee', 'interest', 'other') AND t.amount_cents < 0)
        OR t.kind = 'refund')
    THEN -t.amount_cents ELSE 0 END)";
const INCOME: &str = "(CASE WHEN t.transfer_pair_id IS NULL AND t.kind IN ('deposit', 'interest')
        AND t.amount_cents > 0 THEN t.amount_cents ELSE 0 END)";

/// At most this many net-worth points (ten years of month-ends).
const MAX_POINTS: usize = 120;

fn last_day_of_month(d: NaiveDate) -> NaiveDate {
    let first = d.with_day(1).expect("day 1 exists");
    first + Months::new(1) - chrono::Days::new(1)
}

impl Database {
    pub fn overview(
        &self,
        filter: &TransactionFilter,
        today: NaiveDate,
    ) -> StorageResult<OverviewSummary> {
        let (where_sql, params) = where_clause(filter);
        let p = || params_from_iter(params.iter());

        let (spending, income, transaction_count): (i64, i64, i64) = self.conn().query_row(
            &format!("SELECT COALESCE(SUM({SPEND}), 0), COALESCE(SUM({INCOME}), 0), COUNT(*) FROM transactions t {where_sql}"),
            p(),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        Ok(OverviewSummary {
            income: Money::from_cents(income),
            spending: Money::from_cents(spending),
            net: Money::from_cents(income - spending),
            transaction_count,
            by_category: self.spending_by_category(&where_sql, &params)?,
            monthly: self.monthly_flow(&where_sql, &params)?,
            top_merchants: self.top_merchants(&where_sql, &params)?,
            net_worth: self.net_worth(filter, today)?,
        })
    }

    fn spending_by_category(
        &self,
        where_sql: &str,
        params: &[Value],
    ) -> StorageResult<Vec<CategoryTotal>> {
        let categories = self.list_categories()?;
        let by_id: HashMap<Id, &finance_core::Category> =
            categories.iter().map(|c| (c.id, c)).collect();

        let mut stmt = self.conn().prepare(&format!(
            "SELECT t.category_id, SUM({SPEND}), SUM(CASE WHEN {SPEND} <> 0 THEN 1 ELSE 0 END)
             FROM transactions t {where_sql} GROUP BY t.category_id"
        ))?;
        let rows = stmt.query_map(params_from_iter(params.iter()), |r| {
            Ok((
                r.get::<_, Option<Id>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;

        let mut groups: Vec<CategoryTotal> = Vec::new();
        for row in rows {
            let (category_id, total, count) = row?;
            if total <= 0 {
                continue;
            }
            let leaf = CategoryTotal {
                id: category_id,
                name: category_id
                    .and_then(|id| by_id.get(&id))
                    .map_or_else(|| "Uncategorized".to_string(), |c| c.name.clone()),
                total: Money::from_cents(total),
                count,
                children: Vec::new(),
            };
            let parent = category_id
                .and_then(|id| by_id.get(&id))
                .and_then(|c| c.parent_id);
            let group_id = parent.or(category_id);
            let group = match groups.iter_mut().position(|g| g.id == group_id) {
                Some(i) => &mut groups[i],
                None => {
                    groups.push(CategoryTotal {
                        id: group_id,
                        name: group_id
                            .and_then(|id| by_id.get(&id))
                            .map_or_else(|| "Uncategorized".to_string(), |c| c.name.clone()),
                        total: Money::ZERO,
                        count: 0,
                        children: Vec::new(),
                    });
                    groups.last_mut().expect("just pushed")
                }
            };
            group.total += leaf.total;
            group.count += leaf.count;
            if parent.is_some() {
                group.children.push(leaf);
            }
        }
        for g in &mut groups {
            g.children
                .sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
        }
        groups.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
        Ok(groups)
    }

    fn monthly_flow(&self, where_sql: &str, params: &[Value]) -> StorageResult<Vec<MonthlyFlow>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT substr(t.posted_date, 1, 7) AS month, SUM({INCOME}), SUM({SPEND})
             FROM transactions t {where_sql} GROUP BY month ORDER BY month"
        ))?;
        let rows = stmt.query_map(params_from_iter(params.iter()), |r| {
            Ok(MonthlyFlow {
                month: r.get(0)?,
                income: Money::from_cents(r.get(1)?),
                spending: Money::from_cents(r.get(2)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn top_merchants(
        &self,
        where_sql: &str,
        params: &[Value],
    ) -> StorageResult<Vec<MerchantTotal>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT COALESCE(t.clean_description, t.raw_description) AS merchant, SUM({SPEND}) AS total,
                    SUM(CASE WHEN {SPEND} <> 0 THEN 1 ELSE 0 END)
             FROM transactions t {where_sql}
             GROUP BY merchant HAVING total > 0 ORDER BY total DESC, merchant LIMIT 10"
        ))?;
        let rows = stmt.query_map(params_from_iter(params.iter()), |r| {
            Ok(MerchantTotal {
                name: r.get(0)?,
                total: Money::from_cents(r.get(1)?),
                count: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Month-end net worth of the filtered accounts (all accounts when none are
    /// selected). Balance at date d = current balance − transactions posted after d,
    /// which holds whether d is before or after an account's opening-balance date.
    fn net_worth(
        &self,
        filter: &TransactionFilter,
        today: NaiveDate,
    ) -> StorageResult<Vec<BalancePoint>> {
        let accounts: Vec<_> = self
            .list_accounts(true)?
            .into_iter()
            .filter(|a| filter.account_ids.is_empty() || filter.account_ids.contains(&a.id))
            .collect();
        if accounts.is_empty() {
            return Ok(Vec::new());
        }
        // Loan accounts without statements follow their estimate; the rest are rebuilt
        // from transactions.
        let estimates = self.loan_estimates()?;
        let (estimated, regular): (Vec<_>, Vec<_>) =
            accounts.iter().partition(|a| estimates.contains_key(&a.id));
        let current: Money = regular.iter().map(|a| a.current_balance).sum();
        let estimated_at = |date: NaiveDate| -> Money {
            estimated
                .iter()
                .map(|a| estimates[&a.id].balance_at(date))
                .sum()
        };
        let ids: Vec<Value> = accounts.iter().map(|a| Value::Integer(a.id)).collect();
        let marks = vec!["?"; ids.len()].join(",");

        let end = filter.to.unwrap_or(today);
        let start = match filter.from {
            Some(f) => f,
            None => {
                let first: Option<NaiveDate> = self.conn().query_row(
                    &format!(
                        "SELECT MIN(posted_date) FROM transactions WHERE account_id IN ({marks})"
                    ),
                    params_from_iter(ids.iter()),
                    |r| r.get(0),
                )?;
                let first = first
                    .into_iter()
                    .chain(estimated.iter().map(|a| estimates[&a.id].origination))
                    .min();
                match first {
                    Some(f) => f,
                    None => {
                        return Ok(vec![BalancePoint {
                            date: end,
                            value: current + estimated_at(end),
                        }])
                    }
                }
            }
        };
        if start > end {
            return Ok(Vec::new());
        }

        let mut dates = Vec::new();
        let mut d = last_day_of_month(start);
        while d < end {
            dates.push(d);
            d = last_day_of_month(d + chrono::Days::new(1));
        }
        dates.push(end);
        if dates.len() > MAX_POINTS {
            dates.drain(..dates.len() - MAX_POINTS);
        }

        let mut stmt = self.conn().prepare(&format!(
            "SELECT COALESCE(SUM(amount_cents), 0) FROM transactions
             WHERE account_id IN ({marks}) AND posted_date > ?"
        ))?;
        dates
            .into_iter()
            .map(|date| {
                let mut values = ids.clone();
                values.push(Value::Text(date.to_string()));
                let after: i64 = stmt.query_row(params_from_iter(values.iter()), |r| r.get(0))?;
                Ok(BalancePoint {
                    date,
                    value: current - Money::from_cents(after) + estimated_at(date),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RuleScope;
    use finance_core::{
        AccountInput, AccountKind, ImportMeta, ImportSource, NewTransaction, TransactionKind,
    };

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    fn setup() -> (Database, Id, Id) {
        let mut db = Database::open_in_memory().unwrap();
        let acct = |db: &mut Database, name: &str, kind, opening: i64, date| {
            db.create_account(AccountInput {
                institution_id: None,
                institution_name: None,
                name: name.into(),
                kind,
                last4: None,
                alias: None,
                currency: "USD".into(),
                opening_balance: Money::from_cents(opening),
                opening_date: date,
            })
            .unwrap()
            .id
        };
        let checking = acct(
            &mut db,
            "Checking",
            AccountKind::Checking,
            100_000,
            Some(d(9, 30)),
        );
        let card = acct(&mut db, "Card", AccountKind::CreditCard, 0, Some(d(9, 30)));
        let add = |db: &mut Database, account, rows: &[(NaiveDate, i64, &str, TransactionKind)]| {
            let rows: Vec<NewTransaction> = rows
                .iter()
                .map(|(date, cents, desc, kind)| NewTransaction {
                    posted_date: *date,
                    amount: Money::from_cents(*cents),
                    raw_description: desc.to_string(),
                    kind: *kind,
                    external_id: None,
                    dedupe_hash: format!("{date}{cents}{desc}"),
                    bank_category: None,
                })
                .collect();
            let meta = ImportMeta {
                source: ImportSource::File,
                file_name: None,
                file_sha256: None,
                profile: None,
                rows_total: 0,
                rows_skipped: 0,
            };
            db.import_transactions(account, &meta, &rows).unwrap();
        };
        use TransactionKind::*;
        add(
            &mut db,
            checking,
            &[
                (d(10, 1), 300_000, "ACME PAYROLL", Deposit),
                (d(10, 20), -20_000, "CHASE CREDIT CRD AUTOPAY", Payment),
                (d(11, 1), 300_000, "ACME PAYROLL", Deposit),
                (d(11, 3), -150_000, "RENT PROPERTY MGMT", Purchase),
            ],
        );
        add(
            &mut db,
            card,
            &[
                (d(10, 5), -1_549, "NETFLIX.COM", Purchase),
                (d(10, 9), -8_000, "TRADER JOE S #552", Purchase),
                (d(10, 22), 20_000, "AUTOMATIC PAYMENT - THANK", Payment),
                (d(11, 5), -1_549, "NETFLIX.COM", Purchase),
                (d(11, 9), -12_000, "TRADER JOE S #552", Purchase),
                (d(11, 12), 2_000, "TRADER JOE S RETURN", Refund),
            ],
        );
        db.apply_rules(&RuleScope::All).unwrap();
        db.match_transfers().unwrap();
        (db, checking, card)
    }

    #[test]
    fn totals_exclude_transfers_and_net_refunds() {
        let (db, _, _) = setup();
        let s = db
            .overview(&TransactionFilter::default(), d(11, 30))
            .unwrap();
        // Spending: 15.49*2 + 80 + 120 - 20 (refund) + 1500 rent; the 200 card payment is a transfer.
        assert_eq!(
            s.spending.cents(),
            1_549 * 2 + 8_000 + 12_000 - 2_000 + 150_000
        );
        assert_eq!(s.income.cents(), 600_000);
        assert_eq!(s.net, s.income - s.spending);

        assert_eq!(s.monthly.len(), 2);
        assert_eq!(s.monthly[0].month, "2026-10");
        assert_eq!(s.monthly[0].spending.cents(), 1_549 + 8_000);
        assert_eq!(s.monthly[1].income.cents(), 300_000);

        let names: Vec<_> = s.by_category.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["Uncategorized", "Food & dining", "Bills & subscriptions"],
            "rent has no category"
        );
        let food = &s.by_category[1];
        assert_eq!(food.total.cents(), 18_000);
        assert_eq!(food.children[0].name, "Groceries");

        assert_eq!(s.top_merchants[0].name, "Rent Property Mgmt");
        let tj = s
            .top_merchants
            .iter()
            .find(|m| m.name == "Trader Joe's")
            .unwrap();
        assert_eq!((tj.total.cents(), tj.count), (18_000, 3));
    }

    #[test]
    fn filters_scope_the_summary() {
        let (db, _, card) = setup();
        let s = db
            .overview(
                &TransactionFilter {
                    account_ids: vec![card],
                    from: Some(d(11, 1)),
                    ..Default::default()
                },
                d(11, 30),
            )
            .unwrap();
        assert_eq!(s.spending.cents(), 1_549 + 12_000 - 2_000);
        assert_eq!(s.income, Money::ZERO);
    }

    #[test]
    fn net_worth_history() {
        let (db, _, _) = setup();
        let s = db
            .overview(&TransactionFilter::default(), d(11, 30))
            .unwrap();
        let points: Vec<(String, i64)> = s
            .net_worth
            .iter()
            .map(|p| (p.date.to_string(), p.value.cents()))
            .collect();
        // Checking: 1000 opening (9/30) +3000 -200 = 3800 at 10/31; +3000 -1500 = 5300 at 11/30.
        // Card: 0 -15.49 -80 +200 = 104.51 at 10/31; -15.49 -120 +20 = -10.98 at 11/30.
        assert_eq!(
            points,
            [
                ("2026-10-31".to_string(), 380_000 + 10_451),
                ("2026-11-30".to_string(), 530_000 - 1_098),
            ]
        );
        assert_eq!(last_day_of_month(d(2, 10)), d(2, 28));
    }
}
