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
        .unwrap_or_else(|| r#"{"Requests":[],"Environments":[],"ActiveEnvId":null,"History":[]}"#.into()))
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
    let parsed = reqwest::Url::parse(request.url.trim())
        .map_err(|_| ApiError::new("invalid_url", "URL tidak valid (gunakan http:// atau https://)"))?;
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
        .user_agent(concat!("GoShell-Linux/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| ApiError::new("http", format!("Gagal membuat klien HTTP: {e}")))?;

    let mut builder = client.request(method, parsed);
    for h in request.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()) {
        builder = builder.header(h.key.trim(), h.value.as_str());
    }
    if let Some(body) = request.body.filter(|b| !b.is_empty()) {
        builder = builder.body(body);
    }

    let start = Instant::now();
    let mut resp = tokio::select! {
        _ = w.cancel.cancelled() => return Err(ApiError::locked()),
        r = builder.send() => r.map_err(|e| ApiError::new("http", format!("Permintaan gagal: {e}")))?,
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
        return Err(ApiError::new("limit", "Berkas Postman melebihi batas 8 MiB"));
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
