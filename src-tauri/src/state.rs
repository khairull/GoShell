use crate::sessions::TerminalEntry;
use goshell_core::{AuthMethod, CoreError, Host, JumpTarget, SftpClient, SshTarget, Vault};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostChallenge {
    pub token: String,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challenge: Option<HostChallenge>,
}

impl ApiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            challenge: None,
        }
    }
    pub fn locked() -> Self {
        Self::new("locked", "Vault terkunci. Buka vault untuk melanjutkan.")
    }
}
impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        Self::new("io", e.to_string())
    }
}
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        Self::new("database", e.to_string())
    }
}

pub struct PendingTrust {
    pub host: String,
    pub port: u16,
    pub key: String,
    pub created: Instant,
}

pub struct Workspace {
    pub sftp_hosts: Mutex<HashMap<String, String>>,
    pub auth: Mutex<HashMap<String, crate::auth::PendingAuth>>,
    pub monitors: Mutex<HashMap<String, Arc<goshell_core::ServerMonitor>>>,
    pub vault: Arc<Vault>,
    pub cancel: CancellationToken,
    pub terminals: Mutex<HashMap<String, Arc<TerminalEntry>>>,
    pub opening: Mutex<HashMap<String, CancellationToken>>,
    pub sftp: Mutex<HashMap<String, Arc<SftpClient>>>,
    pub transfers: Mutex<HashMap<String, CancellationToken>>,
    pub databases: Mutex<HashMap<String, Arc<Mutex<rusqlite::Connection>>>>,
    pub pending: Mutex<HashMap<String, PendingTrust>>,
    pub local_roots: Mutex<HashMap<String, PathBuf>>,
    pub db_sessions: Mutex<HashMap<String, Arc<goshell_core::DbSession>>>,
    /// PostgreSQL: sesi → (id koneksi, database yang tersambung).
    pub db_active: Mutex<HashMap<String, (String, String)>>,
    /// PostgreSQL: sambungan ke database lain yang tidak sedang dipilih, (sesi, database) → sambungan. Tetap terbuka
    /// supaya transaksi pengguna di sana tidak ikut dibatalkan saat berpindah database.
    pub db_idle: Mutex<HashMap<(String, String), Arc<goshell_core::DbSession>>>,
    pub db_cancels: Mutex<HashMap<String, CancellationToken>>,
    /// Log sesi yang belum diberi waktu selesai.
    pub open_logs: Mutex<std::collections::HashSet<String>>,
    pub forwards: Mutex<HashMap<String, Arc<CancellationToken>>>,
    pub playbacks: Mutex<HashMap<String, Arc<Mutex<goshell_core::RecordingReader>>>>,
}

