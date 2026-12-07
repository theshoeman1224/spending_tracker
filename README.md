# Spending Tracker

A local-only personal finance dashboard. It merges your bank accounts, credit cards and loans into one view. It is a Rust core in a Tauri desktop shell with a SvelteKit UI, and the SQLite database is encrypted with SQLCipher.

Your data stays on your machine. The app opens no network ports and loads no remote content, which its Content Security Policy enforces.

## Status

| Milestone | Scope | State |
|---|---|---|
| 1 | Workspace, encrypted DB + migrations, accounts CRUD, app shell | **done** |
| 2 | CSV/XLSX import (profiles, column mapping, dedupe), transactions table + global filters | **done** |
| 3 | Rules/categories/tags, transfer matching, overview charts | **done** |
| 4 | Subscription detection, loans (amortization + payment matching) | **done** |
| 5 | PDF statement importers | next |
| 6 | Sanitized AI export (aliasing, masking, preview, leak scan) | |
| 7 | SimpleFIN bank sync (Plaid optional) | |

## Layout

```
crates/finance-core     domain types, Money (i64 cents), categorizer + merchant list
                        (data/merchants.toml), pure logic (no I/O)
crates/finance-importers CSV/TSV/Excel parsing, bank profiles (profiles/us_banks.toml), dedupe
crates/finance-storage  SQLCipher database, migrations (migrations/*.sql), repositories
src-tauri               desktop shell: keychain, IPC commands (src/commands.rs)
ui                      SvelteKit 3 + Svelte 5 + Tailwind 4 static SPA
```

**Money convention:** amounts are signed integer cents. Positive means money into an account, negative means money out. Liability balances (cards, loans) are therefore negative, and the UI shows them as "owed".

## Importing statements

1. Add each account on **Accounts**. Set its balance and the "as of" date that balance is from. Transactions dated after that date are added on top.
2. On **Import**, choose the account and drop in the CSV or Excel file you downloaded from the bank.
3. Known layouts are recognized automatically: Chase, Amex, Capital One, Discover, Citi, Bank of America, Apple Card, U.S. Bank and Ally. For any other layout the columns are guessed, and you confirm or fix the mapping. You can save a layout so that bank's files are recognized next time.
4. Re-importing a file, or an export that overlaps an earlier one, adds only the transactions that aren't already saved. You can undo any import from the import history.

Card exports differ on signs: some show purchases as positive numbers. After import, money out is always negative. If the preview shows it the wrong way round, tick "Flip signs".

Test fixtures in `fixtures/` are synthetic and must be named `*.fake.csv`. `chase_card_6mo` and `bofa_checking_6mo` make a six-month sample you can import into test accounts to try subscriptions, transfers and a car loan (5%, $25,000, 60 months, first payment 06/15/2026, payments matching `EXAMPLE AUTO FIN`). `.gitignore` blocks every other CSV.

## Categories, rules and transfers

Each import is categorized as it lands. Your rules on **Categories & rules** go first. After them comes a built-in list of well-known merchants (`crates/finance-core/data/merchants.toml`), and last the bank's own category. Descriptions are also cleaned into merchant names, so `SQ *BLUE BOTTLE 0042 OAKLAND CA` becomes "Blue Bottle".

- **Changing a category by hand** on a transaction sticks: re-running rules never overwrites it. The app then offers to create a rule for that merchant.
- **Transfers between your own accounts** are matched automatically and kept out of spending and income totals. A match is the same amount out of one account and into another within 5 days, where at least one side is a payment or transfer. A card payment from checking is the common case. "Hide transfers" in the filter bar removes both sides. Unpairing a match is permanent for those two transactions.
- **Spending** counts purchases, withdrawals, fees, interest charges and other outflows, minus refunds. **Income** counts deposits and interest earned.

## Subscriptions and loans

**Subscriptions** are found automatically after every import, from the same merchant charging on a regular schedule (weekly to yearly). A monthly charge needs three occurrences; a yearly one needs two. Price changes are tracked, a late charge is flagged (cancelled, card changed, or not imported yet), and you can hide anything that isn't really a subscription. Hidden ones stay hidden on later scans. Loan payments are left to the Loans page.

**Loans** take their terms from your paperwork: amount borrowed, APR, term, first payment date, and optionally the payment and escrow. Payments are found in two ways. Money into the loan account counts, from imported loan statements. So do payments out of other accounts whose description contains text you choose, such as `ROCKET MORTGAGE`. Each payment is split into escrow, interest and principal from the terms. A loan account without its own statements shows that estimated balance, which also feeds net worth. The page compares your balance with the original schedule, projects the payoff date, and shows what extra monthly or one-time payments would save.

## Getting started

```sh
./start.sh          # checks dependencies (asks before installing), builds, starts the app
./start.sh --dev    # same, but runs in development mode with hot reload
```

`start.sh` checks for the Tauri system libraries, Rust ≥ 1.92, Node ≥ 20.19/22.12 and an OS keychain. On apt-based distros it offers to install anything missing. Use `--yes` to install without prompting, and `--no-deps` to skip the checks. The first build compiles all Rust dependencies and takes several minutes; later builds are fast. The release binary ends up at `target/release/spending-tracker`.

To install the system libraries by hand:

```sh
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libsecret-tools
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
