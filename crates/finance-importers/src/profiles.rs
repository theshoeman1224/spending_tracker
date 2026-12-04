//! Built-in bank layouts, matching a file to a profile, and guessing a mapping for
//! files no profile knows.

use std::sync::LazyLock;

use finance_core::{AccountKind, AmountSpec, ColumnMapping, ImportProfile, Money};
use serde::Deserialize;

use crate::detect::{looks_like_money, parse_date_any};

#[derive(Deserialize)]
struct ProfileFile {
    profile: Vec<ImportProfile>,
}

static BUILTIN: LazyLock<Vec<ImportProfile>> = LazyLock::new(|| {
    toml::from_str::<ProfileFile>(include_str!("../profiles/us_banks.toml"))
        .expect("profiles/us_banks.toml is valid")
        .profile
});

pub fn builtin_profiles() -> &'static [ImportProfile] {
    &BUILTIN
}

pub(crate) fn norm(header: &str) -> String {
    header.trim().to_lowercase()
}

pub(crate) fn find_column(headers: &[String], name: &str) -> Option<usize> {
    let want = norm(name);
    headers.iter().position(|h| norm(h) == want)
}

/// The most specific profile whose signature is fully present. User profiles beat
/// built-ins with an equally long signature.
pub fn match_profile<'a>(
    headers: &[String],
    user: &'a [ImportProfile],
) -> Option<&'a ImportProfile> {
    user.iter()
        .chain(builtin_profiles())
        .filter(|p| {
            !p.signature.is_empty()
                && p.signature
                    .iter()
                    .all(|s| find_column(headers, s).is_some())
        })
        .max_by_key(|p| (p.signature.len(), p.is_user()))
}

const DATE_NAMES: &[&str] = &[
    "transaction date",
    "trans. date",
    "trans date",
    "date",
    "posting date",
    "posted date",
    "post date",
    "booking date",
    "value date",
];
const DESCRIPTION_NAMES: &[&str] = &[
    "description",
    "transaction description",
    "payee",
    "merchant",
    "name",
    "memo",
    "narrative",
];
const AMOUNT_NAMES: &[&str] = &[
    "amount",
    "amount (usd)",
    "transaction amount",
    "amt",
    "value",
    "net amount",
];
const DEBIT_NAMES: &[&str] = &[
    "debit",
    "debits",
    "withdrawal",
    "withdrawals",
    "withdrawal amount",
    "money out",
    "charges",
    "debit amount",
    "outflow",
];
const CREDIT_NAMES: &[&str] = &[
    "credit",
    "credits",
    "deposit",
    "deposits",
    "deposit amount",
    "money in",
    "payments",
    "credit amount",
    "inflow",
];
const ID_NAMES: &[&str] = &[
    "reference",
    "reference number",
    "reference no.",
    "transaction id",
    "fitid",
];
const CATEGORY_NAMES: &[&str] = &["category", "transaction category"];

fn by_name(headers: &[String], names: &[&str]) -> Option<usize> {
    names
        .iter()
        .find_map(|n| headers.iter().position(|h| norm(h) == *n))
}

/// Fraction of non-empty cells in column `col` satisfying `pred`.
fn column_score(rows: &[Vec<String>], col: usize, pred: impl Fn(&str) -> bool) -> f64 {
    let cells: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.get(col).map(String::as_str))
        .filter(|c| !c.is_empty())
        .collect();
    if cells.is_empty() {
        return 0.0;
    }
    cells.iter().filter(|c| pred(c)).count() as f64 / cells.len() as f64
}

