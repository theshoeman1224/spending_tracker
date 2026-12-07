//! IPC commands called from the UI (ui/src/lib/api.ts). Errors cross as [`AppError`]:
//! what went wrong, how to fix it, and whose problem it is (see docs/errors.md).

use finance_core::{Account, AccountInput, Id, Institution};
use finance_storage::{Database, StorageResult};
use serde::Serialize;
use tauri::State;

use crate::error::{poisoned, AppError};
use crate::AppState;

pub type CmdResult<T> = Result<T, AppError>;

pub fn with_db<T>(
    state: &AppState,
    f: impl FnOnce(&mut Database) -> StorageResult<T>,
) -> CmdResult<T> {
    let mutex = state.db.as_ref().map_err(Clone::clone)?;
    let mut db = mutex.lock().map_err(|_| poisoned())?;
    f(&mut db).map_err(AppError::from)
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    db_path: String,
    cipher_version: Option<String>,
    schema_version: i64,
}

#[tauri::command]
pub async fn app_info(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<AppInfo> {
    let (cipher_version, schema_version) = with_db(&state, |db| {
        Ok((db.cipher_version()?, db.schema_version()?))
    })?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        db_path: state.db_path.display().to_string(),
        cipher_version,
        schema_version,
    })
}

#[tauri::command]
pub async fn list_institutions(state: State<'_, AppState>) -> CmdResult<Vec<Institution>> {
    with_db(&state, |db| db.list_institutions())
}

#[tauri::command]
pub async fn list_accounts(
    state: State<'_, AppState>,
    include_archived: bool,
) -> CmdResult<Vec<Account>> {
    with_db(&state, |db| db.list_accounts(include_archived))
}

#[tauri::command]
pub async fn create_account(state: State<'_, AppState>, input: AccountInput) -> CmdResult<Account> {
    with_db(&state, |db| db.create_account(input))
}

#[tauri::command]
pub async fn update_account(
    state: State<'_, AppState>,
    id: Id,
    input: AccountInput,
) -> CmdResult<Account> {
    with_db(&state, |db| db.update_account(id, input))
}

#[tauri::command]
pub async fn set_account_archived(
    state: State<'_, AppState>,
    id: Id,
    archived: bool,
) -> CmdResult<Account> {
    with_db(&state, |db| db.set_account_archived(id, archived))
}

#[tauri::command]
pub async fn delete_account(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| db.delete_account(id))
}

#[tauri::command]
pub async fn account_transaction_count(state: State<'_, AppState>, id: Id) -> CmdResult<i64> {
    with_db(&state, |db| db.account_transaction_count(id))
}
