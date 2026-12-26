//! Klien SFTP: jelajah file server, upload/download (file & folder) dengan progress.
//!
//! Aturan yang dijaga di sini:
//! - **Tautan simbolik.** `list` menampilkan jenis, ukuran, dan izin tujuannya; `remove` hanya menghapus tautannya
//!   (tidak pernah isi folder tujuannya); menimpa file lewat tautan mengubah file tujuannya dan tautannya tetap ada.
//! - **Upload tidak menghilangkan file lama.** Isi baru ditulis dulu ke file sementara di folder yang sama, lalu
//!   menggantikan file lama dalam satu langkah. File lama hanya ditulis langsung bila pemiliknya tidak bisa
//!   dipertahankan atau foldernya tidak bisa ditulisi (lihat [`SftpClient::send`]).
//! - **Nama dari server tidak dipercaya** (lihat [`crate::validate::local_file_name`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::{StreamExt, stream};
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::fs::File as RemoteFile;
use russh_sftp::client::{Config, RawSftpSession, SftpSession};
use russh_sftp::protocol::{FileAttributes, OpenFlags, Packet, StatusCode};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::CoreError;
use crate::ssh::{self, Client, SshTarget};
use crate::validate::{local_file_name, safe_file_name};

#[path = "sftp_tree.rs"]
mod tree;

#[path = "sftp_resume.rs"]
mod resume;
pub use resume::ResumePlan;

const CHUNK: usize = 256 * 1024;
/// Batas waktu satu permintaan. Bawaan pustaka (10 detik) terlalu pendek untuk unggahan di jaringan lambat:
/// sampai 512 KB dikirim sekaligus sebelum jawaban pertamanya datang.
const TIMEOUT_SECS: u64 = 60;
/// Permintaan kecil (cek tautan, hapus file) yang dikirim bersamaan.
const PARALLEL: usize = 16;
const POSIX_RENAME: &str = "posix-rename@openssh.com";

#[derive(Debug, Clone, serde::Serialize)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    /// Folder, termasuk tautan ke folder.
    pub is_dir: bool,
    /// Tautan simbolik. Kolom lain berisi data tujuannya (atau data tautannya sendiri bila tujuannya tidak terbaca).
    pub is_symlink: bool,
    pub size: u64,
    /// Detik sejak epoch (0 jika tidak diketahui).
    pub modified: i64,
    /// Bit izin Unix, mis. 0o755.
    pub permissions: u32,
}

/// Hasil unduhan, termasuk yang tidak persis sama dengan isi di server.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct DownloadReport {
    /// File atau folder lokal hasil unduhan.
    pub path: String,
    /// Nama yang tidak bisa dipakai di Windows dan disesuaikan: `path di server → nama lokal`.
    pub renamed: Vec<String>,
    /// Item di dalam folder yang tidak ikut: `path di server: alasannya`.
    pub skipped: Vec<String>,
}

impl DownloadReport {
    fn summary(&self) -> String {
        let part = |items: &[String], what: &str| match items {
            [] => None,
            _ => Some(format!(
                "{} {what} ({}{})",
                items.len(),
                items.iter().take(3).cloned().collect::<Vec<_>>().join("; "),
                if items.len() > 3 { "; …" } else { "" }
            )),
        };
        [
            part(&self.skipped, "item tidak ikut"),
            part(&self.renamed, "nama disesuaikan"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }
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
    /// Kanal kedua khusus `posix-rename@openssh.com`, dibuka saat pertama kali menimpa file.
    swapper: Mutex<Swapper>,
    /// `user@host:port`, untuk audit log.
    who: String,
}

enum Swapper {
    Untried,
    Ready(RawSftpSession),
    Unsupported,
}

/// File sementara yang tidak sempat dihapus karena koneksinya putus: (`user@host:port`, path).
/// Dibuang saat upload berikutnya ke server itu.
static LEFTOVERS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

fn err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: e.to_string() }
}

/// Kesalahan operasi pada satu path. Jawaban server menjadi `Io` (koneksinya baik-baik saja), selain itu `Ssh`.
fn at(path: &str, e: SftpError) -> CoreError {
    match e {
        SftpError::Status(_) => CoreError::Io {
            msg: format!("{path}: {}", reason(&e)),
        },
        SftpError::Timeout => CoreError::Ssh {
            msg: format!("server tidak menjawab dalam {TIMEOUT_SECS} detik"),
        },
        e => err(e),
    }
}

fn reason(e: &SftpError) -> String {
    let SftpError::Status(s) = e else {
        return e.to_string();
    };
    match s.status_code {
        StatusCode::NoSuchFile => "tidak ada di server".into(),
        StatusCode::PermissionDenied => "akses ditolak server".into(),
        StatusCode::OpUnsupported => "operasi ini tidak didukung server".into(),
        // SFTP v3 tidak membawa alasan lain selain "Failure"
        _ => match s.error_message.trim() {
            m if m.is_empty() || m.eq_ignore_ascii_case("failure") => "ditolak server".into(),
            m => format!("ditolak server ({m})"),
        },
    }
}

/// Kesalahan baca/tulis isi file di server (pustaka membungkusnya sebagai `io::Error`).
fn at_io(path: &str, e: std::io::Error) -> CoreError {
    match e.downcast::<SftpError>() {
        Ok(e) => at(path, e),
        Err(e) => CoreError::Io {
            msg: format!("{path}: {e}"),
        },
    }
}

