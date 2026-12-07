//! Categories, tags, rules, and applying rules to stored transactions.

use std::collections::HashMap;

use chrono::Utc;
use finance_core::{
    Categorizer, Category, CategoryInput, Direction, Id, MatchMode, Money, Rule, RuleInput, Tag,
    TransactionKind, TxContext,
};
use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

/// Which transactions to (re)categorize.
#[derive(Debug, Clone)]
pub enum RuleScope {
    All,
    Batch(Id),
    Ids(Vec<Id>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct ApplyStats {
    pub examined: i64,
    pub updated: i64,
}

fn not_found(entity: &'static str, id: Id) -> StorageError {
    StorageError::NotFound { entity, id }
}

fn unique_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _)
        if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
}

const RULE_SELECT: &str = "
    SELECT id, name, priority, enabled, match_text, match_mode, account_id, direction,
           min_amount_cents, max_amount_cents, set_category_id, set_kind, set_merchant, add_tag_id
    FROM rules";

struct RawRule {
    id: Id,
    name: Option<String>,
    priority: i64,
    enabled: bool,
    match_text: String,
    match_mode: String,
    account_id: Option<Id>,
    direction: Option<String>,
    min: Option<i64>,
    max: Option<i64>,
    set_category_id: Option<Id>,
    set_kind: Option<String>,
    set_merchant: Option<String>,
    add_tag_id: Option<Id>,
}

impl RawRule {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(RawRule {
            id: r.get(0)?,
            name: r.get(1)?,
            priority: r.get(2)?,
            enabled: r.get(3)?,
            match_text: r.get(4)?,
            match_mode: r.get(5)?,
            account_id: r.get(6)?,
            direction: r.get(7)?,
            min: r.get(8)?,
            max: r.get(9)?,
            set_category_id: r.get(10)?,
            set_kind: r.get(11)?,
            set_merchant: r.get(12)?,
            add_tag_id: r.get(13)?,
        })
    }

    fn into_rule(self) -> StorageResult<Rule> {
        let direction = match self.direction.as_deref() {
            Some("inflow") => Some(Direction::Inflow),
            Some("outflow") => Some(Direction::Outflow),
            _ => None,
        };
        Ok(Rule {
            id: self.id,
            input: RuleInput {
                name: self.name,
                priority: self.priority,
                enabled: self.enabled,
                match_text: self.match_text,
                match_mode: self.match_mode.parse::<MatchMode>()?,
                account_id: self.account_id,
                direction,
                min_amount: self.min.map(Money::from_cents),
                max_amount: self.max.map(Money::from_cents),
                set_category_id: self.set_category_id,
                set_kind: self
                    .set_kind
                    .map(|k| k.parse::<TransactionKind>())
                    .transpose()?,
                set_merchant: self.set_merchant,
                add_tag_id: self.add_tag_id,
            },
        })
    }
}

fn direction_str(d: Option<Direction>) -> Option<&'static str> {
    d.map(|d| match d {
        Direction::Inflow => "inflow",
        Direction::Outflow => "outflow",
    })
}

impl Database {
    // ---- Categories --------------------------------------------------------------------

    /// All categories, parents first, then alphabetical within each group.
    pub fn list_categories(&self) -> StorageResult<Vec<Category>> {
        let mut stmt = self.conn().prepare(
            "SELECT c.id, c.parent_id, c.name, c.is_income FROM categories c
             LEFT JOIN categories p ON p.id = c.parent_id
             ORDER BY c.is_income DESC, COALESCE(p.name, c.name) COLLATE NOCASE,
                      c.parent_id IS NOT NULL, c.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
                is_income: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn check_category_input(&self, input: &CategoryInput, id: Option<Id>) -> StorageResult<String> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(StorageError::invalid("Enter a name for the category."));
        }
        if let Some(parent) = input.parent_id {
            let parent_of_parent: Option<Option<Id>> = self
                .conn()
                .query_row(
                    "SELECT parent_id FROM categories WHERE id = ?1",
                    [parent],
                    |r| r.get(0),
                )
                .optional()?;
            match parent_of_parent {
                None => return Err(not_found("category", parent)),
                Some(Some(_)) => {
                    return Err(StorageError::invalid_fix(
                        "Categories can only be nested one level deep.",
                        "Pick a top-level category as the parent.",
                    ))
                }
                Some(None) => {}
            }
            if Some(parent) == id {
                return Err(StorageError::invalid_fix(
                    "A category can't be its own parent.",
                    "Pick a different parent, or none.",
                ));
            }
            if let Some(id) = id {
                let has_children: bool = self.conn().query_row(
                    "SELECT EXISTS(SELECT 1 FROM categories WHERE parent_id = ?1)",
                    [id],
                    |r| r.get(0),
                )?;
                if has_children {
                    return Err(StorageError::invalid_fix(
                        "A category with sub-categories can't become a sub-category.",
                        "Move or delete its sub-categories first.",
                    ));
                }
            }
        }
        Ok(name)
    }

