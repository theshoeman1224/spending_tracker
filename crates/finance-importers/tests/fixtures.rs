//! End-to-end parsing of the synthetic statements in /fixtures.

use std::collections::HashSet;
use std::path::PathBuf;

use chrono::NaiveDate;
use finance_core::{AccountKind, AmountSpec, ColumnMapping, ImportProfile, TransactionKind};
use finance_importers::{parse, ImportError, MappingSource, ParseRequest, ParsedFile};

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn run(name: &str, kind: AccountKind) -> ParsedFile {
    run_with(name, kind, &[], None)
}

fn run_with(
    name: &str,
    kind: AccountKind,
    user: &[ImportProfile],
    mapping: Option<ColumnMapping>,
) -> ParsedFile {
    let bytes = fixture(name);
    parse(ParseRequest {
        file_name: name,
        bytes: &bytes,
        account_kind: kind,
        user_profiles: user,
        mapping,
    })
    .unwrap()
}

fn cents(p: &ParsedFile) -> Vec<i64> {
    p.rows.iter().map(|r| r.amount.cents()).collect()
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[test]
fn chase_card() {
    let p = run("chase_card.fake.csv", AccountKind::CreditCard);
    assert_eq!(p.profile_id.as_deref(), Some("builtin:chase-card"));
    assert_eq!(p.mapping_source, MappingSource::Profile);
    assert_eq!(cents(&p), [-1549, -6412, -6412, 125000, 2399, -1834]);
    assert_eq!(p.rows[0].posted_date, date(2026, 11, 28));
    assert_eq!(p.rows[0].bank_category.as_deref(), Some("Entertainment"));
    let kinds: Vec<_> = p.rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            TransactionKind::Purchase,
            TransactionKind::Purchase,
            TransactionKind::Purchase,
            TransactionKind::Payment,
            TransactionKind::Refund,
            TransactionKind::Interest,
        ]
    );
    assert!(p.errors.is_empty() && p.skipped.is_empty());
}

#[test]
fn identical_same_day_rows_are_both_kept() {
    let p = run("chase_card.fake.csv", AccountKind::CreditCard);
    let hashes: HashSet<_> = p.rows.iter().map(|r| &r.dedupe_hash).collect();
    assert_eq!(
        hashes.len(),
        p.rows.len(),
        "the two Trader Joe's rows must not collide"
    );
}

#[test]
fn overlapping_exports_share_hashes() {
    let a = run("chase_card.fake.csv", AccountKind::CreditCard);
    let b = run("chase_card_overlap.fake.csv", AccountKind::CreditCard);
    let a_hashes: HashSet<_> = a.rows.iter().map(|r| r.dedupe_hash.clone()).collect();
    let new: Vec<_> = b
        .rows
        .iter()
        .filter(|r| !a_hashes.contains(&r.dedupe_hash))
        .collect();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].description, "SPOTIFY USA");

    // Re-parsing the same file is fully deterministic.
    let again = run("chase_card.fake.csv", AccountKind::CreditCard);
    assert_eq!(a.file_sha256, again.file_sha256);
    assert_eq!(
        a.rows.iter().map(|r| &r.dedupe_hash).collect::<Vec<_>>(),
        again
            .rows
            .iter()
            .map(|r| &r.dedupe_hash)
            .collect::<Vec<_>>()
    );
}

#[test]
fn amex_negates_and_never_reads_account_number() {
    let p = run("amex.fake.csv", AccountKind::CreditCard);
    assert_eq!(p.profile_id.as_deref(), Some("builtin:amex"));
    assert_eq!(cents(&p), [-2318, -41260, 50000]);
    assert_eq!(
        p.rows[0].description, "UBER TRIP HELP.UBER.COM",
        "whitespace collapsed"
    );
    assert_eq!(p.rows[2].kind, TransactionKind::Payment);
    for r in &p.rows {
        assert!(!r.description.contains("-00000") && r.external_id.is_none());
    }
}

#[test]
fn capital_one_debit_credit_columns() {
    let p = run("capital_one_card.fake.csv", AccountKind::CreditCard);
    assert_eq!(p.profile_id.as_deref(), Some("builtin:capital-one-card"));
    assert_eq!(cents(&p), [-4820, 30000, -645]);
    assert_eq!(p.date_format.as_deref(), Some("%Y-%m-%d"));
}

#[test]
fn bofa_preamble_and_balance_row() {
    let p = run("bofa_checking.fake.csv", AccountKind::Checking);
    assert_eq!(p.profile_id.as_deref(), Some("builtin:bofa-bank"));
    assert_eq!(cents(&p), [310000, -125000, -1540]);
    assert_eq!(p.skipped.len(), 1, "beginning-balance row has no amount");
    assert_eq!(p.skipped[0].line, 8);
    assert_eq!(
        p.rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            TransactionKind::Deposit,
            TransactionKind::Payment,
            TransactionKind::Withdrawal
        ]
    );
}

