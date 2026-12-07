//! The Markdown report and transactions CSV.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use finance_core::{Account, AccountKind, Id, Money, SubscriptionStatus, TransactionRow};

use crate::{
    Cleaned, ExportBundle, ExportInput, ExportOptions, Redaction, RedactionCount, RedactionExample,
    Sanitizer, MAX_EXAMPLES,
};

fn kind_word(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Checking => "Checking",
        AccountKind::Savings => "Savings",
        AccountKind::CreditCard => "Card",
        AccountKind::Loan => "Loan",
        AccountKind::Investment => "Investment",
        AccountKind::Cash => "Cash",
    }
}

fn kind_label(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Checking => "Checking",
        AccountKind::Savings => "Savings",
        AccountKind::CreditCard => "Credit card",
        AccountKind::Loan => "Loan",
        AccountKind::Investment => "Investment",
        AccountKind::Cash => "Cash",
    }
}

fn letters(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, char::from(b'A' + (n % 26) as u8));
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}

/// "Checking A", "Card B" …: lettered per type in the order accounts were created, so
/// the same account keeps its alias from one export to the next.
pub fn account_aliases(accounts: &[Account]) -> HashMap<Id, String> {
    let mut sorted: Vec<&Account> = accounts.iter().collect();
    sorted.sort_by_key(|a| a.id);
    let mut per_kind: HashMap<AccountKind, usize> = HashMap::new();
    sorted
        .into_iter()
        .map(|a| {
            let n = per_kind.entry(a.kind).or_insert(0);
            let alias = format!("{} {}", kind_word(a.kind), letters(*n));
            *n += 1;
            (a.id, alias)
        })
        .collect()
}