fn local_err(path: &Path, e: std::io::Error) -> CoreError {
    CoreError::Io {
        msg: format!("{}: {e}", path.display()),
    }
}

fn refused(path: &str, why: &str) -> CoreError {
    CoreError::Io {
        msg: format!("{path}: {why}"),
    }
}

fn missing(e: &SftpError) -> bool {
    matches!(e, SftpError::Status(s) if s.status_code == StatusCode::NoSuchFile)
}

fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Dir,
    File,
    Link,
    /// Socket, pipa, atau perangkat: tidak punya isi untuk disalin (membuka pipa malah menggantung server).
    Special,
}

/// Jenis entri dari bit tipe pada izinnya. (`is_dir()` milik pustaka mencocokkan bitnya sebagian saja, sehingga socket
/// dan block device ikut dianggap folder — folder yang berisi socket jadi tidak bisa dihapus atau diunduh.)
fn kind(m: &FileAttributes) -> Kind {
    match m.permissions.unwrap_or(0) & 0xF000 {
        0x4000 => Kind::Dir,
        0xA000 => Kind::Link,
        0x8000 | 0 => Kind::File, // 0 = server tidak menyebut jenisnya
        _ => Kind::Special,
    }
}

/// Isi yang akan ditulis ke server.
struct Source<'a, R> {
    data: R,
    /// Path lokalnya, untuk pesan kesalahan.
    label: &'a Path,
    /// Izin untuk file yang belum ada di server.
    mode: Option<u32>,
    /// Ukuran yang harus sama persis dengan yang terbaca, bila perlu dipastikan.
    exact: Option<u64>,
}

/// Satu isi folder. Untuk tautan yang tujuannya terbaca, `kind` dan `attrs` milik tujuannya.
struct Entry {
    name: String,
    path: String,
    link: bool,
    kind: Kind,
    attrs: FileAttributes,
}

fn config() -> Config {
    Config {
        request_timeout_secs: TIMEOUT_SECS,
        ..Config::default()
    }
}

/// Kanal baru dengan subsistem SFTP yang sudah diterima server.
async fn open_channel(
    handle: &russh::client::Handle<Client>,
) -> Result<russh::ChannelStream<russh::client::Msg>, CoreError> {
    let mut channel = handle.channel_open_session().await.map_err(err)?;
    channel.request_subsystem(true, "sftp").await.map_err(err)?;
    let accepted = async {
        loop {
            match channel.wait().await {
                Some(russh::ChannelMsg::Success) => return true,
                Some(russh::ChannelMsg::Failure | russh::ChannelMsg::Close) | None => return false,
                Some(_) => {}
            }
        }
    };
    // Server yang tidak menjawab permintaan subsistem tetap dicoba; server yang menolak langsung ketahuan
    if let Ok(false) = tokio::time::timeout(std::time::Duration::from_secs(15), accepted).await {
        return Err(CoreError::Ssh {
            msg: "server ini tidak menyediakan SFTP (subsistem sftp ditolak)".into(),
        });
    }
    Ok(channel.into_stream())
}

impl SftpClient {
    /// Buka koneksi SSH lalu subsistem SFTP.
    pub async fn connect(target: SshTarget) -> Result<Arc<Self>, CoreError> {
        let handle = ssh::connect(&target).await?;
        let who = format!("{}@{}:{}", target.username, target.hostname, target.port);
        let sftp = SftpSession::new_with_config(open_channel(&handle).await?, config())
            .await
            .map_err(err)?;
        Ok(Arc::new(Self {
            sftp,
            handle: Mutex::new(Some(handle)),
            swapper: Mutex::new(Swapper::Untried),
            who,
        }))
    }

    /// Folder awal (home user di server).
    pub async fn home(&self) -> Result<String, CoreError> {
        self.sftp
            .canonicalize(".")
            .await
            .map_err(|e| at("folder awal", e))
    }

    pub async fn canonicalize(&self, path: String) -> Result<String, CoreError> {
        self.sftp
            .canonicalize(path.clone())
            .await
            .map_err(|e| at(&path, e))
    }

    /// Isi folder: folder dulu, lalu file, urut nama.
    pub async fn list(&self, path: String) -> Result<Vec<RemoteEntry>, CoreError> {
        let mut out: Vec<RemoteEntry> = self
            .entries(&path, true)
            .await
            .map_err(|e| at(&path, e))?
            .into_iter()
            .map(|e| RemoteEntry {
                is_dir: e.kind == Kind::Dir,
                is_symlink: e.link,
                size: e.attrs.size.unwrap_or(0),
                modified: e.attrs.mtime.map(i64::from).unwrap_or(0),
                permissions: e.attrs.permissions.unwrap_or(0) & 0o7777,
                name: e.name,
                path: e.path,
            })
            .collect();
        out.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
        Ok(out)
    }

    pub async fn mkdir(&self, path: String) -> Result<(), CoreError> {
        let r = match self.sftp.create_dir(path.clone()).await {
            Ok(()) => Ok(()),
            Err(e) => match self.sftp.symlink_metadata(path.clone()).await {
                Ok(_) => Err(refused(&path, "nama itu sudah dipakai")),
                Err(_) => Err(at(&path, e)),
            },
        };
        self.audit("sftp.mkdir", &path, &r);
        r
    }

