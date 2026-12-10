//! Akses mentah ke berkas vault `GOSH` v2 + pembanding JSON, untuk uji kompatibilitas format vault lintas core.
//!
//! Sengaja TIDAK memakai tipe `VaultData` dari core mana pun: isi vault dibaca sebagai `serde_json::Value`, sehingga
//! field yang dibuang oleh salah satu core (karena struct-nya belum mengenal field itu) terlihat sebagai "hilang".
//! Dipakai bersama oleh `tests/compat_vault.rs` (core Windows) dan `tests/compat/probe.rs` (probe per core).
//!
//! Format (lihat `src/crypto.rs`):
//! `"GOSH" | ver:u8=2 | m_cost:u32le | t_cost:u32le | p_cost:u32le | salt:16 | nonce:24 | ciphertext`, AAD = header.

#![allow(dead_code)]

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde_json::Value;
use std::collections::BTreeMap;

/// Password uji fixture. BUKAN rahasia: hanya untuk berkas di `tests/fixtures/vault_kompat/`.
pub const PASSWORD: &str = "uji-kompat-vault-2026";
/// Salt tetap agar semua fixture berbagi header yang sama (syarat `merge_remote`).
pub const SALT: &[u8; 16] = b"goshell-kompat-1";
/// Parameter Argon2id minimum yang masih diterima core (19 MiB, 2 iterasi) agar uji cepat.
pub const M_COST: u32 = 19 * 1024;
pub const T_COST: u32 = 2;
pub const P_COST: u32 = 1;

const HEADER_LEN: usize = 4 + 1 + 12 + 16;
const NONCE_LEN: usize = 24;

fn header(m: u32, t: u32, p: u32, salt: &[u8]) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER_LEN);
    h.extend_from_slice(b"GOSH");
    h.push(2);
    h.extend_from_slice(&m.to_le_bytes());
    h.extend_from_slice(&t.to_le_bytes());
    h.extend_from_slice(&p.to_le_bytes());
    h.extend_from_slice(salt);
    h
}

fn derive(password: &str, m: u32, t: u32, p: u32, salt: &[u8]) -> [u8; 32] {
    let params = Params::new(m, t, p, Some(32)).expect("parameter KDF");
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .expect("argon2");
    key
}

/// Enkripsi teks JSON menjadi berkas vault dengan header fixture (salt & KDF tetap, nonce acak).
pub fn seal(plain: &[u8]) -> Vec<u8> {
    let key = derive(PASSWORD, M_COST, T_COST, P_COST, SALT);
    let aad = header(M_COST, T_COST, P_COST, SALT);
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).expect("RNG");
    let ct = XChaCha20Poly1305::new((&key).into())
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: &aad,
            },
        )
        .expect("enkripsi");
    let mut out = aad;
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

/// Buka berkas vault apa pun (parameter KDF & salt dibaca dari header) dengan `password`.
pub fn open(blob: &[u8], password: &str) -> Result<Vec<u8>, String> {
    if blob.len() < HEADER_LEN + NONCE_LEN + 16 || &blob[..4] != b"GOSH" || blob[4] != 2 {
        return Err("bukan berkas vault GOSH v2".into());
    }
    let u = |i: usize| u32::from_le_bytes(blob[i..i + 4].try_into().unwrap());
    let key = derive(password, u(5), u(9), u(13), &blob[17..HEADER_LEN]);
    let (aad, rest) = blob.split_at(HEADER_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().unwrap();
    XChaCha20Poly1305::new((&key).into())
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .map_err(|_| "dekripsi gagal (password/berkas salah)".to_string())
}

/// Buka berkas vault fixture lalu parse isinya sebagai JSON mentah.
pub fn open_json(blob: &[u8]) -> Result<Value, String> {
    let plain = open(blob, PASSWORD)?;
    serde_json::from_slice(&plain).map_err(|e| format!("isi vault bukan JSON: {e}"))
}

// ---------------------------------------------------------------- Pembanding JSON

/// Ratakan JSON menjadi peta `jalur → nilai daun`. Elemen array yang berupa objek diberi kunci dari `id`
/// (atau `login`/`record_id`/`member_login`) agar perbandingan tidak bergantung urutan; selain itu indeks.
/// Objek/array kosong dicatat sebagai daun agar keberadaannya ikut dibandingkan.
pub fn flatten(v: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    walk(v, String::new(), &mut out);
    out
}

fn elem_key(i: usize, e: &Value) -> String {
    for k in ["id", "record_id", "login", "member_login"] {
        if let Some(s) = e.get(k).and_then(Value::as_str) {
            return format!("[{k}={s}]");
        }
    }
    format!("[{i}]")
}

fn walk(v: &Value, path: String, out: &mut BTreeMap<String, Value>) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                walk(x, p, out);
            }
        }
        Value::Array(a) if !a.is_empty() => {
            for (i, x) in a.iter().enumerate() {
                walk(x, format!("{path}{}", elem_key(i, x)), out);
            }
        }
        _ => {
            out.insert(path, v.clone());
        }
    }
}

