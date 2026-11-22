//! Alat jaringan bawaan (docs/RANCANGAN-ANDROID.md §5.3, K9): pengganti perintah lokal yang paling sering
//! dibutuhkan di lapangan, tanpa shell lokal. Semua tercatat di audit log.
//!
//! - `net_tcp_probe`: "ping" TCP (ICMP butuh hak root di Android) — sambung ke host:port dan ukur waktunya.
//! - `net_dns_lookup`: resolusi nama memakai resolver sistem.
//! - `net_tls_inspect`: sertifikat TLS server (subjek, penerbit, masa berlaku, SAN, SHA-256) + apakah tepercaya.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use x509_cert::der::Decode;

use crate::CoreError;

#[derive(Debug, Clone, uniffi::Record)]
pub struct TcpProbe {
    pub ok: bool,
    pub millis: u32,
    /// Alamat IP yang dihubungi.
    pub address: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TlsCertInfo {
    pub subject: String,
    pub issuer: String,
    /// Epoch detik.
    pub not_before: i64,
    pub not_after: i64,
    pub sans: Vec<String>,
    /// `SHA256:` hex sertifikat (DER).
    pub sha256: String,
    /// Rantai & nama host valid terhadap akar tepercaya (Mozilla + OS + CA kustom).
    pub trusted: bool,
    pub trust_error: Option<String>,
    /// mis. `TLSv1_3`
    pub protocol: String,
    /// Jumlah sertifikat yang dikirim server (termasuk intermediate).
    pub chain_len: u32,
}

/// "Ping" TCP: waktu sambung ke host:port (maks. `timeout_ms`).
#[uniffi::export(async_runtime = "tokio")]
pub async fn net_tcp_probe(host: String, port: u16, timeout_ms: u32) -> Result<TcpProbe, CoreError> {
    crate::validate::check_hostname("host", &host)?;
    let start = Instant::now();
    let limit = Duration::from_millis(timeout_ms.clamp(100, 30_000) as u64);
    let res = tokio::time::timeout(limit, tokio::net::TcpStream::connect((host.as_str(), port))).await;
    let millis = start.elapsed().as_millis() as u32;
    let probe = match res {
        Ok(Ok(s)) => TcpProbe { ok: true, millis, address: s.peer_addr().map(|a| a.to_string()).unwrap_or_default(), error: None },
        Ok(Err(e)) => TcpProbe { ok: false, millis, address: String::new(), error: Some(e.to_string()) },
        Err(_) => TcpProbe { ok: false, millis, address: String::new(), error: Some(format!("tidak menjawab dalam {} ms", limit.as_millis())) },
    };
    crate::audit::record("tools.tcp", &format!("{host}:{port}"), &format!("{} ms", probe.millis), probe.ok);
    Ok(probe)
}

/// Alamat IP untuk sebuah nama host (resolver sistem).
#[uniffi::export(async_runtime = "tokio")]
pub async fn net_dns_lookup(host: String) -> Result<Vec<String>, CoreError> {
    crate::validate::check_hostname("host", &host)?;
    let addrs = tokio::net::lookup_host((host.as_str(), 0))
        .await
        .map_err(|e| CoreError::Invalid { msg: format!("DNS: {e}") })?;
    let mut ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();
    ips.sort();
    ips.dedup();
    crate::audit::record("tools.dns", &host, &ips.join(", "), true);
    Ok(ips)
}

/// Periksa sertifikat TLS server. Sertifikat tetap ditampilkan walau tidak tepercaya (untuk investigasi),
/// dengan `trusted = false` dan alasannya.
#[uniffi::export(async_runtime = "tokio")]
pub async fn net_tls_inspect(host: String, port: u16, ca_pem: Option<String>) -> Result<TlsCertInfo, CoreError> {
    crate::validate::check_hostname("host", &host)?;
    let ca = ca_pem.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let err = |e: String| CoreError::Invalid { msg: format!("TLS: {e}") };

    let verified = handshake(&host, port, crate::tls::client_config(true, ca).map_err(err)?).await;
    let (certs, protocol, trusted, trust_error) = match verified {
        Ok((c, p)) => (c, p, true, None),
        Err(e) => {
            let (c, p) = handshake(&host, port, crate::tls::client_config(false, None).map_err(err)?).await.map_err(err)?;
            (c, p, false, Some(e))
        }
    };
    let leaf = certs.first().ok_or_else(|| err("server tidak mengirim sertifikat".into()))?;
    let mut info = parse_cert(leaf).map_err(err)?;
    info.trusted = trusted;
    info.trust_error = trust_error;
    info.protocol = protocol;
    info.chain_len = certs.len() as u32;
    crate::audit::record("tools.tls", &format!("{host}:{port}"), &format!("{} · {}", info.subject, info.sha256), trusted);
    Ok(info)
}

async fn handshake(host: &str, port: u16, cfg: rustls::ClientConfig) -> Result<(Vec<Vec<u8>>, String), String> {
    let name = ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let tcp = tokio::time::timeout(Duration::from_secs(15), tokio::net::TcpStream::connect((host, port)))
        .await
        .map_err(|_| "waktu koneksi habis".to_string())?
        .map_err(|e| e.to_string())?;
    let tls = tokio::time::timeout(Duration::from_secs(15), tokio_rustls::TlsConnector::from(Arc::new(cfg)).connect(name, tcp))
        .await
        .map_err(|_| "waktu handshake habis".to_string())?
        .map_err(|e| e.to_string())?;
    let conn = tls.get_ref().1;
    let certs = conn.peer_certificates().unwrap_or_default().iter().map(|c| c.to_vec()).collect();
    let proto = conn.protocol_version().map(|v| format!("{v:?}")).unwrap_or_default();
    Ok((certs, proto))
}

fn parse_cert(der: &[u8]) -> Result<TlsCertInfo, String> {
    use sha2::{Digest, Sha256};
    let cert = x509_cert::Certificate::from_der(der).map_err(|e| format!("sertifikat tidak bisa diurai: {e}"))?;
    let tbs = &cert.tbs_certificate;
    let mut sans = Vec::new();
    for ext in tbs.extensions.iter().flatten() {
        if ext.extn_id == x509_cert::der::oid::db::rfc5280::ID_CE_SUBJECT_ALT_NAME {
            if let Ok(san) = x509_cert::ext::pkix::SubjectAltName::from_der(ext.extn_value.as_bytes()) {
                for n in san.0 {
                    match n {
                        x509_cert::ext::pkix::name::GeneralName::DnsName(d) => sans.push(d.to_string()),
                        x509_cert::ext::pkix::name::GeneralName::IpAddress(ip) => {
                            let b = ip.as_bytes();
                            if let Ok(a) = <[u8; 4]>::try_from(b) {
                                sans.push(std::net::IpAddr::from(a).to_string());
                            } else if let Ok(a) = <[u8; 16]>::try_from(b) {
                                sans.push(std::net::IpAddr::from(a).to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(TlsCertInfo {
        subject: tbs.subject.to_string(),
        issuer: tbs.issuer.to_string(),
        not_before: tbs.validity.not_before.to_unix_duration().as_secs() as i64,
        not_after: tbs.validity.not_after.to_unix_duration().as_secs() as i64,
        sans,
        sha256: format!("SHA256:{}", crate::crypto::hex(&Sha256::digest(der))),
        trusted: false,
        trust_error: None,
        protocol: String::new(),
        chain_len: 0,
    })
}
