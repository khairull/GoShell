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
    /// Pengguna mengatur sumber sendiri; sumber bawaan build diabaikan.
    #[serde(default)]
    pub manual: bool,
}
/// Alamat manifest rilis bawaan (`latest-linux.json`), diisi saat build lewat `GOSHELL_UPDATE_URL`.
const BUILTIN_URL: Option<&str> = option_env!("GOSHELL_UPDATE_URL");
/// Kunci publik rilis Linux (bukan rahasia). Kunci privatnya disimpan penerbit di luar repo.
const BUILTIN_KEY: &str = include_str!("../release-public-key.pub");
/// Interval pemeriksaan otomatis bawaan, sama dengan versi Windows (Store).
const BUILTIN_HOURS: u64 = 6;
fn builtin() -> Option<(&'static str, &'static str)> {
    let url = BUILTIN_URL.map(str::trim).filter(|u| !u.is_empty())?;
    let key = BUILTIN_KEY.trim();
    (!key.is_empty()).then_some((url, key))
}
/// Pengaturan yang berlaku: sumber bawaan build bila pengguna belum mengatur sendiri.
fn load_settings(data_dir: &std::path::Path) -> ApiResult<Settings> {
    let mut s: Settings = config::load(data_dir, "updater")?;
    if !s.manual
        && let Some((url, key)) = builtin()
    {
        s.url = url.into();
        s.public_key = key.into();
        s.auto_hours = BUILTIN_HOURS;
    }
    Ok(s)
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
/// Kunci `platforms` di manifest. macOS memakai satu paket universal (Apple Silicon + Intel).
fn arch() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos-universal"
    } else if cfg!(target_arch = "aarch64") {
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
    let s: Settings = load_settings(&state.data_dir)?;
    Ok(
        json!({"url":s.url,"publicKey":s.public_key,"autoHours":s.auto_hours,"lastChecked":s.last_checked,"builtin":builtin().is_some(),"manual":s.manual}),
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
            manual: true,
        },
    )
}
/// Kembali ke sumber rilis bawaan build (alamat + kunci publik + cek tiap 6 jam).
#[tauri::command]
pub fn update_use_builtin(state: State<'_, Runtime>) -> ApiResult<()> {
    state.work()?;
    if builtin().is_none() {
        return Err(err("Build ini tidak memiliki sumber rilis bawaan"));
    }
    if let Some(p) = state.update.lock().unwrap().take() {
        p.cancel.cancel();
    }
    config::save(&state.data_dir, "updater", &Settings::default())
}
/// Mulai ulang aplikasi setelah paket baru terpasang.
#[tauri::command]
pub fn update_restart(app: tauri::AppHandle) {
    app.restart();
}
#[tauri::command]
pub async fn update_check(state: State<'_, Runtime>, automatic: Option<bool>) -> ApiResult<Value> {
    let w = state.work()?;
    let s: Settings = load_settings(&state.data_dir)?;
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
    let mut latest: Settings = load_settings(&state.data_dir)?;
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
/// Akhiran berkas paket yang diunduh.
const PACKAGE_EXT: &str = if cfg!(target_os = "macos") {
    "app.tar.gz"
} else {
    "deb"
};
/// macOS: paket pembaruan = `GoShell.app` dalam arsip tar+gzip (diawali magic gzip `1f 8b`). Isinya diperiksa lagi
/// sesudah diekstrak (`macos_install`).
#[cfg(target_os = "macos")]
fn native_installer(bytes: &[u8]) -> ApiResult<()> {
    if bytes.len() < 1024 || bytes[..2] != [0x1f, 0x8b] {
        return Err(err("Paket bukan arsip aplikasi macOS (.app.tar.gz) yang valid"));
    }
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn native_installer(bytes: &[u8]) -> ApiResult<()> {
    // Paket Debian/Ubuntu (.deb) adalah arsip ar standar diawali "!<arch>\n" dan memuat debian-binary
    if bytes.len() < 128 || &bytes[..8] != b"!<arch>\n" {
        return Err(err(
            "Paket bukan berkas installer Debian/Ubuntu (.deb) yang valid",
        ));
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
    let final_path = dir.join(format!("goshell_{}_{}.{PACKAGE_EXT}", p.version, arch()));
    let operation = async {
        let settings: Settings = load_settings(&state.data_dir)?;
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
        if key(&load_settings(&state.data_dir)?) != p.config_hash {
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
) -> ApiResult<Value> {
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
    let settings: Settings = load_settings(&state.data_dir)?;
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
    #[cfg(target_os = "macos")]
    {
        let archive = path.clone();
        let result = tokio::task::spawn_blocking(move || macos_install(&archive))
            .await
            .map_err(|_| err("Pemasangan pembaruan terhenti"))??;
        if result["installed"] == true
            && let Some(p) = state.update.lock().unwrap().as_mut()
        {
            p.state = "installed".into();
        }
        return Ok(result);
    }
    #[cfg(not(target_os = "macos"))]
    {
    // Terpasang dari paket .deb (/usr/bin/goshell) dan pkexec tersedia: pasang lewat apt-get dengan otorisasi
    // administrator sistem (polkit). Selain itu (AppImage, build pengembang): buka folder paket seperti sebelumnya.
    let manual = |reason: &str| {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
        json!({"installed": false, "reason": reason, "command": format!("sudo apt install {}", shell_quote(&path))})
    };
    let Some((pkexec, apt)) = system_install_tools() else {
        return Ok(manual("bukan-deb"));
    };
    let status = tokio::process::Command::new(pkexec)
        .arg(apt)
        .args(["install", "-y", "--no-install-recommends"])
        .arg(&path)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map_err(|_| err("pkexec tidak dapat dijalankan"))?;
    match status.code() {
        Some(0) => {
            let _ = std::fs::remove_file(&path);
            if let Some(p) = state.update.lock().unwrap().as_mut() {
                p.state = "installed".into();
            }
            Ok(json!({"installed": true}))
        }
        // 126: pengguna menutup/menolak dialog otorisasi
        Some(126) => Err(err(
            "Pemasangan dibatalkan: otorisasi administrator tidak diberikan",
        )),
        // 127: tidak ada layanan/agen polkit (mis. WSL tanpa systemd) atau autentikasi gagal → pasang manual
        Some(127) => Ok(manual("tanpa-polkit")),
        _ => Err(err(
            "apt-get gagal memasang paket. Coba pasang manual dari folder unduhan.",
        )),
    }
    }
}
/// Bundle `.app` tempat aplikasi ini berjalan (`…/GoShell.app/Contents/MacOS/goshell`); `None` untuk build
/// pengembang yang tidak berjalan dari bundle.
#[cfg(target_os = "macos")]
fn macos_bundle() -> Option<PathBuf> {
    let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let macos_dir = exe.parent()?;
    let contents = macos_dir.parent()?;
    let bundle = contents.parent()?;
    (macos_dir.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}
/// Pasang `GoShell.app` dari arsip terverifikasi: ekstrak ke folder sementara di samping bundle (volume sama, jadi
/// `rename` atomik), periksa identitas bundle, tukar bundle lama ↔ baru, lalu hapus yang lama. Bila folder aplikasi
/// tidak bisa ditulis (akun standar di /Applications), folder paket dibuka untuk pemasangan manual.
#[cfg(target_os = "macos")]
fn macos_install(archive: &std::path::Path) -> ApiResult<Value> {
    use std::process::{Command, Stdio};
    let manual = |reason: &str| {
        if let Some(parent) = archive.parent() {
            let _ = Command::new("/usr/bin/open").arg(parent).spawn();
        }
        json!({"installed": false, "reason": reason, "command": format!("tar -xzf {} -C /Applications", shell_quote(archive))})
    };
    let Some(bundle) = macos_bundle() else {
        return Ok(manual("bukan-app"));
    };
    let Some(parent) = bundle.parent() else {
        return Ok(manual("bukan-app"));
    };
    let tag = uuid::Uuid::new_v4();
    let staging = parent.join(format!(".goshell-update-{tag}"));
    if std::fs::create_dir(&staging).is_err() {
        return Ok(manual("tanpa-izin-tulis"));
    }
    let fail = |msg: &str| {
        let _ = std::fs::remove_dir_all(&staging);
        Err(err(msg))
    };
    // tar bawaan macOS (bsdtar) menolak path absolut dan `..` kecuali diberi -P
    let extracted = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(&staging)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !extracted {
        return fail("Arsip pembaruan tidak dapat diekstrak");
    }
    let new_app = staging.join("GoShell.app");
    let plist = std::fs::read_to_string(new_app.join("Contents/Info.plist")).unwrap_or_default();
    let single = std::fs::read_dir(&staging).map(|d| d.count()).unwrap_or(0) == 1;
    if !single
        || !new_app.join("Contents/MacOS/goshell").is_file()
        || !plist.contains("<string>id.my.elkhair.goshell</string>")
    {
        return fail("Isi arsip pembaruan bukan aplikasi GoShell");
    }
    let old = parent.join(format!(".goshell-old-{tag}"));
    if std::fs::rename(&bundle, &old).is_err() {
        let _ = std::fs::remove_dir_all(&staging);
        return Ok(manual("tanpa-izin-tulis"));
    }
    if let Err(e) = std::fs::rename(&new_app, &bundle) {
        let _ = std::fs::rename(&old, &bundle);
        return fail(&format!("Aplikasi baru tidak dapat dipasang: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_file(archive);
    Ok(json!({"installed": true}))
}
/// Kutip path untuk perintah shell yang ditampilkan ke pengguna.
fn shell_quote(p: &std::path::Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"))
}
/// `pkexec` dan `apt-get` bila aplikasi berjalan dari paket .deb terpasang.
#[cfg(not(target_os = "macos"))]
fn system_install_tools() -> Option<(&'static str, &'static str)> {
    // Tanpa bus sistem D-Bus tidak ada polkitd, jadi pkexec pasti gagal (mis. WSL tanpa systemd)
    if !std::path::Path::new("/run/dbus/system_bus_socket").exists() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if std::env::var_os("APPIMAGE").is_some() || exe != std::path::Path::new("/usr/bin/goshell") {
        return None;
    }
    let pkexec = ["/usr/bin/pkexec", "/bin/pkexec"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())?;
    let apt = ["/usr/bin/apt-get", "/bin/apt-get"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())?;
    Some((pkexec, apt))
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
        assert_eq!(
            p.url,
            "https://contoh.test/rilis/linux/GoShell_0.9.0_amd64.deb"
        );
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
#[cfg(all(test, target_os = "macos"))]
mod macos_payload_tests {
    use super::*;
    #[test]
    fn paket_macos_harus_arsip_gzip() {
        let mut bytes = vec![0u8; 2048];
        bytes[..2].copy_from_slice(&[0x1f, 0x8b]);
        assert!(native_installer(&bytes).is_ok());
        bytes[0] = b'!';
        assert!(native_installer(&bytes).is_err());
        assert!(native_installer(&[0x1f, 0x8b]).is_err());
        assert_eq!(arch(), "macos-universal");
    }
}
#[cfg(all(test, not(target_os = "macos")))]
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

#[cfg(test)]
mod builtin_tests {
    use super::*;
    /// Kunci publik rilis yang ikut di-build harus kunci OpenSSH Ed25519 yang valid.
    #[test]
    fn kunci_publik_rilis_bawaan_valid() {
        assert!(goshell_core::release_public_key_fingerprint(BUILTIN_KEY.trim()).is_ok());
    }
    /// Sumber yang diatur pengguna (`manual`) tidak pernah ditimpa sumber bawaan build.
    #[test]
    fn sumber_manual_tidak_ditimpa_bawaan() {
        let dir = std::env::temp_dir().join(format!("goshell-upd-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mine = Settings {
            url: "https://contoh.test/milikku.json".into(),
            public_key: "ssh-ed25519 AAAA".into(),
            auto_hours: 24,
            last_checked: 0,
            manual: true,
        };
        config::save(&dir, "updater", &mine).unwrap();
        let s = load_settings(&dir).unwrap();
        assert_eq!(
            (s.url.as_str(), s.auto_hours),
            ("https://contoh.test/milikku.json", 24)
        );
        // Belum diatur: bawaan berlaku hanya bila build punya GOSHELL_UPDATE_URL
        config::save(&dir, "updater", &Settings::default()).unwrap();
        let s = load_settings(&dir).unwrap();
        assert_eq!(s.url.is_empty(), builtin().is_none());
        if builtin().is_some() {
            assert_eq!(s.auto_hours, BUILTIN_HOURS);
        }
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    #[test]
    fn perintah_manual_mengutip_path_dengan_aman() {
        let p = std::path::Path::new("/home/a b/it's/goshell_0.8.4_linux-amd64.deb");
        assert_eq!(
            shell_quote(p),
            "'/home/a b/it'\\''s/goshell_0.8.4_linux-amd64.deb'"
        );
    }
}
