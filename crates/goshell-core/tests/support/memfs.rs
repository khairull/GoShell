//! Sistem file SFTP di memori dengan perilaku OpenSSH: pemilik & izin, tautan simbolik, socket, umask, rename yang
//! menolak tujuan yang sudah ada, dan ekstensi `posix-rename`. Dipakai untuk menguji hal yang tidak bisa dibuat di
//! folder Windows biasa, termasuk server yang gagal atau putus di langkah tertentu.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use russh_sftp::protocol::{
    Attrs, Data, File as SftpFile, FileAttributes, Handle, Name, OpenFlags, Packet, Status,
    StatusCode, Version,
};

pub const POSIX_RENAME: &str = "posix-rename@openssh.com";
const DIR: u32 = 0x4000;
const REG: u32 = 0x8000;
const LNK: u32 = 0xA000;
pub const SOCK: u32 = 0xC000;
pub const FIFO: u32 = 0x1000;

#[derive(Clone, Debug, PartialEq)]
pub enum Isi {
    Folder,
    File(Vec<u8>),
    Tautan(String),
    /// Socket, pipa, atau perangkat (bit tipenya).
    Khusus(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub isi: Isi,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

/// Operasi yang digagalkan: `op` seperti pada `catatan`, path mengandung `path`, setelah `lewati` kali berhasil.
#[derive(Clone, Debug)]
pub struct Ganggu {
    pub op: &'static str,
    pub path: &'static str,
    pub lewati: u32,
    /// `None` = operasinya terlaksana, lalu kanalnya putus sebelum dijawab.
    pub jawab: Option<StatusCode>,
}

pub struct MemFs {
    pub node: BTreeMap<String, Node>,
    /// Pengguna yang login (uid 0 = root) dan grupnya; yang pertama grup utamanya.
    pub uid: u32,
    pub grup: Vec<u32>,
    pub posix_rename: bool,
    /// Perilaku sebagian server selain OpenSSH.
    pub rename_menimpa: bool,
    pub ganggu: Vec<Ganggu>,
    /// Operasi yang mengubah isi server, mis. `tulis /a.txt`.
    pub catatan: Vec<String>,
}

pub type Bersama = Arc<Mutex<MemFs>>;

impl MemFs {
    pub fn baru() -> Self {
        let akar = Node {
            isi: Isi::Folder,
            mode: 0o755,
            uid: 0,
            gid: 0,
        };
        Self {
            node: BTreeMap::from([("/".to_string(), akar)]),
            uid: 0,
            grup: vec![0],
            posix_rename: true,
            rename_menimpa: false,
            ganggu: vec![],
            catatan: vec![],
        }
    }

    fn taruh(&mut self, path: &str, isi: Isi, mode: u32) {
        let (uid, gid) = (self.uid, self.grup[0]);
        self.node.insert(
            path.to_string(),
            Node {
                isi,
                mode,
                uid,
                gid,
            },
        );
    }
    pub fn folder(&mut self, path: &str) {
        self.taruh(path, Isi::Folder, 0o755)
    }
    pub fn file(&mut self, path: &str, isi: &str, mode: u32) {
        self.taruh(path, Isi::File(isi.as_bytes().to_vec()), mode)
    }
    pub fn tautan(&mut self, path: &str, tujuan: &str) {
        self.taruh(path, Isi::Tautan(tujuan.to_string()), 0o777)
    }
    pub fn khusus(&mut self, path: &str, tipe: u32) {
        self.taruh(path, Isi::Khusus(tipe), 0o644)
    }
    pub fn milik(&mut self, path: &str, uid: u32, gid: u32) {
        let n = self.node.get_mut(path).unwrap();
        (n.uid, n.gid) = (uid, gid);
    }

    pub fn isi(&self, path: &str) -> Option<String> {
        match self.node.get(path).map(|n| &n.isi) {
            Some(Isi::File(b)) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }
    /// (izin, uid, gid)
    pub fn hak(&self, path: &str) -> (u32, u32, u32) {
        let n = &self.node[path];
        (n.mode, n.uid, n.gid)
    }
    pub fn semua(&self) -> Vec<String> {
        self.node.keys().filter(|k| *k != "/").cloned().collect()
    }

    fn anggota(&self, gid: u32) -> bool {
        self.uid == 0 || self.grup.contains(&gid)
    }

    /// `bit`: 4 baca, 2 tulis.
    fn boleh(&self, path: &str, bit: u32) -> bool {
        let Some(n) = self.node.get(path) else {
            return false;
        };
        let geser = if n.uid == self.uid {
            6
        } else if self.grup.contains(&n.gid) {
            3
        } else {
            0
        };
        self.uid == 0 || (n.mode >> geser) & bit != 0
    }

    fn cek_folder_tulis(&self, path: &str) -> Result<(), StatusCode> {
        let induk = induk(path);
        match self.node.get(&induk) {
            None => Err(StatusCode::NoSuchFile),
            Some(_) if self.boleh(&induk, 2) => Ok(()),
            Some(_) => Err(StatusCode::PermissionDenied),
        }
    }

    /// Path asli; tautan di tengah path selalu diikuti, yang terakhir hanya bila `akhir`.
    fn asli(&self, path: &str, akhir: bool) -> Result<String, StatusCode> {
        let mut sisa: Vec<String> = pecah(path).into_iter().rev().collect();
        let (mut kini, mut lompat) = (String::from("/"), 0);
        while let Some(bagian) = sisa.pop() {
            match bagian.as_str() {
                "." => continue,
                ".." => {
                    kini = induk(&kini);
                    continue;
                }
                _ => {}
            }
            let p = if kini == "/" {
                format!("/{bagian}")
            } else {
                format!("{kini}/{bagian}")
            };
            match self.node.get(&p).map(|n| &n.isi) {
                Some(Isi::Tautan(t)) if akhir || !sisa.is_empty() => {
                    lompat += 1;
                    if lompat > 40 {
                        return Err(StatusCode::Failure);
                    }
                    if t.starts_with('/') {
                        kini = "/".into();
                    }
                    sisa.extend(pecah(t).into_iter().rev());
                }
                None if !sisa.is_empty() => return Err(StatusCode::NoSuchFile),
                _ => kini = p,
            }
        }
        Ok(kini)
    }

    fn atribut(&self, path: &str) -> Result<FileAttributes, StatusCode> {
        let n = self.node.get(path).ok_or(StatusCode::NoSuchFile)?;
        let mut a = FileAttributes::empty();
        let (tipe, ukuran) = match &n.isi {
            Isi::Folder => (DIR, 4096),
            Isi::File(b) => (REG, b.len() as u64),
            Isi::Tautan(t) => (LNK, t.len() as u64),
            Isi::Khusus(t) => (*t, 0),
        };
        a.permissions = Some(n.mode | tipe);
        a.size = Some(ukuran);
        (a.uid, a.gid) = (Some(n.uid), Some(n.gid));
        (a.atime, a.mtime) = (Some(1_700_000_000), Some(1_700_000_000));
        Ok(a)
    }

    fn pasang(&mut self, path: &str, a: &FileAttributes) -> Result<(), StatusCode> {
        let (uid, root) = (self.uid, self.uid == 0);
        let n = self.node.get(path).ok_or(StatusCode::NoSuchFile)?;
        if n.uid != uid && !root {
            return Err(StatusCode::PermissionDenied);
        }
        if let (Some(u), Some(g)) = (a.uid, a.gid) {
            if (u != n.uid && !root) || (g != n.gid && !self.anggota(g)) {
                return Err(StatusCode::PermissionDenied);
            }
        }
        let n = self.node.get_mut(path).unwrap();
        if let (Some(u), Some(g)) = (a.uid, a.gid) {
            (n.uid, n.gid) = (u, g);
            n.mode &= 0o777;
        }
        if let Some(m) = a.permissions {
            n.mode = m & 0o7777;
        }
        Ok(())
    }

    fn pindah(&mut self, dari: &str, ke: &str) {
        let awalan = format!("{dari}/");
        let ikut: Vec<String> = self
            .node
            .keys()
            .filter(|k| *k == dari || k.starts_with(&awalan))
            .cloned()
            .collect();
        for k in ikut {
            let n = self.node.remove(&k).unwrap();
            self.node.insert(format!("{ke}{}", &k[dari.len()..]), n);
        }
    }
}

fn pecah(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

fn induk(path: &str) -> String {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].to_string(),
    }
}

enum Pegangan {
    File(String),
    Folder(Option<Vec<SftpFile>>),
}

pub struct MemSftp {
    fs: Bersama,
    /// Penyalin data kanal ini; dihentikan untuk meniru koneksi putus.
    kanal: tokio::task::AbortHandle,
    pegangan: HashMap<String, Pegangan>,
    urut: u64,
}

impl MemSftp {
    pub fn baru(fs: Bersama, kanal: tokio::task::AbortHandle) -> Self {
        Self {
            fs,
            kanal,
            pegangan: HashMap::new(),
            urut: 0,
        }
    }

    fn pegang(&mut self, p: Pegangan) -> String {
        self.urut += 1;
        let id = format!("m{}", self.urut);
        self.pegangan.insert(id.clone(), p);
        id
    }

    /// Jalankan satu operasi pada sistem file, dengan gangguan yang diminta tes.
    async fn kerja<T>(
        &self,
        op: &'static str,
        path: &str,
        f: impl FnOnce(&mut MemFs) -> Result<T, StatusCode>,
    ) -> Result<T, StatusCode> {
        {
            let mut fs = self.fs.lock().unwrap();
            let kena = fs
                .ganggu
                .iter()
                .position(|g| g.op == op && path.contains(g.path));
            let kena = match kena {
                Some(i) if fs.ganggu[i].lewati > 0 => {
                    fs.ganggu[i].lewati -= 1;
                    None
                }
                Some(i) => Some(fs.ganggu.remove(i)),
                None => None,
            };
            if let Some(Ganggu {
                jawab: Some(kode), ..
            }) = kena
            {
                return Err(kode);
            }
            let hasil = f(&mut fs);
            if hasil.is_ok() && !matches!(op, "lihat" | "daftar" | "baca") {
                fs.catatan.push(format!("{op} {path}"));
            }
            if kena.is_none() {
                return hasil;
            }
        }
        self.kanal.abort();
        std::future::pending().await
    }

    fn file(&self, handle: &str) -> Result<String, StatusCode> {
        match self.pegangan.get(handle) {
            Some(Pegangan::File(p)) => Ok(p.clone()),
            _ => Err(StatusCode::Failure),
        }
    }
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Success".into(),
        language_tag: "en".into(),
    }
}

impl russh_sftp::server::Handler for MemSftp {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _v: u32, _e: HashMap<String, String>) -> Result<Version, StatusCode> {
        let mut v = Version::new();
        if self.fs.lock().unwrap().posix_rename {
            v.extensions.insert(POSIX_RENAME.into(), "1".into());
        }
        Ok(v)
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, StatusCode> {
        let p = self
            .kerja("lihat", &path, |fs| fs.asli(&path, true))
            .await?;
        Ok(Name {
            id,
            files: vec![SftpFile::dummy(p)],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        let attrs = self
            .kerja("lihat", &path, |fs| fs.atribut(&fs.asli(&path, true)?))
            .await?;
        Ok(Attrs { id, attrs })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        // Garis miring di akhir mengikuti tautannya, seperti di Linux
        let attrs = self
            .kerja("lihat", &path, |fs| {
                fs.atribut(&fs.asli(&path, path.ends_with('/'))?)
            })
            .await?;
        Ok(Attrs { id, attrs })
    }

    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, StatusCode> {
        let p = self.file(&handle)?;
        let attrs = self.kerja("lihat", &p, |fs| fs.atribut(&p)).await?;
        Ok(Attrs { id, attrs })
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        self.kerja("izin", &path, |fs| {
            let p = fs.asli(&path, true)?;
            fs.pasang(&p, &attrs)
        })
        .await?;
        Ok(ok(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: String,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let p = self.file(&handle)?;
        self.kerja("izin", &p, |fs| fs.pasang(&p, &attrs)).await?;
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        let files = self
            .kerja("daftar", &path, |fs| {
                let p = fs.asli(&path, true)?;
                match fs.node.get(&p) {
                    None => return Err(StatusCode::NoSuchFile),
                    Some(n) if n.isi != Isi::Folder => return Err(StatusCode::Failure),
                    _ => {}
                }
                if !fs.boleh(&p, 4) {
                    return Err(StatusCode::PermissionDenied);
                }
                let mut out = vec![];
                for k in fs.node.keys().filter(|k| *k != "/" && induk(k) == p) {
                    out.push(SftpFile::new(k.rsplit('/').next().unwrap(), fs.atribut(k)?));
                }
                Ok(out)
            })
            .await?;
        let handle = self.pegang(Pegangan::Folder(Some(files)));
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        match self.pegangan.get_mut(&handle) {
            Some(Pegangan::Folder(f)) => match f.take() {
                Some(files) if !files.is_empty() => Ok(Name { id, files }),
                _ => Err(StatusCode::Eof),
            },
            _ => Err(StatusCode::Failure),
        }
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        f: OpenFlags,
        a: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        let tulis = f.contains(OpenFlags::WRITE);
        let p = self
            .kerja(if tulis { "buka" } else { "baca" }, &filename, |fs| {
                let p = fs.asli(&filename, !f.contains(OpenFlags::EXCLUDE))?;
                match fs.node.get(&p).map(|n| n.isi.clone()) {
                    Some(_) if f.contains(OpenFlags::EXCLUDE) => Err(StatusCode::Failure),
                    Some(Isi::File(_)) => {
                        if !fs.boleh(&p, if tulis { 2 } else { 4 }) {
                            return Err(StatusCode::PermissionDenied);
                        }
                        if f.contains(OpenFlags::TRUNCATE) {
                            fs.node.get_mut(&p).unwrap().isi = Isi::File(vec![]);
                        }
                        Ok(p)
                    }
                    Some(_) => Err(StatusCode::Failure),
                    None if !f.contains(OpenFlags::CREATE) => Err(StatusCode::NoSuchFile),
                    None => {
                        fs.cek_folder_tulis(&p)?;
                        if p.rsplit('/').next().unwrap().len() > 255 {
                            return Err(StatusCode::Failure);
                        }
                        fs.taruh(
                            &p,
                            Isi::File(vec![]),
                            a.permissions.unwrap_or(0o666) & 0o7777 & !0o022,
                        );
                        Ok(p)
                    }
                }
            })
            .await?;
        let handle = self.pegang(Pegangan::File(p));
        Ok(Handle { id, handle })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let p = self.file(&handle)?;
        let data = self
            .kerja("isi", &p, |fs| {
                let Some(Isi::File(b)) = fs.node.get(&p).map(|n| &n.isi) else {
                    return Err(StatusCode::Failure);
                };
                let dari = (offset as usize).min(b.len());
                let sampai = (dari + len as usize).min(b.len());
                if dari == sampai {
                    Err(StatusCode::Eof)
                } else {
                    Ok(b[dari..sampai].to_vec())
                }
            })
            .await?;
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let p = self.file(&handle)?;
        self.kerja("tulis", &p, |fs| {
            let Some(Isi::File(b)) = fs.node.get_mut(&p).map(|n| &mut n.isi) else {
                return Err(StatusCode::Failure);
            };
            let akhir = offset as usize + data.len();
            if b.len() < akhir {
                b.resize(akhir, 0);
            }
            b[offset as usize..akhir].copy_from_slice(&data);
            Ok(())
        })
        .await?;
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, handle: String) -> Result<Status, StatusCode> {
        self.pegangan.remove(&handle);
        Ok(ok(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _a: FileAttributes,
    ) -> Result<Status, StatusCode> {
        self.kerja("mkdir", &path, |fs| {
            let p = fs.asli(&path, false)?;
            if fs.node.contains_key(&p) {
                return Err(StatusCode::Failure);
            }
            fs.cek_folder_tulis(&p)?;
            fs.folder(&p);
            Ok(())
        })
        .await?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        self.kerja("rmdir", &path, |fs| {
            let p = fs.asli(&path, false)?;
            match fs.node.get(&p) {
                None => return Err(StatusCode::NoSuchFile),
                Some(n) if n.isi != Isi::Folder => return Err(StatusCode::Failure),
                _ => {}
            }
            if fs.node.keys().any(|k| k.starts_with(&format!("{p}/"))) {
                return Err(StatusCode::Failure);
            }
            fs.cek_folder_tulis(&p)?;
            fs.node.remove(&p);
            Ok(())
        })
        .await?;
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<Status, StatusCode> {
        self.kerja("hapus", &filename, |fs| {
            let p = fs.asli(&filename, false)?;
            match fs.node.get(&p) {
                None => return Err(StatusCode::NoSuchFile),
                Some(n) if n.isi == Isi::Folder => return Err(StatusCode::Failure),
                _ => {}
            }
            fs.cek_folder_tulis(&p)?;
            fs.node.remove(&p);
            Ok(())
        })
        .await?;
        Ok(ok(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: String,
        newpath: String,
    ) -> Result<Status, StatusCode> {
        self.kerja("rename", &format!("{oldpath} → {newpath}"), |fs| {
            let timpa = fs.rename_menimpa;
            ganti_nama(fs, &oldpath, &newpath, timpa)
        })
        .await?;
        Ok(ok(id))
    }

    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<Packet, StatusCode> {
        if request != POSIX_RENAME || !self.fs.lock().unwrap().posix_rename {
            return Err(StatusCode::OpUnsupported);
        }
        let mut sisa = &data[..];
        let mut teks = || {
            let n = u32::from_be_bytes(sisa[..4].try_into().unwrap()) as usize;
            let s = String::from_utf8(sisa[4..4 + n].to_vec()).unwrap();
            sisa = &sisa[4 + n..];
            s
        };
        let (dari, ke) = (teks(), teks());
        self.kerja("tukar", &format!("{dari} → {ke}"), |fs| {
            ganti_nama(fs, &dari, &ke, true)
        })
        .await?;
        Ok(Packet::Status(ok(id)))
    }
}

fn ganti_nama(fs: &mut MemFs, dari: &str, ke: &str, timpa: bool) -> Result<(), StatusCode> {
    let (dari, ke) = (fs.asli(dari, false)?, fs.asli(ke, false)?);
    if !fs.node.contains_key(&dari) {
        return Err(StatusCode::NoSuchFile);
    }
    fs.cek_folder_tulis(&dari)?;
    fs.cek_folder_tulis(&ke)?;
    match fs.node.get(&ke) {
        Some(_) if !timpa => return Err(StatusCode::Failure),
        Some(n) if n.isi == Isi::Folder => return Err(StatusCode::Failure),
        _ => {}
    }
    fs.node.remove(&ke);
    fs.pindah(&dari, &ke);
    Ok(())
}
