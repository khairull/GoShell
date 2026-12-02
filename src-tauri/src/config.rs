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

/// Di Linux, bila pengguna belum mengisi cookie manual, coba baca `$DISPLAY` dan cookie `xauth` sesi aktif.
fn detect_linux_x11() -> Option<(u16, [u8; 16])> {
    let disp_env = std::env::var("DISPLAY").ok()?;
    let after_colon = disp_env.rsplit(':').next()?;
    let disp_num: u16 = after_colon
        .split('.')
        .next()?
        .trim()
        .parse()
        .ok()
        .filter(|&d| d <= 63)?;
    let out = std::process::Command::new("xauth")
        .args(["list", disp_env.trim()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[1].eq_ignore_ascii_case("MIT-MAGIC-COOKIE-1") {
            if let Ok(parsed) = cookie(parts[2]) {
                return Some((disp_num, parsed));
            }
        }
    }
    None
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
        });
    }
    if let Some((disp, auto_cookie)) = detect_linux_x11() {
        return Ok(goshell_core::X11Config {
            display: disp,
            cookie: auto_cookie,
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
}
