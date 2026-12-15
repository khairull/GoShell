//! Terminal lokal: POSIX PTY di Linux & macOS (`openpty` + grup proses `setsid` + `SIGHUP`), ConPTY di Windows.
use crate::state::{ApiError, ApiResult};
use goshell_core::ShellEvent;
use std::sync::Arc;
use tokio::sync::mpsc;

#[cfg(unix)]
mod linux_pty {
    use super::*;
    use std::{
        ffi::CString,
        fs::File,
        io::{Read, Write},
        os::fd::{AsRawFd, FromRawFd, RawFd},
        path::Path,
        sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    /// Batas tunggu poll thread pembaca/penulis. Master PTY dibuat non-blocking: di macOS `read()` pada master bisa
    /// menunggu selamanya setelah slave ditutup (shell keluar), jadi penutupan sesi tidak boleh bergantung pada EOF.
    const READ_POLL_MS: libc::c_int = 200;
    /// Lama menunggu shell keluar setelah SIGHUP sebelum grup prosesnya dipaksa berhenti dengan SIGKILL.
    const EXIT_GRACE: Duration = Duration::from_secs(2);

    fn set_cloexec(fd: RawFd) {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }

    fn exit_code(status: libc::c_int) -> Option<u32> {
        libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status) as u32)
    }

    /// Tunggu proses shell selesai tanpa menggantung: WNOHANG sampai `EXIT_GRACE`, lalu SIGKILL ke grupnya.
    /// `drain` dipanggil di setiap putaran untuk membuang output yang tersisa di master: di macOS proses yang keluar
    /// tertahan di close() slave sampai antrean output PTY dibaca, sehingga tanpa ini waitpid tidak pernah selesai.
    fn reap(pid: libc::pid_t, mut drain: impl FnMut()) -> Option<u32> {
        let deadline = Instant::now() + EXIT_GRACE;
        let mut status: libc::c_int = 0;
        loop {
            drain();
            let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
            if waited == pid {
                return exit_code(status);
            }
            if waited < 0 {
                return None;
            }
            if Instant::now() >= deadline {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                    libc::kill(pid, libc::SIGKILL);
                }
                // Tetap kuras output sambil menunggu, dengan alasan yang sama seperti di atas
                loop {
                    drain();
                    let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
                    if waited == pid {
                        return exit_code(status);
                    }
                    if waited < 0 {
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    struct Inner {
        master_fd: Mutex<Option<RawFd>>,
        child_pid: libc::pid_t,
        stopped: AtomicBool,
    }

    impl Inner {
        fn stop(&self) {
            if !self.stopped.swap(true, Ordering::AcqRel) {
                if self.child_pid > 0 {
                    unsafe {
                        // Kirim SIGHUP ke seluruh grup proses sesi shell lokal
                        libc::kill(-self.child_pid, libc::SIGHUP);
                    }
                }
                if let Some(fd) = self.master_fd.lock().unwrap().take() {
                    unsafe {
                        libc::close(fd);
                    }
                }
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub struct LocalTerminal {
        inner: Arc<Inner>,
        input: mpsc::Sender<Vec<u8>>,
    }

    impl Drop for LocalTerminal {
        fn drop(&mut self) {
            self.inner.stop();
        }
    }

    fn resolve_shell(kind: &str) -> ApiResult<(String, Vec<String>)> {
        let candidates: Vec<&str> = match kind {
            "bash" | "powershell" => vec!["/bin/bash", "/usr/bin/bash"],
            "zsh" => vec!["/usr/bin/zsh", "/bin/zsh"],
            "fish" => vec!["/usr/bin/fish", "/bin/fish"],
            "sh" | "cmd" => vec!["/bin/sh"],
            "default" | "shell" | "local" | "wsl" => {
                if let Ok(env_shell) = std::env::var("SHELL") {
                    let trimmed = env_shell.trim();
                    if trimmed.starts_with('/')
                        && !trimmed.contains('\0')
                        && Path::new(trimmed).is_file()
                    {
                        return Ok((trimmed.to_string(), vec!["-l".into()]));
                    }
                }
                // macOS: zsh adalah shell bawaan; /bin/bash di macOS masih versi 3.2
                if cfg!(target_os = "macos") {
                    vec!["/bin/zsh", "/bin/bash", "/bin/sh"]
                } else {
                    vec!["/bin/bash", "/usr/bin/bash", "/bin/sh"]
                }
            }
            _ => return Err(ApiError::new("invalid", "Shell lokal tidak dikenal")),
        };

        for exe in candidates {
            if Path::new(exe).is_file() {
                let args = if exe.ends_with("/sh") {
                    vec![]
                } else {
                    vec!["-l".into()]
                };
                return Ok((exe.to_string(), args));
            }
        }
        Err(ApiError::new(
            "missing_shell",
            "Shell lokal yang diminta belum terpasang di sistem ini",
        ))
    }

    impl LocalTerminal {
        pub fn open(
            shell: &str,
            cols: u32,
            rows: u32,
        ) -> ApiResult<(Arc<Self>, mpsc::Receiver<ShellEvent>)> {
            let (exe, extra_args) = resolve_shell(shell)?;
            Self::open_command(&exe, &extra_args, &[], None, cols, rows)
        }

        /// Jalankan program sembarang di PTY baru (AGEN-AI: CLI agen dengan env bridge & folder kerja sendiri).
        pub fn open_command(
            exe: &str,
            extra_args: &[String],
            extra_env: &[(String, String)],
            cwd: Option<&Path>,
            cols: u32,
            rows: u32,
        ) -> ApiResult<(Arc<Self>, mpsc::Receiver<ShellEvent>)> {
            let exe = exe.to_string();
            // `mut`: openpty macOS meminta `*mut winsize`, Linux `*const` (keduanya menerima `&mut`).
            let mut ws = libc::winsize {
                ws_col: cols.clamp(1, 1000) as u16,
                ws_row: rows.clamp(1, 1000) as u16,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };

            let mut master: RawFd = -1;
            let mut slave: RawFd = -1;
            let rc = unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut ws,
                )
            };
            if rc != 0 {
                return Err(ApiError::from(std::io::Error::last_os_error()));
            }
            // Jangan wariskan fd PTY ke proses lain yang di-fork bersamaan (mis. sesi lokal lain): slave yang ikut
            // terbawa membuat master tidak pernah EOF. Di child, dup2 ke 0/1/2 menghasilkan fd tanpa CLOEXEC.
            set_cloexec(master);
            set_cloexec(slave);

            let c_exe = CString::new(exe.as_str())
                .map_err(|_| ApiError::new("invalid", "Path shell tidak valid"))?;
            let mut c_args = vec![c_exe.clone()];
            for a in extra_args {
                if let Ok(ca) = CString::new(a.as_str()) {
                    c_args.push(ca);
                }
            }
            let mut argv: Vec<*const libc::c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
            argv.push(std::ptr::null());

            // Siapkan environment bersih di parent sebelum fork (aman dari alokasi di child)
            let mut env_pairs: Vec<CString> = Vec::new();
            let mut has_term = false;
            for (k, v) in std::env::vars() {
                if k == "TERM" {
                    has_term = true;
                }
                if let Ok(cs) = CString::new(format!("{k}={v}")) {
                    env_pairs.push(cs);
                }
            }
            if !has_term {
                env_pairs.push(CString::new("TERM=xterm-256color").unwrap());
            } else {
                env_pairs.retain(|e| !e.to_bytes().starts_with(b"TERM="));
                env_pairs.push(CString::new("TERM=xterm-256color").unwrap());
            }
            if std::env::var_os("COLORTERM").is_none() {
                env_pairs.push(CString::new("COLORTERM=truecolor").unwrap());
            }
            // macOS: aplikasi yang dibuka dari Finder tidak mewarisi LANG, sehingga zsh/nano/CLI agen menampilkan
            // karakter UTF-8 sebagai <0300>. Terminal.app/iTerm juga menyetel LANG sendiri.
            if cfg!(target_os = "macos")
                && ["LANG", "LC_ALL", "LC_CTYPE"]
                    .iter()
                    .all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty()))
            {
                env_pairs.push(CString::new("LANG=en_US.UTF-8").unwrap());
            }
            for (k, v) in extra_env {
                let prefix = format!("{k}=");
                env_pairs.retain(|e| !e.to_bytes().starts_with(prefix.as_bytes()));
                if let Ok(cs) = CString::new(format!("{k}={v}")) {
                    env_pairs.push(cs);
                }
            }
            let mut envp: Vec<*const libc::c_char> = env_pairs.iter().map(|s| s.as_ptr()).collect();
            envp.push(std::ptr::null());

            let home_dir = match cwd {
                Some(d) => CString::new(d.to_string_lossy().into_owned()).ok(),
                None => std::env::var("HOME").ok().and_then(|h| CString::new(h).ok()),
            };

            let pid = unsafe { libc::fork() };
            if pid < 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    libc::close(master);
                    libc::close(slave);
                }
                return Err(ApiError::from(err));
            }

            if pid == 0 {
                unsafe {
                    libc::close(master);
                    libc::setsid();
                    libc::ioctl(slave, libc::TIOCSCTTY as _, 0);
                    libc::dup2(slave, libc::STDIN_FILENO);
                    libc::dup2(slave, libc::STDOUT_FILENO);
                    libc::dup2(slave, libc::STDERR_FILENO);
                    if slave > 2 {
                        libc::close(slave);
                    }
                    if let Some(ref h) = home_dir {
                        let _ = libc::chdir(h.as_ptr());
                    }
                    libc::execve(c_exe.as_ptr(), argv.as_ptr(), envp.as_ptr());
                    libc::_exit(127);
                }
            }

            unsafe {
                libc::close(slave);
            }

            let writer_fd = unsafe { libc::fcntl(master, libc::F_DUPFD_CLOEXEC, 0) };
            if writer_fd < 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    libc::kill(-pid, libc::SIGHUP);
                    libc::close(master);
                }
                return Err(ApiError::from(err));
            }
            let reader_fd = unsafe { libc::fcntl(master, libc::F_DUPFD_CLOEXEC, 0) };
            if reader_fd < 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    libc::kill(-pid, libc::SIGHUP);
                    libc::close(writer_fd);
                    libc::close(master);
                }
                return Err(ApiError::from(err));
            }

            let inner = Arc::new(Inner {
                master_fd: Mutex::new(Some(master)),
                child_pid: pid,
                stopped: AtomicBool::new(false),
            });

            let (input, mut rx) = mpsc::channel::<Vec<u8>>(128);
            let (output, events) = mpsc::channel::<ShellEvent>(64);

            // O_NONBLOCK berlaku untuk seluruh deskripsi berkas master (writer_fd & reader_fd adalah dup-nya)
            unsafe {
                let flags = libc::fcntl(master, libc::F_GETFL);
                if flags >= 0 {
                    libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
                }
            }

            let mut writer_file = unsafe { File::from_raw_fd(writer_fd) };
            let writer_inner = inner.clone();
            std::thread::Builder::new()
                .name("goshell-pty-write".into())
                .spawn(move || {
                    let fd = writer_file.as_raw_fd();
                    'chunks: while let Some(chunk) = rx.blocking_recv() {
                        let mut rest = &chunk[..];
                        while !rest.is_empty() {
                            if writer_inner.stopped.load(Ordering::Acquire) {
                                break 'chunks;
                            }
                            match writer_file.write(rest) {
                                Ok(0) => break 'chunks,
                                Ok(n) => rest = &rest[n..],
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                    let mut pfd = libc::pollfd {
                                        fd,
                                        events: libc::POLLOUT,
                                        revents: 0,
                                    };
                                    unsafe { libc::poll(&mut pfd, 1, READ_POLL_MS) };
                                }
                                Err(_) => break 'chunks,
                            }
                        }
                    }
                })
                .map_err(ApiError::from)?;

            let mut reader_file = unsafe { File::from_raw_fd(reader_fd) };
            let reader_inner = inner.clone();
            std::thread::Builder::new()
                .name("goshell-pty-read".into())
                .spawn(move || {
                    let mut buf = vec![0u8; 8192];
                    let fd = reader_file.as_raw_fd();
                    // Status keluar bila shell sudah dituai di dalam loop (shell keluar sendiri, mis. `exit`)
                    let mut exited: Option<Option<u32>> = None;
                    'read: loop {
                        if reader_inner.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        let mut pfd = libc::pollfd {
                            fd,
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        let ready = unsafe { libc::poll(&mut pfd, 1, READ_POLL_MS) };
                        if ready < 0 {
                            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                                continue;
                            }
                            break;
                        }
                        let hangup = pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0;
                        // Kuras semua data yang tersedia (non-blocking)
                        loop {
                            match reader_file.read(&mut buf) {
                                Ok(0) => break 'read,
                                Ok(n) => {
                                    if output
                                        .blocking_send(ShellEvent::Data(buf[..n].to_vec()))
                                        .is_err()
                                    {
                                        break 'read;
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                Err(_) => break 'read,
                            }
                        }
                        if hangup {
                            break;
                        }
                        // Tanpa data dan tanpa hangup: shell mungkin sudah keluar walau master tidak memberi EOF (macOS)
                        if ready == 0 {
                            let mut status: libc::c_int = 0;
                            if unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) } == pid {
                                exited = Some(exit_code(status));
                                break;
                            }
                        }
                    }
                    reader_inner.stop();
                    // stop() di atas sudah mengirim SIGHUP ke sisa grup proses
                    let code = exited.unwrap_or_else(|| {
                        reap(pid, || while matches!(reader_file.read(&mut buf), Ok(n) if n > 0) {})
                    });
                    drop(reader_file);
                    let _ = output.blocking_send(ShellEvent::Closed {
                        exit_code: code,
                        error: None,
                    });
                })
                .map_err(ApiError::from)?;

            Ok((Arc::new(Self { inner, input }), events))
        }

        /// PID proses utama PTY (pemimpin grup proses). Dipakai Agen AI (Linux).
        #[cfg_attr(not(unix), allow(dead_code))]
        pub fn pid(&self) -> u32 {
            self.inner.child_pid.max(0) as u32
        }

        pub fn resize(&self, cols: u32, rows: u32) {
            if let Some(fd) = *self.inner.master_fd.lock().unwrap() {
                let ws = libc::winsize {
                    ws_col: cols.clamp(1, 1000) as u16,
                    ws_row: rows.clamp(1, 1000) as u16,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                unsafe {
                    libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws);
                }
            }
        }

        pub async fn write_wait(&self, data: Vec<u8>) -> ApiResult<()> {
            if self.inner.stopped.load(Ordering::Acquire) {
                return Err(ApiError::new("closed", "Sesi sudah ditutup"));
            }
            self.input
                .send(data)
                .await
                .map_err(|_| ApiError::new("closed", "Sesi sudah ditutup"))
        }

        pub fn close(&self) {
            self.inner.stop();
        }
    }
}

