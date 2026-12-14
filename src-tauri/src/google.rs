//! Desktop OAuth: system browser, ephemeral loopback listener, state + S256 PKCE.
use crate::{
    config,
    state::{ApiError, ApiResult, Runtime},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::State;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use zeroize::{Zeroize, Zeroizing};
const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const BUILTIN_CLIENT_ID: Option<&str> = option_env!("GOSHELL_GOOGLE_CLIENT_ID");
const BUILTIN_CLIENT_SECRET: Option<&str> = option_env!("GOSHELL_GOOGLE_CLIENT_SECRET");

fn builtin_client() -> Option<(String, String)> {
    let id = BUILTIN_CLIENT_ID?.trim();
    let secret = BUILTIN_CLIENT_SECRET?.trim();
    if valid_id(id) && !secret.is_empty() {
        Some((id.to_string(), secret.to_string()))
    } else {
        None
    }
}

fn resolve_client(s: &Settings) -> (String, String) {
    if !s.client_id.trim().is_empty() {
        (s.client_id.trim().to_string(), s.client_secret.clone())
    } else if let Some((id, secret)) = builtin_client() {
        (id, secret)
    } else {
        (String::new(), String::new())
    }
}
fn err(s: impl Into<String>) -> ApiError {
    ApiError::new("google", s)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Default, Serialize, Deserialize)]
