//! Pengaman auto-isi password `sudo` (port Rust murni dari `SudoGuard` GoShell v0.7.6+).
use regex::Regex;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoVerdict {
    None,
    Fill,
    Confirm,
    OtherUser,
}

const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);
const ARM_WINDOW: Duration = Duration::from_secs(15);

fn ansi_strip() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]")
            .unwrap()
    })
}

fn sudo_cmd_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|[;&|]\s*)sudo\b").unwrap())
}

fn sudo_in_screen_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)(?:^|[\s;&|$#>\]])sudo\b").unwrap())
}

fn nested_cmd_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[\s;&|$#>\]])(?:ssh|telnet|mosh|autossh|sshpass)(?:\s|$)").unwrap()
    })
}

fn user_at_host_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?P<u>[A-Za-z0-9._-]+)@(?P<h>[A-Za-z0-9._-]+)").unwrap())
}

fn explicit_prompt_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            // `[sudo] password for u:` (sudo klasik) dan `[sudo: authenticate] Password:` (sudo-rs, bawaan Ubuntu
            // 25.10+/26.04, tanpa nama user)
            r"(?i)^\[sudo(?P<rs>:\s*authenticate)?\]\s*(?:password|kata\s+sandi|passwort|mot\s+de\s+passe)(?:\s+(?:for|untuk|für|de|pour)\s+(?P<u>[^:\s]+))?\s*:$",
        )
        .unwrap()
    })
}

fn generic_prompt_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            // Satu grup `u` saja: crate regex menolak nama grup ganda (versi .NET di Windows membolehkannya)
            r"(?i)^(?:(?:password\s+for|kata\s+sandi\s+untuk)\s+(?P<u>[^:\s]+)|password)\s*:$",
        )
        .unwrap()
    })
}

fn fail_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            // sudo-rs: "sudo: Authentication failed, try again." / "... incorrect authentication attempts"
            r"(?i)(Sorry,\s*try\s*again|incorrect\s*password|Maaf,\s*coba\s*lagi|authentication\s*failure|authentication\s*failed|incorrect\s*authentication)",
        )
        .unwrap()
    })
}

pub struct SudoGuard {
    username: String,
    input_line: String,
    out_tail: String,
    screen_tail: String,
    esc: u8,
    edited: bool,
    armed_until: Option<Instant>,
    prompt_at: Option<Instant>,
    last_fill: Option<Instant>,
    done: bool,
    awaiting: bool,
    command: String,
    at_home: bool,
    pub home_host: Option<String>,
    pub nested: bool,
    pub reason: String,
    pub prompt_user: String,
}

