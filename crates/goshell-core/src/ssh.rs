//! Koneksi SSH native (russh) — dipakai SFTP, tunnel database, dan panel info server.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::agent::client::AgentClient;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};

use crate::CoreError;
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPrompt {
    pub prompt: String,
    pub echo: bool,
}
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequest {
    pub host: String,
    pub username: String,
    pub name: String,
    pub instructions: String,
    pub prompts: Vec<AuthPrompt>,
}
pub trait InteractiveAuth: Send + Sync + std::fmt::Debug {
    fn request<'a>(
        &'a self,
        request: AuthRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<String>, CoreError>> + Send + 'a>,
    >;
}

/// Data yang dibutuhkan untuk membuka sesi SSH ke satu host.
#[derive(Clone)]
pub struct SshTarget {
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    /// Private key format OpenSSH (isi file), jika login dengan key.
    pub private_key: Option<String>,
    pub passphrase: Option<String>,
    /// Coba SSH agent sistem (SSH_AUTH_SOCK).
    pub use_agent: bool,
    pub interactive: Option<Arc<dyn InteractiveAuth>>,
    pub forwarding: Option<Arc<crate::ForwardingOptions>>,
    /// Sambung lewat proxy SOCKS5 / HTTP.
    pub proxy: Option<crate::model::HostProxy>,
    /// Sambung lewat jump host (seperti ProxyJump): koneksi ke tujuan dibuka sebagai kanal
    /// direct-tcpip dari jump host. Host key jump host dan tujuan sama-sama diverifikasi.
    pub jump: Option<JumpTarget>,
}

/// Jump host untuk [`SshTarget`] (satu lompatan). Bisa lewat proxy sendiri.
#[derive(Clone)]
pub struct JumpTarget {
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub private_key: Option<String>,
    pub passphrase: Option<String>,
    pub use_agent: bool,
    pub interactive: Option<Arc<dyn InteractiveAuth>>,
    pub forwarding: Option<Arc<crate::ForwardingOptions>>,
    pub proxy: Option<crate::model::HostProxy>,
}

impl JumpTarget {
    fn to_target(&self) -> SshTarget {
        SshTarget {
            hostname: self.hostname.clone(),
            port: self.port,
            username: self.username.clone(),
            password: self.password.clone(),
            private_key: self.private_key.clone(),
            passphrase: self.passphrase.clone(),
            use_agent: self.use_agent,
            interactive: self.interactive.clone(),
            forwarding: None,
            proxy: self.proxy.clone(),
            jump: None,
        }
    }
}

