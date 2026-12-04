//! Tes end-to-end core terhadap server SSH/SFTP uji (tests/support/sshd.rs) — tanpa Docker.
//!
//! Membuktikan: host baru tidak diterima otomatis, trust → known_hosts, kunci berubah ditolak,
//! autentikasi password/key, OTP tidak dijawab dengan password, validasi hostname, SFTP penuh,
//! path traversal dari server jahat ditolak, dan koneksi lewat proxy SOCKS5/HTTP.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use goshell_core::{CoreError, HostProxy, ProxyKind, SftpClient, SshTarget, TransferProgress};
use support::sshd::{self, Opts};

struct P {
    last: AtomicU64,
    cancel: AtomicBool,
}
impl TransferProgress for P {
    fn on_progress(&self, done: u64, _total: u64, _f: String) {
        self.last.store(done, Ordering::SeqCst);
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}
fn progress() -> Arc<P> {
    Arc::new(P { last: AtomicU64::new(0), cancel: AtomicBool::new(false) })
}

fn target(port: u16, key: &str) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(), port, username: sshd::USER.into(), password: None,
        private_key: Some(key.to_string()), passphrase: None, use_agent: false, proxy: None, jump: None,
    }
}

fn with_password(port: u16, user: &str, pw: &str) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(), port, username: user.into(), password: Some(pw.into()),
        private_key: None, passphrase: None, use_agent: false, proxy: None, jump: None,
    }
}

