//! End-to-end parsing of the synthetic statements in /fixtures.

use std::collections::HashSet;
use std::path::PathBuf;

use chrono::NaiveDate;
use finance_core::{AccountKind, AmountSpec, ColumnMapping, ImportProfile, TransactionKind};
use finance_importers::{
    builtin_profiles, parse, ImportError, MappingSource, ParseRequest, ParsedFile,
};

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

// --- Every built-in bank layout, one synthetic export each -----------------------
//
// Headers and sign conventions follow each bank's published export format. Each case
// checks that the file is recognized as exactly that bank (no other built-in profile is
// as specific), that money out comes out negative, and that dates are read right.

struct BankCase {
    file: &'static str,
    kind: AccountKind,
    profile: &'static str,
    cents: &'static [i64],
    first_date: (i32, u32, u32),
}

const BANK_CASES: &[BankCase] = &[
    BankCase {
        file: "chase_card.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:chase-card",
        cents: &[-1549, -6412, -6412, 125_000, 2399, -1834],
        first_date: (2026, 11, 28),
    },
    BankCase {
        // Data rows carry one more field than the header (a trailing comma).
        file: "chase_checking.fake.csv",
        kind: AccountKind::Checking,
        profile: "builtin:chase-bank",
        cents: &[-5421, 210_000, -15_000, 25_000],
        first_date: (2026, 11, 3),
    },
    BankCase {
        file: "amex.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:amex",
        cents: &[-2318, -41_260, 50_000],
        first_date: (2026, 11, 30),
    },
    BankCase {
        file: "amex_basic.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:amex-basic",
        cents: &[-2318, 30_000],
        first_date: (2026, 11, 30),
    },
    BankCase {
        // Quoted fields spanning several lines (Extended Details, Address).
        file: "amex_detailed.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:amex-detailed",
        cents: &[-645, -4210, 50_000],
        first_date: (2026, 11, 30),
    },
    BankCase {
        file: "capital_one_card.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:capital-one-card",
        cents: &[-4820, 30_000, -645],
        first_date: (2026, 11, 29),
    },
    BankCase {
        // Positive amounts; "Transaction Type" (Debit / Credit) gives the direction.
        file: "capital_one_360.fake.csv",
        kind: AccountKind::Checking,
        profile: "builtin:capital-one-bank",
        cents: &[-5421, 210_000, -50_000, 42],
        first_date: (2026, 11, 3),
    },
    BankCase {
        // Purchases positive, payments and credits negative.
        file: "discover.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:discover",
        cents: &[-4120, 150_274, 1999, -1549],
        first_date: (2026, 11, 2),
    },
    BankCase {
        // Debit unsigned, Credit signed negative, optional Member Name, CRLF.
        file: "citi.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:citi",
        cents: &[-12_644, 4100, 2000, -1199],
        first_date: (2026, 11, 4),
    },
    BankCase {
        file: "bofa_checking.fake.csv",
        kind: AccountKind::Checking,
        profile: "builtin:bofa-bank",
        cents: &[310_000, -125_000, -1540],
        first_date: (2026, 11, 3),
    },
    BankCase {
        file: "bofa_card.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:bofa-card",
        cents: &[-1199, 25_000, -4120],
        first_date: (2026, 11, 29),
    },
    BankCase {
        // Purchases positive; payments and returns negative.
        file: "apple_card.fake.csv",
        kind: AccountKind::CreditCard,
        profile: "builtin:apple-card",
        cents: &[-2340, 15_000, 1250, -4800],
        first_date: (2026, 11, 27),
    },
    BankCase {
        // Four-decimal amounts and unpadded month/day dates.
        file: "us_bank.fake.csv",
        kind: AccountKind::Checking,
        profile: "builtin:us-bank",
        cents: &[-8423, 210_000, -9240],
        first_date: (2026, 11, 3),
    },
    BankCase {
        // A space after every comma, ISO dates, time in its own column.
        file: "ally.fake.csv",
        kind: AccountKind::Savings,
        profile: "builtin:ally",
        cents: &[-5421, 210_000, 42],
        first_date: (2026, 11, 3),
    },
];

