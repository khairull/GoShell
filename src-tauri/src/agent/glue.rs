//! Sambungan hub agen ke aplikasi Tauri: tab terminal (`Workspace::terminals`), event UI, persetujuan, audit vault,
//! dan perintah IPC. Runtime agen dimulai saat pertama dibutuhkan (padanan `AgentHub.EnsureStarted` Windows).
//!
//! Event ke UI:
//! - `agent-open-tab` `{hostId, sessionId, beside}` — buka tab SSH baru dengan ID sesi itu (di samping tab agen);
//! - `agent-approval` [`ApprovalRequest`] — tampilkan kartu persetujuan, jawab dengan `agent_approval_answer`;
//! - `agent-approval-closed` `{id}` — kartu kedaluwarsa/dibatalkan; `agent-flash` teks; `agent-changed` (muat ulang status).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

use super::bridge::Bridge;
use super::hub_shots::{AgentShot, ShotRow};
use super::hub::{AgentView, ApprovalRequest, Approver, BoxFut, HostInfo, Hub, Terminals, Timing};
use crate::state::{ApiError, ApiResult, Runtime, Workspace};

/// Kartu persetujuan kedaluwarsa = ditolak (§7.3).
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

pub struct AgentRuntime {
    pub hub: Arc<Hub>,
    pub bridge: Arc<Bridge>,
    approvals: Arc<Approvals>,
}

impl AgentRuntime {
    /// Fitur Agen AI aktif secara bawaan; dimatikan dengan env `GOSHELL_AGENT_AI=0` (sama dengan Windows).
    pub fn enabled() -> bool {
        std::env::var("GOSHELL_AGENT_AI").ok().as_deref() != Some("0")
    }

    fn start(app: &AppHandle) -> ApiResult<Arc<Self>> {
        let approvals = Arc::new(Approvals {
            app: app.clone(),
            waiting: Mutex::new(HashMap::new()),
            one: tokio::sync::Semaphore::new(1),
        });
        let hub = Hub::new(
            Arc::new(AppTerminals { app: app.clone() }),
            Arc::new(approvals.clone()),
            Timing::default(),
        );
        let bridge = Bridge::start(None, hub.clone()).map_err(|e| {
            ApiError::new("agent", &format!("Socket bridge agen gagal dibuat: {e}"))
        })?;
        hub.set_bridge(&bridge);
        Ok(Arc::new(Self {
            hub,
            bridge,
            approvals,
        }))
    }

    pub fn shutdown(&self) {
        self.hub.stop_all();
        self.approvals.cancel_all();
        self.bridge.shutdown();
    }
}

impl Runtime {
    /// Runtime agen (dimulai bila belum). Gagal bila fitur dimatikan atau vault terkunci.
    pub fn agent(&self, app: &AppHandle) -> ApiResult<Arc<AgentRuntime>> {
        if !AgentRuntime::enabled() {
            return Err(ApiError::new(
                "agent_disabled",
                "Fitur Agen AI dimatikan (GOSHELL_AGENT_AI=0)",
            ));
        }
        self.work()?;
        let mut slot = self.agent.lock().unwrap();
        if let Some(a) = slot.as_ref() {
            return Ok(a.clone());
        }
        let a = AgentRuntime::start(app)?;
        *slot = Some(a.clone());
        Ok(a)
    }

    /// Hub bila runtime agen sudah berjalan (untuk kait sesi terminal; tidak memulai apa pun).
    pub fn agent_hub(&self) -> Option<Arc<Hub>> {
        self.agent.lock().unwrap().as_ref().map(|a| a.hub.clone())
    }

    /// Vault dikunci / aplikasi ditutup: cabut semua agen dan tutup socket.
    pub fn agent_shutdown(&self) {
        if let Some(a) = self.agent.lock().unwrap().take() {
            a.shutdown();
        }
    }
}

struct AppTerminals {
    app: AppHandle,
}

