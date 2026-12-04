-- Milestone 2: statement imports.

-- The bank's own category label from the export, kept as a hint for categorization.
ALTER TABLE transactions ADD COLUMN bank_category TEXT;

-- Column mappings saved from the import wizard (built-in profiles ship with the app).
CREATE TABLE import_profiles (
    id             INTEGER PRIMARY KEY,
    name           TEXT NOT NULL UNIQUE COLLATE NOCASE,
    institution    TEXT,
    signature_json TEXT NOT NULL,
    mapping_json   TEXT NOT NULL,
    created_at     TEXT NOT NULL
);

CREATE INDEX import_batches_account_file ON import_batches(account_id, file_sha256);
CREATE INDEX transactions_batch ON transactions(import_batch_id);
