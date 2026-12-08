using System;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace GoShell;

// EKSPERIMEN-AGEN-AI — teks untuk eksekusi perintah agen di tab terminal (docs/RENCANA-AGEN-AI.md §5.4).
// Tanpa ketergantungan UI (diuji unit).
internal static class AgentText
{
    public const int OutputMaxBytes = 32 * 1024;
    public const int OutputMaxLines = 400;

    /// <summary>Lingkungan non-interaktif, diketik sekali per tab (diawali spasi agar tidak masuk riwayat shell).</summary>
    public const string EnvLine =
        " export PAGER=cat SYSTEMD_PAGER=cat GIT_PAGER=cat MANPAGER=cat LESS=-FRX DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a\r";

    /// <summary>Nonce acak per perintah (12 heksa) — penanda selesai palsu dari output server tidak cocok (A7).</summary>
    public static string NewNonce() => Convert.ToHexString(RandomNumberGenerator.GetBytes(6)).ToLowerInvariant();

    /// <summary>Token acak per tab agen.</summary>
    public static string NewToken() => Convert.ToHexString(RandomNumberGenerator.GetBytes(24)).ToLowerInvariant();

    /// <summary>
    /// Pembungkus POSIX: OSC 133;C sebelum perintah, OSC 133;D;&lt;exit&gt; sesudahnya, keduanya membawa nonce.
    /// Perintah dibungkus <c>{ … \n}</c> agar komentar / <c>&amp;</c> di akhir perintah tidak memakan penanda selesai.
    /// Diawali spasi agar tidak masuk riwayat shell. Baris baru diketik sebagai Enter (\r).
    /// </summary>
    public static string Wrap(string command, string nonce)
    {
        if (!Regex.IsMatch(nonce, "^[0-9a-f]{6,32}$")) throw new ArgumentException("nonce tidak valid", nameof(nonce));
        var body = command.Replace("\r\n", "\n").Replace('\r', '\n').TrimEnd('\n').Replace("\n", "\r");
        return $" printf '\\033]133;C;{nonce}\\007'; {{ {body}\r}} ; printf '\\033]133;D;%s;{nonce}\\007' \"$?\"\r";
    }

    private static readonly Regex Ansi = new(@"\x1b(\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[PX^_][^\x1b]*\x1b\\|[@-Z\\-_])", RegexOptions.Compiled);

    public static string StripAnsi(string s) => Ansi.Replace(s, "").Replace("\r", "");

    /// <summary>Saring rahasia & potong output untuk agen: kepala + ekor bila terlalu panjang.</summary>
    public static (string Text, bool Truncated) ForAgent(string text, int maxLines = OutputMaxLines, int maxBytes = OutputMaxBytes)
    {
        text = LogRedact.Apply(StripAnsi(text ?? "")).TrimEnd();
        var truncated = false;
        var lines = text.Split('\n');
        if (lines.Length > maxLines)
        {
            var head = maxLines * 3 / 8;
            var tail = maxLines - head;
            text = string.Join('\n', lines.Take(head)) + $"\n… [{lines.Length - maxLines} baris dipotong] …\n" + string.Join('\n', lines.Skip(lines.Length - tail));
            truncated = true;
        }
        if (Encoding.UTF8.GetByteCount(text) > maxBytes)
        {
            var half = maxBytes / 2;
            text = text[..Math.Min(text.Length, half / 2)] + "\n… [dipotong karena terlalu besar] …\n" + text[^Math.Min(text.Length, half)..];
            truncated = true;
        }
        return (text, truncated);
    }

    private static readonly Regex PromptLine = new(
        @"(\[y/n\]|\(y/n\)|\[yes/no\]|\(yes/no(/\[fingerprint\])?\)|\[Y/n\]|\[y/N\]|password( for [^:]+)?:\s*$|passphrase[^:]*:\s*$|press (any key|enter|return)|--more--|\(end\)\s*$|continue\?\s*$|\?\s*\[[^\]]*\]\s*$|:\s*$)",
        RegexOptions.Compiled | RegexOptions.IgnoreCase);

    /// <summary>Baris terakhir layar tampak seperti prompt yang menunggu input (bukan prompt shell biasa).</summary>
    public static bool LooksLikeInputPrompt(string lastLine)
    {
        var l = StripAnsi(lastLine ?? "").TrimEnd();
        if (l.Length == 0) return false;
        // Prompt shell biasa ($ / # / %) bukan "menunggu input"
        if (Regex.IsMatch(l, @"[$#%>]\s*$") && !l.Contains("password", StringComparison.OrdinalIgnoreCase)) return false;
        return PromptLine.IsMatch(l);
    }

    /// <summary>Nama aman untuk agen: label host, atau "server-&lt;id&gt;" bila label kosong (alamat tidak dibocorkan).</summary>
    public static string ServerName(string label, string id) =>
        string.IsNullOrWhiteSpace(label) ? "server-" + new string(id.Where(char.IsLetterOrDigit).Take(6).ToArray()) : label.Trim();

    public static string TabId(Guid id) => "t" + id.ToString("N")[..6];

    public static string Sha256(string s) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(s ?? ""))).ToLowerInvariant()[..16];

    /// <summary>Batasi panjang teks untuk audit (detail audit core dipotong 1000 karakter).</summary>
    public static string Clip(string s, int max = 600) => s.Length <= max ? s : s[..max] + "…";
}
