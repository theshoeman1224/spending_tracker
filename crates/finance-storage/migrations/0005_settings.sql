-- Small app preferences as JSON values, e.g. the AI export's private-terms list.
-- Kept in the encrypted database because some of them are personal.
CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
