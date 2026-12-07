//! The one error type every command returns, so the UI can always tell the user:
//!
//! 1. what went wrong (`message`),
//! 2. how to fix it in the app (`fix`),
//! 3. whose problem it is (`source`): something they entered, the file they chose,
//!    their computer, or a bug in Spending Tracker,
//!
//! plus technical `detail` to copy into a bug report. Rules for writing them are in
//! docs/errors.md; the tests at the bottom enforce the mechanical ones.

use std::fmt;
use std::io;
use std::path::Path;

use finance_core::ValidationError;
use finance_importers::ImportError;
use finance_storage::StorageError;
use rusqlite::ErrorCode;
use serde::Serialize;

use crate::keystore::{KeyError, KEY_ENV_VAR};

/// Whose problem it is. Shown as a badge so users know whether to change something,
/// fix a file, fix their computer, or report a bug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorSource {
    /// Something the user entered or chose in the app. They can fix it right there.
    Input,
    /// The file they chose (a bank statement): empty, damaged, scanned, unrecognized.
    File,
    /// Their computer, outside the app: keychain, disk space, permissions, folders.
    System,
    /// A bug in Spending Tracker. Not their fault; worth reporting.
    App,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppError {
    pub source: ErrorSource,
    /// Stable identifier, `area.what` (e.g. `import.scanned_pdf`), for bug reports
    /// and tests. Never shown as the main text.
    pub code: &'static str,
    /// What went wrong, as a full sentence in plain language.
    pub message: String,
    /// What to do about it in the app, as one or two full sentences.
    pub fix: String,
    /// Technical text (the underlying error) for bug reports. May include file names
    /// or paths, so the UI asks the user to check it before sharing.
    pub detail: Option<String>,
}

const REPORT: &str =
    "This is a problem in Spending Tracker, not something you did. Try again; if it \
                      keeps happening, use “Copy details” and include them in a bug report.";

impl AppError {
    pub fn new(
        source: ErrorSource,
        code: &'static str,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        AppError {
            source,
            code,
            message: sentence(message.into()),
            fix: sentence(fix.into()),
            detail: None,
        }
    }

    pub fn input(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(ErrorSource::Input, code, message, fix)
    }

    pub fn file(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(ErrorSource::File, code, message, fix)
    }

    pub fn system(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(ErrorSource::System, code, message, fix)
    }

    /// A bug: something that should never happen. `detail` is the technical cause.
    pub fn bug(code: &'static str, message: impl Into<String>, detail: impl fmt::Display) -> Self {
        Self::new(ErrorSource::App, code, message, REPORT).with_detail(detail)
    }

    pub fn with_detail(mut self, detail: impl fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    /// A failed read or write of `path` (`doing` is e.g. "save the report").
    pub fn io(doing: &str, path: &Path, e: &io::Error) -> Self {
        let place = path.display();
        let err = match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Self::system(
                "fs.permission_denied",
                format!("Couldn't {doing}: this app isn't allowed to write to {place}"),
                "Check that you own the folder and can write to it, or free it from whatever \
                 is locking it, then try again",
            ),
            io::ErrorKind::StorageFull => Self::system(
                "fs.disk_full",
                format!("Couldn't {doing}: the disk is full"),
                "Free up some disk space, then try again",
            ),
            io::ErrorKind::NotFound => Self::system(
                "fs.not_found",
                format!("Couldn't {doing}: {place} doesn't exist"),
                "Create the folder (or restore it), then try again",
            ),
            _ => Self::system(
                "fs.io",
                format!("Couldn't {doing} at {place}"),
                "Check the disk and folder are available, then try again",
            ),
        };
        err.with_detail(e)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.message, self.fix)?;
        if let Some(d) = &self.detail {
            write!(f, " ({d})")?;
        }
        Ok(())
    }
}

/// Capitalized, ending in a full stop: domain errors are written as lowercase clauses.
fn sentence(s: String) -> String {
    let s = s.trim();
    let mut out: String = s.chars().take(1).flat_map(char::to_uppercase).collect();
    out.push_str(&s[s.chars().next().map_or(0, char::len_utf8)..]);
    if !out.ends_with(['.', '?', '!']) {
        out.push('.');
    }
    out
}

fn wrong_key() -> AppError {
    AppError::system(
        "db.wrong_key",
        "The database can't be opened with the key this computer has for it",
        format!(
            "If you restored or copied the database from a backup, restore its key too (see \
             “Backing up the key” in the README), or start the app with {KEY_ENV_VAR} set to \
             that key"
        ),
    )
}

