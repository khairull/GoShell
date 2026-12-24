//! Mengenali balasan otomatis xterm.js (posisi kursor, DA, DECRPM, fokus, warna) di antara input terminal.
//! Diputuskan dari isinya di sisi Rust, bukan dari penanda frontend, sehingga ketikan biasa tidak bisa lolos.
use regex::bytes::Regex;
use std::sync::OnceLock;

/// Pola harus sama dengan `autoReply` di `src/lib/terminal.ts`. Hanya bentuk yang memang dikirim xterm.js.
/// Shift+F3 (`ESC[1;2R`) tidak dapat dibedakan dari laporan posisi kursor, jadi ikut dianggap balasan.
fn pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?-u)\A(?:",
            r"\x1b\[(?:0n|\??[0-9]+;[0-9]+R|[?>=]?[0-9;]*c|[IO]|\??[0-9;]+\$y|[0-9]+(?:;[0-9]+)*t)",
            r"|\x1b\](?:4;[0-9]+|1[0-2]);rgb:[0-9a-fA-F/]+(?:\x07|\x1b\\)",
            r#"|\x1bP[01]\$r[0-9;]*[ "]?[A-Za-z]?\x1b\\"#,
            r")+\z"
        ))
        .unwrap()
    })
}

/// `true` bila seluruh potongan input hanya berisi balasan otomatis terminal.
pub fn is_auto_reply(input: &[u8]) -> bool {
    input.first() == Some(&0x1b) && pattern().is_match(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balasan_otomatis_dikenali() {
        for s in [
            "\x1b[0n",
            "\x1b[12;34R",
            "\x1b[?12;34R",
            "\x1b[?1;2c",
            "\x1b[>0;276;0c",
            "\x1b[I",
            "\x1b[O",
            "\x1b[?25;1$y",
            "\x1b[4;2$y",
            "\x1b[8;24;80t",
            "\x1b]11;rgb:0000/0000/0000\x1b\\",
            "\x1b]4;1;rgb:ffff/0000/0000\x07",
            "\x1bP1$r0m\x1b\\",
            "\x1bP1$r2 q\x1b\\",
            "\x1bP1$r61;1\"p\x1b\\",
            "\x1bP0$r\x1b\\",
            "\x1b[I\x1b[1;1R",
        ] {
            assert!(is_auto_reply(s.as_bytes()), "{s:?}");
        }
    }

    #[test]
    fn ketikan_tidak_lolos_sebagai_balasan() {
        for s in [
            "",
            "l",
            "\r",
            "\x03",
            "\x1b",
            "y\r",
            "\x1b[A",
            "\x1bOP",
            "\x1b[3~",
            "\x1b[200~ls\x1b[201~",
            "\x1b[0n\r",
            "\x1b[0n\n",
            "\x1b[I\x03",
            "ls\x1b[12;34R",
            "\x1b[12;34Rls",
            "\x1b]0;rm -rf /\x07",
            "\x1b]11;rgb:00\rls\r\x07",
            "\x1bPrm -rf /\r\x1b\\",
            "\x1bP1$rls\r\x1b\\",
        ] {
            assert!(!is_auto_reply(s.as_bytes()), "{s:?}");
        }
        assert!(!is_auto_reply(b"\x1b[0n\xff"));
    }
}
