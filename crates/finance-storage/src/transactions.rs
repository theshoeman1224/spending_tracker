//! Transactions: importing with dedupe, the filtered query behind every view, edits,
//! and undoing an import.

use chrono::{NaiveDate, Utc};
use std::collections::HashMap;

use finance_core::{
    AccountKind, CategorySource, Direction, Id, ImportBatch, ImportMeta, ImportSummary, Money,
    NewTransaction, Tag, TransactionFilter, TransactionKind, TransactionPage, TransactionPatch,
    TransactionRow, TransactionSort,
};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

const ROW_SELECT: &str = "
    SELECT t.id, t.account_id, COALESCE(a.alias, a.name), a.kind, t.posted_date,
           t.amount_cents, COALESCE(t.clean_description, t.raw_description), t.raw_description,
           t.kind, t.bank_category, t.notes, t.needs_review, t.import_batch_id,
           t.category_id, c.name, pc.name, t.category_source, t.transfer_pair_id,
           COALESCE(pa.alias, pa.name),
           CASE WHEN sub.dismissed = 0 THEN t.subscription_id END
    FROM transactions t
    JOIN accounts a ON a.id = t.account_id
    LEFT JOIN categories c ON c.id = t.category_id
    LEFT JOIN categories pc ON pc.id = c.parent_id
    LEFT JOIN transactions pt ON pt.id = t.transfer_pair_id
    LEFT JOIN accounts pa ON pa.id = pt.account_id
    LEFT JOIN subscriptions sub ON sub.id = t.subscription_id";

struct RawRow {
    id: Id,
    account_id: Id,
    account_label: String,
    account_kind: String,
    posted_date: NaiveDate,
    amount_cents: i64,
    description: String,
    raw_description: String,
    kind: String,
    bank_category: Option<String>,
    notes: Option<String>,
    needs_review: bool,
    import_batch_id: Option<Id>,
    category_id: Option<Id>,
    category_name: Option<String>,
    category_group: Option<String>,
    category_source: Option<String>,
    transfer_pair_id: Option<Id>,
    transfer_account_label: Option<String>,
    subscription_id: Option<Id>,
}

impl RawRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(RawRow {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_label: r.get(2)?,
            account_kind: r.get(3)?,
            posted_date: r.get(4)?,
            amount_cents: r.get(5)?,
            description: r.get(6)?,
            raw_description: r.get(7)?,
            kind: r.get(8)?,
            bank_category: r.get(9)?,
            notes: r.get(10)?,
            needs_review: r.get(11)?,
            import_batch_id: r.get(12)?,
            category_id: r.get(13)?,
            category_name: r.get(14)?,
            category_group: r.get(15)?,
            category_source: r.get(16)?,
            transfer_pair_id: r.get(17)?,
            transfer_account_label: r.get(18)?,
            subscription_id: r.get(19)?,
        })
    }

    fn into_row(self) -> StorageResult<TransactionRow> {
        Ok(TransactionRow {
            id: self.id,
            account_id: self.account_id,
            account_label: self.account_label,
            account_kind: self.account_kind.parse::<AccountKind>()?,
            posted_date: self.posted_date,
            amount: Money::from_cents(self.amount_cents),
            description: self.description,
            raw_description: self.raw_description,
            kind: self.kind.parse::<TransactionKind>()?,
            bank_category: self.bank_category,
            notes: self.notes,
            needs_review: self.needs_review,
            import_batch_id: self.import_batch_id,
            category_id: self.category_id,
            category_name: self.category_name,
            category_group: self.category_group,
            category_source: self
                .category_source
                .map(|s| s.parse::<CategorySource>())
                .transpose()?,
            transfer_pair_id: self.transfer_pair_id,
            transfer_account_label: self.transfer_account_label,
            tags: Vec::new(),
            subscription_id: self.subscription_id,
        })
    }
}

