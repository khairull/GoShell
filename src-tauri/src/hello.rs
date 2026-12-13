//! Pembukaan cepat terverifikasi perangkat (Polkit + Secret Service di Linux Desktop, Touch ID / sandi Mac +
//! Keychain di macOS).
use crate::state::{ApiError, ApiResult, Runtime, Workspace};
use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, KeyInit, Payload},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::State;
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"GHH1";
const SIZE: usize = 96;

fn err(e: impl std::fmt::Display) -> ApiError {
    ApiError::new("hello", e.to_string())
}

fn file(dir: &Path) -> PathBuf {
    dir.join("hello-wrapped-key.bin")
}

fn keyring_id(dir: &Path) -> String {
    let digest = Sha256::digest(dir.to_string_lossy().as_bytes());
    format!("id.my.elkhair.goshell/hello/{digest:x}")
}

fn wrapping(secret_material: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(b"id.my.elkhair.goshell Hello wrapping v1");
    hash.update(secret_material);
    Zeroizing::new(hash.finalize().into())
}

fn seal(
    wrap: &[u8; 32],
    vault_key: &[u8],
    challenge: [u8; 32],
    nonce: [u8; 12],
) -> ApiResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(wrap).map_err(err)?;
    let mut aad = MAGIC.to_vec();
    aad.extend_from_slice(&challenge);
    let ct = cipher
        .encrypt(
            &nonce.into(),
            Payload {
                msg: vault_key,
                aad: &aad,
            },
        )
        .map_err(|_| err("Pembungkusan kunci gagal"))?;
    let mut blob = aad;
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    Ok(blob)
}