    fn map_duplicate_name(e: rusqlite::Error, name: &str) -> StorageError {
        if unique_violation(&e) {
            StorageError::invalid_fix(
                format!("A category named “{name}” already exists."),
                "Choose another name, or use the existing category.",
            )
        } else {
            e.into()
        }
    }

    pub fn create_category(&mut self, input: &CategoryInput) -> StorageResult<Category> {
        let name = self.check_category_input(input, None)?;
        self.conn()
            .execute(
                "INSERT INTO categories (parent_id, name, is_income) VALUES (?1, ?2, ?3)",
                params![input.parent_id, name, input.is_income],
            )
            .map_err(|e| Self::map_duplicate_name(e, &name))?;
        let id = self.conn().last_insert_rowid();
        Ok(Category {
            id,
            parent_id: input.parent_id,
            name,
            is_income: input.is_income,
        })
    }

    pub fn update_category(&mut self, id: Id, input: &CategoryInput) -> StorageResult<Category> {
        let name = self.check_category_input(input, Some(id))?;
        let changed = self
            .conn()
            .execute(
                "UPDATE categories SET parent_id = ?1, name = ?2, is_income = ?3 WHERE id = ?4",
                params![input.parent_id, name, input.is_income, id],
            )
            .map_err(|e| Self::map_duplicate_name(e, &name))?;
        if changed == 0 {
            return Err(not_found("category", id));
        }
        Ok(Category {
            id,
            parent_id: input.parent_id,
            name,
            is_income: input.is_income,
        })
    }

