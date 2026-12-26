//! Audit log terenkripsi & berantai (docs/RANCANGAN.md §3.4, §8.4).
//!
//! Satu file per bulan (`audit-YYYY-MM.log`), satu baris per kejadian:
//! `hex(nonce || ciphertext)`, dienkripsi XChaCha20-Poly1305 dengan `audit_key` dari vault.
//! AAD tiap baris = SHA-256(baris sebelumnya); baris pertama memakai SHA-256 dari nama file.
//! Akibatnya baris yang diubah, dihapus, disisipkan, atau ditukar urutannya gagal diverifikasi.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::CoreError;
use crate::crypto::{hex, open_with_aad, seal_with_aad, unhex};
use crate::model::now_ms;

/// Batas panjang `detail` (mis. isi query SQL) yang dicatat.
const MAX_DETAIL: usize = 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Nomor urut di dalam file bulanannya (mulai 1).
    pub seq: u64,
    /// Epoch milidetik (UTC).
    pub ts: i64,
    pub device: String,
    /// mis. `ssh.connect`, `sftp.download`, `db.query`, `vault.password_changed`
    pub kind: String,
    /// mis. `root@10.0.0.5:22`
    pub target: String,
    pub detail: String,
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuditReport {
    pub entries: Vec<AuditEntry>,
    /// `true` bila semua file dalam rentang lolos verifikasi rantai.
    pub verified: bool,
    /// Uraian masalah integritas (file/baris yang gagal diverifikasi).
    pub problems: Vec<String>,
}

struct Sink {
    /// Milik pemasangan yang mana, lihat [`uninstall`].
    token: u64,
    dir: PathBuf,
    key: Zeroizing<[u8; 32]>,
    device: String,
    /// (nama file, hash baris terakhir, seq terakhir)
    tail: Option<(String, [u8; 32], u64)>,
    /// Tes berjalan paralel: hanya thread yang memasang sink yang menulis ke sana.
    #[cfg(test)]
    owner: std::thread::ThreadId,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

pub(crate) fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "perangkat".into())
}

/// Aktifkan audit log ke `dir` dengan kunci dari vault. Hapus file lebih tua dari `retention_months`.
/// Mengembalikan penanda untuk [`uninstall`].
pub(crate) fn install(
    dir: PathBuf,
    key: [u8; 32],
    retention_months: u32,
) -> Result<u64, CoreError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    fs::create_dir_all(&dir)?;
    if retention_months > 0 {
        prune(&dir, retention_months);
    }
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    *SINK.lock().unwrap() = Some(Sink {
        token,
        dir,
        key: Zeroizing::new(key),
        device: device_name(),
        tail: None,
        #[cfg(test)]
        owner: std::thread::current().id(),
    });
    Ok(token)
}

/// Matikan audit log yang dipasang dengan penanda itu. Vault lama yang baru benar-benar dilepas setelah vault dibuka lagi
/// (tugasnya masih berjalan saat dikunci) tidak boleh ikut mematikan log vault yang baru.
pub(crate) fn uninstall(token: u64) {
    let mut sink = SINK.lock().unwrap();
    if sink.as_ref().is_some_and(|s| s.token == token) {
        *sink = None;
    }
}

/// Catat satu kejadian. Tidak melakukan apa-apa bila audit belum diaktifkan; kegagalan tulis
/// tidak menggagalkan operasi utama (tetapi dilaporkan ke stderr).
pub fn record(kind: &str, target: &str, detail: &str, ok: bool) {
    let mut guard = SINK.lock().unwrap();
    let Some(sink) = guard.as_mut() else { return };
    #[cfg(test)]
    if sink.owner != std::thread::current().id() {
        return;
    }
    if let Err(e) = append(sink, kind, target, detail, ok) {
        eprintln!("goshell audit: gagal menulis log: {e}");
    }
}

fn truncate(s: &str) -> String {
    if s.chars().count() <= MAX_DETAIL {
        return s.to_string();
    }
    let mut t: String = s.chars().take(MAX_DETAIL).collect();
    t.push('…');
    t
}

fn first_aad(file_name: &str) -> [u8; 32] {
    Sha256::digest(format!("goshell-audit-v1:{file_name}").as_bytes()).into()
}

fn line_hash(line: &str) -> [u8; 32] {
    Sha256::digest(line.trim_end().as_bytes()).into()
}

fn append(
    sink: &mut Sink,
    kind: &str,
    target: &str,
    detail: &str,
    ok: bool,
) -> Result<(), CoreError> {
    let ts = now_ms();
    let name = file_name_for(ts);
    let path = sink.dir.join(&name);

    // Muat ujung rantai bila berganti file (atau pertama kali)
    if sink.tail.as_ref().map(|t| t.0 != name).unwrap_or(true) {
        let (prev, seq) = match fs::read_to_string(&path) {
            Ok(text) => {
                let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                match lines.last() {
                    Some(last) => (line_hash(last), lines.len() as u64),
                    None => (first_aad(&name), 0),
                }
            }
            Err(_) => (first_aad(&name), 0),
        };
        sink.tail = Some((name.clone(), prev, seq));
    }
    let (_, prev, seq) = sink.tail.as_ref().unwrap();
    let entry = AuditEntry {
        seq: seq + 1,
        ts,
        device: sink.device.clone(),
        kind: kind.to_string(),
        target: truncate(target),
        detail: truncate(detail),
        ok,
    };
    let plain = serde_json::to_vec(&entry)?;
    let line = hex(&seal_with_aad(&sink.key, prev, &plain));
    let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
    f.write_all(line.as_bytes())?;
    f.write_all(b"\n")?;
    sink.tail = Some((name, line_hash(&line), entry.seq));
    Ok(())
}

