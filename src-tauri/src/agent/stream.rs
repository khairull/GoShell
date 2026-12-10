//! Aliran output tab server yang dikendalikan agen: penanda selesai OSC 133 C/D bernonce, penyembunyi gema baris
//! pembungkus, dan ekor layar untuk deteksi prompt. Padanan bagian `term.js` Windows (`agentExpect`, `agentOut`,
//! handler OSC 133, `agentLines`) — di Linux dikerjakan di backend karena semua output PTY/SSH lewat Rust.
//!
//! Output perintah = teks antara penanda C dan D, dirender dengan emulasi baris sederhana (`\r` menimpa dari awal
//! baris, backspace mundur) agar bilah progres tidak menumpuk. Penanda dengan nonce lain diabaikan (§4 A7).

use std::time::{Duration, Instant};

const MARK: &[u8] = b"\x1b]133;";
/// Penanda yang belum lengkap di ujung potongan disimpan untuk potongan berikutnya (maks. panjang ini).
const CARRY_MAX: usize = 256;
const HIDE_MAX: usize = 64 * 1024;
pub const HIDE_TIMEOUT: Duration = Duration::from_secs(5);
const CAPTURE_MAX: usize = 512 * 1024;
const TAIL_MAX: usize = 16 * 1024;
const TAIL_KEEP: usize = 8 * 1024;

/// Hasil perintah agen yang selesai (penanda D dengan nonce yang ditunggu).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub nonce: String,
    pub exit: Option<i32>,
    pub text: String,
    pub truncated: bool,
}

struct Hide {
    buf: Vec<u8>,
    show: String,
    note: String,
    since: Instant,
}

pub struct AgentStream {
    nonce: Option<String>,
    hide: Option<Hide>,
    /// Output sejak penanda C (None = belum/tidak menangkap).
    capture: Option<Vec<u8>>,
    capture_cut: bool,
    carry: Vec<u8>,
    tail: Vec<u8>,
    last_output: Instant,
}

impl Default for AgentStream {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentStream {
    pub fn new() -> Self {
        Self {
            nonce: None,
            hide: None,
            capture: None,
            capture_cut: false,
            carry: Vec::new(),
            tail: Vec::new(),
            last_output: Instant::now(),
        }
    }

    /// Mulai menunggu penanda dengan `nonce`. Bila `show`/`note` diisi, gema baris pembungkus disembunyikan dan diganti
    /// satu baris: perintah yang disetujui + catatan redup. Mengembalikan gema tersembunyi sebelumnya yang harus
    /// diteruskan ke layar.
    pub fn expect(&mut self, nonce: &str, show: &str, note: &str) -> Vec<u8> {
        let flushed = self.flush_hidden();
        self.nonce = Some(nonce.to_string());
        self.capture = None;
        self.capture_cut = false;
        self.carry.clear();
        if !show.is_empty() || !note.is_empty() {
            self.hide = Some(Hide {
                buf: Vec::new(),
                show: show.into(),
                note: note.into(),
                since: Instant::now(),
            });
        }
        flushed
    }

    /// Berhenti menunggu (Ctrl+C, tab diambil alih, agen dihentikan). Mengembalikan gema tersembunyi untuk layar.
    pub fn cancel(&mut self) -> Vec<u8> {
        let flushed = self.flush_hidden();
        self.nonce = None;
        self.capture = None;
        self.carry.clear();
        flushed
    }

    pub fn waiting(&self) -> bool {
        self.nonce.is_some()
    }

    pub fn last_output(&self) -> Instant {
        self.last_output
    }

    /// Tampilkan gema asli yang sedang disembunyikan (pengguna mengetik, penanda tidak datang, buffer penuh).
    pub fn flush_hidden(&mut self) -> Vec<u8> {
        self.hide.take().map(|h| h.buf).unwrap_or_default()
    }

