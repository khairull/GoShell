use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::{CoreError, DbConnection, DbEngine, DbRelation, DbSession, QueryResult};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tauri::State;

fn view(mut c: DbConnection) -> Value {
    let mut has = c.password.as_deref().is_some_and(|p| !p.is_empty());
    c.password = None;
    // Older vaults allowed MongoDB URIs. Never send embedded URI credentials to the webview.
    if c.host.contains("://") {
        match reqwest::Url::parse(&c.host) {
            Ok(url) => {
                has |= url.password().is_some();
                c.host = url.host_str().unwrap_or("").into();
            }
            Err(_) => c.host = String::new(),
        }
    }
    let mut v = serde_json::to_value(c).unwrap();
    v["has_password"] = json!(has);
    v
}
#[tauri::command]
pub fn db_connections(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    Ok(state
        .work()?
        .vault
        .databases()
        .into_iter()
        .map(view)
        .collect())
}
#[tauri::command]
pub fn db_save(state: State<'_, Runtime>, mut connection: DbConnection) -> ApiResult<Value> {
    let w = state.work()?;
    if connection.label.trim().is_empty()
        || connection.label.len() > 128
        || connection.host.len() > 253
    {
        return Err(ApiError::new("invalid", "Periksa nama dan alamat database"));
    }
    if connection.engine != DbEngine::Sqlite && (connection.host.is_empty() || connection.port == 0)
    {
        return Err(ApiError::new(
            "invalid",
            "Alamat dan port database wajib diisi",
        ));
    }
    if connection.host.contains("://") {
        return Err(ApiError::new(
            "invalid",
            "Masukkan hostname; kredensial diisi melalui kolom terpisah",
        ));
    }
    if let Some(id) = connection.ssh_host_id.as_ref() {
        w.target(id)?;
    }
    if connection.password.is_none() {
        connection.password = w
            .vault
            .databases()
            .into_iter()
            .find(|c| c.id == connection.id)
            .and_then(|c| c.password);
    }
    connection.deleted = false;
    w.vault
        .upsert_database(connection)
        .map(view)
        .map_err(|e| w.error(e))
}
#[tauri::command]
pub fn db_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    w.vault.delete_database(id).map_err(|e| w.error(e))
}
#[tauri::command]
pub async fn db_pick_sqlite(state: State<'_, Runtime>) -> ApiResult<Option<String>> {
    let w = state.work()?;
    let f = rfd::AsyncFileDialog::new()
        .add_filter("SQLite", &["db", "sqlite", "sqlite3"])
        .pick_file()
        .await;
    w.check()?;
    Ok(f.map(|f| f.path().to_string_lossy().into()))
}
#[tauri::command]
pub async fn db_connect(state: State<'_, Runtime>, id: String) -> ApiResult<String> {
    let w = state.work()?;
    if w.db_sessions.lock().unwrap().len() >= 8 {
        return Err(ApiError::new("limit", "Maksimal 8 database terbuka"));
    }
    let c = w
        .vault
        .databases()
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| ApiError::new("not_found", "Database tidak ditemukan"))?;
    let ssh = c
        .ssh_host_id
        .as_deref()
        .map(|id| w.target(id))
        .transpose()?;
    let session = tokio::select! {_=w.cancel.cancelled()=>return Err(ApiError::locked()),r=DbSession::connect(c,ssh)=>r.map_err(|e|w.error(e))?};
    w.check()?;
    let session_id = uuid::Uuid::new_v4().to_string();
    w.db_sessions
        .lock()
        .unwrap()
        .insert(session_id.clone(), session);
    Ok(session_id)
}
fn session(w: &crate::state::Workspace, id: &str) -> ApiResult<Arc<DbSession>> {
    w.db_sessions
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Database sudah ditutup"))
}
#[tauri::command]
pub async fn db_databases(state: State<'_, Runtime>, session_id: String) -> ApiResult<Vec<String>> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.databases()) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan daftar database habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn db_use_database(
    state: State<'_, Runtime>,
    session_id: String,
    database: String,
) -> ApiResult<bool> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(20), s.use_database(database)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu perpindahan database habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn db_tables_in(
    state: State<'_, Runtime>,
    session_id: String,
    database: String,
) -> ApiResult<Vec<goshell_core::DbTable>> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.tables_in(database)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan tabel habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn db_columns(
    state: State<'_, Runtime>,
    session_id: String,
    schema: String,
    table: String,
) -> ApiResult<QueryResult> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.columns(schema, table)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan struktur tabel habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn db_tables(
    state: State<'_, Runtime>,
    session_id: String,
) -> ApiResult<Vec<goshell_core::DbTable>> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {_=w.cancel.cancelled()=>Err(ApiError::locked()),r=tokio::time::timeout(Duration::from_secs(30),s.tables())=>r.map_err(|_|ApiError::new("timeout","Waktu pembacaan tabel habis"))?.map_err(|e|w.error(e))}
}
#[tauri::command]
pub async fn db_run(
    state: State<'_, Runtime>,
    session_id: String,
    sql: String,
) -> ApiResult<QueryResult> {
    let w = state.work()?;
    if sql.len() > 256 * 1024 {
        return Err(ApiError::new("limit", "Query maksimal 256 KiB"));
    }
    let s = session(&w, &session_id)?;
    let cancel_tok = w.cancel.child_token();
    w.db_cancels
        .lock()
        .unwrap()
        .insert(session_id.clone(), cancel_tok.clone());
    let res = tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        _ = cancel_tok.cancelled() => Err(ApiError::new("cancelled", "Kueri dibatalkan")),
        r = tokio::time::timeout(Duration::from_secs(60), s.run(sql)) => match r {
            Ok(Err(CoreError::Db { msg })) if msg == "Kueri dibatalkan" => {
                Err(ApiError::new("cancelled", "Kueri dibatalkan"))
            }
            Ok(result) => result.map_err(|e| w.error(e)),
            Err(_) => {
                // Hentikan juga di server (PostgreSQL/MySQL/SQLite) sebelum sesi ditutup,
                // agar kueri tidak terus berjalan tanpa pemilik.
                if s.can_cancel() {
                    let _ = s.cancel().await;
                }
                w.db_sessions.lock().unwrap().remove(&session_id);
                Err(ApiError::new(
                    "timeout",
                    "Query melewati 60 detik; sesi ditutup. Periksa status transaksi di server sebelum mengulang.",
                ))
            }
        }
    };
    w.db_cancels.lock().unwrap().remove(&session_id);
    res
}

