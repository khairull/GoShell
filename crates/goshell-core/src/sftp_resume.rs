//! Persistable plans contain paths/identity only. Partial contents are revalidated with SHA-256 before reuse.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::SeekFrom;
use tokio::io::{AsyncRead, AsyncSeek, AsyncSeekExt, AsyncWrite};
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct FileStamp {
    pub size: u64,
    pub modified: Option<u64>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PlannedFile {
    pub relative: String,
    pub stamp: FileStamp,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ResumePlan {
    pub id: String,
    pub upload: bool,
    pub folder: bool,
    pub source: String,
    pub target: String,
    pub staging: String,
    pub directories: Vec<String>,
    pub files: Vec<PlannedFile>,
    pub total: u64,
}
fn bad(s: &str) -> CoreError {
    CoreError::Invalid { msg: s.into() }
}
fn stop(p: &dyn TransferProgress) -> Result<(), CoreError> {
    if p.is_cancelled() {
        Err(CoreError::Cancelled)
    } else {
        Ok(())
    }
}
fn local_stamp(m: &std::fs::Metadata) -> FileStamp {
    FileStamp {
        size: m.len(),
        modified: m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_nanos()).ok()),
    }
}
fn local_mode(_m: &std::fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(_m.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    None
}
fn remote_stamp(m: &FileAttributes) -> Result<FileStamp, CoreError> {
    if m.permissions.map(|v| v & 0o170000) != Some(0o100000) {
        return Err(bad("Sumber/parsial harus berkas biasa tanpa symlink"));
    }
    Ok(FileStamp {
        size: m.size.ok_or_else(|| bad("Ukuran berkas tidak diketahui"))?,
        modified: m.mtime.map(u64::from),
    })
}
fn relative(name: &str) -> Result<(), CoreError> {
    if name.is_empty() {
        return Ok(());
    }
    if name.split('/').count() > 64 {
        return Err(bad("Path terlalu dalam"));
    }
    for part in name.split('/') {
        safe_file_name(part)?;
    }
    Ok(())
}
impl ResumePlan {
    pub fn validate(&self) -> Result<(), CoreError> {
        if uuid::Uuid::parse_str(&self.id).is_err()
            || self.files.len() + self.directories.len() > 20000
            || self.files.iter().any(|f| relative(&f.relative).is_err())
            || self
                .directories
                .iter()
                .any(|d| d.is_empty() || relative(d).is_err())
        {
            return Err(bad("Manifest transfer tidak valid"));
        }
        if !self.folder
            && (self.files.len() != 1
                || !self.files[0].relative.is_empty()
                || !self.directories.is_empty())
        {
            return Err(bad("Manifest berkas tunggal tidak valid"));
        }
        if !self.upload {
            let mut paths = std::collections::HashSet::new();
            for rel in self
                .directories
                .iter()
                .chain(self.files.iter().map(|f| &f.relative))
            {
                // Selain Windows, disk tujuan sudah diperiksa `reject_name_clash`
                let name = if cfg!(windows) {
                    rel.to_uppercase()
                } else {
                    rel.clone()
                };
                if !paths.insert(name) {
                    return Err(bad("Nama item bertabrakan pada disk tujuan"));
                }
            }
        }
        let staging = if self.upload {
            let parent = self
                .target
                .rsplit_once('/')
                .ok_or_else(|| bad("Tujuan remote tidak valid"))?
                .0;
            join(parent, &format!(".goshell-{}.part", self.id))
        } else {
            Path::new(&self.target)
                .parent()
                .ok_or_else(|| bad("Tujuan lokal tidak valid"))?
                .join(format!(".goshell-{}.part", self.id))
                .to_string_lossy()
                .into_owned()
        };
        if staging != self.staging
            || self
                .files
                .iter()
                .try_fold(0u64, |n, f| n.checked_add(f.stamp.size))
                != Some(self.total)
        {
            return Err(bad("Staging atau ukuran manifest tidak valid"));
        }
        Ok(())
    }
}
fn child(root: &str, rel: &str, local: bool) -> String {
    if rel.is_empty() {
        root.into()
    } else if local {
        Path::new(root).join(rel).to_string_lossy().into()
    } else {
        join(root, rel)
    }
}
async fn local_open(
    path: &Path,
    write: bool,
    exists: bool,
    _mode: Option<u32>,
) -> Result<tokio::fs::File, CoreError> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(write).create_new(write && !exists);
    // Izin asal ikut (dikurangi umask); pemilik tetap boleh menulis supaya transfer bisa dilanjutkan
    #[cfg(unix)]
    if let Some(mode) = _mode {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode & 0o777 | 0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x00200000);
    }
    let file = o.open(path)?;
    if !tree::ordinary(&file.metadata()?) || !file.metadata()?.is_file() {
        return Err(bad("Symlink/reparse atau berkas khusus ditolak"));
    }
    Ok(tokio::fs::File::from_std(file))
}
async fn copying<
    R: AsyncRead + AsyncSeek + Unpin,
    W: AsyncRead + AsyncWrite + AsyncSeek + Unpin,
