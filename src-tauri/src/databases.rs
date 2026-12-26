use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::{
    CoreError, DbBatchResult, DbConnection, DbDdl, DbEngine, DbRelation, DbSession, QueryResult,
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tauri::State;

/// Nama host pertama dari URI koneksi, tanpa kredensial (URI replica set memuat beberapa host).
fn uri_host(uri: &str) -> String {
    let rest = uri.split_once("://").map_or("", |(_, r)| r);
    let hosts = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hosts = hosts.rsplit_once('@').map_or(hosts, |(_, h)| h);
    let first = hosts.split(',').next().unwrap_or("");
    match first.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or("").into(),
        None => first.split(':').next().unwrap_or("").into(),
    }
}

fn view(mut c: DbConnection) -> Value {
    let mut has = c.password.as_deref().is_some_and(|p| !p.is_empty());
    c.password = None;
    // Older vaults allowed MongoDB URIs. Never send embedded URI credentials to the webview.
    if c.host.contains("://") {
        has |= reqwest::Url::parse(&c.host).is_ok_and(|u| u.password().is_some());
        c.host = uri_host(&c.host);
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
    let saved = w
        .vault
        .databases()
        .into_iter()
        .find(|c| c.id == connection.id);
    if !connection.id.is_empty() && saved.is_none() {
        return Err(ApiError::new(
            "not_found",
            "Koneksi ini sudah dihapus dari perangkat lain",
        ));
    }
    // `view` hanya mengirim nama host dari URI MongoDB (Windows/Android): bila tidak diubah, URI aslinya dipertahankan
    if let Some(s) = &saved
        && s.engine == connection.engine
        && s.host.contains("://")
        && uri_host(&s.host) == connection.host
    {
        connection.host = s.host.clone();
    } else if connection.host.contains("://") {
        return Err(ApiError::new(
            "invalid",
            "Masukkan hostname; kredensial diisi melalui kolom terpisah",
        ));
    }
    if let Some(id) = connection.ssh_host_id.as_ref() {
        w.target(id)?;
    }
    if connection.password.is_none() {
        connection.password = saved.and_then(|c| c.password);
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
    let (session, database) = open(&w, &id, None).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    w.db_active
        .lock()
        .unwrap()
        .insert(session_id.clone(), (id, database));
    w.db_sessions
        .lock()
        .unwrap()
        .insert(session_id.clone(), session);
    Ok(session_id)
}

/// Sambungkan koneksi tersimpan, dengan database lain bila diminta. Mengembalikan nama database yang tersambung.
async fn open(
    w: &Arc<crate::state::Workspace>,
    id: &str,
    database: Option<String>,
) -> ApiResult<(Arc<DbSession>, String)> {
    let mut c = w
        .vault
        .databases()
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| ApiError::new("not_found", "Database tidak ditemukan"))?;
    if let Some(d) = database {
        c.database = d;
    }
    let database = if c.database.is_empty() && c.engine == DbEngine::Postgres {
        "postgres".into()
    } else {
        c.database.clone()
    };
    let ssh = c
        .ssh_host_id
        .as_deref()
        .map(|id| w.target(id))
        .transpose()?;
    let session = tokio::select! {_=w.cancel.cancelled()=>return Err(ApiError::locked()),r=DbSession::connect(c,ssh)=>r.map_err(|e|w.error(e))?};
    w.check()?;
    Ok((session, database))
}
/// Tutup sesi beserta semua sambungan PostgreSQL-nya.
fn close(w: &crate::state::Workspace, id: &str) {
    w.db_sessions.lock().unwrap().remove(id);
    w.db_idle.lock().unwrap().retain(|(s, _), _| s != id);
    w.db_active.lock().unwrap().remove(id);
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
    use_database(&state.work()?, session_id, database).await
}

/// Ada transaksi PostgreSQL yang masih terbuka? Sambungan yang sudah mati atau transaksi yang sudah gagal = tidak.
async fn in_transaction(s: &DbSession) -> bool {
    let probe = async {
        s.run_quiet("SAVEPOINT goshell_pindah".into()).await?;
        s.run_quiet("RELEASE SAVEPOINT goshell_pindah".into()).await
    };
    matches!(
        tokio::time::timeout(Duration::from_secs(10), probe).await,
        Ok(Ok(_))
    )
}

async fn use_database(
    w: &Arc<crate::state::Workspace>,
    session_id: String,
    database: String,
) -> ApiResult<bool> {
    let s = session(w, &session_id)?;
    let switched = tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(20), s.use_database(database.clone())) => r
            .map_err(|_| ApiError::new("timeout", "Waktu perpindahan database habis"))?
            .map_err(|e| w.error(e)),
    }?;
    if switched {
        return Ok(true);
    }
    // PostgreSQL tidak bisa pindah database dalam satu sambungan: sambung ulang ke database yang diminta,
    // supaya tabel yang tampil dan perintah yang dijalankan tidak mengenai database lain
    let (id, active) = w
        .db_active
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Database sudah ditutup"))?;
    if active == database {
        return Ok(true);
    }
    let keep = in_transaction(&s).await;
    let idle = w
        .db_idle
        .lock()
        .unwrap()
        .remove(&(session_id.clone(), database.clone()));
    let next = match idle {
        Some(s) if in_transaction(&s).await => s,
        Some(_) => {
            return Err(ApiError::new(
                "closed",
                format!(
                    "Sambungan ke {database} terputus; transaksi yang terbuka di sana sudah dibatalkan server. Buka lagi untuk menyambung ulang."
                ),
            ));
        }
        None => open(w, &id, Some(database.clone())).await?.0,
    };
    let mut sessions = w.db_sessions.lock().unwrap();
    // Bisa ditutup pengguna selagi menyambung
    let slot = sessions
        .get_mut(&session_id)
        .ok_or_else(|| ApiError::new("closed", "Database sudah ditutup"))?;
    let previous = std::mem::replace(slot, next);
    // Transaksi yang masih terbuka tidak boleh hilang: sambungannya disimpan. Selain itu ditutup, supaya database yang
    // ditinggalkan bisa dihapus/diganti nama dan sambungan tidak menumpuk.
    if keep {
        w.db_idle
            .lock()
            .unwrap()
            .insert((session_id.clone(), active), previous);
    }
    w.db_active
        .lock()
        .unwrap()
        .insert(session_id, (id, database));
    Ok(true)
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
                close(&w, &session_id);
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

