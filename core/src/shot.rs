//! Berkas skrinsut terenkripsi `.gsshot` (docs/RENCANA-SKRINSUT.md §3.3 di branch `windows`) — format sama di
//! Windows (C# `ShotFile.cs`), Android, Linux, dan macOS:
//!
//! ```text
//! header : "GSSH" | ver:1 | fileId:16                                  (21 byte)
//! blok i : len:u32 LE | nonce:12 | ciphertext | tag:16                 (AES-256-GCM, AAD = header | i)
//!          blok 0 = JSON ShotMeta, blok 1 = PNG
//! ```
//!
//! Kunci per berkas = HMAC-SHA256(`recording_key` vault, `"GoShell gsshot file" | fileId`), jadi skrinsut hanya
//! terbuka dengan vault yang sama dan tidak ada kunci baru di vault. `len` = 12 + panjang ciphertext + 16.
//! Metadata di blok terpisah agar galeri bisa membaca daftar tanpa mendekripsi gambar.
//!
//! Tambahan API saja (fungsi & record baru); tidak mengubah format vault.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::CoreError;
use crate::vault::Vault;

const MAGIC: &[u8; 4] = b"GSSH";
const VERSION: u8 = 1;
const HEADER_LEN: usize = 4 + 1 + 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MAX_META_BYTES: usize = 4 * 1024 * 1024;
const MAX_PNG_BYTES: usize = 256 * 1024 * 1024;
const KEY_LABEL: &[u8] = b"GoShell gsshot file";

fn one() -> u32 {
    1
}

/// Metadata satu skrinsut (blok 0). Nama properti JSON sama dengan `ShotMeta` di GoShell Windows; field `None`
/// tidak ditulis. `time` = ISO-8601 dengan offset (mis. `2026-12-14T10:15:00.123+08:00`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ShotMeta {
    #[serde(default = "one")]
    pub v: u32,
    #[serde(rename = "waktu", default)]
    pub time: String,
    /// Menu saat diambil, mis. "Terminal", "SFTP", "Database".
    #[serde(default)]
    pub menu: String,
    /// "tampilan" | "jendela" | "terminal".
    #[serde(rename = "sumber", default)]
    pub source: String,
    /// Label server (bukan host/IP), bila ada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(rename = "catatan", default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(rename = "lebar", default)]
    pub width: u32,
    #[serde(rename = "tinggi", default)]
    pub height: u32,
    /// Teks layar terminal yang terlihat (sudah disaring), hanya untuk sumber "terminal".
    #[serde(rename = "teks", default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Id skrinsut asal bila ini salinan hasil suntingan (samarkan/potong).
    #[serde(rename = "asal", default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Ada area yang sudah disamarkan (ditutup warna padat).
    #[serde(rename = "disamarkan", default)]
    pub redacted: bool,
    /// Label agen bila diambil oleh Agen AI (Windows).
    #[serde(rename = "agen", default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

/// Metadata + PNG hasil dekripsi.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ShotData {
    pub meta: ShotMeta,
    pub png: Vec<u8>,
}

fn corrupt(msg: &str) -> CoreError {
    CoreError::Corrupt { msg: msg.into() }
}

fn file_key(master: &[u8], file_id: &[u8]) -> Result<Zeroizing<[u8; 32]>, CoreError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(master).map_err(|_| corrupt("kunci skrinsut tidak valid"))?;
    mac.update(KEY_LABEL);
    mac.update(file_id);
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&mac.finalize().into_bytes());
    Ok(out)
}

fn aead_key(key: &[u8; 32]) -> Result<LessSafeKey, CoreError> {
    Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| corrupt("kunci AES tidak valid"))?))
}

fn aad(header: &[u8], index: u8) -> Vec<u8> {
    let mut a = Vec::with_capacity(header.len() + 1);
    a.extend_from_slice(header);
    a.push(index);
    a
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS RNG tidak tersedia");
    b
}

fn write_block(out: &mut Vec<u8>, key: &LessSafeKey, header: &[u8], index: u8, plain: &[u8]) -> Result<(), CoreError> {
    let nonce = random::<NONCE_LEN>();
    let mut buf = plain.to_vec();
    let tag = key
        .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad(header, index)), &mut buf)
        .map_err(|_| corrupt("enkripsi skrinsut gagal"))?;
    let len = u32::try_from(NONCE_LEN + buf.len() + TAG_LEN).map_err(|_| CoreError::Invalid { msg: "skrinsut terlalu besar".into() })?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&buf);
    out.extend_from_slice(tag.as_ref());
    Ok(())
}