#[test]
fn every_builtin_layout_parses_its_bank_export() {
    for case in BANK_CASES {
        let p = run(case.file, case.kind);
        assert_eq!(p.profile_id.as_deref(), Some(case.profile), "{}", case.file);
        assert_eq!(p.mapping_source, MappingSource::Profile, "{}", case.file);
        assert_eq!(cents(&p), case.cents, "{}: amounts", case.file);
        let (y, m, d) = case.first_date;
        assert_eq!(p.rows[0].posted_date, date(y, m, d), "{}: date", case.file);
        assert!(p.errors.is_empty(), "{}: {:?}", case.file, p.errors);
        for r in &p.rows {
            assert!(!r.description.is_empty() && !r.description.contains("  "));
        }

        // Recognized unambiguously: no other built-in layout matches as specifically.
        let has = |col: &String| p.headers.iter().any(|h| h.trim().eq_ignore_ascii_case(col));
        let matching: Vec<_> = builtin_profiles()
            .iter()
            .filter(|pr| pr.signature.iter().all(has))
            .collect();
        let best = matching.iter().map(|pr| pr.signature.len()).max().unwrap();
        let tied: Vec<_> = matching
            .iter()
            .filter(|pr| pr.signature.len() == best)
            .map(|pr| pr.id.as_str())
            .collect();
        assert_eq!(tied, [case.profile], "{}: ambiguous match", case.file);
    }
}

#[test]
fn every_builtin_layout_has_a_fixture() {
    let tested: HashSet<&str> = BANK_CASES.iter().map(|c| c.profile).collect();
    for p in builtin_profiles() {
        assert!(
            tested.contains(p.id.as_str()),
            "{} has no fixture in BANK_CASES",
            p.id
        );
    }
}

#[test]
fn bank_specific_details() {
    let chase = run("chase_checking.fake.csv", AccountKind::Checking);
    assert_eq!(
        chase.rows[0].description,
        "TRADER JOE S #552 SPRINGFIELD IL 11/02"
    );

    let amex = run("amex_detailed.fake.csv", AccountKind::CreditCard);
    assert_eq!(
        amex.rows[0].bank_category.as_deref(),
        Some("Restaurant-Bar & Café")
    );
    assert_eq!(amex.rows[2].kind, TransactionKind::Payment);
    for r in &amex.rows {
        assert!(!r.description.contains("-00000"), "account # never read");
    }

    let c360 = run("capital_one_360.fake.csv", AccountKind::Checking);
    assert_eq!(c360.date_format.as_deref(), Some("%m/%d/%y"));
    assert!(c360.rows.iter().all(|r| !r.description.starts_with("0000")));

    let bofa = run("bofa_card.fake.csv", AccountKind::CreditCard);
    assert_eq!(bofa.rows[0].external_id.as_deref(), Some("REF0000000003"));

    let apple = run("apple_card.fake.csv", AccountKind::CreditCard);
    assert_eq!(
        apple.rows[0].bank_category.as_deref(),
        Some("Transportation")
    );
    assert_eq!(apple.rows[1].kind, TransactionKind::Payment);

    let citi = run("citi.fake.csv", AccountKind::CreditCard);
    assert_eq!(citi.rows[1].description, "ONLINE PAYMENT, THANK YOU");
}