    /// Ganti nama atau pindahkan. Tujuan yang sudah ada tidak pernah ditimpa (sebagian server menimpanya diam-diam).
    pub async fn rename(&self, from: String, to: String) -> Result<(), CoreError> {
        // Ganti huruf besar/kecil saja: di server yang tidak membedakannya, "tujuan" itu file yang sama
        let taken = from.to_lowercase() != to.to_lowercase()
            && self.sftp.symlink_metadata(to.clone()).await.is_ok();
        let r = if taken {
            Err(refused(&to, "nama itu sudah dipakai"))
        } else {
            self.sftp
                .rename(from.clone(), to.clone())
                .await
                .map_err(|e| at(&from, e))
        };
        self.audit("sftp.rename", &format!("{from} → {to}"), &r);
        r
    }

    pub async fn chmod(&self, path: String, mode: u32) -> Result<(), CoreError> {
        let r = self
            .set_mode(&path, mode & 0o7777)
            .await
            .map_err(|e| at(&path, e));
        self.audit("sftp.chmod", &format!("{path} {:o}", mode & 0o7777), &r);
        r
    }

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
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Izin asal ikut (dikurangi umask), supaya berkas rahasia tidak menjadi lebih terbuka dan skrip tetap bisa dijalankan
        #[cfg(unix)]
        options.mode(meta.permissions.unwrap_or(0o600) & 0o777 | 0o400);
        let mut dst = options.open(&temporary).await?;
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

    /// Create a new remote file; existing remote files are never replaced. The final name only appears once complete.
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
        let total = meta.len();
        let result = async {
            match self.sftp.symlink_metadata(remote.clone()).await {
                Ok(_) => return Err(refused(&remote, "nama itu sudah dipakai")),
                Err(SftpError::Status(_)) => {}
                Err(e) => return Err(at(&remote, e)),
            }
            self.discard_leftovers().await;
            progress.on_progress(0, total, name.clone());
            let mut done = 0;
            self.send_file(&path, &remote, &mut done, total, &progress, true)
                .await
        }
        .await;
        self.audit("sftp.upload", &format!("{local} → {remote}"), &result);
        result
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

