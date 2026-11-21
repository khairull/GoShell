//! Sesi shell interaktif (PTY) lewat russh — terminal untuk platform tanpa `ssh.exe` (Android, nanti macOS).
//!
//! Alur: [`ShellSession::open`] → koneksi & verifikasi host key (sama dengan SFTP/DB) → `pty-req` →
//! `env` (opsional, boleh ditolak server) → `shell`. Data dari server dikirim ke [`ShellListener::on_data`]
//! dari tugas latar; input pengguna dikirim lewat [`ShellSession::write`] (tidak memblokir).
//! Lihat docs/RANCANGAN-ANDROID.md §4.1.

use std::sync::{Arc, Mutex};

use russh::ChannelMsg;
use tokio::sync::mpsc;

use crate::model::EnvVar;
use crate::ssh::{self, SshTarget};
use crate::CoreError;

/// Penerima keluaran sesi. Dipanggil dari thread latar — app harus memindahkan ke thread UI sendiri.
#[uniffi::export(with_foreign)]
pub trait ShellListener: Send + Sync {
    /// Byte mentah dari server (stdout & stderr digabung, seperti terminal biasa).
    fn on_data(&self, data: Vec<u8>);
    /// Sesi berakhir. `exit_code` dari server bila ada; `error` bila putus karena kesalahan.
    fn on_closed(&self, exit_code: Option<u32>, error: Option<String>);
}

/// Parameter terminal saat sesi dibuka.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ShellOptions {
    /// Nilai `TERM`, mis. `xterm-256color`.
    pub term: String,
    pub cols: u32,
    pub rows: u32,
    /// Variabel lingkungan (server boleh menolak sesuai `AcceptEnv`).
    pub env: Vec<EnvVar>,
}

enum Cmd {
    Data(Vec<u8>),
    Resize(u32, u32),
    Close,
}

#[derive(uniffi::Object)]
pub struct ShellSession {
    tx: mpsc::UnboundedSender<Cmd>,
    target: String,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for ShellSession {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Close);
    }
}

/// Nama variabel lingkungan yang aman dikirim (huruf, angka, `_`; tidak diawali angka).
fn valid_env_name(n: &str) -> bool {
    !n.is_empty()
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn ssh_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: e.to_string() }
}

#[uniffi::export(async_runtime = "tokio")]
impl ShellSession {
    /// Buka sesi shell. Error host key (`UnknownHostKey`/`HostKeyChanged`) sama seperti SFTP:
    /// tampilkan dialog fingerprint, `known_hosts_trust`, lalu panggil ulang.
    #[uniffi::constructor]
    pub async fn open(target: SshTarget, options: ShellOptions, listener: Arc<dyn ShellListener>) -> Result<Arc<Self>, CoreError> {
        let term = if options.term.trim().is_empty() { "xterm-256color".to_string() } else { options.term.clone() };
        if !term.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            return Err(CoreError::Invalid { msg: "nilai TERM tidak valid".into() });
        }
        let label = format!("{}@{}:{}", target.username, target.hostname, target.port);
        let handle = ssh::connect(&target).await?;
        let mut ch = handle.channel_open_session().await.map_err(ssh_err)?;
        ch.request_pty(false, &term, options.cols.max(1), options.rows.max(1), 0, 0, &[]).await.map_err(ssh_err)?;
        for e in options.env.iter().filter(|e| valid_env_name(&e.name)) {
            // Banyak server menolak env (AcceptEnv) — bukan alasan membatalkan sesi
            let _ = ch.set_env(false, e.name.clone(), e.value.clone()).await;
        }
        ch.request_shell(true).await.map_err(ssh_err)?;
        crate::audit::record("ssh.session.start", &label, &format!("pty {term} {}x{}", options.cols, options.rows), true);

        let (tx, mut rx) = mpsc::unbounded_channel::<Cmd>();
        let audit_label = label.clone();
        let task = tokio::spawn(async move {
            let _handle = handle; // koneksi hidup selama sesi
            let mut exit_code: Option<u32> = None;
            let mut error: Option<String> = None;
            loop {
                tokio::select! {
                    msg = ch.wait() => match msg {
                        Some(ChannelMsg::Data { data }) => listener.on_data(data.to_vec()),
                        Some(ChannelMsg::ExtendedData { data, .. }) => listener.on_data(data.to_vec()),
                        Some(ChannelMsg::ExitStatus { exit_status }) => exit_code = Some(exit_status),
                        Some(ChannelMsg::Failure) => {
                            error = Some("server menolak membuka shell".into());
                            break;
                        }
                        Some(ChannelMsg::Close) | None => break,
                        Some(_) => {}
                    },
                    cmd = rx.recv() => match cmd {
                        Some(Cmd::Data(d)) => {
                            if let Err(e) = ch.data(&d[..]).await {
                                error = Some(e.to_string());
                                break;
                            }
                        }
                        Some(Cmd::Resize(c, r)) => { let _ = ch.window_change(c.max(1), r.max(1), 0, 0).await; }
                        Some(Cmd::Close) | None => {
                            let _ = ch.eof().await;
                            let _ = ch.close().await;
                            break;
                        }
                    },
                }
            }
            let detail = match (&exit_code, &error) {
                (_, Some(e)) => e.clone(),
                (Some(c), None) => format!("exit {c}"),
                (None, None) => String::new(),
            };
            crate::audit::record("ssh.session.end", &audit_label, &detail, error.is_none());
            listener.on_closed(exit_code, error);
        });
        Ok(Arc::new(Self { tx, target: label, task: Mutex::new(Some(task)) }))
    }

    /// Kirim input (ketikan, paste, escape sequence) ke server. Tidak memblokir.
    pub fn write(&self, data: Vec<u8>) -> Result<(), CoreError> {
        self.tx.send(Cmd::Data(data)).map_err(|_| CoreError::Ssh { msg: "sesi sudah tertutup".into() })
    }

    /// Ukuran terminal berubah (rotasi layar, keyboard muncul, zoom font).
    pub fn resize(&self, cols: u32, rows: u32) {
        let _ = self.tx.send(Cmd::Resize(cols, rows));
    }

    /// Tutup sesi. `on_closed` tetap dipanggil.
    pub fn disconnect(&self) {
        let _ = self.tx.send(Cmd::Close);
    }

    /// `true` selama sesi masih berjalan.
    pub fn is_open(&self) -> bool {
        self.task.lock().unwrap().as_ref().is_some_and(|t| !t.is_finished())
    }

    /// `user@host:port` untuk judul tab & audit.
    pub fn target(&self) -> String {
        self.target.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::valid_env_name;

    #[test]
    fn nama_env() {
        assert!(valid_env_name("LANG"));
        assert!(valid_env_name("LC_ALL"));
        assert!(!valid_env_name("1X"));
        assert!(!valid_env_name("A B"));
        assert!(!valid_env_name("A=B"));
        assert!(!valid_env_name(""));
    }
}