/// Simpan perubahan tabel sebagai satu kesatuan (lihat `DbSession::run_atomic`): semuanya, atau tidak satu pun.
#[tauri::command]
pub async fn db_run_atomic(
    state: State<'_, Runtime>,
    session_id: String,
    statements: Vec<String>,
    one_row: bool,
) -> ApiResult<DbBatchResult> {
    let w = state.work()?;
    if statements.iter().map(String::len).sum::<usize>() > 32 * 1024 * 1024 {
        return Err(ApiError::new(
            "limit",
            "Perubahan maksimal 32 MiB sekali simpan",
        ));
    }
    let s = session(&w, &session_id)?;
    let cancel = w.cancel.child_token();
    w.db_cancels
        .lock()
        .unwrap()
        .insert(session_id.clone(), cancel.clone());
    let res = tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        // Engine tanpa pembatalan di server: transaksi tidak boleh ditinggal terbuka, jadi sesinya ditutup
        _ = cancel.cancelled() => {
            close(&w, &session_id);
            Err(ApiError::new("cancelled", "Penyimpanan dibatalkan; sesi database ditutup"))
        }
        r = tokio::time::timeout(Duration::from_secs(300), s.run_atomic(statements, one_row)) => match r {
            Ok(r) => r.map_err(|e| w.error(e)),
            Err(_) => {
                if s.can_cancel() {
                    let _ = s.cancel().await;
                }
                close(&w, &session_id);
                Err(ApiError::new(
                    "timeout",
                    "Penyimpanan melewati 5 menit; dibatalkan dan sesi ditutup",
                ))
            }
        },
    };
    w.db_cancels.lock().unwrap().remove(&session_id);
    res
}

/// Baris tabel dengan tiap sel sebagai literal SQL (untuk salinan dump).
#[tauri::command]
pub async fn db_run_literals(
    state: State<'_, Runtime>,
    session_id: String,
    sql: String,
) -> ApiResult<QueryResult> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(60), s.run_literals(sql)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan data habis"))?
            .map_err(|e| w.error(e)),
    }
}