/// Enkripsi metadata + PNG menjadi isi berkas `.gsshot` dengan kunci induk 32 byte (`recording_key`).
pub(crate) fn encrypt(master: &[u8], meta: &ShotMeta, png: &[u8]) -> Result<Vec<u8>, CoreError> {
    if master.len() != 32 {
        return Err(CoreError::Invalid { msg: "vault terkunci — skrinsut tidak bisa dienkripsi".into() });
    }
    if png.len() > MAX_PNG_BYTES {
        return Err(CoreError::Invalid { msg: "gambar skrinsut terlalu besar".into() });
    }
    let file_id = random::<16>();
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&file_id);
    let key = aead_key(&*file_key(master, &file_id)?)?;
    let json = serde_json::to_vec(meta).map_err(|e| CoreError::Invalid { msg: e.to_string() })?;
    let mut out = Vec::with_capacity(HEADER_LEN + 2 * (4 + NONCE_LEN + TAG_LEN) + json.len() + png.len());
    out.extend_from_slice(&header);
    write_block(&mut out, &key, &header, 0, &json)?;
    write_block(&mut out, &key, &header, 1, png)?;
    Ok(out)
}

fn read_header(r: &mut impl Read, master: &[u8]) -> Result<([u8; HEADER_LEN], LessSafeKey), CoreError> {
    let mut header = [0u8; HEADER_LEN];
    r.read_exact(&mut header).map_err(|_| corrupt("bukan berkas skrinsut GoShell"))?;
    if &header[..4] != MAGIC {
        return Err(corrupt("bukan berkas skrinsut GoShell"));
    }
    if header[4] != VERSION {
        return Err(corrupt(&format!("versi skrinsut {} belum didukung — perbarui GoShell", header[4])));
    }
    let key = aead_key(&*file_key(master, &header[5..])?)?;
    Ok((header, key))
}

fn read_block(r: &mut impl Read, key: &LessSafeKey, header: &[u8], index: u8, max: usize) -> Result<Vec<u8>, CoreError> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).map_err(|_| corrupt("berkas skrinsut rusak"))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len < NONCE_LEN + TAG_LEN || len > max + NONCE_LEN + TAG_LEN {
        return Err(corrupt("berkas skrinsut rusak"));
    }
    let mut block = vec![0u8; len];
    r.read_exact(&mut block).map_err(|_| corrupt("berkas skrinsut rusak"))?;
    let nonce: [u8; NONCE_LEN] = block[..NONCE_LEN].try_into().expect("panjang nonce");
    let body = &mut block[NONCE_LEN..];
    let plain_len = key
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad(header, index)), body)
        .map_err(|_| corrupt("skrinsut tidak bisa dibuka — rusak atau dibuat dengan vault lain"))?
        .len();
    Ok(body[..plain_len].to_vec())
}

fn parse_meta(bytes: &[u8]) -> Result<ShotMeta, CoreError> {
    serde_json::from_slice(bytes).map_err(|e| corrupt(&format!("metadata skrinsut tidak valid: {e}")))
}

/// Dekripsi metadata saja (cepat, untuk daftar galeri): PNG tidak dibaca.
pub(crate) fn decrypt_meta(r: &mut impl Read, master: &[u8]) -> Result<ShotMeta, CoreError> {
    let (header, key) = read_header(r, master)?;
    parse_meta(&read_block(r, &key, &header, 0, MAX_META_BYTES)?)
}

/// Dekripsi metadata + PNG.
pub(crate) fn decrypt_all(r: &mut impl Read, master: &[u8]) -> Result<ShotData, CoreError> {
    let (header, key) = read_header(r, master)?;
    let meta = parse_meta(&read_block(r, &key, &header, 0, MAX_META_BYTES)?)?;
    let png = read_block(r, &key, &header, 1, MAX_PNG_BYTES)?;
    Ok(ShotData { meta, png })
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    crate::audit::write_private_atomic(path, bytes)
}