impl Workspace {
    pub fn new(vault: Arc<Vault>) -> Self {
        Self {
            monitors: Mutex::new(HashMap::new()),
            auth: Mutex::new(HashMap::new()),
            vault,
            cancel: CancellationToken::new(),
            terminals: Mutex::new(HashMap::new()),
            opening: Mutex::new(HashMap::new()),
            sftp: Mutex::new(HashMap::new()),
            sftp_hosts: Mutex::new(HashMap::new()),
            transfers: Mutex::new(HashMap::new()),
            databases: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            local_roots: Mutex::new(HashMap::new()),
            db_sessions: Mutex::new(HashMap::new()),
            db_active: Mutex::new(HashMap::new()),
            db_idle: Mutex::new(HashMap::new()),
            db_cancels: Mutex::new(HashMap::new()),
            open_logs: Mutex::default(),
            forwards: Mutex::new(HashMap::new()),
            playbacks: Mutex::new(HashMap::new()),
        }
    }
    pub fn check(&self) -> ApiResult<()> {
        if self.cancel.is_cancelled() {
            Err(ApiError::locked())
        } else {
            Ok(())
        }
    }
    pub fn error(&self, e: CoreError) -> ApiError {
        if let CoreError::UnknownHostKey {
            host,
            port,
            algorithm,
            fingerprint,
            pubkey,
        } = e
        {
            let token = uuid::Uuid::new_v4().to_string();
            let challenge = HostChallenge {
                token: token.clone(),
                host: host.clone(),
                port,
                algorithm,
                fingerprint,
            };
            let mut pending = self.pending.lock().unwrap();
            pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(120));
            if pending.len() >= 32 {
                pending.clear();
            }
            pending.insert(
                token,
                PendingTrust {
                    host,
                    port,
                    key: pubkey,
                    created: Instant::now(),
                },
            );
            return ApiError {
                code: "unknown_host".into(),
                message: "Verifikasi fingerprint server sebelum melanjutkan.".into(),
                challenge: Some(challenge),
            };
        }
        let code = match e {
            CoreError::WrongPassword => "wrong_password",
            CoreError::HostKeyChanged { .. } | CoreError::HostKeyConflict { .. } => {
                "host_key_changed"
            }
            CoreError::AuthFailed => "authentication",
            CoreError::InteractiveAuth { .. } => "interactive_auth",
            CoreError::VaultTooNew { .. } => "vault_too_new",
            CoreError::Cancelled => "cancelled",
            _ => "core",
        };
        ApiError::new(code, e.to_string())
    }
    pub fn target(self: &Arc<Self>, id: &str) -> ApiResult<SshTarget> {
        self.check()?;
        let hosts = self.vault.hosts();
        let host = hosts
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| ApiError::new("not_found", "Host tidak ditemukan"))?;
        goshell_core::validate_host(host.clone()).map_err(|e| self.error(e))?;
        let mut t = self.host_target(host)?;
        if let Some(jump_id) = &host.jump_host_id {
            if jump_id == id {
                return Err(ApiError::new(
                    "invalid",
                    "Jump host tidak boleh menunjuk dirinya sendiri",
                ));
            }
            let jump = hosts
                .iter()
                .find(|h| &h.id == jump_id)
                .ok_or_else(|| ApiError::new("not_found", "Jump host tidak ditemukan"))?;
            if jump.jump_host_id.is_some() {
                return Err(ApiError::new(
                    "unsupported",
                    "Rantai jump host belum didukung",
                ));
            }
            let j = self.host_target(jump)?;
            t.jump = Some(JumpTarget {
                hostname: j.hostname,
                port: j.port,
                username: j.username,
                password: j.password,
                private_key: j.private_key,
                passphrase: j.passphrase,
                use_agent: j.use_agent,
                interactive: j.interactive,
                forwarding: None,
                proxy: j.proxy,
            });
        }
        Ok(t)
    }
    fn host_target(self: &Arc<Self>, h: &Host) -> ApiResult<SshTarget> {
        let key = if h.auth == AuthMethod::Key {
            Some(
                self.vault
                    .keys()
                    .into_iter()
                    .find(|k| Some(&k.id) == h.key_id.as_ref())
                    .ok_or_else(|| {
                        ApiError::new("missing_key", "Pilih SSH key yang masih tersedia")
                    })?,
            )
        } else {
            None
        };
        Ok(SshTarget {
            hostname: h.hostname.trim().into(),
            port: h.port,
            username: h.username.clone(),
            password: if h.auth == AuthMethod::Password {
                h.password.clone()
            } else {
                None
            },
            private_key: key.as_ref().map(|k| k.private_key.clone()),
            passphrase: key.and_then(|k| k.passphrase),
            use_agent: h.auth == AuthMethod::Agent,
            interactive: Some(Arc::new(crate::auth::DesktopAuth::new(Arc::downgrade(
                self,
            )))),
            forwarding: None,
            proxy: h.proxy.clone(),
            jump: None,
        })
    }
    pub fn close(&self) {
        self.cancel.cancel();
        self.auth.lock().unwrap().clear();
        for (_, token) in self.opening.lock().unwrap().drain() {
            token.cancel();
        }
        for (_, terminal) in self.terminals.lock().unwrap().drain() {
            terminal.close();
        }
        for (_, token) in self.transfers.lock().unwrap().drain() {
            token.cancel();
        }
        for (_, client) in self.sftp.lock().unwrap().drain() {
            tauri::async_runtime::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(2), client.close()).await;
            });
        }
        for (_, m) in self.monitors.lock().unwrap().drain() {
            tauri::async_runtime::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(3), m.close()).await;
            });
        }
        self.sftp_hosts.lock().unwrap().clear();
        self.local_roots.lock().unwrap().clear();
        self.playbacks.lock().unwrap().clear();
        self.databases.lock().unwrap().clear();
        self.db_sessions.lock().unwrap().clear();
        self.db_active.lock().unwrap().clear();
        self.db_idle.lock().unwrap().clear();
        self.db_cancels.lock().unwrap().clear();
        for (_, c) in self.forwards.lock().unwrap().drain() {
            c.cancel();
        }
        self.pending.lock().unwrap().clear();
        // Setelah vault dikunci, tugas sesi tidak bisa lagi menulis waktu selesainya
        let logs = std::mem::take(&mut *self.open_logs.lock().unwrap());
        for id in logs {
            let _ = self.vault.finish_log(id, None);
        }
        self.vault.audit(
            "vault.lock".into(),
            "".into(),
            "Semua sesi ditutup".into(),
            true,
        );
        self.vault.lock();
    }
}

