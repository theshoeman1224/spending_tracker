//! Matching transfers between the user's own accounts (card payments from checking,
//! moves to savings) so merged views don't count the same money twice.

use chrono::NaiveDate;
use finance_core::Id;
use rusqlite::params;

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

/// Days apart the two sides of a transfer may post (card payments often take 1–3).
pub const TRANSFER_WINDOW_DAYS: i64 = 5;

struct Candidate {
    id: Id,
    account_id: Id,
    date: NaiveDate,
    amount: i64,
    kind: String,
}

impl Database {
    /// Pair unmatched outflows with inflows of the same amount on a different account
    /// within [`TRANSFER_WINDOW_DAYS`]. At least one side must be a payment or transfer,
    /// so an ATM withdrawal and an unrelated deposit of the same amount are never
    /// paired. Returns how many pairs were made.
    pub fn match_transfers(&mut self) -> StorageResult<i64> {
        let load = |sql: &str| -> StorageResult<Vec<Candidate>> {
            let mut stmt = self.conn().prepare(sql)?;
            let rows = stmt.query_map([], |r| {
                Ok(Candidate {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    date: r.get(2)?,
                    amount: r.get(3)?,
                    kind: r.get(4)?,
                })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        let base = "SELECT id, account_id, posted_date, amount_cents, kind FROM transactions
                    WHERE transfer_pair_id IS NULL AND no_transfer_match = 0";
        let outflows = load(&format!(
            "{base} AND amount_cents < 0 AND kind IN ('payment', 'transfer', 'withdrawal')
             ORDER BY posted_date, id"
        ))?;
        let mut inflows = load(&format!(
            "{base} AND amount_cents > 0 AND kind IN ('payment', 'transfer', 'deposit')
             ORDER BY posted_date, id"
        ))?;

        let is_move = |kind: &str| kind == "payment" || kind == "transfer";
        let mut pairs: Vec<(Id, Id)> = Vec::new();
        for out in &outflows {
            let best = inflows
                .iter()
                .enumerate()
                .filter(|(_, i)| {
                    i.amount == -out.amount
                        && i.account_id != out.account_id
                        && (i.date - out.date).num_days().abs() <= TRANSFER_WINDOW_DAYS
                        && (is_move(&out.kind) || is_move(&i.kind))
                })
                .min_by_key(|(_, i)| ((i.date - out.date).num_days().abs(), i.id))
                .map(|(idx, _)| idx);
            if let Some(idx) = best {
                pairs.push((out.id, inflows.swap_remove(idx).id));
            }
        }

        let tx = self.conn_mut().transaction()?;
        for (a, b) in &pairs {
            tx.execute(
                "UPDATE transactions SET transfer_pair_id = ?1 WHERE id = ?2",
                params![b, a],
            )?;
            tx.execute(
                "UPDATE transactions SET transfer_pair_id = ?1 WHERE id = ?2",
                params![a, b],
            )?;
        }
        tx.commit()?;
        Ok(pairs.len() as i64)
    }

    /// Undo a transfer match (both sides). Neither side is matched automatically again.
    pub fn unpair_transfer(&mut self, id: Id) -> StorageResult<()> {
        let tx = self.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE transactions SET transfer_pair_id = NULL, no_transfer_match = 1
             WHERE id = ?1 OR transfer_pair_id = ?1",
            [id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "transaction",
                id,
            });
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::{
        AccountInput, AccountKind, ImportMeta, ImportSource, Money, NewTransaction,
        TransactionFilter, TransactionKind,
    };

    fn account(db: &mut Database, name: &str, kind: AccountKind) -> Id {
        db.create_account(AccountInput {
            institution_id: None,
            institution_name: None,
            name: name.into(),
            kind,
            last4: None,
            alias: None,
            currency: "USD".into(),
            opening_balance: Money::ZERO,
            opening_date: None,
        })
        .unwrap()
        .id
    }

    fn add(db: &mut Database, account: Id, rows: &[(u32, i64, &str, TransactionKind)]) {
        let rows: Vec<NewTransaction> = rows
            .iter()
            .map(|(day, cents, desc, kind)| NewTransaction {
                posted_date: NaiveDate::from_ymd_opt(2026, 11, *day).unwrap(),
                amount: Money::from_cents(*cents),
                raw_description: desc.to_string(),
                kind: *kind,
                external_id: None,
                dedupe_hash: format!("{account}-{day}-{cents}-{desc}"),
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
    }

    fn pair_of(db: &Database, needle: &str) -> Option<Id> {
        db.query_transactions(&TransactionFilter {
            search: Some(needle.into()),
            ..Default::default()
        })
        .unwrap()
        .rows[0]
            .transfer_pair_id
    }

    #[test]
    fn pairs_card_payments_and_savings_moves() {
        use TransactionKind::*;
        let mut db = Database::open_in_memory().unwrap();
        let checking = account(&mut db, "Checking", AccountKind::Checking);
        let card = account(&mut db, "Card", AccountKind::CreditCard);
        let savings = account(&mut db, "Savings", AccountKind::Savings);
        add(
            &mut db,
            checking,
            &[
                (5, -50_000, "CHASE CREDIT CRD AUTOPAY", Payment),
                (10, -100_000, "ONLINE TRANSFER TO SAV", Transfer),
                (12, -6_000, "ATM WITHDRAWAL", Withdrawal),
                (20, -50_000, "RENT", Purchase),
            ],
        );
        add(
            &mut db,
            card,
            &[
                (7, 50_000, "AUTOMATIC PAYMENT - THANK", Payment),
                (20, -50_000, "BIG PURCHASE", Purchase),
            ],
        );
        add(
            &mut db,
            savings,
            &[
                (10, 100_000, "TRANSFER FROM CHK", Transfer),
                (12, 6_000, "CASH DEPOSIT", Deposit),
            ],
        );

        assert_eq!(db.match_transfers().unwrap(), 2);
        let autopay = db
            .query_transactions(&TransactionFilter {
                search: Some("AUTOPAY".into()),
                ..Default::default()
            })
            .unwrap()
            .rows
            .remove(0);
        let payment = db
            .query_transactions(&TransactionFilter {
                search: Some("THANK".into()),
                ..Default::default()
            })
            .unwrap()
            .rows
            .remove(0);
        assert_eq!(autopay.transfer_pair_id, Some(payment.id));
        assert_eq!(payment.transfer_pair_id, Some(autopay.id));
        assert_eq!(payment.transfer_account_label.as_deref(), Some("Checking"));
        assert!(pair_of(&db, "TRANSFER FROM").is_some());
        assert_eq!(
            pair_of(&db, "ATM"),
            None,
            "withdrawal + deposit is not enough"
        );
        assert_eq!(pair_of(&db, "RENT"), None, "purchases never pair");

        // hide_transfers drops both sides of both pairs.
        let visible = db
            .query_transactions(&TransactionFilter {
                hide_transfers: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(visible.total_count, 4);

        // Matching again is a no-op; unpairing sticks.
        assert_eq!(db.match_transfers().unwrap(), 0);
        db.unpair_transfer(autopay.id).unwrap();
        assert_eq!(pair_of(&db, "AUTOPAY"), None);
        assert_eq!(pair_of(&db, "THANK"), None);
        assert_eq!(db.match_transfers().unwrap(), 0);
    }

    #[test]
    fn window_and_closest_date() {
        use TransactionKind::*;
        let mut db = Database::open_in_memory().unwrap();
        let checking = account(&mut db, "Checking", AccountKind::Checking);
        let card = account(&mut db, "Card", AccountKind::CreditCard);
        add(
            &mut db,
            checking,
            &[
                (1, -2_500, "PAYMENT TO CARD", Payment),
                (20, -9_900, "PAYMENT TO CARD B", Payment),
            ],
        );
        add(
            &mut db,
            card,
            &[
                (3, 2_500, "PAYMENT A", Payment),
                (5, 2_500, "PAYMENT B", Payment),
                (28, 9_900, "PAYMENT LATE", Payment),
            ],
        );
        assert_eq!(db.match_transfers().unwrap(), 1);
        assert!(pair_of(&db, "PAYMENT A").is_some(), "closest date wins");
        assert_eq!(
            pair_of(&db, "PAYMENT LATE"),
            None,
            "8 days apart is outside the window"
        );
    }
}
