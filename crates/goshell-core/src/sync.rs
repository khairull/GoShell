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

use crate::CoreError;
use crate::vault::{OldSecrets, Vault};

#[path = "drive.rs"]
mod drive;

const FOLDER: &str = "GoShell";
const FILE_NAME: &str = "vault.goshell";
const USER_AGENT: &str = concat!("GoShell/", env!("CARGO_PKG_VERSION"));

/// Akun GoCloud/Nextcloud hasil Login Flow v2. Simpan di penyimpanan aman platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextcloudAccount {
    /// URL server yang sudah dinormalkan, mis. `https://gocloud.gorontaloprov.go.id`
    pub server: String,
    pub login_name: String,
    /// App password khusus GoShell (bisa dicabut dari Nextcloud → Settings → Security).
    pub app_password: String,
}

/// Langkah 1 Login Flow v2: app membuka `login_url` di browser lalu memanggil
/// [`nextcloud_login_poll`] berkala (mis. tiap 2 detik, maks. 20 menit).
#[derive(Debug, Clone)]
pub struct NextcloudLoginStart {
    pub server: String,
    pub login_url: String,
    pub poll_endpoint: String,
    pub poll_token: String,
}

/// Tempat salinan vault.
#[derive(Debug, Clone)]
pub enum CloudProvider {
    Nextcloud { account: NextcloudAccount },
    GoogleDrive { access_token: String },
}

/// Ringkasan satu kali sync.
#[derive(Debug, Clone, PartialEq, Eq)]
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