impl AppTerminals {
    fn work(&self) -> Option<Arc<Workspace>> {
        self.app.state::<Runtime>().work().ok()
    }
    fn entry(&self, sid: &str) -> Option<Arc<crate::sessions::TerminalEntry>> {
        self.work()?.terminals.lock().unwrap().get(sid).cloned()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenTab {
    host_id: String,
    session_id: String,
    beside: Option<String>,
}

impl Terminals for AppTerminals {
    fn hosts(&self) -> Vec<HostInfo> {
        let Some(w) = self.work() else { return vec![] };
        let hosts = w.vault.hosts();
        let keys = w.vault.keys();
        let teams: HashMap<String, (String, bool)> = w
            .vault
            .teams()
            .into_iter()
            .map(|t| (t.id, (t.name, t.role.can_manage())))
            .collect();
        // Kunci salinan identik: host yang sama di beberapa team = satu server bagi agen (agent/servers.rs)
        let cx = crate::copies::HostKeyCtx::new(&hosts, &keys);
        hosts
            .iter()
            .map(|h| {
                let team = h.team_id.as_deref().filter(|t| !t.is_empty());
                HostInfo {
                    id: h.id.clone(),
                    label: h.label.clone(),
                    group: h.group.clone(),
                    tags: h.tags.clone(),
                    os: h.os.clone(),
                    team: team.is_some(),
                    copy_key: cx.host_key(h),
                    source: match team {
                        None => super::servers::PERSONAL.to_string(),
                        Some(t) => teams.get(t).map(|x| x.0.clone()).unwrap_or_else(|| "Team".into()),
                    },
                    rank: crate::copies::rank(team, h.proposed_team_id.as_deref(), |t| {
                        teams.get(t).is_some_and(|x| x.1)
                    }),
                    updated_at: h.updated_at,
                }
            })
            .collect()
    }

    fn open_sessions(&self, host_id: &str) -> Vec<String> {
        let Some(w) = self.work() else { return vec![] };
        w.terminals
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, e)| e.host_id.as_deref() == Some(host_id) && e.is_open())
            .map(|(s, _)| s.clone())
            .collect()
    }

    fn is_open(&self, sid: &str) -> bool {
        self.entry(sid).is_some_and(|e| e.is_open())
    }

    fn open_tab(&self, host_id: &str, sid: &str, beside: Option<&str>) {
        let _ = self.app.emit(
            "agent-open-tab",
            OpenTab {
                host_id: host_id.into(),
                session_id: sid.into(),
                beside: beside.map(str::to_string),
            },
        );
    }

    fn write(&self, sid: &str, data: Vec<u8>) -> BoxFut<Result<(), String>> {
        let entry = self.entry(sid);
        Box::pin(async move {
            let entry = entry.ok_or_else(|| "Tab sudah ditutup".to_string())?;
            entry.agent_write(data).await
        })
    }

    fn emit(&self, sid: &str, data: Vec<u8>) {
        if let Some(e) = self.entry(sid) {
            e.inject(data);
        }
    }

    fn flash(&self, message: &str) {
        let _ = self.app.emit("agent-flash", message);
    }

    fn changed(&self) {
        let _ = self.app.emit("agent-changed", ());
    }

    fn audit(&self, kind: &str, target: &str, detail: &str, ok: bool) {
        if let Some(w) = self.work() {
            w.vault.audit(kind.into(), target.into(), detail.into(), ok);
        }
    }

    fn shots(&self) -> Result<Vec<ShotRow>, String> {
        let w = self.work().ok_or(VAULT_LOCKED)?;
        let state = self.app.state::<Runtime>();
        Ok(crate::screenshots::list_all(&w, &state)
            .into_iter()
            .map(|(id, meta, _)| ShotRow { id, meta })
            .collect())
    }

    fn shot_read(&self, id: &str) -> Result<(goshell_core::ShotMeta, Vec<u8>), String> {
        let w = self.work().ok_or(VAULT_LOCKED)?;
        let state = self.app.state::<Runtime>();
        crate::screenshots::read(&w, &state, id)
            .map(|d| (d.meta, d.png))
            .map_err(|e| e.message)
    }

    fn shot_take(&self, sid: &str, agent_label: &str, note: Option<String>) -> BoxFut<Result<AgentShot, String>> {
        let (app, sid, label) = (self.app.clone(), sid.to_string(), agent_label.to_string());
        Box::pin(async move {
            let t = crate::screenshots::agent_capture(&app, &sid, &label, note).await?;
            Ok(AgentShot { id: t.id, meta: t.meta, png: t.png })
        })
    }

    fn agent_shot_dir(&self, agent: &str, token: &str) -> std::path::PathBuf {
        crate::screenshots::agent_shot_dir(&self.app.state::<Runtime>().data_dir, agent, token)
    }
}

