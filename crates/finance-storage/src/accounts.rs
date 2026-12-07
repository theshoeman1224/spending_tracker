//! Institutions and accounts.

use chrono::{DateTime, NaiveDate, Utc};
use finance_core::{Account, AccountInput, AccountKind, Id, Institution, Money};
use rusqlite::{params, OptionalExtension, Row, Transaction};

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

// Balance = opening balance + transactions dated after the opening date (a statement
// balance "as of" a date already includes that day's activity).
const ACCOUNT_SELECT: &str = "
    SELECT a.id, a.institution_id, i.name, a.name, a.kind, a.last4, a.alias, a.currency,
           a.opening_balance_cents, a.opening_date, a.archived, a.created_at,
           a.opening_balance_cents + COALESCE((
               SELECT SUM(t.amount_cents) FROM transactions t
               WHERE t.account_id = a.id
                 AND (a.opening_date IS NULL OR t.posted_date > a.opening_date)), 0),
           (SELECT COUNT(*) FROM transactions t WHERE t.account_id = a.id),
           (SELECT MAX(t.posted_date) FROM transactions t WHERE t.account_id = a.id)
    FROM accounts a
    LEFT JOIN institutions i ON i.id = a.institution_id";

/// Raw row; the `kind` string is checked after leaving rusqlite's closure.
struct AccountRow {
    id: Id,
    institution_id: Option<Id>,
    institution_name: Option<String>,
    name: String,
    kind: String,
    last4: Option<String>,
    alias: Option<String>,
    currency: String,
    opening_balance_cents: i64,
    opening_date: Option<NaiveDate>,
    archived: bool,
    created_at: DateTime<Utc>,
    current_balance_cents: i64,
    transaction_count: i64,
    last_transaction_date: Option<NaiveDate>,
}

impl AccountRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(AccountRow {
            id: r.get(0)?,
            institution_id: r.get(1)?,
            institution_name: r.get(2)?,
            name: r.get(3)?,
            kind: r.get(4)?,
            last4: r.get(5)?,
            alias: r.get(6)?,
            currency: r.get(7)?,
            opening_balance_cents: r.get(8)?,
            opening_date: r.get(9)?,
            archived: r.get(10)?,
            created_at: r.get(11)?,
            current_balance_cents: r.get(12)?,
            transaction_count: r.get(13)?,
            last_transaction_date: r.get(14)?,
        })
    }

    fn into_account(self) -> StorageResult<Account> {
        Ok(Account {
            id: self.id,
            institution_id: self.institution_id,
            institution_name: self.institution_name,
            name: self.name,
            kind: self.kind.parse::<AccountKind>()?,
            last4: self.last4,
            alias: self.alias,
            currency: self.currency,
            opening_balance: Money::from_cents(self.opening_balance_cents),
            opening_date: self.opening_date,
            archived: self.archived,
            created_at: self.created_at,
            current_balance: Money::from_cents(self.current_balance_cents),
            transaction_count: self.transaction_count,
            last_transaction_date: self.last_transaction_date,
        })
    }
}

impl Database {
    pub fn list_institutions(&self) -> StorageResult<Vec<Institution>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT id, name FROM institutions ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| {
            Ok(Institution {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn list_accounts(&self, include_archived: bool) -> StorageResult<Vec<Account>> {
        let sql = format!(
            "{ACCOUNT_SELECT} WHERE (?1 OR a.archived = 0)
             ORDER BY a.archived, i.name COLLATE NOCASE, a.name COLLATE NOCASE"
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map([include_archived], AccountRow::from_row)?;
        let mut accounts = rows
            .map(|r| r?.into_account())
            .collect::<StorageResult<Vec<_>>>()?;
        self.apply_loan_estimates(&mut accounts)?;
        Ok(accounts)
    }

    pub fn get_account(&self, id: Id) -> StorageResult<Account> {
        let sql = format!("{ACCOUNT_SELECT} WHERE a.id = ?1");
        self.conn()
            .query_row(&sql, [id], AccountRow::from_row)
            .optional()?
            .ok_or(StorageError::NotFound {
                entity: "account",
                id,
            })?
            .into_account()
            .and_then(|mut a| {
                self.apply_loan_estimates(std::slice::from_mut(&mut a))?;
                Ok(a)
            })
    }

    pub fn create_account(&mut self, input: AccountInput) -> StorageResult<Account> {
        let input = input.normalized()?;
        let tx = self.conn_mut().transaction()?;
        let institution_id = resolve_institution(&tx, &input)?;
        tx.execute(
            "INSERT INTO accounts (institution_id, name, kind, last4, alias, currency,
                 opening_balance_cents, opening_date, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                institution_id,
                input.name,
                input.kind.as_str(),
                input.last4,
                input.alias,
                input.currency,
                input.opening_balance.cents(),
                input.opening_date,
                Utc::now(),
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        self.get_account(id)
    }

    pub fn update_account(&mut self, id: Id, input: AccountInput) -> StorageResult<Account> {
        let input = input.normalized()?;
        let tx = self.conn_mut().transaction()?;
        let institution_id = resolve_institution(&tx, &input)?;
        let changed = tx.execute(
            "UPDATE accounts SET institution_id = ?1, name = ?2, kind = ?3, last4 = ?4,
                 alias = ?5, currency = ?6, opening_balance_cents = ?7, opening_date = ?8
             WHERE id = ?9",
            params![
                institution_id,
                input.name,
                input.kind.as_str(),
                input.last4,
                input.alias,
                input.currency,
                input.opening_balance.cents(),
                input.opening_date,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "account",
                id,
            });
        }
        tx.commit()?;
        self.get_account(id)
    }

    pub fn set_account_archived(&mut self, id: Id, archived: bool) -> StorageResult<Account> {
        let changed = self.conn().execute(
            "UPDATE accounts SET archived = ?1 WHERE id = ?2",
            params![archived, id],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "account",
                id,
            });
        }
        self.get_account(id)
    }

    /// Permanently delete an account **and all of its transactions and imports**.
    pub fn delete_account(&mut self, id: Id) -> StorageResult<()> {
        let changed = self
            .conn()
            .execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "account",
                id,
            });
        }
        Ok(())
    }

    /// Number of transactions on an account (shown before a delete is confirmed).
    pub fn account_transaction_count(&self, id: Id) -> StorageResult<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM transactions WHERE account_id = ?1",
            [id],
            |r| r.get(0),
        )?)
    }
}

