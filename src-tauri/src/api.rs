use crate::state::{ApiError, ApiResult, HostView, Runtime, Workspace};
use goshell_core::{AuthMethod, Host, SftpClient, Snippet, TransferProgress, Vault};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{State, ipc::Channel};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("task", "Operasi tidak dapat diselesaikan"))?
}

#[tauri::command]
pub fn app_status(state: State<'_, Runtime>) -> Value {
    json!({"version":env!("CARGO_PKG_VERSION"), "vaultExists":state.data_dir.join("vault.goshell").is_file(),
        "unlocked":state.work().is_ok(), "dataDir":state.data_dir.to_string_lossy(), "platform":std::env::consts::ARCH})
}

#[tauri::command]
pub async fn vault_open(
    state: State<'_, Runtime>,
    password: String,
    create: bool,
) -> ApiResult<()> {
    let _guard = state.lifecycle.lock().await;
    if state.work().is_ok() {
        return Err(ApiError::new("already_open", "Vault sudah terbuka"));
    }
    let path = state.data_dir.join("vault.goshell");
    let audit_dir = state.data_dir.join("audit");
    let password = Zeroizing::new(password);
    let vault = blocking(move || {
        let result = if create {
            Vault::create(path.to_string_lossy().into(), password.to_string())
        } else {
            Vault::unlock(path.to_string_lossy().into(), password.to_string())
        };
        result.map_err(|e| ApiError::new("vault", e.to_string()))
    })
    .await?;
    vault
        .enable_audit(audit_dir.to_string_lossy().into(), 12)
        .map_err(|e| ApiError::new("audit", e.to_string()))?;
    vault.clone().enable_known_hosts();
    *state.workspace.lock().unwrap() = Some(Arc::new(Workspace::new(vault)));
    Ok(())
}

#[tauri::command]
pub async fn vault_lock(state: State<'_, Runtime>) -> ApiResult<()> {
    let _guard = state.lifecycle.lock().await;
    state.close();
    Ok(())
}

#[tauri::command]
pub fn hosts_list(state: State<'_, Runtime>) -> ApiResult<Vec<HostView>> {
    Ok(state
        .work()?
        .vault
        .hosts()
        .into_iter()
        .map(HostView::from)
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostDraft {
    pub advanced: Option<HostAdvanced>,
    pub id: Option<String>,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub group: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub color: String,
    pub auth: AuthMethod,
    pub password: Option<String>,
    pub key_id: Option<String>,
    pub jump_host_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAdvanced {
    pub agent_forwarding: Option<bool>,
    pub x11_forwarding: Option<bool>,
    pub env: Vec<goshell_core::EnvVar>,
    pub startup_snippet: Option<String>,
    pub terminal_theme: Option<String>,
    pub os: Option<String>,
    pub proxy: Option<goshell_core::HostProxy>,
}

#[tauri::command]
pub async fn host_save(state: State<'_, Runtime>, draft: HostDraft) -> ApiResult<HostView> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        if draft.label.chars().count() > 128
            || draft.tags.len() > 20
            || draft.tags.iter().any(|t| t.chars().count() > 32)
            || draft.group.as_ref().is_some_and(|g| g.chars().count() > 64)
        {
            return Err(ApiError::new(
                "invalid",
                "Label, grup atau tag terlalu panjang",
            ));
        }
        let existing = draft
            .id
            .as_ref()
            .and_then(|id| work.vault.hosts().into_iter().find(|h| &h.id == id));
        if draft.id.as_deref().is_some_and(|id| !id.is_empty()) && existing.is_none() {
            return Err(ApiError::new("not_found", "Host telah dihapus"));
        }
        let mut host = existing.unwrap_or_else(|| Host {
            id: "".into(),
            hostname: "".into(),
            label: "".into(),
            group: None,
            tags: vec![],
            color: "#63d7b0".into(),
            port: 22,
            username: "root".into(),
            auth: AuthMethod::Password,
            password: None,
            key_id: None,
            agent_forwarding: false,
            x11_forwarding: false,
            startup_snippet: None,
            jump_host_id: None,
            proxy: None,
            env: vec![],
            charset: "UTF-8".into(),
            terminal_theme: None,
            icon: None,
            os: None,
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        });
        host.label = draft.label.trim().into();
        host.hostname = draft.hostname.trim().into();
        host.username = draft.username.trim().into();
        host.port = draft.port;
        host.group = draft
            .group
            .filter(|g| !g.trim().is_empty())
            .map(|g| g.trim().into());
        host.tags = draft
            .tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        if draft.color.len() == 7
            && draft.color.starts_with('#')
            && draft.color[1..].chars().all(|c| c.is_ascii_hexdigit())
        {
            host.color = draft.color;
        }
        if let Some(a) = draft.advanced {
            if a.env.len() > 32
                || a.env.iter().any(|e| {
                    e.name.is_empty()
                        || e.name.len() > 128
                        || e.value.len() > 4096
                        || e.name.contains('=')
                        || e.name.contains('\0')
                        || e.value.contains('\0')
                })
            {
                return Err(ApiError::new("invalid", "Variabel lingkungan tidak valid"));
            }
            if let Some(v) = a.agent_forwarding {
                host.agent_forwarding = v;
            }
            if let Some(v) = a.x11_forwarding {
                host.x11_forwarding = v;
            }
            host.env = a.env;
            host.startup_snippet = a.startup_snippet;
            host.terminal_theme = a.terminal_theme;
            host.os = a.os;
            let mut proxy = a.proxy;
            if let Some(p) = proxy.as_mut() {
                if p.password.is_none() {
                    p.password = host.proxy.as_ref().and_then(|p| p.password.clone());
                }
            }
            host.proxy = proxy;
        }
        host.auth = draft.auth;
        host.key_id = draft.key_id.filter(|v| !v.is_empty());
        if let Some(password) = draft.password {
            host.password = if password.is_empty() {
                None
            } else {
                Some(password)
            };
        }
        if host.auth != AuthMethod::Password {
            host.password = None;
        }
        host.jump_host_id = draft.jump_host_id.filter(|v| !v.is_empty());
        if host.jump_host_id.as_ref() == Some(&host.id) {
            return Err(ApiError::new(
                "invalid",
                "Jump host tidak boleh menunjuk dirinya sendiri",
            ));
        }
        if host.auth == AuthMethod::Key
            && !work
                .vault
                .keys()
                .iter()
                .any(|k| Some(&k.id) == host.key_id.as_ref())
        {
            return Err(ApiError::new(
                "missing_key",
                "Pilih SSH key terlebih dahulu",
            ));
        }
        let saved = work.vault.upsert_host(host).map_err(|e| work.error(e))?;
        Ok(HostView::from(saved))
    })
    .await
}

#[tauri::command]
pub async fn host_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        work.vault.delete_host(id).map_err(|e| work.error(e))
    })
    .await
}

