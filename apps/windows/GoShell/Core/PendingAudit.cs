using System;
using System.IO;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace GoShell;

/// <summary>
/// Antrean kejadian audit dari proses pembantu (askpass) yang tidak punya akses ke vault.
/// Hanya berisi data non-rahasia (host, fingerprint, keputusan). App utama memindahkannya ke
/// audit log terenkripsi lewat <see cref="Drain"/>; isi antrean ditandai "via askpass".
/// </summary>
internal static class PendingAudit
{
    private static string FilePath => Path.Combine(Config.LocalDir, "pending-audit.jsonl");

    private sealed record Item(string Kind, string Target, string Detail, bool Ok, long Ts);

    /// <summary>Dipanggil proses askpass setelah pengguna menjawab dialog fingerprint OpenSSH.</summary>
    public static void HostKeyDecision(string prompt, bool trusted)
    {
        try
        {
            var host = Regex.Match(prompt, @"host '([^']+)'").Groups[1].Value;
            var fp = Regex.Match(prompt, @"fingerprint is (\S+?)\.?(\s|$)").Groups[1].Value;
            var algo = Regex.Match(prompt, @"(\S+) key fingerprint is").Groups[1].Value;
            var item = new Item(trusted ? "hostkey.trusted" : "hostkey.rejected", host.Length > 0 ? host : "?",
                $"{algo} {fp} (terminal/OpenSSH, via askpass)".Trim(), trusted, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
            File.AppendAllText(FilePath, JsonSerializer.Serialize(item) + "\n");
        }
        catch { }
    }

    /// <summary>Pindahkan antrean ke audit log (dipanggil app utama saat vault terbuka).</summary>
    public static void Drain(Action<string, string, string, bool> audit)
    {
        string[] lines;
        try
        {
            if (!File.Exists(FilePath)) return;
            var tmp = FilePath + ".proses";
            File.Move(FilePath, tmp, true);
            lines = File.ReadAllLines(tmp);
            File.Delete(tmp);
        }
        catch { return; }
        foreach (var l in lines)
        {
            try
            {
                if (JsonSerializer.Deserialize<Item>(l) is { } i)
                    audit(i.Kind, i.Target, $"{i.Detail} @ {DateTimeOffset.FromUnixTimeMilliseconds(i.Ts):yyyy-MM-dd HH:mm:ss}Z", i.Ok);
            }
            catch { }
        }
    }
}
