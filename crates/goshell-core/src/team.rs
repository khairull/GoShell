//! Fitur Team GoShell (docs/RANCANGAN.md §9b):
//!
//! - **Master**: akun pembuat team. Memegang kunci team (XChaCha20-Poly1305, ber-epoch) dan kunci identitas Ed25519.
//!   Mengunggah `data.goshell` (terenkripsi kunci team + ditandatangani Ed25519) ke folder team yang dibagikan
//!   baca-saja (Nextcloud OCS Share API) ke setiap member.
//! - **Member**: bergabung lewat kode undangan (di luar aplikasi, Argon2id + AEAD). Menerima data team
//!   (Host, SshKey, Snippet, PortForward, DbConnection) **kecuali `known_hosts`/fingerprint server** — tiap member
//!   tetap memverifikasi fingerprint server sendiri.
//! - **Opsi tanpa rahasia (`strip_secrets`)**: master dapat menandai item team tertentu agar password/private key
//!   tidak ikut dibagikan; member mengisi kredensialnya sendiri secara lokal (dipertahankan saat sync team).
//! - **Usulan member**: member memilih per item pribadi apakah diusulkan ke team (`proposed_team_id`). Diunggah ke
//!   folder outbox member (`member.goshell`, terenkripsi kunci team + ditandatangani member) yang dibagikan baca-saja
//!   ke master. Master memilih per item: **Integrasikan** ke data team atau **Biarkan milik member** (tetap terlihat
//!   baca-saja di daftar Data Member).
//! - **Rotasi kunci**: saat member dikeluarkan, share dicabut dan kunci team dirotasi (epoch+1) untuk member tersisa.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use curve25519_dalek::constants::X25519_BASEPOINT;
use curve25519_dalek::montgomery::MontgomeryPoint;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::CoreError;
use crate::audit;
use crate::crypto::{self, DEFAULT_KDF, Header};
use crate::db::split_uri_password;
use crate::model::{
    DbConnection, Host, PortForward, Record, Snippet, SshKey, VaultData, next_ts, now_ms,
};
use crate::sync::{NextcloudAccount, enc, nc_req};
use crate::validate;
use crate::vault::Vault;

type HmacSha256 = Hmac<Sha256>;

const TEAM_ENVELOPE_VER: u32 = 1;
const INVITE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn team_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Cloud {
        msg: format!("Team: {e}"),
    }
}

/// Alasan sebuah galat tanpa awalannya, untuk disisipkan di tengah kalimat.
fn reason(e: &CoreError) -> String {
    match e {
        CoreError::Cloud { msg } => msg.strip_prefix("Team: ").unwrap_or(msg).to_string(),
        CoreError::Invalid { msg } => msg.clone(),
        _ => e.to_string(),
    }
}

/// Galat yang pasti terulang pada permintaan berikutnya: putaran sinkron berhenti dan aplikasi harus tahu sebabnya.
fn stops_round(e: &CoreError) -> bool {
    matches!(
        e,
        CoreError::CloudAuth { .. } | CoreError::RateLimited { .. } | CoreError::Cancelled
    )
}

/// Delapan karakter pertama id team, dipakai di nama folder.
fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

/// Nama folder outbox anggota (`GoShell/team-out/<nama>`), dibagikan baca-saja ke Ketua.
fn outbox_name(team_id: &str, login: &str) -> String {
    format!("goshell-out-{}-{}", short_id(team_id), member_hash(login))
}

// ---------------------------------------------------------------- Model & State

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamRole {
    Master,
    Admin,
    Member,
}

impl TeamRole {
    pub fn can_manage(self) -> bool {
        matches!(self, TeamRole::Master | TeamRole::Admin)
    }
}

fn default_member_role() -> TeamRole {
    TeamRole::Member
}

fn format_user_display(login: &str, display_name: &str, email: &str) -> String {
    let dn = display_name.trim();
    let em = email.trim();
    // Pada akun SSO Nextcloud, display-name kadang otomatis diisi sama dengan loginName (mis. SSO-gorontalo-51)
    if !dn.is_empty() && !dn.eq_ignore_ascii_case(login) {
        dn.to_string()
    } else if !em.is_empty() {
        em.to_string()
    } else if !dn.is_empty() {
        dn.to_string()
    } else {
        login.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamMemberStatus {
    Pending,
    Active,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamReviewDecision {
    Pending,
    Integrated,
    KeepMember,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamRecordKind {
    Host,
    SshKey,
    Snippet,
    PortForward,
    Database,
}

/// Identitas kriptografi akun (disimpan di vault pribadi, ikut tersinkron antar perangkat sendiri).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamIdentity {
    /// Seed Ed25519 32 byte (hex).
    pub ed25519_sk: String,
    /// Skalar X25519 32 byte (hex).
    pub x25519_sk: String,
    #[serde(default)]
    pub created_at: i64,
}

impl TeamIdentity {
    pub fn generate() -> Self {
        let ed: [u8; 32] = crypto::random();
        let x: [u8; 32] = crypto::random();
        Self {
            ed25519_sk: crypto::hex(&ed),
            x25519_sk: crypto::hex(&x),
            created_at: now_ms(),
        }
    }

    fn signing_key(&self) -> Result<SigningKey, CoreError> {
        let b = decode_32(&self.ed25519_sk, "ed25519_sk")?;
        Ok(SigningKey::from_bytes(&b))
    }

    pub fn ed25519_pk_hex(&self) -> Result<String, CoreError> {
        Ok(crypto::hex(self.signing_key()?.verifying_key().as_bytes()))
    }

    fn x25519_sk_bytes(&self) -> Result<Zeroizing<[u8; 32]>, CoreError> {
        Ok(Zeroizing::new(decode_32(&self.x25519_sk, "x25519_sk")?))
    }

    pub fn x25519_pk_hex(&self) -> Result<String, CoreError> {
        let sk = self.x25519_sk_bytes()?;
        let pk = X25519_BASEPOINT.mul_clamped(*sk);
        Ok(crypto::hex(pk.as_bytes()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamEpochKey {
    pub epoch: u32,
    pub key_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamMemberRecord {
    pub login: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default = "default_member_role")]
    pub role: TeamRole,
    pub status: TeamMemberStatus,
    #[serde(default)]
    pub ed25519_pk: String,
    #[serde(default)]
    pub x25519_pk: String,
    /// ID share OCS Nextcloud (folder team master → member).
    #[serde(default)]
    pub share_id: Option<String>,
    /// Kunci pemeriksaan sementara (hex 32 B, diturunkan dari kode undangan) untuk memverifikasi `join.json`;
    /// dihapus setelah member berstatus Active.
    #[serde(default)]
    pub invite_key_check: Option<String>,
    #[serde(default)]
    pub invited_at: i64,
    #[serde(default)]
    pub joined_at: Option<i64>,
}

/// Ringkasan anggota di dalam `data.goshell` agar Admin & anggota mengetahui daftar anggota (fullname/email & role).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamDirectoryEntry {
    pub login: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default = "default_member_role")]
    pub role: TeamRole,
    pub status: TeamMemberStatus,
    #[serde(default)]
    pub ed25519_pk: String,
    #[serde(default)]
    pub x25519_pk: String,
    #[serde(default)]
    pub invited_at: i64,
    #[serde(default)]
    pub joined_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamReviewRecord {
    pub record_id: String,
    pub member_login: String,
    pub kind: TeamRecordKind,
    pub record_updated_at: i64,
    pub decision: TeamReviewDecision,
    pub decided_at: i64,
}

/// Snapshot terbaru usulan satu member (disimpan di vault master agar bisa dilihat baca-saja kapan saja).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberProposalSnapshot {
    pub member_login: String,
    pub synced_at: i64,
    pub bundle: TeamBundle,
}

/// Keanggotaan satu team, disimpan di `VaultData.teams`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamMembership {
    pub id: String,
    pub name: String,
    pub role: TeamRole,
    pub provider: String,
    pub server: String,
    pub master_login: String,
    #[serde(default)]
    pub master_display: String,
    pub master_ed25519_pk: String,
    pub master_x25519_pk: String,
    pub epoch: u32,
    pub team_key: String,
    #[serde(default)]
    pub prev_team_keys: Vec<TeamEpochKey>,
    /// Nama folder team di penyimpanan master (`GoShell/teams/<folder_name>`).
    pub folder_name: String,
    /// ID share OCS milik member saat membagikan folder outbox ke master.
    #[serde(default)]
    pub outbox_share_id: Option<String>,
    /// User ID Nextcloud member versi master (`shareWith`), dipakai untuk mencocokkan nama berkas kunci/undangan
    /// bila `loginName` SSO berbeda dari user ID Nextcloud.
    #[serde(default)]
    pub member_login_id: Option<String>,
    /// Hash SHA-256 terakhir dari bundle yang diunggah (`data.goshell` / `member.goshell`) — cegah PUT berulang bila tidak berubah.
    #[serde(default)]
    pub last_pushed_hash: Option<String>,
    /// Koleksi API Client (JSON) yang dibagikan oleh ketua ke team ini.
    #[serde(default)]
    pub api_shared_json: Option<String>,
    #[serde(default)]
    pub members: Vec<TeamMemberRecord>,
    #[serde(default)]
    pub reviews: Vec<TeamReviewRecord>,
    #[serde(default)]
    pub member_snapshots: Vec<MemberProposalSnapshot>,
    /// (Admin) login anggota yang sudah dikeluarkan Admin dan menunggu dieksekusi Ketua Tim.
    #[serde(default)]
    pub pending_removals: Vec<String>,
    /// (Anggota/Admin) berapa kali berturut-turut share folder team terhitung hilang; lihat [`REVOKE_AFTER_MISSING`].
    #[serde(default)]
    pub missing_share_syncs: u32,
    /// Waktu (ms) koleksi API bersama terakhir diubah — cegah paket Admin yang lama menimpa koleksi terbaru.
    #[serde(default)]
    pub api_shared_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Share folder team harus terhitung hilang sekian kali berturut-turut sebelum data team di perangkat ini dibersihkan,
/// supaya gangguan sesaat di Nextcloud tidak menghapus apa pun.
const REVOKE_AFTER_MISSING: u32 = 3;

/// Kunci lama yang disimpan Ketua setelah rotasi, untuk membaca usulan yang masih disegel dengannya.
const MAX_PREV_KEYS: usize = 3;

/// Jeda minimal antarhitungan. Tanpa ini, sinkron beruntun (setiap perubahan lokal memicu sinkron) menghabiskan hitungan
/// dalam hitungan detik dan gangguan sesaat menghapus data team.
pub(crate) const MISSING_SHARE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(600);

impl Record for TeamMembership {
    fn id(&self) -> &str {
        &self.id
    }
    fn ts(&self) -> i64 {
        self.updated_at
    }
    fn set_ts(&mut self, ts: i64) {
        self.updated_at = ts;
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn touch(&mut self, deleted: bool) {
        self.updated_at = next_ts(self.updated_at);
        self.deleted = deleted;
    }
}

/// Kunci team yang masih dipegang perangkat ini. Satu epoch bisa punya dua kunci bila dua perangkat Ketua merotasinya
/// sebelum vault pribadinya bertemu.
fn team_keys(t: &TeamMembership) -> Vec<(u32, String)> {
    let mut v: Vec<(u32, String)> = t
        .prev_team_keys
        .iter()
        .map(|k| (k.epoch, k.key_hex.clone()))
        .collect();
    v.push((t.epoch, t.team_key.clone()));
    v
}

/// Paket data yang dienkripsi di `data.goshell` (master → member) dan `member.goshell` (member → master).
/// Sengaja TIDAK berisi `known_hosts`, `logs`, maupun `audit_key`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamBundle {
    pub team_id: String,
    pub team_name: String,
    pub epoch: u32,
    pub updated_at: i64,
    #[serde(default)]
    pub hosts: Vec<Host>,
    #[serde(default)]
    pub keys: Vec<SshKey>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub forwards: Vec<PortForward>,
    #[serde(default)]
    pub databases: Vec<DbConnection>,
    /// Koleksi API Client yang dibagikan ketua ke team (opsional).
    #[serde(default)]
    pub api_shared_json: Option<String>,
    /// Nama tampilan (fullname/email) Ketua Tim.
    #[serde(default)]
    pub master_display: String,
    /// Daftar login anggota yang ditetapkan sebagai Admin oleh Ketua Tim.
    #[serde(default)]
    pub admin_logins: Vec<String>,
    /// Direktori anggota (fullname/email, role, status) agar Admin & anggota melihat daftar terbaru.
    #[serde(default)]
    pub member_directory: Vec<TeamDirectoryEntry>,
    /// True bila bundle ini adalah pembaruan aset team yang diusulkan oleh Admin (bukan usulan anggota biasa).
    #[serde(default)]
    pub is_admin_update: bool,
    /// Pembaruan Admin: login anggota biasa yang diminta Admin untuk dikeluarkan. Ketua Tim yang mengeksekusi
    /// (cabut share, hapus berkas kunci, rotasi kunci) karena hanya Ketua yang memegang folder & kunci tanda tangan.
    #[serde(default)]
    pub remove_requests: Vec<String>,
    /// Item yang pernah menjadi data team lalu dikeluarkan pembuat paket ini (kini miliknya pribadi); penerima
    /// menghapusnya. Item lain yang absen berarti belum dikenal pembuat paket, jadi tidak boleh dihapus. `None` = paket
    /// dari versi lama, atau usulan anggota biasa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released: Option<Vec<ReleasedItem>>,
    /// Waktu (ms) koleksi API bersama terakhir diubah menurut pembuat paket; 0 = belum pernah, atau versi lama.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub api_shared_at: i64,
}

/// Item yang dikeluarkan dari team pada waktu `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasedItem {
    pub id: String,
    pub at: i64,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// Koleksi API Client yang diterima dari sebuah team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamApiBundle {
    pub team_id: String,
    pub team_name: String,
    pub is_master: bool,
    pub json: String,
}

// ---------------------------------------------------------------- Tipe ekspor UniFFI

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSummary {
    pub id: String,
    pub name: String,
    pub role: TeamRole,
    pub provider: String,
    pub server: String,
    pub master_login: String,
    pub master_display: String,
    pub epoch: u32,
    pub member_count: u32,
    pub pending_proposals: u32,
    pub kept_member_items: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamMemberInfo {
    pub login: String,
    pub display_name: String,
    pub email: String,
    pub role: TeamRole,
    pub status: TeamMemberStatus,
    pub fingerprint: String,
    pub invited_at: i64,
    pub joined_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamProposalItem {
    pub team_id: String,
    pub member_login: String,
    pub kind: TeamRecordKind,
    pub record_id: String,
    pub label: String,
    pub summary: String,
    pub has_secrets: bool,
    pub updated_at: i64,
    pub decision: TeamReviewDecision,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamInviteResult {
    pub invite_code: String,
    pub member_login: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSyncReport {
    pub local_changed: bool,
    pub new_proposals: u32,
    pub members_activated: u32,
    pub warnings: Vec<String>,
    /// Nama team yang aksesnya dicabut (dibubarkan / dikeluarkan); data team-nya sudah dihapus dari perangkat ini.
    pub revoked_teams: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamChangeKind {
    Added,
    Updated,
    Removed,
}

/// Satu aset team yang berubah pada sinkron ini.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamChangeItem {
    pub kind: TeamRecordKind,
    pub record_id: String,
    pub label: String,
    pub change: TeamChangeKind,
}

/// Perubahan aset satu team: sudah diterapkan, atau menunggu persetujuan pengguna (lihat [`TeamSyncResult::applied`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamAssetChanges {
    pub team_id: String,
    pub team_name: String,
    /// true = pembaruan dari Admin (pengguna ini Ketua); false = dari Ketua.
    pub from_admin: bool,
    pub items: Vec<TeamChangeItem>,
    pub api_changed: bool,
    /// Sidik jari isi perubahan: sama selama belum ada pembaruan lain.
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSyncResult {
    pub report: TeamSyncReport,
    pub applied: bool,
    pub changes: Vec<TeamAssetChanges>,
    /// ID team yang tidak tuntas disinkronkan pada putaran ini (alasannya di `report.warnings`); team lain tetap jalan.
    /// Bisa juga muncul di `changes`: asetnya sudah digabung, tetapi unggahan sesudahnya gagal.
    pub failed_teams: Vec<String>,
}

/// Satu perubahan keanggotaan aset pada team (dipakai untuk pengelolaan massal oleh ketua team).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamAssetUpdate {
    pub kind: TeamRecordKind,
    pub record_id: String,
    pub in_team: bool,
    pub strip_secrets: bool,
}

// ---------------------------------------------------------------- Primitif kriptografi

fn decode_32(hex_str: &str, name: &str) -> Result<[u8; 32], CoreError> {
    let raw = crypto::unhex(hex_str).ok_or_else(|| team_err(format!("{name} bukan hex valid")))?;
    raw.try_into()
        .map_err(|_| team_err(format!("panjang {name} bukan 32 byte")))
}

fn decode_64(hex_str: &str, name: &str) -> Result<[u8; 64], CoreError> {
    let raw = crypto::unhex(hex_str).ok_or_else(|| team_err(format!("{name} bukan hex valid")))?;
    raw.try_into()
        .map_err(|_| team_err(format!("panjang {name} bukan 64 byte")))
}

fn pk_fingerprint(ed25519_pk_hex: &str) -> String {
    if ed25519_pk_hex.is_empty() {
        return String::new();
    }
    let h = Sha256::digest(ed25519_pk_hex.as_bytes());
    crypto::hex(&h[..8])
}

fn member_hash(login: &str) -> String {
    let h = Sha256::digest(format!("goshell-member-v1:{}", login.trim().to_lowercase()).as_bytes());
    crypto::hex(&h[..12])
}

/// Buat kode undangan 12 karakter acak mudah dibaca (`XXXX-XXXX-XXXX`, ~60 bit entropi + Argon2id).
fn generate_invite_code() -> String {
    let bytes: [u8; 12] = crypto::random();
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| INVITE_ALPHABET[(*b as usize) % INVITE_ALPHABET.len()] as char)
        .collect();
    format!(
        "{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>(),
    )
}

fn normalize_invite_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Kunci MAC untuk membuktikan kepemilikan kode undangan saat member mengirim `join.json`.
fn derive_join_mac_key(invite_key: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"goshell-join-mac-key-v1\0");
    h.update(invite_key);
    h.finalize().into()
}

fn compute_join_mac(
    mac_key: &[u8; 32],
    team_id: &str,
    login: &str,
    ed_pk: &str,
    x_pk: &str,
) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(mac_key).expect("HMAC key");
    mac.update(b"goshell-join-v1\0");
    mac.update(team_id.as_bytes());
    mac.update(b"\0");
    mac.update(login.trim().to_lowercase().as_bytes());
    mac.update(b"\0");
    mac.update(ed_pk.as_bytes());
    mac.update(b"\0");
    mac.update(x_pk.as_bytes());
    crypto::hex(&mac.finalize().into_bytes())
}

/// Sealed box X25519 + XChaCha20-Poly1305: membungkus `plaintext` (team key 32 B) untuk `recipient_x25519_pk`.
fn seal_to_x25519(
    recipient_pk_hex: &str,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CoreError> {
    let recip_pk = MontgomeryPoint(decode_32(recipient_pk_hex, "recipient_x25519_pk")?);
    let eph_sk: Zeroizing<[u8; 32]> = Zeroizing::new(crypto::random());
    let eph_pk = X25519_BASEPOINT.mul_clamped(*eph_sk);
    let shared = recip_pk.mul_clamped(*eph_sk);
    if shared.as_bytes().iter().all(|&b| b == 0) {
        return Err(team_err("kunci publik X25519 tidak valid (titik lemah)"));
    }
    let wrap_key = derive_wrap_key(shared.as_bytes(), eph_pk.as_bytes(), recip_pk.as_bytes());
    let nonce: [u8; 24] = crypto::random();
    let ct = XChaCha20Poly1305::new((&*wrap_key).into())
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| team_err("gagal membungkus kunci team"))?;
    let mut out = Vec::with_capacity(32 + 24 + ct.len());
    out.extend_from_slice(eph_pk.as_bytes());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn open_from_x25519(
    my_identity: &TeamIdentity,
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, CoreError> {
    if sealed.len() < 32 + 24 + 16 {
        return Err(team_err("paket kunci team rusak"));
    }
    let eph_pk = MontgomeryPoint(sealed[..32].try_into().unwrap());
    let nonce: [u8; 24] = sealed[32..56].try_into().unwrap();
    let ct = &sealed[56..];
    let my_sk = my_identity.x25519_sk_bytes()?;
    let my_pk = X25519_BASEPOINT.mul_clamped(*my_sk);
    let shared = eph_pk.mul_clamped(*my_sk);
    if shared.as_bytes().iter().all(|&b| b == 0) {
        return Err(team_err("kunci publik sementara tidak valid"));
    }
    let wrap_key = derive_wrap_key(shared.as_bytes(), eph_pk.as_bytes(), my_pk.as_bytes());
    XChaCha20Poly1305::new((&*wrap_key).into())
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .map_err(|_| team_err("gagal membuka paket kunci team"))
}

fn derive_wrap_key(shared: &[u8], eph_pk: &[u8], recip_pk: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"goshell-team-wrap-v1\0");
    h.update(shared);
    h.update(eph_pk);
    h.update(recip_pk);
    Zeroizing::new(h.finalize().into())
}

// ---------------------------------------------------------------- Wire formats (JSON)

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TeamEnvelope {
    v: u32,
    kind: String,
    team_id: String,
    epoch: u32,
    sender: String,
    sender_ed25519_pk: String,
    nonce: String,
    ciphertext: String,
    signature: String,
}

fn envelope_aad(kind: &str, team_id: &str, epoch: u32, sender: &str) -> Vec<u8> {
    format!(
        "goshell-team-v1:{kind}:{team_id}:{epoch}:{}",
        sender.to_lowercase()
    )
    .into_bytes()
}

fn envelope_sig_msg(aad: &[u8], nonce: &[u8], ct: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"goshell-team-sig-v1\0");
    h.update(aad);
    h.update(nonce);
    h.update(ct);
    h.finalize().into()
}

fn seal_envelope(
    kind: &str,
    team_id: &str,
    epoch: u32,
    sender: &str,
    identity: &TeamIdentity,
    team_key_hex: &str,
    bundle: &TeamBundle,
) -> Result<Vec<u8>, CoreError> {
    let key = Zeroizing::new(decode_32(team_key_hex, "team_key")?);
    let plain = Zeroizing::new(serde_json::to_vec(bundle)?);
    let aad = envelope_aad(kind, team_id, epoch, sender);
    let nonce: [u8; 24] = crypto::random();
    let ct = XChaCha20Poly1305::new((&*key).into())
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &plain,
                aad: &aad,
            },
        )
        .map_err(|_| team_err("enkripsi data team gagal"))?;
    let sk = identity.signing_key()?;
    let digest = envelope_sig_msg(&aad, &nonce, &ct);
    let sig = sk.sign(&digest);
    let env = TeamEnvelope {
        v: TEAM_ENVELOPE_VER,
        kind: kind.into(),
        team_id: team_id.into(),
        epoch,
        sender: sender.into(),
        sender_ed25519_pk: crypto::hex(sk.verifying_key().as_bytes()),
        nonce: crypto::hex(&nonce),
        ciphertext: B64.encode(&ct),
        signature: crypto::hex(&sig.to_bytes()),
    };
    serde_json::to_vec(&env).map_err(Into::into)
}

/// Epoch kunci sebuah berkas team yang tanda tangan pengirimnya sah, tanpa membukanya. `None` bila tidak sah.
fn envelope_epoch(
    blob: &[u8],
    expected_kind: &str,
    expected_team_id: &str,
    expected_sender_pk_hex: &str,
) -> Option<u32> {
    let env: TeamEnvelope = serde_json::from_slice(blob).ok()?;
    verify_envelope(
        &env,
        expected_kind,
        expected_team_id,
        expected_sender_pk_hex,
    )
    .ok()?;
    Some(env.epoch)
}

/// Metadata, pengirim, dan tanda tangan. Mengembalikan (aad, nonce, ciphertext) untuk didekripsi.
fn verify_envelope(
    env: &TeamEnvelope,
    expected_kind: &str,
    expected_team_id: &str,
    expected_sender_pk_hex: &str,
) -> Result<(Vec<u8>, [u8; 24], Vec<u8>), CoreError> {
    if env.v != TEAM_ENVELOPE_VER || env.kind != expected_kind || env.team_id != expected_team_id {
        return Err(team_err("metadata berkas team tidak cocok"));
    }
    if !env
        .sender_ed25519_pk
        .eq_ignore_ascii_case(expected_sender_pk_hex)
    {
        return Err(team_err(
            "kunci pengirim data team tidak cocok (kemungkinan dipalsukan)",
        ));
    }
    let pk_bytes = decode_32(&env.sender_ed25519_pk, "sender_ed25519_pk")?;
    let vk = VerifyingKey::from_bytes(&pk_bytes)
        .map_err(|_| team_err("kunci publik Ed25519 tidak valid"))?;
    let sig_bytes = decode_64(&env.signature, "signature")?;
    let sig = Signature::from_bytes(&sig_bytes);
    let nonce_raw = crypto::unhex(&env.nonce).ok_or_else(|| team_err("nonce tidak valid"))?;
    let nonce: [u8; 24] = nonce_raw
        .try_into()
        .map_err(|_| team_err("panjang nonce salah"))?;
    let ct = B64
        .decode(&env.ciphertext)
        .map_err(|_| team_err("ciphertext tidak valid"))?;
    let aad = envelope_aad(&env.kind, &env.team_id, env.epoch, &env.sender);
    let digest = envelope_sig_msg(&aad, &nonce, &ct);
    vk.verify(&digest, &sig)
        .map_err(|_| team_err("tanda tangan data team tidak valid"))?;
    Ok((aad, nonce, ct))
}

