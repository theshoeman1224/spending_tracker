-- Milestone 4: detected subscriptions and loan terms.

-- A recurring charge found by detection. Rows are matched up again on every re-scan
-- (by shared transactions, else merchant + cadence + similar amount), so a dismissal
-- sticks. The figures shown are computed from the linked transactions.
CREATE TABLE subscriptions (
    id           INTEGER PRIMARY KEY,
    merchant     TEXT NOT NULL,
    cadence      TEXT NOT NULL CHECK (cadence IN
                   ('weekly','biweekly','monthly','quarterly','semiannual','annual')),
    -- Latest charge, positive cents.
    amount_cents INTEGER NOT NULL,
    dismissed    INTEGER NOT NULL DEFAULT 0 CHECK (dismissed IN (0, 1)),
    created_at   TEXT NOT NULL
);

ALTER TABLE transactions ADD COLUMN subscription_id INTEGER
    REFERENCES subscriptions(id) ON DELETE SET NULL;
CREATE INDEX transactions_subscription ON transactions(subscription_id);

-- Terms of a fixed-rate loan, attached to an account of kind 'loan'.
CREATE TABLE loans (
    id                 INTEGER PRIMARY KEY,
    account_id         INTEGER NOT NULL UNIQUE REFERENCES accounts(id) ON DELETE CASCADE,
    principal_cents    INTEGER NOT NULL CHECK (principal_cents > 0),
    -- APR percent as decimal text, e.g. '6.375' (exact; never a float).
    annual_rate        TEXT NOT NULL,
    term_months        INTEGER NOT NULL CHECK (term_months BETWEEN 1 AND 600),
    first_payment_date TEXT NOT NULL,
    -- Monthly principal + interest; NULL = the standard amortized payment.
    payment_cents      INTEGER CHECK (payment_cents IS NULL OR payment_cents > 0),
    escrow_cents       INTEGER NOT NULL DEFAULT 0 CHECK (escrow_cents >= 0),
    -- Payments made from other accounts: descriptions containing this text.
    payment_match      TEXT,
    created_at         TEXT NOT NULL
);