/// Baca & verifikasi semua entri dalam rentang waktu `[from_ms, to_ms]`.
pub(crate) fn read(
    dir: &Path,
    key: &[u8; 32],
    from_ms: i64,
    to_ms: i64,
) -> Result<AuditReport, CoreError> {
    let mut files: Vec<String> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| parse_file_month(n).is_some())
            .collect(),
        Err(_) => vec![],
    };
    files.sort();
    let (from_m, to_m) = (month_index(from_ms), month_index(to_ms));
    let mut report = AuditReport {
        entries: vec![],
        verified: true,
        problems: vec![],
    };
    for name in files {
        let m = parse_file_month(&name).unwrap();
        if m < from_m || m > to_m {
            continue;
        }
        let text = fs::read_to_string(dir.join(&name))?;
        let mut prev = first_aad(&name);
        let mut expect_seq = 1u64;
        for (i, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            let decoded = unhex(line.trim()).and_then(|b| open_with_aad(key, &prev, &b));
            match decoded.and_then(|p| serde_json::from_slice::<AuditEntry>(&p).ok()) {
                Some(e) => {
                    if e.seq != expect_seq {
                        report.verified = false;
                        report.problems.push(format!(
                            "{name} baris {}: nomor urut {} (diharapkan {expect_seq})",
                            i + 1,
                            e.seq
                        ));
                    }
                    expect_seq = e.seq + 1;
                    if e.ts >= from_ms && e.ts <= to_ms {
                        report.entries.push(e);
                    }
                }
                None => {
                    report.verified = false;
                    report.problems.push(format!(
                        "{name} baris {}: gagal diverifikasi (diubah, dihapus, disisipkan, atau kunci berbeda)",
                        i + 1
                    ));
                    expect_seq += 1;
                }
            }
            prev = line_hash(line);
        }
    }
    report.entries.sort_by_key(|e| e.ts);
    Ok(report)
}

/// Tulis laporan ke CSV (UTF-8 dengan BOM agar langsung terbaca Excel). Mengembalikan jumlah baris.
pub(crate) fn write_csv(report: &AuditReport, path: &Path) -> Result<u32, CoreError> {
    let mut out = String::from("\u{feff}waktu_utc,perangkat,jenis,target,detail,hasil\r\n");
    for e in &report.entries {
        let row = [
            iso_utc(e.ts),
            e.device.clone(),
            e.kind.clone(),
            e.target.clone(),
            e.detail.clone(),
            if e.ok {
                "berhasil".into()
            } else {
                "gagal".into()
            },
        ];
        out += &row
            .iter()
            .map(|f| csv_field(f))
            .collect::<Vec<_>>()
            .join(",");
        out += "\r\n";
    }
    if !report.verified {
        out += &csv_field(&format!(
            "PERINGATAN INTEGRITAS: {}",
            report.problems.join(" | ")
        ));
        out += "\r\n";
    }
    write_private_atomic(path, out.as_bytes())?;
    Ok(report.entries.len() as u32)
}

/// Tulis berkas secara atomik dengan standar yang sama seperti penyimpanan vault: berkas sementara bernama unik
/// (`<nama>.<uuid>.tmp` di folder yang sama, dibuat `create_new`), izin 0600 di Unix sejak dibuat, `sync_all`,
/// lalu rename. Bila gagal, berkas sementara dihapus. Berkas tujuan lama diganti seluruhnya (izinnya ikut menjadi 0600).
pub(crate) fn write_private_atomic(path: &Path, data: &[u8]) -> Result<(), CoreError> {
    let name = path
        .file_name()
        .ok_or_else(|| CoreError::Invalid {
            msg: "path berkas tidak valid".into(),
        })?
        .to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    let written = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Kutip field CSV dan cegah formula injection (=, +, -, @ di awal sel).
fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    format!("\"{}\"", s.replace('"', "\"\""))
}

// ---- Tanggal tanpa dependensi (UTC) ----

/// (tahun, bulan, hari) dari jumlah hari sejak 1970-01-01 (algoritma Howard Hinnant).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn ymd(ts_ms: i64) -> (i64, u32, u32) {
    civil_from_days(ts_ms.div_euclid(86_400_000))
}

