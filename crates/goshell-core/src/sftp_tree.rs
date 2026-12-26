//! Folder transfers publish a complete staging tree, never merge into an existing directory.
use super::*;
const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 64;
fn invalid(message: &str) -> CoreError {
    CoreError::Invalid {
        msg: message.into(),
    }
}
fn cancelled(p: &dyn TransferProgress) -> Result<(), CoreError> {
    if p.is_cancelled() {
        Err(CoreError::Cancelled)
    } else {
        Ok(())
    }
}
pub(super) fn ordinary(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.file_type().is_symlink() && (m.is_file() || m.is_dir())
}
struct Aggregate {
    outer: Arc<dyn TransferProgress>,
    offset: u64,
    total: u64,
    label: String,
}
impl TransferProgress for Aggregate {
    fn on_progress(&self, n: u64, _: u64, _: String) {
        self.outer.on_progress(
            self.offset.saturating_add(n),
            self.total,
            self.label.clone(),
        );
    }
    fn is_cancelled(&self) -> bool {
        self.outer.is_cancelled()
    }
}
#[derive(Default)]
pub(super) struct Plan {
    pub(super) dirs: Vec<String>,
    pub(super) files: Vec<(String, u64)>,
    total: u64,
}
impl Plan {
    fn add(&mut self, rel: String, size: Option<u64>) -> Result<(), CoreError> {
        if self.dirs.len() + self.files.len() >= MAX_ENTRIES {
            return Err(invalid("Folder dibatasi 20.000 item"));
        }
        if let Some(n) = size {
            self.total = self
                .total
                .checked_add(n)
                .ok_or_else(|| invalid("Ukuran folder terlalu besar"))?;
            self.files.push((rel, n));
        } else {
            self.dirs.push(rel);
        }
        Ok(())
    }
}
pub(super) fn scan_local(
    root: &Path,
    rel: &str,
    depth: usize,
    plan: &mut Plan,
    p: &dyn TransferProgress,
) -> Result<(), CoreError> {
    cancelled(p)?;
    if depth > MAX_DEPTH {
        return Err(invalid("Folder terlalu dalam (maksimal 64 tingkat)"));
    }
    for item in std::fs::read_dir(if rel.is_empty() {
        root.to_owned()
    } else {
        root.join(rel)
    })? {
        cancelled(p)?;
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| invalid("Nama berkas harus UTF-8"))?;
        safe_file_name(&name)?;
        let next = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let m = std::fs::symlink_metadata(item.path())?;
        if !ordinary(&m) {
            return Err(invalid(
                "Folder mengandung symlink, junction, atau berkas khusus; pindahkan item tersebut dahulu",
            ));
        }
        if m.is_dir() {
            plan.add(next.clone(), None)?;
            scan_local(root, &next, depth + 1, plan, p)?;
        } else {
            plan.add(next, Some(m.len()))?;
        }
    }
    Ok(())
}
/// Izin folder lokal untuk salinannya di server; Windows tidak punya, jadi dipakai izin folder biasa.
pub(super) fn folder_mode(_path: &Path) -> Result<u32, CoreError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Ok(std::fs::symlink_metadata(_path)?.permissions().mode() & 0o777 | 0o700)
    }
    #[cfg(not(unix))]
    Ok(0o755)
}
/// Dua nama yang hanya beda huruf besar/kecil akan saling menimpa di disk yang tidak membedakannya (bawaan macOS).
/// `dir` = folder lokal tempat isi `plan` akan ditulis.
pub(super) fn reject_name_clash(plan: &Plan, dir: &Path) -> Result<(), CoreError> {
    let mut seen = std::collections::HashSet::new();
    let mut names = plan
        .dirs
        .iter()
        .chain(plan.files.iter().map(|(rel, _)| rel));
    let Some(rel) = names.find(|rel| !seen.insert(rel.to_lowercase())) else {
        return Ok(());
    };
    let probe = dir.join(format!(".goshell-{}.a", uuid::Uuid::new_v4()));
    std::fs::create_dir(&probe)?;
    let same = probe.with_extension("A").try_exists().unwrap_or(true);
    std::fs::remove_dir(&probe)?;
    if same {
        return Err(name_clash(rel));
    }
    Ok(())
}
fn name_clash(rel: &str) -> CoreError {
    invalid(&format!(
        "\"{rel}\" bentrok dengan nama lain yang hampir sama (beda huruf besar/kecil); disk komputer ini tidak bisa menyimpan keduanya. Tidak ada yang disalin"
    ))
}
impl SftpClient {
    /// Folder lokal dengan izin folder `remote` (dikurangi umask), supaya folder tertutup tidak menjadi terbuka.
    pub(super) async fn create_local_dir(
        &self,
        remote: &str,
        path: &Path,
    ) -> Result<(), CoreError> {
        let _mode = self
            .sftp
            .symlink_metadata(remote.to_string())
            .await
            .map_err(err)?
            .permissions;
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(
            &mut builder,
            _mode.unwrap_or(0o755) & 0o777 | 0o700,
        );
        Ok(builder.create(path)?)
    }
    pub(super) async fn scan_remote(
        &self,
        root: &str,
        rel: &str,
        depth: usize,
        plan: &mut Plan,
        p: &dyn TransferProgress,
    ) -> Result<(), CoreError> {
        cancelled(p)?;
        if depth > MAX_DEPTH {
            return Err(invalid("Folder terlalu dalam (maksimal 64 tingkat)"));
        }
        let current = if rel.is_empty() {
            root.to_string()
        } else {
            join(root, rel)
        };
        for item in self.list(current).await? {
            cancelled(p)?;
            safe_file_name(&item.name)?;
            let next = if rel.is_empty() {
                item.name
            } else {
                format!("{rel}/{}", item.name)
            };
            // Re-read lstat: directory-entry attributes are not trusted as authoritative.
            let m = self
                .sftp
                .symlink_metadata(join(root, &next))
                .await
                .map_err(err)?;
            match m.permissions.map(|v| v & 0o170000) {
                Some(0o040000) => {
                    plan.add(next.clone(), None)?;
                    Box::pin(self.scan_remote(root, &next, depth + 1, plan, p)).await?;
                }
                Some(0o100000) => plan.add(
                    next,
                    Some(
                        m.size
                            .ok_or_else(|| invalid("Ukuran berkas tidak diketahui"))?,
                    ),
                )?,
                _ => {
                    return Err(invalid(
                        "Folder mengandung symlink atau berkas khusus; transfer dihentikan",
                    ));
                }
            }
        }
        Ok(())
    }
    pub async fn upload_tree(
        &self,
        local: String,
        remote_dir: String,
        p: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let root = PathBuf::from(&local);
        let m = std::fs::symlink_metadata(&root)?;
        if !m.is_dir() || !ordinary(&m) {
            return Err(invalid("Pilih folder biasa tanpa symlink atau junction"));
        }
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Nama folder tidak valid"))?;
        safe_file_name(name)?;
        let mut plan = Plan::default();
        scan_local(&root, "", 0, &mut plan, p.as_ref())?;
        cancelled(p.as_ref())?;
        // A successful parent listing also proves that absence was not a permission/connection failure.
        if self
            .list(remote_dir.clone())
            .await?
            .iter()
            .any(|e| e.name == name)
        {
            return Err(invalid(
                "Nama tujuan sudah ada. Ganti nama folder sebelum mengunggah",
            ));
        }
        let target = join(&remote_dir, name);
        let staging = join(
            &remote_dir,
            &format!(".goshell-{}.part", uuid::Uuid::new_v4()),
        );
        self.sftp.create_dir(staging.clone()).await.map_err(err)?;
        let mut created_dirs = vec![staging.clone()];
        let mut created_files = Vec::new();
        let result = async {
            self.chmod(staging.clone(), 0o700).await?;
            for rel in &plan.dirs {
                cancelled(p.as_ref())?;
                let path = join(&staging, rel);
                self.sftp.create_dir(path.clone()).await.map_err(err)?;
                created_dirs.push(path);
            }
            let mut done = 0;
            for (rel, size) in &plan.files {
                cancelled(p.as_ref())?;
                let path = root.join(rel);
                if !ordinary(&std::fs::symlink_metadata(&path)?) {
                    return Err(invalid("Jenis berkas lokal berubah selama transfer"));
                }
                let rp = join(&staging, rel);
                let parent = rp.rsplit_once('/').unwrap().0.to_string();
                self.upload_file(
                    path.to_string_lossy().into(),
                    parent,
                    Arc::new(Aggregate {
                        outer: p.clone(),
                        offset: done,
                        total: plan.total,
                        label: rel.clone(),
                    }),
                )
                .await?;
                created_files.push(rp);
                done += size;
            }
            cancelled(p.as_ref())?;
            if self
                .list(remote_dir.clone())
                .await?
                .iter()
                .any(|e| e.name == name)
            {
                return Err(invalid(
                    "Nama tujuan dibuat oleh proses lain; unggahan tidak digabung",
                ));
            }
            // Subfolder lebih dulu: selama itu semuanya masih tertutup oleh folder induknya (0700)
            for rel in plan.dirs.iter().rev() {
                let _ = self
                    .set_mode(&join(&staging, rel), folder_mode(&root.join(rel))?)
                    .await;
            }
            let _ = self.set_mode(&staging, folder_mode(&root)?).await;
            self.sftp
                .rename(staging.clone(), target.clone())
                .await
                .map_err(err)?;
            p.on_progress(plan.total, plan.total, name.into());
            Ok::<(), CoreError>(())
        }
        .await;
        if result.is_err() {
            for f in created_files.iter().rev() {
                let _ = self.sftp.remove_file(f.clone()).await;
            }
            for d in created_dirs.iter().rev() {
                let _ = self.sftp.remove_dir(d.clone()).await;
            }
        }
        self.audit(
            "sftp.upload_folder",
            &format!("{local} → {target}"),
            &result,
        );
        result
    }
    pub async fn download_tree(
        &self,
        remote: String,
        parent: String,
        p: Arc<dyn TransferProgress>,
    ) -> Result<(), CoreError> {
        let name = remote
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .ok_or_else(|| invalid("Nama folder tidak valid"))?;
        safe_file_name(name)?;
        let meta = self
            .sftp
            .symlink_metadata(remote.clone())
            .await
            .map_err(err)?;
        if !meta.is_dir() || meta.is_symlink() {
            return Err(invalid("Pilih folder biasa tanpa symlink"));
        }
        let parent = std::fs::canonicalize(parent)?;
        let target = parent.join(name);
        if target.try_exists()? {
            return Err(invalid("Nama tujuan sudah ada. Pilih folder lokal lain"));
        }
        let mut plan = Plan::default();
        self.scan_remote(&remote, "", 0, &mut plan, p.as_ref())
            .await?;
        cancelled(p.as_ref())?;
        reject_name_clash(&plan, &parent)?;
        let staging = parent.join(format!(".goshell-{}.part", uuid::Uuid::new_v4()));
        self.create_local_dir(&remote, &staging).await?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(staging.clone());
        let result = async {
            for rel in &plan.dirs {
                cancelled(p.as_ref())?;
                self.create_local_dir(&join(&remote, rel), &staging.join(rel))
                    .await?;
            }
            let mut done = 0;
            for (rel, size) in &plan.files {
                cancelled(p.as_ref())?;
                // Nama yang dianggap sama oleh disk (mis. beda bentuk Unicode) tidak boleh menimpa yang sudah diunduh
                if staging.join(rel).try_exists()? {
                    return Err(name_clash(rel));
                }
                self.download_file(
                    join(&remote, rel),
                    staging.join(rel).to_string_lossy().into(),
                    Arc::new(Aggregate {
                        outer: p.clone(),
                        offset: done,
                        total: plan.total,
                        label: rel.clone(),
                    }),
                )
                .await?;
                done += size;
            }
            cancelled(p.as_ref())?;
            if target.try_exists()? {
                return Err(invalid("Folder tujuan dibuat oleh proses lain"));
            }
            std::fs::rename(&staging, &target)?;
            p.on_progress(plan.total, plan.total, name.into());
            Ok::<(), CoreError>(())
        }
        .await;
        self.audit(
            "sftp.download_folder",
            &format!("{remote} → {}", target.display()),
            &result,
        );
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct P;
    impl TransferProgress for P {
        fn on_progress(&self, _: u64, _: u64, _: String) {}
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    /// Jalankan juga dengan TMPDIR di disk yang tidak membedakan huruf besar/kecil.
    #[test]
    fn names_that_clash_are_rejected_only_where_the_disk_merges_them() {
        let root = std::env::temp_dir().join(format!("goshell-clash-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("x"), b"").unwrap();
        let merges = root.join("X").exists();
        let plan = |names: &[&str]| {
            let mut p = Plan::default();
            for n in names {
                p.add(n.to_string(), Some(1)).unwrap();
            }
            p
        };
        assert!(reject_name_clash(&plan(&["a/Makefile", "b/makefile"]), &root).is_ok());
        let r = reject_name_clash(&plan(&["a/Makefile", "a/makefile"]), &root);
        assert_eq!(r.is_err(), merges, "{r:?}");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn local_plan_keeps_empty_directories_and_limits_depth() {
        let root = std::env::temp_dir().join(format!("goshell-tree-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.as_path().join("empty")).unwrap();
        std::fs::write(root.as_path().join("one.txt"), b"abc").unwrap();
        let mut p = Plan::default();
        scan_local(root.as_path(), "", 0, &mut p, &P).unwrap();
        assert_eq!(p.dirs, ["empty"]);
        assert_eq!(p.total, 3);
        assert!(scan_local(root.as_path(), "", 65, &mut Plan::default(), &P).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
