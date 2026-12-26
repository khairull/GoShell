//! Penyimpanan kredensial cloud GoShell (`id.my.elkhair.goshell`):
//! Di Linux memakai Secret Service D-Bus (`secret-tool` / `libsecret` → GNOME Keyring / KWallet)
//! dengan fallback kunci perangkat lokal `0600` bila sesi berjalan tanpa daemon keyring, lalu
//! setiap berkas disegel memakai XChaCha20-Poly1305 yang terikat konteks (`entropy` sebagai kunci turunan + AAD).
use crate::state::{ApiError, ApiResult, Runtime};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use goshell_core::{CloudProvider, NextcloudAccount};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tauri::State;
use zeroize::Zeroizing;

const SEAL_MAGIC: &[u8; 4] = b"GSL1";

static MASTER_KEY_CACHE: OnceLock<Mutex<Option<[u8; 32]>>> = OnceLock::new();

fn key_cache() -> &'static Mutex<Option<[u8; 32]>> {
    MASTER_KEY_CACHE.get_or_init(|| Mutex::new(None))
}

fn secret_tool_lookup() -> Option<[u8; 32]> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let out = std::process::Command::new("secret-tool")
        .args([
            "lookup",
            "application",
            "id.my.elkhair.goshell",
            "purpose",
            "local-master-v1",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let hex_str = String::from_utf8_lossy(&out.stdout);
    let trimmed = hex_str.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = u8::from_str_radix(trimmed.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

fn secret_tool_store(key: &[u8; 32]) -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return false;
    }
    let hex_str: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let Ok(mut child) = std::process::Command::new("secret-tool")
        .args([
            "store",
            "--label=GoShell Local Credential Key",
            "application",
            "id.my.elkhair.goshell",
            "purpose",
            "local-master-v1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(hex_str.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

fn fallback_key_file() -> PathBuf {
    if let Some(dir) = std::env::var_os("GOSHELL_DATA_DIR").filter(|v| !v.is_empty()) {
        PathBuf::from(dir).join(".device-key.bin")
    } else if let Some(cfg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(cfg)
            .join("id.my.elkhair.goshell")
            .join(".device-key.bin")
    } else if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(home)
            .join(".config")
            .join("id.my.elkhair.goshell")
            .join(".device-key.bin")
    } else {
        std::env::temp_dir().join("goshell-device-key.bin")
    }
}

fn load_or_create_master_key() -> ApiResult<Zeroizing<[u8; 32]>> {
    if let Some(cached) = *key_cache().lock().unwrap() {
        return Ok(Zeroizing::new(cached));
    }
    if cfg!(test) {
        let mut fresh = [0u8; 32];
        getrandom::fill(&mut fresh)
            .map_err(|e| ApiError::new("credential", format!("RNG gagal: {e}")))?;
        *key_cache().lock().unwrap() = Some(fresh);
        return Ok(Zeroizing::new(fresh));
    }
    // 1. Coba Secret Service D-Bus (GNOME Keyring / KWallet) bila bukan mode direktori kustom
    let is_custom_dir = std::env::var_os("GOSHELL_DATA_DIR").is_some();
    if !is_custom_dir {
        if let Some(k) = secret_tool_lookup() {
            *key_cache().lock().unwrap() = Some(k);
            return Ok(Zeroizing::new(k));
        }
    }
    // 2. Fallback file kunci lokal berizin 0600 milik user ini
    let path = fallback_key_file();
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
            *key_cache().lock().unwrap() = Some(arr);
            return Ok(Zeroizing::new(arr));
        }
    }
    let mut fresh = [0u8; 32];
    getrandom::fill(&mut fresh)
        .map_err(|e| ApiError::new("credential", format!("RNG gagal: {e}")))?;
    if !is_custom_dir && secret_tool_store(&fresh) {
        *key_cache().lock().unwrap() = Some(fresh);
        return Ok(Zeroizing::new(fresh));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&path)?;
        f.write_all(&fresh)?;
        f.sync_all()?;
    }
    *key_cache().lock().unwrap() = Some(fresh);
    Ok(Zeroizing::new(fresh))
}

fn derive_scoped_key(master: &[u8; 32], entropy: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"goshell-linux-scope-v1:");
    h.update(master);
    h.update([0u8]);
    h.update(entropy);
    Zeroizing::new(h.finalize().into())
}

fn protect(bytes: &[u8], decrypt: bool) -> ApiResult<Vec<u8>> {
    protect_scope(bytes, decrypt, b"id.my.elkhair.goshell/cloud/v1")
}