pub fn nextcloud_normalize_server(input: String) -> Result<String, CoreError> {
    let mut s = input.trim().trim_end_matches('/').to_string();
    if !s.contains("://") {
        s = format!("https://{s}");
    }
    let invalid = || CoreError::Invalid {
        msg: "Alamat server Nextcloud tidak valid".into(),
    };
    let u = Url::parse(&s).map_err(|_| invalid())?;
    let host = u
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(invalid)?
        .to_string();
    if !(u.scheme() == "https" || (u.scheme() == "http" && is_local(&host))) {
        return Err(CoreError::Invalid {
            msg: "Server Nextcloud wajib memakai HTTPS".into(),
        });
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(CoreError::Invalid {
            msg: "Jangan sertakan username/password di alamat server".into(),
        });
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
    let (Ok(u), Ok(s)) = (Url::parse(url), Url::parse(server)) else {
        return false;
    };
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

pub async fn nextcloud_login_start(server_input: String) -> Result<NextcloudLoginStart, CoreError> {
    let server = nextcloud_normalize_server(server_input)?;
    let r = http()?
        .post(format!("{server}/index.php/login/v2"))
        .send()
        .await
        .map_err(cloud_err)?;
    if !r.status().is_success() {
        return Err(cloud_err(format!(
            "Server tidak mendukung login aplikasi (HTTP {}). Pastikan alamatnya server Nextcloud.",
            r.status().as_u16()
        )));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
    let s = |p: &str| {
        v.pointer(p)
            .and_then(|x| x.as_str())
            .map(str::to_string)
            .ok_or_else(|| cloud_err("respons login tidak lengkap"))
    };
    let (login_url, poll_endpoint, poll_token) =
        (s("/login")?, s("/poll/endpoint")?, s("/poll/token")?);
    if !same_server(&login_url, &server) || !same_server(&poll_endpoint, &server) {
        return Err(cloud_err(
            "Respons login tidak berasal dari server yang sama",
        ));
    }
    Ok(NextcloudLoginStart {
        server,
        login_url,
        poll_endpoint,
        poll_token,
    })
}

/// Langkah 2: `None` = pengguna belum menyelesaikan login di browser.

pub async fn nextcloud_login_poll(
    start: NextcloudLoginStart,
) -> Result<Option<NextcloudAccount>, CoreError> {
    if !same_server(&start.poll_endpoint, &start.server) {
        return Err(cloud_err(
            "endpoint polling tidak berasal dari server yang sama",
        ));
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
        return Err(cloud_err(format!(
            "Login Nextcloud gagal (HTTP {})",
            r.status().as_u16()
        )));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).map_err(cloud_err)?;
    // App password hanya dipakai untuk server yang dipilih pengguna, bukan alamat lain dari respons
    let returned =
        nextcloud_normalize_server(v["server"].as_str().unwrap_or(&start.server).to_string())?;
    if !returned.eq_ignore_ascii_case(&start.server) {
        return Err(cloud_err(format!(
            "Server mengembalikan alamat lain ({returned}); login dibatalkan"
        )));
    }
    let field = |k: &str| {
        v[k].as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| cloud_err(format!("{k} kosong")))
    };
    let account = NextcloudAccount {
        server: start.server,
        login_name: field("loginName")?,
        app_password: field("appPassword")?,
    };
    crate::audit::record(
        "sync.login",
        &nc_label(&account),
        "GoCloud (Nextcloud Login Flow v2)",
        true,
    );
    Ok(Some(account))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextcloudUserProfile {
    pub login_name: String,
    pub display_name: String,
    pub email: String,
}

/// Nama yang dikenal server untuk akun ini: user ID dan email.
pub(crate) async fn nextcloud_user_names(
    account: &NextcloudAccount,
) -> Result<Vec<String>, CoreError> {
    let data = nc_user(account).await?;
    Ok(["id", "email"]
        .iter()
        .filter_map(|k| data[*k].as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}

async fn nc_user(account: &NextcloudAccount) -> Result<serde_json::Value, CoreError> {
    let url = format!("{}/ocs/v2.php/cloud/user?format=json", account.server);
    let r = nc_req(account, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(cloud_err)?;
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth {
            provider: "GoCloud".into(),
        });
    }
    if !r.status().is_success() {
        return Err(cloud_err(format!(
            "gagal membaca profil akun Nextcloud (HTTP {})",
            r.status().as_u16()
        )));
    }
    let mut v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(cloud_err)?).unwrap_or_default();
    Ok(v["ocs"]["data"].take())
}

/// Ambil nama lengkap (`display-name`) dan email akun Nextcloud saat ini lewat OCS User API.
pub async fn nextcloud_user_profile(
    account: NextcloudAccount,
) -> Result<NextcloudUserProfile, CoreError> {
    let data = nc_user(&account).await?;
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

pub async fn nextcloud_revoke(account: NextcloudAccount) -> Result<(), CoreError> {
    let r = nc_req(
        &account,
        Method::DELETE,
        format!("{}/ocs/v2.php/core/apppassword", account.server),
    )?
    .header("OCS-APIRequest", "true")
    .send()
    .await
    .map_err(cloud_err)?;
    crate::audit::record(
        "sync.disconnect",
        &nc_label(&account),
        "GoCloud: app password dicabut",
        r.status().is_success(),
    );
    if !r.status().is_success() && r.status() != StatusCode::UNAUTHORIZED {
        return Err(cloud_err(format!(
            "pencabutan app password gagal (HTTP {})",
            r.status().as_u16()
        )));
    }
    Ok(())
}

fn nc_label(a: &NextcloudAccount) -> String {
    let host = Url::parse(&a.server)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    format!("{} @ {host}", a.login_name)
}

pub(crate) fn nc_req(
    a: &NextcloudAccount,
    m: Method,
    url: String,
) -> Result<reqwest::RequestBuilder, CoreError> {
    // Kredensial hanya dikirim ke server akun itu sendiri
    if !same_server(&url, &a.server) {
        return Err(cloud_err("alamat tujuan bukan server akun"));
    }
    Ok(http()?
        .request(m, url)
        .basic_auth(&a.login_name, Some(&a.app_password)))
}

fn nc_dir(a: &NextcloudAccount) -> String {
    format!(
        "{}/remote.php/dav/files/{}/{FOLDER}",
        a.server,
        enc(&a.login_name)
    )
}

// ---------------------------------------------------------------- Penyedia umum

/// Penanda salinan di cloud: ETag (Nextcloud) atau id file (Drive).
#[derive(Debug, Clone)]
enum Remote {
    Nextcloud { etag: Option<String> },
    Drive { heads: Vec<drive::Node> },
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

    fn check(&self, r: &reqwest::Response, what: &str) -> Result<(), CoreError> {
        if r.status() == StatusCode::UNAUTHORIZED {
            return Err(CoreError::CloudAuth {
                provider: self.name().into(),
            });
        }
        if r.status() == StatusCode::TOO_MANY_REQUESTS {
            let secs = r
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(180)
                .clamp(60, 1800);
            return Err(CoreError::RateLimited {
                provider: self.name().into(),
                retry_after_secs: secs,
            });
        }
        if !r.status().is_success() {
            return Err(cloud_err(format!(
                "{}: {what} gagal (HTTP {})",
                self.name(),
                r.status().as_u16()
            )));
        }
        Ok(())
    }

    async fn find(&self) -> Result<Option<Remote>, CoreError> {
        match self {
            CloudProvider::Nextcloud { account } => {
                let r = nc_req(
                    account,
                    Method::HEAD,
                    format!("{}/{FILE_NAME}", nc_dir(account)),
                )?
                .send()
                .await
                .map_err(cloud_err)?;
                if r.status() == StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                self.check(&r, "cek vault")?;
                let etag = r
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                Ok(Some(Remote::Nextcloud { etag }))
            }
            CloudProvider::GoogleDrive { access_token } => {
                let heads = drive::find(access_token).await?;
                Ok(if heads.is_empty() {
                    None
                } else {
                    Some(Remote::Drive { heads })
                })
            }
        }
    }

    async fn download(&self, remote: &Remote) -> Result<Vec<u8>, CoreError> {
        let r = match (self, remote) {
            (CloudProvider::Nextcloud { account }, Remote::Nextcloud { .. }) => {
                nc_req(
                    account,
                    Method::GET,
                    format!("{}/{FILE_NAME}", nc_dir(account)),
                )?
                .send()
                .await
            }
            (CloudProvider::GoogleDrive { access_token }, Remote::Drive { heads }) => {
                return drive::download(
                    access_token,
                    heads
                        .first()
                        .ok_or_else(|| cloud_err("Snapshot Drive kosong"))?,
                )
                .await;
            }
            _ => return Err(cloud_err("salinan vault tidak cocok dengan penyedia")),
        }
        .map_err(cloud_err)?;
        self.check(&r, "unduh vault")?;
        Ok(r.bytes().await.map_err(cloud_err)?.to_vec())
    }

    async fn download_all(&self, remote: &Remote) -> Result<Vec<Vec<u8>>, CoreError> {
        if let (Self::GoogleDrive { access_token }, Remote::Drive { heads }) = (self, remote) {
            let mut blobs = vec![];
            for head in heads {
                blobs.push(drive::download(access_token, head).await?);
            }
            Ok(blobs)
        } else {
            Ok(vec![self.download(remote).await?])
        }
    }
    /// Unggah. `Err(SyncConflict)` bila salinan di server berubah sejak `replacing` dibaca (Nextcloud).
    async fn upload(&self, blob: Vec<u8>, replacing: Option<&Remote>) -> Result<(), CoreError> {
        match self {
            CloudProvider::Nextcloud { account } => {
                let mk = nc_req(
                    account,
                    Method::from_bytes(b"MKCOL").unwrap(),
                    nc_dir(account),
                )?
                .send()
                .await
                .map_err(cloud_err)?;
                // 201 dibuat, 405 sudah ada
                if mk.status() == StatusCode::UNAUTHORIZED {
                    return Err(CoreError::CloudAuth {
                        provider: self.name().into(),
                    });
                }
                let mut req = nc_req(
                    account,
                    Method::PUT,
                    format!("{}/{FILE_NAME}", nc_dir(account)),
                )?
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
                self.check(&r, "unggah vault")
            }
            CloudProvider::GoogleDrive { access_token } => {
                let heads = match replacing {
                    Some(Remote::Drive { heads }) => heads.as_slice(),
                    _ => &[],
                };
                drive::upload(access_token, blob.clone(), heads).await?;
                // Windows/Android hanya membaca vault.goshell: timpa dengan hasil gabungan yang sama
                drive::publish_legacy(access_token, blob).await
            }
        }
    }
}

// ---------------------------------------------------------------- Sync vault

/// Perangkat baru: unduh salinan vault (terenkripsi) sebelum ada vault lokal. `None` = belum ada salinan.
/// App menulis blob ke file vault lalu `Vault::unlock` dengan master password.

pub async fn cloud_fetch_vault(provider: CloudProvider) -> Result<Option<Vec<u8>>, CoreError> {
    let Some(remote) = provider.find().await? else {
        return Ok(None);
    };
    let blob = provider.download(&remote).await?;
    // Pastikan memang vault GoShell sebelum ditulis ke disk
    crate::crypto::read_header(&blob)?;
    crate::audit::record("sync.restore", &provider.label(), provider.name(), true);
    Ok(Some(blob))
}

impl Vault {
    /// Sync ke semua penyedia: unduh & gabungkan salinan dari tiap penyedia, lalu unggah hasil gabungan ke
    /// penyedia yang tertinggal. Bila salinan Nextcloud berubah di tengah jalan (412), sync diulang sekali.
    ///
    /// Error khusus: `KeyMismatch` (master password diganti di perangkat lain → minta password baru, `adopt_remote`),
    /// `CloudAuth` (login penyedia itu habis → login ulang), `VaultTooNew` (perbarui app).
    pub async fn sync(
        self: Arc<Self>,
        providers: Vec<CloudProvider>,
    ) -> Result<SyncReport, CoreError> {
        let _ops = self.sync_ops.lock().await;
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
    /// Tidak ada perubahan perangkat lain yang tertimpa diam-diam. (Google Drive menambahkan snapshot baru tanpa menimpa snapshot lain.)
    /// `KeyMismatch` di langkah 1 = password sudah diganti di perangkat lain → ganti dibatalkan.
    /// Gagal di langkah 3 → semuanya dikembalikan ke password lama. Hanya bila itu pun gagal, password baru tetap dipakai dan
    /// `pushed` tidak memuat penyedia yang tertinggal; sync berikutnya memperbaruinya.
    pub async fn change_password_synced(
        self: Arc<Self>,
        old_password: String,
        new_password: String,
        providers: Vec<CloudProvider>,
    ) -> Result<SyncReport, CoreError> {
        self.change_password_synced_with(old_password, new_password, providers, async {})
            .await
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
        let _ops = self.sync_ops.lock().await;
        // 1. Gabung semua salinan dengan kunci lama, catat handle/ETag yang terlihat
        let mut local_changed = false;
        let mut seen: Vec<Option<Remote>> = Vec::new();
        for p in &providers {
            let remote = p.find().await?;
            if let Some(r) = &remote {
                for blob in p.download_all(r).await? {
                    local_changed |= self.merge_remote(blob)?.local_changed;
                }
            }
            seen.push(remote);
        }
        // 2. Ganti password lokal; kunci lama ditahan untuk menggabung salinan yang masuk belakangan
        let old = self.change_password_keep_old(old_password, new_password)?;
        between.await;
        // 3. Unggah dengan If-Match; konflik → gabung salinan terbaru (kunci lama) lalu ulangi
        let mut pushed = Vec::new();
        for (i, (p, remote)) in providers.iter().zip(seen).enumerate() {
            match self.push_rekeyed(p, remote, &old).await {
                Ok(changed) => {
                    local_changed |= changed;
                    pushed.push(p.name().to_string());
                }
                // Jawabannya hilang di jalan, tetapi unggahannya sudah sampai: penyedia ini selesai
                Err(_) if self.already_rekeyed(p).await => pushed.push(p.name().to_string()),
                Err(e) => match self.push_old_key(&providers[..i], &old).await {
                    Ok(()) => {
                        // Drive: snapshot berkunci baru bisa sudah masuk walau vault.goshell gagal. Usahakan ditutup
                        // sekarang; bila tidak bisa, sinkron berikutnya yang menulis ulang (lihat `restore_old_key`).
                        if matches!(p, CloudProvider::GoogleDrive { .. }) {
                            let _ = self.push_old_key(std::slice::from_ref(p), &old).await;
                        }
                        self.restore_old_key(old)?;
                        return Err(e);
                    }
                    Err(_) => {
                        crate::audit::record(
                            "sync.push",
                            &p.label(),
                            &format!("{}: vault dengan kunci baru: {e}", p.name()),
                            false,
                        );
                        self.keep_old_key(old);
                        break;
                    }
                },
            }
        }
        Ok(SyncReport {
            local_changed,
            pushed,
        })
    }

    /// Unggah vault berkunci baru ke satu penyedia. Mengembalikan apakah ada perubahan perangkat lain yang ikut digabung.
    async fn push_rekeyed(
        &self,
        p: &CloudProvider,
        mut remote: Option<Remote>,
        old: &OldSecrets,
    ) -> Result<bool, CoreError> {
        let mut changed = false;
        let mut attempts = 0;
        loop {
            match p.upload(self.encrypted_blob()?, remote.as_ref()).await {
                Ok(()) => {
                    crate::audit::record(
                        "sync.push",
                        &p.label(),
                        &format!("{}: vault dengan kunci baru", p.name()),
                        true,
                    );
                    return Ok(changed);
                }
                Err(CoreError::SyncConflict) if attempts < 3 => {
                    attempts += 1;
                    remote = p.find().await?;
                    if let Some(r) = &remote {
                        for blob in p.download_all(r).await? {
                            let out = match self.merge_remote_old_key(old, blob.clone()) {
                                // Salinan sudah berkunci baru (mis. unggahan sebelumnya sempat masuk) → gabung biasa
                                Err(CoreError::KeyMismatch) => self.merge_remote(blob)?,
                                other => other?,
                            };
                            changed |= out.local_changed;
                            crate::audit::record(
                                "sync.pull",
                                &p.label(),
                                &format!(
                                    "{}: perubahan perangkat lain digabung saat ganti password",
                                    p.name()
                                ),
                                true,
                            );
                        }
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Apakah semua salinan di penyedia ini sudah memakai kunci yang sekarang? `false` juga bila tidak bisa diperiksa.
    async fn already_rekeyed(&self, p: &CloudProvider) -> bool {
        let remote = match p.find().await {
            Ok(Some(r)) => r,
            _ => return false,
        };
        // Drive: snapshot baru sudah masuk, tetapi vault.goshell (dibaca Windows/Android) mungkin belum
        if matches!(&remote, Remote::Drive { heads } if !heads.iter().any(|h| h.legacy)) {
            return false;
        }
        p.download_all(&remote)
            .await
            .is_ok_and(|all| all.iter().all(|b| self.uses_current_key(b)))
    }

    /// Ganti password batal: penyedia yang terlanjur menerima kunci baru diberi lagi salinan berkunci lama. Kalau tidak,
    /// salinan di tiap penyedia memakai password yang berbeda.
    async fn push_old_key(
        &self,
        providers: &[CloudProvider],
        old: &OldSecrets,
    ) -> Result<(), CoreError> {
        for p in providers {
            let remote = p.find().await?;
            p.upload(self.sealed_with_old(old)?, remote.as_ref())
                .await?;
            crate::audit::record(
                "sync.push",
                &p.label(),
                &format!(
                    "{}: vault dengan kunci lama (ganti password dibatalkan)",
                    p.name()
                ),
                true,
            );
        }
        Ok(())
    }
}

impl Vault {
    async fn sync_once(&self, providers: &[CloudProvider]) -> Result<SyncReport, CoreError> {
        let mut local_changed = false;
        let mut remotes = vec![];
        for p in providers {
            let remote = p.find().await?;
            let blobs = if let Some(r) = &remote {
                p.download_all(r).await?
            } else {
                vec![]
            };
            for blob in &blobs {
                local_changed |= self.merge_remote(blob.clone())?.local_changed;
            }
            remotes.push((remote, blobs));
        }
        let mut pushed = vec![];
        for (p, (remote, blobs)) in providers.iter().zip(remotes) {
            // Drive: cabang snapshot belum digabung, atau vault.goshell (dibaca Windows/Android) belum ada
            let mut outdated = blobs.is_empty()
                || matches!(&remote, Some(Remote::Drive { heads })
                    if heads.iter().filter(|h| !h.legacy).count() > 1 || !heads.iter().any(|h| h.legacy));
            for blob in blobs {
                outdated |= self.merge_remote(blob)?.remote_outdated;
            }
            if outdated {
                p.upload(self.encrypted_blob()?, remote.as_ref()).await?;
                pushed.push(p.name().into());
                crate::audit::record("sync.push", &p.label(), p.name(), true);
            }
        }
        Ok(SyncReport {
            local_changed,
            pushed,
        })
    }
}

pub async fn cloud_fetch_vaults(provider: CloudProvider) -> Result<Vec<Vec<u8>>, CoreError> {
    let Some(r) = provider.find().await? else {
        return Ok(vec![]);
    };
    let blobs = provider.download_all(&r).await?;
    for b in &blobs {
        crate::crypto::read_header(b)?;
    }
    Ok(blobs)
}
pub async fn cloud_prune_history(provider: CloudProvider) -> Result<usize, CoreError> {
    match provider {
        CloudProvider::GoogleDrive { access_token } => drive::prune(&access_token).await,
        _ => Err(cloud_err("Riwayat snapshot hanya tersedia untuk Drive")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisasi_server() {
        let n = |s: &str| nextcloud_normalize_server(s.into());
        assert_eq!(
            n("gocloud.gorontaloprov.go.id").unwrap(),
            "https://gocloud.gorontaloprov.go.id"
        );
        assert_eq!(
            n(" https://cloud.x/nc/index.php/login/flow ").unwrap(),
            "https://cloud.x/nc"
        );
        assert_eq!(n("https://cloud.x:8443/").unwrap(), "https://cloud.x:8443");
        assert_eq!(n("http://127.0.0.1:9000").unwrap(), "http://127.0.0.1:9000");
        assert!(n("http://cloud.x").is_err(), "http hanya untuk localhost");
        assert!(
            n("https://u:p@cloud.x").is_err(),
            "kredensial di URL ditolak"
        );
        assert!(n("ftp://cloud.x").is_err());
        assert!(n("").is_err());
    }

    #[test]
    fn server_sama() {
        assert!(same_server(
            "https://cloud.x/login/v2/flow/abc",
            "https://cloud.x"
        ));
        assert!(same_server(
            "https://CLOUD.x:443/nc/login",
            "https://cloud.x/nc"
        ));
        assert!(!same_server(
            "https://cloud.x.evil.com/login",
            "https://cloud.x"
        ));
        assert!(!same_server(
            "https://cloud.x/ncx/login",
            "https://cloud.x/nc"
        ));
        assert!(!same_server("http://cloud.x/login", "https://cloud.x"));
        assert!(!same_server(
            "https://cloud.x:8443/login",
            "https://cloud.x"
        ));
        assert!(!same_server("https://a@cloud.x/login", "https://cloud.x"));
    }

    #[test]
    fn encode() {
        assert_eq!(enc("budi santoso@x"), "budi%20santoso%40x");
        assert_eq!(enc("a-b_c.d~"), "a-b_c.d~");
    }
}
