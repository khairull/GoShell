//! Klien SFTP: jelajah file server, upload/download (file & folder) dengan progress.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::CoreError;
use crate::ssh::{self, Client, SshTarget};
use crate::validate::safe_file_name;

#[path = "sftp_tree.rs"]
mod tree;

#[path = "sftp_resume.rs"]
mod resume;
pub use resume::ResumePlan;

const CHUNK: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    /// Detik sejak epoch (0 jika tidak diketahui).
    pub modified: i64,
    /// Bit izin Unix, mis. 0o755.
    pub permissions: u32,
}

/// Laporan progress transfer — diimplementasikan di Swift / C#.

pub trait TransferProgress: Send + Sync {
    /// `done` dan `total` dalam byte (total seluruh file dalam folder).
    fn on_progress(&self, done: u64, total: u64, current_file: String);
    /// Kembalikan `true` untuk membatalkan transfer.
    fn is_cancelled(&self) -> bool;
}

pub struct SftpClient {
    sftp: SftpSession,
    handle: Mutex<Option<russh::client::Handle<Client>>>,
    /// `user@host:port`, untuk audit log.
    who: String,
}

fn err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: e.to_string() }
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

impl SftpClient {
    /// Download a regular file to an explicitly selected path, committing only a complete file.
    pub async fn download_file(
        &self,
        remote: String,
        destination: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let meta = self
            .sftp
            .symlink_metadata(remote.clone())
            .await
            .map_err(err)?;
        if meta.permissions.map(|mode| mode & 0o170000) != Some(0o100000) {
            return Err(CoreError::Invalid {
                msg: "Pilih berkas biasa; folder dan symlink tidak diunduh pada tahap ini".into(),
            });
        }
        let total = meta.size.ok_or_else(|| CoreError::Invalid {
            msg: "Ukuran berkas tidak diketahui".into(),
        })?;
        let path = PathBuf::from(&destination);
        let temporary = path.with_extension(format!("{}.part", uuid::Uuid::new_v4()));
        struct Partial(PathBuf);
        impl Drop for Partial {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _partial = Partial(temporary.clone());
        let mut dst = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .await?;
        let mut src = self.sftp.open(remote.clone()).await.map_err(err)?;
        let mut buf = vec![0; CHUNK];
        let mut done = 0;
        let name = remote.rsplit('/').next().unwrap_or("download").to_owned();
        progress.on_progress(0, total, name.clone());
        loop {
            if progress.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            let n = tokio::time::timeout(std::time::Duration::from_secs(20), src.read(&mut buf))
                .await
                .map_err(|_| CoreError::Ssh {
                    msg: "Transfer tidak menerima data selama 20 detik".into(),
                })??;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > total {
                return Err(CoreError::Invalid {
                    msg: "Ukuran berkas berubah selama transfer".into(),
                });
            }
            dst.write_all(&buf[..n]).await?;
            progress.on_progress(done, total, name.clone());
        }
        if done != total {
            return Err(CoreError::Invalid {
                msg: "Transfer berakhir sebelum berkas lengkap".into(),
            });
        }
        dst.sync_all().await?;
        drop(dst);
        if progress.is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        tokio::fs::rename(&temporary, &path).await?;
        self.audit(
            "sftp.download",
            &format!("{remote} → {destination}"),
            &Ok::<(), CoreError>(()),
        );
        progress.on_progress(done, total, name);
        Ok(())
    }

    /// Create a new remote file exclusively; existing remote files are never truncated.
    pub async fn upload_file(
        &self,
        local: String,
        remote_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let path = PathBuf::from(&local);
        let meta = tokio::fs::symlink_metadata(&path).await?;
        if !meta.is_file() || !tree::ordinary(&meta) {
            return Err(CoreError::Invalid {
                msg: "Pilih berkas biasa".into(),
            });
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| CoreError::Invalid {
                msg: "Nama berkas tidak valid".into(),
            })?;
        safe_file_name(&name)?;
        let remote = join(&remote_dir, &name);
        let mut src = tokio::fs::File::open(&path).await?;
        let mut dst = self
            .sftp
            .open_with_flags(
                remote.clone(),
                OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
            )
            .await
            .map_err(err)?;
        let result = async {
            let mut done = 0;
            let mut buf = vec![0; CHUNK];
            progress.on_progress(0, meta.len(), name.clone());
            loop {
                if progress.is_cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let n = src.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                tokio::time::timeout(std::time::Duration::from_secs(20), dst.write_all(&buf[..n]))
                    .await
                    .map_err(|_| CoreError::Ssh {
                        msg: "Server tidak merespons transfer selama 20 detik".into(),
                    })??;
                done += n as u64;
                if done > meta.len() {
                    return Err(CoreError::Invalid {
                        msg: "Ukuran berkas lokal berubah selama transfer".into(),
                    });
                }
                progress.on_progress(done, meta.len(), name.clone());
            }
            if done != meta.len() {
                return Err(CoreError::Invalid {
                    msg: "Ukuran berkas lokal berubah selama transfer".into(),
                });
            }
            dst.flush().await?;
            dst.shutdown().await?;
            Ok::<(), CoreError>(())
        }
        .await;
        drop(dst);
        if result.is_err() {
            let _ = self.sftp.remove_file(remote.clone()).await;
        }
        self.audit("sftp.upload", &format!("{local} → {remote}"), &result);
        result
    }

    /// Buka koneksi SSH lalu subsistem SFTP.

    pub async fn connect(target: SshTarget) -> Result<Arc<Self>, CoreError> {
        let handle = ssh::connect(&target).await?;
        let who = format!("{}@{}:{}", target.username, target.hostname, target.port);
        let channel = handle.channel_open_session().await.map_err(err)?;
        channel.request_subsystem(true, "sftp").await.map_err(err)?;
        let sftp = SftpSession::new(channel.into_stream()).await.map_err(err)?;
        Ok(Arc::new(Self {
            sftp,
            handle: Mutex::new(Some(handle)),
            who,
        }))
    }

    /// Folder awal (home user di server).
    pub async fn home(&self) -> Result<String, CoreError> {
        self.sftp.canonicalize(".").await.map_err(err)
    }

    pub async fn canonicalize(&self, path: String) -> Result<String, CoreError> {
        self.sftp.canonicalize(path).await.map_err(err)
    }

    /// Isi folder: folder dulu, lalu file, urut nama.
    pub async fn list(&self, path: String) -> Result<Vec<RemoteEntry>, CoreError> {
        let dir = self.sftp.read_dir(path.clone()).await.map_err(err)?;
        let mut out: Vec<RemoteEntry> = dir
            .filter(|e| e.file_name() != "." && e.file_name() != "..")
            .map(|e| {
                let m = e.metadata();
                let name = e.file_name();
                RemoteEntry {
                    path: join(&path, &name),
                    is_dir: m.is_dir(),
                    is_symlink: m.is_symlink(),
                    size: m.size.unwrap_or(0),
                    modified: m.mtime.map(i64::from).unwrap_or(0),
                    permissions: m.permissions.unwrap_or(0) & 0o7777,
                    name,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub async fn mkdir(&self, path: String) -> Result<(), CoreError> {
        let r = self.sftp.create_dir(path.clone()).await.map_err(err);
        self.audit("sftp.mkdir", &path, &r);
        r
    }

    pub async fn rename(&self, from: String, to: String) -> Result<(), CoreError> {
        let r = self
            .sftp
            .rename(from.clone(), to.clone())
            .await
            .map_err(err);
        self.audit("sftp.rename", &format!("{from} → {to}"), &r);
        r
    }

    pub async fn chmod(&self, path: String, mode: u32) -> Result<(), CoreError> {
        let mut attrs = FileAttributes::empty();
        attrs.permissions = Some(mode & 0o7777);
        let r = self
            .sftp
            .set_metadata(path.clone(), attrs)
            .await
            .map_err(err);
        self.audit("sftp.chmod", &format!("{path} {:o}", mode & 0o7777), &r);
        r
    }

    /// Baca berkas teks remote (maks. `max_bytes`, mis. 1 MiB) secara aman di memori untuk Editor SFTP.
    pub async fn read_text(&self, remote: String, max_bytes: u64) -> Result<String, CoreError> {
        let meta = self
            .sftp
            .symlink_metadata(remote.clone())
            .await
            .map_err(err)?;
        if meta.permissions.map(|m| m & 0o170000) != Some(0o100000) {
            return Err(CoreError::Invalid {
                msg: "Hanya berkas biasa (bukan folder/symlink) yang dapat dibuka di Editor SFTP"
                    .into(),
            });
        }
        let size = meta.size.unwrap_or(0);
        if size > max_bytes {
            return Err(CoreError::Invalid {
                msg: format!("Ukuran berkas ({size} byte) melebihi batas Editor SFTP (1 MiB)"),
            });
        }
        let mut src = self.sftp.open(remote.clone()).await.map_err(err)?;
        let mut buf = Vec::with_capacity(size as usize);
        let mut chunk = vec![0u8; 65536];
        loop {
            let n = tokio::time::timeout(std::time::Duration::from_secs(20), src.read(&mut chunk))
                .await
                .map_err(|_| CoreError::Ssh {
                    msg: "Server tidak merespons saat membaca berkas".into(),
                })??;
            if n == 0 {
                break;
            }
            if (buf.len() + n) as u64 > max_bytes {
                return Err(CoreError::Invalid {
                    msg: "Berkas melebihi batas Editor SFTP (1 MiB)".into(),
                });
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        if buf.contains(&0) {
            return Err(CoreError::Invalid {
                msg: "Berkas biner terdeteksi; Editor SFTP hanya mendukung berkas teks UTF-8"
                    .into(),
            });
        }
        String::from_utf8(buf).map_err(|_| CoreError::Invalid {
            msg: "Berkas bukan teks UTF-8 yang valid".into(),
        })
    }

    /// Simpan kembali berkas teks remote (maks. 1 MiB) dari Editor SFTP secara aman (menolak symlink/folder).
    pub async fn write_text(&self, remote: String, content: String) -> Result<(), CoreError> {
        if content.len() > 1024 * 1024 {
            return Err(CoreError::Invalid {
                msg: "Isi berkas melebihi batas 1 MiB".into(),
            });
        }
        if let Ok(meta) = self.sftp.symlink_metadata(remote.clone()).await {
            if meta.permissions.map(|m| m & 0o170000) != Some(0o100000) {
                return Err(CoreError::Invalid {
                    msg: "Menolak menimpa folder atau symlink lewat Editor SFTP".into(),
                });
            }
        }
        let r = async {
            let mut dst = self
                .sftp
                .open_with_flags(
                    remote.clone(),
                    OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
                )
                .await
                .map_err(err)?;
            tokio::time::timeout(
                std::time::Duration::from_secs(20),
                dst.write_all(content.as_bytes()),
            )
            .await
            .map_err(|_| CoreError::Ssh {
                msg: "Server tidak merespons saat menyimpan berkas".into(),
            })??;
            dst.flush().await?;
            dst.shutdown().await?;
            Ok::<(), CoreError>(())
        }
        .await;
        self.audit("sftp.edit", &remote, &r);
        r
    }

    /// Hapus file atau folder (beserta isinya).
    pub async fn remove(&self, path: String) -> Result<(), CoreError> {
        let r = self.remove_inner(path.clone()).await;
        self.audit("sftp.remove", &path, &r);
        r
    }

    /// Download file atau folder `remote` ke folder lokal `local_dir`.
    pub async fn download(
        &self,
        remote: String,
        local_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let r = self
            .download_inner(remote.clone(), local_dir.clone(), progress)
            .await;
        self.audit("sftp.download", &format!("{remote} → {local_dir}"), &r);
        r
    }

    /// Upload file atau folder lokal ke folder server `remote_dir`.
    pub async fn upload(
        &self,
        local: String,
        remote_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let r = self
            .upload_inner(local.clone(), remote_dir.clone(), progress)
            .await;
        self.audit("sftp.upload", &format!("{local} → {remote_dir}"), &r);
        r
    }

    /// Tutup sesi SFTP dan koneksi SSH.
    pub async fn close(&self) {
        let _ = self.sftp.close().await;
        if let Some(h) = self.handle.lock().await.take() {
            let _ = h
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
        }
    }
}

impl SftpClient {
    async fn remove_inner(&self, path: String) -> Result<(), CoreError> {
        let meta = self
            .sftp
            .symlink_metadata(path.clone())
            .await
            .map_err(err)?;
        if meta.is_dir() {
            for e in self.list(path.clone()).await? {
                Box::pin(self.remove_inner(e.path)).await?;
            }
            self.sftp.remove_dir(path).await.map_err(err)
        } else {
            self.sftp.remove_file(path).await.map_err(err)
        }
    }

    async fn download_inner(
        &self,
        remote: String,
        local_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let meta = self.sftp.metadata(remote.clone()).await.map_err(err)?;
        let name = Path::new(&remote)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or("download".into());
        safe_file_name(&name)?;
        let target = unique_local(&PathBuf::from(&local_dir).join(&name), meta.is_dir());

        // Kumpulkan daftar file dulu agar total progress diketahui
        let mut files: Vec<(String, PathBuf, u64)> = vec![];
        if meta.is_dir() {
            self.walk_remote(&remote, &target, &mut files).await?;
        } else {
            files.push((remote.clone(), target.clone(), meta.size.unwrap_or(0)));
        }
        if meta.is_dir() {
            tokio::fs::create_dir_all(&target).await?;
        }
        let total: u64 = files.iter().map(|f| f.2).sum();
        let mut done = 0u64;
        progress.on_progress(0, total, name.clone());

        for (rpath, lpath, _) in files {
            if let Some(parent) = lpath.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let mut src = self.sftp.open(rpath.clone()).await.map_err(err)?;
            let mut dst = tokio::fs::File::create(&lpath).await?;
            let mut buf = vec![0u8; CHUNK];
            let fname = Path::new(&rpath)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            loop {
                if progress.is_cancelled() {
                    drop(dst);
                    let _ = tokio::fs::remove_file(&lpath).await;
                    return Err(CoreError::Cancelled);
                }
                let n = src.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).await?;
                done += n as u64;
                progress.on_progress(done, total, fname.clone());
            }
            dst.flush().await?;
        }
        progress.on_progress(total, total, name);
        Ok(())
    }

    async fn upload_inner(
        &self,
        local: String,
        remote_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let lpath = PathBuf::from(&local);
        let name = lpath
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or("upload".into());
        let target = join(&remote_dir, &name);
        let is_dir = tokio::fs::metadata(&lpath).await?.is_dir();

        let mut files: Vec<(PathBuf, String, u64)> = vec![];
        let mut dirs: Vec<String> = vec![];
        if is_dir {
            dirs.push(target.clone());
            walk_local(&lpath, &target, &mut files, &mut dirs)?;
        } else {
            files.push((
                lpath.clone(),
                target.clone(),
                std::fs::metadata(&lpath)?.len(),
            ));
        }
        for d in &dirs {
            // abaikan error "sudah ada"
            let _ = self.sftp.create_dir(d.clone()).await;
        }
        let total: u64 = files.iter().map(|f| f.2).sum();
        let mut done = 0u64;
        progress.on_progress(0, total, name.clone());

        for (lp, rp, _) in files {
            let mut src = tokio::fs::File::open(&lp).await?;
            let mut dst = self
                .sftp
                .open_with_flags(
                    rp.clone(),
                    OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
                )
                .await
                .map_err(err)?;
            let mut buf = vec![0u8; CHUNK];
            let fname = lp
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            loop {
                if progress.is_cancelled() {
                    drop(dst);
                    let _ = self.sftp.remove_file(rp.clone()).await;
                    return Err(CoreError::Cancelled);
                }
                let n = src.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).await?;
                done += n as u64;
                progress.on_progress(done, total, fname.clone());
            }
            dst.flush().await?;
            dst.shutdown().await?;
            // Pertahankan izin eksekusi file lokal
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(m) = std::fs::metadata(&lp) {
                    let _ = self.chmod(rp.clone(), m.permissions().mode()).await;
                }
            }
        }
        progress.on_progress(total, total, name);
        Ok(())
    }

    fn audit<T>(&self, kind: &str, detail: &str, r: &Result<T, CoreError>) {
        let msg = match r {
            Ok(_) => detail.to_string(),
            Err(e) => format!("{detail} — {e}"),
        };
        crate::audit::record(kind, &self.who, &msg, r.is_ok());
    }

    async fn walk_remote(
        &self,
        dir: &str,
        local: &Path,
        out: &mut Vec<(String, PathBuf, u64)>,
    ) -> Result<(), CoreError> {
        for e in self.list(dir.to_string()).await? {
            // Nama dari server tidak dipercaya: tolak `..`, path absolut, pemisah path, dsb.
            let lp = local.join(safe_file_name(&e.name)?);
            if !lp.starts_with(local) {
                return Err(CoreError::UnsafePath {
                    name: e.name,
                    reason: "keluar dari folder tujuan".into(),
                });
            }
            if e.is_dir {
                Box::pin(self.walk_remote(&e.path, &lp, out)).await?;
            } else {
                out.push((e.path, lp, e.size));
            }
        }
        Ok(())
    }
}

fn walk_local(
    dir: &Path,
    remote: &str,
    files: &mut Vec<(PathBuf, String, u64)>,
    dirs: &mut Vec<String>,
) -> Result<(), CoreError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            continue;
        }
        let rp = join(remote, &name);
        let ft = entry.file_type()?;
        if ft.is_dir() {
            dirs.push(rp.clone());
            walk_local(&entry.path(), &rp, files, dirs)?;
        } else if ft.is_file() {
            files.push((entry.path(), rp, entry.metadata()?.len()));
        }
    }
    Ok(())
}

/// Hindari menimpa file lokal: "nama (1).ext".
fn unique_local(path: &Path, _is_dir: bool) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for i in 1.. {
        let p = path.with_file_name(format!("{stem} ({i}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}
