using System;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace GoShell;

// AGEN-AI — teks untuk eksekusi perintah agen di tab terminal (docs/RENCANA-AGEN-AI.md §5.4).
// Tanpa ketergantungan UI (diuji unit).
internal static class AgentText
{
    public const int OutputMaxBytes = 32 * 1024;
    public const int OutputMaxLines = 400;

    /// <summary>
    /// Lingkungan non-interaktif, dijalankan sekali per tab lewat <see cref="Wrap"/> sekaligus sebagai uji shell POSIX:
    /// bila penanda selesainya tidak kembali, shell server bukan sh/bash/zsh (mis. PowerShell, CLI perangkat jaringan).
    /// Sekaligus memastikan baris berawalan spasi (semua perintah agen) tidak masuk riwayat shell: bash tanpa
    /// <c>ignorespace</c> di HISTCONTROL (mis. RHEL) mendapat tambahan itu, zsh mendapat HIST_IGNORE_SPACE.
    /// </summary>
    public const string EnvCommand =
        "export PAGER=cat SYSTEMD_PAGER=cat GIT_PAGER=cat MANPAGER=cat LESS=-FRX DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a; " +
        "case \":${HISTCONTROL-}:\" in *:ignorespace:*|*:ignoreboth:*) ;; *) HISTCONTROL=\"ignorespace${HISTCONTROL:+:$HISTCONTROL}\" ;; esac; " +
        "[ -n \"${ZSH_VERSION-}\" ] && setopt HIST_IGNORE_SPACE; :";

    /// <summary>Teks pengganti baris persiapan di layar tab (pembungkus aslinya disembunyikan term.js).</summary>
    public const string EnvNote = "GoShell menyiapkan tab untuk agen";

    /// <summary>
    /// Alasan perintah ditolak karena berisi karakter yang membuat perintah yang DIJALANKAN berbeda dari yang TERLIHAT
    /// di dialog persetujuan: karakter kontrol (^A, ^U, ^W, ESC … adalah tombol penyunting baris di readline), Tab
    /// (memicu pelengkapan otomatis), karakter Unicode tak terlihat/pembalik arah teks, dan spasi tidak standar.
    /// Null bila aman. Baris baru boleh (diketik sebagai Enter).
    /// </summary>
    public static string? HiddenCharsReason(string command)
    {
        foreach (var r in (command ?? "").EnumerateRunes())
        {
            var v = r.Value;
            if (v is '\n' or '\r' or ' ') continue;
            if (v == '\t')
                return "Perintah berisi karakter Tab. Di shell interaktif Tab memicu pelengkapan otomatis sehingga perintah bisa berubah — ganti Tab dengan spasi.";
            var cat = Rune.GetUnicodeCategory(r);
            if (cat == UnicodeCategory.Control)
                return $"Perintah berisi karakter kontrol tak terlihat (U+{v:X4}). Karakter seperti ini bisa menyunting baris perintah di shell sehingga yang dijalankan berbeda dari yang terlihat.";
            if (cat is UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator)
                return $"Perintah berisi karakter Unicode tak terlihat atau pembalik arah teks (U+{v:X4}) yang bisa menyamarkan isi perintah.";
            if (cat == UnicodeCategory.SpaceSeparator)
                return $"Perintah berisi spasi tidak standar (U+{v:X4}). Pakai spasi biasa.";
            if (cat is UnicodeCategory.PrivateUse or UnicodeCategory.OtherNotAssigned || v == 0xFFFD)
                return $"Perintah berisi karakter tidak dikenal (U+{v:X4}).";
        }
        return null;
    }

    /// <summary>Teks dari agen untuk ditampilkan (mis. alasan): karakter kontrol/tak terlihat dibuang, spasi aneh jadi spasi.</summary>
    public static string Visible(string text)
    {
        var sb = new StringBuilder();
        foreach (var r in (text ?? "").EnumerateRunes())
        {
            var cat = Rune.GetUnicodeCategory(r);
            if (r.Value == '\n') sb.Append('\n');
            else if (cat == UnicodeCategory.SpaceSeparator || r.Value == '\t') sb.Append(' ');
            else if (cat is UnicodeCategory.Control or UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator) continue;
            else sb.Append(r.ToString());
        }
        return sb.ToString();
    }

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
        // Pertahanan berlapis: AgentHub sudah menolak perintah seperti ini sebelum dialog persetujuan
        if (HiddenCharsReason(command) is { } why) throw new ArgumentException(why, nameof(command));
        var body = command.Replace("\r\n", "\n").Replace('\r', '\n').TrimEnd('\n').Replace("\n", "\r");
        return $" printf '\\033]133;C;{nonce}\\007'; {{ {body}\r}} ; printf '\\033]133;D;%s;{nonce}\\007' \"$?\"\r";
    }

    private static readonly Regex Ansi = new(@"\x1b(\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[PX^_][^\x1b]*\x1b\\|[@-Z\\-_])", RegexOptions.Compiled);

    public static string StripAnsi(string s) => Ansi.Replace(s, "").Replace("\r", "");

    /// <summary>Saring rahasia & potong output untuk agen: kepala + ekor bila terlalu panjang.</summary>
    public static (string Text, bool Truncated) ForAgent(string text, int maxLines = OutputMaxLines, int maxBytes = OutputMaxBytes)
    {
        text = SecretRedact.Apply(StripAnsi(text ?? "")).TrimEnd();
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
    /// <summary>Baris terakhir layar tampak seperti prompt shell yang siap menerima perintah ($ # % &gt; ❯).</summary>
    public static bool LooksLikeShellPrompt(string lastLine)
    {
        var l = StripAnsi(lastLine ?? "").TrimEnd();
        return l.Length > 0 && Regex.IsMatch(l, @"[$#%>❯»]$") && !LooksLikeInputPrompt(l);
    }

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
