//! Tauri desktop shell: opens the encrypted database and exposes it to the UI.

mod commands;
mod import_commands;
mod keystore;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use finance_storage::Database;
use tauri::Manager;

pub struct AppState {
    /// `Err` holds a startup failure (missing key, wrong key, keychain down). Every
    /// command returns it, so the UI can show the reason instead of the app crashing.
    pub db: Result<Mutex<Database>, String>,
    pub db_path: PathBuf,
}

fn open_database(path: &Path) -> Result<Database, String> {
    let key = keystore::database_key(path.exists()).map_err(|e| e.to_string())?;
    Database::open_encrypted(path, &key).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("finance.db");
            let db = open_database(&db_path).map(Mutex::new);
            if let Err(e) = &db {
                eprintln!("failed to open {}: {e}", db_path.display());
            }
            app.manage(AppState { db, db_path });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::list_institutions,
            commands::list_accounts,
            commands::create_account,
            commands::update_account,
            commands::set_account_archived,
            commands::delete_account,
            commands::account_transaction_count,
            import_commands::import_preview,
            import_commands::import_commit,
            import_commands::list_imports,
            import_commands::undo_import,
            import_commands::list_import_profiles,
            import_commands::delete_import_profile,
            import_commands::list_transactions,
            import_commands::update_transaction,
            import_commands::delete_transaction,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Tauri application");
}