impl From<StorageError> for AppError {
    fn from(e: StorageError) -> Self {
        match e {
            StorageError::WrongKey => wrong_key(),
            StorageError::NotFound { entity, id } => AppError::new(
                ErrorSource::App,
                "db.not_found",
                format!("That {entity} no longer exists"),
                "Reload the page (Ctrl+R) to see the current data. If it happens again, use \
                 “Copy details” and report it",
            )
            .with_detail(format!("{entity} {id} not found")),
            StorageError::Validation(v) => v.into(),
            StorageError::Invalid { message, fix } => AppError::input(
                "input.invalid",
                message,
                fix.unwrap_or_else(|| "Change it and try again".into()),
            ),
            StorageError::Bug(d) => {
                AppError::bug("db.inconsistent", "Stored data is inconsistent", d)
            }
            StorageError::Corrupt(v) => AppError::new(
                ErrorSource::App,
                "db.unknown_value",
                "The database holds a value this version of Spending Tracker doesn't understand",
                "If this database was used with a newer version, use that version. Otherwise \
                 it's a bug: use “Copy details” and report it",
            )
            .with_detail(v),
            StorageError::Sqlite(e) => sqlite(e),
            StorageError::Json(e) => {
                AppError::bug("db.bad_json", "Stored data couldn't be read", e)
            }
            StorageError::Migration(e) => AppError::new(
                ErrorSource::App,
                "db.migration",
                "The database couldn't be upgraded to this version of Spending Tracker",
                "Keep a copy of the database file and its key, then report this with “Copy \
                 details”. Going back to the previous version keeps your data usable",
            )
            .with_detail(e),
        }
    }
}

fn sqlite(e: rusqlite::Error) -> AppError {
    let err = match e.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => AppError::system(
            "db.busy",
            "The database is in use by another program",
            "Close any other copy of Spending Tracker (or other tool using the database), then \
             try again",
        ),
        Some(ErrorCode::DiskFull) => AppError::system(
            "db.disk_full",
            "The disk is full, so the change couldn't be saved",
            "Free up some disk space, then try again",
        ),
        Some(ErrorCode::ReadOnly | ErrorCode::CannotOpen | ErrorCode::PermissionDenied) => {
            AppError::system(
                "db.no_access",
                "The database file can't be written",
                "Check that the database file and its folder belong to you and aren't \
                 read-only (the path is on the Overview page), then restart the app",
            )
        }
        Some(ErrorCode::NotADatabase) => wrong_key(),
        Some(ErrorCode::SystemIoFailure) => AppError::system(
            "db.io",
            "The disk reported an error while reading or writing the database",
            "Check the disk is connected and healthy, then restart the app",
        ),
        _ => return AppError::bug("db.query", "A database operation failed", e),
    };
    err.with_detail(e)
}

impl From<ValidationError> for AppError {
    fn from(e: ValidationError) -> Self {
        let (code, fix) = match e {
            ValidationError::EmptyName => ("account.name", "Enter a name for the account"),
            ValidationError::BadLast4 => (
                "account.last4",
                "Enter the last 4 digits of the card or account number, or leave it blank",
            ),
            ValidationError::BadCurrency => (
                "account.currency",
                "Enter a 3-letter currency code such as USD",
            ),
        };
        AppError::input(code, e.to_string(), fix)
    }
}

impl From<ImportError> for AppError {
    fn from(e: ImportError) -> Self {
        let csv =
            "Use your bank's CSV (spreadsheet) download instead: it's the most reliable format";
        match e {
            ImportError::Empty => AppError::file(
                "import.empty",
                "This file is empty",
                "Download the statement from your bank again and choose the new file",
            ),
            ImportError::PasswordProtected => AppError::file(
                "import.password_protected",
                "This PDF is password-protected, so it can't be read",
                "Open it, save an unprotected copy (Print → Save as PDF) and import that copy",
            ),
            ImportError::ScannedPdf => AppError::file(
                "import.scanned_pdf",
                "This PDF has no text in it; it's probably a scanned image",
                "Download the statement from your bank's website as a PDF (not a scan or photo), \
                 or use your bank's CSV (spreadsheet) download instead",
            ),
            ImportError::UnreadablePdf => AppError::file(
                "import.unreadable_pdf",
                "This PDF uses features the reader can't handle",
                csv,
            ),
            ImportError::Malformed(d) => AppError::file(
                "import.malformed",
                "This file couldn't be read; it may be damaged, partly downloaded, or not a \
                 statement",
                "Download it from your bank again. If it still fails, use your bank's CSV \
                 (spreadsheet) download instead",
            )
            .with_detail(d),
            ImportError::NoTable => AppError::file(
                "import.no_table",
                "No transactions found: no row in this file has both a date and an amount",
                "Check it's a transaction download (not a summary, tax form or statement \
                 cover page). If your bank offers several formats, try CSV",
            ),
            ImportError::NoPdfTransactions => AppError::file(
                "import.no_pdf_transactions",
                "No transactions found in this PDF: no line starts with a date and ends with \
                 an amount",
                csv,
            ),
            ImportError::MissingColumn(c) => AppError::input(
                "import.missing_column",
                format!("The column “{c}” isn't in this file"),
                "Choose the columns again under “Column mapping”",
            ),
            ImportError::UnknownDateFormat(c) => AppError::input(
                "import.date_format",
                format!("The dates in “{c}” weren't recognized"),
                "Pick the date format under “Column mapping”",
            ),
        }
    }
}

