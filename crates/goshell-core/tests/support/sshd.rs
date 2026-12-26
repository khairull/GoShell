//! Server SSH/SFTP uji berbasis russh — hanya untuk tes, tidak ikut dikompilasi ke library.
//!
//! - Autentikasi: password, public key, keyboard-interactive. User `otp` selalu diminta
//!   "Verification code" (untuk menguji bahwa klien tidak menjawab OTP dengan password).
//! - Kanal: shell sederhana (echo), SFTP yang dipetakan ke satu folder lokal,
//!   dan direct-tcpip (tunnel/ProxyJump) ke 127.0.0.1.
//! - Mode jahat: folder `/jebakan` berisi entri bernama `..\..\pwned.txt`, `/abs/pwned.txt`, `C:pwned.txt`.
//!
//! SFTP bisa juga dilayani sistem file di memori (`memfs`) atau program `sftp-server` sungguhan.
//!
//! Dipakai oleh `tests/ssh_server.rs`, `tests/sftp_aman.rs`, dan `examples/uji_sshd.rs`.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use russh::keys::{PrivateKey, PublicKey, ssh_key::private::Ed25519Keypair};
use russh::server::{Auth, ChannelOpenHandle, Msg, Response, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use russh_sftp::protocol::{
    Attrs, Data, File as SftpFile, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
    Version,
};
use tokio::net::TcpListener;

use super::memfs;

pub const USER: &str = "uji";
pub const PASSWORD: &str = "UjiPassword123";
pub const OTP_USER: &str = "otp";
pub const MULTI_USER: &str = "key-or-password-plus-otp";

#[derive(Clone, Default)]
pub struct Opts {
    /// Folder lokal yang menjadi "/" di SFTP.
    pub root: PathBuf,
    /// Seed host key Ed25519 (seed berbeda = kunci server berbeda).
    pub host_seed: u8,
    /// Public key klien yang diterima (opsional).
    pub authorized: Option<PublicKey>,
    /// Tambahkan entri berbahaya di folder `/jebakan`.
    pub malicious: bool,
    /// Layani SFTP dari sistem file di memori, bukan dari `root`.
    pub mem: Option<memfs::Bersama>,
    /// Layani SFTP dengan menjalankan program ini (mis. `sftp-server` OpenSSH di WSL).
    pub program: Option<Vec<String>>,
    /// Server tanpa subsistem SFTP.
    pub tanpa_sftp: bool,
}

pub fn host_key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

/// Jalankan server di 127.0.0.1:`port` (0 = port acak). Mengembalikan port yang dipakai.
pub async fn start(opts: Opts, port: u16) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("bind server uji");
    let port = listener.local_addr().unwrap().port();
    let mut methods = MethodSet::empty();
    for m in [
        MethodKind::Password,
        MethodKind::PublicKey,
        MethodKind::KeyboardInteractive,
    ] {
        methods.push(m);
    }
    let config = Arc::new(russh::server::Config {
        keys: vec![host_key(opts.host_seed)],
        methods,
        auth_rejection_time: Duration::from_millis(50),
        auth_rejection_time_initial: Some(Duration::ZERO),
        inactivity_timeout: Some(Duration::from_secs(600)),
        ..Default::default()
    });
    let opts = Arc::new(opts);
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let _ = tcp.set_nodelay(true);
            let handler = Conn {
                opts: opts.clone(),
                channels: HashMap::new(),
                shells: HashMap::new(),
                first_factor: false,
                x11_cookie: None,
            };
            let config = config.clone();
            tokio::spawn(async move {
                if let Ok(session) = russh::server::run_stream(config, tcp, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    port
}

struct Conn {
    x11_cookie: Option<String>,
    first_factor: bool,
    opts: Arc<Opts>,
    channels: HashMap<ChannelId, Channel<Msg>>,
    /// Buffer baris untuk shell echo per kanal.
    shells: HashMap<ChannelId, String>,
}

impl russh::server::Handler for Conn {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        if user == MULTI_USER && password == PASSWORD {
            self.first_factor = true;
            return Ok(Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
                partial_success: true,
            });
        }
        Ok(if user == USER && password == PASSWORD {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey_offered(
        &mut self,
        user: &str,
        offer: russh::server::PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok = (user == USER || user == MULTI_USER)
            && self
                .opts
                .authorized
                .as_ref()
                .is_some_and(|k| k.key_data() == offer.public_key.key_data());
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok = (user == USER || user == MULTI_USER)
            && self
                .opts
                .authorized
                .as_ref()
                .is_some_and(|k| k.key_data() == key.public_key.key_data());
        if ok && user == MULTI_USER {
            self.first_factor = true;
            return Ok(Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
                partial_success: true,
            });
        }
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _sub: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let prompt = if user == OTP_USER || user == MULTI_USER {
            "Verification code: "
        } else {
            "Password: "
        };
        match response {
            None => Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![(prompt.into(), false)].into(),
            }),
            Some(mut r) => {
                let answer = r
                    .next()
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                Ok(
                    if user == USER && answer == PASSWORD
                        || user == OTP_USER && answer == "123456"
                        || user == MULTI_USER && self.first_factor && answer == "123456"
                    {
                        Auth::Accept
                    } else {
                        Auth::reject()
                    },
                )
            }
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _s: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _orig: &str,
        _orig_port: u32,
        reply: ChannelOpenHandle,
        _s: &mut Session,
    ) -> Result<(), Self::Error> {
        // Semua tujuan diarahkan ke 127.0.0.1 (nama host apa pun), cukup untuk tes tunnel & ProxyJump
        let _ = host;
        match tokio::net::TcpStream::connect(("127.0.0.1", port as u16)).await {
            Ok(mut tcp) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
                });
            }
            Err(_) => reply.reject(russh::ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _c: u32,
        _r: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)
    }

    async fn x11_request(
        &mut self,
        channel: ChannelId,
        _single: bool,
        protocol: &str,
        cookie: &str,
        _screen: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if protocol == "MIT-MAGIC-COOKIE-1" && cookie.len() == 32 {
            self.x11_cookie = Some(cookie.into());
            session.channel_success(channel)
        } else {
            session.channel_failure(channel)
        }
    }
    async fn env_request(
        &mut self,
        channel: ChannelId,
        _n: &str,
        _v: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        self.shells.insert(channel, String::new());
        if let Some(cookie) = self.x11_cookie.clone() {
            let handle = session.handle();
            tokio::spawn(async move {
                let Ok(ch) = handle
                    .channel_open_x11("untrusted-origin.invalid", 65535)
                    .await
                else {
                    return;
                };
                let mut stream = ch.into_stream();
                let mut setup = vec![0u8; 12];
                setup[0] = b'l';
                setup[2..4].copy_from_slice(&11u16.to_le_bytes());
                setup[6..8].copy_from_slice(&18u16.to_le_bytes());
                setup[8..10].copy_from_slice(&16u16.to_le_bytes());
                setup.extend(b"MIT-MAGIC-COOKIE-1\0\0");
                for i in 0..16 {
                    setup.push(u8::from_str_radix(&cookie[i * 2..i * 2 + 2], 16).unwrap());
                }
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                if stream.write_all(&setup).await.is_err() {
                    return;
                }
                let mut reply = [0; 3];
                if stream.read_exact(&mut reply).await.is_ok() && reply == *b"OKX" {
                    let _ = handle.data(channel, b"X11_FORWARD_OK".as_slice()).await;
                }
            });
        }
        session.data(channel, b"Selamat datang di server uji GoShell.\r\nKetik apa saja (echo), 'exit' untuk keluar.\r\n$ ".to_vec())?;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        let cmd = String::from_utf8_lossy(data);
        if cmd.starts_with("export LC_ALL=C") && cmd.contains("/proc/") {
            let output = if cmd.contains("/proc/cpuinfo") {
                b"hostname=dummy-core-monitor\nos=Linux fixture\nkernel=Linux fixture\narch=x86_64\ncpu=Dummy CPU\ncores=4\nmem_total=8192\nmem_used=2048\nuptime=3600\ndisk=/|1000000|1000\n".as_slice()
            } else {
                b"cpu=250\nmem_total=8192\nmem_used=2048\nload=0.1\nrx=1000\ntx=2000\n".as_slice()
            };
            session.data(channel, output.to_vec())?;
            session.exit_status_request(channel, 0)?;
            session.eof(channel)?;
            return session.close(channel);
        }
        session.data(
            channel,
            format!(
                "exec tidak didukung server uji: {}\n",
                cmd.chars().take(40).collect::<String>()
            )
            .into_bytes(),
        )?;
        session.exit_status_request(channel, 1)?;
        session.eof(channel)?;
        session.close(channel)
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some(line) = self.shells.get_mut(&channel) else {
            return Ok(());
        };
        let mut out = Vec::new();
        let mut exit = false;
        for &b in data {
            match b {
                b'\r' | b'\n' => {
                    out.extend_from_slice(b"\r\n");
                    if line.trim() == "exit" {
                        exit = true;
                        break;
                    }
                    if let Some(dir) = line.trim().strip_prefix("cd ") {
                        // Seperti shell dengan OSC 7: laporkan folder kerja baru (untuk uji "SFTP ikut terminal")
                        let dir = normalize(dir.trim());
                        out.extend_from_slice(format!("\x1b]7;file://uji{dir}\x07").as_bytes());
                    } else if !line.trim().is_empty() {
                        out.extend_from_slice(
                            format!("anda mengetik: {}\r\n", line.trim()).as_bytes(),
                        );
                    }
                    line.clear();
                    out.extend_from_slice(b"$ ");
                }
                0x7f | 0x08 => {
                    if line.pop().is_some() {
                        out.extend_from_slice(b"\x08 \x08");
                    }
                }
                0x04 => {
                    exit = true;
                    break;
                }
                c => {
                    line.push(c as char);
                    out.push(c);
                }
            }
        }
        if !out.is_empty() {
            session.data(channel, out)?;
        }
        if exit {
            self.shells.remove(&channel);
            session.exit_status_request(channel, 0)?;
            session.eof(channel)?;
            session.close(channel)?;
        }
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match (name, self.channels.remove(&channel)) {
            ("sftp", _) if self.opts.tanpa_sftp => session.channel_failure(channel),
            ("sftp", Some(ch)) if self.opts.program.is_some() => {
                session.channel_success(channel)?;
                let argv = self.opts.program.clone().unwrap();
                let anak = tokio::process::Command::new(&argv[0])
                    .args(&argv[1..])
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()
                    .expect("program sftp-server");
                tokio::spawn(async move {
                    let mut anak = anak; // ikut hidup selama kanalnya, bukan hanya pipanya
                    let mut pipa =
                        tokio::io::join(anak.stdout.take().unwrap(), anak.stdin.take().unwrap());
                    let _ = tokio::io::copy_bidirectional(&mut ch.into_stream(), &mut pipa).await;
                    let _ = anak.kill().await;
                });
                Ok(())
            }
            ("sftp", Some(ch)) if self.opts.mem.is_some() => {
                session.channel_success(channel)?;
                let fs = self.opts.mem.clone().unwrap();
                let (mut sini, sana) = tokio::io::duplex(1 << 20);
                let salin = tokio::spawn(async move {
                    let _ = tokio::io::copy_bidirectional(&mut ch.into_stream(), &mut sini).await;
                });
                russh_sftp::server::run(sana, memfs::MemSftp::baru(fs, salin.abort_handle())).await;
                Ok(())
            }
            ("sftp", Some(ch)) => {
                session.channel_success(channel)?;
                let fs = SftpFs {
                    root: self.opts.root.clone(),
                    malicious: self.opts.malicious,
                    handles: HashMap::new(),
                    next: 0,
                };
                russh_sftp::server::run(ch.into_stream(), fs).await;
                Ok(())
            }
            _ => session.channel_failure(channel),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// SFTP di atas folder lokal

enum H {
    File(File),
    Dir(Option<Vec<SftpFile>>),
}

struct SftpFs {
    root: PathBuf,
    malicious: bool,
    handles: HashMap<String, H>,
    next: u64,
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en-US".into(),
    }
}

fn io_code(e: std::io::Error) -> StatusCode {
    match e.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

/// Normalisasi path SFTP menjadi absolut tanpa `.`/`..`.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = vec![];
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    format!("/{}", parts.join("/"))
}

impl SftpFs {
    fn local(&self, path: &str) -> Result<PathBuf, StatusCode> {
        let norm = normalize(path);
        let rel = Path::new(norm.trim_start_matches('/'));
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(StatusCode::PermissionDenied);
        }
        Ok(self.root.join(rel))
    }

    fn handle(&mut self, h: H) -> String {
        self.next += 1;
        let id = format!("h{}", self.next);
        self.handles.insert(id.clone(), h);
        id
    }
}

impl russh_sftp::server::Handler for SftpFs {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(
        &mut self,
        _v: u32,
        _ext: HashMap<String, String>,
    ) -> Result<Version, Self::Error> {
        Ok(Version::new())
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        Ok(Name {
            id,
            files: vec![SftpFile::dummy(normalize(&path))],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        let md = fs::metadata(self.local(&path)?).map_err(io_code)?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&md),
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        let md = fs::symlink_metadata(self.local(&path)?).map_err(io_code)?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&md),
        })
    }

    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, Self::Error> {
        match self.handles.get(&handle) {
            Some(H::File(f)) => Ok(Attrs {
                id,
                attrs: FileAttributes::from(&f.metadata().map_err(io_code)?),
            }),
            _ => Err(StatusCode::Failure),
        }
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let path = self.local(&path)?;
        #[cfg(unix)]
        if let Some(mode) = attrs.permissions {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
                .map_err(io_code)?;
        }
        #[cfg(not(unix))]
        let _ = (path, attrs);
        Ok(ok(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        _h: String,
        _attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        let dir = self.local(&path)?;
        let mut files = vec![];
        for e in fs::read_dir(&dir).map_err(io_code)? {
            let e = e.map_err(io_code)?;
            let md = e.metadata().map_err(io_code)?;
            files.push(SftpFile::new(
                e.file_name().to_string_lossy().into_owned(),
                FileAttributes::from(&md),
            ));
        }
        if self.malicious && normalize(&path) == "/jebakan" {
            let mut attrs = FileAttributes::empty();
            attrs.size = Some(6);
            attrs.permissions = Some(0o644);
            attrs.set_regular(true);
            for evil in ["..\\..\\pwned.txt", "/abs/pwned.txt", "C:pwned.txt"] {
                files.push(SftpFile::new(evil, attrs.clone()));
            }
        }
        let handle = self.handle(H::Dir(Some(files)));
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, Self::Error> {
        match self.handles.get_mut(&handle) {
            Some(H::Dir(list)) => match list.take() {
                Some(files) if !files.is_empty() => Ok(Name { id, files }),
                _ => Err(StatusCode::Eof),
            },
            _ => Err(StatusCode::Failure),
        }
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        _a: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let path = self.local(&filename)?;
        let f = OpenOptions::new()
            .read(pflags.contains(OpenFlags::READ))
            .write(pflags.contains(OpenFlags::WRITE) || pflags.contains(OpenFlags::APPEND))
            .append(pflags.contains(OpenFlags::APPEND))
            .create(pflags.contains(OpenFlags::CREATE))
            .create_new(pflags.contains(OpenFlags::CREATE) && pflags.contains(OpenFlags::EXCLUDE))
            .truncate(pflags.contains(OpenFlags::TRUNCATE))
            .open(path)
            .map_err(io_code)?;
        let handle = self.handle(H::File(f));
        Ok(Handle { id, handle })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let Some(H::File(f)) = self.handles.get_mut(&handle) else {
            return Err(StatusCode::Failure);
        };
        f.seek(SeekFrom::Start(offset)).map_err(io_code)?;
        let mut buf = vec![0u8; len.min(256 * 1024) as usize];
        let n = f.read(&mut buf).map_err(io_code)?;
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(Data { id, data: buf })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        let Some(H::File(f)) = self.handles.get_mut(&handle) else {
            return Err(StatusCode::Failure);
        };
        f.seek(SeekFrom::Start(offset)).map_err(io_code)?;
        f.write_all(&data).map_err(io_code)?;
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, handle: String) -> Result<Status, Self::Error> {
        self.handles.remove(&handle);
        Ok(ok(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _a: FileAttributes,
    ) -> Result<Status, Self::Error> {
        fs::create_dir(self.local(&path)?).map_err(io_code)?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        fs::remove_dir(self.local(&path)?).map_err(io_code)?;
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<Status, Self::Error> {
        fs::remove_file(self.local(&filename)?).map_err(io_code)?;
        Ok(ok(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: String,
        newpath: String,
    ) -> Result<Status, Self::Error> {
        fs::rename(self.local(&oldpath)?, self.local(&newpath)?).map_err(io_code)?;
        Ok(ok(id))
    }
}
