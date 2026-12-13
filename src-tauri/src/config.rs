//! Konfigurasi aplikasi lokal; setiap berkas terikat tujuan kriptografis tersendiri.
use crate::state::{ApiError, ApiResult, Runtime};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::path::Path;
use tauri::State;
use zeroize::Zeroizing;

pub fn load<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> ApiResult<T> {
    load_limit(dir, name, 1024 * 1024)
}

pub fn load_large<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> ApiResult<T> {
    load_limit(dir, name, 16 * 1024 * 1024)
}

fn load_limit<T: DeserializeOwned + Default>(dir: &Path, name: &str, limit: u64) -> ApiResult<T> {
    let sec_path = dir.join(format!("{name}.sec"));
    let legacy_path = dir.join(format!("{name}.dpapi"));
    let path = if sec_path.exists() {
        sec_path
    } else if legacy_path.exists() {
        legacy_path
    } else {
        return Ok(T::default());
    };
    if std::fs::metadata(&path)?.len() > limit {
        return Err(ApiError::new("limit", "Konfigurasi terlalu besar"));
    }
    let entropy = format!("id.my.elkhair.goshell/config/{name}/v1");
    let plain = Zeroizing::new(crate::cloud::protect_scope(
        &std::fs::read(path)?,
        true,
        entropy.as_bytes(),
    )?);
    serde_json::from_slice(&plain).map_err(|_| ApiError::new("config", "Konfigurasi tidak valid"))
}

pub fn save<T: Serialize>(dir: &Path, name: &str, value: &T) -> ApiResult<()> {
    let plain = Zeroizing::new(
        serde_json::to_vec(value)
            .map_err(|_| ApiError::new("config", "Konfigurasi tidak dapat disimpan"))?,
    );
    let entropy = format!("id.my.elkhair.goshell/config/{name}/v1");
    let encrypted = crate::cloud::protect_scope(&plain, false, entropy.as_bytes())?;
    let tmp = dir.join(format!("{}.config", uuid::Uuid::new_v4()));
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
        f.write_all(&encrypted)?;
        f.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, dir.join(format!("{name}.sec"))) {
        let _ = std::fs::remove_file(tmp);
        return Err(e.into());
    }
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
pub struct X11Settings {
    pub display: u16,
    pub cookie: Option<String>,
}

/// Nomor display dari `$DISPLAY`: `:0`, `localhost:10.0`, atau socket launchd XQuartz
/// `/private/tmp/com.apple.launchd.…/org.xquartz:0`.
fn display_number(display: &str) -> Option<u16> {
    display
        .trim()
        .rsplit(':')
        .next()?
        .split('.')
        .next()?
        .trim()
        .parse()
        .ok()
        .filter(|&d| d <= 63)
}

/// Calon socket launchd XQuartz dari `$DISPLAY` (`/private/tmp/com.apple.launchd.…/org.xquartz:0`; nama berkas
/// socket memang memuat `:0`). Hanya jalur absolut di bawah `/private/tmp` atau `/tmp` tanpa `..`; varian tanpa
/// akhiran layar (`.0`) ikut dicoba.
fn launchd_socket_candidates(display: &str) -> Vec<std::path::PathBuf> {
    let d = display.trim();
    let allowed = (d.starts_with("/private/tmp/") || d.starts_with("/tmp/"))
        && !d.split('/').any(|part| part == "..")
        && d.len() < 104;
    if !allowed {
        return Vec::new();
    }
    let mut out = vec![std::path::PathBuf::from(d)];
    if let Some((head, tail)) = d.rsplit_once(':') {
        if let Some((num, screen)) = tail.split_once('.') {
            if !screen.is_empty() && screen.bytes().all(|b| b.is_ascii_digit()) {
                out.push(std::path::PathBuf::from(format!("{head}:{num}")));
            }
        }
    }
    out
}

/// Socket launchd XQuartz yang ada untuk display `disp`, dari `$DISPLAY` proses ini.
fn launchd_socket(disp: u16) -> Option<std::path::PathBuf> {
    let env = std::env::var("DISPLAY").ok()?;
    if display_number(&env) != Some(disp) {
        return None;
    }
    launchd_socket_candidates(&env).into_iter().find(|p| p.exists())
}