/// `WHERE` clause and parameters for a filter (paging and sorting excluded).
pub(crate) fn where_clause(f: &TransactionFilter) -> (String, Vec<Value>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();
    let mut push = |clause: String, values: Vec<Value>| {
        clauses.push(clause);
        params.extend(values);
    };

    if !f.account_ids.is_empty() {
        let marks = vec!["?"; f.account_ids.len()].join(",");
        push(
            format!("t.account_id IN ({marks})"),
            f.account_ids.iter().map(|id| Value::Integer(*id)).collect(),
        );
    }
    if let Some(from) = f.from {
        push(
            "t.posted_date >= ?".into(),
            vec![Value::Text(from.to_string())],
        );
    }
    if let Some(to) = f.to {
        push(
            "t.posted_date <= ?".into(),
            vec![Value::Text(to.to_string())],
        );
    }
    if !f.kinds.is_empty() {
        let marks = vec!["?"; f.kinds.len()].join(",");
        push(
            format!("t.kind IN ({marks})"),
            f.kinds
                .iter()
                .map(|k| Value::Text(k.as_str().into()))
                .collect(),
        );
    }
    match f.direction {
        Some(Direction::Inflow) => push("t.amount_cents > 0".into(), vec![]),
        Some(Direction::Outflow) => push("t.amount_cents < 0".into(), vec![]),
        None => {}
    }
    if let Some(min) = f.min_amount {
        push(
            "abs(t.amount_cents) >= ?".into(),
            vec![Value::Integer(min.cents().abs())],
        );
    }
    if let Some(max) = f.max_amount {
        push(
            "abs(t.amount_cents) <= ?".into(),
            vec![Value::Integer(max.cents().abs())],
        );
    }
    if let Some(search) = f.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let escaped = search
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = Value::Text(format!("%{escaped}%"));
        push(
            "(t.raw_description LIKE ? ESCAPE '\\' OR t.clean_description LIKE ? ESCAPE '\\'
              OR t.notes LIKE ? ESCAPE '\\' OR t.bank_category LIKE ? ESCAPE '\\')"
                .into(),
            vec![pattern.clone(), pattern.clone(), pattern.clone(), pattern],
        );
    }
    if let Some(review) = f.needs_review {
        push(
            "t.needs_review = ?".into(),
            vec![Value::Integer(review.into())],
        );
    }
    if let Some(batch) = f.import_batch_id {
        push("t.import_batch_id = ?".into(), vec![Value::Integer(batch)]);
    }
    if !f.category_ids.is_empty() || f.uncategorized {
        let mut parts = Vec::new();
        let mut values = Vec::new();
        if !f.category_ids.is_empty() {
            let marks = vec!["?"; f.category_ids.len()].join(",");
            parts.push(format!(
                "t.category_id IN (SELECT id FROM categories WHERE id IN ({marks}) OR parent_id IN ({marks}))"
            ));
            let ids = f.category_ids.iter().map(|id| Value::Integer(*id));
            values.extend(ids.clone());
            values.extend(ids);
        }
        if f.uncategorized {
            parts.push("t.category_id IS NULL".into());
        }
        push(format!("({})", parts.join(" OR ")), values);
    }
    if !f.tag_ids.is_empty() {
        let marks = vec!["?"; f.tag_ids.len()].join(",");
        push(
            format!(
                "EXISTS (SELECT 1 FROM transaction_tags tt
                         WHERE tt.transaction_id = t.id AND tt.tag_id IN ({marks}))"
            ),
            f.tag_ids.iter().map(|id| Value::Integer(*id)).collect(),
        );
    }
    if f.hide_transfers {
        push("t.transfer_pair_id IS NULL".into(), vec![]);
    }
    if f.subscriptions_only {
        push(
            "t.subscription_id IN (SELECT id FROM subscriptions WHERE dismissed = 0)".into(),
            vec![],
        );
    }
    if let Some(sub) = f.subscription_id {
        push("t.subscription_id = ?".into(), vec![Value::Integer(sub)]);
    }

    let sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (sql, params)
}

