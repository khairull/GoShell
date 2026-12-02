//! Endpoint Tauri IPC untuk fitur Manajemen Team terenkripsi E2E lewat GoCloud/Nextcloud.
use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::{
    NextcloudAccount, TeamInviteResult, TeamMemberInfo, TeamProposalItem, TeamRecordKind,
    TeamReviewDecision, TeamRole, TeamSummary, TeamSyncReport,
};
use tauri::State;

fn require_nextcloud(dir: &std::path::Path) -> ApiResult<NextcloudAccount> {
    crate::cloud::account(dir)?.ok_or_else(|| {
        ApiError::new(
            "not_connected",
            "Hubungkan akun GoCloud/Nextcloud terlebih dahulu di halaman Akun sebelum menggunakan Team.",
        )
    })
}

#[tauri::command]
pub fn teams_list(state: State<'_, Runtime>) -> ApiResult<Vec<TeamSummary>> {
    Ok(state.work()?.vault.teams())
}

#[tauri::command]
pub fn team_members(state: State<'_, Runtime>, team_id: String) -> ApiResult<Vec<TeamMemberInfo>> {
    Ok(state.work()?.vault.team_members(team_id))
}

#[tauri::command]
pub fn team_proposals(
    state: State<'_, Runtime>,
    team_id: String,
) -> ApiResult<Vec<TeamProposalItem>> {
    Ok(state.work()?.vault.team_proposals(team_id))
}

#[tauri::command]
pub async fn team_create(state: State<'_, Runtime>, name: String) -> ApiResult<TeamSummary> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_create(name, acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_invite(
    state: State<'_, Runtime>,
    team_id: String,
    member_login: String,
) -> ApiResult<TeamInviteResult> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_invite(team_id, member_login, acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_join(state: State<'_, Runtime>, invite_code: String) -> ApiResult<TeamSummary> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_join(invite_code, acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_sync_all(state: State<'_, Runtime>) -> ApiResult<TeamSyncReport> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_sync_all(acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub fn team_set_member_role(
    state: State<'_, Runtime>,
    team_id: String,
    member_login: String,
    role: TeamRole,
) -> ApiResult<()> {
    let w = state.work()?;
    w.vault
        .team_set_member_role(team_id, member_login, role)
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub fn team_set_record_scope(
    state: State<'_, Runtime>,
    kind: TeamRecordKind,
    record_id: String,
    team_id: Option<String>,
    proposed_team_id: Option<String>,
    strip_secrets: bool,
) -> ApiResult<()> {
    let w = state.work()?;
    w.vault
        .team_set_record_scope(kind, record_id, team_id, proposed_team_id, strip_secrets)
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub fn team_decide_proposal(
    state: State<'_, Runtime>,
    team_id: String,
    member_login: String,
    kind: TeamRecordKind,
    record_id: String,
    decision: TeamReviewDecision,
    strip_secrets: bool,
) -> ApiResult<()> {
    let w = state.work()?;
    let integrate = matches!(decision, TeamReviewDecision::Integrated);
    w.vault
        .team_decide_proposal(
            team_id,
            member_login,
            kind,
            record_id,
            integrate,
            strip_secrets,
        )
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub fn team_duplicate_as_personal(
    state: State<'_, Runtime>,
    kind: TeamRecordKind,
    record_id: String,
) -> ApiResult<String> {
    let w = state.work()?;
    w.vault
        .team_duplicate_as_personal(kind, record_id)
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_remove_member(
    state: State<'_, Runtime>,
    team_id: String,
    member_login: String,
) -> ApiResult<Vec<String>> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_remove_member(team_id, member_login, acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_leave(state: State<'_, Runtime>, team_id: String) -> ApiResult<()> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_leave(team_id, acc)
        .await
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn team_dissolve(
    state: State<'_, Runtime>,
    team_id: String,
    delete_assets: bool,
) -> ApiResult<Vec<String>> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let acc = require_nextcloud(&state.data_dir)?;
    w.vault
        .clone()
        .team_dissolve(team_id, acc, delete_assets)
        .await
        .map_err(|e| w.error(e))
}
