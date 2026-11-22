//! Port forwarding lewat russh (pengganti `ssh -L/-R/-D` untuk platform tanpa `ssh.exe`) —
//! docs/RANCANGAN-ANDROID.md §4.2.
//!
//! - Local (-L): port lokal → `dest` lewat server (`direct-tcpip`).
//! - Remote (-R): port di server → `dest` di sisi klien (`tcpip-forward` + kanal `forwarded-tcpip`).
//! - Dynamic (-D): proxy SOCKS5 lokal (tanpa autentikasi, hanya CONNECT) → tujuan lewat server.
//!
//! Bind default hanya alamat loopback; alamat lain wajib `allow_non_loopback = true` (app menampilkan peringatan),
//! karena port yang terbuka ke jaringan bisa dipakai perangkat lain untuk masuk lewat server.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::model::ForwardKind;
use crate::ssh::{self, RemoteRoutes, SshTarget};
use crate::CoreError;

fn fwd_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: format!("port forwarding: {e}") }
}

/// Alamat bind yang dianggap aman (hanya perangkat ini).
fn is_loopback(addr: &str) -> bool {
    addr.eq_ignore_ascii_case("localhost") || addr.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[derive(uniffi::Object)]
pub struct Forwarder {
    stop: watch::Sender<bool>,
    bound_port: u16,
    label: String,
    active: Arc<AtomicU32>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for Forwarder {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Forwarder {
    /// Mulai forwarding. `bind_port = 0` = pilih port bebas (lihat [`Forwarder::bound_port`]).
    /// Untuk Remote, `bind_*` adalah alamat/port di **server**, `dest_*` tujuan di sisi perangkat ini.
    /// Untuk Dynamic, `dest_*` diabaikan.
    #[uniffi::constructor]
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        target: SshTarget,
        kind: ForwardKind,
        bind_address: String,
        bind_port: u16,
        dest_host: String,
        dest_port: u16,
        allow_non_loopback: bool,
    ) -> Result<Arc<Self>, CoreError> {
        let bind = if bind_address.trim().is_empty() { "127.0.0.1".to_string() } else { bind_address.trim().to_string() };
        if !allow_non_loopback && !is_loopback(&bind) {
            return Err(CoreError::Invalid {
                msg: format!("bind ke {bind} membuka port untuk jaringan; aktifkan izin eksplisit bila memang disengaja"),
            });
        }
        if kind != ForwardKind::Dynamic {
            crate::validate::check_hostname("tujuan", &dest_host)?;
            if dest_port == 0 {
                return Err(CoreError::Invalid { msg: "port tujuan kosong".into() });
            }
        }
        let routes = RemoteRoutes::default();
        let handle = Arc::new(ssh::connect_with_routes(&target, routes.clone()).await?);
        let (stop, mut stopped) = watch::channel(false);
        let active = Arc::new(AtomicU32::new(0));
        let flag = match kind {
            ForwardKind::Local => "L",
            ForwardKind::Remote => "R",
            ForwardKind::Dynamic => "D",
        };

        let (bound_port, task) = match kind {
            ForwardKind::Remote => {
                let port = handle.tcpip_forward(bind.clone(), bind_port as u32).await.map_err(fwd_err)?;
                // port 0 → server memilih; selain itu server mengembalikan 0 untuk "sesuai permintaan"
                let port = if port == 0 { bind_port as u32 } else { port };
                routes.lock().unwrap().insert(port, (dest_host.clone(), dest_port));
                let h = handle.clone();
                let b = bind.clone();
                let task = tokio::spawn(async move {
                    let _ = stopped.wait_for(|s| *s).await;
                    let _ = h.cancel_tcpip_forward(b, port).await;
                });
                (port as u16, task)
            }
            ForwardKind::Local | ForwardKind::Dynamic => {
                let listener = TcpListener::bind((bind.as_str(), bind_port)).await.map_err(fwd_err)?;
                let port = listener.local_addr().map_err(fwd_err)?.port();
                let h = handle.clone();
                let act = active.clone();
                let (dh, dp) = (dest_host.clone(), dest_port);
                let task = tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = stopped.wait_for(|s| *s) => break,
                            acc = listener.accept() => {
                                let Ok((tcp, peer)) = acc else { continue };
                                let h = h.clone();
                                let act = act.clone();
                                let (dh, dp) = (dh.clone(), dp);
                                tokio::spawn(async move {
                                    act.fetch_add(1, Ordering::SeqCst);
                                    let _ = if kind == ForwardKind::Dynamic {
                                        socks5(h, tcp, peer).await
                                    } else {
                                        pipe(h, tcp, peer, dh, dp).await
                                    };
                                    act.fetch_sub(1, Ordering::SeqCst);
                                });
                            }
                        }
                    }
                });
                (port, task)
            }
        };
        let label = match kind {
            ForwardKind::Dynamic => format!("-D {bind}:{bound_port} via {}@{}", target.username, target.hostname),
            _ => format!("-{flag} {bind}:{bound_port} → {dest_host}:{dest_port} via {}@{}", target.username, target.hostname),
        };
        crate::audit::record("forward.start", &format!("{}@{}:{}", target.username, target.hostname, target.port), &label, true);
        // Koneksi SSH ikut hidup selama tugas berjalan
        let keep = handle.clone();
        let task = tokio::spawn(async move {
            let _ = task.await;
            drop(keep);
        });
        Ok(Arc::new(Self { stop, bound_port, label, active, task: Mutex::new(Some(task)) }))
    }

    /// Hentikan forwarding (koneksi yang sedang berjalan ikut putus saat sesi SSH ditutup).
    pub fn stop(&self) {
        if !*self.stop.borrow() {
            let _ = self.stop.send(true);
            crate::audit::record("forward.stop", "", &self.label, true);
        }
    }

    /// Port yang benar-benar dibuka (berguna bila diminta port 0).
    pub fn bound_port(&self) -> u16 {
        self.bound_port
    }

    pub fn is_running(&self) -> bool {
        !*self.stop.borrow() && self.task.lock().unwrap().as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Jumlah koneksi aktif (Local/Dynamic).
    pub fn active_connections(&self) -> u32 {
        self.active.load(Ordering::SeqCst)
    }

    /// Deskripsi singkat, mis. `-L 127.0.0.1:8080 → db:5432 via root@srv`.
    pub fn label(&self) -> String {
        self.label.clone()
    }
}

