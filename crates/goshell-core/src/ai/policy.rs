//! Klasifikasi perintah agen AI (docs/RENCANA-AGEN-AI.md §7.1, §0.3 #3). Port dari `Agent/AgentPolicy.cs` +
//! `Core/CommandSafety.cs` (GoShell Windows 0.8.5) — satu sumber kebijakan untuk semua platform (§0.2).
//!
//! Klasifikasi hanya membaca TEKS perintah (best effort, §4 A3): alias/fungsi/skrip di server tidak terlihat, jadi
//! persetujuan manusia tetap pengaman utama. Bila ragu, hasilnya kelas yang lebih ketat.

use std::collections::HashSet;
use std::sync::LazyLock;

use fancy_regex::Regex as FRegex;
use regex::Regex;
use serde::{Deserialize, Serialize};

/// Kelas perintah, urut dari paling longgar. `Uncertain` ("tidak pasti"): GoShell tidak bisa memastikan apa yang
/// dijalankan (nama program dari variabel/substitusi, eval/source, kode interpreter sebaris, sed w/e, awk system(),
/// teks dialirkan ke shell) — pengguna diminta membaca teliti.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentClass {
    ReadOnly,
    Normal,
    Sensitive,
    Uncertain,
    Dangerous,
    Interactive,
}

impl AgentClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "baca-saja",
            Self::Normal => "normal",
            Self::Sensitive => "sensitif",
            Self::Uncertain => "tidak pasti",
            Self::Dangerous => "berbahaya",
            Self::Interactive => "interaktif",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentVerdict {
    pub class: AgentClass,
    pub reason: Option<String>,
}

impl AgentVerdict {
    fn new(class: AgentClass, reason: Option<&str>) -> Self {
        Self {
            class,
            reason: reason.map(str::to_string),
        }
    }
    fn with(class: AgentClass, reason: String) -> Self {
        Self {
            class,
            reason: Some(reason),
        }
    }
}

fn fre(p: &str) -> FRegex {
    FRegex::new(p).expect("pola kebijakan agen")
}
fn sre(p: &str) -> Regex {
    Regex::new(p).expect("pola kebijakan agen")
}
/// Cocok? Bila mesin regex menyerah (batas backtracking), dianggap cocok — hasilnya kelas yang lebih ketat.
fn hit(re: &FRegex, s: &str) -> bool {
    re.is_match(s).unwrap_or(true)
}

// ---------------------------------------------------------------- aturan teks utuh