impl Database {
    /// Insert a batch of transactions for one account, skipping any already present
    /// (same dedupe hash, or same institution id). Atomic: all or nothing.
    pub fn import_transactions(
        &mut self,
        account_id: Id,
        meta: &ImportMeta,
        rows: &[NewTransaction],
    ) -> StorageResult<ImportSummary> {
        // Fail with a clear error rather than a foreign-key one.
        self.get_account(account_id)?;
        let now = Utc::now();
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO import_batches (account_id, source, file_name, file_sha256, profile,
                 rows_total, rows_skipped, imported_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                account_id,
                meta.source.as_str(),
                meta.file_name,
                meta.file_sha256,
                meta.profile,
                meta.rows_total,
                meta.rows_skipped,
                now,
            ],
        )?;
        let batch_id = tx.last_insert_rowid();

        let mut inserted = 0i64;
        {
            // ON CONFLICT DO NOTHING only absorbs uniqueness conflicts (the two dedupe
            // indexes); any other constraint failure still aborts the import.
            let mut stmt = tx.prepare(
                "INSERT INTO transactions (account_id, posted_date, amount_cents, raw_description,
                     kind, external_id, dedupe_hash, bank_category, import_batch_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT DO NOTHING",
            )?;
            for r in rows {
                inserted += stmt.execute(params![
                    account_id,
                    r.posted_date,
                    r.amount.cents(),
                    r.raw_description,
                    r.kind.as_str(),
                    r.external_id,
                    r.dedupe_hash,
                    r.bank_category,
                    batch_id,
                    now,
                ])? as i64;
            }
        }
        tx.execute(
            "UPDATE import_batches SET rows_imported = ?1 WHERE id = ?2",
            params![inserted, batch_id],
        )?;
        tx.commit()?;
        Ok(ImportSummary {
            batch_id,
            inserted,
            duplicates: rows.len() as i64 - inserted,
        })
    }

    /// For each candidate row, whether the account already has it (for the preview).
    pub fn find_duplicates(
        &self,
        account_id: Id,
        rows: &[NewTransaction],
    ) -> StorageResult<Vec<bool>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE account_id = ?1
                 AND (dedupe_hash = ?2 OR (?3 IS NOT NULL AND external_id = ?3)))",
        )?;
        rows.iter()
            .map(|r| {
                Ok(
                    stmt.query_row(params![account_id, r.dedupe_hash, r.external_id], |x| {
                        x.get(0)
                    })?,
                )
            })
            .collect()
    }

    /// Every transaction matching `filter`, ignoring its limit and offset.
    pub fn all_transactions(
        &self,
        filter: &TransactionFilter,
    ) -> StorageResult<Vec<TransactionRow>> {
        let mut page = filter.clone();
        page.limit = 1000;
        page.offset = 0;
        let mut out = Vec::new();
        loop {
            let rows = self.query_transactions(&page)?.rows;
            let n = rows.len();
            out.extend(rows);
            if n < 1000 {
                return Ok(out);
            }
            page.offset += 1000;
        }
    }

    pub fn query_transactions(&self, filter: &TransactionFilter) -> StorageResult<TransactionPage> {
        let (where_sql, params) = where_clause(filter);

        let (total_count, inflow, outflow): (i64, i64, i64) = self.conn().query_row(
            &format!(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN t.amount_cents > 0 THEN t.amount_cents END), 0),
                        COALESCE(SUM(CASE WHEN t.amount_cents < 0 THEN t.amount_cents END), 0)
                 FROM transactions t {where_sql}"
            ),
            params_from_iter(params.iter()),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        let order = match filter.sort {
            TransactionSort::DateDesc => "t.posted_date DESC, t.id DESC",
            TransactionSort::DateAsc => "t.posted_date ASC, t.id ASC",
            TransactionSort::AmountDesc => "t.amount_cents DESC, t.posted_date DESC, t.id DESC",
            TransactionSort::AmountAsc => "t.amount_cents ASC, t.posted_date DESC, t.id DESC",
        };
        let mut page_params = params;
        page_params.push(Value::Integer(filter.limit.min(1000).into()));
        page_params.push(Value::Integer(filter.offset.into()));
        let mut stmt = self.conn().prepare(&format!(
            "{ROW_SELECT} {where_sql} ORDER BY {order} LIMIT ? OFFSET ?"
        ))?;
        let mut rows = stmt
            .query_map(params_from_iter(page_params.iter()), RawRow::from_row)?
            .map(|r| r?.into_row())
            .collect::<StorageResult<Vec<_>>>()?;
        self.attach_tags(&mut rows)?;

        Ok(TransactionPage {
            rows,
            total_count,
            inflow: Money::from_cents(inflow),
            outflow: Money::from_cents(outflow),
            net: Money::from_cents(inflow + outflow),
        })
    }

    /// Fill in `tags` for a page of rows with one query.
    fn attach_tags(&self, rows: &mut [TransactionRow]) -> StorageResult<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let marks = vec!["?"; rows.len()].join(",");
        let mut stmt = self.conn().prepare(&format!(
            "SELECT tt.transaction_id, g.id, g.name FROM transaction_tags tt
             JOIN tags g ON g.id = tt.tag_id
             WHERE tt.transaction_id IN ({marks}) ORDER BY g.name COLLATE NOCASE"
        ))?;
        let mut by_tx: HashMap<Id, Vec<Tag>> = HashMap::new();
        let found = stmt.query_map(params_from_iter(rows.iter().map(|r| r.id)), |r| {
            Ok((
                r.get::<_, Id>(0)?,
                Tag {
                    id: r.get(1)?,
                    name: r.get(2)?,
                },
            ))
        })?;
        for row in found {
            let (tx, tag) = row?;
            by_tx.entry(tx).or_default().push(tag);
        }
        for r in rows {
            r.tags = by_tx.remove(&r.id).unwrap_or_default();
        }
        Ok(())
    }

    pub fn get_transaction(&self, id: Id) -> StorageResult<TransactionRow> {
        let mut row = self
            .conn()
            .query_row(
                &format!("{ROW_SELECT} WHERE t.id = ?1"),
                [id],
                RawRow::from_row,
            )
            .optional()?
            .ok_or(StorageError::NotFound {
                entity: "transaction",
                id,
            })?
            .into_row()?;
        self.attach_tags(std::slice::from_mut(&mut row))?;
        Ok(row)
    }

    pub fn update_transaction(
        &mut self,
        id: Id,
        patch: &TransactionPatch,
    ) -> StorageResult<TransactionRow> {
        let notes = patch.notes.as_ref().map(|n| n.trim().to_string());
        // A hand-set type or category is marked manual so re-running rules keeps it.
        let set_category = patch.category_id.is_some() || patch.clear_category;
        let changed = self.conn().execute(
            "UPDATE transactions SET
                 kind = COALESCE(?1, kind),
                 kind_manual = CASE WHEN ?1 IS NULL THEN kind_manual ELSE 1 END,
                 notes = CASE WHEN ?2 IS NULL THEN notes ELSE NULLIF(?2, '') END,
                 needs_review = COALESCE(?3, needs_review),
                 category_id = CASE WHEN ?4 THEN ?5 ELSE category_id END,
                 category_source = CASE WHEN ?4 THEN 'manual' ELSE category_source END
             WHERE id = ?6",
            params![
                patch.kind.map(TransactionKind::as_str),
                notes,
                patch.needs_review,
                set_category,
                if patch.clear_category {
                    None
                } else {
                    patch.category_id
                },
                id
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "transaction",
                id,
            });
        }
        self.get_transaction(id)
    }

    pub fn delete_transaction(&mut self, id: Id) -> StorageResult<()> {
        let changed = self
            .conn()
            .execute("DELETE FROM transactions WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(StorageError::NotFound {
                entity: "transaction",
                id,
            });
        }
        Ok(())
    }

    // ---- Import batches ---------------------------------------------------------------

    const BATCH_SELECT: &str = "
        SELECT b.id, b.account_id, COALESCE(a.alias, a.name), b.source, b.file_name,
               b.file_sha256, b.profile, b.rows_total, b.rows_imported, b.rows_skipped,
               (SELECT COUNT(*) FROM transactions t WHERE t.import_batch_id = b.id),
               (SELECT MIN(posted_date) FROM transactions t WHERE t.import_batch_id = b.id),
               (SELECT MAX(posted_date) FROM transactions t WHERE t.import_batch_id = b.id),
               b.imported_at
        FROM import_batches b
        JOIN accounts a ON a.id = b.account_id";

    fn batch_from_row(r: &Row<'_>) -> rusqlite::Result<ImportBatch> {
        Ok(ImportBatch {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_label: r.get(2)?,
            source: r.get(3)?,
            file_name: r.get(4)?,
            file_sha256: r.get(5)?,
            profile: r.get(6)?,
            rows_total: r.get(7)?,
            rows_imported: r.get(8)?,
            rows_skipped: r.get(9)?,
            rows_remaining: r.get(10)?,
            first_date: r.get(11)?,
            last_date: r.get(12)?,
            imported_at: r.get(13)?,
        })
    }

    pub fn list_imports(&self, limit: u32) -> StorageResult<Vec<ImportBatch>> {
        let mut stmt = self.conn().prepare(&format!(
            "{} ORDER BY b.imported_at DESC, b.id DESC LIMIT ?1",
            Self::BATCH_SELECT
        ))?;
        let rows = stmt.query_map([limit], Self::batch_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The most recent earlier import of this exact file into this account, if any.
    pub fn find_import_by_file(
        &self,
        account_id: Id,
        sha256: &str,
    ) -> StorageResult<Option<ImportBatch>> {
        Ok(self
            .conn()
            .query_row(
                &format!(
                    "{} WHERE b.account_id = ?1 AND b.file_sha256 = ?2
                     ORDER BY b.imported_at DESC LIMIT 1",
                    Self::BATCH_SELECT
                ),
                params![account_id, sha256],
                Self::batch_from_row,
            )
            .optional()?)
    }

    /// Delete an import and every transaction it added. Returns how many were removed.
    pub fn undo_import(&mut self, batch_id: Id) -> StorageResult<i64> {
        let tx = self.conn_mut().transaction()?;
        let removed = tx.execute(
            "DELETE FROM transactions WHERE import_batch_id = ?1",
            [batch_id],
        )?;
        let batches = tx.execute("DELETE FROM import_batches WHERE id = ?1", [batch_id])?;
        if batches == 0 {
            return Err(StorageError::NotFound {
                entity: "import",
                id: batch_id,
            });
        }
        tx.commit()?;
        Ok(removed as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::{AccountInput, ImportSource};

    fn setup() -> (Database, Id, Id) {
        let mut db = Database::open_in_memory().unwrap();
        let mut input = AccountInput {
            institution_id: None,
            institution_name: Some("Chase".into()),
            name: "Sapphire".into(),
            kind: AccountKind::CreditCard,
            last4: None,
            alias: Some("Travel".into()),
            currency: "USD".into(),
            opening_balance: Money::from_cents(-10_000),
            opening_date: NaiveDate::from_ymd_opt(2026, 10, 31),
        };
        let card = db.create_account(input.clone()).unwrap().id;
        input.name = "Checking".into();
        input.alias = None;
        input.kind = AccountKind::Checking;
        input.opening_balance = Money::from_cents(500_000);
        let checking = db.create_account(input).unwrap().id;
        (db, card, checking)
    }

    fn tx(day: u32, cents: i64, desc: &str, kind: TransactionKind) -> NewTransaction {
        NewTransaction {
            posted_date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
            amount: Money::from_cents(cents),
            raw_description: desc.into(),
            kind,
            external_id: None,
            dedupe_hash: format!("{day}|{cents}|{desc}"),
            bank_category: None,
        }
    }

    fn meta(name: &str) -> ImportMeta {
        ImportMeta {
            source: ImportSource::File,
            file_name: Some(name.into()),
            file_sha256: Some(format!("sha-{name}")),
            profile: Some("builtin:chase-card".into()),
            rows_total: 3,
            rows_skipped: 0,
        }
    }

    fn sample(db: &mut Database, card: Id, checking: Id) {
        use TransactionKind::*;
        db.import_transactions(
            card,
            &meta("card.csv"),
            &[
                tx(3, -1549, "NETFLIX.COM", Purchase),
                tx(5, -6412, "TRADER JOE'S", Purchase),
                tx(20, 50_000, "PAYMENT THANK YOU", Payment),
            ],
        )
        .unwrap();
        db.import_transactions(
            checking,
            &meta("checking.csv"),
            &[
                tx(1, 310_000, "PAYROLL", Deposit),
                tx(20, -50_000, "CHASE AUTOPAY", Payment),
            ],
        )
        .unwrap();
    }

    #[test]
    fn import_dedupes_and_undo_removes() {
        let (mut db, card, _) = setup();
        let rows = [
            tx(3, -1549, "NETFLIX.COM", TransactionKind::Purchase),
            tx(5, -6412, "TRADER JOE'S", TransactionKind::Purchase),
        ];
        let first = db.import_transactions(card, &meta("a.csv"), &rows).unwrap();
        assert_eq!((first.inserted, first.duplicates), (2, 0));
        assert_eq!(db.find_duplicates(card, &rows).unwrap(), [true, true]);

        let mut more = rows.to_vec();
        more.push(tx(9, -1199, "SPOTIFY", TransactionKind::Purchase));
        assert_eq!(
            db.find_duplicates(card, &more).unwrap(),
            [true, true, false]
        );
        let second = db.import_transactions(card, &meta("b.csv"), &more).unwrap();
        assert_eq!((second.inserted, second.duplicates), (1, 2));

        let imports = db.list_imports(10).unwrap();
        assert_eq!(imports.len(), 2);
        assert_eq!(imports[0].id, second.batch_id, "newest first");
        assert_eq!(imports[0].rows_remaining, 1);
        assert_eq!(imports[1].first_date, NaiveDate::from_ymd_opt(2026, 11, 3));

        let found = db.find_import_by_file(card, "sha-a.csv").unwrap().unwrap();
        assert_eq!(found.id, first.batch_id);
        assert!(db.find_import_by_file(card, "sha-zzz").unwrap().is_none());

        assert_eq!(db.undo_import(first.batch_id).unwrap(), 2);
        assert_eq!(
            db.query_transactions(&TransactionFilter::default())
                .unwrap()
                .total_count,
            1
        );
        assert!(matches!(
            db.undo_import(first.batch_id),
            Err(StorageError::NotFound { .. })
        ));
    }

    #[test]
    fn external_ids_dedupe_even_if_description_changes() {
        let (mut db, card, _) = setup();
        let mut a = tx(3, -1549, "NETFLIX", TransactionKind::Purchase);
        a.external_id = Some("FIT-1".into());
        db.import_transactions(card, &meta("a"), &[a.clone()])
            .unwrap();
        let mut b = a.clone();
        b.raw_description = "NETFLIX.COM LOS GATOS".into();
        b.dedupe_hash = "different".into();
        let s = db.import_transactions(card, &meta("b"), &[b]).unwrap();
        assert_eq!(s.inserted, 0);
    }

    #[test]
    fn balances_follow_transactions() {
        let (mut db, card, checking) = setup();
        sample(&mut db, card, checking);
        let card = db.get_account(card).unwrap();
        // -100.00 opening, -15.49 -64.12 +500.00
        assert_eq!(card.current_balance.cents(), -10_000 - 1549 - 6412 + 50_000);
        assert_eq!(card.transaction_count, 3);
        assert_eq!(
            card.last_transaction_date,
            NaiveDate::from_ymd_opt(2026, 11, 20)
        );

        // Transactions on or before the opening date are already in the opening balance.
        db.import_transactions(
            card.id,
            &meta("old"),
            &[NewTransaction {
                posted_date: NaiveDate::from_ymd_opt(2026, 10, 31).unwrap(),
                ..tx(1, -999, "OLD", TransactionKind::Purchase)
            }],
        )
        .unwrap();
        assert_eq!(
            db.get_account(card.id).unwrap().current_balance,
            card.current_balance
        );
    }

    #[test]
    fn filters_and_totals() {
        let (mut db, card, checking) = setup();
        sample(&mut db, card, checking);
        let q = |f: TransactionFilter| db.query_transactions(&f).unwrap();

        let all = q(TransactionFilter::default());
        assert_eq!(all.total_count, 5);
        assert_eq!(all.inflow.cents(), 360_000);
        assert_eq!(all.outflow.cents(), -(1549 + 6412 + 50_000));
        assert_eq!(
            all.rows[0].posted_date.to_string(),
            "2026-11-20",
            "newest first"
        );
        assert_eq!(
            all.rows
                .iter()
                .find(|r| r.account_id == card)
                .unwrap()
                .account_label,
            "Travel"
        );

        assert_eq!(
            q(TransactionFilter {
                account_ids: vec![card],
                ..Default::default()
            })
            .total_count,
            3
        );
        assert_eq!(
            q(TransactionFilter {
                account_ids: vec![card, checking],
                ..Default::default()
            })
            .total_count,
            5
        );
        let window = q(TransactionFilter {
            from: NaiveDate::from_ymd_opt(2026, 11, 3),
            to: NaiveDate::from_ymd_opt(2026, 11, 5),
            ..Default::default()
        });
        assert_eq!(window.total_count, 2);
        assert_eq!(
            q(TransactionFilter {
                kinds: vec![TransactionKind::Payment],
                ..Default::default()
            })
            .total_count,
            2
        );
        let out = q(TransactionFilter {
            direction: Some(Direction::Outflow),
            ..Default::default()
        });
        assert_eq!((out.total_count, out.inflow.cents()), (3, 0));
        assert_eq!(
            q(TransactionFilter {
                min_amount: Some(Money::from_cents(5000)),
                ..Default::default()
            })
            .total_count,
            4,
            "absolute amounts: 64.12, 500 (x2), 3100"
        );
        assert_eq!(
            q(TransactionFilter {
                max_amount: Some(Money::from_cents(-2000)),
                ..Default::default()
            })
            .total_count,
            1,
            "negative bound treated as magnitude"
        );
        assert_eq!(
            q(TransactionFilter {
                search: Some("netflix".into()),
                ..Default::default()
            })
            .total_count,
            1
        );
        assert_eq!(
            q(TransactionFilter {
                search: Some("100%".into()),
                ..Default::default()
            })
            .total_count,
            0
        );
        assert_eq!(
            q(TransactionFilter {
                search: Some("_".into()),
                ..Default::default()
            })
            .total_count,
            0
        );

        let by_amount = q(TransactionFilter {
            sort: TransactionSort::AmountAsc,
            ..Default::default()
        });
        assert_eq!(by_amount.rows[0].amount.cents(), -50_000);
        let page = q(TransactionFilter {
            limit: 2,
            offset: 4,
            ..Default::default()
        });
        assert_eq!((page.rows.len(), page.total_count), (1, 5));
    }

    #[test]
    fn edit_and_delete() {
        let (mut db, card, checking) = setup();
        sample(&mut db, card, checking);
        let id = db
            .query_transactions(&TransactionFilter::default())
            .unwrap()
            .rows[0]
            .id;

        let r = db
            .update_transaction(
                id,
                &TransactionPatch {
                    kind: Some(TransactionKind::Transfer),
                    notes: Some("  card payoff ".into()),
                    needs_review: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            (r.kind, r.notes.as_deref(), r.needs_review),
            (TransactionKind::Transfer, Some("card payoff"), true)
        );

        // None leaves fields alone; empty notes clears them.
        let r = db
            .update_transaction(
                id,
                &TransactionPatch {
                    notes: Some("".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            (r.kind, r.notes, r.needs_review),
            (TransactionKind::Transfer, None, true)
        );

        let reviewed = db
            .query_transactions(&TransactionFilter {
                needs_review: Some(true),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(reviewed.total_count, 1);

        db.delete_transaction(id).unwrap();
        assert!(matches!(
            db.get_transaction(id),
            Err(StorageError::NotFound { .. })
        ));
        assert!(matches!(
            db.update_transaction(id, &TransactionPatch::default()),
            Err(StorageError::NotFound { .. })
        ));
    }
}