/// Best-effort mapping from header names and the data itself. The UI shows the result
/// for the user to confirm, so a wrong guess costs a click rather than bad data.
pub fn guess_mapping(
    headers: &[String],
    rows: &[Vec<String>],
    account: AccountKind,
) -> Option<ColumnMapping> {
    let sample = &rows[..rows.len().min(200)];
    let width = headers.len();
    let is_date = |c: &str| parse_date_any(c).is_some();
    let is_money = |c: &str| looks_like_money(c) && parse_date_any(c).is_none();

    // Exact known name, then any header mentioning a date, then the data itself. Footer
    // rows ("TOTAL") lower the data score, hence the 60% bar.
    let date = by_name(headers, DATE_NAMES)
        .or_else(|| {
            (0..width).find(|&c| {
                let h = norm(&headers[c]);
                (h.contains("date") || h.starts_with("posted"))
                    && column_score(sample, c, is_date) >= 0.6
            })
        })
        .or_else(|| (0..width).find(|&c| column_score(sample, c, is_date) >= 0.6))?;

    let amount = match by_name(headers, AMOUNT_NAMES) {
        Some(col) => Some(AmountSpec::Single {
            column: headers[col].clone(),
            negate: false,
        }),
        None => match (
            by_name(headers, DEBIT_NAMES),
            by_name(headers, CREDIT_NAMES),
        ) {
            (Some(d), Some(c)) => Some(AmountSpec::DebitCredit {
                debit: headers[d].clone(),
                credit: headers[c].clone(),
            }),
            _ => (0..width)
                .filter(|&c| c != date)
                .find(|&c| column_score(sample, c, is_money) >= 0.6)
                .map(|col| AmountSpec::Single {
                    column: headers[col].clone(),
                    negate: false,
                }),
        },
    }?;

    let used: Vec<usize> = std::iter::once(date)
        .chain(
            amount
                .columns()
                .iter()
                .filter_map(|n| find_column(headers, n)),
        )
        .collect();
    let description = by_name(headers, DESCRIPTION_NAMES)
        .filter(|c| !used.contains(c))
        .or_else(|| {
            // Longest average text among columns that aren't dates or amounts.
            (0..width)
                .filter(|c| !used.contains(c))
                .filter(|&c| column_score(sample, c, |v| is_date(v) || is_money(v)) < 0.5)
                .max_by_key(|&c| {
                    sample
                        .iter()
                        .map(|r| r.get(c).map_or(0, String::len))
                        .sum::<usize>()
                })
        })?;

    // Card issuers that export charges as positive numbers: if most amounts on a credit
    // card are positive, they are almost certainly purchases.
    let amount = match amount {
        AmountSpec::Single { column, .. } if account == AccountKind::CreditCard => {
            let col = find_column(headers, &column).expect("column came from headers");
            let values: Vec<Money> = sample
                .iter()
                .filter_map(|r| r.get(col).and_then(|c| Money::parse(c).ok()))
                .filter(|m| *m != Money::ZERO)
                .collect();
            let positives = values.iter().filter(|m| m.is_positive()).count();
            AmountSpec::Single {
                column,
                negate: positives * 2 > values.len(),
            }
        }
        other => other,
    };

    Some(ColumnMapping {
        date: headers[date].clone(),
        description: headers[description].clone(),
        amount,
        external_id: by_name(headers, ID_NAMES).map(|c| headers[c].clone()),
        category: by_name(headers, CATEGORY_NAMES).map(|c| headers[c].clone()),
        date_format: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn builtins_parse_and_have_unique_ids() {
        let ids: std::collections::HashSet<_> = builtin_profiles().iter().map(|p| &p.id).collect();
        assert_eq!(ids.len(), builtin_profiles().len());
        assert!(builtin_profiles().len() >= 10);
        for p in builtin_profiles() {
            // Every mapped column must be part of the signature, so a match guarantees
            // the mapping resolves.
            for c in [&p.mapping.date, &p.mapping.description]
                .into_iter()
                .chain(p.mapping.external_id.iter())
                .chain(p.mapping.category.iter())
            {
                assert!(find_column(&p.signature, c).is_some(), "{}: {c}", p.id);
            }
            for c in p.mapping.amount.columns() {
                assert!(find_column(&p.signature, c).is_some(), "{}: {c}", p.id);
            }
        }
    }

    #[test]
    fn most_specific_match_wins_and_user_beats_builtin() {
        let chase = s(&[
            "Transaction Date",
            "Post Date",
            "Description",
            "Category",
            "Type",
            "Amount",
            "Memo",
        ]);
        assert_eq!(match_profile(&chase, &[]).unwrap().id, "builtin:chase-card");

        let mut mine = builtin_profiles()[0].clone();
        mine.id = "user:1".into();
        assert_eq!(
            match_profile(&chase, std::slice::from_ref(&mine))
                .unwrap()
                .id,
            "user:1"
        );

        assert!(match_profile(&s(&["When", "What", "How much"]), &[]).is_none());
    }

    #[test]
    fn guesses_unknown_layouts() {
        let headers = s(&["Posted", "Payee Name", "Withdrawals", "Deposits", "Ref"]);
        let rows = vec![s(&["11/03/2026", "COFFEE", "4.50", "", "1"])];
        let m = guess_mapping(&headers, &rows, AccountKind::Checking).unwrap();
        assert_eq!(m.date, "Posted");
        assert_eq!(m.description, "Payee Name");
        assert_eq!(
            m.amount,
            AmountSpec::DebitCredit {
                debit: "Withdrawals".into(),
                credit: "Deposits".into()
            }
        );
    }

    #[test]
    fn guesses_headerless_and_card_sign() {
        let headers = s(&["Column 1", "Column 2", "Column 3", "Column 4", "Column 5"]);
        let rows = vec![
            s(&["11/03/2026", "12.50", "*", "", "NETFLIX.COM"]),
            s(&["11/04/2026", "40.00", "*", "", "SHELL OIL 123"]),
            s(&["11/05/2026", "-100.00", "*", "", "PAYMENT THANK YOU"]),
        ];
        let m = guess_mapping(&headers, &rows, AccountKind::CreditCard).unwrap();
        assert_eq!(m.date, "Column 1");
        assert_eq!(m.description, "Column 5");
        assert_eq!(
            m.amount,
            AmountSpec::Single {
                column: "Column 2".into(),
                negate: true
            }
        );

        let m = guess_mapping(&headers, &rows, AccountKind::Checking).unwrap();
        assert_eq!(
            m.amount,
            AmountSpec::Single {
                column: "Column 2".into(),
                negate: false
            }
        );
    }
}
