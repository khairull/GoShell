//! Verifikasi bahwa proses yang tersambung ke socket bridge adalah turunan proses tab Agen AI pemilik token.
//! Padanan `Agent/AgentProcessTree.cs` (Windows): token per peluncuran ikut tertulis di konfigurasi MCP (untuk
//! Antigravity: berkas global yang juga dibaca IDE-nya), jadi token saja tidak cukup sebagai bukti identitas.
//!
//! Linux: PID & UID klien dari `SO_PEERCRED` (lihat `bridge.rs`), rantai induk dari `/proc/<pid>/stat`.

use std::path::Path;

/// Isi `/proc/<pid>/stat` yang dibutuhkan: PID induk dan waktu mulai (clock tick sejak boot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub ppid: u32,
    pub start: u64,
}

/// Urai satu baris `/proc/<pid>/stat`. Nama perintah (kolom 2) bisa berisi spasi dan `)`, jadi kolom berikutnya
/// dihitung dari `)` TERAKHIR. Kolom 4 = ppid, kolom 22 = starttime.
pub fn parse_stat(line: &str) -> Option<Stat> {
    let rest = &line[line.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    // f[0] = kolom 3 (state), f[1] = kolom 4 (ppid), f[19] = kolom 22 (starttime)
    Some(Stat {
        ppid: f.get(1)?.parse().ok()?,
        start: f.get(19)?.parse().ok()?,
    })
}

fn read_stat(proc_root: &Path, pid: u32) -> Option<Stat> {
    parse_stat(&std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?)
}

/// `pid` adalah `root` sendiri atau turunannya. Rantai induk dicek dengan waktu mulai proses agar PID induk yang
/// sudah mati lalu dipakai ulang proses lain tidak dianggap induk.
pub fn is_descendant(pid: u32, root: u32) -> bool {
    is_descendant_in(Path::new("/proc"), pid, root)
}

pub(crate) fn is_descendant_in(proc_root: &Path, pid: u32, root: u32) -> bool {
    let mut cur = pid;
    let Some(mut cur_stat) = read_stat(proc_root, cur) else {
        return false;
    };
    for _ in 0..32 {
        if cur == root {
            return true;
        }
        let parent = cur_stat.ppid;
        if parent <= 1 || parent == cur {
            return false;
        }
        let Some(parent_stat) = read_stat(proc_root, parent) else {
            return false;
        };
        if parent_stat.start > cur_stat.start {
            return false;
        }
        cur = parent;
        cur_stat = parent_stat;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat_line(pid: u32, comm: &str, ppid: u32, start: u64) -> String {
        // 52 kolom seperti kernel; hanya ppid (4) dan starttime (22) yang dipakai
        let mut cols: Vec<String> = vec!["S".into(), ppid.to_string()];
        cols.extend((5..22).map(|_| "0".to_string()));
        cols.push(start.to_string());
        cols.extend((23..=52).map(|_| "0".to_string()));
        format!("{pid} ({comm}) {}", cols.join(" "))
    }

    fn fake_proc(entries: &[(u32, &str, u32, u64)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (pid, comm, ppid, start) in entries {
            let p = d.path().join(pid.to_string());
            std::fs::create_dir(&p).unwrap();
            std::fs::write(p.join("stat"), stat_line(*pid, comm, *ppid, *start)).unwrap();
        }
        d
    }

    #[test]
    fn urai_stat_dengan_nama_berisi_spasi_dan_kurung() {
        let s = parse_stat(&stat_line(42, "a) (b c", 7, 12345)).unwrap();
        assert_eq!(
            s,
            Stat {
                ppid: 7,
                start: 12345
            }
        );
        assert!(parse_stat("rusak").is_none());
        assert!(parse_stat("1 (x) S").is_none());
    }

    #[test]
    fn rantai_induk_turunan_dan_bukan() {
        // 100 tab agen → 200 claude → 300 goshell-bridge; 400 proses lain di bawah init
        let d = fake_proc(&[
            (100, "bash", 1, 10),
            (200, "claude", 100, 20),
            (300, "goshell-bridge", 200, 30),
            (400, "code", 1, 15),
        ]);
        assert!(is_descendant_in(d.path(), 300, 100));
        assert!(is_descendant_in(d.path(), 100, 100));
        assert!(!is_descendant_in(d.path(), 400, 100));
        assert!(!is_descendant_in(d.path(), 999, 100), "PID tak ada");
    }

    #[test]
    fn pid_induk_dipakai_ulang_tidak_dianggap_induk() {
        // Induk asli 100 sudah mati; PID 100 dipakai proses baru yang mulai SETELAH anak
        let d = fake_proc(&[(100, "bash", 1, 50), (300, "goshell-bridge", 100, 30)]);
        assert!(!is_descendant_in(d.path(), 300, 100));
    }

    #[test]
    fn proses_sendiri_turunan_induknya_di_proc_asli() {
        let me = std::process::id();
        let parent = read_stat(Path::new("/proc"), me).unwrap().ppid;
        assert!(is_descendant(me, me));
        assert!(is_descendant(me, parent));
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        assert!(
            !is_descendant(me, child.id()),
            "induk bukan turunan anaknya"
        );
        assert!(is_descendant(child.id(), me));
        let _ = child.kill();
        let _ = child.wait();
    }
}
