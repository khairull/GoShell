//! Teks untuk eksekusi perintah agen di tab terminal (docs/RENCANA-AGEN-AI.md §5.4, §0.3, §0.4).
//! Port dari `Agent/AgentText.cs` (GoShell Windows 0.8.5). Tanpa ketergantungan UI.

use std::sync::LazyLock;

use regex::Regex;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

pub const OUTPUT_MAX_BYTES: usize = 32 * 1024;
pub const OUTPUT_MAX_LINES: usize = 400;

/// Lingkungan non-interaktif, dijalankan sekali per tab lewat [`wrap`] sekaligus sebagai uji shell POSIX: bila penanda
/// selesainya tidak kembali, shell server bukan sh/bash/zsh. Sekaligus memastikan baris berawalan spasi (semua perintah
/// agen) tidak masuk riwayat shell: bash tanpa `ignorespace` di HISTCONTROL mendapat tambahan itu, zsh HIST_IGNORE_SPACE.
pub const ENV_COMMAND: &str = concat!(
    "export PAGER=cat SYSTEMD_PAGER=cat GIT_PAGER=cat MANPAGER=cat LESS=-FRX DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a; ",
    "case \":${HISTCONTROL-}:\" in *:ignorespace:*|*:ignoreboth:*) ;; *) HISTCONTROL=\"ignorespace${HISTCONTROL:+:$HISTCONTROL}\" ;; esac; ",
    "[ -n \"${ZSH_VERSION-}\" ] && setopt HIST_IGNORE_SPACE; :"
);

/// Teks pengganti baris persiapan di layar tab (pembungkus aslinya disembunyikan di terminal).
pub const ENV_NOTE: &str = "GoShell menyiapkan tab untuk agen";

/// Alasan perintah ditolak karena berisi karakter yang membuat perintah yang DIJALANKAN berbeda dari yang TERLIHAT di
/// dialog persetujuan: karakter kontrol (^A, ^U, ^W, ESC … adalah tombol penyunting baris readline), Tab (pelengkapan
/// otomatis), karakter Unicode tak terlihat/pembalik arah teks, spasi tidak standar, karakter tak dikenal.
/// `None` bila aman. Baris baru boleh (diketik sebagai Enter).
pub fn hidden_chars_reason(command: &str) -> Option<String> {
    for c in command.chars() {
        let v = c as u32;
        if matches!(c, '\n' | '\r' | ' ') {
            continue;
        }
        if c == '\t' {
            return Some("Perintah berisi karakter Tab. Di shell interaktif Tab memicu pelengkapan otomatis sehingga perintah bisa berubah — ganti Tab dengan spasi.".into());
        }
        match c.general_category() {
            GeneralCategory::Control => {
                return Some(format!(
                    "Perintah berisi karakter kontrol tak terlihat (U+{v:04X}). Karakter seperti ini bisa menyunting baris perintah di shell sehingga yang dijalankan berbeda dari yang terlihat."
                ));
            }
            GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator => {
                return Some(format!(
                    "Perintah berisi karakter Unicode tak terlihat atau pembalik arah teks (U+{v:04X}) yang bisa menyamarkan isi perintah."
                ));
            }
            GeneralCategory::SpaceSeparator => {
                return Some(format!(
                    "Perintah berisi spasi tidak standar (U+{v:04X}). Pakai spasi biasa."
                ));
            }
            GeneralCategory::PrivateUse | GeneralCategory::Unassigned => {
                return Some(format!(
                    "Perintah berisi karakter tidak dikenal (U+{v:04X})."
                ));
            }
            _ if v == 0xFFFD => {
                return Some(format!(
                    "Perintah berisi karakter tidak dikenal (U+{v:04X})."
                ));
            }
            _ => {}
        }
    }
    None
}