#[test]
fn directed_amounts_ignore_the_printed_sign() {
    // The same Capital One 360 rows, but with signed amounts: still read the same.
    let signed = b"Account Number,Transaction Description,Transaction Date,Transaction Type,Transaction Amount,Balance\n\
0000,Coffee,11/03/26,Debit,-4.50,95.50\n\
0000,Refund,11/04/26,Credit,4.50,100.00\n\
0000,Odd row,11/05/26,Hold,1.00,99.00\n";
    let p = parse(ParseRequest {
        file_name: "360.csv",
        bytes: signed,
        account_kind: AccountKind::Checking,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap();
    assert_eq!(cents(&p), [-450, 450]);
    assert_eq!(p.errors.len(), 1);
    assert!(p.errors[0].message.contains("Hold"), "{:?}", p.errors);
}

// --- PDF statements (regenerate with `cargo run -p finance-importers --example make_fake_pdfs`)

fn descriptions(p: &ParsedFile) -> Vec<&str> {
    p.rows.iter().map(|r| r.description.as_str()).collect()
}

fn assert_reconciles(p: &ParsedFile) {
    let pdf = p.pdf.as_ref().expect("PDF summary");
    assert_eq!(
        pdf.statement_net,
        Some(pdf.parsed_net),
        "parsed rows don't add up to the statement's balance change"
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert!(p.skipped.is_empty(), "{:?}", p.skipped);
}

#[test]
fn pdf_card_statement() {
    let p = run("card_statement.fake.pdf", AccountKind::CreditCard);
    assert_eq!(p.profile_id.as_deref(), Some("pdf:generic"));
    assert_eq!(p.mapping_source, MappingSource::Profile);
    assert_reconciles(&p);
    let pdf = p.pdf.as_ref().unwrap();
    assert_eq!(pdf.pages, 2);
    assert_eq!(pdf.period_start, Some(date(2025, 12, 16)));
    assert_eq!(pdf.period_end, Some(date(2026, 1, 15)));
    assert_eq!(pdf.opening_balance.map(|m| m.cents()), Some(125_000));
    assert_eq!(pdf.closing_balance.map(|m| m.cents()), Some(33_316));
    assert!(!pdf.year_guessed);

    assert_eq!(
        cents(&p),
        [125_000, -1549, -4120, -6318, -8735, -1199, -2340, 1800, -645, -8999, -1211]
    );
    assert_eq!(p.rows[0].kind, TransactionKind::Payment);
    assert_eq!(p.rows[1].posted_date, date(2025, 12, 16));
    assert_eq!(p.rows[6].posted_date, date(2026, 1, 3));
    assert_eq!(descriptions(&p)[3], "AMAZON MKTPL*ZX81Q AMZN.COM/BILL WA");
    assert_eq!(p.sample_rows[0][4], "Payments and other credits");
}

#[test]
fn pdf_checking_with_sections() {
    let p = run("checking_sections.fake.pdf", AccountKind::Checking);
    assert_reconciles(&p);
    let pdf = p.pdf.as_ref().unwrap();
    assert_eq!(pdf.period_start, Some(date(2026, 10, 1)));
    assert_eq!(pdf.statement_net.map(|m| m.cents()), Some(230_161));
    assert_eq!(p.rows.len(), 13);
    let d = descriptions(&p);
    assert_eq!(d[0], "ACME CORP DES:PAYROLL PPD");
    assert!(d.contains(&"Check #1042"));
    assert_eq!(d[12], "Monthly Maintenance Fee");
    // The two identical paychecks are separate transactions.
    assert_ne!(p.rows[0].dedupe_hash, p.rows[1].dedupe_hash);
    assert_eq!(p.rows[0].amount.cents(), 200_000);
    assert_eq!(p.rows[3].amount.cents(), -5499);
}

#[test]
fn pdf_checking_with_columns() {
    let p = run("checking_columns.fake.pdf", AccountKind::Checking);
    assert_reconciles(&p);
    assert_eq!(
        cents(&p),
        [50_000, -450, -12_000, -120_000, 185_000, -7623, 42]
    );
    assert_eq!(
        descriptions(&p)[1],
        "Purchase authorized on 11/01 Coffee Corner Springfield IL S000000000 Card 0000"
    );
    assert_eq!(descriptions(&p)[2], "1201 Check");
    assert_eq!(p.rows[6].posted_date, date(2026, 11, 30));
}

#[test]
fn pdf_signs_can_be_flipped() {
    let auto = run("checking_columns.fake.pdf", AccountKind::Checking);
    let mut mapping = auto.mapping.clone().unwrap();
    mapping.amount = AmountSpec::Single {
        column: "Amount".into(),
        negate: true,
    };
    let p = run_with(
        "checking_columns.fake.pdf",
        AccountKind::Checking,
        &[],
        Some(mapping),
    );
    assert_eq!(p.mapping_source, MappingSource::Manual);
    assert_eq!(p.rows[0].amount.cents(), -50_000);
    let pdf = p.pdf.unwrap();
    assert_eq!(pdf.parsed_net.cents(), -pdf.statement_net.unwrap().cents());
}

#[test]
fn pdf_reimport_matches_hashes() {
    let a = run("card_statement.fake.pdf", AccountKind::CreditCard);
    let b = run("card_statement.fake.pdf", AccountKind::CreditCard);
    let ha: HashSet<_> = a.rows.iter().map(|r| r.dedupe_hash.clone()).collect();
    let hb: HashSet<_> = b.rows.iter().map(|r| r.dedupe_hash.clone()).collect();
    assert_eq!(ha, hb);
    assert_eq!(ha.len(), a.rows.len());
}

#[test]
fn pdf_errors_are_friendly() {
    let err = parse(ParseRequest {
        file_name: "statement.pdf",
        bytes: b"%PDF-1.4\nnot really a pdf",
        account_kind: AccountKind::Checking,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap_err();
    assert!(matches!(err, ImportError::Malformed(_)), "{err}");
}

#[test]
fn pdf_without_text_is_called_a_scan() {
    use pdf_extract::{Dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content = doc.add_object(Stream::new(
        Dictionary::new(),
        b"0 0 m 100 100 l S".to_vec(),
    ));
    let mut page = Dictionary::new();
    page.set("Type", Object::Name(b"Page".to_vec()));
    page.set("Parent", Object::Reference(pages_id));
    page.set("Contents", Object::Reference(content));
    page.set(
        "MediaBox",
        Object::Array([0, 0, 612, 792].map(Object::Integer).to_vec()),
    );
    let page_id = doc.add_object(page);
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Count", Object::Integer(1));
    pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();

    let err = parse(ParseRequest {
        file_name: "scan.pdf",
        bytes: &bytes,
        account_kind: AccountKind::Checking,
        user_profiles: &[],
        mapping: None,
    })
    .unwrap_err();
    assert!(err.to_string().contains("scan"), "{err}");
}
