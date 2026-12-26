//! Tes end-to-end `ShellSession` (PTY interaktif) terhadap server uji — tanpa Docker.
//!
//! Membuktikan: host baru ditolak sebelum shell dibuka, setelah dipercaya shell terbuka, input dikirim
//! & echo diterima, resize tidak memutus sesi, `exit` → `on_closed(Some(0))`, dan disconnect manual.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use goshell_core::{CoreError, ShellListener, ShellOptions, ShellSession, SshTarget};
use support::sshd::{self, Opts};

#[derive(Default)]
struct Rec {
    out: Mutex<Vec<u8>>,
    closed: Mutex<Option<(Option<u32>, Option<String>)>>,
}
impl ShellListener for Rec {
    fn on_data(&self, data: Vec<u8>) {
        self.out.lock().unwrap().extend(data);
    }
    fn on_closed(&self, exit_code: Option<u32>, error: Option<String>) {
        *self.closed.lock().unwrap() = Some((exit_code, error));
    }
}
impl Rec {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.out.lock().unwrap()).into_owned()
    }
    async fn wait_for(&self, needle: &str) {
        for _ in 0..100 {
            if self.text().contains(needle) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("tidak muncul {needle:?}; keluaran: {:?}", self.text());
    }
    async fn wait_closed(&self) -> (Option<u32>, Option<String>) {
        for _ in 0..100 {
            if let Some(c) = self.closed.lock().unwrap().clone() {
                return c;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("sesi tidak tertutup");
    }
}

fn opts() -> ShellOptions {
    ShellOptions {
        term: "xterm-256color".into(),
        cols: 80,
        rows: 24,
        env: vec![],
    }
}

fn target(port: u16) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(),
        port,
        username: sshd::USER.into(),
        password: Some(sshd::PASSWORD.into()),
        private_key: None,
        passphrase: None,
        use_agent: false,
        interactive: None,
        forwarding: None,
        proxy: None,
        jump: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_interaktif() {
    let dir = std::env::temp_dir().join(format!("goshell-shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    // SAFETY: satu-satunya fungsi tes di binary ini
    unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", dir.join("known_hosts")) };
    let port = sshd::start(
        Opts {
            root: dir.join("root"),
            host_seed: 7,
            authorized: None,
            malicious: false,
            ..Default::default()
        },
        0,
    )
    .await;

    // 1. Host baru: shell TIDAK dibuka sebelum fingerprint dipercaya
    let rec = Arc::new(Rec::default());
    match ShellSession::open(target(port), opts(), rec.clone()).await {
        Err(CoreError::UnknownHostKey {
            host, port, pubkey, ..
        }) => goshell_core::known_hosts_trust(host, port, pubkey).unwrap(),
        Err(e) => panic!("harus UnknownHostKey, dapat {e}"),
        Ok(_) => panic!("host baru TIDAK boleh diterima otomatis"),
    }
    assert!(rec.out.lock().unwrap().is_empty());

    // 2. Setelah dipercaya: shell terbuka, sambutan diterima
    let s = ShellSession::open(target(port), opts(), rec.clone())
        .await
        .expect("buka shell");
    rec.wait_for("Selamat datang").await;
    assert!(s.is_open());
    assert_eq!(s.target(), format!("uji@127.0.0.1:{port}"));

    // 3. Input + echo (termasuk UTF-8) dan resize di tengah sesi
    s.write(b"halo dunia\r".to_vec()).unwrap();
    rec.wait_for("anda mengetik: halo dunia").await;
    s.resize(120, 40);
    s.write(b"kedua\r".to_vec()).unwrap();
    rec.wait_for("anda mengetik: kedua").await;

    // 4. exit dari server → on_closed(Some(0), None)
    s.write(b"exit\r".to_vec()).unwrap();
    assert_eq!(rec.wait_closed().await, (Some(0), None));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!s.is_open());
    assert!(
        s.write(b"x".to_vec()).is_err(),
        "menulis ke sesi tertutup harus error"
    );

    // 5. Disconnect manual
    let rec2 = Arc::new(Rec::default());
    let s2 = ShellSession::open(target(port), opts(), rec2.clone())
        .await
        .expect("buka shell 2");
    rec2.wait_for("$ ").await;
    s2.disconnect();
    let (_, err) = rec2.wait_closed().await;
    assert_eq!(err, None);

    // 6. TERM berbahaya ditolak sebelum koneksi
    let bad = ShellOptions {
        term: "xterm\nX".into(),
        ..opts()
    };
    assert!(matches!(
        ShellSession::open(target(port), bad, Arc::new(Rec::default())).await,
        Err(CoreError::Invalid { .. })
    ));

    std::fs::remove_dir_all(dir).ok();
}
