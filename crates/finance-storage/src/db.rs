//! Opening the (optionally encrypted) database and running migrations.

use std::path::Path;
use std::sync::LazyLock;

use rusqlite::{Connection, ErrorCode};
use rusqlite_migration::{Migrations, M};

use crate::error::{StorageError, StorageResult};

static MIGRATIONS: LazyLock<Migrations<'static>> = LazyLock::new(|| {
    Migrations::new(vec![
        M::up(include_str!("../migrations/0001_initial.sql")),
        M::up(include_str!("../migrations/0002_imports.sql")),
        M::up(include_str!("../migrations/0003_categories_rules.sql")),
        M::up(include_str!("../migrations/0004_subscriptions_loans.sql")),
        M::up(include_str!("../migrations/0005_settings.sql")),
    ])
});

/// A handle to the finance database. Not `Sync`: wrap it in a `Mutex` to share it.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open (creating if needed) an encrypted database at `path`.
    ///
    /// `key` is the SQLCipher passphrase. A wrong key fails with
    /// [`StorageError::WrongKey`] rather than corrupting anything.
    pub fn open_encrypted(path: impl AsRef<Path>, key: &str) -> StorageResult<Self> {
        if key.is_empty() {
            return Err(StorageError::WrongKey);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "key", key)?;
        Self::init(conn)
    }

    /// Open an unencrypted in-memory database (tests, previews).
    pub fn open_in_memory() -> StorageResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> StorageResult<Self> {
        // The first real read is what fails when the key is wrong.
        match conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        }) {
            Ok(_) => {}
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::NotADatabase => {
                return Err(StorageError::WrongKey);
            }
            Err(e) => return Err(e.into()),
        }
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        MIGRATIONS.to_latest(&mut conn)?;
        Ok(Database { conn })
    }

    /// SQLCipher version string; `None` would mean plain SQLite was linked.
    pub fn cipher_version(&self) -> StorageResult<Option<String>> {
        let mut stmt = self.conn.prepare("PRAGMA cipher_version")?;
        let mut rows = stmt.query([])?;
        Ok(match rows.next()? {
            Some(row) => Some(row.get(0)?),
            None => None,
        })
    }

    pub fn schema_version(&self) -> StorageResult<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().unwrap();
    }

    /// A database last opened by milestone 2 (schema 2, with data) upgrades cleanly and
    /// its transactions get categorized.
    #[test]
    fn upgrades_schema_2_database_with_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("finance.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "key", "k").unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            MIGRATIONS.to_version(&mut conn, 2).unwrap();
            conn.execute_batch(
                "INSERT INTO accounts (name, kind, currency, opening_balance_cents, created_at)
                     VALUES ('Card', 'credit_card', 'USD', 0, 'now');
                 INSERT INTO transactions (account_id, posted_date, amount_cents, raw_description,
                     kind, dedupe_hash, created_at)
                     VALUES (1, '2026-11-01', -1549, 'NETFLIX.COM', 'purchase', 'h1', 'now');",
            )
            .unwrap();
        }
        let mut db = Database::open_encrypted(&path, "k").unwrap();
        assert_eq!(db.schema_version().unwrap(), 5);
        assert!(db.needs_categorization().unwrap());
        db.apply_rules(&crate::RuleScope::All).unwrap();
        assert!(!db.needs_categorization().unwrap());
        let row = db.get_transaction(1).unwrap();
        assert_eq!(row.category_name.as_deref(), Some("Streaming"));
        assert_eq!(row.description, "Netflix");
    }

    #[test]
    fn in_memory_db_migrates_and_enforces_foreign_keys() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), 5);
        let err = db
            .conn()
            .execute(
                "INSERT INTO transactions (account_id, posted_date, amount_cents, raw_description,
                     dedupe_hash, created_at) VALUES (999, '2026-01-01', -100, 'x', 'h', 'now')",
                [],
            )
            .unwrap_err();
        assert!(err.to_string().contains("FOREIGN KEY"), "{err}");
    }

    #[test]
    fn encrypted_file_round_trip_and_wrong_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("finance.db");

        {
            let db = Database::open_encrypted(&path, "correct horse").unwrap();
            assert!(
                db.cipher_version().unwrap().is_some(),
                "SQLCipher not linked"
            );
            db.conn()
                .execute(
                    "INSERT INTO institutions (name, created_at) VALUES ('Secret Bank', 'now')",
                    [],
                )
                .unwrap();
            // Fold the WAL into the main file so the on-disk check below sees the data.
            db.conn()
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
        }

        let bytes = std::fs::read(&path).unwrap();
        assert!(
            !bytes.starts_with(b"SQLite format 3"),
            "file header is plaintext"
        );
        assert!(
            !bytes.windows(11).any(|w| w == b"Secret Bank"),
            "plaintext data found on disk"
        );

        assert!(matches!(
            Database::open_encrypted(&path, "wrong key"),
            Err(StorageError::WrongKey)
        ));
        assert!(matches!(
            Database::open_encrypted(&path, ""),
            Err(StorageError::WrongKey)
        ));

        let db = Database::open_encrypted(&path, "correct horse").unwrap();
        let name: String = db
            .conn()
            .query_row("SELECT name FROM institutions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "Secret Bank");
    }
}