    /// Simpan kembali berkas teks remote (maks. 1 MiB) dari Editor SFTP (menolak symlink/folder). Isi lama tetap utuh
    /// sampai isi baru lengkap di server (lihat [`SftpClient::send`]).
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
        struct Silent;
        impl TransferProgress for Silent {
            fn on_progress(&self, _: u64, _: u64, _: String) {}
            fn is_cancelled(&self) -> bool {
                false
            }
        }
        let progress: Arc<dyn TransferProgress> = Arc::new(Silent);
        let source = Source {
            data: content.as_bytes(),
            label: Path::new("isi editor"),
            mode: None,
            exact: None,
        };
        self.discard_leftovers().await;
        let r = self
            .send(source, &remote, &mut 0, content.len() as u64, &progress)
            .await;
        self.audit("sftp.edit", &remote, &r);
        r
    }

    /// Hapus file atau folder (beserta isinya). Tautan simbolik dihapus tautannya saja.
    pub async fn remove(&self, path: String) -> Result<(), CoreError> {
        let r = self.remove_inner(&path).await;
        self.audit("sftp.remove", &path, &r);
        r
    }

    /// Download file atau folder `remote` ke folder lokal `local_dir`. Item yang tidak bisa disalin apa adanya tidak
    /// menghentikan sisanya, tetapi hasil akhirnya kesalahan yang menyebutkannya (lihat juga `download_checked`).
    pub async fn download(
        &self,
        remote: String,
        local_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let r = async {
            safe_file_name(remote_name(&remote))?;
            let report = self.download_inner(&remote, &local_dir, &progress).await?;
            match report.summary() {
                s if s.is_empty() => Ok(()),
                s => Err(CoreError::Io {
                    msg: format!("selesai, kecuali {s}"),
                }),
            }
        }
        .await;
        self.audit("sftp.download", &format!("{remote} → {local_dir}"), &r);
        r
    }

    /// Seperti `download`, tetapi item yang dilewati dan nama yang disesuaikan dilaporkan sebagai hasil.
    pub async fn download_checked(
        &self,
        remote: String,
        local_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<DownloadReport, CoreError> {
        let r = self.download_inner(&remote, &local_dir, &progress).await;
        let note = r.as_ref().map(|d| d.summary()).unwrap_or_default();
        self.audit(
            "sftp.download",
            &format!(
                "{remote} → {local_dir}{}{note}",
                if note.is_empty() { "" } else { " — " }
            ),
            &r,
        );
        r
    }

    /// Upload file atau folder lokal ke folder server `remote_dir`.
    pub async fn upload(
        &self,
        local: String,
        remote_dir: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let name = Path::new(&local)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or("upload".into());
        let r = self
            .upload_inner(&local, &join(&remote_dir, &name), &progress)
            .await;
        self.audit("sftp.upload", &format!("{local} → {remote_dir}"), &r);
        r
    }

    /// Upload file atau folder lokal menjadi `remote_path` (nama di server tidak harus sama dengan nama lokalnya).
    pub async fn upload_as(
        &self,
        local: String,
        remote_path: String,
        progress: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let r = self.upload_inner(&local, &remote_path, &progress).await;
        self.audit("sftp.upload", &format!("{local} → {remote_path}"), &r);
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
    fn audit<T>(&self, kind: &str, detail: &str, r: &Result<T, CoreError>) {
        let msg = match r {
            Ok(_) => detail.to_string(),
            Err(e) => format!("{detail} — {e}"),
        };
        crate::audit::record(kind, &self.who, &msg, r.is_ok());
    }

    /// Isi folder apa adanya; dengan `follow`, tautan dilengkapi data tujuannya.
    async fn entries(&self, dir: &str, follow: bool) -> Result<Vec<Entry>, SftpError> {
        let mut out: Vec<Entry> = self
            .sftp
            .read_dir(dir.to_string())
            .await?
            .map(|e| {
                let (name, attrs) = (e.file_name(), e.metadata());
                Entry {
                    path: join(dir, &name),
                    link: kind(&attrs) == Kind::Link,
                    kind: kind(&attrs),
                    name,
                    attrs,
                }
            })
            .collect();
        // Yang perlu ditanyakan satu per satu: tautan, dan entri yang jenisnya tidak disebut server
        let ask: Vec<(usize, String)> = out
            .iter()
            .enumerate()
            .filter(|(_, e)| (follow && e.link) || e.attrs.permissions.unwrap_or(0) & 0xF000 == 0)
            .map(|(i, e)| (i, e.path.clone()))
            .collect();
        let mut answers = stream::iter(ask)
            .map(|(i, p)| async move {
                (
                    i,
                    if follow {
                        self.sftp.metadata(p).await
                    } else {
                        self.sftp.symlink_metadata(p).await
                    },
                )
            })
            .buffer_unordered(PARALLEL);
        while let Some((i, answer)) = answers.next().await {
            if let Ok(m) = answer {
                out[i].kind = kind(&m);
                out[i].attrs = m;
            }
        }
        Ok(out)
    }

    async fn set_mode(&self, path: &str, mode: u32) -> Result<(), SftpError> {
        let mut attrs = FileAttributes::empty();
        attrs.permissions = Some(mode);
        self.sftp.set_metadata(path.to_string(), attrs).await
    }

    // ---- Hapus ----

    async fn remove_inner(&self, path: &str) -> Result<(), CoreError> {
        // Garis miring di akhir membuat server mengikuti tautannya
        let path = path.trim_end_matches('/');
        if path.is_empty() || matches!(path.rsplit('/').next(), Some("." | "..")) {
            return Err(CoreError::Invalid {
                msg: "folder ini tidak bisa dihapus dari sini".into(),
            });
        }
        let meta = self
            .sftp
            .symlink_metadata(path.to_string())
            .await
            .map_err(|e| at(path, e))?;
        self.remove_tree(path.to_string(), kind(&meta)).await
    }

    async fn remove_tree(&self, path: String, what: Kind) -> Result<(), CoreError> {
        if what != Kind::Dir {
            return self
                .sftp
                .remove_file(path.clone())
                .await
                .map_err(|e| at(&path, e));
        }
        let entries = self.entries(&path, false).await.map_err(|e| at(&path, e))?;
        let (dirs, files): (Vec<_>, Vec<_>) =
            entries.into_iter().partition(|e| e.kind == Kind::Dir);
        for d in dirs {
            Box::pin(self.remove_tree(d.path, Kind::Dir)).await?;
        }
        let mut jobs = stream::iter(files)
            .map(|f| async move {
                self.sftp
                    .remove_file(f.path.clone())
                    .await
                    .map_err(|e| at(&f.path, e))
            })
            .buffer_unordered(PARALLEL);
        while let Some(r) = jobs.next().await {
            r?;
        }
        self.sftp
            .remove_dir(path.clone())
            .await
            .map_err(|e| at(&path, e))
    }

    // ---- Download ----

    async fn download_inner(
        &self,
        remote: &str,
        local_dir: &str,
        progress: &Arc<dyn TransferProgress>,
    ) -> Result<DownloadReport, CoreError> {
        let mut report = DownloadReport::default();
        let meta = self
            .sftp
            .metadata(remote.to_string())
            .await
            .map_err(|e| at(remote, e))?;
        let name = remote_name(remote);
        let local_name = local_file_name(name)?;
        if local_name != name {
            report.renamed.push(format!("{remote} → {local_name}"));
        }
        let wanted = Path::new(local_dir).join(&local_name);
        let folder = kind(&meta) == Kind::Dir;

        // Kumpulkan daftar file dulu agar total progress diketahui
        let mut files: Vec<(String, PathBuf, u64)> = vec![];
        if folder {
            let mut dirs = vec![];
            self.walk_remote(remote, &mut dirs, &mut files, &mut report, progress)
                .await?;
            let root = new_local_dir(&wanted).await?;
            for d in dirs {
                let d = root.join(d);
                tokio::fs::create_dir_all(&d)
                    .await
                    .map_err(|e| local_err(&d, e))?;
            }
            files.iter_mut().for_each(|f| f.1 = root.join(&f.1));
            report.path = root.to_string_lossy().into_owned();
        } else if kind(&meta) == Kind::Special {
            return Err(refused(remote, "bukan file biasa"));
        } else {
            files.push((remote.to_string(), wanted, meta.size.unwrap_or(0)));
        }

        let total: u64 = files.iter().map(|f| f.2).sum();
        let mut done = 0u64;
        let mut buf = vec![0u8; CHUNK];
        progress.on_progress(0, total, name.to_string());
        for (rpath, wanted, _) in files {
            if progress.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            let mut src = match self.sftp.open(rpath.clone()).await {
                Ok(f) => f,
                // Satu file yang tidak bisa dibaca tidak membatalkan seluruh folder
                Err(e @ SftpError::Status(_)) if folder => {
                    report.skipped.push(format!("{rpath}: {}", reason(&e)));
                    continue;
                }
                Err(e) => return Err(at(&rpath, e)),
            };
            let (mut dst, lpath) = new_local_file(&wanted).await?;
            if !folder {
                report.path = lpath.to_string_lossy().into_owned();
            } else if lpath != wanted {
                // Dua nama yang hanya beda huruf besar/kecil adalah file yang sama di Windows
                report.renamed.push(format!(
                    "{rpath} → {}",
                    lpath.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            let fname = remote_name(&rpath).to_string();
            let copied: Result<(), CoreError> = async {
                loop {
                    if progress.is_cancelled() {
                        return Err(CoreError::Cancelled);
                    }
                    let n = src.read(&mut buf).await.map_err(|e| at_io(&rpath, e))?;
                    if n == 0 {
                        return dst.flush().await.map_err(|e| local_err(&lpath, e));
                    }
                    dst.write_all(&buf[..n])
                        .await
                        .map_err(|e| local_err(&lpath, e))?;
                    done += n as u64;
                    progress.on_progress(done, total.max(done), fname.clone());
                }
            }
            .await;
            drop(dst);
            if let Err(e) = copied {
                // Jangan tinggalkan file setengah jadi yang tampak lengkap
                let _ = tokio::fs::remove_file(&lpath).await;
                return Err(e);
            }
        }
        progress.on_progress(total, total, name.to_string());
        Ok(report)
    }

    /// Daftar folder dan file di bawah `remote`, dengan path lokal relatif. Tautan ke file ikut (isinya yang diunduh);
    /// tautan ke folder tidak diikuti, karena bisa menunjuk ke induknya sendiri atau ke seluruh isi server.
    async fn walk_remote(
        &self,
        remote: &str,
        dirs: &mut Vec<PathBuf>,
        files: &mut Vec<(String, PathBuf, u64)>,
        report: &mut DownloadReport,
        progress: &Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let mut todo = vec![(remote.to_string(), PathBuf::new())];
        while let Some((dir, local)) = todo.pop() {
            if progress.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            let entries = match self.entries(&dir, true).await {
                Ok(v) => v,
                Err(e @ SftpError::Status(_)) if !local.as_os_str().is_empty() => {
                    report.skipped.push(format!("{dir}: {}", reason(&e)));
                    continue;
                }
                Err(e) => return Err(at(&dir, e)),
            };
            for e in entries {
                // Nama dari server tidak dipercaya: yang mencoba keluar dari folder tujuan menghentikan unduhan
                let name = local_file_name(&e.name)?;
                let skip = match e.kind {
                    Kind::Dir if e.link => Some("tautan ke folder"),
                    Kind::Link => Some("tautan rusak"),
                    Kind::Special => Some("bukan file biasa"),
                    _ => None,
                };
                if let Some(why) = skip {
                    report.skipped.push(format!("{}: {why}", e.path));
                    continue;
                }
                if name != e.name {
                    report.renamed.push(format!("{} → {name}", e.path));
                }
                match e.kind {
                    Kind::Dir => todo.push((e.path, local.join(name))),
                    _ => files.push((e.path, local.join(name), e.attrs.size.unwrap_or(0))),
                }
            }
            dirs.push(local);
        }
        Ok(())
    }

    // ---- Upload ----

    async fn upload_inner(
        &self,
        local: &str,
        target: &str,
        progress: &Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        self.discard_leftovers().await;
        let (root, to) = (PathBuf::from(local), target.to_string());
        let (dirs, files) = tokio::task::spawn_blocking(move || local_tree(&root, &to))
            .await
            .map_err(|e| CoreError::Io { msg: e.to_string() })??;
        for d in dirs {
            if progress.is_cancelled() {
                return Err(CoreError::Cancelled);
            }
            if let Err(e) = self.sftp.create_dir(d.clone()).await {
                // Folder yang sudah ada dipakai (isinya digabung); selain itu memang gagal
                match self.sftp.metadata(d.clone()).await {
                    Ok(m) if kind(&m) == Kind::Dir => {}
                    Ok(_) => return Err(refused(&d, "sudah ada sebagai file")),
                    Err(_) => return Err(at(&d, e)),
                }
            }
        }
        let name = remote_name(target).to_string();
        let total: u64 = files.iter().map(|f| f.2).sum();
        let mut done = 0u64;
        progress.on_progress(0, total, name.clone());
        for (lp, rp, _) in files {
            self.send_file(&lp, &rp, &mut done, total, progress, false)
                .await?;
        }
        progress.on_progress(total, total, name);
        Ok(())
    }

    async fn send_file(
        &self,
        lp: &Path,
        rp: &str,
        done: &mut u64,
        total: u64,
        progress: &Arc<dyn TransferProgress>,
        exact: bool,
    ) -> Result<(), CoreError> {
        let data = tokio::fs::File::open(lp)
            .await
            .map_err(|e| local_err(lp, e))?;
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            data.metadata()
                .await
                .ok()
                .map(|m| m.permissions().mode() & 0o7777)
        };
        #[cfg(not(unix))]
        let mode = None;
        let source = Source {
            data,
            label: lp,
            mode,
            exact: exact.then_some(total),
        };
        self.send(source, rp, done, total, progress).await
    }

    /// Unggah satu file. Isi baru ditulis ke file sementara di folder yang sama lalu menggantikan file tujuan setelah
    /// lengkap: batal atau koneksi putus hanya menyisakan file sementara, file lamanya utuh. Izin, pemilik, dan grup
    /// file lama dipertahankan. Bila pemiliknya tidak bisa dipertahankan (bukan root) atau foldernya tidak bisa
    /// ditulisi, file lama ditulis langsung selama server mengizinkannya.
    async fn send<R: AsyncRead + Unpin>(
        &self,
        mut source: Source<'_, R>,
        rp: &str,
        done: &mut u64,
        total: u64,
        progress: &Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let (lp, before) = (source.label, *done);
        let (target, old) = self.upload_target(rp).await?;
        if progress.is_cancelled() {
            return Err(CoreError::Cancelled);
        }

        let (tmp, mut dst) = match (self.new_part(&target, old.as_ref()).await, &old) {
            (Ok((tmp, dst)), None) => (Some(tmp), dst),
            (Ok((tmp, dst)), Some(m)) if self.keep_owner(&dst, m).await => (Some(tmp), dst),
            (Ok((tmp, dst)), Some(_)) => match self.open_in_place(&target).await {
                Ok(direct) => {
                    drop(dst);
                    self.discard(&tmp).await;
                    (None, direct)
                }
                Err(_) => (Some(tmp), dst), // tidak boleh ditulisi: hanya bisa diganti (pemiliknya ikut berganti)
            },
            (Err(e @ SftpError::Status(_)), Some(_)) => match self.open_in_place(&target).await {
                Ok(direct) => (None, direct),
                Err(_) => return Err(at(&target, e)),
            },
            (Err(e), _) if missing(&e) => {
                return Err(refused(&target, "folder tujuannya tidak ada di server"));
            }
            (Err(e), _) => return Err(at(&target, e)),
        };

        let fname = remote_name(rp).to_string();
        let sent: Result<(), CoreError> = async {
            let mut buf = vec![0u8; CHUNK];
            loop {
                if progress.is_cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let n = source
                    .data
                    .read(&mut buf)
                    .await
                    .map_err(|e| local_err(lp, e))?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).await.map_err(|e| at_io(rp, e))?;
                *done += n as u64;
                progress.on_progress(*done, total.max(*done), fname.clone());
            }
            if source.exact.is_some_and(|n| n != *done - before) {
                return Err(CoreError::Invalid {
                    msg: "Ukuran berkas lokal berubah selama transfer".into(),
                });
            }
            dst.flush().await.map_err(|e| at_io(rp, e))?;
            dst.shutdown().await.map_err(|e| at_io(rp, e))
        }
        .await;
        drop(dst);

        let Some(tmp) = tmp else {
            return sent.map_err(|e| refused(&target, &format!("isinya belum lengkap karena terhenti di tengah ({e}) — unggah ulang file ini")));
        };
        if let Err(e) = sent {
            match e {
                // Koneksi putus: jangan menunggu jawaban lagi, buang saat tersambung kembali
                CoreError::Ssh { .. } => self.remember(&tmp),
                _ => self.discard(&tmp).await,
            }
            return Err(e);
        }

        // Izin persis seperti file lama (server menerapkan umask saat membuat, dan ganti pemilik menghapus setuid);
        // file baru ikut izin file lokalnya (unix).
        let mode = match &old {
            Some(m) => m.permissions.map(|p| p & 0o7777),
            None => source.mode,
        };
        if let Some(m) = mode {
            let _ = self.set_mode(&tmp, m).await;
        }
        self.replace(&tmp, &target, old.is_some()).await
    }

    /// File yang akan ditulis beserta data file lamanya. Tautan diikuti, supaya yang berubah file tujuannya.
    async fn upload_target(&self, rp: &str) -> Result<(String, Option<FileAttributes>), CoreError> {
        let mut target = rp.to_string();
        let mut found = self.sftp.symlink_metadata(target.clone()).await;
        if found.as_ref().is_ok_and(|m| kind(m) == Kind::Link) {
            target = self
                .sftp
                .canonicalize(target)
                .await
                .map_err(|e| at(rp, e))?;
            found = self.sftp.metadata(target.clone()).await;
        }
        match found {
            Ok(m) => match kind(&m) {
                Kind::Dir => Err(refused(rp, "sudah ada sebagai folder")),
                Kind::Special => Err(refused(rp, "bukan file biasa")),
                _ => Ok((target, Some(m))),
            },
            Err(SftpError::Status(_)) => Ok((target, None)), // belum ada (kode jawabannya berbeda-beda antarserver)
            Err(e) => Err(at(rp, e)),
        }
    }

    /// File sementara baru di folder `target`. Nama acak + EXCLUDE: tidak pernah menimpa atau mengikuti file orang lain.
    async fn new_part(
        &self,
        target: &str,
        old: Option<&FileAttributes>,
    ) -> Result<(String, RemoteFile), SftpError> {
        let tmp = side_name(target, "goshell-part");
        let mut attrs = FileAttributes::empty();
        // Sejak awal seketat file lamanya, supaya isi file rahasia (0600) tidak sempat terbaca pengguna lain
        attrs.permissions = old.and_then(|m| m.permissions).map(|p| p & 0o777);
        let f = self
            .sftp
            .open_with_flags_and_attributes(
                tmp.clone(),
                OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                attrs,
            )
            .await?;
        Ok((tmp, f))
    }

    async fn open_in_place(&self, target: &str) -> Result<RemoteFile, SftpError> {
        self.sftp
            .open_with_flags(target.to_string(), OpenFlags::WRITE | OpenFlags::TRUNCATE)
            .await
    }

    /// Pasang pemilik dan grup file lama pada file sementara. `false` = server tidak mengizinkan.
    async fn keep_owner(&self, dst: &RemoteFile, old: &FileAttributes) -> bool {
        let same = |m: &FileAttributes| m.uid.is_none() || (m.uid, m.gid) == (old.uid, old.gid);
        let Ok(now) = dst.metadata().await else {
            return true;
        }; // tidak bisa dibandingkan
        if old.uid.is_none() || same(&now) {
            return true;
        }
        let mut attrs = FileAttributes::empty();
        (attrs.uid, attrs.gid) = (old.uid, old.gid);
        if dst.set_metadata(attrs.clone()).await.is_ok()
            && dst.metadata().await.is_ok_and(|m| same(&m))
        {
            return true;
        }
        // Grupnya saja sering masih boleh; dipakai bila file lamanya ternyata hanya bisa diganti
        attrs.uid = now.uid;
        let _ = dst.set_metadata(attrs).await;
        false
    }

    /// Jadikan `tmp` sebagai `target`. File lama tidak pernah hilang: diganti dalam satu langkah bila server bisa, kalau
    /// tidak disisihkan dulu dan dikembalikan saat penggantian gagal.
    async fn replace(&self, tmp: &str, target: &str, exists: bool) -> Result<(), CoreError> {
        if exists && self.swap(tmp, target).await {
            return Ok(());
        }
        let Err(e) = self.sftp.rename(tmp.to_string(), target.to_string()).await else {
            return Ok(());
        };
        if !exists || !matches!(e, SftpError::Status(_)) {
            self.abandon(tmp, &e).await;
            return Err(at(target, e));
        }
        // SFTP v3 menolak rename ke nama yang sudah ada
        let backup = side_name(target, "goshell-lama");
        let lost = |e: SftpError| {
            refused(
                target,
                &format!(
                    "penggantian terhenti di tengah ({}). Isi lama ada di {backup}, isi baru ada di {tmp}",
                    reason(&e)
                ),
            )
        };
        if let Err(e) = self.sftp.rename(target.to_string(), backup.clone()).await {
            if !matches!(e, SftpError::Status(_)) {
                return Err(lost(e)); // bisa jadi sudah terlaksana sebelum koneksi putus
            }
            self.discard(tmp).await;
            return Err(at(target, e));
        }
        if let Err(e) = self.sftp.rename(tmp.to_string(), target.to_string()).await {
            if self
                .sftp
                .rename(backup.clone(), target.to_string())
                .await
                .is_err()
            {
                return Err(lost(e));
            }
            self.discard(tmp).await;
            return Err(at(target, e));
        }
        self.discard(&backup).await;
        Ok(())
    }

    /// Ganti `to` dengan `from` dalam satu langkah lewat ekstensi OpenSSH. `false` = tidak didukung atau ditolak.
    async fn swap(&self, from: &str, to: &str) -> bool {
        let mut swapper = self.swapper.lock().await;
        if matches!(*swapper, Swapper::Untried) {
            *swapper = self.open_swapper().await;
        }
        let Swapper::Ready(raw) = &*swapper else {
            return false;
        };
        let mut data = vec![];
        for s in [from, to] {
            data.extend((s.len() as u32).to_be_bytes());
            data.extend(s.as_bytes());
        }
        let answer = raw.extended(POSIX_RENAME, data).await;
        if let Ok(Packet::Status(s)) = answer {
            return s.status_code == StatusCode::Ok;
        }
        // Kanalnya putus: buka lagi lain kali, dan cek apakah perintahnya sempat terlaksana
        *swapper = Swapper::Untried;
        self.sftp
            .symlink_metadata(from.to_string())
            .await
            .is_err_and(|e| missing(&e))
    }

    async fn open_swapper(&self) -> Swapper {
        let handle = self.handle.lock().await;
        let Some(handle) = handle.as_ref() else {
            return Swapper::Unsupported;
        };
        let Ok(stream) = open_channel(handle).await else {
            return Swapper::Unsupported;
        };
        let raw = RawSftpSession::new_with_config(stream, config());
        match raw.init().await {
            Ok(v) if v.extensions.contains_key(POSIX_RENAME) => Swapper::Ready(raw),
            _ => Swapper::Unsupported,
        }
    }

    /// Hapus file sementara buatan sendiri; bila koneksinya putus, diingat untuk upload berikutnya.
    async fn discard(&self, path: &str) {
        if let Err(e) = self.sftp.remove_file(path.to_string()).await
            && !matches!(e, SftpError::Status(_))
        {
            self.remember(path);
        }
    }

    async fn abandon(&self, tmp: &str, e: &SftpError) {
        if matches!(e, SftpError::Status(_)) {
            self.discard(tmp).await
        } else {
            self.remember(tmp)
        }
    }

    fn remember(&self, path: &str) {
        LEFTOVERS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((self.who.clone(), path.to_string()));
    }

    async fn discard_leftovers(&self) {
        let mine: Vec<_> = {
            let mut all = LEFTOVERS.lock().unwrap_or_else(|p| p.into_inner());
            all.extract_if(.., |(who, _)| *who == self.who)
                .map(|(_, path)| path)
                .collect()
        };
        for path in mine {
            self.discard(&path).await;
        }
    }
}

/// Nama terakhir dari path server (selalu `/`, juga saat berjalan di Windows).
fn remote_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("download")
}

/// Nama acak di folder yang sama: `<nama>.<acak>.<akhiran>`, atau tanpa namanya bila melewati batas 255 byte.
fn side_name(target: &str, suffix: &str) -> String {
    let (dir, name) = target.split_at(target.rfind('/').map_or(0, |i| i + 1));
    let id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let full = format!("{name}.{id}.{suffix}");
    if full.len() > 255 {
        format!("{dir}.{id}.{suffix}")
    } else {
        format!("{dir}{full}")
    }
}

type LocalTree = (Vec<String>, Vec<(PathBuf, String, u64)>);

/// Folder yang harus dibuat (urut dari induk) dan file yang harus dikirim untuk `root` → `target`.
fn local_tree(root: &Path, target: &str) -> Result<LocalTree, CoreError> {
    let meta = std::fs::metadata(root).map_err(|e| local_err(root, e))?;
    if !meta.is_dir() {
        return Ok((
            vec![],
            vec![(root.to_path_buf(), target.to_string(), meta.len())],
        ));
    }
    let real = root.canonicalize().map_err(|e| local_err(root, e))?;
    let (mut dirs, mut files) = (vec![target.to_string()], vec![]);
    walk_local(root, target, &mut vec![real], &mut dirs, &mut files)?;
    Ok((dirs, files))
}

/// `real` = path asli folder ini dan folder-folder tempat sebuah tautan diikuti. Tautan (symlink/junction) diikuti
/// seperti di File Explorer, kecuali yang menunjuk ke induknya sendiri.
fn walk_local(
    dir: &Path,
    remote: &str,
    real: &mut Vec<PathBuf>,
    dirs: &mut Vec<String>,
    files: &mut Vec<(PathBuf, String, u64)>,
) -> Result<(), CoreError> {
    for entry in std::fs::read_dir(dir).map_err(|e| local_err(dir, e))? {
        let entry = entry.map_err(|e| local_err(dir, e))?;
        let (path, name) = (entry.path(), entry.file_name());
        if name == ".DS_Store" {
            continue;
        }
        let rp = join(remote, &name.to_string_lossy());
        let ft = entry.file_type().map_err(|e| local_err(&path, e))?;
        let meta = if ft.is_symlink() {
            match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            } // tautan rusak: tidak ada isinya
        } else {
            entry.metadata().map_err(|e| local_err(&path, e))?
        };
        if meta.is_dir() {
            let here = real.last().cloned().unwrap_or_default();
            let depth = real.len();
            if ft.is_symlink() {
                let Ok(to) = path.canonicalize() else {
                    continue;
                };
                if real.iter().any(|r| r.starts_with(&to)) {
                    continue;
                }
                real.push(to);
            } else {
                *real.last_mut().expect("selalu berisi folder awal") = here.join(&name);
            }
            dirs.push(rp.clone());
            walk_local(&path, &rp, real, dirs, files)?;
            real.truncate(depth);
            *real.last_mut().expect("selalu berisi folder awal") = here;
        } else if meta.is_file() {
            files.push((path, rp, meta.len()));
        }
    }
    Ok(())
}

/// Nama pengganti bila sudah dipakai: "nama (1).ext", untuk folder "nama (1)".
fn numbered(path: &Path, i: u32, dir: bool) -> PathBuf {
    let text = |s: Option<&std::ffi::OsStr>| {
        s.map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if dir {
        return path.with_file_name(format!("{} ({i})", text(path.file_name())));
    }
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    path.with_file_name(format!("{} ({i}){ext}", text(path.file_stem())))
}

/// File lokal baru tanpa pernah menimpa yang sudah ada.
async fn new_local_file(wanted: &Path) -> Result<(tokio::fs::File, PathBuf), CoreError> {
    let mut path = wanted.to_path_buf();
    for i in 1.. {
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists || path.is_dir() => {
                path = numbered(wanted, i, false)
            }
            Err(e) => return Err(local_err(&path, e)),
        }
    }
    unreachable!()
}

async fn new_local_dir(wanted: &Path) -> Result<PathBuf, CoreError> {
    let mut path = wanted.to_path_buf();
    for i in 1.. {
        match tokio::fs::create_dir(&path).await {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                path = numbered(wanted, i, true)
            }
            Err(e) => return Err(local_err(&path, e)),
        }
    }
    unreachable!()
}