impl SudoGuard {
    pub fn new(username: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            input_line: String::new(),
            out_tail: String::new(),
            screen_tail: String::new(),
            esc: 0,
            edited: false,
            armed_until: None,
            prompt_at: None,
            last_fill: None,
            done: false,
            awaiting: false,
            command: String::new(),
            at_home: false,
            home_host: None,
            nested: false,
            reason: String::new(),
            prompt_user: String::new(),
        }
    }

    pub fn awaiting_confirm(&self) -> bool {
        self.awaiting
            && !self.done
            && self
                .prompt_at
                .is_some_and(|t| t.elapsed() <= CONFIRM_TIMEOUT)
    }

    pub fn on_input(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for ch in text.chars() {
            if self.esc == 1 {
                self.esc = if matches!(ch, '[' | 'O') { 2 } else { 0 };
                continue;
            }
            if self.esc == 2 {
                if ('@'..='~').contains(&ch) {
                    self.esc = 0;
                }
                continue;
            }
            if ch == '\x1b' {
                self.esc = 1;
                self.edited = true;
                continue;
            }
            if matches!(ch, '\r' | '\n') {
                self.on_enter();
            } else if matches!(ch, '\u{0003}' | '\u{0015}') {
                self.input_line.clear();
                self.edited = false;
                self.reset();
            } else if matches!(ch, '\x7f' | '\x08') {
                self.input_line.pop();
            } else if !ch.is_control() && self.input_line.len() < 512 {
                self.input_line.push(ch);
            }
        }
    }

    fn on_enter(&mut self) {
        let typed = self.input_line.trim().to_string();
        self.input_line.clear();
        let screen = self.last_screen_line();
        self.learn_home_prompt(&screen);
        self.reset();

        let from_screen = command_from_screen(&screen);
        let typed_sudo = sudo_cmd_re().is_match(&typed);
        let command = if typed_sudo && !self.edited {
            typed.clone()
        } else if !from_screen.is_empty() {
            from_screen.clone()
        } else {
            typed.clone()
        };
        self.edited = false;
        if nested_cmd_re().is_match(&typed) || nested_cmd_re().is_match(&screen) {
            self.nested = true;
        }
        if !typed_sudo && from_screen.is_empty() {
            return;
        }

        self.armed_until = Some(Instant::now() + ARM_WINDOW);
        self.out_tail.clear();
        self.command = command;
        self.at_home = self.is_home_prompt(&screen);
        if self.at_home {
            self.last_fill = None;
        }
    }

    fn reset(&mut self) {
        self.armed_until = None;
        self.done = false;
        self.awaiting = false;
    }

    pub fn disarm(&mut self) {
        self.done = true;
        self.awaiting = false;
        self.armed_until = None;
    }

    pub fn mark_filled(&mut self) {
        self.disarm();
        self.last_fill = Some(Instant::now());
    }

    pub fn prompt_still_waiting(&self) -> bool {
        let last = match self.screen_tail.rfind('\n') {
            Some(i) => self.screen_tail.get(i + 1..).unwrap_or(""),
            None => &self.screen_tail,
        };
        match_prompt(&clean_line(last)).is_some()
    }

    pub fn on_output(&mut self, chunk: &[u8]) -> SudoVerdict {
        let raw = String::from_utf8_lossy(chunk);
        let clean = ansi_strip().replace_all(&raw, "");
        if clean.is_empty() {
            return SudoVerdict::None;
        }
        self.screen_tail.push_str(&clean);
        trim_front(&mut self.screen_tail, 2000);

        let now = Instant::now();
        if self.done || self.awaiting || self.armed_until.is_none_or(|until| now > until) {
            return SudoVerdict::None;
        }
        self.out_tail.push_str(&clean);
        trim_front(&mut self.out_tail, 600);
        if self
            .last_fill
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
        {
            return SudoVerdict::None;
        }

        if fail_re().is_match(&self.out_tail) {
            self.disarm();
            return SudoVerdict::None;
        }

        let segments: Vec<&str> = self.out_tail.split('\n').collect();
        let last_seg = clean_line(segments.last().copied().unwrap_or(""));
        let Some(PromptMatch {
            user: prompt_user_opt,
            sudo_rs,
        }) = match_prompt(&last_seg)
        else {
            return SudoVerdict::None;
        };

        for seg in &segments[..segments.len() - 1] {
            let o = clean_line(seg);
            if o.is_empty() {
                continue;
            }
            let lower_o = o.to_lowercase();
            let lower_cmd = self.command.to_lowercase();
            if lower_cmd.is_empty()
                || !(lower_o.ends_with(&lower_cmd) || lower_cmd.ends_with(&lower_o))
            {
                self.disarm();
                return SudoVerdict::None;
            }
        }

        let user = prompt_user_opt.unwrap_or_default();
        if !user.is_empty() && !user.eq_ignore_ascii_case(&self.username) {
            self.disarm();
            self.prompt_user = user;
            return SudoVerdict::OtherUser;
        }

        // Prompt sudo-rs tidak memuat nama user, tetapi awalan `[sudo: authenticate]` khas sudo
        if self.at_home && !self.nested && (!user.is_empty() || sudo_rs) {
            return SudoVerdict::Fill;
        }

        self.awaiting = true;
        self.prompt_at = Some(now);
        self.reason = if self.home_host.is_none() {
            "prompt shell tidak dikenali (tidak memuat user@host)".into()
        } else if self.nested {
            "panel ini pernah menjalankan ssh/telnet ke server lain, sehingga prompt bisa berasal dari server lain".into()
        } else if !self.at_home {
            format!(
                "perintah tidak dijalankan dari prompt {}@{}",
                self.username,
                self.home_host.as_deref().unwrap_or("")
            )
        } else {
            "prompt \"Password:\" tidak menyebut nama user (bisa milik program lain)".into()
        };
        SudoVerdict::Confirm
    }

    fn last_screen_line(&self) -> String {
        let tail = match self.screen_tail.rfind('\n') {
            Some(i) => self.screen_tail.get(i + 1..).unwrap_or(""),
            None => &self.screen_tail,
        };
        clean_line(tail)
    }

    fn learn_home_prompt(&mut self, screen: &str) {
        if self.home_host.is_some() || self.username.is_empty() {
            return;
        }
        for cap in user_at_host_re().captures_iter(screen) {
            let Some(m) = cap.get(0) else { continue };
            if m.start() > 60 {
                break;
            }
            if cap["u"].eq_ignore_ascii_case(&self.username) {
                self.home_host = Some(cap["h"].to_string());
                return;
            }
        }
    }

    fn is_home_prompt(&self, screen: &str) -> bool {
        let Some(ref host) = self.home_host else {
            return false;
        };
        if self.username.is_empty() {
            return false;
        }
        let token = format!("{}@{}", self.username, host).to_lowercase();
        let lower = screen.to_lowercase();
        let Some(idx) = lower.find(&token) else {
            return false;
        };
        if idx > 60 {
            return false;
        }
        let end = idx + token.len();
        if let Some(next_ch) = lower.get(end..).and_then(|s| s.chars().next()) {
            if next_ch.is_alphanumeric() || matches!(next_ch, '.' | '-' | '_') {
                return false;
            }
        }
        match sudo_in_screen_re().find(&lower) {
            Some(m) => idx < m.start(),
            None => true,
        }
    }
}

