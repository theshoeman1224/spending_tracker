//! Writes the synthetic PDF statements in /fixtures used by the importer tests.
//!
//!     cargo run -p finance-importers --example make_fake_pdfs
//!
//! Every name, institution, amount and number in them is made up. The three layouts
//! cover the common statement families: a card statement with signed amounts under
//! one column, a checking statement split into deposit / withdrawal sections, and a
//! checking statement with separate credit / debit columns and a running balance.

use std::path::PathBuf;

use pdf_extract::{Dictionary, Document, Object, Stream};

const PAGE_W: f64 = 612.0;
const PAGE_H: f64 = 792.0;

/// Helvetica advance widths (1/1000 em) for the characters right-aligned text uses;
/// anything else counts as an average letter.
fn char_width(c: char) -> f64 {
    match c {
        '0'..='9' | '$' => 556.0,
        '.' | ',' | ' ' => 278.0,
        '-' | '(' | ')' => 333.0,
        'i' | 'l' | 'I' | 'j' => 222.0,
        'r' | 't' | 'f' => 300.0,
        'm' | 'w' | 'M' | 'W' => 833.0,
        _ => 556.0,
    }
}

fn text_width(text: &str, size: f64) -> f64 {
    text.chars().map(char_width).sum::<f64>() * size / 1000.0
}

#[derive(Default)]
struct Page {
    ops: String,
    /// Next baseline, from the top.
    y: f64,
}

impl Page {
    fn new() -> Self {
        Page {
            ops: String::new(),
            y: 60.0,
        }
    }

    fn put(&mut self, x: f64, y: f64, size: f64, bold: bool, text: &str) {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let font = if bold { "F2" } else { "F1" };
        self.ops.push_str(&format!(
            "BT /{font} {size} Tf 1 0 0 1 {x:.2} {:.2} Tm ({escaped}) Tj ET\n",
            PAGE_H - y
        ));
    }

    /// Cells on the current line: (x, text); a negative x right-aligns at -x.
    fn line(&mut self, size: f64, bold: bool, cells: &[(f64, &str)]) {
        for (x, text) in cells {
            let x = if *x < 0.0 {
                -x - text_width(text, size)
            } else {
                *x
            };
            self.put(x, self.y, size, bold, text);
        }
        self.y += size * 1.35;
    }

    fn gap(&mut self, points: f64) {
        self.y += points;
    }
}

fn money(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.abs();
    let whole = (c / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{sign}{grouped}.{:02}", c % 100)
}

fn dollars(cents: i64) -> String {
    let m = money(cents);
    match m.strip_prefix('-') {
        Some(rest) => format!("-${rest}"),
        None => format!("${m}"),
    }
}

fn save(name: &str, pages: Vec<Page>) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = |base: &str| {
        let mut f = Dictionary::new();
        f.set("Type", Object::Name(b"Font".to_vec()));
        f.set("Subtype", Object::Name(b"Type1".to_vec()));
        f.set("BaseFont", Object::Name(base.as_bytes().to_vec()));
        f.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        f
    };
    let f1 = doc.add_object(font("Helvetica"));
    let f2 = doc.add_object(font("Helvetica-Bold"));
    let mut fonts = Dictionary::new();
    fonts.set("F1", Object::Reference(f1));
    fonts.set("F2", Object::Reference(f2));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(fonts));
    let resources_id = doc.add_object(resources);

    let mut kids = Vec::new();
    let count = pages.len();
    for (i, mut page) in pages.into_iter().enumerate() {
        page.line(
            7.0,
            false,
            &[
                (40.0, "SYNTHETIC TEST STATEMENT - NOT A REAL ACCOUNT"),
                (-572.0, &format!("Page {} of {count}", i + 1)),
            ],
        );
        let content = doc.add_object(Stream::new(Dictionary::new(), page.ops.into_bytes()));
        let mut p = Dictionary::new();
        p.set("Type", Object::Name(b"Page".to_vec()));
        p.set("Parent", Object::Reference(pages_id));
        p.set("Contents", Object::Reference(content));
        p.set("Resources", Object::Reference(resources_id));
        p.set(
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(PAGE_W as i64),
                Object::Integer(PAGE_H as i64),
            ]),
        );
        kids.push(Object::Reference(doc.add_object(p)));
    }
    let mut tree = Dictionary::new();
    tree.set("Type", Object::Name(b"Pages".to_vec()));
    tree.set("Count", Object::Integer(count as i64));
    tree.set("Kids", Object::Array(kids));
    doc.objects.insert(pages_id, Object::Dictionary(tree));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("serialize PDF");
    std::fs::write(&path, bytes).expect("write fixture");
    println!("wrote {}", path.display());
}

