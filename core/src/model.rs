use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    Password,
    Key,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// Satu server SSH. `updated_at` + `deleted` dipakai untuk merge saat sync.
///
/// Semua field opsional memakai `#[serde(default)]` agar file vault lama tetap terbaca
/// ketika field baru ditambahkan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct Host {
    /// Kosongkan saat membuat host baru; core yang mengisi.
    pub id: String,

    // Address & General
    pub hostname: String,
    pub label: String,
    #[serde(default)]
    pub group: Option<String>,
    pub tags: Vec<String>,
    /// Warna kartu, hex `#RRGGBB`.
    pub color: String,

    // SSH & Credentials
    pub port: u16,
    pub username: String,
    pub auth: AuthMethod,
    /// Disimpan di dalam vault terenkripsi.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,

    // Lanjutan
    #[serde(default)]
    pub agent_forwarding: bool,
    /// Teruskan X11 (`ssh -Y`) ke X server lokal (VcXsrv/X410/Xming).
    #[serde(default)]
    pub x11_forwarding: bool,
    #[serde(default)]
    pub startup_snippet: Option<String>,
    /// Host lain yang dipakai sebagai jump host (ProxyJump).
    #[serde(default)]
    pub jump_host_id: Option<String>,
    /// Konek lewat proxy SOCKS5 / HTTP (mis. jaringan kantor).
    #[serde(default)]
    pub proxy: Option<HostProxy>,
    #[serde(default)]
    pub env: Vec<EnvVar>,
    #[serde(default = "default_charset")]
    pub charset: String,
    #[serde(default)]
    pub terminal_theme: Option<String>,
    /// Ikon kartu host. `None` = ikuti pengaturan global. Nilai: `"default"`, `"os"` (otomatis sesuai OS),
    /// `"glyph:<kode>"` (ikon bawaan), atau `"image:<data URL PNG/JPEG base64>"` (gambar kecil, ikut tersinkron).
    #[serde(default)]
    pub icon: Option<String>,
    /// OS server yang terdeteksi saat connect (mis. "Ubuntu 24.04.1 LTS"); dipakai untuk tag & ikon otomatis.
    #[serde(default)]
    pub os: Option<String>,

    /// ID team pemilik record ini (`None` = milik pribadi).
    #[serde(default)]
    pub team_id: Option<String>,
    /// Jika `Some(team_id)`, record pribadi member ini diusulkan ke team tersebut.
    #[serde(default)]
    pub proposed_team_id: Option<String>,
    /// Login member pengusul awal (diisi saat master mengintegrasikan).
    #[serde(default)]
    pub origin: Option<String>,
    /// Bila `true` pada record team, rahasia (password/key) tidak ikut dibagikan ke member.
    #[serde(default)]
    pub strip_secrets: bool,

    /// Epoch milidetik.
    pub updated_at: i64,
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    Socks5,
    Http,
}

/// Proxy yang dipakai untuk mencapai server SSH. Password ikut terenkripsi di vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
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

/// SSH key di Keychain. Private key & passphrase hanya ada di dalam vault terenkripsi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct SshKey {
    pub id: String,
    pub label: String,
    /// mis. `ssh-ed25519`, `ssh-rsa`, `ecdsa-sha2-nistp256`
    pub key_type: String,
    pub public_key: String,
    pub private_key: String,
    pub passphrase: Option<String>,
    /// `SHA256:...`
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

/// Perintah tersimpan yang bisa dijalankan ke satu atau banyak host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum ForwardKind {
    /// `-L` : port lokal → tujuan lewat server
    Local,
    /// `-R` : port di server → tujuan di sisi lokal
    Remote,
    /// `-D` : proxy SOCKS lokal
    Dynamic,
}

/// Aturan port forwarding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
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

/// Riwayat satu sesi SSH.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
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