fn unseal(wrap: &[u8; 32], blob: &[u8]) -> ApiResult<Zeroizing<Vec<u8>>> {
    if blob.len() != SIZE || &blob[..4] != MAGIC {
        return Err(err(
            "Konfigurasi biometrik/Polkit tidak valid; buka dengan master password",
        ));
    }
    let nonce: [u8; 12] = blob[36..48].try_into().unwrap();
    let cipher = Aes256Gcm::new_from_slice(wrap).map_err(err)?;
    cipher
        .decrypt(
            &nonce.into(),
            Payload {
                msg: &blob[48..],
                aad: &blob[..36],
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| {
            err("Kunci perangkat berubah atau password vault sudah diganti. Buka dengan master password.")
        })
}

/// Linux: Polkit + Secret Service; macOS: Touch ID / sandi Mac + Keychain (`keystore.rs`).
fn device_unlock_available() -> bool {
    crate::keystore::presence_available() && crate::keystore::secret_store_available()
}

fn verify_presence_prompt() -> ApiResult<()> {
    crate::keystore::verify_presence("membuka vault GoShell").map_err(err)
}

pub fn forget_file(dir: &Path) -> ApiResult<()> {
    let f = file(dir);
    if f.exists() {
        std::fs::remove_file(f)?;
    }
    crate::keystore::clear("hello_scope", &keyring_id(dir));
    Ok(())
}

#[tauri::command]
pub async fn hello_status(state: State<'_, Runtime>) -> ApiResult<Value> {
    let stored =
        std::fs::read(file(&state.data_dir)).is_ok_and(|b| b.len() == SIZE && &b[..4] == MAGIC);
    let available = tokio::task::spawn_blocking(device_unlock_available)
        .await
        .unwrap_or(false);
    Ok(json!({"available": available, "enabled": stored}))
}

#[tauri::command]
pub async fn hello_enable(state: State<'_, Runtime>, password: String) -> ApiResult<()> {
    let _gate = state.hello_gate.lock().await;
    let w = state.work()?;
    let directory = state.data_dir.clone();
    let password = Zeroizing::new(password);
    let expected = Zeroizing::new(w.vault.export_key());
    let expected_hash = Sha256::digest(expected.as_slice());
    let path = directory.join("vault.goshell");
    let blob = tokio::task::spawn_blocking(move || {
        if !device_unlock_available() {
            return Err(err(if cfg!(target_os = "macos") {
                "Autentikasi perangkat (Touch ID / sandi Mac) tidak tersedia di Mac ini."
            } else {
                "Autentikasi perangkat (Polkit + GNOME Keyring) belum aktif pada sesi Linux ini."
            }));
        }
        let checked = goshell_core::Vault::unlock(path.to_string_lossy().into(), password.to_string())
            .map_err(err)?;
        let supplied = Zeroizing::new(checked.export_key());
        if supplied.as_slice() != expected.as_slice() {
            return Err(err("Vault berubah; ulangi aktivasi"));
        }
        verify_presence_prompt()?;
        let mut secret_seed = Zeroizing::new([0u8; 32]);
        let mut challenge = [0u8; 32];
        let mut nonce = [0u8; 12];
        getrandom::fill(secret_seed.as_mut()).map_err(err)?;
        getrandom::fill(&mut challenge).map_err(err)?;
        getrandom::fill(&mut nonce).map_err(err)?;
        let hex_seed: Zeroizing<String> =
            Zeroizing::new(secret_seed.iter().map(|b| format!("{b:02x}")).collect());
        let scope = keyring_id(&directory);
        if !crate::keystore::store("GoShell Vault Unlock Secret", "hello_scope", &scope, &hex_seed) {
            return Err(err(if cfg!(target_os = "macos") {
                "Keychain menolak penyimpanan kunci"
            } else {
                "Secret Service menolak penyimpanan kunci"
            }));
        }
        let mut mat = Zeroizing::new(Vec::with_capacity(64));
        mat.extend_from_slice(secret_seed.as_ref());
        mat.extend_from_slice(&challenge);
        seal(&wrapping(&mat), &supplied, challenge, nonce)
    })
    .await
    .map_err(|_| err("Aktivasi pembuka kunci perangkat terhenti"))??;

    let _lifecycle = state.lifecycle.lock().await;
    w.check()?;
    let current = Zeroizing::new(w.vault.export_key());
    if Sha256::digest(current.as_slice()) != expected_hash {
        return Err(err("Password vault berubah; ulangi aktivasi"));
    }
    let tmp = state
        .data_dir
        .join(format!("{}.hello", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, blob)?;
    std::fs::rename(tmp, file(&state.data_dir))?;
    w.vault.audit(
        "hello.enable".into(),
        "".into(),
        if cfg!(target_os = "macos") {
            "Kunci dibungkus setelah verifikasi Touch ID / sandi Mac + Keychain".into()
        } else {
            "Kunci dibungkus setelah verifikasi Polkit + Secret Service".into()
        },
        true,
    );
    Ok(())
}

#[tauri::command]
pub async fn hello_disable(state: State<'_, Runtime>) -> ApiResult<()> {
    let _gate = state.hello_gate.lock().await;
    let w = state.work()?;
    forget_file(&state.data_dir)?;
    w.vault
        .audit("hello.disable".into(), "".into(), "".into(), true);
    Ok(())
}

#[tauri::command]
pub async fn hello_unlock(state: State<'_, Runtime>) -> ApiResult<()> {
    let _gate = state.hello_gate.lock().await;
    let _lifecycle = state.lifecycle.lock().await;
    if state.work().is_ok() {
        return Ok(());
    }
    let directory = state.data_dir.clone();
    let vault = tokio::task::spawn_blocking(move || {
        let blob = std::fs::read(file(&directory))?;
        if blob.len() != SIZE {
            return Err(err("Buka vault dengan master password"));
        }
        verify_presence_prompt()?;
        let scope = keyring_id(&directory);
        let hex_str = crate::keystore::lookup("hello_scope", &scope).ok_or_else(|| {
            err("Kunci perangkat tidak tersedia di Keyring; gunakan master password")
        })?;
        if hex_str.len() != 64 || !hex_str.is_ascii() {
            return Err(err("Data kunci di Keyring rusak; gunakan master password"));
        }
        let mut seed = Zeroizing::new([0u8; 32]);
        for i in 0..32 {
            seed[i] = u8::from_str_radix(&hex_str[i * 2..i * 2 + 2], 16)
                .map_err(|_| err("Format kunci Keyring tidak valid"))?;
        }
        let mut mat = Zeroizing::new(Vec::with_capacity(64));
        mat.extend_from_slice(seed.as_ref());
        mat.extend_from_slice(&blob[4..36]);
        let key = unseal(&wrapping(&mat), &blob)?;
        goshell_core::Vault::unlock_with_key(
            directory.join("vault.goshell").to_string_lossy().into(),
            key.to_vec(),
        )
        .map_err(err)
    })
    .await
    .map_err(|_| err("Pembukaan kunci perangkat terhenti"))??;

    vault
        .enable_audit(state.data_dir.join("audit").to_string_lossy().into(), 12)
        .map_err(err)?;
    vault.clone().enable_known_hosts();
    *state.workspace.lock().unwrap() = Some(Arc::new(Workspace::new(vault)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapped_key_needs_the_matching_signature() {
        let wrap = wrapping(b"dummy-Hello-signature");
        let mut blob = seal(&wrap, &[9; 32], [1; 32], [2; 12]).unwrap();
        assert_eq!(blob.len(), SIZE);
        assert_eq!(unseal(&wrap, &blob).unwrap().as_slice(), &[9; 32]);
        assert!(unseal(&wrapping(b"different-signature"), &blob).is_err());
        blob[8] ^= 1;
        assert!(unseal(&wrap, &blob).is_err());
    }
}
