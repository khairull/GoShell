//! Penyaringan rahasia untuk teks yang DIKIRIM KE PENYEDIA AI (output perintah, layar tab) dan detail audit agen.
//! Port dari `Core/LogRedact.cs` + `Agent/SecretRedact.cs` (GoShell Windows 0.8.5, docs/RENCANA-AGEN-AI.md §0.3 #2).
//!
//! Best effort: rahasia dengan format tak dikenal tetap bisa lolos — karena itu perintah yang membaca data rahasia
//! diberi kelas "sensitif" ([`super::policy`]) dan pengguna tetap memutuskan.

use std::borrow::Cow;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

pub const MASK: &str = "***";

fn re(p: &str) -> Regex {
    Regex::new(p).expect("pola penyaring rahasia")
}

// ---- LogRedact: query string, header Authorization, kredensial di URL
static QUERY_PARAM: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)([?&;](?:access_token|refresh_token|id_token|token|api[-_]?key|apikey|key|secret|client_secret|password|passwd|pwd|sig|signature|auth|code)=)[^&\s#"']+"#,
    )
});
static AUTH_HEADER: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)\b(Bearer|Basic|Token|Digest)\s+[A-Za-z0-9._~+/=-]{6,}"#));
static URL_CRED: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^@\s/]+@"#));

// ---- SecretRedact
/// Blok kunci privat (RSA/EC/OPENSSH/ENCRYPTED/PGP …), termasuk yang terpotong tanpa baris END.
static PEM_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"-----BEGIN ((?:[A-Z0-9]+ )*)PRIVATE KEY( BLOCK)?-----[\s\S]*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----|\z)"#,
    )
});
/// Token dengan awalan khas penyedia (GitHub, GitLab, Slack, Google, Stripe, OpenAI/Anthropic, npm, AWS, JWT, HF, SendGrid, Telegram).
static KNOWN_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?<![A-Za-z0-9_])(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|glpat-[A-Za-z0-9_-]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}"#,
        r#"|AIza[0-9A-Za-z_-]{35}|(?:sk|rk|pk)_(?:live|test)_[0-9A-Za-z]{16,}|sk-(?:proj-|ant-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36}"#,
        r#"|(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}|hf_[A-Za-z0-9]{30,}"#,
        r#"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}|\d{8,10}:AA[A-Za-z0-9_-]{33})(?![A-Za-z0-9_])"#
    ))
});
const SECRET_KEY: &str = r#"(?:passw(?:or)?d|passwd|passphrase|(?<=[_.-])pwd(?![A-Za-z])|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|auth[_-]?(?:key|token)|credentials?|client[_-]?secret|dsn)"#;
/// kunci=nilai, kunci: nilai, "kunci": "nilai", kunci => nilai dengan nama kunci berbau rahasia (satu baris).
static KEY_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)((?<![A-Za-z0-9])[A-Za-z0-9_.-]*{SECRET_KEY}[A-Za-z0-9_.-]*["']?[ \t]*(?:=>|=|:)[ \t]*)(["']?)(?!\*\*\*)([^\s"'`,;<>]+)"#
    ))
});
/// Opsi baris perintah: --password rahasia, --token rahasia (bentuk = sudah ditangkap KEY_VALUE).
static CLI_OPTION: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)((?<!\S)--?(?:password|passwd|pass|token|secret|api-key|apikey|auth-token)[ \t]+)(?!-)(?!\*\*\*)(\S+)"#,
    )
});
/// mysql -pRAHASIA (biasa terlihat di ps / riwayat).
static MYSQL_P: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(\b(?:mysql|mysqldump|mysqladmin|mariadb|mariadb-dump)\b[^\n]*?(?<!\S)-p)(?!\*\*\*)([^\s-]\S*)"#,
    )
});
static PHP_DEFINE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(define\s*\(\s*['"][A-Z0-9_]*(?:PASSWORD|PASS|SECRET|KEY|TOKEN|SALT|NONCE)[A-Z0-9_]*['"]\s*,\s*)(['"])[^'"\n]*\2"#,
    )
});
static SQL_IDENTIFIED: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"(?i)(identified\s+(?:with\s+\S+\s+)?by\s+(?:password\s+)?)(['"])[^'"\n]*\2"#)
});
/// Hash kata sandi gaya crypt(3): $1$, $2y$, $5$, $6$, $y$, $apr1$, $argon2id$ … (/etc/shadow, .htpasswd).
static CRYPT_HASH: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\$(?:1|2[abxy]?|5|6|7|y|gy|apr1|argon2(?:id|i|d))\$[^\s:]+"#));

/// Ganti semua kecocokan. Bila mesin regex menyerah (batas backtracking), seluruh teks disamarkan:
/// lebih baik agen tidak melihat apa-apa daripada rahasia lolos.
fn replace_all(re: &Regex, text: String, rep: impl fancy_regex::Replacer) -> String {
    match re.try_replacen(&text, 0, rep) {
        Ok(Cow::Borrowed(_)) => text,
        Ok(Cow::Owned(s)) => s,
        Err(_) => "[disamarkan GoShell: teks terlalu rumit untuk disaring]".into(),
    }
}

/// Penyaring untuk `error.log` (setara `LogRedact.Apply`).
pub fn log_redact(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let t = replace_all(&QUERY_PARAM, text.to_string(), "${1}***");
    let t = replace_all(&AUTH_HEADER, t, "${1} ***");
    replace_all(&URL_CRED, t, "${1}***:***@")
}

/// Penyaring untuk teks yang dikirim ke penyedia AI (setara `SecretRedact.Apply`).
pub fn redact_secrets(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let t = log_redact(text);
    let t = replace_all(&PEM_KEY, t, |c: &Captures| {
        let (k, b) = (&c[1], c.get(2).map_or("", |m| m.as_str()));
        format!(
            "-----BEGIN {k}PRIVATE KEY{b}----- [disamarkan GoShell] -----END {k}PRIVATE KEY{b}-----"
        )
    });
    let t = replace_all(&KNOWN_TOKEN, t, MASK);
    let t = replace_all(&PHP_DEFINE, t, "${1}${2}***${2}");
    let t = replace_all(&SQL_IDENTIFIED, t, "${1}${2}***${2}");
    let t = replace_all(&KEY_VALUE, t, "${1}${2}***");
    let t = replace_all(&CLI_OPTION, t, "${1}***");
    let t = replace_all(&MYSQL_P, t, "${1}***");
    replace_all(&CRYPT_HASH, t, MASK)
}