/// Use the given institution id, or find-or-create one by name.
fn resolve_institution(tx: &Transaction<'_>, input: &AccountInput) -> StorageResult<Option<Id>> {
    if let Some(id) = input.institution_id {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM institutions WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        return if exists {
            Ok(Some(id))
        } else {
            Err(StorageError::NotFound {
                entity: "institution",
                id,
            })
        };
    }
    let Some(name) = &input.institution_name else {
        return Ok(None);
    };
    if let Some(id) = tx
        .query_row("SELECT id FROM institutions WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?
    {
        return Ok(Some(id));
    }
    tx.execute(
        "INSERT INTO institutions (name, created_at) VALUES (?1, ?2)",
        params![name, Utc::now()],
    )?;
    Ok(Some(tx.last_insert_rowid()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::ValidationError;

    fn card(institution: &str, name: &str) -> AccountInput {
        AccountInput {
            institution_id: None,
            institution_name: Some(institution.into()),
            name: name.into(),
            kind: AccountKind::CreditCard,
            last4: Some("4242".into()),
            alias: None,
            currency: "USD".into(),
            opening_balance: Money::from_cents(-12_345),
            opening_date: NaiveDate::from_ymd_opt(2026, 1, 1),
        }
    }

    #[test]
    fn create_get_list() {
        let mut db = Database::open_in_memory().unwrap();
        let a = db.create_account(card("Chase", "Sapphire")).unwrap();
        let b = db.create_account(card("chase", "Freedom")).unwrap();
        let c = db.create_account(card("Amex", "Gold")).unwrap();

        // Institution names are matched case-insensitively and reused.
        assert_eq!(a.institution_id, b.institution_id);
        assert_ne!(a.institution_id, c.institution_id);
        assert_eq!(db.list_institutions().unwrap().len(), 2);

        assert_eq!(a.kind, AccountKind::CreditCard);
        assert_eq!(a.opening_balance.cents(), -12_345);
        assert_eq!(a.opening_date, NaiveDate::from_ymd_opt(2026, 1, 1));
        assert_eq!(db.get_account(a.id).unwrap(), a);

        let names: Vec<_> = db
            .list_accounts(false)
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Gold", "Freedom", "Sapphire"]);
    }

    #[test]
    fn update_archive_delete() {
        let mut db = Database::open_in_memory().unwrap();
        let a = db.create_account(card("Chase", "Sapphire")).unwrap();

        let mut edit = card("Ally", "Savings");
        edit.kind = AccountKind::Savings;
        edit.last4 = None;
        let updated = db.update_account(a.id, edit).unwrap();
        assert_eq!(updated.name, "Savings");
        assert_eq!(updated.kind, AccountKind::Savings);
        assert_eq!(updated.institution_name.as_deref(), Some("Ally"));
        assert_eq!(updated.last4, None);
        assert_eq!(updated.created_at, a.created_at);

        db.set_account_archived(a.id, true).unwrap();
        assert!(db.list_accounts(false).unwrap().is_empty());
        assert_eq!(db.list_accounts(true).unwrap().len(), 1);

        assert_eq!(db.account_transaction_count(a.id).unwrap(), 0);
        db.delete_account(a.id).unwrap();
        assert!(matches!(
            db.get_account(a.id),
            Err(StorageError::NotFound { .. })
        ));
        assert!(matches!(
            db.delete_account(a.id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn validation_and_missing_ids() {
        let mut db = Database::open_in_memory().unwrap();
        let mut bad = card("Chase", "Sapphire");
        bad.last4 = Some("12345".into());
        assert!(matches!(
            db.create_account(bad),
            Err(StorageError::Validation(ValidationError::BadLast4))
        ));

        let mut ghost = card("Chase", "Sapphire");
        ghost.institution_id = Some(77);
        assert!(matches!(
            db.create_account(ghost),
            Err(StorageError::NotFound {
                entity: "institution",
                id: 77
            })
        ));
        assert!(matches!(
            db.update_account(5, card("Chase", "x")),
            Err(StorageError::NotFound {
                entity: "account",
                id: 5
            })
        ));
        // Nothing half-written by the failed calls.
        assert!(db.list_institutions().unwrap().is_empty());
    }

    #[test]
    fn deleting_account_cascades_to_transactions() {
        let mut db = Database::open_in_memory().unwrap();
        let a = db.create_account(card("Chase", "Sapphire")).unwrap();
        db.conn()
            .execute(
                "INSERT INTO transactions (account_id, posted_date, amount_cents, raw_description,
                     dedupe_hash, created_at) VALUES (?1, '2026-01-02', -500, 'COFFEE', 'h1', 'now')",
                [a.id],
            )
            .unwrap();
        assert_eq!(db.account_transaction_count(a.id).unwrap(), 1);
        db.delete_account(a.id).unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}
