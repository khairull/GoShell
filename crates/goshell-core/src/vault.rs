use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use zeroize::{Zeroize, Zeroizing};

use crate::CoreError;
use crate::audit::{self, AuditReport};
use crate::crypto::{self, Header, Key};
use crate::keys;
use crate::model::{
    DbConnection, Host, HostNote, KnownHost, PortForward, Record, SessionLog, Snippet, SshKey,
    SyncOutcome, VAULT_SCHEMA, VaultData, next_ts, now_ms,
};

/// Panjang minimal master password.
pub const MIN_PASSWORD_CHARS: usize = 10;

/// Panjang maksimal satu catatan host (karakter).
pub const MAX_NOTE_CHARS: usize = 20_000;

/// Kunci vault + header (parameter KDF & salt). Kunci di-zeroize saat dilepas.
struct Secrets {
    key: Key,
    header: Header,
}

/// Vault terbuka (sudah di-unlock). Semua perubahan langsung ditulis ke disk terenkripsi.
pub struct Vault {
    path: PathBuf,
    secrets: Mutex<Secrets>,
    /// Kunci lain yang masih mungkin dipakai salinan cloud (lihat [`Vault::merge_remote`]). Semuanya disimpan, karena password
    /// bisa diganti lagi sebelum penyedia yang tertinggal ikut diperbarui.
    prev_secrets: Mutex<Vec<Secrets>>,
    data: Mutex<VaultData>,
    /// Folder audit log yang aktif & penanda pemasangannya.
    audit_log: Mutex<Option<(PathBuf, u64)>>,
    missing_share_interval: Mutex<Duration>,
    /// Berapa lama berkas vault tidak ditulis sebelum dibuka.
    idle_before_open: Duration,
    closed: AtomicBool,
    /// Sinkron & operasi team dikerjakan satu per satu: masing-masing membaca keadaan server, lalu menulis berdasarkan itu.
    pub(crate) team_ops: tokio::sync::Mutex<()>,
    /// Team → sidik jari paket keluar yang sudah dipastikan ada di server selama vault ini terbuka.
    pub(crate) team_outbox: Mutex<HashMap<String, String>>,
    /// Sama, untuk sinkron vault pribadi & ganti master password.
    pub(crate) sync_ops: tokio::sync::Mutex<()>,
}

/// Kapan share folder sebuah team (per berkas vault) terakhir dihitung hilang. Hanya di memori: format vault tidak berubah.
static MISSING_COUNTED: LazyLock<Mutex<HashMap<(PathBuf, String), Instant>>> =
    LazyLock::new(Default::default);

impl Drop for Vault {
    fn drop(&mut self) {
        self.stop_audit();
    }
}

pub fn vault_exists(path: String) -> bool {
    Path::new(&path).exists()
}

fn check_new_password(password: &str) -> Result<(), CoreError> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(CoreError::WeakPassword);
    }
    Ok(())
}

impl Vault {
    /// Buat vault baru dengan master password.

    pub fn create(path: String, password: String) -> Result<Arc<Self>, CoreError> {
        if Path::new(&path).exists() {
            return Err(CoreError::AlreadyExists);
        }
        check_new_password(&password)?;
        let header = Header::new_random();
        let key = crypto::derive_key(&password, &header)?;
        let vault = Self::new(path.into(), key, header, VaultData::default());
        vault.persist(&vault.data.lock().unwrap())?;
        Ok(Arc::new(vault))
    }

    /// Buka vault dengan master password.

    pub fn unlock(path: String, password: String) -> Result<Arc<Self>, CoreError> {
        let blob = fs::read(&path)?;
        let header = crypto::read_header(&blob)?;
        let key = crypto::derive_key(&password, &header)?;
        Self::open_with(path.into(), key, header, &blob)
    }

    /// Buka vault dengan kunci mentah (disimpan di Credential Manager, dibuka dengan Windows Hello).

    pub fn unlock_with_key(path: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        let key = Zeroizing::new(key);
        let arr: [u8; 32] = key
            .as_slice()
            .try_into()
            .map_err(|_| CoreError::WrongPassword)?;
        let blob = fs::read(&path)?;
        let header = crypto::read_header(&blob)?;
        Self::open_with(path.into(), Zeroizing::new(arr), header, &blob)
    }

    /// Kunci mentah untuk disimpan di Credential Manager (Windows Hello). Jangan ditulis ke file biasa.
    pub fn export_key(&self) -> Vec<u8> {
        self.secrets.lock().unwrap().key.to_vec()
    }

    /// Ganti master password: verifikasi password lama, buat salt & kunci baru, simpan ulang.
    /// Setelah ini app harus memperbarui kunci Windows Hello dan mengunggah vault ke Drive.
    pub fn change_password(
        &self,
        old_password: String,
        new_password: String,
    ) -> Result<(), CoreError> {
        self.change_password_keep_old(old_password, new_password)
            .map(|_| ())
    }

    /// Aplikasi mengunci vault: objek ini tidak boleh lagi menulis ke berkasnya. Tugas yang masih berjalan (mis. sinkron)
    /// tetap memegangnya, padahal berkas yang sama bisa sudah dibuka lagi oleh objek lain: tanpa ini tugas lama menimpa
    /// perubahan yang lebih baru. Penulisan sesudahnya gagal dengan `Cancelled`.
    pub fn lock(&self) {
        let _writing = self.data.lock().unwrap(); // tunggu penulisan yang sedang berjalan
        self.closed.store(true, Ordering::SeqCst);
        self.stop_audit();
    }

    /// Cek master password tanpa membuka ulang vault, untuk konfirmasi aksi sensitif (mis. menampilkan
    /// kata sandi tersimpan). Perbandingan waktu-konstan; hasil gagal dicatat di audit.
    pub fn verify_password(&self, password: String) -> bool {
        if password.is_empty() {
            return false;
        }
        let header = self.secrets.lock().unwrap().header;
        let Ok(candidate) = crypto::derive_key(&password, &header) else {
            return false;
        };
        let sec = self.secrets.lock().unwrap();
        crypto::ct_eq(candidate.as_ref(), sec.key.as_ref())
    }
}

/// Kunci lama yang ditahan sementara selama ganti master password tersinkron (di-zeroize saat dilepas), agar
/// salinan cloud yang masih berkunci lama tetap bisa dibuka & digabung.
pub(crate) struct OldSecrets(Secrets);

impl Vault {
    /// Seperti [`Vault::change_password`] tetapi mengembalikan kunci lama.
    pub(crate) fn change_password_keep_old(
        &self,
        old_password: String,
        new_password: String,
    ) -> Result<OldSecrets, CoreError> {
        check_new_password(&new_password)?;
        let data = self.data.lock().unwrap();
        let mut sec = self.secrets.lock().unwrap();
        let old_key = crypto::derive_key(&old_password, &sec.header)?;
        if !crypto::ct_eq(old_key.as_ref(), sec.key.as_ref()) {
            audit::record("vault.password_changed", "", "password lama salah", false);
            return Err(CoreError::WrongPassword);
        }
        let header = Header::new_random();
        let key = crypto::derive_key(&new_password, &header)?;
        let old = std::mem::replace(&mut *sec, Secrets { key, header });
        drop(sec);
        if let Err(e) = self.persist(&data) {
            *self.secrets.lock().unwrap() = old; // gagal menulis: tetap pakai kunci lama
            return Err(e);
        }
        audit::record("vault.password_changed", "", "", true);
        Ok(OldSecrets(old))
    }

    /// Dienkripsi dengan kunci vault yang sekarang? (Salt di header selalu acak.)
    pub(crate) fn uses_current_key(&self, blob: &[u8]) -> bool {
        crypto::read_header(blob).is_ok_and(|h| h == self.secrets.lock().unwrap().header)
    }

    /// Isi vault sekarang, dienkripsi dengan kunci lama.
    pub(crate) fn sealed_with_old(&self, old: &OldSecrets) -> Result<Vec<u8>, CoreError> {
        let plain = Zeroizing::new(self.read_data(serde_json::to_vec)?);
        Ok(crypto::seal(&old.0.key, &old.0.header, &plain))
    }

    /// Batalkan [`Vault::change_password_keep_old`]: vault kembali memakai kunci lama.
    pub(crate) fn restore_old_key(&self, old: OldSecrets) -> Result<(), CoreError> {
        let data = self.data.lock().unwrap();
        let mut sec = self.secrets.lock().unwrap();
        self.persist_with(&data, &old.0.key, &old.0.header)?;
        // Salinan berkunci baru yang terlanjur sampai di server (mis. snapshot Drive) tetap bisa dibaca lalu ditulis ulang
        let new = std::mem::replace(&mut *sec, old.0);
        drop(sec);
        self.keep_old_key(OldSecrets(new));
        audit::record(
            "vault.password_changed",
            "",
            "dibatalkan: salinan cloud gagal diperbarui",
            false,
        );
        Ok(())
    }

    /// Tahan kunci lama sampai vault dikunci: penyedia yang tertinggal bisa baru ikut sync lagi jauh kemudian (mis. setelah
    /// login ulang), jadi sync yang berhasil ke penyedia lain bukan tanda bahwa kunci lama tidak diperlukan.
    pub(crate) fn keep_old_key(&self, old: OldSecrets) {
        self.prev_secrets.lock().unwrap().push(old.0);
    }

    /// Gabungkan salinan cloud yang masih memakai KUNCI LAMA (perubahan perangkat lain yang masuk saat master
    /// password sedang diganti). Hasil gabungan disimpan dengan kunci baru.
    pub(crate) fn merge_remote_old_key(
        &self,
        old: &OldSecrets,
        blob: Vec<u8>,
    ) -> Result<SyncOutcome, CoreError> {
        let header = crypto::read_header(&blob)?;
        if header != old.0.header {
            return Err(CoreError::KeyMismatch);
        }
        let plain = crypto::open(&old.0.key, &blob).map_err(|_| CoreError::KeyMismatch)?;
        let remote: VaultData = serde_json::from_slice(&Zeroizing::new(plain))?;
        self.merge_data(remote)
    }
}

impl Vault {
    /// Semua host aktif, urut berdasarkan label.
    pub fn hosts(&self) -> Vec<Host> {
        let mut list: Vec<Host> = self
            .data
            .lock()
            .unwrap()
            .hosts
            .iter()
            .filter(|h| !h.deleted)
            .cloned()
            .collect();
        list.sort_by_key(|h| h.label.to_lowercase());
        list
    }

    /// Tambah host (jika `id` kosong) atau perbarui host yang ada.
    pub fn upsert_host(&self, mut host: Host) -> Result<Host, CoreError> {
        crate::validate::validate_host(host.clone())?;
        host.deleted = false;
        self.mutate(|data| {
            host.updated_at = next_ts(
                data.hosts
                    .iter()
                    .find(|h| h.id == host.id)
                    .map_or(0, |h| h.updated_at),
            );
            if host.id.is_empty() {
                host.id = uuid::Uuid::new_v4().to_string();
                data.hosts.push(host.clone());
            } else {
                let readonly = data
                    .hosts
                    .iter()
                    .find(|h| h.id == host.id)
                    .map(|h| (crate::team::is_member_readonly(data, h.team_id.as_deref()), h.strip_secrets));
                match readonly {
                    Some((true, true)) => {
                        let slot = data
                            .hosts
                            .iter_mut()
                            .find(|h| h.id == host.id)
                            .ok_or(CoreError::NotFound)?;
                        slot.auth = host.auth;
                        slot.password = host.password.clone();
                        slot.key_id = host.key_id.clone();
                        if let (Some(sp), Some(hp)) = (slot.proxy.as_mut(), host.proxy.as_ref()) {
                            sp.password = hp.password.clone();
                        }
                        slot.updated_at = host.updated_at;
                        host = slot.clone();
                    }
                    Some((true, false)) => {
                        return Err(CoreError::Invalid {
                            msg: "Data team bersifat baca-saja untuk anggota. Duplikat sebagai pribadi untuk mengubahnya.".into(),
                        });
                    }
                    _ => {
                        let slot = data
                            .hosts
                            .iter_mut()
                            .find(|h| h.id == host.id)
                            .ok_or(CoreError::NotFound)?;
                        *slot = host.clone();
                    }
                }
            }
            Ok(host)
        })
    }

