using System.Text.RegularExpressions;

namespace GoShell;

/// <summary>Deteksi perintah shell berisiko sebelum snippet dijalankan (tanpa ketergantungan UI, bisa diuji unit).</summary>
internal static class CommandSafety
{
    private static readonly (Regex Re, string Why)[] Rules =
    [
        (new(@"\brm\s+(-\S+\s+)*(/|/\*|~|~/\*|\*)(\s|;|&|\||$)", RegexOptions.Compiled), "menghapus folder root/home atau semua berkas"),
        (new(@"\brm\s+-[a-zA-Z]*([rR][a-zA-Z]*[fF]|[fF][a-zA-Z]*[rR])", RegexOptions.Compiled), "menghapus berkas/folder secara paksa dan rekursif (rm -rf)"),
        (new(@"\b(mkfs(\.\w+)?|wipefs|fdisk|parted|sfdisk)\b", RegexOptions.Compiled), "memformat atau mengubah partisi disk"),
        (new(@"\bdd\b[^;|&]*\bof=/dev/", RegexOptions.Compiled), "menulis langsung ke perangkat disk (dd of=/dev/…)"),
        (new(@">\s*/dev/(sd|nvme|vd|hd|xvd)", RegexOptions.Compiled), "menimpa perangkat disk"),
        (new(@"(^|[;&|]\s*|\bsudo\s+)(shutdown|reboot|poweroff|halt)\b|\binit\s+[06]\b|\bsystemctl\s+(reboot|poweroff|halt)\b", RegexOptions.Compiled), "mematikan atau me-restart server"),
        (new(@"\bsystemctl\s+(stop|disable|mask)\b", RegexOptions.Compiled), "menghentikan atau menonaktifkan layanan"),
        (new(@"\b(drop\s+(database|schema|table)|truncate\s+(table\s+)?\w)", RegexOptions.Compiled | RegexOptions.IgnoreCase), "menghapus database/tabel"),
        (new(@"\bchmod\s+(-[a-zA-Z]*R[a-zA-Z]*\s+)?[0-7]*777\s+/(\s|$)|\bch(own|mod)\s+-[a-zA-Z]*R[a-zA-Z]*\s+\S+\s+/(\s|$)", RegexOptions.Compiled), "mengubah izin/pemilik seluruh sistem berkas"),
        (new(@"\b(iptables|ip6tables)\s+(-F|--flush)\b|\bufw\s+(disable|reset)\b|\bnft\s+flush\b", RegexOptions.Compiled), "mengosongkan aturan firewall"),
        (new(@"\buserdel\b|\bpasswd\s+-d\b", RegexOptions.Compiled), "menghapus pengguna atau kata sandinya"),
        (new(@"\bkill(all)?\s+-9\s+-1\b|:\(\)\s*\{\s*:\|:&\s*\}\s*;\s*:", RegexOptions.Compiled), "menghentikan semua proses"),
    ];

    /// <summary>Alasan perintah dianggap berisiko, atau null bila tidak terdeteksi.</summary>
    public static string? DangerReason(string command)
    {
        foreach (var (re, why) in Rules)
            if (re.IsMatch(command)) return "Perintah ini " + why + ".";
        return null;
    }
}