/// Skrinsut terenkripsi (docs/RENCANA-SKRINSUT.md). Kunci = `recording_key` vault; vault harus terbuka.
#[uniffi::export]
impl Vault {
    /// Simpan skrinsut ke `path` (folder induk dibuat; tulis atomik). Nama berkas ditentukan aplikasi
    /// (`<data>/screenshots/yyyy-MM/yyyyMMdd-HHmmss[-n].gsshot`).
    pub fn shot_write(&self, path: String, meta: ShotMeta, png: Vec<u8>) -> Result<(), CoreError> {
        let key = Zeroizing::new(self.recording_key()?);
        write_file(Path::new(&path), &encrypt(&key, &meta, &png)?)
    }

    /// Baca metadata skrinsut tanpa mendekripsi gambar.
    pub fn shot_read_meta(&self, path: String) -> Result<ShotMeta, CoreError> {
        let key = Zeroizing::new(self.recording_key()?);
        decrypt_meta(&mut std::io::BufReader::new(File::open(&path)?), &key)
    }

    /// Baca metadata + PNG.
    pub fn shot_read(&self, path: String) -> Result<ShotData, CoreError> {
        let key = Zeroizing::new(self.recording_key()?);
        decrypt_all(&mut std::io::BufReader::new(File::open(&path)?), &key)
    }