fn open_envelope(
    blob: &[u8],
    expected_kind: &str,
    expected_team_id: &str,
    expected_sender_pk_hex: &str,
    keys_by_epoch: &[(u32, String)],
) -> Result<(TeamBundle, u32), CoreError> {
    let env: TeamEnvelope =
        serde_json::from_slice(blob).map_err(|_| team_err("format berkas team tidak dikenal"))?;
    let (aad, nonce, ct) = verify_envelope(
        &env,
        expected_kind,
        expected_team_id,
        expected_sender_pk_hex,
    )?;

    let keys: Vec<&String> = keys_by_epoch
        .iter()
        .filter(|(ep, _)| *ep == env.epoch)
        .map(|(_, k)| k)
        .collect();
    if keys.is_empty() {
        return Err(team_err(format!(
            "kunci team epoch {} tidak tersedia",
            env.epoch
        )));
    }
    for key_hex in keys {
        let key = Zeroizing::new(decode_32(key_hex, "team_key")?);
        let opened = XChaCha20Poly1305::new((&*key).into()).decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &ct,
                aad: &aad,
            },
        );
        if let Ok(plain) = opened.map(Zeroizing::new) {
            return Ok((serde_json::from_slice(&plain)?, env.epoch));
        }
    }
    Err(team_err("dekripsi data team gagal"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InvitePayload {
    team_id: String,
    team_name: String,
    master_login: String,
    #[serde(default)]
    master_display: String,
    #[serde(default)]
    invited_login: String,
    server: String,
    folder_name: String,
    master_ed25519_pk: String,
    master_x25519_pk: String,
    epoch: u32,
    team_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JoinAnnouncement {
    v: u32,
    team_id: String,
    member_login: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    email: String,
    ed25519_pk: String,
    x25519_pk: String,
    proof_mac: String,
    signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WrappedKeyPacket {
    v: u32,
    team_id: String,
    epoch: u32,
    recipient_x25519_pk: String,
    sealed_b64: String,
    master_ed25519_pk: String,
    signature: String,
}

fn wrap_key_packet(
    team: &TeamMembership,
    identity: &TeamIdentity,
    recipient_x25519_pk: &str,
) -> Result<Vec<u8>, CoreError> {
    let aad = format!(
        "goshell-keywrap-v1:{}:{}:{}",
        team.id, team.epoch, recipient_x25519_pk
    )
    .into_bytes();
    let key = Zeroizing::new(decode_32(&team.team_key, "team_key")?);
    let sealed = seal_to_x25519(recipient_x25519_pk, &aad, &*key)?;
    let sealed_b64 = B64.encode(&sealed);
    let sk = identity.signing_key()?;
    let mut h = Sha256::new();
    h.update(b"goshell-keywrap-sig-v1\0");
    h.update(&aad);
    h.update(&sealed);
    let sig = sk.sign(&h.finalize());
    let pkt = WrappedKeyPacket {
        v: 1,
        team_id: team.id.clone(),
        epoch: team.epoch,
        recipient_x25519_pk: recipient_x25519_pk.into(),
        sealed_b64,
        master_ed25519_pk: crypto::hex(sk.verifying_key().as_bytes()),
        signature: crypto::hex(&sig.to_bytes()),
    };
    serde_json::to_vec(&pkt).map_err(Into::into)
}

fn unwrap_key_packet(
    blob: &[u8],
    team: &TeamMembership,
    my_identity: &TeamIdentity,
) -> Result<(u32, String), CoreError> {
    let pkt: WrappedKeyPacket =
        serde_json::from_slice(blob).map_err(|_| team_err("paket kunci tidak valid"))?;
    if pkt.v != 1 || pkt.team_id != team.id {
        return Err(team_err("paket kunci bukan untuk team ini"));
    }
    if !pkt
        .master_ed25519_pk
        .eq_ignore_ascii_case(&team.master_ed25519_pk)
    {
        return Err(team_err("tanda tangan master pada paket kunci tidak cocok"));
    }
    let my_x_pk = my_identity.x25519_pk_hex()?;
    if !pkt.recipient_x25519_pk.eq_ignore_ascii_case(&my_x_pk) {
        return Err(team_err("paket kunci bukan untuk akun ini"));
    }
    let sealed = B64
        .decode(&pkt.sealed_b64)
        .map_err(|_| team_err("isi paket kunci rusak"))?;
    let aad = format!(
        "goshell-keywrap-v1:{}:{}:{}",
        pkt.team_id, pkt.epoch, pkt.recipient_x25519_pk
    )
    .into_bytes();
    let vk = VerifyingKey::from_bytes(&decode_32(&pkt.master_ed25519_pk, "master_pk")?)
        .map_err(|_| team_err("kunci publik master tidak valid"))?;
    let sig = Signature::from_bytes(&decode_64(&pkt.signature, "signature")?);
    let mut h = Sha256::new();
    h.update(b"goshell-keywrap-sig-v1\0");
    h.update(&aad);
    h.update(&sealed);
    vk.verify(&h.finalize(), &sig)
        .map_err(|_| team_err("tanda tangan paket kunci tidak valid"))?;

    let key = Zeroizing::new(open_from_x25519(my_identity, &aad, &sealed)?);
    if key.len() != 32 {
        return Err(team_err("panjang kunci team salah"));
    }
    Ok((pkt.epoch, crypto::hex(&key)))
}

// ---------------------------------------------------------------- Transport Nextcloud (WebDAV + OCS Share API)

fn check_nc_err(r: &reqwest::Response) -> Result<(), CoreError> {
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth {
            provider: "GoCloud".into(),
        });
    }
    if r.status() == StatusCode::TOO_MANY_REQUESTS {
        let secs = r
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(180)
            .clamp(60, 1800);
        return Err(CoreError::RateLimited {
            provider: "GoCloud".into(),
            retry_after_secs: secs,
        });
    }
    Ok(())
}

/// Sidik jari isi paket. Waktu pembuatan dan urutan tidak dihitung: dua perangkat Ketua bisa menyimpan item yang sama
/// dengan urutan berbeda, dan paketnya tidak boleh saling menggantikan tanpa henti.
fn bundle_hash(b: &TeamBundle) -> String {
    fn sort<T: Record>(list: &mut [T]) {
        list.sort_by(|a, b| a.id().cmp(b.id()));
    }
    let mut c = b.clone();
    c.updated_at = 0;
    sort(&mut c.hosts);
    sort(&mut c.keys);
    sort(&mut c.snippets);
    sort(&mut c.forwards);
    sort(&mut c.databases);
    c.admin_logins.sort();
    c.remove_requests.sort();
    c.member_directory.sort_by(|a, b| a.login.cmp(&b.login));
    if let Some(r) = c.released.as_mut() {
        r.sort_by(|a, b| a.id.cmp(&b.id));
    }
    crypto::hex(&Sha256::digest(serde_json::to_vec(&c).unwrap_or_default()))
}

/// Belum ada yang perlu dikirim ke Ketua. Paket Admin tidak pernah kosong: walau tanpa item, bisa berisi permintaan.
fn bundle_is_empty(b: &TeamBundle) -> bool {
    !b.is_admin_update
        && b.hosts.is_empty()
        && b.keys.is_empty()
        && b.snippets.is_empty()
        && b.forwards.is_empty()
        && b.databases.is_empty()
        && b.api_shared_json.is_none()
}

fn dav_base(a: &NextcloudAccount) -> String {
    format!("{}/remote.php/dav/files/{}", a.server, enc(&a.login_name))
}

async fn nc_mkcol_path(a: &NextcloudAccount, segments: &[&str]) -> Result<(), CoreError> {
    let mut path = dav_base(a);
    for seg in segments {
        path.push('/');
        path.push_str(&enc(seg));
        let r = nc_req(a, Method::from_bytes(b"MKCOL").unwrap(), path.clone())?
            .send()
            .await
            .map_err(team_err)?;
        check_nc_err(&r)?;
        // 201 Created, 405 Method Not Allowed (sudah ada)
        if !r.status().is_success() && r.status() != StatusCode::METHOD_NOT_ALLOWED {
            return Err(team_err(format!(
                "gagal membuat folder {} (HTTP {})",
                seg,
                r.status().as_u16()
            )));
        }
    }
    Ok(())
}

async fn nc_put(a: &NextcloudAccount, rel_path: &str, body: Vec<u8>) -> Result<(), CoreError> {
    let url = format!("{}/{}", dav_base(a), encode_rel_path(rel_path));
    let r = nc_req(a, Method::PUT, url)?
        .header("Content-Type", "application/octet-stream")
        .body(body)
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if !r.status().is_success() {
        return Err(team_err(format!(
            "gagal mengunggah {rel_path} (HTTP {})",
            r.status().as_u16()
        )));
    }
    Ok(())
}

/// Folder team tidak ditemukan: pastikan penyebabnya bukan karena yang tersambung adalah akun lain di server yang sama.
async fn check_account(
    team: &TeamMembership,
    expected: &str,
    account: &NextcloudAccount,
) -> Result<(), CoreError> {
    if account.login_name.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    // loginName bisa berupa email, atau berbeda dari user ID bila lewat SSO
    let names = crate::sync::nextcloud_user_names(account).await?;
    if names.iter().any(|n| n.eq_ignore_ascii_case(expected)) {
        return Ok(());
    }
    Err(team_err(format!(
        "team ini diikuti dengan akun {expected}, sedangkan yang tersambung akun {} ({})",
        account.login_name, team.server
    )))
}

async fn nc_get(a: &NextcloudAccount, rel_path: &str) -> Result<Option<Vec<u8>>, CoreError> {
    let url = format!("{}/{}", dav_base(a), encode_rel_path(rel_path));
    let r = nc_req(a, Method::GET, url)?
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(team_err(format!(
            "gagal mengunduh {rel_path} (HTTP {})",
            r.status().as_u16()
        )));
    }
    Ok(Some(r.bytes().await.map_err(team_err)?.to_vec()))
}

async fn nc_delete(a: &NextcloudAccount, rel_path: &str) -> Result<(), CoreError> {
    let url = format!("{}/{}", dav_base(a), encode_rel_path(rel_path));
    let r = nc_req(a, Method::DELETE, url)?
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if !r.status().is_success() && r.status() != StatusCode::NOT_FOUND {
        return Err(team_err(format!(
            "gagal menghapus {rel_path} (HTTP {})",
            r.status().as_u16()
        )));
    }
    Ok(())
}

/// Daftar nama berkas di dalam satu folder WebDAV (PROPFIND Depth: 1).
/// Mengembalikan nama berkas saja (basename) agar tidak bergantung pada prefix path server.
async fn nc_list_names(a: &NextcloudAccount, rel_dir: &str) -> Result<Vec<String>, CoreError> {
    let url = format!("{}/{}/", dav_base(a), encode_rel_path(rel_dir));
    let method = Method::from_bytes(b"PROPFIND").unwrap();
    let r = nc_req(a, method, url)?
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body("<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:resourcetype/></d:prop></d:propfind>")
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if !r.status().is_success() && r.status().as_u16() != 207 {
        return Ok(Vec::new());
    }
    let xml = String::from_utf8_lossy(&r.bytes().await.map_err(team_err)?).into_owned();
    let mut names = Vec::new();
    let mut rest = xml.as_str();
    // Ambil semua <d:href>...</d:href> atau <D:href>...</D:href> atau <href>...</href>
    while let Some(pos) = rest.find("href>") {
        let after = &rest[pos + 5..];
        let Some(end) = after.find('<') else { break };
        let href = after[..end].trim().trim_end_matches('/');
        if let Some(seg) = href.rsplit('/').next().filter(|s| !s.is_empty()) {
            let decoded = percent_decode(seg);
            if !names.contains(&decoded) {
                names.push(decoded);
            }
        }
        rest = &after[end..];
    }
    Ok(names)
}

fn percent_decode(s: &str) -> String {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode_rel_path(rel: &str) -> String {
    rel.trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(enc)
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Debug, Clone)]
struct IncomingShare {
    uid_owner: String,
    file_target: String,
}

#[derive(Debug, Clone)]
struct ResolvedUser {
    login: String,
    display_name: String,
    email: String,
}

/// Cari user ID Nextcloud (`shareWith`, `shareType=0`) plus nama lengkap (`label`) & email (`shareWithAdditionalInfo`)
/// lewat OCS Sharee API.
async fn ocs_resolve_user(a: &NextcloudAccount, query: &str) -> Result<ResolvedUser, CoreError> {
    let q = query.trim();
    let looks_email = q.contains('@');
    let fallback = || ResolvedUser {
        login: q.to_string(),
        display_name: String::new(),
        email: if looks_email {
            q.to_string()
        } else {
            String::new()
        },
    };
    let url = format!(
        "{}/ocs/v2.php/apps/files_sharing/api/v1/sharees?format=json&search={}&itemType=folder&lookup=false&perPage=10",
        a.server,
        enc(q)
    );
    let r = match nc_req(a, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if looks_email {
                return Err(team_err(format!(
                    "gagal mencari akun dengan email '{q}': {e}"
                )));
            }
            return Ok(fallback());
        }
    };
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth {
            provider: "GoCloud".into(),
        });
    }
    if !r.status().is_success() {
        if looks_email {
            return Err(team_err(format!(
                "server tidak mendukung pencarian email (HTTP {}); gunakan username Nextcloud member",
                r.status().as_u16()
            )));
        }
        return Ok(fallback());
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(team_err)?).unwrap_or_default();
    let mut candidates: Vec<ResolvedUser> = Vec::new();
    let mut push_arr = |arr: Option<&Vec<serde_json::Value>>| {
        let Some(items) = arr else { return };
        for it in items {
            if it["value"]["shareType"].as_i64() != Some(0) {
                continue;
            }
            let Some(sw) = it["value"]["shareWith"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            if candidates.iter().any(|u| u.login.eq_ignore_ascii_case(sw)) {
                continue;
            }
            let label = it["label"].as_str().unwrap_or("").trim().to_string();
            let info = it["value"]["shareWithAdditionalInfo"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            let email = if info.contains('@') {
                info
            } else if looks_email {
                q.to_string()
            } else {
                String::new()
            };
            let display_name = if !label.is_empty() && !label.eq_ignore_ascii_case(sw) {
                label
            } else {
                String::new()
            };
            candidates.push(ResolvedUser {
                login: sw.to_string(),
                display_name,
                email,
            });
        }
    };
    push_arr(v["ocs"]["data"]["exact"]["users"].as_array());
    push_arr(v["ocs"]["data"]["users"].as_array());

    // 1. Cocok persis pada username atau email
    if let Some(u) = candidates.iter().find(|u| {
        u.login.eq_ignore_ascii_case(q) || (!u.email.is_empty() && u.email.eq_ignore_ascii_case(q))
    }) {
        return Ok(u.clone());
    }
    // 2. Hasil pencarian tunggal
    if candidates.len() == 1 {
        return Ok(candidates[0].clone());
    }
    if candidates.len() > 1 {
        let list: Vec<String> = candidates
            .iter()
            .take(5)
            .map(|u| {
                format!(
                    "{} ({})",
                    u.login,
                    format_user_display(&u.login, &u.display_name, &u.email)
                )
            })
            .collect();
        return Err(team_err(format!(
            "ditemukan lebih dari satu akun untuk '{q}': {}. Gunakan username spesifik.",
            list.join(", ")
        )));
    }
    if looks_email {
        return Err(team_err(format!(
            "akun Nextcloud dengan email '{q}' tidak ditemukan di server ini. Pastikan email terdaftar di GoCloud/Nextcloud atau gunakan username Nextcloud-nya."
        )));
    }
    Ok(fallback())
}

/// Bagikan folder baca-saja (`permissions=1`, `shareType=0` user) ke `share_with` lewat OCS Share API.
async fn ocs_share_readonly(
    a: &NextcloudAccount,
    folder_path: &str,
    share_with: &str,
) -> Result<String, CoreError> {
    let url = format!(
        "{}/ocs/v2.php/apps/files_sharing/api/v1/shares?format=json",
        a.server
    );
    let form = format!(
        "path={}&shareType=0&shareWith={}&permissions=1",
        enc(&format!("/{}", folder_path.trim_start_matches('/'))),
        enc(share_with.trim())
    );
    let r = nc_req(a, Method::POST, url)?
        .header("OCS-APIRequest", "true")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    let status = r.status();
    let bytes = r.bytes().await.map_err(team_err)?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let ocs_code = v["ocs"]["meta"]["statuscode"]
        .as_i64()
        .unwrap_or(status.as_u16() as i64);
    if !status.is_success() || (ocs_code != 200 && ocs_code != 100) {
        let msg = v["ocs"]["meta"]["message"]
            .as_str()
            .unwrap_or("gagal membagikan folder");
        // Jika folder memang sudah dibagikan ke user yang sama (undang ulang), pakai share ID yang sudah ada
        if msg.to_lowercase().contains("already") || ocs_code == 403 {
            match ocs_find_outgoing_share(a, folder_path, share_with).await {
                Ok(Some(id)) => return Ok(id),
                Err(e) if stops_round(&e) => return Err(e),
                _ => {}
            }
        }
        return Err(team_err(format!(
            "OCS share ke {share_with} gagal (HTTP {} / {ocs_code}): {msg}",
            status.as_u16()
        )));
    }
    let id = v["ocs"]["data"]["id"]
        .as_str()
        .map(str::to_string)
        .or_else(|| v["ocs"]["data"]["id"].as_i64().map(|n| n.to_string()))
        .filter(|s| !s.is_empty());
    match id {
        Some(id) => Ok(id),
        // Tanpa ID, aksesnya tidak akan bisa dicabut nanti
        None => ocs_find_outgoing_share(a, folder_path, share_with)
            .await?
            .ok_or_else(|| {
                team_err(format!(
                    "server tidak mengembalikan ID share untuk {share_with}"
                ))
            }),
    }
}

async fn ocs_find_outgoing_share(
    a: &NextcloudAccount,
    folder_path: &str,
    share_with: &str,
) -> Result<Option<String>, CoreError> {
    let url = format!(
        "{}/ocs/v2.php/apps/files_sharing/api/v1/shares?path={}&format=json",
        a.server,
        enc(&format!("/{}", folder_path.trim_start_matches('/')))
    );
    let r = nc_req(a, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(team_err(format!(
            "gagal membaca daftar share (HTTP {})",
            r.status().as_u16()
        )));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(team_err)?).map_err(team_err)?;
    let Some(arr) = v["ocs"]["data"].as_array() else {
        return Err(team_err("daftar share dari server tidak dikenali"));
    };
    for item in arr {
        if item["share_with"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(share_with))
        {
            let id = item["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| item["id"].as_i64().map(|n| n.to_string()));
            if id.is_some() {
                return Ok(id);
            }
        }
    }
    Ok(None)
}

/// Cabut share. Berhasil juga bila share-nya memang sudah tidak ada; kegagalan lain harus terlihat oleh pemanggil,
/// karena penerima share masih memegang aksesnya.
async fn ocs_delete_share(a: &NextcloudAccount, share_id: &str) -> Result<(), CoreError> {
    if share_id.is_empty() {
        return Ok(());
    }
    let url = format!(
        "{}/ocs/v2.php/apps/files_sharing/api/v1/shares/{}?format=json",
        a.server,
        enc(share_id)
    );
    let r = nc_req(a, Method::DELETE, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if !r.status().is_success() && r.status() != StatusCode::NOT_FOUND {
        return Err(team_err(format!(
            "gagal mencabut share (HTTP {})",
            r.status().as_u16()
        )));
    }
    Ok(())
}

/// Cabut akses satu anggota ke folder team. `share_id` kosong (tidak tercatat): dicari dulu di server.
async fn revoke_team_share(
    a: &NextcloudAccount,
    folder_name: &str,
    login: &str,
    share_id: &str,
) -> Result<(), CoreError> {
    if !share_id.is_empty() {
        return ocs_delete_share(a, share_id).await;
    }
    match ocs_find_outgoing_share(a, &format!("GoShell/teams/{folder_name}"), login).await? {
        Some(id) => ocs_delete_share(a, &id).await,
        None => Ok(()),
    }
}

/// Daftar folder yang dibagikan ke akun ini. `check_pending` hanya dinyalakan saat `team_join` atau saat
/// ketua memiliki anggota berstatus Pending, agar sync rutin tidak mengirim request ekstra ke server.
async fn ocs_incoming_shares(
    a: &NextcloudAccount,
    check_pending: bool,
) -> Result<Vec<IncomingShare>, CoreError> {
    // 1. Jika Nextcloud mewajibkan persetujuan share, cek endpoint pending lalu terima share GoShell otomatis
    if check_pending {
        let pending_url = format!(
            "{}/ocs/v2.php/apps/files_sharing/api/v1/shares/pending?format=json",
            a.server
        );
        if let Ok(req) = nc_req(a, Method::GET, pending_url) {
            if let Ok(pr) = req.header("OCS-APIRequest", "true").send().await {
                check_nc_err(&pr)?;
                if pr.status().is_success() {
                    if let Ok(bytes) = pr.bytes().await {
                        let pv: serde_json::Value =
                            serde_json::from_slice(&bytes).unwrap_or_default();
                        if let Some(parr) = pv["ocs"]["data"].as_array() {
                            for item in parr {
                                let target = item["file_target"].as_str().unwrap_or("");
                                let path = item["path"].as_str().unwrap_or("");
                                if !(target.contains("goshell-team-")
                                    || target.contains("goshell-out-")
                                    || path.contains("goshell-team-")
                                    || path.contains("goshell-out-"))
                                {
                                    continue;
                                }
                                let id = item["id"]
                                    .as_str()
                                    .map(str::to_string)
                                    .or_else(|| item["id"].as_i64().map(|n| n.to_string()))
                                    .unwrap_or_default();
                                if !id.is_empty() {
                                    let acc_url = format!(
                                        "{}/ocs/v2.php/apps/files_sharing/api/v1/shares/pending/{}?format=json",
                                        a.server,
                                        enc(&id)
                                    );
                                    if let Ok(areq) = nc_req(a, Method::POST, acc_url) {
                                        let _ = areq.header("OCS-APIRequest", "true").send().await;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Ambil semua share masuk yang aktif (tanpa &state=all agar kompatibel dengan semua versi Nextcloud)
    let url = format!(
        "{}/ocs/v2.php/apps/files_sharing/api/v1/shares?shared_with_me=true&format=json",
        a.server
    );
    let r = nc_req(a, Method::GET, url)?
        .header("OCS-APIRequest", "true")
        .send()
        .await
        .map_err(team_err)?;
    check_nc_err(&r)?;
    if !r.status().is_success() {
        return Err(team_err(format!(
            "gagal membaca daftar share masuk (HTTP {})",
            r.status().as_u16()
        )));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(team_err)?).map_err(team_err)?;
    // Jawaban tanpa daftar bukan berarti "tidak ada share": menganggapnya kosong menghitung semua team sebagai hilang
    let Some(arr) = v["ocs"]["data"].as_array() else {
        return Err(team_err("daftar share masuk dari server tidak dikenali"));
    };
    let mut out = Vec::new();
    for item in arr {
        let id = item["id"]
            .as_str()
            .map(str::to_string)
            .or_else(|| item["id"].as_i64().map(|n| n.to_string()))
            .unwrap_or_default();
        let uid_owner = item["uid_owner"].as_str().unwrap_or("").to_string();
        let file_target = item["file_target"].as_str().unwrap_or("").to_string();
        if item["state"].as_i64() == Some(1) && !id.is_empty() {
            let acc_url = format!(
                "{}/ocs/v2.php/apps/files_sharing/api/v1/shares/pending/{}?format=json",
                a.server,
                enc(&id)
            );
            if let Ok(req) = nc_req(a, Method::POST, acc_url) {
                let _ = req.header("OCS-APIRequest", "true").send().await;
            }
        }
        if !file_target.is_empty() {
            out.push(IncomingShare {
                uid_owner,
                file_target,
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- Pengolahan Bundle & Rahasia

fn strip_host_secrets(h: &mut Host) {
    h.password = None;
    h.key_id = None;
    if let Some(p) = h.proxy.as_mut() {
        p.password = None;
    }
}

fn strip_key_secrets(k: &mut SshKey) {
    k.private_key.clear();
    k.passphrase = None;
}

fn strip_db_secrets(c: &mut DbConnection) {
    c.password = None;
    if let Some((uri, _)) = split_uri_password(&c.host) {
        c.host = uri;
    }
}

fn db_has_password(c: &DbConnection) -> bool {
    c.password.is_some() || split_uri_password(&c.host).is_some()
}

/// Sertakan host `ids` yang belum ada di paket.
fn add_host_dependencies(
    d: &VaultData,
    team_id: &str,
    hosts: &mut Vec<Host>,
    ids: BTreeSet<String>,
) {
    for id in ids {
        if hosts.iter().any(|x| x.id == id) {
            continue;
        }
        if let Some(mut dep) = d.hosts.iter().find(|x| !x.deleted && x.id == id).cloned() {
            dep.team_id = Some(team_id.to_string());
            hosts.push(dep);
        }
    }
}

fn directory_entry(m: &TeamMemberRecord) -> TeamDirectoryEntry {
    TeamDirectoryEntry {
        login: m.login.clone(),
        display_name: m.display_name.clone(),
        email: m.email.clone(),
        role: m.role,
        status: m.status,
        ed25519_pk: m.ed25519_pk.clone(),
        x25519_pk: m.x25519_pk.clone(),
        invited_at: m.invited_at,
        joined_at: m.joined_at,
    }
}

fn member_directory(t: &TeamMembership) -> Vec<TeamDirectoryEntry> {
    t.members
        .iter()
        .filter(|m| m.status != TeamMemberStatus::Removed)
        .map(directory_entry)
        .collect()
}

fn admin_logins(t: &TeamMembership) -> Vec<String> {
    t.members
        .iter()
        .filter(|m| m.status == TeamMemberStatus::Active && m.role == TeamRole::Admin)
        .map(|m| m.login.clone())
        .collect()
}

fn build_master_bundle(d: &VaultData, team: &TeamMembership) -> TeamBundle {
    let tid = Some(team.id.as_str());
    let mut hosts: Vec<Host> = d
        .hosts
        .iter()
        .filter(|x| x.team_id.as_deref() == tid)
        .cloned()
        .collect();
    let mut snippets: Vec<Snippet> = d
        .snippets
        .iter()
        .filter(|x| x.team_id.as_deref() == tid)
        .cloned()
        .collect();
    let mut forwards: Vec<PortForward> = d
        .forwards
        .iter()
        .filter(|x| x.team_id.as_deref() == tid)
        .cloned()
        .collect();
    let mut databases: Vec<DbConnection> = d
        .databases
        .iter()
        .filter(|x| x.team_id.as_deref() == tid)
        .cloned()
        .collect();

    // Otomatis ikut sertakan host dependensi agar login/tunnel di sisi anggota langsung bekerja tanpa harus memilihnya
    // satu per satu: dulu host tunnel milik port forward & database, lalu jump host dari semuanya. (Jump host milik jump
    // host tidak dipakai aplikasi, jadi tidak ikut dibagikan.)
    // (BTreeSet: urutan tetap, supaya paket berisi sama tidak dianggap berubah lalu diunggah ulang tiap sinkron)
    let tunnels = forwards
        .iter()
        .filter(|x| !x.deleted && !x.host_id.is_empty())
        .map(|x| x.host_id.clone());
    let tunnels = tunnels
        .chain(
            databases
                .iter()
                .filter(|x| !x.deleted)
                .filter_map(|x| x.ssh_host_id.clone()),
        )
        .collect();
    add_host_dependencies(d, &team.id, &mut hosts, tunnels);
    let jumps = hosts
        .iter()
        .filter(|x| !x.deleted)
        .filter_map(|x| x.jump_host_id.clone())
        .collect();
    add_host_dependencies(d, &team.id, &mut hosts, jumps);
    for h in &mut hosts {
        h.proposed_team_id = None;
        if h.strip_secrets {
            strip_host_secrets(h);
        }
    }

    // Otomatis ikut sertakan SSH key yang dipakai oleh host team (kecuali host yang bertanda strip_secrets)
    // agar anggota dapat langsung login ke host ber-SSH-key yang dibagikan ketua.
    let needed_key_ids: BTreeSet<String> = hosts
        .iter()
        .filter(|x| !x.deleted && !x.strip_secrets)
        .filter_map(|x| x.key_id.clone())
        .collect();
    let mut keys: Vec<SshKey> = d
        .keys
        .iter()
        .filter(|x| x.team_id.as_deref() == tid)
        .cloned()
        .collect();
    for kid in needed_key_ids {
        if !keys.iter().any(|x| x.id == kid) {
            if let Some(mut dep_k) = d.keys.iter().find(|x| !x.deleted && x.id == kid).cloned() {
                dep_k.team_id = Some(team.id.clone());
                dep_k.strip_secrets = false;
                keys.push(dep_k);
            }
        }
    }
    for k in &mut keys {
        k.proposed_team_id = None;
        if k.strip_secrets {
            strip_key_secrets(k);
        }
    }
    for s in &mut snippets {
        s.proposed_team_id = None;
    }
    for f in &mut forwards {
        f.proposed_team_id = None;
    }
    for c in &mut databases {
        c.proposed_team_id = None;
        if c.strip_secrets {
            strip_db_secrets(c);
        }
    }
    TeamBundle {
        team_id: team.id.clone(),
        team_name: team.name.clone(),
        epoch: team.epoch,
        updated_at: now_ms(),
        hosts,
        keys,
        snippets,
        forwards,
        databases,
        api_shared_json: team.api_shared_json.clone(),
        master_display: team.master_display.clone(),
        admin_logins: admin_logins(team),
        member_directory: member_directory(team),
        is_admin_update: false,
        remove_requests: Vec::new(),
        released: Some(Vec::new()),
        api_shared_at: team.api_shared_at,
    }
}

/// Fase B schema 4: field Team sinkron dua arah (`api_shared_at`, `pending_removals`, `missing_share_syncs`) baru
/// saja ditulis. Core schema 3 membuang field itu saat menyimpan ulang, jadi vault dinaikkan ke tingkat fiturnya.
fn mark_team_sync(d: &mut VaultData) {
    d.schema = d.schema.max(crate::model::SCHEMA_TEAM_SYNC);
}

fn build_member_proposal_bundle(d: &VaultData, team: &TeamMembership) -> TeamBundle {
    if team.role == TeamRole::Admin {
        let mut b = build_master_bundle(d, team);
        b.is_admin_update = true;
        b.remove_requests = team.pending_removals.clone();
        // Undangan mana yang diminta berakhir: permintaan lama tidak boleh mengenai anggota yang kemudian diundang lagi
        let requested = |m: &&TeamMemberRecord| {
            team.pending_removals
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&m.login))
        };
        b.member_directory.extend(
            team.members
                .iter()
                .filter(|m| m.status == TeamMemberStatus::Removed)
                .filter(requested)
                .map(directory_entry),
        );
        return b;
    }
    let tid = Some(team.id.as_str());
    let hosts: Vec<Host> = d
        .hosts
        .iter()
        .filter(|x| !x.deleted && x.team_id.is_none() && x.proposed_team_id.as_deref() == tid)
        .cloned()
        .collect();
    // Ikut sertakan SSH key pribadi yang dipakai oleh host usulan (agar bisa diintegrasikan utuh)
    let needed_keys: HashSet<&str> = hosts.iter().filter_map(|h| h.key_id.as_deref()).collect();
    let keys: Vec<SshKey> = d
        .keys
        .iter()
        .filter(|x| {
            !x.deleted
                && x.team_id.is_none()
                && (x.proposed_team_id.as_deref() == tid || needed_keys.contains(x.id.as_str()))
        })
        .cloned()
        .collect();
    let snippets: Vec<Snippet> = d
        .snippets
        .iter()
        .filter(|x| !x.deleted && x.team_id.is_none() && x.proposed_team_id.as_deref() == tid)
        .cloned()
        .collect();
    let forwards: Vec<PortForward> = d
        .forwards
        .iter()
        .filter(|x| !x.deleted && x.team_id.is_none() && x.proposed_team_id.as_deref() == tid)
        .cloned()
        .collect();
    let databases: Vec<DbConnection> = d
        .databases
        .iter()
        .filter(|x| !x.deleted && x.team_id.is_none() && x.proposed_team_id.as_deref() == tid)
        .cloned()
        .collect();
    TeamBundle {
        team_id: team.id.clone(),
        team_name: team.name.clone(),
        epoch: team.epoch,
        updated_at: now_ms(),
        hosts,
        keys,
        snippets,
        forwards,
        databases,
        ..Default::default()
    }
}

/// Record lokal boleh diperbarui oleh data team hanya bila memang milik team itu (atau usulan member ke team itu).
/// Record pribadi yang kebetulan ber-ID sama tidak boleh tertimpa data team.
fn owned_by_team(
    local_team: &Option<String>,
    local_proposed: &Option<String>,
    team_id: &str,
) -> bool {
    local_team.as_deref() == Some(team_id) || local_proposed.as_deref() == Some(team_id)
}

/// Toleransi selisih jam antar-perangkat saat menggabungkan data team dua arah (5 menit).
const MERGE_SKEW_MS: i64 = 5 * 60 * 1000;

/// Cara menggabungkan paket team ke data lokal. Selain pada mode `Full`, item yang absen di paket tidak dianggap terhapus:
/// pembuat paket bisa saja belum mengenalnya (lihat [`TeamBundle::released`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeMode {
    /// Anggota biasa: paket Ketua berlaku penuh, termasuk item yang absen di sana.
    Full,
    /// Admin menerima data Ketua: editan lokal yang lebih baru dipertahankan; waktu sama = versi Ketua.
    AsAdmin,
    /// Ketua menerima pembaruan Admin: hanya versi yang benar-benar lebih baru; waktu sama = versi Ketua.
    AsMaster,
    /// Ketua memulihkan isi paket yang pernah ia terbitkan (pembaruan Admin yang belum ia terapkan). Waktu dikurangi
    /// `shift` saat disimpan ke vault, supaya versi utuh dari vault pribadi (dengan rahasia) tetap menang.
    Recover { shift: i64 },
}

/// Isian yang akan ditolak penerima ditolak di sini juga, selagi pengirimnya masih bisa memperbaikinya.
pub(crate) fn check_shared<T: TeamItem>(x: &T) -> Result<(), CoreError> {
    if x.team().is_none() && x.proposed().is_none() {
        return Ok(());
    }
    x.check().map_err(|e| CoreError::Invalid {
        msg: format!("{} “{}”: {}", kind_name(T::KIND), x.name(), reason(&e)),
    })
}

/// Record vault yang bisa menjadi aset team.
pub(crate) trait TeamItem: Record + PartialEq + Serialize {
    const KIND: TeamRecordKind;
    fn list(d: &VaultData) -> &Vec<Self>;
    fn list_mut(d: &mut VaultData) -> &mut Vec<Self>;
    fn of(b: &TeamBundle) -> &Vec<Self>;
    fn of_mut(b: &mut TeamBundle) -> &mut Vec<Self>;
    fn deleted(&self) -> bool;
    fn set_deleted_at(&mut self, ts: i64);
    fn team(&self) -> &Option<String>;
    fn proposed(&self) -> &Option<String>;
    /// Login anggota yang menyumbangkan item ini.
    fn origin(&self) -> &Option<String>;
    fn assign(&mut self, team_id: &str);
    fn set_origin(&mut self, member: &str);
    fn strips(&self) -> bool;
    fn set_strips(&mut self, strip_secrets: bool);
    fn name(&self) -> String;
    /// Validasi sebelum data team masuk ke vault.
    fn check(&self) -> Result<(), CoreError> {
        Ok(())
    }
    /// Pertahankan kredensial lokal pada item tanpa rahasia (`strip_secrets`).
    fn keep_credentials(&mut self, _local: &Self) {}
    fn has_credentials(&self) -> bool {
        true
    }
    /// Setelan yang tidak boleh dipaksakan dari team; `local` = versi pengelola sendiri yang boleh dipertahankan.
    fn sanitize(&mut self, _local: Option<&Self>) {}
}

macro_rules! team_item {
    ($t:ty, $list:ident, $kind:ident, $name:expr, { $($extra:item)* }) => {
        impl TeamItem for $t {
            const KIND: TeamRecordKind = TeamRecordKind::$kind;
            fn list(d: &VaultData) -> &Vec<Self> { &d.$list }
            fn list_mut(d: &mut VaultData) -> &mut Vec<Self> { &mut d.$list }
            fn of(b: &TeamBundle) -> &Vec<Self> { &b.$list }
            fn of_mut(b: &mut TeamBundle) -> &mut Vec<Self> { &mut b.$list }
            fn deleted(&self) -> bool { self.deleted }
            fn set_deleted_at(&mut self, ts: i64) { self.deleted = true; self.updated_at = ts; }
            fn team(&self) -> &Option<String> { &self.team_id }
            fn proposed(&self) -> &Option<String> { &self.proposed_team_id }
            fn origin(&self) -> &Option<String> { &self.origin }
            fn assign(&mut self, team_id: &str) { self.team_id = Some(team_id.to_string()); self.proposed_team_id = None; }
            fn set_origin(&mut self, member: &str) { self.origin = Some(member.to_string()); }
            fn strips(&self) -> bool { self.strip_secrets }
            fn set_strips(&mut self, strip_secrets: bool) { self.strip_secrets = strip_secrets; }
            fn name(&self) -> String { let f: fn(&$t) -> String = $name; f(self) }
            $($extra)*
        }
    };
}

team_item!(
    Host,
    hosts,
    Host,
    |h| if h.label.is_empty() {
        h.hostname.clone()
    } else {
        h.label.clone()
    },
    {
        fn check(&self) -> Result<(), CoreError> {
            validate::validate_host(self.clone())
        }
        fn keep_credentials(&mut self, local: &Self) {
            self.auth = local.auth;
            self.password = local.password.clone();
            self.key_id = local.key_id.clone();
            if let (Some(hp), Some(lp)) = (self.proxy.as_mut(), local.proxy.as_ref()) {
                hp.password = lp.password.clone();
            }
        }
        fn has_credentials(&self) -> bool {
            self.password.is_some() || self.key_id.is_some()
        }
        // Host dari team tidak boleh membuka akses ke SSH agent / layar X penerima: server tujuannya dipilih orang lain, jadi
        // agent forwarding & X11 dimatikan. Pengelola tetap memakai setelannya sendiri selama tujuannya tidak berubah.
        fn sanitize(&mut self, local: Option<&Self>) {
            let same = local.filter(|l| {
                l.hostname == self.hostname
                    && l.port == self.port
                    && l.username == self.username
                    && l.jump_host_id == self.jump_host_id
            });
            self.agent_forwarding = same.is_some_and(|l| l.agent_forwarding);
            self.x11_forwarding = same.is_some_and(|l| l.x11_forwarding);
        }
    }
);
team_item!(SshKey, keys, SshKey, |k| k.label.clone(), {
    fn keep_credentials(&mut self, local: &Self) {
        self.private_key = local.private_key.clone();
        self.passphrase = local.passphrase.clone();
    }
    fn has_credentials(&self) -> bool {
        !self.private_key.is_empty()
    }
});
team_item!(Snippet, snippets, Snippet, |s| s.label.clone(), {});
team_item!(PortForward, forwards, PortForward, |f| f.label.clone(), {
    fn check(&self) -> Result<(), CoreError> {
        if !matches!(self.bind_address.trim(), "" | "*") {
            validate::check_hostname("bind_address", &self.bind_address)?;
        }
        if self.kind != crate::model::ForwardKind::Dynamic && !self.dest_host.trim().is_empty() {
            validate::check_hostname("dest_host", &self.dest_host)?;
        }
        Ok(())
    }
});
team_item!(DbConnection, databases, Database, |c| c.label.clone(), {
    fn check(&self) -> Result<(), CoreError> {
        use crate::model::DbEngine;
        match self.engine {
            DbEngine::Sqlite => Ok(()),
            // Atlas & replica set: host berisi URI lengkap
            DbEngine::Mongodb
                if self.host.starts_with("mongodb://")
                    || self.host.starts_with("mongodb+srv://") =>
            {
                validate::check_uri("URI database", &self.host)
            }
            _ if self.host.trim().is_empty() => Ok(()),
            _ => validate::check_hostname("host database", &self.host),
        }
    }
    fn keep_credentials(&mut self, local: &Self) {
        self.password = local.password.clone();
        if split_uri_password(&local.host).is_some_and(|(uri, _)| uri == self.host) {
            self.host = local.host.clone();
        }
    }
    fn has_credentials(&self) -> bool {
        db_has_password(self)
    }
});

/// Isi sama tanpa memandang waktu ubah. Dua tombstone selalu dianggap sama (rahasianya sudah dibersihkan).
fn same_content<T: TeamItem>(a: &T, b: &T) -> bool {
    if a.deleted() && b.deleted() {
        return true;
    }
    let mut b = b.clone();
    b.set_ts(a.ts());
    *a == b
}

fn kind_name(k: TeamRecordKind) -> &'static str {
    match k {
        TeamRecordKind::Host => "Host",
        TeamRecordKind::SshKey => "SSH key",
        TeamRecordKind::Snippet => "Snippet",
        TeamRecordKind::PortForward => "Port forwarding",
        TeamRecordKind::Database => "Koneksi database",
    }
}

/// Satu penggabungan paket team ke data lokal.
struct Merge<'a> {
    team_id: &'a str,
    team_name: String,
    /// Login akun ini di team (kosong bagi Ketua).
    me: String,
    mode: MergeMode,
    /// Item yang dikeluarkan pembuat paket dari team → waktunya. `None`: semua item team yang absen di paket dihapus.
    released: Option<HashMap<String, i64>>,
    /// Isian yang dilewati karena ditolak validasi, untuk diberitahukan ke pengguna.
    rejected: Vec<String>,
    conflicts: u32,
}

impl Merge<'_> {
    /// Gabungkan satu jenis aset. Item yang isinya sama tidak disentuh, termasuk waktunya: dulu waktu yang berbeda saja
    /// sudah dianggap perubahan, lalu bolak-balik dengan vault pribadi pada setiap sinkron.
    fn items<T: TeamItem>(&mut self, d: &mut VaultData, b: &TeamBundle) {
        let list = T::list_mut(d);
        // Termasuk yang ditolak validasi: item itu ada di paket, jadi versi lokalnya tidak boleh dianggap dicabut
        let ids: HashSet<&str> = T::of(b).iter().map(|x| x.id()).collect();
        for x in T::of(b) {
            // Terbitan Ketua sendiri (tanda tangannya sudah dicek) tidak divalidasi ulang. Satu isian yang ditolak dilewati
            // saja: tidak boleh menghentikan sinkron seluruh team.
            if !x.deleted() && !matches!(self.mode, MergeMode::Recover { .. }) {
                if let Err(e) = x.check() {
                    self.rejected.push(format!(
                        "{} “{}” dilewati ({}): {}",
                        kind_name(T::KIND),
                        x.name(),
                        self.team_name,
                        reason(&e)
                    ));
                    continue;
                }
            }
            let mut x = x.clone();
            x.assign(self.team_id);
            let Some(i) = list.iter().position(|l| l.id() == x.id()) else {
                x.sanitize(None);
                match self.mode {
                    MergeMode::Recover { shift } if !x.deleted() => x.set_ts(x.ts() - shift),
                    _ => {}
                }
                list.push(x);
                continue;
            };
            let local = &list[i];
            if !owned_by_team(local.team(), local.proposed(), self.team_id) {
                // Bekas milik team lain yang sudah terhapus di sini, kini dibagikan lewat team ini. (Item pribadi yang
                // sudah dihapus pengelola tidak dihidupkan lagi oleh paket pengelola lain yang belum mengetahuinya.)
                let moved = local.team().is_some() && x.ts() >= local.ts();
                if !x.deleted() && local.deleted() && (moved || self.mode == MergeMode::Full) {
                    x.sanitize(None);
                    x.set_ts(x.ts().max(local.ts() + 1));
                    list[i] = x;
                } else if self.mode == MergeMode::Full
                    && !x
                        .origin()
                        .as_ref()
                        .is_some_and(|o| o.eq_ignore_ascii_case(&self.me))
                {
                    self.conflicts += 1;
                }
                continue;
            }
            let keep_local = match self.mode {
                MergeMode::Full => false,
                MergeMode::AsAdmin => local.ts() > x.ts(),
                MergeMode::AsMaster | MergeMode::Recover { .. } => local.ts() >= x.ts(),
            };
            if keep_local {
                continue;
            }
            x.sanitize(if self.mode == MergeMode::Full {
                None
            } else {
                Some(local)
            });
            // Admin tidak punya kredensial item yang dibagikan Ketua tanpa rahasia, jadi ia tidak bisa mengubahnya menjadi
            // "dengan rahasia": itu akan menyebarkan (atau menghapus) kredensial Ketua
            if self.mode == MergeMode::AsMaster && local.strips() && !x.has_credentials() {
                x.set_strips(true);
            }
            if x.strips() && !x.deleted() {
                x.keep_credentials(local);
            }
            if same_content(local, &x) {
                continue;
            }
            match self.mode {
                // Harus lebih baru dari versi lokal, supaya vault pribadi di perangkat lain tidak mengembalikan versi lama
                MergeMode::Full => x.set_ts(x.ts().max(local.ts() + 1)),
                MergeMode::Recover { shift } if !x.deleted() => {
                    x.set_ts((x.ts() - shift).max(local.ts() + 1))
                }
                _ => {}
            }
            list[i] = x;
        }
        for l in list.iter_mut().filter(|l| {
            !l.deleted() && l.team().as_deref() == Some(self.team_id) && !ids.contains(l.id())
        }) {
            let at = match &self.released {
                None => b.updated_at,
                Some(r) => match r.get(l.id()) {
                    // Item yang dikeluarkan Ketua pasti bukan data team lagi; editan Ketua yang lebih baru dari
                    // pengeluaran oleh Admin tetap dipertahankan
                    Some(&at) if self.mode == MergeMode::AsAdmin || l.ts() <= at => at,
                    _ => continue,
                },
            };
            l.set_deleted_at(at.max(l.ts() + 1)); // bukan jam sekarang: hasil hitung ulang harus selalu sama
        }
    }
}

/// Gabungkan aset (host, key, snippet, forward, database, koleksi API) dari paket `b` ke data team lokal. Tidak pernah
/// menyentuh `known_hosts`. Mengembalikan isian yang dilewati karena ditolak validasi.
fn merge_team_assets(
    d: &mut VaultData,
    team_id: &str,
    b: &TeamBundle,
    mode: MergeMode,
    released: Option<HashMap<String, i64>>,
) -> Vec<String> {
    let team = d.teams.iter().find(|t| !t.deleted && t.id == team_id);
    let mut m = Merge {
        team_id,
        team_name: team.map_or(&b.team_name, |t| &t.name).clone(),
        me: team
            .and_then(|t| t.member_login_id.clone())
            .unwrap_or_default(),
        mode,
        released,
        rejected: Vec::new(),
        conflicts: 0,
    };
    m.items::<Host>(d, b);
    m.items::<SshKey>(d, b);
    m.items::<Snippet>(d, b);
    m.items::<PortForward>(d, b);
    m.items::<DbConnection>(d, b);

    let mut api_changed = false;
    if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team_id) {
        // Antar-pengelola: koleksi API hanya diambil bila diubah sesudah perubahan terakhir di sini. Paket versi lama tidak
        // mencatat waktunya, jadi memakai waktu pembuatan paket.
        let at = if b.released.is_some() {
            b.api_shared_at
        } else {
            b.updated_at
        };
        if (mode == MergeMode::Full || at > t.api_shared_at)
            && t.api_shared_json != b.api_shared_json
        {
            t.api_shared_json = b.api_shared_json.clone();
            t.api_shared_at = at;
            t.touch(false);
            api_changed = true;
        }
    }
    if api_changed {
        mark_team_sync(d);
    }
    if m.conflicts > 0 {
        audit::record(
            "team.skip_conflict",
            team_id,
            &format!(
                "{} item team dilewati: ID sama dengan data pribadi",
                m.conflicts
            ),
            false,
        );
    }
    m.rejected
}

/// ID item di paket: semua yang disebut, atau hanya yang masih hidup.
fn bundle_ids(b: &TeamBundle, live_only: bool) -> HashSet<String> {
    fn add<T: TeamItem>(b: &TeamBundle, live_only: bool, out: &mut HashSet<String>) {
        out.extend(
            T::of(b)
                .iter()
                .filter(|x| !live_only || !x.deleted())
                .map(|x| x.id().to_string()),
        );
    }
    let mut ids = HashSet::new();
    add::<Host>(b, live_only, &mut ids);
    add::<SshKey>(b, live_only, &mut ids);
    add::<Snippet>(b, live_only, &mut ids);
    add::<PortForward>(b, live_only, &mut ids);
    add::<DbConnection>(b, live_only, &mut ids);
    ids
}

fn released_map(b: &TeamBundle) -> HashMap<String, i64> {
    b.released
        .iter()
        .flatten()
        .map(|r| (r.id.clone(), r.at))
        .collect()
}

/// Item yang dikeluarkan Admin dari team. Paket versi lama tidak mencatatnya: item yang sudah terbit jauh sebelum paket itu
/// dibuat, tetapi tidak disebut di sana, berarti dikeluarkan.
fn released_by_admin(ab: &TeamBundle, published: Option<&TeamBundle>) -> HashMap<String, i64> {
    if ab.released.is_some() {
        return released_map(ab);
    }
    let at = ab.updated_at.saturating_sub(MERGE_SKEW_MS);
    let Some(p) = published.filter(|p| at >= p.updated_at) else {
        return HashMap::new();
    };
    let known = bundle_ids(ab, false);
    bundle_ids(p, true)
        .into_iter()
        .filter(|id| !known.contains(id))
        .map(|id| (id, at))
        .collect()
}

/// Lengkapi paket pengelola dengan hal yang bergantung pada paket pengelola lain (`others`):
/// - `released`: item di `theirs` (masih disebut di sana sebagai data team) yang di sini sudah milik pribadi / team lain.
///   Asalnya harus sama: item pribadi yang kebetulan ber-ID sama (mis. usulan yang ditarik sebelum diterima) belum pernah
///   menjadi data team di sini, jadi tidak ada yang dikeluarkan.
/// - Dependensi, mis. jump host pribadi, yang di sana tercatat terhapus: waktunya harus lebih baru agar diterima kembali.
fn reconcile_bundle(
    b: &mut TeamBundle,
    d: &VaultData,
    others: &[&TeamBundle],
    theirs: &HashSet<String>,
) {
    fn one<T: TeamItem>(
        b: &mut TeamBundle,
        d: &VaultData,
        others: &[&TeamBundle],
        theirs: &HashSet<String>,
        out: &mut Vec<ReleasedItem>,
    ) {
        let mut gone: HashMap<&str, i64> = HashMap::new();
        for x in others.iter().flat_map(|o| T::of(o)).filter(|x| x.deleted()) {
            let at = gone.entry(x.id()).or_insert(x.ts());
            *at = x.ts().max(*at);
        }
        let mut foreign: HashMap<&str, i64> = T::list(d)
            .iter()
            .filter(|x| x.team().as_deref() != Some(b.team_id.as_str()))
            .map(|x| (x.id(), x.ts()))
            .collect();
        for x in T::of_mut(b).iter_mut().filter(|x| !x.deleted()) {
            if foreign.remove(x.id()).is_some() {
                if let Some(&at) = gone.get(x.id()).filter(|at| **at >= x.ts()) {
                    x.set_ts(at + 1);
                }
            }
        }
        let mut origins: HashMap<&str, Vec<&Option<String>>> = HashMap::new();
        for x in others
            .iter()
            .flat_map(|o| T::of(o))
            .filter(|x| !x.deleted())
        {
            origins.entry(x.id()).or_default().push(x.origin());
        }
        for x in T::list(d).iter().filter(|x| theirs.contains(x.id())) {
            if let Some(&at) = foreign
                .get(x.id())
                .filter(|_| origins.get(x.id()).is_none_or(|o| o.contains(&x.origin())))
            {
                out.push(ReleasedItem {
                    id: x.id().to_string(),
                    at,
                });
            }
        }
    }
    let mut out = Vec::new();
    one::<Host>(b, d, others, theirs, &mut out);
    one::<SshKey>(b, d, others, theirs, &mut out);
    one::<Snippet>(b, d, others, theirs, &mut out);
    one::<PortForward>(b, d, others, theirs, &mut out);
    one::<DbConnection>(b, d, others, theirs, &mut out);
    out.sort_by(|a, b| a.id.cmp(&b.id));
    b.released = Some(out);
}

/// Terapkan nama ketua, role, & direktori anggota dari paket Ketua. `promote == false`: kenaikan menjadi Admin ditunda
/// (aset paket belum diterapkan; Admin mengunggah seluruh datanya, jadi datanya harus sudah mutakhir). Penurunan role
/// selalu berlaku. Tidak berlaku bagi Ketua sendiri.
fn apply_team_meta(d: &mut VaultData, team_id: &str, bundle: &TeamBundle, promote: bool) -> bool {
    let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team_id) else {
        return false;
    };
    if t.role == TeamRole::Master {
        return false;
    }
    let mut changed = false;
    if !bundle.master_display.is_empty() && t.master_display != bundle.master_display {
        t.master_display = bundle.master_display.clone();
        changed = true;
    }
    let my_login = t.member_login_id.clone().unwrap_or_default();
    let is_admin = !my_login.is_empty()
        && bundle
            .admin_logins
            .iter()
            .any(|l| l.eq_ignore_ascii_case(&my_login));
    let next_role = if is_admin {
        TeamRole::Admin
    } else {
        TeamRole::Member
    };
    if t.role != next_role && (promote || next_role == TeamRole::Member) {
        t.role = next_role;
        changed = true;
    }
    if !bundle.member_directory.is_empty() {
        let mut next_members: Vec<TeamMemberRecord> = bundle
            .member_directory
            .iter()
            .cloned()
            .map(|e| TeamMemberRecord {
                login: e.login,
                display_name: e.display_name,
                email: e.email,
                role: e.role,
                status: e.status,
                ed25519_pk: e.ed25519_pk,
                x25519_pk: e.x25519_pk,
                share_id: None,
                invite_key_check: None,
                invited_at: e.invited_at,
                joined_at: e.joined_at,
            })
            .collect();
        // Admin: anggota yang sudah ia keluarkan tetap tampil "dikeluarkan" sampai Ketua mengeksekusinya. Undangan yang lebih
        // baru dari yang ia keluarkan berarti permintaannya sudah selesai.
        let known: HashMap<String, i64> = t
            .members
            .iter()
            .map(|m| (m.login.to_lowercase(), m.invited_at))
            .collect();
        t.pending_removals.retain(|l| {
            next_members.iter().any(|m| {
                m.login.eq_ignore_ascii_case(l)
                    && m.status != TeamMemberStatus::Removed
                    && known
                        .get(&l.to_lowercase())
                        .is_none_or(|at| m.invited_at <= *at)
            })
        });
        for m in next_members.iter_mut() {
            if t.pending_removals
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&m.login))
            {
                m.status = TeamMemberStatus::Removed;
            }
        }
        if t.members != next_members {
            t.members = next_members;
            changed = true;
        }
    }
    if changed {
        t.touch(false);
    }
    changed
}

fn diff_items<T: TeamItem>(
    before: &VaultData,
    after: &VaultData,
    team_id: &str,
    out: &mut Vec<(TeamChangeItem, String)>,
) {
    let old: HashMap<&str, &T> = T::list(before).iter().map(|x| (x.id(), x)).collect();
    for x in T::list(after)
        .iter()
        .filter(|x| x.team().as_deref() == Some(team_id))
    {
        let change = match old.get(x.id()) {
            Some(o) if same_content(*o, x) => continue,
            Some(o) if !o.deleted() && x.deleted() => TeamChangeKind::Removed,
            Some(o) if !o.deleted() => TeamChangeKind::Updated,
            _ if x.deleted() => continue,
            _ => TeamChangeKind::Added,
        };
        let digest = if x.deleted() {
            String::new()
        } else {
            let mut c = x.clone();
            c.set_ts(0);
            crypto::hex(&Sha256::digest(serde_json::to_vec(&c).unwrap_or_default()))
        };
        out.push((
            TeamChangeItem {
                kind: T::KIND,
                record_id: x.id().to_string(),
                label: x.name(),
                change,
            },
            digest,
        ));
    }
}

fn diff_all_items(
    before: &VaultData,
    after: &VaultData,
    team_id: &str,
) -> Vec<(TeamChangeItem, String)> {
    let mut items = Vec::new();
    diff_items::<Host>(before, after, team_id, &mut items);
    diff_items::<SshKey>(before, after, team_id, &mut items);
    diff_items::<Snippet>(before, after, team_id, &mut items);
    diff_items::<PortForward>(before, after, team_id, &mut items);
    diff_items::<DbConnection>(before, after, team_id, &mut items);
    items
}

/// Aset team yang berbeda antara dua keadaan vault; `None` bila tidak ada (waktu ubah & data anggota diabaikan).
fn diff_team_assets(
    before: &VaultData,
    after: &VaultData,
    team_id: &str,
) -> Option<TeamAssetChanges> {
    let items = diff_all_items(before, after, team_id);
    let find = |d: &VaultData| {
        d.teams
            .iter()
            .find(|t| !t.deleted && t.id == team_id)
            .cloned()
    };
    let team = find(after)?;
    let api_changed = find(before).is_some_and(|t| t.api_shared_json != team.api_shared_json);
    if items.is_empty() && !api_changed {
        return None;
    }
    let mut parts: Vec<String> = items
        .iter()
        .map(|(i, dg)| format!("{:?}|{}|{:?}|{dg}", i.kind, i.record_id, i.change))
        .collect();
    parts.sort();
    if api_changed {
        parts.push(format!(
            "api|{}",
            team.api_shared_json.as_deref().unwrap_or_default()
        ));
    }
    Some(TeamAssetChanges {
        team_id: team_id.to_string(),
        team_name: team.name,
        from_admin: team.role == TeamRole::Master,
        items: items.into_iter().map(|(i, _)| i).collect(),
        api_changed,
        fingerprint: crypto::hex(&Sha256::digest(parts.join("\n").as_bytes())),
    })
}

/// Keadaan vault Ketua bila semua pembaruan Admin diterapkan, dihitung di salinan, beserta isian yang dilewati.
/// `published` = isi `data.goshell` yang terakhir diterbitkan: pembaruan Admin yang belum diterapkan Ketua tetap ada di sana
/// walau Admin-nya sudah tidak terjangkau, jadi tidak boleh hilang saat paket baru dibuat.
fn stage_for_master(
    d: &VaultData,
    team_id: &str,
    admin: &[TeamBundle],
    published: Option<&TeamBundle>,
    shift: i64,
) -> (VaultData, Vec<String>) {
    let mut staged = d.clone();
    let mut rejected = Vec::new();
    if let Some(p) = published {
        rejected.extend(merge_team_assets(
            &mut staged,
            team_id,
            p,
            MergeMode::Recover { shift },
            Some(HashMap::new()),
        ));
    }
    for ab in admin {
        rejected.extend(merge_team_assets(
            &mut staged,
            team_id,
            ab,
            MergeMode::AsMaster,
            Some(released_by_admin(ab, published)),
        ));
    }
    rejected.sort();
    rejected.dedup();
    (staged, rejected)
}

/// Apakah permintaan Admin mengeluarkan `login` masih mengenai undangan yang sekarang? Paket Admin tetap ada di server setelah
/// permintaannya dijalankan, jadi tidak boleh mengeluarkan orang yang sama ketika Ketua mengundangnya lagi.
fn is_current_request(team: &TeamMembership, request: &TeamBundle, login: &str) -> bool {
    let Some(m) = team
        .members
        .iter()
        .find(|m| m.login.eq_ignore_ascii_case(login))
    else {
        return false;
    };
    let asked = request
        .member_directory
        .iter()
        .find(|e| e.login.eq_ignore_ascii_case(login) && e.status == TeamMemberStatus::Removed);
    match asked {
        Some(e) => e.invited_at == m.invited_at,
        None => request.updated_at >= m.invited_at, // versi lama tidak mencatat undangannya
    }
}

/// Kumpulkan daftar usulan & data member untuk satu team (dipakai halaman Team di sisi master).
fn collect_proposals(team: &TeamMembership) -> Vec<TeamProposalItem> {
    let mut out = Vec::new();
    let review_of = |member: &str, kind: TeamRecordKind, id: &str| -> TeamReviewDecision {
        team.reviews
            .iter()
            .filter(|r| {
                r.member_login.eq_ignore_ascii_case(member) && r.kind == kind && r.record_id == id
            })
            .max_by_key(|r| r.decided_at)
            .map(|r| r.decision)
            .unwrap_or(TeamReviewDecision::Pending)
    };
    for snap in &team.member_snapshots {
        let m = &snap.member_login;
        for h in snap.bundle.hosts.iter().filter(|x| !x.deleted) {
            let dec = review_of(m, TeamRecordKind::Host, &h.id);
            out.push(TeamProposalItem {
                team_id: team.id.clone(),
                member_login: m.clone(),
                kind: TeamRecordKind::Host,
                record_id: h.id.clone(),
                label: if h.label.is_empty() {
                    h.hostname.clone()
                } else {
                    h.label.clone()
                },
                summary: format!("{}@{}:{}", h.username, h.hostname, h.port),
                has_secrets: h.password.is_some()
                    || h.key_id.is_some()
                    || h.proxy.as_ref().is_some_and(|p| p.password.is_some()),
                updated_at: h.updated_at,
                decision: dec,
            });
        }
        for k in snap.bundle.keys.iter().filter(|x| !x.deleted) {
            let dec = review_of(m, TeamRecordKind::SshKey, &k.id);
            out.push(TeamProposalItem {
                team_id: team.id.clone(),
                member_login: m.clone(),
                kind: TeamRecordKind::SshKey,
                record_id: k.id.clone(),
                label: k.label.clone(),
                summary: format!("{} · {}", k.key_type, k.fingerprint),
                has_secrets: !k.private_key.is_empty(),
                updated_at: k.updated_at,
                decision: dec,
            });
        }
        for s in snap.bundle.snippets.iter().filter(|x| !x.deleted) {
            let dec = review_of(m, TeamRecordKind::Snippet, &s.id);
            out.push(TeamProposalItem {
                team_id: team.id.clone(),
                member_login: m.clone(),
                kind: TeamRecordKind::Snippet,
                record_id: s.id.clone(),
                label: s.label.clone(),
                summary: s.command.chars().take(60).collect(),
                has_secrets: false,
                updated_at: s.updated_at,
                decision: dec,
            });
        }
        for f in snap.bundle.forwards.iter().filter(|x| !x.deleted) {
            let dec = review_of(m, TeamRecordKind::PortForward, &f.id);
            out.push(TeamProposalItem {
                team_id: team.id.clone(),
                member_login: m.clone(),
                kind: TeamRecordKind::PortForward,
                record_id: f.id.clone(),
                label: f.label.clone(),
                summary: format!(
                    "{}:{} → {}:{}",
                    f.bind_address, f.bind_port, f.dest_host, f.dest_port
                ),
                has_secrets: false,
                updated_at: f.updated_at,
                decision: dec,
            });
        }
        for c in snap.bundle.databases.iter().filter(|x| !x.deleted) {
            let dec = review_of(m, TeamRecordKind::Database, &c.id);
            out.push(TeamProposalItem {
                team_id: team.id.clone(),
                member_login: m.clone(),
                kind: TeamRecordKind::Database,
                record_id: c.id.clone(),
                label: c.label.clone(),
                summary: format!(
                    "{:?} · {}:{}",
                    c.engine,
                    split_uri_password(&c.host).map_or_else(|| c.host.clone(), |(uri, _)| uri),
                    c.port
                ),
                has_secrets: db_has_password(c),
                updated_at: c.updated_at,
                decision: dec,
            });
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

fn summarize_team(t: &TeamMembership) -> TeamSummary {
    let props = collect_proposals(t);
    let pending = props
        .iter()
        .filter(|p| p.decision == TeamReviewDecision::Pending)
        .count() as u32;
    let kept = props
        .iter()
        .filter(|p| p.decision == TeamReviewDecision::KeepMember)
        .count() as u32;
    let member_count = t
        .members
        .iter()
        .filter(|m| m.status != TeamMemberStatus::Removed)
        .count() as u32;
    TeamSummary {
        id: t.id.clone(),
        name: t.name.clone(),
        role: t.role,
        provider: t.provider.clone(),
        server: t.server.clone(),
        master_login: t.master_login.clone(),
        master_display: if t.master_display.is_empty() {
            t.master_login.clone()
        } else {
            t.master_display.clone()
        },
        epoch: t.epoch,
        member_count,
        pending_proposals: pending,
        kept_member_items: kept,
    }
}

/// Cek apakah record ini adalah data team yang bersifat baca-saja untuk akun ini (peran Member).
pub(crate) fn is_member_readonly(d: &VaultData, team_id: Option<&str>) -> bool {
    let Some(tid) = team_id else { return false };
    d.teams
        .iter()
        .any(|t| !t.deleted && t.id == tid && t.role == TeamRole::Member)
}

fn ensure_identity(d: &mut VaultData) -> TeamIdentity {
    // Tingkat fitur, BUKAN `VAULT_SCHEMA` (fase A schema 4: dibaca tapi belum pernah ditulis — doc `VAULT_SCHEMA`).
    d.schema = d.schema.max(crate::model::SCHEMA_TEAM);
    if let Some(id) = d.team_identity.clone() {
        return id;
    }
    let id = TeamIdentity::generate();
    d.team_identity = Some(id.clone());
    id
}

/// Kredensial yang ikut terbagi ke anggota lewat paket ini, termasuk host dependensi (jump host, host tunnel DB/forward) dan
/// SSH key yang ikut otomatis. Item bertanda strip_secrets sudah dikosongkan kredensialnya oleh build_master_bundle.
fn exposed_credentials(b: &TeamBundle) -> Vec<String> {
    let mut list = Vec::new();
    for h in b.hosts.iter().filter(|x| !x.deleted) {
        if h.password.is_some() || h.proxy.as_ref().is_some_and(|p| p.password.is_some()) {
            let name = if h.label.is_empty() {
                &h.hostname
            } else {
                &h.label
            };
            list.push(format!("Host: {name} ({}@{})", h.username, h.hostname));
        }
    }
    for k in b.keys.iter().filter(|x| !x.deleted) {
        if !k.private_key.is_empty() {
            list.push(format!("SSH Key: {} ({})", k.label, k.fingerprint));
        }
    }
    for c in b.databases.iter().filter(|x| !x.deleted) {
        if db_has_password(c) {
            let host = split_uri_password(&c.host).map_or_else(|| c.host.clone(), |(uri, _)| uri);
            list.push(format!("Database: {} ({host}:{})", c.label, c.port));
        }
    }
    list
}

/// Hapus semua data team dari vault perangkat ini (keluar / akses dicabut): item team ditandai terhapus (kredensialnya
/// ikut dibuang saat disimpan), usulan ke team dibatalkan, dan kunci team dilupakan. Mengembalikan jumlah item team.
fn purge_team_local(d: &mut VaultData, team_id: &str) -> usize {
    let mut n = 0usize;
    macro_rules! purge {
        ($v:expr) => {
            for x in $v.iter_mut() {
                let deleted = x.deleted;
                if x.team_id.as_deref() == Some(team_id) {
                    if !deleted {
                        n += 1;
                        x.touch(true);
                    }
                } else if x.proposed_team_id.as_deref() == Some(team_id) {
                    x.proposed_team_id = None;
                    x.touch(deleted);
                }
            }
        };
    }
    purge!(d.hosts);
    purge!(d.keys);
    purge!(d.snippets);
    purge!(d.forwards);
    purge!(d.databases);
    forget_team(d, team_id);
    n
}

/// Tandai team terhapus. Kunci, usulan anggota, dan koleksi API tidak perlu ikut tersimpan di tombstone-nya.
fn forget_team(d: &mut VaultData, team_id: &str) {
    if let Some(t) = d.teams.iter_mut().find(|x| x.id == team_id) {
        t.team_key.clear();
        t.prev_team_keys.clear();
        t.member_snapshots.clear();
        t.api_shared_json = None;
        t.pending_removals.clear();
        t.missing_share_syncs = 0;
        t.touch(true);
    }
}

/// Masukkan item usulan anggota ke data team. ID-nya dibuat pengusul, jadi tidak boleh menimpa data lain di vault ini.
fn put_proposed<T: TeamItem>(
    d: &mut VaultData,
    team_id: &str,
    member: &str,
    mut x: T,
    strip_secrets: bool,
) -> Result<(), CoreError> {
    x.check()?;
    x.assign(team_id);
    x.set_origin(member);
    if matches!(
        T::KIND,
        TeamRecordKind::Host | TeamRecordKind::SshKey | TeamRecordKind::Database
    ) {
        x.set_strips(strip_secrets);
    }
    let list = T::list_mut(d);
    match list.iter_mut().find(|l| l.id() == x.id()) {
        Some(l) => {
            let same_proposal = l.team().as_deref() == Some(team_id)
                && l.origin()
                    .as_ref()
                    .is_some_and(|o| o.eq_ignore_ascii_case(member));
            if !l.deleted() && !same_proposal {
                return Err(CoreError::Invalid {
                    msg: format!(
                        "{} “{}” ber-ID sama dengan data lain di vault Anda, jadi tidak bisa diintegrasikan. Minta {member} menduplikat item itu lalu mengusulkan salinannya.",
                        kind_name(T::KIND),
                        x.name()
                    ),
                });
            }
            x.set_ts(l.ts());
            x.touch(false);
            *l = x;
        }
        None => {
            x.touch(false);
            list.push(x);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- API Sinkron (lokal) pada Vault

impl Vault {
    /// Daftar semua team aktif (sebagai master maupun member).
    pub fn teams(&self) -> Vec<TeamSummary> {
        self.read_data(|d| {
            let mut v: Vec<TeamSummary> = d
                .teams
                .iter()
                .filter(|t| !t.deleted)
                .map(summarize_team)
                .collect();
            v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            v
        })
    }

    /// Daftar member pada satu team.
    pub fn team_members(&self, team_id: String) -> Vec<TeamMemberInfo> {
        self.read_data(|d| {
            d.teams
                .iter()
                .find(|t| !t.deleted && t.id == team_id)
                .map(|t| {
                    t.members
                        .iter()
                        .filter(|m| m.status != TeamMemberStatus::Removed)
                        .map(|m| TeamMemberInfo {
                            login: m.login.clone(),
                            display_name: m.display_name.clone(),
                            email: m.email.clone(),
                            role: m.role,
                            status: m.status,
                            fingerprint: pk_fingerprint(&m.ed25519_pk),
                            invited_at: m.invited_at,
                            joined_at: m.joined_at,
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// Tetapkan peran anggota (Admin ↔ Anggota). **Hanya Ketua Tim (Master)** yang berwenang.
    pub fn team_set_member_role(
        &self,
        team_id: String,
        member_login: String,
        role: TeamRole,
    ) -> Result<(), CoreError> {
        if role == TeamRole::Master {
            return Err(CoreError::Invalid {
                msg: "Peran Ketua Tim tidak dapat ditetapkan lewat ubah peran".into(),
            });
        }
        self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role == TeamRole::Master)
                .ok_or_else(|| CoreError::Invalid {
                    msg: "Hanya Ketua Tim yang dapat menetapkan peran Admin".into(),
                })?;
            let m = t
                .members
                .iter_mut()
                .find(|m| {
                    m.login.eq_ignore_ascii_case(&member_login)
                        && m.status != TeamMemberStatus::Removed
                })
                .ok_or(CoreError::NotFound)?;
            if m.status != TeamMemberStatus::Active {
                return Err(CoreError::Invalid {
                    msg: "Anggota harus berstatus Aktif sebelum dijadikan Admin".into(),
                });
            }
            m.role = role;
            t.last_pushed_hash = None;
            t.touch(false);
            Ok(())
        })?;
        audit::record(
            "team.role",
            &member_login,
            &format!(
                "team={team_id} role={}",
                if role == TeamRole::Admin {
                    "admin"
                } else {
                    "member"
                }
            ),
            true,
        );
        Ok(())
    }

    /// Daftar semua usulan & data member pada satu team (Pending, Integrated, maupun KeepMember baca-saja).
    pub fn team_proposals(&self, team_id: String) -> Vec<TeamProposalItem> {
        self.read_data(|d| {
            d.teams
                .iter()
                .find(|t| !t.deleted && t.id == team_id)
                .map(collect_proposals)
                .unwrap_or_default()
        })
    }

    /// Atur kepemilikan/usulan team pada satu record:
    /// - Master: dapat menetapkan `team_id = Some(tid)` + `strip_secrets` (atau `None` untuk kembali pribadi).
    /// - Member: dapat menetapkan `proposed_team_id = Some(tid)` ("Usulkan ke team") atau `None` ("Pribadi saja")
    ///   pada record pribadinya sendiri.
    pub fn team_set_record_scope(
        &self,
        kind: TeamRecordKind,
        record_id: String,
        team_id: Option<String>,
        proposed_team_id: Option<String>,
        strip_secrets: bool,
    ) -> Result<(), CoreError> {
        self.mutate(|d| {
            if let Some(tid) = &team_id {
                let can_manage = d
                    .teams
                    .iter()
                    .any(|t| !t.deleted && t.id == *tid && t.role.can_manage());
                if !can_manage {
                    return Err(CoreError::Invalid {
                        msg: "Hanya Ketua Tim atau Admin yang dapat memasukkan item ke data team"
                            .into(),
                    });
                }
            }
            if let Some(pid) = &proposed_team_id {
                let is_member = d
                    .teams
                    .iter()
                    .any(|t| !t.deleted && t.id == *pid && t.role == TeamRole::Member);
                if !is_member {
                    return Err(CoreError::Invalid {
                        msg: "Hanya anggota team yang dapat mengusulkan item ke team".into(),
                    });
                }
            }
            macro_rules! apply_scope {
                ($list:expr) => {{
                    let cur_tid = $list
                        .iter()
                        .find(|x| !x.deleted && x.id == record_id)
                        .ok_or(CoreError::NotFound)?
                        .team_id
                        .clone();
                    if is_member_readonly(d, cur_tid.as_deref()) {
                        return Err(CoreError::Invalid {
                            msg: "Item milik team bersifat baca-saja untuk anggota".into(),
                        });
                    }
                    let item = $list
                        .iter_mut()
                        .find(|x| !x.deleted && x.id == record_id)
                        .ok_or(CoreError::NotFound)?;
                    item.team_id = team_id;
                    item.proposed_team_id = if item.team_id.is_some() {
                        None
                    } else {
                        proposed_team_id
                    };
                    item.strip_secrets = strip_secrets;
                    item.touch(false);
                    check_shared(item)?;
                }};
            }
            match kind {
                TeamRecordKind::Host => apply_scope!(d.hosts),
                TeamRecordKind::SshKey => apply_scope!(d.keys),
                TeamRecordKind::Snippet => apply_scope!(d.snippets),
                TeamRecordKind::PortForward => apply_scope!(d.forwards),
                TeamRecordKind::Database => apply_scope!(d.databases),
            }
            Ok(())
        })
    }

    /// Terapkan perubahan aset team secara massal dalam satu kali penyimpanan vault (khusus ketua team).
    pub fn team_apply_asset_updates(
        &self,
        team_id: String,
        updates: Vec<TeamAssetUpdate>,
    ) -> Result<u32, CoreError> {
        let count = self.mutate(|d| {
            let can_manage = d.teams.iter().any(|t| !t.deleted && t.id == team_id && t.role.can_manage());
            if !can_manage {
                return Err(CoreError::Invalid { msg: "Hanya Ketua Tim atau Admin yang dapat mengelola aset team".into() });
            }
            let mut changed = 0u32;
            for u in updates {
                let new_tid = if u.in_team { Some(team_id.clone()) } else { None };
                macro_rules! apply_one {
                    ($list:expr) => {{
                        let cur_tid = $list.iter().find(|x| !x.deleted && x.id == u.record_id).and_then(|x| x.team_id.clone());
                        if is_member_readonly(d, cur_tid.as_deref()) {
                            continue;
                        }
                        // Mengeluarkan dari team ini tidak menyentuh item pribadi maupun milik team lain
                        if !u.in_team && cur_tid.as_deref() != Some(team_id.as_str()) {
                            continue;
                        }
                        if let Some(item) = $list.iter_mut().find(|x| !x.deleted && x.id == u.record_id) {
                            let new_strip = if u.in_team { u.strip_secrets } else { false };
                            if item.team_id != new_tid || item.strip_secrets != new_strip {
                                item.team_id = new_tid;
                                if item.team_id.is_some() {
                                    item.proposed_team_id = None;
                                }
                                item.strip_secrets = new_strip;
                                item.touch(false);
                                check_shared(item)?;
                                changed += 1;
                            }
                        }
                    }};
                }
                match u.kind {
                    TeamRecordKind::Host => apply_one!(d.hosts),
                    TeamRecordKind::SshKey => apply_one!(d.keys),
                    TeamRecordKind::Snippet => apply_one!(d.snippets),
                    TeamRecordKind::PortForward => apply_one!(d.forwards),
                    TeamRecordKind::Database => apply_one!(d.databases),
                }
            }
            Ok(changed)
        })?;
        if count > 0 {
            audit::record(
                "team.assets",
                &team_id,
                &format!("{count} aset diperbarui"),
                true,
            );
        }
        Ok(count)
    }

    /// Duplikat satu record team menjadi salinan pribadi (agar member dapat memodifikasi versinya sendiri).
    pub fn team_duplicate_as_personal(
        &self,
        kind: TeamRecordKind,
        record_id: String,
    ) -> Result<String, CoreError> {
        self.mutate(|d| {
            let new_id = uuid::Uuid::new_v4().to_string();
            macro_rules! dup {
                ($list:expr) => {{
                    let mut copy = $list
                        .iter()
                        .find(|x| !x.deleted && x.id == record_id)
                        .ok_or(CoreError::NotFound)?
                        .clone();
                    copy.id = new_id.clone();
                    copy.team_id = None;
                    copy.proposed_team_id = None;
                    copy.origin = None;
                    copy.strip_secrets = false;
                    copy.touch(false);
                    $list.push(copy);
                }};
            }
            match kind {
                TeamRecordKind::Host => dup!(d.hosts),
                TeamRecordKind::SshKey => dup!(d.keys),
                TeamRecordKind::Snippet => dup!(d.snippets),
                TeamRecordKind::PortForward => dup!(d.forwards),
                TeamRecordKind::Database => dup!(d.databases),
            }
            Ok(new_id)
        })
    }

    /// Keputusan master atas usulan member:
    /// - `integrate = true`: salin ke data team (tersebar ke semua member pada sync berikutnya).
    /// - `integrate = false`: biarkan milik member saja (tetap terlihat baca-saja di Data Member).
    pub fn team_decide_proposal(
        &self,
        team_id: String,
        member_login: String,
        kind: TeamRecordKind,
        record_id: String,
        integrate: bool,
        strip_secrets: bool,
    ) -> Result<(), CoreError> {
        let label = self.mutate(|d| {
            let t_idx = d
                .teams
                .iter()
                .position(|t| !t.deleted && t.id == team_id && t.role.can_manage())
                .ok_or(CoreError::NotFound)?;
            let snap = d.teams[t_idx]
                .member_snapshots
                .iter()
                .find(|s| s.member_login.eq_ignore_ascii_case(&member_login))
                .ok_or(CoreError::NotFound)?
                .clone();

            // SSH key yang dipakai host usulan ikut diintegrasikan. Key yang sama persis di vault ini dipakai apa adanya.
            if integrate && kind == TeamRecordKind::Host {
                let host = snap
                    .bundle
                    .hosts
                    .iter()
                    .find(|x| x.id == record_id)
                    .ok_or(CoreError::NotFound)?;
                let key = snap
                    .bundle
                    .keys
                    .iter()
                    .find(|k| host.key_id.as_deref() == Some(k.id.as_str()) && !k.deleted);
                if let Some(key) = key {
                    let from_here = |k: &SshKey| {
                        k.team_id.as_deref() == Some(team_id.as_str())
                            && k.origin
                                .as_ref()
                                .is_some_and(|o| o.eq_ignore_ascii_case(&member_login))
                    };
                    let known = d.keys.iter().any(|k| {
                        !k.deleted
                            && k.id == key.id
                            && k.fingerprint == key.fingerprint
                            && !from_here(k)
                    });
                    if !known {
                        put_proposed(d, &team_id, &member_login, key.clone(), strip_secrets)?;
                    }
                }
            }
            macro_rules! decide {
                ($t:ty) => {{
                    let item = <$t as TeamItem>::of(&snap.bundle)
                        .iter()
                        .find(|x| x.id == record_id && !x.deleted)
                        .cloned();
                    let info = item.as_ref().map(|x| (x.name(), x.updated_at));
                    if integrate {
                        put_proposed(
                            d,
                            &team_id,
                            &member_login,
                            item.ok_or(CoreError::NotFound)?,
                            strip_secrets,
                        )?;
                    }
                    info
                }};
            }
            let info = match kind {
                TeamRecordKind::Host => decide!(Host),
                TeamRecordKind::SshKey => decide!(SshKey),
                TeamRecordKind::Snippet => decide!(Snippet),
                TeamRecordKind::PortForward => decide!(PortForward),
                TeamRecordKind::Database => decide!(DbConnection),
            };
            // Untuk dicatat di keputusan & audit
            let (item_label, rec_updated) = info.unwrap_or_else(|| (record_id.clone(), now_ms()));

            let t = &mut d.teams[t_idx];
            t.reviews.retain(|r| {
                !(r.member_login.eq_ignore_ascii_case(&member_login)
                    && r.kind == kind
                    && r.record_id == record_id)
            });
            t.reviews.push(TeamReviewRecord {
                record_id,
                member_login: member_login.clone(),
                kind,
                record_updated_at: rec_updated,
                decision: if integrate {
                    TeamReviewDecision::Integrated
                } else {
                    TeamReviewDecision::KeepMember
                },
                decided_at: now_ms(),
            });
            t.touch(false);
            Ok(item_label)
        })?;
        audit::record(
            if integrate {
                "team.integrate"
            } else {
                "team.keep_member"
            },
            &member_login,
            &format!("{label} (tanpa_rahasia={strip_secrets})"),
            true,
        );
        Ok(())
    }

    /// Tetapkan atau hapus koleksi API Client bersama untuk satu team (khusus ketua team).
    pub fn team_set_api_shared(
        &self,
        team_id: String,
        json: Option<String>,
    ) -> Result<(), CoreError> {
        self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role.can_manage())
                .ok_or_else(|| CoreError::Invalid {
                    msg: "Hanya Ketua Tim atau Admin yang dapat membagikan koleksi API".into(),
                })?;
            t.api_shared_json = json.filter(|s| !s.trim().is_empty());
            t.api_shared_at = next_ts(t.api_shared_at);
            t.last_pushed_hash = None;
            t.touch(false);
            mark_team_sync(d);
            Ok(())
        })?;
        audit::record(
            "team.api_share",
            &team_id,
            "koleksi API bersama diperbarui",
            true,
        );
        Ok(())
    }

    /// Ambil semua koleksi API Client bersama dari seluruh team aktif (ketua maupun anggota).
    pub fn team_api_bundles(&self) -> Vec<TeamApiBundle> {
        self.read_data(|d| {
            d.teams
                .iter()
                .filter(|t| !t.deleted)
                .filter_map(|t| {
                    let json = t
                        .api_shared_json
                        .as_ref()
                        .filter(|s| !s.trim().is_empty())?;
                    Some(TeamApiBundle {
                        team_id: t.id.clone(),
                        team_name: t.name.clone(),
                        is_master: t.role.can_manage(),
                        json: json.clone(),
                    })
                })
                .collect()
        })
    }
}

fn upsert_by_id<T: Record>(list: &mut Vec<T>, item: T) {
    if let Some(slot) = list.iter_mut().find(|x| x.id() == item.id()) {
        *slot = item;
    } else {
        list.push(item);
    }
}

// ---------------------------------------------------------------- API Asinkron (Nextcloud) pada Vault

impl Vault {
    /// Buat team baru di Nextcloud (akun ini menjadi Master). Folder & data awalnya dibuat di server lebih dulu: team tanpa
    /// folder tidak akan pernah bisa disinkronkan.
    pub async fn team_create(
        self: Arc<Self>,
        name: String,
        account: NextcloudAccount,
    ) -> Result<TeamSummary, CoreError> {
        let _ops = self.team_ops.lock().await;
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(CoreError::Invalid {
                msg: "Nama team tidak boleh kosong".into(),
            });
        }
        let team_id = uuid::Uuid::new_v4().to_string();
        let folder_name = format!("goshell-team-{}", short_id(&team_id));
        let team_key: [u8; 32] = crypto::random();
        let master_display = match crate::sync::nextcloud_user_profile(account.clone()).await {
            Ok(p) => format_user_display(&account.login_name, &p.display_name, &p.email),
            Err(_) => account.login_name.clone(),
        };
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        let mut team = TeamMembership {
            id: team_id,
            name: name.clone(),
            role: TeamRole::Master,
            provider: "nextcloud".into(),
            server: account.server.clone(),
            master_login: account.login_name.clone(),
            master_display,
            master_ed25519_pk: identity.ed25519_pk_hex()?,
            master_x25519_pk: identity.x25519_pk_hex()?,
            epoch: 1,
            team_key: crypto::hex(&team_key),
            prev_team_keys: Vec::new(),
            folder_name: folder_name.clone(),
            outbox_share_id: None,
            member_login_id: None,
            members: Vec::new(),
            reviews: Vec::new(),
            member_snapshots: Vec::new(),
            pending_removals: Vec::new(),
            missing_share_syncs: 0,
            api_shared_at: 0,
            last_pushed_hash: None,
            api_shared_json: None,
            updated_at: now_ms(),
            deleted: false,
        };
        let bundle = build_master_bundle(&VaultData::default(), &team);
        team.last_pushed_hash = Some(bundle_hash(&bundle));

        let mut created = self
            .publish_team(&team, &identity, &account, &bundle, true)
            .await;
        if created.is_ok() {
            created = self.mutate(|d| {
                d.teams.push(team.clone());
                Ok(())
            });
        }
        if let Err(e) = created {
            let _ = nc_delete(&account, &format!("GoShell/teams/{folder_name}")).await;
            return Err(e);
        }
        audit::record(
            "team.create",
            &name,
            &format!("id={} server={}", team.id, account.server),
            true,
        );
        Ok(summarize_team(&team))
    }

    /// Undang akun Nextcloud lain sebagai member (menerima username Nextcloud maupun email terdaftar di server).
    /// Mengembalikan kode undangan sekali pakai untuk disampaikan master secara langsung di luar aplikasi.
    /// Hanya Ketua: folder team ada di akunnya, dan hanya ia yang memegang kunci tanda tangan data team.
    pub async fn team_invite(
        self: Arc<Self>,
        team_id: String,
        member_login: String,
        account: NextcloudAccount,
    ) -> Result<TeamInviteResult, CoreError> {
        let _ops = self.team_ops.lock().await;
        let input = member_login.trim().to_string();
        if input.is_empty() {
            return Err(CoreError::Invalid {
                msg: "Username atau email Nextcloud member tidak boleh kosong".into(),
            });
        }
        let team = self.find_team(&team_id).ok_or(CoreError::NotFound)?;
        if team.role != TeamRole::Master {
            return Err(CoreError::Invalid {
                msg: "Hanya Ketua Tim yang dapat mengundang anggota".into(),
            });
        }
        let resolved = ocs_resolve_user(&account, &input).await?;
        let member_login = resolved.login.clone();
        if member_login.eq_ignore_ascii_case(&account.login_name)
            || member_login.eq_ignore_ascii_case(&team.master_login)
        {
            return Err(CoreError::Invalid {
                msg: "Tidak dapat mengundang akun sendiri".into(),
            });
        }
        // Mengundang ulang anggota aktif menurunkannya menjadi "menunggu" dan memutus aksesnya
        let is_active = |t: &TeamMembership| {
            t.members.iter().any(|m| {
                m.login.eq_ignore_ascii_case(&member_login) && m.status == TeamMemberStatus::Active
            })
        };
        let already = || CoreError::Invalid {
            msg: format!("{member_login} sudah menjadi anggota aktif team ini"),
        };
        if is_active(&team) {
            return Err(already());
        }

        let invite_code = generate_invite_code();
        let norm_code = normalize_invite_code(&invite_code);
        let header = Header {
            kdf: DEFAULT_KDF,
            salt: crypto::random(),
        };
        let invite_key = crypto::derive_key(&norm_code, &header)?;
        let mac_key = derive_join_mac_key(&invite_key);

        let payload = InvitePayload {
            team_id: team.id.clone(),
            team_name: team.name.clone(),
            master_login: team.master_login.clone(),
            master_display: team.master_display.clone(),
            invited_login: member_login.clone(),
            server: team.server.clone(),
            folder_name: team.folder_name.clone(),
            master_ed25519_pk: team.master_ed25519_pk.clone(),
            master_x25519_pk: team.master_x25519_pk.clone(),
            epoch: team.epoch,
            team_key: team.team_key.clone(),
        };
        let blob = crypto::seal(
            &invite_key,
            &header,
            &Zeroizing::new(serde_json::to_vec(&payload)?),
        );

        // Isi yang sudah terbit dibiarkan: bisa memuat pembaruan Admin yang belum diterapkan Ketua. Diterbitkan ulang hanya
        // bila belum ada, atau masih disegel dengan kunci lama (rotasi kunci yang terputus).
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        match self.fetch_published(&team, &account).await? {
            Some((_, epoch)) if epoch == team.epoch => {}
            Some((b, _)) => {
                self.publish_team(
                    &team,
                    &identity,
                    &account,
                    &TeamBundle {
                        epoch: team.epoch,
                        ..b
                    },
                    true,
                )
                .await?
            }
            None => {
                let b = self.read_data(|d| build_master_bundle(d, &team));
                self.publish_team(&team, &identity, &account, &b, true)
                    .await?;
            }
        }

        let invite_file = format!(
            "GoShell/teams/{}/invite-{}.goshell",
            team.folder_name,
            member_hash(&member_login)
        );
        nc_put(&account, &invite_file, blob).await?;

        let share_id = ocs_share_readonly(
            &account,
            &format!("GoShell/teams/{}", team.folder_name),
            &member_login,
        )
        .await?;

        self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id)
                .ok_or(CoreError::NotFound)?;
            if is_active(t) {
                return Err(already());
            }
            let before = t
                .members
                .iter()
                .filter(|m| m.login.eq_ignore_ascii_case(&member_login))
                .map(|m| m.invited_at)
                .max();
            t.members
                .retain(|m| !m.login.eq_ignore_ascii_case(&member_login));
            t.members.push(TeamMemberRecord {
                login: member_login.clone(),
                display_name: resolved.display_name.clone(),
                email: resolved.email.clone(),
                role: TeamRole::Member,
                status: TeamMemberStatus::Pending,
                ed25519_pk: String::new(),
                x25519_pk: String::new(),
                share_id: Some(share_id),
                invite_key_check: Some(crypto::hex(&mac_key)),
                invited_at: next_ts(before.unwrap_or_default()),
                joined_at: None,
            });
            t.touch(false);
            Ok(())
        })?;

        audit::record(
            "team.invite",
            &member_login,
            &format!("team={}", team.name),
            true,
        );
        Ok(TeamInviteResult {
            invite_code,
            member_login,
        })
    }

    /// Member bergabung ke team memakai kode undangan dari master.
    pub async fn team_join(
        self: Arc<Self>,
        invite_code: String,
        account: NextcloudAccount,
    ) -> Result<TeamSummary, CoreError> {
        let _ops = self.team_ops.lock().await;
        let norm_code = normalize_invite_code(&invite_code);
        if norm_code.len() < 8 {
            return Err(CoreError::Invalid {
                msg: "Kode undangan tidak valid".into(),
            });
        }

        let shares = ocs_incoming_shares(&account, true).await?;
        let own_invite_name = format!("invite-{}.goshell", member_hash(&account.login_name));

        let total_shares = shares.len();
        let mut team_shares_seen = 0usize;
        let mut invite_files_tried = 0usize;
        let mut matched: Option<(IncomingShare, InvitePayload, [u8; 32])> = None;

        'outer: for sh in shares {
            let dir = sh.file_target.trim_start_matches('/').trim_end_matches('/');
            if dir.contains("goshell-team-") {
                team_shares_seen += 1;
            }
            // Kumpulkan kandidat berkas invite-*.goshell lewat PROPFIND (mengatasi perbedaan loginName SSO vs user ID Nextcloud)
            // ditambah fallback nama langsung berdasarkan hash login_name.
            let mut candidates: Vec<String> = Vec::new();
            if let Ok(names) = nc_list_names(&account, dir).await {
                for name in names {
                    if name.starts_with("invite-")
                        && name.ends_with(".goshell")
                        && !candidates.contains(&name)
                    {
                        candidates.push(name);
                    }
                }
            }
            if !candidates.contains(&own_invite_name) {
                candidates.push(own_invite_name.clone());
            }
            for fname in candidates {
                let rel = format!("{dir}/{fname}");
                let Ok(Some(blob)) = nc_get(&account, &rel).await else {
                    continue;
                };
                invite_files_tried += 1;
                let Ok(header) = crypto::read_header(&blob) else {
                    continue;
                };
                let Ok(invite_key) = crypto::derive_key(&norm_code, &header) else {
                    continue;
                };
                let Ok(plain) = crypto::open(&invite_key, &blob) else {
                    continue;
                };
                let Ok(payload) = serde_json::from_slice::<InvitePayload>(&Zeroizing::new(plain))
                else {
                    continue;
                };
                matched = Some((sh, payload, derive_join_mac_key(&invite_key)));
                break 'outer;
            }
        }
        let (share, payload, mac_key) = matched.ok_or_else(|| {
            let diag = if total_shares == 0 {
                format!("tidak ada folder share masuk di akun GoCloud/Nextcloud '{}' — pastikan share dari master sudah masuk ke akun ini", account.login_name)
            } else if invite_files_tried == 0 {
                format!("ditemukan {total_shares} share masuk ({team_shares_seen} folder team), tetapi belum ada berkas undangan yang terbaca")
            } else {
                format!("ditemukan {invite_files_tried} berkas undangan di {team_shares_seen} folder team, tetapi kode undangan tidak cocok — pakai kode terbaru dari master")
            };
            team_err(format!("undangan tidak ditemukan atau kode salah ({diag})"))
        })?;

        // Isi undangan ditentukan pengirimnya: tidak boleh mengambil alih team yang sudah ada di vault ini
        if uuid::Uuid::parse_str(&payload.team_id).is_err() || payload.folder_name.is_empty() {
            return Err(team_err("isi undangan tidak valid"));
        }
        let taken = |d: &VaultData| {
            d.teams.iter().any(|t| {
                !t.deleted
                    && t.id == payload.team_id
                    && (t.role == TeamRole::Master
                        || !t
                            .master_ed25519_pk
                            .eq_ignore_ascii_case(&payload.master_ed25519_pk))
            })
        };
        let refuse = || CoreError::Invalid {
            msg: format!(
                "Undangan ini memakai ID team lain yang sudah ada di vault Anda ({})",
                payload.team_name
            ),
        };
        if self.read_data(&taken) {
            return Err(refuse());
        }

        // Unduh data team perdana (verifikasi tanda tangan master) sebelum mengirim apa pun: begitu Ketua melihat bukti
        // bergabung, undangannya habis, jadi langkah yang bisa gagal didahulukan.
        let data_rel = format!("{}/data.goshell", share.file_target.trim_start_matches('/'));
        let initial_bundle = match nc_get(&account, &data_rel).await? {
            Some(blob) => {
                let pk = &payload.master_ed25519_pk;
                match open_envelope(
                    &blob,
                    "team_data",
                    &payload.team_id,
                    pk,
                    &[(payload.epoch, payload.team_key.clone())],
                ) {
                    Ok((b, _)) => Some(b),
                    // Kunci dirotasi sesudah undangan dibuat: datanya menyusul setelah Ketua mengirim kunci yang baru
                    Err(_)
                        if envelope_epoch(&blob, "team_data", &payload.team_id, pk)
                            .is_some_and(|ep| ep != payload.epoch) =>
                    {
                        None
                    }
                    Err(e) => return Err(e),
                }
            }
            None => None,
        };

        // Pakai user ID yang dipakai master saat membuat undangan (penting bila loginName SSO != shareWith Nextcloud)
        let join_login = if !payload.invited_login.is_empty() {
            payload.invited_login.clone()
        } else {
            account.login_name.clone()
        };

        // Siapkan identitas member & folder outbox (dibagikan baca-saja ke master)
        let my_profile = crate::sync::nextcloud_user_profile(account.clone())
            .await
            .ok();
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        let ed_pk = identity.ed25519_pk_hex()?;
        let x_pk = identity.x25519_pk_hex()?;
        let proof_mac = compute_join_mac(&mac_key, &payload.team_id, &join_login, &ed_pk, &x_pk);
        let sk = identity.signing_key()?;
        let sig = sk.sign(proof_mac.as_bytes());
        let join_doc = JoinAnnouncement {
            v: 1,
            team_id: payload.team_id.clone(),
            member_login: join_login.clone(),
            display_name: my_profile
                .as_ref()
                .map(|p| p.display_name.clone())
                .unwrap_or_default(),
            email: my_profile
                .as_ref()
                .map(|p| p.email.clone())
                .unwrap_or_default(),
            ed25519_pk: ed_pk,
            x25519_pk: x_pk,
            proof_mac,
            signature: crypto::hex(&sig.to_bytes()),
        };

        self.team_outbox.lock().unwrap().remove(&payload.team_id);
        let outbox = outbox_name(&payload.team_id, &join_login);
        nc_mkcol_path(&account, &["GoShell", "team-out", &outbox]).await?;
        nc_put(
            &account,
            &format!("GoShell/team-out/{outbox}/join.json"),
            serde_json::to_vec(&join_doc)?,
        )
        .await?;
        let outbox_share_id = ocs_share_readonly(
            &account,
            &format!("GoShell/team-out/{outbox}"),
            &payload.master_login,
        )
        .await?;

        let (summary, rejected) = self.mutate(|d| {
            if taken(d) {
                return Err(refuse());
            }
            let before = d
                .teams
                .iter()
                .find(|t| t.id == payload.team_id)
                .map_or(0, |t| t.updated_at);
            let t = TeamMembership {
                id: payload.team_id.clone(),
                name: payload.team_name.clone(),
                role: TeamRole::Member,
                provider: "nextcloud".into(),
                server: account.server.clone(),
                master_login: payload.master_login.clone(),
                master_display: payload.master_display.clone(),
                master_ed25519_pk: payload.master_ed25519_pk.clone(),
                master_x25519_pk: payload.master_x25519_pk.clone(),
                epoch: payload.epoch,
                team_key: payload.team_key.clone(),
                prev_team_keys: Vec::new(),
                folder_name: payload.folder_name.clone(),
                outbox_share_id: Some(outbox_share_id),
                member_login_id: Some(join_login.clone()),
                members: Vec::new(),
                reviews: Vec::new(),
                member_snapshots: Vec::new(),
                pending_removals: Vec::new(),
                missing_share_syncs: 0,
                api_shared_at: 0,
                last_pushed_hash: None,
                api_shared_json: None,
                updated_at: next_ts(before),
                deleted: false,
            };
            upsert_by_id(&mut d.teams, t.clone());
            let mut rejected = Vec::new();
            if let Some(b) = &initial_bundle {
                rejected = merge_team_assets(d, &t.id, b, MergeMode::Full, None);
                apply_team_meta(d, &t.id, b, true);
            }
            Ok((summarize_team(&t), rejected))
        })?;

        for r in rejected {
            audit::record("team.item_rejected", &payload.team_name, &r, false);
        }
        audit::record(
            "team.join",
            &payload.team_name,
            &format!("master={}", payload.master_login),
            true,
        );
        Ok(summary)
    }

    /// Sinkronkan semua team Nextcloud untuk akun ini (baik peran Master maupun Member).
    pub async fn team_sync_all(
        self: Arc<Self>,
        account: NextcloudAccount,
    ) -> Result<TeamSyncReport, CoreError> {
        Ok(self.team_sync_run(account, true).await?.report)
    }

    /// Seperti [`Vault::team_sync_all`], dengan pilihan menunda aset. `apply_assets == false`: perubahan aset dari
    /// Ketua/Admin hanya dilaporkan di `changes`, data lokal tidak diubah. Yang tetap berjalan: kirim perubahan
    /// sendiri, usulan & aktivasi anggota, rotasi kunci, daftar anggota, dan pencabutan akses.
    ///
    /// Tiap team diproses terpisah: yang gagal dicatat di `failed_teams`, team lain tetap jalan (lihat `team_sync_round`).
    pub async fn team_sync_run(
        self: Arc<Self>,
        account: NextcloudAccount,
        apply_assets: bool,
    ) -> Result<TeamSyncResult, CoreError> {
        let _ops = self.team_ops.lock().await;
        let mut result = self.team_sync_round(account, &|_| apply_assets).await?;
        result.applied = apply_assets;
        Ok(result)
    }

    /// Seperti [`Vault::team_sync_run`], tetapi aset hanya diterapkan untuk team di `apply_team_ids`; team lain tetap
    /// disinkronkan dengan aset ditunda. `changes` berisi keduanya: yang `team_id`-nya ada di `apply_team_ids` sudah
    /// diterapkan, sisanya masih menunggu. `applied` selalu `false`, karena tidak semuanya diterapkan.
    pub async fn team_sync_apply_only(
        self: Arc<Self>,
        account: NextcloudAccount,
        apply_team_ids: Vec<String>,
    ) -> Result<TeamSyncResult, CoreError> {
        let _ops = self.team_ops.lock().await;
        self.team_sync_round(account, &|id| apply_team_ids.iter().any(|x| x == id))
            .await
    }

    /// Keluarkan member: cabut share, hapus kunci/undangan member, rotasi kunci team (epoch+1) untuk member tersisa.
    /// - Ketua Tim (`Master`) dapat mengeluarkan anggota maupun Admin.
    /// - `Admin` dapat mengeluarkan Anggota biasa (`Member`), tetapi **tidak dapat menghapus Ketua Tim maupun Admin lain**.
    pub async fn team_remove_member(
        self: Arc<Self>,
        team_id: String,
        member_login: String,
        account: NextcloudAccount,
    ) -> Result<Vec<String>, CoreError> {
        let _ops = self.team_ops.lock().await;
        if self
            .find_team(&team_id)
            .is_some_and(|t| t.role == TeamRole::Master)
        {
            return self
                .remove_member_as_master(&team_id, &member_login, &account, None)
                .await;
        }
        // Admin tidak memegang folder team maupun kunci tanda tangan Ketua, jadi pencabutan share, penghapusan berkas
        // kunci, dan rotasi kunci dikerjakan Ketua Tim pada sync berikutnya (dikirim lewat `remove_requests`).
        let (team_name, exposed) = self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role.can_manage())
                .ok_or_else(|| CoreError::Invalid {
                    msg: "Hanya Ketua Tim atau Admin yang dapat mengeluarkan anggota".into(),
                })?;
            if member_login.eq_ignore_ascii_case(&t.master_login) {
                return Err(CoreError::Invalid {
                    msg: "Ketua Tim tidak dapat dihapus dari tim".into(),
                });
            }
            let m = t
                .members
                .iter_mut()
                .find(|m| {
                    m.login.eq_ignore_ascii_case(&member_login)
                        && m.status != TeamMemberStatus::Removed
                })
                .ok_or(CoreError::NotFound)?;
            if m.role != TeamRole::Member {
                return Err(CoreError::Invalid {
                    msg: "Admin tidak dapat menghapus Ketua Tim atau Admin lain".into(),
                });
            }
            m.status = TeamMemberStatus::Removed;
            let login = m.login.clone();
            if !t
                .pending_removals
                .iter()
                .any(|l| l.eq_ignore_ascii_case(&login))
            {
                t.pending_removals.push(login);
            }
            t.last_pushed_hash = None;
            t.touch(false);
            let t = t.clone();
            mark_team_sync(d);
            Ok((
                t.name.clone(),
                exposed_credentials(&build_master_bundle(d, &t)),
            ))
        })?;
        let _ = account;
        audit::record(
            "team.remove_request",
            &member_login,
            &format!("team={team_name}; menunggu Ketua Tim merotasi kunci"),
            true,
        );
        Ok(exposed)
    }

    /// Member atau Admin keluar dari team: hapus data team lokal dan cabut share folder outbox.
    pub async fn team_leave(
        self: Arc<Self>,
        team_id: String,
        account: NextcloudAccount,
    ) -> Result<(), CoreError> {
        let _ops = self.team_ops.lock().await;
        let (team_name, outbox_share, outbox) = self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role != TeamRole::Master)
                .ok_or(CoreError::NotFound)?;
            let name = t.name.clone();
            let sid = t.outbox_share_id.take();
            // Nama folder dibuat dari user ID di undangan, yang bisa berbeda dari loginName SSO
            let outbox = outbox_name(
                &t.id,
                t.member_login_id.as_deref().unwrap_or(&account.login_name),
            );

            // Hapus semua record lokal milik team ini & batalkan usulan ke team ini
            purge_team_local(d, &team_id);
            Ok((name, sid, outbox))
        })?;

        self.team_outbox.lock().unwrap().remove(&team_id);
        if let Some(sid) = outbox_share {
            let _ = ocs_delete_share(&account, &sid).await;
        }
        let _ = nc_delete(&account, &format!("GoShell/team-out/{outbox}")).await;
        audit::record("team.leave", &team_name, "", true);
        Ok(())
    }

    /// Master membubarkan team: cabut semua share, hapus folder team di Nextcloud. Aset team milik master dikembalikan
    /// menjadi pribadi (`delete_assets == false`) atau ikut dihapus (`true`). Mengembalikan daftar kredensial yang
    /// pernah terbagi ke anggota (perlu dirotasi), karena salinan lama bisa saja sudah disimpan anggota.
    /// Data lokal baru berubah setelah folder team terhapus di server; sebelum itu anggota masih memegang aksesnya.
    pub async fn team_dissolve(
        self: Arc<Self>,
        team_id: String,
        account: NextcloudAccount,
        delete_assets: bool,
    ) -> Result<Vec<String>, CoreError> {
        let _ops = self.team_ops.lock().await;
        let team = self
            .find_team(&team_id)
            .filter(|t| t.role == TeamRole::Master)
            .ok_or(CoreError::NotFound)?;
        let published = match self.fetch_published(&team, &account).await {
            Ok(p) => p.map(|(b, _)| b),
            Err(e) if stops_round(&e) => return Err(e),
            Err(_) => None,
        };
        let exposed = exposed_credentials(
            &published.unwrap_or_else(|| self.read_data(|d| build_master_bundle(d, &team))),
        );

        for sid in team.members.iter().filter_map(|m| m.share_id.as_deref()) {
            match ocs_delete_share(&account, sid).await {
                Err(e) if stops_round(&e) => return Err(e),
                _ => {} // ikut hilang bersama foldernya
            }
        }
        nc_delete(&account, &format!("GoShell/teams/{}", team.folder_name)).await?;

        self.mutate(|d| {
            macro_rules! release {
                ($v:expr) => {
                    for x in $v
                        .iter_mut()
                        .filter(|x| !x.deleted && x.team_id.as_deref() == Some(team_id.as_str()))
                    {
                        if !delete_assets {
                            x.team_id = None; // kembali menjadi item pribadi (tidak hilang)
                        }
                        x.touch(delete_assets);
                    }
                };
            }
            release!(d.hosts);
            release!(d.keys);
            release!(d.snippets);
            release!(d.forwards);
            release!(d.databases);
            forget_team(d, &team_id);
            Ok(())
        })?;
        audit::record(
            "team.dissolve",
            &team.name,
            if delete_assets {
                "aset team dihapus"
            } else {
                "aset team dikembalikan ke pribadi"
            },
            true,
        );
        Ok(exposed)
    }
}

// ---------------------------------------------------------------- Helper sync internal

impl Vault {
    fn find_team(&self, team_id: &str) -> Option<TeamMembership> {
        self.read_data(|d| {
            d.teams
                .iter()
                .find(|t| !t.deleted && t.id == team_id)
                .cloned()
        })
    }

    /// Terbitkan `data.goshell` dengan kunci team yang berlaku. `rewrap`: kunci itu belum pernah dipakai di server, jadi
    /// dibagikan dulu ke semua anggota aktif; kalau tidak, mereka kehilangan akses begitu datanya terbit.
    async fn publish_team(
        &self,
        team: &TeamMembership,
        identity: &TeamIdentity,
        account: &NextcloudAccount,
        bundle: &TeamBundle,
        rewrap: bool,
    ) -> Result<(), CoreError> {
        self.ensure_open()?;
        let folder = format!("GoShell/teams/{}", team.folder_name);
        if rewrap {
            nc_mkcol_path(account, &["GoShell", "teams", &team.folder_name, "keys"]).await?;
            for m in team
                .members
                .iter()
                .filter(|m| m.status == TeamMemberStatus::Active && !m.x25519_pk.is_empty())
            {
                let pkt = wrap_key_packet(team, identity, &m.x25519_pk)?;
                nc_put(
                    account,
                    &format!("{folder}/keys/{}.json", member_hash(&m.login)),
                    pkt,
                )
                .await?;
            }
        }
        let env = seal_envelope(
            "team_data",
            &team.id,
            team.epoch,
            &account.login_name,
            identity,
            &team.team_key,
            bundle,
        )?;
        nc_put(account, &format!("{folder}/data.goshell"), env).await?;
        let hash = bundle_hash(bundle);
        let _ = self.mutate(|d| {
            if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                t.last_pushed_hash = Some(hash);
            }
            Ok(())
        });
        Ok(())
    }

    /// Ketua mengeluarkan anggota: cabut share, hapus berkas kunci/undangan, rotasi kunci team (epoch+1), bungkus
    /// ulang untuk anggota tersisa, lalu enkripsi ulang `data.goshell`. `requested_by` = login Admin yang meminta.
    /// Yang belum sempat selesai di server (share, kunci, data) dituntaskan pada sinkron berikutnya.
    async fn remove_member_as_master(
        &self,
        team_id: &str,
        member_login: &str,
        account: &NextcloudAccount,
        requested_by: Option<&str>,
    ) -> Result<Vec<String>, CoreError> {
        // Dipakai dua kali: sebelum menghubungi server, dan sekali lagi saat data lokal diubah
        let find = |t: &TeamMembership| -> Result<usize, CoreError> {
            if member_login.eq_ignore_ascii_case(&t.master_login) {
                return Err(CoreError::Invalid {
                    msg: "Ketua Tim tidak dapat dihapus dari tim".into(),
                });
            }
            let i = t
                .members
                .iter()
                .position(|m| {
                    m.login.eq_ignore_ascii_case(member_login)
                        && m.status != TeamMemberStatus::Removed
                })
                .ok_or(CoreError::NotFound)?;
            if requested_by.is_some() && t.members[i].role != TeamRole::Member {
                return Err(CoreError::Invalid {
                    msg: "Admin tidak dapat menghapus Ketua Tim atau Admin lain".into(),
                });
            }
            Ok(i)
        };
        let not_master = || CoreError::Invalid {
            msg: "Hanya Ketua Tim yang dapat merotasi kunci team".into(),
        };
        let team = self
            .find_team(team_id)
            .filter(|t| t.role == TeamRole::Master)
            .ok_or_else(not_master)?;
        find(&team)?;
        // Isi yang sudah terbit disegel ulang apa adanya: bisa memuat pembaruan Admin yang belum diterapkan Ketua
        let published = self.fetch_published(&team, account).await?;
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        let new_key: [u8; 32] = crypto::random();

        let (team, share_id) = self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role == TeamRole::Master)
                .ok_or_else(not_master)?;
            let i = find(t)?;
            let m = &mut t.members[i];
            m.status = TeamMemberStatus::Removed;
            m.invite_key_check = None;
            // Dicatat sampai server memastikan aksesnya tercabut (kosong = ID-nya tidak diketahui)
            let share_id = m.share_id.clone().unwrap_or_default();
            m.share_id = Some(share_id.clone());

            // Rotasi kunci team (epoch + 1); simpan kunci lama maks. 3 epoch untuk baca usulan transisi
            t.prev_team_keys.push(TeamEpochKey {
                epoch: t.epoch,
                key_hex: t.team_key.clone(),
            });
            if t.prev_team_keys.len() > MAX_PREV_KEYS {
                t.prev_team_keys.remove(0);
            }
            t.epoch += 1;
            t.team_key = crypto::hex(&new_key);
            t.member_snapshots
                .retain(|s| !s.member_login.eq_ignore_ascii_case(member_login));
            t.last_pushed_hash = None;
            t.touch(false);
            Ok((t.clone(), share_id))
        })?;
        audit::record(
            "team.key_rotate",
            &team.name,
            &format!("epoch={}", team.epoch),
            true,
        );
        let by = requested_by
            .map(|a| format!(" atas permintaan Admin {a}"))
            .unwrap_or_default();
        audit::record(
            "team.remove",
            member_login,
            &format!("team={} epoch={}{by}", team.name, team.epoch),
            true,
        );

        let bundle = match published {
            Some((b, _)) => TeamBundle {
                epoch: team.epoch,
                member_directory: member_directory(&team),
                admin_logins: admin_logins(&team),
                ..b
            },
            None => self.read_data(|d| build_master_bundle(d, &team)),
        };
        let exposed = exposed_credentials(&bundle);

        let revoked = revoke_team_share(account, &team.folder_name, member_login, &share_id).await;
        if revoked.is_ok() {
            self.mark_share_revoked(team_id, &[member_login.to_string()])?;
        }
        let mhash = member_hash(member_login);
        let _ = nc_delete(
            account,
            &format!("GoShell/teams/{}/invite-{mhash}.goshell", team.folder_name),
        )
        .await;
        let _ = nc_delete(
            account,
            &format!("GoShell/teams/{}/keys/{mhash}.json", team.folder_name),
        )
        .await;

        if let Err(e) = self
            .publish_team(&team, &identity, account, &bundle, true)
            .await
        {
            if stops_round(&e) {
                return Err(e);
            }
            let creds = if exposed.is_empty() {
                String::new()
            } else {
                format!(" Kredensial yang pernah ia terima: {}.", exposed.join(", "))
            };
            return Err(team_err(format!(
                "{member_login} sudah dikeluarkan, tetapi server belum selesai diperbarui ({}). Sinkronkan lagi untuk menuntaskannya.{creds}",
                reason(&e)
            )));
        }
        Ok(exposed)
    }

    /// Catat bahwa server sudah memastikan akses anggota-anggota ini tercabut.
    fn mark_share_revoked(&self, team_id: &str, logins: &[String]) -> Result<(), CoreError> {
        self.mutate(|d| {
            let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team_id) else {
                return Ok(());
            };
            let mut changed = false;
            for m in t
                .members
                .iter_mut()
                .filter(|m| m.status == TeamMemberStatus::Removed && m.share_id.is_some())
            {
                if logins.iter().any(|l| l.eq_ignore_ascii_case(&m.login)) {
                    m.share_id = None;
                    changed = true;
                }
            }
            if changed {
                t.touch(false);
            }
            Ok(())
        })
    }

    /// Isi `data.goshell` yang terakhir diterbitkan Ketua beserta epoch kunci yang menyegelnya. `None` bila belum ada atau
    /// tidak terbaca. Bila disegel dengan kunci yang lebih baru, perangkat ini tertinggal dari perangkat Ketua yang lain:
    /// menerbitkan dengan kunci lama akan memutus anggota dan membuka data untuk anggota yang sudah dikeluarkan.
    async fn fetch_published(
        &self,
        team: &TeamMembership,
        account: &NextcloudAccount,
    ) -> Result<Option<(TeamBundle, u32)>, CoreError> {
        let Some(blob) = nc_get(
            account,
            &format!("GoShell/teams/{}/data.goshell", team.folder_name),
        )
        .await?
        else {
            // Folder yang terhapus dibuat ulang saat menerbitkan, tetapi tidak di akun orang lain
            check_account(team, &team.master_login, account).await?;
            return Ok(None);
        };
        if let Ok(opened) = open_envelope(
            &blob,
            "team_data",
            &team.id,
            &team.master_ed25519_pk,
            &team_keys(team),
        ) {
            return Ok(Some(opened));
        }
        match envelope_epoch(&blob, "team_data", &team.id, &team.master_ed25519_pk) {
            Some(epoch) if epoch > team.epoch => Err(team_err(
                "kunci team sudah diperbarui dari perangkat Anda yang lain. Sinkronkan vault pribadi dulu, lalu coba lagi",
            )),
            _ => Ok(None),
        }
    }

    /// Satu putaran sinkron. Tiap team langsung ditulis ke vault, jadi galat pada satu team tidak boleh menghentikan
    /// team lain atau membuang laporannya (mis. akses yang dicabut). `Err` hanya bila tidak ada hasil yang perlu
    /// dilaporkan. Login ditolak atau dibatasi server menghentikan putaran, karena team lain pasti gagal juga.
    async fn team_sync_round(
        &self,
        account: NextcloudAccount,
        apply: &(dyn Fn(&str) -> bool + Send + Sync),
    ) -> Result<TeamSyncResult, CoreError> {
        self.ensure_open()?;
        let mut changes: Vec<TeamAssetChanges> = Vec::new();
        let teams: Vec<TeamMembership> = self.read_data(|d| {
            d.teams
                .iter()
                .filter(|t| {
                    !t.deleted
                        && t.provider == "nextcloud"
                        && t.server.eq_ignore_ascii_case(&account.server)
                })
                .cloned()
                .collect()
        });
        if teams.is_empty() {
            let report = TeamSyncReport {
                local_changed: false,
                new_proposals: 0,
                members_activated: 0,
                warnings: Vec::new(),
                revoked_teams: Vec::new(),
            };
            return Ok(TeamSyncResult {
                report,
                applied: false,
                changes,
                failed_teams: Vec::new(),
            });
        }

        // Hanya cek endpoint /shares/pending bila ada anggota berstatus Pending pada team yang diketuai akun ini
        let check_pending = teams.iter().any(|t| {
            t.role == TeamRole::Master
                && t.members
                    .iter()
                    .any(|m| m.status == TeamMemberStatus::Pending)
        });
        let shares = ocs_incoming_shares(&account, check_pending).await?;
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        let mut report = TeamSyncReport {
            local_changed: false,
            new_proposals: 0,
            members_activated: 0,
            warnings: Vec::new(),
            revoked_teams: Vec::new(),
        };

        let mut failed_teams = Vec::new();
        let mut error: Option<CoreError> = None;
        let mut stop = false;
        let mut done = 0;
        for team in teams {
            if stop {
                failed_teams.push(team.id);
                continue;
            }
            let apply_assets = apply(&team.id);
            let r = match team.role {
                TeamRole::Master => {
                    self.sync_as_master(
                        &team,
                        &identity,
                        &account,
                        &shares,
                        apply_assets,
                        &mut report,
                        &mut changes,
                    )
                    .await
                }
                TeamRole::Admin | TeamRole::Member => {
                    self.sync_as_member(
                        &team,
                        &identity,
                        &account,
                        &shares,
                        apply_assets,
                        &mut report,
                        &mut changes,
                    )
                    .await
                }
            };
            match r {
                Ok(fetched) => {
                    done += 1;
                    if !fetched {
                        failed_teams.push(team.id);
                    }
                }
                Err(e) => {
                    report.warnings.push(format!("Team {}: {e}", team.name));
                    failed_teams.push(team.id);
                    stop = stops_round(&e);
                    if stop || error.is_none() {
                        error = Some(e);
                    }
                }
            }
        }
        let reportable =
            report.local_changed || report.new_proposals > 0 || report.members_activated > 0;
        match error {
            // Aplikasi perlu tahu harus login ulang / menunggu, kecuali ada perubahan yang wajib dilaporkan lebih dulu
            Some(e) if !reportable && (stop || (done == 0 && changes.is_empty())) => Err(e),
            _ => Ok(TeamSyncResult {
                report,
                applied: false,
                changes,
                failed_teams,
            }),
        }
    }

    /// Seperti `sync_as_member`: `changes_out` diisi segera setelah aset digabung, jadi tetap terlapor walau unggahan
    /// sesudahnya gagal.
    #[allow(clippy::too_many_arguments)]
    async fn sync_as_master(
        &self,
        team: &TeamMembership,
        identity: &TeamIdentity,
        account: &NextcloudAccount,
        shares: &[IncomingShare],
        apply_assets: bool,
        report: &mut TeamSyncReport,
        changes_out: &mut Vec<TeamAssetChanges>,
    ) -> Result<bool, CoreError> {
        if !identity
            .ed25519_pk_hex()?
            .eq_ignore_ascii_case(&team.master_ed25519_pk)
        {
            return Err(team_err(
                "kunci tanda tangan Ketua di vault ini berbeda dari saat team dibuat, jadi anggota akan menolak datanya. Bubarkan lalu buat ulang team ini",
            ));
        }
        // Dasar pembanding untuk paket baru, sekaligus bukti bahwa kunci team di perangkat ini masih yang terbaru
        let published = self.fetch_published(team, account).await?;
        let keys_by_epoch = team_keys(team);

        let mut activated: Vec<(String, String, String, String, String)> = Vec::new();
        let mut new_snaps: Vec<MemberProposalSnapshot> = Vec::new();
        let mut admin_updates: Vec<TeamBundle> = Vec::new();
        let mut admins_read: Vec<String> = Vec::new();
        let mut admin_unread = false;
        let mut remove_requests: Vec<(String, String)> = Vec::new();

        // Akses anggota yang sudah dikeluarkan tetapi share-nya belum terkonfirmasi tercabut
        let mut revoked = Vec::new();
        for m in team
            .members
            .iter()
            .filter(|m| m.status == TeamMemberStatus::Removed)
        {
            let Some(share_id) = m.share_id.as_deref() else {
                continue;
            };
            match revoke_team_share(account, &team.folder_name, &m.login, share_id).await {
                Ok(()) => revoked.push(m.login.clone()),
                Err(e) if stops_round(&e) => return Err(e),
                Err(e) => report.warnings.push(format!(
                    "Akses {} ke folder team '{}' belum bisa dicabut: {}",
                    m.login,
                    team.name,
                    reason(&e)
                )),
            }
        }
        if !revoked.is_empty() {
            self.mark_share_revoked(&team.id, &revoked)?;
            report.local_changed = true;
        }

        // 0. Lengkapi fullname/email Ketua & anggota lama yang belum terisi (best-effort)
        let refreshed_master_display = if team.master_display.is_empty() {
            crate::sync::nextcloud_user_profile(account.clone())
                .await
                .ok()
                .map(|p| format_user_display(&account.login_name, &p.display_name, &p.email))
        } else {
            None
        };
        let mut refreshed_members: Vec<(String, String, String)> = Vec::new();
        for m in team.members.iter().filter(|m| {
            m.status != TeamMemberStatus::Removed && m.display_name.is_empty() && m.email.is_empty()
        }) {
            if let Ok(r) = ocs_resolve_user(account, &m.login).await {
                if !r.display_name.is_empty() || !r.email.is_empty() {
                    refreshed_members.push((m.login.clone(), r.display_name, r.email));
                }
            }
        }

        // 1. Cek member Pending → verifikasi `join.json` di share masuk dari member itu
        for m in team
            .members
            .iter()
            .filter(|m| m.status == TeamMemberStatus::Pending)
        {
            let Some(mac_key_hex) = m.invite_key_check.as_deref() else {
                continue;
            };
            let Ok(mac_key) = decode_32(mac_key_hex, "invite_key_check") else {
                continue;
            };
            let expected_prefix = format!("goshell-out-{}-", short_id(&team.id));
            for sh in shares.iter().filter(|s| {
                s.uid_owner.eq_ignore_ascii_case(&m.login)
                    && s.file_target.contains(&expected_prefix)
            }) {
                let rel = format!("{}/join.json", sh.file_target.trim_start_matches('/'));
                let bytes = match nc_get(account, &rel).await {
                    Ok(Some(b)) => b,
                    Err(e) if stops_round(&e) => return Err(e),
                    _ => continue,
                };
                let Ok(doc) = serde_json::from_slice::<JoinAnnouncement>(&bytes) else {
                    continue;
                };
                if doc.team_id != team.id || !doc.member_login.eq_ignore_ascii_case(&m.login) {
                    continue;
                }
                let expected_mac = compute_join_mac(
                    &mac_key,
                    &team.id,
                    &m.login,
                    &doc.ed25519_pk,
                    &doc.x25519_pk,
                );
                if !crypto::ct_eq(expected_mac.as_bytes(), doc.proof_mac.as_bytes()) {
                    report.warnings.push(format!(
                        "Bukti undangan {} tidak cocok — diabaikan",
                        m.login
                    ));
                    continue;
                }
                // Verifikasi tanda tangan Ed25519 member
                let Ok(pk_b) = decode_32(&doc.ed25519_pk, "member_ed_pk") else {
                    continue;
                };
                let Ok(vk) = VerifyingKey::from_bytes(&pk_b) else {
                    continue;
                };
                let Ok(sig_b) = decode_64(&doc.signature, "join_sig") else {
                    continue;
                };
                if vk
                    .verify(doc.proof_mac.as_bytes(), &Signature::from_bytes(&sig_b))
                    .is_err()
                {
                    report
                        .warnings
                        .push(format!("Tanda tangan join {} tidak valid", m.login));
                    continue;
                }
                // Bungkus kunci team untuk member ini & hapus paket undangan
                let Ok(pkt) = wrap_key_packet(team, identity, &doc.x25519_pk) else {
                    report
                        .warnings
                        .push(format!("Kunci publik {} tidak valid", m.login));
                    continue;
                };
                nc_mkcol_path(account, &["GoShell", "teams", &team.folder_name, "keys"]).await?;
                nc_put(
                    account,
                    &format!(
                        "GoShell/teams/{}/keys/{}.json",
                        team.folder_name,
                        member_hash(&m.login)
                    ),
                    pkt,
                )
                .await?;
                let _ = nc_delete(
                    account,
                    &format!(
                        "GoShell/teams/{}/invite-{}.goshell",
                        team.folder_name,
                        member_hash(&m.login)
                    ),
                )
                .await;
                activated.push((
                    m.login.clone(),
                    doc.ed25519_pk,
                    doc.x25519_pk,
                    doc.display_name,
                    doc.email,
                ));
                break;
            }
        }

        // 2. Tarik `member.goshell` dari setiap member aktif (termasuk yang baru aktif)
        let mut active_members: BTreeMap<String, (String, TeamRole)> = team
            .members
            .iter()
            .filter(|m| m.status == TeamMemberStatus::Active && !m.ed25519_pk.is_empty())
            .map(|m| (m.login.to_lowercase(), (m.ed25519_pk.clone(), m.role)))
            .collect();
        for (login, ed_pk, _, _, _) in &activated {
            active_members.insert(login.to_lowercase(), (ed_pk.clone(), TeamRole::Member));
        }

        let expected_prefix = format!("goshell-out-{}-", short_id(&team.id));
        for (login_lower, (ed_pk, m_role)) in &active_members {
            let mut read = false;
            for sh in shares.iter().filter(|s| {
                s.uid_owner.to_lowercase() == *login_lower
                    && s.file_target.contains(&expected_prefix)
            }) {
                let rel = format!("{}/member.goshell", sh.file_target.trim_start_matches('/'));
                let blob = match nc_get(account, &rel).await {
                    Ok(Some(b)) => b,
                    Ok(None) => continue,
                    Err(e) if stops_round(&e) => return Err(e),
                    Err(e) => {
                        report.warnings.push(format!(
                            "Usulan dari {} belum terbaca: {}",
                            sh.uid_owner,
                            reason(&e)
                        ));
                        continue;
                    }
                };
                match open_envelope(&blob, "member_proposals", &team.id, ed_pk, &keys_by_epoch) {
                    Ok((bundle, _)) if bundle.is_admin_update => {
                        // Paket dari akun yang tidak lagi Admin berisi seluruh data team, bukan usulan: diabaikan
                        if *m_role == TeamRole::Admin {
                            for l in &bundle.remove_requests {
                                if is_current_request(team, &bundle, l) {
                                    remove_requests.push((sh.uid_owner.clone(), l.clone()));
                                }
                            }
                            admins_read.push(sh.uid_owner.clone());
                            admin_updates.push(bundle);
                            read = true;
                        }
                    }
                    Ok((bundle, _)) => {
                        new_snaps.push(MemberProposalSnapshot {
                            member_login: sh.uid_owner.clone(),
                            synced_at: now_ms(),
                            bundle,
                        });
                        read = true;
                    }
                    Err(e) => report.warnings.push(format!(
                        "Usulan dari {} ditolak: {}",
                        sh.uid_owner,
                        reason(&e)
                    )),
                }
                break;
            }
            admin_unread |= *m_role == TeamRole::Admin && !read;
        }

        // 3. Simpan perubahan member & snapshot di vault master
        self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team.id)
                .ok_or(CoreError::NotFound)?;
            let mut team_mutated = false;
            if let Some(md) = &refreshed_master_display {
                if !md.is_empty() && t.master_display != *md {
                    t.master_display = md.clone();
                    team_mutated = true;
                }
            }
            for (login, dn, em) in &refreshed_members {
                if let Some(m) = t
                    .members
                    .iter_mut()
                    .find(|m| m.login.eq_ignore_ascii_case(login))
                {
                    if !dn.is_empty() {
                        m.display_name = dn.clone();
                    }
                    if !em.is_empty() {
                        m.email = em.clone();
                    }
                    team_mutated = true;
                }
            }
            for (login, ed_pk, x_pk, dn, em) in &activated {
                if let Some(m) = t
                    .members
                    .iter_mut()
                    .find(|m| m.login.eq_ignore_ascii_case(login))
                {
                    m.status = TeamMemberStatus::Active;
                    m.ed25519_pk = ed_pk.clone();
                    m.x25519_pk = x_pk.clone();
                    if !dn.is_empty() {
                        m.display_name = dn.clone();
                    }
                    if !em.is_empty() {
                        m.email = em.clone();
                    }
                    m.invite_key_check = None;
                    m.joined_at = Some(now_ms());
                    report.members_activated += 1;
                    report.local_changed = true;
                    team_mutated = true;
                }
            }
            // Usulan dari masa sebelum menjadi Admin: isinya sudah termasuk di paket Admin
            let snaps = t.member_snapshots.len();
            t.member_snapshots.retain(|s| {
                !admins_read
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case(&s.member_login))
            });
            team_mutated |= t.member_snapshots.len() != snaps;
            let prev_pending = collect_proposals(t)
                .iter()
                .filter(|p| p.decision == TeamReviewDecision::Pending)
                .count();
            for snap in new_snaps {
                let changed = t
                    .member_snapshots
                    .iter()
                    .find(|s| s.member_login.eq_ignore_ascii_case(&snap.member_login))
                    .is_none_or(|old| old.bundle != snap.bundle);
                if changed {
                    t.member_snapshots
                        .retain(|s| !s.member_login.eq_ignore_ascii_case(&snap.member_login));
                    t.member_snapshots.push(snap);
                    report.local_changed = true;
                    team_mutated = true;
                }
            }
            let now_pending = collect_proposals(t)
                .iter()
                .filter(|p| p.decision == TeamReviewDecision::Pending)
                .count();
            if now_pending > prev_pending {
                report.new_proposals += (now_pending - prev_pending) as u32;
            }
            if team_mutated {
                t.touch(false);
            }
            Ok(())
        })?;

        // Gabungkan pembaruan aset dari Admin terverifikasi di salinan: anggota lain selalu menerimanya lewat paket yang
        // diterbitkan, sedangkan vault Ketua baru berubah bila `apply_assets`.
        let base = published.as_ref().map(|(b, _)| b);
        let others: Vec<&TeamBundle> = admin_updates.iter().collect();
        let mut theirs: HashSet<String> = admin_updates
            .iter()
            .flat_map(|b| bundle_ids(b, false))
            .collect();
        if admin_unread {
            // Ada Admin yang paketnya tidak terbaca pada putaran ini: catatan yang sudah terbit untuknya dipertahankan
            theirs.extend(base.map(released_map).unwrap_or_default().into_keys());
        }
        let (team, bundle, changes, rejected) = self.read_data(|d| {
            let (staged, rejected) = stage_for_master(d, &team.id, &admin_updates, base, 0);
            let t = staged
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team.id)
                .ok_or(CoreError::NotFound)?
                .clone();
            let mut b = build_master_bundle(&staged, &t);
            reconcile_bundle(&mut b, &staged, &others, &theirs);
            // Item itu kini milik pribadi: mengeditnya tidak boleh membuat paket team terbit ulang
            let noted = base.map(released_map).unwrap_or_default();
            for r in b.released.iter_mut().flatten() {
                r.at = noted.get(&r.id).copied().unwrap_or(r.at);
            }
            Ok::<_, CoreError>((t, b, diff_team_assets(d, &staged, &team.id), rejected))
        })?;
        report.warnings.extend(rejected);
        if apply_assets && changes.is_some() {
            self.mutate(|d| {
                *d = stage_for_master(d, &team.id, &admin_updates, base, 1).0;
                Ok(())
            })?;
            report.local_changed = true;
        }
        changes_out.extend(changes);

        // Diunggah hanya bila berbeda dari yang ada di server, atau yang di sana masih disegel dengan kunci lama (rotasi
        // kunci yang terputus: anggota juga belum menerima kunci barunya)
        let rewrap = published
            .as_ref()
            .is_none_or(|(_, epoch)| *epoch != team.epoch);
        if rewrap || base.is_none_or(|b| bundle_hash(b) != bundle_hash(&bundle)) {
            self.publish_team(&team, identity, account, &bundle, rewrap)
                .await?;
        }

        // 4. Permintaan Admin mengeluarkan anggota biasa: Ketua yang mencabut share, menghapus kunci & merotasi kunci
        for (admin, login) in remove_requests {
            let is_member = self.find_team(&team.id).is_some_and(|t| {
                t.members.iter().any(|m| {
                    m.login.eq_ignore_ascii_case(&login)
                        && m.status != TeamMemberStatus::Removed
                        && m.role == TeamRole::Member
                })
            });
            if !is_member {
                continue;
            }
            match self
                .remove_member_as_master(&team.id, &login, account, Some(&admin))
                .await
            {
                Ok(_) => {
                    report.local_changed = true;
                    report.warnings.push(format!(
                        "{login} dikeluarkan dari team '{}' atas permintaan Admin {admin}",
                        team.name
                    ));
                }
                Err(e) if stops_round(&e) => return Err(e),
                Err(e) => report.warnings.push(format!(
                    "Permintaan Admin {admin} mengeluarkan {login} belum tuntas: {}",
                    reason(&e)
                )),
            }
        }
        Ok(true)
    }

    /// `Ok(false)`: data team tidak terbaca (share belum ditemukan atau berkasnya belum ada), jadi tidak ada yang diterapkan.
    #[allow(clippy::too_many_arguments)]
    async fn sync_as_member(
        &self,
        team: &TeamMembership,
        identity: &TeamIdentity,
        account: &NextcloudAccount,
        shares: &[IncomingShare],
        apply_assets: bool,
        report: &mut TeamSyncReport,
        changes_out: &mut Vec<TeamAssetChanges>,
    ) -> Result<bool, CoreError> {
        let share = shares.iter().find(|s| {
            s.uid_owner.eq_ignore_ascii_case(&team.master_login)
                && s.file_target.contains(&team.folder_name)
        });
        let Some(share) = share else {
            // Share folder team hilang: team dibubarkan atau Anda dikeluarkan. Supaya gangguan sesaat tidak menghapus
            // apa pun, data team baru dibersihkan setelah share beberapa kali terhitung hilang, dengan jeda antarhitungan.
            let missing = || {
                format!(
                    "Folder team '{}' tidak ditemukan di share masuk (mungkin dibubarkan atau Anda dikeluarkan)",
                    team.name
                )
            };
            if let Some(login) = team.member_login_id.as_deref() {
                check_account(team, login, account).await?;
            }
            if !self.missing_share_due(&team.id, team.missing_share_syncs) {
                report.warnings.push(missing());
                return Ok(false);
            }
            let purged = self.mutate(|d| {
                if !d.teams.iter().any(|x| !x.deleted && x.id == team.id) {
                    return Ok(None);
                }
                mark_team_sync(d);
                let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) else {
                    return Ok(None);
                };
                t.missing_share_syncs = t.missing_share_syncs.saturating_add(1);
                if t.missing_share_syncs < REVOKE_AFTER_MISSING {
                    return Ok(None);
                }
                let outbox = t.outbox_share_id.take();
                Ok(Some((purge_team_local(d, &team.id), outbox)))
            })?;
            let revoked = purged.is_some();
            match purged {
                Some((n, outbox)) => {
                    if let Some(sid) = outbox {
                        let _ = ocs_delete_share(account, &sid).await;
                    }
                    let my_login = team
                        .member_login_id
                        .as_deref()
                        .unwrap_or(&account.login_name);
                    let _ = nc_delete(
                        account,
                        &format!("GoShell/team-out/{}", outbox_name(&team.id, my_login)),
                    )
                    .await;
                    report.local_changed = true;
                    report.revoked_teams.push(team.name.clone());
                    audit::record(
                        "team.revoked",
                        &team.name,
                        &format!("akses dicabut; {n} item team dihapus dari perangkat ini"),
                        true,
                    );
                }
                None => report.warnings.push(missing()),
            }
            return Ok(revoked);
        };
        if team.missing_share_syncs > 0 {
            let _ = self.mutate(|d| {
                if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                    t.missing_share_syncs = 0;
                }
                Ok(())
            });
        }
        let base = share.file_target.trim_start_matches('/');
        let my_login = team
            .member_login_id
            .as_deref()
            .unwrap_or(&account.login_name);
        let mut cur_epoch = team.epoch;
        let mut cur_key = team.team_key.clone();

        // 1. Unduh `data.goshell` lebih dulu; `keys/<my_hash>.json` hanya diperiksa bila dekripsi gagal (Ketua merotasi kunci)
        let master_pk = &team.master_ed25519_pk;
        let master_bundle = match nc_get(account, &format!("{base}/data.goshell")).await? {
            None => None,
            Some(blob) => match open_envelope(
                &blob,
                "team_data",
                &team.id,
                master_pk,
                &[(cur_epoch, cur_key.clone())],
            ) {
                Ok((b, _)) => Some(b),
                Err(first_err) => {
                    let Some(sealed) = envelope_epoch(&blob, "team_data", &team.id, master_pk)
                    else {
                        return Err(first_err);
                    };
                    let packet = nc_get(
                        account,
                        &format!("{base}/keys/{}.json", member_hash(my_login)),
                    )
                    .await?;
                    // Kunci baru dipakai hanya bila benar-benar membuka data yang ditandatangani Ketua. Epoch-nya boleh sama:
                    // dua perangkat Ketua bisa merotasi kunci sebelum vault pribadinya bertemu.
                    let opened = packet
                        .and_then(|p| unwrap_key_packet(&p, team, identity).ok())
                        .filter(|(epoch, _)| *epoch >= team.epoch)
                        .and_then(|k| {
                            Some((
                                open_envelope(
                                    &blob,
                                    "team_data",
                                    &team.id,
                                    master_pk,
                                    &[k.clone()],
                                )
                                .ok()?
                                .0,
                                k,
                            ))
                        });
                    match opened {
                        Some((b, (epoch, key))) => {
                            cur_epoch = epoch;
                            cur_key = key;
                            Some(b)
                        }
                        None if sealed > team.epoch => {
                            report.warnings.push(format!("Kunci team '{}' sudah diperbarui; menunggu Ketua Tim mengirim kunci yang baru", team.name));
                            return Ok(false);
                        }
                        None => return Err(first_err),
                    }
                }
            },
        };

        // Admin mengunggah seluruh data team: tanpa data Ketua sebagai dasar, jangan kirim apa pun
        if master_bundle.is_none() && team.role == TeamRole::Admin {
            report
                .warnings
                .push(format!("Data team '{}' belum ada di server", team.name));
            return Ok(false);
        }

        let fetched = master_bundle.is_some();
        if !fetched {
            report
                .warnings
                .push(format!("Data team '{}' belum ada di server", team.name));
        }

        // 2. Terapkan data master ke vault lokal (tanpa known_hosts) + siapkan bundle usulan member. Bila aset ditunda,
        //    paket yang dikirim dibuat dari salinan yang sudah digabung, bukan dari data lokal yang tertinggal.
        let (proposal_bundle, changes) = self.mutate(|d| {
            if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                if cur_key != t.team_key && cur_epoch >= t.epoch {
                    t.epoch = cur_epoch;
                    t.team_key = cur_key.clone();
                    t.touch(false);
                    report.local_changed = true;
                }
            }
            let mut changes = None;
            let mut held = None;
            if let Some(bundle) = &master_bundle {
                let role = d
                    .teams
                    .iter()
                    .find(|x| !x.deleted && x.id == team.id)
                    .ok_or(CoreError::NotFound)?
                    .role;
                let (mode, released) = match role {
                    TeamRole::Admin => (MergeMode::AsAdmin, Some(released_map(bundle))),
                    _ => (MergeMode::Full, None),
                };
                let mut staged = d.clone();
                report.warnings.extend(merge_team_assets(
                    &mut staged,
                    &team.id,
                    bundle,
                    mode,
                    released,
                ));
                changes = diff_team_assets(d, &staged, &team.id);
                if apply_assets || changes.is_none() {
                    *d = staged;
                    report.local_changed |= changes.is_some();
                } else {
                    apply_team_meta(&mut staged, &team.id, bundle, false);
                    held = Some(staged);
                }
                report.local_changed |= apply_team_meta(d, &team.id, bundle, held.is_none());
            }
            let src = held.as_ref().unwrap_or(d);
            let t = src
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team.id)
                .ok_or(CoreError::NotFound)?;
            let mut proposal = build_member_proposal_bundle(src, t);
            if let (true, Some(bundle)) = (proposal.is_admin_update, &master_bundle) {
                reconcile_bundle(&mut proposal, src, &[bundle], &bundle_ids(bundle, true));
            }
            Ok((proposal, changes))
        })?;

        changes_out.extend(changes);

        // 3. Unggah `member.goshell` hanya bila berbeda dari yang ada di server. Diperiksa sekali per sesi, lalu saat isinya
        //    berubah: berkas itu bisa ditimpa perangkat lain milik akun ini, atau sisa keanggotaan sebelumnya.
        let prop_hash = bundle_hash(&proposal_bundle);
        let sent = crypto::hex(&Sha256::digest(format!(
            "{cur_epoch}|{cur_key}|{prop_hash}"
        )));
        if self.team_outbox.lock().unwrap().get(&team.id) != Some(&sent) {
            let outbox = outbox_name(&team.id, my_login);
            let file = format!("GoShell/team-out/{outbox}/member.goshell");
            let own_pk = identity.ed25519_pk_hex()?;
            let up_to_date = match nc_get(account, &file).await? {
                None => bundle_is_empty(&proposal_bundle), // belum ada yang dikirim, dan memang tidak ada
                Some(blob) => open_envelope(
                    &blob,
                    "member_proposals",
                    &team.id,
                    &own_pk,
                    &[(cur_epoch, cur_key.clone())],
                )
                .is_ok_and(|(b, _)| bundle_hash(&b) == prop_hash),
            };
            if !up_to_date {
                self.ensure_open()?;
                nc_mkcol_path(account, &["GoShell", "team-out", &outbox]).await?;
                let env = seal_envelope(
                    "member_proposals",
                    &team.id,
                    cur_epoch,
                    my_login,
                    identity,
                    &cur_key,
                    &proposal_bundle,
                )?;
                nc_put(account, &file, env).await?;
            }
            self.team_outbox
                .lock()
                .unwrap()
                .insert(team.id.clone(), sent);
            // Dibaca core versi lama yang memakai vault yang sama
            let _ = self.mutate(|d| {
                if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                    t.last_pushed_hash = Some(prop_hash);
                }
                Ok(())
            });
        }
        Ok(fetched)
    }
}

