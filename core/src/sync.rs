//! Sinkronisasi vault terenkripsi ke GoCloud (Nextcloud, WebDAV) dan/atau Google Drive (appDataFolder).
//! Dipindah dari app Windows agar Windows, Android, dan macOS memakai logika yang sama
//! (docs/RANCANGAN-ANDROID.md §4.4, docs/RANCANGAN.md §9a).
//!
//! - Yang dikirim hanya blob vault terenkripsi apa adanya.
//! - Kredensial (app password Nextcloud, token Google) **tidak** disimpan core: app menyimpannya di penyimpanan
//!   aman platform (DPAPI / Android Keystore) dan memberikannya per panggilan.
//! - Nextcloud: Login Flow v2 (halaman login & polling wajib di server yang sama), unggah dengan
//!   `If-Match`/`If-None-Match` agar tidak menimpa perubahan perangkat lain.
//! - Google: app menangani OAuth (PKCE + state) dan memberi access token yang masih berlaku.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, StatusCode, Url};

use crate::vault::Vault;
use crate::CoreError;

const FOLDER: &str = "GoShell";
const FILE_NAME: &str = "vault.goshell";
const USER_AGENT: &str = concat!("GoShell/", env!("CARGO_PKG_VERSION"));

/// Akun GoCloud/Nextcloud hasil Login Flow v2. Simpan di penyimpanan aman platform.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NextcloudAccount {
    /// URL server yang sudah dinormalkan, mis. `https://gocloud.gorontaloprov.go.id`
    pub server: String,
    pub login_name: String,
    /// App password khusus GoShell (bisa dicabut dari Nextcloud → Settings → Security).
    pub app_password: String,
}

/// Langkah 1 Login Flow v2: app membuka `login_url` di browser lalu memanggil
/// [`nextcloud_login_poll`] berkala (mis. tiap 2 detik, maks. 20 menit).
#[derive(Debug, Clone, uniffi::Record)]
pub struct NextcloudLoginStart {
    pub server: String,
    pub login_url: String,
    pub poll_endpoint: String,
    pub poll_token: String,
}

/// Tempat salinan vault.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum CloudProvider {
    Nextcloud { account: NextcloudAccount },
    GoogleDrive { access_token: String },
}

/// Ringkasan satu kali sync.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    /// Ada data dari cloud yang masuk ke vault lokal (app perlu memuat ulang daftar host, dsb.).
    pub local_changed: bool,
    /// Nama penyedia yang menerima unggahan.
    pub pushed: Vec<String>,
}

fn cloud_err<E: std::fmt::Display + 'static>(e: E) -> CoreError {
    // Error jaringan reqwest hanya berbunyi "error sending request for url (...)"; penyebab sebenarnya
    // (DNS, TLS/sertifikat, koneksi ditolak, timeout) ada di rantai `source()` — tampilkan juga.
    let any: &dyn std::any::Any = &e;
    if let Some(re) = any.downcast_ref::<reqwest::Error>() {
        let mut msg = re.to_string();
        let mut src = std::error::Error::source(re);
        while let Some(s) = src {
            let t = s.to_string();
            if !msg.contains(&t) {
                msg.push_str(" → ");
                msg.push_str(&t);
            }
            src = s.source();
        }
        return CoreError::Cloud { msg };
    }
    CoreError::Cloud { msg: e.to_string() }
}

fn http() -> Result<reqwest::Client, CoreError> {
    reqwest::Client::builder()
        .use_preconfigured_tls(crate::tls::client_config(true, None).map_err(cloud_err)?)
        // Jangan ikuti redirect: kredensial Basic/Bearer tidak boleh terbawa ke alamat lain
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
        .map_err(cloud_err)
}

/// Profil ringkas akun Nextcloud (nama lengkap & email) dari OCS API.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct NextcloudProfile {
    pub display_name: String,
    pub email: String,
}

/// Encode komponen path/form (RFC 3986 unreserved dibiarkan).
pub(crate) fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o += &format!("%{b:02X}");
        }
    }
    o
}

fn is_local(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
}

// ---------------------------------------------------------------- Nextcloud

/// Normalkan & validasi alamat server: wajib https (http hanya untuk localhost/127.0.0.1, uji),
/// tanpa kredensial di URL, tanpa `/index.php` atau `/login`.
#[uniffi::export]
pub fn nextcloud_normalize_server(input: String) -> Result<String, CoreError> {
    let mut s = input.trim().trim_end_matches('/').to_string();
    if !s.contains("://") {
        s = format!("https://{s}");
    }
    let invalid = || CoreError::Invalid { msg: "Alamat server Nextcloud tidak valid".into() };
    let u = Url::parse(&s).map_err(|_| invalid())?;
    let host = u.host_str().filter(|h| !h.is_empty()).ok_or_else(invalid)?.to_string();
    if !(u.scheme() == "https" || (u.scheme() == "http" && is_local(&host))) {
        return Err(CoreError::Invalid { msg: "Server Nextcloud wajib memakai HTTPS".into() });
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(CoreError::Invalid { msg: "Jangan sertakan username/password di alamat server".into() });
    }
    let mut path = u.path().trim_end_matches('/').to_string();
    for cut in ["/index.php", "/login"] {
        if let Some(i) = path.to_lowercase().find(cut) {
            path.truncate(i);
        }
    }
    let authority = match u.port() {
        Some(p) => format!("{host}:{p}"),
        None => host,
    };
    Ok(format!("{}://{authority}{path}", u.scheme()))
}

/// `url` berada di bawah `server` (skema, host, port, dan path dasar sama) — bukan sekadar awalan string,
/// karena `https://cloud.x` juga awalan dari `https://cloud.x.evil.com`.
fn same_server(url: &str, server: &str) -> bool {
    let (Ok(u), Ok(s)) = (Url::parse(url), Url::parse(server)) else { return false };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    let same_origin = u.scheme() == s.scheme()
        && u.host_str().map(str::to_lowercase) == s.host_str().map(str::to_lowercase)
        && u.port_or_known_default() == s.port_or_known_default();
    let base = format!("{}/", s.path().trim_end_matches('/')).to_lowercase();
    same_origin && u.path().to_lowercase().starts_with(&base)
}

