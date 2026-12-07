//! Statement import and transaction commands.
//!
//! Import is two stateless calls: `import_preview` parses the file and marks duplicates;
//! `import_commit` re-parses the same bytes with the confirmed mapping and saves. File
//! bytes come from the webview's file picker, so the app needs no filesystem permission.

use finance_core::{
    ColumnMapping, Id, ImportBatch, ImportMeta, ImportProfile, ImportSource, ImportSummary,
    NewTransaction, TransactionFilter, TransactionPage, TransactionPatch, TransactionRow,
};
use finance_importers::{
    builtin_profiles, parse, MappingSource, ParseRequest, ParsedFile, ParsedRow, PdfSummary,
    RowIssue, DATE_FORMATS,
};
use finance_storage::RuleScope;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::{with_db, CmdResult};
use crate::error::AppError;
use crate::AppState;

/// Statements are small (PDFs a few MB at most); this only guards against picking the
/// wrong file.
const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;

#[derive(Serialize)]
pub struct PreviewRow {
    #[serde(flatten)]
    row: ParsedRow,
    duplicate: bool,
}

#[derive(Serialize)]
pub struct ImportPreview {
    file_sha256: String,
    headers: Vec<String>,
    has_header: bool,
    sample_rows: Vec<Vec<String>>,
    profile_id: Option<String>,
    profile_name: Option<String>,
    mapping_source: MappingSource,
    mapping: Option<ColumnMapping>,
    date_format: Option<String>,
    date_formats: Vec<&'static str>,
    data_rows: usize,
    rows: Vec<PreviewRow>,
    skipped: Vec<RowIssue>,
    errors: Vec<RowIssue>,
    new_count: usize,
    duplicate_count: usize,
    /// This exact file was imported into this account before.
    previous_import: Option<ImportBatch>,
    /// For PDF statements: period, balances and whether the rows add up.
    pdf: Option<PdfSummary>,
}

fn parse_for_account(
    state: &AppState,
    account_id: Id,
    file_name: &str,
    bytes: &[u8],
    mapping: Option<ColumnMapping>,
) -> CmdResult<ParsedFile> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(AppError::file(
            "import.too_large",
            format!("“{file_name}” is larger than 25 MB, far bigger than a statement export"),
            "Check you picked the right file. If it is a statement, download a shorter date \
             range from your bank",
        ));
    }
    let (kind, user_profiles) = with_db(state, |db| {
        Ok((db.get_account(account_id)?.kind, db.list_user_profiles()?))
    })?;
    // Parse without holding the database lock.
    parse(ParseRequest {
        file_name,
        bytes,
        account_kind: kind,
        user_profiles: &user_profiles,
        mapping,
    })
    .map_err(AppError::from)
}

#[tauri::command]
pub async fn import_preview(
    state: State<'_, AppState>,
    account_id: Id,
    file_name: String,
    bytes: Vec<u8>,
    mapping: Option<ColumnMapping>,
) -> CmdResult<ImportPreview> {
    let parsed = parse_for_account(&state, account_id, &file_name, &bytes, mapping)?;
    let candidates: Vec<NewTransaction> = parsed
        .rows
        .iter()
        .map(ParsedRow::to_new_transaction)
        .collect();
    let (duplicates, previous_import) = with_db(&state, |db| {
        Ok((
            db.find_duplicates(account_id, &candidates)?,
            db.find_import_by_file(account_id, &parsed.file_sha256)?,
        ))
    })?;
    let duplicate_count = duplicates.iter().filter(|d| **d).count();
    Ok(ImportPreview {
        new_count: parsed.rows.len() - duplicate_count,
        duplicate_count,
        previous_import,
        date_formats: DATE_FORMATS.to_vec(),
        rows: parsed
            .rows
            .into_iter()
            .zip(duplicates)
            .map(|(row, duplicate)| PreviewRow { row, duplicate })
            .collect(),
        file_sha256: parsed.file_sha256,
        headers: parsed.headers,
        has_header: parsed.has_header,
        sample_rows: parsed.sample_rows,
        profile_id: parsed.profile_id,
        profile_name: parsed.profile_name,
        mapping_source: parsed.mapping_source,
        mapping: parsed.mapping,
        date_format: parsed.date_format,
        data_rows: parsed.data_rows,
        skipped: parsed.skipped,
        errors: parsed.errors,
        pdf: parsed.pdf,
    })
}

#[derive(Deserialize)]
pub struct SaveProfile {
    name: String,
    institution: Option<String>,
}