    /// Hapus host (tombstone, agar penghapusan ikut tersinkron).
    pub fn delete_host(&self, id: String) -> Result<(), CoreError> {
        let what = self.mutate(|data| {
            if data
                .hosts
                .iter()
                .find(|h| h.id == id)
                .is_some_and(|h| crate::team::is_member_readonly(data, h.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Data team hanya dapat dihapus oleh ketua/admin team".into(),
                });
            }
            let h = data
                .hosts
                .iter_mut()
                .find(|h| h.id == id)
                .ok_or(CoreError::NotFound)?;
            h.touch(true);
            let what = format!("{} ({}@{})", h.label, h.username, h.hostname);
            Ok(what)
        })?;
        audit::record("host.delete", &what, "", true);
        Ok(())
    }

    // ---- Catatan host ----

    /// Catatan pribadi untuk satu host: yang disematkan di atas, lalu yang terbaru dibuat.
    pub fn host_notes(&self, host_id: String) -> Vec<HostNote> {
        let mut list: Vec<HostNote> = self
            .data
            .lock()
            .unwrap()
            .host_notes
            .iter()
            .filter(|n| !n.deleted && n.host_id == host_id)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.created_at.cmp(&a.created_at))
                .then(a.id.cmp(&b.id))
        });
        list
    }

    /// Jumlah catatan aktif per id host (host tanpa catatan tidak disertakan).
    pub fn host_note_counts(&self) -> std::collections::HashMap<String, u32> {
        let mut out = std::collections::HashMap::new();
        for n in self
            .data
            .lock()
            .unwrap()
            .host_notes
            .iter()
            .filter(|n| !n.deleted)
        {
            *out.entry(n.host_id.clone()).or_insert(0) += 1;
        }
        out
    }

    /// Tambah catatan (jika `id` kosong) atau perbarui isi/sematan catatan yang ada. Berlaku juga untuk host team yang
    /// baca-saja: catatan milik pengguna sendiri dan tidak dibagikan ke team.
    pub fn save_host_note(&self, note: HostNote) -> Result<HostNote, CoreError> {
        let text = note.text.trim().to_string();
        if text.is_empty() {
            return Err(CoreError::Invalid {
                msg: "Catatan masih kosong".into(),
            });
        }
        if text.chars().count() > MAX_NOTE_CHARS {
            return Err(CoreError::Invalid {
                msg: format!("Catatan terlalu panjang (maksimal {MAX_NOTE_CHARS} karakter)"),
            });
        }
        self.mutate(|d| {
            let now = now_ms();
            let saved = if note.id.is_empty() {
                if !d.hosts.iter().any(|h| h.id == note.host_id && !h.deleted) {
                    return Err(CoreError::NotFound);
                }
                let n = HostNote {
                    id: uuid::Uuid::new_v4().to_string(),
                    host_id: note.host_id,
                    text,
                    pinned: note.pinned,
                    created_at: now,
                    updated_at: now,
                    deleted: false,
                };
                d.host_notes.push(n.clone());
                n
            } else {
                let n = d
                    .host_notes
                    .iter_mut()
                    .find(|n| n.id == note.id && !n.deleted)
                    .ok_or(CoreError::NotFound)?;
                n.text = text;
                n.pinned = note.pinned;
                n.touch(false);
                n.clone()
            };
            d.schema = d.schema.max(crate::model::SCHEMA_HOST_NOTES);
            Ok(saved)
        })
    }

    /// Hapus satu catatan (tombstone tanpa isi, agar penghapusan ikut tersinkron).
    pub fn delete_host_note(&self, id: String) -> Result<(), CoreError> {
        self.mutate(|d| {
            d.host_notes
                .iter_mut()
                .find(|n| n.id == id && !n.deleted)
                .ok_or(CoreError::NotFound)?
                .touch(true);
            Ok(())
        })
    }

    // ---- Keychain ----

    /// Semua SSH key aktif, urut berdasarkan label.
    pub fn keys(&self) -> Vec<SshKey> {
        let mut list: Vec<SshKey> = self
            .data
            .lock()
            .unwrap()
            .keys
            .iter()
            .filter(|k| !k.deleted)
            .cloned()
            .collect();
        list.sort_by_key(|k| k.label.to_lowercase());
        list
    }

    /// Generate key Ed25519 baru dan simpan ke vault.
    pub fn generate_key(&self, label: String) -> Result<SshKey, CoreError> {
        let key = keys::generate_ed25519(&label)?;
        let key = self.push_key(key)?;
        audit::record("key.generate", &key.label, &key.fingerprint, true);
        Ok(key)
    }

    /// Import private key OpenSSH (isi file, mis. dari `~/.ssh/id_ed25519`).
    pub fn import_key(
        &self,
        label: String,
        private_key: String,
        passphrase: Option<String>,
    ) -> Result<SshKey, CoreError> {
        let key = keys::import(&label, &private_key, passphrase)?;
        let key = self.push_key(key)?;
        audit::record("key.import", &key.label, &key.fingerprint, true);
        Ok(key)
    }

    pub fn rename_key(&self, id: String, label: String) -> Result<(), CoreError> {
        self.mutate(|data| {
            if data
                .keys
                .iter()
                .find(|k| k.id == id)
                .is_some_and(|k| crate::team::is_member_readonly(data, k.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Key team bersifat baca-saja untuk member".into(),
                });
            }
            let k = data
                .keys
                .iter_mut()
                .find(|k| k.id == id)
                .ok_or(CoreError::NotFound)?;
            k.label = label;
            k.touch(false);
            Ok(())
        })
    }

    /// Hapus key (tombstone). Host yang memakai key ini dikembalikan ke auth password.
    pub fn delete_key(&self, id: String) -> Result<(), CoreError> {
        let what = self.mutate(|data| {
            if data
                .keys
                .iter()
                .find(|k| k.id == id)
                .is_some_and(|k| crate::team::is_member_readonly(data, k.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Key team hanya dapat dihapus oleh ketua/admin team".into(),
                });
            }
            let k = data
                .keys
                .iter_mut()
                .find(|k| k.id == id)
                .ok_or(CoreError::NotFound)?;
            k.touch(true);
            let what = (k.label.clone(), k.fingerprint.clone());
            for h in data
                .hosts
                .iter_mut()
                .filter(|h| !h.deleted && h.key_id.as_deref() == Some(id.as_str()))
            {
                h.key_id = None;
                h.touch(false);
            }
            Ok(what)
        })?;
        audit::record("key.delete", &what.0, &what.1, true);
        Ok(())
    }

    // ---- Sync ----

    /// Isi file vault terenkripsi apa adanya — ini yang di-upload ke Google Drive.
    pub fn encrypted_blob(&self) -> Result<Vec<u8>, CoreError> {
        Ok(fs::read(&self.path)?)
    }

    /// Gabungkan salinan vault dari Google Drive ke vault lokal.
    ///
    /// Per record: versi dengan `updated_at` terbaru menang, termasuk tombstone penghapusan.
    /// Salinan Drive harus dibuat dengan master password yang sama (header sama); jika tidak,
    /// `KeyMismatch` → app meminta master password baru lalu memanggil `adopt_remote`.
    pub fn merge_remote(&self, blob: Vec<u8>) -> Result<SyncOutcome, CoreError> {
        let header = crypto::read_header(&blob)?;
        let open = |s: &Secrets| match header == s.header {
            true => crypto::open(&s.key, &blob).map(Zeroizing::new).ok(),
            false => None,
        };
        let current = open(&self.secrets.lock().unwrap());
        let old_key = current.is_none();
        // Salinan di penyedia lain yang belum ikut diperbarui saat master password diganti
        let plain = current
            .or_else(|| self.prev_secrets.lock().unwrap().iter().find_map(open))
            .ok_or(CoreError::KeyMismatch)?;
        let mut out = self.merge_data(serde_json::from_slice(&plain)?)?;
        out.remote_outdated |= old_key; // harus ditulis ulang dengan kunci yang sekarang
        Ok(out)
    }

    /// Master password diganti di perangkat lain: buka salinan Drive dengan password barunya,
    /// gabungkan data lokal, lalu pakai kunci & salt dari salinan Drive untuk vault lokal.
    pub fn adopt_remote(&self, blob: Vec<u8>, password: String) -> Result<SyncOutcome, CoreError> {
        let header = crypto::read_header(&blob)?;
        let key = crypto::derive_key(&password, &header)?;
        let plain = Zeroizing::new(crypto::open(&key, &blob)?);
        let remote: VaultData = serde_json::from_slice(&plain)?;
        check_schema(&remote)?;
        let mut data = self.data.lock().unwrap();
        let mut staged = data.clone();
        let mut out = merge_into(&mut staged, remote);
        // Commit the file before changing either the live data or its active key.
        let mut sec = self.secrets.lock().unwrap();
        self.persist_with(&staged, &key, &header)?;
        let old = std::mem::replace(&mut *sec, Secrets { key, header });
        drop(sec);
        self.keep_old_key(OldSecrets(old)); // penyedia lain mungkin masih menyimpan salinan berkunci lama
        *data = staged;
        out.local_changed = true;
        audit::record(
            "vault.adopt_remote",
            "",
            "kunci vault diganti mengikuti salinan Drive",
            true,
        );
        Ok(out)
    }

    /// Stage every Drive head before changing live data/key; unknown password branches are never dropped.
    pub fn adopt_remote_many(
        &self,
        blobs: Vec<Vec<u8>>,
        password: String,
    ) -> Result<SyncOutcome, CoreError> {
        self.adopt_remote_many_with_previous(blobs, password, None)
    }
    pub fn adopt_remote_many_with_previous(
        &self,
        blobs: Vec<Vec<u8>>,
        password: String,
        previous: Option<String>,
    ) -> Result<SyncOutcome, CoreError> {
        let password = Zeroizing::new(password);
        let previous = previous.map(Zeroizing::new);
        let mut data = self.data.lock().unwrap();
        let mut sec = self.secrets.lock().unwrap();
        let mut staged = data.clone();
        let mut winner: Option<Secrets> = None;
        let mut cache: Vec<(Header, Key, Option<Key>)> = vec![];
        for blob in blobs {
            let header = crypto::read_header(&blob)?;
            let index = if let Some(i) = cache.iter().position(|(h, _, _)| h == &header) {
                i
            } else {
                let key = crypto::derive_key(&password, &header)?;
                let old = previous
                    .as_ref()
                    .map(|p| crypto::derive_key(p, &header))
                    .transpose()?;
                cache.push((header.clone(), key, old));
                cache.len() - 1
            };
            let new_key = &cache[index].1;
            let plain = match crypto::open(new_key, &blob) {
                Ok(plain) => {
                    if winner.is_none() {
                        winner = Some(Secrets {
                            key: new_key.clone(),
                            header: header.clone(),
                        });
                    }
                    plain
                }
                Err(_) => {
                    let current = if header == sec.header {
                        crypto::open(&sec.key, &blob).ok()
                    } else {
                        None
                    };
                    current
                        .or_else(|| {
                            cache[index]
                                .2
                                .as_ref()
                                .and_then(|k| crypto::open(k, &blob).ok())
                        })
                        .ok_or(CoreError::KeyMismatch)?
                }
            };
            let remote: VaultData = serde_json::from_slice(&Zeroizing::new(plain))?;
            check_schema(&remote)?;
            merge_into(&mut staged, remote);
        }
        let winner = winner.ok_or(CoreError::WrongPassword)?;
        self.persist_with(&staged, &winner.key, &winner.header)?;
        let old = std::mem::replace(&mut *sec, winner);
        drop(sec);
        self.keep_old_key(OldSecrets(old));
        *data = staged;
        audit::record(
            "vault.adopt_remote",
            "",
            "Seluruh cabang cloud digabung secara atomik",
            true,
        );
        Ok(SyncOutcome {
            local_changed: true,
            remote_outdated: true,
        })
    }
    pub fn account_email(&self) -> Option<String> {
        self.data.lock().unwrap().account_email.clone()
    }

    pub fn set_account_email(&self, email: Option<String>) -> Result<(), CoreError> {
        // Selalu menulis ulang berkas, juga bila nilainya sama (sama dengan core Windows; dipakai uji kompatibilitas)
        let mut data = self.data.lock().unwrap();
        self.ensure_open()?;
        let mut staged = data.clone();
        staged.account_email = email;
        self.persist(&staged)?;
        *data = staged;
        Ok(())
    }

    /// Data API Client, selalu dalam format kanonik lintas platform (lihat `api_store.rs`). Isi yang ditulis
    /// versi/platform lain — termasuk format lama GoShell Linux ≤ 0.8.2 — dinormalkan di sini; isi yang tidak bisa
    /// dinormalkan dikembalikan apa adanya.
    pub fn api_store(&self) -> Option<String> {
        let raw = self.data.lock().unwrap().api_store_json.clone()?;
        Some(crate::api_store::normalize(&raw).unwrap_or(raw))
    }

    /// Simpan data API Client setelah dinormalkan ke format kanonik (format lama dimigrasi, properti tak dikenal
    /// dipertahankan); JSON yang tidak valid ditolak dengan `Invalid`.
    pub fn set_api_store(&self, json: String) -> Result<(), CoreError> {
        let json = crate::api_store::normalize(&json)?;
        self.mutate(|d| {
            if d.api_store_json.as_ref() != Some(&json) {
                d.api_store_json = Some(json);
                d.api_store_updated_at = next_ts(d.api_store_updated_at);
            }
            Ok(())
        })
    }

    pub fn db_meta(&self) -> Option<String> {
        self.data.lock().unwrap().db_meta_json.clone()
    }

    pub fn set_db_meta(&self, json: String) -> Result<(), CoreError> {
        self.mutate(|d| {
            if d.db_meta_json.as_ref() != Some(&json) {
                d.db_meta_json = Some(json);
                d.db_meta_updated_at = next_ts(d.db_meta_updated_at);
            }
            // Fase B schema 4: core schema 3 akan membuang db_meta_* saat menyimpan ulang
            d.schema = d.schema.max(crate::model::SCHEMA_DB_META);
            Ok(())
        })
    }
}

/// Vault yang dipakai sebagai penyimpanan known_hosts (lihat [`Vault::enable_known_hosts`]).
static KNOWN_HOSTS_VAULT: Mutex<Option<std::sync::Weak<Vault>>> = Mutex::new(None);

/// Vault aktif untuk known_hosts, bila ada dan masih terbuka.
pub(crate) fn known_hosts_vault() -> Option<Arc<Vault>> {
    KNOWN_HOSTS_VAULT
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|w| w.upgrade())
        .filter(|v| v.ensure_open().is_ok())
}

/// Hasil pencocokan kunci server dengan known_hosts di vault.
pub(crate) enum KhVerdict {
    /// Tidak ada entri untuk host:port ini.
    None,
    Trusted,
    /// Ada entri, tetapi kuncinya lain.
    Changed,
    /// Ada lebih dari satu kunci berbeda untuk host:port ini.
    Conflict(Vec<String>),
}

/// id deterministik: perangkat yang mempercayai kunci yang sama menghasilkan record yang sama.
fn known_host_id(host: &str, port: u16, key_line: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(
        format!(
            "goshell-known-host-v1\0{}\0{port}\0{}",
            host.to_lowercase(),
            key_line.trim()
        )
        .as_bytes(),
    );
    crypto::hex(&h.finalize()[..16])
}

/// Known hosts tersinkron (docs/RANCANGAN-ANDROID.md §4.3).