pub(crate) fn protect_scope(bytes: &[u8], decrypt: bool, entropy: &[u8]) -> ApiResult<Vec<u8>> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(ApiError::new("limit", "Data kredensial terlalu besar"));
    }
    let master = load_or_create_master_key()?;
    let scoped = derive_scoped_key(&master, entropy);
    let cipher = XChaCha20Poly1305::new((&*scoped).into());

    if decrypt {
        if bytes.len() < 4 + 24 + 16 || &bytes[..4] != SEAL_MAGIC {
            return Err(ApiError::new(
                "credential",
                "Format kredensial lokal tidak dikenali",
            ));
        }
        let nonce: [u8; 24] = bytes[4..28].try_into().unwrap();
        cipher
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &bytes[28..],
                    aad: entropy,
                },
            )
            .map_err(|_| {
                ApiError::new(
                    "credential",
                    "Tidak dapat membuka kredensial akun ini (konteks/kunci tidak cocok)",
                )
            })
    } else {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)
            .map_err(|e| ApiError::new("credential", format!("RNG gagal: {e}")))?;
        let ct = cipher
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: bytes,
                    aad: entropy,
                },
            )
            .map_err(|_| ApiError::new("credential", "Penyegelan kredensial gagal"))?;
        let mut out = Vec::with_capacity(4 + 24 + ct.len());
        out.extend_from_slice(SEAL_MAGIC);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        Ok(out)
    }
}

pub fn account(dir: &Path) -> ApiResult<Option<NextcloudAccount>> {
    let file = dir.join("nextcloud.sec");
    let legacy = dir.join("nextcloud.dpapi");
    let target = if file.exists() {
        file
    } else if legacy.exists() {
        legacy
    } else {
        return Ok(None);
    };
    let encrypted = std::fs::read(target)?;
    let plain = Zeroizing::new(protect(&encrypted, true)?);
    let v: Value = serde_json::from_slice(&plain)
        .map_err(|_| ApiError::new("credential", "Berkas akun tidak valid"))?;
    let get = |name: &str| {
        v[name]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| ApiError::new("credential", "Akun belum lengkap"))
    };
    Ok(Some(NextcloudAccount {
        server: get("server")?,
        login_name: get("login")?,
        app_password: get("password")?,
    }))
}

fn save(dir: &Path, a: &NextcloudAccount, display_name: &str, email: &str) -> ApiResult<()> {
    let plain = Zeroizing::new(
        serde_json::to_vec(&json!({
            "server": a.server,
            "login": a.login_name,
            "password": a.app_password,
            "displayName": display_name,
            "email": email,
        }))
        .unwrap(),
    );
    let bytes = protect(&plain, false)?;
    let tmp = dir.join(format!("{}.account", uuid::Uuid::new_v4()));
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    let result = std::fs::rename(&tmp, dir.join("nextcloud.sec"));
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result?;
    Ok(())
}

fn account_meta(dir: &Path) -> (String, String) {
    let file = dir.join("nextcloud.sec");
    let Ok(encrypted) = std::fs::read(file) else {
        return (String::new(), String::new());
    };
    let Ok(plain) = protect(&encrypted, true) else {
        return (String::new(), String::new());
    };
    let Ok(v) = serde_json::from_slice::<Value>(&Zeroizing::new(plain)) else {
        return (String::new(), String::new());
    };
    (
        v["displayName"].as_str().unwrap_or("").to_string(),
        v["email"].as_str().unwrap_or("").to_string(),
    )
}

pub async fn providers(dir: &Path) -> ApiResult<Vec<CloudProvider>> {
    let mut providers: Vec<_> = account(dir)?
        .map(|account| CloudProvider::Nextcloud { account })
        .into_iter()
        .collect();
    if let Some(p) = crate::google::provider(dir).await? {
        providers.push(p);
    }
    Ok(providers)
}

#[tauri::command]
pub fn cloud_status(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    let google = crate::google::connected(&state.data_dir)?;
    Ok(match account(&state.data_dir)? {
        Some(a) => {
            let (display_name, email) = account_meta(&state.data_dir);
            json!({
                "connected": true,
                "nextcloudConnected": true,
                "googleConnected": google,
                "server": a.server,
                "login": a.login_name,
                "displayName": display_name,
                "email": email,
            })
        }
        None => {
            json!({
                "connected": google,
                "nextcloudConnected": false,
                "googleConnected": google,
            })
        }
    })
}

#[tauri::command]
pub async fn cloud_login(state: State<'_, Runtime>, server: String) -> ApiResult<Value> {
    let w = state.work()?;
    let start = goshell_core::nextcloud_login_start(server)
        .await
        .map_err(|e| w.error(e))?;
    let url = start.login_url.clone();
    let normalized = start.server.clone();
    *state.cloud_login.lock().unwrap() = Some((std::time::Instant::now(), start));
    crate::api::open_external(url.clone()).await?;
    Ok(json!({"server": normalized, "loginUrl": url}))
}

