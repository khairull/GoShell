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
use crate::model::{DbConnection, Host, PortForward, Record, Snippet, SshKey, VaultData, now_ms};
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
    /// (Anggota/Admin) berapa sync berturut-turut share folder team tidak ditemukan; lihat [`REVOKE_AFTER_MISSING`].
    #[serde(default)]
    pub missing_share_syncs: u32,
    /// Waktu (ms) koleksi API bersama terakhir diubah — cegah paket Admin yang lama menimpa koleksi terbaru.
    #[serde(default)]
    pub api_shared_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Share folder team harus hilang pada sekian sync berturut-turut sebelum data team di perangkat ini dibersihkan,
/// supaya gangguan sesaat di Nextcloud tidak menghapus apa pun.
const REVOKE_AFTER_MISSING: u32 = 3;

/// Share yang hilang dihitung paling banyak sekali per jeda ini, berapa pun seringnya sinkron berjalan (setiap simpan
/// memicu sinkron). Data team baru dibersihkan setelah share hilang sedikitnya dua kali jeda ini.
pub(crate) const MISSING_SHARE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(600);

impl Record for TeamMembership {
    fn id(&self) -> &str {
        &self.id
    }
    fn ts(&self) -> i64 {
        self.updated_at
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn touch(&mut self, deleted: bool) {
        self.updated_at = now_ms();
        self.deleted = deleted;
    }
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

fn open_envelope(
    blob: &[u8],
    expected_kind: &str,
    expected_team_id: &str,
    expected_sender_pk_hex: &str,
    keys_by_epoch: &[(u32, String)],
) -> Result<(TeamBundle, u32), CoreError> {
    let env: TeamEnvelope =
        serde_json::from_slice(blob).map_err(|_| team_err("format berkas team tidak dikenal"))?;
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

    let key_hex = keys_by_epoch
        .iter()
        .find(|(ep, _)| *ep == env.epoch)
        .map(|(_, k)| k.as_str())
        .ok_or_else(|| team_err(format!("kunci team epoch {} tidak tersedia", env.epoch)))?;
    let key = Zeroizing::new(decode_32(key_hex, "team_key")?);
    let plain = Zeroizing::new(
        XChaCha20Poly1305::new((&*key).into())
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &ct,
                    aad: &aad,
                },
            )
            .map_err(|_| team_err("dekripsi data team gagal"))?,
    );
    let bundle: TeamBundle = serde_json::from_slice(&plain)?;
    Ok((bundle, env.epoch))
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

fn bundle_hash(b: &TeamBundle) -> String {
    let mut clone = b.clone();
    clone.updated_at = 0;
    let raw = serde_json::to_vec(&clone).unwrap_or_default();
    crypto::hex(&Sha256::digest(&raw))
}

fn bundle_is_empty(b: &TeamBundle) -> bool {
    b.hosts.is_empty()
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
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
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
            if let Ok(existing) = ocs_find_outgoing_share(a, folder_path, share_with).await {
                if let Some(id) = existing {
                    return Ok(id);
                }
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
        .unwrap_or_default();
    Ok(id)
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
    if !r.status().is_success() {
        return Ok(None);
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.bytes().await.map_err(team_err)?).unwrap_or_default();
    let Some(arr) = v["ocs"]["data"].as_array() else {
        return Ok(None);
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
    if r.status() == StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth {
            provider: "GoCloud".into(),
        });
    }
    Ok(())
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
    let Some(arr) = v["ocs"]["data"].as_array() else {
        return Ok(Vec::new());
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

    // Otomatis ikut sertakan host dependensi (jump host, host tunnel DB, host port forward) agar login/tunnel
    // di sisi anggota langsung bekerja tanpa harus memilih dependensi satu per satu.
    // (BTreeSet: urutan tetap, supaya paket berisi sama tidak dianggap berubah lalu diunggah ulang tiap sinkron)
    let mut extra_host_ids: BTreeSet<String> = BTreeSet::new();
    for f in forwards.iter().filter(|x| !x.deleted) {
        if !f.host_id.is_empty() {
            extra_host_ids.insert(f.host_id.clone());
        }
    }
    for c in databases.iter().filter(|x| !x.deleted) {
        if let Some(hid) = &c.ssh_host_id {
            extra_host_ids.insert(hid.clone());
        }
    }
    for h in hosts.iter().filter(|x| !x.deleted) {
        if let Some(jid) = &h.jump_host_id {
            extra_host_ids.insert(jid.clone());
        }
    }
    for hid in extra_host_ids {
        if !hosts.iter().any(|x| x.id == hid) {
            if let Some(mut dep) = d.hosts.iter().find(|x| !x.deleted && x.id == hid).cloned() {
                dep.team_id = Some(team.id.clone());
                hosts.push(dep);
            }
        }
    }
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
    let admin_logins: Vec<String> = team
        .members
        .iter()
        .filter(|m| m.status == TeamMemberStatus::Active && m.role == TeamRole::Admin)
        .map(|m| m.login.clone())
        .collect();
    let member_directory: Vec<TeamDirectoryEntry> = team
        .members
        .iter()
        .filter(|m| m.status != TeamMemberStatus::Removed)
        .map(|m| TeamDirectoryEntry {
            login: m.login.clone(),
            display_name: m.display_name.clone(),
            email: m.email.clone(),
            role: m.role,
            status: m.status,
            ed25519_pk: m.ed25519_pk.clone(),
            x25519_pk: m.x25519_pk.clone(),
            invited_at: m.invited_at,
            joined_at: m.joined_at,
        })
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
        api_shared_json: team.api_shared_json.clone(),
        master_display: team.master_display.clone(),
        admin_logins,
        member_directory,
        is_admin_update: false,
        remove_requests: Vec::new(),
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
        api_shared_json: None,
        master_display: String::new(),
        admin_logins: Vec::new(),
        member_directory: Vec::new(),
        is_admin_update: false,
        remove_requests: Vec::new(),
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

/// Cara menggabungkan paket team ke data lokal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeMode {
    /// Anggota biasa: paket Ketua berlaku penuh.
    Full,
    /// Admin menerima data Ketua: editan lokal yang lebih baru dipertahankan; waktu sama = versi Ketua.
    AsAdmin,
    /// Ketua menerima pembaruan Admin: hanya versi yang benar-benar lebih baru; waktu sama = versi Ketua.
    AsMaster,
    /// Ketua memulihkan isi paket yang pernah ia terbitkan (pembaruan Admin yang belum ia terapkan). Hanya menambah /
    /// memperbarui, tidak pernah menghapus karena absen. Waktu dikurangi `shift` saat disimpan ke vault, supaya versi
    /// utuh dari vault pribadi (dengan rahasia) tetap menang.
    Recover { shift: i64 },
}

/// Record vault yang bisa menjadi aset team.
trait TeamItem: Record + PartialEq + Serialize {
    const KIND: TeamRecordKind;
    fn list(d: &VaultData) -> &Vec<Self>;
    fn list_mut(d: &mut VaultData) -> &mut Vec<Self>;
    fn deleted(&self) -> bool;
    fn set_deleted_at(&mut self, ts: i64);
    fn set_ts(&mut self, ts: i64);
    fn team(&self) -> &Option<String>;
    fn proposed(&self) -> &Option<String>;
    fn assign(&mut self, team_id: &str);
    fn strips(&self) -> bool;
    fn name(&self) -> String;
    /// Validasi sebelum data team masuk ke vault.
    fn check(&self) -> Result<(), CoreError> {
        Ok(())
    }
    /// Pertahankan kredensial lokal pada item tanpa rahasia (`strip_secrets`).
    fn keep_credentials(&mut self, _local: &Self) {}
    /// Setelan yang tidak boleh dipaksakan dari team; `local` = versi Ketua sendiri yang dipertahankan.
    fn sanitize(&mut self, _local: Option<&Self>) {}
}

macro_rules! team_item {
    ($t:ty, $list:ident, $kind:ident, $name:expr, { $($extra:item)* }) => {
        impl TeamItem for $t {
            const KIND: TeamRecordKind = TeamRecordKind::$kind;
            fn list(d: &VaultData) -> &Vec<Self> { &d.$list }
            fn list_mut(d: &mut VaultData) -> &mut Vec<Self> { &mut d.$list }
            fn deleted(&self) -> bool { self.deleted }
            fn set_deleted_at(&mut self, ts: i64) { self.deleted = true; self.updated_at = ts; }
            fn set_ts(&mut self, ts: i64) { self.updated_at = ts; }
            fn team(&self) -> &Option<String> { &self.team_id }
            fn proposed(&self) -> &Option<String> { &self.proposed_team_id }
            fn assign(&mut self, team_id: &str) { self.team_id = Some(team_id.to_string()); self.proposed_team_id = None; }
            fn strips(&self) -> bool { self.strip_secrets }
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
        // Host dari team tidak boleh membuka akses ke SSH agent / layar X anggota: server tujuan dipilih pengelola team,
        // jadi agent forwarding & X11 selalu dimatikan di sisi penerima. Ketua tetap memakai setelannya sendiri.
        fn sanitize(&mut self, local: Option<&Self>) {
            self.agent_forwarding = local.is_some_and(|l| l.agent_forwarding);
            self.x11_forwarding = local.is_some_and(|l| l.x11_forwarding);
        }
    }
);
team_item!(SshKey, keys, SshKey, |k| k.label.clone(), {
    fn keep_credentials(&mut self, local: &Self) {
        self.private_key = local.private_key.clone();
        self.passphrase = local.passphrase.clone();
    }
});
team_item!(Snippet, snippets, Snippet, |s| s.label.clone(), {});
team_item!(PortForward, forwards, PortForward, |f| f.label.clone(), {
    fn check(&self) -> Result<(), CoreError> {
        if !self.bind_address.trim().is_empty() {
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
        if self.engine != crate::model::DbEngine::Sqlite && !self.host.trim().is_empty() {
            validate::check_hostname("host database", &self.host)?;
        }
        Ok(())
    }
    fn keep_credentials(&mut self, local: &Self) {
        self.password = local.password.clone();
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

/// Gabungkan satu jenis aset. Item yang isinya sama tidak disentuh, termasuk waktunya: dulu waktu yang berbeda saja
/// sudah dianggap perubahan, lalu bolak-balik dengan vault pribadi pada setiap sinkron.
fn merge_team_items<T: TeamItem>(
    d: &mut VaultData,
    team_id: &str,
    incoming: &[T],
    mode: MergeMode,
    bundle_ts: i64,
    protect: &HashSet<String>,
) -> Result<u32, CoreError> {
    let mut skipped = 0u32;
    let list = T::list_mut(d);
    let ids: HashSet<&str> = incoming.iter().map(|x| x.id()).collect();
    for x in incoming {
        if !x.deleted() {
            x.check()?;
        }
        let mut x = x.clone();
        x.assign(team_id);
        let Some(i) = list.iter().position(|l| l.id() == x.id()) else {
            x.sanitize(None);
            if let MergeMode::Recover { shift } = mode {
                x.set_ts(x.ts() - shift);
            }
            list.push(x);
            continue;
        };
        let local = &list[i];
        if !owned_by_team(local.team(), local.proposed(), team_id) {
            skipped += 1;
            continue;
        }
        let keep_local = match mode {
            MergeMode::Full => false,
            MergeMode::AsAdmin => local.ts() > x.ts(),
            MergeMode::AsMaster | MergeMode::Recover { .. } => local.ts() >= x.ts(),
        };
        if keep_local {
            continue;
        }
        x.sanitize(
            if matches!(mode, MergeMode::AsMaster | MergeMode::Recover { .. }) {
                Some(local)
            } else {
                None
            },
        );
        if x.strips() && !x.deleted() {
            x.keep_credentials(local);
        }
        if same_content(local, &x) {
            continue;
        }
        match mode {
            // Harus lebih baru dari versi lokal, supaya vault pribadi di perangkat lain tidak mengembalikan versi lama
            MergeMode::Full => x.set_ts(x.ts().max(local.ts() + 1)),
            MergeMode::Recover { shift } => x.set_ts((x.ts() - shift).max(local.ts())),
            _ => {}
        }
        list[i] = x;
    }
    // Item yang dicabut dari team dihapus. Mode dua arah: item lokal yang dibuat/diubah sesudah paket dibuat (mis.
    // snippet baru milik Admin/ketua) tidak boleh ikut terhapus.
    if !matches!(mode, MergeMode::Recover { .. }) {
        for l in list.iter_mut().filter(|l| {
            !l.deleted()
                && l.team().as_deref() == Some(team_id)
                && !ids.contains(l.id())
                && !protect.contains(l.id())
                && (mode == MergeMode::Full || l.ts().saturating_add(MERGE_SKEW_MS) <= bundle_ts)
        }) {
            let ts = bundle_ts.max(l.ts() + 1); // bukan jam sekarang: hasil hitung ulang harus selalu sama
            l.set_deleted_at(ts);
        }
    }
    Ok(skipped)
}

/// Gabungkan aset (host, key, snippet, forward, database, koleksi API) dari `bundle` ke data team lokal. Tidak pernah
/// menyentuh `known_hosts`. `protect` = id yang tidak boleh dihapus hanya karena absen di paket ini.
fn merge_team_assets(
    d: &mut VaultData,
    team_id: &str,
    b: &TeamBundle,
    mode: MergeMode,
    protect: &HashSet<String>,
) -> Result<(), CoreError> {
    let ts = b.updated_at;
    let mut skipped = merge_team_items(d, team_id, &b.hosts, mode, ts, protect)?;
    skipped += merge_team_items(d, team_id, &b.keys, mode, ts, protect)?;
    skipped += merge_team_items(d, team_id, &b.snippets, mode, ts, protect)?;
    skipped += merge_team_items(d, team_id, &b.forwards, mode, ts, protect)?;
    skipped += merge_team_items(d, team_id, &b.databases, mode, ts, protect)?;

    let mut api_changed = false;
    if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team_id) {
        // Antar-pengelola: koleksi API hanya diambil bila paketnya lebih baru dari perubahan terakhir di sini
        if (mode == MergeMode::Full || ts > t.api_shared_at)
            && t.api_shared_json != b.api_shared_json
        {
            t.api_shared_json = b.api_shared_json.clone();
            t.api_shared_at = ts;
            t.touch(false);
            api_changed = true;
        }
    }
    if api_changed {
        mark_team_sync(d);
    }
    if skipped > 0 {
        crate::audit::record(
            "team.skip_conflict",
            team_id,
            &format!("{skipped} item team dilewati: ID sama dengan data pribadi"),
            false,
        );
    }
    Ok(())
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
        // Admin: anggota yang sudah ia keluarkan tetap tampil "dikeluarkan" sampai Ketua mengeksekusinya
        t.pending_removals.retain(|l| {
            next_members
                .iter()
                .any(|m| m.login.eq_ignore_ascii_case(l) && m.status != TeamMemberStatus::Removed)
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

/// Terapkan paket ketua secara utuh (bergabung pertama kali). `merge == true`: gabung dua arah antar-pengelola.
/// Mengembalikan true bila ada yang berubah.
fn apply_master_bundle(
    d: &mut VaultData,
    team_id: &str,
    bundle: TeamBundle,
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
    merge_team_assets(&mut staged, team_id, &bundle, mode, &HashSet::new())?;
    let assets = !diff_all_items(d, &staged, team_id).is_empty()
        || diff_team_assets(d, &staged, team_id).is_some();
    *d = staged;
    Ok(apply_team_meta(d, team_id, &bundle, true) || assets)
}

fn bundle_live_ids(b: &TeamBundle) -> HashSet<String> {
    let mut ids = HashSet::new();
    ids.extend(b.hosts.iter().filter(|x| !x.deleted).map(|x| x.id.clone()));
    ids.extend(b.keys.iter().filter(|x| !x.deleted).map(|x| x.id.clone()));
    ids.extend(
        b.snippets
            .iter()
            .filter(|x| !x.deleted)
            .map(|x| x.id.clone()),
    );
    ids.extend(
        b.forwards
            .iter()
            .filter(|x| !x.deleted)
            .map(|x| x.id.clone()),
    );
    ids.extend(
        b.databases
            .iter()
            .filter(|x| !x.deleted)
            .map(|x| x.id.clone()),
    );
    ids
}

/// Keadaan vault Ketua bila semua pembaruan Admin diterapkan, dihitung di salinan. `published` = isi `data.goshell`
/// yang terakhir diterbitkan: pembaruan Admin yang belum diterapkan Ketua tetap ada di sana walau Admin-nya sudah
/// tidak terjangkau, jadi tidak boleh hilang saat paket baru dibuat.
fn stage_for_master(
    d: &VaultData,
    team_id: &str,
    admin: &[TeamBundle],
    published: Option<&TeamBundle>,
    shift: i64,
) -> Result<VaultData, CoreError> {
    let mut staged = d.clone();
    if let Some(p) = published {
        merge_team_assets(
            &mut staged,
            team_id,
            p,
            MergeMode::Recover { shift },
            &HashSet::new(),
        )?;
    }
    // Item baru dari satu Admin belum dikenal Admin lain: absennya di paket Admin lain bukan berarti dicabut
    let known = bundle_live_ids(&TeamBundle {
        hosts: d.hosts.clone(),
        keys: d.keys.clone(),
        snippets: d.snippets.clone(),
        forwards: d.forwards.clone(),
        databases: d.databases.clone(),
        ..Default::default()
    });
    // (kecuali paketnya dibuat sesudah item itu terbit: Admin itu sudah melihatnya, jadi memang ia cabut).
    let fresh: HashSet<String> = admin
        .iter()
        .chain(published)
        .flat_map(bundle_live_ids)
        .filter(|id| !known.contains(id))
        .collect();
    let seen = published.map(bundle_live_ids).unwrap_or_default();
    for ab in admin {
        let after_publish = published.is_some_and(|p| ab.updated_at > p.updated_at);
        let protect = fresh
            .iter()
            .filter(|id| !(after_publish && seen.contains(*id)))
            .cloned()
            .collect();
        merge_team_assets(&mut staged, team_id, ab, MergeMode::AsMaster, &protect)?;
    }
    Ok(staged)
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
                summary: format!("{:?} · {}:{}", c.engine, c.host, c.port),
                has_secrets: c.password.is_some(),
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

fn exposed_credentials(d: &VaultData, team: &TeamMembership) -> Vec<String> {
    // Dihitung dari isi paket yang benar-benar dibagikan, termasuk host dependensi (jump host, host tunnel DB/forward)
    // dan SSH key yang ikut otomatis. Item bertanda strip_secrets sudah dikosongkan kredensialnya oleh build_master_bundle.
    let b = build_master_bundle(d, team);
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
        if c.password.is_some() {
            list.push(format!("Database: {} ({}:{})", c.label, c.host, c.port));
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
                if x.team_id.as_deref() == Some(team_id) {
                    if !x.deleted {
                        n += 1;
                    }
                    x.touch(true);
                } else if x.proposed_team_id.as_deref() == Some(team_id) {
                    x.proposed_team_id = None;
                    x.touch(false);
                }
            }
        };
    }
    purge!(d.hosts);
    purge!(d.keys);
    purge!(d.snippets);
    purge!(d.forwards);
    purge!(d.databases);
    if let Some(t) = d.teams.iter_mut().find(|x| x.id == team_id) {
        t.team_key.clear();
        t.prev_team_keys.clear();
        t.member_snapshots.clear();
        t.api_shared_json = None;
        t.pending_removals.clear();
        t.missing_share_syncs = 0;
        t.touch(true);
    }
    n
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
            let can_manage = d
                .teams
                .iter()
                .any(|t| !t.deleted && t.id == team_id && t.role.can_manage());
            if !can_manage {
                return Err(CoreError::Invalid {
                    msg: "Hanya Ketua Tim atau Admin yang dapat mengelola aset team".into(),
                });
            }
            let mut changed = 0u32;
            for u in updates {
                let new_tid = if u.in_team {
                    Some(team_id.clone())
                } else {
                    None
                };
                macro_rules! apply_one {
                    ($list:expr) => {{
                        let cur_tid = $list
                            .iter()
                            .find(|x| !x.deleted && x.id == u.record_id)
                            .and_then(|x| x.team_id.clone());
                        if is_member_readonly(d, cur_tid.as_deref()) {
                            continue;
                        }
                        if let Some(item) =
                            $list.iter_mut().find(|x| !x.deleted && x.id == u.record_id)
                        {
                            let new_strip = if u.in_team { u.strip_secrets } else { false };
                            if item.team_id != new_tid || item.strip_secrets != new_strip {
                                item.team_id = new_tid;
                                if item.team_id.is_some() {
                                    item.proposed_team_id = None;
                                }
                                item.strip_secrets = new_strip;
                                item.touch(false);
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

            let mut item_label = record_id.clone();
            let mut rec_updated = now_ms();

            if integrate {
                match kind {
                    TeamRecordKind::Host => {
                        let mut h = snap
                            .bundle
                            .hosts
                            .iter()
                            .find(|x| x.id == record_id)
                            .ok_or(CoreError::NotFound)?
                            .clone();
                        validate::validate_host(h.clone())?;
                        item_label = if h.label.is_empty() {
                            h.hostname.clone()
                        } else {
                            h.label.clone()
                        };
                        rec_updated = h.updated_at;
                        // Ikut integrasikan SSH key yang dipakai host ini bila ada di snapshot member
                        if let Some(kid) = h.key_id.clone() {
                            if let Some(mut k) =
                                snap.bundle.keys.iter().find(|x| x.id == kid).cloned()
                            {
                                k.team_id = Some(team_id.clone());
                                k.proposed_team_id = None;
                                k.origin = Some(member_login.clone());
                                k.strip_secrets = strip_secrets;
                                k.touch(false);
                                upsert_by_id(&mut d.keys, k);
                            }
                        }
                        h.team_id = Some(team_id.clone());
                        h.proposed_team_id = None;
                        h.origin = Some(member_login.clone());
                        h.strip_secrets = strip_secrets;
                        h.touch(false);
                        upsert_by_id(&mut d.hosts, h);
                    }
                    TeamRecordKind::SshKey => {
                        let mut k = snap
                            .bundle
                            .keys
                            .iter()
                            .find(|x| x.id == record_id)
                            .ok_or(CoreError::NotFound)?
                            .clone();
                        item_label = k.label.clone();
                        rec_updated = k.updated_at;
                        k.team_id = Some(team_id.clone());
                        k.proposed_team_id = None;
                        k.origin = Some(member_login.clone());
                        k.strip_secrets = strip_secrets;
                        k.touch(false);
                        upsert_by_id(&mut d.keys, k);
                    }
                    TeamRecordKind::Snippet => {
                        let mut s = snap
                            .bundle
                            .snippets
                            .iter()
                            .find(|x| x.id == record_id)
                            .ok_or(CoreError::NotFound)?
                            .clone();
                        item_label = s.label.clone();
                        rec_updated = s.updated_at;
                        s.team_id = Some(team_id.clone());
                        s.proposed_team_id = None;
                        s.origin = Some(member_login.clone());
                        s.touch(false);
                        upsert_by_id(&mut d.snippets, s);
                    }
                    TeamRecordKind::PortForward => {
                        let mut f = snap
                            .bundle
                            .forwards
                            .iter()
                            .find(|x| x.id == record_id)
                            .ok_or(CoreError::NotFound)?
                            .clone();
                        if !f.bind_address.trim().is_empty() {
                            validate::check_hostname("bind_address", &f.bind_address)?;
                        }
                        if f.kind != crate::model::ForwardKind::Dynamic
                            && !f.dest_host.trim().is_empty()
                        {
                            validate::check_hostname("dest_host", &f.dest_host)?;
                        }
                        item_label = f.label.clone();
                        rec_updated = f.updated_at;
                        f.team_id = Some(team_id.clone());
                        f.proposed_team_id = None;
                        f.origin = Some(member_login.clone());
                        f.touch(false);
                        upsert_by_id(&mut d.forwards, f);
                    }
                    TeamRecordKind::Database => {
                        let mut c = snap
                            .bundle
                            .databases
                            .iter()
                            .find(|x| x.id == record_id)
                            .ok_or(CoreError::NotFound)?
                            .clone();
                        if c.engine != crate::model::DbEngine::Sqlite && !c.host.trim().is_empty() {
                            validate::check_hostname("host database", &c.host)?;
                        }
                        item_label = c.label.clone();
                        rec_updated = c.updated_at;
                        c.team_id = Some(team_id.clone());
                        c.proposed_team_id = None;
                        c.origin = Some(member_login.clone());
                        c.strip_secrets = strip_secrets;
                        c.touch(false);
                        upsert_by_id(&mut d.databases, c);
                    }
                }
            } else {
                // Ambil label & updated_at untuk dicatat di review
                match kind {
                    TeamRecordKind::Host => {
                        if let Some(x) = snap.bundle.hosts.iter().find(|x| x.id == record_id) {
                            item_label = x.label.clone();
                            rec_updated = x.updated_at;
                        }
                    }
                    TeamRecordKind::SshKey => {
                        if let Some(x) = snap.bundle.keys.iter().find(|x| x.id == record_id) {
                            item_label = x.label.clone();
                            rec_updated = x.updated_at;
                        }
                    }
                    TeamRecordKind::Snippet => {
                        if let Some(x) = snap.bundle.snippets.iter().find(|x| x.id == record_id) {
                            item_label = x.label.clone();
                            rec_updated = x.updated_at;
                        }
                    }
                    TeamRecordKind::PortForward => {
                        if let Some(x) = snap.bundle.forwards.iter().find(|x| x.id == record_id) {
                            item_label = x.label.clone();
                            rec_updated = x.updated_at;
                        }
                    }
                    TeamRecordKind::Database => {
                        if let Some(x) = snap.bundle.databases.iter().find(|x| x.id == record_id) {
                            item_label = x.label.clone();
                            rec_updated = x.updated_at;
                        }
                    }
                }
            }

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
            t.api_shared_at = now_ms();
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
    /// Buat team baru di Nextcloud (akun ini menjadi Master).
    pub async fn team_create(
        self: Arc<Self>,
        name: String,
        account: NextcloudAccount,
    ) -> Result<TeamSummary, CoreError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(CoreError::Invalid {
                msg: "Nama team tidak boleh kosong".into(),
            });
        }
        let team_id = uuid::Uuid::new_v4().to_string();
        let folder_name = format!("goshell-team-{}", &team_id[..8]);
        let team_key: [u8; 32] = crypto::random();
        let master_display = match crate::sync::nextcloud_user_profile(account.clone()).await {
            Ok(p) => format_user_display(&account.login_name, &p.display_name, &p.email),
            Err(_) => account.login_name.clone(),
        };

        let (identity, team, bundle) = self.mutate(|d| {
            let id = ensure_identity(d);
            let t = TeamMembership {
                id: team_id.clone(),
                name: name.clone(),
                role: TeamRole::Master,
                provider: "nextcloud".into(),
                server: account.server.clone(),
                master_login: account.login_name.clone(),
                master_display: master_display.clone(),
                master_ed25519_pk: id.ed25519_pk_hex()?,
                master_x25519_pk: id.x25519_pk_hex()?,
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
            let bundle = build_master_bundle(d, &t);
            d.teams.push(t.clone());
            Ok((id, t, bundle))
        })?;

        nc_mkcol_path(&account, &["GoShell", "teams", &folder_name]).await?;
        nc_mkcol_path(&account, &["GoShell", "teams", &folder_name, "keys"]).await?;
        let hash = bundle_hash(&bundle);
        let env = seal_envelope(
            "team_data",
            &team.id,
            team.epoch,
            &account.login_name,
            &identity,
            &team.team_key,
            &bundle,
        )?;
        nc_put(
            &account,
            &format!("GoShell/teams/{folder_name}/data.goshell"),
            env,
        )
        .await?;
        let _ = self.mutate(|d| {
            if let Some(t) = d.teams.iter_mut().find(|x| x.id == team.id) {
                t.last_pushed_hash = Some(hash);
            }
            Ok(())
        });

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
    pub async fn team_invite(
        self: Arc<Self>,
        team_id: String,
        member_login: String,
        account: NextcloudAccount,
    ) -> Result<TeamInviteResult, CoreError> {
        let input = member_login.trim().to_string();
        if input.is_empty() {
            return Err(CoreError::Invalid {
                msg: "Username atau email Nextcloud member tidak boleh kosong".into(),
            });
        }
        let resolved = ocs_resolve_user(&account, &input).await?;
        let member_login = resolved.login.clone();
        if member_login.eq_ignore_ascii_case(&account.login_name) {
            return Err(CoreError::Invalid {
                msg: "Tidak dapat mengundang akun sendiri".into(),
            });
        }
        let team = self
            .read_data(|d| {
                d.teams
                    .iter()
                    .find(|t| !t.deleted && t.id == team_id && t.role.can_manage())
                    .cloned()
            })
            .ok_or(CoreError::NotFound)?;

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

        // Pastikan folder ada, unggah data.goshell terbaru + paket undangan, lalu bagikan folder team baca-saja ke anggota
        nc_mkcol_path(&account, &["GoShell", "teams", &team.folder_name]).await?;
        let (identity, latest_bundle) = self.mutate(|d| {
            let id = ensure_identity(d);
            let t = d
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team_id)
                .ok_or(CoreError::NotFound)?;
            Ok((id, build_master_bundle(d, t)))
        })?;
        let data_env = seal_envelope(
            "team_data",
            &team.id,
            team.epoch,
            &account.login_name,
            &identity,
            &team.team_key,
            &latest_bundle,
        )?;
        nc_put(
            &account,
            &format!("GoShell/teams/{}/data.goshell", team.folder_name),
            data_env,
        )
        .await?;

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
                invited_at: now_ms(),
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

        let outbox_name = format!(
            "goshell-out-{}-{}",
            &payload.team_id[..8],
            member_hash(&join_login)
        );
        nc_mkcol_path(&account, &["GoShell", "team-out", &outbox_name]).await?;
        nc_put(
            &account,
            &format!("GoShell/team-out/{outbox_name}/join.json"),
            serde_json::to_vec(&join_doc)?,
        )
        .await?;
        let outbox_share_id = ocs_share_readonly(
            &account,
            &format!("GoShell/team-out/{outbox_name}"),
            &payload.master_login,
        )
        .await?;

        // Unduh data team perdana (verifikasi tanda tangan master)
        let data_rel = format!("{}/data.goshell", share.file_target.trim_start_matches('/'));
        let initial_bundle = match nc_get(&account, &data_rel).await? {
            Some(blob) => {
                let keys = vec![(payload.epoch, payload.team_key.clone())];
                Some(
                    open_envelope(
                        &blob,
                        "team_data",
                        &payload.team_id,
                        &payload.master_ed25519_pk,
                        &keys,
                    )?
                    .0,
                )
            }
            None => None,
        };

        let summary = self.mutate(|d| {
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
                updated_at: now_ms(),
                deleted: false,
            };
            upsert_by_id(&mut d.teams, t.clone());
            if let Some(bundle) = initial_bundle {
                apply_master_bundle(d, &t.id, bundle, false)?;
            }
            Ok(summarize_team(&t))
        })?;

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
        let is_master = self.read_data(|d| {
            d.teams
                .iter()
                .any(|t| !t.deleted && t.id == team_id && t.role == TeamRole::Master)
        });
        if is_master {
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
            let t_clone = t.clone();
            mark_team_sync(d);
            Ok((t_clone.name.clone(), exposed_credentials(d, &t_clone)))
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
        let (team_name, outbox_share, short_id) = self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role != TeamRole::Master)
                .ok_or(CoreError::NotFound)?;
            let name = t.name.clone();
            let sid = t.outbox_share_id.take();
            let short = t.id[..8].to_string();

            // Hapus semua record lokal milik team ini & batalkan usulan ke team ini
            purge_team_local(d, &team_id);
            Ok((name, sid, short))
        })?;

        if let Some(sid) = outbox_share {
            let _ = ocs_delete_share(&account, &sid).await;
        }
        let outbox_name = format!(
            "goshell-out-{short_id}-{}",
            member_hash(&account.login_name)
        );
        let _ = nc_delete(&account, &format!("GoShell/team-out/{outbox_name}")).await;
        audit::record("team.leave", &team_name, "", true);
        Ok(())
    }

    /// Master membubarkan team: cabut semua share, hapus folder team di Nextcloud. Aset team milik master dikembalikan
    /// menjadi pribadi (`delete_assets == false`) atau ikut dihapus (`true`). Mengembalikan daftar kredensial yang
    /// pernah terbagi ke anggota (perlu dirotasi), karena salinan lama bisa saja sudah disimpan anggota.
    pub async fn team_dissolve(
        self: Arc<Self>,
        team_id: String,
        account: NextcloudAccount,
        delete_assets: bool,
    ) -> Result<Vec<String>, CoreError> {
        let (team_name, folder_name, share_ids, exposed) = self.mutate(|d| {
            let t = d
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team_id && x.role == TeamRole::Master)
                .cloned()
                .ok_or(CoreError::NotFound)?;
            let exposed = exposed_credentials(d, &t);
            let sids: Vec<String> = t
                .members
                .iter()
                .filter_map(|m| m.share_id.clone())
                .collect();
            if let Some(tm) = d.teams.iter_mut().find(|x| x.id == team_id) {
                tm.touch(true);
            }
            macro_rules! release {
                ($v:expr) => {
                    for x in $v
                        .iter_mut()
                        .filter(|x| x.team_id.as_deref() == Some(team_id.as_str()))
                    {
                        if delete_assets {
                            x.touch(true);
                        } else {
                            // Kembalikan menjadi item pribadi (tidak hilang)
                            x.team_id = None;
                            x.touch(false);
                        }
                    }
                };
            }
            release!(d.hosts);
            release!(d.keys);
            release!(d.snippets);
            release!(d.forwards);
            release!(d.databases);
            Ok((t.name, t.folder_name, sids, exposed))
        })?;

        for sid in share_ids {
            let _ = ocs_delete_share(&account, &sid).await;
        }
        let _ = nc_delete(&account, &format!("GoShell/teams/{folder_name}")).await;
        audit::record(
            "team.dissolve",
            &team_name,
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
    /// Ketua mengeluarkan anggota: cabut share, hapus berkas kunci/undangan, rotasi kunci team (epoch+1), bungkus
    /// ulang untuk anggota tersisa, lalu enkripsi ulang `data.goshell`. `requested_by` = login Admin yang meminta.
    async fn remove_member_as_master(
        &self,
        team_id: &str,
        member_login: &str,
        account: &NextcloudAccount,
        requested_by: Option<&str>,
    ) -> Result<Vec<String>, CoreError> {
        let identity = self.mutate(|d| Ok(ensure_identity(d)))?;
        let new_key: [u8; 32] = crypto::random();
        let new_key_hex = crypto::hex(&new_key);
        // Paket baru harus tetap memuat pembaruan Admin yang sudah terbit tetapi belum diterapkan Ketua
        let current = self.read_data(|d| {
            d.teams
                .iter()
                .find(|x| !x.deleted && x.id == team_id && x.role == TeamRole::Master)
                .cloned()
        });
        let published = match &current {
            Some(t) => self.fetch_published(t, account).await?,
            None => None,
        };

        let (share_to_revoke, updated_team, bundle, exposed) = self.mutate(|d| {
            let t = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == team_id && x.role == TeamRole::Master)
                .ok_or_else(|| CoreError::Invalid {
                    msg: "Hanya Ketua Tim yang dapat merotasi kunci team".into(),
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
                    m.login.eq_ignore_ascii_case(member_login)
                        && m.status != TeamMemberStatus::Removed
                })
                .ok_or(CoreError::NotFound)?;
            if requested_by.is_some() && m.role != TeamRole::Member {
                return Err(CoreError::Invalid {
                    msg: "Admin tidak dapat menghapus Ketua Tim atau Admin lain".into(),
                });
            }
            let share_id = m.share_id.take();
            m.status = TeamMemberStatus::Removed;
            m.invite_key_check = None;

            // Rotasi kunci team (epoch + 1); simpan kunci lama maks. 3 epoch untuk baca usulan transisi
            t.prev_team_keys.push(TeamEpochKey {
                epoch: t.epoch,
                key_hex: t.team_key.clone(),
            });
            if t.prev_team_keys.len() > 3 {
                t.prev_team_keys.remove(0);
            }
            t.epoch += 1;
            t.team_key = new_key_hex.clone();
            t.member_snapshots
                .retain(|s| !s.member_login.eq_ignore_ascii_case(member_login));
            t.last_pushed_hash = None;
            t.touch(false);
            let t_clone = t.clone();
            let staged = stage_for_master(d, team_id, &[], published.as_ref(), 0)?;
            let t_staged = staged
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team_id)
                .unwrap_or(&t_clone);
            let bundle = build_master_bundle(&staged, t_staged);
            let exposed = exposed_credentials(&staged, t_staged);
            Ok((share_id, t_clone, bundle, exposed))
        })?;

        if let Some(sid) = share_to_revoke {
            let _ = ocs_delete_share(account, &sid).await;
        }
        let mhash = member_hash(member_login);
        let _ = nc_delete(
            account,
            &format!(
                "GoShell/teams/{}/invite-{mhash}.goshell",
                updated_team.folder_name
            ),
        )
        .await;
        let _ = nc_delete(
            account,
            &format!(
                "GoShell/teams/{}/keys/{mhash}.json",
                updated_team.folder_name
            ),
        )
        .await;

        // Bungkus ulang kunci baru untuk setiap member aktif yang tersisa
        nc_mkcol_path(
            account,
            &["GoShell", "teams", &updated_team.folder_name, "keys"],
        )
        .await?;
        for m in updated_team
            .members
            .iter()
            .filter(|m| m.status == TeamMemberStatus::Active && !m.x25519_pk.is_empty())
        {
            let pkt = wrap_key_packet(&updated_team, &identity, &m.x25519_pk)?;
            nc_put(
                account,
                &format!(
                    "GoShell/teams/{}/keys/{}.json",
                    updated_team.folder_name,
                    member_hash(&m.login)
                ),
                pkt,
            )
            .await?;
        }

        // Enkripsi ulang & unggah data.goshell dengan kunci baru
        let env = seal_envelope(
            "team_data",
            &updated_team.id,
            updated_team.epoch,
            &account.login_name,
            &identity,
            &updated_team.team_key,
            &bundle,
        )?;
        nc_put(
            account,
            &format!("GoShell/teams/{}/data.goshell", updated_team.folder_name),
            env,
        )
        .await?;
        let _ = self.mutate(|d| {
            if let Some(t) = d
                .teams
                .iter_mut()
                .find(|x| !x.deleted && x.id == updated_team.id)
            {
                t.last_pushed_hash = Some(bundle_hash(&bundle));
            }
            Ok(())
        });
        audit::record(
            "team.key_rotate",
            &updated_team.name,
            &format!("epoch={}", updated_team.epoch),
            true,
        );
        let by = requested_by
            .map(|a| format!(" atas permintaan Admin {a}"))
            .unwrap_or_default();
        audit::record(
            "team.remove",
            member_login,
            &format!(
                "team={} epoch={}{by}",
                updated_team.name, updated_team.epoch
            ),
            true,
        );
        Ok(exposed)
    }

    /// Isi `data.goshell` yang terakhir diterbitkan Ketua. `None` bila belum ada atau tidak terbaca (kunci lama).
    async fn fetch_published(
        &self,
        team: &TeamMembership,
        account: &NextcloudAccount,
    ) -> Result<Option<TeamBundle>, CoreError> {
        let mut keys: Vec<(u32, String)> = team
            .prev_team_keys
            .iter()
            .map(|k| (k.epoch, k.key_hex.clone()))
            .collect();
        keys.push((team.epoch, team.team_key.clone()));
        let blob = nc_get(
            account,
            &format!("GoShell/teams/{}/data.goshell", team.folder_name),
        )
        .await?;
        Ok(blob
            .and_then(|b| {
                open_envelope(&b, "team_data", &team.id, &team.master_ed25519_pk, &keys).ok()
            })
            .map(|(b, _)| b))
    }

    /// Satu putaran sinkron. Tiap team langsung ditulis ke vault, jadi galat pada satu team tidak boleh menghentikan
    /// team lain atau membuang laporannya (mis. akses yang dicabut). `Err` hanya bila tidak ada hasil yang perlu
    /// dilaporkan. Login ditolak atau dibatasi server menghentikan putaran, karena team lain pasti gagal juga.
    async fn team_sync_round(
        &self,
        account: NextcloudAccount,
        apply: &(dyn Fn(&str) -> bool + Send + Sync),
    ) -> Result<TeamSyncResult, CoreError> {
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
                    stop = matches!(
                        e,
                        CoreError::CloudAuth { .. } | CoreError::RateLimited { .. }
                    );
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
        let mut keys_by_epoch: Vec<(u32, String)> = team
            .prev_team_keys
            .iter()
            .map(|k| (k.epoch, k.key_hex.clone()))
            .collect();
        keys_by_epoch.push((team.epoch, team.team_key.clone()));

        let mut activated: Vec<(String, String, String, String, String)> = Vec::new();
        let mut new_snaps: Vec<MemberProposalSnapshot> = Vec::new();
        let mut admin_updates: Vec<TeamBundle> = Vec::new();
        let mut admin_remove_requests: Vec<(String, String)> = Vec::new();
        let short_id = &team.id[..8];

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
            let expected_prefix = format!("goshell-out-{short_id}-");
            for sh in shares.iter().filter(|s| {
                s.uid_owner.eq_ignore_ascii_case(&m.login)
                    && s.file_target.contains(&expected_prefix)
            }) {
                let rel = format!("{}/join.json", sh.file_target.trim_start_matches('/'));
                let Ok(Some(bytes)) = nc_get(account, &rel).await else {
                    continue;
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
                let pkt = wrap_key_packet(team, identity, &doc.x25519_pk)?;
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

        let expected_prefix = format!("goshell-out-{short_id}-");
        for (login_lower, (ed_pk, m_role)) in &active_members {
            for sh in shares.iter().filter(|s| {
                s.uid_owner.to_lowercase() == *login_lower
                    && s.file_target.contains(&expected_prefix)
            }) {
                let rel = format!("{}/member.goshell", sh.file_target.trim_start_matches('/'));
                let Ok(Some(blob)) = nc_get(account, &rel).await else {
                    continue;
                };
                match open_envelope(&blob, "member_proposals", &team.id, ed_pk, &keys_by_epoch) {
                    Ok((bundle, _)) => {
                        if *m_role == TeamRole::Admin && bundle.is_admin_update {
                            for l in &bundle.remove_requests {
                                admin_remove_requests.push((sh.uid_owner.clone(), l.clone()));
                            }
                            admin_updates.push(bundle);
                        } else {
                            new_snaps.push(MemberProposalSnapshot {
                                member_login: sh.uid_owner.clone(),
                                synced_at: now_ms(),
                                bundle,
                            });
                        }
                    }
                    Err(e) => report
                        .warnings
                        .push(format!("Usulan dari {} ditolak: {e}", sh.uid_owner)),
                }
                break;
            }
        }

        // 3. Simpan perubahan member & snapshot di vault master
        let prev_hash = self.mutate(|d| {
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
            Ok(t.last_pushed_hash.clone())
        })?;

        // Gabungkan pembaruan aset dari Admin terverifikasi di salinan: anggota lain selalu menerimanya lewat paket yang
        // diterbitkan, sedangkan vault Ketua baru berubah bila `apply_assets`. Paket diunggah HANYA bila isinya berubah.
        let stage = |published: Option<&TeamBundle>| -> Result<(TeamBundle, Option<TeamAssetChanges>), CoreError> {
            self.read_data(|d| {
                let staged = stage_for_master(d, &team.id, &admin_updates, published, 0)?;
                let t = staged.teams.iter().find(|x| !x.deleted && x.id == team.id).ok_or(CoreError::NotFound)?;
                Ok((build_master_bundle(&staged, t), diff_team_assets(d, &staged, &team.id)))
            })
        };
        let (mut bundle, mut changes) = stage(None)?;
        let mut published = None;
        if prev_hash.as_deref() != Some(bundle_hash(&bundle).as_str()) {
            // Akan menerbitkan isi berbeda: pastikan pembaruan Admin yang pernah terbit tidak ikut hilang
            published = self.fetch_published(team, account).await?;
            if published.is_some() {
                (bundle, changes) = stage(published.as_ref())?;
            }
        }
        if apply_assets && changes.is_some() {
            self.mutate(|d| {
                *d = stage_for_master(d, &team.id, &admin_updates, published.as_ref(), 1)?;
                Ok(())
            })?;
            report.local_changed = true;
        }
        changes_out.extend(changes);

        let new_hash = bundle_hash(&bundle);
        if prev_hash.as_deref() != Some(new_hash.as_str()) {
            let env = seal_envelope(
                "team_data",
                &team.id,
                team.epoch,
                &account.login_name,
                identity,
                &team.team_key,
                &bundle,
            )?;
            nc_put(
                account,
                &format!("GoShell/teams/{}/data.goshell", team.folder_name),
                env,
            )
            .await?;
            let _ = self.mutate(|d| {
                if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                    t.last_pushed_hash = Some(new_hash);
                }
                Ok(())
            });
        }

        // 4. Permintaan Admin mengeluarkan anggota biasa: Ketua yang mencabut share, menghapus kunci & merotasi kunci
        for (admin, login) in admin_remove_requests {
            let still_member = self.read_data(|d| {
                d.teams
                    .iter()
                    .find(|t| !t.deleted && t.id == team.id)
                    .is_some_and(|t| {
                        t.members.iter().any(|m| {
                            m.login.eq_ignore_ascii_case(&login)
                                && m.status != TeamMemberStatus::Removed
                                && m.role == TeamRole::Member
                        })
                    })
            });
            if !still_member {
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
                Err(e) => report.warnings.push(format!(
                    "Permintaan Admin {admin} mengeluarkan {login} gagal: {e}"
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
            // apa pun, data team baru dibersihkan setelah share tidak ada pada beberapa hitungan yang berjeda.
            let purged = self.mutate(|d| {
                if !d.teams.iter().any(|x| !x.deleted && x.id == team.id) {
                    return Ok(None);
                }
                mark_team_sync(d);
                let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) else {
                    return Ok(None);
                };
                if !self.missing_share_due(&team.id, t.missing_share_syncs) {
                    return Ok(None);
                }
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
                    let my_login = team.member_login_id.as_deref().unwrap_or(&account.login_name);
                    let outbox_name = format!("goshell-out-{}-{}", &team.id[..8], member_hash(my_login));
                    let _ = nc_delete(account, &format!("GoShell/team-out/{outbox_name}")).await;
                    report.local_changed = true;
                    report.revoked_teams.push(team.name.clone());
                    audit::record("team.revoked", &team.name, &format!("akses dicabut; {n} item team dihapus dari perangkat ini"), true);
                }
                None => report.warnings.push(format!("Folder team '{}' tidak ditemukan di share masuk (mungkin dibubarkan atau Anda dikeluarkan)", team.name)),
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

        // 1. Unduh `data.goshell` lebih dulu; hanya cek `keys/<my_hash>.json` bila dekripsi gagal (tanda ketua merotasi kunci epoch)
        let mut keys_by_epoch = vec![(team.epoch, team.team_key.clone())];
        let master_bundle = match nc_get(account, &format!("{base}/data.goshell")).await? {
            Some(blob) => match open_envelope(
                &blob,
                "team_data",
                &team.id,
                &team.master_ed25519_pk,
                &keys_by_epoch,
            ) {
                Ok((b, _)) => Some(b),
                Err(first_err) => {
                    let key_rel = format!("{base}/keys/{}.json", member_hash(my_login));
                    if let Some(pkt_bytes) = nc_get(account, &key_rel).await? {
                        if let Ok((ep, k)) = unwrap_key_packet(&pkt_bytes, team, identity) {
                            if ep > cur_epoch {
                                cur_epoch = ep;
                                cur_key = k.clone();
                                keys_by_epoch.push((ep, k));
                            }
                        }
                    }
                    Some(
                        open_envelope(
                            &blob,
                            "team_data",
                            &team.id,
                            &team.master_ed25519_pk,
                            &keys_by_epoch,
                        )
                        .map_err(|_| first_err)?
                        .0,
                    )
                }
            },
            None => None,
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
        let (proposal_bundle, prev_hash, changes) = self.mutate(|d| {
            if let Some(t) = d.teams.iter_mut().find(|x| !x.deleted && x.id == team.id) {
                if cur_epoch > t.epoch {
                    t.epoch = cur_epoch;
                    t.team_key = cur_key.clone();
                    t.last_pushed_hash = None;
                    t.touch(false);
                    report.local_changed = true;
                }
            }
            let mut changes = None;
            let mut held = None;
            if let Some(bundle) = master_bundle {
                let role = d
                    .teams
                    .iter()
                    .find(|x| !x.deleted && x.id == team.id)
                    .ok_or(CoreError::NotFound)?
                    .role;
                let mode = if role == TeamRole::Admin {
                    MergeMode::AsAdmin
                } else {
                    MergeMode::Full
                };
                let mut staged = d.clone();
                merge_team_assets(&mut staged, &team.id, &bundle, mode, &HashSet::new())?;
                changes = diff_team_assets(d, &staged, &team.id);
                if apply_assets || changes.is_none() {
                    *d = staged;
                    report.local_changed |= changes.is_some();
                } else {
                    apply_team_meta(&mut staged, &team.id, &bundle, false);
                    held = Some(staged);
                }
                report.local_changed |= apply_team_meta(d, &team.id, &bundle, held.is_none());
            }
            let src = held.as_ref().unwrap_or(d);
            let t = src
                .teams
                .iter()
                .find(|x| !x.deleted && x.id == team.id)
                .ok_or(CoreError::NotFound)?;
            Ok((
                build_member_proposal_bundle(src, t),
                t.last_pushed_hash.clone(),
                changes,
            ))
        })?;

        changes_out.extend(changes);

        // 3. Unggah `member.goshell` HANYA bila ada usulan baru/berubah (hemat 3× MKCOL + 1× PUT per siklus)
        let prop_hash = bundle_hash(&proposal_bundle);
        let skip_empty_initial = bundle_is_empty(&proposal_bundle) && prev_hash.is_none();
        if !skip_empty_initial && prev_hash.as_deref() != Some(prop_hash.as_str()) {
            let outbox_name = format!("goshell-out-{}-{}", &team.id[..8], member_hash(my_login));
            nc_mkcol_path(account, &["GoShell", "team-out", &outbox_name]).await?;
            let env = seal_envelope(
                "member_proposals",
                &team.id,
                cur_epoch,
                my_login,
                identity,
                &cur_key,
                &proposal_bundle,
            )?;
            nc_put(
                account,
                &format!("GoShell/team-out/{outbox_name}/member.goshell"),
                env,
            )
            .await?;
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

#[cfg(test)]
mod tests {
    use super::*;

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

        // Item lama yang memang dicabut dari paket tetap dihapus
        let mut d2 = VaultData::default();
        d2.snippets.push(snip(
            "dicabut",
            "Dicabut",
            Some("t1"),
            t0 - 60 * MENIT,
            false,
        ));
        apply_master_bundle(&mut d2, "t1", snip_bundle(t0, vec![]), true).unwrap();
        assert!(
            d2.snippets[0].deleted,
            "item yang dicabut sebelum paket dibuat harus terhapus"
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
        let team = v.read_data(|d| d.teams[0].clone());
        let mut report = TeamSyncReport {
            local_changed: false,
            new_proposals: 0,
            members_activated: 0,
            warnings: Vec::new(),
            revoked_teams: Vec::new(),
        };
        let mut putaran = |v: &Arc<Vault>| {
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
            v.read_data(|d| {
                d.teams
                    .iter()
                    .find(|t| !t.deleted)
                    .map(|t| t.missing_share_syncs)
            })
        };
        // Sinkron beruntun (mis. pengguna menyimpan berkali-kali) hanya dihitung sekali
        for _ in 0..5 {
            assert_eq!(putaran(&v), Some(1));
        }
        let jeda = std::time::Duration::from_millis(300);
        v.set_missing_share_interval(jeda);
        std::thread::sleep(jeda);
        assert_eq!(putaran(&v), Some(2));
        v.set_missing_share_interval(MISSING_SHARE_INTERVAL);
        assert_eq!(putaran(&v), Some(2));
        // Aplikasi dibuka ulang: hitungan lama tidak langsung naik, jedanya dimulai dari awal
        drop(v);
        let v = Vault::unlock(path.clone(), "rahasia-panjang-1".into()).unwrap();
        for _ in 0..3 {
            assert_eq!(putaran(&v), Some(2));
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
            &stage_for_master(&d, "t1", &[a1.clone(), a2_lama.clone()], None, 0).unwrap()
        ));
        assert!(hidup(
            &stage_for_master(&d, "t1", &[a2_lama.clone(), a1], None, 0).unwrap()
        ));
        let terbit = snip_bundle(t0 + 20 * MENIT, vec![x]);
        assert!(hidup(
            &stage_for_master(&d, "t1", &[a2_lama], Some(&terbit), 0).unwrap()
        ));
        let dicabut = snip_bundle(t0 + 30 * MENIT, vec![]);
        let s = stage_for_master(&d, "t1", &[dicabut.clone()], Some(&terbit), 0).unwrap();
        assert!(!hidup(&s) && diff_team_assets(&d, &s, "t1").is_none());
        // Dihitung ulang kapan pun hasilnya sama (kalau tidak, paket diunggah ulang pada setiap sinkron)
        let lagi = stage_for_master(&d, "t1", &[dicabut], Some(&terbit), 0).unwrap();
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
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(d.teams[0].api_shared_json.as_deref(), Some("baru"));
        merge_team_assets(
            &mut d,
            "t1",
            &paket_api(60),
            MergeMode::AsAdmin,
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(d.teams[0].api_shared_json.as_deref(), Some("ketua"));
    }
}