    /// Gema disembunyikan terlalu lama (shell bukan POSIX / penanda tidak pernah datang).
    pub fn hidden_stale(&self, now: Instant) -> bool {
        self.hide
            .as_ref()
            .is_some_and(|h| now.duration_since(h.since) >= HIDE_TIMEOUT)
    }

    /// Proses satu potongan output. Hasil: byte yang diteruskan ke layar, dan hasil perintah bila penanda D datang.
    pub fn feed(&mut self, data: &[u8]) -> (Vec<u8>, Option<Done>) {
        self.last_output = Instant::now();
        self.tail.extend_from_slice(data);
        if self.tail.len() > TAIL_MAX {
            self.tail.drain(..self.tail.len() - TAIL_KEEP);
        }
        let Some(nonce) = self.nonce.clone() else {
            return (data.to_vec(), None);
        };

        // Cari penanda di (sisa potongan sebelumnya + potongan ini)
        let base = self.carry.len();
        let mut scan = std::mem::take(&mut self.carry);
        scan.extend_from_slice(data);
        let mut c_end: Option<usize> = None; // posisi di `data` tepat setelah penanda C
        let mut c_start: usize = 0; // posisi awal penanda C di `scan` (bisa di sisa potongan sebelumnya)
        let mut d: Option<(usize, Option<i32>)> = None; // posisi di `scan` awal penanda D + kode keluar
        let mut i = 0;
        loop {
            let Some(off) = find(&scan[i..], MARK) else {
                // Ujung potongan bisa berisi awal penanda ("\x1b]13"): simpan untuk potongan berikutnya
                let from = scan.len().saturating_sub(MARK.len() - 1).max(i);
                if let Some(e) = (from..scan.len()).find(|&k| MARK.starts_with(&scan[k..])) {
                    self.carry = scan[e..].to_vec();
                }
                break;
            };
            let start = i + off;
            let body = start + MARK.len();
            let Some((len, term)) = terminator(&scan[body..]) else {
                // Belum lengkap: simpan untuk potongan berikutnya
                if scan.len() - start <= CARRY_MAX {
                    self.carry = scan[start..].to_vec();
                }
                break;
            };
            let payload = String::from_utf8_lossy(&scan[body..body + len]).into_owned();
            let end = body + len + term;
            let p: Vec<&str> = payload.split(';').collect();
            let in_data = |pos: usize| pos.saturating_sub(base);
            if p.first() == Some(&"C") && p.get(1) == Some(&nonce.as_str()) && d.is_none() {
                c_end = Some(in_data(end));
                c_start = start;
                self.capture = Some(Vec::new());
                self.capture_cut = false;
            } else if p.first() == Some(&"D") && p.get(2) == Some(&nonce.as_str()) {
                d = Some((start, p.get(1).and_then(|c| c.parse().ok())));
                break;
            }
            i = end;
        }

        // Tangkap output antara C dan D
        if self.capture.is_some() {
            let from = c_end.unwrap_or(0).min(data.len());
            let to = d
                .map_or(data.len(), |(p, _)| p.saturating_sub(base))
                .min(data.len())
                .max(from);
            let cap = self.capture.as_mut().unwrap();
            cap.extend_from_slice(&data[from..to]);
            // Penanda D yang mulai di potongan sebelumnya: awalnya sudah ikut tertangkap, buang lagi
            if let Some((p, _)) = d.filter(|(p, _)| *p < base) {
                let k = (base - p).min(cap.len());
                cap.truncate(cap.len() - k);
            }
            if cap.len() > CAPTURE_MAX {
                cap.drain(..cap.len() - CAPTURE_MAX / 2);
                self.capture_cut = true;
            }
        }

        // Gema tersembunyi: semua output sejak mengetik sampai penanda C adalah gema baris pembungkus
        let mut out = Vec::new();
        if let Some(h) = self.hide.as_mut() {
            match c_end {
                Some(_) => {
                    // Gema berakhir di awal penanda C. Bila penanda mulai di potongan sebelumnya, awalnya sudah ada
                    // di ujung buffer gema dan harus dikembalikan ke layar.
                    let mut rest = Vec::new();
                    if c_start >= base {
                        h.buf.extend_from_slice(&data[..c_start - base]);
                        rest.extend_from_slice(&data[c_start - base..]);
                    } else {
                        let k = (base - c_start).min(h.buf.len());
                        rest = h.buf.split_off(h.buf.len() - k);
                        rest.extend_from_slice(data);
                    }
                    let h = self.hide.take().unwrap();
                    out.extend(replace_echo(&h.buf, &h.show, &h.note));
                    out.extend(rest);
                }
                None => {
                    h.buf.extend_from_slice(data);
                    if h.buf.len() > HIDE_MAX {
                        out = self.flush_hidden();
                    }
                }
            }
        } else {
            out.extend_from_slice(data);
        }

        let done = d.map(|(_, exit)| {
            let raw = self.capture.take().unwrap_or_default();
            let truncated = self.capture_cut || c_end.is_none() && raw.is_empty();
            self.nonce = None;
            self.carry.clear();
            Done {
                nonce,
                exit,
                text: render(&raw),
                truncated,
            }
        });
        (out, done)
    }

