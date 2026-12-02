//! Kecocokan verifikasi tanda tangan rilis dengan `ssh-keygen -Y sign` asli (OpenSSH Windows).
//! Fixture dibuat sekali: kunci uji sekali pakai (private key-nya sudah dibuang), namespace goshell-release.

use goshell_core::verify_release_signature;

fn fx(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/release/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn ssh_keygen_signature_is_accepted_and_tampering_rejected() {
    let pubkey = String::from_utf8(fx("release_uji.pub")).unwrap();
    let sig = String::from_utf8(fx("SHA256SUMS.txt.sig")).unwrap();
    let msg = fx("SHA256SUMS.txt");
    verify_release_signature(pubkey.clone(), msg.clone(), sig.clone())
        .expect("tanda tangan ssh-keygen harus valid");

    let mut forged = msg.clone();
    forged[0] = b'f';
    assert!(verify_release_signature(pubkey, forged, sig).is_err());
}
