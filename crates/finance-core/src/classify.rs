//! First-pass transaction kind from the account type, sign and description. User rules
//! (milestone 3) override this; the goal here is a sensible default, not perfection.

use crate::model::{AccountKind, TransactionKind};
use crate::money::Money;

pub fn infer_kind(account: AccountKind, amount: Money, description: &str) -> TransactionKind {
    let d = description.to_ascii_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| d.contains(w));

    if has(&[
        "INTEREST CHARGE",
        "INTEREST CHARGED",
        "PURCHASE INTEREST",
        "FINANCE CHARGE",
    ]) {
        return TransactionKind::Interest;
    }
    if amount.is_positive() && has(&["INTEREST PAID", "INTEREST EARNED", "INTEREST PAYMENT"]) {
        return TransactionKind::Interest;
    }
    if amount.is_negative()
        && has(&[
            "LATE FEE",
            "ANNUAL FEE",
            "SERVICE FEE",
            "OVERDRAFT",
            "FOREIGN TRANSACTION FEE",
            "MONTHLY FEE",
            "ATM FEE",
        ])
    {
        return TransactionKind::Fee;
    }

    match account {
        AccountKind::CreditCard => {
            if amount.is_negative() {
                TransactionKind::Purchase
            } else if has(&[
                "PAYMENT",
                "AUTOPAY",
                "AUTO PAY",
                "THANK YOU",
                // Apple Card: "ACH DEPOSIT INTERNET TRANSFER FROM ACCOUNT ENDING IN …"
                "ACH DEPOSIT",
                "TRANSFER FROM",
            ]) {
                TransactionKind::Payment
            } else {
                TransactionKind::Refund
            }
        }
        AccountKind::Loan => {
            if amount.is_positive() {
                TransactionKind::Payment
            } else {
                TransactionKind::Other
            }
        }
        AccountKind::Checking
        | AccountKind::Savings
        | AccountKind::Cash
        | AccountKind::Investment => {
            if has(&["TRANSFER", "XFER", "ONLINE BANKING TRANSFER"]) {
                TransactionKind::Transfer
            } else if amount.is_negative()
                && has(&[
                    "CARD PAYMENT",
                    "CRCARDPMT",
                    "CREDIT CRD",
                    "AUTOPAY",
                    "EPAY",
                    "PAYMENT TO",
                ])
            {
                TransactionKind::Payment
            } else if amount.is_positive() {
                TransactionKind::Deposit
            } else if has(&["ATM", "WITHDRAWAL", "WITHDRWL", "CHECK #", "CHECK "]) {
                TransactionKind::Withdrawal
            } else {
                TransactionKind::Purchase
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(a: AccountKind, cents: i64, d: &str) -> TransactionKind {
        infer_kind(a, Money::from_cents(cents), d)
    }

    #[test]
    fn credit_cards() {
        use AccountKind::CreditCard as C;
        assert_eq!(k(C, -1299, "NETFLIX.COM"), TransactionKind::Purchase);
        assert_eq!(
            k(C, 50000, "AUTOMATIC PAYMENT - THANK YOU"),
            TransactionKind::Payment
        );
        assert_eq!(k(C, 2500, "AMAZON MKTPL RETURN"), TransactionKind::Refund);
        assert_eq!(
            k(
                C,
                15000,
                "ACH DEPOSIT INTERNET TRANSFER FROM ACCOUNT ENDING IN 0000"
            ),
            TransactionKind::Payment
        );
        assert_eq!(
            k(C, -1834, "PURCHASE INTEREST CHARGE"),
            TransactionKind::Interest
        );
        assert_eq!(k(C, -3900, "LATE FEE"), TransactionKind::Fee);
    }

    #[test]
    fn checking() {
        use AccountKind::Checking as C;
        assert_eq!(k(C, 250000, "ACME CORP PAYROLL"), TransactionKind::Deposit);
        assert_eq!(
            k(C, -50000, "CHASE CREDIT CRD AUTOPAY"),
            TransactionKind::Payment
        );
        assert_eq!(
            k(C, -10000, "ATM WITHDRAWAL 123 MAIN ST"),
            TransactionKind::Withdrawal
        );
        assert_eq!(
            k(C, -100000, "ONLINE TRANSFER TO SAV"),
            TransactionKind::Transfer
        );
        assert_eq!(k(C, -1250, "TRADER JOE'S #123"), TransactionKind::Purchase);
        assert_eq!(k(C, 12, "INTEREST PAYMENT"), TransactionKind::Interest);
    }
}