    /// Tulis ulang skrinsut dengan metadata baru (mis. catatan diubah); gambar tetap.
    pub fn shot_update_meta(&self, path: String, meta: ShotMeta) -> Result<(), CoreError> {
        let key = Zeroizing::new(self.recording_key()?);
        let old = decrypt_all(&mut std::io::BufReader::new(File::open(&path)?), &key)?;
        write_file(Path::new(&path), &encrypt(&key, &meta, &old.png)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ShotMeta {
        ShotMeta {
            v: 1,
            time: "2026-12-14T10:15:00.123+08:00".into(),
            menu: "Terminal".into(),
            source: "terminal".into(),
            server: Some("web-01".into()),
            tab: Some("web-01".into()),
            note: None,
            width: 1080,
            height: 720,
            text: Some("admin@web01:~$ ls\npassword=***".into()),
            origin: None,
            redacted: false,
            agent: None,
        }
    }

    #[test]
    fn bolak_balik_dan_tata_letak() {
        let master = [7u8; 32];
        let png = b"\x89PNG\r\n\x1a\nisi gambar".to_vec();
        let bytes = encrypt(&master, &meta(), &png).unwrap();
        assert_eq!(&bytes[..4], b"GSSH");
        assert_eq!(bytes[4], 1);
        // blok 0 dimulai tepat setelah header 21 byte; len = 12 + ciphertext + 16
        let json = serde_json::to_vec(&meta()).unwrap();
        let len0 = u32::from_le_bytes(bytes[21..25].try_into().unwrap()) as usize;
        assert_eq!(len0, 12 + json.len() + 16);
        let off1 = 25 + len0;
        let len1 = u32::from_le_bytes(bytes[off1..off1 + 4].try_into().unwrap()) as usize;
        assert_eq!(len1, 12 + png.len() + 16);
        assert_eq!(bytes.len(), off1 + 4 + len1);

        assert_eq!(decrypt_meta(&mut bytes.as_slice(), &master).unwrap(), meta());
        let all = decrypt_all(&mut bytes.as_slice(), &master).unwrap();
        assert_eq!(all.meta, meta());
        assert_eq!(all.png, png);
    }

    #[test]
    fn json_memakai_nama_field_windows_dan_none_dihilangkan() {
        let s = serde_json::to_string(&meta()).unwrap();
        assert_eq!(
            s,
            r#"{"v":1,"waktu":"2026-12-14T10:15:00.123+08:00","menu":"Terminal","sumber":"terminal","server":"web-01","tab":"web-01","lebar":1080,"tinggi":720,"teks":"admin@web01:~$ ls\npassword=***","disamarkan":false}"#
        );
        // Berkas Windows (field tambahan/agen, angka bertanda) tetap terbaca; field tak dikenal diabaikan
        let m: ShotMeta = serde_json::from_str(
            r#"{"v":1,"waktu":"2026-12-14T10:15:00.1234567+08:00","menu":"Hosts","sumber":"tampilan","lebar":800,"tinggi":600,"disamarkan":true,"agen":"Claude Code","baru":42}"#,
        )
        .unwrap();
        assert_eq!(m.agent.as_deref(), Some("Claude Code"));
        assert!(m.redacted);
        assert_eq!(m.server, None);
    }

    #[test]
    fn kunci_lain_atau_berkas_diubah_ditolak() {
        let master = [7u8; 32];
        let bytes = encrypt(&master, &meta(), b"png").unwrap();
        assert!(matches!(decrypt_meta(&mut bytes.as_slice(), &[8u8; 32]), Err(CoreError::Corrupt { .. })));
        for i in [5, 21, 30, bytes.len() - 1] {
            let mut b = bytes.clone();
            b[i] ^= 1;
            assert!(decrypt_all(&mut b.as_slice(), &master).is_err(), "byte {i} diubah harus ditolak");
        }
        let mut v2 = bytes.clone();
        v2[4] = 2;
        let e = decrypt_meta(&mut v2.as_slice(), &master).unwrap_err().to_string();
        assert!(e.contains("versi skrinsut 2"), "{e}");
        assert!(encrypt(&[1u8; 16], &meta(), b"png").is_err(), "kunci bukan 32 byte ditolak");
    }

    #[test]
    fn blok_ditukar_ditolak() {
        // AAD memuat indeks blok: blok PNG tidak bisa dipakai sebagai metadata
        let master = [9u8; 32];
        let bytes = encrypt(&master, &meta(), b"{\"v\":1}").unwrap();
        let len0 = u32::from_le_bytes(bytes[21..25].try_into().unwrap()) as usize;
        let mut swapped = bytes[..21].to_vec();
        swapped.extend_from_slice(&bytes[25 + len0..]);
        assert!(decrypt_meta(&mut swapped.as_slice(), &master).is_err());
    }

    #[test]
    fn vault_tulis_baca_dan_ubah_catatan() {
        let dir = std::env::temp_dir().join(format!("goshell-shot-{}", uuid::Uuid::new_v4()));
        let vpath = dir.join("vault.goshell");
        fs::create_dir_all(&dir).unwrap();
        let v = Vault::create(vpath.to_string_lossy().into(), "kata-sandi-uji-123".into()).unwrap();
        let p = dir.join("screenshots").join("2026-12").join("20261214-101500.gsshot");
        let ps = p.to_string_lossy().to_string();
        v.shot_write(ps.clone(), meta(), b"png-data".to_vec()).unwrap();
        assert_eq!(v.shot_read_meta(ps.clone()).unwrap(), meta());
        let mut m = meta();
        m.note = Some("sesudah deploy".into());
        v.shot_update_meta(ps.clone(), m.clone()).unwrap();
        let d = v.shot_read(ps.clone()).unwrap();
        assert_eq!(d.meta, m);
        assert_eq!(d.png, b"png-data");
        // tidak ada berkas sementara tersisa
        let sisa: Vec<_> = fs::read_dir(p.parent().unwrap()).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(sisa.len(), 1, "{sisa:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Uji silang dengan implementasi C# GoShell Windows (`ShotFile.cs`), dijalankan manual:
/// `GOSHELL_SHOT_INTEROP=<folder> cargo test --lib shot::interop -- --ignored`. Menulis `rust.gsshot` dan, bila ada,
/// membuka `cs.gsshot` buatan C# (kunci induk 32 × 0x07).
#[cfg(test)]
mod interop {
    use super::*;

    #[test]
    #[ignore]
    fn windows_cs() {
        let Ok(dir) = std::env::var("GOSHELL_SHOT_INTEROP") else { return };
        let dir = Path::new(&dir);
        let master = [7u8; 32];
        let meta = ShotMeta {
            v: 1, time: "2026-12-14T10:15:00.123+08:00".into(), menu: "Interop Rust".into(), source: "terminal".into(),
            server: Some("web-01".into()), tab: None, note: Some("dari core Rust".into()), width: 2, height: 1,
            text: Some("baris 1\nbaris 2".into()), origin: None, redacted: true, agent: None,
        };
        fs::write(dir.join("rust.gsshot"), encrypt(&master, &meta, b"PNG-DARI-RUST").unwrap()).unwrap();
        let cs = dir.join("cs.gsshot");
        if cs.exists() {
            let d = decrypt_all(&mut File::open(&cs).unwrap(), &master).unwrap();
            println!("C# -> Rust: {:?} png={:?}", d.meta, String::from_utf8_lossy(&d.png));
            assert_eq!(d.meta.menu, "Interop C#");
            assert_eq!(d.png, b"PNG-DARI-CS");
        }
    }
}