    /// Delete a category and its sub-categories. Their transactions become
    /// uncategorized; rules that set them lose that action.
    pub fn delete_category(&mut self, id: Id) -> StorageResult<()> {
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "UPDATE transactions SET category_source = NULL
             WHERE category_id IN (SELECT id FROM categories WHERE id = ?1 OR parent_id = ?1)",
            [id],
        )?;
        if tx.execute("DELETE FROM categories WHERE id = ?1", [id])? == 0 {
            return Err(not_found("category", id));
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Tags --------------------------------------------------------------------------

    pub fn list_tags(&self) -> StorageResult<Vec<Tag>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT id, name FROM tags ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Create a tag, or return the existing one with the same name.
    pub fn create_tag(&mut self, name: &str) -> StorageResult<Tag> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::invalid("Enter a name for the tag."));
        }
        self.conn().execute(
            "INSERT INTO tags (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
            [name],
        )?;
        Ok(self
            .conn()
            .query_row("SELECT id, name FROM tags WHERE name = ?1", [name], |r| {
                Ok(Tag {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })?)
    }

    pub fn delete_tag(&mut self, id: Id) -> StorageResult<()> {
        if self
            .conn()
            .execute("DELETE FROM tags WHERE id = ?1", [id])?
            == 0
        {
            return Err(not_found("tag", id));
        }
        Ok(())
    }

    /// Replace a transaction's tags.
    pub fn set_transaction_tags(
        &mut self,
        transaction_id: Id,
        tag_ids: &[Id],
    ) -> StorageResult<()> {
        let tx = self.conn_mut().transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1)",
            [transaction_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(not_found("transaction", transaction_id));
        }
        tx.execute(
            "DELETE FROM transaction_tags WHERE transaction_id = ?1",
            [transaction_id],
        )?;
        for tag in tag_ids {
            tx.execute(
                "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id) VALUES (?1, ?2)",
                params![transaction_id, tag],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Rules -------------------------------------------------------------------------

    pub fn list_rules(&self) -> StorageResult<Vec<Rule>> {
        let mut stmt = self
            .conn()
            .prepare(&format!("{RULE_SELECT} ORDER BY priority, id"))?;
        let rows = stmt.query_map([], RawRule::from_row)?;
        rows.map(|r| r?.into_rule()).collect()
    }

    fn get_rule(&self, id: Id) -> StorageResult<Rule> {
        self.conn()
            .query_row(
                &format!("{RULE_SELECT} WHERE id = ?1"),
                [id],
                RawRule::from_row,
            )
            .optional()?
            .ok_or(not_found("rule", id))?
            .into_rule()
    }

    /// Create (`id` = None) or replace a rule.
    pub fn save_rule(&mut self, id: Option<Id>, input: RuleInput) -> StorageResult<Rule> {
        let r = input.normalized()?;
        let direction = direction_str(r.direction);
        let min = r.min_amount.map(|m| m.cents().abs());
        let max = r.max_amount.map(|m| m.cents().abs());
        let kind = r.set_kind.map(TransactionKind::as_str);
        let id = match id {
            None => {
                self.conn().execute(
                    "INSERT INTO rules (name, priority, enabled, match_text, match_mode, account_id,
                         direction, min_amount_cents, max_amount_cents, set_category_id, set_kind,
                         set_merchant, add_tag_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    params![
                        r.name, r.priority, r.enabled, r.match_text, r.match_mode.as_str(),
                        r.account_id, direction, min, max, r.set_category_id, kind,
                        r.set_merchant, r.add_tag_id, Utc::now(),
                    ],
                )?;
                self.conn().last_insert_rowid()
            }
            Some(id) => {
                let changed = self.conn().execute(
                    "UPDATE rules SET name = ?1, priority = ?2, enabled = ?3, match_text = ?4,
                         match_mode = ?5, account_id = ?6, direction = ?7, min_amount_cents = ?8,
                         max_amount_cents = ?9, set_category_id = ?10, set_kind = ?11,
                         set_merchant = ?12, add_tag_id = ?13
                     WHERE id = ?14",
                    params![
                        r.name,
                        r.priority,
                        r.enabled,
                        r.match_text,
                        r.match_mode.as_str(),
                        r.account_id,
                        direction,
                        min,
                        max,
                        r.set_category_id,
                        kind,
                        r.set_merchant,
                        r.add_tag_id,
                        id,
                    ],
                )?;
                if changed == 0 {
                    return Err(not_found("rule", id));
                }
                id
            }
        };
        self.get_rule(id)
    }

    pub fn delete_rule(&mut self, id: Id) -> StorageResult<()> {
        if self
            .conn()
            .execute("DELETE FROM rules WHERE id = ?1", [id])?
            == 0
        {
            return Err(not_found("rule", id));
        }
        Ok(())
    }

    /// Run the categorizer over stored transactions: merchant names, categories (unless
    /// set manually), rule-set types (unless set manually) and rule tags.
    pub fn apply_rules(&mut self, scope: &RuleScope) -> StorageResult<ApplyStats> {
        let categorizer = Categorizer::new(self.list_rules()?, &self.list_categories()?)?;

        let (filter, values): (String, Vec<Id>) = match scope {
            RuleScope::All => (String::new(), vec![]),
            RuleScope::Batch(b) => ("WHERE import_batch_id = ?".into(), vec![*b]),
            RuleScope::Ids(ids) if ids.is_empty() => return Ok(ApplyStats::default()),
            RuleScope::Ids(ids) => (
                format!("WHERE id IN ({})", vec!["?"; ids.len()].join(",")),
                ids.clone(),
            ),
        };

        struct Current {
            id: Id,
            account_id: Id,
            amount: i64,
            raw: String,
            kind: String,
            bank_category: Option<String>,
            merchant_id: Option<Id>,
            category_id: Option<Id>,
            category_source: Option<String>,
            kind_manual: bool,
        }
        let rows: Vec<Current> = {
            let mut stmt = self.conn().prepare(&format!(
                "SELECT id, account_id, amount_cents, raw_description, kind, bank_category,
                        merchant_id, category_id, category_source, kind_manual
                 FROM transactions {filter}"
            ))?;
            let mapped = stmt.query_map(params_from_iter(values.iter()), |r| {
                Ok(Current {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    amount: r.get(2)?,
                    raw: r.get(3)?,
                    kind: r.get(4)?,
                    bank_category: r.get(5)?,
                    merchant_id: r.get(6)?,
                    category_id: r.get(7)?,
                    category_source: r.get(8)?,
                    kind_manual: r.get(9)?,
                })
            })?;
            mapped.collect::<Result<_, _>>()?
        };

        let tx = self.conn_mut().transaction()?;
        let mut merchant_ids: HashMap<String, Id> = HashMap::new();
        let mut stats = ApplyStats::default();
        for row in rows {
            stats.examined += 1;
            let kind = row.kind.parse::<TransactionKind>()?;
            let result = categorizer.categorize(&TxContext {
                account_id: row.account_id,
                amount: Money::from_cents(row.amount),
                raw_description: &row.raw,
                kind,
                bank_category: row.bank_category.as_deref(),
            });

            let merchant_id = match merchant_ids.get(&result.merchant.to_lowercase()) {
                Some(id) => *id,
                None => {
                    tx.execute(
                        "INSERT INTO merchants (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
                        [&result.merchant],
                    )?;
                    let id: Id = tx.query_row(
                        "SELECT id FROM merchants WHERE name = ?1",
                        [&result.merchant],
                        |r| r.get(0),
                    )?;
                    merchant_ids.insert(result.merchant.to_lowercase(), id);
                    id
                }
            };

            let manual_category = row.category_source.as_deref() == Some("manual");
            let (category_id, category_source) = if manual_category {
                (row.category_id, row.category_source.clone())
            } else {
                match result.category {
                    Some((id, src)) => (Some(id), Some(src.as_str().to_string())),
                    None => (None, None),
                }
            };
            let new_kind = match result.kind {
                Some(k) if !row.kind_manual => k,
                _ => kind,
            };

            let changed = row.merchant_id != Some(merchant_id)
                || row.category_id != category_id
                || row.category_source != category_source
                || new_kind != kind;
            if changed {
                tx.execute(
                    "UPDATE transactions SET merchant_id = ?1, clean_description = ?2,
                         category_id = ?3, category_source = ?4, kind = ?5
                     WHERE id = ?6",
                    params![
                        merchant_id,
                        result.merchant,
                        category_id,
                        category_source,
                        new_kind.as_str(),
                        row.id
                    ],
                )?;
            }
            let mut tagged = 0;
            for tag in &result.tag_ids {
                tagged += tx.execute(
                    "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id) VALUES (?1, ?2)",
                    params![row.id, tag],
                )?;
            }
            if changed || tagged > 0 {
                stats.updated += 1;
            }
        }
        tx.commit()?;
        Ok(stats)
    }

    /// True when some transactions have never been through the categorizer.
    pub fn needs_categorization(&self) -> StorageResult<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE merchant_id IS NULL)",
            [],
            |r| r.get(0),
        )?)
    }

    /// How many transactions a rule would match right now (for the rule editor).
    /// Only the rule's conditions count here: a draft with no action yet, or a disabled
    /// rule, still reports its reach.
    pub fn count_rule_matches(&self, mut input: RuleInput) -> StorageResult<i64> {
        input.enabled = true;
        if input
            .set_merchant
            .as_deref()
            .is_none_or(|m| m.trim().is_empty())
        {
            input.set_merchant = Some("(preview)".into());
        }
        let input = input.normalized()?;
        let categorizer = Categorizer::new(vec![Rule { id: 0, input }], &[])?;
        let mut stmt = self
            .conn()
            .prepare("SELECT account_id, amount_cents, raw_description, kind FROM transactions")?;
        let mut count = 0;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let raw: String = r.get(2)?;
            let kind: String = r.get(3)?;
            let tx = TxContext {
                account_id: r.get(0)?,
                amount: Money::from_cents(r.get(1)?),
                raw_description: &raw,
                kind: kind.parse()?,
                bank_category: None,
            };
            if categorizer.any_rule_matches(&tx) {
                count += 1;
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::{
        AccountInput, AccountKind, CategorySource, ImportMeta, ImportSource, NewTransaction,
        TransactionFilter, TransactionPatch,
    };

    fn setup() -> (Database, Id) {
        let mut db = Database::open_in_memory().unwrap();
        let acct = db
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
        let rows: Vec<NewTransaction> = [
            ("NETFLIX.COM", -1549, TransactionKind::Purchase, None),
            (
                "SQ *BLUE BOTTLE 0042",
                -650,
                TransactionKind::Purchase,
                None,
            ),
            (
                "LOCAL MARKET 0042",
                -2210,
                TransactionKind::Purchase,
                Some("Groceries"),
            ),
            (
                "AUTOMATIC PAYMENT - THANK",
                50000,
                TransactionKind::Payment,
                None,
            ),
        ]
        .iter()
        .enumerate()
        .map(|(i, (d, c, k, b))| NewTransaction {
            posted_date: chrono::NaiveDate::from_ymd_opt(2026, 11, i as u32 + 1).unwrap(),
            amount: Money::from_cents(*c),
            raw_description: d.to_string(),
            kind: *k,
            external_id: None,
            dedupe_hash: format!("h{i}"),
            bank_category: b.map(String::from),
        })
        .collect();
        let meta = ImportMeta {
            source: ImportSource::File,
            file_name: None,
            file_sha256: None,
            profile: None,
            rows_total: 4,
            rows_skipped: 0,
        };
        db.import_transactions(acct, &meta, &rows).unwrap();
        (db, acct)
    }

    fn cat(db: &Database, name: &str) -> Id {
        db.list_categories()
            .unwrap()
            .into_iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
    }

    fn by_desc(db: &Database, needle: &str) -> finance_core::TransactionRow {
        db.query_transactions(&TransactionFilter {
            search: Some(needle.into()),
            ..Default::default()
        })
        .unwrap()
        .rows
        .remove(0)
    }

    #[test]
    fn seeded_categories() {
        let db = Database::open_in_memory().unwrap();
        let cats = db.list_categories().unwrap();
        assert!(cats.len() >= 45);
        assert!(cats[0].is_income, "income group first");
        let groceries = cats.iter().find(|c| c.name == "Groceries").unwrap();
        let food = cats
            .iter()
            .find(|c| Some(c.id) == groceries.parent_id)
            .unwrap();
        assert_eq!(food.name, "Food & dining");
    }

    #[test]
    fn category_crud_and_validation() {
        let mut db = Database::open_in_memory().unwrap();
        let food = cat(&db, "Food & dining");
        let bakery = db
            .create_category(&CategoryInput {
                parent_id: Some(food),
                name: " Bakery ".into(),
                is_income: false,
            })
            .unwrap();
        assert_eq!(bakery.name, "Bakery");

        let dup = db.create_category(&CategoryInput {
            parent_id: None,
            name: "groceries".into(),
            is_income: false,
        });
        assert!(
            matches!(dup, Err(StorageError::Invalid { message: m, .. }) if m.contains("already exists"))
        );
        let nested = db.create_category(&CategoryInput {
            parent_id: Some(bakery.id),
            name: "X".into(),
            is_income: false,
        });
        assert!(matches!(nested, Err(StorageError::Invalid { .. })));
        let parent_into_child = db.update_category(
            food,
            &CategoryInput {
                parent_id: Some(cat(&db, "Housing")),
                name: "Food & dining".into(),
                is_income: false,
            },
        );
        assert!(matches!(
            parent_into_child,
            Err(StorageError::Invalid { .. })
        ));

        db.update_category(
            bakery.id,
            &CategoryInput {
                parent_id: Some(food),
                name: "Bakeries".into(),
                is_income: false,
            },
        )
        .unwrap();
        db.delete_category(food).unwrap();
        assert!(db
            .list_categories()
            .unwrap()
            .iter()
            .all(|c| c.name != "Bakeries" && c.name != "Groceries"));
    }

    #[test]
    fn apply_rules_sets_merchants_and_categories() {
        let (mut db, _) = setup();
        let stats = db.apply_rules(&RuleScope::All).unwrap();
        assert_eq!(stats.examined, 4);

        let n = by_desc(&db, "NETFLIX");
        assert_eq!(n.description, "Netflix");
        assert_eq!(n.category_name.as_deref(), Some("Streaming"));
        assert_eq!(n.category_group.as_deref(), Some("Bills & subscriptions"));
        assert_eq!(n.category_source, Some(CategorySource::Merchant));

        let m = by_desc(&db, "LOCAL MARKET");
        assert_eq!(
            (m.description.as_str(), m.category_name.as_deref()),
            ("Local Market", Some("Groceries"))
        );
        assert_eq!(by_desc(&db, "AUTOMATIC PAYMENT").category_id, None);

        // Running again changes nothing.
        assert_eq!(db.apply_rules(&RuleScope::All).unwrap().updated, 0);
    }

    #[test]
    fn user_rules_and_manual_choices() {
        let (mut db, _) = setup();
        let coffee = cat(&db, "Coffee");
        let tag = db.create_tag("coffee runs").unwrap();
        assert_eq!(
            db.create_tag("Coffee Runs").unwrap().id,
            tag.id,
            "same name returns existing"
        );

        let rule = db
            .save_rule(
                None,
                RuleInput {
                    name: Some("Blue Bottle".into()),
                    priority: 10,
                    enabled: true,
                    match_text: "blue bottle".into(),
                    match_mode: MatchMode::Contains,
                    account_id: None,
                    direction: None,
                    min_amount: None,
                    max_amount: None,
                    set_category_id: Some(coffee),
                    set_kind: None,
                    set_merchant: Some("Blue Bottle Coffee".into()),
                    add_tag_id: Some(tag.id),
                },
            )
            .unwrap();
        assert_eq!(db.list_rules().unwrap(), vec![rule.clone()]);
        assert_eq!(db.count_rule_matches(rule.input.clone()).unwrap(), 1);

        db.apply_rules(&RuleScope::All).unwrap();
        let bb = by_desc(&db, "BLUE BOTTLE");
        assert_eq!(bb.description, "Blue Bottle Coffee");
        assert_eq!(bb.category_name.as_deref(), Some("Coffee"));
        assert_eq!(bb.tags, vec![tag.clone()]);

        let tagged = db
            .query_transactions(&TransactionFilter {
                tag_ids: vec![tag.id],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(tagged.total_count, 1);

        // A manual category survives re-running rules; so does a manual type.
        let groceries = cat(&db, "Groceries");
        db.update_transaction(
            bb.id,
            &TransactionPatch {
                category_id: Some(groceries),
                kind: Some(TransactionKind::Other),
                ..Default::default()
            },
        )
        .unwrap();
        db.apply_rules(&RuleScope::All).unwrap();
        let bb = by_desc(&db, "BLUE BOTTLE");
        assert_eq!(bb.category_name.as_deref(), Some("Groceries"));
        assert_eq!(bb.category_source, Some(CategorySource::Manual));
        assert_eq!(bb.kind, TransactionKind::Other);

        // Category filter includes sub-categories of a selected parent, and uncategorized.
        let food = cat(&db, "Food & dining");
        let f = db
            .query_transactions(&TransactionFilter {
                category_ids: vec![food],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            f.total_count, 2,
            "Blue Bottle (Groceries) + Local Market (Groceries)"
        );
        let u = db
            .query_transactions(&TransactionFilter {
                uncategorized: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(u.total_count, 1, "the card payment");

        // Rule edits and deletion.
        let mut edited = rule.input.clone();
        edited.enabled = false;
        assert!(!db.save_rule(Some(rule.id), edited).unwrap().input.enabled);
        db.delete_rule(rule.id).unwrap();
        assert!(matches!(
            db.delete_rule(rule.id),
            Err(StorageError::NotFound { .. })
        ));

        // Clearing tags.
        db.set_transaction_tags(bb.id, &[]).unwrap();
        assert!(by_desc(&db, "BLUE BOTTLE").tags.is_empty());
        db.delete_tag(tag.id).unwrap();
    }

    #[test]
    fn rule_kind_change() {
        let (mut db, _) = setup();
        db.save_rule(
            None,
            RuleInput {
                name: None,
                priority: 100,
                enabled: true,
                match_text: "^AUTOMATIC PAYMENT".into(),
                match_mode: MatchMode::Regex,
                account_id: None,
                direction: Some(Direction::Inflow),
                min_amount: None,
                max_amount: None,
                set_category_id: None,
                set_kind: Some(TransactionKind::Transfer),
                set_merchant: None,
                add_tag_id: None,
            },
        )
        .unwrap();
        db.apply_rules(&RuleScope::Batch(1)).unwrap();
        assert_eq!(by_desc(&db, "AUTOMATIC").kind, TransactionKind::Transfer);
        assert!(matches!(
            db.save_rule(
                None,
                RuleInput {
                    match_text: "[".into(),
                    match_mode: MatchMode::Regex,
                    add_tag_id: Some(1),
                    ..by_desc_rule()
                }
            ),
            Err(StorageError::Invalid { .. })
        ));
    }

    fn by_desc_rule() -> RuleInput {
        RuleInput {
            name: None,
            priority: 100,
            enabled: true,
            match_text: "x".into(),
            match_mode: MatchMode::Contains,
            account_id: None,
            direction: None,
            min_amount: None,
            max_amount: None,
            set_category_id: None,
            set_kind: None,
            set_merchant: None,
            add_tag_id: None,
        }
    }
}