const VAULT_LOCKED: &str = "Vault GoShell terkunci — skrinsut tidak bisa dibaca.";

struct Approvals {
    app: AppHandle,
    waiting: Mutex<HashMap<String, oneshot::Sender<Option<String>>>>,
    /// Satu kartu persetujuan pada satu waktu (sama dengan Windows).
    one: tokio::sync::Semaphore,
}

impl Approvals {
    fn answer(&self, id: &str, command: Option<String>) -> bool {
        match self.waiting.lock().unwrap().remove(id) {
            Some(tx) => tx.send(command).is_ok(),
            None => false,
        }
    }
    fn cancel_all(&self) {
        let all: Vec<String> = self.waiting.lock().unwrap().keys().cloned().collect();
        for id in all {
            self.answer(&id, None);
            let _ = self
                .app
                .emit("agent-approval-closed", serde_json::json!({ "id": id }));
        }
    }
}

impl Approver for Arc<Approvals> {
    fn ask(&self, req: ApprovalRequest) -> BoxFut<Option<String>> {
        let me = self.clone();
        Box::pin(async move {
            let deadline = tokio::time::Instant::now() + APPROVAL_TIMEOUT;
            let Ok(Ok(_permit)) = tokio::time::timeout_at(deadline, me.one.acquire()).await else {
                return None;
            };
            let (tx, rx) = oneshot::channel();
            let id = req.id.clone();
            me.waiting.lock().unwrap().insert(id.clone(), tx);
            if me.app.emit("agent-approval", &req).is_err() {
                me.waiting.lock().unwrap().remove(&id);
                return None;
            }
            let res = tokio::time::timeout_at(deadline, rx).await;
            if me.waiting.lock().unwrap().remove(&id).is_some() {
                let _ = me
                    .app
                    .emit("agent-approval-closed", serde_json::json!({ "id": id }));
            }
            match res {
                Ok(Ok(cmd)) => cmd,
                _ => None,
            }
        })
    }
}

// ---------------------------------------------------------------- perintah IPC

#[tauri::command]
pub fn agent_status(state: State<'_, Runtime>) -> ApiResult<Vec<AgentView>> {
    state.work()?;
    Ok(state.agent_hub().map(|h| h.snapshot()).unwrap_or_default())
}

/// Katalog halaman Agen AI: fitur aktif, bridge terpasang, dan program tiap agen. Tidak menyalakan hub.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCatalog {
    enabled: bool,
    bridge: bool,
    agents: Vec<super::launcher::CatalogItem>,
}

#[tauri::command]
pub fn agent_catalog(state: State<'_, Runtime>) -> ApiResult<AgentCatalog> {
    state.work()?;
    Ok(AgentCatalog {
        enabled: AgentRuntime::enabled(),
        bridge: super::launcher::find_bridge().is_some(),
        agents: super::launcher::catalog(&state.data_dir),
    })
}

/// Jawaban kartu persetujuan: perintah (boleh diedit) = jalankan, null = tolak.
#[tauri::command]
pub fn agent_approval_answer(
    state: State<'_, Runtime>,
    id: String,
    command: Option<String>,
) -> ApiResult<bool> {
    let a = state.agent.lock().unwrap().clone();
    Ok(a.is_some_and(|a| a.approvals.answer(&id, command)))
}

/// Kill switch dari UI: `session_id` = tab agen.
#[tauri::command]
pub fn agent_stop(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let hub = state
        .agent_hub()
        .ok_or_else(|| ApiError::new("agent", "Tidak ada agen aktif"))?;
    let ctx = hub
        .agent_of_tab(&session_id)
        .ok_or_else(|| ApiError::new("agent", "Agen tab ini sudah berhenti"))?;
    hub.stop(&ctx, false);
    Ok(())
}

/// Kembalikan tab server yang diambil alih ke agen.
#[tauri::command]
pub fn agent_give_back(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    if let Some(h) = state.agent_hub() {
        h.give_back(&session_id);
    }
    Ok(())
}

/// Hentikan perintah agen yang sedang berjalan di tab server (Ctrl+C).
#[tauri::command]
pub fn agent_interrupt(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    if let Some(h) = state.agent_hub() {
        h.interrupt(&session_id);
    }
    Ok(())
}

// ---------------------------------------------------------------- peluncuran tab agen

