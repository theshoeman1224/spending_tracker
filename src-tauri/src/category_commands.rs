//! Categories, tags, rules, transfer matching and the overview summary.

use finance_core::{
    Category, CategoryInput, Id, OverviewSummary, Rule, RuleInput, Tag, TransactionFilter,
};
use finance_storage::{ApplyStats, RuleScope};
use serde::Serialize;
use tauri::State;

use crate::commands::{with_db, CmdResult};
use crate::AppState;

#[tauri::command]
pub async fn list_categories(state: State<'_, AppState>) -> CmdResult<Vec<Category>> {
    with_db(&state, |db| db.list_categories())
}

#[tauri::command]
pub async fn create_category(
    state: State<'_, AppState>,
    input: CategoryInput,
) -> CmdResult<Category> {
    with_db(&state, |db| db.create_category(&input))
}

#[tauri::command]
pub async fn update_category(
    state: State<'_, AppState>,
    id: Id,
    input: CategoryInput,
) -> CmdResult<Category> {
    with_db(&state, |db| db.update_category(id, &input))
}

#[tauri::command]
pub async fn delete_category(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| db.delete_category(id))
}

#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>) -> CmdResult<Vec<Tag>> {
    with_db(&state, |db| db.list_tags())
}

#[tauri::command]
pub async fn create_tag(state: State<'_, AppState>, name: String) -> CmdResult<Tag> {
    with_db(&state, |db| db.create_tag(&name))
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| db.delete_tag(id))
}

#[tauri::command]
pub async fn set_transaction_tags(
    state: State<'_, AppState>,
    id: Id,
    tag_ids: Vec<Id>,
) -> CmdResult<()> {
    with_db(&state, |db| db.set_transaction_tags(id, &tag_ids))
}

#[tauri::command]
pub async fn list_rules(state: State<'_, AppState>) -> CmdResult<Vec<Rule>> {
    with_db(&state, |db| db.list_rules())
}

#[tauri::command]
pub async fn save_rule(
    state: State<'_, AppState>,
    id: Option<Id>,
    input: RuleInput,
) -> CmdResult<Rule> {
    with_db(&state, |db| db.save_rule(id, input))
}

#[tauri::command]
pub async fn delete_rule(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| db.delete_rule(id))
}

/// How many stored transactions a draft rule would match.
#[tauri::command]
pub async fn preview_rule(state: State<'_, AppState>, input: RuleInput) -> CmdResult<i64> {
    with_db(&state, |db| db.count_rule_matches(input))
}

#[derive(Serialize)]
pub struct RecategorizeResult {
    #[serde(flatten)]
    stats: ApplyStats,
    transfers_matched: i64,
}

/// Re-run rules over every transaction (manual choices are kept) and match transfers.
#[tauri::command]
pub async fn apply_rules(state: State<'_, AppState>) -> CmdResult<RecategorizeResult> {
    with_db(&state, |db| {
        let stats = db.apply_rules(&RuleScope::All)?;
        let transfers_matched = db.match_transfers()?;
        db.detect_subscriptions()?;
        Ok(RecategorizeResult {
            stats,
            transfers_matched,
        })
    })
}

#[tauri::command]
pub async fn unpair_transfer(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| {
        db.unpair_transfer(id)?;
        db.detect_subscriptions().map(|_| ())
    })
}

#[tauri::command]
pub async fn overview(
    state: State<'_, AppState>,
    filter: TransactionFilter,
) -> CmdResult<OverviewSummary> {
    let today = chrono::Local::now().date_naive();
    with_db(&state, |db| db.overview(&filter, today))
}
