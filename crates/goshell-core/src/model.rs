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

/// Isi vault yang dienkripsi (`VAULT_SCHEMA = 3`, kompatibel penuh dengan GoShell Windows & Android).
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
    #[serde(default)]
    pub schema: u32,
}

pub const VAULT_SCHEMA: u32 = 3;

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub local_changed: bool,
    pub remote_outdated: bool,
}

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
            fn touch(&mut self, deleted: bool) {
                self.updated_at = now_ms();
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
    KnownHost
);
