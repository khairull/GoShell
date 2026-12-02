//! Format file `vault.goshell` (versi 2):
//!
//! ```text
//! "GOSH" | ver:u8=2 | m_cost:u32le | t_cost:u32le | p_cost:u32le | salt:16 | nonce:24 | ciphertext
//! ```
//! Kunci 32 byte diturunkan dari master password dengan Argon2id. Parameter KDF disimpan di
//! header (dan ikut AAD) sehingga bisa dinaikkan di versi mendatang tanpa mengganti format.
//! Lihat docs/RANCANGAN.md §3.2.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::CoreError;

const MAGIC: &[u8; 4] = b"GOSH";
const VERSION: u8 = 2;
pub const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 4 + 1 + 12 + SALT_LEN;

/// Parameter Argon2id bawaan: 64 MiB, 3 iterasi, 1 lane (≈0,3–0,5 detik di laptop modern).
pub const DEFAULT_KDF: KdfParams = KdfParams {
    m_cost: 64 * 1024,
    t_cost: 3,
    p_cost: 1,
};
/// Batas bawah saat membuka vault: file dengan parameter lebih lemah ditolak.
const MIN_M_COST: u32 = 19 * 1024;
const MIN_T_COST: u32 = 2;

pub type Key = Zeroizing<[u8; 32]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

/// Header vault: parameter KDF + salt. Disimpan bersama kunci di memori.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kdf: KdfParams,
    pub salt: [u8; SALT_LEN],
}

impl Header {
    pub fn new_random() -> Self {
        Self {
            kdf: DEFAULT_KDF,
            salt: random(),
        }
    }

    fn to_bytes(self) -> Vec<u8> {
        let mut h = Vec::with_capacity(HEADER_LEN);
        h.extend_from_slice(MAGIC);
        h.push(VERSION);
        h.extend_from_slice(&self.kdf.m_cost.to_le_bytes());
        h.extend_from_slice(&self.kdf.t_cost.to_le_bytes());
        h.extend_from_slice(&self.kdf.p_cost.to_le_bytes());
        h.extend_from_slice(&self.salt);
        h
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS RNG tidak tersedia");
    b
}

pub fn derive_key(password: &str, header: &Header) -> Result<Key, CoreError> {
    let k = header.kdf;
    let params =
        Params::new(k.m_cost, k.t_cost, k.p_cost, Some(32)).map_err(|e| CoreError::Corrupt {
            msg: format!("parameter KDF tidak valid: {e}"),
        })?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &header.salt, key.as_mut())
        .map_err(|e| CoreError::Corrupt {
            msg: format!("argon2 gagal: {e}"),
        })?;
    Ok(key)
}

pub fn seal(key: &Key, header: &Header, plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new((&**key).into());
    let nonce_bytes: [u8; NONCE_LEN] = random();
    let aad = header.to_bytes();
    let ct = cipher
        .encrypt(
            &XNonce::from(nonce_bytes),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .expect("enkripsi gagal");
    let mut out = aad;
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    out
}

/// Baca header (parameter KDF + salt) tanpa membuka isi file.
pub fn read_header(blob: &[u8]) -> Result<Header, CoreError> {
    if blob.len() < HEADER_LEN + NONCE_LEN + 16 || &blob[..4] != MAGIC {
        return Err(CoreError::Corrupt {
            msg: "bukan file vault GoShell".into(),
        });
    }
    if blob[4] != VERSION {
        return Err(CoreError::Corrupt {
            msg: format!("versi vault {} tidak didukung", blob[4]),
        });
    }
    let u32_at = |i: usize| u32::from_le_bytes(blob[i..i + 4].try_into().unwrap());
    let kdf = KdfParams {
        m_cost: u32_at(5),
        t_cost: u32_at(9),
        p_cost: u32_at(13),
    };
    if kdf.m_cost < MIN_M_COST || kdf.t_cost < MIN_T_COST || kdf.p_cost == 0 || kdf.p_cost > 16 {
        return Err(CoreError::Corrupt {
            msg: "parameter KDF vault terlalu lemah atau tidak wajar".into(),
        });
    }
    // Batas atas agar file jahat tidak bisa memaksa alokasi memori besar (4 GiB / 20 iterasi)
    if kdf.m_cost > 4 * 1024 * 1024 || kdf.t_cost > 20 {
        return Err(CoreError::Corrupt {
            msg: "parameter KDF vault terlalu besar".into(),
        });
    }
    Ok(Header {
        kdf,
        salt: blob[17..HEADER_LEN].try_into().unwrap(),
    })
}

pub fn open(key: &Key, blob: &[u8]) -> Result<Vec<u8>, CoreError> {
    read_header(blob)?;
    let (aad, rest) = blob.split_at(HEADER_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().expect("panjang nonce sudah dicek");
    XChaCha20Poly1305::new((&**key).into())
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .map_err(|_| CoreError::WrongPassword)
}

/// AEAD generik dengan AAD bebas (dipakai audit log). Hasil: nonce || ciphertext.
pub fn seal_with_aad(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let nonce: [u8; NONCE_LEN] = random();
    let ct = XChaCha20Poly1305::new(key.into())
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("enkripsi gagal");
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    out
}

pub fn open_with_aad(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Option<Vec<u8>> {
    if blob.len() < NONCE_LEN + 16 {
        return None;
    }
    let (nonce, ct) = blob.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .ok()
}

/// Perbandingan waktu-konstan untuk kunci.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast_header() -> Header {
        Header {
            kdf: KdfParams {
                m_cost: MIN_M_COST,
                t_cost: MIN_T_COST,
                p_cost: 1,
            },
            salt: random(),
        }
    }

    #[test]
    fn header_is_authenticated() {
        let h = fast_header();
        let key = derive_key("rahasia-panjang", &h).unwrap();
        let mut blob = seal(&key, &h, b"isi");
        assert_eq!(open(&key, &blob).unwrap(), b"isi");
        // Ubah t_cost di header → AAD berbeda → gagal dibuka
        blob[9] = 3;
        assert!(open(&key, &blob).is_err());
    }

    #[test]
    fn rejects_weak_kdf_params() {
        let h = Header {
            kdf: KdfParams {
                m_cost: 1024,
                t_cost: 1,
                p_cost: 1,
            },
            salt: random(),
        };
        let blob = seal(&Zeroizing::new([7u8; 32]), &h, b"x");
        assert!(matches!(read_header(&blob), Err(CoreError::Corrupt { .. })));
    }

    #[test]
    fn hex_roundtrip() {
        assert_eq!(
            unhex(&hex(&[0, 1, 0xab, 0xff])).unwrap(),
            vec![0, 1, 0xab, 0xff]
        );
        assert!(unhex("abc").is_none() && unhex("zz").is_none());
    }
}