struct Settings {
    client_id: String,
    client_secret: String,
    tokens: Option<Tokens>,
}
#[derive(Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    expires: u64,
}
impl Drop for Settings {
    fn drop(&mut self) {
        self.client_secret.zeroize();
    }
}
impl Drop for Tokens {
    fn drop(&mut self) {
        self.access.zeroize();
        self.refresh.zeroize();
    }
}
pub struct Login {
    pub cancel: CancellationToken,
    pub status: Mutex<Value>,
}
fn http() -> ApiResult<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| err("Tidak dapat menyiapkan koneksi Google"))
}
fn valid_id(id: &str) -> bool {
    id.len() < 512
        && id.ends_with(".apps.googleusercontent.com")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn random() -> ApiResult<String> {
    let mut b = [0; 32];
    getrandom::fill(&mut b).map_err(|_| err("Sumber acak tidak tersedia"))?;
    Ok(URL_SAFE_NO_PAD.encode(b))
}
fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}
async fn token_response(mut response: reqwest::Response, old_refresh: &str) -> ApiResult<Tokens> {
    let status = response.status();
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| err("Respons Google terputus"))?
    {
        if bytes.len() + chunk.len() > 65536 {
            return Err(err("Respons token terlalu besar"));
        }
        bytes.extend(chunk);
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| err("Respons token tidak valid"))?;
    if !status.is_success() {
        return Err(err(if v["error"] == "invalid_grant" {
            "Izin Google kedaluwarsa atau dicabut. Hubungkan akun kembali."
        } else {
            "Google menolak autentikasi. Periksa OAuth Desktop Client ID/secret dan izin aplikasinya."
        }));
    }
    if !v["token_type"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("bearer"))
    {
        return Err(err("Jenis token Google tidak didukung"));
    }
    let access = v["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .ok_or_else(|| err("Token akses tidak valid"))?
        .to_string();
    let refresh = v["refresh_token"]
        .as_str()
        .unwrap_or(old_refresh)
        .to_string();
    if refresh.len() > 8192 || refresh.is_empty() {
        return Err(err(
            "Google tidak memberikan refresh token. Hubungkan kembali dan setujui akses offline.",
        ));
    }
    Ok(Tokens {
        access,
        refresh,
        expires: now() + v["expires_in"].as_u64().unwrap_or(3600).clamp(30, 86400),
    })
}
pub async fn provider(dir: &std::path::Path) -> ApiResult<Option<goshell_core::CloudProvider>> {
    let mut s: Settings = config::load(dir, "google")?;
    let Some(t) = s.tokens.as_ref() else {
        return Ok(None);
    };
    let (cid, csec) = resolve_client(&s);
    if t.expires <= now() + 60 {
        let fields = [
            ("client_id", cid.as_str()),
            ("client_secret", csec.as_str()),
            ("refresh_token", t.refresh.as_str()),
            ("grant_type", "refresh_token"),
        ];
        let response = http()?
            .post("https://oauth2.googleapis.com/token")
            .form(&fields)
            .send()
            .await
            .map_err(|_| err("Tidak dapat memperbarui token Google"))?;
        s.tokens = Some(token_response(response, &t.refresh).await?);
        config::save(dir, "google", &s)?;
    }
    Ok(s.tokens
        .as_ref()
        .map(|t| goshell_core::CloudProvider::GoogleDrive {
            access_token: t.access.clone(),
        }))
}
#[tauri::command]
pub fn google_settings(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    let s: Settings = config::load(&state.data_dir, "google")?;
    let builtin = builtin_client().is_some();
    let (cid, csec) = resolve_client(&s);
    Ok(json!({
        "clientId": s.client_id,
        "hasSecret": !s.client_secret.is_empty(),
        "builtinConfigured": builtin,
        "ready": valid_id(&cid) && !csec.is_empty(),
        "connected": s.tokens.is_some(),
    }))
}
#[tauri::command]
pub async fn google_configure(
    state: State<'_, Runtime>,
    client_id: String,
    client_secret: Option<String>,
) -> ApiResult<()> {
    state.work()?;
    if !valid_id(client_id.trim()) {
        return Err(err(
            "Gunakan OAuth Client ID bertipe Desktop app dari Google Cloud",
        ));
    }
    let _guard = state.cloud_gate.lock().await;
    let mut s: Settings = config::load(&state.data_dir, "google")?;
    if s.client_id != client_id.trim() {
        s.tokens = None;
        s.client_secret.clear();
    }
    s.client_id = client_id.trim().into();
    if let Some(secret) = client_secret {
        if secret.len() > 4096 {
            return Err(err("Client secret terlalu panjang"));
        }
        s.client_secret = secret;
    }
    if let Some(login) = state.google_login.lock().unwrap().take() {
        login.cancel.cancel();
    }
    config::save(&state.data_dir, "google", &s)
}
#[tauri::command]
pub async fn google_import(state: State<'_, Runtime>) -> ApiResult<bool> {
    state.work()?;
    let Some(f) = rfd::AsyncFileDialog::new()
        .set_title("Pilih konfigurasi OAuth Desktop aplikasi baru")
        .add_filter("OAuth JSON", &["json"])
        .pick_file()
        .await
    else {
        return Ok(false);
    };
    if std::fs::metadata(f.path())?.len() > 65536 {
        return Err(err("Konfigurasi OAuth terlalu besar"));
    }
    let raw = Zeroizing::new(std::fs::read(f.path())?);
    let v: Value =
        serde_json::from_slice(&raw).map_err(|_| err("Konfigurasi OAuth tidak valid"))?;
    let id = v["installed"]["client_id"]
        .as_str()
        .ok_or_else(|| err("Pilih konfigurasi Desktop app, bukan Web application"))?
        .to_owned();
    let secret = v["installed"]["client_secret"].as_str().map(str::to_owned);
    google_configure(state, id, secret).await?;
    Ok(true)
}
#[tauri::command]
pub async fn google_disconnect(state: State<'_, Runtime>) -> ApiResult<()> {
    state.work()?;
    let _guard = state.cloud_gate.lock().await;
    let mut s: Settings = config::load(&state.data_dir, "google")?;
    if let Some(login) = state.google_login.lock().unwrap().take() {
        login.cancel.cancel();
    }
    s.tokens = None;
    config::save(&state.data_dir, "google", &s)
}
fn callback(target: &str, expected: &str) -> ApiResult<String> {
    if !target.starts_with("/oauth/callback?") {
        return Err(err("Jalur callback tidak valid"));
    }
    let url = tauri::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| err("Callback tidak valid"))?;
    let pairs: Vec<_> = url.query_pairs().collect();
    let state: Vec<_> = pairs.iter().filter(|(k, _)| k == "state").collect();
    if state.len() != 1
        || state[0].1.as_bytes().len() != expected.len()
        || state[0]
            .1
            .bytes()
            .zip(expected.bytes())
            .fold(0, |a, (b, c)| a | (b ^ c))
            != 0
    {
        return Err(err("State login tidak cocok"));
    }
    if pairs.iter().any(|(k, _)| k == "error") {
        return Err(ApiError::new("cancelled", "Login Google dibatalkan"));
    }
    let codes: Vec<_> = pairs.iter().filter(|(k, _)| k == "code").collect();
    if codes.len() != 1 || codes[0].1.is_empty() || codes[0].1.len() > 4096 {
        return Err(err("Kode login tidak valid"));
    }
    Ok(codes[0].1.to_string())
}
fn callback_html(kind: &str) -> String {
    let platform = if cfg!(target_os = "macos") { "MACOS" } else { "LINUX" };
    let (badge_bg, badge_fg, badge_text, icon_svg, title, desc) = match kind {
        "success" => (
            "rgba(63,208,180,0.14)",
            "#3FD0B4",
            "Otorisasi Diterima",
            r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#,
            "Login Google Berhasil",
            "Kembali ke aplikasi <strong>GoShell</strong> untuk melanjutkan sinkronisasi Google Drive. Tab browser ini aman untuk ditutup.",
        ),
        "cancelled" => (
            "rgba(245,158,11,0.14)",
            "#F59E0B",
            "Dibatalkan",
            r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#,
            "Login Google Dibatalkan",
            "Tidak ada akses yang diberikan. Anda dapat menutup tab ini dan kembali ke <strong>GoShell</strong>.",
        ),
        _ => (
            "rgba(239,68,68,0.14)",
            "#F87171",
            "Callback Ditolak",
            r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>"#,
            "Callback Tidak Valid",
            "State atau kode otorisasi tidak cocok. Kembali ke <strong>GoShell</strong> lalu mulai ulang koneksi Google Drive.",
        ),
    };
    format!(
        r##"<!doctype html>
<html lang="id">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>GoShell · Google Drive</title>
<style>
*{{box-sizing:border-box;margin:0;padding:0}}
body{{
  min-height:100vh;display:grid;place-items:center;padding:24px;
  font-family:system-ui,-apple-system,"Segoe UI",Roboto,Ubuntu,sans-serif;
  color:#E6EDF3;background:#0B0E13;
  background-image:
    radial-gradient(620px 380px at 20% 18%,rgba(63,208,180,.13),transparent 65%),
    radial-gradient(560px 360px at 82% 82%,rgba(139,92,246,.14),transparent 65%);
}}
.card{{
  width:100%;max-width:440px;padding:34px 30px 28px;border-radius:18px;
  background:rgba(20,25,34,.92);border:1px solid rgba(148,163,184,.16);
  box-shadow:0 24px 60px rgba(0,0,0,.55),inset 0 1px 0 rgba(255,255,255,.04);
  text-align:center;
}}
.brand{{
  display:inline-flex;align-items:center;gap:10px;margin-bottom:24px;
  font-weight:700;font-size:17px;letter-spacing:-.01em;color:#F8FAFC;
}}
.brand-tag{{
  font-size:10px;font-weight:700;letter-spacing:.08em;padding:3px 7px;
  border-radius:999px;background:rgba(63,208,180,.14);color:#3FD0B4;
}}
.status-ring{{
  width:64px;height:64px;margin:0 auto 18px;border-radius:18px;
  display:grid;place-items:center;
  background:{badge_bg};color:{badge_fg};
  border:1px solid rgba(255,255,255,.08);
}}
.pill{{
  display:inline-block;margin-bottom:10px;padding:4px 10px;border-radius:999px;
  font-size:11.5px;font-weight:600;background:{badge_bg};color:{badge_fg};
}}
h1{{font-size:21px;font-weight:700;letter-spacing:-.02em;margin-bottom:10px;color:#F8FAFC}}
p{{font-size:14px;line-height:1.6;color:#94A3B8;margin-bottom:22px}}
p strong{{color:#E6EDF3;font-weight:600}}
.meta{{
  display:flex;align-items:center;justify-content:center;gap:8px;flex-wrap:wrap;
  padding-top:16px;border-top:1px solid rgba(148,163,184,.12);
  font-size:11.5px;color:#64748B;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;
}}
.dot{{width:6px;height:6px;border-radius:999px;background:{badge_fg};display:inline-block}}
</style>
</head>
<body>
  <main class="card">
    <div class="brand">
      <svg width="26" height="26" viewBox="0 0 32 32" fill="none" aria-hidden="true">
        <defs>
          <linearGradient id="g" x1="4" y1="4" x2="28" y2="28" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#8B5CF6"/>
            <stop offset="52%" stop-color="#EC4899"/>
            <stop offset="100%" stop-color="#F97316"/>
          </linearGradient>
        </defs>
        <path d="M12.5 5 9.5 27M22.5 5l-3 22M5 12h22M5 20h22" stroke="url(#g)" stroke-width="3.2" stroke-linecap="round"/>
      </svg>
      <span>GoShell</span>
      <span class="brand-tag">{platform}</span>
    </div>
    <div class="status-ring">{icon_svg}</div>
    <div class="pill">{badge_text}</div>
    <h1>{title}</h1>
    <p>{desc}</p>
    <div class="meta">
      <span class="dot"></span>
      <span>OAuth 2.0 PKCE S256 · 127.0.0.1 · Vault Terenkripsi</span>
    </div>
  </main>
</body>
</html>"##
    )
}

async fn receive(listener: &tokio::net::TcpListener, state: &str) -> ApiResult<String> {
    loop {
        let (mut tcp, _) = listener.accept().await?;
        let request = tokio::time::timeout(Duration::from_secs(3), async {
            let mut bytes = Vec::new();
            let mut buf = [0; 1024];
            loop {
                let n = tcp.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                bytes.extend(&buf[..n]);
                if bytes.len() > 8192 {
                    return Err(err("Header callback terlalu panjang"));
                }
                if bytes.windows(4).any(|b| b == b"\r\n\r\n") {
                    break;
                }
            }
            Ok::<_, ApiError>(bytes)
        })
        .await;
        let code = if let Ok(Ok(bytes)) = request {
            let line = std::str::from_utf8(&bytes).unwrap_or("");
            let parts: Vec<_> = line
                .lines()
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            let host = format!("127.0.0.1:{}", listener.local_addr()?.port());
            let valid_host = line
                .lines()
                .filter_map(|l| l.split_once(':'))
                .any(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == host);
            if parts.len() == 3 && parts[0] == "GET" && valid_host {
                callback(parts[1], state)
            } else {
                Err(err("Permintaan callback tidak valid"))
            }
        } else {
            Err(err("Callback tidak lengkap"))
        };
        let ok = code.is_ok() || code.as_ref().is_err_and(|e| e.code == "cancelled");
        let kind = if code.is_ok() {
            "success"
        } else if ok {
            "cancelled"
        } else {
            "error"
        };
        let body = callback_html(kind);
        let response = format!(
            "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            if ok { "200 OK" } else { "400 Bad Request" },
            body.len()
        );
        let _ =
            tokio::time::timeout(Duration::from_secs(2), tcp.write_all(response.as_bytes())).await;
        if ok {
            return code;
        }
    }
}
#[tauri::command]
pub async fn google_login(state: State<'_, Runtime>) -> ApiResult<Value> {
    let w = state.work()?;
    let s: Settings = config::load(&state.data_dir, "google")?;
    let (cid, csec) = resolve_client(&s);
    if !valid_id(&cid) {
        return Err(err("Isi konfigurasi OAuth Google terlebih dahulu"));
    }
    if let Some(old) = state.google_login.lock().unwrap().take() {
        old.cancel.cancel();
    }
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let redirect = format!(
        "http://127.0.0.1:{}/oauth/callback",
        listener.local_addr()?.port()
    );
    let verifier = Zeroizing::new(random()?);
    let oauth_state = random()?;
    let mut url = tauri::Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", cid.as_str()),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", &oauth_state),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
    ]);
    let login = Arc::new(Login {
        cancel: w.cancel.child_token(),
        status: Mutex::new(json!({"state":"pending"})),
    });
    *state.google_login.lock().unwrap() = Some(login.clone());
    let dir = state.data_dir.clone();
    let gate = state.cloud_gate.clone();
    tokio::spawn(async move {
        let operation = async {
            let code =
                tokio::time::timeout(Duration::from_secs(900), receive(&listener, &oauth_state))
                    .await
                    .map_err(|_| err("Login Google kedaluwarsa"))??;
            let response = http()?
                .post("https://oauth2.googleapis.com/token")
                .form(&[
                    ("client_id", cid.as_str()),
                    ("client_secret", csec.as_str()),
                    ("code", code.as_str()),
                    ("code_verifier", verifier.as_str()),
                    ("redirect_uri", redirect.as_str()),
                    ("grant_type", "authorization_code"),
                ])
                .send()
                .await
                .map_err(|_| err("Pertukaran kode Google gagal"))?;
            let tokens = token_response(response, "").await?;
            let _guard = gate.lock().await;
            w.check()?;
            let mut current: Settings = config::load(&dir, "google")?;
            let (cur_id, cur_sec) = resolve_client(&current);
            if cur_id != cid || cur_sec != csec {
                return Err(err("Konfigurasi OAuth berubah; ulangi login"));
            }
            current.tokens = Some(tokens);
            config::save(&dir, "google", &current)
        };
        let result = tokio::select! {_=login.cancel.cancelled()=>Err(ApiError::new("cancelled","Login dibatalkan")),r=operation=>r};
        *login.status.lock().unwrap() = match result {
            Ok(()) => json!({"state":"complete"}),
            Err(e) => json!({"state":"error","message":e.message}),
        };
    });
    Ok(json!({"url":url.to_string()}))
}
#[tauri::command]
pub fn google_login_status(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    Ok(state
        .google_login
        .lock()
        .unwrap()
        .as_ref()
        .map(|l| l.status.lock().unwrap().clone())
        .unwrap_or(json!({"state":"idle"})))
}
#[tauri::command]
pub fn google_login_cancel(state: State<'_, Runtime>) -> ApiResult<()> {
    state.work()?;
    if let Some(l) = state.google_login.lock().unwrap().take() {
        l.cancel.cancel();
    }
    Ok(())
}
#[tauri::command]
pub async fn google_prune(state: State<'_, Runtime>) -> ApiResult<usize> {
    let w = state.work()?;
    let _guard = state.cloud_gate.lock().await;
    let p = provider(&state.data_dir)
        .await?
        .ok_or_else(|| err("Hubungkan Google Drive terlebih dahulu"))?;
    tokio::select! {_=w.cancel.cancelled()=>Err(ApiError::locked()),r=goshell_core::cloud_prune_history(p)=>r.map_err(|e|w.error(e))}
}
pub fn connected(dir: &std::path::Path) -> ApiResult<bool> {
    Ok(config::load::<Settings>(dir, "google")?.tokens.is_some())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pkce_matches_rfc7636_and_callback_rejects_wrong_state_and_duplicates() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(
            callback("/oauth/callback?state=one&code=dummy", "one").unwrap(),
            "dummy"
        );
        assert!(callback("/oauth/callback?state=wrong&code=dummy", "one").is_err());
        assert!(callback("/oauth/callback?state=one&state=one&code=dummy", "one").is_err());
        assert!(callback("/oauth/callback?state=one&code=one&code=two", "one").is_err());
        assert!(callback("/other?state=one&code=dummy", "one").is_err());
    }
}

#[cfg(test)]
mod loopback_tests {
    use super::*;
    #[tokio::test]
    async fn invalid_state_does_not_consume_the_pending_callback() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move { receive(&listener, "expected-state").await });
        for (state, status) in [("wrong", "400"), ("expected-state", "200")] {
            let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            tcp.write_all(format!("GET /oauth/callback?state={state}&code=dummy-code HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
            let mut response = String::new();
            tcp.read_to_string(&mut response).await.unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(!response.contains("dummy-code"));
        }
        assert_eq!(task.await.unwrap().unwrap(), "dummy-code");
    }
}
