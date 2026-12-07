//! Subscriptions and loans.

use finance_core::{DetectStats, Id, Loan, LoanDetail, LoanInput, Money, Subscription, WhatIf};
use tauri::State;

use crate::commands::{with_db, CmdResult};
use crate::AppState;

fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

#[tauri::command]
pub async fn list_subscriptions(state: State<'_, AppState>) -> CmdResult<Vec<Subscription>> {
    with_db(&state, |db| db.list_subscriptions(today()))
}

/// Re-scan all history for recurring charges.
#[tauri::command]
pub async fn detect_subscriptions(state: State<'_, AppState>) -> CmdResult<DetectStats> {
    with_db(&state, |db| db.detect_subscriptions())
}

#[tauri::command]
pub async fn set_subscription_dismissed(
    state: State<'_, AppState>,
    id: Id,
    dismissed: bool,
) -> CmdResult<()> {
    with_db(&state, |db| db.set_subscription_dismissed(id, dismissed))
}

#[tauri::command]
pub async fn list_loans(state: State<'_, AppState>) -> CmdResult<Vec<LoanDetail>> {
    with_db(&state, |db| db.list_loan_details(today()))
}

#[tauri::command]
pub async fn loan_detail(state: State<'_, AppState>, id: Id) -> CmdResult<LoanDetail> {
    with_db(&state, |db| db.loan_detail(id, today()))
}

#[tauri::command]
pub async fn create_loan(state: State<'_, AppState>, input: LoanInput) -> CmdResult<Loan> {
    with_db(&state, |db| {
        let loan = db.create_loan(input)?;
        db.detect_subscriptions()?;
        Ok(loan)
    })
}

#[tauri::command]
pub async fn update_loan(state: State<'_, AppState>, id: Id, input: LoanInput) -> CmdResult<Loan> {
    with_db(&state, |db| {
        let loan = db.update_loan(id, input)?;
        db.detect_subscriptions()?;
        Ok(loan)
    })
}

#[tauri::command]
pub async fn delete_loan(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    with_db(&state, |db| {
        db.delete_loan(id)?;
        db.detect_subscriptions().map(|_| ())
    })
}

#[tauri::command]
pub async fn loan_what_if(
    state: State<'_, AppState>,
    id: Id,
    extra_monthly: Money,
    lump_sum: Money,
) -> CmdResult<WhatIf> {
    with_db(&state, |db| {
        db.loan_what_if(id, extra_monthly, lump_sum, today())
    })
}
