//! Updates are trusted by a configured Ed25519 key, never by a checksum from the same unsigned response.
use crate::{
    config,
    state::{ApiError, ApiResult, Runtime},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tauri::State;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub url: String,
    pub public_key: String,
    pub auto_hours: u64,
    pub last_checked: u64,
}
#[derive(Serialize, Deserialize)]
pub struct Manifest {
    pub product: String,
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub platforms: std::collections::HashMap<String, Payload>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Payload {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}
#[derive(Clone)]
pub struct Proposal {
    pub id: String,
    pub version: String,
    pub notes: String,
    pub payload: Payload,
    pub config_hash: String,
    pub file: Option<PathBuf>,
    pub state: String,
    pub done: u64,
    pub error: Option<String>,
    pub cancel: CancellationToken,
}
fn err(s: impl Into<String>) -> ApiError {
    ApiError::new("update", s)
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn url(value: &str) -> ApiResult<tauri::Url> {
    let u = tauri::Url::parse(value).map_err(|_| err("Alamat rilis tidak valid"))?;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(err(
            "Alamat rilis harus HTTPS tanpa kredensial atau fragment",
        ));
    }
    Ok(u)
}
fn key(s: &Settings) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("{}\0{}", s.url, s.public_key).as_bytes())
    )
}
fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "linux-arm64"
    } else {
        "linux-amd64"
    }
}
fn verify_manifest(public_key: &str, body: &[u8], target: &str) -> ApiResult<(Manifest, Payload)> {
    let envelope: Value =
        serde_json::from_slice(body).map_err(|_| err("Envelope rilis tidak valid"))?;
    let data = envelope["manifest"]
        .as_str()
        .ok_or_else(|| err("Manifest bertanda tangan tidak ditemukan"))?;
    let signature = envelope["signature"]
        .as_str()
        .ok_or_else(|| err("Tanda tangan rilis tidak ditemukan"))?;
    goshell_core::verify_release_signature(
        public_key.into(),
        data.as_bytes().into(),
        signature.into(),
    )
    .map_err(|_| err("Tanda tangan pembaruan tidak cocok. Unduhan ditolak."))?;
    let m: Manifest = serde_json::from_str(data).map_err(|_| err("Manifest rilis tidak valid"))?;
    if m.product != "id.my.elkhair.goshell" || m.notes.len() > 16384 || m.version.len() > 128 {
        return Err(err("Manifest untuk aplikasi lain atau melebihi batas"));
    }
    let version = semver::Version::parse(&m.version).map_err(|_| err("Versi rilis tidak valid"))?;
    if !version.pre.is_empty() {
        return Err(err("Kanal stabil tidak menerima prerelease"));
    }
    let payload = m
        .platforms
        .get(target)
        .cloned()
        .ok_or_else(|| err("Paket untuk arsitektur ini belum tersedia"))?;
    url(&payload.url)?;
    if !(1024..=256 * 1024 * 1024).contains(&payload.size)
        || payload.sha256.len() != 64
        || !payload.sha256.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(err("Ukuran/checksum paket tidak valid"));
    }
    Ok((m, payload))
}
fn http(redirects: bool) -> ApiResult<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(if redirects {
            reqwest::redirect::Policy::limited(5)
        } else {
            reqwest::redirect::Policy::none()
        })
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(300))
        .user_agent(concat!("GoShell-Rust/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| err("Koneksi updater tidak dapat disiapkan"))
}
#[tauri::command]
pub fn update_settings(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    let s: Settings = config::load(&state.data_dir, "updater")?;
    Ok(
        json!({"url":s.url,"publicKey":s.public_key,"autoHours":s.auto_hours,"lastChecked":s.last_checked}),
    )
}
#[tauri::command]
pub fn update_configure(
    state: State<'_, Runtime>,
    url_value: String,
    public_key: String,
    auto_hours: u64,
) -> ApiResult<()> {
    state.work()?;
    if ![0, 6, 24, 168].contains(&auto_hours) {
        return Err(err("Interval pemeriksaan tidak valid"));
    }
    if !url_value.is_empty() || !public_key.is_empty() {
        url(&url_value)?;
        goshell_core::release_public_key_fingerprint(&public_key)
            .map_err(|_| err("Kunci publik rilis harus OpenSSH Ed25519"))?;
    } else if auto_hours > 0 {
        return Err(err("Isi alamat rilis dan kunci publik dahulu"));
    }
    if let Some(p) = state.update.lock().unwrap().take() {
        p.cancel.cancel();
    }
    config::save(
        &state.data_dir,
        "updater",
        &Settings {
            url: url_value,
            public_key,
            auto_hours,
            last_checked: 0,
        },
    )
}
#[tauri::command]
pub async fn update_check(state: State<'_, Runtime>, automatic: Option<bool>) -> ApiResult<Value> {
    let w = state.work()?;
    let s: Settings = config::load(&state.data_dir, "updater")?;
    if s.url.is_empty() || s.public_key.is_empty() {
        return Ok(json!({"available":false,"configured":false}));
    }
    if automatic == Some(true)
        && (s.auto_hours == 0 || now().saturating_sub(s.last_checked) < s.auto_hours * 3600)
    {
        return Ok(json!({"available":false,"skipped":true}));
    }
    url(&s.url)?;
    let response = tokio::select! {_=w.cancel.cancelled()=>return Err(ApiError::locked()),r=http(true)?.get(&s.url).send()=>r.map_err(|_|err("Tidak dapat menghubungi sumber rilis"))?};
    if !response.status().is_success() {
        return Err(err(format!(
            "Sumber rilis HTTP {}",
            response.status().as_u16()
        )));
    }
    let mut response = response;
    let mut bytes = vec![];
    while let Some(b) = response
        .chunk()
        .await
        .map_err(|_| err("Manifest rilis terputus"))?
    {
        w.check()?;
        if bytes.len() + b.len() > 256 * 1024 {
            return Err(err("Manifest terlalu besar"));
        }
        bytes.extend(b);
    }
    let (m, payload) = verify_manifest(&s.public_key, &bytes, arch())?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .map_err(|_| err("Versi aplikasi tidak valid"))?;
    let newest = semver::Version::parse(&m.version).map_err(|_| err("Versi rilis tidak valid"))?;
    let mut latest: Settings = config::load(&state.data_dir, "updater")?;
    if key(&latest) != key(&s) {
        return Err(err("Sumber rilis berubah; periksa kembali"));
    }
    latest.last_checked = now();
    config::save(&state.data_dir, "updater", &latest)?;
    if newest <= current {
        return Ok(json!({"available":false,"version":m.version}));
    }
    if state
        .update
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|p| p.state == "downloading")
    {
        return Err(err("Tunggu unduhan selesai"));
    }
    let id = uuid::Uuid::new_v4().to_string();
    *state.update.lock().unwrap() = Some(Proposal {
        id: id.clone(),
        version: m.version.clone(),
        notes: m.notes.clone(),
        payload,
        config_hash: key(&s),
        file: None,
        state: "available".into(),
        done: 0,
        error: None,
        cancel: w.cancel.child_token(),
    });
    Ok(json!({"available":true,"id":id,"version":m.version,"notes":m.notes}))
}
#[tauri::command]
pub fn update_status(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    Ok(state.update.lock().unwrap().as_ref().map(|p|json!({"id":p.id,"version":p.version,"notes":p.notes,"state":p.state,"done":p.done,"total":p.payload.size,"error":p.error})).unwrap_or(json!({"state":"idle"})))
}
fn native_installer(bytes: &[u8]) -> ApiResult<()> {
    // Paket Debian/Ubuntu (.deb) adalah arsip ar standar diawali "!<arch>\n" dan memuat debian-binary
    if bytes.len() < 128 || &bytes[..8] != b"!<arch>\n" {
        return Err(err("Paket bukan berkas installer Debian/Ubuntu (.deb) yang valid"));
    }
    if !bytes[8..128].windows(13).any(|w| w == b"debian-binary") {
        return Err(err("Header arsip .deb tidak memuat debian-binary"));
    }
    Ok(())
}
#[tauri::command]
pub async fn update_download(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let p = {
        let mut map = state.update.lock().unwrap();
        let p = map
            .as_mut()
            .filter(|p| p.id == id)
            .ok_or_else(|| err("Periksa pembaruan kembali"))?;
        if p.state == "downloading" {
            return Err(err("Unduhan sedang berjalan"));
        }
        p.cancel = w.cancel.child_token();
        p.state = "downloading".into();
        p.done = 0;
        p.error = None;
        p.clone()
    };
    let dir = state.data_dir.join("updates");
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
    let final_path = dir.join(format!("goshell_{}_{}.deb", p.version, arch()));
    let operation = async {
        let settings: Settings = config::load(&state.data_dir, "updater")?;
        if key(&settings) != p.config_hash {
            return Err(err("Kepercayaan sumber rilis berubah"));
        }
        let mut response = http(true)?
            .get(&p.payload.url)
            .send()
            .await
            .map_err(|_| err("Unduhan tidak tersambung"))?;
        if !response.status().is_success() {
            return Err(err("Server menolak unduhan paket"));
        }
        url(response.url().as_str())?;
        if response
            .content_length()
            .is_some_and(|n| n != p.payload.size)
        {
            return Err(err("Ukuran paket tidak cocok dengan manifest"));
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .await?;
        let mut hash = Sha256::new();
        let mut done = 0;
        while let Some(bytes) = response
            .chunk()
            .await
            .map_err(|_| err("Unduhan terputus"))?
        {
            done += bytes.len() as u64;
            if done > p.payload.size {
                return Err(err("Unduhan melebihi ukuran bertanda tangan"));
            }
            hash.update(&bytes);
            file.write_all(&bytes).await?;
            if let Some(current) = state.update.lock().unwrap().as_mut().filter(|c| c.id == id) {
                current.done = done;
            }
        }
        if done != p.payload.size
            || format!("{:x}", hash.finalize()) != p.payload.sha256.to_lowercase()
        {
            return Err(err("Checksum paket tidak cocok; paket dihapus"));
        }
        file.sync_all().await?;
        drop(file);
        let check = tokio::fs::read(&tmp).await?;
        verify_installer_bytes(&check, &p.payload)?;
        w.check()?;
        if key(&config::load::<Settings>(&state.data_dir, "updater")?) != p.config_hash {
            return Err(err("Sumber rilis berubah"));
        }
        tokio::fs::rename(&tmp, &final_path).await?;
        Ok::<(), ApiError>(())
    };
    let result =
        tokio::select! {_=p.cancel.cancelled()=>Err(err("Unduhan dibatalkan")),r=operation=>r};
    if result.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    if let Some(current) = state.update.lock().unwrap().as_mut().filter(|c| c.id == id) {
        match &result {
            Ok(()) => {
                current.state = "ready".into();
                current.file = Some(final_path);
            }
            Err(e) => {
                current.state = "error".into();
                current.error = Some(e.message.clone());
            }
        }
    }
    result
}
#[tauri::command]
pub fn update_cancel(state: State<'_, Runtime>) -> ApiResult<()> {
    state.work()?;
    if let Some(p) = state.update.lock().unwrap().as_ref() {
        p.cancel.cancel();
    }
    Ok(())
}
#[tauri::command]
pub async fn update_install(
    app: tauri::AppHandle,
    state: State<'_, Runtime>,
    id: String,
) -> ApiResult<()> {
    let _life = state.lifecycle.lock().await;
    let w = state.work()?;
    if !w.opening.lock().unwrap().is_empty()
        || !w.terminals.lock().unwrap().is_empty()
        || !w.sftp.lock().unwrap().is_empty()
        || !w.transfers.lock().unwrap().is_empty()
        || !w.db_sessions.lock().unwrap().is_empty()
        || !w.forwards.lock().unwrap().is_empty()
        || !w.monitors.lock().unwrap().is_empty()
    {
        return Err(err(
            "Tutup terminal, SFTP, database, monitor dan tunnel sebelum memasang pembaruan",
        ));
    }
    let p = state
        .update
        .lock()
        .unwrap()
        .as_ref()
        .filter(|p| p.id == id && p.state == "ready")
        .cloned()
        .ok_or_else(|| err("Unduh dan verifikasi paket dahulu"))?;
    let settings: Settings = config::load(&state.data_dir, "updater")?;
    if key(&settings) != p.config_hash {
        return Err(err("Kepercayaan sumber berubah; periksa ulang pembaruan"));
    }
    let path = std::fs::canonicalize(p.file.ok_or_else(|| err("Paket tidak tersedia"))?)?;
    if !path.starts_with(std::fs::canonicalize(state.data_dir.join("updates"))?) {
        return Err(err("Lokasi paket tidak valid"));
    }
    let bytes = tokio::fs::read(&path).await?;
    if bytes.len() as u64 != p.payload.size
        || format!("{:x}", Sha256::digest(&bytes)) != p.payload.sha256.to_lowercase()
    {
        return Err(err("Paket berubah setelah diverifikasi"));
    }
    verify_installer_bytes(&bytes, &p.payload)?;
    let _ = app;
    // Buka pengelola paket / folder unduhan .deb secara aman lewat xdg-open
    if let Some(parent) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
    Ok(())
}
#[tauri::command]
pub async fn release_config_export(state: State<'_, Runtime>, config: Value) -> ApiResult<bool> {
    state.work()?;
    let Some(f) = rfd::AsyncFileDialog::new()
        .set_title("Simpan konfigurasi build dan penandatanganan rilis")
        .set_file_name("release-config.json")
        .add_filter("JSON", &["json"])
        .save_file()
        .await
    else {
        return Ok(false);
    };
    let text =
        serde_json::to_vec_pretty(&config).map_err(|_| err("Konfigurasi rilis tidak valid"))?;
    if text.len() > 65536 {
        return Err(err("Konfigurasi terlalu besar"));
    }
    std::fs::write(f.path(), text)?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updater_url_and_pe_checks_reject_unsafe_inputs() {
        for s in [
            "http://example.org",
            "file:///C:/x",
            "https://u:pw@example.org",
            "https://example.org/#x",
        ] {
            assert!(url(s).is_err());
        }
        assert!(native_installer(b"MZ").is_err());
        assert!(url("https://example.org/releases/stable.json").is_ok());
    }
}

#[cfg(test)]
mod signature_tests {
    use super::*;
    #[test]
    fn only_signed_application_manifests_for_the_target_are_trusted() {
        use ssh_key::{HashAlg, LineEnding, PrivateKey};
        let k = PrivateKey::from(ssh_key::private::Ed25519Keypair::from_seed(&[61; 32]));
        let public = k.public_key().to_openssh().unwrap();
        let data = json!({"product":"id.my.elkhair.goshell","version":"0.8.3","notes":"dummy","platforms":{"linux-amd64":{"url":"https://example.test/goshell_amd64.deb","sha256":"ab".repeat(32),"size":2048}}}).to_string();
        let sig = k
            .sign("goshell-release", HashAlg::Sha512, data.as_bytes())
            .unwrap()
            .to_pem(LineEnding::LF)
            .unwrap();
        let body = json!({"manifest":data,"signature":sig}).to_string();
        assert_eq!(
            verify_manifest(&public, body.as_bytes(), "linux-amd64")
                .unwrap()
                .0
                .version,
            "0.8.3"
        );
        assert!(verify_manifest(&public, body.as_bytes(), "linux-arm64").is_err());
        let mut envelope: Value = serde_json::from_str(&body).unwrap();
        envelope["manifest"] = json!(
            envelope["manifest"]
                .as_str()
                .unwrap()
                .replace("0.8.3", "9.9.9")
        );
        assert!(verify_manifest(&public, envelope.to_string().as_bytes(), "linux-amd64").is_err());
        assert!(verify_manifest("ssh-ed25519 invalid", body.as_bytes(), "linux-amd64").is_err());
    }

    /// Envelope buatan `scripts/rilis-linux.mjs` (ssh-keygen -Y sign, kunci uji sekali pakai yang privatnya sudah dibuang)
    /// diterima updater apa adanya; byte yang diubah ditolak.
    #[test]
    fn envelope_dari_skrip_rilis_diterima_updater() {
        let public = include_str!("../tests/fixtures/kunci-rilis-uji.pub");
        let body = include_str!("../tests/fixtures/latest-linux-uji.json");
        let (m, p) = verify_manifest(public, body.as_bytes(), "linux-amd64").unwrap();
        assert_eq!(m.product, "id.my.elkhair.goshell");
        assert_eq!(m.version, "0.9.0");
        assert_eq!(p.url, "https://contoh.test/rilis/linux/GoShell_0.9.0_amd64.deb");
        assert_eq!(p.size, 2048);
        let tampered = body.replace("fixture uji", "fixture ujI");
        assert!(verify_manifest(public, tampered.as_bytes(), "linux-amd64").is_err());
    }
}

fn verify_installer_bytes(bytes: &[u8], payload: &Payload) -> ApiResult<()> {
    if bytes.len() as u64 != payload.size
        || format!("{:x}", Sha256::digest(bytes)) != payload.sha256.to_lowercase()
    {
        return Err(err("Ukuran atau checksum paket tidak cocok"));
    }
    native_installer(bytes)
}
#[cfg(test)]
mod payload_tests {
    use super::*;
    #[test]
    fn a_changed_installer_fails_before_it_can_be_executed() {
        let mut bytes = vec![b' '; 1024];
        bytes[..8].copy_from_slice(b"!<arch>\n");
        bytes[8..21].copy_from_slice(b"debian-binary");
        let payload = Payload {
            url: "https://example.test/goshell_amd64.deb".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            size: bytes.len() as u64,
        };
        verify_installer_bytes(&bytes, &payload).unwrap();
        bytes[1000] ^= 1;
        assert!(verify_installer_bytes(&bytes, &payload).is_err());
    }
}
