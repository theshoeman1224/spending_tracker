//! Loans: terms attached to a loan account, the payments that belong to them, and the
//! estimated balance of loan accounts that have no imported statements.

use std::collections::HashMap;
use std::str::FromStr;

use chrono::{NaiveDate, Utc};
use finance_core::loan::{self, LoanPayment};
use finance_core::{
    Account, AccountInput, AccountKind, Id, Loan, LoanDetail, LoanInput, LoanTerms, Money, WhatIf,
};
use rusqlite::{params, OptionalExtension, Row};
use rust_decimal::Decimal;

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

const LOAN_SELECT: &str = "
    SELECT l.id, l.account_id, COALESCE(a.alias, a.name), l.principal_cents, l.annual_rate,
           l.term_months, l.first_payment_date, l.payment_cents, l.escrow_cents, l.payment_match,
           EXISTS(SELECT 1 FROM transactions t WHERE t.account_id = l.account_id)
    FROM loans l JOIN accounts a ON a.id = l.account_id";

fn loan_from_row(r: &Row<'_>) -> rusqlite::Result<(Loan, String)> {
    let rate: String = r.get(4)?;
    Ok((
        Loan {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_label: r.get(2)?,
            terms: LoanTerms {
                principal: Money::from_cents(r.get(3)?),
                annual_rate: Decimal::ZERO,
                term_months: r.get(5)?,
                first_payment_date: r.get(6)?,
                payment: r.get::<_, Option<i64>>(7)?.map(Money::from_cents),
                escrow: Money::from_cents(r.get(8)?),
            },
            payment_match: r.get(9)?,
            has_statements: r.get(10)?,
        },
        rate,
    ))
}

fn finish((mut loan, rate): (Loan, String)) -> StorageResult<Loan> {
    loan.terms.annual_rate = Decimal::from_str(&rate)
        .map_err(|_| StorageError::Bug(format!("stored interest rate {rate:?} is not a number")))?;
    Ok(loan)
}

/// A loan account's balance over time, estimated from its terms and payments.
pub(crate) struct Estimate {
    pub(crate) origination: NaiveDate,
    principal: Money,
    /// (date, balance owed after that payment), oldest first.
    after_payments: Vec<(NaiveDate, Money)>,
}

impl Estimate {
    /// Signed account balance (negative = owed) at the end of `date`.
    pub(crate) fn balance_at(&self, date: NaiveDate) -> Money {
        if date < self.origination {
            return Money::ZERO;
        }
        let owed = self
            .after_payments
            .iter()
            .rev()
            .find(|(d, _)| *d <= date)
            .map_or(self.principal, |(_, b)| *b);
        -owed
    }

    fn current(&self) -> Money {
        -self
            .after_payments
            .last()
            .map_or(self.principal, |(_, b)| *b)
    }
}

