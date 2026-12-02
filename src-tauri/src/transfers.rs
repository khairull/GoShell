//! Durable per-vault queue. Credentials remain in the vault, never in a transfer manifest.
use crate::{
    config,
    state::{ApiError, ApiResult, Runtime, Workspace},
};
use goshell_core::{ResumePlan, SftpClient, TransferProgress};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::State;
use tokio_util::sync::CancellationToken;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub host_id: String,
    pub identity: String,
    pub file: String,
    pub upload: bool,
    pub folder: bool,
    pub state: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}
pub struct Queue {
    dir: PathBuf,
    owners: Mutex<HashMap<String, Vec<Job>>>,
    active: Mutex<Option<String>>,
}
fn err(s: impl Into<String>) -> ApiError {
    ApiError::new("transfer", s)
}
impl Queue {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            owners: Mutex::new(HashMap::new()),
            active: Mutex::new(None),
        }
    }
    fn access<T>(
        &self,
        owner: &str,
        f: impl FnOnce(&mut Vec<Job>) -> ApiResult<T>,
        persist: bool,
    ) -> ApiResult<T> {
        let mut owners = self.owners.lock().unwrap();
        if !owners.contains_key(owner) {
            let mut jobs: Vec<Job> = config::load(&self.dir, &format!("transfer-index-{owner}"))?;
            for job in &mut jobs {
                if job.state == "running" {
                    job.state = "paused".into();
                    job.error=Some("Aplikasi ditutup saat transfer. Lanjutkan untuk memeriksa parsial dan menyambung.".into());
                }
            }
            owners.insert(owner.into(), jobs);
        }
        let jobs = owners.get_mut(owner).unwrap();
        if persist {
            let mut staged = jobs.clone();
            let result = f(&mut staged)?;
            config::save(&self.dir, &format!("transfer-index-{owner}"), &staged)?;
            *jobs = staged;
            Ok(result)
        } else {
            f(jobs)
        }
    }
    fn update(
        &self,
        owner: &str,
        id: &str,
        f: impl FnOnce(&mut Job),
        persist: bool,
    ) -> ApiResult<()> {
        self.access(
            owner,
            |jobs| {
                if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
                    f(job);
                }
                Ok(())
            },
            persist,
        )
    }
}
fn owner(w: &Workspace) -> ApiResult<String> {
    let key = zeroize::Zeroizing::new(w.vault.recording_key().map_err(|e| w.error(e))?);
    Ok(format!("{:x}", Sha256::digest(key.as_slice())))
}
fn identity(w: &Workspace, id: &str) -> ApiResult<String> {
    let host = w
        .vault
        .hosts()
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| err("Host transfer sudah dihapus"))?;
    let jump = host
        .jump_host_id
        .as_ref()
        .and_then(|id| w.vault.hosts().into_iter().find(|h| &h.id == id));
    let keys: Vec<_> = w
        .vault
        .known_hosts()
        .into_iter()
        .filter(|k| {
            (k.host.eq_ignore_ascii_case(&host.hostname) && k.port == host.port)
                || jump
                    .as_ref()
                    .is_some_and(|j| k.host.eq_ignore_ascii_case(&j.hostname) && k.port == j.port)
        })
        .map(|k| k.key_line)
        .collect();
    let data = serde_json::to_vec(&(
        host.hostname,
        host.port,
        host.username,
        host.jump_host_id,
        keys,
    ))
    .map_err(|_| err("Identitas host tidak valid"))?;
    Ok(format!("{:x}", Sha256::digest(data)))
}
struct Progress {
    q: Arc<Queue>,
    owner: String,
    id: String,
    cancel: CancellationToken,
}
impl TransferProgress for Progress {
    fn on_progress(&self, done: u64, total: u64, _file: String) {
        let _ = self.q.update(
            &self.owner,
            &self.id,
            |j| {
                j.done = done;
                j.total = total;
            },
            false,
        );
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}
#[tauri::command]
pub fn transfer_jobs(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    let w = state.work()?;
    let owner = owner(&w)?;
    state.queue.access(&owner,|jobs|Ok(jobs.iter().map(|j|json!({"id":j.id,"hostId":j.host_id,"file":j.file,"upload":j.upload,"folder":j.folder,"state":j.state,"done":j.done,"total":j.total,"error":j.error})).collect()),false)
}
#[tauri::command]
pub async fn transfer_enqueue(
    state: State<'_, Runtime>,
    session_id: String,
    upload: bool,
    folder: bool,
    source: Option<String>,
    root_id: Option<String>,
    remote: String,
) -> ApiResult<Option<String>> {
    let w = state.work()?;
    let client = w
        .sftp
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| err("Hubungkan SFTP terlebih dahulu"))?;
    let host_id = w
        .sftp_hosts
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| err("Identitas sesi SFTP tidak ditemukan"))?;
    let owner = owner(&w)?;
    state.queue.access(
        &owner,
        |jobs| {
            if jobs.len() >= 1000 || jobs.iter().filter(|j| j.state != "done").count() >= 200 {
                Err(err("Batas 200 transfer tertunda tercapai"))
            } else {
                Ok(())
            }
        },
        false,
    )?;
    let local = if upload {
        if let Some(source) = source {
            if std::fs::symlink_metadata(&source)?.file_type().is_symlink() {
                return Err(err("Symlink tidak diunggah"));
            }
            crate::files::local_path(
                &w,
                root_id
                    .as_deref()
                    .ok_or_else(|| err("Pilih folder lokal"))?,
                &source,
            )?
        } else {
            let dialog = rfd::AsyncFileDialog::new().set_title(if folder {
                "Pilih folder untuk unggahan yang dapat dilanjutkan"
            } else {
                "Pilih berkas untuk unggahan yang dapat dilanjutkan"
            });
            let picked = if folder {
                dialog.pick_folder().await
            } else {
                dialog.pick_file().await
            };
            let Some(file) = picked else {
                return Ok(None);
            };
            if std::fs::symlink_metadata(file.path())?.file_type().is_symlink() {
                return Err(err("Symlink tidak diunggah"));
            }
            file.path().to_owned()
        }
    } else {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(if folder {
                "Pilih direktori induk untuk unduhan folder"
            } else {
                "Simpan unduhan pada nama baru"
            })
            .set_file_name(remote.rsplit('/').next().unwrap_or("download"));
        let file = if folder {
            dialog.pick_folder().await
        } else {
            dialog.save_file().await
        };
        let Some(file) = file else {
            return Ok(None);
        };
        file.path().to_owned()
    };
    w.check()?;
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = w.cancel.child_token();
    let p = Arc::new(Progress {
        q: state.queue.clone(),
        owner: owner.clone(),
        id: id.clone(),
        cancel,
    });
    let plan = if upload {
        client
            .prepare_resumable(
                id.clone(),
                true,
                local.to_string_lossy().into(),
                remote,
                folder,
                p,
            )
            .await
    } else {
        client
            .prepare_resumable(
                id.clone(),
                false,
                remote,
                local.to_string_lossy().into(),
                folder,
                p,
            )
            .await
    }
    .map_err(|e| w.error(e))?;
    w.check()?;
    config::save(&state.data_dir, &format!("transfer-{id}"), &plan)?;
    let job = Job {
        id: id.clone(),
        host_id: host_id.clone(),
        identity: identity(&w, &host_id)?,
        file: plan.target.clone(),
        upload,
        folder,
        state: "queued".into(),
        done: 0,
        total: plan.total,
        error: None,
    };
    state.queue.access(
        &owner,
        |jobs| {
            jobs.push(job);
            Ok(())
        },
        true,
    )?;
    Ok(Some(id))
}
#[tauri::command]
pub async fn transfer_run(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let owner = owner(&w)?;
    let job = state.queue.access(
        &owner,
        |jobs| {
            jobs.iter()
                .find(|j| j.id == id)
                .cloned()
                .ok_or_else(|| err("Transfer tidak ditemukan"))
        },
        false,
    )?;
    if job.state == "done" {
        return Ok(());
    }
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(err("ID transfer tidak valid"));
    }
    {
        let mut active = state.queue.active.lock().unwrap();
        if active.is_some() {
            return Err(ApiError::new("busy", "Transfer lain masih berjalan"));
        }
        *active = Some(id.clone());
    }
    struct Guard {
        q: Arc<Queue>,
        w: Arc<Workspace>,
        id: String,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            *self.q.active.lock().unwrap() = None;
            self.w.transfers.lock().unwrap().remove(&self.id);
        }
    }
    let _guard = Guard {
        q: state.queue.clone(),
        w: w.clone(),
        id: id.clone(),
    };
    let cancel = w.cancel.child_token();
    w.transfers
        .lock()
        .unwrap()
        .insert(id.clone(), cancel.clone());
    state.queue.update(
        &owner,
        &id,
        |j| {
            j.state = "running".into();
            j.error = None;
        },
        true,
    )?;
    let operation = async {
        if identity(&w, &job.host_id)? != job.identity {
            return Err(err(
                "Alamat, akun atau fingerprint host berubah. Buat transfer baru.",
            ));
        }
        let plan: ResumePlan = config::load_large(&state.data_dir, &format!("transfer-{id}"))?;
        plan.validate().map_err(|e| w.error(e))?;
        let target = w.target(&job.host_id)?;
        let client = tokio::time::timeout(
            std::time::Duration::from_secs(240),
            SftpClient::connect(target),
        )
        .await
        .map_err(|_| err("Koneksi transfer habis waktu"))?
        .map_err(|e| w.error(e))?;
        let p = Arc::new(Progress {
            q: state.queue.clone(),
            owner: owner.clone(),
            id: id.clone(),
            cancel: cancel.clone(),
        });
        let result = tokio::select! {_=cancel.cancelled()=>Err(ApiError::new("cancelled","Transfer dijeda; parsial disimpan untuk resume")),r=client.run_resumable(&plan,p)=>r.map_err(|e|w.error(e))};
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), client.close()).await;
        result
    };
    let result = tokio::select! {_=cancel.cancelled()=>Err(ApiError::new("cancelled","Transfer dijeda; parsial disimpan untuk resume")),r=operation=>r};
    state.queue.update(
        &owner,
        &id,
        |j| match &result {
            Ok(()) => {
                j.state = "done".into();
                j.done = j.total;
                j.error = None;
            }
            Err(e) => {
                j.state = if cancel.is_cancelled() || e.code == "cancelled" {
                    "paused"
                } else {
                    "error"
                }
                .into();
                j.error = Some(e.message.clone());
            }
        },
        true,
    )?;
    result
}
#[tauri::command]
pub fn transfer_pause(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let owner = owner(&w)?;
    if let Some(token) = w.transfers.lock().unwrap().get(&id) {
        token.cancel();
    }
    state.queue.update(
        &owner,
        &id,
        |j| {
            if j.state == "queued" {
                j.state = "paused".into();
            }
        },
        true,
    )
}
#[tauri::command]
pub async fn transfer_discard(
    state: State<'_, Runtime>,
    id: String,
    forget_remote: bool,
) -> ApiResult<()> {
    let w = state.work()?;
    let owner = owner(&w)?;
    if state.queue.active.lock().unwrap().as_deref() == Some(&id) {
        return Err(err("Jeda transfer dahulu"));
    }
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(err("ID tidak valid"));
    }
    let job = state.queue.access(
        &owner,
        |jobs| {
            jobs.iter()
                .find(|j| j.id == id)
                .cloned()
                .ok_or_else(|| err("Transfer tidak ditemukan"))
        },
        false,
    )?;
    if job.state != "done" {
        let plan: ResumePlan = config::load_large(&state.data_dir, &format!("transfer-{id}"))?;
        if !plan.upload {
            plan.discard_local().map_err(|e| w.error(e))?;
        } else if !forget_remote {
            if identity(&w, &job.host_id)? != job.identity {
                return Err(err(
                    "Identitas host berubah; pilih lupakan tanpa menghapus staging remote",
                ));
            }
            let client = tokio::time::timeout(
                std::time::Duration::from_secs(240),
                SftpClient::connect(w.target(&job.host_id)?),
            )
            .await
            .map_err(|_| err("Koneksi pembersihan habis waktu"))?
            .map_err(|e| w.error(e))?;
            let result = client
                .discard_resumable(&plan)
                .await
                .map_err(|e| w.error(e));
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), client.close()).await;
            result?;
        }
    }
    state.queue.access(
        &owner,
        |jobs| {
            jobs.retain(|j| j.id != id);
            Ok(())
        },
        true,
    )?;
    let _ = std::fs::remove_file(state.data_dir.join(format!("transfer-{id}.sec")));
    let _ = std::fs::remove_file(state.data_dir.join(format!("transfer-{id}.dpapi")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_is_encrypted_per_vault_and_running_jobs_restore_as_paused() {
        let d = tempfile::tempdir().unwrap();
        let q = Queue::new(d.path().into());
        let job = Job {
            id: uuid::Uuid::new_v4().to_string(),
            host_id: "dummy".into(),
            identity: "dummy-identity".into(),
            file: "DO_NOT_STORE_PLAINTEXT".into(),
            upload: true,
            folder: false,
            state: "running".into(),
            done: 12,
            total: 64,
            error: None,
        };
        q.access(
            "one",
            |jobs| {
                jobs.push(job);
                Ok(())
            },
            true,
        )
        .unwrap();
        let blob = std::fs::read(d.path().join("transfer-index-one.sec")).unwrap();
        assert!(!blob.windows(12).any(|b| b == b"DO_NOT_STORE"));
        let restored = Queue::new(d.path().into());
        assert_eq!(
            restored
                .access("one", |j| Ok(j[0].state.clone()), false)
                .unwrap(),
            "paused"
        );
        assert_eq!(restored.access("other", |j| Ok(j.len()), false).unwrap(), 0);
    }
}