#[derive(Serialize)]
pub struct ImportResult {
    summary: ImportSummary,
    saved_profile: Option<ImportProfile>,
    /// New transactions given a merchant name / category.
    categorized: i64,
    /// Transfers between the user's accounts matched after this import.
    transfers_matched: i64,
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn import_commit(
    state: State<'_, AppState>,
    account_id: Id,
    file_name: String,
    bytes: Vec<u8>,
    mapping: ColumnMapping,
    profile_label: Option<String>,
    save_profile: Option<SaveProfile>,
) -> CmdResult<ImportResult> {
    let parsed = parse_for_account(
        &state,
        account_id,
        &file_name,
        &bytes,
        Some(mapping.clone()),
    )?;
    if parsed.rows.is_empty() {
        return Err(AppError::input(
            "import.nothing_mapped",
            "No transactions could be read with this column mapping",
            "Check the date, description and amount columns under “Column mapping”; the \
             preview shows what each row becomes",
        ));
    }
    let rows: Vec<NewTransaction> = parsed
        .rows
        .iter()
        .map(ParsedRow::to_new_transaction)
        .collect();
    // A PDF's grid is built by the app, not the bank, so it never becomes a saved layout.
    let save_profile = save_profile.filter(|_| parsed.pdf.is_none());
    let signature: Vec<String> = if parsed.has_header {
        parsed.headers.clone()
    } else {
        Vec::new()
    };

    with_db(&state, |db| {
        let saved_profile = match &save_profile {
            Some(p) => Some(db.save_user_profile(
                &p.name,
                p.institution.as_deref(),
                &signature,
                &mapping,
            )?),
            None => None,
        };
        let meta = ImportMeta {
            source: ImportSource::File,
            file_name: Some(file_name),
            file_sha256: Some(parsed.file_sha256),
            profile: saved_profile
                .as_ref()
                .map(|p| p.name.clone())
                .or(profile_label),
            rows_total: parsed.data_rows as i64,
            rows_skipped: (parsed.skipped.len() + parsed.errors.len()) as i64,
        };
        let summary = db.import_transactions(account_id, &meta, &rows)?;
        let categorized = db.apply_rules(&RuleScope::Batch(summary.batch_id))?.updated;
        let transfers_matched = db.match_transfers()?;
        db.detect_subscriptions()?;
        Ok(ImportResult {
            summary,
            saved_profile,
            categorized,
            transfers_matched,
        })
    })
}

#[tauri::command]
pub async fn list_imports(state: State<'_, AppState>) -> CmdResult<Vec<ImportBatch>> {
    with_db(&state, |db| db.list_imports(200))
}

#[tauri::command]
pub async fn undo_import(state: State<'_, AppState>, batch_id: Id) -> CmdResult<i64> {
    with_db(&state, |db| {
        let removed = db.undo_import(batch_id)?;
        db.detect_subscriptions()?;
        Ok(removed)
    })
}

#[derive(Serialize)]
pub struct ProfileInfo {
    #[serde(flatten)]
    profile: ImportProfile,
    builtin: bool,
}

#[tauri::command]
pub async fn list_import_profiles(state: State<'_, AppState>) -> CmdResult<Vec<ProfileInfo>> {
    let user = with_db(&state, |db| db.list_user_profiles())?;
    Ok(user
        .into_iter()
        .map(|profile| ProfileInfo {
            profile,
            builtin: false,
        })
        .chain(
            builtin_profiles()
                .iter()
                .cloned()
                .map(|profile| ProfileInfo {
                    profile,
                    builtin: true,
                }),
        )
        .collect())
}

#[tauri::command]
pub async fn delete_import_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> CmdResult<()> {
    let id: Id = profile_id
        .strip_prefix("user:")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| {
            AppError::input(
                "import.builtin_layout",
                "Built-in bank layouts can't be deleted, only ones you saved",
                "Leave it in place; it's only used for files that match it",
            )
            .with_detail(&profile_id)
        })?;
    with_db(&state, |db| db.delete_user_profile(id))
}

#[tauri::command]
pub async fn list_transactions(
    state: State<'_, AppState>,
    filter: TransactionFilter,
) -> CmdResult<TransactionPage> {
    with_db(&state, |db| db.query_transactions(&filter))
}

#[tauri::command]
pub async fn update_transaction(
    state: State<'_, AppState>,
    id: Id,
    patch: TransactionPatch,
) -> CmdResult<TransactionRow> {
    with_db(&state, |db| {
        let row = db.update_transaction(id, &patch)?;
        // A type change can make a charge (not) count toward a subscription.
        if patch.kind.is_some() {
            db.detect_subscriptions()?;
            return db.get_transaction(id);
        }
        Ok(row)
    })
}

#[tauri::command]
pub async fn delete_transaction(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| {
        db.delete_transaction(id)?;
        db.detect_subscriptions().map(|_| ())
    })
}