/// Koneksi database tersimpan. Password ada di dalam vault terenkripsi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct DbConnection {
    pub id: String,
    pub label: String,
    pub engine: DbEngine,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    /// Nama database awal (kosong = default server).
    pub database: String,
    /// Path file untuk SQLite.
    pub file_path: String,
    /// Pakai TLS/SSL. `false` = koneksi biasa (tidak ada percobaan TLS diam-diam).
    pub tls: bool,
    /// Validasi sertifikat server (rantai CA + nama host). Default `true`;
    /// `false` hanya untuk server dengan sertifikat self-signed yang disetujui pengguna.
    #[serde(default = "default_true")]
    pub tls_verify: bool,
    /// CA tambahan (PEM) untuk server dengan CA internal organisasi.
    #[serde(default)]
    pub tls_ca_pem: Option<String>,
    /// Host SSH untuk tunnel (None = koneksi langsung).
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

/// Isi vault yang dienkripsi.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    /// Kunci audit log (hex 32 byte), dibuat saat audit pertama kali diaktifkan.
    /// Ada di dalam vault sehingga tetap sama walau master password diganti.
    #[serde(default)]
    pub audit_key: Option<String>,
    /// Kunci host tepercaya, ikut tersinkron antarperangkat (docs/RANCANGAN-ANDROID.md §4.3).
    #[serde(default)]
    pub known_hosts: Vec<KnownHost>,
    /// Identitas kriptografi akun (Ed25519 + X25519) untuk fitur Team.
    #[serde(default)]
    pub team_identity: Option<crate::team::TeamIdentity>,
    /// Daftar keanggotaan team (sebagai master atau member).
    #[serde(default)]
    pub teams: Vec<crate::team::TeamMembership>,
    /// Koleksi & environment API Client (ala Postman), tersimpan terenkripsi di vault & ikut sync.
    #[serde(default)]
    pub api_store_json: Option<String>,
    #[serde(default)]
    pub api_store_updated_at: i64,
    /// Metadata diagram database (tata letak, warna/grup tabel, keterangan tabel/kolom) per koneksi, JSON.
    #[serde(default)]
    pub db_meta_json: Option<String>,
    #[serde(default)]
    pub db_meta_updated_at: i64,
    /// Tingkat skema data. Versi app yang mengenal skema lebih rendah menolak membuka/menggabungkan
    /// vault ini agar tidak membuang data yang tidak dikenalnya. 0/kosong = skema 0.1.
    /// Field baru di struct ini atau di record tersinkron: ikuti aturan di [`VAULT_SCHEMA`].
    #[serde(default)]
    pub schema: u32,
}

/// Skema data tertinggi yang dipahami (boleh **dibaca**) core ini. Riwayat: 2 = `known_hosts`, 3 = fitur `Team`,
/// 4 = field yang ditambahkan tanpa kenaikan schema (`db_meta_*`, `TeamMembership::pending_removals`/
/// `missing_share_syncs`/`api_shared_at`, `TeamBundle::remove_requests` — docs/UJI-KOMPAT-VAULT.md §4).
///
/// # Status schema 4: fase B aktif (sesudah core Windows 1.2.0)
///
/// Fase A (core Windows 1.2.0 / Store 0.9.0, Linux 0.8.4, Android sesudah 1.1.2): ketiga core **menerima** vault
/// `schema` 4 tetapi belum pernah menulisnya. Fase B: titik tulis field schema 4 kini menaikkan `schema` ke 4 —
/// [`SCHEMA_DB_META`] (`set_db_meta` di vault.rs) dan [`SCHEMA_TEAM_SYNC`] (penulisan `pending_removals`,
/// `missing_share_syncs` dan `api_shared_at` di team.rs). `TeamBundle::remove_requests` hanya ada di paket Team
/// (`member.goshell`), tidak disimpan di vault, jadi tidak punya titik tulis schema. Titik tulis fitur lama tetap
/// menulis tingkatnya sendiri ([`SCHEMA_KNOWN_HOSTS`], [`SCHEMA_TEAM`] = 3), sehingga perangkat dengan core yang
/// hanya kenal schema 3 (Android ≤ 1.1.2, Linux ≤ 0.8.3, Windows ≤ 0.8.7) baru terkunci (`VaultTooNew`) bila fitur
/// baru benar-benar dipakai — dan terkunci, bukan diam-diam membuang datanya. Penjaga regresi: tes `fase_b_*` di
/// vault.rs & team.rs, `fase_b_hanya_set_db_meta_menulis_schema_4` di tests/compat_vault.rs. Syarat mulai fase B
/// (docs/SARAN-PRIORITAS-RANCANGAN.md §3.1) terpenuhi 2026-12-11: rilis fase A ada di ketiga platform dan semua
/// perangkat pengguna sudah memakainya.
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
pub const VAULT_SCHEMA: u32 = 4;