impl Vault {
    /// Jadikan vault ini penyimpanan known_hosts untuk semua koneksi core (SFTP, shell, DB, info server)
    /// selama vault terbuka. Tanpa ini core memakai file known_hosts OpenSSH (perilaku 0.1).
    pub fn enable_known_hosts(self: Arc<Self>) {
        if self.ensure_open().is_err() {
            return;
        }
        *KNOWN_HOSTS_VAULT.lock().unwrap() = Some(Arc::downgrade(&self));
    }

    /// Semua kunci host tepercaya, urut host lalu port.
    pub fn known_hosts(&self) -> Vec<KnownHost> {
        let mut list: Vec<KnownHost> = self
            .data
            .lock()
            .unwrap()
            .known_hosts
            .iter()
            .filter(|k| !k.deleted)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            a.host
                .cmp(&b.host)
                .then(a.port.cmp(&b.port))
                .then(a.added_at.cmp(&b.added_at))
        });
        list
    }

    /// `host:port` yang punya lebih dari satu kunci berbeda (perlu diselesaikan pengguna).
    pub fn known_host_conflicts(&self) -> Vec<String> {
        let data = self.data.lock().unwrap();
        let mut count: std::collections::BTreeMap<(String, u16), usize> = Default::default();
        for k in data.known_hosts.iter().filter(|k| !k.deleted) {
            *count.entry((k.host.to_lowercase(), k.port)).or_default() += 1;
        }
        count
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|((h, p), _)| format!("{h}:{p}"))
            .collect()
    }

    /// Hapus (tombstone) satu kunci tepercaya — mis. setelah server diinstal ulang dan kunci barunya
    /// diverifikasi lewat jalur lain.
    pub fn delete_known_host(&self, id: String) -> Result<(), CoreError> {
        let what = self.mutate(|d| {
            let k = d
                .known_hosts
                .iter_mut()
                .find(|k| k.id == id && !k.deleted)
                .ok_or(CoreError::NotFound)?;
            k.touch(true);
            Ok((format!("{}:{}", k.host, k.port), k.fingerprint.clone()))
        })?;
        audit::record("hostkey.deleted", &what.0, &what.1, true);
        Ok(())
    }

    /// Impor file known_hosts OpenSSH (format biasa, bukan hashed) ke vault — migrasi dari 0.1 / `~/.ssh`.
    /// Baris hashed (`|1|`), `@cert-authority`/`@revoked`, dan host yang tidak valid dilewati;
    /// kunci yang bertentangan dengan isi vault juga dilewati (tidak menimpa). Mengembalikan jumlah entri baru.
    pub fn import_known_hosts_file(&self, path: String) -> Result<u32, CoreError> {
        let text = fs::read_to_string(&path)?;
        let device = audit::device_name();
        let added = self.mutate(|d| {
            let mut added = 0u32;
            for line in text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
            {
                let mut parts = line.split_whitespace();
                let (Some(hosts), Some(alg), Some(b64)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                if hosts.starts_with('|') || hosts.starts_with('@') {
                    continue;
                }
                let key_line = format!("{alg} {b64}");
                let Ok(fingerprint) = crate::ssh::key_fingerprint(key_line.clone()) else {
                    continue;
                };
                for h in hosts.split(',') {
                    let (host, port) = match h.strip_prefix('[').and_then(|r| r.split_once("]:")) {
                        Some((host, p)) => match p.parse::<u16>() {
                            Ok(p) => (host, p),
                            Err(_) => continue,
                        },
                        None => (h, 22),
                    };
                    if crate::validate::check_hostname("hostname", host).is_err() {
                        continue;
                    }
                    let id = known_host_id(host, port, &key_line);
                    let same_host = |k: &&KnownHost| {
                        !k.deleted && k.port == port && k.host.eq_ignore_ascii_case(host)
                    };
                    if d.known_hosts.iter().filter(same_host).any(|k| k.id != id)
                        || d.known_hosts.iter().any(|k| k.id == id && !k.deleted)
                    {
                        continue;
                    }
                    push_known_host(
                        d,
                        KnownHost {
                            id,
                            host: host.to_lowercase(),
                            port,
                            key_line: key_line.clone(),
                            algorithm: alg.to_string(),
                            fingerprint: fingerprint.clone(),
                            added_at: now_ms(),
                            device: device.clone(),
                            updated_at: 0,
                            deleted: false,
                        },
                    );
                    added += 1;
                }
            }
            Ok(added)
        })?;
        audit::record("hostkey.import", &path, &format!("{added} entri"), true);
        Ok(added)
    }

    /// Tulis known_hosts dari vault ke file format OpenSSH (untuk `ssh.exe -o UserKnownHostsFile=`).
    /// Host:port yang berkonflik tidak ditulis sama sekali, sehingga ssh.exe juga menolak/menanyakan ulang.
    pub fn export_known_hosts_file(&self, path: String) -> Result<u32, CoreError> {
        let conflicts = self.known_host_conflicts();
        let mut out = String::from(
            "# Dibuat oleh GoShell dari vault — jangan diedit; perubahan akan ditimpa.\n",
        );
        let mut n = 0u32;
        for k in self.known_hosts() {
            if conflicts.contains(&format!("{}:{}", k.host.to_lowercase(), k.port)) {
                continue;
            }
            let h = if k.port == 22 {
                k.host.clone()
            } else {
                format!("[{}]:{}", k.host, k.port)
            };
            out += &format!("{h} {}\n", k.key_line);
            n += 1;
        }
        let p = Path::new(&path);
        if let Some(dir) = p.parent() {
            fs::create_dir_all(dir)?;
        }
        audit::write_private_atomic(p, out.as_bytes())?;
        Ok(n)
    }
}

fn push_known_host(d: &mut VaultData, mut k: KnownHost) {
    if let Some(old) = d.known_hosts.iter_mut().find(|o| o.id == k.id) {
        k.updated_at = next_ts(old.updated_at);
        *old = k; // menghidupkan kembali tombstone dengan id sama
    } else {
        k.touch(false);
        d.known_hosts.push(k);
    }
    // Tingkat fitur, BUKAN `VAULT_SCHEMA` (fase A schema 4: dibaca tapi belum pernah ditulis — doc `VAULT_SCHEMA`).
    d.schema = d.schema.max(crate::model::SCHEMA_KNOWN_HOSTS);
}

impl Vault {
    /// Cocokkan kunci server dengan known_hosts di vault.
    pub(crate) fn known_host_check(&self, host: &str, port: u16, key_line: &str) -> KhVerdict {
        let data = self.data.lock().unwrap();
        let entries: Vec<&KnownHost> = data
            .known_hosts
            .iter()
            .filter(|k| !k.deleted && k.port == port && k.host.eq_ignore_ascii_case(host))
            .collect();
        let fps = || {
            entries
                .iter()
                .map(|k| k.fingerprint.clone())
                .collect::<Vec<_>>()
        };
        match entries.len() {
            0 => KhVerdict::None,
            1 if entries[0].key_line.trim() == key_line.trim() => KhVerdict::Trusted,
            1 => KhVerdict::Changed,
            _ => KhVerdict::Conflict(fps()),
        }
    }

    /// Tambahkan kunci tepercaya (pemanggil sudah memastikan tidak bertentangan).
    pub(crate) fn known_host_add(
        &self,
        host: &str,
        port: u16,
        key_line: &str,
        algorithm: &str,
        fingerprint: &str,
    ) -> Result<(), CoreError> {
        let id = known_host_id(host, port, key_line);
        let device = audit::device_name();
        self.mutate(|d| {
            push_known_host(
                d,
                KnownHost {
                    id,
                    host: host.to_lowercase(),
                    port,
                    key_line: key_line.trim().to_string(),
                    algorithm: algorithm.to_string(),
                    fingerprint: fingerprint.to_string(),
                    added_at: now_ms(),
                    device,
                    updated_at: 0,
                    deleted: false,
                },
            );
            Ok(())
        })
    }
}

/// Audit log (docs/RANCANGAN.md §8.4).

impl Vault {
    /// Aktifkan audit log di `dir` (mis. `%LOCALAPPDATA%\GoShell\audit`). File lebih tua dari
    /// `retention_months` bulan dihapus (0 = simpan selamanya).
    /// Kunci 32 byte untuk enkripsi rekaman sesi terminal (berkas `.gslog`), diturunkan dari kunci audit
    /// (acak, tersimpan di vault, tidak berubah saat master password diganti, ikut tersinkron).
    pub fn recording_key(&self) -> Result<Vec<u8>, CoreError> {
        use sha2::{Digest, Sha256};
        let k = self.audit_key()?;
        let mut h = Sha256::new();
        h.update(b"GoShell session recording v1\0");
        h.update(k.as_ref());
        Ok(h.finalize().to_vec())
    }

    pub fn enable_audit(&self, dir: String, retention_months: u32) -> Result<(), CoreError> {
        let key = self.audit_key()?;
        self.ensure_open()?;
        let token = audit::install(PathBuf::from(&dir), *key, retention_months)?;
        *self.audit_log.lock().unwrap() = Some((dir.into(), token));
        audit::record("vault.unlock", &audit::device_name(), "", true);
        Ok(())
    }

    /// Catat kejadian dari sisi app (sesi terminal, port forwarding, sync, dsb.).
    pub fn audit(&self, kind: String, target: String, detail: String, ok: bool) {
        audit::record(&kind, &target, &detail, ok);
    }

    /// Entri audit dalam rentang waktu (epoch ms), beserta hasil verifikasi rantai.
    pub fn audit_entries(&self, from_ms: i64, to_ms: i64) -> Result<AuditReport, CoreError> {
        let dir = self
            .audit_log
            .lock()
            .unwrap()
            .as_ref()
            .map(|(dir, _)| dir.clone());
        let dir = dir.ok_or(CoreError::Invalid {
            msg: "audit log belum diaktifkan".into(),
        })?;
        audit::read(&dir, &*self.audit_key()?, from_ms, to_ms)
    }

    /// Ekspor audit log ke CSV. Mengembalikan jumlah entri yang diekspor.
    pub fn audit_export_csv(
        &self,
        path: String,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<u32, CoreError> {
        let report = self.audit_entries(from_ms, to_ms)?;
        let n = audit::write_csv(&report, Path::new(&path))?;
        audit::record(
            "audit.export",
            &path,
            &format!(
                "{n} entri, integritas {}",
                if report.verified { "OK" } else { "BERMASALAH" }
            ),
            true,
        );
        Ok(n)
    }
}

/// Snippet, port forwarding, dan log sesi.

impl Vault {
    pub fn snippets(&self) -> Vec<Snippet> {
        let mut v = active(&self.data.lock().unwrap().snippets);
        v.sort_by_key(|s| s.label.to_lowercase());
        v
    }

    pub fn upsert_snippet(&self, snippet: Snippet) -> Result<Snippet, CoreError> {
        self.mutate(|d| {
            if !snippet.id.is_empty()
                && d.snippets
                    .iter()
                    .find(|x| x.id == snippet.id)
                    .is_some_and(|x| crate::team::is_member_readonly(d, x.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Snippet team bersifat baca-saja untuk member".into(),
                });
            }
            upsert(&mut d.snippets, snippet)
        })
    }

    pub fn delete_snippet(&self, id: String) -> Result<(), CoreError> {
        self.mutate(|d| {
            if d.snippets
                .iter()
                .find(|x| x.id == id)
                .is_some_and(|x| crate::team::is_member_readonly(d, x.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Snippet team hanya dapat dihapus oleh ketua/admin team".into(),
                });
            }
            remove(&mut d.snippets, &id)
        })
    }

    pub fn forwards(&self) -> Vec<PortForward> {
        let mut v = active(&self.data.lock().unwrap().forwards);
        v.sort_by_key(|f| f.label.to_lowercase());
        v
    }

    pub fn upsert_forward(&self, forward: PortForward) -> Result<PortForward, CoreError> {
        self.mutate(|d| {
            if !forward.id.is_empty()
                && d.forwards
                    .iter()
                    .find(|x| x.id == forward.id)
                    .is_some_and(|x| crate::team::is_member_readonly(d, x.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Port forwarding team bersifat baca-saja untuk member".into(),
                });
            }
            crate::team::check_shared(&forward)?;
            upsert(&mut d.forwards, forward)
        })
    }

    pub fn delete_forward(&self, id: String) -> Result<(), CoreError> {
        self.mutate(|d| {
            if d.forwards
                .iter()
                .find(|x| x.id == id)
                .is_some_and(|x| crate::team::is_member_readonly(d, x.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Port forwarding team hanya dapat dihapus oleh ketua/admin team".into(),
                });
            }
            remove(&mut d.forwards, &id)
        })
    }

    /// Riwayat sesi, terbaru di atas (maksimal 500 entri disimpan).
    pub fn logs(&self) -> Vec<SessionLog> {
        let mut v = active(&self.data.lock().unwrap().logs);
        v.sort_by_key(|l| std::cmp::Reverse(l.started_at));
        v
    }

    /// Catat sesi baru dimulai. Kembalikan id log untuk ditutup nanti.
    pub fn start_log(
        &self,
        host_id: String,
        host_label: String,
        address: String,
    ) -> Result<String, CoreError> {
        let log = SessionLog {
            id: String::new(),
            host_id,
            host_label,
            address,
            started_at: now_ms(),
            ended_at: None,
            exit_code: None,
            updated_at: 0,
            deleted: false,
        };
        self.mutate(|d| {
            let saved = upsert(&mut d.logs, log)?;
            // Batasi ukuran: buang log tertua (tombstone) jika lebih dari 500
            let mut alive: Vec<(i64, String)> = d
                .logs
                .iter()
                .filter(|l| !l.deleted)
                .map(|l| (l.started_at, l.id.clone()))
                .collect();
            if alive.len() > 500 {
                alive.sort();
                for (_, id) in alive.iter().take(alive.len() - 500) {
                    remove(&mut d.logs, id)?;
                }
            }
            Ok(saved.id)
        })
    }

    pub fn finish_log(&self, id: String, exit_code: Option<i32>) -> Result<(), CoreError> {
        self.mutate(|d| {
            let l = d
                .logs
                .iter_mut()
                .find(|l| l.id == id)
                .ok_or(CoreError::NotFound)?;
            l.ended_at = Some(now_ms());
            l.exit_code = exit_code;
            l.touch(false);
            Ok(())
        })
    }

    pub fn databases(&self) -> Vec<DbConnection> {
        let mut v = active(&self.data.lock().unwrap().databases);
        v.sort_by_key(|d| d.label.to_lowercase());
        v
    }

    pub fn upsert_database(&self, conn: DbConnection) -> Result<DbConnection, CoreError> {
        // Nama instance dicari lewat SQL Server Browser (UDP), yang tidak didukung driver: koneksinya pasti gagal
        if conn.engine == crate::model::DbEngine::Sqlserver && conn.host.contains('\\') {
            return Err(CoreError::Invalid { msg: "SQL Server: isi nama server dan port instance-nya, tanpa nama instance (SERVER\\INSTANCE)".into() });
        }
        self.mutate(|d| {
            if !conn.id.is_empty() {
                if let Some(existing) = d.databases.iter().find(|x| x.id == conn.id) {
                    if crate::team::is_member_readonly(d, existing.team_id.as_deref()) {
                        if existing.strip_secrets {
                            let slot = d.databases.iter_mut().find(|x| x.id == conn.id).unwrap();
                            slot.password = conn.password.clone();
                            slot.touch(false);
                            return Ok(slot.clone());
                        }
                        return Err(CoreError::Invalid {
                            msg: "Koneksi DB team bersifat baca-saja untuk member".into(),
                        });
                    }
                }
            }
            crate::team::check_shared(&conn)?;
            upsert(&mut d.databases, conn)
        })
    }

    pub fn delete_database(&self, id: String) -> Result<(), CoreError> {
        self.mutate(|d| {
            if d.databases
                .iter()
                .find(|x| x.id == id)
                .is_some_and(|x| crate::team::is_member_readonly(d, x.team_id.as_deref()))
            {
                return Err(CoreError::Invalid {
                    msg: "Koneksi DB team hanya dapat dihapus oleh ketua/admin team".into(),
                });
            }
            remove(&mut d.databases, &id)
        })
    }

    pub fn clear_logs(&self) -> Result<(), CoreError> {
        self.mutate(|d| {
            for l in d.logs.iter_mut().filter(|l| !l.deleted) {
                l.touch(true);
            }
            Ok(())
        })
    }
}

