//! The sanitized AI export: preview, then save. Like import, both calls are stateless:
//! saving rebuilds the report from the same request, so what's written is exactly
//! what the leak scan just passed.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use finance_core::{Id, TransactionFilter, TransactionSort};
use finance_export::{build, ExportBundle, ExportInput, ExportOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::commands::{with_db, CmdResult};
use crate::AppState;

const OPTIONS_KEY: &str = "export_options";

#[derive(Debug, Deserialize)]
pub struct ExportRequest {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    /// Empty = all accounts.
    #[serde(default)]
    account_ids: Vec<Id>,
    options: ExportOptions,
}

fn build_for(state: &AppState, req: &ExportRequest) -> CmdResult<ExportBundle> {
    let today = chrono::Local::now().date_naive();
    let input = with_db(state, |db| {
        // Remember the private terms and switches for next time.
        db.set_setting(OPTIONS_KEY, &req.options)?;
        let filter = TransactionFilter {
            account_ids: req.account_ids.clone(),
            from: req.from,
            to: req.to,
            sort: TransactionSort::DateAsc,
            ..TransactionFilter::default()
        };
        Ok(ExportInput {
            today,
            from: req.from,
            to: req.to,
            accounts: db.list_accounts(true)?,
            selected_accounts: req.account_ids.clone(),
            transactions: db.all_transactions(&filter)?,
            overview: db.overview(&filter, today)?,
            subscriptions: db.list_subscriptions(today)?,
            loans: db.list_loan_details(today)?,
        })
    })?;
    Ok(build(&input, &req.options))
}

#[tauri::command]
pub async fn get_export_options(state: State<'_, AppState>) -> CmdResult<ExportOptions> {
    with_db(&state, |db| {
        Ok(db.get_setting(OPTIONS_KEY)?.unwrap_or_default())
    })
}

#[tauri::command]
pub async fn export_preview(
    state: State<'_, AppState>,
    request: ExportRequest,
) -> CmdResult<ExportBundle> {
    build_for(&state, &request)
}

#[derive(Serialize)]
pub struct SavedExport {
    report_path: String,
    csv_path: String,
}

/// `name.ext`, or `name (2).ext` … if taken.
fn unused_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{name} ({n}).{ext}")))
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// Readable by the owner only: it is still financial data.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(text.as_bytes())
}

/// Write the report and CSV to the Downloads folder. Refused if the leak scan found
/// anything.
#[tauri::command]
pub async fn export_save(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ExportRequest,
) -> CmdResult<SavedExport> {
    let bundle = build_for(&state, &request)?;
    if !bundle.findings.is_empty() {
        return Err(format!(
            "not saved: the leak scan found {} problem(s). Add the names to the private list \
             or change the data, then preview again",
            bundle.findings.len()
        ));
    }
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .or_else(|_| app.path().home_dir())
        .map_err(|e| format!("no folder to save into: {e}"))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d").to_string();
    let report = unused_path(&dir, &format!("spending-report-{stamp}"), "md");
    let csv = unused_path(&dir, &format!("spending-transactions-{stamp}"), "csv");
    write_private(&report, &bundle.report_md).map_err(|e| format!("{}: {e}", report.display()))?;
    write_private(&csv, &bundle.transactions_csv).map_err(|e| format!("{}: {e}", csv.display()))?;
    Ok(SavedExport {
        report_path: report.display().to_string(),
        csv_path: csv.display().to_string(),
    })
}
