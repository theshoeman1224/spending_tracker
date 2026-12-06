-- Milestone 3: categories, rules, tags, transfers.

-- Category names are unique across the whole tree (case-insensitive), so a name
-- identifies a category for the merchant dictionary and in the UI.
CREATE UNIQUE INDEX categories_name_unique ON categories(name COLLATE NOCASE);

-- Where the category came from. 'manual' is never overwritten by re-running rules.
ALTER TABLE transactions ADD COLUMN category_source TEXT
    CHECK (category_source IN ('manual', 'rule', 'kind', 'merchant', 'bank'));
-- 1 when the user set the type by hand; rules then leave it alone.
ALTER TABLE transactions ADD COLUMN kind_manual INTEGER NOT NULL DEFAULT 0
    CHECK (kind_manual IN (0, 1));

-- 1 when the user unpaired a transfer; automatic matching then leaves it alone.
ALTER TABLE transactions ADD COLUMN no_transfer_match INTEGER NOT NULL DEFAULT 0
    CHECK (no_transfer_match IN (0, 1));
CREATE INDEX transactions_transfer_pair ON transactions(transfer_pair_id);

CREATE TABLE rules (
    id               INTEGER PRIMARY KEY,
    name             TEXT,
    priority         INTEGER NOT NULL DEFAULT 100,
    enabled          INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    match_text       TEXT NOT NULL,
    match_mode       TEXT NOT NULL CHECK (match_mode IN ('contains', 'starts_with', 'equals', 'regex')),
    account_id       INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    direction        TEXT CHECK (direction IN ('inflow', 'outflow')),
    min_amount_cents INTEGER,
    max_amount_cents INTEGER,
    set_category_id  INTEGER REFERENCES categories(id) ON DELETE SET NULL,
    set_kind         TEXT CHECK (set_kind IN
                       ('purchase','deposit','withdrawal','transfer','payment',
                        'interest','fee','refund','other')),
    set_merchant     TEXT,
    add_tag_id       INTEGER REFERENCES tags(id) ON DELETE SET NULL,
    created_at       TEXT NOT NULL
);

-- Default categories. Names are referenced by the built-in merchant dictionary
-- (crates/finance-core/data/merchants.toml); users can rename or add more.
INSERT INTO categories (name, is_income) VALUES ('Income', 1);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Paycheck', 1 FROM categories WHERE name = 'Income' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Interest income', 1 FROM categories WHERE name = 'Income' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Other income', 1 FROM categories WHERE name = 'Income' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Housing', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Rent & mortgage', 0 FROM categories WHERE name = 'Housing' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Utilities', 0 FROM categories WHERE name = 'Housing' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Home & garden', 0 FROM categories WHERE name = 'Housing' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Food & dining', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Groceries', 0 FROM categories WHERE name = 'Food & dining' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Restaurants & takeout', 0 FROM categories WHERE name = 'Food & dining' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Coffee', 0 FROM categories WHERE name = 'Food & dining' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Transportation', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Gas & fuel', 0 FROM categories WHERE name = 'Transportation' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Rideshare & taxi', 0 FROM categories WHERE name = 'Transportation' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Public transit', 0 FROM categories WHERE name = 'Transportation' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Parking & tolls', 0 FROM categories WHERE name = 'Transportation' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Auto & maintenance', 0 FROM categories WHERE name = 'Transportation' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Shopping', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'General merchandise', 0 FROM categories WHERE name = 'Shopping' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Clothing', 0 FROM categories WHERE name = 'Shopping' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Electronics', 0 FROM categories WHERE name = 'Shopping' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Bills & subscriptions', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Streaming', 0 FROM categories WHERE name = 'Bills & subscriptions' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Software & apps', 0 FROM categories WHERE name = 'Bills & subscriptions' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Phone & internet', 0 FROM categories WHERE name = 'Bills & subscriptions' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Memberships', 0 FROM categories WHERE name = 'Bills & subscriptions' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Insurance', 0 FROM categories WHERE name = 'Bills & subscriptions' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Health', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Medical', 0 FROM categories WHERE name = 'Health' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Pharmacy', 0 FROM categories WHERE name = 'Health' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Fitness', 0 FROM categories WHERE name = 'Health' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Travel', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Flights', 0 FROM categories WHERE name = 'Travel' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Lodging', 0 FROM categories WHERE name = 'Travel' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Other travel', 0 FROM categories WHERE name = 'Travel' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Entertainment & leisure', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Entertainment', 0 FROM categories WHERE name = 'Entertainment & leisure' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Hobbies', 0 FROM categories WHERE name = 'Entertainment & leisure' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Personal', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Personal care', 0 FROM categories WHERE name = 'Personal' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Gifts & donations', 0 FROM categories WHERE name = 'Personal' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Education', 0 FROM categories WHERE name = 'Personal' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Childcare', 0 FROM categories WHERE name = 'Personal' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Pets', 0 FROM categories WHERE name = 'Personal' AND parent_id IS NULL;
INSERT INTO categories (name, is_income) VALUES ('Fees & interest', 0);
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Fees & charges', 0 FROM categories WHERE name = 'Fees & interest' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Interest charges', 0 FROM categories WHERE name = 'Fees & interest' AND parent_id IS NULL;
INSERT INTO categories (parent_id, name, is_income) SELECT id, 'Taxes', 0 FROM categories WHERE name = 'Fees & interest' AND parent_id IS NULL;