/// Agen yang baru diluncurkan di PTY lokal, belum ditautkan ke ID sesi tab. Bila tidak ditautkan (pembukaan tab
/// gagal), token dicabut dan konfigurasi MCP dibersihkan.
pub struct Launch {
    rt: Arc<AgentRuntime>,
    ctx: Arc<super::bridge::AgentCtx>,
    cleanup: Option<super::launcher::Cleanup>,
    shot_dir: Option<std::path::PathBuf>,
}

impl Launch {
    /// Tautkan tab agen `sid`: menutup tab ini = kill switch agen.
    pub fn attach(mut self, sid: &str, work: &Workspace) {
        let cleanup = self.cleanup.take();
        // PNG hasil ambil_skrinsut/skrinsut_terminal tidak terenkripsi: dihapus saat agen berhenti / tab ditutup
        let shots = self.shot_dir.take();
        let on_stop: Option<Box<dyn FnOnce() + Send>> = Some(Box::new(move || {
            if let Some(c) = cleanup {
                c.run();
            }
            if let Some(d) = shots {
                let _ = std::fs::remove_dir_all(d);
            }
        }));
        self.rt
            .hub
            .add_agent(self.ctx.clone(), Some(sid.to_string()), on_stop);
        work.vault.audit(
            "ai.agent.start".into(),
            self.ctx.label.clone(),
            format!("socket {}", self.rt.bridge.socket_path().display()),
            true,
        );
    }
}

impl Drop for Launch {
    fn drop(&mut self) {
        if let Some(c) = self.cleanup.take() {
            c.run();
            self.rt.bridge.revoke(&self.ctx);
        }
    }
}

/// Luncurkan CLI agen (`claude` / `codex` / `antigravity`) di PTY lokal dengan env bridge. Dipanggil dari
/// `terminal_open` untuk jenis tab `agent:<id>`.
pub fn launch_agent(
    state: &Runtime,
    app: &AppHandle,
    agent: &str,
    cols: u32,
    rows: u32,
) -> ApiResult<(
    Arc<crate::local::LocalTerminal>,
    tokio::sync::mpsc::Receiver<goshell_core::ShellEvent>,
    Launch,
)> {
    let label = super::launcher::label_of(agent)
        .ok_or_else(|| ApiError::new("agent", format!("Agen tidak dikenal: {agent}")))?;
    let rt = state.agent(app)?;
    let paths =
        super::launcher::Paths::detect(&state.data_dir).map_err(|e| ApiError::new("agent", e))?;
    let ctx = rt.bridge.register(agent, label);
    let agy_active =
        agent == "antigravity" && rt.hub.snapshot().iter().any(|a| a.agent == "antigravity");
    let plan = match paths.plan(agent, rt.bridge.socket_path(), &ctx.token, agy_active) {
        Ok(p) => p,
        Err(e) => {
            rt.bridge.revoke(&ctx);
            return Err(ApiError::new("agent", e));
        }
    };
    let mut plan = plan;
    // Laporan dari skrinsut: prompt awal + folder laporan (disiapkan `report_create`, sekali pakai)
    if let Some(start) = crate::screenshots::take_start(agent) {
        super::launcher::apply_start(agent, &mut plan.args, &start.prompt, &start.add_dirs);
    }
    // Sisa folder skrinsut agen dari sesi lama (aplikasi ditutup paksa)
    if !rt.hub.snapshot().iter().any(|a| a.agent == agent) {
        let _ = std::fs::remove_dir_all(state.data_dir.join("agent").join(agent).join("skrinsut"));
    }
    let mut env: Vec<(String, String)> = plan.env.clone().into_iter().collect();
    // macOS: PATH aplikasi GUI minimal; CLI agen (dan Node untuk codex) butuh PATH login shell pengguna
    if cfg!(target_os = "macos") {
        env.push(("PATH".into(), paths.path_var.clone()));
    }
    let launch = Launch {
        rt,
        ctx: ctx.clone(),
        cleanup: Some(plan.cleanup.clone()),
        shot_dir: Some(crate::screenshots::agent_shot_dir(&state.data_dir, agent, &ctx.token)),
    };
    let (term, events) = crate::local::LocalTerminal::open_command(
        &plan.exe.to_string_lossy(),
        &plan.args,
        &env,
        Some(&plan.cwd),
        cols,
        rows,
    )?;
    // Bridge hanya menerima proses turunan tab ini
    ctx.set_root_pid(term.pid());
    Ok((term, events, launch))
}
