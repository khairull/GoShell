//! Opt-in, session-scoped agent and X11 forwarding. Never open server-selected local endpoints.
use crate::CoreError;
use std::{sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
#[derive(Clone)]
pub struct X11Config {
    pub display: u16,
    pub cookie: [u8; 16],
    /// Socket Unix X server yang ditentukan lokal, mis. socket launchd XQuartz dari `$DISPLAY`
    /// (`/private/tmp/com.apple.launchd.…/org.xquartz:0`, menyalakan XQuartz bila belum berjalan). Dicoba sebelum
    /// `/tmp/.X11-unix/X<display>`. Tidak pernah berasal dari server SSH.
    pub socket: Option<std::path::PathBuf>,
}
pub struct ForwardingOptions {
    pub agent: bool,
    pub x11: Option<X11Config>,
    pub fake_cookie: [u8; 16],
    pub cancel: CancellationToken,
    pub slots: Arc<tokio::sync::Semaphore>,
}
impl std::fmt::Debug for ForwardingOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardingOptions")
            .field("agent", &self.agent)
            .field("x11", &self.x11.is_some())
            .finish_non_exhaustive()
    }
}
impl ForwardingOptions {
    pub fn new(agent: bool, x11: Option<X11Config>) -> Result<Arc<Self>, CoreError> {
        if x11.as_ref().is_some_and(|x| x.display > 63) {
            return Err(invalid("Nomor display X11 tidak valid"));
        }
        let mut cookie = [0; 16];
        getrandom::fill(&mut cookie).map_err(|_| invalid("Tidak dapat membuat cookie X11"))?;
        Ok(Arc::new(Self {
            agent,
            x11,
            fake_cookie: cookie,
            cancel: CancellationToken::new(),
            slots: Arc::new(tokio::sync::Semaphore::new(8)),
        }))
    }
    pub fn fake_hex(&self) -> String {
        self.fake_cookie
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}
impl Drop for ForwardingOptions {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.fake_cookie.zeroize();
        if let Some(x) = &mut self.x11 {
            x.cookie.zeroize();
        }
        self.cancel.cancel();
    }
}
fn invalid(s: &str) -> CoreError {
    CoreError::Invalid { msg: s.into() }
}
async fn packet<S: AsyncRead + Unpin>(s: &mut S) -> Result<Vec<u8>, CoreError> {
    let n = s.read_u32().await? as usize;
    if !(1..=256 * 1024).contains(&n) {
        return Err(invalid("Ukuran pesan agent tidak valid"));
    }
    let mut data = vec![0; n];
    s.read_exact(&mut data).await?;
    Ok(data)
}
pub(crate) async fn agent_proxy<
    S: AsyncRead + AsyncWrite + Unpin,
    T: AsyncRead + AsyncWrite + Unpin,
