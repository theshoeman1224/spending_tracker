//! Building a report from synthetic data: aliases, sanitized text, exact amounts, and
//! the leak scan as a safety net.

use chrono::{NaiveDate, Utc};
use finance_core::{
    Account, AccountKind, Cadence, CategoryTotal, MerchantTotal, Money, MonthlyFlow,
    OverviewSummary, SeriesStats, Subscription, SubscriptionStatus, Tag, TransactionKind,
    TransactionRow,
};
use finance_export::{build, ExportInput, ExportOptions, FindingKind, Redaction};

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, day).unwrap()
}

fn account(id: i64, name: &str, kind: AccountKind, institution: &str, balance: i64) -> Account {
    Account {
        id,
        institution_id: Some(1),
        institution_name: Some(institution.into()),
        name: name.into(),
        kind,
        last4: Some("4821".into()),
        alias: None,
        currency: "USD".into(),
        opening_balance: Money::ZERO,
        opening_date: None,
        archived: false,
        created_at: Utc::now(),
        current_balance: Money::from_cents(balance),
        transaction_count: 0,
        last_transaction_date: None,
    }
}

fn tx(id: i64, account_id: i64, date: NaiveDate, cents: i64, raw: &str) -> TransactionRow {
    TransactionRow {
        id,
        account_id,
        account_label: format!("account {account_id}"),
        account_kind: AccountKind::Checking,
        posted_date: date,
        amount: Money::from_cents(cents),
        description: raw.into(),
        raw_description: raw.into(),
        kind: if cents < 0 {
            TransactionKind::Purchase
        } else {
            TransactionKind::Deposit
        },
        bank_category: None,
        notes: Some("private note: call Alex Example".into()),
        needs_review: false,
        import_batch_id: None,
        category_id: None,
        category_name: None,
        category_group: None,
        category_source: None,
        transfer_pair_id: None,
        transfer_account_label: None,
        tags: Vec::new(),
        subscription_id: None,
    }
}

fn input() -> ExportInput {
    let accounts = vec![
        account(
            1,
            "Alex's Everyday Checking",
            AccountKind::Checking,
            "Example Bank",
            412_345,
        ),
        account(
            2,
            "Sapphire 4821",
            AccountKind::CreditCard,
            "Example Card Co",
            -106_103,
        ),
        account(
            3,
            "Joint savings",
            AccountKind::Savings,
            "Example Bank",
            1_000_000,
        ),
        account(
            4,
            "Second card",
            AccountKind::CreditCard,
            "Example Card Co",
            0,
        ),
    ];
    let mut t = vec![
        tx(
            1,
            1,
            d(11, 1),
            310_000,
            "EXAMPLE CORP DES:PAYROLL ID:XXXXX INDN:ALEX EXAMPLE CO ID:XXXXX PPD",
        ),
        tx(2, 2, d(11, 3), -5421, "TRADER JOE S #552 SPRINGFIELD IL"),
        tx(
            3,
            1,
            d(11, 5),
            -10_000,
            "Zelle payment to SAM FRIEND Conf# a1b2c3",
        ),
        tx(
            4,
            1,
            d(11, 8),
            -125_000,
            "Online Banking payment to CRD 4821 Confirmation# 12345",
        ),
        tx(5, 2, d(11, 9), 125_000, "PAYMENT THANK YOU - WEB"),
        tx(6, 2, d(11, 12), -1549, "NETFLIX.COM"),
        tx(7, 1, d(11, 20), -180_000, "RENT 100 MAIN ST APT 4"),
    ];
    t[1].description = "Trader Joe's".into();
    t[1].category_group = Some("Food".into());
    t[1].category_name = Some("Groceries".into());
    t[1].tags = vec![Tag {
        id: 1,
        name: "Alex Example only".into(),
    }];
    t[3].transfer_pair_id = Some(5);
    t[3].transfer_account_label = Some("Sapphire 4821".into());
    t[4].transfer_pair_id = Some(4);
    t[4].transfer_account_label = Some("Alex's Everyday Checking".into());
    t[5].subscription_id = Some(9);

    ExportInput {
        today: d(12, 6),
        from: Some(d(11, 1)),
        to: Some(d(11, 30)),
        accounts,
        selected_accounts: vec![1, 2],
        transactions: t,
        overview: OverviewSummary {
            income: Money::from_cents(310_000),
            spending: Money::from_cents(196_970),
            net: Money::from_cents(113_030),
            transaction_count: 7,
            by_category: vec![CategoryTotal {
                id: Some(1),
                name: "Food".into(),
                total: Money::from_cents(5421),
                count: 1,
                children: vec![CategoryTotal {
                    id: Some(2),
                    name: "Groceries".into(),
                    total: Money::from_cents(5421),
                    count: 1,
                    children: vec![],
                }],
            }],
            monthly: vec![MonthlyFlow {
                month: "2026-11".into(),
                income: Money::from_cents(310_000),
                spending: Money::from_cents(196_970),
            }],
            top_merchants: vec![MerchantTotal {
                name: "TRADER JOE S #552 SPRINGFIELD IL".into(),
                total: Money::from_cents(5421),
                count: 1,
            }],
            net_worth: vec![],
        },
        subscriptions: vec![Subscription {
            id: 9,
            merchant: "NETFLIX.COM".into(),
            cadence: Cadence::Monthly,
            dismissed: false,
            category_name: None,
            account_labels: vec!["Sapphire 4821".into()],
            stats: SeriesStats {
                amount: Money::from_cents(1549),
                average: Money::from_cents(1549),
                monthly_cost: Money::from_cents(1549),
                yearly_cost: Money::from_cents(18_588),
                first_date: d(6, 12),
                last_date: d(11, 12),
                next_expected: d(12, 12),
                charge_count: 6,
                total_spent: Money::from_cents(9294),
                status: SubscriptionStatus::Active,
                is_new: false,
                price_changes: vec![],
            },
        }],
        loans: vec![],
    }
}