#[test]
fn headerless_wells_fargo_is_guessed() {
    let p = run("wells_fargo.fake.csv", AccountKind::Checking);
    assert!(!p.has_header);
    assert_eq!(p.mapping_source, MappingSource::Guessed);
    let m = p.mapping.as_ref().unwrap();
    assert_eq!(
        (m.date.as_str(), m.description.as_str()),
        ("Column 1", "Column 5")
    );
    assert_eq!(cents(&p), [-4217, 250000, -180000]);
}

#[test]
fn unknown_layout_with_footer_row() {
    let p = run("credit_union.fake.csv", AccountKind::Checking);
    assert_eq!(p.mapping_source, MappingSource::Guessed);
    assert_eq!(
        p.mapping.as_ref().unwrap().amount,
        AmountSpec::DebitCredit {
            debit: "Withdrawals".into(),
            credit: "Deposits".into()
        }
    );
    assert_eq!(cents(&p), [-5210, 190000]);
    assert_eq!(p.errors.len(), 1);
    assert!(p.errors[0].message.contains("TOTAL"), "{:?}", p.errors);
}

#[test]
fn manual_mapping_and_saved_profile() {
    // Flip the sign by hand, as a user would if the guess were wrong.
    let mut m = run("wells_fargo.fake.csv", AccountKind::Checking)
        .mapping
        .unwrap();
    m.amount = AmountSpec::Single {
        column: "Column 2".into(),
        negate: true,
    };
    let p = run_with(
        "wells_fargo.fake.csv",
        AccountKind::Checking,
        &[],
        Some(m.clone()),
    );
    assert_eq!(p.mapping_source, MappingSource::Manual);
    assert_eq!(cents(&p), [4217, -250000, 180000]);

    // A user profile matching by header name takes over from guessing.
    let profile = ImportProfile {
        id: "user:7".into(),
        name: "My credit union".into(),
        institution: None,
        signature: vec![
            "Posted On".into(),
            "Payee Name".into(),
            "Withdrawals".into(),
        ],
        mapping: ColumnMapping {
            date: "Posted On".into(),
            description: "Payee Name".into(),
            amount: AmountSpec::DebitCredit {
                debit: "Withdrawals".into(),
                credit: "Deposits".into(),
            },
            external_id: None,
            category: None,
            date_format: Some("%Y-%m-%d".into()),
        },
    };
    let p = run_with(
        "credit_union.fake.csv",
        AccountKind::Checking,
        &[profile],
        None,
    );
    assert_eq!(p.profile_id.as_deref(), Some("user:7"));
    assert_eq!(p.mapping_source, MappingSource::Profile);
}

#[test]
fn missing_mapped_column_is_an_error() {
    let mut m = run("chase_card.fake.csv", AccountKind::CreditCard)
        .mapping
        .unwrap();
    m.description = "Nope".into();
    let bytes = fixture("chase_card.fake.csv");
    let err = parse(ParseRequest {
        file_name: "x.csv",
        bytes: &bytes,
        account_kind: AccountKind::CreditCard,
        user_profiles: &[],
        mapping: Some(m),
    })
    .unwrap_err();
    assert!(matches!(err, ImportError::MissingColumn(c) if c == "Nope"));
}

#[test]
fn excel_dates_and_float_amounts() {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let fmt = Format::new().set_num_format("mm/dd/yyyy");
    ws.write_row(0, 0, ["Date", "Description", "Amount"])
        .unwrap();
    let rows = [
        ((2026, 11, 3), "COFFEE SHOP", -4.35),
        ((2026, 11, 4), "REFUND", 19.99),
        ((2026, 11, 5), "RENT", -1800.0),
    ];
    for (i, ((y, m, d), desc, amt)) in rows.into_iter().enumerate() {
        let r = i as u32 + 1;
        ws.write_datetime_with_format(r, 0, ExcelDateTime::from_ymd(y, m, d).unwrap(), &fmt)
            .unwrap();
        ws.write_string(r, 1, desc).unwrap();
        ws.write_number(r, 2, amt).unwrap();
    }
    let bytes = wb.save_to_buffer().unwrap();

    let p = parse(ParseRequest {
        file_name: "activity.xlsx",
        bytes: &bytes,
        account_kind: AccountKind::Checking,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap();
    assert_eq!(cents(&p), [-435, 1999, -180000]);
    assert_eq!(p.rows[0].posted_date, date(2026, 11, 3));
    assert!(p.errors.is_empty(), "{:?}", p.errors);
}

#[test]
fn garbage_is_rejected() {
    let err = parse(ParseRequest {
        file_name: "notes.txt",
        bytes: b"just some\ntext without numbers\n",
        account_kind: AccountKind::Checking,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap_err();
    assert!(matches!(err, ImportError::NoTable));
}
