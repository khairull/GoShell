//! Verifikasi tanda tangan rilis untuk updater (docs/RANCANGAN.md §10).
//!
//! `SHA256SUMS.txt` ditandatangani saat rilis dengan kunci Ed25519 milik GoShell:
//!
//! ```text
//! ssh-keygen -Y sign -f goshell-release -n goshell-release SHA256SUMS.txt   # → SHA256SUMS.txt.sig
//! ```
//!
//! Kunci publiknya ditanam di app saat build. Checksum dari rilis hanya dipercaya bila tanda tangannya valid,
//! jadi orang yang bisa mengunggah file ke halaman rilis (atau merebut nama repo) tetap tidak bisa membuat
//! app memasang installer palsu.

use ssh_key::{Algorithm, PublicKey, SshSig};

use crate::CoreError;

/// Namespace tanda tangan rilis (argumen `-n` ssh-keygen).
pub const RELEASE_NAMESPACE: &str = "goshell-release";

fn invalid(msg: impl Into<String>) -> CoreError {
    CoreError::Invalid { msg: msg.into() }
}

/// Verifikasi `signature_pem` (isi `SHA256SUMS.txt.sig`) atas `message` dengan kunci publik OpenSSH
/// `public_key` (`ssh-ed25519 AAAA...`). Hanya Ed25519 yang diterima.

pub fn verify_release_signature(
    public_key: String,
    message: Vec<u8>,
    signature_pem: String,
) -> Result<(), CoreError> {
    let key = PublicKey::from_openssh(public_key.trim())
        .map_err(|e| invalid(format!("kunci publik rilis tidak valid: {e}")))?;
    if key.algorithm() != Algorithm::Ed25519 {
        return Err(invalid("kunci publik rilis harus Ed25519"));
    }
    let sig = SshSig::from_pem(signature_pem.trim())
        .map_err(|e| invalid(format!("tanda tangan rilis tidak valid: {e}")))?;
    key.verify(RELEASE_NAMESPACE, &message, &sig)
        .map_err(|_| invalid("tanda tangan rilis TIDAK cocok — pembaruan ditolak"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssh_key::{HashAlg, LineEnding, PrivateKey};

    fn keypair(seed: u8) -> PrivateKey {
        PrivateKey::from(ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]))
    }

    fn sign(k: &PrivateKey, ns: &str, msg: &[u8]) -> String {
        k.sign(ns, HashAlg::Sha512, msg)
            .unwrap()
            .to_pem(LineEnding::LF)
            .unwrap()
    }

    #[test]
    fn accepts_valid_and_rejects_tampering() {
        let k = keypair(9);
        let pubkey = k.public_key().to_openssh().unwrap();
        let msg = b"abc123  GoShell-0.2.0-Windows-x64-Setup.exe\n".to_vec();
        let sig = sign(&k, RELEASE_NAMESPACE, &msg);
        assert!(verify_release_signature(pubkey.clone(), msg.clone(), sig.clone()).is_ok());

        // Isi diubah
        let mut bad = msg.clone();
        bad[0] = b'f';
        assert!(verify_release_signature(pubkey.clone(), bad, sig).is_err());
        // Kunci lain
        let other = keypair(10);
        assert!(
            verify_release_signature(
                pubkey.clone(),
                msg.clone(),
                sign(&other, RELEASE_NAMESPACE, &msg)
            )
            .is_err()
        );
        // Namespace lain (tanda tangan untuk keperluan lain tidak boleh dipakai ulang)
        assert!(
            verify_release_signature(pubkey.clone(), msg.clone(), sign(&k, "file", &msg)).is_err()
        );
        // Sampah
        assert!(verify_release_signature(pubkey, msg, "bukan tanda tangan".into()).is_err());
    }
}

pub fn release_public_key_fingerprint(value: &str) -> Result<String, CoreError> {
    let key =
        PublicKey::from_openssh(value.trim()).map_err(|_| invalid("Kunci publik tidak valid"))?;
    if key.algorithm() != Algorithm::Ed25519 {
        return Err(invalid("Kunci harus Ed25519"));
    }
    Ok(key.fingerprint(ssh_key::HashAlg::Sha256).to_string())
}
