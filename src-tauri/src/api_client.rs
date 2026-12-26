//! API Client HTTP/HTTPS ala Postman yang menyimpan koleksi & environment di `VAULT_SCHEMA = 3`.
use crate::state::{ApiError, ApiResult, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tauri::State;

const MAX_STORE_BYTES: usize = 8 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiHttpHeader {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiHttpRequest {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<ApiHttpHeader>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default = "default_true")]
    pub verify_tls: bool,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

fn default_timeout() -> u64 {
    30
}

const MAX_REDIRECTS: usize = 10;

/// Tujuan redirect masih pihak yang sama: host dan port sama, atau naik dari http:80 ke https:443.
fn same_party(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    let port = |u: &reqwest::Url| u.port_or_known_default();
    a.host_str() == b.host_str()
        && ((a.scheme() == b.scheme() && port(a) == port(b))
            || (a.scheme() == "http"
                && port(a) == Some(80)
                && b.scheme() == "https"
                && port(b) == Some(443)))
}

/// Header yang boleh ikut redirect ke pihak lain: hanya header baku yang jelas bukan rahasia, karena nama header
/// rahasia buatan sendiri (mis. X-Auth-Key) tidak bisa dikenali semuanya. Sama dengan `ApiSafety.cs` (Windows).
fn harmless_header(name: &str) -> bool {
    const SAFE: [&str; 14] = [
        "accept",
        "accept-charset",
        "accept-encoding",
        "accept-language",
        "cache-control",
        "pragma",
        "user-agent",
        "range",
        "if-match",
        "if-none-match",
        "if-modified-since",
        "if-unmodified-since",
        "if-range",
        "x-requested-with",
    ];
    SAFE.contains(&name.trim().to_ascii_lowercase().as_str())
}

/// Langkah redirect berikutnya: (tujuan, metode, isi ikut). `None` = tampilkan jawaban redirect-nya apa adanya (tanpa
/// tujuan, bukan http/https, turun dari https ke http, atau metode selain GET/HEAD terulang ke pihak lain).
fn redirect(
    status: u16,
    from: &reqwest::Url,
    method: &reqwest::Method,
    location: Option<&str>,
) -> Option<(reqwest::Url, reqwest::Method, bool)> {
    use reqwest::Method;
    if !matches!(status, 300..=303 | 307 | 308) {
        return None;
    }
    let next = from.join(location?.trim()).ok()?;
    if !matches!(next.scheme(), "http" | "https")
        || (from.scheme() == "https" && next.scheme() != "https")
    {
        return None;
    }
    let reads = *method == Method::GET || *method == Method::HEAD;
    let to_get = if status == 303 {
        !reads
    } else {
        status < 303 && *method == Method::POST
    };
    if !to_get && !reads && !same_party(from, &next) {
        return None;
    }
    let method = if to_get { Method::GET } else { method.clone() };
    Some((next, method, !to_get))
}

/// Kirim permintaan dan ikuti redirect dengan aturan di atas.
async fn send_following(
    client: &reqwest::Client,
    mut method: reqwest::Method,
    mut url: reqwest::Url,
    mut headers: Vec<(String, String)>,
    mut body: Option<String>,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut hops = 0;
    loop {
        let mut builder = client.request(method.clone(), url.clone());
        for (k, v) in &headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        if let Some(body) = &body {
            builder = builder.body(body.clone());
        }
        let resp = builder.send().await?;
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| std::str::from_utf8(v.as_bytes()).ok());
        let next = redirect(resp.status().as_u16(), &url, &method, location);
        let Some((next, m, keep_body)) = next.filter(|_| hops < MAX_REDIRECTS) else {
            return Ok(resp);
        };
        hops += 1;
        let same = same_party(&url, &next);
        if !same {
            headers.retain(|(k, _)| harmless_header(k));
        }
        // GET berisi (jarang) tetap diikuti, tetapi isinya tidak dibawa ke pihak lain
        if !keep_body || !same {
            body = None;
            headers.retain(|(k, _)| {
                let k = k.to_ascii_lowercase();
                !k.starts_with("content-") && k != "transfer-encoding"
            });
        }
        // Host yang ditulis pengguna hanya berlaku untuk tujuan semula
        if url.host_str() != next.host_str() || url.port() != next.port() {
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case("host"));
        }
        (url, method) = (next, m);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiHttpResponse {
    pub status: u16,
    pub status_text: String,
    pub elapsed_ms: u64,
    pub size_bytes: usize,
    pub truncated: bool,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[tauri::command]
pub fn api_store_load(state: State<'_, Runtime>) -> ApiResult<String> {
    let w = state.work()?;
    Ok(w.vault
        .api_store()
        // Format kanonik lintas platform (sama dengan GoShell Windows/Android); lihat src/lib/apiStore.ts.
        .unwrap_or_else(|| {
            r#"{"Requests":[],"Environments":[],"ActiveEnvId":null,"History":[]}"#.into()
        }))
}

#[tauri::command]
pub fn api_store_save(state: State<'_, Runtime>, json_text: String) -> ApiResult<()> {
    let w = state.work()?;
    if json_text.len() > MAX_STORE_BYTES {
        return Err(ApiError::new(
            "limit",
            "Ukuran data API Client melebihi batas 8 MiB",
        ));
    }
    let _: Value = serde_json::from_str(&json_text)
        .map_err(|_| ApiError::new("invalid", "Format JSON API Client tidak valid"))?;
    w.vault.set_api_store(json_text).map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn api_send_request(
    state: State<'_, Runtime>,
    request: ApiHttpRequest,
) -> ApiResult<ApiHttpResponse> {
    let w = state.work()?;
    let parsed = reqwest::Url::parse(request.url.trim()).map_err(|_| {
        ApiError::new(
            "invalid_url",
            "URL tidak valid (gunakan http:// atau https://)",
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ApiError::new(
            "invalid_url",
            "API Client hanya mendukung protokol HTTP dan HTTPS",
        ));
    }
    let method = reqwest::Method::from_bytes(request.method.trim().to_uppercase().as_bytes())
        .map_err(|_| ApiError::new("invalid", "Metode HTTP tidak valid"))?;

    let timeout = Duration::from_secs(request.timeout_secs.clamp(2, 120));
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(!request.verify_tls)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("GoShell-Linux/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| ApiError::new("http", format!("Gagal membuat klien HTTP: {e}")))?;

    let headers = request
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.trim().is_empty())
        .map(|h| (h.key.trim().to_string(), h.value.clone()))
        .collect();
    let body = request.body.filter(|b| !b.is_empty());

    let start = Instant::now();
    let mut resp = tokio::select! {
        _ = w.cancel.cancelled() => return Err(ApiError::locked()),
        r = send_following(&client, method, parsed, headers, body) => r.map_err(|e| ApiError::new("http", format!("Permintaan gagal: {e}")))?,
    };

    let status = resp.status();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();

    let mut buf = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| ApiError::new("http", format!("Gagal membaca respons: {e}")))?
    {
        if buf.len() + chunk.len() > MAX_RESPONSE_BYTES {
            let take = MAX_RESPONSE_BYTES.saturating_sub(buf.len());
            buf.extend_from_slice(&chunk[..take]);
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let size_bytes = buf.len();
    let body = String::from_utf8_lossy(&buf).into_owned();

    Ok(ApiHttpResponse {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").into(),
        elapsed_ms,
        size_bytes,
        truncated,
        headers,
        body,
    })
}

fn collect_postman_items(items: &[Value], out: &mut Vec<Value>) {
    for item in items {
        if let Some(children) = item.get("item").and_then(|v| v.as_array()) {
            collect_postman_items(children, out);
            continue;
        }
        let Some(req) = item.get("request") else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Request")
            .to_string();
        let method = req
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or("GET")
            .to_uppercase();
        let url = match req.get("url") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Object(o)) => o
                .get("raw")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        let headers: Vec<Value> = req
            .get("header")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|h| {
                        let k = h.get("key")?.as_str()?;
                        let v = h.get("value").and_then(|x| x.as_str()).unwrap_or("");
                        let disabled = h.get("disabled").and_then(|x| x.as_bool()).unwrap_or(false);
                        Some(json!({"key": k, "value": v, "enabled": !disabled}))
                    })
                    .collect()
            })
            .unwrap_or_default();

        // Proteksi keamanan: jangan pernah membaca berkas lokal dari field formdata.src milik Postman
        let (body_mode, body_text) = match req.get("body") {
            Some(b) => {
                let mode = b.get("mode").and_then(|v| v.as_str()).unwrap_or("none");
                if mode == "raw" {
                    let raw = b.get("raw").and_then(|v| v.as_str()).unwrap_or("");
                    ("json", raw.to_string())
                } else if mode == "graphql" {
                    let q = b
                        .get("graphql")
                        .and_then(|g| g.get("query"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    ("graphql", q.to_string())
                } else {
                    ("none", String::new())
                }
            }
            None => ("none", String::new()),
        };

        out.push(json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "name": name,
            "method": method,
            "url": url,
            "headers": headers,
            "bodyMode": body_mode,
            "body": body_text,
            "authType": "none",
            "authToken": "",
            "authUser": "",
            "authPass": "",
        }));
    }
}

#[tauri::command]
pub async fn api_import_postman(state: State<'_, Runtime>) -> ApiResult<Option<Value>> {
    let w = state.work()?;
    let Some(f) = rfd::AsyncFileDialog::new()
        .set_title("Impor Koleksi Postman v2.1 (.json)")
        .add_filter("Postman JSON", &["json"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    w.check()?;
    let meta = std::fs::metadata(f.path())?;
    if meta.len() > 8 * 1024 * 1024 {
        return Err(ApiError::new(
            "limit",
            "Berkas Postman melebihi batas 8 MiB",
        ));
    }
    let raw = std::fs::read_to_string(f.path())?;
    let v: Value = serde_json::from_str(&raw)
        .map_err(|_| ApiError::new("invalid", "Berkas JSON Postman tidak valid"))?;
    let col_name = v
        .get("info")
        .and_then(|i| i.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or("Koleksi Impor Postman")
        .to_string();
    let mut requests = Vec::new();
    if let Some(items) = v.get("item").and_then(|i| i.as_array()) {
        collect_postman_items(items, &mut requests);
    }
    Ok(Some(json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "name": col_name,
        "requests": requests,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn next(status: u16, from: &str, method: &str, to: &str) -> Option<(String, String, bool)> {
        let from = reqwest::Url::parse(from).unwrap();
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        redirect(status, &from, &method, Some(to)).map(|(u, m, b)| (u.into(), m.to_string(), b))
    }

    #[test]
    fn redirect_mengikuti_aturan_windows() {
        let ok = |u: &str, m: &str, b| Some((u.to_string(), m.to_string(), b));
        assert_eq!(
            next(302, "https://a.id/x", "GET", "/y"),
            ok("https://a.id/y", "GET", true)
        );
        assert_eq!(
            next(302, "https://a.id/x", "POST", "https://b.id/"),
            ok("https://b.id/", "GET", false)
        );
        assert_eq!(
            next(303, "https://a.id/x", "PUT", "https://b.id/"),
            ok("https://b.id/", "GET", false)
        );
        assert_eq!(
            next(307, "https://a.id/x", "POST", "/y"),
            ok("https://a.id/y", "POST", true)
        );
        assert_eq!(next(307, "https://a.id/x", "POST", "https://b.id/"), None);
        assert_eq!(next(301, "https://a.id/x", "DELETE", "https://b.id/"), None);
        assert_eq!(
            next(308, "http://a.id/x", "PUT", "https://a.id/x"),
            ok("https://a.id/x", "PUT", true)
        );
        assert_eq!(next(302, "https://a.id/x", "GET", "http://a.id/"), None);
        assert_eq!(
            next(302, "https://a.id/x", "GET", "file:///etc/passwd"),
            None
        );
        assert_eq!(next(304, "https://a.id/x", "GET", "/y"), None);
    }

    /// Server satu jawaban; mengembalikan permintaan yang diterimanya.
    async fn once(reply: String) -> (u16, tokio::task::JoinHandle<String>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut tcp, _) = l.accept().await.unwrap();
            let (mut req, mut buf) = (Vec::new(), [0u8; 4096]);
            // Kepala lengkap, lalu isinya sebanyak Content-Length
            while !std::str::from_utf8(&req)
                .unwrap()
                .split_once("\r\n\r\n")
                .is_some_and(|(h, b)| {
                    let len = h
                        .to_lowercase()
                        .split_once("content-length: ")
                        .map_or(0, |(_, n)| n.split("\r\n").next().unwrap().parse().unwrap());
                    b.len() >= len
                })
            {
                let n = tcp.read(&mut buf).await.unwrap();
                assert!(n > 0);
                req.extend_from_slice(&buf[..n]);
            }
            tcp.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&req).to_lowercase()
        });
        (port, task)
    }

    #[tokio::test]
    async fn header_rahasia_tidak_ikut_ke_host_lain() {
        let (tujuan, diterima) =
            once("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into())
                .await;
        let (asal, pertama) = once(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{tujuan}/baru\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let headers = [
            ("Authorization", "Bearer rahasia"),
            ("X-Auth-Key", "rahasia"),
            ("Cookie", "sesi=rahasia"),
            ("Accept", "application/json"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec();
        let url = reqwest::Url::parse(&format!("http://127.0.0.1:{asal}/")).unwrap();
        let body = Some("{\"token\":\"rahasia\"}".to_string());
        let resp = send_following(&client, reqwest::Method::GET, url, headers, body)
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(pertama.await.unwrap().matches("rahasia").count(), 4);
        let kedua = diterima.await.unwrap();
        assert!(kedua.starts_with("get /baru"), "{kedua}");
        assert!(!kedua.contains("rahasia"), "{kedua}");
        assert!(kedua.contains("accept: application/json"));
    }
}
