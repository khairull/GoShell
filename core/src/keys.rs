//! Keychain SSH: generate Ed25519, import private key (OpenSSH, PEM RSA/PKCS#8/EC, PuTTY .ppk), fingerprint.

use ssh_key::private::Ed25519Keypair;
use ssh_key::{HashAlg, LineEnding, PrivateKey};

use crate::crypto;
use crate::model::{SshKey, now_ms};
use crate::CoreError;

/// Buat pasangan key Ed25519 baru.
pub fn generate_ed25519(label: &str) -> Result<SshKey, CoreError> {
    let seed: [u8; 32] = crypto::random();
    let mut private = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    private.set_comment(comment_for(label));
    to_record(label, &private, None)
}

/// Import private key.
///
/// - OpenSSH (`-----BEGIN OPENSSH PRIVATE KEY-----`): disimpan apa adanya; key ber-passphrase tetap bisa
///   diimport dan passphrase-nya disimpan di vault.
/// - PEM PKCS#1 (`BEGIN RSA PRIVATE KEY`), PKCS#8 (`BEGIN PRIVATE KEY` / `BEGIN ENCRYPTED PRIVATE KEY`),
///   SEC1 (`BEGIN EC PRIVATE KEY`), dan PuTTY `.ppk` versi 2/3 (MAC diverifikasi): dibuka dengan passphrase
///   (bila terenkripsi), dikonversi ke OpenSSH, lalu disimpan **tanpa** passphrase karena vault sudah terenkripsi.
pub fn import(label: &str, private_key: &str, passphrase: Option<String>) -> Result<SshKey, CoreError> {
    let text = private_key.trim();
    if !text.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return import_foreign(label, text, passphrase.as_deref().filter(|p| !p.is_empty()));
    }
    let private = PrivateKey::from_openssh(text)
        .map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
    if private.is_encrypted() && passphrase.as_deref().unwrap_or("").is_empty() {
        return Err(CoreError::InvalidKey { msg: "key ini memakai passphrase, isi passphrase-nya".into() });
    }
    to_record(label, &private, passphrase.filter(|p| !p.is_empty()))
}

fn invalid(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidKey { msg: msg.into() }
}

/// Format private key selain OpenSSH yang dikenali.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ForeignFormat {
    Pkcs1Rsa,
    Pkcs8,
    Pkcs8Encrypted,
    Sec1Ec,
    Ppk { encrypted: bool },
}

