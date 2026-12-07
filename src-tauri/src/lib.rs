//! Tauri desktop shell: opens the encrypted database and exposes it to the UI.

mod category_commands;
mod commands;
mod export_commands;
mod import_commands;
mod keystore;
mod plan_commands;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use finance_storage::{Database, RuleScope};
use tauri::Manager;

pub struct AppState {
    /// `Err` holds a startup failure (missing key, wrong key, keychain down). Every
    /// command returns it, so the UI can show the reason instead of the app crashing.
    pub db: Result<Mutex<Database>, String>,
    pub db_path: PathBuf,
}

fn open_database(path: &Path) -> Result<Database, String> {
    let key = keystore::database_key(path.exists()).map_err(|e| e.to_string())?;
    let mut db = Database::open_encrypted(path, &key).map_err(|e| e.to_string())?;
    // Transactions imported before categorization existed get merchants, categories
    // and transfer matches once.
    if db.needs_categorization().map_err(|e| e.to_string())? {
        db.apply_rules(&RuleScope::All).map_err(|e| e.to_string())?;
        db.match_transfers().map_err(|e| e.to_string())?;
    }
    // Cheap, and keeps subscriptions current with everything stored.
    db.detect_subscriptions().map_err(|e| e.to_string())?;
    Ok(db)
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
            category_commands::list_categories,
            category_commands::create_category,
            category_commands::update_category,
            category_commands::delete_category,
            category_commands::list_tags,
            category_commands::create_tag,
            category_commands::delete_tag,
            category_commands::set_transaction_tags,
            category_commands::list_rules,
            category_commands::save_rule,
            category_commands::delete_rule,
            category_commands::preview_rule,
            category_commands::apply_rules,
            category_commands::unpair_transfer,
            category_commands::overview,
            plan_commands::list_subscriptions,
            plan_commands::detect_subscriptions,
            plan_commands::set_subscription_dismissed,
            plan_commands::list_loans,
            plan_commands::loan_detail,
            plan_commands::create_loan,
            plan_commands::update_loan,
            plan_commands::delete_loan,
            plan_commands::loan_what_if,
            export_commands::get_export_options,
            export_commands::export_preview,
            export_commands::export_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Tauri application");
}