/// Mulai Login Flow v2.
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_login_start(server_input: String) -> Result<NextcloudLoginStart, CoreError> {
    let server = nextcloud_normalize_server(server_input)?;
    let r = http()?.post(format!("{server}/index.php/login/v2")).send().await.map_err(cloud_err)?;
    if !r.status().is_success() {
        return Err(cloud_err(format!(
            "Server tidak mendukung login aplikasi (HTTP {}). Pastikan alamatnya server Nextcloud.",
            r.status().as_u16()
        )));
    }
    let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
    let s = |p: &str| v.pointer(p).and_then(|x| x.as_str()).map(str::to_string).ok_or_else(|| cloud_err("respons login tidak lengkap"));
    let (login_url, poll_endpoint, poll_token) = (s("/login")?, s("/poll/endpoint")?, s("/poll/token")?);
    if !same_server(&login_url, &server) || !same_server(&poll_endpoint, &server) {
        return Err(cloud_err("Respons login tidak berasal dari server yang sama"));
    }
    Ok(NextcloudLoginStart { server, login_url, poll_endpoint, poll_token })
}

/// Langkah 2: `None` = pengguna belum menyelesaikan login di browser.
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_login_poll(start: NextcloudLoginStart) -> Result<Option<NextcloudAccount>, CoreError> {
    if !same_server(&start.poll_endpoint, &start.server) {
        return Err(cloud_err("endpoint polling tidak berasal dari server yang sama"));
    }
    let r = http()?
        .post(&start.poll_endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(format!("token={}", enc(&start.poll_token)))
        .send()
        .await
        .map_err(cloud_err)?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(cloud_err(format!("Login Nextcloud gagal (HTTP {})", r.status().as_u16())));
    }
    let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
    // App password hanya dipakai untuk server yang dipilih pengguna, bukan alamat lain dari respons
    let returned = nextcloud_normalize_server(v["server"].as_str().unwrap_or(&start.server).to_string())?;
    if !returned.eq_ignore_ascii_case(&start.server) {
        return Err(cloud_err(format!("Server mengembalikan alamat lain ({returned}); login dibatalkan")));
    }
    let field = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| cloud_err(format!("{k} kosong")));
    let account = NextcloudAccount { server: start.server, login_name: field("loginName")?, app_password: field("appPassword")? };
    crate::audit::record("sync.login", &nc_label(&account), "GoCloud (Nextcloud Login Flow v2)", true);
    Ok(Some(account))
}

/// Cabut app password di server (best effort dari sisi app: hapus juga kredensial lokal apa pun hasilnya).
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_revoke(account: NextcloudAccount) -> Result<(), CoreError> {
    let r = nc_req(&account, Method::DELETE, format!("{}/ocs/v2.php/core/apppassword", account.server))?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(cloud_err)?;
    crate::audit::record("sync.disconnect", &nc_label(&account), "GoCloud: app password dicabut", r.status().is_success());
    if !r.status().is_success() && r.status() != StatusCode::UNAUTHORIZED {
        return Err(cloud_err(format!("pencabutan app password gagal (HTTP {})", r.status().as_u16())));
    }
    Ok(())
}

fn nc_label(a: &NextcloudAccount) -> String {
    let host = Url::parse(&a.server).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    format!("{} @ {host}", a.login_name)
}

/// Ambil nama lengkap (`displayname`) dan `email` akun Nextcloud lewat OCS API.
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_user_profile(account: NextcloudAccount) -> Result<NextcloudProfile, CoreError> {
    let url = format!("{}/ocs/v2.php/cloud/user?format=json", account.server.trim_end_matches('/'));
    let r = nc_req(&account, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(cloud_err)?;
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth { provider: "Nextcloud".into() });
    }
    if !r.status().is_success() {
        return Err(cloud_err(format!("Nextcloud profil gagal (HTTP {})", r.status().as_u16())));
    }
    let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
    let data = &v["ocs"]["data"];
    let display_name = data["displayname"]
        .as_str()
        .or_else(|| data["display-name"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let email = data["email"].as_str().unwrap_or("").trim().to_string();
    Ok(NextcloudProfile { display_name, email })
}

pub(crate) fn nc_req(a: &NextcloudAccount, m: Method, url: String) -> Result<reqwest::RequestBuilder, CoreError> {
    // Kredensial hanya dikirim ke server akun itu sendiri
    if !same_server(&url, &a.server) {
        return Err(cloud_err("alamat tujuan bukan server akun"));
    }
    Ok(http()?.request(m, url).basic_auth(&a.login_name, Some(&a.app_password)))
}

fn nc_dir(a: &NextcloudAccount) -> String {
    format!("{}/remote.php/dav/files/{}/{FOLDER}", a.server, enc(&a.login_name))
}

// ---------------------------------------------------------------- Penyedia umum

/// Ringkas error Google API (`{"error":{"message":..,"errors":[{"reason":..}],"details":[{"reason":..}]}}`) jadi
/// "alasan — pesan" pendek, plus petunjuk untuk penyebab yang paling sering.
fn google_error_detail(body: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let e = &v["error"];
    let reason = e["errors"][0]["reason"]
        .as_str()
        .or_else(|| e["details"].as_array()?.iter().find_map(|d| d["reason"].as_str()))
        .or_else(|| e["status"].as_str());
    let msg: String = e["message"].as_str().unwrap_or("").chars().take(200).collect();
    let hint = match reason {
        Some("accessNotConfigured" | "SERVICE_DISABLED") => " — aktifkan Google Drive API di project OAuth (Google Cloud Console)",
        Some("insufficientPermissions" | "ACCESS_TOKEN_SCOPE_INSUFFICIENT") => {
            " — izin Google Drive tidak diberikan saat login; putuskan lalu hubungkan lagi dan centang izin Drive"
        }
        _ => "",
    };
    match (reason, msg.is_empty()) {
        (None, true) => None,
        (Some(r), true) => Some(format!("{r}{hint}")),
        (None, false) => Some(msg),
        (Some(r), false) => Some(format!("{r}: {msg}{hint}")),
    }
}

// ---------------------------------------------------------------- Google Drive: vault.goshell + snapshot Linux
//
// Windows/Android menyimpan satu berkas `vault.goshell` di appDataFolder dan menimpanya (PATCH, ID tetap). Core Linux
// menulis snapshot tak berubah `goshell-vault-<uuid>.goshell` dengan induk di `description`
// (`{"goshell":1,"parents":[id..]}`), lalu ikut menimpa `vault.goshell` (goshell-linux docs/USULAN-CORE-BERSAMA-L5.md §3).
// Langkah 2: sebelum menimpa `vault.goshell`, core ini juga mengunduh & menggabungkan semua *head* snapshot (snapshot
// yang tidak dirujuk sebagai induk snapshot lain), supaya unggahan Linux yang belum sempat (atau bersamaan) menimpa
// `vault.goshell` tidak hilang. Snapshot hanya dibaca: tidak pernah ditulis atau dihapus dari Windows/Android.

const SNAPSHOT_PREFIX: &str = "goshell-vault-";
const SNAPSHOT_SUFFIX: &str = ".goshell";
/// Batas riwayat Drive yang mau dibaca (sama dengan core Linux).
const DRIVE_MAX_FILES: usize = 4096;
const DRIVE_MAX_HEADS: usize = 32;

fn drive_base() -> String {
    #[cfg(test)]
    {
        if let Some(s) = DRIVE_TEST_BASE.lock().unwrap().as_ref() {
            return s.clone();
        }
    }
    "https://www.googleapis.com".into()
}

#[cfg(test)]
static DRIVE_TEST_BASE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Satu berkas vault di Drive. `modified` = `modifiedTime` RFC 3339 UTC (urut leksikografis = urut waktu).
#[derive(Debug, Clone, PartialEq, Eq)]
struct DriveFile {
    id: String,
    modified: String,
}

/// `description` snapshot Linux.
#[derive(serde::Deserialize)]
struct SnapshotGraph {
    goshell: u8,
    parents: Vec<String>,
}

/// Pilah daftar berkas appDataFolder: `vault.goshell` terbaru (yang ditimpa) dan head snapshot (terbaru dulu).
/// Graf snapshot yang tidak valid ditolak (sama dengan core Linux) agar tidak ada salinan yang dilewati diam-diam.
fn drive_layout(files: &[serde_json::Value]) -> Result<(Option<DriveFile>, Vec<DriveFile>), CoreError> {
    let invalid = || cloud_err("Google Drive: graf snapshot vault tidak valid");
    let mut legacy: Option<DriveFile> = None;
    let mut snapshots: Vec<(DriveFile, Vec<String>)> = Vec::new();
    for f in files {
        let name = f["name"].as_str().unwrap_or("");
        let is_legacy = name == FILE_NAME;
        if !is_legacy && !(name.starts_with(SNAPSHOT_PREFIX) && name.ends_with(SNAPSHOT_SUFFIX)) {
            continue;
        }
        let id = f["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 256)
            .ok_or_else(|| cloud_err("Google Drive: ID berkas tidak valid"))?
            .to_string();
        let file = DriveFile { id, modified: f["modifiedTime"].as_str().unwrap_or("").to_string() };
        if is_legacy {
            // Lebih dari satu vault.goshell (dua perangkat membuat bersamaan): pakai yang terbaru, seperti sebelumnya
            if legacy.as_ref().is_none_or(|l| file.modified > l.modified || (file.modified == l.modified && file.id < l.id)) {
                legacy = Some(file);
            }
            continue;
        }
        let g: SnapshotGraph = serde_json::from_str(f["description"].as_str().unwrap_or("")).map_err(|_| invalid())?;
        if g.goshell != 1 || g.parents.len() > DRIVE_MAX_HEADS || g.parents.iter().any(|p| p.len() > 255 || *p == file.id) {
            return Err(invalid());
        }
        snapshots.push((file, g.parents));
    }
    if snapshots.len() > DRIVE_MAX_FILES {
        return Err(cloud_err("Google Drive: riwayat snapshot terlalu besar — bersihkan riwayat lama dari GoShell Linux"));
    }
    let parents: std::collections::HashSet<&str> = snapshots.iter().flat_map(|(_, p)| p.iter().map(String::as_str)).collect();
    let mut heads: Vec<DriveFile> = snapshots.iter().filter(|(f, _)| !parents.contains(f.id.as_str())).map(|(f, _)| f.clone()).collect();
    if (!snapshots.is_empty() && heads.is_empty()) || heads.len() > DRIVE_MAX_HEADS {
        return Err(cloud_err("Google Drive: terlalu banyak cabang snapshot vault — sinkronkan dulu dari GoShell Linux"));
    }
    heads.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.id.cmp(&b.id)));
    Ok((legacy, heads))
}