impl ForeignFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Pkcs1Rsa => "RSA PEM (PKCS#1)",
            Self::Pkcs8 | Self::Pkcs8Encrypted => "PEM PKCS#8",
            Self::Sec1Ec => "EC PEM",
            Self::Ppk { .. } => "PuTTY .ppk",
        }
    }

    fn encrypted(self) -> bool {
        matches!(self, Self::Pkcs8Encrypted | Self::Ppk { encrypted: true })
    }

    /// Kenali format dari isi teks (sudah di-trim). Format yang dikenal tapi tidak didukung → error yang jelas.
    fn detect(text: &str) -> Result<Self, CoreError> {
        const SUPPORTED: &str = "Format yang didukung: OpenSSH, PEM (RSA PKCS#1, PKCS#8, EC), dan PuTTY .ppk versi 2/3.";
        if let Some(rest) = text.strip_prefix("PuTTY-User-Key-File-") {
            let version = rest.split(':').next().unwrap_or("").trim();
            if version != "2" && version != "3" {
                return Err(invalid(format!(
                    "berkas .ppk versi {version} tidak didukung. Buka di PuTTYgen lalu simpan ulang (Save private key) agar menjadi versi 3."
                )));
            }
            let encrypted = text
                .lines()
                .filter_map(|l| l.trim().strip_prefix("Encryption:"))
                .any(|v| !v.trim().eq_ignore_ascii_case("none"));
            return Ok(Self::Ppk { encrypted });
        }
        if text.starts_with("PuTTY-User-Key-File") {
            return Err(invalid("berkas .ppk tidak valid (header PuTTY-User-Key-File tidak lengkap)"));
        }
        let first = text.lines().next().unwrap_or("").trim();
        if let Some(label) = first.strip_prefix("-----BEGIN ").and_then(|l| l.strip_suffix("-----")) {
            if text.contains("Proc-Type: 4,ENCRYPTED") || text.contains("DEK-Info:") {
                return Err(invalid(
                    "kunci PEM terenkripsi gaya lama (Proc-Type: 4,ENCRYPTED) belum didukung. Ubah dulu ke format OpenSSH dengan \
                     `ssh-keygen -p -f <file>` (isi passphrase lama, boleh pakai passphrase baru), atau buka di PuTTYgen lalu \
                     simpan sebagai .ppk / Conversions → Export OpenSSH key, kemudian import ulang.",
                ));
            }
            return match label {
                "RSA PRIVATE KEY" => Ok(Self::Pkcs1Rsa),
                "PRIVATE KEY" => Ok(Self::Pkcs8),
                "ENCRYPTED PRIVATE KEY" => Ok(Self::Pkcs8Encrypted),
                "EC PRIVATE KEY" => Ok(Self::Sec1Ec),
                "DSA PRIVATE KEY" => Err(invalid("kunci DSA tidak didukung (sudah dinonaktifkan di OpenSSH modern). Pakai kunci Ed25519, ECDSA, atau RSA.")),
                "PUBLIC KEY" | "RSA PUBLIC KEY" | "SSH2 PUBLIC KEY" => {
                    Err(invalid("ini public key. Yang diimport adalah private key (berkas tanpa akhiran .pub)."))
                }
                "SSH2 ENCRYPTED PRIVATE KEY" => Err(invalid(
                    "format kunci SSH.com/Tectia belum didukung. Konversi dulu dengan PuTTYgen (Conversions → Import key, lalu Export OpenSSH key).",
                )),
                other => Err(invalid(format!("jenis PEM \"{other}\" tidak dikenali sebagai private key SSH. {SUPPORTED}"))),
            };
        }
        if first.starts_with("---- BEGIN SSH2 PUBLIC KEY") {
            return Err(invalid("ini public key. Yang diimport adalah private key (berkas tanpa akhiran .pub)."));
        }
        if first.starts_with("ssh-") || first.starts_with("ecdsa-sha2-") || first.starts_with("sk-") {
            return Err(invalid("ini public key (satu baris). Yang diimport adalah private key (berkas tanpa akhiran .pub)."));
        }
        if text.is_empty() {
            return Err(invalid("isi private key masih kosong"));
        }
        Err(invalid(format!("format private key tidak dikenali. {SUPPORTED}")))
    }
}

/// Import PEM / PuTTY .ppk: dibuka (dan didekripsi) lewat parser `russh::keys`, lalu dikonversi ke
/// `ssh_key::PrivateKey` melalui format OpenSSH tanpa enkripsi.
fn import_foreign(label: &str, text: &str, passphrase: Option<&str>) -> Result<SshKey, CoreError> {
    let format = ForeignFormat::detect(text)?;
    if format.encrypted() && passphrase.is_none() {
        return Err(invalid("key ini memakai passphrase, isi passphrase-nya"));
    }
    // Parser russh mencocokkan baris header persis: buang spasi di ujung tiap baris & CRLF
    let normalized: String = text.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    let decoded = std::panic::catch_unwind(|| russh::keys::decode_secret_key(&normalized, passphrase))
        .map_err(|_| invalid(format!("kunci {} tidak bisa dibaca (isi rusak)", format.name())))?;
    let foreign = decoded.map_err(|e| {
        let detail = e.to_string();
        if format.encrypted() && (detail.contains("MAC") || detail.contains("ecrypt") || detail.contains("adding") || detail.contains("Pkcs8")) {
            invalid("passphrase salah, atau berkas kunci rusak")
        } else if matches!(format, ForeignFormat::Ppk { .. }) && detail.contains("MAC") {
            invalid("berkas .ppk rusak atau sudah diubah (MAC tidak cocok)")
        } else if format.encrypted() {
            invalid(format!("passphrase salah, atau kunci {} tidak bisa dibaca ({detail})", format.name()))
        } else {
            invalid(format!("kunci {} tidak bisa dibaca ({detail})", format.name()))
        }
    })?;
    if foreign.is_encrypted() {
        return Err(invalid("kunci masih terenkripsi setelah dibuka, periksa passphrase"));
    }
    if matches!(foreign.algorithm(), russh::keys::Algorithm::Dsa) {
        return Err(invalid("kunci DSA tidak didukung (sudah dinonaktifkan di OpenSSH modern). Pakai kunci Ed25519, ECDSA, atau RSA."));
    }
    let openssh = foreign
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .map_err(|e| invalid(format!("gagal mengonversi kunci ke format OpenSSH: {e}")))?;
    let mut private = PrivateKey::from_openssh(openssh.as_str())
        .map_err(|e| invalid(format!("gagal mengonversi kunci ke format OpenSSH: {e}")))?;
    if private.comment().trim().is_empty() {
        private.set_comment(comment_for(label));
    }
    // Sudah didekripsi; vault yang mengenkripsinya
    to_record(label, &private, None)
}