/// `CommandSafety` (aturan bersama snippet & agen).
static SAFETY: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (
            sre(r#"\brm\s+(-\S+\s+)*(/|/\*|~|~/\*|\*)(\s|;|&|\||$)"#),
            "menghapus folder root/home atau semua berkas",
        ),
        (
            sre(r#"\brm\s+-[a-zA-Z]*([rR][a-zA-Z]*[fF]|[fF][a-zA-Z]*[rR])"#),
            "menghapus berkas/folder secara paksa dan rekursif (rm -rf)",
        ),
        (
            sre(r#"\b(mkfs(\.\w+)?|wipefs|fdisk|parted|sfdisk)\b"#),
            "memformat atau mengubah partisi disk",
        ),
        (
            sre(r#"\bdd\b[^;|&]*\bof=/dev/"#),
            "menulis langsung ke perangkat disk (dd of=/dev/…)",
        ),
        (
            sre(r#">\s*/dev/(sd|nvme|vd|hd|xvd)"#),
            "menimpa perangkat disk",
        ),
        (
            sre(
                r#"(^|[;&|]\s*|\bsudo\s+)(shutdown|reboot|poweroff|halt)\b|\binit\s+[06]\b|\bsystemctl\s+(reboot|poweroff|halt)\b"#,
            ),
            "mematikan atau me-restart server",
        ),
        (
            sre(r#"\bsystemctl\s+(stop|disable|mask)\b"#),
            "menghentikan atau menonaktifkan layanan",
        ),
        (
            sre(r#"(?i)\b(drop\s+(database|schema|table)|truncate\s+(table\s+)?\w)"#),
            "menghapus database/tabel",
        ),
        (
            sre(
                r#"\bchmod\s+(-[a-zA-Z]*R[a-zA-Z]*\s+)?[0-7]*777\s+/(\s|$)|\bch(own|mod)\s+-[a-zA-Z]*R[a-zA-Z]*\s+\S+\s+/(\s|$)"#,
            ),
            "mengubah izin/pemilik seluruh sistem berkas",
        ),
        (
            sre(
                r#"\b(iptables|ip6tables)\s+(-F|--flush)\b|\bufw\s+(disable|reset)\b|\bnft\s+flush\b"#,
            ),
            "mengosongkan aturan firewall",
        ),
        (
            sre(r#"\buserdel\b|\bpasswd\s+-d\b"#),
            "menghapus pengguna atau kata sandinya",
        ),
        (
            sre(r#"\bkill(all)?\s+-9\s+-1\b|:\(\)\s*\{\s*:\|:&\s*\}\s*;\s*:"#),
            "menghentikan semua proses",
        ),
    ]
});

/// Tambahan khusus agen.
static DANGER_EXTRA: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (
            sre(
                r#"\b(curl|wget|fetch)\b[^|;&]*\|\s*(sudo\s+(-\S+\s+)*)?(ba|z|da|k)?sh\b|\b(curl|wget)\b[^|;&]*\|\s*(sudo\s+)?(python\d?|perl|ruby|node|php)\b"#,
            ),
            "mengunduh lalu langsung menjalankan skrip dari internet",
        ),
        (
            sre(
                r#"\b(ba|z|da)?sh\s+<\(\s*(curl|wget)\b|\b(curl|wget)\b[^;|]*&&\s*(sudo\s+)?(ba|z|da)?sh\b|\bsource\s+<\(\s*(curl|wget)\b"#,
            ),
            "mengunduh lalu langsung menjalankan skrip dari internet",
        ),
        (
            sre(r#"\bpip\d?\s+install\b[^;|&]*\b(https?|git\+\w+)://"#),
            "memasang paket Python langsung dari URL",
        ),
        (
            sre(
                r#"(>|\btee\b|\bsed\s+(-\S*\s+)*-i|\b(cp|mv|rm|chmod|chown|ln|truncate|install)\b|\b(vi|vim|nano)\b)[^;|&]*(/etc/ssh/sshd_config|/etc/sudoers|authorized_keys)|(/etc/ssh/sshd_config|/etc/sudoers|authorized_keys)[^;|&]*(\btee\b|>)"#,
            ),
            "mengubah konfigurasi akses SSH/sudo",
        ),
        (
            sre(r#"(^|[;&|]\s*|\bsudo\s+)passwd\b"#),
            "mengganti kata sandi pengguna",
        ),
        (
            sre(r#"\bcrontab\s+(-\S+\s+)*-r\b"#),
            "menghapus semua jadwal cron",
        ),
        (
            sre(r#"\bjournalctl\b[^;|&]*--(vacuum-\w+|rotate)\b"#),
            "menghapus/merotasi log systemd",
        ),
        (
            sre(
                r#"\b(apt|apt-get|aptitude|dnf|yum|zypper|apk|pacman)\b[^;|&]*\s(remove|purge|autoremove|erase|del|-R\w*)\b"#,
            ),
            "menghapus paket sistem",
        ),
        (
            sre(
                r#"\bdocker\b[^;|&]*\s(rm|rmi|kill)\b|\bdocker\s+(system|volume|image|container|network)\s+(prune|rm)\b|\bdocker\s+compose\b[^;|&]*\sdown\b[^;|&]*(-v|--volumes)\b"#,
            ),
            "menghapus container/volume/image Docker",
        ),
        (
            sre(r#"\bkubectl\b[^;|&]*\s(delete|drain|cordon)\b"#),
            "menghapus/menguras sumber daya Kubernetes",
        ),
        (
            sre(r#"\bgit\b[^;|&]*\s(reset\s+--hard|clean\s+-\w*f|push\s+[^;|&]*(--force|-f)\b)"#),
            "membuang perubahan git secara permanen",
        ),
        (
            sre(r#"\bfind\b[^;|&]*\s-delete\b"#),
            "menghapus semua berkas hasil pencarian find (find -delete)",
        ),
        (
            sre(
                r#"\bfind\b[^;|&]*\s-(exec|execdir|ok|okdir)\s+(sudo\s+)?(\S*/)?(rm|shred|unlink|rmdir)\b"#,
            ),
            "menghapus semua berkas hasil pencarian find (find -exec rm)",
        ),
        (
            sre(r#"\bxargs\b[^;|&]*?\s(sudo\s+)?(\S*/)?(rm|shred|unlink|rmdir|kill|pkill)\b"#),
            "menghapus berkas atau menghentikan proses secara massal lewat xargs",
        ),
        (
            sre(r#"(^|[;&|]\s*|\bsudo\s+)kill\s+(-\S+\s+)*-?1\s*($|[;&|])"#),
            "menghentikan proses init (PID 1) atau semua proses",
        ),
        (
            sre(r#"\b(pkill|killall)\b[^;|&]*\s(-\S+\s+)*(sshd|systemd|init|dbus-daemon)\b"#),
            "menghentikan proses inti sistem — akses ke server bisa terputus",
        ),
        (
            sre(r#"\b(ba|z|da|k)?sh\s+(-\S+\s+)*-c\s+["']?\$\(\s*(curl|wget)\b"#),
            "mengunduh lalu langsung menjalankan skrip dari internet",
        ),
    ]
});

/// Pola teks utuh yang membuat isi perintah tidak bisa dipastikan.
static UNCERTAIN_RAW: LazyLock<Vec<(FRegex, &'static str)>> = LazyLock::new(|| {
    vec![
        (
            fre(r#"\|\s*(sudo\s+(-\S+\s+)*)?(ba|z|da|k)?sh\b(?!\s+-\w*c)"#),
            "mengalirkan teks keluaran perintah lain ke shell untuk dijalankan",
        ),
        (
            fre(r#"\|\s*(sudo\s+(-\S+\s+)*)?(python[\d.]*|perl|ruby|node|php)\s*(-\s*)?($|[;&|])"#),
            "mengalirkan teks ke interpreter untuk dijalankan",
        ),
    ]
});

/// Server yang shell-nya bukan POSIX (pembungkus perintah agen memakai printf dan { … }).
static NON_POSIX_OS: LazyLock<Regex> = LazyLock::new(|| {
    sre(
        r#"(?i)\b(windows|mikrotik|routeros|cisco|ios[ -]?x[er]|nx-?os|junos|fortios|fortigate|pan-?os|vrp|comware|arubaos)\b"#,
    )
});

static INTERPRETERS: LazyLock<Regex> = LazyLock::new(|| {
    sre(r#"^(python[\d.]*|perl|ruby|node|nodejs|php[\d.]*|lua[\d.]*|Rscript|bun|tclsh|pwsh)$"#)
});
static INLINE_CODE_FLAG: LazyLock<Regex> =
    LazyLock::new(|| sre(r#"^-[a-zA-Z]*[ceEpr]$|^--(eval|print|command)(=|$)"#));
static SECRET_WORD: LazyLock<Regex> = LazyLock::new(|| {
    sre(r#"(?i)pass|secret|token|api.?key|private|credential|BEGIN .*KEY|AKIA|bearer"#)
});
static AWK_RISKY: LazyLock<Regex> = LazyLock::new(|| {
    sre(r#"system\s*\(|\|\s*&?\s*"|"\s*\|\s*getline|\bprintf?\b[^;}]*>>?\s*["$a-zA-Z_(]"#)
});
static SED_RISKY: LazyLock<FRegex> = LazyLock::new(|| {
    let addr = r#"(?:\d+|\$|/(?:[^/\\]|\\.)*/)"#;
    fre(&format!(
        r#"(?:^|[;{{}}\n])\s*(?:{addr}(?:\s*,\s*{addr})?)?\s*!?\s*[wWe](?:\s|$)|s(.)(?:(?!\1)[^\\]|\\.)*\1(?:(?!\1)[^\\]|\\.)*\1[gpIiMm0-9]*[ew]"#
    ))
});
static SENSITIVE_PATH: LazyLock<FRegex> = LazyLock::new(|| {
    fre(
        r#"(?i)(/etc/g?shadow-?\b|/etc/sudoers|\.htpasswd\b|\bdebian\.cnf\b|/etc/ssl/private\b|/etc/letsencrypt/(live|archive)\b|\.npmrc\b|\.pypirc\b|\.docker/config\.json\b|/\.ssh/(?!known_hosts\b)[^\s'"]*(?<!\.pub)(?=$|[\s'"])|\bid_(rsa|dsa|ecdsa|ed25519)\b(?!\.pub)|\.(pem|key|p12|pfx|jks|kdbx|keystore)\b|(^|[\s/'"=])\.env(\.[\w-]+)?\b|\bwp-config\.php\b|\bdatabase\.yml\b|\bsecrets?\.(ya?ml|json|toml)\b|\bcredentials(\.json)?\b|\.(bash|zsh|mysql|psql|python|node_repl)_history\b|\.pgpass\b|\.my\.cnf\b|\.netrc\b|\.git-credentials\b|\.aws/credentials\b|\.kube/config\b|/proc/(\d+|self)/environ\b|(^|\s)/root(/|\s|$))"#,
    )
});
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| sre(r#"^[A-Za-z_][A-Za-z0-9_]*="#));
static FLAG_F: LazyLock<Regex> = LazyLock::new(|| sre(r#"^-[a-zA-Z]*[fF]"#));
static FLAG_F_ONLY: LazyLock<Regex> = LazyLock::new(|| sre(r#"^-[a-zA-Z]*f[a-zA-Z]*$"#));
static FLAG_C: LazyLock<Regex> = LazyLock::new(|| sre(r#"^-[a-zA-Z]*c$"#));

fn set(items: &[&'static str]) -> HashSet<&'static str> {
    items.iter().copied().collect()
}

/// Program pengolah teks: argumennya teks/pola, jadi tidak diperiksa ulang dalam bentuk ternormalisasi.
static TEXT_PROGRAMS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "echo", "printf", "grep", "egrep", "fgrep", "zgrep", "rg", "ag", "ack", "sed", "awk",
        "gawk", "mawk", "nawk", "logger", "git", "wall", "jq", "yq",
    ])
});
static GREP_PROGRAMS: LazyLock<HashSet<&str>> =
    LazyLock::new(|| set(&["grep", "egrep", "fgrep", "zgrep", "rg", "ag", "ack"]));
static SHELLS: LazyLock<HashSet<&str>> =
    LazyLock::new(|| set(&["sh", "bash", "zsh", "dash", "ksh", "fish", "ash"]));
static SENSITIVE_PROGRAMS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "env",
        "printenv",
        "history",
        "mysqldump",
        "mariadb-dump",
        "pg_dump",
        "pg_dumpall",
        "mongodump",
        "mongoexport",
        "redis-cli",
    ])
});
static EDITORS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "vi", "vim", "nvim", "view", "nano", "pico", "emacs", "joe", "mcedit", "micro", "ed",
        "visudo", "vipw", "vigr",
    ])
});
static PAGERS: LazyLock<HashSet<&str>> =
    LazyLock::new(|| set(&["less", "more", "most", "man", "info", "pg"]));
static TUIS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "htop",
        "btop",
        "atop",
        "nmon",
        "glances",
        "nload",
        "iftop",
        "nethogs",
        "mc",
        "ranger",
        "ncdu",
        "tmux",
        "screen",
        "byobu",
        "watch",
        "alsamixer",
        "tig",
        "lazygit",
        "lazydocker",
        "k9s",
    ])
});
static REMOTE_SHELLS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "ssh", "telnet", "ftp", "sftp", "lftp", "nc", "ncat", "socat", "mosh",
    ])
});
static REPLS: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "python", "python2", "python3", "node", "irb", "ruby", "perl", "php", "lua", "R", "ghci",
        "bc",
    ])
});
/// Program yang selalu baca-saja (tanpa syarat argumen).
static ALWAYS_READ_ONLY: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    set(&[
        "ls",
        "ll",
        "dir",
        "tree",
        "cat",
        "head",
        "wc",
        "nl",
        "grep",
        "egrep",
        "fgrep",
        "zgrep",
        "rg",
        "df",
        "du",
        "free",
        "uptime",
        "ps",
        "pgrep",
        "pstree",
        "whoami",
        "id",
        "groups",
        "uname",
        "pwd",
        "which",
        "whereis",
        "type",
        "stat",
        "file",
        "lsblk",
        "lscpu",
        "lsmem",
        "lspci",
        "lsusb",
        "lsof",
        "ss",
        "netstat",
        "findmnt",
        "blkid",
        "nproc",
        "arch",
        "last",
        "lastlog",
        "w",
        "who",
        "users",
        "sestatus",
        "getenforce",
        "echo",
        "printf",
        "true",
        "test",
        "[",
        "sleep",
        "md5sum",
        "sha256sum",
        "sha1sum",
        "readlink",
        "realpath",
        "basename",
        "dirname",
        "dig",
        "nslookup",
        "host",
        "getent",
        "vmstat",
        "iostat",
        "mpstat",
        "sar",
        "sort",
        "uniq",
        "cut",
        "tr",
        "column",
        "jq",
        "diff",
        "cmp",
        "zcat",
        "dpkg-query",
    ])
});

// ---------------------------------------------------------------- API

/// Alasan server tidak didukung agen berdasarkan OS yang terdeteksi, atau `None`.
pub fn unsupported_os(os: Option<&str>) -> Option<String> {
    let os = os?.trim();
    (!os.is_empty() && NON_POSIX_OS.is_match(os)).then(|| {
        format!("Server ini ({os}) tidak memakai shell POSIX. Agen GoShell saat ini hanya mendukung server Linux/Unix (sh/bash/zsh).")
    })
}

/// Alasan perintah dianggap berisiko menurut aturan snippet (`CommandSafety`), atau `None`.
pub fn command_danger_reason(command: &str) -> Option<String> {
    SAFETY
        .iter()
        .find(|(re, _)| re.is_match(command))
        .map(|(_, why)| format!("Perintah ini {why}."))
}

/// Klasifikasi satu perintah (boleh berantai). Bila ragu, hasilnya kelas yang lebih ketat.
pub fn classify(command: &str) -> AgentVerdict {
    classify_at(command, 0)
}

const MAX_DEPTH: usize = 3;

fn classify_at(command: &str, depth: usize) -> AgentVerdict {
    let cmd = command.replace("\r\n", "\n");
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return AgentVerdict::new(AgentClass::Normal, Some("perintah kosong"));
    }
    // 1) Berbahaya: aturan bersama CommandSafety + tambahan khusus agen
    if let Some(why) = danger_of(cmd) {
        return AgentVerdict::with(AgentClass::Dangerous, why);
    }
    let sp = split(cmd);
    let mut worst: Option<AgentVerdict> = None;
    for seg in &sp.segments {
        let v = classify_segment(seg, depth);
        if v.class == AgentClass::Interactive {
            return v;
        }
        worst = Some(worse(worst, v));
    }
    let mut worst = worst.unwrap_or_else(|| AgentVerdict::new(AgentClass::Normal, None));
    if worst.class == AgentClass::Dangerous {
        return worst;
    }
    // 2) Tidak pasti: teks dialirkan ke shell/interpreter
    if worst.class < AgentClass::Uncertain {
        if let Some((_, w)) = UNCERTAIN_RAW.iter().find(|(re, _)| hit(re, cmd)) {
            worst = uncertain(&format!("Perintah ini {w}"));
        }
    }
    // 3) Sensitif: path rahasia di mana pun dalam perintah
    if worst.class < AgentClass::Sensitive {
        let m = SENSITIVE_PATH.find(cmd);
        let found = match m {
            Ok(Some(m)) => Some(m.as_str().trim().to_string()),
            Ok(None) => None,
            Err(_) => Some("pola rumit".to_string()),
        };
        if let Some(v) = found {
            worst = AgentVerdict::with(
                AgentClass::Sensitive,
                format!(
                    "Membaca/menyentuh data rahasia ({v}) — isinya akan dikirim ke penyedia AI."
                ),
            );
        }
    }
    // 4) Baca-saja hanya bila tanpa redirect/tee/substitusi dan teks bisa diurai dengan yakin
    if worst.class == AgentClass::ReadOnly
        && (sp.has_redirect || sp.has_substitution || sp.unbalanced || cmd.contains("<<"))
    {
        let why = if sp.has_redirect {
            "menulis ke berkas (redirect)"
        } else if sp.has_substitution {
            "memakai substitusi perintah"
        } else {
            "susunan perintah rumit"
        };
        worst = AgentVerdict::new(AgentClass::Normal, Some(why));
    }
    worst
}

fn danger_of(cmd: &str) -> Option<String> {
    command_danger_reason(cmd).or_else(|| {
        DANGER_EXTRA
            .iter()
            .find(|(re, _)| re.is_match(cmd))
            .map(|(_, w)| format!("Perintah ini {w}."))
    })
}

fn uncertain(why: &str) -> AgentVerdict {
    AgentVerdict::with(
        AgentClass::Uncertain,
        format!(
            "{} — GoShell tidak bisa memastikan apa yang sebenarnya dijalankan; baca dengan teliti.",
            why.trim_end_matches('.')
        ),
    )
}

fn worse(a: Option<AgentVerdict>, b: AgentVerdict) -> AgentVerdict {
    match a {
        Some(a) if b.class <= a.class => a,
        _ => b,
    }
}

fn sub(a: &[String]) -> &str {
    a.iter()
        .find(|x| !x.starts_with('-'))
        .or(a.first())
        .map_or("", String::as_str)
}

fn is(x: &str, items: &[&str]) -> bool {
    items.contains(&x)
}

fn ip_read_only(a: &[String]) -> bool {
    let rest: Vec<&str> = a
        .iter()
        .filter(|x| !x.starts_with('-'))
        .map(String::as_str)
        .collect();
    let Some(first) = rest.first() else {
        return false;
    };
    if !is(
        first,
        &[
            "a", "addr", "address", "r", "ro", "route", "l", "link", "n", "neigh", "neighbor",
            "rule", "-br",
        ],
    ) {
        return false;
    }
    rest.len() == 1 || is(rest[1], &["show", "list", "ls", "get"])
}

/// Program baca-saja + syarat argumennya. Tidak dikenal = Normal.
fn read_only(prog: &str, a: &[String]) -> bool {
    if ALWAYS_READ_ONLY.contains(prog) {
        return true;
    }
    let any = |f: &dyn Fn(&str) -> bool| a.iter().any(|x| f(x));
    let all = |f: &dyn Fn(&str) -> bool| a.iter().all(|x| f(x));
    let has = |s: &str| a.iter().any(|x| x == s);
    let a0 = a.first().map_or("", String::as_str);
    let a1 = a.get(1).map_or("", String::as_str);
    match prog {
        "tail" => !any(&|x| is(x, &["-f", "-F", "--follow", "--retry"]) || FLAG_F.is_match(x)),
        "hostname" => all(&|x| x.starts_with('-')),
        "date" => !any(&|x| is(x, &["-s", "--set"]) || x.starts_with("--set=")),
        "dmesg" => !any(&|x| {
            is(
                x,
                &[
                    "-c",
                    "-C",
                    "--clear",
                    "--read-clear",
                    "-w",
                    "--follow",
                    "-W",
                    "--follow-new",
                ],
            )
        }),
        "mount" => {
            a.is_empty()
                || all(&|x| is(x, &["-l", "-t"]) || !x.starts_with('/'))
                    && !any(&|x| x.starts_with('/'))
        }
        "top" => {
            any(&|x| x.starts_with("-b") || x.contains('b') && x.starts_with('-'))
                && any(&|x| x.starts_with("-n") || x.contains('n') && x.starts_with('-'))
        }
        "find" => !any(&|x| {
            is(
                x,
                &[
                    "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0",
                    "-fprintf", "-fls",
                ],
            )
        }),
        "ip" => ip_read_only(a),
        "systemctl" => is(
            sub(a),
            &[
                "status",
                "is-active",
                "is-enabled",
                "is-failed",
                "list-units",
                "list-unit-files",
                "list-timers",
                "list-sockets",
                "list-dependencies",
                "show",
                "cat",
                "--version",
                "--failed",
            ],
        ),
        "service" => a.len() >= 2 && a1 == "status" || a.len() == 1 && a0 == "--status-all",
        "journalctl" => !any(&|x| {
            FLAG_F_ONLY.is_match(x)
                || is(x, &["--follow", "--flush", "--sync", "--rotate"])
                || x.starts_with("--vacuum")
        }),
        "docker" => match sub(a) {
            "ps" | "images" | "version" | "info" | "top" | "port" | "df" => true,
            "logs" => !any(&|x| is(x, &["-f", "--follow"])),
            "stats" => has("--no-stream"),
            "compose" => {
                a.len() >= 2 && is(a1, &["ps", "ls", "config", "version"])
                    || a.len() >= 2 && a1 == "logs" && !any(&|x| is(x, &["-f", "--follow"]))
            }
            _ => false,
        },
        "nginx" => !a.is_empty() && all(&|x| is(x, &["-t", "-T", "-v", "-V", "-q"])),
        "apache2ctl" | "apachectl" => {
            !a.is_empty() && all(&|x| is(x, &["-t", "-S", "-v", "-V", "-M", "configtest"]))
        }
        "httpd" => !a.is_empty() && all(&|x| is(x, &["-t", "-S", "-v", "-V", "-M"])),
        "apt" => is(
            sub(a),
            &["list", "show", "policy", "search", "depends", "rdepends"],
        ),
        "apt-cache" => is(
            sub(a),
            &[
                "policy", "show", "search", "depends", "rdepends", "madison", "showpkg",
            ],
        ),
        "dpkg" => {
            !a.is_empty()
                && is(
                    a0,
                    &[
                        "-l",
                        "-L",
                        "-s",
                        "-S",
                        "--list",
                        "--status",
                        "--listfiles",
                        "--search",
                        "--get-selections",
                        "--print-architecture",
                    ],
                )
        }
        "rpm" => a0.starts_with("-q"),
        "dnf" | "yum" => is(
            sub(a),
            &[
                "list",
                "info",
                "check-update",
                "repolist",
                "search",
                "provides",
                "history",
            ],
        ),
        "timedatectl" => a.is_empty() || is(a0, &["status", "show"]),
        "hostnamectl" => a.is_empty() || a0 == "status",
        "ufw" => a0 == "status",
        "firewall-cmd" => {
            !a.is_empty()
                && all(&|x| {
                    x.starts_with("--list")
                        || x.starts_with("--get")
                        || x == "--state"
                        || x.starts_with("--zone")
                        || x.starts_with("--query")
                })
        }
        "crontab" => {
            !a.is_empty() && all(&|x| x == "-l" || x == "-u" || !x.starts_with('-')) && has("-l")
        }
        "ping" => any(&|x| x.starts_with("-c")),
        "php" => !a.is_empty() && all(&|x| is(x, &["-v", "-m", "-i", "--version", "--ini"])),
        "node" => !a.is_empty() && all(&|x| is(x, &["-v", "--version"])),
        "python3" | "python" => !a.is_empty() && all(&|x| is(x, &["-V", "--version"])),
        "git" => match sub(a) {
            "status" | "log" | "diff" | "show" | "rev-parse" | "describe" | "blame"
            | "shortlog" => true,
            // branch/tag/remote hanya bila sekadar menampilkan daftar (tanpa nama baru / -d / add)
            "branch" | "tag" | "remote" => a[1..]
                .iter()
                .all(|x| is(x, &["-a", "-r", "-v", "-vv", "--list", "-l", "--all"])),
            _ => false,
        },
        "kubectl" => {
            is(
                sub(a),
                &[
                    "get",
                    "describe",
                    "top",
                    "version",
                    "explain",
                    "api-resources",
                ],
            ) || sub(a) == "logs" && !any(&|x| is(x, &["-f", "--follow"]))
        }
        "certbot" => sub(a) == "certificates" || has("--dry-run") && sub(a) == "renew",
        _ => false,
    }
}

fn classify_segment(tokens: &[String], depth: usize) -> AgentVerdict {
    let mut t: Vec<String> = tokens.to_vec();
    let mut sudo = false;
    loop {
        // Lewati penetapan variabel (FOO=bar cmd) dan prefiks yang tidak mengubah sifat perintah
        while !t.is_empty()
            && (ASSIGNMENT.is_match(&t[0])
                || is(
                    &t[0],
                    &[
                        "time", "nice", "ionice", "command", "builtin", "exec", "nohup", "stdbuf",
                    ],
                ))
        {
            t.remove(0);
        }
        if t.is_empty() {
            return if sudo {
                AgentVerdict::new(AgentClass::Normal, Some("memakai sudo"))
            } else {
                AgentVerdict::new(AgentClass::ReadOnly, None)
            };
        }
        if is(&t[0], &["sudo", "doas"]) {
            sudo = true;
            t.remove(0);
            // Opsi sudo (sebagian butuh argumen)
            while !t.is_empty() && t[0].starts_with('-') {
                let o = t.remove(0);
                if is(&o, &["-i", "-s", "--login", "--shell"]) {
                    return AgentVerdict::new(
                        AgentClass::Interactive,
                        Some(
                            "Membuka shell root interaktif. Jalankan perintahnya langsung dengan sudo (mis. sudo systemctl status nginx).",
                        ),
                    );
                }
                if is(&o, &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U"]) && !t.is_empty()
                {
                    t.remove(0);
                }
            }
            if t.is_empty() {
                return AgentVerdict::new(AgentClass::Normal, None);
            }
            continue;
        }
        if t[0] == "timeout" {
            t.remove(0);
            while !t.is_empty() && t[0].starts_with('-') {
                let o = t.remove(0);
                if is(&o, &["-s", "-k", "--signal", "--kill-after"]) && !t.is_empty() {
                    t.remove(0);
                }
            }
            if !t.is_empty() {
                t.remove(0); // durasi
            }
            continue;
        }
        if t[0] == "env" {
            // env [opsi] [VAR=nilai…] perintah → yang dinilai perintahnya; env saja → menampilkan lingkungan
            let mut j = 1;
            while j < t.len() && (t[j].starts_with('-') || t[j].contains('=')) {
                if is(&t[j], &["-u", "--unset", "-C", "--chdir"]) {
                    j += 1;
                }
                j += 1;
            }
            if j >= t.len() {
                break;
            }
            t.drain(0..j);
            continue;
        }
        break;
    }

    let mut prog = t[0].as_str();
    if let Some(slash) = prog.rfind('/') {
        if slash < prog.len() - 1 {
            prog = &prog[slash + 1..];
        }
    }
    let args = &t[1..];
    let done = |v: AgentVerdict| {
        if sudo && v.class < AgentClass::Normal {
            AgentVerdict::new(AgentClass::Normal, Some("memakai sudo"))
        } else {
            v
        }
    };

    // Nama program yang disamarkan dengan kutip/backslash (r''m, \rm, "rm") hilang saat diurai → periksa ulang bentuk
    // ternormalisasi. Program pengolah teks dilewati: argumennya pola/teks, bukan perintah.
    if !TEXT_PROGRAMS.contains(prog) {
        if let Some(why) = danger_of(&t.join(" ")) {
            return AgentVerdict::with(AgentClass::Dangerous, why);
        }
    }
    if let Some(hint) = interactive(prog, args) {
        return AgentVerdict::with(AgentClass::Interactive, hint);
    }
    if prog.starts_with('$') || prog.starts_with('`') || prog.contains("$(") {
        return uncertain("Nama program berasal dari variabel atau substitusi perintah");
    }
    if prog == "eval" {
        return uncertain("eval menjalankan teks yang baru disusun saat perintah berjalan");
    }
    if is(prog, &["source", "."]) && !args.is_empty() {
        return uncertain(&format!(
            "Menjalankan skrip {} di shell aktif tanpa diperiksa",
            args[0]
        ));
    }

    // sh -c '…' / su -c '…' → nilai perintah di dalamnya
    if SHELLS.contains(prog) || prog == "su" {
        if let Some(ci) = args
            .iter()
            .position(|a| is(a, &["-c", "--command"]) || FLAG_C.is_match(a))
        {
            if ci + 1 < args.len() {
                if depth >= MAX_DEPTH {
                    return uncertain("Perintah bersarang terlalu dalam");
                }
                let mut inner = classify_at(&args[ci + 1], depth + 1);
                if prog == "su" && inner.class < AgentClass::Normal {
                    inner = AgentVerdict::new(AgentClass::Normal, Some("memakai su"));
                }
                return done(inner);
            }
        }
    }
    // xargs perintah → nilai perintahnya
    if prog == "xargs" {
        let mut i = 0;
        while i < args.len() && args[i].starts_with('-') {
            if is(
                &args[i],
                &[
                    "-I",
                    "-n",
                    "-P",
                    "-d",
                    "-L",
                    "-s",
                    "-a",
                    "-E",
                    "--delimiter",
                    "--max-args",
                    "--max-procs",
                    "--arg-file",
                    "--replace",
                ],
            ) {
                i += 1;
            }
            i += 1;
        }
        if i >= args.len() {
            return done(AgentVerdict::new(AgentClass::ReadOnly, None)); // xargs tanpa perintah = echo
        }
        if depth >= MAX_DEPTH {
            return uncertain("Perintah bersarang terlalu dalam");
        }
        return done(classify_segment(&args[i..], depth + 1));
    }
    // find … -exec perintah {} ; → nilai perintahnya (minimal normal)
    if prog == "find" {
        let mut w: Option<AgentVerdict> = None;
        for i in 0..args.len() {
            if !is(&args[i], &["-exec", "-execdir", "-ok", "-okdir"]) {
                continue;
            }
            let end = args[i + 1..]
                .iter()
                .position(|a| a == ";" || a == "+")
                .map_or(args.len(), |p| i + 1 + p);
            let inner = &args[i + 1..end];
            if !inner.is_empty() {
                let v = if depth >= MAX_DEPTH {
                    uncertain("Perintah bersarang terlalu dalam")
                } else {
                    classify_segment(inner, depth + 1)
                };
                w = Some(worse(w, v));
            }
        }
        if let Some(w) = w {
            if w.class == AgentClass::Interactive {
                return w;
            }
            return done(worse(
                Some(AgentVerdict::new(
                    AgentClass::Normal,
                    Some("find -exec menjalankan perintah untuk tiap berkas"),
                )),
                w,
            ));
        }
    }
    // Kode interpreter sebaris: python -c, perl -e, node -e, php -r, ruby -e …
    if INTERPRETERS.is_match(prog) && args.iter().any(|a| INLINE_CODE_FLAG.is_match(a)) {
        return uncertain(&format!(
            "Menjalankan kode {prog} langsung dari baris perintah — isinya tidak dianalisis"
        ));
    }
    if is(prog, &["awk", "gawk", "mawk", "nawk"])
        && awk_script(args).is_some_and(|s| AWK_RISKY.is_match(s))
    {
        return uncertain("Skrip awk menjalankan perintah lain atau menulis berkas");
    }
    if prog == "sed" && sed_scripts(args).iter().any(|s| hit(&SED_RISKY, s)) {
        return uncertain(
            "Skrip sed menulis berkas lain (perintah w) atau menjalankan perintah (perintah e)",
        );
    }

    const ENV_MSG: &str = "Menampilkan variabel lingkungan (bisa berisi token/kata sandi) — isinya akan dikirim ke penyedia AI.";
    if is(prog, &["set", "export", "declare"]) && args.is_empty() {
        return AgentVerdict::new(AgentClass::Sensitive, Some(ENV_MSG));
    }
    if SENSITIVE_PROGRAMS.contains(prog)
        && !(prog == "redis-cli"
            && !args.is_empty()
            && !args.iter().any(|a| {
                a.eq_ignore_ascii_case("config")
                    || a.eq_ignore_ascii_case("keys")
                    || a.eq_ignore_ascii_case("get")
            }))
    {
        return if is(prog, &["env", "printenv"]) {
            AgentVerdict::new(AgentClass::Sensitive, Some(ENV_MSG))
        } else {
            AgentVerdict::with(
                AgentClass::Sensitive,
                format!("Mengambil data/riwayat ({prog}) — isinya akan dikirim ke penyedia AI."),
            )
        };
    }
    if prog == "docker" && sub(args) == "inspect" {
        return AgentVerdict::new(
            AgentClass::Sensitive,
            Some("docker inspect memuat variabel lingkungan container (bisa berisi rahasia)."),
        );
    }
    if GREP_PROGRAMS.contains(prog) && args.iter().any(|a| SECRET_WORD.is_match(a)) {
        return AgentVerdict::new(
            AgentClass::Sensitive,
            Some(
                "Mencari kata sandi/token/kunci — hasilnya (hanya disaring sebagian) akan dikirim ke penyedia AI.",
            ),
        );
    }
    if sudo {
        return AgentVerdict::new(AgentClass::Normal, Some("memakai sudo"));
    }
    if read_only(prog, args) {
        AgentVerdict::new(AgentClass::ReadOnly, None)
    } else {
        AgentVerdict::new(AgentClass::Normal, None)
    }
}

/// Skrip awk (argumen bukan-opsi pertama), atau `None` bila memakai -f berkas.
fn awk_script(a: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < a.len() {
        let x = a[i].as_str();
        if is(x, &["-f", "--file"]) {
            return None;
        }
        if is(x, &["-v", "-F", "--assign", "--field-separator"]) {
            i += 2;
            continue;
        }
        if x.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(x);
    }
    None
}

/// Skrip sed: nilai -e/--expression, atau argumen bukan-opsi pertama bila tanpa -e/-f.
fn sed_scripts(a: &[String]) -> Vec<&str> {
    let mut list = vec![];
    let mut explicit = false;
    let mut first_plain: Option<&str> = None;
    let mut i = 0;
    while i < a.len() {
        let x = a[i].as_str();
        if is(x, &["-e", "--expression"]) {
            explicit = true;
            if i + 1 < a.len() {
                i += 1;
                list.push(a[i].as_str());
            }
        } else if let Some(s) = x.strip_prefix("--expression=") {
            explicit = true;
            list.push(s);
        } else if is(x, &["-f", "--file"]) {
            explicit = true;
            i += 1;
        } else if is(x, &["-l", "--line-length"]) {
            i += 1;
        } else if !x.starts_with('-') && first_plain.is_none() {
            first_plain = Some(x);
        }
        i += 1;
    }
    if !explicit {
        list.extend(first_plain);
    }
    list
}

fn interactive(prog: &str, a: &[String]) -> Option<String> {
    let any = |f: &dyn Fn(&str) -> bool| a.iter().any(|x| f(x));
    let has = |s: &str| a.iter().any(|x| x == s);
    if EDITORS.contains(prog) {
        return Some(format!(
            "Editor {prog} interaktif tidak bisa dipakai agen. Ubah berkas dengan sed -i, tee, atau cat <<'EOF' > berkas."
        ));
    }
    if PAGERS.contains(prog) {
        return Some(format!(
            "{prog} membuka pager interaktif. Pakai cat/head/tail atau opsi --no-pager."
        ));
    }
    if TUIS.contains(prog) {
        return Some(format!(
            "{prog} adalah tampilan interaktif penuh layar. Pakai padanan sekali jalan (mis. top -b -n1, ps aux, df -h)."
        ));
    }
    if REMOTE_SHELLS.contains(prog) {
        return Some(format!(
            "{prog} membuka koneksi interaktif ke mesin lain dari dalam server — tidak diizinkan untuk agen."
        ));
    }
    if prog == "top" && !any(&|x| x.starts_with('-') && x.contains('b')) {
        return Some("top tanpa -b interaktif. Pakai: top -b -n1 | head -40".into());
    }
    if prog == "iotop" && !any(&|x| is(x, &["-b", "--batch"])) {
        return Some("iotop tanpa -b interaktif. Pakai: iotop -b -n 3".into());
    }
    if prog == "tail" && any(&|x| is(x, &["-f", "-F", "--follow"]) || FLAG_F.is_match(x)) {
        return Some("tail -f tidak pernah selesai. Pakai tail -n 100.".into());
    }
    if prog == "journalctl" && any(&|x| x == "--follow" || FLAG_F_ONLY.is_match(x)) {
        return Some(
            "journalctl -f tidak pernah selesai. Pakai journalctl -n 100 --no-pager.".into(),
        );
    }
    if is(prog, &["docker", "kubectl", "podman"]) {
        let s = sub(a);
        if s == "logs" && any(&|x| is(x, &["-f", "--follow"])) {
            return Some(format!(
                "{prog} logs -f tidak pernah selesai. Pakai --tail 100."
            ));
        }
        if is(s, &["exec", "run", "attach"])
            && any(&|x| is(x, &["-it", "-ti", "-i", "--interactive", "-t", "--tty"]))
            || s == "attach"
        {
            return Some(format!(
                "{prog} {s} interaktif tidak bisa dipakai agen. Jalankan perintahnya langsung, mis. {prog} exec <nama> sh -c '…'."
            ));
        }
        if prog == "docker" && s == "compose" && has("logs") && any(&|x| is(x, &["-f", "--follow"]))
        {
            return Some("docker compose logs -f tidak pernah selesai. Pakai --tail 100.".into());
        }
    }
    if is(prog, &["mysql", "mariadb"])
        && !any(&|x| {
            is(x, &["-e", "--execute"]) || x.starts_with("--execute=") || x.starts_with("-e")
        })
    {
        return Some(format!(
            "{prog} tanpa -e membuka konsol interaktif. Pakai: {prog} -e \"SELECT …\"."
        ));
    }
    if prog == "psql"
        && !any(&|x| {
            is(x, &["-c", "-f", "--command", "--file"])
                || x.starts_with("--command=")
                || x.starts_with("-c")
        })
    {
        return Some(
            "psql tanpa -c membuka konsol interaktif. Pakai: psql -c \"SELECT …\".".into(),
        );
    }
    if prog == "redis-cli" && a.iter().all(|x| x.starts_with('-')) {
        return Some(
            "redis-cli tanpa perintah membuka konsol interaktif. Pakai: redis-cli INFO.".into(),
        );
    }
    if is(prog, &["mongo", "mongosh"]) && !any(&|x| x == "--eval" || x.ends_with(".js")) {
        return Some(format!("{prog} tanpa --eval membuka konsol interaktif."));
    }
    if prog == "sqlite3" && a.iter().filter(|x| !x.starts_with('-')).count() < 2 {
        return Some(
            "sqlite3 tanpa query membuka konsol interaktif. Pakai: sqlite3 berkas.db \"SELECT …\"."
                .into(),
        );
    }
    if REPLS.contains(prog) && a.is_empty() {
        return Some(format!("{prog} tanpa argumen membuka REPL interaktif."));
    }
    if prog == "su" && !any(&|x| is(x, &["-c", "--command"])) {
        return Some("su tanpa -c membuka shell baru. Pakai sudo <perintah>.".into());
    }
    if prog == "crontab" && has("-e") {
        return Some("crontab -e membuka editor. Pakai: (crontab -l; echo '…') | crontab -".into());
    }
    if is(prog, &["bash", "sh", "zsh", "dash", "fish", "ksh"]) && a.is_empty() {
        return Some(format!("{prog} tanpa argumen membuka shell baru."));
    }
    if is(prog, &["passwd", "adduser"]) && a.is_empty() {
        return Some(format!("{prog} meminta input interaktif."));
    }
    None
}

/// Hasil penguraian perintah: segmen token (dipisah `;` `&&` `||` `|` `&` baris baru) + tanda-tanda.
pub(crate) struct Split {
    pub segments: Vec<Vec<String>>,
    pub has_redirect: bool,
    pub has_substitution: bool,
    pub unbalanced: bool,
}

/// Pecah perintah menjadi segmen token, menghormati kutip.
pub(crate) fn split(cmd: &str) -> Split {
    let c: Vec<char> = cmd.chars().collect();
    let mut s = Split {
        segments: vec![],
        has_redirect: false,
        has_substitution: false,
        unbalanced: false,
    };
    let mut cur: Vec<String> = vec![];
    let mut tok = String::new();
    let mut in_tok = false;
    let mut quote: Option<char> = None;

    fn end_tok(cur: &mut Vec<String>, tok: &mut String, in_tok: &mut bool) {
        if *in_tok {
            cur.push(std::mem::take(tok));
            *in_tok = false;
        }
    }
    fn end_seg(s: &mut Split, cur: &mut Vec<String>, tok: &mut String, in_tok: &mut bool) {
        end_tok(cur, tok, in_tok);
        if !cur.is_empty() {
            s.segments.push(std::mem::take(cur));
        }
    }

    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                if q == '"' && (ch == '`' || ch == '$' && next == Some('(')) {
                    s.has_substitution = true;
                }
                if q == '"' && ch == '\\' && next.is_some() {
                    i += 1;
                    tok.push(c[i]);
                } else {
                    tok.push(ch);
                }
            }
            i += 1;
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                in_tok = true;
            }
            '\\' if next.is_some() => {
                i += 1;
                tok.push(c[i]);
                in_tok = true;
            }
            ' ' | '\t' => end_tok(&mut cur, &mut tok, &mut in_tok),
            '\n' | ';' => end_seg(&mut s, &mut cur, &mut tok, &mut in_tok),
            '&' => {
                if next == Some('&') {
                    i += 1;
                } else if i > 0 && matches!(c[i - 1], '>' | '<') || next == Some('>') {
                    tok.push(ch);
                    in_tok = true;
                    i += 1;
                    continue;
                }
                end_seg(&mut s, &mut cur, &mut tok, &mut in_tok);
            }
            '|' => {
                if next == Some('|') {
                    i += 1;
                }
                end_seg(&mut s, &mut cur, &mut tok, &mut in_tok);
            }
            '>' => {
                // 2>&1 / 2>/dev/null / >/dev/null tidak dihitung menulis berkas
                let rest: String = c[i + 1..].iter().collect();
                let rest = rest.trim_start_matches(['>', ' ']);
                if !(rest.starts_with('&') || rest.starts_with("/dev/null")) {
                    s.has_redirect = true;
                }
                end_tok(&mut cur, &mut tok, &mut in_tok);
            }
            '<' => {
                if next == Some('(') {
                    s.has_substitution = true;
                }
                end_tok(&mut cur, &mut tok, &mut in_tok);
            }
            '`' => {
                s.has_substitution = true;
                tok.push(ch);
                in_tok = true;
            }
            '$' if next == Some('(') => {
                s.has_substitution = true;
                tok.push(ch);
                in_tok = true;
            }
            '(' | ')' | '{' | '}' => end_tok(&mut cur, &mut tok, &mut in_tok),
            _ => {
                tok.push(ch);
                in_tok = true;
            }
        }
        i += 1;
    }
    if quote.is_some() {
        s.unbalanced = true;
    }
    end_seg(&mut s, &mut cur, &mut tok, &mut in_tok);
    // tee berarti menulis berkas
    if s.segments.iter().any(|g| {
        g.first().is_some_and(|x| x == "tee") || g.len() > 1 && g[0] == "sudo" && g[1] == "tee"
    }) {
        s.has_redirect = true;
    }
    s
}