impl From<KeyError> for AppError {
    fn from(e: KeyError) -> Self {
        let err = match &e {
            KeyError::Missing => AppError::system(
                "key.missing",
                "Your data exists, but its encryption key isn't in this computer's keychain",
                format!(
                    "Restore the key from your backup into the keychain (see “Backing up the \
                     key” in the README), or start the app with {KEY_ENV_VAR} set to it. No new \
                     key is made, so your data stays safe"
                ),
            ),
            KeyError::Keychain(_) => AppError::system(
                "key.keychain",
                "The system keychain couldn't be reached",
                "Make sure GNOME Keyring or KWallet is installed, running and unlocked (logging \
                 out and back in usually starts it), then restart Spending Tracker",
            ),
            KeyError::NotPersisted => AppError::system(
                "key.not_saved",
                "The keychain didn't keep the new encryption key, so no database was created",
                "Check the keychain is unlocked and set as the default collection, then \
                 restart Spending Tracker",
            ),
            KeyError::Random(_) => AppError::system(
                "key.random",
                "This computer couldn't generate a random encryption key",
                "Restart the computer, then start Spending Tracker again",
            ),
        };
        err.with_detail(e)
    }
}

/// The database lock was poisoned by a panic in an earlier command.
pub fn poisoned() -> AppError {
    AppError::new(
        ErrorSource::App,
        "app.lock_poisoned",
        "An earlier error left the database unavailable",
        "Restart Spending Tracker. Your saved data is not affected. If it happens again, use \
         “Copy details” and report it",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::{LoanError, RuleError};

    /// One of each kind the app can produce, for the checks below.
    fn samples() -> Vec<AppError> {
        let mut v: Vec<AppError> = vec![
            StorageError::WrongKey.into(),
            StorageError::NotFound {
                entity: "loan",
                id: 3,
            }
            .into(),
            StorageError::invalid("Enter a name for the tag.").into(),
            StorageError::from(LoanError::Rate).into(),
            StorageError::from(RuleError::BadRegex("unclosed (".into())).into(),
            StorageError::Bug("x".into()).into(),
            StorageError::Sqlite(rusqlite::Error::QueryReturnedNoRows).into(),
            ValidationError::BadLast4.into(),
            KeyError::Missing.into(),
            KeyError::NotPersisted.into(),
            poisoned(),
            AppError::io(
                "save the report",
                Path::new("/nowhere"),
                &io::Error::from(io::ErrorKind::PermissionDenied),
            ),
        ];
        for e in [
            ImportError::Empty,
            ImportError::PasswordProtected,
            ImportError::ScannedPdf,
            ImportError::UnreadablePdf,
            ImportError::Malformed("bad".into()),
            ImportError::NoTable,
            ImportError::NoPdfTransactions,
            ImportError::MissingColumn("Amount".into()),
            ImportError::UnknownDateFormat("Date".into()),
        ] {
            v.push(e.into());
        }
        v
    }

    #[test]
    fn every_error_says_what_and_how_in_sentences() {
        for e in samples() {
            for text in [&e.message, &e.fix] {
                assert!(
                    text.starts_with(|c: char| c.is_uppercase() || c == '“'),
                    "{text:?}"
                );
                assert!(text.ends_with(['.', '?', '!']), "{text:?}");
                assert!(text.len() > 10, "{text:?}");
            }
            assert_ne!(e.message, e.fix);
            let (area, what) = e.code.split_once('.').expect("code is area.what");
            assert!(!area.is_empty() && !what.is_empty());
            assert!(e
                .code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_' || c.is_ascii_digit()));
        }
    }

    #[test]
    fn sources_match_whose_problem_it_is() {
        use ErrorSource::*;
        let by_code = |code: &str| samples().into_iter().find(|e| e.code == code).unwrap();
        assert_eq!(by_code("import.scanned_pdf").source, File);
        assert_eq!(by_code("import.missing_column").source, Input);
        assert_eq!(by_code("key.missing").source, System);
        assert_eq!(by_code("db.query").source, App);
        assert!(by_code("db.query").detail.is_some(), "bugs carry the cause");
        assert_eq!(by_code("fs.permission_denied").source, System);
    }

    #[test]
    fn serializes_for_the_ui() {
        let json = serde_json::to_value(AppError::from(ImportError::Empty)).unwrap();
        assert_eq!(json["source"], "file");
        assert_eq!(json["code"], "import.empty");
        assert!(json["fix"].as_str().unwrap().starts_with("Download"));
    }

    #[test]
    fn sentence_capitalizes_and_ends() {
        assert_eq!(sentence("the term is wrong".into()), "The term is wrong.");
        assert_eq!(sentence("Already fine!".into()), "Already fine!");
        assert_eq!(sentence("“Quoted” start".into()), "“Quoted” start.");
    }
}