/// Handler russh: memverifikasi kunci server terhadap known_hosts.
///
/// Host yang belum dikenal **tidak** diterima otomatis: koneksi dibatalkan dengan
/// `CoreError::UnknownHostKey` agar app bisa menampilkan fingerprint dan meminta konfirmasi
/// (lalu `known_hosts_trust`). Kunci yang berubah ditolak dengan `HostKeyChanged`.
pub struct Client {
    host: String,
    port: u16,
    /// Alasan penolakan kunci server, diisi oleh `check_server_key`.
    pub(crate) verdict: Arc<std::sync::Mutex<Option<CoreError>>>,
    /// Koneksi jump host yang membawa sesi ini; disimpan agar tetap hidup selama sesi tujuan.
    _jump: Option<Arc<Handle<Client>>>,
    pub forwarding: Option<Arc<crate::ForwardingOptions>>,
    pub remote_route: Arc<
        std::sync::Mutex<
            Option<(
                String,
                u16,
                String,
                u16,
                tokio_util::sync::CancellationToken,
            )>,
        >,
    >,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        address: &str,
        port: u32,
        _origin: &str,
        _origin_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let route = self.remote_route.lock().unwrap().clone();
        if let Some((bind, bind_port, host, dest_port, cancel)) = route {
            if address == bind && port == u32::from(bind_port) && !cancel.is_cancelled() {
                reply.accept().await;
                tokio::spawn(async move {
                    tokio::select! {
                        _ = cancel.cancelled() => {},
                        _ = async {
                            if let Ok(Ok(mut tcp)) = tokio::time::timeout(Duration::from_secs(15), tokio::net::TcpStream::connect((host.as_str(), dest_port))).await {
                                let mut stream = channel.into_stream();
                                let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
                            }
                        } => {}
                    }
                });
            }
        }
        Ok(())
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if let Some(f) = self
            .forwarding
            .clone()
            .filter(|f| f.agent && !f.cancel.is_cancelled())
        {
            if let Ok(slot) = f.slots.clone().try_acquire_owned() {
                reply.accept().await;
                tokio::spawn(async move {
                    let _slot = slot;
                    tokio::select! {_=f.cancel.cancelled()=>{},_=async{if let Ok(Ok(agent))=tokio::time::timeout(Duration::from_secs(3),crate::forwarding_client::open_agent()).await{let _=crate::forwarding_client::agent_proxy(channel.into_stream(),agent).await;}}=>{}}
                });
            }
        }
        Ok(())
    }
    async fn server_channel_open_x11(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _address: &str,
        _port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if let Some(f) = self
            .forwarding
            .clone()
            .filter(|f| f.x11.is_some() && !f.cancel.is_cancelled())
        {
            if let Ok(slot) = f.slots.clone().try_acquire_owned() {
                reply.accept().await;
                tokio::spawn(async move {
                    let _slot = slot;
                    tokio::select! {_=f.cancel.cancelled()=>{},_=crate::forwarding_client::x11_proxy(channel.into_stream(),f.x11.as_ref().unwrap(),&f.fake_cookie)=>{}}
                });
            }
        }
        Ok(())
    }
    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key: PublicKey = match server_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            // Sertifikat host: kunci di dalam sertifikat di-pin seperti kunci biasa (TOFU).
            // Tanda tangan CA saja tidak dianggap cukup (entri @cert-authority belum didukung).
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::from(cert.public_key().clone()),
        };
        let reject = match check_host_key(&self.host, self.port, &key) {
            Ok(()) => return Ok(true),
            Err(e) => e,
        };
        let kind = match &reject {
            CoreError::UnknownHostKey { .. } => "hostkey.unknown",
            CoreError::HostKeyChanged { .. } => "hostkey.changed",
            CoreError::HostKeyConflict { .. } => "hostkey.conflict",
            _ => "hostkey.error",
        };
        crate::audit::record(
            kind,
            &format!("{}:{}", self.host, self.port),
            &reject.to_string(),
            false,
        );
        *self.verdict.lock().unwrap() = Some(reject);
        Ok(false)
    }
}

/// Lokasi known_hosts yang dipakai bersama OpenSSH. `GOSHELL_KNOWN_HOSTS` menimpa (untuk tes).
pub(crate) fn known_hosts_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GOSHELL_KNOWN_HOSTS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    // Windows tidak punya $HOME: pakai %USERPROFILE% (sama dengan OpenSSH Windows)
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| PathBuf::from(h).join(".ssh").join("known_hosts"))
}

/// (algoritma, fingerprint SHA256, baris kunci `<algoritma> <base64>`)
fn key_info(key: &PublicKey) -> (String, String, String) {
    let algorithm = key.algorithm().as_str().to_string();
    let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
    let line = key.to_openssh().unwrap_or_default();
    let line = line.split(' ').take(2).collect::<Vec<_>>().join(" ");
    (algorithm, fingerprint, line)
}