    /// N baris terakhir layar (dirender, tanpa ANSI; belum disaring rahasia).
    pub fn tail_text(&self, lines: usize) -> String {
        let text = render(&self.tail);
        let all: Vec<&str> = text.split('\n').collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }

    /// Baris terakhir yang tidak kosong.
    pub fn last_line(&self) -> String {
        render(&self.tail)
            .split('\n')
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_string()
    }

    pub fn clear_tail(&mut self) {
        self.tail.clear();
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Panjang isi OSC sampai terminator BEL atau ST (`ESC \`), dan panjang terminatornya.
fn terminator(s: &[u8]) -> Option<(usize, usize)> {
    for (i, b) in s.iter().enumerate() {
        match b {
            0x07 => return Some((i, 1)),
            0x1b if s.get(i + 1) == Some(&b'\\') => return Some((i, 2)),
            0x1b => return None,
            _ => {}
        }
    }
    None
}

/// Ganti gema baris pembungkus dengan perintah yang disetujui + catatan redup. Mode terminal yang diubah shell di
/// sela gema (mis. bracketed paste `?2004l`) tetap diteruskan.
fn replace_echo(echo: &[u8], show: &str, note: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = find(&echo[i..], b"\x1b[?") {
        let s = i + off;
        let mut j = s + 3;
        while j < echo.len() && (echo[j].is_ascii_digit() || echo[j] == b';') {
            j += 1;
        }
        if j < echo.len() && (echo[j] == b'h' || echo[j] == b'l') {
            out.extend_from_slice(&echo[s..=j]);
        }
        i = j.max(s + 1);
    }
    let mut line = show.split('\n').collect::<Vec<_>>().join("\r\n> ");
    if !note.is_empty() {
        if !line.is_empty() {
            line.push_str("  ");
        }
        line.push_str(&format!("\x1b[2m# {note}\x1b[22m"));
    }
    out.extend_from_slice(line.as_bytes());
    out.extend_from_slice(b"\r\n");
    out
}

/// Render output terminal menjadi teks: buang urutan escape, `\r` kembali ke awal baris (menimpa), backspace mundur.
pub fn render(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    let mut lines: Vec<String> = Vec::new();
    let mut cur: Vec<char> = Vec::new();
    let mut col = 0usize;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => match it.next() {
                Some('[') => {
                    for x in it.by_ref() {
                        if ('\x40'..='\x7e').contains(&x) {
                            break;
                        }
                    }
                }
                Some(']') | Some('P') | Some('X') | Some('^') | Some('_') => {
                    while let Some(x) = it.next() {
                        if x == '\x07' {
                            break;
                        }
                        if x == '\x1b' {
                            it.next_if_eq(&'\\');
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' => {
                lines.push(cur.iter().collect::<String>().trim_end().to_string());
                cur.clear();
                col = 0;
            }
            '\r' => col = 0,
            '\x08' => col = col.saturating_sub(1),
            '\t' => {
                cur.truncate(col);
                cur.push('\t');
                col = cur.len();
            }
            c if c.is_control() => {}
            c => {
                if col < cur.len() {
                    cur[col] = c;
                } else {
                    cur.push(c);
                }
                col += 1;
            }
        }
    }
    lines.push(cur.iter().collect::<String>().trim_end().to_string());
    while lines.len() > 1 && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    while lines.first().is_some_and(String::is_empty) && lines.len() > 1 {
        lines.remove(0);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: &str = "abc123def456";

    fn c(n: &str) -> String {
        format!("\x1b]133;C;{n}\x07")
    }
    fn d(code: i32, n: &str) -> String {
        format!("\x1b]133;D;{code};{n}\x07")
    }

    #[test]
    fn hasil_antara_penanda_c_dan_d() {
        let mut s = AgentStream::new();
        s.expect(N, "", "");
        let (out, done) =
            s.feed(format!("gema\r\n{}baris 1\r\nbaris 2\r\n{}$ ", c(N), d(0, N)).as_bytes());
        let done = done.unwrap();
        assert_eq!(done.exit, Some(0));
        assert_eq!(done.text, "baris 1\nbaris 2");
        assert!(!done.truncated);
        assert!(
            String::from_utf8_lossy(&out).contains("baris 1"),
            "tanpa penyembunyi semua diteruskan"
        );
        assert!(!s.waiting());
    }

    #[test]
    fn penanda_terpotong_di_antara_potongan_dan_kode_keluar() {
        let mut s = AgentStream::new();
        s.expect(N, "", "");
        let all = format!("{}hasil\r\n{}", c(N), d(127, N));
        let bytes = all.as_bytes();
        let mut done = None;
        for chunk in bytes.chunks(3) {
            let (_, dn) = s.feed(chunk);
            if dn.is_some() {
                done = dn;
            }
        }
        let done = done.expect("penanda D harus terdeteksi walau terpotong");
        assert_eq!(done.exit, Some(127));
        assert_eq!(done.text, "hasil");
    }

    #[test]
    fn nonce_lain_diabaikan() {
        let mut s = AgentStream::new();
        s.expect(N, "", "");
        // Output server yang mencetak penanda palsu (mis. cat berkas berisi OSC 133)
        let (_, done) =
            s.feed(format!("{}{}{}", c(N), d(0, "palsu"), d(0, "000000000000")).as_bytes());
        assert!(done.is_none());
        assert!(s.waiting());
        let (_, done) = s.feed(d(3, N).as_bytes());
        assert_eq!(done.unwrap().exit, Some(3));
    }

    #[test]
    fn tanpa_nonce_tidak_ada_yang_ditangkap() {
        let mut s = AgentStream::new();
        let (out, done) = s.feed(format!("{}x{}", c(N), d(0, N)).as_bytes());
        assert!(done.is_none());
        assert_eq!(out.len(), c(N).len() + 1 + d(0, N).len());
    }

    #[test]
    fn gema_disembunyikan_diganti_perintah_dan_catatan() {
        let mut s = AgentStream::new();
        s.expect(N, "df -h", "Claude Code");
        let echo = format!(" printf '\\033]133;C;{N}\\007'; {{ df -h\r\n}} ; printf ...\r\n");
        let (out, _) = s.feed(format!("\x1b[?2004l{echo}").as_bytes());
        assert!(out.is_empty(), "gema ditahan sampai penanda C");
        let (out, done) = s.feed(format!("{}Filesystem\r\n{}", c(N), d(0, N)).as_bytes());
        let o = String::from_utf8_lossy(&out);
        assert!(
            o.starts_with("\x1b[?2004ldf -h  \x1b[2m# Claude Code\x1b[22m\r\n"),
            "{o:?}"
        );
        assert!(!o.contains("printf"), "gema pembungkus tidak tampil");
        assert!(o.contains("Filesystem"));
        assert_eq!(done.unwrap().text, "Filesystem");
    }

    #[test]
    fn gema_tersembunyi_sama_walau_dipotong_kecil() {
        let all = format!("\x1b[?2004l printf gema\r\n{}hasil\r\n{}$ ", c(N), d(0, N));
        let whole = {
            let mut s = AgentStream::new();
            s.expect(N, "ls", "agen");
            s.feed(all.as_bytes()).0
        };
        for size in [1, 2, 3, 5, 7] {
            let mut s = AgentStream::new();
            s.expect(N, "ls", "agen");
            let mut out = Vec::new();
            let mut done = None;
            for chunk in all.as_bytes().chunks(size) {
                let (o, dn) = s.feed(chunk);
                out.extend(o);
                done = done.or(dn);
            }
            assert_eq!(
                String::from_utf8_lossy(&out),
                String::from_utf8_lossy(&whole),
                "potongan {size}"
            );
            assert_eq!(done.unwrap().text, "hasil", "potongan {size}");
        }
    }

    #[test]
    fn perintah_multibaris_ditampilkan_dengan_awalan() {
        let r = replace_echo(b"", "echo a\necho b", "");
        assert_eq!(String::from_utf8_lossy(&r), "echo a\r\n> echo b\r\n");
    }

    #[test]
    fn gema_dilepas_bila_penanda_tidak_datang_atau_buffer_penuh() {
        let mut s = AgentStream::new();
        s.expect(N, "ls", "agen");
        let (out, _) = s.feed(b"PS C:\\> printf : istilah tidak dikenal");
        assert!(out.is_empty());
        assert!(!s.hidden_stale(Instant::now()));
        assert!(s.hidden_stale(Instant::now() + HIDE_TIMEOUT));
        assert_eq!(s.flush_hidden(), b"PS C:\\> printf : istilah tidak dikenal");
        let mut s = AgentStream::new();
        s.expect(N, "ls", "agen");
        let (out, _) = s.feed(&vec![b'x'; HIDE_MAX + 1]);
        assert_eq!(out.len(), HIDE_MAX + 1, "buffer penuh → dilepas");
        // Ganti nonce/batal juga melepas gema
        let mut s = AgentStream::new();
        s.expect(N, "ls", "agen");
        s.feed(b"gema");
        assert_eq!(s.cancel(), b"gema");
        assert!(!s.waiting());
    }

    #[test]
    fn render_menimpa_baris_dan_membuang_escape() {
        assert_eq!(
            render(b"unduh 10%\runduh 99%\runduh 100%\r\nselesai"),
            "unduh 100%\nselesai"
        );
        assert_eq!(
            render(b"\x1b[1;31mmerah\x1b[0m \x1b]0;judul\x07ok"),
            "merah ok"
        );
        assert_eq!(render(b"abc\rX"), "Xbc");
        assert_eq!(render(b"ab\x08c"), "ac");
        assert_eq!(render("héllo ✓\r\n\r\n".as_bytes()), "héllo ✓");
    }

    #[test]
    fn ekor_layar_dan_baris_terakhir() {
        let mut s = AgentStream::new();
        s.feed(b"satu\r\ndua\r\nbudi@web:~$ ");
        assert_eq!(s.last_line(), "budi@web:~$");
        assert_eq!(s.tail_text(2), "dua\nbudi@web:~$");
        s.feed(&vec![b'z'; TAIL_MAX]);
        assert!(s.tail.len() <= TAIL_MAX);
    }

    #[test]
    fn output_besar_dipotong_dan_ditandai() {
        let mut s = AgentStream::new();
        s.expect(N, "", "");
        s.feed(c(N).as_bytes());
        for _ in 0..20 {
            s.feed(&vec![b'a'; 64 * 1024]);
        }
        let (_, done) = s.feed(d(0, N).as_bytes());
        let done = done.unwrap();
        assert!(done.truncated);
        assert!(done.text.len() <= CAPTURE_MAX);
    }
}