fn trim_front(s: &mut String, max_bytes: usize) {
    if s.len() <= max_bytes {
        return;
    }
    let mut cut = s.len() - max_bytes;
    while cut < s.len() && !s.is_char_boundary(cut) {
        cut += 1;
    }
    s.drain(..cut);
}

#[derive(Debug, PartialEq, Eq)]
struct PromptMatch {
    /// Nama user pada prompt, bila disebut
    user: Option<String>,
    /// Prompt khas sudo-rs `[sudo: authenticate] Password:`
    sudo_rs: bool,
}

fn match_prompt(line: &str) -> Option<PromptMatch> {
    if line.is_empty() {
        return None;
    }
    let user = |c: &regex::Captures| c.name("u").map(|m| m.as_str().to_string());
    if let Some(c) = explicit_prompt_re().captures(line) {
        return Some(PromptMatch {
            user: user(&c),
            sudo_rs: c.name("rs").is_some(),
        });
    }
    if let Some(c) = generic_prompt_re().captures(line) {
        return Some(PromptMatch {
            user: user(&c),
            sudo_rs: false,
        });
    }
    None
}

fn command_from_screen(screen: &str) -> String {
    let Some(m) = sudo_in_screen_re().find(screen) else {
        return String::new();
    };
    let slice = screen.get(m.start()..).unwrap_or("");
    let first = slice.chars().next().unwrap_or(' ');
    let start = if matches!(first, 's' | 'S') {
        0
    } else {
        first.len_utf8()
    };
    slice.get(start..).unwrap_or("").trim().to_string()
}

