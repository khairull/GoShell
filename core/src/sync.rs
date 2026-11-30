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

fn cloud_err(e: impl std::fmt::Display) -> CoreError {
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
    crate::audit::record("sync.login", &nc_label(&account), "GoCloud/Nextcloud (Login Flow v2)", true);
    Ok(Some(account))
}

/// Profil dasar akun Nextcloud (`display-name` & `email`) dari `/ocs/v2.php/cloud/user`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NextcloudUserProfile {
    pub login_name: String,
    pub display_name: String,
    pub email: String,
}

/// Ambil nama lengkap (`display-name`) dan email akun Nextcloud saat ini lewat OCS User API.
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_user_profile(account: NextcloudAccount) -> Result<NextcloudUserProfile, CoreError> {
    let url = format!("{}/ocs/v2.php/cloud/user?format=json", account.server);
    let r = nc_req(&account, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(cloud_err)?;
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth { provider: "GoCloud".into() });
    }
    if !r.status().is_success() {
        return Err(cloud_err(format!("gagal membaca profil akun Nextcloud (HTTP {})", r.status().as_u16())));
    }
    let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).unwrap_or_default();
    let data = &v["ocs"]["data"];
    let display_name = data["display-name"]
        .as_str()
        .or_else(|| data["displayname"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let email = data["email"].as_str().unwrap_or("").trim().to_string();
    Ok(NextcloudUserProfile {
        login_name: account.login_name,
        display_name,
        email,
    })
}

/// Cabut app password di server (best effort dari sisi app: hapus juga kredensial lokal apa pun hasilnya).
#[uniffi::export(async_runtime = "tokio")]
pub async fn nextcloud_revoke(account: NextcloudAccount) -> Result<(), CoreError> {
    let r = nc_req(&account, Method::DELETE, format!("{}/ocs/v2.php/core/apppassword", account.server))?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(cloud_err)?;
    crate::audit::record("sync.disconnect", &nc_label(&account), "GoCloud/Nextcloud: app password dicabut", r.status().is_success());
    if !r.status().is_success() && r.status() != StatusCode::UNAUTHORIZED {
        return Err(cloud_err(format!("pencabutan app password gagal (HTTP {})", r.status().as_u16())));
    }
    Ok(())
}

fn nc_label(a: &NextcloudAccount) -> String {
    let host = Url::parse(&a.server).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    format!("{} @ {host}", a.login_name)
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

/// Penanda salinan di cloud: ETag (Nextcloud) atau id file (Drive).
#[derive(Debug, Clone)]
enum Remote {
    Nextcloud { etag: Option<String> },
    Drive { id: String },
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
            return Err(CoreError::RateLimited { provider: self.name().into(), retry_after_secs: secs });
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
                let q = enc(&format!("name = '{FILE_NAME}' and trashed = false"));
                let url = format!(
                    "https://www.googleapis.com/drive/v3/files?spaces=appDataFolder&q={q}&fields=files(id,modifiedTime)&orderBy=modifiedTime%20desc"
                );
                let r = http()?.get(url).bearer_auth(access_token).send().await.map_err(cloud_err)?;
                let r = self.check(r, "cek vault").await?;
                let v: serde_json::Value = serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
                Ok(v["files"][0]["id"].as_str().map(|id| Remote::Drive { id: id.to_string() }))
            }
        }
    }

    async fn download(&self, remote: &Remote) -> Result<Vec<u8>, CoreError> {
        let r = match (self, remote) {
            (CloudProvider::Nextcloud { account }, Remote::Nextcloud { .. }) => {
                nc_req(account, Method::GET, format!("{}/{FILE_NAME}", nc_dir(account)))?.send().await
            }
            (CloudProvider::GoogleDrive { access_token }, Remote::Drive { id }) => {
                http()?
                    .get(format!("https://www.googleapis.com/drive/v3/files/{}?alt=media", enc(id)))
                    .bearer_auth(access_token)
                    .send()
                    .await
            }
            _ => return Err(cloud_err("salinan vault tidak cocok dengan penyedia")),
        }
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
                let r = match replacing {
                    Some(Remote::Drive { id }) => {
                        http()?
                            .patch(format!("https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=media", enc(id)))
                            .bearer_auth(access_token)
                            .header("Content-Type", "application/octet-stream")
                            .body(blob)
                            .send()
                            .await
                    }
                    _ => {
                        let boundary = format!("goshell-{}", uuid::Uuid::new_v4().simple());
                        let mut body = format!(
                            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{{\"name\":\"{FILE_NAME}\",\"parents\":[\"appDataFolder\"]}}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
                        )
                        .into_bytes();
                        body.extend_from_slice(&blob);
                        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                        http()?
                            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
                            .bearer_auth(access_token)
                            .header("Content-Type", format!("multipart/related; boundary={boundary}"))
                            .body(body)
                            .send()
                            .await
                    }
                }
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
        // 1. Gabung semua salinan dengan kunci lama, catat handle/ETag yang terlihat
        let mut local_changed = false;
        let mut seen: Vec<Option<Remote>> = Vec::new();
        for p in &providers {
            let remote = p.find().await?;
            if let Some(r) = &remote {
                let blob = p.download(r).await?;
                local_changed |= self.merge_remote(blob)?.local_changed;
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
    async fn sync_once(&self, providers: &[CloudProvider]) -> Result<SyncReport, CoreError> {
        let mut local_changed = false;
        let mut remotes: Vec<(Option<Remote>, Option<Vec<u8>>)> = Vec::new();
        for p in providers {
            let remote = p.find().await?;
            let blob = match &remote {
                Some(r) => {
                    let blob = p.download(r).await?;
                    let out = self.merge_remote(blob.clone())?;
                    local_changed |= out.local_changed;
                    crate::audit::record(
                        "sync.pull",
                        &p.label(),
                        &format!("{}: {}", p.name(), if out.local_changed { "ada perubahan" } else { "tidak ada perubahan" }),
                        true,
                    );
                    Some(blob)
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
}