>(
    mut remote: S,
    mut agent: T,
) -> Result<(), CoreError> {
    loop {
        let msg = packet(&mut remote).await?;
        if msg[0] != 11 && msg[0] != 13 {
            remote.write_all(&[0, 0, 0, 1, 5]).await?;
            continue;
        }
        if msg[0] == 11 && msg.len() != 1 {
            return Err(invalid("Pesan identitas agent tidak valid"));
        }
        agent.write_u32(msg.len() as u32).await?;
        agent.write_all(&msg).await?;
        let response = packet(&mut agent).await?;
        remote.write_u32(response.len() as u32).await?;
        remote.write_all(&response).await?;
    }
}
pub async fn open_agent() -> Result<Box<dyn AgentStream>, CoreError> {
    #[cfg(windows)]
    {
        for _ in 0..20 {
            match tokio::net::windows::named_pipe::ClientOptions::new()
                .open(r"\\.\pipe\openssh-ssh-agent")
            {
                Ok(pipe) => return Ok(Box::new(pipe)),
                Err(e) if e.raw_os_error() == Some(231) => {
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(invalid("Agent OpenSSH sedang sibuk"))
    }
    #[cfg(unix)]
    {
        let path = std::env::var_os("SSH_AUTH_SOCK")
            .ok_or_else(|| invalid("SSH_AUTH_SOCK belum tersedia"))?;
        Ok(Box::new(tokio::net::UnixStream::connect(path).await?))
    }
}
pub trait AgentStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AgentStream for T {}
pub(crate) async fn x11_setup<S: AsyncRead + Unpin>(
    source: &mut S,
    expected: &[u8; 16],
    real: &[u8; 16],
) -> Result<Vec<u8>, CoreError> {
    let mut header = [0u8; 12];
    source.read_exact(&mut header).await?;
    let little = match header[0] {
        b'l' => true,
        b'B' => false,
        _ => return Err(invalid("Byte order X11 tidak valid")),
    };
    let word = |i| {
        if little {
            u16::from_le_bytes([header[i], header[i + 1]])
        } else {
            u16::from_be_bytes([header[i], header[i + 1]])
        }
    };
    let name = word(6) as usize;
    let auth = word(8) as usize;
    if word(2) != 11 || name != 18 || auth != 16 {
        return Err(invalid("Setup X11 memerlukan MIT-MAGIC-COOKIE-1"));
    }
    let padded = (name + 3) & !3;
    let mut payload = vec![0; padded + 16];
    source.read_exact(&mut payload).await?;
    if &payload[..name] != b"MIT-MAGIC-COOKIE-1"
        || payload[padded..]
            .iter()
            .zip(expected)
            .fold(0, |v, (a, b)| v | (a ^ b))
            != 0
    {
        return Err(invalid("Cookie X11 tidak cocok"));
    }
    payload[padded..].copy_from_slice(real);
    let mut result = header.to_vec();
    result.extend(payload);
    Ok(result)
}
pub(crate) async fn x11_proxy<S: AsyncRead + AsyncWrite + Unpin>(
    mut source: S,
    config: &X11Config,
    fake: &[u8; 16],
) -> Result<(), CoreError> {
    let setup = tokio::time::timeout(
        Duration::from_secs(10),
        x11_setup(&mut source, fake, &config.cookie),
    )
    .await
    .map_err(|_| invalid("Setup X11 habis waktu"))??;
    let mut dest = connect_x_server(config).await?;
    dest.write_all(&setup).await?;
    tokio::io::copy_bidirectional(&mut source, &mut dest).await?;
    Ok(())
}
/// Socket Unix X server lokal untuk nomor display (Xorg/Xwayland di Linux, XQuartz di macOS).
pub fn x11_unix_socket(display: u16) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("/tmp/.X11-unix/X{display}"))
}
/// Sambung ke X server lokal: socket pilihan (`X11Config::socket`), lalu socket Unix `/tmp/.X11-unix/X<n>` (Xorg,
/// Xwayland, dan XQuartz secara bawaan tidak mendengarkan TCP), lalu TCP `127.0.0.1:6000+n`. Alamat selalu
/// ditentukan lokal, tidak pernah oleh server.
async fn connect_x_server(config: &X11Config) -> Result<Box<dyn AgentStream>, CoreError> {
    let display = config.display;
    let standard = x11_unix_socket(display);
    let unix: Vec<&std::path::Path> = if cfg!(unix) {
        config.socket.iter().map(|p| p.as_path()).chain([standard.as_path()]).collect()
    } else {
        Vec::new()
    };
    connect_x_server_at(&unix, 6000 + display, display).await
}
async fn connect_x_server_at(
    #[cfg_attr(not(unix), allow(unused_variables))] unix: &[&std::path::Path],
    tcp_port: u16,
    display: u16,
) -> Result<Box<dyn AgentStream>, CoreError> {
    let timeout = Duration::from_secs(3);
    #[cfg(unix)]
    for path in unix {
        if let Ok(Ok(s)) = tokio::time::timeout(timeout, tokio::net::UnixStream::connect(path)).await {
            return Ok(Box::new(s));
        }
    }
    let tcp = tokio::time::timeout(
        timeout,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, tcp_port)),
    )
    .await
    .map_err(|_| invalid("X server lokal tidak merespons"))?
    .map_err(|_| {
        invalid(&format!(
            "X server lokal untuk display :{display} tidak ditemukan. Jalankan X server (XQuartz di macOS) lalu coba lagi."
        ))
    })?;
    Ok(Box::new(tcp))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn x11_replaces_only_matching_cookie_and_accepts_both_byte_orders() {
        for little in [true, false] {
            let mut packet = vec![0u8; 12];
            packet[0] = if little { b'l' } else { b'B' };
            for (i, n) in [(2, 11u16), (6, 18), (8, 16)] {
                packet[i..i + 2].copy_from_slice(&if little {
                    n.to_le_bytes()
                } else {
                    n.to_be_bytes()
                });
            }
            packet.extend(b"MIT-MAGIC-COOKIE-1\0\0");
            packet.extend([1; 16]);
            let result = x11_setup(&mut packet.as_slice(), &[1; 16], &[2; 16])
                .await
                .unwrap();
            assert_eq!(&result[result.len() - 16..], &[2; 16]);
            assert!(
                x11_setup(&mut packet.as_slice(), &[9; 16], &[2; 16])
                    .await
                    .is_err()
            );
        }
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn x_server_lewat_socket_unix_lalu_tcp() {
        // Folder uji pendek di /tmp (batas path socket macOS 104 byte); tanpa dependensi tempfile di core
        struct Dir(std::path::PathBuf);
        impl Dir {
            fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let mut nonce = [0u8; 6];
        getrandom::fill(&mut nonce).unwrap();
        let d = Dir(std::path::PathBuf::from(format!(
            "/tmp/goshell-x11-{}-{}",
            std::process::id(),
            nonce.iter().map(|b| format!("{b:02x}")).collect::<String>()
        )));
        std::fs::create_dir(d.path()).unwrap();
        let sock = d.path().join("X7");
        let ux = tokio::net::UnixListener::bind(&sock).unwrap();
        let tcp = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        // Socket Unix ada → dipakai lebih dulu
        let mut c = connect_x_server_at(&[&sock], port, 7).await.unwrap();
        let (mut s, _) = ux.accept().await.unwrap();
        c.write_all(b"u").await.unwrap();
        let mut b = [0; 1];
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"u");
        // Socket Unix tidak ada → TCP
        // Socket pilihan tidak ada → socket berikutnya (mis. launchd XQuartz → /tmp/.X11-unix/X<n>)
        let mut c = connect_x_server_at(&[&d.path().join("org.xquartz:7"), &sock], port, 7).await.unwrap();
        let (mut s, _) = ux.accept().await.unwrap();
        c.write_all(b"v").await.unwrap();
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"v");
        let mut c = connect_x_server_at(&[&d.path().join("X8")], port, 8).await.unwrap();
        let (mut s, _) = tcp.accept().await.unwrap();
        c.write_all(b"t").await.unwrap();
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"t");
        // Keduanya tidak ada → pesan jelas
        drop(tcp);
        let err = connect_x_server_at(&[&d.path().join("X9")], port, 9)
            .await
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("display :9"), "{err}");
    }
    #[tokio::test]
    async fn agent_forwarding_rejects_mutation_messages() {
        let (a, mut server) = tokio::io::duplex(1024);
        let (b, mut local) = tokio::io::duplex(1024);
        let task = tokio::spawn(agent_proxy(a, b));
        server.write_all(&[0, 0, 0, 1, 19]).await.unwrap();
        let mut reply = [0; 5];
        server.read_exact(&mut reply).await.unwrap();
        assert_eq!(reply, [0, 0, 0, 1, 5]);
        server.write_all(&[0, 0, 0, 1, 11]).await.unwrap();
        let mut request = [0; 5];
        local.read_exact(&mut request).await.unwrap();
        assert_eq!(request, [0, 0, 0, 1, 11]);
        local
            .write_all(&[0, 0, 0, 5, 12, 0, 0, 0, 0])
            .await
            .unwrap();
        let mut answer = [0; 9];
        server.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer[4], 12);
        drop(server);
        assert!(task.await.unwrap().is_err());
    }
}