fn active<T: Record>(list: &[T]) -> Vec<T>
where
    T: HasDeleted,
{
    list.iter().filter(|x| !x.is_deleted()).cloned().collect()
}

pub trait HasDeleted {
    fn is_deleted(&self) -> bool;
}
macro_rules! has_deleted { ($($t:ty),*) => {$( impl HasDeleted for $t { fn is_deleted(&self) -> bool { self.deleted } } )*}; }
has_deleted!(Snippet, PortForward, SessionLog, DbConnection);

/// Tambah (id kosong) atau ganti record.
fn upsert<T: Record>(list: &mut Vec<T>, mut item: T) -> Result<T, CoreError> {
    if item.id().is_empty() {
        item.set_id(uuid::Uuid::new_v4().to_string());
        item.touch(false);
        list.push(item.clone());
    } else {
        let slot = list
            .iter_mut()
            .find(|x| x.id() == item.id())
            .ok_or(CoreError::NotFound)?;
        item.set_ts(slot.ts());
        item.touch(false);
        *slot = item.clone();
    }
    Ok(item)
}

fn remove<T: Record>(list: &mut [T], id: &str) -> Result<(), CoreError> {
    list.iter_mut()
        .find(|x| x.id() == id)
        .ok_or(CoreError::NotFound)?
        .touch(true);
    Ok(())
}

/// Catatan ikut terhapus bersama host-nya, lewat jalur apa pun host itu dihapus: pengguna sendiri, Ketua, pembubaran
/// team, pencabutan akses, atau sinkron dari perangkat lain. Host yang belum dikenal di sini tidak dianggap terhapus.
/// Mengembalikan `true` bila ada catatan yang dihapus.
fn delete_notes_of_deleted_hosts(d: &mut VaultData) -> bool {
    if d.host_notes.iter().all(|n| n.deleted) {
        return false;
    }
    let gone: std::collections::HashSet<&str> = d
        .hosts
        .iter()
        .filter(|h| h.deleted)
        .map(|h| h.id.as_str())
        .collect();
    let mut changed = false;
    for n in d
        .host_notes
        .iter_mut()
        .filter(|n| !n.deleted && gone.contains(n.host_id.as_str()))
    {
        n.touch(true);
        changed = true;
    }
    changed
}

/// Record yang sudah dihapus (tombstone) tetap disimpan & disinkron agar penghapusan menyebar ke perangkat
/// lain — tetapi rahasianya tidak perlu ikut: kosongkan password, private key, passphrase, env, isi snippet,
/// isi catatan host.
/// Mengembalikan `true` bila ada yang dibersihkan.
fn scrub_tombstones(d: &mut VaultData) -> bool {
    let mut changed = delete_notes_of_deleted_hosts(d);
    let mut clear = |s: &mut Option<String>| {
        if let Some(mut v) = s.take() {
            v.zeroize();
            changed = true;
        }
    };
    for h in d.hosts.iter_mut().filter(|h| h.deleted) {
        clear(&mut h.password);
        if let Some(p) = h.proxy.as_mut() {
            clear(&mut p.password);
        }
    }
    for k in d.keys.iter_mut().filter(|k| k.deleted) {
        clear(&mut k.passphrase);
    }
    for c in d.databases.iter_mut().filter(|c| c.deleted) {
        clear(&mut c.password);
    }
    for h in d
        .hosts
        .iter_mut()
        .filter(|h| h.deleted && !h.env.is_empty())
    {
        h.env.clear();
        changed = true;
    }
    for k in d
        .keys
        .iter_mut()
        .filter(|k| k.deleted && !k.private_key.is_empty())
    {
        k.private_key.zeroize();
        changed = true;
    }
    for s in d
        .snippets
        .iter_mut()
        .filter(|s| s.deleted && !s.command.is_empty())
    {
        s.command.zeroize();
        changed = true;
    }
    for n in d
        .host_notes
        .iter_mut()
        .filter(|n| n.deleted && !n.text.is_empty())
    {
        n.text.zeroize();
        changed = true;
    }
    changed
}

impl Vault {
    pub(crate) fn read_data<R>(&self, f: impl FnOnce(&VaultData) -> R) -> R {
        let data = self.data.lock().unwrap();
        f(&data)
    }

    /// Ubah data lalu langsung simpan terenkripsi.
    pub(crate) fn mutate<R>(
        &self,
        f: impl FnOnce(&mut VaultData) -> Result<R, CoreError>,
    ) -> Result<R, CoreError> {
        let mut data = self.data.lock().unwrap();
        self.ensure_open()?;
        let mut staged = data.clone();
        let out = f(&mut staged)?;
        scrub_tombstones(&mut staged);
        if staged != *data {
            self.persist(&staged)?;
            *data = staged;
        }
        Ok(out)
    }

    /// `Cancelled` bila aplikasi sudah mengunci vault ini (lihat [`Vault::lock`]).
    pub(crate) fn ensure_open(&self) -> Result<(), CoreError> {
        if self.closed.load(Ordering::SeqCst) {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn stop_audit(&self) {
        if let Some((_, token)) = self
            .audit_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            audit::uninstall(token);
        }
    }

    fn push_key(&self, key: SshKey) -> Result<SshKey, CoreError> {
        let mut data = self.data.lock().unwrap();
        if data
            .keys
            .iter()
            .any(|k| !k.deleted && k.fingerprint == key.fingerprint)
        {
            return Err(CoreError::InvalidKey {
                msg: "key ini sudah ada di Keychain".into(),
            });
        }
        let mut staged = data.clone();
        staged.keys.push(key.clone());
        self.persist(&staged)?;
        *data = staged;
        Ok(key)
    }

    fn new(path: PathBuf, key: Key, header: Header, data: VaultData) -> Self {
        Self {
            idle_before_open: fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .unwrap_or_default(),
            path,
            secrets: Mutex::new(Secrets { key, header }),
            prev_secrets: Mutex::default(),
            data: Mutex::new(data),
            audit_log: Mutex::new(None),
            missing_share_interval: Mutex::new(crate::team::MISSING_SHARE_INTERVAL),
            closed: AtomicBool::new(false),
            team_ops: Default::default(),
            team_outbox: Default::default(),
            sync_ops: Default::default(),
        }
    }

    /// Bolehkah share team yang hilang dihitung pada putaran ini? `count` = hitungan yang tersimpan di vault. Hitungan
    /// terakhir ikut tertulis di berkas vault, jadi setelah aplikasi dibuka lagi umur berkas itulah patokannya: hitungan
    /// tidak dipercepat dengan membuka-tutup aplikasi, dan juga tidak macet bila aplikasi selalu hanya dibuka sebentar.
    pub(crate) fn missing_share_due(&self, team_id: &str, count: u32) -> bool {
        let interval = *self.missing_share_interval.lock().unwrap();
        let mut counted = MISSING_COUNTED.lock().unwrap();
        let key = (self.path.clone(), team_id.to_string());
        let last = counted.get(&key).map(|at| at.elapsed());
        let due =
            count == 0 || interval.is_zero() || last.unwrap_or(self.idle_before_open) >= interval;
        if due || last.is_none() {
            counted.insert(key, Instant::now());
        }
        due
    }

    /// Khusus tes: jeda antarhitungan share yang hilang.
    #[doc(hidden)]
    pub fn set_missing_share_interval(&self, interval: Duration) {
        *self.missing_share_interval.lock().unwrap() = interval;
    }

    fn open_with(
        path: PathBuf,
        key: Key,
        header: Header,
        blob: &[u8],
    ) -> Result<Arc<Self>, CoreError> {
        let plain = Zeroizing::new(crypto::open(&key, blob)?);
        let mut data: VaultData = serde_json::from_slice(&plain)?;
        check_schema(&data)?;
        // Vault dari versi lama: bersihkan rahasia di record yang sudah dihapus
        let dirty = scrub_tombstones(&mut data);
        let v = Self::new(path, key, header, data);
        if dirty {
            v.persist(&v.data.lock().unwrap())?;
        }
        Ok(Arc::new(v))
    }

    /// Kunci audit dari vault; dibuat & disimpan bila belum ada.
    fn audit_key(&self) -> Result<Zeroizing<[u8; 32]>, CoreError> {
        let mut data = self.data.lock().unwrap();
        if let Some(k) = data
            .audit_key
            .as_deref()
            .and_then(crypto::unhex)
            .and_then(|v| <[u8; 32]>::try_from(v).ok())
        {
            return Ok(Zeroizing::new(k));
        }
        let k: [u8; 32] = crypto::random();
        let mut staged = data.clone();
        staged.audit_key = Some(crypto::hex(&k));
        self.persist(&staged)?;
        *data = staged;
        Ok(Zeroizing::new(k))
    }

    fn merge_data(&self, remote: VaultData) -> Result<SyncOutcome, CoreError> {
        // Salinan dari versi lebih baru: jangan digabung (data yang tidak dikenal akan hilang saat diunggah ulang)
        check_schema(&remote)?;
        let mut data = self.data.lock().unwrap();
        let mut staged = data.clone();
        let outcome = merge_into(&mut staged, remote);
        if outcome.local_changed {
            self.persist(&staged)?;
            *data = staged;
        }
        Ok(outcome)
    }

    /// Tulis atomik: file sementara lalu rename.
    fn persist(&self, data: &VaultData) -> Result<(), CoreError> {
        let sec = self.secrets.lock().unwrap();
        self.persist_with(data, &sec.key, &sec.header)
    }

    fn persist_with(&self, data: &VaultData, key: &Key, header: &Header) -> Result<(), CoreError> {
        self.ensure_open()?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
        }
        let plain = Zeroizing::new(serde_json::to_vec(data)?);
        let blob = crypto::seal(key, header, &plain);
        let tmp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        {
            use std::io::Write;
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&tmp)?;
            f.write_all(&blob)?;
            f.sync_all()?;
        }
        self.rotate_backups_if_needed();
        if let Err(e) = fs::rename(&tmp, &self.path) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    fn rotate_backups_if_needed(&self) {
        if !self.path.exists() {
            return;
        }
        let bak_path = |n: u8| -> PathBuf {
            let mut os = self.path.as_os_str().to_os_string();
            os.push(format!(".bak{n}"));
            PathBuf::from(os)
        };
        let bak1 = bak_path(1);
        if let Ok(meta) = fs::metadata(&bak1) {
            if let Ok(modified) = meta.modified() {
                if modified
                    .elapsed()
                    .map(|d| d.as_secs() < 60)
                    .unwrap_or(false)
                {
                    return;
                }
            }
        }
        for n in (1..5).rev() {
            let src = bak_path(n);
            if src.exists() {
                let _ = fs::rename(&src, bak_path(n + 1));
            }
        }
        let _ = fs::copy(&self.path, &bak1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&bak1, fs::Permissions::from_mode(0o600));
        }
    }
}

