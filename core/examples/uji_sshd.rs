//! Server SSH/SFTP uji untuk mencoba app GoShell secara manual (tanpa Docker).
//!
//!     cargo run --example uji_sshd -- <folder-root> [port-target=2222] [port-jump=2223] [authorized.pub]
//!
//! Target dan jump host punya host key berbeda. Login: uji / UjiPassword123 (user `otp` selalu
//! diminta kode verifikasi). Folder `/jebakan` di target berisi nama file berbahaya.

#[path = "../tests/support/sshd.rs"]
mod sshd;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(args.get(1).expect("argumen 1: folder root SFTP"));
    let port: u16 = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(2222);
    let jump: u16 = args.get(3).and_then(|p| p.parse().ok()).unwrap_or(2223);
    // Opsional: kunci publik OpenSSH yang boleh login sebagai `uji` (uji login dengan key)
    let authorized = args.get(4).map(|f| {
        russh::keys::PublicKey::from_openssh(std::fs::read_to_string(f).expect("baca kunci publik").trim()).expect("kunci publik tidak valid")
    });
    std::fs::create_dir_all(root.join("jebakan")).unwrap();
    std::fs::write(root.join("jebakan").join("biasa.txt"), "aman\n").unwrap();
    std::fs::write(root.join("selamat-datang.txt"), "Server uji GoShell\n").unwrap();

    let t = sshd::start(sshd::Opts { root: root.clone(), host_seed: 1, authorized: authorized.clone(), malicious: true }, port).await;
    let j = sshd::start(sshd::Opts { root, host_seed: 2, authorized: None, malicious: false }, jump).await;
    for (name, p, seed) in [("target", t, 1u8), ("jump", j, 2u8)] {
        let fp = sshd::host_key(seed).public_key().fingerprint(russh::keys::HashAlg::Sha256);
        println!("{name}: 127.0.0.1:{p}  fingerprint {fp}");
    }
    println!("login: {} / {}  — Ctrl+C untuk berhenti", sshd::USER, sshd::PASSWORD);
    tokio::signal::ctrl_c().await.ok();
}
