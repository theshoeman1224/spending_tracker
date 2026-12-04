-- Core ledger schema. Money is INTEGER cents; dates are ISO-8601 TEXT.
-- Sign convention: positive = into the account, negative = out of it.

CREATE TABLE institutions (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at TEXT NOT NULL
);

CREATE TABLE accounts (
    id                    INTEGER PRIMARY KEY,
    institution_id        INTEGER REFERENCES institutions(id) ON DELETE SET NULL,
    name                  TEXT NOT NULL,
    kind                  TEXT NOT NULL CHECK (kind IN
                            ('checking','savings','credit_card','loan','investment','cash')),
    last4                 TEXT CHECK (last4 IS NULL OR (length(last4) = 4 AND last4 GLOB '[0-9][0-9][0-9][0-9]')),
    alias                 TEXT,
    currency              TEXT NOT NULL DEFAULT 'USD',
    opening_balance_cents INTEGER NOT NULL DEFAULT 0,
    opening_date          TEXT,
    archived              INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at            TEXT NOT NULL
);
CREATE INDEX accounts_institution ON accounts(institution_id);

-- One row per file import or connector sync.
CREATE TABLE import_batches (
    id            INTEGER PRIMARY KEY,
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    source        TEXT NOT NULL CHECK (source IN ('file', 'connector', 'manual')),
    file_name     TEXT,
    file_sha256   TEXT,
    profile       TEXT,
    rows_total    INTEGER NOT NULL DEFAULT 0,
    rows_imported INTEGER NOT NULL DEFAULT 0,
    rows_skipped  INTEGER NOT NULL DEFAULT 0,
    imported_at   TEXT NOT NULL
);

CREATE TABLE categories (
    id        INTEGER PRIMARY KEY,
    parent_id INTEGER REFERENCES categories(id) ON DELETE CASCADE,
    name      TEXT NOT NULL,
    is_income INTEGER NOT NULL DEFAULT 0 CHECK (is_income IN (0, 1)),
    UNIQUE (parent_id, name)
);

CREATE TABLE merchants (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL
);

CREATE TABLE transactions (
    id                INTEGER PRIMARY KEY,
    account_id        INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    posted_date       TEXT NOT NULL,
    amount_cents      INTEGER NOT NULL,
    raw_description   TEXT NOT NULL,
    clean_description TEXT,
    merchant_id       INTEGER REFERENCES merchants(id) ON DELETE SET NULL,
    category_id       INTEGER REFERENCES categories(id) ON DELETE SET NULL,
    kind              TEXT NOT NULL DEFAULT 'other' CHECK (kind IN
                        ('purchase','deposit','withdrawal','transfer','payment',
                         'interest','fee','refund','other')),
    -- Institution-supplied id when available (OFX FITID, API ids).
    external_id       TEXT,
    -- Hash of account + date + amount + description + occurrence index; used when
    -- there is no external_id so re-importing a file never duplicates rows.
    dedupe_hash       TEXT NOT NULL,
    -- The other side of a transfer between two of your own accounts.
    transfer_pair_id  INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
    import_batch_id   INTEGER REFERENCES import_batches(id) ON DELETE SET NULL,
    notes             TEXT,
    needs_review      INTEGER NOT NULL DEFAULT 0 CHECK (needs_review IN (0, 1)),
    created_at        TEXT NOT NULL,
    UNIQUE (account_id, dedupe_hash)
);
CREATE UNIQUE INDEX transactions_external
    ON transactions(account_id, external_id) WHERE external_id IS NOT NULL;
CREATE INDEX transactions_account_date ON transactions(account_id, posted_date);
CREATE INDEX transactions_date ON transactions(posted_date);
CREATE INDEX transactions_category ON transactions(category_id);
CREATE INDEX transactions_merchant ON transactions(merchant_id);

CREATE TABLE tags (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color TEXT
);

CREATE TABLE transaction_tags (
    transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    tag_id         INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (transaction_id, tag_id)
) WITHOUT ROWID;

-- Statement or API-reported balances, for net-worth history and reconciliation.
CREATE TABLE balance_snapshots (
    id            INTEGER PRIMARY KEY,
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    as_of         TEXT NOT NULL,
    balance_cents INTEGER NOT NULL,
    source        TEXT NOT NULL CHECK (source IN ('statement', 'connector', 'manual')),
    UNIQUE (account_id, as_of, source)
);