fn merge_into(data: &mut VaultData, remote: VaultData) -> SyncOutcome {
    let audit_changed = data.audit_key.is_none() && remote.audit_key.is_some();
    if audit_changed {
        data.audit_key = remote.audit_key.clone();
    }
    let mut identity_changed = false;
    let mut remote_needs_identity = false;
    match (&data.team_identity, &remote.team_identity) {
        (None, Some(ri)) => {
            data.team_identity = Some(ri.clone());
            identity_changed = true;
        }
        (Some(_), None) => remote_needs_identity = true,
        (Some(li), Some(ri))
            if ri.created_at > 0 && (li.created_at == 0 || ri.created_at < li.created_at) =>
        {
            data.team_identity = Some(ri.clone());
            identity_changed = true;
        }
        _ => {}
    }
    let schema_changed = remote.schema > data.schema;
    let remote_older_schema = remote.schema < data.schema;
    data.schema = data.schema.max(remote.schema);
    let results = [
        merge_records(&mut data.hosts, remote.hosts),
        merge_records(&mut data.keys, remote.keys),
        merge_records(&mut data.snippets, remote.snippets),
        merge_records(&mut data.forwards, remote.forwards),
        merge_records(&mut data.logs, remote.logs),
        merge_records(&mut data.databases, remote.databases),
        merge_records(&mut data.known_hosts, remote.known_hosts),
        merge_records(&mut data.host_notes, remote.host_notes),
        crate::team::merge_teams(&mut data.teams, remote.teams),
    ];
    let mut api_changed = false;
    let mut remote_api_outdated = false;
    if remote.api_store_updated_at > data.api_store_updated_at {
        data.api_store_json = remote.api_store_json;
        data.api_store_updated_at = remote.api_store_updated_at;
        api_changed = true;
    } else if data.api_store_updated_at > remote.api_store_updated_at {
        remote_api_outdated = true;
    }
    if remote.db_meta_updated_at > data.db_meta_updated_at {
        data.db_meta_json = remote.db_meta_json;
        data.db_meta_updated_at = remote.db_meta_updated_at;
        api_changed = true;
    } else if data.db_meta_updated_at > remote.db_meta_updated_at {
        remote_api_outdated = true;
    }
    let notes_deleted = delete_notes_of_deleted_hosts(data); // remote masih menyimpannya: harus diunggah
    let scrubbed = scrub_tombstones(data) || notes_deleted;
    SyncOutcome {
        local_changed: results.iter().any(|r| r.0)
            || scrubbed
            || schema_changed
            || audit_changed
            || identity_changed
            || api_changed,
        remote_outdated: results.iter().any(|r| r.1)
            || notes_deleted
            || remote_older_schema
            || remote_needs_identity
            || remote_api_outdated,
    }
}

fn check_schema(d: &VaultData) -> Result<(), CoreError> {
    if d.schema > VAULT_SCHEMA {
        return Err(CoreError::VaultTooNew {
            found: d.schema,
            supported: VAULT_SCHEMA,
        });
    }
    Ok(())
}

