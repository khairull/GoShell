//! Klien database: PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse.
//! Bisa langsung, atau lewat tunnel SSH (port lokal sementara yang diteruskan via russh).
//!
//! TLS: sertifikat server divalidasi secara default (`tls_verify`), dengan CA tambahan opsional
//! (`tls_ca_pem`). Lihat docs/RANCANGAN.md §8.3.
//!
//! Semua nilai dikembalikan sebagai teks agar mudah ditampilkan di tabel hasil.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::CoreError;
use crate::model::{DbConnection, DbEngine};
use crate::ssh::{self, SshTarget};

/// Batas baris yang dikembalikan per query (sisanya dipotong).
const MAX_ROWS: usize = 5000;

/// Koneksi yang putus diam-diam (VPN mati, laptop tidur) ketahuan dalam ±1 menit, bukan menunggu berjam-jam.
const KEEPALIVE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, serde::Serialize)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Baris terpengaruh (INSERT/UPDATE/DELETE) jika diketahui.
    pub affected: Option<u64>,
    pub elapsed_ms: u64,
    /// `true` jika hasil dipotong di MAX_ROWS.
    pub truncated: bool,
}

/// Hasil `DbSession::run_atomic`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DbBatchResult {
    /// Baris yang berubah per pernyataan (0 bila engine tidak memberi tahu).
    pub affected: Vec<u64>,
    /// Pengguna sedang membuka transaksi sendiri di sesi ini: perubahan ikut transaksi itu dan baru tersimpan
    /// setelah COMMIT-nya.
    pub in_transaction: bool,
}

/// Satu syarat pencarian (tab "Cari" ala phpMyAdmin).
///
/// `op`: `=`, `!=`, `>`, `>=`, `<`, `<=`, `LIKE`, `LIKE %...%`, `NOT LIKE`, `NOT LIKE %...%`,
/// `IN (...)`, `NOT IN (...)`, `BETWEEN`, `NOT BETWEEN`, `IS NULL`, `IS NOT NULL`, `= ''`, `!= ''`.
/// Syarat dengan nilai kosong diabaikan (kecuali operator tanpa nilai).
#[derive(Debug, Clone, serde::Serialize)]
pub struct DbFilter {
    pub column: String,
    pub op: String,
    pub value: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DbTable {
    pub schema: String,
    pub name: String,
    pub is_view: bool,
    /// Perkiraan jumlah baris (statistik server), jika tersedia.
    pub rows: Option<u64>,
    /// Ukuran data + index dalam byte, jika tersedia.
    pub size_bytes: Option<u64>,
}

/// Relasi Foreign Key antar tabel (untuk daftar relasi di tab Struktur dan diagram ERD).
/// Satu baris per pasangan kolom; FK komposit menjadi beberapa baris dengan `constraint_name` sama.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DbRelation {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub constraint_name: String,
}

fn db_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Db { msg: e.to_string() }
}

enum Conn {
    Pg(tokio_postgres::Client),
    My(mysql_async::Conn),
    Ms(tiberius::Client<Compat<TcpStream>>),
    Lite(Arc<std::sync::Mutex<rusqlite::Connection>>),
    Redis(redis::aio::MultiplexedConnection),
    Mongo(mongodb::Client, mongodb::Database),
    Ch(ClickHouse),
}

struct ClickHouse {
    http: reqwest::Client,
    base: String,
    user: String,
    password: String,
    database: String,
}

/// Tunnel SSH: listener lokal yang meneruskan setiap koneksi ke host:port tujuan di sisi server.
struct Tunnel {
    _handle: Arc<russh::client::Handle<ssh::Client>>,
    task: JoinHandle<()>,
    cancel: tokio_util::sync::CancellationToken,
    port: u16,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

async fn open_tunnel(
    target: &SshTarget,
    dest_host: String,
    dest_port: u16,
) -> Result<Tunnel, CoreError> {
    let handle = Arc::new(ssh::connect(target).await?);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let h = handle.clone();
    let cancel = tokio_util::sync::CancellationToken::new();
    let token = cancel.clone();
    let task = tokio::spawn(async move {
        while let Ok((mut tcp, peer)) = listener.accept().await {
            let h = h.clone();
            let dest = dest_host.clone();
            let cancel = token.clone();
            tokio::spawn(async move {
                let channel = tokio::select! {
                    _ = cancel.cancelled() => return,
                    result = tokio::time::timeout(Duration::from_secs(20), h.channel_open_direct_tcpip(
                        dest,
                        dest_port as u32,
                        peer.ip().to_string(),
                        peer.port() as u32,
                    )) => result,
                };
                if let Ok(Ok(ch)) = channel {
                    let mut stream = ch.into_stream();
                    tokio::select! {_=cancel.cancelled()=>{},_=tokio::io::copy_bidirectional(&mut tcp, &mut stream)=>{}}
                }
            });
        }
    });
    Ok(Tunnel {
        _handle: handle,
        task,
        port,
        cancel,
    })
}

pub struct DbSession {
    engine: DbEngine,
    conn: Mutex<Conn>,
    _tunnel: Option<Tunnel>,
    /// Ringkasan koneksi untuk audit log.
    who: String,
    /// Konfigurasi & alamat yang dipakai `connect_engine`, agar koneksi kedua (untuk membatalkan
    /// kueri) bisa dibuka lewat tunnel yang sama (listener tunnel menerima banyak koneksi).
    cfg: DbConnection,
    host: String,
    port: u16,
    tunneled: bool,
    /// PID backend PostgreSQL / id koneksi MySQL-MariaDB untuk `pg_cancel_backend` / `KILL QUERY`.
    backend_id: Option<u64>,
    /// Pemutus kueri SQLite yang sedang berjalan (tidak perlu mengunci koneksi).
    lite_interrupt: Option<rusqlite::InterruptHandle>,
    /// Diset oleh `cancel()`; kueri yang gagal setelahnya dilaporkan sebagai "Kueri dibatalkan".
    cancel_requested: std::sync::atomic::AtomicBool,
}

impl DbSession {
    /// Sambungkan ke database. `ssh` diisi jika koneksi lewat tunnel SSH.