fn options() -> ExportOptions {
    ExportOptions {
        private_terms: vec!["Alex Example".into(), "100 Main St".into()],
        ..ExportOptions::default()
    }
}

#[test]
fn report_is_sanitized_and_exact() {
    let b = build(&input(), &options());
    assert!(b.findings.is_empty(), "{:?}", b.findings);
    assert_eq!(b.transaction_count, 7);
    assert_eq!(b.account_count, 2);

    for text in [&b.report_md, &b.transactions_csv] {
        for secret in [
            "ALEX",
            "Alex",
            "SAM FRIEND",
            "Everyday",
            "Sapphire",
            "4821",
            "SPRINGFIELD",
            "#552",
            "MAIN ST",
            "a1b2c3",
            "private note",
            "12345",
        ] {
            assert!(!text.contains(secret), "{secret} leaked into:\n{text}");
        }
    }

    let csv: Vec<&str> = b.transactions_csv.lines().collect();
    assert_eq!(
        csv[0],
        "date,account,amount,type,category,merchant,description,tags,transfer_account,recurring"
    );
    assert_eq!(
        csv[1],
        "2026-11-01,Checking A,3100.00,deposit,,,EXAMPLE CORP DES:PAYROLL [name] PPD,,,"
    );
    assert_eq!(
        csv[2],
        "2026-11-03,Card A,-54.21,purchase,Food / Groceries,Trader Joe's,TRADER JOE S,[name] only,,"
    );
    assert_eq!(
        csv[3],
        "2026-11-05,Checking A,-100.00,purchase,,,Zelle payment to [person],,,"
    );
    assert!(
        csv[4].ends_with(",Online Banking payment to CRD,,Card A,"),
        "{}",
        csv[4]
    );
    assert!(csv[5].ends_with(",,Checking A,"), "{}", csv[5]);
    assert!(csv[6].ends_with(",NETFLIX.COM,,,yes"), "{}", csv[6]);
    assert!(csv[7].contains(",RENT [name],"), "{}", csv[7]);

    let md = &b.report_md;
    assert!(
        md.contains("| Checking A | Checking | Example Bank | 4 | $4,123.45 |"),
        "{md}"
    );
    assert!(
        md.contains("| Card A | Credit card | Example Card Co | 3 | -$1,061.03 |"),
        "{md}"
    );
    assert!(!md.contains("Savings A"), "unselected accounts stay out");
    assert!(md.contains("| ↳ Groceries | $54.21 | 2.8% | 1 |"), "{md}");
    assert!(md.contains("| TRADER JOE S | $54.21 | 1 |"), "{md}");
    assert!(
        md.contains("| NETFLIX.COM | monthly | $15.49 | $15.49 | active |"),
        "{md}"
    );
    assert!(md.contains("```csv\ndate,account"), "transactions embedded");

    // The preview lists what changed, most frequent first, with the removed parts marked.
    assert_eq!(b.changed_descriptions, 5);
    let zelle = b
        .examples
        .iter()
        .find(|e| e.result == "Zelle payment to [person]")
        .unwrap();
    assert!(zelle
        .segments
        .iter()
        .any(|s| s.text == "SAM FRIEND" && s.redaction == Some(Redaction::Person)));
    let kinds: Vec<Redaction> = b.redaction_counts.iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&Redaction::Name) && kinds.contains(&Redaction::Location));
}

#[test]
fn options_change_the_output() {
    let opts = ExportOptions {
        include_institutions: false,
        embed_transactions: false,
        ..options()
    };
    let b = build(&input(), &opts);
    assert!(!b.report_md.contains("Example Bank"));
    assert!(!b.report_md.contains("```csv"));
    assert!(b.report_md.contains("accompanying transactions CSV"));
}

#[test]
fn leak_scan_blocks_what_the_sanitizer_cannot_see() {
    // Category names are the user's own words: only listed terms are removed from them,
    // so a card number typed into one must be caught by the scan.
    let mut inp = input();
    inp.overview.by_category[0].name = "Paid with 4111 1111 1111 1111".into();
    let b = build(&inp, &options());
    assert!(b
        .findings
        .iter()
        .any(|f| f.kind == FindingKind::AccountNumber && f.file == "report.md"));
}

#[test]
fn aliases_are_stable_per_type() {
    let inp = input();
    let a = finance_export::account_aliases(&inp.accounts);
    assert_eq!(a[&1], "Checking A");
    assert_eq!(a[&2], "Card A");
    assert_eq!(a[&3], "Savings A");
    assert_eq!(a[&4], "Card B");
}