/// Tingkat schema yang ditulis saat known host ditambahkan (`push_known_host`).
///
/// `known_hosts` diperkenalkan pada schema 2 (commit 1df5653), tetapi sejak v0.2.2 (045dac4) titik tulisnya memakai
/// `max(VAULT_SCHEMA)` sehingga ketiga core menulis **3**. Nilai 3 dipertahankan: perilaku tulis tidak berubah, seragam
/// lintas core, dan core schema 2 (pra-Team) tetap menolak vault ini alih-alih membuang field yang ditambahkan setelah
/// schema 2 tanpa kenaikan schema (mis. `api_store_json`).
pub const SCHEMA_KNOWN_HOSTS: u32 = 3;

/// Tingkat schema yang ditulis saat data Team pertama kali dibuat (`ensure_identity` di team.rs).
pub const SCHEMA_TEAM: u32 = 3;

/// Tingkat schema yang ditulis saat metadata diagram database disimpan (`set_db_meta` di vault.rs). Core yang hanya
/// kenal schema 3 membuang `db_meta_*` saat menyimpan ulang vault (docs/UJI-KOMPAT-VAULT.md T1). Fase B schema 4.
pub const SCHEMA_DB_META: u32 = 4;

/// Tingkat schema yang ditulis saat field Team schema 4 diisi: `TeamMembership::pending_removals` (Admin
/// mengeluarkan anggota), `missing_share_syncs` (share team hilang) dan `api_shared_at` (koleksi API bersama).
/// Fase B schema 4.
pub const SCHEMA_TEAM_SYNC: u32 = 4;

// Titik tulis tidak boleh menulis schema yang tidak bisa dibaca core ini sendiri.
const _: () = assert!(
    SCHEMA_KNOWN_HOSTS <= VAULT_SCHEMA
        && SCHEMA_TEAM <= VAULT_SCHEMA
        && SCHEMA_DB_META <= VAULT_SCHEMA
        && SCHEMA_TEAM_SYNC <= VAULT_SCHEMA
);

/// Satu kunci host tepercaya (setara satu baris known_hosts OpenSSH).
///
/// `id` diturunkan dari host, port, dan kunci, sehingga perangkat yang mempercayai kunci yang sama
/// menghasilkan record yang sama (tergabung saat sync). Dua kunci berbeda untuk host:port yang sama
/// = konflik, dan koneksi ditolak sampai pengguna menghapus salah satunya.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct KnownHost {
    pub id: String,
    pub host: String,
    pub port: u16,
    /// `<algoritma> <base64>`
    pub key_line: String,
    pub algorithm: String,
    /// `SHA256:...`
    pub fingerprint: String,
    /// Epoch ms saat pertama kali dipercaya.
    pub added_at: i64,
    /// Perangkat yang mempercayai kunci ini.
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

/// Hasil penggabungan vault lokal dengan salinan di Google Drive.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncOutcome {
    /// Ada data baru dari Drive yang masuk ke vault lokal.
    pub local_changed: bool,
    /// Salinan di Drive tertinggal dan perlu di-upload ulang.
    pub remote_outdated: bool,
}

/// Record yang bisa disinkronkan (punya id, waktu ubah, dan tombstone).
pub trait Record: Clone {
    fn id(&self) -> &str;
    fn ts(&self) -> i64;
    fn set_id(&mut self, id: String);
    fn touch(&mut self, deleted: bool);
}

macro_rules! impl_record {
    ($($t:ty),*) => {$(
        impl Record for $t {
            fn id(&self) -> &str { &self.id }
            fn ts(&self) -> i64 { self.updated_at }
            fn set_id(&mut self, id: String) { self.id = id; }
            fn touch(&mut self, deleted: bool) { self.updated_at = now_ms(); self.deleted = deleted; }
        }
    )*};
}
impl_record!(Host, SshKey, Snippet, PortForward, SessionLog, DbConnection, KnownHost);