/// Card statement: one signed "$ Amount" column, sections for payments / purchases /
/// interest, a December → January period, a wrapped description, two pages.
fn card_statement() {
    let previous = 125_000;
    let payments: &[(&str, &str, i64)] = &[("01/02", "Payment Thank You - Web", -125_000)];
    let purchases_p1: &[(&str, &str, i64)] = &[
        ("12/16", "NETFLIX.COM NETFLIX.COM CA", 1549),
        ("12/18", "SHELL OIL 57444 SPRINGFIELD IL", 4120),
        ("12/20", "AMAZON MKTPL*ZX81Q", 6318),
        ("12/24", "TRADER JOE'S #552 SPRINGFIELD IL", 8735),
        ("12/28", "SPOTIFY USA", 1199),
    ];
    let purchases_p2: &[(&str, &str, i64)] = &[
        ("01/03", "UBER *TRIP HELP.UBER.COM CA", 2340),
        ("01/05", "RETURN: AMAZON MKTPL*ZX81Q", -1800),
        ("01/09", "STARBUCKS STORE 00812", 645),
        ("01/12", "COMCAST CABLE COMM", 8999),
    ];
    let interest: &[(&str, &str, i64)] = &[("01/15", "PURCHASE INTEREST CHARGE", 1211)];

    let sum = |rows: &[(&str, &str, i64)]| rows.iter().map(|r| r.2).sum::<i64>();
    let credits = sum(payments)
        + purchases_p2
            .iter()
            .filter(|r| r.2 < 0)
            .map(|r| r.2)
            .sum::<i64>();
    let purchases = sum(purchases_p1)
        + purchases_p2
            .iter()
            .filter(|r| r.2 > 0)
            .map(|r| r.2)
            .sum::<i64>();
    let interest_total = sum(interest);
    let new_balance = previous + credits + purchases + interest_total;

    let amt = -540.0; // right edge of the amount column
    let mut p1 = Page::new();
    p1.line(14.0, true, &[(40.0, "Example Card Services")]);
    p1.line(
        9.0,
        false,
        &[(
            40.0,
            "Sample Rewards Visa  |  Account Number: XXXX XXXX XXXX 0000",
        )],
    );
    p1.gap(8.0);
    p1.line(
        9.0,
        true,
        &[(40.0, "ACCOUNT SUMMARY"), (330.0, "PAYMENT INFORMATION")],
    );
    p1.line(
        9.0,
        false,
        &[(40.0, "Opening/Closing Date 12/16/25 - 01/15/26")],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Previous Balance"),
            (-280.0, &dollars(previous)),
            (330.0, "New Balance"),
            (amt, &dollars(new_balance)),
        ],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Payment, Credits"),
            (-280.0, &dollars(credits)),
            (330.0, "Payment Due Date"),
            (amt, "02/10/26"),
        ],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Purchases"),
            (-280.0, &format!("+{}", dollars(purchases))),
            (330.0, "Minimum Payment Due"),
            (amt, "$40.00"),
        ],
    );
    p1.line(9.0, false, &[(40.0, "Fees Charged"), (-280.0, "+$0.00")]);
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Interest Charged"),
            (-280.0, &format!("+{}", dollars(interest_total))),
        ],
    );
    p1.line(
        9.0,
        true,
        &[(40.0, "New Balance"), (-280.0, &dollars(new_balance))],
    );
    p1.line(
        9.0,
        false,
        &[(40.0, "Credit Access Line"), (-280.0, "$8,000")],
    );
    p1.gap(10.0);
    p1.line(11.0, true, &[(40.0, "ACCOUNT ACTIVITY")]);
    let header = [
        (40.0, "Date of"),
        (110.0, "Merchant Name or Transaction Description"),
        (amt, "$ Amount"),
    ];
    p1.line(8.0, true, &header);
    p1.line(8.0, true, &[(40.0, "Transaction")]);
    p1.line(9.0, true, &[(40.0, "PAYMENTS AND OTHER CREDITS")]);
    for (d, desc, c) in payments {
        p1.line(9.0, false, &[(40.0, d), (110.0, desc), (amt, &money(*c))]);
    }
    p1.line(9.0, true, &[(40.0, "PURCHASE")]);
    for (d, desc, c) in purchases_p1 {
        p1.line(9.0, false, &[(40.0, d), (110.0, desc), (amt, &money(*c))]);
        if desc.starts_with("AMAZON") {
            p1.line(9.0, false, &[(110.0, "AMZN.COM/BILL WA")]);
        }
    }
    p1.gap(30.0);
    p1.line(8.0, false, &[(40.0, "Late Payment Warning: If we do not receive your minimum payment by the date listed above,")]);
    p1.line(
        8.0,
        false,
        &[(40.0, "you may have to pay a late fee of up to $41.00.")],
    );

    let mut p2 = Page::new();
    p2.line(11.0, true, &[(40.0, "ACCOUNT ACTIVITY (CONTINUED)")]);
    p2.line(8.0, true, &header);
    p2.line(8.0, true, &[(40.0, "Transaction")]);
    for (d, desc, c) in purchases_p2 {
        p2.line(9.0, false, &[(40.0, d), (110.0, desc), (amt, &money(*c))]);
    }
    p2.line(9.0, true, &[(40.0, "FEES CHARGED")]);
    p2.line(
        9.0,
        false,
        &[(40.0, "TOTAL FEES FOR THIS PERIOD"), (amt, "$0.00")],
    );
    p2.line(9.0, true, &[(40.0, "INTEREST CHARGED")]);
    for (d, desc, c) in interest {
        p2.line(9.0, false, &[(40.0, d), (110.0, desc), (amt, &money(*c))]);
    }
    p2.line(
        9.0,
        false,
        &[
            (40.0, "TOTAL INTEREST FOR THIS PERIOD"),
            (amt, &dollars(interest_total)),
        ],
    );
    p2.gap(10.0);
    p2.line(9.0, true, &[(40.0, "2026 Totals Year-to-Date")]);
    p2.line(
        9.0,
        false,
        &[(40.0, "Total fees charged in 2026"), (-280.0, "$0.00")],
    );
    p2.line(
        9.0,
        false,
        &[
            (40.0, "Total interest charged in 2026"),
            (-280.0, &dollars(interest_total)),
        ],
    );
    p2.gap(10.0);
    p2.line(11.0, true, &[(40.0, "INTEREST CHARGES")]);
    p2.line(
        8.0,
        true,
        &[
            (40.0, "Balance Type"),
            (200.0, "Annual Percentage Rate (APR)"),
            (-460.0, "Balance Subject To"),
            (amt, "Interest Charges"),
        ],
    );
    p2.line(
        9.0,
        false,
        &[
            (40.0, "Purchases"),
            (200.0, "21.49%(v)(d)"),
            (-460.0, "$676.70"),
            (amt, &dollars(interest_total)),
        ],
    );
    p2.line(
        9.0,
        false,
        &[
            (40.0, "Cash Advances"),
            (200.0, "29.99%(v)(d)"),
            (-460.0, "$0.00"),
            (amt, "$0.00"),
        ],
    );

    save("card_statement.fake.pdf", vec![p1, p2]);
}