/// Penanda salinan di cloud: ETag (Nextcloud), atau `vault.goshell` + head snapshot (Drive).
#[derive(Debug, Clone)]
enum Remote {
    Nextcloud { etag: Option<String> },
    Drive { legacy: Option<DriveFile>, snapshots: Vec<DriveFile> },
}

impl CloudProvider {
    fn name(&self) -> &'static str {
        match self {
            CloudProvider::Nextcloud { .. } => "GoCloud",
            CloudProvider::GoogleDrive { .. } => "Google Drive",
        }
    }

    fn label(&self) -> String {
        match self {
            CloudProvider::Nextcloud { account } => nc_label(account),
            CloudProvider::GoogleDrive { .. } => "Google Drive".into(),
        }
    }

    /// Periksa status respons. Saat gagal, badan respons dibaca supaya alasan dari Google Drive ikut di pesan
    /// (mis. `accessNotConfigured` = Drive API belum diaktifkan di project OAuth, `insufficientPermissions` =
    /// izin Drive tidak dicentang saat login). Mengembalikan respons utuh bila sukses.
    async fn check(&self, r: reqwest::Response, what: &str) -> Result<reqwest::Response, CoreError> {
        let status = r.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(CoreError::CloudAuth { provider: self.name().into() });
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            let secs = r
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(180)
                .clamp(60, 1800);
            // Core Android belum punya varian `RateLimited` (Windows): pesan yang sama lewat `Cloud`.
            return Err(CoreError::Cloud {
                msg: format!("{} membatasi permintaan sementara (HTTP 429). Coba lagi dalam {secs} detik.", self.name()),
            });
        }
        if status.is_success() {
            return Ok(r);
        }
        let detail = match self {
            CloudProvider::GoogleDrive { .. } => r.bytes().await.ok().and_then(|b| google_error_detail(&b)),
            CloudProvider::Nextcloud { .. } => None,
        };
        Err(cloud_err(match detail {
            Some(d) => format!("{}: {what} gagal (HTTP {}: {d})", self.name(), status.as_u16()),
            None => format!("{}: {what} gagal (HTTP {})", self.name(), status.as_u16()),
        }))
    }

    async fn find(&self) -> Result<Option<Remote>, CoreError> {
        match self {
            CloudProvider::Nextcloud { account } => {
                let r = nc_req(account, Method::HEAD, format!("{}/{FILE_NAME}", nc_dir(account)))?.send().await.map_err(cloud_err)?;
                if r.status() == StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                let r = self.check(r, "cek vault").await?;
                let etag = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
                Ok(Some(Remote::Nextcloud { etag }))
            }
            CloudProvider::GoogleDrive { access_token } => {
                // Semua berkas appDataFolder milik GoShell (vault.goshell + snapshot Linux), per halaman
                let mut files: Vec<serde_json::Value> = Vec::new();
                let mut page = String::new();
                loop {
                    let url = format!(
                        "{}/drive/v3/files?spaces=appDataFolder&q={}&fields=nextPageToken,files(id,name,description,modifiedTime)&pageSize=1000{}",
                        drive_base(),
                        enc("trashed = false"),
                        if page.is_empty() { String::new() } else { format!("&pageToken={}", enc(&page)) }
                    );
                    let r = http()?.get(url).bearer_auth(access_token).send().await.map_err(cloud_err)?;
                    let r = self.check(r, "cek vault").await?;
                    let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
                    files.extend(v["files"].as_array().ok_or_else(|| cloud_err("Google Drive: daftar berkas tidak valid"))?.iter().cloned());
                    if files.len() > DRIVE_MAX_FILES + 16 {
                        return Err(cloud_err("Google Drive: riwayat snapshot terlalu besar — bersihkan riwayat lama dari GoShell Linux"));
                    }
                    let next = v["nextPageToken"].as_str().unwrap_or("");
                    if next.is_empty() {
                        break;
                    }
                    if next == page || next.len() > 4096 {
                        return Err(cloud_err("Google Drive: halaman daftar berkas tidak valid"));
                    }
                    page = next.to_string();
                }
                let (legacy, snapshots) = drive_layout(&files)?;
                Ok((legacy.is_some() || !snapshots.is_empty()).then_some(Remote::Drive { legacy, snapshots }))
            }
        }
    }

    /// Unduh salinan utama: berkas Nextcloud, atau `vault.goshell` (bila belum ada: snapshot head terbaru).
    async fn download(&self, remote: &Remote) -> Result<Vec<u8>, CoreError> {
        match (self, remote) {
            (CloudProvider::Nextcloud { account }, Remote::Nextcloud { .. }) => {
                let r = nc_req(account, Method::GET, format!("{}/{FILE_NAME}", nc_dir(account)))?.send().await.map_err(cloud_err)?;
                let r = self.check(r, "unduh vault").await?;
                Ok(r.bytes().await.map_err(cloud_err)?.to_vec())
            }
            (CloudProvider::GoogleDrive { .. }, Remote::Drive { legacy, snapshots }) => {
                let file = legacy.as_ref().or(snapshots.first()).ok_or_else(|| cloud_err("salinan vault kosong"))?;
                self.drive_download(file).await
            }
            _ => Err(cloud_err("salinan vault tidak cocok dengan penyedia")),
        }
    }

    async fn drive_download(&self, file: &DriveFile) -> Result<Vec<u8>, CoreError> {
        let CloudProvider::GoogleDrive { access_token } = self else {
            return Err(cloud_err("salinan vault tidak cocok dengan penyedia"));
        };
        let r = http()?
            .get(format!("{}/drive/v3/files/{}?alt=media", drive_base(), enc(&file.id)))
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(cloud_err)?;
        let r = self.check(r, "unduh vault").await?;
        Ok(r.bytes().await.map_err(cloud_err)?.to_vec())
    }

    /// Unggah. `Err(SyncConflict)` bila salinan di server berubah sejak `replacing` dibaca (Nextcloud).
    async fn upload(&self, blob: Vec<u8>, replacing: Option<&Remote>) -> Result<(), CoreError> {
        match self {
            CloudProvider::Nextcloud { account } => {
                let mk = nc_req(account, Method::from_bytes(b"MKCOL").unwrap(), nc_dir(account))?.send().await.map_err(cloud_err)?;
                // 201 dibuat, 405 sudah ada
                if mk.status() == StatusCode::UNAUTHORIZED {
                    return Err(CoreError::CloudAuth { provider: self.name().into() });
                }
                let mut req = nc_req(account, Method::PUT, format!("{}/{FILE_NAME}", nc_dir(account)))?
                    .header("Content-Type", "application/octet-stream")
                    .body(blob);
                req = match replacing {
                    Some(Remote::Nextcloud { etag: Some(tag) }) => req.header("If-Match", tag),
                    // File baru: jangan timpa bila ternyata sudah dibuat perangkat lain
                    _ => req.header("If-None-Match", "*"),
                };
                let r = req.send().await.map_err(cloud_err)?;
                if r.status() == StatusCode::PRECONDITION_FAILED {
                    return Err(CoreError::SyncConflict);
                }
                self.check(r, "unggah vault").await.map(|_| ())
            }
            CloudProvider::GoogleDrive { access_token } => {
                // Hanya vault.goshell yang ditulis; snapshot Linux tidak pernah disentuh
                if let Some(Remote::Drive { legacy: Some(file), .. }) = replacing {
                    let r = http()?
                        .patch(format!("{}/upload/drive/v3/files/{}?uploadType=media", drive_base(), enc(&file.id)))
                        .bearer_auth(access_token)
                        .header("Content-Type", "application/octet-stream")
                        .body(blob.clone())
                        .send()
                        .await
                        .map_err(cloud_err)?;
                    // Dihapus perangkat lain di sela daftar & tulis → buat baru
                    if r.status() != StatusCode::NOT_FOUND {
                        return self.check(r, "unggah vault").await.map(|_| ());
                    }
                }
                let boundary = format!("goshell-{}", uuid::Uuid::new_v4().simple());
                let mut body = format!(
                    "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{{\"name\":\"{FILE_NAME}\",\"parents\":[\"appDataFolder\"]}}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .into_bytes();
                body.extend_from_slice(&blob);
                body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                let r = http()?
                    .post(format!("{}/upload/drive/v3/files?uploadType=multipart", drive_base()))
                    .bearer_auth(access_token)
                    .header("Content-Type", format!("multipart/related; boundary={boundary}"))
                    .body(body)
                    .send()
                    .await
                    .map_err(cloud_err)?;
                self.check(r, "unggah vault").await.map(|_| ())
            }
        }
    }
}