>(
    src: &mut R,
    dst: &mut W,
    stamp: &FileStamp,
    offset: u64,
    done: u64,
    total: u64,
    label: &str,
    p: &dyn TransferProgress,
    verify_only: bool,
) -> Result<(), CoreError> {
    if offset > stamp.size || verify_only && offset != stamp.size {
        return Err(bad("Ukuran tujuan/parsial berbeda dari sumber"));
    }
    if offset > 0 && stamp.modified.is_none() {
        return Err(bad(
            "Server tidak menyediakan identitas waktu berkas; mulai transfer baru",
        ));
    }
    src.seek(SeekFrom::Start(0)).await?;
    dst.seek(SeekFrom::Start(0)).await?;
    let (mut a, mut b) = (Sha256::new(), Sha256::new());
    let (mut x, mut y) = (vec![0; CHUNK], vec![0; CHUNK]);
    let mut left = offset;
    while left > 0 {
        stop(p)?;
        let n = (left as usize).min(CHUNK);
        tokio::time::timeout(
            std::time::Duration::from_secs(20),
            src.read_exact(&mut x[..n]),
        )
        .await
        .map_err(|_| bad("Verifikasi sumber habis waktu"))??;
        tokio::time::timeout(
            std::time::Duration::from_secs(20),
            dst.read_exact(&mut y[..n]),
        )
        .await
        .map_err(|_| bad("Verifikasi parsial habis waktu"))??;
        a.update(&x[..n]);
        b.update(&y[..n]);
        left -= n as u64;
    }
    if a.finalize() != b.finalize() {
        return Err(bad(
            "Isi parsial berbeda dari prefix sumber. Hapus transfer ini lalu buat transfer baru.",
        ));
    }
    let mut copied = offset;
    p.on_progress(done + copied, total, label.into());
    while copied < stamp.size {
        stop(p)?;
        let n = ((stamp.size - copied) as usize).min(CHUNK);
        let n = tokio::time::timeout(std::time::Duration::from_secs(20), src.read(&mut x[..n]))
            .await
            .map_err(|_| bad("Sumber tidak merespons selama 20 detik"))??;
        if n == 0 {
            return Err(bad("Sumber berakhir sebelum ukuran yang dijanjikan"));
        }
        tokio::time::timeout(std::time::Duration::from_secs(20), dst.write_all(&x[..n]))
            .await
            .map_err(|_| bad("Tujuan tidak merespons selama 20 detik"))??;
        copied += n as u64;
        p.on_progress(done + copied, total, label.into());
    }
    stop(p)?;
    if !verify_only {
        dst.flush().await?;
    }
    Ok(())
}
impl SftpClient {
    pub async fn prepare_resumable(
        &self,
        id: String,
        upload: bool,
        source: String,
        destination: String,
        folder: bool,
        p: Arc<dyn TransferProgress>,
    ) -> Result<ResumePlan, CoreError> {
        if uuid::Uuid::parse_str(&id).is_err() {
            return Err(bad("ID transfer tidak valid"));
        }
        let mut directories = vec![];
        let mut files = vec![];
        let (source, target, staging) = if upload {
            let original = std::fs::symlink_metadata(&source)?;
            let source = std::fs::canonicalize(&source)?;
            if !tree::ordinary(&original) || original.is_dir() != folder {
                return Err(bad("Pilih jenis sumber yang sesuai tanpa symlink"));
            }
            let name = source
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| bad("Nama sumber tidak valid"))?;
            safe_file_name(name)?;
            let remote = self.sftp.canonicalize(destination).await.map_err(err)?;
            let target = join(&remote, name);
            if self.sftp.try_exists(target.clone()).await.map_err(err)? {
                return Err(bad("Nama tujuan sudah ada. Pilih nama/tujuan baru."));
            }
            if folder {
                let mut plan = tree::Plan::default();
                tree::scan_local(&source, "", 0, &mut plan, p.as_ref())?;
                directories = plan.dirs;
                for (rel, _) in plan.files {
                    let m = std::fs::symlink_metadata(source.join(&rel))?;
                    files.push(PlannedFile {
                        relative: rel,
                        stamp: local_stamp(&m),
                    });
                }
            } else {
                files.push(PlannedFile {
                    relative: String::new(),
                    stamp: local_stamp(&original),
                });
            }
            (
                source.to_string_lossy().into_owned(),
                target,
                join(&remote, &format!(".goshell-{id}.part")),
            )
        } else {
            let source = self.sftp.canonicalize(source).await.map_err(err)?;
            let m = self
                .sftp
                .symlink_metadata(source.clone())
                .await
                .map_err(err)?;
            if m.is_symlink() || m.is_dir() != folder {
                return Err(bad("Pilih jenis sumber yang sesuai tanpa symlink"));
            }
            let target = if folder {
                let name = source
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("");
                safe_file_name(name)?;
                std::fs::canonicalize(destination)?.join(name)
            } else {
                let path = Path::new(&destination);
                let parent = std::fs::canonicalize(
                    path.parent()
                        .ok_or_else(|| bad("Folder tujuan tidak valid"))?,
                )?;
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(|| bad("Nama tujuan tidak valid"))?;
                safe_file_name(name)?;
                parent.join(name)
            };
            if target.try_exists()? {
                return Err(bad(
                    "Resume memakai tujuan baru; berkas yang sudah ada tidak ditimpa",
                ));
            }
            if folder {
                let mut plan = tree::Plan::default();
                self.scan_remote(&source, "", 0, &mut plan, p.as_ref())
                    .await?;
                tree::reject_name_clash(&plan, target.parent().unwrap())?;
                directories = plan.dirs;
                for (rel, _) in plan.files {
                    let m = self
                        .sftp
                        .symlink_metadata(join(&source, &rel))
                        .await
                        .map_err(err)?;
                    files.push(PlannedFile {
                        stamp: remote_stamp(&m)?,
                        relative: rel,
                    });
                }
            } else {
                files.push(PlannedFile {
                    relative: String::new(),
                    stamp: remote_stamp(&m)?,
                });
            }
            let staging = target.parent().unwrap().join(format!(".goshell-{id}.part"));
            (
                source,
                target.to_string_lossy().into_owned(),
                staging.to_string_lossy().into_owned(),
            )
        };
        stop(p.as_ref())?;
        let total = files
            .iter()
            .try_fold(0u64, |n, f| n.checked_add(f.stamp.size))
            .ok_or_else(|| bad("Ukuran transfer terlalu besar"))?;
        let plan = ResumePlan {
            id,
            upload,
            folder,
            source,
            target,
            staging,
            directories,
            files,
            total,
        };
        plan.validate()?;
        Ok(plan)
    }
    /// Memastikan sumber belum berubah; hasilnya izin sumber saat ini.
    async fn source_matches(
        &self,
        plan: &ResumePlan,
        file: &PlannedFile,
    ) -> Result<Option<u32>, CoreError> {
        let mode;
        let source = child(&plan.source, &file.relative, plan.upload);
        let stamp = if plan.upload {
            let m = std::fs::symlink_metadata(source)?;
            if !m.is_file() || !tree::ordinary(&m) {
                return Err(bad("Jenis sumber lokal berubah"));
            }
            mode = local_mode(&m);
            local_stamp(&m)
        } else {
            let m = self.sftp.symlink_metadata(source).await.map_err(err)?;
            mode = m.permissions.map(|v| v & 0o777);
            remote_stamp(&m)?
        };
        if stamp != file.stamp {
            return Err(bad(
                "Identitas sumber berubah (ukuran/waktu). Mulai transfer baru.",
            ));
        }
        Ok(mode)
    }
    pub async fn run_resumable(
        &self,
        plan: &ResumePlan,
        p: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        plan.validate()?;
        let anchor = if plan.upload && plan.folder {
            Path::new(&plan.source)
        } else if plan.upload {
            Path::new(&plan.source)
                .parent()
                .ok_or_else(|| bad("Sumber lokal tidak valid"))?
        } else {
            Path::new(&plan.target)
                .parent()
                .ok_or_else(|| bad("Tujuan lokal tidak valid"))?
        };
        if std::fs::canonicalize(anchor)? != anchor {
            return Err(bad(
                "Direktori lokal berpindah atau berubah menjadi junction",
            ));
        }
        stop(p.as_ref())?;
        let committed = if plan.upload {
            self.sftp
                .try_exists(plan.target.clone())
                .await
                .map_err(err)?
        } else {
            Path::new(&plan.target).try_exists()?
        };
        let staging = if committed {
            &plan.target
        } else {
            &plan.staging
        };
        if plan.folder {
            for rel in std::iter::once("").chain(plan.directories.iter().map(String::as_str)) {
                stop(p.as_ref())?;
                let path = child(staging, rel, !plan.upload);
                if plan.upload {
                    if self.sftp.try_exists(path.clone()).await.map_err(err)? {
                        let m = self.sftp.symlink_metadata(path).await.map_err(err)?;
                        if !m.is_dir() || m.is_symlink() {
                            return Err(bad("Direktori staging bukan folder biasa"));
                        }
                    } else {
                        if committed {
                            return Err(bad("Tujuan akhir tidak lengkap"));
                        }
                        self.sftp.create_dir(path.clone()).await.map_err(err)?;
                        self.chmod(path, 0o700).await?;
                    }
                } else {
                    let path = Path::new(&path);
                    if path.try_exists()? {
                        let m = std::fs::symlink_metadata(path)?;
                        if !m.is_dir() || !tree::ordinary(&m) {
                            return Err(bad("Direktori lokal bukan folder biasa"));
                        }
                    } else {
                        if committed {
                            return Err(bad("Tujuan akhir tidak lengkap"));
                        }
                        self.create_local_dir(&child(&plan.source, rel, false), path)
                            .await?;
                    }
                }
            }
        }
        let mut done = 0;
        for file in &plan.files {
            stop(p.as_ref())?;
            let mode = self.source_matches(plan, file).await?;
            let source = child(&plan.source, &file.relative, plan.upload);
            let destination = child(staging, &file.relative, !plan.upload);
            let label = if file.relative.is_empty() {
                plan.target.rsplit(['/', '\\']).next().unwrap_or("transfer")
            } else {
                &file.relative
            };
            if plan.upload {
                let mut src = local_open(Path::new(&source), false, true, None).await?;
                if local_stamp(&src.metadata().await?) != file.stamp {
                    return Err(bad("Sumber lokal berubah saat dibuka"));
                }
                let exists = self
                    .sftp
                    .try_exists(destination.clone())
                    .await
                    .map_err(err)?;
                if committed && !exists {
                    return Err(bad("Tujuan akhir belum lengkap"));
                }
                let offset = if exists {
                    remote_stamp(
                        &self
                            .sftp
                            .symlink_metadata(destination.clone())
                            .await
                            .map_err(err)?,
                    )?
                    .size
                } else {
                    0
                };
                let flags = if committed {
                    OpenFlags::READ
                } else if exists {
                    OpenFlags::READ | OpenFlags::WRITE
                } else {
                    OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::READ | OpenFlags::WRITE
                };
                let mut dst = self
                    .sftp
                    .open_with_flags(destination.clone(), flags)
                    .await
                    .map_err(err)?;
                // Sebelum isinya dikirim, supaya berkas rahasia tidak sempat terbuka. Server tanpa chmod tetap bisa dipakai
                // Diulang saat melanjutkan, karena transfer bisa terputus tepat setelah berkasnya dibuat
                if let Some(mode) = mode.filter(|_| !committed) {
                    let _ = self.set_mode(&destination, mode | 0o600).await;
                }
                copying(
                    &mut src,
                    &mut dst,
                    &file.stamp,
                    offset,
                    done,
                    plan.total,
                    label,
                    p.as_ref(),
                    committed,
                )
                .await?;
                if !committed {
                    dst.flush().await?;
                    dst.shutdown().await?;
                }
            } else {
                let mut src = self.sftp.open(source).await.map_err(err)?;
                let path = Path::new(&destination);
                let exists = path.try_exists()?;
                if committed && !exists {
                    return Err(bad("Tujuan akhir belum lengkap"));
                }
                let mut dst = local_open(path, !committed, exists, mode).await?;
                let offset = dst.metadata().await?.len();
                copying(
                    &mut src,
                    &mut dst,
                    &file.stamp,
                    offset,
                    done,
                    plan.total,
                    label,
                    p.as_ref(),
                    committed,
                )
                .await?;
                if !committed {
                    dst.sync_all().await?;
                }
            }
            self.source_matches(plan, file).await?;
            done += file.stamp.size;
        }
        for file in &plan.files {
            stop(p.as_ref())?;
            self.source_matches(plan, file).await?;
        }
        stop(p.as_ref())?;
        if !committed {
            if plan.upload {
                if self
                    .sftp
                    .try_exists(plan.target.clone())
                    .await
                    .map_err(err)?
                {
                    return Err(bad("Tujuan dibuat proses lain; tidak ditimpa"));
                }
                // Selama transfer foldernya tertutup (0700); sekarang disamakan dengan sumbernya
                if plan.folder {
                    for rel in plan
                        .directories
                        .iter()
                        .rev()
                        .map(String::as_str)
                        .chain(std::iter::once(""))
                    {
                        let mode = tree::folder_mode(&Path::new(&plan.source).join(rel))?;
                        let _ = self.set_mode(&child(&plan.staging, rel, false), mode).await;
                    }
                }
                self.sftp
                    .rename(plan.staging.clone(), plan.target.clone())
                    .await
                    .map_err(err)?;
            } else {
                if Path::new(&plan.target).try_exists()? {
                    return Err(bad("Tujuan dibuat proses lain; tidak ditimpa"));
                }
                std::fs::rename(&plan.staging, &plan.target)?;
            }
        }
        p.on_progress(plan.total, plan.total, plan.target.clone());
        self.audit(
            "sftp.resume.complete",
            &plan.target,
            &Ok::<(), CoreError>(()),
        );
        Ok(())
    }
    pub async fn discard_resumable(&self, plan: &ResumePlan) -> Result<(), CoreError> {
        plan.validate()?;
        if plan.upload {
            if !self
                .sftp
                .try_exists(plan.staging.clone())
                .await
                .map_err(err)?
            {
                return Ok(());
            }
            if plan.folder {
                for file in &plan.files {
                    let path = child(&plan.staging, &file.relative, false);
                    if self.sftp.try_exists(path.clone()).await.map_err(err)? {
                        self.sftp.remove_file(path).await.map_err(err)?;
                    }
                }
                for rel in plan.directories.iter().rev() {
                    let path = child(&plan.staging, rel, false);
                    if self.sftp.try_exists(path.clone()).await.map_err(err)? {
                        self.sftp.remove_dir(path).await.map_err(err)?;
                    }
                }
                self.sftp
                    .remove_dir(plan.staging.clone())
                    .await
                    .map_err(err)?;
            } else {
                self.sftp
                    .remove_file(plan.staging.clone())
                    .await
                    .map_err(err)?;
            }
        } else {
            let path = Path::new(&plan.staging);
            if path.try_exists()? {
                let m = std::fs::symlink_metadata(path)?;
                if !tree::ordinary(&m) {
                    return Err(bad("Staging lokal berubah menjadi symlink/reparse"));
                }
                if plan.folder {
                    std::fs::remove_dir_all(path)?;
                } else {
                    std::fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }
}

impl ResumePlan {
    pub fn discard_local(&self) -> Result<(), CoreError> {
        self.validate()?;
        if self.upload {
            return Err(bad("Transfer remote memerlukan koneksi untuk dibersihkan"));
        }
        let path = Path::new(&self.staging);
        if path.try_exists()? {
            let m = std::fs::symlink_metadata(path)?;
            if !tree::ordinary(&m) {
                return Err(bad("Staging lokal bukan item biasa"));
            }
            if self.folder {
                std::fs::remove_dir_all(path)?;
            } else {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}
