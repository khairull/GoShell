//! Tes end-to-end terhadap server di Docker (scripts/test-docker.ps1):
//! host key (belum dikenal → percayai → berubah), autentikasi, SFTP, path traversal dari server jahat,
//! validasi hostname, info server, dan TLS PostgreSQL (langsung & lewat tunnel SSH).
//!
//! Env: GOSHELL_DOCKER_DIR (folder berisi client key, ca.crt, other-ca.crt), port 2222 (ssh), 55432 (postgres).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use goshell_core::{CoreError, DbConnection, DbEngine, DbSession, SftpClient, SshTarget, TransferProgress};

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

fn target(dir: &str) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(),
        port: 2222,
        username: "uji".into(),
        password: None,
        private_key: Some(std::fs::read_to_string(format!("{dir}/client")).unwrap()),
        passphrase: None,
        use_agent: false,
        proxy: None,
        jump: None,
    }
}

fn pg(tls: bool, verify: bool, ca: Option<String>) -> DbConnection {
    DbConnection {
        id: String::new(), label: "pg".into(), engine: DbEngine::Postgres, host: "localhost".into(), port: 55432,
        username: "postgres".into(), password: Some("UjiPg123".into()), database: "postgres".into(), file_path: String::new(),
        tls, tls_verify: verify, tls_ca_pem: ca, ssh_host_id: None, color: String::new(), team_id: None, proposed_team_id: None, origin: None, strip_secrets: false, updated_at: 0, deleted: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn docker_end_to_end() {
    let Ok(dir) = std::env::var("GOSHELL_DOCKER_DIR") else { eprintln!("skip: GOSHELL_DOCKER_DIR tidak di-set"); return };
    let dir = dir.replace('\\', "/");
    // SAFETY: satu-satunya tes di binary ini
    unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", format!("{dir}/known_hosts")) };
    let _ = std::fs::remove_file(format!("{dir}/known_hosts"));

    // ---- 1. Host key: belum dikenal → ditolak, bukan diterima otomatis ----
    let (host, port, line, fp) = match SftpClient::connect(target(&dir)).await {
        Err(CoreError::UnknownHostKey { host, port, pubkey, fingerprint, algorithm }) => {
            eprintln!("[1] host baru ditolak: {algorithm} {fingerprint}");
            (host, port, pubkey, fingerprint)
        }
        Err(e) => panic!("harus UnknownHostKey, dapat error lain: {e}"),
        Ok(_) => panic!("host baru TIDAK boleh diterima otomatis"),
    };
    assert!(!std::path::Path::new(&format!("{dir}/known_hosts")).exists(), "known_hosts tidak boleh ditulis sebelum dipercaya");
    goshell_core::known_hosts_trust(host, port, line).unwrap();
    let kh = std::fs::read_to_string(format!("{dir}/known_hosts")).unwrap();
    assert!(kh.starts_with("[127.0.0.1]:2222 "), "{kh}");
    eprintln!("[1] dipercaya, fingerprint {fp}");

    // ---- 2. Autentikasi ----
    let mut bad = target(&dir);
    bad.private_key = None;
    bad.password = Some("salah".into());
    assert!(matches!(SftpClient::connect(bad).await, Err(CoreError::AuthFailed)));
    let mut pw = target(&dir);
    pw.private_key = None;
    pw.password = Some("UjiPassword123".into());
    SftpClient::connect(pw).await.expect("login password").close().await;
    eprintln!("[2] password salah ditolak, password & key diterima");

    // ---- 3. Validasi hostname (argument injection) ----
    let mut evil = target(&dir);
    evil.hostname = "-oProxyCommand=calc.exe".into();
    assert!(matches!(SftpClient::connect(evil).await, Err(CoreError::Invalid { .. })));
    eprintln!("[3] hostname berbahaya ditolak");

    // ---- 4. Info server ----
    let mon = goshell_core::ServerMonitor::connect(target(&dir)).await.expect("monitor");
    let info = mon.info().await.expect("info");
    assert!(!info.os.is_empty() && info.mem_total_bytes > 0, "{info:?}");
    eprintln!("[4] info server: {} · kernel {}", info.os, info.kernel);
    mon.close().await;

    // ---- 5. SFTP roundtrip ----
    let c = SftpClient::connect(target(&dir)).await.expect("sftp");
    let local = format!("{dir}/lokal/proyek");
    std::fs::create_dir_all(format!("{local}/sub")).unwrap();
    std::fs::write(format!("{local}/halo.txt"), "halo goshell").unwrap();
    std::fs::write(format!("{local}/sub/besar.bin"), vec![7u8; 2 * 1024 * 1024]).unwrap();
    c.upload(local.clone(), "/home/uji".into(), progress()).await.unwrap();
    let names: Vec<String> = c.list("/home/uji/proyek".into()).await.unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["sub", "halo.txt"]);
    let dl = format!("{dir}/unduh");
    std::fs::create_dir_all(&dl).unwrap();
    c.download("/home/uji/proyek".into(), dl.clone(), progress()).await.unwrap();
    assert_eq!(std::fs::read_to_string(format!("{dl}/proyek/halo.txt")).unwrap(), "halo goshell");
    assert_eq!(std::fs::metadata(format!("{dl}/proyek/sub/besar.bin")).unwrap().len(), 2 * 1024 * 1024);
    c.remove("/home/uji/proyek".into()).await.unwrap();
    eprintln!("[5] upload/list/download/remove folder OK");

    // ---- 6. Path traversal dari server jahat ----
    // Folder /home/uji/jebakan berisi file bernama `..\..\pwned.txt` dan `C:pwned2.txt` (sah di Linux)
    let trap = format!("{dir}/jebakan-tujuan");
    std::fs::create_dir_all(&trap).unwrap();
    match c.download("/home/uji/jebakan".into(), trap.clone(), progress()).await {
        Err(CoreError::UnsafePath { name, reason }) => eprintln!("[6] nama berbahaya ditolak: {name:?} ({reason})"),
        other => panic!("harus UnsafePath, dapat {other:?}"),
    }
    for f in [format!("{dir}/pwned.txt"), format!("{dir}/../pwned.txt"), "C:pwned2.txt".to_string()] {
        assert!(!std::path::Path::new(&f).exists(), "file jebakan tertulis di luar tujuan: {f}");
    }
    c.close().await;

    // ---- 7. Kunci host berubah → ditolak ----
    let kh = std::fs::read_to_string(format!("{dir}/known_hosts")).unwrap();
    let fake = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    std::fs::write(format!("{dir}/known_hosts"), format!("[127.0.0.1]:2222 ssh-ed25519 {fake}\n")).unwrap();
    assert!(matches!(SftpClient::connect(target(&dir)).await, Err(CoreError::HostKeyChanged { .. })));
    std::fs::write(format!("{dir}/known_hosts"), kh).unwrap();
    eprintln!("[7] kunci berubah ditolak");

    // ---- 8. TLS PostgreSQL langsung ----
    let ca = std::fs::read_to_string(format!("{dir}/certs/ca.crt")).unwrap();
    let other = std::fs::read_to_string(format!("{dir}/certs/other-ca.crt")).unwrap();
    let ok = DbSession::connect(pg(true, true, Some(ca.clone())), None).await.expect("TLS + CA benar");
    let r = ok.run("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()".into()).await.unwrap();
    assert_eq!(r.rows[0][0].as_deref(), Some("true"), "koneksi harus terenkripsi: {:?}", r.rows);
    assert!(DbSession::connect(pg(true, true, None), None).await.is_err(), "CA tidak dikenal harus ditolak");
    assert!(DbSession::connect(pg(true, true, Some(other)), None).await.is_err(), "CA salah harus ditolak");
    DbSession::connect(pg(true, false, None), None).await.expect("TLS tanpa verifikasi (dipilih eksplisit)");
    let plain = DbSession::connect(pg(false, true, None), None).await.expect("tanpa TLS");
    let r = plain.run("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()".into()).await.unwrap();
    assert_eq!(r.rows[0][0].as_deref(), Some("false"), "tls=false tidak boleh diam-diam memakai TLS");
    eprintln!("[8] TLS PostgreSQL: CA benar OK, tanpa CA/CA salah ditolak, no-verify & plaintext sesuai pilihan");

    // ---- 9. TLS lewat tunnel SSH: nama host asli (goshell-pg) tetap divalidasi ----
    let mut via = pg(true, true, Some(ca.clone()));
    via.host = "goshell-pg".into();
    via.port = 5432;
    let t = DbSession::connect(via.clone(), Some(target(&dir))).await.expect("TLS terverifikasi lewat tunnel");
    let r = t.run("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()".into()).await.unwrap();
    assert_eq!(r.rows[0][0].as_deref(), Some("true"));
    via.tls_ca_pem = None;
    assert!(DbSession::connect(via, Some(target(&dir))).await.is_err(), "lewat tunnel tanpa CA harus ditolak");
    eprintln!("[9] TLS lewat tunnel SSH tervalidasi terhadap nama goshell-pg");
}