/// Cocokkan kunci server dengan known_hosts.
/// `Ok(())` = dikenal; `UnknownHostKey` / `HostKeyChanged` / `Ssh` (file tidak terbaca) = tolak.
fn check_host_key(host: &str, port: u16, key: &PublicKey) -> Result<(), CoreError> {
    let (algorithm, fingerprint, key_line) = key_info(key);
    let unknown = || CoreError::UnknownHostKey {
        host: host.to_string(),
        port,
        algorithm: algorithm.clone(),
        fingerprint: fingerprint.clone(),
        pubkey: key_line.clone(),
    };
    // 1. known_hosts di vault (tersinkron) — bila aktif, keputusannya yang dipakai
    if let Some(v) = crate::vault::known_hosts_vault() {
        use crate::vault::KhVerdict;
        match v.known_host_check(host, port, &key_line) {
            KhVerdict::Trusted => return Ok(()),
            KhVerdict::Changed => {
                return Err(CoreError::HostKeyChanged {
                    host: host.to_string(),
                    port,
                    fingerprint,
                });
            }
            KhVerdict::Conflict(fps) => {
                return Err(CoreError::HostKeyConflict {
                    host: host.to_string(),
                    port,
                    fingerprints: fps.join(", "),
                });
            }
            KhVerdict::None => return Err(unknown()), // workspace ini tidak membaca trust aplikasi lain
        }
    }
    // 2. File known_hosts OpenSSH
    let Some(path) = known_hosts_path() else {
        return Err(unknown());
    };
    // File yang belum ada = belum ada host dikenal. Error lain (izin, format rusak) = tolak,
    // bukan diterima diam-diam.
    match russh::keys::check_known_hosts_path(host, port, key, &path) {
        Ok(true) => Ok(()),
        Ok(false) => Err(unknown()),
        Err(russh::keys::Error::KeyChanged { .. }) => Err(CoreError::HostKeyChanged {
            host: host.to_string(),
            port,
            fingerprint,
        }),
        // Vault aktif: file OpenSSH hanya pelengkap (mis. tidak ada/tak terbaca di Android) → anggap belum dikenal,
        // pengguna tetap harus memverifikasi fingerprint. Tanpa vault: tolak, bukan diterima diam-diam.
        Err(_) if crate::vault::known_hosts_vault().is_some() => Err(unknown()),
        Err(e) => Err(CoreError::Ssh {
            msg: format!("known_hosts ({}) tidak bisa dibaca: {e}", path.display()),
        }),
    }
}

fn parse_key_line(key_line: &str) -> Result<PublicKey, CoreError> {
    let b64 = key_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| CoreError::Invalid {
            msg: "format kunci tidak valid".into(),
        })?;
    russh::keys::parse_public_key_base64(b64).map_err(|e| CoreError::Invalid { msg: e.to_string() })
}

/// Percayai kunci server (setelah pengguna memverifikasi fingerprint): tambahkan ke known_hosts.
/// `key_line` = nilai `pubkey` dari `CoreError::UnknownHostKey` (`<algoritma> <base64>`).

pub fn known_hosts_trust(host: String, port: u16, key_line: String) -> Result<(), CoreError> {
    crate::validate::check_hostname("hostname", &host)?;
    let key = parse_key_line(&key_line)?;
    // Jangan menambah kunci yang bertentangan: entri lama harus dihapus sadar oleh pengguna
    match check_host_key(&host, port, &key) {
        Ok(()) => return Ok(()),
        Err(CoreError::UnknownHostKey { .. }) => {}
        Err(e) => return Err(e),
    }
    let (algorithm, fp, line) = key_info(&key);
    if let Some(v) = crate::vault::known_hosts_vault() {
        // Disimpan di vault (tersinkron); file OpenSSH tidak disentuh
        v.known_host_add(&host, port, &line, &algorithm, &fp)?;
    } else {
        let path = known_hosts_path().ok_or_else(|| CoreError::Io {
            msg: "folder home tidak ditemukan".into(),
        })?;
        russh::keys::known_hosts::learn_known_hosts_path(&host, port, &key, &path)
            .map_err(|e| CoreError::Io { msg: e.to_string() })?;
    }
    crate::audit::record("hostkey.trusted", &format!("{host}:{port}"), &fp, true);
    Ok(())
}

/// Fingerprint SHA256 dari baris kunci OpenSSH (untuk halaman Known Hosts & dialog).

pub fn key_fingerprint(key_line: String) -> Result<String, CoreError> {
    Ok(parse_key_line(&key_line)?
        .fingerprint(HashAlg::Sha256)
        .to_string())
}

fn ssh_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: e.to_string() }
}