#[cfg(unix)]
pub use linux_pty::LocalTerminal;

#[cfg(not(unix))]
pub struct LocalTerminal;
#[cfg(not(unix))]
impl LocalTerminal {
    pub fn open(_: &str, _: u32, _: u32) -> ApiResult<(Arc<Self>, mpsc::Receiver<ShellEvent>)> {
        Err(ApiError::new(
            "platform",
            "Build ini dikhususkan untuk Linux",
        ))
    }
    pub async fn write_wait(&self, _: Vec<u8>) -> ApiResult<()> {
        Err(ApiError::new("platform", "Linux diperlukan"))
    }
    pub fn resize(&self, _: u32, _: u32) {}
    pub fn close(&self) {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn posix_pty_echo_resize_and_close() {
        let (terminal, mut output) = LocalTerminal::open("sh", 80, 24).unwrap();
        terminal.resize(100, 32);
        terminal
            .write_wait(b"echo GOSHELL_LINUX_PTY_FIXTURE\n".to_vec())
            .await
            .unwrap();
        let mut received = Vec::new();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while let Some(event) = output.recv().await {
                if let ShellEvent::Data(data) = event {
                    received.extend(data);
                }
                if String::from_utf8_lossy(&received).contains("GOSHELL_LINUX_PTY_FIXTURE") {
                    break;
                }
            }
        })
        .await
        .expect("POSIX sh must produce output through PTY");
        assert!(String::from_utf8_lossy(&received).contains("GOSHELL_LINUX_PTY_FIXTURE"));
        terminal.close();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(event) = output.recv().await {
                if matches!(event, ShellEvent::Closed { .. }) {
                    return;
                }
            }
        })
        .await
        .expect("closing PTY must emit Closed event");
        assert!(
            terminal
                .write_wait(b"echo after-close\n".to_vec())
                .await
                .is_err()
        );
    }

    /// Proses yang mengabaikan SIGHUP, ditambah proses lain yang ikut memegang slave PTY, tidak boleh membuat
    /// penutupan sesi menggantung: Closed tetap terkirim dan proses dipaksa berhenti.
    #[tokio::test]
    async fn close_tidak_menggantung_walau_sighup_diabaikan() {
        let args = vec!["-c".to_string(), "trap '' HUP; (sleep 60 &); echo SIAP; sleep 60".to_string()];
        let (terminal, mut output) =
            LocalTerminal::open_command("/bin/sh", &args, &[], None, 80, 24).unwrap();
        let pid = terminal.pid() as libc::pid_t;
        let mut received = Vec::new();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while let Some(event) = output.recv().await {
                if let ShellEvent::Data(data) = event {
                    received.extend(data);
                }
                if String::from_utf8_lossy(&received).contains("SIAP") {
                    break;
                }
            }
        })
        .await
        .expect("shell harus siap");
        terminal.close();
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while let Some(event) = output.recv().await {
                if matches!(event, ShellEvent::Closed { .. }) {
                    return;
                }
            }
        })
        .await
        .expect("Closed harus terkirim walau SIGHUP diabaikan");
        // Proses utama sudah dituai (waitpid), jadi PID itu tidak lagi ada sebagai anak kita.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    }

    /// Shell yang keluar sendiri harus menghasilkan Closed + kode keluar walau master tidak memberi EOF
    /// (di sini: proses latar masih memegang slave PTY).
    #[tokio::test]
    async fn shell_keluar_sendiri_mengirim_closed_dengan_kode() {
        let args = vec!["-c".to_string(), "(sleep 60 &); echo SELESAI; exit 3".to_string()];
        let (_terminal, mut output) =
            LocalTerminal::open_command("/bin/sh", &args, &[], None, 80, 24).unwrap();
        let code = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while let Some(event) = output.recv().await {
                if let ShellEvent::Closed { exit_code, .. } = event {
                    return exit_code;
                }
            }
            None
        })
        .await
        .expect("Closed harus terkirim saat shell keluar");
        assert_eq!(code, Some(3));
    }
}
