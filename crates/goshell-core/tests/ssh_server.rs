//! Tes end-to-end core terhadap server SSH/SFTP uji (tests/support/sshd.rs) — tanpa Docker.
//!
//! Membuktikan: host baru tidak diterima otomatis, trust → known_hosts, kunci berubah ditolak,
//! autentikasi password/key, OTP tidak dijawab dengan password, validasi hostname, SFTP penuh,
//! path traversal dari server jahat ditolak, dan koneksi lewat proxy SOCKS5/HTTP.

mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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
#[derive(Debug)]
struct Otp {
    answer: Option<&'static str>,
    calls: AtomicU64,
}
impl goshell_core::InteractiveAuth for Otp {
    fn request<'a>(
        &'a self,
        r: goshell_core::AuthRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<String>, CoreError>> + Send + 'a>,
    > {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(r.prompts.len(), 1);
            assert_eq!(r.prompts[0].prompt, "Verification code: ");
            assert!(!r.prompts[0].echo);
            self.answer
                .map(|s| vec![s.into()])
                .ok_or(CoreError::Cancelled)
        })
    }
}
struct CancelAfter(AtomicBool);
impl TransferProgress for CancelAfter {
    fn on_progress(&self, done: u64, _: u64, _: String) {
        if done >= 128 * 1024 {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
fn progress() -> Arc<P> {
    Arc::new(P {
        last: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
    })
}

fn target(port: u16, key: &str) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(),
        port,
        username: sshd::USER.into(),
        password: None,
        private_key: Some(key.to_string()),
        passphrase: None,
        use_agent: false,
        interactive: None,
        forwarding: None,
        proxy: None,
        jump: None,
    }
}

fn with_password(port: u16, user: &str, pw: &str) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(),
        port,
        username: user.into(),
        password: Some(pw.into()),
        private_key: None,
        passphrase: None,
        use_agent: false,
        interactive: None,
        forwarding: None,
        proxy: None,
        jump: None,
    }
}