pub(crate) fn iso_utc(ts_ms: i64) -> String {
    let (y, m, d) = ymd(ts_ms);
    let secs = ts_ms.div_euclid(1000).rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

fn month_index(ts_ms: i64) -> i64 {
    let (y, m, _) = ymd(ts_ms);
    y * 12 + m as i64 - 1
}

fn file_name_for(ts_ms: i64) -> String {
    let (y, m, _) = ymd(ts_ms);
    format!("audit-{y:04}-{m:02}.log")
}

fn parse_file_month(name: &str) -> Option<i64> {
    let rest = name.strip_prefix("audit-")?.strip_suffix(".log")?;
    let (y, m) = rest.split_once('-')?;
    let (y, m): (i64, i64) = (y.parse().ok()?, m.parse().ok()?);
    (y.to_string().len() == 4 && (1..=12).contains(&m)).then_some(y * 12 + m - 1)
}

fn prune(dir: &Path, retention_months: u32) {
    let keep_from = month_index(now_ms()) - retention_months as i64 + 1;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().into_owned();
            if parse_file_month(&name).is_some_and(|m| m < keep_from) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// Tes yang memasang sink global harus berjalan bergantian.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_763_700_000_000), "2025-11-21T04:40:00Z");
        assert_eq!(iso_utc(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(file_name_for(1_763_700_000_000), "audit-2025-11.log");
        assert_eq!(parse_file_month("audit-2025-11.log"), Some(2025 * 12 + 10));
        assert_eq!(parse_file_month("audit-2025-13.log"), None);
    }

    /// Ekspor (CSV audit, known_hosts) memakai standar simpan vault: nama sementara unik, tanpa sisa, 0600 di Unix.
    #[test]
    fn tulis_atomik_privat() {
        let dir = std::env::temp_dir().join(format!("goshell-atomic-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let sisa = || {
            fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
                .count()
        };
        let f = dir.join("ekspor.csv");
        fs::write(&f, "lama").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        }
        // Berkas lain dengan nama dasar sama tidak bentrok (dulu keduanya memakai `ekspor.tmp`)
        let g = dir.join("ekspor.txt");
        write_private_atomic(&f, b"baru").unwrap();
        write_private_atomic(&g, b"lain").unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "baru");
        assert_eq!(fs::read_to_string(&g).unwrap(), "lain");
        assert_eq!(sisa(), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&f), 0o600, "berkas lama 0644 diganti menjadi 0600");
            assert_eq!(mode(&g), 0o600);
        }
        // Rename gagal (tujuan berupa folder) → galat, berkas sementara dihapus
        let blok = dir.join("folder");
        fs::create_dir(&blok).unwrap();
        fs::write(blok.join("isi"), "x").unwrap();
        assert!(write_private_atomic(&blok, b"data").is_err());
        assert_eq!(sisa(), 0);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn csv_escaping() {
        assert_eq!(csv_field("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_field("=cmd|' /C calc'!A0"), "\"'=cmd|' /C calc'!A0\"");
    }

    #[test]
    fn chain_detects_tampering() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("goshell-audit-{}", uuid::Uuid::new_v4()));
        let key = [9u8; 32];
        let token = install(dir.clone(), key, 12).unwrap();
        for i in 0..5 {
            record("db.query", "root@db:5432", &format!("SELECT {i}"), true);
        }
        record("sftp.download", "root@srv:22", &"x".repeat(5000), false);
        uninstall(token + 1000); // penanda lain: log tetap terpasang
        assert!(SINK.lock().unwrap().is_some());
        uninstall(token);
        record("tidak.tercatat", "", "", true);

        let r = read(&dir, &key, 0, i64::MAX).unwrap();
        assert!(r.verified, "{:?}", r.problems);
        assert_eq!(r.entries.len(), 6);
        assert_eq!(r.entries[0].seq, 1);
        assert_eq!(r.entries[5].detail.chars().count(), MAX_DETAIL + 1);

        // Kunci lain: tidak terbaca
        assert!(!read(&dir, &[1u8; 32], 0, i64::MAX).unwrap().verified);

        // Hapus baris ke-3 → baris berikutnya gagal diverifikasi
        let f = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let lines: Vec<String> = fs::read_to_string(&f)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let mut tampered = lines.clone();
        tampered.remove(2);
        fs::write(&f, tampered.join("\n") + "\n").unwrap();
        let r = read(&dir, &key, 0, i64::MAX).unwrap();
        assert!(!r.verified);
        assert!(r.problems[0].contains("baris 3"), "{:?}", r.problems);

        // Tukar urutan dua baris → gagal
        let mut swapped = lines.clone();
        swapped.swap(1, 2);
        fs::write(&f, swapped.join("\n") + "\n").unwrap();
        assert!(!read(&dir, &key, 0, i64::MAX).unwrap().verified);

        // CSV
        fs::write(&f, lines.join("\n") + "\n").unwrap();
        let r = read(&dir, &key, 0, i64::MAX).unwrap();
        let csv = dir.join("ekspor.csv");
        assert_eq!(write_csv(&r, &csv).unwrap(), 6);
        let text = fs::read_to_string(&csv).unwrap();
        assert!(text.starts_with("\u{feff}waktu_utc,"));
        assert!(text.contains("\"SELECT 4\""));
        fs::remove_dir_all(dir).ok();
    }
}