fn key_view(k: goshell_core::SshKey) -> Value {
    json!({
        "id": k.id,
        "label": k.label,
        "keyType": k.key_type,
        "fingerprint": k.fingerprint,
        "publicKey": k.public_key,
        "teamId": k.team_id,
        "proposedTeamId": k.proposed_team_id,
        "origin": k.origin,
        "stripSecrets": k.strip_secrets,
    })
}
#[tauri::command]
pub fn keys_list(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    Ok(state
        .work()?
        .vault
        .keys()
        .into_iter()
        .map(key_view)
        .collect())
}

#[tauri::command]
pub async fn key_generate(state: State<'_, Runtime>, label: String) -> ApiResult<Value> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        work.vault
            .generate_key(label)
            .map(key_view)
            .map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub async fn key_import(
    state: State<'_, Runtime>,
    label: String,
    passphrase: Option<String>,
) -> ApiResult<Option<Value>> {
    let work = state.work()?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Impor private key OpenSSH")
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    blocking(move || {
        work.check()?;
        if fs::metadata(&path)?.len() > 1024 * 1024 {
            return Err(ApiError::new("limit", "Berkas key terlalu besar"));
        }
        let pem = Zeroizing::new(fs::read_to_string(path)?);
        work.vault
            .import_key(label, pem.to_string(), passphrase)
            .map(key_view)
            .map(Some)
            .map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub async fn key_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        work.vault.delete_key(id).map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub fn known_hosts_list(state: State<'_, Runtime>) -> ApiResult<Value> {
    let work = state.work()?;
    Ok(json!(work.vault.known_hosts()))
}

#[tauri::command]
pub async fn known_host_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        work.vault.delete_known_host(id).map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub async fn trust_host(state: State<'_, Runtime>, token: String) -> ApiResult<()> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        let pending = work
            .pending
            .lock()
            .unwrap()
            .remove(&token)
            .ok_or_else(|| ApiError::new("expired", "Permintaan fingerprint sudah berakhir"))?;
        if pending.created.elapsed() > Duration::from_secs(120) {
            return Err(ApiError::new("expired", "Verifikasi ulang koneksi"));
        }
        goshell_core::known_hosts_trust(pending.host, pending.port, pending.key)
            .map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub fn snippets_list(state: State<'_, Runtime>) -> ApiResult<Vec<Snippet>> {
    Ok(state.work()?.vault.snippets())
}

#[tauri::command]
pub async fn snippet_save(
    state: State<'_, Runtime>,
    id: String,
    label: String,
    command: String,
) -> ApiResult<Snippet> {
    let work = state.work()?;
    if label.trim().is_empty()
        || label.len() > 256
        || command.is_empty()
        || command.len() > 64 * 1024
    {
        return Err(ApiError::new(
            "invalid",
            "Isi nama dan perintah; maksimal 64 KiB",
        ));
    }
    blocking(move || {
        work.check()?;
        let existing = work.vault.snippets().into_iter().find(|s| s.id == id);
        if !id.is_empty() && existing.is_none() {
            return Err(ApiError::new("not_found", "Snippet telah dihapus"));
        }
        work.vault
            .upsert_snippet(Snippet {
                id,
                label,
                command,
                team_id: existing.as_ref().and_then(|s| s.team_id.clone()),
                proposed_team_id: existing.as_ref().and_then(|s| s.proposed_team_id.clone()),
                origin: existing.as_ref().and_then(|s| s.origin.clone()),
                strip_secrets: existing.as_ref().is_some_and(|s| s.strip_secrets),
                updated_at: 0,
                deleted: false,
            })
            .map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub async fn snippet_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        work.vault.delete_snippet(id).map_err(|e| work.error(e))
    })
    .await
}

#[tauri::command]
pub async fn audit_list(state: State<'_, Runtime>) -> ApiResult<Value> {
    let work = state.work()?;
    blocking(move || {
        work.check()?;
        let report = work.vault.audit_entries(0, i64::MAX).map_err(|e| work.error(e))?;
        Ok(json!({"verified":report.verified,"problems":report.problems,"entries":report.entries.into_iter().rev().take(500).collect::<Vec<_>>()}))
    }).await
}

#[tauri::command]
pub async fn vault_backup(state: State<'_, Runtime>) -> ApiResult<Option<String>> {
    let work = state.work()?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Simpan cadangan vault terenkripsi")
        .set_file_name("goshell-backup.goshell")
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    let active = state.data_dir.join("vault.goshell");
    blocking(move || {
        work.check()?;
        if path == active {
            return Err(ApiError::new(
                "invalid",
                "Pilih lokasi cadangan yang berbeda",
            ));
        }
        fs::write(
            &path,
            work.vault.encrypted_blob().map_err(|e| work.error(e))?,
        )?;
        Ok(Some(path.to_string_lossy().into()))
    })
    .await
}

#[tauri::command]
pub async fn vault_import(state: State<'_, Runtime>, password: String) -> ApiResult<bool> {
    let _guard = state.lifecycle.lock().await;
    if state.data_dir.join("vault.goshell").exists() {
        return Err(ApiError::new(
            "exists",
            "Vault lokal sudah ada. Impor tidak akan menimpanya.",
        ));
    }
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Pilih salinan vault GoShell")
        .add_filter("GoShell vault", &["goshell"])
        .pick_file()
        .await
    else {
        return Ok(false);
    };
    let source = file.path().to_owned();
    let destination = state.data_dir.join("vault.goshell");
    let password = Zeroizing::new(password);
    blocking(move || {
        if fs::metadata(&source)?.len() > 64 * 1024 * 1024 {
            return Err(ApiError::new("limit", "Vault melebihi 64 MiB"));
        }
        let temporary = destination.with_extension(format!("{}.import", uuid::Uuid::new_v4()));
        fs::copy(source, &temporary)?;
        let checked = Vault::unlock(temporary.to_string_lossy().into(), password.to_string());
        match checked {
            Ok(vault) => {
                drop(vault);
                if let Err(e) = fs::rename(&temporary, &destination) {
                    let _ = fs::remove_file(temporary);
                    return Err(e.into());
                }
            }
            Err(e) => {
                let _ = fs::remove_file(temporary);
                return Err(ApiError::new("vault", e.to_string()));
            }
        }
        Ok(true)
    })
    .await
}

#[tauri::command]
pub async fn vault_change_password(
    state: State<'_, Runtime>,
    old_password: String,
    new_password: String,
) -> ApiResult<Value> {
    let _lifecycle = state.lifecycle.lock().await;
    let work = state.work()?;
    if !work.terminals.lock().unwrap().is_empty() || !work.transfers.lock().unwrap().is_empty() {
        return Err(ApiError::new(
            "busy",
            "Tutup sesi dan tunggu transfer selesai sebelum mengganti password",
        ));
    }
    let old = Zeroizing::new(old_password);
    let new = Zeroizing::new(new_password);
    let _cloud_guard = state.cloud_gate.lock().await;
    let providers = crate::cloud::providers(&state.data_dir).await?;
    // Nama yang sama dengan isi `SyncReport::pushed`
    let names: Vec<&str> = providers
        .iter()
        .map(|p| match p {
            goshell_core::CloudProvider::Nextcloud { .. } => "GoCloud",
            goshell_core::CloudProvider::GoogleDrive { .. } => "Google Drive",
        })
        .collect();
    let report = work
        .vault
        .clone()
        .change_password_synced(old.to_string(), new.to_string(), providers)
        .await
        .map_err(|e| work.error(e))?;
    // Password sudah terganti: kegagalan di sini dilaporkan, bukan dijadikan galat yang menutupi hasilnya
    let hello_failed = crate::hello::forget_file(&state.data_dir).is_err();
    let left: Vec<&str> = names
        .into_iter()
        .filter(|n| !report.pushed.iter().any(|p| p == n))
        .collect();
    Ok(json!({"localChanged": report.local_changed, "notPushed": left, "helloFailed": hello_failed}))
}

#[tauri::command]
pub async fn sftp_open(state: State<'_, Runtime>, host_id: String) -> ApiResult<Value> {
    let work = state.work()?;
    if work.sftp.lock().unwrap().len() >= 8 {
        return Err(ApiError::new("limit", "Batas delapan sesi SFTP tercapai"));
    }
    let target = work.target(&host_id)?;
    let client = tokio::select! {
        _ = work.cancel.cancelled() => return Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(240), SftpClient::connect(target)) => r.map_err(|_| ApiError::new("timeout", "SFTP tidak merespons"))?.map_err(|e| work.error(e))?,
    };
    let home = client.home().await.map_err(|e| work.error(e))?;
    let id = uuid::Uuid::new_v4().to_string();
    {
        let mut entries = work.sftp.lock().unwrap();
        if work.cancel.is_cancelled() {
            drop(entries);
            client.close().await;
            return Err(ApiError::locked());
        }
        entries.insert(id.clone(), client);
        work.sftp_hosts.lock().unwrap().insert(id.clone(), host_id);
    }
    Ok(json!({"id":id,"home":home}))
}

fn sftp(work: &Workspace, id: &str) -> ApiResult<Arc<SftpClient>> {
    work.check()?;
    work.sftp
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi SFTP sudah ditutup"))
}

#[tauri::command]
pub async fn sftp_list(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
) -> ApiResult<Value> {
    let work = state.work()?;
    let client = sftp(&work, &session_id)?;
    let entries = tokio::select! {
        _ = work.cancel.cancelled() => return Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(20), client.list(path)) => r.map_err(|_| ApiError::new("timeout", "Daftar direktori tidak merespons"))?.map_err(|e| work.error(e))?,
    };
    Ok(Value::Array(entries.into_iter().take(20000).map(|e| json!({"name":e.name,"path":e.path,"isDir":e.is_dir,"isSymlink":e.is_symlink,"size":e.size,"modified":e.modified,"permissions":e.permissions})).collect()))
}

#[tauri::command]
pub async fn sftp_mkdir(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
) -> ApiResult<()> {
    let work = state.work()?;
    let client = sftp(&work, &session_id)?;
    client.mkdir(path).await.map_err(|e| work.error(e))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferEvent {
    id: String,
    done: u64,
    total: u64,
    file: String,
}
struct Progress {
    id: String,
    cancel: CancellationToken,
    output: Channel<TransferEvent>,
    last: AtomicU64,
}
impl TransferProgress for Progress {
    fn on_progress(&self, done: u64, total: u64, file: String) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let last = self.last.load(Ordering::Relaxed);
        if done == 0 || done >= total || now.saturating_sub(last) >= 100 {
            self.last.store(now, Ordering::Relaxed);
            if self
                .output
                .send(TransferEvent {
                    id: self.id.clone(),
                    done,
                    total,
                    file,
                })
                .is_err()
            {
                self.cancel.cancel();
            }
        }
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

#[tauri::command]
pub async fn sftp_upload(
    state: State<'_, Runtime>,
    session_id: String,
    remote_dir: String,
    source: Option<String>,
    root_id: Option<String>,
    folder: Option<bool>,
    transfer_id: String,
    output: Channel<TransferEvent>,
) -> ApiResult<bool> {
    let work = state.work()?;
    let client = sftp(&work, &session_id)?;
    let folder = folder.unwrap_or(false);
    let path = if let Some(source) = source {
        let original = std::path::Path::new(&source);
        if fs::symlink_metadata(original)?.file_type().is_symlink() {
            return Err(ApiError::new("invalid", "Symlink tidak diunggah"));
        }
        crate::files::local_path(
            &work,
            root_id
                .as_deref()
                .ok_or_else(|| ApiError::new("scope", "Pilih folder lokal terlebih dahulu"))?,
            &source,
        )?
    } else {
        let dialog = rfd::AsyncFileDialog::new().set_title(if folder {
            "Unggah folder ke SFTP"
        } else {
            "Unggah berkas ke SFTP"
        });
        let picked = if folder {
            dialog.pick_folder().await
        } else {
            dialog.pick_file().await
        };
        let Some(file) = picked else {
            return Ok(false);
        };
        file.path().to_owned()
    };
    work.check()?;
    let metadata = fs::symlink_metadata(&path)?;
    if folder && !metadata.is_dir() || !folder && !metadata.is_file() {
        return Err(ApiError::new(
            "invalid",
            "Jenis item berubah; pilih kembali berkas atau folder",
        ));
    }
    let cancel = work.cancel.child_token();
    work.transfers
        .lock()
        .unwrap()
        .insert(transfer_id.clone(), cancel.clone());
    let progress = Arc::new(Progress {
        id: transfer_id.clone(),
        cancel: cancel.clone(),
        output,
        last: AtomicU64::new(0),
    });
    let result = if folder {
        client
            .upload_tree(path.to_string_lossy().into(), remote_dir, progress)
            .await
    } else {
        client
            .upload_file(path.to_string_lossy().into(), remote_dir, progress)
            .await
    }
    .map_err(|e| work.error(e));
    work.transfers.lock().unwrap().remove(&transfer_id);
    result.map(|_| true)
}

#[tauri::command]
pub async fn sftp_download(
    state: State<'_, Runtime>,
    session_id: String,
    remote: String,
    folder: Option<bool>,
    transfer_id: String,
    output: Channel<TransferEvent>,
) -> ApiResult<bool> {
    let work = state.work()?;
    let client = sftp(&work, &session_id)?;
    let name = remote
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("download");
    let folder = folder.unwrap_or(false);
    let dialog = rfd::AsyncFileDialog::new()
        .set_title(if folder {
            "Pilih folder tujuan unduhan SFTP"
        } else {
            "Simpan berkas dari SFTP"
        })
        .set_file_name(name);
    let picked = if folder {
        dialog.pick_folder().await
    } else {
        dialog.save_file().await
    };
    let Some(file) = picked else {
        return Ok(false);
    };
    work.check()?;
    let path = file.path().to_owned();
    let cancel = work.cancel.child_token();
    work.transfers
        .lock()
        .unwrap()
        .insert(transfer_id.clone(), cancel.clone());
    let progress = Arc::new(Progress {
        id: transfer_id.clone(),
        cancel: cancel.clone(),
        output,
        last: AtomicU64::new(0),
    });
    // Cancellation is observed by the transfer loop so it can remove its partial file.
    let result = if folder {
        client
            .download_tree(remote, path.to_string_lossy().into(), progress)
            .await
    } else {
        client
            .download_file(remote, path.to_string_lossy().into(), progress)
            .await
    }
    .map_err(|e| work.error(e));
    work.transfers.lock().unwrap().remove(&transfer_id);
    result.map(|_| true)
}

#[tauri::command]
pub async fn sftp_relay_transfer(
    state: State<'_, Runtime>,
    source_session_id: String,
    source_path: String,
    target_session_id: String,
    target_dir: String,
    folder: Option<bool>,
    transfer_id: String,
    output: Channel<TransferEvent>,
) -> ApiResult<bool> {
    let work = state.work()?;
    if source_session_id == target_session_id {
        return Err(ApiError::new(
            "invalid",
            "Sesi server sumber dan tujuan tidak boleh sama",
        ));
    }
    let src_client = sftp(&work, &source_session_id)?;
    let dst_client = sftp(&work, &target_session_id)?;
    let is_folder = folder.unwrap_or(false);

    let name = source_path
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .ok_or_else(|| ApiError::new("invalid", "Nama berkas/folder sumber tidak valid"))?
        .to_string();
    // Diperiksa sebelum mengunduh: tujuan yang sudah ada tidak pernah ditimpa
    if dst_client
        .list(target_dir.clone())
        .await
        .map_err(|e| work.error(e))?
        .iter()
        .any(|e| e.name == name)
    {
        return Err(ApiError::new(
            "invalid",
            format!("\"{name}\" sudah ada di server tujuan dan tidak ditimpa. Ganti namanya atau pilih folder lain."),
        ));
    }

    let relay_root = state
        .data_dir
        .join("sftp-relay")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&relay_root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&relay_root, fs::Permissions::from_mode(0o700));
    }

    let local_stage = relay_root.join(&name);
    let cancel = work.cancel.child_token();
    work.transfers
        .lock()
        .unwrap()
        .insert(transfer_id.clone(), cancel.clone());

    let p_down = Arc::new(Progress {
        id: transfer_id.clone(),
        cancel: cancel.clone(),
        output: output.clone(),
        last: AtomicU64::new(0),
    });

    let dl_res = if is_folder {
        src_client
            .download_tree(
                source_path.clone(),
                relay_root.to_string_lossy().into(),
                p_down,
            )
            .await
    } else {
        src_client
            .download_file(
                source_path.clone(),
                local_stage.to_string_lossy().into(),
                p_down,
            )
            .await
    }
    .map_err(|e| work.error(e));

    let final_res = match dl_res {
        Err(e) => Err(e),
        Ok(_) => {
            let p_up = Arc::new(Progress {
                id: transfer_id.clone(),
                cancel: cancel.clone(),
                output,
                last: AtomicU64::new(0),
            });
            if is_folder {
                dst_client
                    .upload_tree(
                        local_stage.to_string_lossy().into(),
                        target_dir.clone(),
                        p_up,
                    )
                    .await
            } else {
                dst_client
                    .upload_file(
                        local_stage.to_string_lossy().into(),
                        target_dir.clone(),
                        p_up,
                    )
                    .await
            }
            .map_err(|e| work.error(e))
        }
    };

    work.transfers.lock().unwrap().remove(&transfer_id);
    let _ = fs::remove_dir_all(&relay_root);
    work.vault.audit(
        "sftp.relay".into(),
        name,
        format!("{source_path} -> {target_dir}"),
        final_res.is_ok(),
    );
    final_res.map(|_| true)
}

#[tauri::command]
pub async fn sftp_close(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let work = state.work()?;
    work.sftp_hosts.lock().unwrap().remove(&session_id);
    let client = work.sftp.lock().unwrap().remove(&session_id);
    if let Some(client) = client {
        let _ = tokio::time::timeout(Duration::from_secs(2), client.close()).await;
    }
    Ok(())
}

#[tauri::command]
pub fn transfer_cancel(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let work = state.work()?;
    if let Some(token) = work.transfers.lock().unwrap().get(&id) {
        token.cancel();
    }
    Ok(())
}

#[tauri::command]
pub async fn database_open(state: State<'_, Runtime>) -> ApiResult<Option<Value>> {
    let work = state.work()?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Buka database SQLite dalam mode baca saja")
        .add_filter("SQLite", &["sqlite", "sqlite3", "db"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    blocking(move || {
        work.check()?;
        let conn = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(2))?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut entries = work.databases.lock().unwrap();
        work.check()?;
        entries.insert(id.clone(), Arc::new(Mutex::new(conn)));
        Ok(Some(
            json!({"id":id,"name":path.file_name().unwrap_or_default().to_string_lossy()}),
        ))
    })
    .await
}

#[tauri::command]
pub async fn database_query(
    state: State<'_, Runtime>,
    database_id: String,
    sql: String,
) -> ApiResult<Value> {
    let work = state.work()?;
    let database = work
        .databases
        .lock()
        .unwrap()
        .get(&database_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Database sudah ditutup"))?;
    blocking(move || {
        work.check()?;
        if sql.len() > 64 * 1024 { return Err(ApiError::new("limit", "Query terlalu panjang")); }
        let first = sql.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        if !["SELECT", "WITH", "EXPLAIN"].contains(&first.as_str()) { return Err(ApiError::new("read_only", "Mode baca saja menerima SELECT, WITH dan EXPLAIN")); }
        let mut conn = database.lock().unwrap();
        let start = Instant::now();
        let cancel = work.cancel.clone();
        conn.progress_handler(1000, Some(move || cancel.is_cancelled() || start.elapsed() > Duration::from_secs(5)))?;
        let result = (|| -> ApiResult<Value> {
            let mut stmt = conn.prepare(&sql)?;
            if !stmt.readonly() { return Err(ApiError::new("read_only", "Perubahan database tidak diizinkan")); }
            let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
            let count = columns.len();
            if count > 256 { return Err(ApiError::new("limit", "Hasil query maksimal 256 kolom")); }
            let mut rows = stmt.query([])?;
            let mut values = Vec::new(); let mut limited = false;
            let mut result_bytes = 0usize;
            'query: while let Some(row) = rows.next()? {
                if values.len() >= 1000 { limited = true; break; }
                let mut cells = Vec::new();
                for col in 0..count {
                    use rusqlite::types::ValueRef;
                    let cell = match row.get_ref(col)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(v) => json!(v.to_string()),
                        ValueRef::Real(v) => json!(v.to_string()),
                        ValueRef::Text(v) => json!(String::from_utf8_lossy(v).chars().take(16384).collect::<String>()),
                        ValueRef::Blob(v) => json!(format!("[BLOB {} bytes]", v.len())),
                    };
                    result_bytes += cell.as_str().map(str::len).unwrap_or(4);
                    if result_bytes > 8 * 1024 * 1024 { limited = true; break 'query; }
                    cells.push(cell);
                }
                values.push(cells);
            }
            Ok(json!({"columns":columns,"rows":values,"limited":limited,"elapsedMs":start.elapsed().as_millis()}))
        })();
        conn.progress_handler(0, None::<fn() -> bool>)?;
        result
    }).await
}

#[tauri::command]
pub fn database_close(state: State<'_, Runtime>, database_id: String) -> ApiResult<()> {
    state.work()?.databases.lock().unwrap().remove(&database_id);
    Ok(())
}

async fn verify_reveal_password(
    state: &Runtime,
    vault: std::sync::Arc<goshell_core::Vault>,
    master_password: String,
    target: String,
) -> ApiResult<()> {
    {
        let mut guard = state.reveal_guard.lock().unwrap();
        if let Some(until) = guard.1 {
            let now = std::time::Instant::now();
            if now < until {
                let secs = (until - now).as_secs().max(1);
                return Err(ApiError::new(
                    "rate_limit",
                    format!("Terlalu banyak percobaan salah. Coba lagi dalam {secs} detik."),
                ));
            }
            guard.0 = 0;
            guard.1 = None;
        }
    }
    let pw = Zeroizing::new(master_password);
    let v_clone = vault.clone();
    let ok = blocking(move || Ok(v_clone.verify_password(pw.to_string()))).await?;
    if !ok {
        let mut guard = state.reveal_guard.lock().unwrap();
        guard.0 = guard.0.saturating_add(1);
        let msg = if guard.0 >= 5 {
            guard.1 = Some(std::time::Instant::now() + Duration::from_secs(30));
            "Master password salah 5×. Tunggu 30 detik sebelum mencoba lagi."
        } else {
            "Master password tidak cocok"
        };
        vault.audit("secret.reveal".into(), target, msg.into(), false);
        return Err(ApiError::new("auth", msg));
    }
    {
        let mut guard = state.reveal_guard.lock().unwrap();
        guard.0 = 0;
        guard.1 = None;
    }
    vault.audit(
        "secret.reveal".into(),
        target,
        "Kata sandi ditampilkan".into(),
        true,
    );
    Ok(())
}

#[tauri::command]
pub async fn vault_reveal_host_password(
    state: State<'_, Runtime>,
    host_id: String,
    master_password: String,
) -> ApiResult<String> {
    let w = state.work()?;
    verify_reveal_password(
        &state,
        w.vault.clone(),
        master_password,
        format!("host:{host_id}"),
    )
    .await?;
    let host = w
        .vault
        .hosts()
        .into_iter()
        .find(|h| h.id == host_id)
        .ok_or_else(|| ApiError::new("not_found", "Host tidak ditemukan"))?;
    let secret = host
        .password
        .filter(|p| !p.is_empty())
        .ok_or_else(|| ApiError::new("empty", "Host ini tidak menyimpan password"))?;
    Ok(secret)
}

#[tauri::command]
pub async fn vault_reveal_db_password(
    state: State<'_, Runtime>,
    db_id: String,
    master_password: String,
) -> ApiResult<String> {
    let w = state.work()?;
    verify_reveal_password(
        &state,
        w.vault.clone(),
        master_password,
        format!("db:{db_id}"),
    )
    .await?;
    let conn = w
        .vault
        .databases()
        .into_iter()
        .find(|c| c.id == db_id)
        .ok_or_else(|| ApiError::new("not_found", "Koneksi database tidak ditemukan"))?;
    let secret = conn
        .password
        .filter(|p| !p.is_empty())
        .ok_or_else(|| ApiError::new("empty", "Koneksi database ini tidak menyimpan password"))?;
    Ok(secret)
}

#[derive(Default)]
struct SshConfigBlock {
    aliases: Vec<String>,
    hostname: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    proxy_jump: Option<String>,
}

fn parse_ssh_config_text(text: &str) -> Vec<SshConfigBlock> {
    let mut blocks: Vec<SshConfigBlock> = Vec::new();
    let mut cur: Option<SshConfigBlock> = None;
    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let key = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let val = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('=')
            .trim();
        if val.is_empty() {
            continue;
        }
        match key.as_str() {
            "host" => {
                if let Some(b) = cur.take() {
                    blocks.push(b);
                }
                let aliases: Vec<String> = val
                    .split_whitespace()
                    .filter(|a| !a.contains('*') && !a.contains('?') && !a.starts_with('!'))
                    .map(|a| a.to_string())
                    .collect();
                if !aliases.is_empty() {
                    cur = Some(SshConfigBlock {
                        aliases,
                        ..Default::default()
                    });
                }
            }
            "hostname" => {
                if let Some(b) = cur.as_mut() {
                    b.hostname = Some(val.trim_matches('"').to_string());
                }
            }
            "port" => {
                if let Some(b) = cur.as_mut() {
                    if let Ok(p) = val.parse::<u16>() {
                        if p > 0 {
                            b.port = Some(p);
                        }
                    }
                }
            }
            "user" => {
                if let Some(b) = cur.as_mut() {
                    b.user = Some(val.trim_matches('"').to_string());
                }
            }
            "proxyjump" => {
                if let Some(b) = cur.as_mut() {
                    b.proxy_jump = Some(val.trim_matches('"').to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(b) = cur.take() {
        blocks.push(b);
    }
    blocks
}

#[tauri::command]
pub async fn ssh_import_config(state: State<'_, Runtime>, custom_file: bool) -> ApiResult<Value> {
    let w = state.work()?;
    let path = if custom_file {
        let Some(f) = rfd::AsyncFileDialog::new()
            .set_title("Pilih berkas konfigurasi SSH (config)")
            .pick_file()
            .await
        else {
            return Ok(json!({"cancelled": true, "imported": 0, "skipped": 0}));
        };
        f.path().to_path_buf()
    } else {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| ApiError::new("not_found", "Direktori HOME tidak ditemukan"))?;
        let p = home.join(".ssh").join("config");
        if !p.is_file() {
            return Err(ApiError::new(
                "not_found",
                "Berkas ~/.ssh/config tidak ditemukan. Gunakan pilihan berkas kustom jika ada di lokasi lain.",
            ));
        }
        p
    };
    let meta = fs::metadata(&path)?;
    if meta.len() > 2 * 1024 * 1024 {
        return Err(ApiError::new(
            "limit",
            "Berkas konfigurasi SSH terlalu besar",
        ));
    }
    let text = fs::read_to_string(&path)?;
    let blocks = parse_ssh_config_text(&text);
    let existing = w.vault.hosts();
    let default_user = std::env::var("USER").unwrap_or_else(|_| "root".into());
    let mut imported = 0usize;
    let mut skipped = 0usize;

    for b in blocks {
        for alias in b.aliases {
            let hostname = b.hostname.clone().unwrap_or_else(|| alias.clone());
            let port = b.port.unwrap_or(22);
            let username = b.user.clone().unwrap_or_else(|| default_user.clone());
            let dup = existing.iter().any(|h| {
                h.hostname.eq_ignore_ascii_case(&hostname)
                    && h.port == port
                    && h.username == username
            });
            if dup {
                skipped += 1;
                continue;
            }
            let host = Host {
                id: String::new(),
                label: alias.clone(),
                hostname,
                port,
                username,
                auth: AuthMethod::Agent,
                password: None,
                key_id: None,
                group: Some("Impor SSH".into()),
                tags: vec!["ssh-config".into()],
                color: "#5B9CF5".into(),
                jump_host_id: None,
                proxy: None,
                os: Some("Linux".into()),
                agent_forwarding: false,
                x11_forwarding: false,
                env: vec![],
                startup_snippet: None,
                terminal_theme: None,
                charset: "UTF-8".into(),
                icon: None,
                team_id: None,
                proposed_team_id: None,
                origin: None,
                strip_secrets: false,
                updated_at: 0,
                deleted: false,
            };
            if w.vault.upsert_host(host).is_ok() {
                imported += 1;
            } else {
                skipped += 1;
            }
        }
    }
    Ok(json!({
        "cancelled": false,
        "imported": imported,
        "skipped": skipped,
        "source": path.to_string_lossy(),
    }))
}

/// Nama antarmuka jaringan yang lazim dipakai klien VPN (Linux: tun/wg/ppp/…; macOS: utun/ipsec/ppp).
fn is_vpn_interface(name: &str) -> bool {
    [
        "tun", "utun", "ipsec", "wg", "ppp", "gpd", "tailscale", "zt", "nordlynx", "proton",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// macOS tidak punya `/sys/class/net`: daftar antarmuka dari `getifaddrs`. Hanya antarmuka UP yang punya alamat
/// IPv4 yang dihitung, karena macOS selalu memasang beberapa `utun` milik sistem (iCloud Private Relay, Continuity)
/// yang hanya ber-IPv6 link-local.
#[cfg(target_os = "macos")]
fn macos_vpn_interfaces() -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 {
            return Vec::new();
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            cur = ifa.ifa_next;
            if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() {
                continue;
            }
            let flags = ifa.ifa_flags as libc::c_uint;
            let want = (libc::IFF_UP | libc::IFF_RUNNING) as libc::c_uint;
            if flags & want != want || (*ifa.ifa_addr).sa_family as libc::c_int != libc::AF_INET {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(ifa.ifa_name)
                .to_string_lossy()
                .into_owned();
            if is_vpn_interface(&name) {
                found.insert(name);
            }
        }
        libc::freeifaddrs(ifap);
    }
    found.into_iter().collect()
}

#[tauri::command]
pub fn vpn_status() -> ApiResult<Value> {
    #[cfg(target_os = "macos")]
    let active_ifaces = macos_vpn_interfaces();
    #[cfg(not(target_os = "macos"))]
    let mut active_ifaces = Vec::new();
    #[cfg(not(target_os = "macos"))]
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_vpn_interface(&name) {
                continue;
            }
            let oper = fs::read_to_string(e.path().join("operstate"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            // Interface tun/wg sering berstatus "unknown" saat aktif (UP) di kernel Linux
            if oper == "up" || oper == "unknown" {
                active_ifaces.push(name);
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    active_ifaces.sort();
    Ok(json!({
        "active": !active_ifaces.is_empty(),
        "interfaces": active_ifaces,
    }))
}

#[tauri::command]
pub async fn clipboard_write(text: String) -> ApiResult<()> {
    if text.len() > 1024 * 1024 {
        return Err(ApiError::new(
            "clipboard",
            "Teks salinan melebihi batas 1 MiB",
        ));
    }
    blocking(move || {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut candidates: Vec<(&str, &[&str])> = Vec::new();
        if cfg!(target_os = "macos") {
            candidates.push(("/usr/bin/pbcopy", &[]));
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            candidates.push(("wl-copy", &[]));
        }
        if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
            candidates.push(("xclip", &["-selection", "clipboard"]));
            candidates.push(("xsel", &["--clipboard", "--input"]));
        }
        if std::path::Path::new("/mnt/c/Windows/System32/clip.exe").is_file() {
            candidates.push(("/mnt/c/Windows/System32/clip.exe", &[]));
        }
        for (bin, args) in candidates {
            let mut cmd = Command::new(bin);
            utf8_locale(&mut cmd, bin);
            let Ok(mut child) = cmd
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
        Err(ApiError::new(
            "clipboard",
            if cfg!(target_os = "macos") {
                "Clipboard macOS (pbcopy) tidak dapat dipakai"
            } else {
                "Utilitas clipboard Linux (wl-copy / xclip) tidak tersedia"
            },
        ))
    })
    .await
}

/// `pbcopy`/`pbpaste` menafsirkan byte menurut locale; aplikasi GUI macOS sering berjalan tanpa `LANG`, sehingga
/// teks non-ASCII rusak. Paksa UTF-8 hanya untuk kedua utilitas itu.
fn utf8_locale(cmd: &mut std::process::Command, bin: &str) {
    if bin.starts_with("/usr/bin/pb") {
        cmd.env("LANG", "en_US.UTF-8").env("LC_CTYPE", "UTF-8");
    }
}

#[tauri::command]
pub async fn clipboard_read() -> ApiResult<String> {
    let task = blocking(move || {
        use std::process::{Command, Stdio};

        let mut candidates: Vec<(&str, &[&str])> = Vec::new();
        if cfg!(target_os = "macos") {
            candidates.push(("/usr/bin/pbpaste", &[]));
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            candidates.push(("wl-paste", &["--no-newline"]));
        }
        if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
            candidates.push(("xclip", &["-selection", "clipboard", "-o"]));
            candidates.push(("xsel", &["--clipboard", "--output"]));
        }
        for (bin, args) in candidates {
            let mut cmd = Command::new(bin);
            utf8_locale(&mut cmd, bin);
            let Ok(out) = cmd
                .args(args)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
            else {
                continue;
            };
            if out.status.success() {
                if out.stdout.len() > 1024 * 1024 {
                    return Err(ApiError::new(
                        "clipboard",
                        "Isi clipboard melebihi 1 MiB. Gunakan SFTP untuk berkas.",
                    ));
                }
                return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
            }
        }
        Err(ApiError::new(
            "clipboard",
            "Clipboard kosong atau utilitas clipboard (wl-paste / xclip) tidak tersedia",
        ))
    });
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .map_err(|_| ApiError::new("clipboard", "Pembacaan clipboard habis waktu"))?
}

#[tauri::command]
pub async fn open_external(url: String) -> ApiResult<()> {
    let parsed =
        tauri::Url::parse(&url).map_err(|_| ApiError::new("invalid_url", "Alamat tidak valid"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(ApiError::new(
            "invalid_url",
            "Hanya tautan HTTP dan HTTPS tanpa kredensial yang dapat dibuka",
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let is_wsl = std::env::var_os("WSL_DISTRO_NAME").is_some()
            || std::env::var_os("WSL_INTEROP").is_some()
            || std::path::Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists();
        if is_wsl {
            let rundll = std::path::Path::new("/mnt/c/Windows/System32/rundll32.exe");
            if rundll.is_file() {
                std::process::Command::new(rundll)
                    .args(["url.dll,FileProtocolHandler", parsed.as_str()])
                    .spawn()?;
                return Ok(());
            }
            if std::process::Command::new("wslview")
                .arg(parsed.as_str())
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
        std::process::Command::new("xdg-open")
            .arg(parsed.as_str())
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(parsed.as_str())
            .spawn()?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        std::process::Command::new(Path::new(&system).join("System32/rundll32.exe"))
            .args(["url.dll,FileProtocolHandler", parsed.as_str()])
            .creation_flags(0x08000000)
            .spawn()?;
    }
    Ok(())
}

#[tauri::command]
pub fn logs_list(state: State<'_, Runtime>) -> ApiResult<Vec<goshell_core::SessionLog>> {
    Ok(state.work()?.vault.logs())
}
#[tauri::command]
pub fn host_duplicate(state: State<'_, Runtime>, id: String) -> ApiResult<HostView> {
    let w = state.work()?;
    let mut host = w
        .vault
        .hosts()
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| ApiError::new("not_found", "Host tidak ditemukan"))?;
    host.id = String::new();
    host.label = format!("{} (salinan)", host.label);
    host.team_id = None;
    host.proposed_team_id = None;
    host.origin = None;
    host.strip_secrets = false;
    w.vault
        .upsert_host(host)
        .map(HostView::from)
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn sftp_read_text(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
) -> ApiResult<String> {
    let w = state.work()?;
    let c = sftp(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = c.read_text(path, 1024 * 1024) => r.map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn sftp_write_text(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
    content: String,
) -> ApiResult<()> {
    let w = state.work()?;
    let c = sftp(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = c.write_text(path, content) => r.map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn server_check_updates(
    state: State<'_, Runtime>,
    host_id: String,
) -> ApiResult<goshell_core::ServerUpdateInfo> {
    let w = state.work()?;
    // Server bukan Linux/Unix (Windows, RouterOS, Cisco IOS, FortiOS, JunOS) dilewati tanpa login SSH
    let os = w
        .vault
        .hosts()
        .into_iter()
        .find(|h| h.id == host_id)
        .and_then(|h| h.os);
    if goshell_core::ai::policy::unsupported_os(os.as_deref()).is_some() {
        return Err(ApiError::new(
            "unsupported",
            "Dilewati: server bukan Linux/Unix, cek update paket tidak didukung. Tidak ada login ke server.",
        ));
    }
    let target = w.target(&host_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = goshell_core::check_server_updates(target) => r.map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, Runtime>,
    session_id: String,
    from: String,
    to: String,
) -> ApiResult<()> {
    let w = state.work()?;
    let c = sftp(&w, &session_id)?;
    tokio::select! {_=w.cancel.cancelled()=>Err(ApiError::locked()),r=c.rename(from,to)=>r.map_err(|e|w.error(e))}
}
#[tauri::command]
pub async fn sftp_chmod(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
    mode: u32,
) -> ApiResult<()> {
    let w = state.work()?;
    sftp(&w, &session_id)?
        .chmod(path, mode)
        .await
        .map_err(|e| w.error(e))
}
#[tauri::command]
pub async fn sftp_remove(
    state: State<'_, Runtime>,
    session_id: String,
    path: String,
) -> ApiResult<()> {
    let w = state.work()?;
    if path == "/" || path.trim().is_empty() || path.split('/').any(|p| p == ".." || p == ".") {
        return Err(ApiError::new("invalid", "Path penghapusan tidak valid"));
    }
    let c = sftp(&w, &session_id)?;
    tokio::select! {_=w.cancel.cancelled()=>Err(ApiError::locked()),r=c.remove(path)=>r.map_err(|e|w.error(e))}
}