    pub async fn connect(
        conn: DbConnection,
        ssh: Option<SshTarget>,
    ) -> Result<Arc<Self>, CoreError> {
        // URI menyebut alamat server sendiri, jadi akan dihubungi langsung dan diam-diam melewati tunnel
        if ssh.is_some() && conn.engine == DbEngine::Mongodb && conn.host.starts_with("mongodb") {
            return Err(db_err(
                "URI MongoDB tidak bisa dipakai bersama tunnel SSH — isi kolom Host dan Port dengan alamat servernya, atau matikan tunnel",
            ));
        }
        let tunnel = match (&ssh, conn.engine) {
            (Some(t), e) if e != DbEngine::Sqlite => {
                Some(open_tunnel(t, conn.host.clone(), conn.port).await?)
            }
            _ => None,
        };
        let (host, port) = match &tunnel {
            Some(t) => ("127.0.0.1".to_string(), t.port),
            None => (conn.host.clone(), conn.port),
        };
        let who = describe(&conn);
        let fut = connect_engine(&conn, host.clone(), port, tunnel.is_some());
        let res = tokio::time::timeout(Duration::from_secs(25), fut)
            .await
            .map_err(|_| db_err("waktu koneksi habis (25 detik)"))
            .and_then(|r| r);
        let tls = if !conn.tls {
            "tanpa TLS"
        } else if conn.tls_verify {
            "TLS terverifikasi"
        } else {
            "TLS TANPA verifikasi"
        };
        let via = if tunnel.is_some() {
            ", lewat tunnel SSH"
        } else {
            ""
        };
        match &res {
            Ok(_) => crate::audit::record("db.connect", &who, &format!("{tls}{via}"), true),
            Err(e) => crate::audit::record("db.connect", &who, &format!("{tls}{via} — {e}"), false),
        }
        let c = res?;
        let (backend_id, lite_interrupt) = match &c {
            Conn::Pg(pg) => {
                let pid = pg
                    .query_one("SELECT pg_backend_pid()", &[])
                    .await
                    .ok()
                    .and_then(|r| r.try_get::<_, i32>(0).ok());
                (pid.and_then(|p| u64::try_from(p).ok()), None)
            }
            Conn::My(my) => (Some(u64::from(my.id())), None),
            Conn::Lite(l) => (None, Some(l.lock().unwrap().get_interrupt_handle())),
            _ => (None, None),
        };
        let tunneled = tunnel.is_some();
        Ok(Arc::new(Self {
            engine: conn.engine,
            conn: Mutex::new(c),
            _tunnel: tunnel,
            who,
            cfg: conn,
            host,
            port,
            tunneled,
            backend_id,
            lite_interrupt,
            cancel_requested: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    /// `true` bila kueri yang sedang berjalan bisa dihentikan di server lewat `cancel()`
    /// (PostgreSQL, MySQL/MariaDB, SQLite).
    pub fn can_cancel(&self) -> bool {
        match self.engine {
            DbEngine::Postgres | DbEngine::Mysql | DbEngine::Mariadb => self.backend_id.is_some(),
            DbEngine::Sqlite => self.lite_interrupt.is_some(),
            _ => false,
        }
    }

    /// Minta server menghentikan kueri yang sedang berjalan di sesi ini. Tidak mengunci koneksi utama
    /// (mutex-nya sedang dipegang kueri tersebut): PostgreSQL/MySQL memakai koneksi kedua yang langsung
    /// ditutup lagi, SQLite memakai interrupt handle. Koneksi utama tetap bisa dipakai sesudahnya.
    /// `Ok(false)` = engine tidak mendukung pembatalan di server. Port dari core Windows.
    pub async fn cancel(&self) -> Result<bool, CoreError> {
        use std::sync::atomic::Ordering;
        if !self.can_cancel() {
            return Ok(false);
        }
        self.cancel_requested.store(true, Ordering::SeqCst);
        let res: Result<String, CoreError> = match (
            self.engine,
            self.backend_id,
            &self.lite_interrupt,
        ) {
            (DbEngine::Sqlite, _, Some(h)) => {
                h.interrupt();
                Ok("interrupt SQLite".into())
            }
            (DbEngine::Postgres | DbEngine::Mysql | DbEngine::Mariadb, Some(id), _) => {
                let work = async {
                    let c = connect_engine(&self.cfg, self.host.clone(), self.port, self.tunneled)
                        .await?;
                    match c {
                        Conn::Pg(pg) => {
                            let sql = format!("SELECT pg_cancel_backend({id})");
                            let rows = pg.simple_query(&sql).await.map_err(db_err)?;
                            let accepted = rows.iter().any(|m| match m {
                                tokio_postgres::SimpleQueryMessage::Row(r) => r.get(0) == Some("t"),
                                _ => false,
                            });
                            if !accepted {
                                return Err(db_err(
                                    "server menolak pembatalan (proses tidak ditemukan atau tidak ada izin)",
                                ));
                            }
                            Ok(sql)
                        }
                        Conn::My(mut my) => {
                            use mysql_async::prelude::Queryable;
                            let sql = format!("KILL QUERY {id}");
                            let r = my.query_drop(&sql).await.map_err(db_err);
                            let _ = my.disconnect().await;
                            r.map(|_| sql)
                        }
                        _ => Err(db_err("engine tidak mendukung pembatalan")),
                    }
                };
                tokio::time::timeout(Duration::from_secs(15), work)
                    .await
                    .map_err(|_| db_err("waktu koneksi pembatalan habis (15 detik)"))
                    .and_then(|r| r)
            }
            _ => Err(db_err("engine tidak mendukung pembatalan")),
        };
        match &res {
            Ok(d) => crate::audit::record("db.cancel", &self.who, d, true),
            Err(e) => {
                // Pembatalan gagal: kueri tetap berjalan, jangan labeli kegagalan lain sebagai "dibatalkan"
                self.cancel_requested.store(false, Ordering::SeqCst);
                crate::audit::record("db.cancel", &self.who, &e.to_string(), false);
            }
        }
        res.map(|_| true)
    }

    /// Jalankan SQL dari pengguna (dicatat di audit log); mengembalikan hasil dari statement
    /// terakhir yang mengembalikan baris.
    pub async fn run(&self, sql: String) -> Result<QueryResult, CoreError> {
        use std::sync::atomic::Ordering;
        self.cancel_requested.store(false, Ordering::SeqCst);
        let mut r = self.run_inner(sql.clone()).await;
        if r.is_err() && self.cancel_requested.swap(false, Ordering::SeqCst) {
            r = Err(CoreError::Db {
                msg: "Kueri dibatalkan".into(),
            });
        }
        let detail = match &r {
            Ok(q) => format!("{} baris", q.affected.unwrap_or(q.rows.len() as u64)),
            Err(_) => "Query gagal; lihat hasil di panel database".into(),
        };
        crate::audit::record("db.query", &self.who, &detail, r.is_ok());
        r
    }

    /// Jalankan beberapa pernyataan sebagai satu kesatuan: semuanya tersimpan, atau tidak satu pun.
    /// `one_row`: tiap pernyataan harus mengenai tepat satu baris (ubah sel, hapus/tambah baris dari tabel);
    /// bila tidak, semuanya dibatalkan. Transaksi yang sedang dibuka pengguna di sesi ini tidak ikut di-COMMIT.
    pub async fn run_atomic(
        &self,
        statements: Vec<String>,
        one_row: bool,
    ) -> Result<DbBatchResult, CoreError> {
        use std::sync::atomic::Ordering;
        self.cancel_requested.store(false, Ordering::SeqCst);
        let mut r = self.atomic(&statements, one_row).await;
        if r.is_err() && self.cancel_requested.swap(false, Ordering::SeqCst) {
            r = Err(CoreError::Db {
                msg: "Kueri dibatalkan — tidak ada perubahan yang disimpan".into(),
            });
        }
        // Isi pernyataan bisa memuat data rahasia: audit hanya mencatat jumlahnya (sama dengan `run`)
        let detail = match &r {
            Ok(b) => format!(
                "{} pernyataan, {} baris",
                b.affected.len(),
                b.affected.iter().sum::<u64>()
            ),
            Err(_) => format!("{} pernyataan dibatalkan", statements.len()),
        };
        crate::audit::record("db.query", &self.who, &detail, r.is_ok());
        r
    }

    /// Seperti `run`, tetapi tiap sel sudah berupa literal SQL untuk engine ini (`NULL`, `'teks'`, `0x…`), sehingga
    /// data biner tidak rusak di berkas dump. Tidak dicatat per kueri di audit log.
    pub async fn run_literals(&self, sql: String) -> Result<QueryResult, CoreError> {
        self.run_as(sql, true).await
    }

    /// Satu perintah Redis dengan argumen apa adanya (nilai boleh berisi kutip, spasi, dan baris baru).
    pub async fn redis_command(&self, args: Vec<String>) -> Result<QueryResult, CoreError> {
        let r = match &mut *self.conn.lock().await {
            Conn::Redis(c) => redis_exec(c, &args).await.map(redis_table),
            _ => Err(db_err("perintah ini hanya untuk Redis")),
        };
        let command = args.first().map(|c| c.to_uppercase()).unwrap_or_default();
        crate::audit::record("db.query", &self.who, &command, r.is_ok());
        r
    }

    /// Nama key yang cocok dengan `pattern`, lewat SCAN sampai habis atau `limit` key ditemukan (urut abjad).
    /// Seluruh key ditelusuri bertahap, jadi pola yang jarang cocok pun ditemukan.
    pub async fn redis_scan(&self, pattern: String, limit: u32) -> Result<Vec<String>, CoreError> {
        match &mut *self.conn.lock().await {
            Conn::Redis(c) => redis_keys(c, &pattern, limit as usize).await,
            _ => Err(db_err("perintah ini hanya untuk Redis")),
        }
    }
}

impl DbSession {
    /// Jalankan perintah internal (daftar tabel, struktur, paging) tanpa dicatat per query.
    async fn run_inner(&self, sql: String) -> Result<QueryResult, CoreError> {
        self.run_as(sql, false).await
    }

    /// `lit`: sel dikembalikan sebagai literal SQL (untuk dump), bukan teks tampilan.
    async fn run_as(&self, sql: String, lit: bool) -> Result<QueryResult, CoreError> {
        let start = Instant::now();
        let mut conn = self.conn.lock().await;
        let mut r = match &mut *conn {
            Conn::Pg(c) => run_pg(c, &sql)
                .await
                .map(|r| if lit { quoted(r) } else { r })?,
            Conn::My(c) => run_my(c, &sql, lit).await?,
            Conn::Ms(c) => run_ms(c, &sql, lit).await?,
            Conn::Lite(c) => {
                let c = c.clone();
                tokio::task::spawn_blocking(move || run_lite(&c.lock().unwrap(), &sql, lit))
                    .await
                    .map_err(db_err)??
            }
            Conn::Ch(c) => {
                let r = run_ch(c, &sql).await?;
                if lit {
                    map_cells(r, |s| {
                        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
                    })
                } else {
                    r
                }
            }
            Conn::Redis(_) | Conn::Mongo(..) if lit => {
                return Err(db_err("dump hanya untuk database SQL"));
            }
            Conn::Redis(c) => run_redis(c, &sql).await?,
            Conn::Mongo(_, db) => run_mongo(db, &sql).await?,
        };
        r.elapsed_ms = start.elapsed().as_millis() as u64;
        Ok(r)
    }

    /// Inti `run_atomic`: koneksi dikunci dari awal sampai COMMIT/ROLLBACK, jadi tidak ada kueri lain yang menyela.
    async fn atomic(
        &self,
        statements: &[String],
        one_row: bool,
    ) -> Result<DbBatchResult, CoreError> {
        let mut guard = self.conn.lock().await;
        let conn = &mut *guard;
        if matches!(conn, Conn::Redis(_) | Conn::Mongo(..)) {
            return Err(db_err(
                "engine ini tidak mendukung perubahan beberapa baris sekaligus",
            ));
        }
        let tx = begin(conn).await?;
        let mut affected = vec![];
        for (i, sql) in statements.iter().enumerate() {
            let step = execute(conn, sql).await.and_then(|n| match n {
                Some(0) if one_row => Err(db_err("barisnya tidak ditemukan lagi — mungkin sudah diubah atau dihapus orang lain, atau isinya tidak bisa dicocokkan persis (tabel tanpa primary key, kolom biner)")),
                Some(n) if one_row && n > 1 => Err(db_err(format!("mengenai {n} baris, padahal seharusnya satu"))),
                n => Ok(n),
            });
            match step {
                Ok(n) => affected.push(n.unwrap_or(0)),
                Err(e) => {
                    let e = match e {
                        CoreError::Db { msg } => msg,
                        e => e.to_string(),
                    };
                    let at = if statements.len() > 1 {
                        format!("Perubahan ke-{} dari {}: ", i + 1, statements.len())
                    } else {
                        String::new()
                    };
                    let after = match (rollback(conn, tx).await, i) {
                        (_, 0) => String::new(),
                        (Ok(true), _) => {
                            " (semua perubahan dibatalkan, tidak ada yang disimpan)".into()
                        }
                        (Ok(false), n) => format!(
                            " ({n} perubahan sebelumnya sudah tersimpan karena tabel/engine ini tidak mendukung transaksi)"
                        ),
                        (Err(x), _) => format!(" (pembatalan juga gagal: {x})"),
                    };
                    return Err(db_err(format!("{at}{e}{after}")));
                }
            }
        }
        commit(conn, tx).await?;
        Ok(DbBatchResult {
            affected,
            in_transaction: tx == Tx::Savepoint,
        })
    }
}

/// Cara perubahan massal dibungkus di sesi yang mungkin sedang memegang transaksi pengguna.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tx {
    /// Transaksi baru milik kita: COMMIT / ROLLBACK sendiri.
    Own,
    /// Pengguna sudah membuka transaksi: hanya savepoint di dalamnya.
    Savepoint,
    /// Engine tanpa transaksi.
    None,
}

const SAVEPOINT: &str = "goshell_ubah";

async fn begin(conn: &mut Conn) -> Result<Tx, CoreError> {
    let sp = format!("SAVEPOINT {SAVEPOINT}");
    match conn {
        Conn::Pg(c) => match c.simple_query(&sp).await {
            Ok(_) => Ok(Tx::Savepoint),
            Err(e)
                if e.code()
                    == Some(&tokio_postgres::error::SqlState::NO_ACTIVE_SQL_TRANSACTION) =>
            {
                c.simple_query("BEGIN").await.map_err(pg_err)?;
                Ok(Tx::Own)
            }
            Err(e) => Err(pg_err(e)),
        },
        Conn::My(c) => {
            use mysql_async::{consts::StatusFlags, prelude::Queryable};
            c.query_drop("DO 0").await.map_err(db_err)?;
            let open = c.last_ok_packet().is_some_and(|p| {
                p.status_flags()
                    .contains(StatusFlags::SERVER_STATUS_IN_TRANS)
            });
            c.query_drop(if open {
                sp.as_str()
            } else {
                "START TRANSACTION"
            })
            .await
            .map_err(db_err)?;
            Ok(if open { Tx::Savepoint } else { Tx::Own })
        }
        Conn::Ms(c) => {
            let open = ms_number(c, "SELECT @@TRANCOUNT").await? > 0;
            ms_drop(
                c,
                &if open {
                    format!("SAVE TRANSACTION {SAVEPOINT}")
                } else {
                    "BEGIN TRANSACTION".into()
                },
            )
            .await?;
            Ok(if open { Tx::Savepoint } else { Tx::Own })
        }
        Conn::Lite(c) => {
            let c = c.lock().unwrap();
            let own = c.is_autocommit();
            c.execute_batch(if own { "BEGIN IMMEDIATE" } else { sp.as_str() })
                .map_err(db_err)?;
            Ok(if own { Tx::Own } else { Tx::Savepoint })
        }
        _ => Ok(Tx::None),
    }
}

async fn commit(conn: &mut Conn, tx: Tx) -> Result<(), CoreError> {
    let sql = match tx {
        Tx::Own => "COMMIT".to_string(),
        Tx::Savepoint if matches!(conn, Conn::Ms(_)) => return Ok(()), // savepoint SQL Server ikut transaksi luarnya
        Tx::Savepoint => format!("RELEASE SAVEPOINT {SAVEPOINT}"),
        Tx::None => return Ok(()),
    };
    match execute(conn, &sql).await {
        Ok(_) => Ok(()),
        // Mis. constraint DEFERRED yang baru diperiksa saat COMMIT: jangan tinggalkan transaksi menggantung
        Err(e) => {
            let _ = rollback(conn, tx).await;
            Err(e)
        }
    }
}

/// `Ok(false)` = perubahan yang sudah telanjur jalan tidak bisa ditarik lagi.
async fn rollback(conn: &mut Conn, tx: Tx) -> Result<bool, CoreError> {
    if tx == Tx::None {
        return Ok(false);
    }
    let own = tx == Tx::Own;
    match conn {
        // Error tertentu di SQL Server sudah membatalkan transaksinya sendiri
        Conn::Ms(c) => {
            let sql = if own {
                "ROLLBACK TRANSACTION".into()
            } else {
                format!("ROLLBACK TRANSACTION {SAVEPOINT}")
            };
            ms_drop(c, &format!("IF @@TRANCOUNT > 0 {sql}"))
                .await
                .map(|_| true)
        }
        Conn::Lite(c) if own && c.lock().unwrap().is_autocommit() => Ok(true),
        _ => {
            execute(
                conn,
                &if own {
                    "ROLLBACK".to_string()
                } else {
                    format!("ROLLBACK TO SAVEPOINT {SAVEPOINT}")
                },
            )
            .await?;
            // MyISAM dan sejenisnya: server memberi peringatan bahwa sebagian perubahan tidak bisa ditarik
            Ok(!matches!(conn, Conn::My(c) if c.get_warnings() > 0))
        }
    }
}

/// Satu pernyataan tanpa hasil; mengembalikan jumlah baris yang cocok/berubah bila engine memberi tahu.
async fn execute(conn: &mut Conn, sql: &str) -> Result<Option<u64>, CoreError> {
    match conn {
        Conn::Pg(c) => Ok(run_pg(c, sql).await?.affected),
        Conn::My(c) => {
            use mysql_async::prelude::Queryable;
            c.query_drop(sql).await.map_err(db_err)?;
            // "Rows matched: 1  Changed: 0": baris yang cocok, walau nilainya ternyata sama
            let info = c.info().into_owned();
            let matched = info
                .strip_prefix("Rows matched: ")
                .and_then(|s| s.split_whitespace().next()?.parse().ok());
            Ok(Some(matched.unwrap_or_else(|| c.affected_rows())))
        }
        Conn::Ms(c) => Ok(Some(
            ms_number(c, &format!("{sql}\nSELECT @@ROWCOUNT")).await?,
        )),
        Conn::Lite(c) => {
            let c = c.clone();
            let sql = sql.to_string();
            tokio::task::spawn_blocking(move || run_lite(&c.lock().unwrap(), &sql, false))
                .await
                .map_err(db_err)?
                .map(|r| r.affected)
        }
        Conn::Ch(c) => run_ch(c, sql).await.map(|_| None),
        Conn::Redis(_) | Conn::Mongo(..) => Err(db_err("bukan database SQL")),
    }
}

impl DbSession {
    /// Daftar database di server (SQLite: "main").
    pub async fn databases(&self) -> Result<Vec<String>, CoreError> {
        let sql = match self.engine {
            DbEngine::Postgres => {
                "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY 1"
            }
            DbEngine::Mysql | DbEngine::Mariadb => "SHOW DATABASES",
            DbEngine::Sqlserver => "SELECT name FROM sys.databases ORDER BY name",
            DbEngine::Sqlite => return Ok(vec!["main".into()]),
            DbEngine::Redis => return Ok((0..16).map(|i| i.to_string()).collect()),
            DbEngine::Mongodb => {
                if let Conn::Mongo(c, _) = &*self.conn.lock().await {
                    return c.list_database_names().await.map_err(db_err);
                }
                return Ok(vec![]);
            }
            DbEngine::Clickhouse => "SHOW DATABASES",
        };
        let r = self.run_inner(sql.into()).await?;
        Ok(r.rows
            .into_iter()
            .filter_map(|row| row.into_iter().next().flatten())
            .collect())
    }

    /// Tabel & view di database aktif.
    pub async fn tables(&self) -> Result<Vec<DbTable>, CoreError> {
        self.list_tables(None).await
    }

    /// Tabel & view di database tertentu (untuk pohon database ala phpMyAdmin).
    /// PostgreSQL tidak bisa lintas database: selalu database yang sedang tersambung.
    pub async fn tables_in(&self, database: String) -> Result<Vec<DbTable>, CoreError> {
        self.list_tables(Some(database)).await
    }

    /// Pindah database aktif di sesi yang sama. `false` = engine butuh sambung ulang (PostgreSQL).
    pub async fn use_database(&self, name: String) -> Result<bool, CoreError> {
        match self.engine {
            DbEngine::Mysql | DbEngine::Mariadb => {
                self.run_inner(format!("USE {}", self.ident(&name))).await?;
            }
            DbEngine::Sqlserver => {
                self.run_inner(format!("USE {}", self.ident(&name))).await?;
            }
            DbEngine::Redis => {
                let n: u32 = name
                    .parse()
                    .map_err(|_| db_err("nomor database Redis tidak valid"))?;
                self.run_inner(format!("SELECT {n}")).await?;
            }
            DbEngine::Clickhouse => {
                if let Conn::Ch(ch) = &mut *self.conn.lock().await {
                    ch.database = name;
                }
            }
            DbEngine::Mongodb => {
                if let Conn::Mongo(client, db) = &mut *self.conn.lock().await {
                    *db = client.database(&name);
                }
            }
            DbEngine::Postgres => return Ok(false),
            DbEngine::Sqlite => {}
        }
        Ok(true)
    }

    /// Struktur tabel: kolom, tipe, null, kunci, default, ekstra, komentar.
    pub async fn columns(&self, schema: String, table: String) -> Result<QueryResult, CoreError> {
        let (s, t) = (self.lit(&schema), self.lit(&table));
        let sql = match self.engine {
            DbEngine::Mysql | DbEngine::Mariadb => format!(
                "SELECT COLUMN_NAME AS `Kolom`, COLUMN_TYPE AS `Tipe`, IS_NULLABLE AS `Null`, COLUMN_KEY AS `Kunci`, \
                 NULLIF(COLUMN_DEFAULT, 'NULL') AS `Default`, EXTRA AS `Ekstra`, COLLATION_NAME AS `Collation`, COLUMN_COMMENT AS `Komentar` \
                 FROM information_schema.columns WHERE table_schema = {s} AND table_name = {t} ORDER BY ORDINAL_POSITION"
            ),
            DbEngine::Postgres => format!(
                "SELECT c.column_name AS \"Kolom\", \
                 (SELECT format_type(a.atttypid, a.atttypmod) FROM pg_attribute a \
                   WHERE a.attrelid = format('%I.%I', c.table_schema, c.table_name)::regclass AND a.attname = c.column_name) AS \"Tipe\", \
                 c.is_nullable AS \"Null\", \
                 CASE WHEN EXISTS (SELECT 1 FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage k \
                   ON k.constraint_name = tc.constraint_name AND k.table_schema = tc.table_schema \
                   WHERE tc.constraint_type = 'PRIMARY KEY' AND tc.table_schema = c.table_schema AND tc.table_name = c.table_name \
                   AND k.column_name = c.column_name) THEN 'PRI' ELSE '' END AS \"Kunci\", \
                 c.column_default AS \"Default\", \
                 col_description(format('%I.%I', c.table_schema, c.table_name)::regclass, c.ordinal_position::int) AS \"Komentar\", \
                 CASE WHEN c.is_generated = 'ALWAYS' THEN 'generated' WHEN c.is_identity = 'YES' THEN 'identity ' || lower(c.identity_generation) ELSE '' END AS \"Ekstra\" \
                 FROM information_schema.columns c WHERE c.table_schema = {s} AND c.table_name = {t} ORDER BY c.ordinal_position"
            ),
            DbEngine::Sqlserver => match self.run_inner(self.ms_columns_sql(&schema, &table)).await
            {
                Ok(r) if !r.rows.is_empty() => return Ok(r),
                // Katalog sys.* tidak terbaca (hak akses): nama & tipe saja, tanpa kunci
                _ => format!(
                    "SELECT COLUMN_NAME AS [Kolom], DATA_TYPE + COALESCE('(' + CAST(NULLIF(CHARACTER_MAXIMUM_LENGTH, -1) AS varchar) + ')', '') AS [Tipe], \
                 IS_NULLABLE AS [Null], '' AS [Kunci], COLUMN_DEFAULT AS [Default] \
                 FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA = {s} AND TABLE_NAME = {t} ORDER BY ORDINAL_POSITION"
                ),
            },
            DbEngine::Sqlite => format!(
                "SELECT name AS Kolom, type AS Tipe, CASE \"notnull\" WHEN 1 THEN 'NO' ELSE 'YES' END AS \"Null\", \
                 CASE WHEN pk > 0 THEN 'PRI' ELSE '' END AS Kunci, dflt_value AS \"Default\", \
                 CASE WHEN hidden IN (2, 3) THEN 'generated' ELSE '' END AS Ekstra FROM pragma_table_xinfo({t}) WHERE hidden <> 1"
            ),
            DbEngine::Clickhouse => format!(
                "SELECT name AS Kolom, type AS Tipe, default_expression AS `Default`, comment AS Komentar \
                 FROM system.columns WHERE database = {s} AND table = {t} ORDER BY position"
            ),
            DbEngine::Redis | DbEngine::Mongodb => return Ok(empty()),
        };
        self.run_inner(sql).await
    }

    /// Jumlah baris persis (SELECT COUNT(*)).
    pub async fn count_rows(&self, schema: String, table: String) -> Result<u64, CoreError> {
        if !self.engine_is_sql() {
            return Ok(0);
        }
        let r = self
            .run_inner(format!(
                "SELECT COUNT(*) FROM {}",
                self.qualified(&schema, &table)
            ))
            .await?;
        Ok(r.rows
            .first()
            .and_then(|row| row.first().cloned().flatten())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0))
    }

    /// Query untuk melihat isi tabel (dengan kutip identifier sesuai engine).
    pub fn preview_sql(&self, schema: String, table: String, limit: u32) -> String {
        self.page_sql(schema, table, limit, 0)
    }

    /// Query halaman data tabel (LIMIT/OFFSET sesuai engine).
    pub fn page_sql(&self, schema: String, table: String, limit: u32, offset: u64) -> String {
        self.search_sql(schema, table, vec![], false, limit, offset)
    }

    /// Query halaman data dengan syarat pencarian. `any`: gabung syarat dengan OR (cari di semua kolom),
    /// selain itu AND (form "Cari" per kolom).
    pub fn search_sql(
        &self,
        schema: String,
        table: String,
        filters: Vec<DbFilter>,
        any: bool,
        limit: u32,
        offset: u64,
    ) -> String {
        self.rows_sql(&schema, &table, &filters, any, &[], false, limit, offset)
    }

    /// Satu halaman data tabel, dengan syarat pencarian dan urutan kolom (`sort` kosong = urutan server).
    #[allow(clippy::too_many_arguments)]
    pub async fn rows(
        &self,
        schema: String,
        table: String,
        filters: Vec<DbFilter>,
        any: bool,
        sort: Vec<String>,
        desc: bool,
        limit: u32,
        offset: u64,
    ) -> Result<QueryResult, CoreError> {
        if !self.engine_is_sql() {
            return self.preview(schema, table).await;
        }
        self.run_inner(self.rows_sql(&schema, &table, &filters, any, &sort, desc, limit, offset))
            .await
    }

    /// Kueri internal aplikasi (katalog skema, indeks): sama seperti `run`, tetapi tidak dicatat di audit log.
    pub async fn run_quiet(&self, sql: String) -> Result<QueryResult, CoreError> {
        self.run_inner(sql).await
    }

    /// Satu halaman hasil pencarian.
    pub async fn search(
        &self,
        schema: String,
        table: String,
        filters: Vec<DbFilter>,
        any: bool,
        limit: u32,
        offset: u64,
    ) -> Result<QueryResult, CoreError> {
        if !self.engine_is_sql() {
            return Err(db_err("pencarian per kolom hanya untuk database SQL"));
        }
        self.run_inner(self.search_sql(schema, table, filters, any, limit, offset))
            .await
    }

    /// Jumlah baris yang cocok dengan pencarian.
    pub async fn count_search(
        &self,
        schema: String,
        table: String,
        filters: Vec<DbFilter>,
        any: bool,
    ) -> Result<u64, CoreError> {
        if !self.engine_is_sql() {
            return Ok(0);
        }
        let sql = format!(
            "SELECT COUNT(*) FROM {}{}",
            self.qualified(&schema, &table),
            self.where_sql(&filters, any)
        );
        let r = self.run_inner(sql).await?;
        Ok(r.rows
            .first()
            .and_then(|row| row.first().cloned().flatten())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0))
    }

    /// Lihat isi tabel / key / koleksi. Redis memilih perintah sesuai tipe key.
    pub async fn preview(&self, schema: String, table: String) -> Result<QueryResult, CoreError> {
        if self.engine == DbEngine::Redis {
            let t = self
                .run_inner(format!("TYPE {}", quote_arg(&table)))
                .await?;
            let kind = t
                .rows
                .first()
                .and_then(|r| r.get(1).cloned().flatten())
                .unwrap_or_default();
            let k = quote_arg(&table);
            let cmd = match kind.as_str() {
                "hash" => format!("HGETALL {k}"),
                "list" => format!("LRANGE {k} 0 499"),
                "set" => format!("SMEMBERS {k}"),
                "zset" => format!("ZRANGE {k} 0 499 WITHSCORES"),
                "stream" => format!("XRANGE {k} - + COUNT 200"),
                _ => format!("GET {k}"),
            };
            return self.run_inner(cmd).await;
        }
        self.run_inner(self.preview_sql(schema, table, 200)).await
    }

    /// Satu halaman data tabel.
    pub async fn page(
        &self,
        schema: String,
        table: String,
        limit: u32,
        offset: u64,
    ) -> Result<QueryResult, CoreError> {
        if !self.engine_is_sql() {
            return self.preview(schema, table).await;
        }
        self.run_inner(self.page_sql(schema, table, limit, offset))
            .await
    }
}

impl DbSession {
    fn engine_is_sql(&self) -> bool {
        !matches!(self.engine, DbEngine::Redis | DbEngine::Mongodb)
    }