/// Checking statement in deposit / withdrawal / checks / fee sections, amounts signed,
/// a section continued onto page 2, and a daily balance table to ignore.
fn checking_sections() {
    let opening = 250_000;
    let deposits: &[(&str, &str, i64)] = &[
        ("10/01/26", "ACME CORP DES:PAYROLL PPD", 200_000),
        ("10/15/26", "ACME CORP DES:PAYROLL PPD", 200_000),
        (
            "10/20/26",
            "Zelle payment from SAMPLE FRIEND Conf# a1b2c3",
            10_000,
        ),
    ];
    let withdrawals_p1: &[(&str, &str, i64)] = &[
        (
            "10/02/26",
            "CHECKCARD 1001 TRADER JOE'S #552 SPRINGFIELD IL",
            -5499,
        ),
        ("10/05/26", "EXAMPLE AUTO FIN DES:AUTO PMT", -47_178),
        (
            "10/08/26",
            "Online Banking payment to CRD 0000 Confirmation# 12345",
            -80_000,
        ),
        (
            "10/14/26",
            "ATM WITHDRWL 10/14 MAIN ST SPRINGFIELD IL",
            -6000,
        ),
        ("10/22/26", "CITY WATER DES:UTIL PMT", -3812),
    ];
    let withdrawals_p2: &[(&str, &str, i64)] = &[
        ("10/25/26", "EXAMPLE POWER CO DES:BILL PAY", -9240),
        ("10/28/26", "CHECKCARD 1027 SHELL OIL 57444", -4410),
    ];
    let checks: &[(&str, &str, i64)] =
        &[("10/12/26", "1042", -15_000), ("10/19/26", "1043", -7500)];
    let fees: &[(&str, &str, i64)] = &[("10/31/26", "Monthly Maintenance Fee", -1200)];
    let sum = |rows: &[(&str, &str, i64)]| rows.iter().map(|r| r.2).sum::<i64>();
    let dep = sum(deposits);
    let wd = sum(withdrawals_p1) + sum(withdrawals_p2);
    let ck = sum(checks);
    let fee = sum(fees);
    let closing = opening + dep + wd + ck + fee;

    let amt = -560.0;
    let mut p1 = Page::new();
    p1.line(14.0, true, &[(40.0, "Example National Bank")]);
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Your Adv Plus Banking"),
            (360.0, "for October 1, 2026 to October 31, 2026"),
        ],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "SAMPLE ACCOUNT HOLDER"),
            (360.0, "Account number: 0000 0000 0000"),
        ],
    );
    p1.gap(8.0);
    p1.line(11.0, true, &[(40.0, "Account summary")]);
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Beginning balance on October 1, 2026"),
            (-330.0, &dollars(opening)),
        ],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Deposits and other additions"),
            (-330.0, &money(dep)),
        ],
    );
    p1.line(
        9.0,
        false,
        &[
            (40.0, "Withdrawals and other subtractions"),
            (-330.0, &money(wd)),
        ],
    );
    p1.line(9.0, false, &[(40.0, "Checks"), (-330.0, &money(ck))]);
    p1.line(9.0, false, &[(40.0, "Service fees"), (-330.0, &money(fee))]);
    p1.line(
        9.0,
        true,
        &[
            (40.0, "Ending balance on October 31, 2026"),
            (-330.0, &dollars(closing)),
        ],
    );
    p1.gap(10.0);
    p1.line(11.0, true, &[(40.0, "Deposits and other additions")]);
    p1.line(
        8.0,
        true,
        &[(40.0, "Date"), (100.0, "Description"), (amt, "Amount")],
    );
    for (d, desc, c) in deposits {
        p1.line(9.0, false, &[(40.0, d), (100.0, desc), (amt, &money(*c))]);
    }
    p1.line(
        9.0,
        true,
        &[
            (40.0, "Total deposits and other additions"),
            (amt, &dollars(dep)),
        ],
    );
    p1.gap(10.0);
    p1.line(11.0, true, &[(40.0, "Withdrawals and other subtractions")]);
    p1.line(
        8.0,
        true,
        &[(40.0, "Date"), (100.0, "Description"), (amt, "Amount")],
    );
    for (d, desc, c) in withdrawals_p1 {
        p1.line(9.0, false, &[(40.0, d), (100.0, desc), (amt, &money(*c))]);
    }

    let mut p2 = Page::new();
    p2.line(
        11.0,
        true,
        &[(40.0, "Withdrawals and other subtractions - continued")],
    );
    p2.line(
        8.0,
        true,
        &[(40.0, "Date"), (100.0, "Description"), (amt, "Amount")],
    );
    for (d, desc, c) in withdrawals_p2 {
        p2.line(9.0, false, &[(40.0, d), (100.0, desc), (amt, &money(*c))]);
    }
    p2.line(
        9.0,
        true,
        &[
            (40.0, "Total withdrawals and other subtractions"),
            (amt, &dollars(wd)),
        ],
    );
    p2.gap(10.0);
    p2.line(11.0, true, &[(40.0, "Checks")]);
    p2.line(
        8.0,
        true,
        &[(40.0, "Date"), (100.0, "Check #"), (amt, "Amount")],
    );
    for (d, desc, c) in checks {
        p2.line(9.0, false, &[(40.0, d), (100.0, desc), (amt, &money(*c))]);
    }
    p2.line(9.0, true, &[(40.0, "Total checks"), (amt, &dollars(ck))]);
    p2.gap(10.0);
    p2.line(11.0, true, &[(40.0, "Service fees")]);
    p2.line(
        8.0,
        true,
        &[
            (40.0, "Date"),
            (100.0, "Transaction description"),
            (amt, "Amount"),
        ],
    );
    for (d, desc, c) in fees {
        p2.line(9.0, false, &[(40.0, d), (100.0, desc), (amt, &money(*c))]);
    }
    p2.line(
        9.0,
        true,
        &[(40.0, "Total service fees"), (amt, &dollars(fee))],
    );
    p2.gap(10.0);
    p2.line(11.0, true, &[(40.0, "Daily ledger balances")]);
    p2.line(
        8.0,
        true,
        &[
            (40.0, "Date"),
            (-170.0, "Balance ($)"),
            (200.0, "Date"),
            (-330.0, "Balance ($)"),
            (360.0, "Date"),
            (-490.0, "Balance ($)"),
        ],
    );
    // Running balance after each day with activity, three per line.
    let mut all: Vec<(&str, i64)> = [deposits, withdrawals_p1, withdrawals_p2, checks, fees]
        .iter()
        .flat_map(|rows| rows.iter().map(|r| (r.0, r.2)))
        .collect();
    all.sort_by_key(|r| r.0);
    let mut balance = opening;
    let mut daily: Vec<(String, i64)> = Vec::new();
    for (d, c) in all {
        balance += c;
        let short = d[..5].to_string();
        match daily.last_mut() {
            Some(last) if last.0 == short => last.1 = balance,
            _ => daily.push((short, balance)),
        }
    }
    for chunk in daily.chunks(3) {
        let texts: Vec<(String, String)> =
            chunk.iter().map(|(d, b)| (d.clone(), money(*b))).collect();
        let mut cells: Vec<(f64, &str)> = Vec::new();
        for (i, (d, b)) in texts.iter().enumerate() {
            let x = 40.0 + 160.0 * i as f64;
            cells.push((x, d));
            cells.push((-(x + 130.0), b));
        }
        p2.line(9.0, false, &cells);
    }
    save("checking_sections.fake.pdf", vec![p1, p2]);
}

