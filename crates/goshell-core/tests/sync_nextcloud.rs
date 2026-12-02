//! Sync vault lewat core terhadap server Nextcloud tiruan (`scripts/test-nextcloud-mock.py`, butuh Python 3).
//!
//! Membuktikan: Login Flow v2 (belum login → `None`, setelah "browser" membuka halaman → app password),
//! unggah salinan pertama (`If-None-Match: *`), perangkat baru memulihkan vault, perubahan dua arah
//! tergabung, sync tanpa perubahan tidak mengunggah, dan app password yang dicabut → `CloudAuth`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

use goshell_core::{CloudProvider, CoreError, Host, Vault};

struct Mock(Child);
impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// "Browser" membuka halaman login (GET sederhana tanpa TLS).
fn browser_open(url: &str) {
    let rest = url.strip_prefix("http://").unwrap();
    let (authority, path) = rest.split_at(rest.find('/').unwrap());
    let mut s = std::net::TcpStream::connect(authority).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(
        out.starts_with("HTTP/1.0 200") || out.starts_with("HTTP/1.1 200"),
        "{out}"
    );
}

fn host(label: &str) -> Host {
    serde_json::from_value(serde_json::json!({
        "id": "", "hostname": "10.0.0.9", "label": label, "tags": [], "color": "#22C55E",
        "port": 22, "username": "root", "auth": "password", "password": "rahasia", "updated_at": 0, "deleted": false
    }))
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_gocloud_end_to_end() {
    let python = ["python", "python3"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let Some(python) = python else {
        eprintln!("Python tidak ada — tes dilewati");
        return;
    };
    let dir: PathBuf = std::env::temp_dir().join(format!("goshell-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/test-nextcloud-mock.py");
    let _mock = Mock(
        Command::new(python)
            .arg(&script)
            .arg(port.to_string())
            .arg(dir.join("server"))
            .arg(dir.join("mock.log"))
            .spawn()
            .expect("jalankan mock"),
    );
    let server = format!("http://127.0.0.1:{port}");
    let mut started = None;
    for _ in 0..50 {
        match goshell_core::nextcloud_login_start(server.clone()).await {
            Ok(s) => {
                started = Some(s);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    let start = started.expect("mock Nextcloud tidak menjawab");

    // 1. Login Flow v2
    assert!(
        goshell_core::nextcloud_login_poll(start.clone())
            .await
            .unwrap()
            .is_none(),
        "belum login di browser"
    );
    browser_open(&start.login_url);
    let account = goshell_core::nextcloud_login_poll(start)
        .await
        .unwrap()
        .expect("app password");
    assert_eq!(
        (account.login_name.as_str(), account.server.as_str()),
        ("uji", server.as_str())
    );
    let gocloud = CloudProvider::Nextcloud {
        account: account.clone(),
    };

    // 2. Perangkat A: salinan pertama
    let pw = "rahasia-panjang-1".to_string();
    let a = Vault::create(
        dir.join("a.goshell").to_string_lossy().into_owned(),
        pw.clone(),
    )
    .unwrap();
    a.upsert_host(host("dari-A")).unwrap();
    assert!(
        goshell_core::cloud_fetch_vault(gocloud.clone())
            .await
            .unwrap()
            .is_none()
    );
    let r = a.clone().sync(vec![gocloud.clone()]).await.unwrap();
    assert_eq!(r.pushed, vec!["GoCloud".to_string()]);
    let stored = std::fs::read(dir.join("server").join("vault.goshell")).unwrap();
    assert_eq!(
        &stored[..4],
        b"GOSH",
        "server hanya menerima vault terenkripsi"
    );

    // 3. Perangkat B: pulihkan dari GoCloud
    let blob = goshell_core::cloud_fetch_vault(gocloud.clone())
        .await
        .unwrap()
        .expect("salinan ada");
    let pb = dir.join("b.goshell");
    std::fs::write(&pb, blob).unwrap();
    let b = Vault::unlock(pb.to_string_lossy().into_owned(), pw.clone()).unwrap();
    assert_eq!(b.hosts().len(), 1);

    // 4. Tanpa perubahan → tidak ada unggahan
    let r = b.clone().sync(vec![gocloud.clone()]).await.unwrap();
    assert!(!r.local_changed && r.pushed.is_empty(), "{r:?}");

    // 5. Perubahan dua arah tergabung
    b.upsert_host(host("dari-B")).unwrap();
    assert_eq!(
        b.clone()
            .sync(vec![gocloud.clone()])
            .await
            .unwrap()
            .pushed
            .len(),
        1
    );
    a.upsert_host(host("dari-A-2")).unwrap();
    let r = a.clone().sync(vec![gocloud.clone()]).await.unwrap();
    assert!(r.local_changed && r.pushed.len() == 1, "{r:?}");
    assert_eq!(a.hosts().len(), 3);
    assert!(
        b.clone()
            .sync(vec![gocloud.clone()])
            .await
            .unwrap()
            .local_changed
    );
    assert_eq!(b.hosts().len(), 3);

    // 6. Ganti master password di A sementara B menambah host DI SELA sync dan unggah → tidak boleh hilang
    let b2 = b.clone();
    let gc2 = gocloud.clone();
    let between = async move {
        b2.upsert_host(host("dari-B-saat-ganti-password")).unwrap();
        let r = b2.sync(vec![gc2]).await.unwrap();
        assert_eq!(
            r.pushed.len(),
            1,
            "B berhasil mengunggah di sela proses ganti password A"
        );
    };
    let new_pw = "password-baru-sekali-2".to_string();
    let r = a
        .clone()
        .change_password_synced_with(pw.clone(), new_pw.clone(), vec![gocloud.clone()], between)
        .await
        .unwrap();
    assert_eq!(r.pushed, vec!["GoCloud".to_string()]);
    assert!(r.local_changed, "perubahan B harus tergabung ke A");
    assert!(
        a.hosts()
            .iter()
            .any(|h| h.label == "dari-B-saat-ganti-password"),
        "host B tidak boleh tertimpa"
    );
    // Salinan di server kini berkunci baru dan berisi host B
    let blob = goshell_core::cloud_fetch_vault(gocloud.clone())
        .await
        .unwrap()
        .unwrap();
    let pc = dir.join("c.goshell");
    std::fs::write(&pc, blob).unwrap();
    assert!(
        Vault::unlock(pc.to_string_lossy().into_owned(), pw.clone()).is_err(),
        "password lama tidak berlaku lagi"
    );
    let c = Vault::unlock(pc.to_string_lossy().into_owned(), new_pw.clone()).unwrap();
    assert!(
        c.hosts()
            .iter()
            .any(|h| h.label == "dari-B-saat-ganti-password")
    );
    // B (masih kunci lama) → KeyMismatch → adopt_remote dengan password baru
    assert!(matches!(
        b.clone().sync(vec![gocloud.clone()]).await,
        Err(CoreError::KeyMismatch)
    ));
    let blob = goshell_core::cloud_fetch_vault(gocloud.clone())
        .await
        .unwrap()
        .unwrap();
    b.adopt_remote(blob, new_pw).unwrap();
    assert_eq!(b.hosts().len(), a.hosts().len());

    // 7. App password dicabut → CloudAuth
    goshell_core::nextcloud_revoke(account).await.unwrap();
    assert!(matches!(
        a.clone().sync(vec![gocloud]).await,
        Err(CoreError::CloudAuth { .. })
    ));

    drop((a, b, c));
    std::fs::remove_dir_all(dir).ok();
}