/// Gabungkan `remote` ke `local` (last-write-wins per id).
/// Mengembalikan (lokal berubah, remote tertinggal).
fn merge_records<T: Record>(local: &mut Vec<T>, remote: Vec<T>) -> (bool, bool) {
    let remote_ts: std::collections::HashMap<String, i64> = remote
        .iter()
        .map(|r| (r.id().to_string(), r.ts()))
        .collect();
    let mut local_changed = false;
    for r in remote {
        match local.iter_mut().find(|l| l.id() == r.id()) {
            Some(l) if r.ts() > l.ts() => {
                *l = r;
                local_changed = true;
            }
            Some(_) => {}
            None => {
                local.push(r);
                local_changed = true;
            }
        }
    }
    // Remote tertinggal jika ada record lokal yang belum ada di remote atau lebih baru.
    let remote_outdated = local
        .iter()
        .any(|l| remote_ts.get(l.id()).is_none_or(|&t| l.ts() > t));
    (local_changed, remote_outdated)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::AuthMethod;

    fn tmp_path(name: &str) -> String {
        let p = std::env::temp_dir().join(format!(
            "goshell-test-{name}-{}.goshell",
            uuid::Uuid::new_v4()
        ));
        p.to_string_lossy().into_owned()
    }

    pub(crate) fn sample() -> Host {
        Host {
            id: String::new(),
            label: "prod".into(),
            hostname: "10.0.0.1".into(),
            group: None,
            port: 22,
            username: "root".into(),
            auth: AuthMethod::Password,
            password: Some("s3cret".into()),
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
            tags: vec!["production".into()],
            color: "#3fd0b4".into(),
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        }
    }

    #[test]
    fn api_store_selalu_format_kanonik() {
        let path = tmp_path("api");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        assert_eq!(v.api_store(), None);

        // Format lama Linux ≤ 0.8.2 dimigrasi saat disimpan
        v.set_api_store(r#"{"collections":[{"name":"K","requests":[{"id":"r1","url":"https://a"}]}],"environments":[],"history":[]}"#.into())
            .unwrap();
        let got: serde_json::Value = serde_json::from_str(&v.api_store().unwrap()).unwrap();
        assert_eq!(got["Requests"][0]["Collection"], "K");
        assert!(got.get("collections").is_none());

        // JSON rusak ditolak, isi lama tetap
        assert!(matches!(
            v.set_api_store("{rusak".into()),
            Err(CoreError::Invalid { .. })
        ));
        let v2 = Vault::unlock(path.clone(), "rahasia123".into()).unwrap();
        assert_eq!(v2.api_store(), v.api_store());

        // Isi format lama yang sudah tersimpan (mis. datang lewat sync dari Linux lama) dinormalkan saat dibaca
        v2.data.lock().unwrap().api_store_json =
            Some(r#"{"collections":[],"environments":[{"id":"e","name":"E","vars":[]}]}"#.into());
        let got: serde_json::Value = serde_json::from_str(&v2.api_store().unwrap()).unwrap();
        assert_eq!(got["Environments"][0]["Id"], "e");
        fs::remove_file(path).ok();
    }

    #[test]
    fn roundtrip_and_wrong_password() {
        let path = tmp_path("rt");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let saved = v.upsert_host(sample()).unwrap();
        assert!(!saved.id.is_empty());

        let v2 = Vault::unlock(path.clone(), "rahasia123".into()).unwrap();
        assert_eq!(v2.hosts(), vec![saved.clone()]);

        assert!(matches!(
            Vault::unlock(path.clone(), "salah-salah".into()),
            Err(CoreError::WrongPassword)
        ));

        let v3 = Vault::unlock_with_key(path.clone(), v2.export_key()).unwrap();
        v3.delete_host(saved.id).unwrap();
        assert!(
            Vault::unlock(path.clone(), "rahasia123".into())
                .unwrap()
                .hosts()
                .is_empty()
        );
        fs::remove_file(path).ok();
    }

    #[test]
    fn keychain_generate_import_delete() {
        let path = tmp_path("keys");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let k = v.generate_key("laptop".into()).unwrap();
        assert_eq!(k.key_type, "ssh-ed25519");
        assert!(k.public_key.starts_with("ssh-ed25519 "));
        assert!(k.fingerprint.starts_with("SHA256:"));

        // import key yang sama → ditolak sebagai duplikat
        assert!(
            v.import_key("dup".into(), k.private_key.clone(), None)
                .is_err()
        );
        assert!(v.import_key("x".into(), "bukan key".into(), None).is_err());

        let mut h = sample();
        h.auth = AuthMethod::Key;
        h.key_id = Some(k.id.clone());
        let h = v.upsert_host(h).unwrap();
        v.delete_key(k.id).unwrap();
        let v2 = Vault::unlock(path.clone(), "rahasia123".into()).unwrap();
        assert!(v2.keys().is_empty());
        assert_eq!(
            v2.hosts()
                .into_iter()
                .find(|x| x.id == h.id)
                .unwrap()
                .key_id,
            None
        );
        fs::remove_file(path).ok();
    }

    #[test]
    fn sync_merge_last_write_wins() {
        let a_path = tmp_path("sync-a");
        let b_path = tmp_path("sync-b");
        let a = Vault::create(a_path.clone(), "rahasia123".into()).unwrap();
        let h1 = a.upsert_host(sample()).unwrap();

        // Perangkat B memulihkan vault dari "Drive" (salinan file A)
        fs::write(&b_path, a.encrypted_blob().unwrap()).unwrap();
        let b = Vault::unlock(b_path.clone(), "rahasia123".into()).unwrap();
        assert_eq!(
            b.merge_remote(a.encrypted_blob().unwrap()).unwrap(),
            SyncOutcome {
                local_changed: false,
                remote_outdated: false
            }
        );

        // B mengubah host & menambah host baru; A menambah host lain
        std::thread::sleep(std::time::Duration::from_millis(3));
        let mut edited = h1.clone();
        edited.label = "prod-baru".into();
        b.upsert_host(edited).unwrap();
        let mut extra = sample();
        extra.label = "dari-b".into();
        b.upsert_host(extra).unwrap();
        let mut other = sample();
        other.label = "dari-a".into();
        a.upsert_host(other).unwrap();

        // A menerima perubahan B
        let out = a.merge_remote(b.encrypted_blob().unwrap()).unwrap();
        assert!(out.local_changed && out.remote_outdated);
        let labels: Vec<String> = a.hosts().into_iter().map(|h| h.label).collect();
        assert_eq!(labels, vec!["dari-a", "dari-b", "prod-baru"]);

        // B menerima hasil gabungan A → identik, tidak perlu upload lagi
        let out = b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert_eq!(
            out,
            SyncOutcome {
                local_changed: true,
                remote_outdated: false
            }
        );
        assert_eq!(b.hosts(), a.hosts());

        // Penghapusan ikut tersinkron
        let gone = a.hosts()[0].id.clone();
        a.delete_host(gone.clone()).unwrap();
        b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert!(b.hosts().iter().all(|h| h.id != gone));

        // Vault dengan password lain ditolak
        let c_path = tmp_path("sync-c");
        let c = Vault::create(c_path.clone(), "passwordlain".into()).unwrap();
        assert!(matches!(
            a.merge_remote(c.encrypted_blob().unwrap()),
            Err(CoreError::KeyMismatch)
        ));
        for p in [a_path, b_path, c_path] {
            fs::remove_file(p).ok();
        }
    }

    #[test]
    fn snippets_forwards_logs() {
        use crate::model::ForwardKind;
        let path = tmp_path("extras");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let s = v
            .upsert_snippet(Snippet {
                id: String::new(),
                label: "disk".into(),
                command: "df -h".into(),
                team_id: None,
                proposed_team_id: None,
                origin: None,
                strip_secrets: false,
                updated_at: 0,
                deleted: false,
            })
            .unwrap();
        let f = v
            .upsert_forward(PortForward {
                id: String::new(),
                label: "db".into(),
                host_id: "h".into(),
                kind: ForwardKind::Local,
                bind_address: "127.0.0.1".into(),
                bind_port: 5433,
                dest_host: "localhost".into(),
                dest_port: 5432,
                team_id: None,
                proposed_team_id: None,
                origin: None,
                strip_secrets: false,
                updated_at: 0,
                deleted: false,
            })
            .unwrap();
        let log = v
            .start_log("h".into(), "prod".into(), "root@x".into())
            .unwrap();
        v.finish_log(log.clone(), Some(0)).unwrap();

        let v2 = Vault::unlock(path.clone(), "rahasia123".into()).unwrap();
        assert_eq!(v2.snippets(), vec![s.clone()]);
        assert_eq!(v2.forwards(), vec![f]);
        assert_eq!(v2.logs()[0].exit_code, Some(0));
        v2.delete_snippet(s.id).unwrap();
        v2.clear_logs().unwrap();
        assert!(v2.snippets().is_empty() && v2.logs().is_empty());
        fs::remove_file(path).ok();
    }

    #[test]
    fn rejects_weak_password_and_existing() {
        let path = tmp_path("weak");
        assert!(matches!(
            Vault::create(path.clone(), "123".into()),
            Err(CoreError::WeakPassword)
        ));
        Vault::create(path.clone(), "cukupkuat1".into()).unwrap();
        assert!(matches!(
            Vault::create(path.clone(), "cukupkuat1".into()),
            Err(CoreError::AlreadyExists)
        ));
        assert!(matches!(
            Vault::create(tmp_path("weak2"), "sembilan9".into()),
            Err(CoreError::WeakPassword)
        ));
        fs::remove_file(path).ok();
    }

    #[test]
    fn change_password_and_adopt_remote() {
        let a_path = tmp_path("pw-a");
        let b_path = tmp_path("pw-b");
        let a = Vault::create(a_path.clone(), "rahasia123".into()).unwrap();
        a.upsert_host(sample()).unwrap();
        fs::write(&b_path, a.encrypted_blob().unwrap()).unwrap();
        let b = Vault::unlock(b_path.clone(), "rahasia123".into()).unwrap();

        assert!(matches!(
            a.change_password("salah-salah".into(), "baru-sekali-123".into()),
            Err(CoreError::WrongPassword)
        ));
        assert!(matches!(
            a.change_password("rahasia123".into(), "pendek".into()),
            Err(CoreError::WeakPassword)
        ));
        a.change_password("rahasia123".into(), "baru-sekali-123".into())
            .unwrap();
        assert!(matches!(
            Vault::unlock(a_path.clone(), "rahasia123".into()),
            Err(CoreError::WrongPassword)
        ));
        assert_eq!(
            Vault::unlock(a_path.clone(), "baru-sekali-123".into())
                .unwrap()
                .hosts()
                .len(),
            1
        );

        // Perangkat B: salinan Drive (A) memakai password baru → KeyMismatch → adopt_remote
        let mut extra = sample();
        extra.label = "dari-b".into();
        b.upsert_host(extra).unwrap();
        assert!(matches!(
            b.merge_remote(a.encrypted_blob().unwrap()),
            Err(CoreError::KeyMismatch)
        ));
        assert!(matches!(
            b.adopt_remote(a.encrypted_blob().unwrap(), "rahasia123".into()),
            Err(CoreError::WrongPassword)
        ));
        let out = b
            .adopt_remote(a.encrypted_blob().unwrap(), "baru-sekali-123".into())
            .unwrap();
        assert!(out.remote_outdated, "host dari B belum ada di Drive");
        let b2 = Vault::unlock(b_path.clone(), "baru-sekali-123".into()).unwrap();
        assert_eq!(b2.hosts().len(), 2);
        // Setelah adopt, sync biasa jalan lagi
        assert!(
            a.merge_remote(b2.encrypted_blob().unwrap())
                .unwrap()
                .local_changed
        );
        for p in [a_path, b_path] {
            fs::remove_file(p).ok();
        }
    }

    #[test]
    fn rejects_dangerous_host() {
        let path = tmp_path("val");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let mut h = sample();
        h.hostname = "-oProxyCommand=calc.exe".into();
        assert!(matches!(v.upsert_host(h), Err(CoreError::Invalid { .. })));
        let mut h = sample();
        h.proxy = Some(crate::model::HostProxy {
            kind: crate::model::ProxyKind::Socks5,
            host: "proxy;calc".into(),
            port: 1080,
            username: None,
            password: None,
        });
        assert!(v.upsert_host(h).is_err());
        fs::remove_file(path).ok();
    }

    #[test]
    fn audit_survives_password_change() {
        let _g = crate::audit::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let path = tmp_path("audit");
        let dir =
            std::env::temp_dir().join(format!("goshell-vault-audit-{}", uuid::Uuid::new_v4()));
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        v.enable_audit(dir.to_string_lossy().into_owned(), 12)
            .unwrap();
        let k = v.generate_key("laptop".into()).unwrap();
        v.audit(
            "ssh.session.start".into(),
            "root@10.0.0.1:22".into(),
            "".into(),
            true,
        );
        v.change_password("rahasia123".into(), "baru-sekali-123".into())
            .unwrap();
        drop(v);

        let v = Vault::unlock(path.clone(), "baru-sekali-123".into()).unwrap();
        v.enable_audit(dir.to_string_lossy().into_owned(), 12)
            .unwrap();
        let r = v.audit_entries(0, i64::MAX).unwrap();
        assert!(r.verified, "{:?}", r.problems);
        let kinds: Vec<&str> = r.entries.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "vault.unlock",
                "key.generate",
                "ssh.session.start",
                "vault.password_changed",
                "vault.unlock"
            ]
        );
        assert_eq!(r.entries[1].detail, k.fingerprint);
        let csv = dir.join("audit.csv");
        assert_eq!(
            v.audit_export_csv(csv.to_string_lossy().into_owned(), 0, i64::MAX)
                .unwrap(),
            5
        );
        drop(v);
        fs::remove_file(path).ok();
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn deleted_records_drop_their_secrets() {
        let path = tmp_path("scrub");
        let v = Vault::create(path.clone(), "rahasia-panjang-1".into()).unwrap();
        let k = v.generate_key("k".into()).unwrap();
        let h = sample();
        let h = v.upsert_host(h).unwrap();
        v.delete_host(h.id.clone()).unwrap();
        v.delete_key(k.id.clone()).unwrap();
        drop(v);
        let v = Vault::unlock(path.clone(), "rahasia-panjang-1".into()).unwrap();
        let data = v.data.lock().unwrap();
        let th = data.hosts.iter().find(|x| x.id == h.id).unwrap();
        assert!(th.deleted && th.password.is_none());
        let tk = data.keys.iter().find(|x| x.id == k.id).unwrap();
        assert!(tk.deleted && tk.private_key.is_empty() && tk.passphrase.is_none());
        drop(data);
        let key = v.recording_key().unwrap();
        assert_eq!(key.len(), 32);
        assert_eq!(key, v.recording_key().unwrap());
        std::fs::remove_file(path).ok();
    }

    fn key_line(seed: u8) -> String {
        let kp = ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]);
        let l = ssh_key::PublicKey::from(kp.public).to_openssh().unwrap();
        l.split(' ').take(2).collect::<Vec<_>>().join(" ")
    }

    fn add(v: &Vault, host: &str, port: u16, seed: u8) {
        let l = key_line(seed);
        let fp = crate::ssh::key_fingerprint(l.clone()).unwrap();
        v.known_host_add(host, port, &l, "ssh-ed25519", &fp)
            .unwrap();
    }

    #[test]
    fn known_hosts_sinkron_dan_konflik() {
        let (pa, pb) = (tmp_path("kh-a"), tmp_path("kh-b"));
        let a = Vault::create(pa.clone(), "rahasia-panjang-1".into()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), "rahasia-panjang-1".into()).unwrap();
        assert_eq!(a.data.lock().unwrap().schema, 0);

        // Kunci yang sama dipercaya di dua perangkat → satu record setelah sync
        add(&a, "srv.test", 22, 1);
        add(&b, "SRV.test", 22, 1);
        // Tingkat fitur known_hosts, bukan VAULT_SCHEMA (fase A schema 4: 4 dibaca tapi tidak ditulis)
        assert_eq!(
            a.data.lock().unwrap().schema,
            crate::model::SCHEMA_KNOWN_HOSTS
        );
        a.merge_remote(b.encrypted_blob().unwrap()).unwrap();
        assert_eq!(a.known_hosts().len(), 1);
        assert!(matches!(
            a.known_host_check("srv.test", 22, &key_line(1)),
            KhVerdict::Trusted
        ));
        assert!(matches!(
            a.known_host_check("srv.test", 22, &key_line(2)),
            KhVerdict::Changed
        ));
        assert!(matches!(
            a.known_host_check("srv.test", 2222, &key_line(1)),
            KhVerdict::None
        ));

        // Kunci berbeda untuk host:port sama di perangkat lain → konflik, kedua kunci ditolak
        add(&b, "db.test", 5432, 3);
        add(&a, "db.test", 5432, 4);
        let out = a.merge_remote(b.encrypted_blob().unwrap()).unwrap();
        assert!(out.local_changed && out.remote_outdated);
        assert_eq!(a.known_host_conflicts(), vec!["db.test:5432".to_string()]);
        assert!(
            matches!(a.known_host_check("db.test", 5432, &key_line(3)), KhVerdict::Conflict(ref f) if f.len() == 2)
        );
        assert!(matches!(
            a.known_host_check("db.test", 5432, &key_line(4)),
            KhVerdict::Conflict(_)
        ));

        // Pengguna menghapus kunci yang salah → kunci lain dipercaya; penghapusan ikut tersinkron
        let wrong = a
            .known_hosts()
            .into_iter()
            .find(|k| k.host == "db.test" && k.key_line == key_line(4))
            .unwrap();
        a.delete_known_host(wrong.id).unwrap();
        assert!(a.known_host_conflicts().is_empty());
        assert!(matches!(
            a.known_host_check("db.test", 5432, &key_line(3)),
            KhVerdict::Trusted
        ));
        b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert!(matches!(
            b.known_host_check("db.test", 5432, &key_line(4)),
            KhVerdict::Changed
        ));

        // Ekspor (format OpenSSH) → impor ke vault kosong
        let dir = std::env::temp_dir().join(format!("goshell-kh-{}", uuid::Uuid::new_v4()));
        let f = dir.join("known_hosts").to_string_lossy().into_owned();
        assert_eq!(a.export_known_hosts_file(f.clone()).unwrap(), 2);
        let text = fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("[db.test]:5432 ssh-ed25519 ")
                && text.contains("\nsrv.test ssh-ed25519 "),
            "{text}"
        );
        fs::write(&f, format!("{text}|1|hash= ssh-ed25519 AAAA\n@cert-authority *.x ssh-ed25519 AAAA\n-oProxy ssh-ed25519 {}\n", key_line(5).split(' ').nth(1).unwrap())).unwrap();
        let pc = tmp_path("kh-c");
        let c = Vault::create(pc.clone(), "rahasia-panjang-1".into()).unwrap();
        assert_eq!(
            c.import_known_hosts_file(f.clone()).unwrap(),
            2,
            "baris hashed/@marker/host berbahaya dilewati"
        );
        assert_eq!(
            c.import_known_hosts_file(f.clone()).unwrap(),
            0,
            "impor ulang tidak menggandakan"
        );
        assert!(matches!(
            c.known_host_check("db.test", 5432, &key_line(3)),
            KhVerdict::Trusted
        ));

        drop((a, b, c));
        for p in [pa, pb, pc] {
            fs::remove_file(p).ok();
        }
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn vault_skema_lebih_baru_ditolak() {
        let (pa, pb) = (tmp_path("sch-a"), tmp_path("sch-b"));
        let a = Vault::create(pa.clone(), "rahasia-panjang-1".into()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), "rahasia-panjang-1".into()).unwrap();
        // Simulasikan vault dari versi GoShell yang lebih baru
        {
            let mut d = b.data.lock().unwrap();
            d.schema = VAULT_SCHEMA + 1;
            b.persist(&d).unwrap();
        }
        let lokal_sebelum = fs::read(&pa).unwrap();
        assert!(matches!(
            a.merge_remote(b.encrypted_blob().unwrap()),
            Err(CoreError::VaultTooNew { found, supported }) if found == VAULT_SCHEMA + 1 && supported == VAULT_SCHEMA
        ));
        assert_eq!(
            fs::read(&pa).unwrap(),
            lokal_sebelum,
            "berkas lokal tidak boleh berubah saat merge ditolak"
        );
        assert_eq!(
            a.data.lock().unwrap().schema,
            0,
            "memori lokal tidak boleh berubah saat merge ditolak"
        );
        drop(b);
        let remote_sebelum = fs::read(&pb).unwrap();
        assert!(matches!(
            Vault::unlock(pb.clone(), "rahasia-panjang-1".into()),
            Err(CoreError::VaultTooNew { .. })
        ));
        assert_eq!(
            fs::read(&pb).unwrap(),
            remote_sebelum,
            "unlock yang ditolak tidak boleh menulis berkas"
        );
        drop(a);
        fs::remove_file(pa).ok();
        fs::remove_file(pb).ok();
    }

    #[test]
    fn failed_adoption_keeps_original_key_and_file() {
        let pa = tmp_path("adopt-a");
        let pb = tmp_path("adopt-b");
        let old_password = "old-password-123";
        let new_password = "new-password-456";
        let a = Vault::create(pa.clone(), old_password.into()).unwrap();
        let b = Vault::create(pb.clone(), new_password.into()).unwrap();
        {
            let mut data = b.data.lock().unwrap();
            data.schema = VAULT_SCHEMA + 1;
            b.persist(&data).unwrap();
        }
        let original = fs::read(&pa).unwrap();
        let original_key = a.export_key();
        assert!(matches!(
            a.adopt_remote(b.encrypted_blob().unwrap(), new_password.into()),
            Err(CoreError::VaultTooNew { .. })
        ));
        assert_eq!(a.export_key(), original_key);
        assert_eq!(fs::read(&pa).unwrap(), original);
        assert!(Vault::unlock(pa.clone(), old_password.into()).is_ok());
        drop((a, b));
        for path in [pa, pb] {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn failed_persist_does_not_commit_a_host_in_memory() {
        let path = tmp_path("transaction");
        let vault = Vault::create(path.clone(), "a-good-password-123".into()).unwrap();
        let baseline = fs::read(&path).unwrap();
        // Replacing the destination with a directory produces a deterministic rename error.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(vault.upsert_host(sample()).is_err());
        assert!(vault.hosts().is_empty());
        assert!(
            tmp_leftovers(&path).is_empty(),
            "berkas sementara harus dihapus bila rename gagal"
        );
        fs::remove_dir(&path).unwrap();
        fs::write(&path, baseline).unwrap();
        drop(vault);
        let _ = fs::remove_file(path);
    }

    /// Berkas `<vault>.<uuid>.tmp` yang tertinggal di folder vault.
    fn tmp_leftovers(vault_path: &str) -> Vec<PathBuf> {
        let p = Path::new(vault_path);
        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
        fs::read_dir(p.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|f| {
                let n = f.file_name().unwrap().to_string_lossy();
                n.starts_with(&stem) && n.ends_with(".tmp")
            })
            .collect()
    }

    /// L1(a): `audit_key` yang datang dari perangkat lain ditulis ke disk (`local_changed`),
    /// sehingga kunci audit & `recording_key()` sama di semua perangkat dan tetap sama setelah dibuka ulang.
    #[test]
    fn audit_key_dari_remote_disimpan_dan_sama_antarperangkat() {
        let (pa, pb) = (tmp_path("ak-a"), tmp_path("ak-b"));
        let a = Vault::create(pa.clone(), "rahasia-panjang-1".into()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), "rahasia-panjang-1".into()).unwrap();
        assert!(b.data.lock().unwrap().audit_key.is_none());

        let key_a = a.recording_key().unwrap(); // membuat audit_key di A
        let out = b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert!(
            out.local_changed,
            "audit_key baru dari remote harus menandai local_changed"
        );
        assert_eq!(b.recording_key().unwrap(), key_a);
        drop(b);
        let b = Vault::unlock(pb.clone(), "rahasia-panjang-1".into()).unwrap();
        assert_eq!(
            b.recording_key().unwrap(),
            key_a,
            "audit_key harus sudah tertulis di berkas B"
        );

        // Sync ulang tanpa perubahan apa pun tidak lagi menandai local_changed
        assert!(
            !b.merge_remote(a.encrypted_blob().unwrap())
                .unwrap()
                .local_changed
        );
        drop((a, b));
        for p in [pa, pb] {
            fs::remove_file(p).ok();
        }
    }

    /// L1(b): `merge_data` bekerja pada salinan (`staged`); bila `persist` gagal, data di memori tidak berubah.
    #[test]
    fn merge_gagal_simpan_tidak_mengubah_memori() {
        let (pa, pb) = (tmp_path("stg-a"), tmp_path("stg-b"));
        let a = Vault::create(pa.clone(), "rahasia-panjang-1".into()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), "rahasia-panjang-1".into()).unwrap();
        let host = b.upsert_host(sample()).unwrap();
        let remote = b.encrypted_blob().unwrap();

        let baseline = fs::read(&pa).unwrap();
        fs::remove_file(&pa).unwrap();
        fs::create_dir(&pa).unwrap(); // rename ke folder → persist gagal
        assert!(a.merge_remote(remote.clone()).is_err());
        assert!(
            a.hosts().is_empty(),
            "host dari remote tidak boleh masuk memori bila gagal disimpan"
        );
        assert!(tmp_leftovers(&pa).is_empty());

        fs::remove_dir(&pa).unwrap();
        fs::write(&pa, baseline).unwrap();
        assert!(a.merge_remote(remote).unwrap().local_changed);
        assert_eq!(a.hosts(), vec![host]);
        drop((a, b));
        for p in [pa, pb] {
            fs::remove_file(p).ok();
        }
    }

    /// L1(c): penyimpanan atomik lewat berkas sementara unik; tidak ada sisa `.tmp`;
    /// di Unix berkas vault & cadangannya 0600 dan foldernya 0700.
    #[test]
    fn simpan_atomik_tanpa_sisa_dan_izin_ketat() {
        let dir = std::env::temp_dir().join(format!("goshell-perm-{}", uuid::Uuid::new_v4()));
        let path = dir.join("vault.goshell").to_string_lossy().into_owned();
        let v = Vault::create(path.clone(), "rahasia-panjang-1".into()).unwrap();
        for i in 0..5 {
            let mut h = sample();
            h.label = format!("h{i}");
            v.upsert_host(h).unwrap();
        }
        assert_eq!(v.hosts().len(), 5);
        assert!(
            tmp_leftovers(&path).is_empty(),
            "{:?}",
            tmp_leftovers(&path)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(Path::new(&path)), 0o600);
            assert_eq!(mode(&dir), 0o700);
            let bak = dir.join("vault.goshell.bak1");
            assert!(bak.exists(), "cadangan dibuat saat menimpa vault");
            assert_eq!(mode(&bak), 0o600);
        }
        drop(v);
        fs::remove_dir_all(dir).ok();
    }

    // ------------------------------------------------------------------ catatan host (schema 5)

    fn catatan(host_id: &str, text: &str) -> HostNote {
        HostNote {
            id: String::new(),
            host_id: host_id.into(),
            text: text.into(),
            pinned: false,
            created_at: 0,
            updated_at: 0,
            deleted: false,
        }
    }

    #[test]
    fn catatan_host_tambah_ubah_sematkan_hapus() {
        let p = tmp_path("catatan");
        let v = Vault::create(p.clone(), "rahasia-panjang-1".into()).unwrap();
        let (h, lain) = (
            v.upsert_host(sample()).unwrap(),
            v.upsert_host(sample()).unwrap(),
        );
        assert_eq!(schema_berkas(&v), 0, "tanpa catatan schema tidak naik");
        assert!(
            v.save_host_note(catatan(&h.id, "  \n ")).is_err(),
            "kosong ditolak"
        );
        assert!(
            v.save_host_note(catatan("tidak-ada", "x")).is_err(),
            "host harus ada"
        );
        assert!(
            v.save_host_note(catatan(&h.id, &"a".repeat(MAX_NOTE_CHARS + 1)))
                .is_err(),
            "terlalu panjang"
        );
        assert_eq!(schema_berkas(&v), 0, "penolakan tidak menulis apa pun");

        let mut satu = v
            .save_host_note(catatan(&h.id, " restart lewat pm2 \n"))
            .unwrap();
        assert_eq!(
            (satu.text.as_str(), satu.created_at > 0),
            ("restart lewat pm2", true)
        );
        assert_eq!(schema_berkas(&v), 5);
        std::thread::sleep(std::time::Duration::from_millis(3));
        let dua = v.save_host_note(catatan(&h.id, "nginx di /srv")).unwrap();
        v.save_host_note(catatan(&lain.id, "host lain")).unwrap();
        let ids = |v: &Vault| {
            v.host_notes(h.id.clone())
                .into_iter()
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&v),
            [dua.id.clone(), satu.id.clone()],
            "terbaru di atas, hanya milik host ini"
        );
        satu.pinned = true;
        satu.text = "restart lewat pm2 saja".into();
        let ubah = v.save_host_note(satu.clone()).unwrap();
        assert_eq!(ubah.created_at, satu.created_at, "tanggal dibuat tetap");
        assert_eq!(
            ids(&v),
            [satu.id.clone(), dua.id.clone()],
            "yang disematkan di atas"
        );
        assert_eq!(
            v.host_note_counts(),
            [(h.id.clone(), 2), (lain.id.clone(), 1)].into()
        );

        v.delete_host_note(dua.id.clone()).unwrap();
        assert!(v.delete_host_note(dua.id.clone()).is_err());
        assert!(
            v.data
                .lock()
                .unwrap()
                .host_notes
                .iter()
                .any(|n| n.id == dua.id && n.deleted && n.text.is_empty()),
            "isi tombstone dibersihkan"
        );
        v.delete_host(h.id.clone()).unwrap();
        assert_eq!(
            v.host_note_counts(),
            [(lain.id.clone(), 1)].into(),
            "catatan ikut terhapus bersama host"
        );
        drop(v);
        let v = Vault::unlock(p.clone(), "rahasia-panjang-1".into()).unwrap();
        assert_eq!(v.host_notes(lain.id)[0].text, "host lain");
        fs::remove_file(p).ok();
    }

    /// Dua perangkat menulis catatan untuk host yang sama secara terpisah: keduanya bertahan setelah sinkron.
    #[test]
    fn catatan_host_dari_dua_perangkat_digabung() {
        let (pa, pb) = (tmp_path("catatan-a"), tmp_path("catatan-b"));
        let pw = "rahasia-panjang-1";
        let a = Vault::create(pa.clone(), pw.into()).unwrap();
        let h = a.upsert_host(sample()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), pw.into()).unwrap();
        a.save_host_note(catatan(&h.id, "dari A")).unwrap();
        let nb = b.save_host_note(catatan(&h.id, "dari B")).unwrap();
        a.merge_remote(b.encrypted_blob().unwrap()).unwrap();
        b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert_eq!(a.host_notes(h.id.clone()).len(), 2);
        assert_eq!(a.host_notes(h.id.clone()), b.host_notes(h.id.clone()));
        let o = a.merge_remote(b.encrypted_blob().unwrap()).unwrap();
        assert!(!o.local_changed && !o.remote_outdated, "sudah sama: {o:?}");
        std::thread::sleep(std::time::Duration::from_millis(3));
        a.delete_host_note(nb.id).unwrap();
        b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert_eq!(
            b.host_notes(h.id)[0].text,
            "dari A",
            "penghapusan ikut tersinkron"
        );
        fs::remove_file(pa).ok();
        fs::remove_file(pb).ok();
    }

    /// Host dihapus di perangkat lain (atau oleh team) selagi catatannya ditulis di sini: catatan ikut hilang di semua
    /// perangkat, dan sinkron berhenti sesudahnya.
    #[test]
    fn catatan_host_ikut_hilang_saat_host_dihapus_dari_tempat_lain() {
        let (pa, pb) = (tmp_path("catatan-hilang-a"), tmp_path("catatan-hilang-b"));
        let pw = "rahasia-panjang-1";
        let a = Vault::create(pa.clone(), pw.into()).unwrap();
        let (h, lain) = (
            a.upsert_host(sample()).unwrap(),
            a.upsert_host(sample()).unwrap(),
        );
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), pw.into()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        a.delete_host(h.id.clone()).unwrap();
        b.save_host_note(catatan(&h.id, "rahasia server")).unwrap();
        b.save_host_note(catatan(&lain.id, "tetap")).unwrap();
        b.save_host_note(catatan(&h.id, "jam terlalu cepat"))
            .unwrap();
        b.mutate(|d| {
            d.host_notes[2].updated_at = now_ms() + 3_600_000;
            Ok(())
        })
        .unwrap();
        let kirim = b.encrypted_blob().unwrap();
        let o = a.merge_remote(kirim).unwrap();
        assert!(
            o.local_changed && o.remote_outdated,
            "penghapusan catatan harus diunggah: {o:?}"
        );
        let o = b.merge_remote(a.encrypted_blob().unwrap()).unwrap();
        assert!(o.local_changed, "{o:?}");
        for v in [&a, &b] {
            assert_eq!(v.host_note_counts(), [(lain.id.clone(), 1)].into());
            assert!(v.read_data(|d| {
                d.host_notes
                    .iter()
                    .filter(|n| n.host_id == h.id)
                    .all(|n| n.deleted && n.text.is_empty())
            }));
        }
        for (x, y) in [(&a, &b), (&b, &a), (&a, &b)] {
            let o = x.merge_remote(y.encrypted_blob().unwrap()).unwrap();
            assert!(
                !o.local_changed && !o.remote_outdated,
                "harus tenang: {o:?}"
            );
        }

        // Jalur team: host ditandai terhapus langsung di data (merge_team_items, purge_team_local, team_dissolve)
        a.mutate(|d| {
            d.hosts
                .iter_mut()
                .find(|x| x.id == lain.id)
                .unwrap()
                .touch(true);
            Ok(())
        })
        .unwrap();
        assert!(a.host_note_counts().is_empty());

        // Host yang tidak dikenal bukan host yang terhapus
        a.mutate(|d| {
            d.host_notes.push(HostNote {
                id: "n-x".into(),
                ..catatan("belum-ada", "x")
            });
            Ok(())
        })
        .unwrap();
        assert_eq!(a.host_note_counts().len(), 1);
        fs::remove_file(pa).ok();
        fs::remove_file(pb).ok();
    }

    // ------------------------------------------------------------------ schema 4 fase B (doc `VAULT_SCHEMA`)

    /// Batas tulis operasi yang TIDAK menyentuh field schema 4 (`db_meta_*`, field Team sinkron dua arah): tetap 3.
    /// Hanya titik tulis fase B (`set_db_meta`, lihat `SCHEMA_DB_META` / `SCHEMA_TEAM_SYNC`) yang menulis 4.
    const FASE_A_TULIS_MAKS: u32 = 3;

    /// Fixture kompatibilitas `a` (semua field vault, termasuk Team, `db_meta_*`, `pending_removals`, dst.).
    fn data_kaya() -> VaultData {
        serde_json::from_str(include_str!("../tests/fixtures/vault_kompat/sumber/a.json")).unwrap()
    }

    /// `schema` yang benar-benar tertulis di BERKAS (didekripsi mentah dengan kunci vault, bukan dari memori).
    fn schema_berkas(v: &Vault) -> u32 {
        let sec = v.secrets.lock().unwrap();
        let plain = crypto::open(&sec.key, &fs::read(&v.path).unwrap()).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        raw["schema"].as_u64().unwrap_or(0) as u32
    }

    #[test]
    fn fase_b_tingkat_fitur() {
        assert_eq!(VAULT_SCHEMA, 5, "core membaca schema 5");
        assert_eq!(
            crate::model::SCHEMA_HOST_NOTES,
            5,
            "save_host_note menulis 5"
        );
        assert_eq!(
            crate::model::SCHEMA_DB_META,
            4,
            "fase B: db_meta_* menulis 4"
        );
        assert_eq!(
            crate::model::SCHEMA_TEAM_SYNC,
            4,
            "fase B: field Team sinkron menulis 4"
        );
        assert!(
            crate::model::SCHEMA_KNOWN_HOSTS <= FASE_A_TULIS_MAKS,
            "push_known_host tidak boleh menulis 4 di fase A"
        );
        assert!(
            crate::model::SCHEMA_TEAM <= FASE_A_TULIS_MAKS,
            "ensure_identity tidak boleh menulis 4 di fase A"
        );
    }

    /// Vault schema 4 (ditulis core fase B) bisa dibuka & digabung, datanya utuh, dan schema 4 dipertahankan —
    /// termasuk setelah operasi tulis lokal (schema tidak pernah diturunkan).
    #[test]
    fn fase_a_vault_schema_4_dibuka_digabung_dan_dipertahankan() {
        let (pa, pb) = (tmp_path("s4-a"), tmp_path("s4-b"));
        let pw = "rahasia-panjang-1";
        let a = Vault::create(pa.clone(), pw.into()).unwrap();
        let ha = a.upsert_host(sample()).unwrap();
        fs::copy(&pa, &pb).unwrap();
        let b = Vault::unlock(pb.clone(), pw.into()).unwrap();
        let mut remote = data_kaya();
        remote.schema = 4;
        {
            let mut d = b.data.lock().unwrap();
            let h = d.hosts[0].clone();
            remote.hosts.push(h);
            b.persist(&remote).unwrap();
            *d = remote.clone();
        }
        let blob = b.encrypted_blob().unwrap();
        drop(b);

        // unlock langsung vault schema 4: data utuh
        let b = Vault::unlock(pb.clone(), pw.into()).unwrap();
        assert_eq!(b.data.lock().unwrap().schema, 4);
        assert_eq!(b.db_meta(), remote.db_meta_json);
        assert_eq!(b.data.lock().unwrap().teams, remote.teams);
        assert_eq!(
            b.hosts().len(),
            remote.hosts.iter().filter(|h| !h.deleted).count()
        );
        // tulis lokal di vault schema 4 → tetap 4 (max), tidak diturunkan ke tingkat fitur
        b.upsert_host(sample()).unwrap();
        b.set_db_meta("{\"x\":1}".into()).unwrap();
        assert_eq!(schema_berkas(&b), 4);
        drop(b);

        // merge_remote vault schema 4 ke vault lokal schema 0
        let o = a.merge_remote(blob).unwrap();
        assert!(o.local_changed && !o.remote_outdated, "{o:?}");
        assert_eq!(schema_berkas(&a), 4, "merge: schema = max(lokal, remote)");
        assert_eq!(a.db_meta(), remote.db_meta_json);
        assert_eq!(a.data.lock().unwrap().teams, remote.teams);
        assert_eq!(a.data.lock().unwrap().team_identity, remote.team_identity);
        assert!(a.hosts().iter().any(|h| h.id == ha.id));
        for h in remote.hosts.iter().filter(|h| !h.deleted) {
            assert!(
                a.hosts().iter().any(|x| x.id == h.id),
                "host {} hilang setelah merge",
                h.id
            );
        }
        // operasi tulis berikutnya tetap mempertahankan 4
        a.known_host_add(
            "s4.test",
            22,
            &key_line(9),
            "ssh-ed25519",
            &crate::ssh::key_fingerprint(key_line(9)).unwrap(),
        )
        .unwrap();
        assert_eq!(schema_berkas(&a), 4);
        drop(a);
        assert_eq!(
            Vault::unlock(pa.clone(), pw.into())
                .unwrap()
                .data
                .lock()
                .unwrap()
                .schema,
            4
        );
        fs::remove_file(pa).ok();
        fs::remove_file(pb).ok();
    }

    /// Fase B: vault baru maupun vault schema 0–3 (kosong atau berisi semua field) setelah operasi tulis umum tetap
    /// bertuliskan `schema` ≤ 3 di berkas, schema tidak pernah turun, dan baru `set_db_meta` (titik tulis fase B)
    /// menaikkannya ke 4. Operasi Team dijaga tes `fase_b_*` di team.rs.
    #[test]
    fn fase_b_hanya_titik_tulis_field_4_menulis_schema_4() {
        use crate::model::{SCHEMA_DB_META, SCHEMA_KNOWN_HOSTS};
        let pw = "rahasia-panjang-1";
        let fx = data_kaya();
        // None = vault baru dari `create`; Some((schema, kaya)) = vault yang sudah ada
        let mut awal: Vec<Option<(u32, bool)>> = vec![None];
        for s in 0..=FASE_A_TULIS_MAKS {
            awal.push(Some((s, false)));
            awal.push(Some((s, true)));
        }
        for kasus in awal {
            let path = tmp_path("fase-a");
            let v0 = Vault::create(path.clone(), pw.into()).unwrap();
            let mulai = match kasus {
                None => 0,
                Some((s, kaya)) => {
                    let mut d = if kaya {
                        fx.clone()
                    } else {
                        VaultData::default()
                    };
                    d.schema = s;
                    v0.persist(&d).unwrap();
                    s
                }
            };
            drop(v0);
            let v = Vault::unlock(path.clone(), pw.into()).unwrap();
            let mut tertinggi = mulai;
            let mut cek = |v: &Vault, op: &str| {
                let s = schema_berkas(v);
                assert!(
                    s <= FASE_A_TULIS_MAKS,
                    "{kasus:?} / {op}: schema berkas {s} > {FASE_A_TULIS_MAKS}"
                );
                assert!(
                    s >= tertinggi,
                    "{kasus:?} / {op}: schema turun {tertinggi} → {s}"
                );
                assert_eq!(
                    s,
                    v.data.lock().unwrap().schema,
                    "{kasus:?} / {op}: memori ≠ berkas"
                );
                tertinggi = s;
            };

            let h = v.upsert_host(sample()).unwrap();
            cek(&v, "upsert_host");
            let mut hk = h.clone();
            hk.label = "ubah".into();
            v.upsert_host(hk).unwrap();
            cek(&v, "upsert_host (ubah)");
            let mut s = fx.snippets[0].clone();
            s.id = String::new();
            let s = v.upsert_snippet(s).unwrap();
            cek(&v, "upsert_snippet");
            let mut f = fx.forwards[0].clone();
            f.id = String::new();
            v.upsert_forward(f).unwrap();
            cek(&v, "upsert_forward");
            let mut db = fx.databases[0].clone();
            db.id = String::new();
            v.upsert_database(db).unwrap();
            cek(&v, "upsert_database");
            let k = v.generate_key("fase-a".into()).unwrap();
            cek(&v, "generate_key");
            v.rename_key(k.id.clone(), "fase-a-2".into()).unwrap();
            cek(&v, "rename_key");
            let log = v
                .start_log("h".into(), "prod".into(), "root@x".into())
                .unwrap();
            v.finish_log(log, Some(0)).unwrap();
            cek(&v, "start/finish_log");
            v.set_api_store(fx.api_store_json.clone().unwrap()).unwrap();
            cek(&v, "set_api_store");
            v.set_account_email(Some("fase-a@example.test".into()))
                .unwrap();
            cek(&v, "set_account_email");
            v.recording_key().unwrap();
            cek(&v, "recording_key (audit_key)");

            // known host: satu-satunya titik tulis di vault.rs yang menaikkan schema
            v.known_host_add(
                "fase-a.test",
                22,
                &key_line(1),
                "ssh-ed25519",
                &crate::ssh::key_fingerprint(key_line(1)).unwrap(),
            )
            .unwrap();
            cek(&v, "known_host_add");
            assert_eq!(
                schema_berkas(&v),
                mulai.max(SCHEMA_KNOWN_HOSTS),
                "{kasus:?}: tingkat fitur known_hosts"
            );
            let kh =
                std::env::temp_dir().join(format!("goshell-fase-a-kh-{}", uuid::Uuid::new_v4()));
            fs::write(&kh, format!("impor.test {}\n", key_line(2))).unwrap();
            assert_eq!(
                v.import_known_hosts_file(kh.to_string_lossy().into_owned())
                    .unwrap(),
                1
            );
            cek(&v, "import_known_hosts_file");
            let id = v
                .known_hosts()
                .into_iter()
                .find(|x| x.host == "impor.test")
                .unwrap()
                .id;
            v.delete_known_host(id).unwrap();
            cek(&v, "delete_known_host");

            // merge dengan remote schema ≤ 3 (vault ini sendiri, sebelum beberapa perubahan)
            let remote = v.encrypted_blob().unwrap();
            v.delete_snippet(s.id).unwrap();
            cek(&v, "delete_snippet");
            v.merge_remote(remote).unwrap();
            cek(&v, "merge_remote (schema ≤ 3)");
            v.delete_key(k.id).unwrap();
            cek(&v, "delete_key");
            v.delete_host(h.id).unwrap();
            cek(&v, "delete_host");
            v.clear_logs().unwrap();
            cek(&v, "clear_logs");
            v.change_password(pw.into(), "rahasia-panjang-2".into())
                .unwrap();
            cek(&v, "change_password");
            // Titik tulis fase B: metadata database → schema 4 di berkas
            v.set_db_meta(fx.db_meta_json.clone().unwrap()).unwrap();
            assert_eq!(schema_berkas(&v), SCHEMA_DB_META, "{kasus:?}: set_db_meta");
            drop(v);

            let ulang = Vault::unlock(path.clone(), "rahasia-panjang-2".into()).unwrap();
            assert_eq!(
                ulang.data.lock().unwrap().schema,
                SCHEMA_DB_META.max(SCHEMA_KNOWN_HOSTS),
                "{kasus:?}: schema akhir"
            );
            drop(ulang);
            fs::remove_file(&path).ok();
            fs::remove_file(&kh).ok();
        }
    }

    /// Setelah `lock()`, tugas latar yang masih memegang vault ini tidak boleh menulis apa pun lagi.
    #[test]
    fn vault_yang_dikunci_tidak_menulis_lagi() {
        let path = tmp_path("kunci");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let h = v.upsert_host(sample()).unwrap();
        let isi = fs::read(&path).unwrap();
        v.lock();
        let batal =
            |r: Result<(), CoreError>| assert!(matches!(r, Err(CoreError::Cancelled)), "{r:?}");
        batal(v.upsert_host(sample()).map(drop));
        batal(v.delete_host(h.id));
        batal(v.mutate(|d| {
            d.logs.clear();
            Ok(())
        }));
        batal(v.change_password("rahasia123".into(), "rahasia456".into()));
        batal(
            v.merge_remote(v.encrypted_blob().unwrap())
                .map(drop)
                .and_then(|_| {
                    v.mutate(|d| {
                        d.schema += 1;
                        Ok(())
                    })
                }),
        );
        assert_eq!(fs::read(&path).unwrap(), isi);
        v.lock(); // dua kali tidak apa-apa
        fs::remove_file(&path).ok();
    }

    /// Perubahan yang tidak mengubah apa pun tidak menulis ulang berkas: waktu berkas dipakai sebagai patokan umur.
    #[test]
    fn mutate_tanpa_perubahan_tidak_menulis() {
        let path = tmp_path("sama");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let isi = fs::read(&path).unwrap();
        v.mutate(|_| Ok(())).unwrap();
        assert_eq!(fs::read(&path).unwrap(), isi);
        v.mutate(|d| {
            d.schema += 1;
            Ok(())
        })
        .unwrap();
        assert_ne!(fs::read(&path).unwrap(), isi);
        fs::remove_file(&path).ok();
    }

    /// Hitungan "share hilang" setelah aplikasi dibuka lagi memakai umur berkas vault.
    #[test]
    fn hitungan_share_hilang_setelah_aplikasi_dibuka_lagi() {
        let asal = tmp_path("hilang");
        drop(Vault::create(asal.clone(), "rahasia123".into()).unwrap());
        // Setiap "aplikasi dibuka lagi" memakai salinan berkas: hitungan di memori melekat pada path-nya
        let buka = |umur: u64| {
            let path = tmp_path("hilang-lagi");
            fs::copy(&asal, &path).unwrap();
            let at = std::time::SystemTime::now() - Duration::from_secs(umur);
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
            let v = Vault::unlock(path.clone(), "rahasia123".into()).unwrap();
            fs::remove_file(path).ok();
            v
        };
        let v = buka(60);
        assert!(
            !v.missing_share_due("t1", 1),
            "vault baru saja ditulis: belum waktunya"
        );
        assert!(!v.missing_share_due("t1", 1));
        assert!(
            v.missing_share_due("t2", 0),
            "hitungan pertama tidak perlu menunggu"
        );
        assert!(
            !v.missing_share_due("t2", 1),
            "hitungan berikutnya menunggu jeda"
        );
        let v = buka(3600);
        assert!(
            v.missing_share_due("t1", 2),
            "aplikasi lama tidak dibuka: hitungan tidak boleh macet"
        );
        assert!(!v.missing_share_due("t1", 3));
        fs::remove_file(&asal).ok();
    }

    #[test]
    fn host_database_yang_pasti_gagal_ditolak() {
        let path = tmp_path("db-host");
        let v = Vault::create(path.clone(), "rahasia123".into()).unwrap();
        let conn = |engine: &str, host: &str, team: Option<&str>| -> DbConnection {
            serde_json::from_value(serde_json::json!({
                "id": "", "label": "X", "engine": engine, "host": host, "port": 1433, "username": "sa", "password": null,
                "database": "", "file_path": "", "tls": false, "ssh_host_id": null, "color": "#000000", "team_id": team,
                "updated_at": 0, "deleted": false
            }))
            .unwrap()
        };
        let e = v
            .upsert_database(conn("sqlserver", "SRV\\SQLEXPRESS", None))
            .unwrap_err()
            .to_string();
        assert!(e.contains("port"), "{e}");
        v.upsert_database(conn("sqlserver", "10.0.0.5", None))
            .unwrap();
        // Item team divalidasi seperti di sisi penerima; item pribadi tidak dibatasi
        v.upsert_database(conn("postgres", "/var/run/postgresql", None))
            .unwrap();
        assert!(
            v.upsert_database(conn("postgres", "db server", Some("t1")))
                .is_err()
        );
        v.upsert_database(conn(
            "mongodb",
            "mongodb+srv://app:p%40ss@klaster.contoh.net/app?w=majority",
            Some("t1"),
        ))
        .unwrap();
        fs::remove_file(&path).ok();
    }
}

