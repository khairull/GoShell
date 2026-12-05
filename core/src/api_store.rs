//! Format data API Client (`VaultData::api_store_json`) — satu-satunya sumber kebenaran lintas platform.
//!
//! Field vault ini disinkron last-writer-wins utuh antara GoShell Windows, Linux, dan Android (Android hanya membaca),
//! jadi semua platform wajib memakai format yang sama. Vault menormalkan isinya di sini setiap kali dibaca
//! ([`crate::vault::Vault::api_store`]) dan disimpan ([`crate::vault::Vault::set_api_store`]), sehingga aplikasi selalu
//! menerima **format kanonik** apa pun yang ditulis versi/platform lain.
//!
//! Format kanonik (nama properti PascalCase, sama dengan `ApiStoreData` di GoShell Windows):
//! `{ "Requests": [..], "Environments": [..], "ActiveEnvId": "..|null", "History": [..] }` — lihat
//! `docs/ARSITEKTUR-LINUX.md` §5 (repo Linux) untuk rincian field.
//!
//! Aturan:
//! - Properti yang tidak dikenal **tidak pernah dibuang** (normalisasi bekerja di atas `serde_json::Value`).
//! - Format lama GoShell Linux ≤ 0.8.2 (`collections[].requests[]`, `environments[].vars`, camelCase) dimigrasi ke
//!   format kanonik; format lama itu tidak boleh ditulis lagi.
//! - Normalisasi idempoten: menormalkan hasil normalisasi menghasilkan teks yang sama.
//!
//! PENTING: berkas ini harus **identik** di `goshell/core/src/api_store.rs` (Windows & Android) dan
//! `goshell-linux/crates/goshell-core/src/api_store.rs` (Linux) selama kedua core belum disatukan.

use crate::error::CoreError;
use serde_json::{Map, Value};

/// Batas riwayat yang disimpan (sama dengan aplikasi Windows & Linux).
pub const MAX_HISTORY: usize = 50;
/// Nama koleksi bawaan bila request tidak punya koleksi.
pub const DEFAULT_COLLECTION: &str = "Umum";

const CANONICAL_KEYS: [&str; 3] = ["Requests", "Environments", "History"];
const LEGACY_KEYS: [&str; 4] = ["collections", "environments", "history", "activeEnvId"];

/// Store kanonik kosong.
pub fn empty() -> String {
    let root = canonical(Map::new()).unwrap_or_default();
    serde_json::to_string(&Value::Object(root)).unwrap_or_default()
}

/// Normalkan isi `api_store_json` ke format kanonik.
///
/// - Teks kosong → store kosong.
/// - Format kanonik → divalidasi (array wajib array, item wajib objek), riwayat dipangkas ke [`MAX_HISTORY`],
///   kunci format lama yang tertinggal dibuang; properti lain dipertahankan.
/// - Format lama Linux → dimigrasi.
/// - Bukan JSON objek / struktur salah → `CoreError::Invalid`.
pub fn normalize(raw: &str) -> Result<String, CoreError> {
    if raw.trim().is_empty() {
        return Ok(empty());
    }
    let root: Value = serde_json::from_str(raw).map_err(|e| invalid(format!("bukan JSON yang valid ({e})")))?;
    let Value::Object(root) = root else {
        return Err(invalid("akar harus berupa objek JSON".into()));
    };
    let is_canonical = CANONICAL_KEYS.iter().any(|k| root.contains_key(*k));
    let is_legacy = ["collections", "environments"].iter().any(|k| root.get(*k).is_some_and(Value::is_array));
    let out = if is_canonical || !is_legacy { canonical(root)? } else { from_legacy(root) };
    serde_json::to_string(&Value::Object(out)).map_err(|e| invalid(e.to_string()))
}

fn invalid(msg: String) -> CoreError {
    CoreError::Invalid { msg: format!("data API Client: {msg}") }
}

/// Ambil array objek; properti tidak ada → kosong, bukan array / berisi non-objek → error.
fn object_array(root: &mut Map<String, Value>, key: &str) -> Result<Vec<Value>, CoreError> {
    match root.remove(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            if let Some(i) = items.iter().position(|v| !v.is_object()) {
                return Err(invalid(format!("{key}[{i}] harus berupa objek")));
            }
            Ok(items)
        }
        Some(_) => Err(invalid(format!("{key} harus berupa array"))),
    }
}

fn canonical(mut root: Map<String, Value>) -> Result<Map<String, Value>, CoreError> {
    let requests = object_array(&mut root, "Requests")?;
    let environments = object_array(&mut root, "Environments")?;
    let mut history = object_array(&mut root, "History")?;
    history.truncate(MAX_HISTORY);
    let active = match root.remove("ActiveEnvId") {
        Some(Value::String(s)) if !s.is_empty() => Value::String(s),
        _ => Value::Null,
    };
    for k in LEGACY_KEYS {
        root.remove(k);
    }
    root.insert("Requests".into(), Value::Array(requests));
    root.insert("Environments".into(), Value::Array(environments));
    root.insert("ActiveEnvId".into(), active);
    root.insert("History".into(), Value::Array(history));
    Ok(root)
}