/// Siapkan private key untuk file sementara ssh.exe: buka passphrase asli (bila ada) lalu enkripsi ulang
/// dengan passphrase sekali pakai (`one_time`, acak per sesi). Private key mentah tidak pernah ditulis ke disk;
/// passphrase sekali pakai hanya diberikan GoShell lewat askpass untuk prompt file itu.
#[uniffi::export]
pub fn session_key_pem(private_key: String, passphrase: Option<String>, one_time: String) -> Result<String, CoreError> {
    if one_time.chars().count() < 16 {
        return Err(CoreError::Invalid { msg: "passphrase sesi terlalu pendek".into() });
    }
    let err = |e: ssh_key::Error| CoreError::InvalidKey { msg: e.to_string() };
    let mut private = PrivateKey::from_openssh(private_key.trim()).map_err(err)?;
    if private.is_encrypted() {
        let pass = passphrase
            .filter(|p| !p.is_empty())
            .ok_or_else(|| CoreError::InvalidKey { msg: "key ini memakai passphrase, isi passphrase-nya".into() })?;
        private = private.decrypt(pass.as_bytes()).map_err(err)?;
    }
    let enc = private.encrypt(&mut OsRng, one_time.as_bytes()).map_err(err)?;
    Ok(enc.to_openssh(LineEnding::LF).map_err(err)?.to_string())
}

/// RNG OS untuk ssh-key (lewat getrandom).
struct OsRng;
impl ssh_key::rand_core::RngCore for OsRng {
    fn next_u32(&mut self) -> u32 {
        u32::from_le_bytes(crypto::random())
    }
    fn next_u64(&mut self) -> u64 {
        u64::from_le_bytes(crypto::random())
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        getrandom::fill(dest).expect("OS RNG tidak tersedia")
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), ssh_key::rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}
impl ssh_key::rand_core::CryptoRng for OsRng {}

fn comment_for(label: &str) -> String {
    let clean: String = label.chars().filter(|c| c.is_ascii_graphic()).collect();
    if clean.is_empty() { "goshell".into() } else { format!("{clean}@goshell") }
}