fn clean_match(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

impl Database {
    pub fn list_loans(&self) -> StorageResult<Vec<Loan>> {
        let mut stmt = self
            .conn()
            .prepare(&format!("{LOAN_SELECT} ORDER BY a.name COLLATE NOCASE"))?;
        let rows = stmt.query_map([], loan_from_row)?;
        rows.map(|r| finish(r?)).collect()
    }

    pub fn get_loan(&self, id: Id) -> StorageResult<Loan> {
        let row = self
            .conn()
            .query_row(
                &format!("{LOAN_SELECT} WHERE l.id = ?1"),
                [id],
                loan_from_row,
            )
            .optional()?
            .ok_or(StorageError::NotFound { entity: "loan", id })?;
        finish(row)
    }

    /// Add a loan, attaching it to an existing loan account or creating one (opening
    /// balance = the amount borrowed, as of the origination date).
    pub fn create_loan(&mut self, input: LoanInput) -> StorageResult<Loan> {
        input.terms.validate()?;
        let (account_id, created) = match input.account_id {
            Some(id) => {
                let account = self.get_account(id)?;
                if account.kind != AccountKind::Loan {
                    return Err(StorageError::invalid_fix(
                        format!("“{}” is not a loan account", account.name),
                        "Pick a loan account, or create a new one by choosing “New account” and giving it a name.",
                    ));
                }
                (id, false)
            }
            None => {
                let name = input
                    .account_name
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or_default();
                if name.is_empty() {
                    return Err(StorageError::invalid("Give the loan a name."));
                }
                let account = self.create_account(AccountInput {
                    institution_id: None,
                    institution_name: input.institution_name.clone(),
                    name: name.to_string(),
                    kind: AccountKind::Loan,
                    last4: None,
                    alias: None,
                    currency: "USD".into(),
                    opening_balance: -input.terms.principal,
                    opening_date: Some(input.terms.origination_date()),
                })?;
                (account.id, true)
            }
        };
        let t = &input.terms;
        let inserted = self.conn().execute(
            "INSERT INTO loans (account_id, principal_cents, annual_rate, term_months,
                 first_payment_date, payment_cents, escrow_cents, payment_match, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                account_id,
                t.principal.cents(),
                t.annual_rate.normalize().to_string(),
                t.term_months,
                t.first_payment_date,
                t.payment.map(Money::cents),
                t.escrow.cents(),
                clean_match(input.payment_match.clone()),
                Utc::now(),
            ],
        );
        match inserted {
            Ok(_) => {}
            Err(e) => {
                if created {
                    self.delete_account(account_id)?;
                }
                return Err(match &e {
                    rusqlite::Error::SqliteFailure(f, _)
                        if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
                    {
                        StorageError::invalid_fix(
                            "That account already has a loan.",
                            "Edit the existing loan instead, or pick another account.",
                        )
                    }
                    _ => e.into(),
                });
            }
        }
        let id = self.conn().last_insert_rowid();
        self.get_loan(id)
    }

    /// Change a loan's terms and payment matching (its account stays the same).
    pub fn update_loan(&mut self, id: Id, input: LoanInput) -> StorageResult<Loan> {
        input.terms.validate()?;
        let t = &input.terms;
        let changed = self.conn().execute(
            "UPDATE loans SET principal_cents = ?1, annual_rate = ?2, term_months = ?3,
                 first_payment_date = ?4, payment_cents = ?5, escrow_cents = ?6, payment_match = ?7
             WHERE id = ?8",
            params![
                t.principal.cents(),
                t.annual_rate.normalize().to_string(),
                t.term_months,
                t.first_payment_date,
                t.payment.map(Money::cents),
                t.escrow.cents(),
                clean_match(input.payment_match),
                id,
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound { entity: "loan", id });
        }
        self.get_loan(id)
    }

    /// Remove the loan's terms. Its account and transactions stay.
    pub fn delete_loan(&mut self, id: Id) -> StorageResult<()> {
        if self
            .conn()
            .execute("DELETE FROM loans WHERE id = ?1", [id])?
            == 0
        {
            return Err(StorageError::NotFound { entity: "loan", id });
        }
        Ok(())
    }

    /// Payments toward a loan: money into the loan account itself, plus (if set) money
    /// out of other accounts whose description contains the loan's match text. An
    /// outflow already matched as a transfer into the loan account counts once.
    fn loan_payments(&self, loan: &Loan) -> StorageResult<Vec<LoanPayment>> {
        let pattern = loan.payment_match.as_deref().map(|m| {
            let escaped = m
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{escaped}%")
        });
        let mut stmt = self.conn().prepare_cached(
            "SELECT t.id, t.posted_date, abs(t.amount_cents) FROM transactions t
             WHERE t.posted_date >= ?3 AND (
                 (t.account_id = ?1 AND t.amount_cents > 0 AND t.kind <> 'refund')
                 OR (?2 IS NOT NULL AND t.account_id <> ?1 AND t.amount_cents < 0
                     AND (t.raw_description LIKE ?2 ESCAPE '\\' OR t.clean_description LIKE ?2 ESCAPE '\\')
                     AND NOT EXISTS (SELECT 1 FROM transactions p
                                     WHERE p.id = t.transfer_pair_id AND p.account_id = ?1)))
             ORDER BY t.posted_date, t.id",
        )?;
        let rows = stmt.query_map(
            params![loan.account_id, pattern, loan.terms.origination_date()],
            |r| {
                Ok(LoanPayment {
                    transaction_id: r.get(0)?,
                    date: r.get(1)?,
                    amount: Money::from_cents(r.get(2)?),
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn loan_detail(&self, id: Id, today: NaiveDate) -> StorageResult<LoanDetail> {
        let loan = self.get_loan(id)?;
        self.detail_for(loan, today)
    }

    fn detail_for(&self, loan: Loan, today: NaiveDate) -> StorageResult<LoanDetail> {
        let payments = self.loan_payments(&loan)?;
        let progress = loan::progress(&loan.terms, &payments, today)?;
        Ok(LoanDetail { loan, progress })
    }

    pub fn list_loan_details(&self, today: NaiveDate) -> StorageResult<Vec<LoanDetail>> {
        self.list_loans()?
            .into_iter()
            .map(|l| self.detail_for(l, today))
            .collect()
    }

    pub fn loan_what_if(
        &self,
        id: Id,
        extra_monthly: Money,
        lump_sum: Money,
        today: NaiveDate,
    ) -> StorageResult<WhatIf> {
        let detail = self.loan_detail(id, today)?;
        loan::what_if(
            &detail.progress,
            &detail.loan.terms,
            extra_monthly,
            lump_sum,
        )
        .map_err(Into::into)
    }

    /// Every transaction counted as a payment toward some loan.
    pub(crate) fn loan_payment_ids(&self) -> StorageResult<std::collections::HashSet<Id>> {
        let mut ids = std::collections::HashSet::new();
        for loan in self.list_loans()? {
            ids.extend(
                self.loan_payments(&loan)?
                    .into_iter()
                    .map(|p| p.transaction_id),
            );
        }
        Ok(ids)
    }

    /// Balance estimates for loan accounts with terms but no imported statements.
    pub(crate) fn loan_estimates(&self) -> StorageResult<HashMap<Id, Estimate>> {
        let mut out = HashMap::new();
        for loan in self.list_loans()? {
            if loan.has_statements {
                continue;
            }
            let payments = self.loan_payments(&loan)?;
            let applied = loan::apply_payments(&loan.terms, &payments);
            out.insert(
                loan.account_id,
                Estimate {
                    origination: loan.terms.origination_date(),
                    principal: loan.terms.principal,
                    after_payments: applied.iter().map(|p| (p.date, p.balance_after)).collect(),
                },
            );
        }
        Ok(out)
    }

    /// Replace the balance of estimated loan accounts.
    pub(crate) fn apply_loan_estimates(&self, accounts: &mut [Account]) -> StorageResult<()> {
        if !accounts.iter().any(|a| a.kind == AccountKind::Loan) {
            return Ok(());
        }
        let estimates = self.loan_estimates()?;
        for a in accounts {
            if let Some(e) = estimates.get(&a.id) {
                a.current_balance = e.current();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::{
        ImportMeta, ImportSource, NewTransaction, TransactionFilter, TransactionKind,
    };

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn terms() -> LoanTerms {
        LoanTerms {
            principal: Money::from_cents(2_500_000),
            annual_rate: Decimal::from_str("5").unwrap(),
            term_months: 60,
            first_payment_date: d("2026-01-15"),
            payment: None,
            escrow: Money::ZERO,
        }
    }

    fn checking(db: &mut Database) -> Id {
        db.create_account(AccountInput {
            institution_id: None,
            institution_name: None,
            name: "Checking".into(),
            kind: AccountKind::Checking,
            last4: None,
            alias: None,
            currency: "USD".into(),
            opening_balance: Money::from_cents(1_000_000),
            opening_date: Some(d("2025-12-01")),
        })
        .unwrap()
        .id
    }

    fn add(db: &mut Database, account: Id, rows: &[(&str, i64, &str, TransactionKind)]) {
        let rows: Vec<NewTransaction> = rows
            .iter()
            .map(|(date, cents, desc, kind)| NewTransaction {
                posted_date: d(date),
                amount: Money::from_cents(*cents),
                raw_description: desc.to_string(),
                kind: *kind,
                external_id: None,
                dedupe_hash: format!("{account}{date}{cents}{desc}"),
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

    #[test]
    fn loan_tracked_from_checking_payments() {
        let mut db = Database::open_in_memory().unwrap();
        let chk = checking(&mut db);
        let loan = db
            .create_loan(LoanInput {
                account_id: None,
                account_name: Some("Car loan".into()),
                institution_name: Some("Example Auto Finance".into()),
                terms: terms(),
                payment_match: Some(" EXAMPLE AUTO ".into()),
            })
            .unwrap();
        assert_eq!(loan.payment_match.as_deref(), Some("EXAMPLE AUTO"));
        assert!(!loan.has_statements);
        let account = db.get_account(loan.account_id).unwrap();
        assert_eq!(
            (account.kind, account.opening_date),
            (AccountKind::Loan, Some(d("2025-12-15")))
        );
        assert_eq!(account.current_balance.cents(), -2_500_000);

        add(
            &mut db,
            chk,
            &[
                (
                    "2026-01-14",
                    -47_178,
                    "EXAMPLE AUTO FIN PMT",
                    TransactionKind::Purchase,
                ),
                (
                    "2026-02-14",
                    -47_178,
                    "EXAMPLE AUTO FIN PMT",
                    TransactionKind::Purchase,
                ),
                (
                    "2026-02-20",
                    -2_000,
                    "EXAMPLE AUTOMOTIVE PARTS",
                    TransactionKind::Purchase,
                ),
                (
                    "2025-11-01",
                    -47_178,
                    "EXAMPLE AUTO FIN PMT",
                    TransactionKind::Purchase,
                ), // before the loan
            ],
        );
        let detail = db.loan_detail(loan.id, d("2026-02-28")).unwrap();
        let p = &detail.progress;
        // The parts store also contains the match text: it's counted, as an extra payment.
        assert_eq!(p.payments_made, 3);
        assert_eq!(p.payment_pi.cents(), 47_178);
        assert_eq!(p.payments_due, 2);
        assert_eq!(p.balance, p.schedule[1].balance - Money::from_cents(2_000));

        // The loan account's balance and net worth follow the estimate.
        let account = db.get_account(loan.account_id).unwrap();
        assert_eq!(account.current_balance, -p.balance);
        assert!(db
            .list_accounts(false)
            .unwrap()
            .iter()
            .any(|a| a.id == loan.account_id && a.current_balance == -p.balance));
        let s = db
            .overview(
                &TransactionFilter {
                    account_ids: vec![loan.account_id],
                    ..Default::default()
                },
                d("2026-02-28"),
            )
            .unwrap();
        assert_eq!(s.net_worth.last().unwrap().value, -p.balance);

        // What-if and updates.
        let w = db
            .loan_what_if(
                loan.id,
                Money::from_cents(10_000),
                Money::ZERO,
                d("2026-02-28"),
            )
            .unwrap();
        assert!(w.months_saved > 0);
        let mut changed = terms();
        changed.escrow = Money::from_cents(5_000);
        let updated = db
            .update_loan(
                loan.id,
                LoanInput {
                    account_id: None,
                    account_name: None,
                    institution_name: None,
                    terms: changed,
                    payment_match: None,
                },
            )
            .unwrap();
        assert_eq!(updated.terms.escrow.cents(), 5_000);
        assert_eq!(updated.payment_match, None);
        assert_eq!(
            db.loan_detail(loan.id, d("2026-02-28"))
                .unwrap()
                .progress
                .payments_made,
            0
        );
        db.delete_loan(loan.id).unwrap();
        assert!(db.get_account(loan.account_id).is_ok(), "account kept");
    }

    #[test]
    fn loan_account_with_statements() {
        let mut db = Database::open_in_memory().unwrap();
        let chk = checking(&mut db);
        let loan = db
            .create_loan(LoanInput {
                account_id: None,
                account_name: Some("Mortgage".into()),
                institution_name: None,
                terms: terms(),
                payment_match: Some("MORTGAGE CO".into()),
            })
            .unwrap();
        add(
            &mut db,
            loan.account_id,
            &[(
                "2026-01-15",
                47_178,
                "PAYMENT RECEIVED",
                TransactionKind::Payment,
            )],
        );
        add(
            &mut db,
            chk,
            &[(
                "2026-01-14",
                -47_178,
                "MORTGAGE CO PMT",
                TransactionKind::Payment,
            )],
        );
        db.match_transfers().unwrap();

        let detail = db.loan_detail(loan.id, d("2026-01-31")).unwrap();
        assert!(detail.loan.has_statements);
        assert_eq!(
            detail.progress.payments_made, 1,
            "the paired checking side isn't counted twice"
        );
        // Balance comes from the statements, not the estimate.
        let account = db.get_account(loan.account_id).unwrap();
        assert_eq!(account.current_balance.cents(), -2_500_000 + 47_178);

        // Validation and duplicates.
        let dup = db.create_loan(LoanInput {
            account_id: Some(loan.account_id),
            account_name: None,
            institution_name: None,
            terms: terms(),
            payment_match: None,
        });
        assert!(
            matches!(dup, Err(StorageError::Invalid { message: m, .. }) if m.contains("already has a loan"))
        );
        let not_loan = db.create_loan(LoanInput {
            account_id: Some(chk),
            account_name: None,
            institution_name: None,
            terms: terms(),
            payment_match: None,
        });
        assert!(
            matches!(not_loan, Err(StorageError::Invalid { message: m, .. }) if m.contains("not a loan account"))
        );
        let bad = db.create_loan(LoanInput {
            account_id: None,
            account_name: Some("X".into()),
            institution_name: None,
            terms: LoanTerms {
                term_months: 0,
                ..terms()
            },
            payment_match: None,
        });
        assert!(matches!(bad, Err(StorageError::Invalid { .. })));
        assert_eq!(
            db.list_accounts(true).unwrap().len(),
            2,
            "no account left behind by failed creates"
        );
    }
}