fn clean_line(l: &str) -> String {
    let trimmed = l.trim_end_matches([' ', '\t', '\r']);
    let after_cr = match trimmed.rfind('\r') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    };
    after_cr.trim_matches([' ', '\t', '\r']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semua_pola_regex_valid() {
        let _ = (
            ansi_strip(),
            sudo_cmd_re(),
            sudo_in_screen_re(),
            nested_cmd_re(),
            user_at_host_re(),
        );
        let _ = (explicit_prompt_re(), generic_prompt_re(), fail_re());
    }

    fn user_of(line: &str) -> Option<Option<String>> {
        match_prompt(line).map(|m| m.user)
    }

    #[test]
    fn prompt_tanpa_awalan_sudo_dikenali() {
        assert_eq!(user_of("Password:"), Some(None));
        assert_eq!(user_of("password for admin:"), Some(Some("admin".into())));
        assert_eq!(user_of("Kata sandi untuk budi :"), Some(Some("budi".into())));
        assert_eq!(user_of("[sudo] password for admin:"), Some(Some("admin".into())));
        assert_eq!(user_of("Enter password for admin please:"), None);
        assert_eq!(user_of("admin@web01:~$"), None);
        // sudo-rs (Ubuntu 25.10+/26.04)
        assert_eq!(
            match_prompt("[sudo: authenticate] Password:"),
            Some(PromptMatch { user: None, sudo_rs: true })
        );
        assert_eq!(
            match_prompt("[sudo] password for admin:"),
            Some(PromptMatch { user: Some("admin".into()), sudo_rs: false })
        );
        assert_eq!(match_prompt("Password:").map(|m| m.sudo_rs), Some(false));
    }

    #[test]
    fn sudo_rs_diisi_di_rumah_ditolak_untuk_user_lain_dan_prompt_asing() {
        // sudo-rs dari prompt rumah → diisi walau prompt tidak memuat nama user
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"sudo apt update\r");
        assert_eq!(
            g.on_output(b"sudo apt update\r\n[sudo: authenticate] Password: "),
            SudoVerdict::Fill
        );
        g.mark_filled();
        // Password salah: sudo-rs menampilkan * per karakter lalu meminta lagi → tidak diisi ulang
        assert_eq!(
            g.on_output(b"********\r\nsudo: Authentication failed, try again.\r\n[sudo: authenticate] Password: "),
            SudoVerdict::None
        );

        // Ketikan sudo lagi, lalu pesan gagal sudo-rs di keluaran → dilucuti, tidak diisi
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"sudo id\r");
        assert_eq!(
            g.on_output(b"sudo id\r\nsudo: 3 incorrect authentication attempts\r\n[sudo: authenticate] Password: "),
            SudoVerdict::None
        );

        // sudo-rs menyebut user lain → OtherUser
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"sudo -u bob id\r");
        assert_eq!(
            g.on_output(b"sudo -u bob id\r\nPassword for bob: "),
            SudoVerdict::OtherUser
        );

        // Prompt shell tidak dikenali (bukan user@host rumah) → minta konfirmasi
        let mut g = SudoGuard::new("admin");
        g.on_output(b"$ ");
        g.on_input(b"sudo apt update\r");
        assert_eq!(
            g.on_output(b"sudo apt update\r\n[sudo: authenticate] Password: "),
            SudoVerdict::Confirm
        );

        // Setelah ssh bersarang → minta konfirmasi
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"ssh admin@other\r");
        g.on_output(b"admin@other:~$ ");
        g.on_input(b"sudo su\r");
        assert_eq!(
            g.on_output(b"sudo su\r\n[sudo: authenticate] Password: "),
            SudoVerdict::Confirm
        );
    }

    #[test]
    fn prompt_password_umum_minta_konfirmasi_atau_isi() {
        // "Password:" tanpa nama user (mis. sudo dengan -p atau PAM lain) → minta konfirmasi, bukan diam
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"sudo whoami\r");
        assert_eq!(
            g.on_output(b"sudo whoami\r\nPassword: "),
            SudoVerdict::Confirm
        );
        // "password for admin:" dari prompt rumah → diisi
        let mut g = SudoGuard::new("admin");
        g.on_output(b"admin@web01:~$ ");
        g.on_input(b"sudo whoami\r");
        assert_eq!(
            g.on_output(b"sudo whoami\r\npassword for admin: "),
            SudoVerdict::Fill
        );
    }

    #[test]
    fn fills_known_home_prompt_and_blocks_spoofed_or_nested() {
        let mut g = SudoGuard::new("admin");
        assert_eq!(g.on_output(b"admin@web01:~$ "), SudoVerdict::None);
        g.on_input(b"sudo apt update\r");
        assert_eq!(
            g.on_output(b"sudo apt update\r\n[sudo] password for admin: "),
            SudoVerdict::Fill
        );
        g.mark_filled();

        // Teks log palsu tanpa ketikan sudo harus diabaikan
        assert_eq!(
            g.on_output(b"\r\n[sudo] password for admin: "),
            SudoVerdict::None
        );

        // User berbeda pada prompt ditolak (OtherUser)
        g.on_output(b"\r\nadmin@web01:~$ ");
        g.on_input(b"sudo -u root id\r");
        assert_eq!(
            g.on_output(b"sudo -u root id\r\n[sudo] password for bob: "),
            SudoVerdict::OtherUser
        );

        // Setelah menjalankan ssh bersarang ke server lain, minta konfirmasi pengguna
        g.on_output(b"\r\nadmin@web01:~$ ");
        g.on_input(b"ssh admin@other\r");
        g.on_output(b"admin@other:~$ ");
        g.on_input(b"sudo su\r");
        assert_eq!(
            g.on_output(b"sudo su\r\n[sudo] password for admin: "),
            SudoVerdict::Confirm
        );
        // Prompt dengan karakter Unicode yang berubah panjang saat to_lowercase() tidak boleh panik
        let mut g2 = SudoGuard::new("admin");
        g2.on_output("İ┌──(admin@web01)~$ ".as_bytes());
        g2.on_input(b"sudo su\r");
        assert_eq!(
            g2.on_output(b"sudo su\r\n[sudo] password for admin: "),
            SudoVerdict::Fill
        );
    }
}