/// Program `xauth`: PATH proses, lalu lokasi XQuartz (`/opt/X11/bin`, tidak ada di PATH aplikasi GUI macOS).
fn xauth_program() -> Option<std::path::PathBuf> {
    let from_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.join("xauth")).collect::<Vec<_>>())
        .unwrap_or_default();
    from_path
        .into_iter()
        .chain([std::path::PathBuf::from("/opt/X11/bin/xauth")])
        .find(|p| p.is_file())
}

/// Cookie MIT-MAGIC-COOKIE-1 pertama dari keluaran `xauth list`.
fn parse_xauth_list(stdout: &str) -> Option<[u8; 16]> {
    stdout.lines().find_map(|line| {
        let parts: Vec<&str> = line.split_whitespace().collect();
        (parts.len() >= 3 && parts[1].eq_ignore_ascii_case("MIT-MAGIC-COOKIE-1"))
            .then(|| cookie(parts[2]).ok())
            .flatten()
    })
}

/// Bila pengguna belum mengisi cookie manual, coba baca `$DISPLAY` dan cookie `xauth` sesi aktif. Di macOS aplikasi
/// yang dibuka dari Dock belum tentu mewarisi `$DISPLAY`, jadi display XQuartz pertama yang socket-nya ada
/// (`/tmp/.X11-unix/X<n>`) dipakai sebagai cadangan.
fn detect_linux_x11() -> Option<(u16, [u8; 16])> {
    let env_display = std::env::var("DISPLAY").ok().filter(|d| !d.trim().is_empty());
    let (disp_env, disp_num) = match env_display.as_deref().and_then(|d| Some((d, display_number(d)?))) {
        Some((d, n)) => (d.trim().to_string(), n),
        None if cfg!(target_os = "macos") => {
            let n = (0..=63u16).find(|n| goshell_core::x11_unix_socket(*n).exists())?;
            (format!(":{n}"), n)
        }
        None => return None,
    };
    let out = std::process::Command::new(xauth_program()?)
        .args(["list", &disp_env])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_xauth_list(&String::from_utf8_lossy(&out.stdout)).map(|c| (disp_num, c))
}

pub fn x11(dir: &Path) -> ApiResult<goshell_core::X11Config> {
    let s: X11Settings = load(dir, "x11")?;
    if s.display > 63 {
        return Err(ApiError::new("invalid", "Display X11 harus 0–63"));
    }
    if let Some(c) = s.cookie {
        return Ok(goshell_core::X11Config {
            display: s.display,
            cookie: cookie(&c)?,
            socket: launchd_socket(s.display),
        });
    }
    if let Some((disp, auto_cookie)) = detect_linux_x11() {
        return Ok(goshell_core::X11Config {
            display: disp,
            cookie: auto_cookie,
            socket: launchd_socket(disp),
        });
    }
    Err(ApiError::new(
        "x11",
        "Cookie X11 belum ditemukan dari xauth ($DISPLAY). Pasang paket xauth atau isi cookie pada Pengaturan.",
    ))
}

fn cookie(c: &str) -> ApiResult<[u8; 16]> {
    if c.len() != 32 || !c.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::new(
            "x11",
            "Cookie MIT-MAGIC-COOKIE-1 harus 32 digit heksadesimal",
        ));
    }
    let mut out = [0; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&c[i * 2..i * 2 + 2], 16).unwrap();
    }
    Ok(out)
}

#[tauri::command]
pub fn x11_settings(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    let s: X11Settings = load(&state.data_dir, "x11")?;
    let auto_detected = s.cookie.is_none() && detect_linux_x11().is_some();
    Ok(json!({
        "display": s.display,
        "hasCookie": s.cookie.is_some() || auto_detected,
        "autoDetected": auto_detected,
    }))
}