// ---------------------------------------------------------------- Sync vault

/// Perangkat baru: unduh salinan vault (terenkripsi) sebelum ada vault lokal. `None` = belum ada salinan.
/// App menulis blob ke file vault lalu `Vault::unlock` dengan master password.
#[uniffi::export(async_runtime = "tokio")]
pub async fn cloud_fetch_vault(provider: CloudProvider) -> Result<Option<Vec<u8>>, CoreError> {
    let Some(remote) = provider.find().await? else { return Ok(None) };
    let blob = provider.download(&remote).await?;
    // Pastikan memang vault GoShell sebelum ditulis ke disk
    crate::crypto::read_header(&blob)?;
    crate::audit::record("sync.restore", &provider.label(), provider.name(), true);
    Ok(Some(blob))
}

#[uniffi::export(async_runtime = "tokio")]
impl Vault {
    /// Sync ke semua penyedia: unduh & gabungkan salinan dari tiap penyedia, lalu unggah hasil gabungan ke
    /// penyedia yang tertinggal. Bila salinan Nextcloud berubah di tengah jalan (412), sync diulang sekali.
    ///
    /// Error khusus: `KeyMismatch` (master password diganti di perangkat lain → minta password baru, `adopt_remote`),
    /// `CloudAuth` (login penyedia itu habis → login ulang), `VaultTooNew` (perbarui app).
    pub async fn sync(self: Arc<Self>, providers: Vec<CloudProvider>) -> Result<SyncReport, CoreError> {
        match self.sync_once(&providers).await {
            Err(CoreError::SyncConflict) => self.sync_once(&providers).await,
            other => other,
        }
    }

