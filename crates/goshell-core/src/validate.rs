//! Validasi data host sebelum disimpan atau dipakai sebagai argumen `ssh.exe`.
//!
//! Mencegah argument injection (`-oProxyCommand=...` sebagai hostname) dan injeksi perintah lewat
//! `ProxyCommand`. Lihat docs/RANCANGAN.md §7 #4–#5.

use crate::CoreError;
use crate::model::{Host, HostProxy};

fn invalid(msg: impl Into<String>) -> CoreError {
    CoreError::Invalid { msg: msg.into() }
}

/// Hostname / alamat IP: huruf, angka, `.`, `-`, `_`, `:` (IPv6), `%` (zone id), `[` `]`.
/// Tidak boleh diawali `-`, maksimal 253 karakter.
pub fn check_hostname(what: &str, h: &str) -> Result<(), CoreError> {
    let h = h.trim();
    if h.is_empty() {
        return Err(invalid(format!("{what} kosong")));
    }
    if h.len() > 253 {
        return Err(invalid(format!("{what} terlalu panjang")));
    }
    if h.starts_with('-') {
        return Err(invalid(format!("{what} tidak boleh diawali tanda '-'")));
    }
    if let Some(c) = h
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || ".-_:%[]".contains(*c)))
    {
        return Err(invalid(format!(
            "{what} mengandung karakter tidak valid: {c:?}"
        )));
    }
    Ok(())
}

/// URI koneksi (mis. `mongodb+srv://…`): satu baris tanpa spasi.
pub fn check_uri(what: &str, uri: &str) -> Result<(), CoreError> {
    if uri.len() > 2048 {
        return Err(invalid(format!("{what} terlalu panjang")));
    }
    if uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(invalid(format!(
            "{what} mengandung spasi atau karakter kontrol"
        )));
    }
    Ok(())
}

/// Username SSH: tidak boleh kosong-diawali `-`, tanpa spasi/karakter kontrol/karakter shell.
/// `@` dan `\` diizinkan (akun domain seperti `user@corp.local` atau `CORP\user`).
pub fn check_username(u: &str) -> Result<(), CoreError> {
    if u.is_empty() {
        return Ok(()); // boleh kosong: ssh memakai user lokal
    }
    if u.len() > 256 {
        return Err(invalid("username terlalu panjang"));
    }
    if u.starts_with('-') {
        return Err(invalid("username tidak boleh diawali tanda '-'"));
    }
    if let Some(c) = u
        .chars()
        .find(|c| c.is_control() || c.is_whitespace() || "'\"`$;&|<>(){}*?!,%".contains(*c))
    {
        return Err(invalid(format!(
            "username mengandung karakter tidak valid: {c:?}"
        )));
    }
    Ok(())
}

pub fn check_proxy(p: &HostProxy) -> Result<(), CoreError> {
    check_hostname("host proxy", &p.host)?;
    if p.port == 0 {
        return Err(invalid("port proxy tidak valid"));
    }
    if let Some(u) = p.username.as_deref().filter(|u| !u.is_empty()) {
        if u.len() > 255 || u.chars().any(|c| c.is_control()) {
            return Err(invalid("username proxy tidak valid"));
        }
    }
    Ok(())
}

/// Nama variabel environment untuk `SetEnv`: huruf, angka, `_`, tidak diawali angka.
fn check_env_name(n: &str) -> Result<(), CoreError> {
    let ok = !n.is_empty()
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(invalid(format!(
            "nama variabel environment tidak valid: {n:?}"
        )))
    }
}

/// Validasi lengkap satu host. Dipanggil core saat menyimpan dan app sebelum menjalankan ssh.

pub fn validate_host(host: Host) -> Result<(), CoreError> {
    check_hostname("hostname", &host.hostname)?;
    check_username(&host.username)?;
    if host.port == 0 {
        return Err(invalid("port tidak valid"));
    }
    if let Some(p) = &host.proxy {
        if !p.host.trim().is_empty() {
            check_proxy(p)?;
        }
    }
    for e in host.env.iter().filter(|e| !e.name.is_empty()) {
        check_env_name(&e.name)?;
        if e.value.chars().any(|c| c.is_control()) {
            return Err(invalid(format!(
                "nilai variabel {} mengandung karakter kontrol",
                e.name
            )));
        }
    }
    if let Some(icon) = host.icon.as_deref() {
        check_icon(icon)?;
    }
    if host
        .os
        .as_deref()
        .is_some_and(|o| o.chars().count() > 120 || o.chars().any(|c| c.is_control()))
    {
        return Err(invalid("nama OS tidak valid"));
    }
    Ok(())
}