// ---------------------------------------------------------------- Catatan team di vault pribadi antarperangkat

/// Gabungkan catatan team dari salinan lain vault pribadi yang sama. Seperti record lain, versi terbaru yang dipakai. Tetapi
/// satu record team memuat banyak hal yang bisa diubah dua perangkat secara terpisah (kunci, anggota, keputusan usulan,
/// koleksi API), jadi bagian yang hanya ada di versi yang kalah ikut dibawa (lihat [`rescue_team_parts`]).
/// Mengembalikan (lokal berubah, remote tertinggal), sama seperti `merge_records` di vault.rs.
pub(crate) fn merge_teams(
    local: &mut Vec<TeamMembership>,
    remote: Vec<TeamMembership>,
) -> (bool, bool) {
    let known: HashSet<String> = remote.iter().map(|t| t.id.clone()).collect();
    let mut local_changed = false;
    let mut remote_outdated = local.iter().any(|l| !known.contains(&l.id));
    for r in remote {
        let Some(l) = local.iter_mut().find(|l| l.id == r.id) else {
            local.push(r);
            local_changed = true;
            continue;
        };
        let (ours, theirs) = (l.updated_at, r.updated_at);
        let (mut winner, loser) = if theirs > ours {
            (r, l.clone())
        } else {
            (l.clone(), r)
        };
        let dissolved = |t: &TeamMembership| t.deleted && t.role == TeamRole::Master;
        let rescued = if dissolved(&loser) && !winner.deleted {
            // Folder team yang dibubarkan sudah tidak ada di server: tidak bisa hidup lagi
            winner = loser;
            true
        } else {
            !winner.deleted && !loser.deleted && rescue_team_parts(&mut winner, &loser)
        };
        if rescued {
            winner.updated_at = ours.max(theirs).saturating_add(1); // harus menang atas kedua versi asalnya
        }
        local_changed |= rescued || theirs > ours;
        remote_outdated |= rescued || ours > theirs;
        if rescued || theirs > ours {
            *l = winner;
        }
    }
    (local_changed, remote_outdated)
}

