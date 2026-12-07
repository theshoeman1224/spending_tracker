//! Detected subscriptions: re-scanning history, listing with live figures, dismissing.

use std::collections::{HashMap, HashSet};

use chrono::{NaiveDate, Utc};
use finance_core::subscription::{detect, stats, Charge};
use finance_core::{Cadence, DetectStats, Id, Money, Subscription};
use rusqlite::params;

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

struct Existing {
    id: Id,
    merchant: String,
    cadence: String,
    amount: i64,
    transaction_ids: HashSet<Id>,
}

fn similar_amount(a: i64, b: i64) -> bool {
    let (lo, hi) = (a.min(b) as f64, a.max(b) as f64);
    hi <= lo * 1.2 + 100.0
}

impl Database {
    /// Re-run detection over all history. Known subscriptions keep their identity (and a
    /// dismissal) when the same charges, or the same merchant at a similar price, are
    /// found again; ones no longer found are removed unless dismissed.
    pub fn detect_subscriptions(&mut self) -> StorageResult<DetectStats> {
        // Loan payments are tracked on the Loans page, not as subscriptions.
        let loan_payments = self.loan_payment_ids()?;
        let charges: Vec<Charge> = {
            let mut stmt = self.conn().prepare(
                "SELECT id, posted_date, -amount_cents, COALESCE(clean_description, raw_description)
                 FROM transactions
                 WHERE amount_cents < 0 AND kind IN ('purchase', 'fee', 'other')
                   AND transfer_pair_id IS NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(Charge {
                    transaction_id: r.get(0)?,
                    date: r.get(1)?,
                    amount: Money::from_cents(r.get(2)?),
                    merchant: r.get(3)?,
                })
            })?;
            rows.filter(|r| {
                r.as_ref()
                    .map_or(true, |c| !loan_payments.contains(&c.transaction_id))
            })
            .collect::<Result<_, _>>()?
        };
        let detected = detect(&charges);