// ------------------------------------------------------------------ migrasi format lama Linux ≤ 0.8.2

fn s<'a>(o: &'a Value, key: &str) -> &'a str {
    o.get(key).and_then(Value::as_str).unwrap_or("")
}

fn non_empty(v: &str, fallback: &str) -> String {
    if v.trim().is_empty() { fallback.to_string() } else { v.to_string() }
}

fn items<'a>(o: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    o.get(key).and_then(Value::as_array).into_iter().flatten().filter(|v| v.is_object())
}

/// Id cadangan yang deterministik (agar migrasi idempoten) untuk item lama tanpa id.
fn fallback_id(kind: &str, n: usize) -> String {
    format!("legacy-{kind}-{n}")
}

fn from_legacy(mut root: Map<String, Value>) -> Map<String, Value> {
    let legacy = Value::Object(root.clone());
    for k in LEGACY_KEYS {
        root.remove(k);
    }

    let mut requests = Vec::new();
    for col in items(&legacy, "collections") {
        let col_name = non_empty(s(col, "name"), DEFAULT_COLLECTION);
        for r in items(col, "requests") {
            let headers: Vec<Value> = items(r, "headers")
                .map(|h| {
                    serde_json::json!({
                        "Key": s(h, "key"),
                        "Value": s(h, "value"),
                        "Enabled": h.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    })
                })
                .collect();
            let body_kind = match s(r, "bodyMode") {
                "text" => "raw",
                m @ ("json" | "graphql") => m,
                _ => "none",
            };
            let auth_kind = match s(r, "authType") {
                a @ ("bearer" | "basic") => a,
                _ => "none",
            };
            requests.push(serde_json::json!({
                "Id": non_empty(s(r, "id"), &fallback_id("req", requests.len())),
                "Name": non_empty(s(r, "name"), "Request"),
                "Collection": col_name,
                "Method": non_empty(s(r, "method"), "GET").to_uppercase(),
                "Url": s(r, "url"),
                "Headers": headers,
                "BodyKind": body_kind,
                "BodyText": s(r, "body"),
                "AuthKind": auth_kind,
                "AuthToken": s(r, "authToken"),
                "AuthUser": s(r, "authUser"),
                "AuthPass": s(r, "authPass"),
            }));
        }
    }

    let environments: Vec<Value> = items(&legacy, "environments")
        .enumerate()
        .map(|(i, e)| {
            let vars: Vec<Value> = items(e, "vars")
                .map(|v| {
                    serde_json::json!({
                        "Key": s(v, "key"),
                        "Value": s(v, "value"),
                        "Enabled": true,
                        "IsSecret": v.get("secret").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect();
            serde_json::json!({
                "Id": non_empty(s(e, "id"), &fallback_id("env", i)),
                "Name": non_empty(s(e, "name"), "Default"),
                "Variables": vars,
            })
        })
        .collect();

    let history: Vec<Value> = items(&legacy, "history")
        .take(MAX_HISTORY)
        .enumerate()
        .map(|(i, h)| {
            let method = non_empty(s(h, "method"), "GET");
            let url = s(h, "url");
            serde_json::json!({
                "Id": non_empty(s(h, "id"), &fallback_id("hist", i)),
                "TimestampMs": h.get("at").and_then(Value::as_i64).unwrap_or(0),
                "Method": method,
                "Url": url,
                "StatusCode": h.get("status").and_then(Value::as_i64).unwrap_or(0),
                "ElapsedMs": h.get("elapsedMs").and_then(Value::as_i64).unwrap_or(0),
                "Snapshot": { "Name": url.chars().take(40).collect::<String>(), "Method": method, "Url": url },
            })
        })
        .collect();

    let active = s(&legacy, "activeEnvId");
    let active = if environments.iter().any(|e| s(e, "Id") == active && !active.is_empty()) {
        Value::String(active.to_string())
    } else {
        Value::Null
    };

    root.insert("Requests".into(), Value::Array(requests));
    root.insert("Environments".into(), Value::Array(environments));
    root.insert("ActiveEnvId".into(), active);
    root.insert("History".into(), Value::Array(history));
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn norm(v: Value) -> Value {
        serde_json::from_str(&normalize(&v.to_string()).unwrap()).unwrap()
    }

    #[test]
    fn kosong_menjadi_store_kanonik() {
        assert_eq!(normalize("").unwrap(), empty());
        assert_eq!(normalize("   ").unwrap(), empty());
        assert_eq!(normalize("{}").unwrap(), empty());
    }

    #[test]
    fn bukan_objek_atau_struktur_salah_ditolak() {
        for raw in ["{rusak", "[]", "42", r#"{"Requests":{}}"#, r#"{"Requests":[1]}"#, r#"{"History":"x"}"#] {
            assert!(matches!(normalize(raw), Err(CoreError::Invalid { .. })), "{raw} harus ditolak");
        }
    }

    #[test]
    fn kanonik_dipertahankan_termasuk_properti_tak_dikenal() {
        let store = json!({
            "Requests": [{
                "Id": "r1", "Name": "Login", "Collection": "Auth", "Method": "POST", "Url": "{{base_url}}/login",
                "Headers": [{ "Key": "A", "Value": "1", "Enabled": true, "RowFuture": 7 }],
                "AuthKind": "oauth2", "OAuthClientSecret": "rahasia",
                "Assertions": [{ "Kind": "status", "Expected": "200", "Enabled": true }],
                "FolderFuture": "a/b"
            }],
            "Environments": [{ "Id": "e1", "Name": "Lokal", "Variables": [], "EnvFuture": true }],
            "ActiveEnvId": "e1",
            "History": [],
            "RootFuture": { "a": 1 }
        });
        assert_eq!(norm(store.clone()), store);
    }

    #[test]
    fn normalisasi_idempoten() {
        let once = normalize(&json!({ "collections": [{ "name": "K", "requests": [{ "name": "x" }] }] }).to_string()).unwrap();
        assert_eq!(normalize(&once).unwrap(), once);
        let canon = normalize(r#"{"Requests":[{"Id":"a"}],"Zeta":1,"Alpha":2}"#).unwrap();
        assert_eq!(normalize(&canon).unwrap(), canon);
    }

    #[test]
    fn riwayat_dipangkas_dan_kunci_lama_dibuang() {
        let hist: Vec<Value> = (0..60).map(|i| json!({ "Id": format!("h{i}") })).collect();
        let out = norm(json!({ "Requests": [], "History": hist, "collections": [], "ActiveEnvId": "" }));
        assert_eq!(out["History"].as_array().unwrap().len(), MAX_HISTORY);
        assert_eq!(out["History"][0]["Id"], "h0");
        assert!(out.get("collections").is_none());
        assert_eq!(out["ActiveEnvId"], Value::Null);
    }

    #[test]
    fn format_lama_linux_dimigrasi() {
        let legacy = json!({
            "collections": [
                { "id": "c1", "name": "Lama", "requests": [{
                    "id": "l1", "name": "Get", "method": "get", "url": "https://z",
                    "headers": [{ "key": "X", "value": "1", "enabled": false }],
                    "bodyMode": "text", "body": "b", "authType": "basic", "authToken": "", "authUser": "u", "authPass": "p"
                }]},
                { "id": "c2", "name": "", "requests": [{ "method": "POST", "bodyMode": "aneh", "authType": "aneh" }] }
            ],
            "environments": [{ "id": "e9", "name": "Dev", "vars": [{ "key": "k", "value": "v", "secret": true }] }],
            "history": [{ "id": "h9", "method": "GET", "url": "https://z", "status": 404, "elapsedMs": 5, "at": 123 }],
            "activeEnvId": "e9",
            "LainLain": true
        });
        let out = norm(legacy);
        assert_eq!(
            out["Requests"][0],
            json!({
                "Id": "l1", "Name": "Get", "Collection": "Lama", "Method": "GET", "Url": "https://z",
                "Headers": [{ "Key": "X", "Value": "1", "Enabled": false }],
                "BodyKind": "raw", "BodyText": "b", "AuthKind": "basic", "AuthToken": "", "AuthUser": "u", "AuthPass": "p"
            })
        );
        let r2 = &out["Requests"][1];
        assert_eq!(r2["Id"], "legacy-req-1");
        assert_eq!(r2["Collection"], DEFAULT_COLLECTION);
        assert_eq!(r2["BodyKind"], "none");
        assert_eq!(r2["AuthKind"], "none");
        assert_eq!(
            out["Environments"],
            json!([{ "Id": "e9", "Name": "Dev", "Variables": [{ "Key": "k", "Value": "v", "Enabled": true, "IsSecret": true }] }])
        );
        assert_eq!(out["History"][0]["StatusCode"], 404);
        assert_eq!(out["History"][0]["TimestampMs"], 123);
        assert_eq!(out["History"][0]["Snapshot"]["Url"], "https://z");
        assert_eq!(out["ActiveEnvId"], "e9");
        assert_eq!(out["LainLain"], true);
        for k in LEGACY_KEYS {
            assert!(out.get(k).is_none(), "{k} harus dibuang");
        }
    }
}