/// Bawa bagian yang lebih baru di `o` ke `t`. Hasilnya harus sama di perangkat mana pun penggabungan terjadi: kalau tidak,
/// dua perangkat saling mengunggah tanpa henti.
fn rescue_team_parts(t: &mut TeamMembership, o: &TeamMembership) -> bool {
    let before = t.clone();
    let mine = (t.epoch, t.team_key.clone());
    if o.epoch > t.epoch && !o.team_key.is_empty() {
        t.epoch = o.epoch;
        t.team_key = o.team_key.clone();
        // Belum ada yang dikirim dari sini dengan kunci itu
        t.last_pushed_hash = if t.role == TeamRole::Master {
            None
        } else {
            t.last_pushed_hash.as_ref().map(|_| String::new())
        };
    }
    if o.api_shared_at > t.api_shared_at && o.api_shared_json != t.api_shared_json {
        t.api_shared_at = o.api_shared_at;
        t.api_shared_json = o.api_shared_json.clone();
    }
    if t.outbox_share_id.is_none() {
        t.outbox_share_id = o.outbox_share_id.clone();
    }
    for r in &o.reviews {
        let same = |x: &&mut TeamReviewRecord| {
            x.record_id == r.record_id
                && x.kind == r.kind
                && x.member_login.eq_ignore_ascii_case(&r.member_login)
        };
        match t.reviews.iter_mut().find(same) {
            Some(x) if r.decided_at > x.decided_at => *x = r.clone(),
            Some(_) => {}
            None => t.reviews.push(r.clone()),
        }
    }
    if t.role == TeamRole::Master {
        // Semua kunci dari kedua perangkat: paket Admin, usulan, dan data di server bisa disegel dengan salah satunya
        let mut keys: BTreeSet<(u32, String)> = t
            .prev_team_keys
            .iter()
            .map(|k| (k.epoch, k.key_hex.clone()))
            .collect();
        let known = keys.len();
        keys.extend(
            o.prev_team_keys
                .iter()
                .map(|k| (k.epoch, k.key_hex.clone())),
        );
        keys.extend([mine, (o.epoch, o.team_key.clone())]);
        keys.retain(|(epoch, key)| !key.is_empty() && !(*epoch == t.epoch && *key == t.team_key));
        if keys.len() != known {
            let skip = keys.len().saturating_sub(MAX_PREV_KEYS);
            t.prev_team_keys = keys
                .into_iter()
                .skip(skip)
                .map(|(epoch, key_hex)| TeamEpochKey { epoch, key_hex })
                .collect();
        }
        let rank = |s: TeamMemberStatus| match s {
            TeamMemberStatus::Pending => 0,
            TeamMemberStatus::Active => 1,
            TeamMemberStatus::Removed => 2,
        };
        for m in &o.members {
            match t
                .members
                .iter_mut()
                .find(|x| x.login.eq_ignore_ascii_case(&m.login))
            {
                Some(x) if (m.invited_at, rank(m.status)) > (x.invited_at, rank(x.status)) => {
                    *x = m.clone()
                }
                Some(_) => {}
                None => t.members.push(m.clone()),
            }
        }
    } else if t.role == TeamRole::Admin {
        // Permintaan mengeluarkan anggota yang dibuat di perangkat lain, selama undangannya masih yang sama
        for login in &o.pending_removals {
            let Some(asked) = o
                .members
                .iter()
                .find(|m| m.login.eq_ignore_ascii_case(login))
            else {
                continue;
            };
            let current = t.members.iter_mut().find(|m| {
                m.login.eq_ignore_ascii_case(login)
                    && m.status != TeamMemberStatus::Removed
                    && m.invited_at == asked.invited_at
            });
            if let Some(m) = current {
                m.status = TeamMemberStatus::Removed;
                t.pending_removals.push(login.clone());
                t.last_pushed_hash = None;
            }
        }
    }
    *t != before
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Terapkan satu paket utuh. `merge == true`: gabung dua arah antar-pengelola. Mengembalikan true bila ada yang berubah.
    fn apply_master_bundle(
        d: &mut VaultData,
        team_id: &str,
        b: TeamBundle,
        merge: bool,
    ) -> Result<bool, CoreError> {
        let is_master = d
            .teams
            .iter()
            .any(|t| !t.deleted && t.id == team_id && t.role == TeamRole::Master);
        let mode = if !merge {
            MergeMode::Full
        } else if is_master {
            MergeMode::AsMaster
        } else {
            MergeMode::AsAdmin
        };
        let mut staged = d.clone();
        let rejected = merge_team_assets(
            &mut staged,
            team_id,
            &b,
            mode,
            merge.then(|| released_map(&b)),
        );
        assert!(rejected.is_empty(), "{rejected:?}");
        let assets = !diff_all_items(d, &staged, team_id).is_empty()
            || diff_team_assets(d, &staged, team_id).is_some();
        *d = staged;
        Ok(apply_team_meta(d, team_id, &b, true) || assets)
    }

    fn host_json(id: &str, label: &str, team: Option<&str>) -> Host {
        serde_json::from_value(serde_json::json!({
            "id": id, "hostname": "10.0.0.9", "label": label, "tags": [], "color": "#22C55E",
            "port": 22, "username": "root", "auth": "password", "password": "rahasia",
            "agent_forwarding": true, "x11_forwarding": true, "team_id": team,
            "updated_at": 1, "deleted": false
        }))
        .unwrap()
    }

    #[test]
    fn data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11() {
        let mut d = VaultData::default();
        d.hosts.push(host_json("pribadi-1", "Server pribadi", None));
        d.hosts.push(host_json("tim-1", "Lama", Some("t1")));
        let bundle = TeamBundle {
            team_id: "t1".into(),
            team_name: "Tim".into(),
            epoch: 1,
            updated_at: 5,
            hosts: vec![
                host_json("pribadi-1", "Diambil alih team", None), // ID bentrok dengan host pribadi
                host_json("tim-1", "Diperbarui", None),
                host_json("tim-2", "Baru", None),
            ],
            ..Default::default()
        };
        apply_master_bundle(&mut d, "t1", bundle, false).unwrap();
        let get = |id: &str| d.hosts.iter().find(|h| h.id == id).unwrap().clone();
        let p = get("pribadi-1");
        assert_eq!(
            p.label, "Server pribadi",
            "host pribadi tidak boleh tertimpa"
        );
        assert!(p.team_id.is_none());
        assert!(p.agent_forwarding, "host pribadi tetap seperti aslinya");
        for id in ["tim-1", "tim-2"] {
            let h = get(id);
            assert_eq!(h.team_id.as_deref(), Some("t1"));
            assert!(
                !h.agent_forwarding && !h.x11_forwarding,
                "{id}: agent forwarding & X11 dari team harus mati"
            );
        }
        assert_eq!(get("tim-1").label, "Diperbarui");
        assert_eq!(
            d.hosts.iter().filter(|h| h.id == "pribadi-1").count(),
            1,
            "tidak boleh ada duplikat ID"
        );
    }

    fn snip(id: &str, label: &str, team: Option<&str>, ts: i64, deleted: bool) -> Snippet {
        Snippet {
            id: id.into(),
            label: label.into(),
            command: "uptime".into(),
            team_id: team.map(Into::into),
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: ts,
            deleted,
        }
    }

    fn snip_bundle(ts: i64, snippets: Vec<Snippet>) -> TeamBundle {
        TeamBundle {
            team_id: "t1".into(),
            team_name: "Tim".into(),
            epoch: 1,
            updated_at: ts,
            snippets,
            ..Default::default()
        }
    }

    const MENIT: i64 = 60 * 1000;

    #[test]
    fn gabung_dua_arah_tidak_menghapus_item_baru_yang_belum_ada_di_paket() {
        // Admin/ketua menambah snippet SESUDAH paket pihak lain dibuat → tidak boleh ikut terhapus
        let t0 = 1_000 * MENIT;
        let mut d = VaultData::default();
        d.snippets
            .push(snip("lama", "Lama", Some("t1"), t0 - 60 * MENIT, false));
        d.snippets
            .push(snip("baru", "Baru", Some("t1"), t0 + 2 * MENIT, false));
        apply_master_bundle(
            &mut d,
            "t1",
            snip_bundle(
                t0,
                vec![snip("lama", "Lama", Some("t1"), t0 - 60 * MENIT, false)],
            ),
            true,
        )
        .unwrap();
        let baru = d.snippets.iter().find(|s| s.id == "baru").unwrap();
        assert!(
            !baru.deleted,
            "snippet baru milik pengelola tidak boleh terhapus oleh paket lama"
        );

        // Item yang tercatat dikeluarkan dari team dihapus; item lama lain yang absen hanya belum dikenal pembuat paket
        let mut d2 = VaultData::default();
        for id in ["dicabut", "belum-dikenal"] {
            d2.snippets
                .push(snip(id, id, Some("t1"), t0 - 60 * MENIT, false));
        }
        let released = Some(vec![ReleasedItem {
            id: "dicabut".into(),
            at: t0,
        }]);
        apply_master_bundle(
            &mut d2,
            "t1",
            TeamBundle {
                released,
                ..snip_bundle(t0, vec![])
            },
            true,
        )
        .unwrap();
        assert!(
            d2.snippets[0].deleted,
            "item yang dikeluarkan pembuat paket harus terhapus"
        );
        assert!(
            !d2.snippets[1].deleted,
            "item yang belum dikenal pembuat paket tidak boleh terhapus"
        );

        // Anggota biasa (merge=false): paket ketua tetap berlaku penuh
        let mut d3 = VaultData::default();
        d3.snippets
            .push(snip("x", "X", Some("t1"), t0 + 2 * MENIT, false));
        apply_master_bundle(&mut d3, "t1", snip_bundle(t0, vec![]), false).unwrap();
        assert!(d3.snippets[0].deleted);
    }

    #[test]
    fn gabung_dua_arah_versi_lokal_lebih_baru_dipertahankan() {
        let t0 = 1_000 * MENIT;
        let mut d = VaultData::default();
        d.snippets.push(snip(
            "a",
            "Editan terbaru",
            Some("t1"),
            t0 + 5 * MENIT,
            false,
        ));
        d.snippets
            .push(snip("b", "Dihapus lokal", Some("t1"), t0 + 5 * MENIT, true));
        d.snippets
            .push(snip("c", "Lama", Some("t1"), t0 - 10 * MENIT, false));
        let bundle = snip_bundle(
            t0,
            vec![
                snip("a", "Versi lama", Some("t1"), t0 - 10 * MENIT, false),
                snip("b", "Hidup lagi?", Some("t1"), t0 - 10 * MENIT, false),
                snip(
                    "c",
                    "Diperbarui pihak lain",
                    Some("t1"),
                    t0 - 1 * MENIT,
                    false,
                ),
            ],
        );
        apply_master_bundle(&mut d, "t1", bundle, true).unwrap();
        let get = |id: &str| d.snippets.iter().find(|s| s.id == id).unwrap().clone();
        assert_eq!(get("a").label, "Editan terbaru");
        assert!(
            get("b").deleted,
            "tombstone lokal yang lebih baru tidak boleh dihidupkan lagi"
        );
        assert_eq!(get("c").label, "Diperbarui pihak lain");
    }

    #[test]
    fn sealed_box_x25519_roundtrip_dan_tamper_ditolak() {
        let alice = TeamIdentity::generate();
        let bob = TeamIdentity::generate();
        let bob_pk = bob.x25519_pk_hex().unwrap();
        let secret = [42u8; 32];
        let aad = b"team-1:epoch-1";
        let mut sealed = seal_to_x25519(&bob_pk, aad, &secret).unwrap();
        assert_eq!(open_from_x25519(&bob, aad, &sealed).unwrap(), secret);
        // Orang lain (Alice) tidak bisa membuka
        assert!(open_from_x25519(&alice, aad, &sealed).is_err());
        // AAD berbeda ditolak
        assert!(open_from_x25519(&bob, b"team-1:epoch-2", &sealed).is_err());
        // Ubah 1 bit ciphertext → ditolak
        *sealed.last_mut().unwrap() ^= 1;
        assert!(open_from_x25519(&bob, aad, &sealed).is_err());
    }

    #[test]
    fn envelope_sign_verify_dan_tolak_pemalsuan() {
        let master = TeamIdentity::generate();
        let attacker = TeamIdentity::generate();
        let key_hex = crypto::hex(&[7u8; 32]);
        let bundle = TeamBundle {
            team_id: "t1".into(),
            team_name: "Tim".into(),
            epoch: 1,
            updated_at: 100,
            ..Default::default()
        };
        let blob =
            seal_envelope("team_data", "t1", 1, "master", &master, &key_hex, &bundle).unwrap();
        let master_pk = master.ed25519_pk_hex().unwrap();
        let (opened, ep) = open_envelope(
            &blob,
            "team_data",
            "t1",
            &master_pk,
            &[(1, key_hex.clone())],
        )
        .unwrap();
        assert_eq!(ep, 1);
        assert_eq!(opened.team_name, "Tim");
        // Penyerang menandatangani dengan kuncinya sendiri meski tahu team_key → ditolak
        let forged =
            seal_envelope("team_data", "t1", 1, "master", &attacker, &key_hex, &bundle).unwrap();
        assert!(open_envelope(&forged, "team_data", "t1", &master_pk, &[(1, key_hex)]).is_err());
    }

    #[test]
    fn role_admin_helper_dan_format_display() {
        assert!(TeamRole::Master.can_manage());
        assert!(TeamRole::Admin.can_manage());
        assert!(!TeamRole::Member.can_manage());
        assert_eq!(
            format_user_display("sso-51", "Budi Santoso", "budi@go.id"),
            "Budi Santoso"
        );
        assert_eq!(
            format_user_display("sso-51", "", "budi@go.id"),
            "budi@go.id"
        );
        assert_eq!(format_user_display("sso-51", "  ", ""), "sso-51");
    }

    // ------------------------------------------------------------------ schema 4 fase B (doc `VAULT_SCHEMA`)

    /// Batas tulis operasi Team yang tidak menyentuh field schema 4 (lihat juga `FASE_A_TULIS_MAKS` di tes vault.rs).
    const FASE_A_TULIS_MAKS: u32 = 3;

    fn data_kaya() -> VaultData {
        serde_json::from_str(include_str!("../tests/fixtures/vault_kompat/sumber/a.json")).unwrap()
    }

    /// `ensure_identity` (titik tulis schema Team) menaikkan ke tingkat fitur `SCHEMA_TEAM`, bukan `VAULT_SCHEMA`,
    /// dan tidak pernah menurunkan schema.
    #[test]
    fn fase_b_ensure_identity_tetap_tingkat_fitur_team() {
        use crate::model::{SCHEMA_TEAM, VAULT_SCHEMA};
        assert!(SCHEMA_TEAM <= FASE_A_TULIS_MAKS && SCHEMA_TEAM < VAULT_SCHEMA);
        for s in 0..=FASE_A_TULIS_MAKS {
            let mut d = VaultData {
                schema: s,
                ..Default::default()
            };
            let id = ensure_identity(&mut d);
            assert_eq!(
                d.schema,
                s.max(SCHEMA_TEAM),
                "identitas baru, schema awal {s}"
            );
            assert_eq!(
                ensure_identity(&mut d).created_at,
                id.created_at,
                "identitas yang ada dipakai ulang"
            );
            assert_eq!(d.schema, s.max(SCHEMA_TEAM));
            let mut d = data_kaya();
            d.schema = s;
            ensure_identity(&mut d);
            assert_eq!(
                d.schema,
                s.max(SCHEMA_TEAM),
                "identitas sudah ada, schema awal {s}"
            );
        }
        // vault schema 4 (dari core fase B) tidak diturunkan
        let mut d = VaultData {
            schema: 4,
            ..Default::default()
        };
        ensure_identity(&mut d);
        assert_eq!(d.schema, 4);
    }

    /// Fase B untuk operasi Team luring: `ensure_identity` tetap menulis tingkat `SCHEMA_TEAM` (3), sedangkan
    /// penulisan field Team sinkron dua arah (`api_shared_at`, `pending_removals`) menaikkan berkas ke 4.
    #[test]
    fn fase_b_field_team_sinkron_menulis_schema_4() {
        use crate::model::SCHEMA_TEAM_SYNC;
        let pw = "rahasia-panjang-1";
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let akun = NextcloudAccount {
            server: "https://cloud.example.test".into(),
            login_name: "pemilik".into(),
            app_password: "x".into(),
        };
        for s in 0..=FASE_A_TULIS_MAKS {
            for kaya in [false, true] {
                let path = std::env::temp_dir()
                    .join(format!(
                        "goshell-test-fase-a-team-{}.goshell",
                        uuid::Uuid::new_v4()
                    ))
                    .to_string_lossy()
                    .into_owned();
                let v = Vault::create(path.clone(), pw.into()).unwrap();
                v.mutate(|d| {
                    *d = if kaya {
                        data_kaya()
                    } else {
                        VaultData::default()
                    };
                    d.schema = s;
                    Ok(())
                })
                .unwrap();
                let cek = |v: &Vault, op: &str, maks: u32| {
                    let skema = v.read_data(|d| d.schema);
                    assert!(
                        skema <= maks,
                        "schema {s} kaya={kaya} / {op}: {skema} > {maks}"
                    );
                    assert!(
                        skema >= s,
                        "schema {s} kaya={kaya} / {op}: schema turun ke {skema}"
                    );
                };
                // Langkah pertama team_create / team_join / team_sync_all
                v.mutate(|d| Ok(ensure_identity(d))).unwrap();
                cek(&v, "ensure_identity", FASE_A_TULIS_MAKS);
                if !kaya {
                    // keanggotaan team datang dari luar (mis. join/merge) tanpa menyentuh schema
                    v.mutate(|d| {
                        d.teams = data_kaya().teams;
                        Ok(())
                    })
                    .unwrap();
                }
                // Paket pembaruan Admin berisi `remove_requests` (field fase B) diterapkan
                let bundle = TeamBundle {
                    team_id: "t-1".into(),
                    team_name: "Tim Infra".into(),
                    epoch: 2,
                    updated_at: now_ms(),
                    snippets: vec![snip("fase-a-s", "dari-paket", None, now_ms(), false)],
                    is_admin_update: true,
                    remove_requests: vec!["budi".into()],
                    ..Default::default()
                };
                v.mutate(|d| apply_master_bundle(d, "t-1", bundle, true))
                    .unwrap();
                cek(
                    &v,
                    "apply_master_bundle (remove_requests)",
                    SCHEMA_TEAM_SYNC,
                );
                // `api_shared_json`/`api_shared_at` (field fase B)
                v.team_set_api_shared("t-1".into(), Some("{\"Requests\":[]}".into()))
                    .unwrap();
                cek(&v, "team_set_api_shared", SCHEMA_TEAM_SYNC);
                assert_eq!(
                    v.read_data(|d| d.schema),
                    SCHEMA_TEAM_SYNC,
                    "api_shared_at → 4"
                );
                // Admin mengeluarkan anggota biasa → `pending_removals` (field fase B), luring
                v.mutate(|d| {
                    d.teams[0].role = TeamRole::Admin;
                    Ok(())
                })
                .unwrap();
                rt.block_on(v.clone().team_remove_member(
                    "t-1".into(),
                    "budi".into(),
                    akun.clone(),
                ))
                .unwrap();
                cek(
                    &v,
                    "team_remove_member (Admin → pending_removals)",
                    SCHEMA_TEAM_SYNC,
                );
                assert!(v.read_data(|d| d.teams[0].pending_removals.iter().any(|l| l == "budi")));
                drop(v);
                // Berkas (bukan memori) dibuka ulang
                let ulang = Vault::unlock(path.clone(), pw.into()).unwrap();
                assert_eq!(
                    ulang.read_data(|d| d.schema),
                    SCHEMA_TEAM_SYNC,
                    "schema {s} kaya={kaya}: schema akhir di berkas"
                );
                drop(ulang);
                std::fs::remove_file(&path).ok();
            }
        }
    }

    fn vault_uji(nama: &str, data: VaultData) -> (Arc<Vault>, String) {
        let path = std::env::temp_dir()
            .join(format!(
                "goshell-test-{nama}-{}.goshell",
                uuid::Uuid::new_v4()
            ))
            .to_string_lossy()
            .into_owned();
        let v = Vault::create(path.clone(), "rahasia-panjang-1".into()).unwrap();
        v.mutate(|d| {
            *d = data;
            Ok(())
        })
        .unwrap();
        (v, path)
    }

    /// Share folder team hilang (`missing_share_syncs` naik, belum dicabut) menulis 4; share ditemukan lagi
    /// (penghitung kembali 0) tidak menurunkan schema.
    #[test]
    fn fase_b_missing_share_syncs_menulis_schema_4() {
        use crate::model::SCHEMA_TEAM_SYNC;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let akun = NextcloudAccount {
            server: "https://cloud.example.test".into(),
            login_name: "pemilik".into(),
            app_password: "x".into(),
        };
        let mut d = data_kaya();
        d.schema = 3;
        d.teams[0].role = TeamRole::Member;
        d.teams[0].missing_share_syncs = 0;
        let identity = d.team_identity.clone().unwrap();
        let (v, path) = vault_uji("fase-b-share", d);
        let mut report = TeamSyncReport {
            local_changed: false,
            new_proposals: 0,
            members_activated: 0,
            warnings: Vec::new(),
            revoked_teams: Vec::new(),
        };
        let mut putaran = |v: &Arc<Vault>| {
            let team = v.read_data(|d| d.teams[0].clone());
            rt.block_on(v.sync_as_member(
                &team,
                &identity,
                &akun,
                &[],
                true,
                &mut report,
                &mut Vec::new(),
            ))
            .unwrap();
            v.read_data(|d| d.teams[0].missing_share_syncs)
        };
        // Sinkron beruntun (mis. pengguna menyimpan berkali-kali) hanya dihitung sekali
        for _ in 0..5 {
            assert_eq!(putaran(&v), 1);
        }
        let jeda = std::time::Duration::from_millis(300);
        v.set_missing_share_interval(jeda);
        std::thread::sleep(jeda);
        assert_eq!(putaran(&v), 2);
        v.set_missing_share_interval(MISSING_SHARE_INTERVAL);
        assert_eq!(putaran(&v), 2);
        // Aplikasi dibuka ulang: hitungan lama tidak langsung naik, jedanya dimulai dari awal
        drop(v);
        let v = Vault::unlock(path.clone(), "rahasia-panjang-1".into()).unwrap();
        for _ in 0..3 {
            assert_eq!(putaran(&v), 2);
        }
        assert!(
            report.revoked_teams.is_empty() && !report.warnings.is_empty(),
            "{report:?}"
        );
        drop(v);
        let ulang = Vault::unlock(path.clone(), "rahasia-panjang-1".into()).unwrap();
        assert_eq!(ulang.read_data(|d| d.schema), SCHEMA_TEAM_SYNC);
        drop(ulang);
        std::fs::remove_file(&path).ok();
    }

    // ------------------------------------------------------------------ "pembaruan" palsu (data sama terus dilaporkan)

    fn paket(ts: i64, hosts: Vec<Host>) -> TeamBundle {
        TeamBundle {
            team_id: "t1".into(),
            team_name: "Tim".into(),
            epoch: 1,
            updated_at: ts,
            hosts,
            ..Default::default()
        }
    }

    fn team_uji(role: TeamRole) -> TeamMembership {
        let mut t: TeamMembership = data_kaya().teams[0].clone();
        t.id = "t1".into();
        t.role = role;
        t.members.clear();
        t.pending_removals.clear();
        t.api_shared_json = None;
        t
    }

    /// Penggabungan vault pribadi antar perangkat sendiri: versi dengan waktu lebih baru yang dipakai.
    fn sinkron_pribadi(d: &mut VaultData, cloud: &mut VaultData) {
        for r in cloud.hosts.clone() {
            match d.hosts.iter_mut().find(|l| l.id == r.id) {
                Some(l) if r.updated_at > l.updated_at => *l = r,
                Some(_) => {}
                None => d.hosts.push(r),
            }
        }
        cloud.hosts = d.hosts.clone();
    }

    #[test]
    fn palsu_anggota_mengisi_kredensial_tidak_bolak_balik_dengan_vault_pribadi() {
        let mut ketua = host_json("h", "DB", Some("t1"));
        ketua.strip_secrets = true;
        ketua.password = None;
        let mut d = VaultData::default();
        apply_master_bundle(&mut d, "t1", paket(1, vec![ketua.clone()]), false).unwrap();
        d.hosts[0].password = Some("lokal".into());
        d.hosts[0].updated_at = 50; // anggota mengisi kredensialnya sendiri
        let mut cloud = d.clone();
        for siklus in 0..3 {
            sinkron_pribadi(&mut d, &mut cloud);
            assert!(
                !apply_master_bundle(&mut d, "t1", paket(1, vec![ketua.clone()]), false).unwrap(),
                "siklus {siklus}: tidak ada yang berubah"
            );
            assert_eq!(d.hosts[0].password.as_deref(), Some("lokal"));
        }
        // Perubahan sungguhan dari ketua tetap masuk, dan bertahan setelah sinkron pribadi
        ketua.label = "DB baru".into();
        ketua.updated_at = 20;
        assert!(apply_master_bundle(&mut d, "t1", paket(2, vec![ketua.clone()]), false).unwrap());
        sinkron_pribadi(&mut d, &mut cloud);
        assert_eq!(
            (d.hosts[0].label.as_str(), d.hosts[0].password.as_deref()),
            ("DB baru", Some("lokal"))
        );
        assert!(!apply_master_bundle(&mut d, "t1", paket(2, vec![ketua]), false).unwrap());
    }

    #[test]
    fn palsu_item_dicabut_lalu_dibagikan_lagi_tidak_bolak_balik() {
        let h = host_json("h", "Web", Some("t1"));
        let mut d = VaultData::default();
        apply_master_bundle(&mut d, "t1", paket(1, vec![h.clone()]), false).unwrap();
        assert!(apply_master_bundle(&mut d, "t1", paket(2, vec![]), false).unwrap());
        let mut cloud = d.clone();
        assert!(apply_master_bundle(&mut d, "t1", paket(3, vec![h.clone()]), false).unwrap());
        for siklus in 0..3 {
            sinkron_pribadi(&mut d, &mut cloud);
            assert!(!d.hosts[0].deleted, "siklus {siklus}");
            assert!(
                !apply_master_bundle(&mut d, "t1", paket(3, vec![h.clone()]), false).unwrap(),
                "siklus {siklus}"
            );
        }
    }

    #[test]
    fn palsu_hash_paket_tetap_walau_banyak_host_dan_key_dependensi() {
        let mut d = VaultData::default();
        let mut t = team_uji(TeamRole::Master);
        t.updated_at = 1;
        d.teams.push(t.clone());
        for i in 0..12 {
            let mut k: SshKey = data_kaya().keys[0].clone();
            k.id = format!("k{i}");
            k.team_id = None;
            k.deleted = false;
            d.keys.push(k);
            d.hosts.push(host_json(&format!("jump{i}"), "Jump", None));
            let mut h = host_json(&format!("h{i}"), "H", Some("t1"));
            h.jump_host_id = Some(format!("jump{i}"));
            h.key_id = Some(format!("k{i}"));
            d.hosts.push(h);
        }
        let awal = bundle_hash(&build_master_bundle(&d, &t));
        for _ in 0..10 {
            assert_eq!(
                bundle_hash(&build_master_bundle(&d, &t)),
                awal,
                "isi sama harus menghasilkan hash sama"
            );
        }
    }

    #[test]
    fn palsu_gema_admin_tidak_mengubah_host_ketua() {
        let mut d = VaultData::default();
        d.teams.push(team_uji(TeamRole::Master));
        d.hosts.push(host_json("h", "Web", Some("t1"))); // agent forwarding & X11 menyala di sisi ketua
        let gema = d.hosts[0].clone();
        assert!(!apply_master_bundle(&mut d, "t1", paket(9, vec![gema.clone()]), true).unwrap());
        assert!(
            d.hosts[0].agent_forwarding && d.hosts[0].x11_forwarding,
            "setelan ketua tidak boleh dimatikan oleh gema Admin"
        );
        // Beda waktu saja (mis. Admin mengisi kredensial host tanpa rahasia) bukan perubahan
        d.hosts[0].agent_forwarding = false;
        d.hosts[0].x11_forwarding = false;
        let mut lebih_baru = d.hosts[0].clone();
        lebih_baru.updated_at = 99;
        assert!(!apply_master_bundle(&mut d, "t1", paket(9, vec![lebih_baru]), true).unwrap());
    }

    /// Item Admin yang sudah terbit tetapi belum diterapkan Ketua: absen di paket Admin lain yang lebih lama = belum
    /// tahu; absen di paket yang dibuat sesudah terbit = memang dicabut.
    #[test]
    fn tunda_absen_di_paket_admin_lain_bukan_pencabutan() {
        let t0 = 1_000 * MENIT;
        let mut d = VaultData::default();
        d.teams.push(team_uji(TeamRole::Master));
        let x = snip("x", "X", Some("t1"), t0, false);
        let hidup = |s: &VaultData| s.snippets.iter().any(|i| i.id == "x" && !i.deleted);
        let a1 = snip_bundle(t0, vec![x.clone()]);
        let a2_lama = snip_bundle(t0 + 10 * MENIT, vec![]);
        assert!(hidup(
            &stage_for_master(&d, "t1", &[a1.clone(), a2_lama.clone()], None, 0).0
        ));
        assert!(hidup(
            &stage_for_master(&d, "t1", &[a2_lama.clone(), a1], None, 0).0
        ));
        let terbit = snip_bundle(t0 + 20 * MENIT, vec![x]);
        assert!(hidup(
            &stage_for_master(&d, "t1", &[a2_lama], Some(&terbit), 0).0
        ));
        let dicabut = snip_bundle(t0 + 30 * MENIT, vec![]);
        let s = stage_for_master(&d, "t1", &[dicabut.clone()], Some(&terbit), 0).0;
        assert!(!hidup(&s) && diff_team_assets(&d, &s, "t1").is_none());
        // Dihitung ulang kapan pun hasilnya sama (kalau tidak, paket diunggah ulang pada setiap sinkron)
        let lagi = stage_for_master(&d, "t1", &[dicabut], Some(&terbit), 0).0;
        assert_eq!(s.snippets, lagi.snippets);
    }

    /// Koleksi API yang diubah Admin sesudah paket Ketua terbit tidak boleh tertimpa sebelum sempat dikirim.
    #[test]
    fn koleksi_api_admin_yang_lebih_baru_tidak_tertimpa() {
        let mut d = VaultData::default();
        let mut t = team_uji(TeamRole::Admin);
        t.api_shared_json = Some("baru".into());
        t.api_shared_at = 50;
        d.teams.push(t);
        let paket_api = |ts| TeamBundle {
            api_shared_json: Some("ketua".into()),
            ..snip_bundle(ts, vec![])
        };
        merge_team_assets(
            &mut d,
            "t1",
            &paket_api(40),
            MergeMode::AsAdmin,
            Some(HashMap::new()),
        );
        assert_eq!(d.teams[0].api_shared_json.as_deref(), Some("baru"));
        merge_team_assets(
            &mut d,
            "t1",
            &paket_api(60),
            MergeMode::AsAdmin,
            Some(HashMap::new()),
        );
        assert_eq!(d.teams[0].api_shared_json.as_deref(), Some("ketua"));
    }

    fn koneksi(host: &str) -> DbConnection {
        serde_json::from_value(serde_json::json!({
            "id": "db", "label": "Atlas", "engine": "mongodb", "host": host, "port": 27017, "username": "", "password": null,
            "database": "", "file_path": "", "tls": true, "ssh_host_id": null, "color": "#000000", "team_id": "t1", "updated_at": 5,
            "deleted": false
        }))
        .unwrap()
    }

    /// Password di dalam URI MongoDB diperlakukan sebagai rahasia, sama seperti kolom password.
    #[test]
    fn password_di_uri_mongodb_ikut_dirahasiakan() {
        let (utuh, tanpa) = (
            "mongodb+srv://app:rahasia@x.net/db",
            "mongodb+srv://app@x.net/db",
        );
        let mut ketua = VaultData {
            teams: vec![team_uji(TeamRole::Master)],
            databases: vec![koneksi(utuh)],
            ..Default::default()
        };
        let t = ketua.teams[0].clone();
        let b = build_master_bundle(&ketua, &t);
        assert_eq!(b.databases[0].host, utuh);
        assert_eq!(
            exposed_credentials(&b),
            ["Database: Atlas (mongodb+srv://app@x.net/db:27017)"]
        );

        ketua.databases[0].strip_secrets = true;
        let b = build_master_bundle(&ketua, &t);
        assert_eq!(b.databases[0].host, tanpa);
        assert!(
            exposed_credentials(&b).is_empty()
                && !serde_json::to_string(&b).unwrap().contains("rahasia@")
        );

        // Admin mengganti labelnya: URI Ketua yang berisi password tidak boleh hilang
        let mut edit = b.clone();
        edit.databases[0].label = "Atlas baru".into();
        edit.databases[0].updated_at = 9;
        merge_team_assets(
            &mut ketua,
            "t1",
            &edit,
            MergeMode::AsMaster,
            Some(HashMap::new()),
        );
        assert_eq!(
            (
                ketua.databases[0].label.as_str(),
                ketua.databases[0].host.as_str()
            ),
            ("Atlas baru", utuh)
        );
    }

    #[test]
    fn pembaruan_massal_tidak_menyentuh_item_lain() {
        let mut lain = team_uji(TeamRole::Master);
        lain.id = "t2".into();
        let hosts = vec![
            host_json("pribadi", "P", None),
            host_json("team-ini", "A", Some("t1")),
            host_json("team-lain", "B", Some("t2")),
        ];
        let (v, path) = vault_uji(
            "massal",
            VaultData {
                teams: vec![team_uji(TeamRole::Master), lain],
                hosts,
                ..Default::default()
            },
        );
        let keluar = |id: &str| TeamAssetUpdate {
            kind: TeamRecordKind::Host,
            record_id: id.into(),
            in_team: false,
            strip_secrets: false,
        };
        let n = v
            .team_apply_asset_updates(
                "t1".into(),
                ["pribadi", "team-ini", "team-lain", "tidak-ada"]
                    .map(keluar)
                    .to_vec(),
            )
            .unwrap();
        assert_eq!(n, 1);
        let milik = |id: &str| {
            v.read_data(|d| {
                d.hosts
                    .iter()
                    .find(|h| h.id == id)
                    .map(|h| (h.team_id.clone(), h.updated_at))
                    .unwrap()
            })
        };
        assert_eq!(milik("pribadi"), (None, 1));
        assert_eq!(milik("team-lain"), (Some("t2".into()), 1));
        assert!(milik("team-ini").0.is_none() && milik("team-ini").1 > 1);
        std::fs::remove_file(path).ok();
    }

    fn anggota(login: &str, status: TeamMemberStatus, invited_at: i64) -> TeamMemberRecord {
        TeamMemberRecord {
            login: login.into(),
            display_name: String::new(),
            email: String::new(),
            role: TeamRole::Member,
            status,
            ed25519_pk: String::new(),
            x25519_pk: String::new(),
            share_id: None,
            invite_key_check: None,
            invited_at,
            joined_at: None,
        }
    }

    /// Dua perangkat Ketua mengubah hal berbeda di team yang sama: hasil gabungannya sama dari arah mana pun, dan berhenti.
    #[test]
    fn catatan_team_dua_perangkat_digabung_sama_dari_kedua_arah() {
        let asal = TeamMembership {
            epoch: 1,
            team_key: "k1".into(),
            prev_team_keys: vec![],
            updated_at: 10,
            reviews: vec![],
            api_shared_at: 0,
            members: vec![
                anggota("budi", TeamMemberStatus::Active, 1),
                anggota("citra", TeamMemberStatus::Active, 1),
            ],
            ..team_uji(TeamRole::Master)
        };
        let keputusan = |id: &str, at: i64, decision| TeamReviewRecord {
            member_login: "budi".into(),
            kind: TeamRecordKind::Host,
            record_id: id.into(),
            decision,
            decided_at: at,
            record_updated_at: 1,
        };
        let mut a = asal.clone(); // mengeluarkan citra (kunci dirotasi), menerima usulan h1
        a.members[1].status = TeamMemberStatus::Removed;
        a.epoch = 2;
        a.team_key = "k2".into();
        a.prev_team_keys = vec![TeamEpochKey {
            epoch: 1,
            key_hex: "k1".into(),
        }];
        a.reviews = vec![keputusan("h1", 20, TeamReviewDecision::Integrated)];
        a.updated_at = 20;
        let mut b = asal.clone(); // mengundang dedi, menahan usulan h1 lebih dulu, membagikan koleksi API
        b.members
            .push(anggota("dedi", TeamMemberStatus::Pending, 30));
        b.reviews = vec![
            keputusan("h1", 15, TeamReviewDecision::KeepMember),
            keputusan("h2", 15, TeamReviewDecision::KeepMember),
        ];
        b.api_shared_json = Some("[1]".into());
        b.api_shared_at = 25;
        b.updated_at = 30;

        let gabung = |x: &TeamMembership, y: &TeamMembership| {
            let mut l = vec![x.clone()];
            let flags = merge_teams(&mut l, vec![y.clone()]);
            (l.pop().unwrap(), flags)
        };
        let normal = |mut t: TeamMembership| {
            t.members.sort_by(|x, y| x.login.cmp(&y.login));
            t.reviews.sort_by(|x, y| x.record_id.cmp(&y.record_id));
            t
        };
        let (ab, ba) = (gabung(&a, &b), gabung(&b, &a));
        assert_eq!((ab.1, ba.1), ((true, true), (true, true)));
        let (ab, ba) = (normal(ab.0), normal(ba.0));
        assert_eq!(ab, ba);
        assert_eq!(
            (
                ab.epoch,
                ab.team_key.as_str(),
                ab.api_shared_json.as_deref()
            ),
            (2, "k2", Some("[1]"))
        );
        assert_eq!(
            ab.members
                .iter()
                .map(|m| (m.login.as_str(), m.status))
                .collect::<Vec<_>>(),
            [
                ("budi", TeamMemberStatus::Active),
                ("citra", TeamMemberStatus::Removed),
                ("dedi", TeamMemberStatus::Pending),
            ]
        );
        assert_eq!(
            ab.reviews.iter().map(|r| r.decision).collect::<Vec<_>>(),
            [
                TeamReviewDecision::Integrated,
                TeamReviewDecision::KeepMember
            ]
        );
        assert!(
            ab.prev_team_keys.iter().any(|k| k.key_hex == "k1")
                && !ab.prev_team_keys.iter().any(|k| k.key_hex == "k2")
        );
        // Kedua perangkat menerima hasilnya, lalu tidak ada lagi yang perlu dikirim
        assert_eq!(gabung(&a, &ab).0, ab);
        assert_eq!(gabung(&ab, &ab), (ab.clone(), (false, false)));

        // Team yang dibubarkan tidak hidup lagi walau perangkat lain mengubahnya belakangan
        let bubar = TeamMembership {
            deleted: true,
            updated_at: 25,
            ..a.clone()
        };
        for (x, y) in [(&bubar, &b), (&b, &bubar)] {
            let t = gabung(x, y).0;
            assert!(t.deleted && t.updated_at > b.updated_at);
        }
        // Tanpa perubahan di dua sisi: versi terbaru dipakai apa adanya
        let mut baru = asal.clone();
        baru.name = "Nama baru".into();
        baru.updated_at = 11;
        assert_eq!(gabung(&asal, &baru), (baru.clone(), (true, false)));
        assert_eq!(gabung(&baru, &asal), (baru, (false, true)));
    }
}