/// Buka koneksi SSH dan autentikasi: key → agent → password → keyboard-interactive.
/// Coba semua identitas di SSH agent. `true` jika salah satu diterima server.
async fn agent_auth<S>(
    h: &mut Handle<Client>,
    user: &str,
    mut agent: AgentClient<S>,
) -> Result<Option<bool>, CoreError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let Ok(ids) = agent.request_identities().await else {
        return Ok(None);
    };
    let hash = h
        .best_supported_rsa_hash()
        .await
        .map_err(ssh_err)?
        .flatten();
    for id in ids {
        let pk = id.public_key().into_owned();
        if let Ok(res) = h
            .authenticate_publickey_with(user, pk, hash, &mut agent)
            .await
        {
            if res.success() {
                return Ok(Some(true));
            }
            if matches!(
                res,
                russh::client::AuthResult::Failure {
                    partial_success: true,
                    ..
                }
            ) {
                return Ok(Some(false));
            }
        }
    }
    Ok(None)
}

pub async fn connect(t: &SshTarget) -> Result<Handle<Client>, CoreError> {
    let res = connect_inner(t, None).await;
    let target = format!("{}@{}:{}", t.username, t.hostname, t.port);
    match &res {
        Ok(_) => crate::audit::record("ssh.connect", &target, "", true),
        // Penolakan host key sudah dicatat oleh handler
        Err(
            CoreError::UnknownHostKey { .. }
            | CoreError::HostKeyChanged { .. }
            | CoreError::HostKeyConflict { .. },
        ) => {}
        Err(e) => crate::audit::record("ssh.connect", &target, &e.to_string(), false),
    }
    res
}

pub async fn connect_remote(
    t: &SshTarget,
    route: (
        String,
        u16,
        String,
        u16,
        tokio_util::sync::CancellationToken,
    ),
) -> Result<Handle<Client>, CoreError> {
    connect_inner(t, Some(route)).await
}

async fn connect_inner(
    t: &SshTarget,
    route: Option<(
        String,
        u16,
        String,
        u16,
        tokio_util::sync::CancellationToken,
    )>,
) -> Result<Handle<Client>, CoreError> {
    let config = Arc::new(client::Config {
        inactivity_timeout: None,
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 4,
        ..Default::default()
    });
    crate::validate::check_hostname("hostname", &t.hostname)?;
    let verdict = Arc::new(std::sync::Mutex::new(None));
    let mut handler = Client {
        host: t.hostname.clone(),
        port: t.port,
        verdict: verdict.clone(),
        _jump: None,
        forwarding: t.forwarding.clone(),
        remote_route: Arc::new(std::sync::Mutex::new(route)),
    };

    let connecting = async {
        if let Some(j) = &t.jump {
            // Lompatan 1: jump host (host key & login diverifikasi seperti koneksi biasa)
            let jh = Box::pin(connect(&j.to_target())).await.map_err(Err)?;
            // Lompatan 2: kanal direct-tcpip dari jump host ke tujuan, lalu SSH di atasnya
            let ch = jh
                .channel_open_direct_tcpip(t.hostname.clone(), t.port as u32, "127.0.0.1", 0)
                .await
                .map_err(|e| {
                    Err(ssh_err(format!(
                        "jump host {} tidak bisa membuka koneksi ke {}:{} ({e})",
                        j.hostname, t.hostname, t.port
                    )))
                })?;
            handler._jump = Some(Arc::new(jh));
            return client::connect_stream(config, ch.into_stream(), handler)
                .await
                .map_err(Ok);
        }
        match &t.proxy {
            Some(p) => {
                let stream = crate::proxy::open(p, &t.hostname, t.port)
                    .await
                    .map_err(Err)?;
                client::connect_stream(config, stream, handler)
                    .await
                    .map_err(Ok)
            }
            None => client::connect(config, (t.hostname.as_str(), t.port), handler)
                .await
                .map_err(Ok),
        }
    };
    let limit = Duration::from_secs(if t.jump.is_some() { 240 } else { 30 });
    let h = match tokio::time::timeout(limit, connecting).await {
        Err(_) => {
            return Err(CoreError::Ssh {
                msg: format!("waktu koneksi habis ({} detik)", limit.as_secs()),
            });
        }
        // Gagal di proxy: teruskan pesan proxy apa adanya
        Ok(Err(Err(e))) => return Err(e),
        Ok(Err(Ok(e))) => {
            if let Some(reject) = verdict.lock().unwrap().take() {
                return Err(reject);
            }
            return Err(ssh_err(e));
        }
        Ok(Ok(h)) => h,
    };

    tokio::time::timeout(Duration::from_secs(180), authenticate(h, t))
        .await
        .map_err(|_| ssh_err("Waktu autentikasi SSH habis (180 detik)"))?
}