/// Ikon host: nilai yang dikenal saja; gambar hanya data URL PNG/JPEG base64 berukuran kecil (ikut vault & sync).
fn check_icon(icon: &str) -> Result<(), CoreError> {
    match icon {
        "" | "default" | "os" => Ok(()),
        g if g.starts_with("glyph:") => {
            let code = &g[6..];
            if code.chars().count() <= 4 && !code.is_empty() {
                Ok(())
            } else {
                Err(invalid("ikon tidak valid"))
            }
        }
        i if i.starts_with("image:") => {
            let data = &i[6..];
            let ok_prefix = data.starts_with("data:image/png;base64,")
                || data.starts_with("data:image/jpeg;base64,");
            let b64 = data.split_once(',').map(|x| x.1).unwrap_or("");
            if !ok_prefix
                || b64.is_empty()
                || !b64
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
            {
                return Err(invalid("gambar ikon harus PNG/JPEG"));
            }
            if data.len() > 96 * 1024 {
                return Err(invalid("gambar ikon terlalu besar (maks. 96 KB)"));
            }
            Ok(())
        }
        _ => Err(invalid("ikon tidak valid")),
    }
}

#[cfg(test)]
mod icon_tests {
    use super::check_icon;

    #[test]
    fn icon_values() {
        for ok in [
            "",
            "default",
            "os",
            "glyph:\u{E7F8}",
            "image:data:image/png;base64,iVBORw0KGgo=",
        ] {
            assert!(check_icon(ok).is_ok(), "{ok}");
        }
        for bad in [
            "x",
            "glyph:",
            "image:https://evil/x.png",
            "image:data:image/svg+xml;base64,PHN2Zz4=",
            "image:data:image/png;base64,<script>",
        ] {
            assert!(check_icon(bad).is_err(), "{bad}");
        }
    }
}

/// Nama file dari server (SFTP) yang aman dipakai sebagai satu komponen path lokal.
/// Menolak pemisah path, `..`, nama kosong, nama perangkat Windows, dan karakter terlarang Windows.
pub fn safe_file_name(name: &str) -> Result<&str, CoreError> {
    let bad = |why: &str| {
        Err(CoreError::UnsafePath {
            name: name.to_string(),
            reason: why.to_string(),
        })
    };
    if name.is_empty() || name == "." || name == ".." {
        return bad("nama kosong atau relatif");
    }
    if name.chars().any(|c| {
        matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
    }) {
        return bad("mengandung pemisah path atau karakter terlarang");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return bad("diakhiri titik/spasi (ditafsirkan berbeda oleh Windows)");
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&stem.as_str()) {
        return bad("nama perangkat Windows");
    }
    Ok(name)
}

/// Nama lokal untuk sebuah nama dari server. Nama yang sah di Linux tetapi tidak bisa dipakai di Windows disesuaikan
/// (`log-10:30.txt` → `log-10_30.txt`); nama yang mencoba keluar dari folder tujuan tetap ditolak.
pub fn local_file_name(name: &str) -> Result<String, CoreError> {
    let refused = match safe_file_name(name) {
        Ok(n) => return Ok(n.to_string()),
        Err(e) => e,
    };
    if name.is_empty()
        || name == "."
        || name.contains(['/', '\0'])
        || name.starts_with('\\')
        || name.split('\\').any(|p| p == "..")
    {
        return Err(refused);
    }
    let mut out: String = name
        .chars()
        .map(|c| {
            if matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if out.ends_with(['.', ' ']) {
        out.pop();
        out.push('_');
    }
    if safe_file_name(&out).is_err() {
        out.insert(0, '_'); // nama perangkat: aux.c → _aux.c
    }
    safe_file_name(&out).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostnames() {
        for ok in [
            "10.0.0.1",
            "server-1.example.com",
            "fe80::1%eth0",
            "[2001:db8::1]",
            "host_name",
        ] {
            assert!(check_hostname("h", ok).is_ok(), "{ok}");
        }
        for bad in [
            "-oProxyCommand=calc",
            "a b",
            "a;b",
            "$(id)",
            "a&b",
            "",
            "x\ny",
            "a`b",
        ] {
            assert!(check_hostname("h", bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn usernames() {
        assert!(check_username("root").is_ok());
        assert!(check_username("budi@corp.local").is_ok());
        assert!(check_username("CORP\\budi").is_ok());
        for bad in ["-l", "a b", "a;b", "a$b", "a\tb"] {
            assert!(check_username(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn file_names() {
        for ok in ["laporan.txt", ".bashrc", "a b.log", "data..tar"] {
            assert!(safe_file_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "..",
            ".",
            "",
            "../x",
            "..\\x",
            "/etc/passwd",
            "C:x",
            "a/b",
            "CON",
            "nul.txt",
            "x.",
            "x ",
            "a\u{0}b",
        ] {
            assert!(safe_file_name(bad).is_err(), "{bad:?}");
        }
        for (server, local) in [
            ("laporan.txt", "laporan.txt"),
            ("log-10:30.txt", "log-10_30.txt"),
            ("a\\b", "a_b"),
            ("aux.c", "_aux.c"),
            ("x.", "x_"),
            ("...", ".._"),
            ("C:..", "C_._"),
            ("tanya?", "tanya_"),
            ("a\tb", "a_b"),
            ("cur:2,S", "cur_2,S"),
        ] {
            assert_eq!(local_file_name(server).unwrap(), local, "{server:?}");
        }
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "/etc/passwd",
            "..\\x",
            "a\\..\\..\\x",
            "\\\\server\\x",
            "a\u{0}b",
        ] {
            assert!(local_file_name(bad).is_err(), "{bad:?}");
        }
    }
}
