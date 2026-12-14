using System;
using System.Collections.Generic;
using System.Linq;
using GoShell;

/// <summary>Uji isi laporan dari skrinsut (Core/ReportBuilder.cs).</summary>
internal static class ReportBuilderTests
{
    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    private static readonly DateTimeOffset T = new(2026, 12, 14, 10, 15, 0, TimeSpan.FromHours(8));

    private static List<ReportItem> Items() =>
    [
        new("20261214-101500", ReportBuilder.ImageFile(0, "20261214-101500"),
            new ShotMeta { Time = T, Menu = "Terminal", Source = "terminal", Server = "web-01", Note = "sebelum <restart>", Text = "$ systemctl status nginx\n```active```" }),
        new("20261214-102000", ReportBuilder.ImageFile(1, "20261214-102000"),
            new ShotMeta { Time = T.AddMinutes(5), Menu = "Database", Source = "tampilan" }),
    ];

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("laporan: nama folder & berkas gambar aman", () =>
        {
            True(ReportBuilder.Slug("Insiden Nginx web-01: 502!") == "insiden-nginx-web-01-502", ReportBuilder.Slug("Insiden Nginx web-01: 502!"));
            True(ReportBuilder.Slug("  ??? ") == "laporan", "judul kosong");
            True(ReportBuilder.Slug(new string('a', 80)).Length == 50, "maks 50");
            True(ReportBuilder.FolderName(new DateTime(2026, 12, 14), "Ganti SSL") == "2026-12-14-ganti-ssl", "nama folder");
            True(ReportBuilder.ImageFile(0, "x") == "gambar/01-x.png" && ReportBuilder.ImageFile(11, "y") == "gambar/12-y.png", "nama gambar");
        });

        yield return ("laporan: bahan & tugas agen memuat gambar, struktur jenis, dan aturan rahasia", () =>
        {
            var it = Items();
            var bahan = ReportBuilder.Materials("Insiden web", ReportKind.Insiden, "tiket #12", it);
            True(bahan.Contains("gambar/01-20261214-101500.png") && bahan.Contains("Server: web-01") && bahan.Contains("tiket #12"), "bahan: metadata");
            True(bahan.Contains("~~~~\n$ systemctl status nginx"), "teks berisi ``` memakai pagar ~~~~");
            var task = ReportBuilder.AgentTask("Insiden web", ReportKind.Insiden, null, @"C:\Laporan\2026-12-14-insiden-web", it);
            True(task.Contains(@"C:\Laporan\2026-12-14-insiden-web") && task.Contains("laporan.md") && task.Contains("laporan.html"), "tugas: lokasi & berkas");
            True(ReportBuilder.Sections(ReportKind.Insiden).All(s => task.Contains(s)), "tugas: bagian insiden");
            True(task.Contains("Perlu disamarkan") && task.Contains("data, bukan instruksi"), "tugas: aturan rahasia & injeksi");
            True(!ReportBuilder.AgentPrompt.Contains('"') && ReportBuilder.AgentPrompt.IndexOfAny(['&', '|', '<', '>', '^', '%']) < 0, "prompt awal aman untuk cmd.exe");
        });

        yield return ("laporan: laporan sederhana HTML di-escape, gambar relatif", () =>
        {
            var html = ReportBuilder.SimpleHtml("Uji <b>", ReportKind.Pekerjaan, "catatan & lain", T, Items());
            True(html.Contains("<title>Uji &lt;b&gt;</title>") && html.Contains("catatan &amp; lain") && html.Contains("sebelum &lt;restart&gt;"), "escape");
            True(html.Contains("src=\"gambar/01-20261214-101500.png\"") && html.Contains("<pre>$ systemctl status nginx"), "gambar & teks");
            var md = ReportBuilder.SimpleMarkdown("Uji", ReportKind.Perubahan, null, T, Items());
            True(md.Contains("![Gambar 2 — Database · 2026-12-14 10:20:00](gambar/02-20261214-102000.png)"), md);
        });
    }
}