/// Plain "-1234.56" for the CSV.
fn plain(m: Money) -> String {
    let c = m.cents();
    let sign = if c < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", c.abs() / 100, c.abs() % 100)
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn row(cells: &[String]) -> String {
    format!("| {} |\n", cells.join(" | "))
}

fn table(out: &mut String, header: &[&str], right: &[usize], rows: &[Vec<String>]) {
    out.push_str(&row(&header
        .iter()
        .map(|h| h.to_string())
        .collect::<Vec<_>>()));
    let rule: Vec<String> = (0..header.len())
        .map(|i| if right.contains(&i) { "---:" } else { "---" }.to_string())
        .collect();
    out.push_str(&row(&rule));
    for r in rows {
        out.push_str(&row(r));
    }
    out.push('\n');
}

pub(crate) fn build(
    input: &ExportInput,
    options: &ExportOptions,
    sanitizer: &Sanitizer,
) -> ExportBundle {
    let aliases = account_aliases(&input.accounts);
    let alias = |id: Id| {
        aliases
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "Other account".into())
    };
    // Transactions name the other side of a transfer by its label (alias or name).
    let mut by_label: HashMap<String, Option<Id>> = HashMap::new();
    for a in &input.accounts {
        let label = a.alias.clone().unwrap_or_else(|| a.name.clone());
        by_label
            .entry(label)
            .and_modify(|v| *v = None)
            .or_insert(Some(a.id));
    }
    let selected: Vec<&Account> = input
        .accounts
        .iter()
        .filter(|a| input.selected_accounts.is_empty() || input.selected_accounts.contains(&a.id))
        .filter(|a| !a.archived || input.transactions.iter().any(|t| t.account_id == a.id))
        .collect();

    // --- Descriptions, once per distinct text.
    let mut cleaned: HashMap<&str, Cleaned> = HashMap::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut counts: BTreeMap<Redaction, usize> = BTreeMap::new();
    for t in &input.transactions {
        let c = cleaned
            .entry(t.raw_description.as_str())
            .or_insert_with(|| sanitizer.clean(&t.raw_description));
        *seen.entry(t.raw_description.as_str()).or_default() += 1;
        let kinds: HashSet<Redaction> = c.redactions().collect();
        for k in kinds {
            *counts.entry(k).or_default() += 1;
        }
    }
    let mut examples: Vec<RedactionExample> = cleaned
        .iter()
        .filter(|(_, c)| c.changed())
        .map(|(raw, c)| RedactionExample {
            segments: c.segments.clone(),
            result: c.text.clone(),
            count: seen[raw],
        })
        .collect();
    examples.sort_by(|a, b| b.count.cmp(&a.count).then(a.result.cmp(&b.result)));
    let changed_descriptions = examples.len();
    examples.truncate(MAX_EXAMPLES);

    let merchant = |t: &TransactionRow| {
        // A cleaned-up merchant name differs from the bank's text.
        if t.description != t.raw_description {
            sanitizer.clean(&t.description).text
        } else {
            String::new()
        }
    };
    let terms = |s: &str| sanitizer.clean_terms_only(s).text;

    // --- Transactions CSV.
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "date",
        "account",
        "amount",
        "type",
        "category",
        "merchant",
        "description",
        "tags",
        "transfer_account",
        "recurring",
    ])
    .expect("in-memory write");
    for t in &input.transactions {
        let category = match (&t.category_group, &t.category_name) {
            (Some(g), Some(n)) => format!("{} / {}", terms(g), terms(n)),
            (None, Some(n)) => terms(n),
            _ => String::new(),
        };
        let transfer = t.transfer_pair_id.map(|_| {
            t.transfer_account_label
                .as_ref()
                .and_then(|l| by_label.get(l).copied().flatten())
                .map_or_else(|| "another account".to_string(), alias)
        });
        let tags: Vec<String> = t.tags.iter().map(|g| terms(&g.name)).collect();
        csv.write_record([
            t.posted_date.to_string(),
            alias(t.account_id),
            plain(t.amount),
            t.kind.as_str().to_string(),
            category,
            merchant(t),
            cleaned[t.raw_description.as_str()].text.clone(),
            tags.join("; "),
            transfer.unwrap_or_default(),
            if t.subscription_id.is_some() {
                "yes"
            } else {
                ""
            }
            .to_string(),
        ])
        .expect("in-memory write");
    }
    let transactions_csv =
        String::from_utf8(csv.into_inner().expect("in-memory flush")).expect("utf-8 in, utf-8 out");

    // --- Report.
    let first_date = input.transactions.iter().map(|t| t.posted_date).min();
    let last_date = input.transactions.iter().map(|t| t.posted_date).max();
    let from = input.from.or(first_date);
    let to = input.to.or(last_date);
    let mut md = String::new();
    let o = &input.overview;
    let _ = writeln!(md, "# Personal finance report (sanitized)\n");
    let _ = writeln!(
        md,
        "Generated {} for AI analysis. Covers {} – {}: {} transactions in {} account{}.\n",
        input.today,
        from.map_or("the start".into(), |d| d.to_string()),
        to.map_or("today".into(), |d| d.to_string()),
        input.transactions.len(),
        selected.len(),
        if selected.len() == 1 { "" } else { "s" }
    );
    md.push_str(
        "How to read this:\n\n\
         - Amounts are exact, in US dollars. In transactions, positive is money into an \
           account and negative is money out.\n\
         - Accounts are labelled by type (\"Card A\"). Personal names, account and card \
           numbers, locations, store and reference numbers, and the names of people paid \
           have been removed from descriptions; [person], [name] and [account] mark where.\n\
         - \"Spending\" is purchases, fees, interest and other money out, less refunds. \
           Transfers between these accounts (including card payments) are left out of income \
           and spending so nothing is counted twice.\n\n",
    );

    let _ = writeln!(md, "## Summary\n");
    let savings = if o.income.cents() > 0 {
        format!("{}%", (o.net.cents() * 100) / o.income.cents())
    } else {
        "—".into()
    };
    table(
        &mut md,
        &["", "Amount"],
        &[1],
        &[
            vec!["Income".into(), o.income.to_string()],
            vec!["Spending".into(), o.spending.to_string()],
            vec!["Net cash flow".into(), o.net.to_string()],
            vec!["Kept (net ÷ income)".into(), savings],
        ],
    );

    let _ = writeln!(md, "## Accounts\n");
    let per_account: HashMap<Id, usize> =
        input.transactions.iter().fold(HashMap::new(), |mut m, t| {
            *m.entry(t.account_id).or_default() += 1;
            m
        });
    let mut account_rows: Vec<(String, Vec<String>)> = selected
        .iter()
        .map(|a| {
            let mut r = vec![alias(a.id), kind_label(a.kind).into()];
            if options.include_institutions {
                r.push(
                    a.institution_name
                        .as_deref()
                        .map(|i| cell(&terms(i)))
                        .unwrap_or_default(),
                );
            }
            r.push(per_account.get(&a.id).copied().unwrap_or(0).to_string());
            r.push(a.current_balance.to_string());
            (alias(a.id), r)
        })
        .collect();
    account_rows.sort_by(|a, b| a.0.cmp(&b.0));
    let mut header = vec!["Account", "Type"];
    if options.include_institutions {
        header.push("Institution");
    }
    header.extend(["Transactions", "Balance today"]);
    let n = header.len();
    table(
        &mut md,
        &header,
        &[n - 2, n - 1],
        &account_rows.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
    );
    md.push_str(
        "Balances are from the imported history. For cards and loans, a negative balance is \
         the amount owed.\n\n",
    );

    if !o.monthly.is_empty() {
        let _ = writeln!(md, "## Monthly cash flow\n");
        let rows: Vec<Vec<String>> = o
            .monthly
            .iter()
            .map(|m| {
                vec![
                    m.month.clone(),
                    m.income.to_string(),
                    m.spending.to_string(),
                    (m.income - m.spending).to_string(),
                ]
            })
            .collect();
        table(
            &mut md,
            &["Month", "Income", "Spending", "Net"],
            &[1, 2, 3],
            &rows,
        );
    }

    if !o.by_category.is_empty() {
        let _ = writeln!(md, "## Spending by category\n");
        let share = |m: Money| {
            if o.spending.cents() > 0 {
                format!(
                    "{:.1}%",
                    m.cents() as f64 * 100.0 / o.spending.cents() as f64
                )
            } else {
                "—".into()
            }
        };
        let mut rows = Vec::new();
        for c in &o.by_category {
            rows.push(vec![
                cell(&terms(&c.name)),
                c.total.to_string(),
                share(c.total),
                c.count.to_string(),
            ]);
            for ch in &c.children {
                rows.push(vec![
                    format!("↳ {}", cell(&terms(&ch.name))),
                    ch.total.to_string(),
                    share(ch.total),
                    ch.count.to_string(),
                ]);
            }
        }
        table(
            &mut md,
            &["Category", "Spent", "Share", "Transactions"],
            &[1, 2, 3],
            &rows,
        );
    }

    if !o.top_merchants.is_empty() {
        let _ = writeln!(md, "## Top merchants\n");
        let rows: Vec<Vec<String>> = o
            .top_merchants
            .iter()
            .map(|m| {
                vec![
                    cell(&sanitizer.clean(&m.name).text),
                    m.total.to_string(),
                    m.count.to_string(),
                ]
            })
            .collect();
        table(
            &mut md,
            &["Merchant", "Spent", "Transactions"],
            &[1, 2],
            &rows,
        );
    }

    let in_export: HashSet<Id> = input
        .transactions
        .iter()
        .filter_map(|t| t.subscription_id)
        .collect();
    let subs: Vec<_> = input
        .subscriptions
        .iter()
        .filter(|s| !s.dismissed && in_export.contains(&s.id))
        .collect();
    if !subs.is_empty() {
        let _ = writeln!(md, "## Recurring charges\n");
        let rows: Vec<Vec<String>> = subs
            .iter()
            .map(|s| {
                let status = match s.stats.status {
                    SubscriptionStatus::Active => "active",
                    SubscriptionStatus::Late => "late (expected charge missing)",
                    SubscriptionStatus::Ended => "ended",
                };
                let mut amount = s.stats.amount.to_string();
                if let Some(c) = s.stats.price_changes.last() {
                    let dir = if c.to > c.from { "up" } else { "down" };
                    let _ = write!(amount, " ({dir} from {} on {})", c.from, c.date);
                }
                vec![
                    cell(&sanitizer.clean(&s.merchant).text),
                    s.cadence.as_str().into(),
                    amount,
                    s.stats.monthly_cost.to_string(),
                    status.into(),
                    s.stats.first_date.to_string(),
                    s.stats.last_date.to_string(),
                ]
            })
            .collect();
        table(
            &mut md,
            &[
                "Merchant",
                "How often",
                "Amount",
                "Per month",
                "Status",
                "Since",
                "Last charge",
            ],
            &[2, 3],
            &rows,
        );
        let monthly: Money = subs
            .iter()
            .filter(|s| s.stats.status != SubscriptionStatus::Ended)
            .map(|s| s.stats.monthly_cost)
            .sum();
        let _ = writeln!(md, "Active recurring charges total {monthly} a month.\n");
    }

    let loans: Vec<_> = input
        .loans
        .iter()
        .filter(|l| {
            input.selected_accounts.is_empty()
                || input.selected_accounts.contains(&l.loan.account_id)
        })
        .collect();
    if !loans.is_empty() {
        let _ = writeln!(md, "## Loans\n");
        let rows: Vec<Vec<String>> = loans
            .iter()
            .map(|l| {
                let p = &l.progress;
                let terms_ = &l.loan.terms;
                vec![
                    alias(l.loan.account_id),
                    terms_.principal.to_string(),
                    format!("{}%", terms_.annual_rate),
                    format!("{} months", terms_.term_months),
                    p.total_payment.to_string(),
                    p.balance.to_string(),
                    p.payoff
                        .as_ref()
                        .map_or("—".into(), |x| x.payoff_date.to_string()),
                    p.interest_paid_this_year.to_string(),
                    p.interest_paid.to_string(),
                ]
            })
            .collect();
        table(
            &mut md,
            &[
                "Loan",
                "Borrowed",
                "APR",
                "Term",
                "Monthly payment",
                "Balance",
                "Payoff",
                "Interest this year",
                "Interest so far",
            ],
            &[1, 4, 5, 7, 8],
            &rows,
        );
        md.push_str("Loan balances and interest are estimated from the loan terms and the payments found.\n\n");
    }

    let _ = writeln!(md, "## Transactions\n");
    md.push_str(
        "Columns: date, account, amount, type (purchase, deposit, withdrawal, transfer, payment, \
         interest, fee, refund, other), category (\"Group / Category\"), merchant (cleaned name, \
         when known), description (the bank's text, sanitized), tags, transfer_account (the \
         other account in a transfer between these accounts), recurring (part of a detected \
         subscription or bill).\n\n",
    );
    if options.embed_transactions {
        md.push_str("```csv\n");
        md.push_str(&transactions_csv);
        md.push_str("```\n");
    } else {
        md.push_str("They are in the accompanying transactions CSV file.\n");
    }

    ExportBundle {
        report_md: md,
        transactions_csv,
        transaction_count: input.transactions.len(),
        account_count: selected.len(),
        first_date,
        last_date,
        redaction_counts: counts
            .into_iter()
            .map(|(kind, transactions)| RedactionCount { kind, transactions })
            .collect(),
        examples,
        changed_descriptions,
        findings: Vec::new(),
    }
}