/// Percayai server (seperti klik "Percayai" di dialog fingerprint) dan kembalikan fingerprint-nya.
async fn trust(t: SshTarget) -> String {
    match SftpClient::connect(t).await {
        Err(CoreError::UnknownHostKey {
            host,
            port,
            pubkey,
            fingerprint,
            ..
        }) => {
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
    let client_pem = client
        .to_openssh(ssh_key::LineEnding::LF)
        .unwrap()
        .to_string();
    let client_pub = russh::keys::parse_public_key_base64(
        client
            .public_key()
            .to_openssh()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap(),
    )
    .unwrap();

    let port = sshd::start(
        Opts {
            root: root.clone(),
            host_seed: 1,
            authorized: Some(client_pub),
            malicious: true,
            ..Default::default()
        },
        0,
    )
    .await;
    let port_b = sshd::start(
        Opts {
            root: root.clone(),
            host_seed: 2,
            authorized: None,
            malicious: false,
            ..Default::default()
        },
        0,
    )
    .await;

    // ---- 1. Host baru ditolak, lalu dipercaya ----
    assert!(!dir.join("known_hosts").exists());
    let fp = trust(target(port, &client_pem)).await;
    let kh = std::fs::read_to_string(dir.join("known_hosts")).unwrap();
    assert!(
        kh.trim_start()
            .starts_with(&format!("[127.0.0.1]:{port} ssh-ed25519 ")),
        "{kh}"
    );
    eprintln!("[1] host baru ditolak lalu dipercaya: {fp}");

    // ---- 2. Kunci berubah: entri port B diisi kunci server A → ditolak ----
    let line_a = kh
        .split_whitespace()
        .skip(1)
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    std::fs::write(
        dir.join("known_hosts"),
        format!("{kh}[127.0.0.1]:{port_b} {line_a}\n"),
    )
    .unwrap();
    match SftpClient::connect(with_password(port_b, sshd::USER, sshd::PASSWORD)).await {
        Err(CoreError::HostKeyChanged { fingerprint, .. }) => {
            eprintln!("[2] kunci berubah ditolak (sekarang {fingerprint})")
        }
        Err(e) => panic!("harus HostKeyChanged, dapat {e}"),
        Ok(_) => panic!("kunci berubah TIDAK boleh diterima"),
    }
    // Menambah kunci berbeda untuk host yang sudah ada juga ditolak
    std::fs::write(dir.join("known_hosts"), &kh).unwrap();

    // ---- 3. Autentikasi ----
    SftpClient::connect(target(port, &client_pem))
        .await
        .expect("login key")
        .close()
        .await;
    SftpClient::connect(with_password(port, sshd::USER, sshd::PASSWORD))
        .await
        .expect("login password")
        .close()
        .await;
    assert!(matches!(
        SftpClient::connect(with_password(port, sshd::USER, "salah")).await,
        Err(CoreError::AuthFailed)
    ));
    match SftpClient::connect(with_password(port, sshd::OTP_USER, sshd::PASSWORD)).await {
        Err(CoreError::InteractiveAuth { prompt }) => {
            eprintln!("[3] prompt OTP tidak dijawab dengan password: {prompt:?}")
        }
        Err(e) => panic!("harus InteractiveAuth, dapat {e}"),
        Ok(_) => panic!("login OTP tidak boleh berhasil"),
    }
    eprintln!("[3] key & password diterima, password salah ditolak");

    // Interactive answers are separate from the saved password, including partial-success MFA.
    for (user, private_key, password) in [
        (sshd::OTP_USER, None, Some(sshd::PASSWORD.into())),
        (sshd::MULTI_USER, Some(client_pem.clone()), None),
        (sshd::MULTI_USER, None, Some(sshd::PASSWORD.into())),
    ] {
        let broker = Arc::new(Otp {
            answer: Some("123456"),
            calls: AtomicU64::new(0),
        });
        let mut t = with_password(port, user, "");
        t.private_key = private_key;
        t.password = password;
        t.interactive = Some(broker.clone());
        SftpClient::connect(t)
            .await
            .expect("interactive OTP/MFA must succeed")
            .close()
            .await;
        assert_eq!(broker.calls.load(Ordering::SeqCst), 1);
    }
    for answer in [Some("wrong-otp"), None] {
        let mut t = with_password(port, sshd::OTP_USER, sshd::PASSWORD);
        t.interactive = Some(Arc::new(Otp {
            answer,
            calls: AtomicU64::new(0),
        }));
        assert!(SftpClient::connect(t).await.is_err());
    }
    let monitor = goshell_core::ServerMonitor::connect(target(port, &client_pem))
        .await
        .unwrap();
    let info = monitor.info().await.unwrap();
    assert_eq!(info.hostname, "dummy-core-monitor");
    assert_eq!(info.cpu_cores, 4);
    assert_eq!(monitor.sample().await.unwrap().cpu_percent, 25.0);
    monitor.close().await;
    assert!(monitor.sample().await.is_err());
    // A dummy X server receives the real local cookie, never the server-supplied fake cookie.
    let mut display_listener = None;
    for display in (0..64u16).rev() {
        if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", 6000 + display)).await {
            display_listener = Some((display, listener));
            break;
        }
    }
    let (display, listener) = display_listener.expect("one free test X11 port");
    let xserver = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut setup = [0u8; 48];
        tcp.read_exact(&mut setup).await.unwrap();
        assert_eq!(&setup[32..], &[22u8; 16]);
        tcp.write_all(b"OKX").await.unwrap();
    });
    let mut x_target = target(port, &client_pem);
    x_target.forwarding = Some(
        goshell_core::ForwardingOptions::new(
            false,
            Some(goshell_core::X11Config {
                display,
                cookie: [22; 16],
                socket: None,
            }),
        )
        .unwrap(),
    );
    let (session, mut events) = goshell_core::ShellSession::open_stream(
        x_target,
        goshell_core::ShellOptions {
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
            env: vec![],
        },
    )
    .await
    .unwrap();
    let mut received = vec![];
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while let Some(e) = events.recv().await {
            if let goshell_core::ShellEvent::Data(data) = e {
                received.extend(data);
            }
            if received.windows(14).any(|b| b == b"X11_FORWARD_OK") {
                return;
            }
        }
        panic!("X11 forwarding did not complete");
    })
    .await
    .unwrap();
    session.disconnect();
    xserver.await.unwrap();
    // ---- 4. Hostname berbahaya ----
    let mut evil = target(port, &client_pem);
    evil.hostname = "-oProxyCommand=calc.exe".into();
    assert!(matches!(
        SftpClient::connect(evil).await,
        Err(CoreError::Invalid { .. })
    ));
    eprintln!("[4] hostname berbahaya ditolak sebelum koneksi");

    // ---- 5. SFTP penuh ----
    let c = SftpClient::connect(target(port, &client_pem))
        .await
        .expect("sftp");
    assert_eq!(c.home().await.unwrap(), "/");
    let local = dir.join("lokal").join("proyek");
    std::fs::create_dir_all(local.join("sub")).unwrap();
    std::fs::write(local.join("halo.txt"), "halo goshell").unwrap();
    std::fs::write(
        local.join("sub").join("besar.bin"),
        vec![7u8; 3 * 1024 * 1024],
    )
    .unwrap();
    let p = progress();
    c.upload(local.to_string_lossy().into_owned(), "/".into(), p.clone())
        .await
        .unwrap();
    assert_eq!(p.last.load(Ordering::SeqCst), 3 * 1024 * 1024 + 12);
    let names: Vec<String> = c
        .list("/proyek".into())
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["sub", "halo.txt"]);
    c.rename("/proyek/halo.txt".into(), "/proyek/hai.txt".into())
        .await
        .unwrap();
    let dl = dir.join("unduh");
    std::fs::create_dir_all(&dl).unwrap();
    c.download(
        "/proyek".into(),
        dl.to_string_lossy().into_owned(),
        progress(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(dl.join("proyek").join("hai.txt")).unwrap(),
        "halo goshell"
    );
    assert_eq!(
        std::fs::metadata(dl.join("proyek").join("sub").join("besar.bin"))
            .unwrap()
            .len(),
        3 * 1024 * 1024
    );
    let cancel = Arc::new(P {
        last: AtomicU64::new(0),
        cancel: AtomicBool::new(true),
    });
    assert!(matches!(
        c.download(
            "/proyek/sub/besar.bin".into(),
            dl.to_string_lossy().into_owned(),
            cancel
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    // Timpa aman: batal tidak menyentuh file lama, timpa sukses mengganti isi, tanpa sisa file sementara
    let baru = dir.join("lokal").join("hai.txt");
    std::fs::write(&baru, "isi baru").unwrap();
    let batal = Arc::new(P {
        last: AtomicU64::new(0),
        cancel: AtomicBool::new(true),
    });
    assert!(matches!(
        c.upload(baru.to_string_lossy().into_owned(), "/proyek".into(), batal)
            .await,
        Err(CoreError::Cancelled)
    ));
    assert_eq!(
        std::fs::read_to_string(root.join("proyek").join("hai.txt")).unwrap(),
        "halo goshell"
    );
    assert_eq!(
        isi_folder(&root.join("proyek")),
        ["hai.txt", "sub"],
        "tidak ada sisa file sementara"
    );
    c.upload(
        baru.to_string_lossy().into_owned(),
        "/proyek".into(),
        progress(),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("proyek").join("hai.txt")).unwrap(),
        "isi baru"
    );
    assert_eq!(
        isi_folder(&root.join("proyek")),
        ["hai.txt", "sub"],
        "tidak ada sisa file sementara"
    );
    c.remove("/proyek".into()).await.unwrap();
    assert!(!root.join("proyek").exists());
    eprintln!("[5] SFTP: upload folder 3 MB, list, rename, download, batal, hapus — OK");

    // Desktop folder transfers include empty directories and reject existing targets.
    std::fs::create_dir(local.join("empty")).unwrap();
    c.upload_tree(local.to_string_lossy().into(), "/".into(), progress())
        .await
        .unwrap();
    assert!(root.join("proyek/empty").is_dir());
    assert!(
        c.upload_tree(local.to_string_lossy().into(), "/".into(), progress())
            .await
            .is_err()
    );
    let tree_dl = dir.join("tree-download");
    std::fs::create_dir(&tree_dl).unwrap();
    c.download_tree(
        "/proyek".into(),
        tree_dl.to_string_lossy().into(),
        progress(),
    )
    .await
    .unwrap();
    assert!(tree_dl.join("proyek/empty").is_dir());
    assert_eq!(
        std::fs::read(tree_dl.join("proyek/halo.txt")).unwrap(),
        b"halo goshell"
    );
    assert!(
        c.download_tree(
            "/proyek".into(),
            tree_dl.to_string_lossy().into(),
            progress()
        )
        .await
        .is_err()
    );
    let cancel = Arc::new(P {
        last: AtomicU64::new(0),
        cancel: AtomicBool::new(true),
    });
    let cancelled_dir = dir.join("cancelled-tree");
    std::fs::create_dir(&cancelled_dir).unwrap();
    assert!(matches!(
        c.download_tree(
            "/proyek".into(),
            cancelled_dir.to_string_lossy().into(),
            cancel
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    assert_eq!(std::fs::read_dir(&cancelled_dir).unwrap().count(), 0);
    let partial = Arc::new(CancelAfter(AtomicBool::new(false)));
    assert!(matches!(
        c.download_tree(
            "/proyek".into(),
            cancelled_dir.to_string_lossy().into(),
            partial.clone()
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    assert!(partial.0.load(Ordering::SeqCst));
    assert_eq!(std::fs::read_dir(&cancelled_dir).unwrap().count(), 0);
    let upload_cancel = dir.join("upload-cancel");
    std::fs::create_dir(&upload_cancel).unwrap();
    std::fs::write(upload_cancel.join("large.bin"), vec![3u8; 1024 * 1024]).unwrap();
    let partial = Arc::new(CancelAfter(AtomicBool::new(false)));
    assert!(matches!(
        c.upload_tree(
            upload_cancel.to_string_lossy().into(),
            "/".into(),
            partial.clone()
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    assert!(partial.0.load(Ordering::SeqCst));
    assert!(!root.join("upload-cancel").exists());
    assert!(!std::fs::read_dir(&root).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".goshell-")
    }));
    c.remove("/proyek".into()).await.unwrap();
    // Resume survives reconnect/manifest serialization, validates partial prefixes, and never publishes a partial tree.
    let input = dir.join("resume-input");
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(input.join("empty")).unwrap();
    let contents = vec![41u8; 3 * 1024 * 1024];
    std::fs::write(input.join("payload.bin"), &contents).unwrap();
    std::fs::write(input.join("Kembar"), b"#!").unwrap();
    // Nama yang hanya beda huruf besar/kecil: sah bila disknya membedakan
    let twins = !input.join("kembar").exists();
    if twins {
        std::fs::write(input.join("kembar"), b"x").unwrap();
    }
    #[cfg(unix)]
    let check_modes = |root: &std::path::Path| {
        use std::os::unix::fs::PermissionsExt;
        for (rel, mode) in [
            ("", 0o755),
            ("empty", 0o700),
            ("payload.bin", 0o600),
            ("Kembar", 0o755),
        ] {
            let m = std::fs::metadata(root.join(rel)).unwrap().permissions();
            assert_eq!(m.mode() & 0o777, mode, "{rel}");
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (rel, mode) in [
            ("", 0o755),
            ("empty", 0o700),
            ("payload.bin", 0o600),
            ("Kembar", 0o755),
        ] {
            std::fs::set_permissions(input.join(rel), std::fs::Permissions::from_mode(mode))
                .unwrap();
        }
    }
    let plan = c
        .prepare_resumable(
            uuid::Uuid::new_v4().to_string(),
            true,
            input.to_string_lossy().into(),
            "/".into(),
            true,
            progress(),
        )
        .await
        .unwrap();
    let paused = Arc::new(CancelAfter(AtomicBool::new(false)));
    assert!(matches!(
        c.run_resumable(&plan, paused).await,
        Err(CoreError::Cancelled)
    ));
    assert!(!root.join("resume-input").exists());
    let plan: goshell_core::ResumePlan =
        serde_json::from_slice(&serde_json::to_vec(&plan).unwrap()).unwrap();
    let reconnect = SftpClient::connect(target(port, &client_pem))
        .await
        .unwrap();
    reconnect.run_resumable(&plan, progress()).await.unwrap();
    assert_eq!(
        std::fs::read(root.join("resume-input/payload.bin")).unwrap(),
        contents
    );
    assert!(root.join("resume-input/empty").is_dir());
    #[cfg(unix)]
    check_modes(&root.join("resume-input"));
    reconnect.run_resumable(&plan, progress()).await.unwrap();
    let parent = dir.join("resume-download");
    std::fs::create_dir(&parent).unwrap();
    let download = reconnect
        .prepare_resumable(
            uuid::Uuid::new_v4().to_string(),
            false,
            "/resume-input".into(),
            parent.to_string_lossy().into(),
            true,
            progress(),
        )
        .await
        .unwrap();
    assert!(matches!(
        reconnect
            .run_resumable(&download, Arc::new(CancelAfter(AtomicBool::new(false))))
            .await,
        Err(CoreError::Cancelled)
    ));
    assert!(!parent.join("resume-input").exists());
    let partial = std::path::Path::new(&download.staging).join("payload.bin");
    // Tulisan terakhir sebelum pembatalan bisa baru sampai ke disk sesaat kemudian
    for _ in 0..200 {
        if std::fs::metadata(&partial).unwrap().len() >= 256 * 1024 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&partial)
            .unwrap()
            .write_all(&[99])
            .unwrap();
    }
    assert!(
        reconnect
            .run_resumable(&download, progress())
            .await
            .is_err()
    );
    assert!(!parent.join("resume-input").exists());
    {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&partial)
            .unwrap()
            .write_all(&[41])
            .unwrap();
    }
    reconnect
        .run_resumable(&download, progress())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(parent.join("resume-input/payload.bin")).unwrap(),
        contents
    );
    assert_eq!(
        std::fs::read_dir(parent.join("resume-input"))
            .unwrap()
            .count(),
        3 + usize::from(twins)
    );
    #[cfg(unix)]
    check_modes(&parent.join("resume-input"));
    reconnect.mkdir("/resume-single".into()).await.unwrap();
    let file_plan = reconnect
        .prepare_resumable(
            uuid::Uuid::new_v4().to_string(),
            true,
            input.join("payload.bin").to_string_lossy().into(),
            "/resume-single".into(),
            false,
            progress(),
        )
        .await
        .unwrap();
    assert!(matches!(
        reconnect
            .run_resumable(&file_plan, Arc::new(CancelAfter(AtomicBool::new(false))))
            .await,
        Err(CoreError::Cancelled)
    ));
    std::fs::write(input.join("payload.bin"), b"changed-source").unwrap();
    assert!(
        reconnect
            .run_resumable(&file_plan, progress())
            .await
            .is_err()
    );
    assert!(!root.join("resume-single/payload.bin").exists());
    reconnect.discard_resumable(&file_plan).await.unwrap();
    reconnect.close().await;
    // The desktop API uses exclusive single-file uploads and atomic downloads.
    c.upload_file(
        local.join("halo.txt").to_string_lossy().into(),
        "/".into(),
        progress(),
    )
    .await
    .unwrap();
    std::fs::write(local.join("halo.txt"), "must-not-overwrite").unwrap();
    assert!(
        c.upload_file(
            local.join("halo.txt").to_string_lossy().into(),
            "/".into(),
            progress()
        )
        .await
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(root.join("halo.txt")).unwrap(),
        "halo goshell"
    );
    let single = dl.join("selected-name.txt");
    c.download_file(
        "/halo.txt".into(),
        single.to_string_lossy().into(),
        progress(),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&single).unwrap(), "halo goshell");
    std::fs::write(&single, "keep-existing").unwrap();
    let cancelled = Arc::new(P {
        last: AtomicU64::new(0),
        cancel: AtomicBool::new(true),
    });
    assert!(matches!(
        c.download_file(
            "/halo.txt".into(),
            single.to_string_lossy().into(),
            cancelled
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    assert_eq!(std::fs::read_to_string(&single).unwrap(), "keep-existing");
    assert!(
        !std::fs::read_dir(&dl).unwrap().any(|e| e
            .unwrap()
            .path()
            .extension()
            .is_some_and(|x| x == "part"))
    );

    // ---- 6. Path traversal dari server jahat ----
    let trap = dir.join("a").join("b").join("tujuan");
    std::fs::create_dir_all(&trap).unwrap();
    match c
        .download(
            "/jebakan".into(),
            trap.to_string_lossy().into_owned(),
            progress(),
        )
        .await
    {
        Err(CoreError::UnsafePath { name, reason }) => {
            eprintln!("[6] server jahat ditolak: {name:?} ({reason})")
        }
        other => panic!("harus UnsafePath, dapat {:?}", other.map(|_| ())),
    }
    assert!(matches!(
        c.download_tree("/jebakan".into(), trap.to_string_lossy().into(), progress())
            .await,
        Err(CoreError::UnsafePath { .. })
    ));
    for f in [
        dir.join("a").join("pwned.txt"),
        dir.join("pwned.txt"),
        PathBuf::from("/abs/pwned.txt"),
        PathBuf::from("C:pwned.txt"),
    ] {
        assert!(
            !f.exists(),
            "file jebakan tertulis di luar tujuan: {}",
            f.display()
        );
    }
    c.close().await;

    // ---- 7. Lewat proxy SOCKS5 & HTTP (scripts/test-proxy.py) ----
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("scripts")
        .join("test-proxy.py");
    let log = dir.join("proxy.log");
    let (socks, http) = (free_port(), free_port());
    let py_bin = ["python3", "python"]
        .into_iter()
        .find(|b| {
            std::process::Command::new(b)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
        })
        .unwrap_or("python3");
    let mut py = std::process::Command::new(py_bin)
        .args([
            "-I",
            &script.to_string_lossy(),
            &socks.to_string(),
            &http.to_string(),
            "goshell",
            "proxy-pw",
            &log.to_string_lossy(),
        ])
        .spawn()
        .expect("python untuk proxy uji");
    // Tunggu sampai benar-benar siap: di komputer yang sibuk Python bisa butuh lebih dari sedetik
    for p in [socks, http] {
        for _ in 0..200 {
            if tokio::net::TcpStream::connect(("127.0.0.1", p))
                .await
                .is_ok()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
    for (kind, pport) in [(ProxyKind::Socks5, socks), (ProxyKind::Http, http)] {
        let mut via = target(port, &client_pem);
        via.proxy = Some(HostProxy {
            kind,
            host: "127.0.0.1".into(),
            port: pport,
            username: Some("goshell".into()),
            password: Some("proxy-pw".into()),
        });
        let c = SftpClient::connect(via.clone())
            .await
            .unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_eq!(c.home().await.unwrap(), "/");
        c.close().await;
        via.proxy.as_mut().unwrap().password = Some("salah".into());
        assert!(
            matches!(SftpClient::connect(via).await, Err(CoreError::Proxy { .. })),
            "{kind:?}: login proxy salah harus ditolak"
        );
    }
    let _ = py.kill();
    let plog = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        plog.contains(&format!("socks 127.0.0.1:{port}"))
            && plog.contains(&format!("http 127.0.0.1:{port}")),
        "{plog}"
    );
    eprintln!("[7] proxy SOCKS5 & HTTP: tersambung, login salah ditolak");

    // ---- 8. Lewat jump host (server B) ke target (server A) ----
    let jump = goshell_core::JumpTarget {
        hostname: "127.0.0.1".into(),
        port: port_b,
        username: sshd::USER.into(),
        password: Some(sshd::PASSWORD.into()),
        private_key: None,
        passphrase: None,
        use_agent: false,
        interactive: None,
        forwarding: None,
        proxy: None,
    };
    let mut via = target(port, &client_pem);
    via.jump = Some(jump.clone());
    // Jump host belum dikenal → ditolak dulu (host key jump juga diverifikasi)
    match SftpClient::connect(via.clone()).await {
        Err(CoreError::UnknownHostKey {
            host,
            port: p,
            pubkey,
            ..
        }) => {
            assert_eq!(p, port_b, "yang belum dikenal harus jump host");
            goshell_core::known_hosts_trust(host, p, pubkey).unwrap();
        }
        other => panic!(
            "harus UnknownHostKey jump host, dapat {:?}",
            other.map(|_| ())
        ),
    }
    let c = SftpClient::connect(via.clone())
        .await
        .expect("SFTP lewat jump host");
    assert_eq!(c.home().await.unwrap(), "/");
    let names: Vec<String> = c
        .list("/".into())
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert!(names.contains(&"jebakan".to_string()), "{names:?}");
    c.close().await;
    // Password jump salah → gagal di jump host
    let mut bad = via.clone();
    bad.jump.as_mut().unwrap().password = Some("salah".into());
    assert!(matches!(
        SftpClient::connect(bad).await,
        Err(CoreError::AuthFailed)
    ));
    eprintln!(
        "[8] jump host: host key jump diverifikasi, SFTP lewat jump OK, password jump salah ditolak"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn isi_folder(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
