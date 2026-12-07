//! The path the export command takes, on a real database filled from the fixture files:
//! import → rules → transfers → subscriptions → build → leak scan.

use std::path::PathBuf;

use chrono::NaiveDate;
use finance_core::{
    AccountInput, AccountKind, ImportMeta, ImportSource, Money, NewTransaction, TransactionFilter,
    TransactionSort,
};
use finance_export::{build, ExportInput, ExportOptions};
use finance_importers::{parse, ParseRequest};
use finance_storage::{Database, RuleScope};

const FILES: &[(&str, AccountKind)] = &[
    ("bofa_checking_6mo.fake.csv", AccountKind::Checking),
    ("chase_card_6mo.fake.csv", AccountKind::CreditCard),
    ("checking_sections.fake.pdf", AccountKind::Checking),
    ("card_statement.fake.pdf", AccountKind::CreditCard),
    ("apple_card.fake.csv", AccountKind::CreditCard),
    ("capital_one_360.fake.csv", AccountKind::Savings),
    ("us_bank.fake.csv", AccountKind::Checking),
];

fn filled_db() -> Database {
    let mut db = Database::open_in_memory().unwrap();
    for (i, (name, kind)) in FILES.iter().enumerate() {
        let account = db
            .create_account(AccountInput {
                institution_id: None,
                institution_name: Some("Example Bank".into()),
                name: format!("Alex Example account {i}"),
                kind: *kind,
                last4: Some("4821".into()),
                alias: None,
                currency: "USD".into(),
                opening_balance: Money::ZERO,
                opening_date: NaiveDate::from_ymd_opt(2026, 1, 1),
            })
            .unwrap()
            .id;
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name);
        let bytes = std::fs::read(path).unwrap();
        let parsed = parse(ParseRequest {
            file_name: name,
            bytes: &bytes,
            account_kind: *kind,
            user_profiles: &[],
            mapping: None,
        })
        .unwrap();
        let rows: Vec<NewTransaction> =
            parsed.rows.iter().map(|r| r.to_new_transaction()).collect();
        let meta = ImportMeta {
            source: ImportSource::File,
            file_name: Some((*name).into()),
            file_sha256: Some(parsed.file_sha256),
            profile: parsed.profile_name,
            rows_total: parsed.data_rows as i64,
            rows_skipped: 0,
        };
        db.import_transactions(account, &meta, &rows).unwrap();
    }
    db.apply_rules(&RuleScope::All).unwrap();
    db.match_transfers().unwrap();
    db.detect_subscriptions().unwrap();
    db
}

#[test]
fn exports_a_real_database_cleanly() {
    let db = filled_db();
    let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
    let filter = TransactionFilter {
        sort: TransactionSort::DateAsc,
        ..TransactionFilter::default()
    };
    let input = ExportInput {
        today,
        from: None,
        to: None,
        accounts: db.list_accounts(true).unwrap(),
        selected_accounts: vec![],
        transactions: db.all_transactions(&filter).unwrap(),
        overview: db.overview(&filter, today).unwrap(),
        subscriptions: db.list_subscriptions(today).unwrap(),
        loans: db.list_loan_details(today).unwrap(),
    };
    let total = db.query_transactions(&filter).unwrap().total_count as usize;
    assert!(total > 50, "{total}");
    let options = ExportOptions {
        private_terms: vec!["Alex Example".into(), "Sample Friend".into()],
        ..ExportOptions::default()
    };
    let b = build(&input, &options);

    assert!(b.findings.is_empty(), "{:#?}", b.findings);
    assert_eq!(b.transaction_count, total);
    assert_eq!(b.transactions_csv.lines().count(), total + 1);
    assert!(
        b.report_md.contains("## Recurring charges"),
        "subscriptions found"
    );
    // Netflix: one charge on an old statement, then monthly from June with a price rise.
    assert!(
        b.report_md
            .contains("| Netflix | monthly | $17.99 (up from $15.49 on 2026-10-15) |"),
        "{}",
        b.report_md
    );
    assert!(b.transactions_csv.contains(",Checking A,"));
    assert!(b.transactions_csv.contains(",Checking C,"));
    for secret in [
        "Alex",
        "ALEX",
        "SAMPLE FRIEND",
        "4821",
        "SPRINGFIELD",
        "#552",
    ] {
        assert!(!b.report_md.contains(secret), "{secret} leaked");
    }
    // Matched card payments name the other account by alias.
    assert!(
        b.transactions_csv
            .lines()
            .any(|l| l.contains(",transfer,") || l.contains(",payment,")),
        "transfers present"
    );
    if std::env::var_os("SHOW").is_some() {
        println!("{}", b.report_md);
    }
}
