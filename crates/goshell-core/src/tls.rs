//! Konfigurasi TLS bersama (rustls) untuk semua driver database.
//!
//! - Provider kripto proses: aws-lc-rs (sama dengan russh). Dipasang sekali lewat [`ensure_provider`]
//!   sebelum koneksi TLS apa pun, karena beberapa driver memakai `ClientConfig::builder()`.
//! - Akar tepercaya: bundel Mozilla (`webpki-roots`) + penyimpanan sertifikat OS bila terbaca
//!   (Windows: certificate store) + CA kustom per koneksi (`tls_ca_pem`).
//! - `verify = false` hanya mematikan validasi sertifikat/nama host; tanda tangan handshake tetap
//!   diperiksa dan koneksi tetap terenkripsi. Lihat docs/RANCANGAN.md §8.3.

use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};

/// Pasang aws-lc-rs sebagai provider default proses (sekali). Aman dipanggil berulang.
pub fn ensure_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Gagal hanya bila provider lain sudah dipasang lebih dulu — itu tetap bisa dipakai.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

fn provider() -> Arc<CryptoProvider> {
    ensure_provider();
    CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
}

/// Uraikan satu atau beberapa sertifikat CA dalam format PEM.
pub fn parse_ca(pem: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let certs = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("CA (PEM) tidak valid: {e}"))?;
    if certs.is_empty() {
        return Err("CA (PEM) tidak valid: tidak ada blok CERTIFICATE".into());
    }
    Ok(certs)
}

/// Akar tepercaya: Mozilla + OS. Membaca penyimpanan OS lambat dan diperlukan di setiap permintaan, jadi hasilnya dipakai
/// ulang sebentar saja: sertifikat yang baru dipasang di OS terbaca tanpa membuka ulang aplikasi.
fn default_roots() -> Arc<RootCertStore> {
    static CACHE: Mutex<Option<(Instant, Arc<RootCertStore>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, store)) = cache
        .as_ref()
        .filter(|(read_at, _)| read_at.elapsed() < Duration::from_secs(60))
    {
        return store.clone();
    }
    let mut store = RootCertStore::empty();
    store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // Penyimpanan OS opsional: di sebagian platform (mis. Android) bisa kosong/tidak terbaca.
    for cert in rustls_native_certs::load_native_certs().certs {
        let _ = store.add(cert);
    }
    let store = Arc::new(store);
    *cache = Some((Instant::now(), store.clone()));
    store
}

/// Akar tepercaya bawaan + CA kustom.
pub fn root_store(ca_pem: Option<&str>) -> Result<Arc<RootCertStore>, String> {
    let roots = default_roots();
    let Some(pem) = ca_pem else { return Ok(roots) };
    let mut store = RootCertStore::clone(&roots);
    for cert in parse_ca(pem)? {
        store
            .add(cert)
            .map_err(|e| format!("CA (PEM) ditolak: {e}"))?;
    }
    Ok(Arc::new(store))
}

/// `ClientConfig` untuk satu koneksi.
pub fn client_config(verify: bool, ca_pem: Option<&str>) -> Result<ClientConfig, String> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let cfg = if verify {
        builder
            .with_root_certificates(root_store(ca_pem)?)
            .with_no_client_auth()
    } else {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertVerify(provider)))
            .with_no_client_auth()
    };
    Ok(cfg)
}

/// Menerima sertifikat apa pun (hanya bila pengguna mematikan "Validasi sertifikat"),
/// tetapi tetap memverifikasi tanda tangan handshake dengan algoritma provider.
#[derive(Debug)]
struct NoCertVerify(Arc<CryptoProvider>);

impl ServerCertVerifier for NoCertVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ca_kosong_atau_rusak_ditolak() {
        assert!(parse_ca("").is_err());
        assert!(parse_ca("bukan pem").is_err());
        assert!(parse_ca("-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----\n").is_err());
    }

    /// Server TLS lokal dengan CA buatan sendiri → (port, PEM CA).
    async fn server_lokal(nama: &str) -> (u16, String) {
        use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
        let ca_key = KeyPair::generate().unwrap();
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let srv_key = KeyPair::generate().unwrap();
        let srv = CertificateParams::new(vec![nama.to_string()])
            .unwrap()
            .signed_by(&srv_key, &ca, &ca_key)
            .unwrap();

        let cfg = rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![srv.der().clone()],
                rustls::pki_types::PrivateKeyDer::try_from(srv_key.serialize_der()).unwrap(),
            )
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let a = acceptor.clone();
                tokio::spawn(async move {
                    use tokio::io::AsyncWriteExt;
                    if let Ok(mut s) = a.accept(tcp).await {
                        let _ = s.write_all(b"ok").await;
                        let _ = s.shutdown().await;
                    }
                });
            }
        });
        (port, ca.pem())
    }

    async fn sambung(port: u16, nama: &str, cfg: ClientConfig) -> Result<(), String> {
        use tokio::io::AsyncReadExt;
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| e.to_string())?;
        let sn = ServerName::try_from(nama.to_string()).map_err(|e| e.to_string())?;
        let mut s = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(sn, tcp)
            .await
            .map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.map_err(|e| e.to_string())?;
        if buf == b"ok" {
            Ok(())
        } else {
            Err("isi salah".into())
        }
    }

    #[tokio::test]
    async fn validasi_sertifikat_end_to_end() {
        let (port, ca) = server_lokal("db.internal").await;
        // CA tidak dikenal → ditolak
        let e = sambung(port, "db.internal", client_config(true, None).unwrap()).await;
        assert!(e.is_err(), "sertifikat dari CA tak dikenal harus ditolak");
        // CA kustom → diterima
        sambung(port, "db.internal", client_config(true, Some(&ca)).unwrap())
            .await
            .expect("CA kustom");
        // CA kustom tapi nama host salah → ditolak
        let e = sambung(
            port,
            "lain.internal",
            client_config(true, Some(&ca)).unwrap(),
        )
        .await;
        assert!(e.is_err(), "nama host tidak cocok harus ditolak");
        // Validasi dimatikan eksplisit → diterima (tetap terenkripsi)
        sambung(port, "lain.internal", client_config(false, None).unwrap())
            .await
            .expect("tanpa validasi");
    }

    #[test]
    fn config_terbentuk_dengan_dan_tanpa_validasi() {
        assert!(client_config(true, None).is_ok());
        assert!(client_config(false, None).is_ok());
        assert!(
            root_store(None).unwrap().len() > 100,
            "bundel Mozilla harus termuat"
        );
    }
}