#[cfg(test)]
mod multi_adopt_tests {
    use super::*;
    #[test]
    fn adoption_of_sibling_snapshots_is_atomic_and_merges_both_keys() {
        let root =
            std::env::temp_dir().join(format!("goshell-multi-adopt-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let old = "old-dummy-password".to_string();
        let new = "new-dummy-password".to_string();
        let a =
            Vault::create(root.join("a.goshell").to_string_lossy().into(), old.clone()).unwrap();
        let blob = a.encrypted_blob().unwrap();
        std::fs::write(root.join("b.goshell"), &blob).unwrap();
        std::fs::write(root.join("c.goshell"), &blob).unwrap();
        let b =
            Vault::unlock(root.join("b.goshell").to_string_lossy().into(), old.clone()).unwrap();
        let c =
            Vault::unlock(root.join("c.goshell").to_string_lossy().into(), old.clone()).unwrap();
        for (v, label) in [(&a, "a"), (&b, "b"), (&c, "c")] {
            v.upsert_snippet(Snippet {
                id: String::new(),
                label: label.into(),
                command: label.into(),
                team_id: None,
                proposed_team_id: None,
                origin: None,
                strip_secrets: false,
                updated_at: 0,
                deleted: false,
            })
            .unwrap();
        }
        b.change_password(old.clone(), new.clone()).unwrap();
        let snapshots = vec![b.encrypted_blob().unwrap(), c.encrypted_blob().unwrap()];
        let before = a.encrypted_blob().unwrap();
        let key = a.export_key();
        assert!(
            a.adopt_remote_many(snapshots.clone(), "wrong-password".into())
                .is_err()
        );
        assert_eq!(a.export_key(), key);
        assert_eq!(a.encrypted_blob().unwrap(), before);
        a.adopt_remote_many(snapshots, new.clone()).unwrap();
        let labels: std::collections::BTreeSet<_> =
            a.snippets().iter().map(|s| s.label.clone()).collect();
        assert_eq!(
            labels,
            ["a".to_string(), "b".into(), "c".into()]
                .into_iter()
                .collect()
        );
        c.upsert_snippet(Snippet {
            id: String::new(),
            label: "late-old-device".into(),
            command: "dummy".into(),
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        })
        .unwrap();
        let branches = vec![b.encrypted_blob().unwrap(), c.encrypted_blob().unwrap()];
        let before = a.encrypted_blob().unwrap();
        assert!(a.adopt_remote_many(branches.clone(), new.clone()).is_err());
        assert_eq!(a.encrypted_blob().unwrap(), before);
        a.adopt_remote_many_with_previous(branches, new.clone(), Some(old))
            .unwrap();
        assert!(a.snippets().iter().any(|s| s.label == "late-old-device"));
        drop(a);
        assert_eq!(
            Vault::unlock(root.join("a.goshell").to_string_lossy().into(), new)
                .unwrap()
                .snippets()
                .len(),
            4
        );
        drop(b);
        drop(c);
        std::fs::remove_dir_all(root).unwrap();
    }
}
