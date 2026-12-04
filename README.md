# Spending Tracker

A local-only personal finance dashboard. It merges your bank accounts, credit cards and loans into one view. It is a Rust core in a Tauri desktop shell with a SvelteKit UI, and the SQLite database is encrypted with SQLCipher.

Your data stays on your machine. The app opens no network ports and loads no remote content, which its Content Security Policy enforces.

## Status

| Milestone | Scope | State |
|---|---|---|
| 1 | Workspace, encrypted DB + migrations, accounts CRUD, app shell | **done** |
| 2 | CSV/XLSX import (profiles, column mapping, dedupe), transactions table + global filters | next |
| 3 | Rules/categories/tags, transfer matching, overview charts | |
| 4 | Subscription detection, loans (amortization + payment matching) | |
| 5 | PDF statement importers | |
| 6 | Sanitized AI export (aliasing, masking, preview, leak scan) | |
| 7 | SimpleFIN bank sync (Plaid optional) | |

## Layout

```
crates/finance-core     domain types, Money (i64 cents), pure logic (no I/O)
crates/finance-storage  SQLCipher database, migrations (migrations/*.sql), repositories
src-tauri               desktop shell: keychain, IPC commands (src/commands.rs)
ui                      SvelteKit 3 + Svelte 5 + Tailwind 4 static SPA
```

**Money convention:** amounts are signed integer cents. Positive means money into an account, negative means money out. Liability balances (cards, loans) are therefore negative, and the UI shows them as "owed".

## Setup (Ubuntu/Pop!_OS)

```sh
# Tauri's system libraries
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev

just setup   # npm install for the UI
just dev     # run the desktop app with hot reload
```

Other recipes: `just test` (everything), `just test-core` (library crates only, no WebKit needed), `just ui` (UI in a browser with an in-memory fake backend), `just build` (release .deb/.AppImage), `just lint`.

## Where data lives, and backing up the key

- The database is `~/.local/share/local.spending-tracker.app/finance.db`. The app's Overview page shows the exact path.
- The database is encrypted with a random 256-bit key. The key is stored in the OS keychain (GNOME Keyring / KWallet via Secret Service) under service `spending-tracker`, user `database-key`.
- **Back up the key.** Without it the database cannot be read. To print it:
  ```sh
  secret-tool lookup service spending-tracker username database-key
  ```
  Store it in your password manager.
- To run without the keychain (recovery, or a headless machine), set `SPENDING_TRACKER_DB_KEY=<key>`.
- When the database already exists but the key is missing, the app refuses to generate a new key, so existing data is never orphaned.