        let mut existing: Vec<Existing> = {
            let mut stmt = self.conn().prepare(
                "SELECT id, merchant, cadence, amount_cents FROM subscriptions ORDER BY id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(Existing {
                    id: r.get(0)?,
                    merchant: r.get(1)?,
                    cadence: r.get(2)?,
                    amount: r.get(3)?,
                    transaction_ids: HashSet::new(),
                })
            })?;
            rows.collect::<Result<_, _>>()?
        };
        {
            let mut stmt = self.conn().prepare(
                "SELECT subscription_id, id FROM transactions WHERE subscription_id IS NOT NULL",
            )?;
            let mut rows = stmt.query([])?;
            let index: HashMap<Id, usize> = existing
                .iter()
                .enumerate()
                .map(|(i, e)| (e.id, i))
                .collect();
            while let Some(r) = rows.next()? {
                if let Some(&i) = index.get(&r.get::<_, Id>(0)?) {
                    existing[i].transaction_ids.insert(r.get(1)?);
                }
            }
        }

        let now = Utc::now();
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "UPDATE transactions SET subscription_id = NULL WHERE subscription_id IS NOT NULL",
            [],
        )?;
        let mut claimed: HashSet<Id> = HashSet::new();
        let mut result = DetectStats::default();
        for series in &detected {
            let amount = series.latest_amount.cents();
            let by_overlap = existing.iter().find(|e| {
                !claimed.contains(&e.id)
                    && series
                        .transaction_ids
                        .iter()
                        .any(|t| e.transaction_ids.contains(t))
            });
            let by_identity = || {
                existing.iter().find(|e| {
                    !claimed.contains(&e.id)
                        && e.merchant.eq_ignore_ascii_case(&series.merchant)
                        && e.cadence == series.cadence.as_str()
                        && similar_amount(e.amount, amount)
                })
            };
            let id = match by_overlap.or_else(by_identity) {
                Some(e) => {
                    tx.execute(
                        "UPDATE subscriptions SET merchant = ?1, cadence = ?2, amount_cents = ?3 WHERE id = ?4",
                        params![series.merchant, series.cadence.as_str(), amount, e.id],
                    )?;
                    e.id
                }
                None => {
                    tx.execute(
                        "INSERT INTO subscriptions (merchant, cadence, amount_cents, created_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![series.merchant, series.cadence.as_str(), amount, now],
                    )?;
                    result.new += 1;
                    tx.last_insert_rowid()
                }
            };
            claimed.insert(id);
            let mut link =
                tx.prepare_cached("UPDATE transactions SET subscription_id = ?1 WHERE id = ?2")?;
            for t in &series.transaction_ids {
                link.execute(params![id, t])?;
            }
        }
        for e in &existing {
            if !claimed.contains(&e.id) {
                tx.execute(
                    "DELETE FROM subscriptions WHERE id = ?1 AND dismissed = 0",
                    [e.id],
                )?;
            }
        }
        tx.commit()?;
        result.found = detected.len() as i64;
        Ok(result)
    }

    /// Subscriptions that currently have charges, most expensive first.
    pub fn list_subscriptions(&self, today: NaiveDate) -> StorageResult<Vec<Subscription>> {
        struct Head {
            id: Id,
            merchant: String,
            cadence: String,
            dismissed: bool,
        }
        let heads: Vec<Head> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT id, merchant, cadence, dismissed FROM subscriptions")?;
            let rows = stmt.query_map([], |r| {
                Ok(Head {
                    id: r.get(0)?,
                    merchant: r.get(1)?,
                    cadence: r.get(2)?,
                    dismissed: r.get(3)?,
                })
            })?;
            rows.collect::<Result<_, _>>()?
        };

        let mut charges: HashMap<Id, Vec<(NaiveDate, Money)>> = HashMap::new();
        let mut accounts: HashMap<Id, Vec<String>> = HashMap::new();
        let mut category: HashMap<Id, Option<String>> = HashMap::new();
        {
            let mut stmt = self.conn().prepare(
                "SELECT t.subscription_id, t.posted_date, -t.amount_cents, COALESCE(a.alias, a.name), c.name
                 FROM transactions t
                 JOIN accounts a ON a.id = t.account_id
                 LEFT JOIN categories c ON c.id = t.category_id
                 WHERE t.subscription_id IS NOT NULL
                 ORDER BY t.posted_date, t.id",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let id: Id = r.get(0)?;
                charges
                    .entry(id)
                    .or_default()
                    .push((r.get(1)?, Money::from_cents(r.get(2)?)));
                let label: String = r.get(3)?;
                let list = accounts.entry(id).or_default();
                if !list.contains(&label) {
                    list.push(label);
                }
                // The latest charge's category wins.
                category.insert(id, r.get(4)?);
            }
        }

        let mut out = Vec::new();
        for h in heads {
            let Some(list) = charges.get(&h.id) else {
                continue;
            };
            let cadence: Cadence = h.cadence.parse()?;
            let Some(stats) = stats(list, cadence, today) else {
                continue;
            };
            out.push(Subscription {
                id: h.id,
                merchant: h.merchant,
                cadence,
                dismissed: h.dismissed,
                category_name: category.remove(&h.id).flatten(),
                account_labels: accounts.remove(&h.id).unwrap_or_default(),
                stats,
            });
        }
        out.sort_by(|a, b| {
            b.stats
                .monthly_cost
                .cmp(&a.stats.monthly_cost)
                .then_with(|| a.merchant.cmp(&b.merchant))
        });
        Ok(out)
    }

    pub fn set_subscription_dismissed(&mut self, id: Id, dismissed: bool) -> StorageResult<()> {
        let changed = self.conn().execute(
            "UPDATE subscriptions SET dismissed = ?1 WHERE id = ?2",
            params![dismissed, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "subscription",
                id,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Months;
    use finance_core::{
        AccountInput, AccountKind, ImportMeta, ImportSource, NewTransaction, SubscriptionStatus,
        TransactionFilter, TransactionKind,
    };

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn setup() -> (Database, Id) {
        let mut db = Database::open_in_memory().unwrap();
        let card = db
            .create_account(AccountInput {
                institution_id: None,
                institution_name: None,
                name: "Card".into(),
                kind: AccountKind::CreditCard,
                last4: None,
                alias: None,
                currency: "USD".into(),
                opening_balance: Money::ZERO,
                opening_date: None,
            })
            .unwrap()
            .id;
        (db, card)
    }

    fn add(db: &mut Database, account: Id, rows: &[(NaiveDate, i64, &str)]) {
        let rows: Vec<NewTransaction> = rows
            .iter()
            .map(|(date, cents, desc)| NewTransaction {
                posted_date: *date,
                amount: Money::from_cents(*cents),
                raw_description: desc.to_string(),
                kind: TransactionKind::Purchase,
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
        db.apply_rules(&crate::RuleScope::All).unwrap();
    }

    fn monthly(
        start: &str,
        n: u32,
        cents: i64,
        desc: &'static str,
    ) -> Vec<(NaiveDate, i64, &'static str)> {
        (0..n)
            .map(|i| {
                (
                    d(start).checked_add_months(Months::new(i)).unwrap(),
                    -cents,
                    desc,
                )
            })
            .collect()
    }

    #[test]
    fn detect_list_dismiss_and_rescan() {
        let (mut db, card) = setup();
        add(
            &mut db,
            card,
            &monthly("2026-06-15", 5, 1549, "NETFLIX.COM"),
        );
        add(
            &mut db,
            card,
            &monthly("2026-06-03", 5, 1199, "SPOTIFY USA"),
        );
        add(
            &mut db,
            card,
            &[
                (d("2026-07-04"), -6412, "TRADER JOE S #552"),
                (d("2026-08-11"), -2210, "TRADER JOE S #552"),
            ],
        );

        assert_eq!(
            db.detect_subscriptions().unwrap(),
            DetectStats { found: 2, new: 2 }
        );
        let subs = db.list_subscriptions(d("2026-11-01")).unwrap();
        let names: Vec<_> = subs.iter().map(|s| s.merchant.as_str()).collect();
        assert_eq!(names, ["Netflix", "Spotify"], "most expensive first");
        let netflix = &subs[0];
        assert_eq!(netflix.cadence, Cadence::Monthly);
        assert_eq!(netflix.stats.charge_count, 5);
        assert_eq!(netflix.stats.next_expected, d("2026-11-15"));
        assert_eq!(netflix.stats.status, SubscriptionStatus::Active);
        assert_eq!(netflix.category_name.as_deref(), Some("Streaming"));
        assert_eq!(netflix.account_labels, ["Card"]);

        // Filtering transactions to subscriptions.
        let only = |db: &Database| {
            db.query_transactions(&TransactionFilter {
                subscriptions_only: true,
                ..Default::default()
            })
            .unwrap()
            .total_count
        };
        assert_eq!(only(&db), 10);
        let one = db
            .query_transactions(&TransactionFilter {
                subscription_id: Some(netflix.id),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(one.total_count, 5);
        assert!(one
            .rows
            .iter()
            .all(|r| r.subscription_id == Some(netflix.id)));

        // Dismissing hides it from the filter, and survives a re-scan with new charges.
        db.set_subscription_dismissed(netflix.id, true).unwrap();
        assert_eq!(only(&db), 5);
        add(
            &mut db,
            card,
            &monthly("2026-11-15", 1, 1799, "NETFLIX.COM"),
        );
        assert_eq!(
            db.detect_subscriptions().unwrap(),
            DetectStats { found: 2, new: 0 }
        );
        let subs = db.list_subscriptions(d("2026-11-20")).unwrap();
        let n = subs.iter().find(|s| s.merchant == "Netflix").unwrap();
        assert_eq!(n.id, netflix.id);
        assert!(n.dismissed);
        assert_eq!(n.stats.price_changes.len(), 1);
        assert!(db
            .query_transactions(&TransactionFilter::default())
            .unwrap()
            .rows
            .iter()
            .all(|r| r.subscription_id != Some(netflix.id)));

        // A subscription whose charges disappear (import undone) is dropped.
        db.set_subscription_dismissed(netflix.id, false).unwrap();
        let spotify_batch = db
            .list_imports(10)
            .unwrap()
            .into_iter()
            .find(|b| b.rows_imported == 5 && b.id == 2)
            .unwrap();
        db.undo_import(spotify_batch.id).unwrap();
        assert_eq!(db.detect_subscriptions().unwrap().found, 1);
        let subs = db.list_subscriptions(d("2026-11-20")).unwrap();
        assert_eq!(subs.len(), 1);
        assert!(matches!(
            db.set_subscription_dismissed(999, true),
            Err(StorageError::NotFound { .. })
        ));
    }
}