#[tauri::command]
pub async fn cloud_poll(state: State<'_, Runtime>) -> ApiResult<Value> {
    let w = state.work()?;
    let current = state.cloud_login.lock().unwrap().clone();
    let Some((created, start)) = current else {
        return Ok(json!({"status": "idle"}));
    };
    if created.elapsed() > Duration::from_secs(1200) {
        *state.cloud_login.lock().unwrap() = None;
        return Err(ApiError::new(
            "expired",
            "Waktu login Nextcloud habis. Mulai lagi.",
        ));
    }
    match goshell_core::nextcloud_login_poll(start)
        .await
        .map_err(|e| w.error(e))?
    {
        None => Ok(json!({"status": "pending"})),
        Some(acc) => {
            w.check()?;
            let profile = goshell_core::nextcloud_user_profile(acc.clone()).await.ok();
            let dn = profile
                .as_ref()
                .map(|p| p.display_name.as_str())
                .unwrap_or("");
            let em = profile.as_ref().map(|p| p.email.as_str()).unwrap_or("");
            save(&state.data_dir, &acc, dn, em)?;
            *state.cloud_login.lock().unwrap() = None;
            Ok(json!({
                "status": "connected",
                "server": acc.server,
                "login": acc.login_name,
                "displayName": dn,
                "email": em,
            }))
        }
    }
}

#[tauri::command]
pub async fn cloud_disconnect(state: State<'_, Runtime>) -> ApiResult<()> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    *state.cloud_login.lock().unwrap() = None;
    if let Some(acc) = account(&state.data_dir)? {
        let _ = goshell_core::nextcloud_revoke(acc).await;
    }
    for name in ["nextcloud.sec", "nextcloud.dpapi"] {
        let f = state.data_dir.join(name);
        if f.exists() {
            std::fs::remove_file(f)?;
        }
    }
    w.check()?;
    Ok(())
}

#[tauri::command]
pub async fn cloud_sync(state: State<'_, Runtime>, provider: Option<String>) -> ApiResult<Value> {
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    let mut list = providers(&state.data_dir).await?;
    // Tombol khusus Drive: akun lain yang bermasalah tidak boleh menggagalkannya
    if provider.as_deref() == Some("google") {
        list.retain(|p| matches!(p, CloudProvider::GoogleDrive { .. }));
    }
    if list.is_empty() {
        return Err(ApiError::new(
            "not_connected",
            "Hubungkan akun GoCloud/Nextcloud atau Google Drive terlebih dahulu",
        ));
    }
    let report = tokio::select! {
        _ = w.cancel.cancelled() => return Err(ApiError::locked()),
        r = w.vault.clone().sync(list) => r.map_err(|e| {
            if matches!(e, goshell_core::CoreError::KeyMismatch) {
                ApiError::new("key_mismatch", e.to_string())
            } else if matches!(e, goshell_core::CoreError::CloudAuth { .. }) {
                ApiError::new("cloud_auth", e.to_string())
            } else {
                w.error(e)
            }
        })?,
    };
    // Team Nextcloud disinkronkan terpisah oleh aplikasi (`team_sync_run`) menurut pengaturan "Sinkron Team":
    // bawaan "tanya dulu", sehingga sinkron vault pribadi tidak lagi menerapkan pembaruan aset team diam-diam.
    Ok(json!({
        "localChanged": report.local_changed,
        "pushed": report.pushed,
    }))
}

#[tauri::command]
pub async fn cloud_adopt(
    state: State<'_, Runtime>,
    password: String,
    previous_password: Option<String>,
) -> ApiResult<Value> {
    let _lifecycle = state.lifecycle.lock().await;
    let _guard = state.cloud_gate.lock().await;
    let w = state.work()?;
    if !w.terminals.lock().unwrap().is_empty() || !w.transfers.lock().unwrap().is_empty() {
        return Err(ApiError::new(
            "busy",
            "Tutup terminal dan tunggu transfer selesai sebelum mengadopsi vault cloud",
        ));
    }
    let list = providers(&state.data_dir).await?;
    if list.is_empty() {
        return Err(ApiError::new("not_connected", "Akun cloud belum terhubung"));
    }
    let mut blobs = Vec::new();
    for p in &list {
        blobs.extend(
            goshell_core::cloud_fetch_vaults(p.clone())
                .await
                .map_err(|e| w.error(e))?,
        );
    }
    if blobs.is_empty() {
        return Err(ApiError::new(
            "empty",
            "Belum ada salinan vault di akun cloud ini",
        ));
    }
    let out = w
        .vault
        .adopt_remote_many_with_previous(blobs, password, previous_password)
        .map_err(|e| w.error(e))?;
    let _ = crate::hello::forget_file(&state.data_dir);
    let report = w.vault.clone().sync(list).await.map_err(|e| w.error(e))?;
    Ok(json!({
        "localChanged": out.local_changed || report.local_changed,
        "pushed": report.pushed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_protection_roundtrip_and_tamper_rejection() {
        let secret = b"super-secret-app-password";
        let sealed = protect_scope(secret, false, b"scope-a").unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(protect_scope(&sealed, true, b"scope-a").unwrap(), secret);
        assert!(protect_scope(&sealed, true, b"scope-b").is_err());
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(protect_scope(&tampered, true, b"scope-a").is_err());
    }
}