async fn authenticate(mut h: Handle<Client>, t: &SshTarget) -> Result<Handle<Client>, CoreError> {
    let user = t.username.clone();

    let mut primary_partial = false;
    // 1. Private key dari Keychain GoShell
    if let Some(pem) = t.private_key.as_deref().filter(|p| !p.trim().is_empty()) {
        let key =
            russh::keys::decode_secret_key(pem, t.passphrase.as_deref().filter(|p| !p.is_empty()))
                .map_err(|e| CoreError::InvalidKey { msg: e.to_string() })?;
        let hash = h
            .best_supported_rsa_hash()
            .await
            .map_err(ssh_err)?
            .flatten();
        let res = h
            .authenticate_publickey(&user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
            .map_err(ssh_err)?;
        if res.success() {
            return Ok(h);
        }
        primary_partial = matches!(
            res,
            russh::client::AuthResult::Failure {
                partial_success: true,
                ..
            }
        );
    }

    // 2. SSH agent sistem
    if t.use_agent && !primary_partial {
        // macOS/Linux: $SSH_AUTH_SOCK
        #[cfg(unix)]
        if let Ok(agent) = AgentClient::connect_env().await {
            if let Some(done) = agent_auth(&mut h, &user, agent).await? {
                if done {
                    return Ok(h);
                }
                primary_partial = true;
            }
        }
        // Windows: agent OpenSSH (named pipe), lalu Pageant (PuTTY)
        #[cfg(windows)]
        {
            if let Ok(agent) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await
            {
                if let Some(done) = agent_auth(&mut h, &user, agent).await? {
                    if done {
                        return Ok(h);
                    }
                    primary_partial = true;
                }
            }
            if !primary_partial {
                if let Ok(agent) = AgentClient::connect_pageant().await {
                    if let Some(done) = agent_auth(&mut h, &user, agent).await? {
                        if done {
                            return Ok(h);
                        }
                        primary_partial = true;
                    }
                }
            }
        }
    }

    // Password is only sent as a password, never as an OTP answer.
    if !primary_partial {
        if let Some(pw) = t.password.as_deref().filter(|p| !p.is_empty()) {
            if h.authenticate_password(&user, pw)
                .await
                .map_err(ssh_err)?
                .success()
            {
                return Ok(h);
            }
        }
    }
    use russh::client::KeyboardInteractiveAuthResponse as K;
    let mut response = h
        .authenticate_keyboard_interactive_start(&user, None::<String>)
        .await
        .map_err(ssh_err)?;
    for _ in 0..8 {
        match response {
            K::Success => return Ok(h),
            K::Failure { .. } => break,
            K::InfoRequest {
                prompts,
                name,
                instructions,
            } => {
                if prompts.len() > 32 {
                    return Err(ssh_err("Terlalu banyak pertanyaan autentikasi"));
                }
                let mut answers = vec![String::new(); prompts.len()];
                let mut indices = Vec::new();
                let mut unanswered = Vec::new();
                for (i, p) in prompts.iter().enumerate() {
                    if p.prompt.len() > 4096 {
                        return Err(ssh_err("Pertanyaan autentikasi terlalu panjang"));
                    }
                    if !p.echo
                        && looks_like_password_prompt(&p.prompt)
                        && t.password.as_ref().is_some_and(|s| !s.is_empty())
                    {
                        answers[i] = t.password.clone().unwrap();
                    } else {
                        indices.push(i);
                        unanswered.push(AuthPrompt {
                            prompt: p.prompt.clone(),
                            echo: p.echo,
                        });
                    }
                }
                if !unanswered.is_empty() {
                    let Some(broker) = &t.interactive else {
                        return Err(CoreError::InteractiveAuth {
                            prompt: unanswered[0].prompt.clone(),
                        });
                    };
                    let question = broker.request(AuthRequest {
                        host: format!("{}:{}", t.hostname, t.port),
                        username: user.clone(),
                        name,
                        instructions,
                        prompts: unanswered,
                    });
                    // Pertanyaan ikut ditutup begitu server memutus koneksinya (mis. batas waktu login)
                    let ended = async {
                        while !h.is_closed() {
                            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        }
                    };
                    let supplied = tokio::select! {
                        r = question => r?,
                        _ = ended => return Err(ssh_err("Server memutus koneksi sebelum dijawab")),
                    };
                    if supplied.len() != indices.len() || supplied.iter().any(|s| s.len() > 8192) {
                        return Err(ssh_err("Jawaban autentikasi tidak valid"));
                    }
                    for (i, answer) in indices.into_iter().zip(supplied) {
                        answers[i] = answer;
                    }
                }
                response = h
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                    .map_err(ssh_err)?;
            }
        }
    }

    Err(CoreError::AuthFailed)
}

fn looks_like_password_prompt(p: &str) -> bool {
    let p = p.to_lowercase();
    ["password", "passphrase", "kata sandi"]
        .iter()
        .any(|w| p.contains(w))
        && !["otp", "token", "code", "kode", "verification", "one-time"]
            .iter()
            .any(|w| p.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_prompt_detection() {
        assert!(looks_like_password_prompt("Password: "));
        assert!(looks_like_password_prompt("root@srv's password:"));
        assert!(!looks_like_password_prompt("Verification code: "));
        assert!(!looks_like_password_prompt("One-time password (OTP): "));
        assert!(!looks_like_password_prompt("Enter PIN"));
    }

    #[test]
    fn known_hosts_unknown_trust_changed() {
        let dir = std::env::temp_dir().join(format!("goshell-kh-{}", uuid::Uuid::new_v4()));
        // SAFETY: satu-satunya tes yang memakai variabel ini
        unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", dir.join("known_hosts")) };
        let pk = |seed: u8| {
            let kp = ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]);
            let line = ssh_key::PublicKey::from(kp.public).to_openssh().unwrap();
            parse_key_line(&line).unwrap()
        };
        let (p1, p2) = (pk(1), pk(2));

        let line = match check_host_key("srv.test", 2222, &p1) {
            Err(CoreError::UnknownHostKey {
                pubkey: key_line,
                fingerprint,
                ..
            }) => {
                assert!(fingerprint.starts_with("SHA256:"));
                key_line
            }
            other => panic!("harus UnknownHostKey, dapat {other:?}"),
        };
        assert_eq!(key_fingerprint(line.clone()).unwrap(), key_info(&p1).1);
        known_hosts_trust("srv.test".into(), 2222, line).unwrap();
        assert!(check_host_key("srv.test", 2222, &p1).is_ok());
        assert!(matches!(
            check_host_key("srv.test", 2222, &p2),
            Err(CoreError::HostKeyChanged { .. })
        ));
        // Port lain = host lain
        assert!(matches!(
            check_host_key("srv.test", 22, &p1),
            Err(CoreError::UnknownHostKey { .. })
        ));
        // Menambah kunci berbeda untuk host yang sama ditolak
        assert!(known_hosts_trust("srv.test".into(), 2222, key_info(&p2).2).is_err());
        // Nama host berbahaya ditolak
        assert!(known_hosts_trust("-oProxyCommand=x".into(), 22, key_info(&p1).2).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}

pub fn disconnect_reason() -> russh::Disconnect {
    russh::Disconnect::ByApplication
}

impl std::fmt::Debug for SshTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshTarget")
            .field("hostname", &self.hostname)
            .field("port", &self.port)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}
impl std::fmt::Debug for JumpTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JumpTarget")
            .field("hostname", &self.hostname)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}
