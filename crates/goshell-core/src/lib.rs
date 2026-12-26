//! GoShell Linux shared Rust core (`VAULT_SCHEMA = 5`: catatan host fase A, dibaca & dipertahankan). Lihat NOTICE.md.
pub mod ai;
mod api_store;
mod audit;
mod crypto;
mod db;
mod error;
mod forwarding_client;
mod keys;
mod model;
mod proxy;
mod recording;
mod release;
mod server_info;
mod sftp;
mod shell;
mod shot;
pub mod ssh;
mod sync;
mod team;
#[cfg(test)]
mod team_uji;
mod telnet;
mod tls;
mod validate;
mod vault;

pub use audit::{AuditEntry, AuditReport};
pub use db::{DbBatchResult, DbDdl, DbFilter, DbRelation, DbSession, DbTable, QueryResult};
pub use error::CoreError;
pub use forwarding_client::{ForwardingOptions, X11Config, x11_unix_socket};
pub use keys::{KeyInstallResult, install_public_key, session_key_pem};
pub use model::{
    AuthMethod, DbConnection, DbEngine, EnvVar, ForwardKind, Host, HostNote, HostProxy, KnownHost,
    PortForward, ProxyKind, SessionLog, Snippet, SshKey, SyncOutcome, VAULT_SCHEMA, now_ms,
};
pub use proxy::proxy_stdio;
pub use recording::{RecordingFrame, RecordingMeta, RecordingReader, RecordingWriter};
pub use release::{release_public_key_fingerprint, verify_release_signature};
pub use server_info::{
    DiskInfo, ServerInfo, ServerMonitor, ServerSample, ServerUpdateInfo, check_server_updates,
};
pub use sftp::{DownloadReport, RemoteEntry, ResumePlan, SftpClient, TransferProgress};
pub use shell::{ShellEvent, ShellListener, ShellOptions, ShellSession};
pub use shot::{
    SHOT_EXTENSION, ShotData, ShotMeta, shot_expired, shot_export_name, shot_id_valid, shot_list,
    shot_new_path, shot_path,
};
pub use ssh::{
    AuthPrompt, AuthRequest, InteractiveAuth, JumpTarget, SshTarget, key_fingerprint,
    known_hosts_trust,
};
pub use sync::{
    CloudProvider, NextcloudAccount, NextcloudLoginStart, NextcloudUserProfile, SyncReport,
    cloud_fetch_vault, cloud_fetch_vaults, cloud_prune_history, nextcloud_login_poll,
    nextcloud_login_start, nextcloud_normalize_server, nextcloud_revoke, nextcloud_user_profile,
};
pub use team::{
    TeamApiBundle, TeamAssetChanges, TeamAssetUpdate, TeamChangeItem, TeamChangeKind,
    TeamInviteResult, TeamMemberInfo, TeamMemberStatus, TeamProposalItem, TeamRecordKind,
    TeamReviewDecision, TeamRole, TeamSummary, TeamSyncReport, TeamSyncResult,
};
pub use telnet::TelnetSession;
pub use validate::{check_hostname, validate_host};
pub use vault::{Vault, vault_exists};

pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