    #[allow(clippy::too_many_arguments)]
    fn rows_sql(
        &self,
        schema: &str,
        table: &str,
        filters: &[DbFilter],
        any: bool,
        sort: &[String],
        desc: bool,
        limit: u32,
        offset: u64,
    ) -> String {
        let q = self.qualified(schema, table);
        let w = self.where_sql(filters, any);
        let keys: Vec<String> = sort
            .iter()
            .map(|c| format!("{} {}", self.ident(c), if desc { "DESC" } else { "ASC" }))
            .collect();
        let o = if keys.is_empty() {
            String::new()
        } else {
            format!(" ORDER BY {}", keys.join(", "))
        };
        match self.engine {
            DbEngine::Sqlserver if offset == 0 => format!("SELECT TOP {limit} * FROM {q}{w}{o}"),
            DbEngine::Sqlserver => format!(
                "SELECT * FROM {q}{w}{} OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY",
                if o.is_empty() {
                    " ORDER BY (SELECT NULL)"
                } else {
                    &o
                }
            ),
            DbEngine::Redis => format!("TYPE {}", quote_arg(table)),
            DbEngine::Mongodb => format!("db.{table}.find({{}})"),
            _ if offset == 0 => format!("SELECT * FROM {q}{w}{o} LIMIT {limit}"),
            _ => format!("SELECT * FROM {q}{w}{o} LIMIT {limit} OFFSET {offset}"),
        }
    }

    /// Kolom tabel SQL Server dari katalog sys: tipe lengkap, kunci utama, identity/kolom terhitung, komentar.
    fn ms_columns_sql(&self, schema: &str, table: &str) -> String {
        format!(
            "SELECT c.name AS [Kolom], \
             ty.name + CASE WHEN ty.name IN ('varchar','char','varbinary','binary') THEN '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length AS varchar(10)) END + ')' \
             WHEN ty.name IN ('nvarchar','nchar') THEN '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length / 2 AS varchar(10)) END + ')' \
             WHEN ty.name IN ('decimal','numeric') THEN '(' + CAST(c.precision AS varchar(10)) + ',' + CAST(c.scale AS varchar(10)) + ')' \
             WHEN ty.name IN ('datetime2','datetimeoffset','time') THEN '(' + CAST(c.scale AS varchar(10)) + ')' ELSE '' END AS [Tipe], \
             CASE WHEN c.is_nullable = 1 THEN 'YES' ELSE 'NO' END AS [Null], \
             CASE WHEN EXISTS (SELECT 1 FROM sys.indexes i JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
               WHERE i.is_primary_key = 1 AND i.object_id = c.object_id AND ic.column_id = c.column_id) THEN 'PRI' ELSE '' END AS [Kunci], \
             dc.definition AS [Default], \
             CASE WHEN c.is_computed = 1 THEN 'computed' WHEN c.is_identity = 1 THEN 'identity' WHEN ty.name = 'timestamp' THEN 'rowversion' ELSE '' END AS [Ekstra], \
             CAST(ep.value AS nvarchar(4000)) AS [Komentar], cc.definition AS [Rumus] \
             FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id \
             LEFT JOIN sys.default_constraints dc ON dc.object_id = c.default_object_id \
             LEFT JOIN sys.computed_columns cc ON cc.object_id = c.object_id AND cc.column_id = c.column_id \
             LEFT JOIN sys.extended_properties ep ON ep.class = 1 AND ep.major_id = c.object_id AND ep.minor_id = c.column_id AND ep.name = 'MS_Description' \
             WHERE c.object_id = OBJECT_ID({}) ORDER BY c.column_id",
            self.lit(&self.qualified(schema, table))
        )
    }

    /// Kutip identifier sesuai engine.
    fn ident(&self, s: &str) -> String {
        match self.engine {
            DbEngine::Mysql | DbEngine::Mariadb => format!("`{}`", s.replace('`', "``")),
            DbEngine::Clickhouse => format!("`{}`", s.replace('\\', "\\\\").replace('`', "\\`")),
            DbEngine::Sqlserver => format!("[{}]", s.replace(']', "]]")),
            _ => format!("\"{}\"", s.replace('"', "\"\"")),
        }
    }

    /// Klausa ` WHERE ...` dari syarat pencarian (kosong jika tidak ada syarat yang berlaku).
    fn where_sql(&self, filters: &[DbFilter], any: bool) -> String {
        let parts: Vec<String> = filters.iter().filter_map(|f| self.condition(f)).collect();
        if parts.is_empty() {
            return String::new();
        }
        format!(
            " WHERE {}",
            parts
                .iter()
                .map(|p| format!("({p})"))
                .collect::<Vec<_>>()
                .join(if any { " OR " } else { " AND " })
        )
    }

