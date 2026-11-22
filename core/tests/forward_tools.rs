//! Port forwarding L/R/D (`Forwarder`) dan alat jaringan (`net_*`) terhadap server uji — tanpa Docker.

mod support;

use std::sync::Arc;
use std::time::Duration;

use goshell_core::{CoreError, ForwardKind, Forwarder, SftpClient, SshTarget};
use support::sshd::{self, Opts};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn target(port: u16) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(), port, username: sshd::USER.into(), password: Some(sshd::PASSWORD.into()),
        private_key: None, passphrase: None, use_agent: false, proxy: None, jump: None,
    }
}

/// Server echo lokal: membalas apa pun yang diterima, diawali "echo:".
async fn echo_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 256];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 { break }
                    let mut out = b"echo:".to_vec();
                    out.extend_from_slice(&buf[..n]);
                    if s.write_all(&out).await.is_err() { break }
                }
            });
        }
    });
    port
}

async fn roundtrip(mut s: TcpStream, msg: &str) -> String {
    s.write_all(msg.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 256];
    let n = tokio::time::timeout(Duration::from_secs(10), s.read(&mut buf)).await.expect("balasan").unwrap();
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn forwarding_dan_alat_jaringan() {
    let dir = std::env::temp_dir().join(format!("goshell-fwd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    // SAFETY: satu-satunya fungsi tes di binary ini
    unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", dir.join("known_hosts")) };
    let port = sshd::start(Opts { root: dir.join("root"), host_seed: 21, authorized: None, malicious: false }, 0).await;
    match SftpClient::connect(target(port)).await {
        Err(CoreError::UnknownHostKey { host, port, pubkey, .. }) => goshell_core::known_hosts_trust(host, port, pubkey).unwrap(),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("host baru tidak boleh diterima otomatis"),
    }
    let echo = echo_server().await;

    // 1. Local (-L): 127.0.0.1:<acak> → echo lewat server
    let l = Forwarder::start(target(port), ForwardKind::Local, "127.0.0.1".into(), 0, "127.0.0.1".into(), echo, false).await.unwrap();
    assert!(l.is_running() && l.bound_port() != 0);
    let s = TcpStream::connect(("127.0.0.1", l.bound_port())).await.unwrap();
    assert_eq!(roundtrip(s, "halo-L").await, "echo:halo-L");
    l.stop();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!l.is_running());
    assert!(TcpStream::connect(("127.0.0.1", l.bound_port())).await.is_err(), "port ditutup setelah stop");

    // 2. Dynamic (-D): SOCKS5 CONNECT domain "localhost" → echo
    let d = Forwarder::start(target(port), ForwardKind::Dynamic, String::new(), 0, String::new(), 0, false).await.unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", d.bound_port())).await.unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut r = [0u8; 2];
    s.read_exact(&mut r).await.unwrap();
    assert_eq!(r, [5, 0]);
    let mut req = vec![5, 1, 0, 3, 9];
    req.extend_from_slice(b"localhost");
    req.extend_from_slice(&echo.to_be_bytes());
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 10];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[1], 0, "SOCKS CONNECT berhasil");
    assert_eq!(roundtrip(s, "halo-D").await, "echo:halo-D");
    // SOCKS dengan autentikasi saja ditolak
    let mut s = TcpStream::connect(("127.0.0.1", d.bound_port())).await.unwrap();
    s.write_all(&[5, 1, 2]).await.unwrap();
    s.read_exact(&mut r).await.unwrap();
    assert_eq!(r, [5, 0xFF]);
    d.stop();

    // 3. Remote (-R): port di "server" → echo di sisi klien
    let rf = Forwarder::start(target(port), ForwardKind::Remote, "127.0.0.1".into(), 0, "127.0.0.1".into(), echo, false).await.unwrap();
    assert!(rf.bound_port() != 0);
    let s = TcpStream::connect(("127.0.0.1", rf.bound_port())).await.unwrap();
    assert_eq!(roundtrip(s, "halo-R").await, "echo:halo-R");
    rf.stop();

    // 4. Bind ke jaringan tanpa izin eksplisit ditolak; tujuan berbahaya ditolak
    assert!(matches!(
        Forwarder::start(target(port), ForwardKind::Local, "0.0.0.0".into(), 0, "127.0.0.1".into(), echo, false).await,
        Err(CoreError::Invalid { .. })
    ));
    assert!(Forwarder::start(target(port), ForwardKind::Local, String::new(), 0, "-oProxyCommand=x".into(), 22, false).await.is_err());

    // 5. Alat jaringan
    let ok = goshell_core::net_tcp_probe("127.0.0.1".into(), echo, 2000).await.unwrap();
    assert!(ok.ok && ok.address.starts_with("127.0.0.1"));
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port(); // sudah ditutup
    assert!(!goshell_core::net_tcp_probe("127.0.0.1".into(), closed, 2000).await.unwrap().ok);
    assert!(goshell_core::net_tcp_probe("a b".into(), 1, 100).await.is_err());
    let ips = goshell_core::net_dns_lookup("localhost".into()).await.unwrap();
    assert!(ips.iter().any(|i| i == "127.0.0.1" || i == "::1"), "{ips:?}");

    // 6. Sertifikat TLS: server lokal dengan CA sendiri
    let (tls_port, ca_pem) = tls_server().await;
    let info = goshell_core::net_tls_inspect("localhost".into(), tls_port, None).await.unwrap();
    assert!(!info.trusted && info.trust_error.is_some(), "CA tidak dikenal → tidak tepercaya");
    assert!(info.sans.contains(&"localhost".to_string()) && info.sha256.starts_with("SHA256:"));
    let info = goshell_core::net_tls_inspect("localhost".into(), tls_port, Some(ca_pem)).await.unwrap();
    assert!(info.trusted, "{:?}", info.trust_error);
    assert!(info.not_after > info.not_before && info.chain_len == 1);

    std::fs::remove_dir_all(dir).ok();
}

async fn tls_server() -> (u16, String) {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let ca_key = KeyPair::generate().unwrap();
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let key = KeyPair::generate().unwrap();
    let cert = CertificateParams::new(vec!["localhost".into()]).unwrap().signed_by(&key, &ca, &ca_key).unwrap();
    let cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], rustls::pki_types::PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = l.accept().await {
            let a = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(mut s) = a.accept(tcp).await {
                    let _ = s.shutdown().await;
                }
            });
        }
    });
    (port, ca.pem())
}
