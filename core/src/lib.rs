//! goshell-core — inti bersama GoShell untuk macOS (Swift) dan Windows (C#).
//!
//! Diekspor lewat UniFFI. Modul:
//! - [`model`]  : struktur data (Host, AuthMethod, ...)
//! - [`vault`]  : penyimpanan terenkripsi (Argon2id + XChaCha20-Poly1305)
//! - [`crypto`] : primitif enkripsi & format file
//! - [`audit`]  : audit log terenkripsi & berantai
//! - [`validate`]: validasi host/nama file (cegah injeksi argumen & path traversal)
//!
//! Rancangan lengkap: docs/RANCANGAN.md

mod audit;
mod crypto;
mod db;
mod error;
mod forward;
mod keys;
mod model;
mod proxy;
mod release;
mod server_info;
mod sftp;
mod shell;
mod shot;
mod ssh;
mod sync;
mod team;
mod tools;
mod tls;
mod validate;
mod vault;

pub use audit::{AuditEntry, AuditReport};
pub use error::CoreError;
pub use forward::Forwarder;
pub use tools::{TcpProbe, TlsCertInfo, net_dns_lookup, net_tcp_probe, net_tls_inspect};
pub use db::{DbFilter, DbSession, DbTable, QueryResult};
pub use model::{AuthMethod, DbConnection, DbEngine, EnvVar, ForwardKind, Host, HostProxy, KnownHost, PortForward, ProxyKind, SessionLog, Snippet, SshKey, SyncOutcome};
pub use keys::session_key_pem;
pub use proxy::proxy_stdio;
pub use release::verify_release_signature;
pub use server_info::{DiskInfo, ServerInfo, ServerMonitor, ServerSample, ServerUpdateInfo, check_server_updates};
pub use shell::{ShellListener, ShellOptions, ShellSession};
pub use shot::{ShotData, ShotMeta};
pub use sftp::{RemoteEntry, SftpClient, TransferProgress};
pub use sync::{CloudProvider, cloud_fetch_vault, NextcloudAccount, NextcloudLoginStart, NextcloudProfile, SyncReport, nextcloud_login_poll, nextcloud_login_start, nextcloud_normalize_server, nextcloud_revoke, nextcloud_user_profile};
pub use team::{TeamApiBundle, TeamAssetUpdate, TeamInviteResult, TeamMemberInfo, TeamMemberStatus, TeamProposalItem, TeamRecordKind, TeamReviewDecision, TeamRole, TeamSummary, TeamSyncReport};
pub use ssh::{JumpTarget, SshTarget, key_fingerprint, known_hosts_trust};
pub use validate::validate_host;
pub use vault::{Vault, vault_exists};

uniffi::setup_scaffolding!();

/// Versi core, ditampilkan di Settings / About.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