pub struct Runtime {
    pub queue: Arc<crate::transfers::Queue>,
    pub update: Mutex<Option<crate::updater::Proposal>>,
    pub google_login: Mutex<Option<Arc<crate::google::Login>>>,
    pub hello_gate: tokio::sync::Mutex<()>,
    pub cloud_login: Mutex<Option<(Instant, goshell_core::NextcloudLoginStart)>>,
    pub cloud_gate: Arc<tokio::sync::Mutex<()>>,
    pub data_dir: PathBuf,
    pub workspace: Mutex<Option<Arc<Workspace>>>,
    pub lifecycle: tokio::sync::Mutex<()>,
    pub reveal_guard: Mutex<(u32, Option<Instant>)>,
    /// AGEN-AI: runtime agen (bridge + hub), dimulai saat pertama dibutuhkan.
    #[cfg(target_os = "linux")]
    pub agent: Mutex<Option<Arc<crate::agent::glue::AgentRuntime>>>,
}
impl Runtime {
    pub fn new(data_dir: PathBuf) -> Self {
        let queue = Arc::new(crate::transfers::Queue::new(data_dir.clone()));
        Self {
            queue,
            hello_gate: tokio::sync::Mutex::new(()),
            data_dir,
            update: Mutex::new(None),
            cloud_login: Mutex::new(None),
            cloud_gate: Arc::new(tokio::sync::Mutex::new(())),
            google_login: Mutex::new(None),
            workspace: Mutex::new(None),
            lifecycle: tokio::sync::Mutex::new(()),
            reveal_guard: Mutex::new((0, None)),
            #[cfg(target_os = "linux")]
            agent: Mutex::new(None),
        }
    }
    pub fn work(&self) -> ApiResult<Arc<Workspace>> {
        let w = self
            .workspace
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(ApiError::locked)?;
        w.check()?;
        Ok(w)
    }
    pub fn close(&self) {
        if let Some(p) = self.update.lock().unwrap().as_ref() {
            p.cancel.cancel();
        }
        // AGEN-AI: vault dikunci / aplikasi ditutup → semua agen dicabut dan socket bridge ditutup
        #[cfg(target_os = "linux")]
        self.agent_shutdown();
        *self.cloud_login.lock().unwrap() = None;
        if let Some(login) = self.google_login.lock().unwrap().take() {
            login.cancel.cancel();
        }
        if let Some(w) = self.workspace.lock().unwrap().take() {
            w.close();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostView {
    pub agent_forwarding: bool,
    pub x11_forwarding: bool,
    pub env: Vec<goshell_core::EnvVar>,
    pub startup_snippet: Option<String>,
    pub terminal_theme: Option<String>,
    pub os: Option<String>,
    pub proxy: Option<goshell_core::HostProxy>,
    pub id: String,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub group: Option<String>,
    pub tags: Vec<String>,
    pub color: String,
    pub auth: AuthMethod,
    pub has_password: bool,
    pub key_id: Option<String>,
    pub jump_host_id: Option<String>,
    pub team_id: Option<String>,
    pub proposed_team_id: Option<String>,
    pub origin: Option<String>,
    pub strip_secrets: bool,
}
impl From<Host> for HostView {
    fn from(mut h: Host) -> Self {
        if let Some(p) = h.proxy.as_mut() {
            p.password = None;
        }
        let is_team = h.team_id.is_some();
        Self {
            agent_forwarding: if is_team { false } else { h.agent_forwarding },
            x11_forwarding: if is_team { false } else { h.x11_forwarding },
            env: h.env,
            startup_snippet: h.startup_snippet,
            terminal_theme: h.terminal_theme,
            os: h.os,
            proxy: h.proxy,
            id: h.id,
            label: h.label,
            hostname: h.hostname,
            port: h.port,
            username: h.username,
            group: h.group,
            tags: h.tags,
            color: h.color,
            auth: h.auth,
            has_password: h.password.as_deref().is_some_and(|p| !p.is_empty()),
            key_id: h.key_id,
            jump_host_id: h.jump_host_id,
            team_id: h.team_id,
            proposed_team_id: h.proposed_team_id,
            origin: h.origin,
            strip_secrets: h.strip_secrets,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_workspace_cannot_supply_handles() {
        let root = tempfile::tempdir().unwrap();
        let runtime = Runtime::new(root.path().into());
        assert_eq!(runtime.work().err().unwrap().code, "locked");
    }
    #[test]
    fn host_view_never_serializes_credentials() {
        let host: Host = serde_json::from_value(serde_json::json!({
            "id":"one", "hostname":"example.test", "label":"Test", "tags":[], "color":"#aaaaaa",
            "port":22, "username":"test", "auth":"password", "password":"DO_NOT_EXPOSE", "updated_at":0, "deleted":false
        })).unwrap();
        let json = serde_json::to_string(&HostView::from(host)).unwrap();
        assert!(!json.contains("DO_NOT_EXPOSE"));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed.get("password").is_none());
        assert!(json.contains("\"hasPassword\":true"));
    }
}
