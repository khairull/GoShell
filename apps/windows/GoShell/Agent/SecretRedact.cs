using System.Text.RegularExpressions;

namespace GoShell;

// AGEN-AI — penyaringan rahasia untuk teks yang DIKIRIM KE PENYEDIA AI (output perintah, layar tab) dan detail audit.
// Lebih ketat dari LogRedact (yang dibuat untuk error.log): kunci privat PEM, format token yang dikenal, pasangan
// kunci=nilai/kunci: nilai bernama rahasia, define() PHP, IDENTIFIED BY SQL, hash kata sandi /etc/shadow.
// Best effort: rahasia dengan format tak dikenal tetap bisa lolos — karena itu perintah yang membaca data rahasia
// diberi kelas "sensitif" (AgentPolicy) dan pengguna tetap memutuskan. Tanpa ketergantungan UI (diuji unit).
internal static class SecretRedact
{
    public const string Mask = "***";

    private const RegexOptions O = RegexOptions.Compiled | RegexOptions.CultureInvariant;

    /// <summary>Blok kunci privat (RSA/EC/OPENSSH/ENCRYPTED/PGP …), termasuk yang terpotong tanpa baris END.</summary>
    private static readonly Regex PemKey = new(
        @"-----BEGIN ((?:[A-Z0-9]+ )*)PRIVATE KEY( BLOCK)?-----[\s\S]*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----|\z)", O);

    /// <summary>Token dengan awalan khas penyedia (GitHub, GitLab, Slack, Google, Stripe, OpenAI/Anthropic, npm, AWS, JWT, HF, SendGrid, Telegram).</summary>
    private static readonly Regex KnownToken = new(
        @"(?<![A-Za-z0-9_])(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|glpat-[A-Za-z0-9_-]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}" +
        @"|AIza[0-9A-Za-z_-]{35}|(?:sk|rk|pk)_(?:live|test)_[0-9A-Za-z]{16,}|sk-(?:proj-|ant-|svcacct-|admin-)?[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36}" +
        @"|(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}|hf_[A-Za-z0-9]{30,}" +
        @"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}|\d{8,10}:AA[A-Za-z0-9_-]{33})(?![A-Za-z0-9_])", O);

    private const string SecretKey =
        @"(?:passw(?:or)?d|passwd|passphrase|(?<=[_.-])pwd(?![A-Za-z])|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|auth[_-]?(?:key|token)|credentials?|client[_-]?secret|dsn)";

    /// <summary>kunci=nilai, kunci: nilai, "kunci": "nilai", kunci => nilai dengan nama kunci berbau rahasia (satu baris).</summary>
    private static readonly Regex KeyValue = new(
        @"(?i)((?<![A-Za-z0-9])[A-Za-z0-9_.-]*" + SecretKey + @"[A-Za-z0-9_.-]*[""']?[ \t]*(?:=>|=|:)[ \t]*)([""']?)(?!\*\*\*)([^\s""'`,;<>]+)", O);

    /// <summary>Opsi baris perintah: --password rahasia, --token=rahasia (bentuk = sudah ditangkap KeyValue).</summary>
    private static readonly Regex CliOption = new(@"(?i)((?<!\S)--?(?:password|passwd|pass|token|secret|api-key|apikey|auth-token)[ \t]+)(?!-)(?!\*\*\*)(\S+)", O);

    /// <summary>mysql -pRAHASIA (biasa terlihat di ps / riwayat).</summary>
    private static readonly Regex MysqlP = new(@"(\b(?:mysql|mysqldump|mysqladmin|mariadb|mariadb-dump)\b[^\n]*?(?<!\S)-p)(?!\*\*\*)([^\s-]\S*)", O);

    private static readonly Regex PhpDefine = new(
        @"(?i)(define\s*\(\s*['""][A-Z0-9_]*(?:PASSWORD|PASS|SECRET|KEY|TOKEN|SALT|NONCE)[A-Z0-9_]*['""]\s*,\s*)(['""])[^'""\n]*\2", O);

    private static readonly Regex SqlIdentified = new(@"(?i)(identified\s+(?:with\s+\S+\s+)?by\s+(?:password\s+)?)(['""])[^'""\n]*\2", O);

    /// <summary>Hash kata sandi gaya crypt(3): $1$, $2y$, $5$, $6$, $y$, $apr1$, $argon2id$ … (/etc/shadow, .htpasswd).</summary>
    private static readonly Regex CryptHash = new(@"\$(?:1|2[abxy]?|5|6|7|y|gy|apr1|argon2(?:id|i|d))\$[^\s:]+", O);

    public static string Apply(string text)
    {
        if (string.IsNullOrEmpty(text)) return text;
        text = LogRedact.Apply(text);
        text = PemKey.Replace(text, m => $"-----BEGIN {m.Groups[1].Value}PRIVATE KEY{m.Groups[2].Value}----- [disamarkan GoShell] -----END {m.Groups[1].Value}PRIVATE KEY{m.Groups[2].Value}-----");
        text = KnownToken.Replace(text, Mask);
        text = PhpDefine.Replace(text, "$1$2" + Mask + "$2");
        text = SqlIdentified.Replace(text, "$1$2" + Mask + "$2");
        text = KeyValue.Replace(text, "$1$2" + Mask);
        text = CliOption.Replace(text, "$1" + Mask);
        text = MysqlP.Replace(text, "$1" + Mask);
        text = CryptHash.Replace(text, Mask);
        return text;
    }
}