/// Percayai server (seperti klik "Percayai" di dialog fingerprint) dan kembalikan fingerprint-nya.
async fn trust(t: SshTarget) -> String {
    match SftpClient::connect(t).await {
        Err(CoreError::UnknownHostKey { host, port, pubkey, fingerprint, .. }) => {
            goshell_core::known_hosts_trust(host, port, pubkey).unwrap();
            fingerprint
        }
        Err(e) => panic!("harus UnknownHostKey, dapat {e}"),
        Ok(_) => panic!("host baru TIDAK boleh diterima otomatis"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn end_to_end_server_uji() {
    let dir: PathBuf = std::env::temp_dir().join(format!("goshell-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("server-root");
    std::fs::create_dir_all(root.join("jebakan")).unwrap();
    std::fs::write(root.join("jebakan").join("biasa.txt"), "aman").unwrap();
    // SAFETY: satu-satunya fungsi tes di binary ini
    unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", dir.join("known_hosts")) };

    // Key klien (Ed25519 dari seed tetap) — format OpenSSH untuk SshTarget
    let client = ssh_key::PrivateKey::from(ssh_key::private::Ed25519Keypair::from_seed(&[42; 32]));
    let client_pem = client.to_openssh(ssh_key::LineEnding::LF).unwrap().to_string();
    let client_pub = russh::keys::parse_public_key_base64(
        client.public_key().to_openssh().unwrap().split_whitespace().nth(1).unwrap(),
    )
    .unwrap();

    let port = sshd::start(Opts { root: root.clone(), host_seed: 1, authorized: Some(client_pub), malicious: true }, 0).await;
    let port_b = sshd::start(Opts { root: root.clone(), host_seed: 2, authorized: None, malicious: false }, 0).await;

    // ---- 1. Host baru ditolak, lalu dipercaya ----
    assert!(!dir.join("known_hosts").exists());
    let fp = trust(target(port, &client_pem)).await;
    let kh = std::fs::read_to_string(dir.join("known_hosts")).unwrap();
    assert!(kh.trim_start().starts_with(&format!("[127.0.0.1]:{port} ssh-ed25519 ")), "{kh}");
    eprintln!("[1] host baru ditolak lalu dipercaya: {fp}");

    // ---- 2. Kunci berubah: entri port B diisi kunci server A → ditolak ----
    let line_a = kh.split_whitespace().skip(1).take(2).collect::<Vec<_>>().join(" ");
    std::fs::write(dir.join("known_hosts"), format!("{kh}[127.0.0.1]:{port_b} {line_a}\n")).unwrap();
    match SftpClient::connect(with_password(port_b, sshd::USER, sshd::PASSWORD)).await {
        Err(CoreError::HostKeyChanged { fingerprint, .. }) => eprintln!("[2] kunci berubah ditolak (sekarang {fingerprint})"),
        Err(e) => panic!("harus HostKeyChanged, dapat {e}"),
        Ok(_) => panic!("kunci berubah TIDAK boleh diterima"),
    }
    // Menambah kunci berbeda untuk host yang sudah ada juga ditolak
    std::fs::write(dir.join("known_hosts"), &kh).unwrap();

    // ---- 3. Autentikasi ----
    SftpClient::connect(target(port, &client_pem)).await.expect("login key").close().await;
    SftpClient::connect(with_password(port, sshd::USER, sshd::PASSWORD)).await.expect("login password").close().await;
    assert!(matches!(SftpClient::connect(with_password(port, sshd::USER, "salah")).await, Err(CoreError::AuthFailed)));
    match SftpClient::connect(with_password(port, sshd::OTP_USER, sshd::PASSWORD)).await {
        Err(CoreError::InteractiveAuth { prompt }) => eprintln!("[3] prompt OTP tidak dijawab dengan password: {prompt:?}"),
        Err(e) => panic!("harus InteractiveAuth, dapat {e}"),
        Ok(_) => panic!("login OTP tidak boleh berhasil"),
    }
    eprintln!("[3] key & password diterima, password salah ditolak");

    // ---- 4. Hostname berbahaya ----
    let mut evil = target(port, &client_pem);
    evil.hostname = "-oProxyCommand=calc.exe".into();
    assert!(matches!(SftpClient::connect(evil).await, Err(CoreError::Invalid { .. })));
    eprintln!("[4] hostname berbahaya ditolak sebelum koneksi");

    // ---- 5. SFTP penuh ----
    let c = SftpClient::connect(target(port, &client_pem)).await.expect("sftp");
    assert_eq!(c.home().await.unwrap(), "/");
    let local = dir.join("lokal").join("proyek");
    std::fs::create_dir_all(local.join("sub")).unwrap();
    std::fs::write(local.join("halo.txt"), "halo goshell").unwrap();
    std::fs::write(local.join("sub").join("besar.bin"), vec![7u8; 3 * 1024 * 1024]).unwrap();
    let p = progress();
    c.upload(local.to_string_lossy().into_owned(), "/".into(), p.clone()).await.unwrap();
    assert_eq!(p.last.load(Ordering::SeqCst), 3 * 1024 * 1024 + 12);
    let names: Vec<String> = c.list("/proyek".into()).await.unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["sub", "halo.txt"]);
    c.rename("/proyek/halo.txt".into(), "/proyek/hai.txt".into()).await.unwrap();
    let dl = dir.join("unduh");
    std::fs::create_dir_all(&dl).unwrap();
    c.download("/proyek".into(), dl.to_string_lossy().into_owned(), progress()).await.unwrap();
    assert_eq!(std::fs::read_to_string(dl.join("proyek").join("hai.txt")).unwrap(), "halo goshell");
    assert_eq!(std::fs::metadata(dl.join("proyek").join("sub").join("besar.bin")).unwrap().len(), 3 * 1024 * 1024);
    let cancel = Arc::new(P { last: AtomicU64::new(0), cancel: AtomicBool::new(true) });
    assert!(matches!(c.download("/proyek/sub/besar.bin".into(), dl.to_string_lossy().into_owned(), cancel).await, Err(CoreError::Cancelled)));
    // Timpa aman: batal tidak menyentuh file lama, timpa sukses mengganti isi, tanpa sisa file sementara
    let baru = dir.join("lokal").join("hai.txt");
    std::fs::write(&baru, "isi baru").unwrap();
    let batal = Arc::new(P { last: AtomicU64::new(0), cancel: AtomicBool::new(true) });
    assert!(matches!(c.upload(baru.to_string_lossy().into_owned(), "/proyek".into(), batal).await, Err(CoreError::Cancelled)));
    assert_eq!(std::fs::read_to_string(root.join("proyek").join("hai.txt")).unwrap(), "halo goshell");
    assert!(!root.join("proyek").join("hai.txt.goshell-part").exists());
    c.upload(baru.to_string_lossy().into_owned(), "/proyek".into(), progress()).await.unwrap();
    assert_eq!(std::fs::read_to_string(root.join("proyek").join("hai.txt")).unwrap(), "isi baru");
    assert!(!root.join("proyek").join("hai.txt.goshell-part").exists());
    c.remove("/proyek".into()).await.unwrap();
    assert!(!root.join("proyek").exists());
    eprintln!("[5] SFTP: upload folder 3 MB, list, rename, download, batal, timpa aman, hapus — OK");

    // ---- 6. Path traversal dari server jahat ----
    let trap = dir.join("a").join("b").join("tujuan");
    std::fs::create_dir_all(&trap).unwrap();
    match c.download("/jebakan".into(), trap.to_string_lossy().into_owned(), progress()).await {
        Err(CoreError::UnsafePath { name, reason }) => eprintln!("[6] server jahat ditolak: {name:?} ({reason})"),
        other => panic!("harus UnsafePath, dapat {:?}", other.map(|_| ())),
    }
    for f in [dir.join("a").join("pwned.txt"), dir.join("pwned.txt"), PathBuf::from("/abs/pwned.txt"), PathBuf::from("C:pwned.txt")] {
        assert!(!f.exists(), "file jebakan tertulis di luar tujuan: {}", f.display());
    }
    c.close().await;

    // ---- 7. Lewat proxy SOCKS5 & HTTP (scripts/test-proxy.py) ----
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("scripts").join("test-proxy.py");
    let log = dir.join("proxy.log");
    let (socks, http) = (free_port(), free_port());
    let mut py = std::process::Command::new("python")
        .args(["-I", &script.to_string_lossy(), &socks.to_string(), &http.to_string(), "goshell", "proxy-pw", &log.to_string_lossy()])
        .spawn()
        .expect("python untuk proxy uji");
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    for (kind, pport) in [(ProxyKind::Socks5, socks), (ProxyKind::Http, http)] {
        let mut via = target(port, &client_pem);
        via.proxy = Some(HostProxy { kind, host: "127.0.0.1".into(), port: pport, username: Some("goshell".into()), password: Some("proxy-pw".into()) });
        let c = SftpClient::connect(via.clone()).await.unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_eq!(c.home().await.unwrap(), "/");
        c.close().await;
        via.proxy.as_mut().unwrap().password = Some("salah".into());
        assert!(matches!(SftpClient::connect(via).await, Err(CoreError::Proxy { .. })), "{kind:?}: login proxy salah harus ditolak");
    }
    let _ = py.kill();
    let plog = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(plog.contains(&format!("socks 127.0.0.1:{port}")) && plog.contains(&format!("http 127.0.0.1:{port}")), "{plog}");
    eprintln!("[7] proxy SOCKS5 & HTTP: tersambung, login salah ditolak");

    // ---- 8. Lewat jump host (server B) ke target (server A) ----
    let jump = goshell_core::JumpTarget {
        hostname: "127.0.0.1".into(), port: port_b, username: sshd::USER.into(), password: Some(sshd::PASSWORD.into()),
        private_key: None, passphrase: None, use_agent: false, proxy: None,
    };
    let mut via = target(port, &client_pem);
    via.jump = Some(jump.clone());
    // Jump host belum dikenal → ditolak dulu (host key jump juga diverifikasi)
    match SftpClient::connect(via.clone()).await {
        Err(CoreError::UnknownHostKey { host, port: p, pubkey, .. }) => {
            assert_eq!(p, port_b, "yang belum dikenal harus jump host");
            goshell_core::known_hosts_trust(host, p, pubkey).unwrap();
        }
        other => panic!("harus UnknownHostKey jump host, dapat {:?}", other.map(|_| ())),
    }
    let c = SftpClient::connect(via.clone()).await.expect("SFTP lewat jump host");
    assert_eq!(c.home().await.unwrap(), "/");
    let names: Vec<String> = c.list("/".into()).await.unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"jebakan".to_string()), "{names:?}");
    c.close().await;
    // Password jump salah → gagal di jump host
    let mut bad = via.clone();
    bad.jump.as_mut().unwrap().password = Some("salah".into());
    assert!(matches!(SftpClient::connect(bad).await, Err(CoreError::AuthFailed)));
    eprintln!("[8] jump host: host key jump diverifikasi, SFTP lewat jump OK, password jump salah ditolak");

    let _ = std::fs::remove_dir_all(&dir);
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