    fn condition(&self, f: &DbFilter) -> Option<String> {
        let c = self.ident(&f.column);
        // LIKE pada kolom angka/tanggal: ubah ke teks dulu di engine yang ketat tipe
        let text = match self.engine {
            DbEngine::Postgres => format!("CAST({c} AS TEXT)"),
            DbEngine::Sqlserver => format!("CAST({c} AS NVARCHAR(MAX))"),
            DbEngine::Clickhouse => format!("toString({c})"),
            _ => c.clone(),
        };
        let v = f.value.as_str();
        let list = || {
            v.split(',')
                .map(|x| self.lit(x.trim()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let pair = || {
            let (a, b) = v.split_once(',').or_else(|| {
                v.to_ascii_uppercase()
                    .find(" AND ")
                    .map(|i| (&v[..i], &v[i + 5..]))
            })?;
            Some((self.lit(a.trim()), self.lit(b.trim())))
        };
        Some(match f.op.as_str() {
            "IS NULL" => format!("{c} IS NULL"),
            "IS NOT NULL" => format!("{c} IS NOT NULL"),
            "= ''" => format!("{c} = ''"),
            "!= ''" => format!("{c} <> ''"),
            _ if v.is_empty() => return None,
            // "%...%" = cari teks: tanpa beda huruf besar/kecil di semua engine
            "LIKE %...%" => format!("{text} {} {}", self.ilike(), self.lit(&format!("%{v}%"))),
            "NOT LIKE %...%" => format!(
                "{text} NOT {} {}",
                self.ilike(),
                self.lit(&format!("%{v}%"))
            ),
            "LIKE" => format!("{text} LIKE {}", self.lit(v)),
            "NOT LIKE" => format!("{text} NOT LIKE {}", self.lit(v)),
            "IN (...)" => format!("{c} IN ({})", list()),
            "NOT IN (...)" => format!("{c} NOT IN ({})", list()),
            "BETWEEN" => {
                let (a, b) = pair()?;
                format!("{c} BETWEEN {a} AND {b}")
            }
            "NOT BETWEEN" => {
                let (a, b) = pair()?;
                format!("{c} NOT BETWEEN {a} AND {b}")
            }
            "!=" => format!("{c} <> {}", self.lit(v)),
            op @ ("=" | ">" | ">=" | "<" | "<=") => format!("{c} {op} {}", self.lit(v)),
            _ => return None,
        })
    }

    /// LIKE yang tidak membedakan huruf besar/kecil (MySQL/SQLite/SQL Server sudah begitu secara bawaan).
    fn ilike(&self) -> &'static str {
        match self.engine {
            DbEngine::Postgres | DbEngine::Clickhouse => "ILIKE",
            _ => "LIKE",
        }
    }

    /// Literal string SQL yang aman.
    fn lit(&self, s: &str) -> String {
        match self.engine {
            DbEngine::Mysql | DbEngine::Mariadb | DbEngine::Clickhouse => {
                format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
            }
            // Tanpa N, huruf di luar code page server berubah menjadi '?'
            DbEngine::Sqlserver => format!("N'{}'", s.replace('\'', "''")),
            _ => format!("'{}'", s.replace('\'', "''")),
        }
    }

    fn qualified(&self, schema: &str, table: &str) -> String {
        match self.engine {
            DbEngine::Sqlite => self.ident(table),
            _ if schema.is_empty() => self.ident(table),
            _ => format!("{}.{}", self.ident(schema), self.ident(table)),
        }
    }

    /// `database`: None = database aktif.
    async fn list_tables(&self, database: Option<String>) -> Result<Vec<DbTable>, CoreError> {
        let sql = match self.engine {
            DbEngine::Postgres => "SELECT n.nspname, c.relname, CASE WHEN c.relkind IN ('v','m') THEN 'VIEW' ELSE 'TABLE' END, \
                 CASE WHEN c.reltuples >= 0 THEN c.reltuples::bigint END, pg_total_relation_size(c.oid) \
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE c.relkind IN ('r','v','m','p','f') AND n.nspname NOT IN ('pg_catalog','information_schema') \
                 AND n.nspname NOT LIKE 'pg_toast%' AND n.nspname NOT LIKE 'pg_temp%' ORDER BY 1, 2".to_string(),
            DbEngine::Mysql | DbEngine::Mariadb => format!(
                "SELECT table_schema, table_name, table_type, table_rows, data_length + index_length \
                 FROM information_schema.tables WHERE table_schema = {} ORDER BY table_name",
                database.as_deref().map(|d| self.lit(d)).unwrap_or_else(|| "DATABASE()".into())),
            DbEngine::Sqlserver => {
                let p = database.as_deref().map(|d| format!("{}.", self.ident(d))).unwrap_or_default();
                format!("SELECT s.name, o.name, o.type_desc, SUM(p.rows), NULL \
                     FROM {p}sys.objects o JOIN {p}sys.schemas s ON s.schema_id = o.schema_id \
                     LEFT JOIN {p}sys.partitions p ON p.object_id = o.object_id AND p.index_id IN (0, 1) \
                     WHERE o.type IN ('U','V') AND o.is_ms_shipped = 0 GROUP BY s.name, o.name, o.type_desc ORDER BY 1, 2")
            }
            DbEngine::Sqlite => "SELECT 'main', name, type, NULL, NULL FROM sqlite_master WHERE type IN ('table','view') \
                 AND name NOT LIKE 'sqlite_%' ORDER BY 2".to_string(),
            DbEngine::Clickhouse => format!(
                "SELECT database, name, engine, total_rows, total_bytes FROM system.tables WHERE database = {} ORDER BY name",
                database.as_deref().map(|d| self.lit(d)).unwrap_or_else(|| "currentDatabase()".into())),
            DbEngine::Redis => {
                // Ambil key lewat SCAN (maks 1000) tanpa memblokir server seperti KEYS *
                let mut guard = self.conn.lock().await;
                let Conn::Redis(c) = &mut *guard else { return Ok(vec![]) };
                return Ok(redis_keys(c, "*", 1000).await?.into_iter().map(|k| DbTable { schema: "key".into(), name: k, is_view: false, rows: None, size_bytes: None }).collect());
            }
            DbEngine::Mongodb => {
                if let Conn::Mongo(client, db) = &*self.conn.lock().await {
                    let db = match &database { Some(d) => client.database(d), None => db.clone() };
                    let mut names = db.list_collection_names().await.map_err(db_err)?;
                    names.sort();
                    return Ok(names.into_iter().map(|n| DbTable { schema: db.name().to_string(), name: n, is_view: false, rows: None, size_bytes: None }).collect());
                }
                return Ok(vec![]);
            }
        };
        let r = self.run_inner(sql).await?;
        Ok(r.rows
            .into_iter()
            .map(|row| {
                let get = |i: usize| row.get(i).cloned().flatten();
                let num = |i: usize| {
                    get(i)
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v.max(0.0) as u64)
                };
                DbTable {
                    schema: get(0).unwrap_or_default(),
                    name: get(1).unwrap_or_default(),
                    is_view: get(2).unwrap_or_default().to_lowercase().contains("view"),
                    rows: num(3),
                    size_bytes: num(4),
                }
            })
            .collect())
    }
}

impl DbSession {
    /// Relasi Foreign Key di `database` (MySQL/MariaDB: nama database; PostgreSQL/SQL Server: database
    /// aktif, semua schema pengguna; SQLite: berkas yang dibuka). Engine lain: daftar kosong.
    /// Port dari core Windows; kueri bantu memakai `run_inner` agar tidak dicatat per kueri di audit.
    pub async fn foreign_keys(&self, database: String) -> Result<Vec<DbRelation>, CoreError> {
        // Semua engine: tabel asal, kolom asal, tabel tujuan, kolom tujuan, nama constraint
        let sql = match self.engine {
            DbEngine::Postgres => "SELECT c.relname, a.attname, fc.relname, fa.attname, con.conname \
                FROM pg_constraint con JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY AS k(att, fatt, ord) ON true \
                JOIN pg_class c ON c.oid = con.conrelid JOIN pg_class fc ON fc.oid = con.confrelid \
                JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.att \
                JOIN pg_attribute fa ON fa.attrelid = con.confrelid AND fa.attnum = k.fatt \
                WHERE con.contype = 'f' ORDER BY c.relname, con.conname, k.ord".to_string(),
            DbEngine::Mysql | DbEngine::Mariadb => format!(
                "SELECT TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME, CONSTRAINT_NAME \
                 FROM information_schema.KEY_COLUMN_USAGE WHERE TABLE_SCHEMA = {} AND REFERENCED_TABLE_NAME IS NOT NULL \
                 ORDER BY TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION", self.lit(&database)),
            DbEngine::Sqlserver => "SELECT tp.name, cp.name, tr.name, cr.name, fk.name \
                FROM sys.foreign_keys fk \
                JOIN sys.foreign_key_columns fkc ON fk.object_id = fkc.constraint_object_id \
                JOIN sys.tables tp ON fkc.parent_object_id = tp.object_id \
                JOIN sys.columns cp ON fkc.parent_object_id = cp.object_id AND fkc.parent_column_id = cp.column_id \
                JOIN sys.tables tr ON fkc.referenced_object_id = tr.object_id \
                JOIN sys.columns cr ON fkc.referenced_object_id = cr.object_id AND fkc.referenced_column_id = cr.column_id \
                ORDER BY tp.name, fk.name, fkc.constraint_column_id".to_string(),
            // `to` kosong bila kolom tujuan tidak disebut: yang dimaksud adalah primary key tabel tujuan
            DbEngine::Sqlite => "SELECT m.name, f.\"from\", f.\"table\", \
                COALESCE(f.\"to\", (SELECT p.name FROM pragma_table_info(f.\"table\") p WHERE p.pk = f.seq + 1)), 'fk_' || m.name || '_' || f.id \
                FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f \
                WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' ORDER BY m.name, f.id, f.seq".to_string(),
            DbEngine::Redis | DbEngine::Mongodb | DbEngine::Clickhouse => return Ok(vec![]),
        };
        let r = self.run_inner(sql).await?;
        Ok(r.rows
            .into_iter()
            .filter_map(|row| {
                let mut it = row.into_iter();
                let mut next = || it.next().flatten();
                Some(DbRelation {
                    from_table: next()?,
                    from_column: next()?,
                    to_table: next()?,
                    to_column: next()?,
                    constraint_name: next().unwrap_or_default(),
                })
            })
            .collect())
    }

    /// Ambil atau susun DDL (`CREATE TABLE ...`) lengkap untuk satu tabel/view.
    pub async fn table_ddl(&self, schema: String, table: String) -> Result<String, CoreError> {
        let d = self.dump_ddl(schema, table).await?;
        Ok(if d.after.is_empty() {
            d.create
        } else {
            format!("{}\n{}", d.create, d.after)
        })
    }