async fn pipe(
    h: Arc<russh::client::Handle<ssh::Client>>,
    mut tcp: TcpStream,
    peer: std::net::SocketAddr,
    host: String,
    port: u16,
) -> Result<(), CoreError> {
    let ch = h
        .channel_open_direct_tcpip(host, port as u32, peer.ip().to_string(), peer.port() as u32)
        .await
        .map_err(fwd_err)?;
    let mut stream = ch.into_stream();
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
    Ok(())
}

/// Server SOCKS5 minimal (RFC 1928): tanpa autentikasi, perintah CONNECT, alamat IPv4/IPv6/domain.
async fn socks5(h: Arc<russh::client::Handle<ssh::Client>>, mut tcp: TcpStream, peer: std::net::SocketAddr) -> Result<(), CoreError> {
    let mut hdr = [0u8; 2];
    tcp.read_exact(&mut hdr).await.map_err(fwd_err)?;
    if hdr[0] != 5 {
        return Err(fwd_err("bukan SOCKS5"));
    }
    let mut methods = vec![0u8; hdr[1] as usize];
    tcp.read_exact(&mut methods).await.map_err(fwd_err)?;
    if !methods.contains(&0) {
        let _ = tcp.write_all(&[5, 0xFF]).await;
        return Err(fwd_err("klien SOCKS meminta autentikasi"));
    }
    tcp.write_all(&[5, 0]).await.map_err(fwd_err)?;

    let mut req = [0u8; 4];
    tcp.read_exact(&mut req).await.map_err(fwd_err)?;
    let reply = |code: u8| [5, code, 0, 1, 0, 0, 0, 0, 0, 0];
    if req[1] != 1 {
        let _ = tcp.write_all(&reply(7)).await; // command not supported
        return Err(fwd_err("hanya CONNECT yang didukung"));
    }
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            tcp.read_exact(&mut a).await.map_err(fwd_err)?;
            IpAddr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            tcp.read_exact(&mut a).await.map_err(fwd_err)?;
            IpAddr::from(a).to_string()
        }
        3 => {
            let mut n = [0u8; 1];
            tcp.read_exact(&mut n).await.map_err(fwd_err)?;
            let mut d = vec![0u8; n[0] as usize];
            tcp.read_exact(&mut d).await.map_err(fwd_err)?;
            String::from_utf8(d).map_err(fwd_err)?
        }
        _ => {
            let _ = tcp.write_all(&reply(8)).await;
            return Err(fwd_err("jenis alamat tidak dikenal"));
        }
    };
    let mut p = [0u8; 2];
    tcp.read_exact(&mut p).await.map_err(fwd_err)?;
    let port = u16::from_be_bytes(p);
    if crate::validate::check_hostname("tujuan", &host).is_err() {
        let _ = tcp.write_all(&reply(2)).await;
        return Err(fwd_err("tujuan tidak valid"));
    }
    match h.channel_open_direct_tcpip(host, port as u32, peer.ip().to_string(), peer.port() as u32).await {
        Ok(ch) => {
            tcp.write_all(&reply(0)).await.map_err(fwd_err)?;
            let mut stream = ch.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
            Ok(())
        }
        Err(e) => {
            let _ = tcp.write_all(&reply(5)).await; // connection refused
            Err(fwd_err(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_loopback;

    #[test]
    fn loopback() {
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("::1"));
        assert!(is_loopback("localhost"));
        assert!(!is_loopback("0.0.0.0"));
        assert!(!is_loopback("192.168.1.5"));
    }
}