    /// Ganti master password dengan aman saat sync aktif, dalam satu langkah:
    /// 1. unduh & gabungkan salinan tiap penyedia (dengan kunci lama) — ETag-nya dicatat;
    /// 2. ganti master password vault lokal;
    /// 3. unggah vault berkunci baru dengan `If-Match` ETag tadi. Bila salinan berubah dari perangkat lain di sela
    ///    langkah 1–3 (412), salinan terbaru diunduh, digabung memakai kunci LAMA, lalu diunggah ulang (maks. 3×).
    /// Tidak ada perubahan perangkat lain yang tertimpa diam-diam. (Google Drive: unggahan tanpa ETag.)
    /// `KeyMismatch` di langkah 1 = password sudah diganti di perangkat lain → ganti dibatalkan.
    pub async fn change_password_synced(
        self: Arc<Self>,
        old_password: String,
        new_password: String,
        providers: Vec<CloudProvider>,
    ) -> Result<SyncReport, CoreError> {
        self.change_password_synced_with(old_password, new_password, providers, async {}).await
    }
}

impl Vault {
    /// Inti [`Vault::change_password_synced`]; `between` dijalankan di antara langkah 1 dan 3 (untuk tes konflik).
    #[doc(hidden)]
    pub async fn change_password_synced_with(
        self: Arc<Self>,
        old_password: String,
        new_password: String,
        providers: Vec<CloudProvider>,
        between: impl std::future::Future<Output = ()>,
    ) -> Result<SyncReport, CoreError> {
        // 1. Gabung semua salinan (Drive: juga head snapshot) dengan kunci lama, catat handle/ETag yang terlihat
        let mut local_changed = false;
        let mut seen: Vec<Option<Remote>> = Vec::new();
        for p in &providers {
            let remote = p.find().await?;
            if let Some(r) = &remote {
                local_changed |= self.pull_all(p, r).await?.0;
            }
            seen.push(remote);
        }
        // 2. Ganti password lokal; kunci lama ditahan untuk menggabung salinan yang masuk belakangan
        let old = self.change_password_keep_old(old_password, new_password)?;
        between.await;
        // 3. Unggah dengan If-Match; konflik → gabung salinan terbaru (kunci lama) lalu ulangi
        let mut pushed = Vec::new();
        for (p, mut remote) in providers.iter().zip(seen) {
            let mut attempts = 0;
            loop {
                match p.upload(self.encrypted_blob()?, remote.as_ref()).await {
                    Ok(()) => {
                        crate::audit::record("sync.push", &p.label(), &format!("{}: vault dengan kunci baru", p.name()), true);
                        pushed.push(p.name().to_string());
                        break;
                    }
                    Err(CoreError::SyncConflict) if attempts < 3 => {
                        attempts += 1;
                        remote = p.find().await?;
                        if let Some(r) = &remote {
                            let blob = p.download(r).await?;
                            let out = match self.merge_remote_old_key(&old, blob.clone()) {
                                // Salinan sudah berkunci baru (mis. unggahan sebelumnya sempat masuk) → gabung biasa
                                Err(CoreError::KeyMismatch) => self.merge_remote(blob)?,
                                other => other?,
                            };
                            local_changed |= out.local_changed;
                            crate::audit::record("sync.pull", &p.label(), &format!("{}: perubahan perangkat lain digabung saat ganti password", p.name()), true);
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(SyncReport { local_changed, pushed })
    }
}

impl Vault {
    /// Unduh & gabungkan semua salinan satu penyedia. Hasil: (vault lokal berubah, salinan utama yang nanti ditimpa).
    /// Salinan utama = berkas Nextcloud / `vault.goshell`; `None` bila Drive hanya berisi snapshot Linux.
    ///
    /// Snapshot Linux yang tidak cocok kuncinya (`KeyMismatch`) dilewati hanya bila **lebih tua** dari `vault.goshell`
    /// yang baru saja berhasil digabung: itu snapshot berkunci lama yang tertinggal setelah master password diganti
    /// (perubahannya sudah digabung saat ganti password). Snapshot berkunci lain yang lebih baru tetap jadi `KeyMismatch`
    /// (password diganti di perangkat Linux).
    async fn pull_all(&self, p: &CloudProvider, remote: &Remote) -> Result<(bool, Option<Vec<u8>>), CoreError> {
        let (main, snapshots, legacy_modified) = match remote {
            Remote::Nextcloud { .. } => (Some(p.download(remote).await?), &[][..], None),
            Remote::Drive { legacy, snapshots } => match legacy {
                Some(f) => (Some(p.drive_download(f).await?), snapshots.as_slice(), Some(f.modified.as_str())),
                None => (None, snapshots.as_slice(), None),
            },
        };
        let mut changed = false;
        if let Some(blob) = &main {
            changed |= self.merge_remote(blob.clone())?.local_changed;
        }
        let mut merged_snapshots = 0;
        for s in snapshots {
            let blob = p.drive_download(s).await?;
            match self.merge_remote(blob) {
                Ok(out) => {
                    changed |= out.local_changed;
                    merged_snapshots += 1;
                }
                Err(CoreError::KeyMismatch) if legacy_modified.is_some_and(|m| s.modified.as_str() < m) => {
                    crate::audit::record(
                        "sync.pull",
                        &p.label(),
                        &format!("{}: snapshot lama berkunci sebelumnya dilewati", p.name()),
                        true,
                    );
                }
                Err(e) => return Err(e),
            }
        }
        let note = if changed { "ada perubahan" } else { "tidak ada perubahan" };
        let detail = if merged_snapshots > 0 { format!(" (+{merged_snapshots} snapshot Linux)") } else { String::new() };
        crate::audit::record("sync.pull", &p.label(), &format!("{}: {note}{detail}", p.name()), true);
        Ok((changed, main))
    }

    async fn sync_once(&self, providers: &[CloudProvider]) -> Result<SyncReport, CoreError> {
        let mut local_changed = false;
        let mut remotes: Vec<(Option<Remote>, Option<Vec<u8>>)> = Vec::new();
        for p in providers {
            let remote = p.find().await?;
            let blob = match &remote {
                Some(r) => {
                    let (changed, main) = self.pull_all(p, r).await?;
                    local_changed |= changed;
                    main
                }
                None => None,
            };
            remotes.push((remote, blob));
        }
        let mut pushed = Vec::new();
        for (p, (remote, blob)) in providers.iter().zip(remotes) {
            // Setelah semua digabung: penyedia tertinggal bila belum punya salinan atau salinannya kurang baru
            let outdated = match &blob {
                None => true,
                Some(b) => self.merge_remote(b.clone())?.remote_outdated,
            };
            if !outdated {
                continue;
            }
            p.upload(self.encrypted_blob()?, remote.as_ref()).await?;
            crate::audit::record("sync.push", &p.label(), &format!("{}{}", p.name(), if blob.is_none() { ": salinan pertama" } else { "" }), true);
            pushed.push(p.name().to_string());
        }
        Ok(SyncReport { local_changed, pushed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisasi_server() {
        let n = |s: &str| nextcloud_normalize_server(s.into());
        assert_eq!(n("gocloud.gorontaloprov.go.id").unwrap(), "https://gocloud.gorontaloprov.go.id");
        assert_eq!(n(" https://cloud.x/nc/index.php/login/flow ").unwrap(), "https://cloud.x/nc");
        assert_eq!(n("https://cloud.x:8443/").unwrap(), "https://cloud.x:8443");
        assert_eq!(n("http://127.0.0.1:9000").unwrap(), "http://127.0.0.1:9000");
        assert!(n("http://cloud.x").is_err(), "http hanya untuk localhost");
        assert!(n("https://u:p@cloud.x").is_err(), "kredensial di URL ditolak");
        assert!(n("ftp://cloud.x").is_err());
        assert!(n("").is_err());
    }

    #[test]
    fn server_sama() {
        assert!(same_server("https://cloud.x/login/v2/flow/abc", "https://cloud.x"));
        assert!(same_server("https://CLOUD.x:443/nc/login", "https://cloud.x/nc"));
        assert!(!same_server("https://cloud.x.evil.com/login", "https://cloud.x"));
        assert!(!same_server("https://cloud.x/ncx/login", "https://cloud.x/nc"));
        assert!(!same_server("http://cloud.x/login", "https://cloud.x"));
        assert!(!same_server("https://cloud.x:8443/login", "https://cloud.x"));
        assert!(!same_server("https://a@cloud.x/login", "https://cloud.x"));
    }

    #[test]
    fn encode() {
        assert_eq!(enc("budi santoso@x"), "budi%20santoso%40x");
        assert_eq!(enc("a-b_c.d~"), "a-b_c.d~");
    }

    // ------------------------------------------------------------ Drive: vault.goshell + snapshot Linux

    use serde_json::{Value, json};
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn snap(id: &str, modified: &str, parents: &[&str]) -> Value {
        json!({"id": id, "name": format!("goshell-vault-{id}.goshell"), "modifiedTime": modified,
               "description": json!({"goshell": 1, "parents": parents}).to_string()})
    }

    fn legacy(id: &str, modified: &str) -> Value {
        json!({"id": id, "name": "vault.goshell", "modifiedTime": modified})
    }

    fn ids(v: &[DriveFile]) -> Vec<&str> {
        v.iter().map(|f| f.id.as_str()).collect()
    }

    #[test]
    fn drive_layout_head_snapshot() {
        // Dua cabang bersamaan = dua head (terbaru dulu); snapshot gabungan menutup keduanya
        let mut files = vec![snap("a", "01", &[]), snap("b", "02", &["a"]), snap("c", "03", &["a"])];
        let (l, h) = drive_layout(&files).unwrap();
        assert!(l.is_none());
        assert_eq!(ids(&h), ["c", "b"]);
        files.push(snap("d", "04", &["b", "c"]));
        assert_eq!(ids(&drive_layout(&files).unwrap().1), ["d"]);

        // vault.goshell bukan bagian graf: tetap jadi salinan utama walau snapshot lama mencatatnya sebagai induk.
        // Dari beberapa vault.goshell dipilih yang terbaru; berkas lain di appDataFolder diabaikan.
        files.push(legacy("v1", "05"));
        files.push(legacy("v2", "07"));
        files.push(snap("e", "06", &["d", "v2"]));
        files.push(json!({"id": "x", "name": "lain.json", "modifiedTime": "09"}));
        let (l, h) = drive_layout(&files).unwrap();
        assert_eq!(l.unwrap(), DriveFile { id: "v2".into(), modified: "07".into() });
        assert_eq!(ids(&h), ["e"]);

        // Graf tidak valid ditolak (tidak dilewati diam-diam)
        assert!(drive_layout(&[snap("s", "01", &["s"])]).is_err(), "induk diri sendiri");
        assert!(drive_layout(&[snap("p", "01", &["q"]), snap("q", "01", &["p"])]).is_err(), "siklus tanpa head");
        let mut rusak = snap("r", "01", &[]);
        rusak["description"] = json!("bukan json");
        assert!(drive_layout(&[rusak]).is_err());
        assert!(drive_layout(&[json!({"id": "z", "name": "goshell-vault-z.goshell", "description": "{\"goshell\":2,\"parents\":[]}"})]).is_err());
        assert!(drive_layout(&[legacy("", "01")]).is_err(), "ID kosong");
        assert_eq!(drive_layout(&[]).unwrap(), (None, vec![]));
    }

    /// `DRIVE_TEST_BASE` dipakai bersama: tes Drive dijalankan satu per satu.
    static DRIVE_SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Server Google Drive tiruan (appDataFolder): POST multipart (buat), PATCH media (timpa, ID tetap), DELETE,
    /// GET daftar & `alt=media`. `modifiedTime` = jam tiruan yang selalu naik. Semua permintaan dicatat di `log`.
    struct MockDrive {
        server: tokio::task::JoinHandle<()>,
        store: Arc<Mutex<Vec<(Value, Vec<u8>)>>>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Drop for MockDrive {
        fn drop(&mut self) {
            self.server.abort();
            *DRIVE_TEST_BASE.lock().unwrap() = None;
        }
    }

    impl MockDrive {
        async fn start() -> MockDrive {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            *DRIVE_TEST_BASE.lock().unwrap() = Some(format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()));
            let store = Arc::new(Mutex::new(Vec::<(Value, Vec<u8>)>::new()));
            let log = Arc::new(Mutex::new(Vec::<String>::new()));
            let clock = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (backend, journal) = (store.clone(), log.clone());
            let server = tokio::spawn(async move {
                while let Ok((mut tcp, _)) = listener.accept().await {
                    let (backend, journal, clock) = (backend.clone(), journal.clone(), clock.clone());
                    tokio::spawn(async move {
                        let mut req = vec![];
                        let mut b = [0u8; 8192];
                        let header = loop {
                            let n = tcp.read(&mut b).await.unwrap();
                            assert!(n > 0);
                            req.extend(&b[..n]);
                            if let Some(i) = req.windows(4).position(|s| s == b"\r\n\r\n") {
                                break i + 4;
                            }
                        };
                        let headers = String::from_utf8_lossy(&req[..header]).to_string();
                        assert!(headers.to_ascii_lowercase().contains("authorization: bearer dummy-token"));
                        let size = headers
                            .lines()
                            .filter_map(|l| l.split_once(':'))
                            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .map(|(_, v)| v.trim().parse::<usize>().unwrap())
                            .unwrap_or(0);
                        while req.len() < header + size {
                            let n = tcp.read(&mut b).await.unwrap();
                            assert!(n > 0);
                            req.extend(&b[..n]);
                        }
                        let mut words = headers.split_whitespace();
                        let (method, path) = (words.next().unwrap().to_string(), words.next().unwrap().to_string());
                        let file_id = path.split('?').next().unwrap().rsplit('/').next().unwrap().to_string();
                        journal.lock().unwrap().push(format!("{method} {path}"));
                        let tick = clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let mut status = "200 OK";
                        let mut body = b"{}".to_vec();
                        let data = &req[header..];
                        match method.as_str() {
                            "POST" => {
                                assert!(path.starts_with("/upload/drive/v3/files?uploadType=multipart"));
                                let start = data.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
                                let end = data[start..].windows(4).position(|b| b == b"\r\n--").unwrap() + start;
                                let mut meta: Value = serde_json::from_slice(&data[start..end]).unwrap();
                                assert_eq!(meta["parents"][0], "appDataFolder");
                                let marker = b"Content-Type: application/octet-stream\r\n\r\n";
                                let start = data.windows(marker.len()).position(|b| b == marker).unwrap() + marker.len();
                                let end = data[start..].windows(4).rposition(|b| b == b"\r\n--").unwrap() + start;
                                let id = format!("file-{}", tick + 1);
                                meta["id"] = json!(id);
                                meta["modifiedTime"] = json!(format!("{tick:04}"));
                                meta.as_object_mut().unwrap().remove("parents");
                                backend.lock().unwrap().push((meta, data[start..end].to_vec()));
                                body = serde_json::to_vec(&json!({ "id": id })).unwrap();
                            }
                            "PATCH" => {
                                assert!(path.starts_with("/upload/drive/v3/files/") && path.contains("uploadType=media"));
                                match backend.lock().unwrap().iter_mut().find(|(n, _)| n["id"] == file_id.as_str()) {
                                    Some((n, content)) => {
                                        n["modifiedTime"] = json!(format!("{tick:04}"));
                                        *content = data.to_vec();
                                    }
                                    None => status = "404 Not Found",
                                }
                            }
                            "DELETE" => {
                                backend.lock().unwrap().retain(|(n, _)| n["id"] != file_id.as_str());
                                status = "204 No Content";
                                body.clear();
                            }
                            _ if path.contains("alt=media") => {
                                body = backend.lock().unwrap().iter().find(|(n, _)| n["id"] == file_id.as_str()).unwrap().1.clone();
                            }
                            _ => {
                                assert!(path.starts_with("/drive/v3/files?spaces=appDataFolder"));
                                let files: Vec<Value> = backend.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
                                body = serde_json::to_vec(&json!({ "files": files })).unwrap();
                            }
                        }
                        let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        tcp.write_all(head.as_bytes()).await.unwrap();
                        tcp.write_all(&body).await.unwrap();
                    });
                }
            });
            MockDrive { server, store, log }
        }

        /// Unggahan snapshot seperti core Linux (`drive::upload`), tanpa menimpa vault.goshell. Hasil: ID snapshot.
        async fn linux_snapshot(&self, blob: Vec<u8>, parents: &[&str]) -> String {
            let meta = json!({
                "name": format!("goshell-vault-{}.goshell", uuid::Uuid::new_v4()),
                "parents": ["appDataFolder"],
                "description": json!({"goshell": 1, "parents": parents}).to_string(),
            });
            let mut body = format!(
                "--b\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--b\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .into_bytes();
            body.extend(blob);
            body.extend(b"\r\n--b--\r\n");
            let r = http()
                .unwrap()
                .post(format!("{}/upload/drive/v3/files?uploadType=multipart", drive_base()))
                .bearer_auth("dummy-token")
                .header("Content-Type", "multipart/related; boundary=b")
                .body(body)
                .send()
                .await
                .unwrap();
            let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
            v["id"].as_str().unwrap().to_string()
        }

        fn files(&self, name_prefix: &str) -> Vec<(Value, Vec<u8>)> {
            self.store.lock().unwrap().iter().filter(|(n, _)| n["name"].as_str().unwrap().starts_with(name_prefix)).cloned().collect()
        }

        fn vault_goshell(&self) -> Vec<u8> {
            let v = self.files("vault.goshell");
            assert_eq!(v.len(), 1, "tepat satu vault.goshell");
            v[0].1.clone()
        }

        fn requests(&self, method: &str) -> Vec<String> {
            self.log.lock().unwrap().iter().filter(|l| l.starts_with(&format!("{method} "))).cloned().collect()
        }
    }

    fn drive() -> Vec<CloudProvider> {
        vec![CloudProvider::GoogleDrive { access_token: "dummy-token".into() }]
    }

    fn host(label: &str) -> crate::model::Host {
        serde_json::from_value(json!({
            "id": "", "hostname": "10.0.0.9", "label": label, "tags": [], "color": "#22C55E",
            "port": 22, "username": "root", "auth": "password", "password": "rahasia", "updated_at": 0, "deleted": false
        }))
        .unwrap()
    }

    fn labels(v: &Vault) -> Vec<String> {
        let mut l: Vec<String> = v.hosts().into_iter().map(|h| h.label).collect();
        l.sort();
        l
    }

    struct TmpDir(std::path::PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> TmpDir {
            let d = std::env::temp_dir().join(format!("goshell-drive-{tag}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&d).unwrap();
            TmpDir(d)
        }
        fn p(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
        /// Perangkat kedua dengan vault yang sama (salinan berkas).
        fn clone_vault(&self, from: &str, to: &str, pw: &str) -> Arc<Vault> {
            std::fs::copy(self.p(from), self.p(to)).unwrap();
            Vault::unlock(self.p(to), pw.into()).unwrap()
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    const PW: &str = "rahasia-panjang-1";

    /// Snapshot Linux yang belum sempat menimpa vault.goshell ikut digabung sebelum Windows menimpa vault.goshell;
    /// snapshot tidak pernah ditulis atau dihapus, dan sync tanpa perubahan tidak mengunggah lagi.
    #[tokio::test(flavor = "multi_thread")]
    async fn drive_snapshot_linux_digabung_sebelum_menimpa() {
        let _serial = DRIVE_SERIAL.lock().await;
        let mock = MockDrive::start().await;
        let dir = TmpDir::new("gabung");
        let w = Vault::create(dir.p("w.goshell"), PW.into()).unwrap();
        let l = dir.clone_vault("w.goshell", "l.goshell", PW);

        w.upsert_host(host("dari-windows")).unwrap();
        let r = w.clone().sync(drive()).await.unwrap();
        assert_eq!(r.pushed, ["Google Drive"]);
        assert_eq!(mock.requests("POST").len(), 1, "salinan pertama vault.goshell");

        // Linux mengunggah snapshot tapi (belum) menimpa vault.goshell
        l.upsert_host(host("dari-linux")).unwrap();
        let snap_id = mock.linux_snapshot(l.encrypted_blob().unwrap(), &[]).await;
        let snap_blob = mock.files("goshell-vault-")[0].1.clone();

        // Windows berubah lagi lalu sync: snapshot ikut digabung, vault.goshell berisi keduanya
        w.upsert_host(host("windows-2")).unwrap();
        let r = w.clone().sync(drive()).await.unwrap();
        assert!(r.local_changed && r.pushed == ["Google Drive"], "{r:?}");
        assert_eq!(labels(&w), ["dari-linux", "dari-windows", "windows-2"]);
        std::fs::write(dir.p("baru.goshell"), mock.vault_goshell()).unwrap();
        let baru = Vault::unlock(dir.p("baru.goshell"), PW.into()).unwrap();
        assert_eq!(labels(&baru), ["dari-linux", "dari-windows", "windows-2"]);

        // Snapshot tidak disentuh: isi sama, tidak ada DELETE, PATCH hanya ke vault.goshell
        let snaps = mock.files("goshell-vault-");
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].1, snap_blob);
        assert!(mock.requests("DELETE").is_empty());
        assert!(mock.requests("PATCH").iter().all(|p| !p.contains(&snap_id)), "{:?}", mock.requests("PATCH"));

        // Tanpa perubahan: snapshot sudah tercakup vault.goshell → tidak ada unggahan baru
        let before = mock.requests("PATCH").len() + mock.requests("POST").len();
        let r = w.clone().sync(drive()).await.unwrap();
        assert!(!r.local_changed && r.pushed.is_empty(), "{r:?}");
        assert_eq!(mock.requests("PATCH").len() + mock.requests("POST").len(), before);
        drop((w, l, baru));
    }

    /// Akun Drive yang baru berisi snapshot Linux (dua cabang bersamaan, belum ada vault.goshell): perangkat baru
    /// memulihkan dari head terbaru, sync menggabung kedua head lalu membuat vault.goshell.
    #[tokio::test(flavor = "multi_thread")]
    async fn drive_dua_head_snapshot_tanpa_vault_goshell() {
        let _serial = DRIVE_SERIAL.lock().await;
        let mock = MockDrive::start().await;
        let dir = TmpDir::new("head");
        let a = Vault::create(dir.p("a.goshell"), PW.into()).unwrap();
        let b = dir.clone_vault("a.goshell", "b.goshell", PW);
        a.upsert_host(host("linux-a")).unwrap();
        let root = mock.linux_snapshot(a.encrypted_blob().unwrap(), &[]).await;
        a.upsert_host(host("linux-a2")).unwrap();
        b.upsert_host(host("linux-b")).unwrap();
        mock.linux_snapshot(a.encrypted_blob().unwrap(), &[&root]).await;
        mock.linux_snapshot(b.encrypted_blob().unwrap(), &[&root]).await;

        let blob = cloud_fetch_vault(drive().remove(0)).await.unwrap().expect("ada salinan");
        std::fs::write(dir.p("w.goshell"), blob).unwrap();
        let w = Vault::unlock(dir.p("w.goshell"), PW.into()).unwrap();
        let r = w.clone().sync(drive()).await.unwrap();
        assert_eq!(r.pushed, ["Google Drive"]);
        assert_eq!(labels(&w), ["linux-a", "linux-a2", "linux-b"]);
        std::fs::write(dir.p("baru.goshell"), mock.vault_goshell()).unwrap();
        assert_eq!(labels(&Vault::unlock(dir.p("baru.goshell"), PW.into()).unwrap()), ["linux-a", "linux-a2", "linux-b"]);
        // Akar (bukan head) tidak diunduh; ketiga snapshot tetap ada
        let root_downloads = mock.log.lock().unwrap().iter().filter(|l| l.contains(&format!("/{root}?alt=media"))).count();
        assert_eq!(root_downloads, 0);
        assert_eq!(mock.files("goshell-vault-").len(), 3);
        assert!(mock.requests("DELETE").is_empty());
        drop((a, b, w));
    }

    /// Ganti master password dengan snapshot Linux berkunci lama: snapshot digabung saat ganti password, lalu dilewati
    /// pada sync berikutnya (lebih tua dari vault.goshell). Snapshot berkunci lain yang lebih baru = `KeyMismatch`.
    #[tokio::test(flavor = "multi_thread")]
    async fn drive_ganti_password_dengan_snapshot_linux() {
        let _serial = DRIVE_SERIAL.lock().await;
        let mock = MockDrive::start().await;
        let dir = TmpDir::new("pw");
        let w = Vault::create(dir.p("w.goshell"), PW.into()).unwrap();
        let l = dir.clone_vault("w.goshell", "l.goshell", PW);
        w.clone().sync(drive()).await.unwrap();
        l.upsert_host(host("dari-linux")).unwrap();
        mock.linux_snapshot(l.encrypted_blob().unwrap(), &[]).await;

        let r = w.clone().change_password_synced(PW.into(), "password-baru-2".into(), drive()).await.unwrap();
        assert!(r.local_changed && r.pushed == ["Google Drive"], "{r:?}");
        assert_eq!(labels(&w), ["dari-linux"]);

        // Snapshot berkunci lama masih head, tapi lebih tua dari vault.goshell → dilewati, sync tetap jalan
        w.upsert_host(host("sesudah-ganti")).unwrap();
        let r = w.clone().sync(drive()).await.unwrap();
        assert_eq!(r.pushed, ["Google Drive"]);
        std::fs::write(dir.p("baru.goshell"), mock.vault_goshell()).unwrap();
        let baru = Vault::unlock(dir.p("baru.goshell"), "password-baru-2".into()).unwrap();
        assert_eq!(labels(&baru), ["dari-linux", "sesudah-ganti"]);

        // Perangkat Linux mengganti password ke yang lain dan snapshot-nya lebih baru dari vault.goshell
        l.change_password(PW.into(), "password-linux-3".into()).unwrap();
        mock.linux_snapshot(l.encrypted_blob().unwrap(), &[]).await;
        assert!(matches!(w.clone().sync(drive()).await, Err(CoreError::KeyMismatch)));
        drop((w, l, baru));
    }
}
