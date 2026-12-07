//! The path the import commands take: parse fixture files → dedupe → store → query.

use std::path::PathBuf;

use chrono::NaiveDate;
use finance_core::{
    AccountInput, AccountKind, Direction, ImportMeta, ImportSource, Money, NewTransaction,
    TransactionFilter, TransactionKind,
};
use finance_importers::{parse, ParseRequest, ParsedFile};
use finance_storage::{Database, RuleScope};

fn parse_fixture(name: &str, kind: AccountKind) -> ParsedFile {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let bytes = std::fs::read(path).unwrap();
    parse(ParseRequest {
        file_name: name,
        bytes: &bytes,
        account_kind: kind,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap()
}

fn import(db: &mut Database, account: i64, name: &str, kind: AccountKind) -> (i64, i64) {
    let parsed = parse_fixture(name, kind);
    let rows: Vec<NewTransaction> = parsed.rows.iter().map(|r| r.to_new_transaction()).collect();
    let meta = ImportMeta {
        source: ImportSource::File,
        file_name: Some(name.into()),
        file_sha256: Some(parsed.file_sha256),
        profile: parsed.profile_name,
        rows_total: parsed.data_rows as i64,
        rows_skipped: (parsed.skipped.len() + parsed.errors.len()) as i64,
    };
    let s = db.import_transactions(account, &meta, &rows).unwrap();
    (s.inserted, s.duplicates)
}

fn account(db: &mut Database, name: &str, kind: AccountKind, opening: i64) -> i64 {
    db.create_account(AccountInput {
        institution_id: None,
        institution_name: Some("Test Bank".into()),
        name: name.into(),
        kind,
        last4: None,
        alias: None,
        currency: "USD".into(),
        opening_balance: Money::from_cents(opening),
        opening_date: NaiveDate::from_ymd_opt(2026, 10, 31),
    })
    .unwrap()
    .id
}

#[test]
fn import_reimport_overlap_and_merged_views() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open_encrypted(dir.path().join("t.db"), "test-key").unwrap();
    let chase = account(&mut db, "Chase card", AccountKind::CreditCard, 0);
    let amex = account(&mut db, "Amex", AccountKind::CreditCard, 0);
    let bofa = account(&mut db, "BofA checking", AccountKind::Checking, 200_000);

    assert_eq!(
        import(
            &mut db,
            chase,
            "chase_card.fake.csv",
            AccountKind::CreditCard
        ),
        (6, 0)
    );
    // Same file again: nothing new.
    assert_eq!(
        import(
            &mut db,
            chase,
            "chase_card.fake.csv",
            AccountKind::CreditCard
        ),
        (0, 6)
    );
    // Overlapping later export: only the one new row.
    assert_eq!(
        import(
            &mut db,
            chase,
            "chase_card_overlap.fake.csv",
            AccountKind::CreditCard
        ),
        (1, 3)
    );
    assert_eq!(
        import(&mut db, amex, "amex.fake.csv", AccountKind::CreditCard),
        (3, 0)
    );
    assert_eq!(
        import(
            &mut db,
            bofa,
            "bofa_checking.fake.csv",
            AccountKind::Checking
        ),
        (3, 0)
    );

    let all = db
        .query_transactions(&TransactionFilter::default())
        .unwrap();
    assert_eq!(all.total_count, 13);

    // Merged credit-card view = sum of the single-card views.
    let cards = TransactionFilter {
        account_ids: vec![chase, amex],
        ..Default::default()
    };
    let merged = db.query_transactions(&cards).unwrap();
    let single = |db: &Database, id| {
        db.query_transactions(&TransactionFilter {
            account_ids: vec![id],
            ..Default::default()
        })
        .unwrap()
    };
    let (c, a) = (single(&db, chase), single(&db, amex));
    assert_eq!(merged.total_count, c.total_count + a.total_count);
    assert_eq!(merged.net, c.net + a.net);
    assert_eq!(merged.outflow, c.outflow + a.outflow);

    // Card purchases across both cards.
    let purchases = db
        .query_transactions(&TransactionFilter {
            account_ids: vec![chase, amex],
            kinds: vec![TransactionKind::Purchase],
            direction: Some(Direction::Outflow),
            ..Default::default()
        })
        .unwrap();
    // Chase: 15.49 + 64.12*2 + 11.99; Amex: 23.18 + 412.60
    assert_eq!(purchases.total_count, 6);
    assert_eq!(
        purchases.outflow.cents(),
        -(1549 + 6412 * 2 + 1199 + 2318 + 41260)
    );

    // Checking balance: 2,000 opening (as of 10/31) + 3,100 - 1,250 - 15.40.
    // The 11/01 "beginning balance" row has no amount and was skipped, not double-counted.
    assert_eq!(
        db.get_account(bofa).unwrap().current_balance.cents(),
        200_000 + 310_000 - 125_000 - 1540
    );

    // Undoing the overlap import removes only its one row.
    let batches = db.list_imports(50).unwrap();
    let overlap = batches
        .iter()
        .find(|b| b.file_name.as_deref() == Some("chase_card_overlap.fake.csv"))
        .unwrap();
    assert_eq!(db.undo_import(overlap.id).unwrap(), 1);
    assert_eq!(single(&db, chase).total_count, 6);
}

#[test]
fn categorize_match_transfers_and_summarize() {
    let mut db = Database::open_in_memory().unwrap();
    let chase = account(&mut db, "Chase card", AccountKind::CreditCard, 0);
    let bofa = account(&mut db, "Checking", AccountKind::Checking, 200_000);
    import(
        &mut db,
        chase,
        "chase_card.fake.csv",
        AccountKind::CreditCard,
    );
    import(
        &mut db,
        bofa,
        "bofa_checking.fake.csv",
        AccountKind::Checking,
    );

    db.apply_rules(&RuleScope::All).unwrap();
    assert_eq!(
        db.match_transfers().unwrap(),
        1,
        "checking autopay ↔ card payment"
    );

    let all = db
        .query_transactions(&TransactionFilter {
            limit: 100,
            ..Default::default()
        })
        .unwrap();
    let find = |needle: &str| {
        all.rows
            .iter()
            .find(|r| r.raw_description.contains(needle))
            .unwrap_or_else(|| panic!("{needle}"))
    };
    let cat = |needle: &str| find(needle).category_name.clone();
    assert_eq!(cat("NETFLIX").as_deref(), Some("Streaming"));
    assert_eq!(find("TRADER JOE").description, "Trader Joe's");
    assert_eq!(cat("TRADER JOE").as_deref(), Some("Groceries"));
    assert_eq!(cat("INTEREST CHARGE").as_deref(), Some("Interest charges"));
    assert_eq!(cat("PAYROLL").as_deref(), Some("Paycheck"));
    assert_eq!(
        find("AUTOPAY").transfer_account_label.as_deref(),
        Some("Chase card")
    );
    assert_eq!(
        find("AUTOPAY").category_id,
        None,
        "transfers are not spending"
    );

    // Transfers hidden: the two payment rows drop out of the merged view.
    let visible = db
        .query_transactions(&TransactionFilter {
            hide_transfers: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(visible.total_count, all.total_count - 2);

    let s = db
        .overview(
            &TransactionFilter::default(),
            NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
        )
        .unwrap();
    // 15.49 + 64.12×2 + 18.34 interest + 15.40 ATM − 23.99 Amazon return.
    assert_eq!(s.spending.cents(), 1549 + 6412 * 2 + 1834 + 1540 - 2399);
    assert_eq!(s.income.cents(), 310_000);
    // Net worth at 11/30: checking 3,834.60 + card (−15.49 −128.24 +1,250 +23.99 −18.34).
    assert_eq!(
        s.net_worth.last().unwrap().value.cents(),
        383_460 + (-1549 - 6412 * 2 + 125_000 + 2399 - 1834)
    );
}

#[test]
fn six_months_subscriptions_transfers_and_loan() {
    use finance_core::{Cadence, LoanInput, LoanTerms, SubscriptionStatus};
    use std::str::FromStr;

    let mut db = Database::open_in_memory().unwrap();
    let card = account(&mut db, "Card", AccountKind::CreditCard, 0);
    let chk = account(&mut db, "Checking", AccountKind::Checking, 200_000);
    import(
        &mut db,
        card,
        "chase_card_6mo.fake.csv",
        AccountKind::CreditCard,
    );
    import(
        &mut db,
        chk,
        "bofa_checking_6mo.fake.csv",
        AccountKind::Checking,
    );
    db.apply_rules(&RuleScope::All).unwrap();
    assert_eq!(db.match_transfers().unwrap(), 6, "monthly card autopay");
    db.detect_subscriptions().unwrap();

    let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let subs = db.list_subscriptions(today).unwrap();
    let mut found: Vec<(String, Cadence, i64)> = subs
        .iter()
        .map(|s| (s.merchant.clone(), s.cadence, s.stats.amount.cents()))
        .collect();
    found.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
    assert_eq!(
        found,
        [
            ("Apple".into(), Cadence::Monthly, 99),
            ("Apple".into(), Cadence::Monthly, 1099),
            ("Example Auto Fin".into(), Cadence::Monthly, 47_178),
            ("Netflix".into(), Cadence::Monthly, 1799),
            ("Spotify".into(), Cadence::Monthly, 1199),
        ],
        "groceries, card payments and payroll are not subscriptions"
    );
    let netflix = subs.iter().find(|s| s.merchant == "Netflix").unwrap();
    assert_eq!(netflix.stats.price_changes.len(), 1);
    assert_eq!(netflix.stats.status, SubscriptionStatus::Active);

    // The car loan, paid from checking.
    let loan = db
        .create_loan(LoanInput {
            account_id: None,
            account_name: Some("Car loan".into()),
            institution_name: None,
            terms: LoanTerms {
                principal: Money::from_cents(2_500_000),
                annual_rate: rust_decimal::Decimal::from_str("5").unwrap(),
                term_months: 60,
                first_payment_date: NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
                payment: None,
                escrow: Money::ZERO,
            },
            payment_match: Some("EXAMPLE AUTO FIN".into()),
        })
        .unwrap();
    let detail = db.loan_detail(loan.id, today).unwrap();
    let p = &detail.progress;
    assert_eq!((p.payments_made, p.payments_due), (6, 6));
    assert_eq!(p.balance, p.scheduled_balance, "paid exactly on schedule");
    assert_eq!(p.balance, p.schedule[5].balance);
    assert_eq!(
        db.get_account(loan.account_id).unwrap().current_balance,
        -p.balance
    );

    // Once the loan exists, its payments stop counting as a subscription.
    db.detect_subscriptions().unwrap();
    let subs = db.list_subscriptions(today).unwrap();
    assert_eq!(subs.len(), 4);
    assert!(subs.iter().all(|s| s.merchant != "Example Auto Fin"));
}
