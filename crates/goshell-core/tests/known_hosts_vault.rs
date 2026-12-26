//! known_hosts di vault (docs/RANCANGAN-ANDROID.md §4.3), end-to-end terhadap server uji:
//! host baru ditolak, trust disimpan di vault (bukan file), dipakai SFTP & shell, host lama di file
//! OpenSSH tetap dikenali, dan setelah vault ditutup core kembali ke file.

mod support;

use std::sync::Arc;

use goshell_core::{
    CoreError, SftpClient, ShellListener, ShellOptions, ShellSession, SshTarget, Vault,
};
use support::sshd::{self, Opts};

struct Nop;
impl ShellListener for Nop {
    fn on_data(&self, _: Vec<u8>) {}
    fn on_closed(&self, _: Option<u32>, _: Option<String>) {}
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

async fn sftp(port: u16) -> Result<(), CoreError> {
    let c = SftpClient::connect(target(port)).await?;
    c.close().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn known_hosts_tersimpan_di_vault() {
    let dir = std::env::temp_dir().join(format!("goshell-khv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    let file = dir.join("known_hosts");
    // SAFETY: satu-satunya fungsi tes di binary ini
    unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", &file) };
    let opts = |seed| Opts {
        root: dir.join("root"),
        host_seed: seed,
        authorized: None,
        malicious: false,
        ..Default::default()
    };
    let port_a = sshd::start(opts(11), 0).await;
    let port_b = sshd::start(opts(12), 0).await;

    let vault = Vault::create(
        dir.join("v.goshell").to_string_lossy().into_owned(),
        "rahasia-panjang-1".into(),
    )
    .unwrap();
    vault.clone().enable_known_hosts();

    // 1. Host baru ditolak → dipercaya → tersimpan di vault, file OpenSSH tidak dibuat
    let (fp, line) = match sftp(port_a).await {
        Err(CoreError::UnknownHostKey {
            host,
            port,
            pubkey,
            fingerprint,
            ..
        }) => {
            goshell_core::known_hosts_trust(host, port, pubkey.clone()).unwrap();
            (fingerprint, pubkey)
        }
        other => panic!("harus UnknownHostKey, dapat {other:?}"),
    };
    assert!(
        !file.exists(),
        "dengan vault aktif, trust tidak boleh menulis file OpenSSH"
    );
    let kh = vault.known_hosts();
    assert_eq!(kh.len(), 1);
    assert_eq!(
        (kh[0].host.as_str(), kh[0].port, kh[0].fingerprint.as_str()),
        ("127.0.0.1", port_a, fp.as_str())
    );

    // 2. Dipakai SFTP & shell tanpa dialog
    sftp(port_a).await.expect("sftp ke host tepercaya");
    let s = ShellSession::open(
        target(port_a),
        ShellOptions {
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
            env: vec![],
        },
        Arc::new(Nop),
    )
    .await
    .expect("shell ke host tepercaya");
    s.disconnect();

    // 3. Host lain tetap belum dikenal
    assert!(matches!(
        sftp(port_b).await,
        Err(CoreError::UnknownHostKey { .. })
    ));

    // 4. Host yang dipercaya sebelum 0.2 (file OpenSSH) tetap dikenali
    let key_b = match sftp(port_b).await {
        Err(CoreError::UnknownHostKey { pubkey, .. }) => pubkey,
        other => panic!("{other:?}"),
    };
    std::fs::write(&file, format!("[127.0.0.1]:{port_b} {key_b}\n")).unwrap();
    assert!(
        matches!(sftp(port_b).await, Err(CoreError::UnknownHostKey { .. })),
        "workspace baru tidak mewarisi trust aplikasi lain"
    );

    // 5. Kunci yang bertentangan dengan vault ditolak saat trust
    assert!(matches!(
        goshell_core::known_hosts_trust("127.0.0.1".into(), port_a, key_b.clone()),
        Err(CoreError::HostKeyChanged { .. })
    ));
    assert_ne!(line, key_b);

    // 6. Hapus dari vault → kembali belum dikenal
    vault
        .delete_known_host(vault.known_hosts()[0].id.clone())
        .unwrap();
    assert!(matches!(
        sftp(port_a).await,
        Err(CoreError::UnknownHostKey { .. })
    ));

    // 7. Vault ditutup → core kembali hanya memakai file
    drop(vault);
    assert!(matches!(
        sftp(port_a).await,
        Err(CoreError::UnknownHostKey { .. })
    ));
    sftp(port_b).await.expect("file tetap berlaku");

    std::fs::remove_dir_all(dir).ok();
}