#[tauri::command]
pub async fn db_dump_ddl(
    state: State<'_, Runtime>,
    session_id: String,
    schema: String,
    table: String,
) -> ApiResult<DbDdl> {
    let w = state.work()?;
    let s = session(&w, &session_id)?;
    tokio::select! {
        _ = w.cancel.cancelled() => Err(ApiError::locked()),
        r = tokio::time::timeout(Duration::from_secs(30), s.dump_ddl(schema, table)) => r
            .map_err(|_| ApiError::new("timeout", "Waktu pembacaan DDL habis"))?
            .map_err(|e| w.error(e)),
    }
}

/// DDL dari katalog server.
#[tauri::command]
pub async fn db_table_ddl(
    state: State<'_, Runtime>,
    session_id: String,
    schema: String,
    table: String,
) -> ApiResult<String> {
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
        return Err(ApiError::new(
            "limit",
            "Metadata database melebihi batas 2 MiB",
        ));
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
    close(&w, &session_id);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Server sungguhan: isi GOSHELL_TEST_PG dengan port-nya, password "rahasia".
    #[tokio::test]
    async fn pindah_database_postgres_tidak_membatalkan_transaksi() {
        let Some(port) = std::env::var("GOSHELL_TEST_PG")
            .ok()
            .filter(|p| !p.is_empty())
        else {
            eprintln!("lewati: GOSHELL_TEST_PG kosong");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.goshell");
        let vault =
            goshell_core::Vault::create(path.to_string_lossy().into(), "dummy-vault-uji".into())
                .unwrap();
        let c = serde_json::from_value(json!({
            "id": "", "label": "uji", "engine": "postgres", "host": "127.0.0.1",
            "port": port.parse::<u16>().unwrap(), "username": "postgres", "password": "rahasia",
            "database": "", "file_path": "", "tls": false, "ssh_host_id": null, "color": "",
            "updated_at": 0, "deleted": false
        }))
        .unwrap();
        let id = vault.upsert_database(c).unwrap().id;
        let w = Arc::new(crate::state::Workspace::new(vault));
        let (s, database) = open(&w, &id, None).await.unwrap();
        w.db_sessions.lock().unwrap().insert("s".into(), s);
        w.db_active
            .lock()
            .unwrap()
            .insert("s".into(), (id, database));
        let run = async |sql: &str| {
            let r = session(&w, "s").unwrap().run(sql.into()).await.unwrap();
            r.rows.first().and_then(|b| b[0].clone())
        };
        let pindah = async |d: &str| use_database(&w, "s".into(), d.into()).await;

        assert_eq!(run("SELECT current_database()").await.unwrap(), "postgres");
        run("BEGIN").await;
        run("CREATE TEMP TABLE belum_commit AS SELECT 7 AS n").await;
        assert!(pindah("template1").await.unwrap());
        assert_eq!(run("SELECT current_database()").await.unwrap(), "template1");
        // Gagal pindah: tetap di database yang sekarang
        assert!(pindah("tidak_ada").await.is_err());
        assert_eq!(run("SELECT current_database()").await.unwrap(), "template1");
        assert!(pindah("postgres").await.unwrap());
        assert_eq!(run("SELECT n FROM belum_commit").await.unwrap(), "7");
        run("ROLLBACK").await;
        // Tanpa transaksi, sambungan yang ditinggalkan ditutup
        assert!(w.db_idle.lock().unwrap().is_empty());
        assert!(pindah("template1").await.unwrap());
        assert!(w.db_idle.lock().unwrap().is_empty());

        // Sambungan bertransaksi yang diputus server: diberitahukan sekali, lalu tersambung lagi
        assert!(pindah("postgres").await.unwrap());
        run("BEGIN").await;
        let pid = run("SELECT pg_backend_pid()").await.unwrap();
        assert!(pindah("template1").await.unwrap());
        assert_eq!(w.db_idle.lock().unwrap().len(), 1);
        run(&format!("SELECT pg_terminate_backend({pid})")).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(pindah("postgres").await.is_err());
        assert!(pindah("postgres").await.unwrap());
        assert_eq!(run("SELECT current_database()").await.unwrap(), "postgres");
        run("BEGIN").await;
        assert!(pindah("template1").await.unwrap());
        close(&w, "s");
        assert!(w.db_idle.lock().unwrap().is_empty() && session(&w, "s").is_err());
    }
}
