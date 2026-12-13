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
        os::fd::{FromRawFd, RawFd},
        path::Path,
        sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        },
    };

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

            let writer_fd = unsafe { libc::dup(master) };
            if writer_fd < 0 {
                let err = std::io::Error::last_os_error();
                unsafe {
                    libc::kill(-pid, libc::SIGHUP);
                    libc::close(master);
                }
                return Err(ApiError::from(err));
            }
            let reader_fd = unsafe { libc::dup(master) };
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

            let mut writer_file = unsafe { File::from_raw_fd(writer_fd) };
            let writer_inner = inner.clone();
            std::thread::Builder::new()
                .name("goshell-pty-write".into())
                .spawn(move || {
                    while let Some(chunk) = rx.blocking_recv() {
                        if writer_inner.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        if writer_file.write_all(&chunk).is_err() {
                            break;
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
                    loop {
                        match reader_file.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                if output
                                    .blocking_send(ShellEvent::Data(buf[..n].to_vec()))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    reader_inner.stop();
                    let mut status: libc::c_int = 0;
                    let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
                    let code = if waited == pid && libc::WIFEXITED(status) {
                        Some(libc::WEXITSTATUS(status) as u32)
                    } else {
                        None
                    };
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
}
