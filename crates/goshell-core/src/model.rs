use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    Password,
    Key,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// Satu server SSH. `updated_at` + `deleted` dipakai untuk merge saat sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub id: String,
    pub hostname: String,
    pub label: String,
    #[serde(default)]
    pub group: Option<String>,
    pub tags: Vec<String>,
    pub color: String,
    pub port: u16,
    pub username: String,
    pub auth: AuthMethod,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub agent_forwarding: bool,
    #[serde(default)]
    pub x11_forwarding: bool,
    #[serde(default)]
    pub startup_snippet: Option<String>,
    #[serde(default)]
    pub jump_host_id: Option<String>,
    #[serde(default)]
    pub proxy: Option<HostProxy>,
    #[serde(default)]
    pub env: Vec<EnvVar>,
    #[serde(default = "default_charset")]
    pub charset: String,
    #[serde(default)]
    pub terminal_theme: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub strip_secrets: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    Socks5,
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostProxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_charset() -> String {
    "UTF-8".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SshKey {
    pub id: String,
    pub label: String,
    pub key_type: String,
    pub public_key: String,
    pub private_key: String,
    pub passphrase: Option<String>,
    pub fingerprint: String,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub strip_secrets: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub strip_secrets: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForwardKind {
    Local,
    Remote,
    Dynamic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortForward {
    pub id: String,
    pub label: String,
    pub host_id: String,
    pub kind: ForwardKind,
    pub bind_address: String,
    pub bind_port: u16,
    pub dest_host: String,
    pub dest_port: u16,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub strip_secrets: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionLog {
    pub id: String,
    pub host_id: String,
    pub host_label: String,
    pub address: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub exit_code: Option<i32>,
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbEngine {
    Postgres,
    Mysql,
    Mariadb,
    Sqlserver,
    Sqlite,
    Redis,
    Mongodb,
    Clickhouse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DbConnection {
    pub id: String,
    pub label: String,
    pub engine: DbEngine,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub database: String,
    pub file_path: String,
    pub tls: bool,
    #[serde(default = "default_true")]
    pub tls_verify: bool,
    #[serde(default)]
    pub tls_ca_pem: Option<String>,
    pub ssh_host_id: Option<String>,
    pub color: String,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub strip_secrets: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Isi vault yang dienkripsi (lihat [`VAULT_SCHEMA`]; format sama dengan GoShell Windows & Android).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VaultData {
    #[serde(default)]
    pub hosts: Vec<Host>,
    #[serde(default)]
    pub keys: Vec<SshKey>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub forwards: Vec<PortForward>,
    #[serde(default)]
    pub logs: Vec<SessionLog>,
    #[serde(default)]
    pub databases: Vec<DbConnection>,
    #[serde(default)]
    pub account_email: Option<String>,
    #[serde(default)]
    pub audit_key: Option<String>,
    #[serde(default)]
    pub known_hosts: Vec<KnownHost>,
    #[serde(default)]
    pub team_identity: Option<crate::team::TeamIdentity>,
    #[serde(default)]
    pub teams: Vec<crate::team::TeamMembership>,
    #[serde(default)]
    pub api_store_json: Option<String>,
    #[serde(default)]
    pub api_store_updated_at: i64,
    #[serde(default)]
    pub db_meta_json: Option<String>,
    #[serde(default)]
    pub db_meta_updated_at: i64,
    /// Catatan pribadi per host (schema 5). Tidak pernah masuk paket Team. Tidak ditulis selama kosong, sehingga
    /// vault yang belum memakai catatan bentuknya tetap sama seperti schema 4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_notes: Vec<HostNote>,
    /// Tingkat skema data. Versi app yang mengenal skema lebih rendah menolak membuka/menggabungkan
    /// vault ini agar tidak membuang data yang tidak dikenalnya. 0/kosong = skema 0.1.
    /// Field baru di struct ini atau di record tersinkron: ikuti aturan di [`VAULT_SCHEMA`].
    #[serde(default)]
    pub schema: u32,
}

/// Satu catatan pribadi pengguna untuk sebuah host. Sengaja koleksi terpisah, bukan field di [`Host`]: record host
/// team ditimpa oleh paket Ketua dan dibagikan ke anggota, sedangkan catatan harus tetap milik pengguna sendiri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostNote {
    /// Kosongkan saat membuat catatan baru; core yang mengisi.
    pub id: String,
    pub host_id: String,
    pub text: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Skema data tertinggi yang dipahami (boleh **dibaca**) core ini. Riwayat: 2 = `known_hosts`, 3 = fitur `Team`,
/// 4 = field yang ditambahkan tanpa kenaikan schema (`db_meta_*`, `TeamMembership::pending_removals`/
/// `missing_share_syncs`/`api_shared_at`, `TeamBundle::remove_requests` — docs/UJI-KOMPAT-VAULT.md §4),
/// 5 = `host_notes` (catatan per host).
///
/// # Status schema 5: fase A (2026-12-24)
///
/// Core ini menerima dan mempertahankan `host_notes`. Titik tulisnya (`save_host_note`) memang menulis
/// [`SCHEMA_HOST_NOTES`], tetapi aplikasi **tidak boleh** menampilkan cara menulis catatan sebelum fase A dirilis di
/// Windows, Android, Linux & macOS dan semua perangkat pengguna diperbarui; bila tidak, perangkat lama terkunci.
///
/// # Status schema 4: fase B aktif (core Linux sejak 2026-12-11; fase A: Windows 1.2.0/0.9.0, Android 1e8beb4, Linux 0.8.4)
///
/// Core ini menerima vault `schema` 4 dan **menulis** 4 hanya di titik tulis field yang dibuang core schema 3 saat
/// menyimpan ulang: [`SCHEMA_DB_META`] (`set_db_meta` di vault.rs) dan [`SCHEMA_TEAM_SYNC`] (`mark_team_sync` di team.rs:
/// `api_shared_at` pada bundle/`team_set_api_shared`, `pending_removals` pada `team_remove_member` oleh Admin,
/// `missing_share_syncs` saat share team hilang). `remove_requests` ada di `TeamBundle` (bukan vault) dan diturunkan
/// dari `pending_removals`. Titik tulis lain tetap di tingkat fiturnya: [`SCHEMA_KNOWN_HOSTS`] dan [`SCHEMA_TEAM`] (3).
/// Core schema 3 (Android ≤ 1.1.2, Windows ≤ 0.8.x, Linux ≤ 0.8.3) menolak vault seperti itu (`VaultTooNew`) alih-alih
/// membuang field-nya. Penjaga regresi: tes `fase_b_*` di vault.rs & team.rs dan
/// `fase_b_hanya_set_db_meta_menulis_schema_4` di tests/compat_vault.rs.
///
/// # Aturan schema (berlaku di core Windows, Android & Linux — docs/SARAN-PRIORITAS-RANCANGAN.md §3.1)
///
/// Serde membuang field yang tidak dikenalnya, jadi versi lama yang membuka lalu **menyimpan ulang** vault akan
/// menghapus data baru tanpa peringatan (contoh nyata: Android 1.1.1 membuang `db_meta_*` dan field Team baru —
/// docs/UJI-KOMPAT-VAULT.md T1). Satu-satunya pengaman adalah `VaultData::schema`: core menolak (`VaultTooNew`)
/// vault yang `schema`-nya lebih tinggi dari konstanta ini, tanpa mengubah vault lokal.
///
/// 1. **Field baru** di `VaultData` atau di record yang tersinkron (host, key, snippet, forward, log, DB, known host,
///    team/bundle) wajib `#[serde(default)]` dan wajib ditambahkan ke fixture
///    `tests/fixtures/vault_kompat/sumber/a.json` (tes `fixture_mencakup_semua_field_vault` gagal bila lupa;
///    struct Team dijaga manual).
/// 2. Bila versi lama yang membuang field itu akan **merusak data** (bukan sekadar tampilan), naikkan konstanta ini
///    **dan** naikkan `schema` di data pada **titik tulis** field itu: `d.schema = d.schema.max(N)` di fungsi yang
///    pertama kali mengisi field tersebut (contoh: `push_known_host` di vault.rs, `ensure_identity` di team.rs).
///    Konstanta saja tidak melindungi apa pun — `schema` di data hanya naik di titik tulis atau lewat merge (maksimum).
/// 3. Naikkan dalam **dua fase** agar pengguna tidak terkunci mendadak: fase A — konstanta dinaikkan di ketiga core
///    (vault baru bisa dibaca) dan dirilis lebih dulu; fase B — titik tulis mulai menulis `N`. Titik tulis **tidak
///    pernah** memakai `max(VAULT_SCHEMA)` (dulu begitu, sehingga ikut menulis `N` terlalu dini saat fase A); pakai
///    konstanta tingkat fiturnya sendiri seperti [`SCHEMA_KNOWN_HOSTS`] / [`SCHEMA_TEAM`].
/// 4. Jangan memakai `deny_unknown_fields`, jangan mengganti arti/tipe field lama (tambahkan field baru), dan
///    jangan mengubah aturan merge tanpa memperbarui fixture & uji lintas core.
/// 5. Sebelum rilis yang menyentuh `model.rs`, `vault.rs`, `team.rs` atau `sync.rs`: `cargo test --test compat_vault`
///    dan `scripts\uji-kompat-vault.ps1` (lintas core). Catat kenaikan schema di docs/STATUS.md ketiga platform.
pub const VAULT_SCHEMA: u32 = 5;

/// Tingkat schema yang ditulis saat known host ditambahkan (`push_known_host`).
///
/// `known_hosts` diperkenalkan pada schema 2 (commit 1df5653), tetapi sejak v0.2.2 (045dac4) titik tulisnya memakai
/// `max(VAULT_SCHEMA)` sehingga ketiga core menulis **3**. Nilai 3 dipertahankan: perilaku tulis tidak berubah, seragam
/// lintas core, dan core schema 2 (pra-Team) tetap menolak vault ini alih-alih membuang field yang ditambahkan setelah
/// schema 2 tanpa kenaikan schema (mis. `api_store_json`).
pub const SCHEMA_KNOWN_HOSTS: u32 = 3;

/// Tingkat schema yang ditulis saat data Team pertama kali dibuat (`ensure_identity` di team.rs).
pub const SCHEMA_TEAM: u32 = 3;

// Titik tulis tidak boleh menulis schema yang tidak bisa dibaca core ini sendiri.
/// Fase B schema 4: tingkat schema yang ditulis saat metadata database (`db_meta_*`) diisi (`set_db_meta`).
pub const SCHEMA_DB_META: u32 = 4;
/// Fase B schema 4: tingkat schema yang ditulis saat field Team sinkron dua arah diisi — `api_shared_at`
/// (koleksi API bersama), `pending_removals` (Admin mengeluarkan anggota), `missing_share_syncs` (share team hilang).
pub const SCHEMA_TEAM_SYNC: u32 = 4;
/// Tingkat schema yang ditulis saat catatan host disimpan (`save_host_note` di vault.rs). Core yang hanya kenal
/// schema 4 membuang `host_notes` saat menyimpan ulang vault.
pub const SCHEMA_HOST_NOTES: u32 = 5;
const _: () = assert!(
    SCHEMA_KNOWN_HOSTS <= VAULT_SCHEMA
        && SCHEMA_TEAM <= VAULT_SCHEMA
        && SCHEMA_DB_META <= VAULT_SCHEMA
        && SCHEMA_TEAM_SYNC <= VAULT_SCHEMA
        && SCHEMA_HOST_NOTES <= VAULT_SCHEMA
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHost {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub key_line: String,
    pub algorithm: String,
    pub fingerprint: String,
    pub added_at: i64,
    pub device: String,
    pub updated_at: i64,
    pub deleted: bool,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Waktu untuk perubahan berikutnya pada record yang terakhir diubah pada `prev`: selalu lebih baru dari `prev`, walau jam
/// perangkat ini tertinggal dari perangkat yang menulisnya. Kalau tidak, perubahan itu kalah saat sinkron lalu hilang.
pub fn next_ts(prev: i64) -> i64 {
    now_ms().max(prev.saturating_add(1))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub local_changed: bool,
    pub remote_outdated: bool,
}

pub trait Record: Clone {
    fn id(&self) -> &str;
    fn ts(&self) -> i64;
    fn set_ts(&mut self, ts: i64);
    fn set_id(&mut self, id: String);
    fn touch(&mut self, deleted: bool);
}

macro_rules! impl_record {
    ($($t:ty),*) => {$(
        impl Record for $t {
            fn id(&self) -> &str { &self.id }
            fn ts(&self) -> i64 { self.updated_at }
            fn set_ts(&mut self, ts: i64) { self.updated_at = ts; }
            fn set_id(&mut self, id: String) { self.id = id; }
            fn touch(&mut self, deleted: bool) {
                self.updated_at = next_ts(self.updated_at);
                self.deleted = deleted;
            }
        }
    )*};
}

impl_record!(
    Host,
    SshKey,
    Snippet,
    PortForward,
    SessionLog,
    DbConnection,
    KnownHost,
    HostNote
);