/// Teks dari agen untuk ditampilkan (mis. alasan): karakter kontrol/tak terlihat dibuang, spasi aneh jadi spasi.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let cat = c.general_category();
        if c == '\n' {
            out.push('\n');
        } else if cat == GeneralCategory::SpaceSeparator || c == '\t' {
            out.push(' ');
        } else if matches!(
            cat,
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        ) {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

/// Nonce acak per perintah (12 heksa) — penanda selesai palsu dari output server tidak cocok (§4 A7).
pub fn new_nonce() -> String {
    crate::crypto::hex(&crate::crypto::random::<6>())
}

/// Token acak per tab agen (48 heksa).
pub fn new_token() -> String {
    crate::crypto::hex(&crate::crypto::random::<24>())
}

static NONCE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[0-9a-f]{6,32}$").unwrap());

/// Pembungkus POSIX: OSC 133;C sebelum perintah, OSC 133;D;<exit> sesudahnya, keduanya membawa nonce. Perintah agen
/// dijalankan di subshell `( … \n)` agar `set -e`, `exit`, `cd`, dan `export` tidak bocor ke shell tab (mis. `set -e`
/// yang tertinggal menutup tab saat perintah berikutnya gagal). Baris baru sebelum penutup menjaga komentar / `&` di akhir
/// perintah tidak memakan penanda selesai. Diawali spasi agar tidak masuk riwayat shell. Baris baru diketik sebagai Enter
/// (`\r`). Error bila nonce tidak valid atau perintah berisi karakter tersembunyi (pertahanan berlapis; pemanggil sudah
/// menolaknya sebelum dialog persetujuan).
pub fn wrap(command: &str, nonce: &str) -> Result<String, String> {
    wrap_in(command, nonce, false)
}

/// Seperti [`wrap`]; `same_shell` = grup `{ … }` di shell tab, hanya untuk persiapan tab (export PAGER dsb. harus
/// bertahan).
pub fn wrap_in(command: &str, nonce: &str, same_shell: bool) -> Result<String, String> {
    if !NONCE.is_match(nonce) {
        return Err("nonce tidak valid".into());
    }
    if let Some(why) = hidden_chars_reason(command) {
        return Err(why);
    }
    let body = command
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end_matches('\n')
        .replace('\n', "\r");
    let (open, close) = if same_shell { ("{ ", "}") } else { ("( ", ")") };
    Ok(format!(
        " printf '\\033]133;C;{nonce}\\007'; {open}{body}\r{close} ; printf '\\033]133;D;%s;{nonce}\\007' \"$?\"\r"
    ))
}

/// Bentuk baku perintah untuk dibandingkan: CRLF/CR → LF, spasi di ujung tiap baris dan di awal/akhir dibuang.
pub fn normalize_command(command: &str) -> String {
    command
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Jumlah baris perintah setelah dibakukan (0 bila kosong).
pub fn line_count(command: &str) -> usize {
    let n = normalize_command(command);
    if n.is_empty() { 0 } else { n.matches('\n').count() + 1 }
}

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\x1b(\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[PX^_][^\x1b]*\x1b\\|[@-Z\\-_])",
    )
    .unwrap()
});

pub fn strip_ansi(s: &str) -> String {
    ANSI.replace_all(s, "").replace('\r', "")
}

fn take_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

fn last_chars(s: &str, n: usize) -> &str {
    let count = s.chars().count();
    if n >= count {
        return s;
    }
    let (i, _) = s.char_indices().nth(count - n).unwrap();
    &s[i..]
}

/// Saring rahasia & potong output untuk agen: kepala + ekor bila terlalu panjang. Hasil: (teks, dipotong).
pub fn for_agent(text: &str, max_lines: usize, max_bytes: usize) -> (String, bool) {
    let mut text = super::redact::redact_secrets(&strip_ansi(text))
        .trim_end()
        .to_string();
    let mut truncated = false;
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() > max_lines {
        let head = max_lines * 3 / 8;
        let tail = max_lines - head;
        text = format!(
            "{}\n… [{} baris dipotong] …\n{}",
            lines[..head].join("\n"),
            lines.len() - max_lines,
            lines[lines.len() - tail..].join("\n")
        );
        truncated = true;
    }
    if text.len() > max_bytes {
        let half = max_bytes / 2;
        text = format!(
            "{}\n… [dipotong karena terlalu besar] …\n{}",
            take_chars(&text, half / 2),
            last_chars(&text, half)
        );
        truncated = true;
    }
    (text, truncated)
}

static PROMPT_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\[y/n\]|\(y/n\)|\[yes/no\]|\(yes/no(/\[fingerprint\])?\)|\[Y/n\]|\[y/N\]|password( for [^:]+)?:\s*$|passphrase[^:]*:\s*$|press (any key|enter|return)|--more--|\(end\)\s*$|continue\?\s*$|\?\s*\[[^\]]*\]\s*$|:\s*$)").unwrap()
});
static SHELL_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[$#%>❯»]$").unwrap());
static PLAIN_PROMPT_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[$#%>]\s*$").unwrap());

/// Baris terakhir layar tampak seperti prompt shell yang siap menerima perintah ($ # % > ❯).
pub fn looks_like_shell_prompt(last_line: &str) -> bool {
    let s = strip_ansi(last_line);
    let l = s.trim_end();
    !l.is_empty() && SHELL_END.is_match(l) && !looks_like_input_prompt(l)
}

/// Baris terakhir layar tampak seperti prompt yang menunggu input (bukan prompt shell biasa).
pub fn looks_like_input_prompt(last_line: &str) -> bool {
    let s = strip_ansi(last_line);
    let l = s.trim_end();
    if l.is_empty() {
        return false;
    }
    if PLAIN_PROMPT_END.is_match(l) && !l.to_lowercase().contains("password") {
        return false;
    }
    PROMPT_LINE.is_match(l)
}

/// Nama aman untuk agen: label host, atau `server-<id>` bila label kosong (alamat tidak dibocorkan).
pub fn server_name(label: &str, id: &str) -> String {
    if label.trim().is_empty() {
        let short: String = id.chars().filter(|c| c.is_alphanumeric()).take(6).collect();
        format!("server-{short}")
    } else {
        label.trim().to_string()
    }
}

/// 16 heksa pertama SHA-256 (untuk audit: hash output, bukan isinya).
pub fn sha256_short(s: &str) -> String {
    use sha2::{Digest, Sha256};
    crate::crypto::hex(&Sha256::digest(s.as_bytes()))[..16].to_string()
}

/// Batasi panjang teks untuk audit (detail audit core dipotong 1000 karakter).
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", take_chars(s, max))
    }
}