/// Batalkan kueri yang sedang berjalan. PostgreSQL, MySQL/MariaDB, dan SQLite dihentikan di server
/// (`DbSession::cancel`), lalu `db_run` selesai dengan galat `cancelled` dan koneksi tetap bisa dipakai.
/// Engine lain, atau bila pembatalan di server gagal: berhenti menunggu hasil (kueri mungkin tetap
/// berjalan di server).
#[tauri::command]
pub async fn db_cancel(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let w = state.work()?;
    if !w.db_cancels.lock().unwrap().contains_key(&session_id) {
        return Ok(());
    }
    if let Ok(s) = session(&w, &session_id) {
        // `cancel` mencatat `db.cancel` di audit sendiri (berhasil maupun gagal)
        if s.can_cancel() && matches!(s.cancel().await, Ok(true)) {
            return Ok(());
        }
    }
    if let Some(tok) = w.db_cancels.lock().unwrap().remove(&session_id) {
        tok.cancel();
        w.vault.audit(
            "db.cancel".into(),
            session_id,
            "Berhenti menunggu hasil kueri (pembatalan di server tidak tersedia)".into(),
            true,
        );
    }
    Ok(())
}

/// DDL asli dari server (MySQL/MariaDB, SQLite). `None` = UI memakai DDL sintesis dari struktur kolom.
#[tauri::command]
pub async fn db_table_ddl(
    state: State<'_, Runtime>,
    session_id: String,
    schema: String,
    table: String,
) -> ApiResult<Option<String>> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.table_ddl(schema, table)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan DDL habis"))?
            .map_err(|e| w.error(e)),
    }
}

/// Relasi Foreign Key pada `database` (lihat `DbSession::foreign_keys`).
#[tauri::command]
pub async fn db_foreign_keys(
    state: State<'_, Runtime>,
    session_id: String,
    database: String,
) -> ApiResult<Vec<DbRelation>> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.foreign_keys(database)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan relasi habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub fn db_meta_load(state: State<'_, Runtime>) -> ApiResult<Option<String>> {
    Ok(state.work()?.vault.db_meta())
}

#[tauri::command]
pub fn db_meta_save(state: State<'_, Runtime>, json: String) -> ApiResult<()> {
    let w = state.work()?;
    if json.len() > 2 * 1024 * 1024 {
        return Err(ApiError::new("limit", "Metadata database melebihi batas 2 MiB"));
    }
    let _: Value = serde_json::from_str(&json)
        .map_err(|_| ApiError::new("invalid", "Format JSON metadata database tidak valid"))?;
    w.vault.set_db_meta(json).map_err(|e| w.error(e))
}
#[tauri::command]
pub async fn db_preview(
    state: State<'_, Runtime>,
    session_id: String,
    schema: String,
    table: String,
    offset: u64,
) -> ApiResult<Value> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    let sql = s.page_sql(schema, table, 200, offset);
    let result = db_run(state, session_id, sql.clone()).await?;
    Ok(json!({"sql":sql,"result":result}))
}
#[tauri::command]
pub fn db_disconnect(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let w = state.work()?;
    w.db_sessions.lock().unwrap().remove(&session_id);
    Ok(())
}
#[tauri::command]
pub async fn export_csv(
    state: State<'_, Runtime>,
    columns: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
) -> ApiResult<bool> {
    let w = state.work()?;
    if rows.len() > 5000 || columns.len() > 256 {
        return Err(ApiError::new("limit", "Hasil terlalu besar"));
    }
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut csv = String::from("\u{feff}");
    csv += &columns
        .iter()
        .map(|s| quote(s))
        .collect::<Vec<_>>()
        .join(",");
    csv += "\r\n";
    for row in rows {
        csv += &row
            .iter()
            .map(|s| quote(s.as_deref().unwrap_or("")))
            .collect::<Vec<_>>()
            .join(",");
        csv += "\r\n";
        if csv.len() > 32 * 1024 * 1024 {
            return Err(ApiError::new("limit", "CSV maksimal 32 MiB"));
        }
    }
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_file_name("goshell-result.csv")
        .save_file()
        .await
    else {
        return Ok(false);
    };
    w.check()?;
    tokio::fs::write(file.path(), csv).await?;
    Ok(true)
}