fn to_record(label: &str, private: &PrivateKey, passphrase: Option<String>) -> Result<SshKey, CoreError> {
    let public = private.public_key();
    let pem = private
        .to_openssh(LineEnding::LF)
        .map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
    let public_key = public.to_openssh().map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
    Ok(SshKey {
        id: uuid::Uuid::new_v4().to_string(),
        label: if label.trim().is_empty() { "SSH key".into() } else { label.trim().into() },
        key_type: public.algorithm().as_str().to_string(),
        public_key,
        private_key: pem.to_string(),
        passphrase,
        fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        team_id: None,
        proposed_team_id: None,
        origin: None,
        strip_secrets: false,
        updated_at: now_ms(),
        deleted: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_key_is_encrypted_with_one_time_passphrase() {
        let k = generate_ed25519("uji").unwrap();
        let one = "sekali-pakai-0123456789";
        let pem = session_key_pem(k.private_key.clone(), None, one.into()).unwrap();
        let parsed = PrivateKey::from_openssh(&pem).unwrap();
        assert!(parsed.is_encrypted(), "file sementara tidak boleh berisi key mentah");
        let dec = parsed.decrypt(one.as_bytes()).unwrap();
        assert_eq!(dec.public_key().to_openssh().unwrap(), k.public_key);
        assert!(PrivateKey::from_openssh(&pem).unwrap().decrypt(b"salah").is_err());

        // Key yang sudah ber-passphrase: dibuka dulu dengan passphrase asli lalu dienkripsi ulang
        let orig = PrivateKey::from_openssh(&k.private_key).unwrap().encrypt(&mut OsRng, b"asli-123").unwrap();
        let orig_pem = orig.to_openssh(LineEnding::LF).unwrap().to_string();
        assert!(session_key_pem(orig_pem.clone(), None, one.into()).is_err());
        let pem2 = session_key_pem(orig_pem, Some("asli-123".into()), one.into()).unwrap();
        assert!(PrivateKey::from_openssh(&pem2).unwrap().decrypt(one.as_bytes()).is_ok());
        assert!(session_key_pem(k.private_key, None, "pendek".into()).is_err());
    }

    fn err_msg(r: Result<SshKey, CoreError>) -> String {
        match r {
            Err(CoreError::InvalidKey { msg }) => msg,
            Err(e) => panic!("jenis error tak terduga: {e:?}"),
            Ok(_) => panic!("seharusnya gagal"),
        }
    }

    /// Hasil import harus berupa OpenSSH tanpa passphrase yang bisa dibaca ulang & cocok dengan public key-nya.
    fn assert_openssh_plain(k: &SshKey) {
        assert!(k.passphrase.is_none());
        let p = PrivateKey::from_openssh(&k.private_key).unwrap();
        assert!(!p.is_encrypted());
        assert_eq!(p.public_key().to_openssh().unwrap(), k.public_key);
        // Bisa dipakai untuk sesi ssh.exe
        assert!(session_key_pem(k.private_key.clone(), None, "sekali-pakai-0123456789".into()).is_ok());
    }

    fn base64_key(pem_blob: &str) -> String {
        pem_blob.split_whitespace().nth(1).unwrap().to_string()
    }

    #[test]
    fn import_rsa_pkcs1_and_pkcs8() {
        use rsa::pkcs1::EncodeRsaPrivateKey;
        use rsa::pkcs8::EncodePrivateKey;
        use rsa::traits::PublicKeyParts;

        let rsa_key = rsa::RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
        let n = rsa_key.n().to_bytes_be();

        // PKCS#1, termasuk CRLF & spasi di ujung baris (hasil salin-tempel di Windows)
        let pkcs1 = rsa_key.to_pkcs1_pem(rsa::pkcs1::LineEnding::CRLF).unwrap().replace("\r\n", "  \r\n");
        assert!(pkcs1.starts_with("-----BEGIN RSA PRIVATE KEY-----"));
        let k1 = import("server rsa", &pkcs1, Some("diabaikan".into())).unwrap();
        assert_eq!(k1.key_type, "ssh-rsa");
        assert_openssh_plain(&k1);
        let parsed = PrivateKey::from_openssh(&k1.private_key).unwrap();
        let pub_n = parsed.key_data().rsa().unwrap().public.n.as_positive_bytes().unwrap().to_vec();
        assert_eq!(pub_n, n);
        assert_eq!(parsed.comment(), "serverrsa@goshell");

        // PKCS#8 tidak terenkripsi: kunci yang sama → fingerprint sama
        let pkcs8 = rsa_key.to_pkcs8_pem(rsa::pkcs8::LineEnding::LF).unwrap();
        assert!(pkcs8.starts_with("-----BEGIN PRIVATE KEY-----"));
        let k2 = import("rsa8", &pkcs8, None).unwrap();
        assert_openssh_plain(&k2);
        assert_eq!(k2.fingerprint, k1.fingerprint);
        assert_eq!(base64_key(&k2.public_key), base64_key(&k1.public_key));
    }

    #[test]
    fn import_pkcs8_ed25519_plain_and_encrypted() {
        use russh::keys::ssh_key::private::Ed25519Keypair as Ed07;
        let seed: [u8; 32] = crypto::random();
        let expected = PrivateKey::from(Ed25519Keypair::from_seed(&seed)).public_key().to_openssh().unwrap();
        let k07 = russh::keys::PrivateKey::from(Ed07::from_seed(&seed));

        let mut plain = Vec::new();
        russh::keys::encode_pkcs8_pem(&k07, &mut plain).unwrap();
        let k = import("ed8", std::str::from_utf8(&plain).unwrap(), None).unwrap();
        assert_eq!(k.key_type, "ssh-ed25519");
        assert_eq!(base64_key(&k.public_key), base64_key(&expected));
        assert_openssh_plain(&k);

        let mut enc = Vec::new();
        russh::keys::encode_pkcs8_pem_encrypted(&k07, b"rahasia-8", 100, &mut enc).unwrap();
        let enc = String::from_utf8(enc).unwrap();
        assert!(enc.starts_with("-----BEGIN ENCRYPTED PRIVATE KEY-----"));
        assert!(err_msg(import("x", &enc, None)).contains("passphrase"));
        assert!(err_msg(import("x", &enc, Some("salah".into()))).contains("passphrase salah"));
        let k = import("ed8enc", &enc, Some("rahasia-8".into())).unwrap();
        assert_eq!(base64_key(&k.public_key), base64_key(&expected));
        assert_openssh_plain(&k);
    }

    /// Bangun berkas PPK v3 ed25519 tanpa enkripsi lengkap dengan MAC HMAC-SHA256 (kunci kosong).
    fn build_ppk_v3_ed25519(seed: &[u8; 32], comment: &str) -> String {
        use base64::Engine;
        use hmac::Mac;
        fn string(buf: &mut Vec<u8>, data: &[u8]) {
            buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
            buf.extend_from_slice(data);
        }
        fn mpint(buf: &mut Vec<u8>, data: &[u8]) {
            let mut d: Vec<u8> = data.iter().copied().skip_while(|b| *b == 0).collect();
            if d.first().is_some_and(|b| b & 0x80 != 0) {
                d.insert(0, 0);
            }
            string(buf, &d);
        }
        fn lines(b: &[u8]) -> (usize, String) {
            let s = base64::engine::general_purpose::STANDARD.encode(b);
            let chunks: Vec<String> = s.as_bytes().chunks(64).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
            (chunks.len(), chunks.join("\n"))
        }
        let pk = Ed25519Keypair::from_seed(seed).public.0;
        let mut public = Vec::new();
        string(&mut public, b"ssh-ed25519");
        string(&mut public, &pk);
        let mut private = Vec::new();
        mpint(&mut private, seed);

        let mut mac_data = Vec::new();
        string(&mut mac_data, b"ssh-ed25519");
        string(&mut mac_data, b"none");
        string(&mut mac_data, comment.as_bytes());
        string(&mut mac_data, &public);
        string(&mut mac_data, &private);
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(&[]).unwrap();
        mac.update(&mac_data);
        let mac: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();

        let (pn, pl) = lines(&public);
        let (vn, vl) = lines(&private);
        format!(
            "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\nComment: {comment}\nPublic-Lines: {pn}\n{pl}\nPrivate-Lines: {vn}\n{vl}\nPrivate-MAC: {mac}\n"
        )
    }

    #[test]
    fn import_ppk_v3_ed25519_plain() {
        // Seed tanpa bit tinggi di byte pertama agar mpint tidak butuh 0x00 di depan
        let mut seed: [u8; 32] = crypto::random();
        seed[0] = 0x3c;
        let ppk = build_ppk_v3_ed25519(&seed, "laptop-putty");
        let k = import("putty", &ppk, None).unwrap();
        let expected = PrivateKey::from(Ed25519Keypair::from_seed(&seed)).public_key().to_openssh().unwrap();
        assert_eq!(k.key_type, "ssh-ed25519");
        assert_eq!(base64_key(&k.public_key), base64_key(&expected));
        assert_eq!(PrivateKey::from_openssh(&k.private_key).unwrap().comment(), "laptop-putty");
        assert_openssh_plain(&k);

        // CRLF dari berkas Windows tetap diterima
        assert!(import("putty", &ppk.replace('\n', "\r\n"), None).is_ok());

        // MAC diubah → ditolak
        let pos = ppk.find("Private-MAC: ").unwrap() + "Private-MAC: ".len();
        let mut bad = ppk.clone();
        let flipped = if &bad[pos..pos + 1] == "0" { "1" } else { "0" };
        bad.replace_range(pos..pos + 1, flipped);
        assert!(err_msg(import("putty", &bad, None)).contains("MAC"));
    }

    /// Berkas .ppk terenkripsi buatan PuTTYgen asli (lihat tests/fixtures/ppk/README.md), passphrase "123".
    #[test]
    fn import_ppk_encrypted_from_puttygen() {
        let cases = [
            (include_str!("../tests/fixtures/ppk/id_ed25519_enc.ppk"), include_str!("../tests/fixtures/ppk/id_ed25519"), "ssh-ed25519"),
            (include_str!("../tests/fixtures/ppk/id_ecdsa_p256_enc.ppk"), include_str!("../tests/fixtures/ppk/id_ecdsa_p256"), "ecdsa-sha2-nistp256"),
            (include_str!("../tests/fixtures/ppk/id_rsa_3072_enc.ppk2"), include_str!("../tests/fixtures/ppk/id_rsa_3072"), "ssh-rsa"),
        ];
        for (ppk, openssh, algo) in cases {
            let expected = PrivateKey::from_openssh(openssh).unwrap().public_key().to_openssh().unwrap();
            assert!(err_msg(import("p", ppk, None)).contains("passphrase"), "{algo}");
            assert!(err_msg(import("p", ppk, Some("salah".into()))).contains("passphrase salah"), "{algo}");
            let k = import("p", ppk, Some("123".into())).unwrap();
            assert_eq!(k.key_type, algo);
            assert_eq!(base64_key(&k.public_key), base64_key(&expected), "{algo}");
            assert_openssh_plain(&k);
        }
    }

    #[test]
    fn import_rejects_unsupported_with_clear_message() {
        let legacy = "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,0123456789ABCDEF0123456789ABCDEF\n\nAAAA\n-----END RSA PRIVATE KEY-----";
        let m = err_msg(import("x", legacy, Some("x".into())));
        assert!(m.contains("ssh-keygen -p -f") && m.contains("PuTTYgen"), "{m}");
        assert!(err_msg(import("x", "PuTTY-User-Key-File-1: ssh-rsa\n", None)).contains("versi 1"));
        assert!(err_msg(import("x", "ssh-ed25519 AAAAC3Nza uji", None)).contains("public key"));
        assert!(err_msg(import("x", "-----BEGIN DSA PRIVATE KEY-----\nAAAA\n-----END DSA PRIVATE KEY-----", None)).contains("DSA"));
        assert!(err_msg(import("x", "bukan kunci", None)).contains("tidak dikenali"));
        assert!(err_msg(import("x", "-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----", None)).contains("tidak bisa dibaca"));
    }
}

/// Hasil pemasangan public key ke server.
#[derive(Debug, Clone, uniffi::Record)]
pub struct KeyInstallResult {
    /// `true` = key sudah ada di authorized_keys sebelumnya (tidak ditambah lagi).
    pub already_present: bool,
}

/// Normalkan public key menjadi satu baris `algoritma base64 komentar-aman` (cegah injeksi shell lewat komentar).
fn authorized_line(public_key: &str) -> Result<String, CoreError> {
    let pk = ssh_key::PublicKey::from_openssh(public_key.trim()).map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
    let comment: String = pk.comment().chars().filter(|c| c.is_ascii_alphanumeric() || "@._-".contains(*c)).take(64).collect();
    let mut bare = pk.clone();
    bare.set_comment("");
    let base = bare.to_openssh().map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
    let base = base.trim();
    Ok(if comment.is_empty() { base.to_string() } else { format!("{base} {comment}") })
}

/// Pasang public key ke `~/.ssh/authorized_keys` server (seperti `ssh-copy-id`): login memakai kredensial host
/// yang ada (password / key / agent), buat `~/.ssh` (700) & `authorized_keys` (600) bila belum ada, dan tambahkan
/// key hanya bila belum tercantum. Private key tidak pernah dikirim.
#[uniffi::export(async_runtime = "tokio")]
pub async fn install_public_key(target: crate::ssh::SshTarget, public_key: String) -> Result<KeyInstallResult, CoreError> {
    let line = authorized_line(&public_key)?;
    // Baris hanya berisi [A-Za-z0-9+/=@._- ] (dicek di bawah) sehingga aman di dalam kutip tunggal
    if !line.chars().all(|c| c.is_ascii_alphanumeric() || "+/=@._- ".contains(c)) {
        return Err(CoreError::InvalidKey { msg: "public key mengandung karakter tak terduga".into() });
    }
    let key_part: String = line.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let script = format!(
        "umask 077; mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && \
         if grep -qF '{key_part}' ~/.ssh/authorized_keys; then echo GOSHELL_KEY_PRESENT; \
         else printf '%s\n' '{line}' >> ~/.ssh/authorized_keys && echo GOSHELL_KEY_ADDED; fi"
    );
    let h = crate::ssh::connect(&target).await?;
    let mut ch = h.channel_open_session().await.map_err(|e| CoreError::Ssh { msg: e.to_string() })?;
    ch.exec(true, script.as_str()).await.map_err(|e| CoreError::Ssh { msg: e.to_string() })?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    while let Some(msg) = ch.wait().await {
        match msg {
            russh::ChannelMsg::Data { data } => out.extend_from_slice(&data),
            russh::ChannelMsg::ExtendedData { data, .. } => err.extend_from_slice(&data),
            russh::ChannelMsg::Eof | russh::ChannelMsg::Close => break,
            _ => {}
        }
    }
    let _ = h.disconnect(russh::Disconnect::ByApplication, "", "").await;
    let out = String::from_utf8_lossy(&out);
    let who = format!("{}@{}:{}", target.username, target.hostname, target.port);
    if out.contains("GOSHELL_KEY_ADDED") {
        crate::audit::record("key.install", &who, &key_part, true);
        Ok(KeyInstallResult { already_present: false })
    } else if out.contains("GOSHELL_KEY_PRESENT") {
        Ok(KeyInstallResult { already_present: true })
    } else {
        let msg = String::from_utf8_lossy(&err).trim().chars().take(300).collect::<String>();
        crate::audit::record("key.install", &who, &msg, false);
        Err(CoreError::Ssh { msg: if msg.is_empty() { "server tidak menjalankan perintah (shell bukan POSIX?)".into() } else { msg } })
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    #[test]
    fn authorized_line_strips_dangerous_comment() {
        let k = generate_ed25519("uji").unwrap();
        let evil = format!("{} x'; rm -rf ~; echo '", k.public_key.split(' ').take(2).collect::<Vec<_>>().join(" "));
        let line = authorized_line(&evil).unwrap();
        assert!(!line.contains('\'') && !line.contains(';'));
        assert!(line.starts_with("ssh-ed25519 "));
        assert!(authorized_line("bukan key").is_err());
    }
}