    /// DDL satu tabel, dipisah untuk berkas dump: `create` sebelum data, `after` setelah semua tabel terisi.
    pub async fn dump_ddl(&self, schema: String, table: String) -> Result<DbDdl, CoreError> {
        let q = self.qualified(&schema, &table);
        match self.engine {
            DbEngine::Sqlite => {
                let t = self.lit(&table);
                let r = self.run_inner(format!("SELECT sql, type FROM sqlite_master WHERE name = {t} AND type IN ('table', 'view') AND sql IS NOT NULL")).await?;
                if let Some([Some(sql), Some(kind)]) = r.rows.first().map(Vec::as_slice) {
                    let idx = self.run_inner(format!("SELECT sql FROM sqlite_master WHERE tbl_name = {t} AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY type, name")).await?;
                    return Ok(DbDdl {
                        create: format!("{sql};"),
                        after: statements(idx),
                        data: kind == "table",
                    });
                }
            }
            DbEngine::Mysql | DbEngine::Mariadb => {
                // View: kolom pertama hasilnya bernama "View", bukan "Table"
                let r = self.run_inner(format!("SHOW CREATE TABLE {q}")).await?;
                if let Some(sql) = r.rows.first().and_then(|row| row.get(1)).cloned().flatten() {
                    return Ok(DbDdl {
                        create: format!("{sql};"),
                        after: String::new(),
                        data: r.columns[0] == "Table",
                    });
                }
            }
            DbEngine::Clickhouse => {
                let r = self.run_inner(format!("SHOW CREATE TABLE {q}")).await?;
                if let Some(sql) = r
                    .rows
                    .into_iter()
                    .next()
                    .and_then(|row| row.into_iter().next().flatten())
                {
                    return Ok(DbDdl {
                        data: !sql.contains("VIEW"),
                        create: format!("{sql};"),
                        after: String::new(),
                    });
                }
            }
            DbEngine::Postgres => {
                if let Ok(d) = self.pg_ddl(&q).await {
                    return Ok(d);
                }
            }
            DbEngine::Sqlserver => {
                let id = self.lit(&q);
                let r = self.run_inner(format!("SELECT OBJECT_DEFINITION(o.object_id) FROM sys.objects o WHERE o.object_id = OBJECT_ID({id}) AND o.type = 'V'")).await?;
                if let Some(sql) = r
                    .rows
                    .into_iter()
                    .next()
                    .and_then(|row| row.into_iter().next().flatten())
                {
                    return Ok(DbDdl {
                        create: format!("{};", sql.trim().trim_end_matches(';')),
                        after: String::new(),
                        data: false,
                    });
                }
            }
            DbEngine::Redis | DbEngine::Mongodb => {
                return Err(db_err("DDL hanya untuk database SQL"));
            }
        }
        let cols = self.columns(schema.clone(), table.clone()).await?;
        let after = if self.engine == DbEngine::Sqlserver {
            self.ms_foreign_keys(&q).await.unwrap_or_default()
        } else {
            String::new()
        };
        Ok(DbDdl {
            create: self.create_table(&q, &cols),
            after,
            data: true,
        })
    }
}

/// DDL satu tabel untuk berkas dump.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DbDdl {
    pub create: String,
    /// Pernyataan yang butuh tabel lain atau datanya sudah ada: indeks, trigger, foreign key, nilai sequence.
    pub after: String,
    /// `false` = tidak punya data sendiri (view, induk tabel berpartisi).
    pub data: bool,
}

/// Kolom pertama tiap baris sebagai pernyataan SQL.
fn statements(r: QueryResult) -> String {
    r.rows
        .into_iter()
        .filter_map(|row| row.into_iter().next().flatten())
        .map(|s| format!("{s};"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Nama sequence di `nextval('nama'::regclass)`, sudah berkutip sebagaimana mestinya.
fn nextval_sequence(default: &str) -> Option<String> {
    let rest = default.split_once("nextval('")?.1;
    Some(rest[..rest.find("'::")?].replace("''", "'"))
}

impl DbSession {
    /// Susun CREATE TABLE dari hasil `columns()` (kolom dicari berdasarkan namanya, urutannya beda per engine).
    fn create_table(&self, q: &str, cols: &QueryResult) -> String {
        let at = |name: &str| cols.columns.iter().position(|c| c == name);
        let (name, typ, null, key, def, extra, formula) = (
            at("Kolom"),
            at("Tipe"),
            at("Null"),
            at("Kunci"),
            at("Default"),
            at("Ekstra"),
            at("Rumus"),
        );
        let mut lines = vec![];
        let mut pk = vec![];
        for row in &cols.rows {
            let get = |i: Option<usize>| {
                i.and_then(|i| row.get(i))
                    .and_then(|v| v.as_deref())
                    .unwrap_or("")
            };
            let col = self.ident(get(name));
            if get(key) == "PRI" {
                pk.push(col.clone());
            }
            if get(extra) == "computed" {
                lines.push(format!("  {col} AS {}", get(formula)));
                continue;
            }
            let mut line = format!(
                "  {col} {}",
                if get(typ).is_empty() {
                    "TEXT"
                } else {
                    get(typ)
                }
            );
            if get(extra) == "identity" {
                line += " IDENTITY(1,1)";
            }
            if get(null).eq_ignore_ascii_case("NO") {
                line += " NOT NULL";
            }
            if !get(def).is_empty() {
                line += &format!(" DEFAULT {}", get(def));
            }
            lines.push(line);
        }
        if !pk.is_empty() {
            lines.push(format!("  PRIMARY KEY ({})", pk.join(", ")));
        }
        format!("CREATE TABLE {q} (\n{}\n);", lines.join(",\n"))
    }

    async fn ms_foreign_keys(&self, q: &str) -> Result<String, CoreError> {
        let r = self.run_inner(format!("SELECT fk.name, cp.name, OBJECT_SCHEMA_NAME(fk.referenced_object_id), OBJECT_NAME(fk.referenced_object_id), cr.name, \
             fk.delete_referential_action_desc, fk.update_referential_action_desc \
             FROM sys.foreign_keys fk JOIN sys.foreign_key_columns k ON k.constraint_object_id = fk.object_id \
             JOIN sys.columns cp ON cp.object_id = k.parent_object_id AND cp.column_id = k.parent_column_id \
             JOIN sys.columns cr ON cr.object_id = k.referenced_object_id AND cr.column_id = k.referenced_column_id \
             WHERE fk.parent_object_id = OBJECT_ID({}) ORDER BY fk.name, k.constraint_column_id", self.lit(q))).await?;
        let mut keys: Vec<(Vec<String>, Vec<String>, Vec<String>)> = vec![]; // (baris pertama, kolom asal, kolom tujuan)
        for row in r.rows {
            let row: Vec<String> = row.into_iter().map(Option::unwrap_or_default).collect();
            let (from, to) = (self.ident(&row[1]), self.ident(&row[4]));
            match keys.last_mut() {
                Some((head, a, b)) if head[0] == row[0] => {
                    a.push(from);
                    b.push(to);
                }
                _ => keys.push((row, vec![from], vec![to])),
            }
        }
        Ok(keys
            .into_iter()
            .map(|(h, a, b)| {
                let action = |verb: &str, a: &str| {
                    if a == "NO_ACTION" {
                        String::new()
                    } else {
                        format!(" ON {verb} {}", a.replace('_', " "))
                    }
                };
                format!(
                    "ALTER TABLE {q} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}){}{};",
                    self.ident(&h[0]),
                    a.join(", "),
                    self.qualified(&h[2], &h[3]),
                    b.join(", "),
                    action("DELETE", &h[5]),
                    action("UPDATE", &h[6])
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// DDL PostgreSQL dari katalog: tipe lengkap (array, enum), identity, constraint, indeks, partisi, dan sequence.
    async fn pg_ddl(&self, q: &str) -> Result<DbDdl, CoreError> {
        let id = format!("{}::regclass", self.lit(q));
        let rows = |r: QueryResult| {
            r.rows.into_iter().map(|row| {
                row.into_iter()
                    .map(Option::unwrap_or_default)
                    .collect::<Vec<_>>()
            })
        };
        let head = self.run_inner(format!("SELECT c.relkind, CASE WHEN c.relkind IN ('v', 'm') THEN pg_get_viewdef(c.oid, true) END, \
             CASE WHEN c.relkind = 'p' THEN pg_get_partkeydef(c.oid) END, pg_get_expr(c.relpartbound, c.oid), \
             (SELECT i.inhparent::regclass::text FROM pg_inherits i WHERE i.inhrelid = c.oid AND c.relispartition LIMIT 1) \
             FROM pg_class c WHERE c.oid = {id}")).await?;
        let Some([kind, view, part_key, bound, parent]) = rows(head)
            .next()
            .and_then(|r| <[String; 5]>::try_from(r).ok())
        else {
            return Err(db_err("tabel tidak ditemukan"));
        };
        if !view.is_empty() {
            let what = if kind == "m" {
                "MATERIALIZED VIEW"
            } else {
                "VIEW"
            };
            return Ok(DbDdl {
                create: format!(
                    "CREATE {what} {q} AS\n{};",
                    view.trim().trim_end_matches(';')
                ),
                after: String::new(),
                data: false,
            });
        }
        let (mut before, mut lines, mut after) = (vec![], vec![], vec![]);
        // Tipe enum yang dipakai kolomnya (termasuk array enum)
        let enums = self.run_inner(format!("SELECT format_type(t.oid, NULL), string_agg(quote_literal(e.enumlabel), ', ' ORDER BY e.enumsortorder) \
             FROM pg_type t JOIN pg_enum e ON e.enumtypid = t.oid WHERE t.oid IN (SELECT CASE WHEN ty.typcategory = 'A' THEN ty.typelem ELSE ty.oid END \
             FROM pg_attribute a JOIN pg_type ty ON ty.oid = a.atttypid WHERE a.attrelid = {id} AND a.attnum > 0 AND NOT a.attisdropped) GROUP BY t.oid ORDER BY 1")).await?;
        for r in rows(enums) {
            before.push(format!("DO $$ BEGIN CREATE TYPE {} AS ENUM ({}); EXCEPTION WHEN duplicate_object THEN NULL; END $$;", r[0], r[1]));
        }
        let cols = self.run_inner(format!("SELECT quote_ident(a.attname), format_type(a.atttypid, a.atttypmod), a.attnotnull, pg_get_expr(d.adbin, d.adrelid), \
             a.attidentity, a.attgenerated, CASE WHEN a.attidentity <> '' THEN pg_get_serial_sequence({}, a.attname) END \
             FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
             WHERE a.attrelid = {id} AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum", self.lit(q))).await?;
        for r in rows(cols) {
            let mut line = format!("  {} {}", r[0], r[1]);
            let default = r[3].as_str();
            match (r[4].as_str(), r[5].as_str()) {
                (_, g) if !g.is_empty() => {
                    line += &format!(
                        " GENERATED ALWAYS AS ({default}){}",
                        if g == "s" { " STORED" } else { "" }
                    )
                }
                ("a", _) => line += " GENERATED ALWAYS AS IDENTITY",
                ("d", _) => line += " GENERATED BY DEFAULT AS IDENTITY",
                _ if !default.is_empty() => line += &format!(" DEFAULT {default}"),
                _ => {}
            }
            if r[2] == "t" {
                line += " NOT NULL";
            }
            lines.push(line);
            // Nilai sequence dilanjutkan, supaya INSERT setelah pemulihan tidak bentrok
            let own = nextval_sequence(default);
            if let Some(seq) = &own {
                before.push(format!("CREATE SEQUENCE IF NOT EXISTS {seq};"));
            }
            if let Some(seq) = own.or_else(|| Some(r[6].clone()).filter(|s| !s.is_empty())) {
                if let Some(v) = self
                    .run_inner(format!("SELECT last_value, is_called FROM {seq}"))
                    .await
                    .ok()
                    .and_then(|r| rows(r).next())
                {
                    let target = if r[6].is_empty() {
                        self.lit(&seq)
                    } else {
                        format!(
                            "pg_get_serial_sequence({}, {})",
                            self.lit(q),
                            self.lit(&unquote_ident(&r[0]))
                        )
                    };
                    after.push(format!(
                        "SELECT setval({target}, {}, {});",
                        v[0],
                        v[1] == "t"
                    ));
                }
            }
        }
        let cons = self.run_inner(format!("SELECT quote_ident(conname), contype, pg_get_constraintdef(oid) FROM pg_constraint \
             WHERE conrelid = {id} AND contype IN ('p', 'u', 'c', 'x', 'f') AND (contype <> 'f' OR conparentid = 0) ORDER BY contype = 'p' DESC, conname")).await?;
        for r in rows(cons) {
            if r[1] == "f" {
                after.push(format!("ALTER TABLE {q} ADD CONSTRAINT {} {};", r[0], r[2]));
            } else {
                lines.push(format!("  CONSTRAINT {} {}", r[0], r[2]));
            }
        }
        let idx = self.run_inner(format!("SELECT pg_get_indexdef(i.indexrelid) FROM pg_index i WHERE i.indrelid = {id} \
             AND NOT EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = i.indexrelid AND c.contype IN ('p', 'u', 'x')) ORDER BY 1")).await?;
        after.extend(rows(idx).map(|r| format!("{};", r[0])));
        if !bound.is_empty() {
            after.push(format!(
                "ALTER TABLE {parent} ATTACH PARTITION {q} {bound};"
            ));
        }
        let part = if part_key.is_empty() {
            String::new()
        } else {
            format!(" PARTITION BY {part_key}")
        };
        before.push(format!(
            "CREATE TABLE {q} (\n{}\n){part};",
            lines.join(",\n")
        ));
        Ok(DbDdl {
            create: before.join("\n"),
            after: after.join("\n"),
            data: kind != "p",
        })
    }
}

fn unquote_ident(s: &str) -> String {
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map_or_else(|| s.to_string(), |s| s.replace("\"\"", "\""))
}

/// Letak `user[:password]` di URI koneksi, mis. `mongodb+srv://user:password@klaster/db`.
fn uri_userinfo(uri: &str) -> Option<std::ops::Range<usize>> {
    let start = uri.find("://")? + 3;
    let end = uri[start..].find('?').map_or(uri.len(), |i| start + i);
    Some(start..start + uri[start..end].rfind('@')?)
}

/// (URI tanpa password, password) bila `uri` memuat password. Password dikembalikan apa adanya (percent-encoded).
pub(crate) fn split_uri_password(uri: &str) -> Option<(String, String)> {
    let r = uri_userinfo(uri)?;
    let (user, password) = uri[r.clone()].split_once(':')?;
    Some((
        format!("{}{user}{}", &uri[..r.start], &uri[r.end..]),
        password.to_string(),
    ))
}

fn describe(c: &DbConnection) -> String {
    let engine = format!("{:?}", c.engine).to_lowercase();
    match c.engine {
        DbEngine::Sqlite => format!("{engine} {}", c.file_path),
        _ if c.host.starts_with("mongodb") => format!("{engine} (URI)"),
        _ => format!(
            "{engine} {}@{}:{}/{}",
            c.username, c.host, c.port, c.database
        ),
    }
}

/// CA tambahan dari pengguna, sudah dicek formatnya.
fn custom_ca(c: &DbConnection) -> Result<Option<&str>, CoreError> {
    match c
        .tls_ca_pem
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        None => Ok(None),
        Some(pem) => {
            crate::tls::parse_ca(pem).map_err(db_err)?;
            Ok(Some(pem))
        }
    }
}

/// Tulis CA ke file sementara (untuk driver yang hanya menerima path). Dihapus saat di-drop.
struct TempFile(std::path::PathBuf);

impl TempFile {
    fn write(content: &str) -> Result<Self, CoreError> {
        let p = std::env::temp_dir().join(format!("goshell-ca-{}.pem", uuid::Uuid::new_v4()));
        std::fs::write(&p, content)?;
        Ok(Self(p))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `host`/`port` = alamat yang benar-benar dihubungi (127.0.0.1 bila lewat tunnel);
/// `c.host` = nama host asli, dipakai untuk validasi nama di sertifikat TLS.
async fn connect_engine(
    c: &DbConnection,
    host: String,
    port: u16,
    tunneled: bool,
) -> Result<Conn, CoreError> {
    crate::tls::ensure_provider();
    let ca = if c.tls { custom_ca(c)? } else { None };
    match c.engine {
        DbEngine::Postgres => {
            use tokio_postgres::config::SslMode;
            let mut cfg = tokio_postgres::Config::new();
            if tunneled {
                // TLS memverifikasi nama host asli, koneksi TCP ke ujung tunnel
                cfg.host(&c.host)
                    .hostaddr(std::net::IpAddr::from([127, 0, 0, 1]));
            } else {
                cfg.host(&host);
            }
            cfg.port(port)
                .user(&c.username)
                .connect_timeout(Duration::from_secs(20));
            cfg.keepalives_idle(KEEPALIVE)
                .keepalives_interval(Duration::from_secs(10))
                .keepalives_retries(3);
            if let Some(pw) = c.password.as_deref() {
                cfg.password(pw);
            }
            cfg.dbname(if c.database.is_empty() {
                "postgres"
            } else {
                &c.database
            });
            if c.tls {
                // Wajib TLS: tidak ada fallback diam-diam ke koneksi tanpa enkripsi
                cfg.ssl_mode(SslMode::Require);
                let cfg_tls = crate::tls::client_config(c.tls_verify, ca).map_err(db_err)?;
                let tls = tokio_postgres_rustls::MakeRustlsConnect::new(cfg_tls);
                let (client, connection) = cfg.connect(tls).await.map_err(pg_err)?;
                tokio::spawn(connection);
                Ok(Conn::Pg(client))
            } else {
                cfg.ssl_mode(SslMode::Disable);
                let (client, connection) =
                    cfg.connect(tokio_postgres::NoTls).await.map_err(pg_err)?;
                tokio::spawn(connection);
                Ok(Conn::Pg(client))
            }
        }
        DbEngine::Mysql | DbEngine::Mariadb => {
            let mut opts = mysql_async::OptsBuilder::default()
                .ip_or_hostname(host)
                .tcp_port(port)
                .tcp_keepalive(Some(KEEPALIVE))
                .user(Some(c.username.clone()))
                .pass(c.password.clone())
                .db_name(if c.database.is_empty() {
                    None
                } else {
                    Some(c.database.clone())
                });
            if c.tls {
                let mut ssl =
                    mysql_async::SslOpts::default().with_danger_accept_invalid_certs(!c.tls_verify);
                if tunneled {
                    // Rantai sertifikat tetap diverifikasi; nama host tidak cocok dengan 127.0.0.1
                    ssl = ssl.with_danger_tls_hostname_override(Some(c.host.clone()));
                }
                if let Some(pem) = ca {
                    ssl = ssl.with_root_certs(vec![pem.as_bytes().to_vec().into()]);
                }
                opts = opts.ssl_opts(Some(ssl));
            }
            Ok(Conn::My(
                mysql_async::Conn::new(opts).await.map_err(db_err)?,
            ))
        }
        DbEngine::Sqlserver => {
            let mut cfg = tiberius::Config::new();
            // Nama host asli untuk validasi sertifikat; TCP ke alamat sebenarnya (tunnel/langsung)
            cfg.host(&c.host);
            cfg.port(port);
            cfg.authentication(tiberius::AuthMethod::sql_server(
                &c.username,
                c.password.as_deref().unwrap_or(""),
            ));
            if !c.database.is_empty() {
                cfg.database(&c.database);
            }
            if c.tls {
                cfg.encryption(tiberius::EncryptionLevel::Required);
                if !c.tls_verify {
                    cfg.trust_cert();
                } else if let Some(pem) = ca {
                    cfg.trust_cert_ca_bundle(pem.as_bytes().to_vec());
                }
            } else {
                // Tanpa TLS penuh: SQL Server tetap mengenkripsi paket login; sertifikat server
                // biasanya self-signed sehingga tidak divalidasi (dicatat di audit sebagai "tanpa TLS").
                cfg.encryption(tiberius::EncryptionLevel::Off);
                cfg.trust_cert();
            }
            let tcp = TcpStream::connect((host.as_str(), port)).await?;
            tcp.set_nodelay(true)?;
            Ok(Conn::Ms(
                tiberius::Client::connect(cfg, tcp.compat_write())
                    .await
                    .map_err(db_err)?,
            ))
        }
        DbEngine::Sqlite => {
            let conn = rusqlite::Connection::open(&c.file_path).map_err(db_err)?;
            Ok(Conn::Lite(Arc::new(std::sync::Mutex::new(conn))))
        }
        DbEngine::Redis => {
            if c.tls && ca.is_some() {
                return Err(db_err("CA kustom belum didukung untuk Redis"));
            }
            if c.tls && c.tls_verify && tunneled {
                return Err(db_err(
                    "verifikasi sertifikat Redis tidak bisa dilakukan lewat tunnel SSH — matikan \"Validasi sertifikat\" untuk koneksi ini (tunnel SSH tetap melindungi jalurnya)",
                ));
            }
            let auth = match (c.username.is_empty(), c.password.as_deref()) {
                (_, None) => String::new(),
                (true, Some(pw)) => format!(":{}@", enc(pw)),
                (false, Some(pw)) => format!("{}:{}@", enc(&c.username), enc(pw)),
            };
            let db = c.database.parse::<u32>().unwrap_or(0);
            let scheme = if c.tls { "rediss" } else { "redis" };
            let insecure = if c.tls && !c.tls_verify {
                "#insecure"
            } else {
                ""
            };
            let url = format!("{scheme}://{auth}{host}:{port}/{db}{insecure}");
            let client = redis::Client::open(url).map_err(db_err)?;
            // Bawaan pustakanya 1 detik untuk menyambung dan 0,5 detik per jawaban: terlalu singkat untuk VPN/tunnel
            let limits = redis::AsyncConnectionConfig::new()
                .set_connection_timeout(Some(Duration::from_secs(20)))
                .set_response_timeout(Some(Duration::from_secs(60)));
            Ok(Conn::Redis(
                client
                    .get_multiplexed_async_connection_with_config(&limits)
                    .await
                    .map_err(db_err)?,
            ))
        }
        DbEngine::Mongodb => {
            let mut _ca_file = None;
            // Host boleh berisi URI lengkap (mongodb:// atau mongodb+srv://) untuk Atlas
            let uri = if c.host.starts_with("mongodb") {
                return Err(db_err(
                    "Isi alamat MongoDB dengan hostname saja; gunakan kolom kredensial dan TLS agar pengaturan koneksi tidak dilewati",
                ));
            } else {
                let auth = match c.password.as_deref() {
                    Some(pw) if !c.username.is_empty() => {
                        format!("{}:{}@", enc(&c.username), enc(pw))
                    }
                    _ => String::new(),
                };
                let mut tls = String::new();
                if c.tls {
                    tls += "&tls=true";
                    if !c.tls_verify {
                        tls += "&tlsAllowInvalidCertificates=true";
                    } else if tunneled {
                        return Err(db_err(
                            "MongoDB TLS melalui tunnel memerlukan dukungan SNI asli; gunakan koneksi langsung dengan TLS atau tunnel ke endpoint terpercaya tanpa mengklaim verifikasi nama TLS",
                        ));
                    }
                    if let Some(pem) = ca {
                        let f = TempFile::write(pem)?;
                        tls += &format!("&tlsCAFile={}", enc(&f.0.to_string_lossy()));
                        _ca_file = Some(f);
                    }
                }
                format!("mongodb://{auth}{host}:{port}/?directConnection=true{tls}")
            };
            let client = mongodb::Client::with_uri_str(&uri).await.map_err(db_err)?;
            let db = client.database(if c.database.is_empty() {
                "admin"
            } else {
                &c.database
            });
            db.run_command(mongodb::bson::doc! { "ping": 1 })
                .await
                .map_err(db_err)?;
            Ok(Conn::Mongo(client, db))
        }
        DbEngine::Clickhouse => {
            let mut b = reqwest::Client::builder().timeout(Duration::from_secs(60));
            let base = if c.tls {
                b = b.use_preconfigured_tls(
                    crate::tls::client_config(c.tls_verify, ca).map_err(db_err)?,
                );
                if tunneled {
                    // Nama host asli diarahkan ke ujung tunnel, sehingga validasi nama tetap jalan
                    b = b.resolve(&c.host, std::net::SocketAddr::from(([127, 0, 0, 1], port)));
                    format!("https://{}:{port}/", c.host)
                } else {
                    format!("https://{host}:{port}/")
                }
            } else {
                format!("http://{host}:{port}/")
            };
            let ch = ClickHouse {
                http: b.build().map_err(db_err)?,
                base,
                user: if c.username.is_empty() {
                    "default".into()
                } else {
                    c.username.clone()
                },
                password: c.password.clone().unwrap_or_default(),
                database: if c.database.is_empty() {
                    "default".into()
                } else {
                    c.database.clone()
                },
            };
            run_ch(&ch, "SELECT 1").await?;
            Ok(Conn::Ch(ch))
        }
    }
}

/// Percent-encode untuk user/password di URL.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Kutip argumen Redis bila perlu; hasilnya dibaca kembali apa adanya oleh `split_commands`.
fn quote_arg(s: &str) -> String {
    let plain = !s.is_empty()
        && !s.starts_with('#')
        && !s
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
    if plain {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Pecah teks menjadi perintah Redis, satu per baris; tiap perintah berupa daftar argumen.
/// `"kutip"` (dengan `\n`, `\t`, `\"`, …) dan `'kutip'` didukung, dan isi kutipan boleh berisi baris baru.
fn split_commands(text: &str) -> Result<Vec<Vec<String>>, CoreError> {
    let mut out: Vec<Vec<String>> = vec![];
    let mut args: Vec<String> = vec![];
    let mut cur: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => {
                let c = match chars.next() {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some(c) => c,
                    None => '\\',
                };
                cur.get_or_insert_default().push(c);
            }
            (Some('\''), '\\') if matches!(chars.peek(), Some('\'' | '\\')) => {
                cur.get_or_insert_default().extend(chars.next())
            }
            (Some(_), c) => cur.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(ch);
                cur.get_or_insert_default();
            }
            (None, '#') if args.is_empty() && cur.is_none() => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            (None, c) if c.is_whitespace() => {
                args.extend(cur.take());
                if c == '\n' && !args.is_empty() {
                    out.push(std::mem::take(&mut args));
                }
            }
            (None, c) => cur.get_or_insert_default().push(c),
        }
    }
    if let Some(q) = quote {
        return Err(db_err(format!("tanda kutip {q} tidak ditutup")));
    }
    args.extend(cur);
    if !args.is_empty() {
        out.push(args);
    }
    Ok(out)
}

async fn redis_exec(
    c: &mut redis::aio::MultiplexedConnection,
    args: &[String],
) -> Result<redis::Value, CoreError> {
    let Some((name, rest)) = args.split_first() else {
        return Err(db_err("perintah kosong"));
    };
    let mut cmd = redis::cmd(name);
    for a in rest {
        cmd.arg(a);
    }
    cmd.query_async(c).await.map_err(db_err)
}

/// SCAN sampai habis, atau sampai `limit` key terkumpul. Tidak memblokir server seperti KEYS.
async fn redis_keys(
    c: &mut redis::aio::MultiplexedConnection,
    pattern: &str,
    limit: usize,
) -> Result<Vec<String>, CoreError> {
    let mut keys = std::collections::BTreeSet::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<Vec<u8>>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(1000)
            .query_async(c)
            .await
            .map_err(db_err)?;
        keys.extend(
            batch
                .iter()
                .map(|k| String::from_utf8_lossy(k).into_owned()),
        );
        cursor = next;
        if cursor == 0 || keys.len() >= limit {
            break;
        }
    }
    Ok(keys.into_iter().take(limit).collect())
}

/// Boleh beberapa perintah, satu per baris; hasil dari perintah terakhir.
async fn run_redis(
    c: &mut redis::aio::MultiplexedConnection,
    text: &str,
) -> Result<QueryResult, CoreError> {
    let mut last = redis::Value::Nil;
    for args in split_commands(text)? {
        last = redis_exec(c, &args).await?;
    }
    Ok(redis_table(last))
}

fn redis_table(v: redis::Value) -> QueryResult {
    let mut out = empty();
    out.columns = vec!["#".into(), "value".into()];
    match v {
        redis::Value::Array(items) | redis::Value::Set(items) => {
            out.rows = items
                .into_iter()
                .enumerate()
                .map(|(i, v)| vec![Some(i.to_string()), redis_str(v)])
                .collect();
        }
        redis::Value::Map(pairs) => {
            out.columns = vec!["field".into(), "value".into()];
            out.rows = pairs
                .into_iter()
                .map(|(k, v)| vec![redis_str(k), redis_str(v)])
                .collect();
        }
        v => out.rows = vec![vec![Some("0".into()), redis_str(v)]],
    }
    out
}

fn redis_str(v: redis::Value) -> Option<String> {
    use redis::Value as V;
    match v {
        V::Nil => None,
        V::Int(i) => Some(i.to_string()),
        V::BulkString(b) => Some(String::from_utf8_lossy(&b).into_owned()),
        V::SimpleString(s) => Some(s),
        V::Okay => Some("OK".into()),
        V::Double(d) => Some(d.to_string()),
        V::Boolean(b) => Some(b.to_string()),
        V::VerbatimString { text, .. } => Some(text),
        V::Array(items) | V::Set(items) => Some(format!(
            "[{}]",
            items
                .into_iter()
                .map(|i| redis_str(i).unwrap_or("nil".into()))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        other => Some(format!("{other:?}")),
    }
}

/// `koleksi.metode(argumen)` → bagian-bagiannya. Nama koleksi boleh berisi titik (mis. fs.files).
fn mongo_call(rest: &str) -> Option<(&str, &str, &str)> {
    let (call, args) = rest.split_once('(')?;
    let (coll, method) = call.rsplit_once('.')?;
    Some((coll, method.trim(), args.trim_end().trim_end_matches(')')))
}

async fn run_mongo(db: &mongodb::Database, input: &str) -> Result<QueryResult, CoreError> {
    use mongodb::bson::{Bson, Document, doc};
    let text = input.trim().trim_end_matches(';');
    let parse = |s: &str| -> Result<Document, CoreError> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(Document::new());
        }
        let v: serde_json::Value =
            serde_json::from_str(s).map_err(|e| db_err(format!("JSON tidak valid: {e}")))?;
        match Bson::try_from(v).map_err(db_err)? {
            Bson::Document(d) => Ok(d),
            _ => Err(db_err("harus berupa objek JSON")),
        }
    };
    let docs: Vec<Document> = if let Some(rest) = text.strip_prefix("db.") {
        // db.<koleksi>.<metode>(<argumen>)
        let (coll, method, args) =
            mongo_call(rest).ok_or_else(|| db_err("format: db.koleksi.find({...})"))?;
        let c = db.collection::<Document>(coll);
        match method {
            "find" => {
                use futures_util::TryStreamExt;
                let cur = c
                    .find(parse(args)?)
                    .limit(MAX_ROWS as i64)
                    .await
                    .map_err(db_err)?;
                cur.try_collect().await.map_err(db_err)?
            }
            "findOne" => c
                .find_one(parse(args)?)
                .await
                .map_err(db_err)?
                .into_iter()
                .collect(),
            "countDocuments" | "count" => vec![
                doc! { "count": c.count_documents(parse(args)?).await.map_err(db_err)? as i64 },
            ],
            "aggregate" => {
                use futures_util::TryStreamExt;
                let v: serde_json::Value = serde_json::from_str(args)
                    .map_err(|e| db_err(format!("JSON tidak valid: {e}")))?;
                let stages: Vec<Document> = match Bson::try_from(v).map_err(db_err)? {
                    Bson::Array(a) => a
                        .into_iter()
                        .filter_map(|b| b.as_document().cloned())
                        .collect(),
                    _ => return Err(db_err("aggregate butuh array pipeline")),
                };
                c.aggregate(stages)
                    .await
                    .map_err(db_err)?
                    .try_collect()
                    .await
                    .map_err(db_err)?
            }
            "insertOne" => {
                let r = c.insert_one(parse(args)?).await.map_err(db_err)?;
                vec![doc! { "insertedId": r.inserted_id }]
            }
            "deleteMany" if args.trim().is_empty() => {
                return Err(db_err(
                    "deleteMany butuh filter — tulis {} bila memang semua dokumen harus dihapus",
                ));
            }
            "deleteMany" => vec![
                doc! { "deleted": c.delete_many(parse(args)?).await.map_err(db_err)?.deleted_count as i64 },
            ],
            m => {
                return Err(db_err(format!(
                    "metode '{m}' belum didukung — pakai find, findOne, aggregate, countDocuments, insertOne, deleteMany, atau perintah JSON"
                )));
            }
        }
    } else if text.starts_with('{') {
        // Perintah database mentah, mis. {"listCollections": 1}
        let r = db.run_command(parse(text)?).await.map_err(db_err)?;
        match r
            .get_document("cursor")
            .ok()
            .and_then(|c| c.get_array("firstBatch").ok())
        {
            Some(batch) => batch
                .iter()
                .filter_map(|b| b.as_document().cloned())
                .collect(),
            None => vec![r],
        }
    } else {
        // Nama koleksi saja → 200 dokumen pertama
        use futures_util::TryStreamExt;
        db.collection::<Document>(text)
            .find(doc! {})
            .limit(200)
            .await
            .map_err(db_err)?
            .try_collect()
            .await
            .map_err(db_err)?
    };

    let mut out = empty();
    for d in &docs {
        for k in d.keys() {
            if !out.columns.contains(k) {
                out.columns.push(k.clone());
            }
        }
    }
    out.truncated = docs.len() >= MAX_ROWS;
    out.rows = docs
        .iter()
        .map(|d| out.columns.iter().map(|k| d.get(k).map(bson_str)).collect())
        .collect();
    Ok(out)
}

fn bson_str(b: &mongodb::bson::Bson) -> String {
    use mongodb::bson::Bson;
    match b {
        Bson::String(s) => s.clone(),
        Bson::ObjectId(o) => o.to_hex(),
        Bson::Int32(i) => i.to_string(),
        Bson::Int64(i) => i.to_string(),
        Bson::Double(d) => d.to_string(),
        Bson::Boolean(v) => v.to_string(),
        Bson::DateTime(d) => d.try_to_rfc3339_string().unwrap_or_else(|_| d.to_string()),
        Bson::Null => "null".into(),
        other => other.clone().into_relaxed_extjson().to_string(),
    }
}

async fn run_ch(c: &ClickHouse, sql: &str) -> Result<QueryResult, CoreError> {
    let resp = c
        .http
        .post(&c.base)
        .query(&[
            ("database", c.database.as_str()),
            ("default_format", "TSVWithNames"),
        ])
        .header("X-ClickHouse-User", &c.user)
        .header("X-ClickHouse-Key", &c.password)
        .body(sql.to_string())
        .send()
        .await
        .map_err(db_err)?;
    if !resp.status().is_success() {
        let body = resp.text().await.map_err(db_err)?;
        return Err(db_err(
            body.lines()
                .next()
                .unwrap_or("permintaan gagal")
                .to_string(),
        ));
    }
    // Dibaca per potongan dan berhenti setelah MAX_ROWS, supaya tabel raksasa tidak dimuat seluruhnya ke RAM
    let mut resp = resp;
    let mut out = empty();
    let mut buf: Vec<u8> = vec![];
    loop {
        let chunk = resp.chunk().await.map_err(db_err)?;
        let end = chunk.is_none();
        buf.extend(chunk.iter().flatten());
        let mut start = 0;
        while let Some(len) = buf[start..]
            .iter()
            .position(|b| *b == b'\n')
            .or((end && start < buf.len()).then_some(buf.len() - start))
        {
            let line = String::from_utf8_lossy(&buf[start..start + len]);
            // Kegagalan di tengah jalan: server sudah telanjur menjawab 200, pesannya muncul di antara baris data
            if line.starts_with("Code: ") && line.contains("DB::Exception:") {
                return Err(db_err(line));
            }
            if out.columns.is_empty() {
                out.columns = line.split('\t').map(tsv_unescape).collect();
            } else if out.rows.len() >= MAX_ROWS {
                out.truncated = true;
                return Ok(out);
            } else {
                out.rows.push(
                    line.split('\t')
                        .map(|v| {
                            if v == "\\N" {
                                None
                            } else {
                                Some(tsv_unescape(v))
                            }
                        })
                        .collect(),
                );
            }
            start = (start + len + 1).min(buf.len());
        }
        buf.drain(..start);
        if end {
            return Ok(out);
        }
    }
}

/// Balikan escape TabSeparated ClickHouse, karakter demi karakter (`C:\\temp` bukan tab).
fn tsv_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('b') => out.push('\u{8}'),
                Some('f') => out.push('\u{c}'),
                Some('0') => out.push('\0'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

fn empty() -> QueryResult {
    QueryResult {
        columns: vec![],
        rows: vec![],
        affected: None,
        elapsed_ms: 0,
        truncated: false,
    }
}

/// Pesan server PostgreSQL lengkap dengan rincian dan petunjuknya (mis. nilai kunci yang bentrok).
fn pg_err(e: tokio_postgres::Error) -> CoreError {
    let Some(d) = e.as_db_error() else {
        // "error connecting to server" saja tidak berguna: sertakan penyebabnya (mis. connection refused)
        return db_err(
            std::error::Error::source(&e).map_or_else(|| e.to_string(), |s| format!("{e}: {s}")),
        );
    };
    let mut msg = format!("{}: {}", d.severity(), d.message());
    if let Some(x) = d.detail() {
        msg += &format!(" — {x}");
    }
    if let Some(x) = d.hint() {
        msg += &format!(" (petunjuk: {x})");
    }
    CoreError::Db { msg }
}

/// Ubah tiap sel menjadi literal SQL; NULL menjadi `NULL`.
fn map_cells(mut r: QueryResult, f: impl Fn(&str) -> String) -> QueryResult {
    for cell in r.rows.iter_mut().flatten() {
        *cell = Some(cell.as_deref().map_or_else(|| "NULL".into(), &f));
    }
    r
}

/// Literal PostgreSQL. BYTEA sudah berbentuk teks `\x…`, jadi cukup dikutip.
fn quoted(r: QueryResult) -> QueryResult {
    map_cells(r, |s| format!("'{}'", s.replace('\'', "''")))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Baris dibaca satu per satu: maksimal MAX_ROWS disimpan, sisanya langsung dibuang supaya RAM tidak membengkak.
async fn run_pg(c: &tokio_postgres::Client, sql: &str) -> Result<QueryResult, CoreError> {
    use futures_util::TryStreamExt;
    use tokio_postgres::SimpleQueryMessage as M;
    let mut msgs = std::pin::pin!(c.simple_query_raw(sql).await.map_err(pg_err)?);
    let mut out = empty();
    let mut current = empty();
    while let Some(m) = msgs.try_next().await.map_err(pg_err)? {
        match m {
            M::RowDescription(cols) => {
                current = empty();
                current.columns = cols.iter().map(|c| c.name().to_string()).collect();
            }
            M::Row(row) => {
                if current.columns.is_empty() {
                    current.columns = row.columns().iter().map(|c| c.name().to_string()).collect();
                }
                if current.rows.len() < MAX_ROWS {
                    current.rows.push(
                        (0..row.len())
                            .map(|i| row.get(i).map(str::to_string))
                            .collect(),
                    );
                } else {
                    current.truncated = true;
                }
            }
            M::CommandComplete(n) => {
                if current.columns.is_empty() {
                    if out.columns.is_empty() {
                        out.affected = Some(n);
                    }
                } else {
                    out = std::mem::replace(&mut current, empty());
                }
            }
            _ => {}
        }
    }
    if !current.columns.is_empty() {
        out = current;
    }
    Ok(out)
}

/// Kolom berisi byte mentah (BLOB, BINARY, BIT, GEOMETRY), bukan teks.
fn my_binary(c: &mysql_async::Column) -> bool {
    use mysql_async::consts::ColumnType as T;
    const BINARY_CHARSET: u16 = 63;
    c.character_set() == BINARY_CHARSET
        && matches!(
            c.column_type(),
            T::MYSQL_TYPE_TINY_BLOB
                | T::MYSQL_TYPE_MEDIUM_BLOB
                | T::MYSQL_TYPE_LONG_BLOB
                | T::MYSQL_TYPE_BLOB
                | T::MYSQL_TYPE_VAR_STRING
                | T::MYSQL_TYPE_VARCHAR
                | T::MYSQL_TYPE_STRING
                | T::MYSQL_TYPE_BIT
                | T::MYSQL_TYPE_GEOMETRY
        )
}

fn my_literal(v: mysql_async::Value, binary: bool) -> String {
    match v {
        mysql_async::Value::NULL => "NULL".into(),
        mysql_async::Value::Bytes(b) => match std::str::from_utf8(&b) {
            _ if b.is_empty() => "''".into(),
            Ok(s) if !binary => format!(
                "'{}'",
                s.replace('\\', "\\\\")
                    .replace('\0', "\\0")
                    .replace('\'', "''")
            ),
            _ => format!("0x{}", hex(&b)),
        },
        v => format!("'{}'", my_value(v).unwrap_or_default()),
    }
}

async fn run_my(c: &mut mysql_async::Conn, sql: &str, lit: bool) -> Result<QueryResult, CoreError> {
    use mysql_async::prelude::*;
    let mut result = c.query_iter(sql).await.map_err(db_err)?;
    let mut out = empty();
    loop {
        let cols: Vec<String> = result
            .columns_ref()
            .iter()
            .map(|c| c.name_str().into_owned())
            .collect();
        let binary: Vec<bool> = result.columns_ref().iter().map(my_binary).collect();
        let affected = result.affected_rows();
        // Baris dibaca satu per satu: maksimal MAX_ROWS disimpan, sisanya tetap dibaca (agar protokol
        // koneksi tetap sinkron) tetapi langsung dibuang supaya RAM tidak membengkak.
        let mut rows: Vec<Vec<Option<String>>> = Vec::new();
        let mut truncated = false;
        while let Some(row) = result.next().await.map_err(db_err)? {
            if rows.len() < MAX_ROWS {
                rows.push(
                    row.unwrap()
                        .into_iter()
                        .zip(&binary)
                        .map(|(v, b)| {
                            if lit {
                                Some(my_literal(v, *b))
                            } else {
                                my_value(v)
                            }
                        })
                        .collect(),
                );
            } else {
                truncated = true;
            }
        }
        if !cols.is_empty() {
            out = empty();
            out.columns = cols;
            out.truncated = truncated;
            out.rows = rows;
        } else if out.columns.is_empty() {
            out.affected = Some(affected);
        }
        if result.is_empty() {
            break;
        }
    }
    Ok(out)
}

fn my_value(v: mysql_async::Value) -> Option<String> {
    use mysql_async::Value as V;
    match v {
        V::NULL => None,
        V::Bytes(b) => Some(String::from_utf8_lossy(&b).into_owned()),
        V::Int(i) => Some(i.to_string()),
        V::UInt(u) => Some(u.to_string()),
        V::Float(f) => Some(f.to_string()),
        V::Double(d) => Some(d.to_string()),
        V::Date(y, mo, d, h, mi, s, us) => Some(if us > 0 {
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{us:06}")
        } else {
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
        }),
        V::Time(neg, d, h, mi, s, _) => Some(format!(
            "{}{:02}:{mi:02}:{s:02}",
            if neg { "-" } else { "" },
            d * 24 + h as u32
        )),
    }
}

/// Hasil yang ditampilkan: hasil berisi baris yang terakhir; bila semuanya kosong, judul kolom yang terakhir.
async fn run_ms(
    c: &mut tiberius::Client<Compat<TcpStream>>,
    sql: &str,
    lit: bool,
) -> Result<QueryResult, CoreError> {
    use futures_util::TryStreamExt;
    let mut stream = c.simple_query(sql).await.map_err(db_err)?;
    let mut out = empty();
    let mut current = empty();
    while let Some(item) = stream.try_next().await.map_err(db_err)? {
        match item {
            tiberius::QueryItem::Metadata(m) => {
                if out.rows.is_empty() || !current.rows.is_empty() {
                    out = current;
                }
                current = empty();
                current.columns = m.columns().iter().map(|c| c.name().to_string()).collect();
            }
            tiberius::QueryItem::Row(row) if current.rows.len() < MAX_ROWS => {
                current.rows.push(
                    row.into_iter()
                        .map(|v| {
                            if lit {
                                Some(ms_literal(v))
                            } else {
                                ms_value(v)
                            }
                        })
                        .collect(),
                );
            }
            tiberius::QueryItem::Row(_) => current.truncated = true,
        }
    }
    Ok(if out.rows.is_empty() || !current.rows.is_empty() {
        current
    } else {
        out
    })
}

async fn ms_drop(c: &mut tiberius::Client<Compat<TcpStream>>, sql: &str) -> Result<(), CoreError> {
    run_ms(c, sql, false).await.map(|_| ())
}

/// Angka di sel pertama hasil terakhir.
async fn ms_number(
    c: &mut tiberius::Client<Compat<TcpStream>>,
    sql: &str,
) -> Result<u64, CoreError> {
    let r = run_ms(c, sql, false).await?;
    Ok(r.rows
        .last()
        .and_then(|r| r.first()?.as_deref()?.parse().ok())
        .unwrap_or(0))
}

/// Tanggal kalender dari jumlah hari sejak 0001-01-01.
fn civil_date(days: i64) -> String {
    // Algoritme Howard Hinnant; 0001-01-01 = hari ke-306 sejak 0000-03-01
    let z = days + 306;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// Jam dari hitungan `10^-scale` detik sejak tengah malam.
fn clock(increments: u64, scale: u8) -> String {
    let unit = 10u64.pow(scale.into());
    let (s, frac) = (increments / unit, increments % unit);
    let base = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    if scale == 0 {
        base
    } else {
        format!("{base}.{frac:0width$}", width = scale as usize)
    }
}

/// Hari dari 0001-01-01 sampai 1900-01-01, titik nol DATETIME dan SMALLDATETIME.
const DAYS_1900: i64 = 693_595;

/// Literal SQL Server: angka dan biner apa adanya, sisanya `N'…'` (tanpa N, huruf di luar code page server rusak).
fn ms_literal(v: tiberius::ColumnData<'static>) -> String {
    use tiberius::ColumnData as D;
    let raw = matches!(
        v,
        D::U8(_)
            | D::I16(_)
            | D::I32(_)
            | D::I64(_)
            | D::F32(_)
            | D::F64(_)
            | D::Bit(_)
            | D::Binary(_)
            | D::Numeric(_)
    );
    // Tanpa eksponen, angka seperti 1e40 terbaca sebagai numeric yang melebihi 38 digit dan ditolak
    match v {
        D::F32(Some(x)) => return format!("{x:e}"),
        D::F64(Some(x)) => return format!("{x:e}"),
        _ => {}
    }
    match ms_value(v) {
        None => "NULL".into(),
        Some(s) if raw => s,
        Some(s) => format!("N'{}'", s.replace('\'', "''")),
    }
}

fn ms_value(v: tiberius::ColumnData<'static>) -> Option<String> {
    use tiberius::ColumnData as D;
    match v {
        D::U8(x) => x.map(|v| v.to_string()),
        D::I16(x) => x.map(|v| v.to_string()),
        D::I32(x) => x.map(|v| v.to_string()),
        D::I64(x) => x.map(|v| v.to_string()),
        D::F32(x) => x.map(|v| v.to_string()),
        D::F64(x) => x.map(|v| v.to_string()),
        D::Bit(x) => x.map(|v| if v { "1".into() } else { "0".into() }),
        D::String(x) => x.map(|v| v.into_owned()),
        D::Guid(x) => x.map(|v| v.to_string()),
        D::Binary(x) => x.map(|b| {
            format!(
                "0x{}",
                b.iter().map(|x| format!("{x:02X}")).collect::<String>()
            )
        }),
        D::Numeric(x) => x.map(|v| v.to_string()),
        D::Xml(x) => x.map(|v| v.to_string()),
        D::Date(x) => x.map(|v| civil_date(v.days().into())),
        D::Time(x) => x.map(|v| clock(v.increments(), v.scale())),
        D::DateTime(x) => x.map(|v| {
            // 1/300 detik, dibulatkan ke milidetik seperti SQL Server menampilkannya
            let ms = (u64::from(v.seconds_fragments()) * 10 + 1) / 3;
            format!(
                "{} {}",
                civil_date(DAYS_1900 + i64::from(v.days())),
                clock(ms, 3)
            )
        }),
        D::SmallDateTime(x) => x.map(|v| {
            format!(
                "{} {}",
                civil_date(DAYS_1900 + i64::from(v.days())),
                clock(u64::from(v.seconds_fragments()) * 60, 0)
            )
        }),
        D::DateTime2(x) => x.map(ms_datetime2),
        D::DateTimeOffset(x) => x.map(|v| {
            // Disimpan sebagai UTC; ditampilkan sebagai waktu setempat + selisihnya
            let (utc, offset) = (v.datetime2(), i64::from(v.offset()));
            let unit = 10i64.pow(utc.time().scale().into());
            let day = 86_400 * unit;
            let t = i64::from(utc.date().days()) * day
                + utc.time().increments() as i64
                + offset * 60 * unit;
            let local = clock(t.rem_euclid(day) as u64, utc.time().scale());
            format!(
                "{} {local} {}{:02}:{:02}",
                civil_date(t.div_euclid(day)),
                if offset < 0 { '-' } else { '+' },
                offset.abs() / 60,
                offset.abs() % 60
            )
        }),
    }
}

fn ms_datetime2(v: tiberius::time::DateTime2) -> String {
    format!(
        "{} {}",
        civil_date(v.date().days().into()),
        clock(v.time().increments(), v.time().scale())
    )
}

fn lite_literal(v: rusqlite::types::ValueRef) -> String {
    use rusqlite::types::ValueRef as V;
    match v {
        V::Null => "NULL".into(),
        V::Integer(i) => i.to_string(),
        V::Real(f) if f.is_nan() => "NULL".into(),
        V::Real(f) if f.is_infinite() => {
            if f > 0.0 {
                "9e999".into()
            } else {
                "-9e999".into()
            }
        }
        V::Real(f) => format!("{f:?}"),
        V::Blob(b) => format!("X'{}'", hex(b)),
        V::Text(t) => match std::str::from_utf8(t) {
            Ok(s) if !s.contains('\0') => format!("'{}'", s.replace('\'', "''")),
            _ => format!("CAST(X'{}' AS TEXT)", hex(t)),
        },
    }
}

/// Boleh beberapa pernyataan; hasil dari pernyataan terakhir yang mengembalikan kolom.
fn run_lite(c: &rusqlite::Connection, sql: &str, lit: bool) -> Result<QueryResult, CoreError> {
    use rusqlite::fallible_iterator::FallibleIterator;
    use rusqlite::types::ValueRef;
    let mut out = empty();
    let mut batch = rusqlite::Batch::new(c, sql);
    while let Some(mut stmt) = batch.next().map_err(db_err)? {
        let n = stmt.column_count();
        if n == 0 {
            let changed = stmt.execute([]).map_err(db_err)?;
            if out.columns.is_empty() {
                out.affected = Some(changed as u64);
            }
            continue;
        }
        out = empty();
        out.columns = stmt.column_names().map(|s| s.to_string()).collect();
        let mut rows = stmt.query([]).map_err(db_err)?;
        while let Some(row) = rows.next().map_err(db_err)? {
            if out.rows.len() >= MAX_ROWS {
                out.truncated = true;
                break;
            }
            let vals = (0..n)
                .map(|i| match row.get_ref(i) {
                    Ok(v) if lit => Some(lite_literal(v)),
                    Ok(ValueRef::Null) | Err(_) => None,
                    Ok(ValueRef::Integer(v)) => Some(v.to_string()),
                    Ok(ValueRef::Real(v)) => Some(v.to_string()),
                    Ok(ValueRef::Text(t)) => Some(String::from_utf8_lossy(t).into_owned()),
                    Ok(ValueRef::Blob(b)) => Some(format!("<blob {} byte>", b.len())),
                })
                .collect();
            out.rows.push(vals);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sqlite_conn(path: &std::path::Path) -> DbConnection {
        DbConnection {
            id: String::new(),
            label: String::new(),
            engine: DbEngine::Sqlite,
            host: String::new(),
            port: 0,
            username: String::new(),
            password: None,
            database: String::new(),
            file_path: path.to_string_lossy().into(),
            tls: false,
            tls_verify: true,
            tls_ca_pem: None,
            ssh_host_id: None,
            color: "#000000".into(),
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sqlite_cancel_running_query() {
        let dir = std::env::temp_dir().join(format!("goshell-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = DbSession::connect(sqlite_conn(&dir.join("c.sqlite")), None)
            .await
            .unwrap();
        assert!(s.can_cancel());

        // Kueri rekursif yang sangat lama (miliaran langkah) di task lain
        let s2 = s.clone();
        let job = tokio::spawn(async move {
            s2.run("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 5000000000) SELECT count(*) FROM c".into())
                .await
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!job.is_finished(), "kueri seharusnya masih berjalan");
        assert!(s.cancel().await.unwrap());
        let r = tokio::time::timeout(Duration::from_secs(10), job)
            .await
            .expect("kueri tidak berhenti")
            .unwrap();
        match r {
            Err(CoreError::Db { msg }) => assert_eq!(msg, "Kueri dibatalkan"),
            other => panic!("hasil tak terduga: {other:?}"),
        }

        // Koneksi tetap bisa dipakai sesudahnya
        let ok = s.run("SELECT 1".into()).await.unwrap();
        assert_eq!(ok.rows, vec![vec![Some("1".to_string())]]);
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn perintah_redis() {
        let pecah = |s: &str| {
            split_commands(s).map(|v| v.into_iter().map(|a| a.join("|")).collect::<Vec<_>>())
        };
        assert_eq!(
            pecah("GET a\n\n  # komentar 'tanpa' tutup\r\nSET b \"x y\"\r\n").unwrap(),
            ["GET|a", "SET|b|x y"]
        );
        assert_eq!(
            pecah("SET a \"baris 1\nbaris 2\"\nGET a").unwrap(),
            ["SET|a|baris 1\nbaris 2", "GET|a"]
        );
        assert_eq!(
            pecah(r#"SET k "a\n\t\\\"z" 'it\'s \n' x#y"#).unwrap(),
            ["SET|k|a\n\t\\\"z|it's \\n|x#y"]
        );
        assert_eq!(pecah("SET k ''").unwrap(), ["SET|k|"]);
        assert!(pecah("SET k it's").is_err());
        // Yang ditulis quote_arg selalu terbaca kembali persis
        for v in [
            "", "a", "a b", "it's", "\"", "\\", "\\n", "a\nb", "a\r\n\tb", "#x", "é",
        ] {
            assert_eq!(
                split_commands(&format!("SET {} x", quote_arg(v))).unwrap(),
                [["SET", v, "x"]],
                "{v:?}"
            );
        }
    }

    #[test]
    fn nilai_dari_server_lain() {
        // ClickHouse: escape dibaca berurutan
        assert_eq!(tsv_unescape(r"C:\\temp\\new\tx\\"), "C:\\temp\\new\tx\\");
        // SQL Server: tanggal, jam, dan literal
        assert_eq!(
            [0, DAYS_1900, 739_609, 730_178].map(civil_date),
            ["0001-01-01", "1900-01-01", "2025-12-25", "2000-02-29"]
        );
        assert_eq!(
            (clock(863_999_999_999, 7), clock(45_296, 0)),
            ("23:59:59.9999999".into(), "12:34:56".into())
        );
        use tiberius::{ColumnData as D, time as t};
        assert_eq!(
            ms_value(D::DateTime(Some(t::DateTime::new(
                46_014,
                300 * 3600 + 299
            ))))
            .unwrap(),
            "2025-12-25 01:00:00.997"
        );
        assert_eq!(
            ms_value(D::SmallDateTime(Some(t::SmallDateTime::new(46_014, 61)))).unwrap(),
            "2025-12-25 01:01:00"
        );
        let utc = t::DateTime2::new(t::Date::new(739_608), t::Time::new(20 * 3600 * 1000, 3));
        assert_eq!(
            ms_value(D::DateTime2(Some(utc))).unwrap(),
            "2025-12-24 20:00:00.000"
        );
        assert_eq!(
            ms_value(D::DateTimeOffset(Some(t::DateTimeOffset::new(utc, 480)))).unwrap(),
            "2025-12-25 04:00:00.000 +08:00"
        );
        assert_eq!(
            ms_value(D::DateTimeOffset(Some(t::DateTimeOffset::new(utc, -1230)))).unwrap(),
            "2025-12-23 23:30:00.000 -20:30"
        );
        assert_eq!(ms_literal(D::String(Some("it's é".into()))), "N'it''s é'");
        assert_eq!(ms_literal(D::Binary(Some(vec![0, 255].into()))), "0x00FF");
        assert_eq!(
            (
                ms_literal(D::I32(Some(-5))),
                ms_literal(D::Bit(Some(true))),
                ms_literal(D::String(None))
            ),
            ("-5".into(), "1".into(), "NULL".into())
        );
        // MySQL: teks, biner, dan byte yang bukan UTF-8
        use mysql_async::Value as V;
        let my = |b: &[u8], biner| my_literal(V::Bytes(b.to_vec()), biner);
        assert_eq!(
            (
                my(b"a\\'\0", false),
                my(b"A", true),
                my(&[255], false),
                my(b"", true)
            ),
            (
                r"'a\\''\0'".into(),
                "0x41".into(),
                "0xFF".into(),
                "''".into()
            )
        );
        // MongoDB: nama koleksi bertitik, titik di dalam argumen
        assert_eq!(
            mongo_call(r#"fs.files.find({"a.b": "(x)"})"#).unwrap(),
            ("fs.files", "find", r#"{"a.b": "(x)"}"#)
        );
        assert!(mongo_call("users").is_none());
        // PostgreSQL: nama sequence di nilai bawaan kolom
        assert_eq!(
            nextval_sequence("nextval('gudang.\"It''s\"'::regclass)").unwrap(),
            "gudang.\"It's\""
        );
        assert_eq!(nextval_sequence("'nextval'::text"), None);
    }

    #[test]
    fn password_di_uri_database() {
        let p = |u: &str| split_uri_password(u).map(|(u, p)| format!("{u} | {p}"));
        assert_eq!(
            p("mongodb+srv://app:p%40ss@x.net/db?w=1").unwrap(),
            "mongodb+srv://app@x.net/db?w=1 | p%40ss"
        );
        assert_eq!(
            p("mongodb://a:b@h1:27017,h2:27017/?replicaSet=rs").unwrap(),
            "mongodb://a@h1:27017,h2:27017/?replicaSet=rs | b"
        );
        assert_eq!(p("mongodb://app@x.net/db"), None);
        assert_eq!(
            p("mongodb://x.net:27017/db?a=b@c:d"),
            None,
            "'@' di parameter bukan nama pengguna"
        );
        assert_eq!(p("10.0.0.5"), None);
    }
}