#[tauri::command]
pub fn x11_save(
    state: State<'_, Runtime>,
    display: u16,
    new_cookie: Option<String>,
    clear: bool,
) -> ApiResult<()> {
    state.work()?;
    if display > 63 {
        return Err(ApiError::new("x11", "Display X11 harus 0–63"));
    }
    let mut s: X11Settings = load(&state.data_dir, "x11")?;
    if clear {
        s.cookie = None;
    }
    if let Some(c) = new_cookie.filter(|x| !x.trim().is_empty()) {
        cookie(c.trim())?;
        s.cookie = Some(c.trim().into());
    }
    s.display = display;
    save(&state.data_dir, "x11", &s)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProfile {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub echo: bool,
    pub serial: Option<crate::serial::SerialOptions>,
}

#[tauri::command]
pub fn connections_list(state: State<'_, Runtime>) -> ApiResult<Vec<ConnectionProfile>> {
    state.work()?;
    load(&state.data_dir, "connections")
}

#[tauri::command]
pub fn connection_save(
    state: State<'_, Runtime>,
    mut profile: ConnectionProfile,
) -> ApiResult<ConnectionProfile> {
    state.work()?;
    if profile.label.trim().is_empty() || profile.label.len() > 128 {
        return Err(ApiError::new(
            "invalid",
            "Isi nama profil (maksimal 128 karakter)",
        ));
    }
    match profile.kind.as_str() {
        "telnet" => {
            let host = profile.address.as_deref().unwrap_or("");
            if host.is_empty()
                || host.len() > 253
                || host.chars().any(|c| c.is_control() || c.is_whitespace())
                || profile.port.unwrap_or(0) == 0
            {
                return Err(ApiError::new("invalid", "Alamat/port Telnet tidak valid"));
            }
        }
        "serial" => {
            crate::serial::validate(
                profile
                    .serial
                    .as_ref()
                    .ok_or_else(|| ApiError::new("invalid", "Isi konfigurasi serial"))?,
            )?;
        }
        _ => return Err(ApiError::new("invalid", "Jenis profil tidak valid")),
    }
    let mut list: Vec<ConnectionProfile> = load(&state.data_dir, "connections")?;
    if profile.id.is_empty() {
        profile.id = uuid::Uuid::new_v4().to_string();
    } else if uuid::Uuid::parse_str(&profile.id).is_err() {
        return Err(ApiError::new("invalid", "ID profil tidak valid"));
    }
    list.retain(|p| p.id != profile.id);
    if list.len() >= 200 {
        return Err(ApiError::new("limit", "Batas 200 profil lokal"));
    }
    list.push(profile.clone());
    save(&state.data_dir, "connections", &list)?;
    Ok(profile)
}

#[tauri::command]
pub fn connection_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    state.work()?;
    let mut list: Vec<ConnectionProfile> = load(&state.data_dir, "connections")?;
    list.retain(|p| p.id != id);
    save(&state.data_dir, "connections", &list)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_configuration_is_bound_to_its_purpose() {
        let d = tempfile::tempdir().unwrap();
        let s = X11Settings {
            display: 2,
            cookie: Some("12".repeat(16)),
        };
        save(d.path(), "x11", &s).unwrap();
        assert_eq!(load::<X11Settings>(d.path(), "x11").unwrap().display, 2);
        std::fs::copy(d.path().join("x11.sec"), d.path().join("other.sec")).unwrap();
        assert!(load::<X11Settings>(d.path(), "other").is_err());
        assert!(cookie("invalid").is_err());
    }

    #[test]
    fn display_x11_dan_cookie_xauth_terbaca_termasuk_xquartz() {
        assert_eq!(display_number(":0"), Some(0));
        assert_eq!(display_number("localhost:10.0"), Some(10));
        assert_eq!(
            display_number("/private/tmp/com.apple.launchd.AbC123/org.xquartz:0"),
            Some(0)
        );
        assert_eq!(display_number(":64"), None);
        let p = |s: &str| std::path::PathBuf::from(s);
        assert_eq!(
            launchd_socket_candidates("/private/tmp/com.apple.launchd.AbC123/org.xquartz:0"),
            vec![p("/private/tmp/com.apple.launchd.AbC123/org.xquartz:0")]
        );
        assert_eq!(
            launchd_socket_candidates("/tmp/com.apple.launchd.x/org.xquartz:0.0"),
            vec![p("/tmp/com.apple.launchd.x/org.xquartz:0.0"), p("/tmp/com.apple.launchd.x/org.xquartz:0")]
        );
        assert!(launchd_socket_candidates(":0").is_empty());
        assert!(launchd_socket_candidates("/etc/x:0").is_empty());
        assert!(launchd_socket_candidates("/tmp/../etc/x:0").is_empty());
        assert_eq!(display_number("rusak"), None);
        let list = format!(
            "MacBook.local/unix:0  MIT-MAGIC-COOKIE-1  {}\nlain:1  XDM-AUTHORIZATION-1  00\n",
            "ab".repeat(16)
        );
        assert_eq!(parse_xauth_list(&list), Some([0xab; 16]));
        assert_eq!(parse_xauth_list("host/unix:0  MIT-MAGIC-COOKIE-1  pendek"), None);
        assert_eq!(parse_xauth_list(""), None);
    }
}