/// Selisih dua dokumen JSON.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Diff {
    /// Ada di `asal`, tidak ada di `hasil`.
    pub hilang: Vec<String>,
    /// Tidak ada di `asal`, muncul di `hasil`.
    pub tambah: Vec<String>,
    /// Ada di keduanya dengan nilai berbeda: `jalur: asal → hasil`.
    pub beda: Vec<String>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.hilang.is_empty() && self.tambah.is_empty() && self.beda.is_empty()
    }
    pub fn ringkas(&self) -> String {
        if self.is_empty() {
            "identik".into()
        } else {
            format!(
                "{} hilang, {} tambah, {} beda",
                self.hilang.len(),
                self.tambah.len(),
                self.beda.len()
            )
        }
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 60 {
        format!("{}…", s.chars().take(60).collect::<String>())
    } else {
        s
    }
}

/// Ada jalur di `m` yang sama dengan `prefix` atau berada di bawahnya.
fn has_prefix(m: &BTreeMap<String, Value>, prefix: &str) -> bool {
    m.range(prefix.to_string()..)
        .take_while(|(k, _)| k.starts_with(prefix))
        .any(|(k, _)| k == prefix || k[prefix.len()..].starts_with(['.', '[']))
}

/// Ringkas jalur yang hanya ada di satu sisi: bila seluruh record (`…[id=x]`) atau seluruh field tidak ada di sisi
/// lain, cukup tampilkan awalan terpendek itu sekali.
fn collapse(k: &str, other: &BTreeMap<String, Value>) -> String {
    let cuts = k
        .char_indices()
        .filter(|(_, c)| *c == '.' || *c == '[')
        .map(|(i, _)| i);
    for i in cuts.chain([k.len()]) {
        let p = &k[..i];
        if !p.is_empty() && !has_prefix(other, p) {
            return p.to_string();
        }
    }
    k.to_string()
}

fn ancestors(k: &str) -> impl Iterator<Item = &str> {
    k.char_indices()
        .filter(|(i, c)| *i > 0 && (*c == '.' || *c == '['))
        .map(move |(i, _)| &k[..i])
}

fn is_empty_container(v: &Value) -> bool {
    matches!(v, Value::Array(a) if a.is_empty()) || matches!(v, Value::Object(m) if m.is_empty())
}

pub fn diff(asal: &Value, hasil: &Value) -> Diff {
    let a = flatten(asal);
    let b = flatten(hasil);
    let mut d = Diff::default();
    for (k, va) in &a {
        match b.get(k) {
            // `[]` yang kini berisi bukan kehilangan; `null` yang kini berisi objek = nilai berubah
            None if is_empty_container(va) && has_prefix(&b, k) => {}
            None if va.is_null() && has_prefix(&b, k) => d.beda.push(format!("{k}: null → {{…}}")),
            None => {
                let c = collapse(k, &b);
                if !d.hilang.contains(&c) {
                    d.hilang.push(c);
                }
            }
            Some(vb) if vb != va => d.beda.push(format!("{k}: {} → {}", short(va), short(vb))),
            _ => {}
        }
    }
    for (k, vb) in &b {
        if !a.contains_key(k) {
            if is_empty_container(vb) && has_prefix(&a, k) {
                continue;
            }
            // Turunan dari `null` di asal (sudah dicatat sebagai `beda`)
            if ancestors(k).any(|p| a.get(p).is_some_and(Value::is_null)) {
                continue;
            }
            let c = collapse(k, &a);
            if !d.tambah.contains(&c) {
                d.tambah.push(c);
            }
        }
    }
    d
}

/// Jalur kunci (tanpa nilai & tanpa id elemen) — dipakai untuk memeriksa cakupan field fixture.
pub fn key_shape(v: &Value) -> std::collections::BTreeSet<String> {
    fn go(v: &Value, path: String, out: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let p = if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    };
                    out.insert(p.clone());
                    go(x, p, out);
                }
            }
            Value::Array(a) => {
                for x in a {
                    go(x, format!("{path}[]"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = std::collections::BTreeSet::new();
    go(v, String::new(), &mut out);
    out
}
