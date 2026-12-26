//! Endpoint Tauri IPC untuk fitur Manajemen Team terenkripsi E2E lewat GoCloud/Nextcloud.
use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::{
    NextcloudAccount, TeamInviteResult, TeamMemberInfo, TeamProposalItem, TeamRecordKind,
    TeamReviewDecision, TeamRole, TeamSummary, TeamSyncReport, TeamSyncResult,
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

/// Satu putaran sinkron Team. `apply` = false ("tanya dulu"): pembaruan aset dari Ketua/Admin hanya dilaporkan
/// (`changes`), data lokal tidak berubah; perubahan sendiri, usulan, dan pencabutan akses tetap diproses.
/// `only`: bila `apply`, terapkan hanya team ini (null = semua).
#[tauri::command]
pub async fn team_sync_run(
    state: State<'_, Runtime>,
    apply: bool,
    only: Option<Vec<String>>,
) -> ApiResult<TeamSyncResult> {
    let only = only.filter(|_| apply);
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    #[cfg(debug_assertions)]
    if std::env::var("GOSHELL_DEMO_TEAMSYNC").as_deref() == Ok("1") {
        let mut r = demo::result(&w.vault, apply);
        r.applied &= only.is_none();
        return Ok(r);
    }
    if w.vault.teams().is_empty() {
        return Ok(TeamSyncResult {
            report: TeamSyncReport {
                local_changed: false,
                new_proposals: 0,
                members_activated: 0,
                warnings: Vec::new(),
                revoked_teams: Vec::new(),
            },
            applied: apply && only.is_none(),
            changes: Vec::new(),
            failed_teams: Vec::new(),
        });
    }
    let acc = require_nextcloud(&state.data_dir)?;
    let vault = w.vault.clone();
    match only {
        Some(ids) => vault.team_sync_apply_only(acc, ids).await,
        None => vault.team_sync_run(acc, apply).await,
    }
    .map_err(|e| w.error(e))
}

/// `GOSHELL_DEMO_TEAMSYNC=1` (build debug saja): pembaruan contoh dari tiga host pertama, tanpa server, untuk menguji
/// bilah "tanya dulu". Sinkronkan hanya melaporkan "sudah diterapkan"; data vault tidak diubah.
#[cfg(debug_assertions)]
mod demo {
    use goshell_core::{
        TeamAssetChanges, TeamChangeItem, TeamChangeKind, TeamRecordKind, TeamSyncReport,
        TeamSyncResult, Vault,
    };
    use std::sync::Mutex;

    static APPLIED: Mutex<bool> = Mutex::new(false);

    pub fn result(vault: &Vault, apply: bool) -> TeamSyncResult {
        let mut done = APPLIED.lock().unwrap();
        let report = TeamSyncReport {
            local_changed: false,
            new_proposals: 0,
            members_activated: 0,
            warnings: Vec::new(),
            revoked_teams: Vec::new(),
        };
        if *done {
            return TeamSyncResult {
                report,
                applied: apply,
                changes: Vec::new(),
                failed_teams: Vec::new(),
            };
        }
        let item = |kind, id: &str, label: &str, change| TeamChangeItem {
            kind,
            record_id: id.into(),
            label: label.into(),
            change,
        };
        let mut items: Vec<TeamChangeItem> = vault
            .hosts()
            .iter()
            .take(3)
            .map(|h| {
                let label = if h.label.is_empty() {
                    &h.hostname
                } else {
                    &h.label
                };
                item(TeamRecordKind::Host, &h.id, label, TeamChangeKind::Updated)
            })
            .collect();
        items.push(item(
            TeamRecordKind::Host,
            "demo-x1",
            "web-baru",
            TeamChangeKind::Added,
        ));
        items.push(item(
            TeamRecordKind::Snippet,
            "demo-x2",
            "Cek disk",
            TeamChangeKind::Removed,
        ));
        if apply {
            *done = true;
        }
        TeamSyncResult {
            report,
            applied: apply,
            changes: vec![TeamAssetChanges {
                team_id: "demo-1".into(),
                team_name: "Tim Infra".into(),
                from_admin: false,
                items,
                api_changed: false,
                fingerprint: "f1".into(),
            }],
            failed_teams: Vec::new(),
        }
    }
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
