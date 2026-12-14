using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using GoShell;

/// <summary>Uji format skrinsut terenkripsi .gsshot (Core/ShotFile.cs).</summary>
internal static class ShotFileTests
{
    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    private static void Throws<T>(Action a, string what) where T : Exception
    {
        try { a(); }
        catch (T) { return; }
        throw new Exception(what + " — tidak gagal");
    }

    private static ShotMeta Meta() => new()
    {
        Time = new DateTimeOffset(2026, 12, 14, 10, 15, 0, TimeSpan.FromHours(8)),
        Menu = "Terminal", Source = "terminal", Server = "web-01", Tab = "web-01", Note = "sebelum restart",
        Width = 3, Height = 2, Text = "$ uptime\n 10:15 up 3 days",
    };

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("skrinsut: enkripsi lalu buka — metadata & PNG utuh, metadata bisa dibaca terpisah", () =>
        {
            var key = RandomNumberGenerator.GetBytes(32);
            var png = RandomNumberGenerator.GetBytes(5000);
            var bytes = ShotFile.Encrypt(key, Meta(), png);
            True(bytes.AsSpan(0, 4).SequenceEqual("GSSH"u8), "magic");
            True(bytes.AsSpan().IndexOf("sebelum restart"u8) < 0 && bytes.AsSpan().IndexOf("uptime"u8) < 0, "catatan & teks tidak tampak di berkas");
            var (m, p) = ShotFile.ReadAll(new MemoryStream(bytes), key);
            True(p.SequenceEqual(png), "PNG sama");
            True(m.Menu == "Terminal" && m.Source == "terminal" && m.Server == "web-01" && m.Note == "sebelum restart"
                 && m.Width == 3 && m.Height == 2 && m.Text!.Contains("uptime") && m.Time == Meta().Time, "metadata sama");
            True(ShotFile.ReadMeta(new MemoryStream(bytes), key).Note == "sebelum restart", "baca metadata saja");
        });

        yield return ("skrinsut: kunci lain / berkas diubah / bukan gsshot ditolak", () =>
        {
            var key = RandomNumberGenerator.GetBytes(32);
            var bytes = ShotFile.Encrypt(key, Meta(), [1, 2, 3]);
            Throws<InvalidDataException>(() => ShotFile.ReadAll(new MemoryStream(bytes), RandomNumberGenerator.GetBytes(32)), "kunci lain");
            var tampered = (byte[])bytes.Clone();
            tampered[^5] ^= 1;
            Throws<InvalidDataException>(() => ShotFile.ReadAll(new MemoryStream(tampered), key), "PNG diubah");
            var hdr = (byte[])bytes.Clone();
            hdr[10] ^= 1; // fileId berubah → kunci berkas & AAD berubah
            Throws<InvalidDataException>(() => ShotFile.ReadMeta(new MemoryStream(hdr), key), "header diubah");
            Throws<InvalidDataException>(() => ShotFile.ReadMeta(new MemoryStream("GSLG0000000000000000000000"u8.ToArray()), key), "magic lain");
            Throws<InvalidOperationException>(() => ShotFile.Encrypt([], Meta(), [1]), "vault terkunci");
        });

        yield return ("skrinsut: simpan ke folder bulan, nama unik, tulis ulang catatan", () =>
        {
            var dir = Path.Combine(Path.GetTempPath(), "goshell-shot-test-" + Guid.NewGuid().ToString("N")[..8]);
            try
            {
                var key = RandomNumberGenerator.GetBytes(32);
                var a = ShotFile.Save(dir, key, Meta(), [1]);
                var b = ShotFile.Save(dir, key, Meta(), [2]);
                True(Path.GetFileName(Path.GetDirectoryName(a)!) == "2026-12", $"folder bulan ({a})");
                True(ShotFile.Id(a) == "20261214-101500" && ShotFile.Id(b) == "20261214-101500-2", $"nama unik ({ShotFile.Id(a)}, {ShotFile.Id(b)})");
                ShotFile.Rewrite(b, key, m => { m.Note = "diubah"; return m; });
                using (var fs = File.OpenRead(b))
                {
                    var (m, p) = ShotFile.ReadAll(fs, key);
                    True(m.Note == "diubah" && p.SequenceEqual(new byte[] { 2 }), "catatan baru, gambar tetap");
                }
                True(ShotFile.List(dir).Count() == 2 && !Directory.EnumerateFiles(dir, "*.tmp", SearchOption.AllDirectories).Any(), "tanpa sisa .tmp");
            }
            finally { try { Directory.Delete(dir, true); } catch { } }
        });

        yield return ("skrinsut: pembersihan — umur lalu batas total, terlama dulu", () =>
        {
            var now = new DateTime(2026, 12, 14, 0, 0, 0, DateTimeKind.Utc);
            var files = new[]
            {
                ("lama", 100L, now.AddDays(-100)),
                ("a", 400L, now.AddDays(-10)),
                ("b", 400L, now.AddDays(-5)),
                ("c", 400L, now.AddDays(-1)),
            };
            True(ShotFile.Expired(files, 90, 0, now).SequenceEqual(["lama"]), "umur 90 hari");
            True(ShotFile.Expired(files, 90, 800, now).SequenceEqual(["lama", "a"]), "batas 800 byte");
            True(ShotFile.Expired(files, 0, 0, now).Count == 0, "tanpa batas");
            True(ShotFile.ExportName("20261214-101500", Meta()) == "20261214-101500_Terminal_web-01", "nama ekspor");
            True(ShotFile.ExportName("x", new ShotMeta { Menu = "Port Forwarding", Server = "a/b:c" }) == "x_Port_Forwarding_a_b_c", "karakter aman");
        });
    }
}