/// Checking statement with Deposits/Credits and Withdrawals/Debits columns, a check
/// number column, an end-of-day balance column and wrapped descriptions.
fn checking_columns() {
    let opening = 200_000;
    // (date, check no, description lines, credit, debit)
    let rows: &[(&str, &str, &[&str], i64, i64)] = &[
        (
            "11/02",
            "",
            &["Online Transfer From Savings Ref #IB0Q2"],
            50_000,
            0,
        ),
        (
            "11/03",
            "",
            &[
                "Purchase authorized on 11/01 Coffee Corner",
                "Springfield IL S000000000 Card 0000",
            ],
            0,
            450,
        ),
        ("11/03", "1201", &["Check"], 0, 12_000),
        (
            "11/06",
            "",
            &["Rent Payment Sample Landlord LLC"],
            0,
            120_000,
        ),
        ("11/14", "", &["Payroll Acme Corp Direct Dep"], 185_000, 0),
        (
            "11/20",
            "",
            &[
                "Purchase authorized on 11/19 Grocery Mart",
                "Springfield IL S000000000 Card 0000",
            ],
            0,
            7623,
        ),
        ("11/30", "", &["Interest Payment"], 42, 0),
    ];
    let credits: i64 = rows.iter().map(|r| r.3).sum();
    let debits: i64 = rows.iter().map(|r| r.4).sum();
    let closing = opening + credits - debits;

    let (cr, db, bal) = (-400.0, -480.0, -572.0);
    let mut p = Page::new();
    p.line(14.0, true, &[(40.0, "Example Credit Union")]);
    p.line(
        9.0,
        false,
        &[
            (40.0, "Everyday Checking"),
            (360.0, "Statement Period: 11/01/2026 - 11/30/2026"),
        ],
    );
    p.gap(6.0);
    p.line(
        9.0,
        false,
        &[
            (40.0, "Beginning balance on 11/1"),
            (-300.0, &dollars(opening)),
        ],
    );
    p.line(
        9.0,
        false,
        &[(40.0, "Deposits/Additions"), (-300.0, &money(credits))],
    );
    p.line(
        9.0,
        false,
        &[
            (40.0, "Withdrawals/Subtractions"),
            (-300.0, &format!("- {}", money(debits))),
        ],
    );
    p.line(
        9.0,
        true,
        &[
            (40.0, "Ending balance on 11/30"),
            (-300.0, &dollars(closing)),
        ],
    );
    p.gap(10.0);
    p.line(11.0, true, &[(40.0, "Transaction history")]);
    p.line(
        8.0,
        true,
        &[
            (80.0, "Check"),
            (cr, "Deposits/"),
            (db, "Withdrawals/"),
            (bal, "Ending daily"),
        ],
    );
    p.line(
        8.0,
        true,
        &[
            (40.0, "Date"),
            (80.0, "Number"),
            (130.0, "Description"),
            (cr, "Credits"),
            (db, "Debits"),
            (bal, "balance"),
        ],
    );
    let mut balance = opening;
    for (i, (d, num, desc, c, dbt)) in rows.iter().enumerate() {
        balance += c - dbt;
        let last_of_day = rows.get(i + 1).is_none_or(|n| n.0 != *d);
        let mut cells: Vec<(f64, String)> =
            vec![(40.0, d.to_string()), (130.0, desc[0].to_string())];
        if !num.is_empty() {
            cells.push((80.0, num.to_string()));
        }
        if *c > 0 {
            cells.push((cr, money(*c)));
        }
        if *dbt > 0 {
            cells.push((db, money(*dbt)));
        }
        if last_of_day {
            cells.push((bal, money(balance)));
        }
        let refs: Vec<(f64, &str)> = cells.iter().map(|(x, t)| (*x, t.as_str())).collect();
        p.line(9.0, false, &refs);
        for more in &desc[1..] {
            p.line(9.0, false, &[(130.0, more)]);
        }
    }
    p.line(
        9.0,
        true,
        &[(40.0, "Ending balance on 11/30"), (bal, &money(closing))],
    );
    p.line(
        9.0,
        true,
        &[
            (40.0, "Totals"),
            (cr, &dollars(credits)),
            (db, &dollars(debits)),
        ],
    );
    p.gap(20.0);
    p.line(8.0, false, &[(40.0, "The Ending Daily Balance does not reflect any pending withdrawals or holds on deposited funds.")]);
    save("checking_columns.fake.pdf", vec![p]);
}

fn main() {
    card_statement();
    checking_sections();
    checking_columns();
}
