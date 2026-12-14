using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell;

/// <summary>Formulir "Buat laporan" dari skrinsut terpilih: lewat Agen AI atau laporan sederhana (docs/RENCANA-SKRINSUT.md §4.2–4.3).</summary>
internal static class ReportDialog
{
    private static AppModel M => App.Model;
    private const string SimpleId = "sederhana";
    private const string LastAgentKey = "shots.reportAgent";

    public static string ReportRoot
    {
        get
        {
#if DEBUG
            // Uji dengan vault demo: laporan di folder data uji, bukan Dokumen pengguna
            if (Environment.GetEnvironmentVariable("GOSHELL_DATA_DIR") is { Length: > 0 } test) return Path.Combine(test, "Laporan");
#endif
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "GoShell", "Laporan");
        }
    }

    /// <summary>Pilihan pembuat laporan: agen yang terpasang (bila fitur Agen AI aktif) + laporan sederhana.</summary>
    private static List<(string Id, string Label)> Makers()
    {
        var list = new List<(string, string)>();
        if (AgentHub.Enabled)
        {
            if (AgentLauncher.FindClaude() != null) list.Add(("claude", "Claude Code"));
            if (AgentLauncher.FindCodex() != null) list.Add(("codex", "Codex"));
            if (AgentLauncher.FindAntigravity() != null) list.Add(("antigravity", "Antigravity"));
        }
        list.Add((SimpleId, "Laporan sederhana (tanpa AI)"));
        return list;
    }

    public static async Task Show(IReadOnlyList<string> paths)
    {
        if (paths.Count == 0) return;
        var kinds = Enum.GetValues<ReportKind>();
        var kind = new ComboBox { MinWidth = 220 };
        foreach (var kk in kinds) kind.Items.Add(ReportBuilder.KindLabel(kk));
        kind.SelectedIndex = 0;
        var title = new TextBox { PlaceholderText = "Judul laporan", MinWidth = 520 };
        void DefaultTitle() => title.PlaceholderText =
            $"{ReportBuilder.KindLabel(kinds[Math.Max(0, kind.SelectedIndex)])} {DateTime.Now.ToString("d MMMM yyyy", new System.Globalization.CultureInfo("id-ID"))}";
        DefaultTitle();
        kind.SelectionChanged += (_, _) => DefaultTitle();
        var note = new TextBox
        {
            PlaceholderText = "Catatan tambahan untuk laporan (opsional): konteks, tiket, siapa yang meminta…",
            AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, Height = 90, MinWidth = 520,
        };
        var makers = Makers();
        var maker = new ComboBox { MinWidth = 260 };
        foreach (var mk in makers) maker.Items.Add(mk.Label);
        var last = Settings.Str(LastAgentKey);
        var idx = makers.FindIndex(x => x.Id == last);
        maker.SelectedIndex = idx >= 0 ? idx : 0;
        var warn = Ui.Text("", 12, FontWeights.SemiBold, Theme.Brush(Theme.Orange), wrap: true);
        void Warn()
        {
            var id = makers[Math.Max(0, maker.SelectedIndex)].Id;
            warn.Text = id == SimpleId
                ? "⚠ Folder laporan (gambar + teks) TIDAK terenkripsi — memang untuk dibagikan. Periksa gambar sebelum dikirim ke orang lain."
                : $"⚠ Folder laporan TIDAK terenkripsi, dan {paths.Count} gambar beserta catatan & teks terminal tersaring akan dibaca agen dan " +
                  "dikirim ke layanan AI-nya (Anthropic / OpenAI / Google). Gambar tidak bisa disaring otomatis — pastikan tidak ada rahasia yang terlihat.";
        }
        Warn();
        maker.SelectionChanged += (_, _) => Warn();

        var form = Ui.Col(12,
            Ui.Secondary($"{paths.Count} skrinsut dipilih. Laporan disimpan di {ReportRoot}\\<tanggal>-<judul>.", 12, true),
            Ui.Columns("Auto,*", 12, Ui.Text("Jenis", 13), kind),
            title, note,
            Ui.Columns("Auto,*", 12, Ui.Text("Dibuat oleh", 13), maker),
            warn);
        var d = Ui.Dialog("Buat laporan dari skrinsut", form, "Buat laporan", "Batal");
        d.Resources["ContentDialogMaxWidth"] = 700.0;
        if (await d.ShowAsync() != ContentDialogResult.Primary) { _ = ScreenshotsDialog.Show(select: true, preselected: paths); return; }

        var k = kinds[Math.Max(0, kind.SelectedIndex)];
        var t = title.Text.Trim().Length > 0 ? title.Text.Trim() : title.PlaceholderText;
        var n = note.Text.Replace("\r\n", "\n").Replace('\r', '\n').Trim();
        var mkId = makers[Math.Max(0, maker.SelectedIndex)].Id;
        Settings.Set(LastAgentKey, mkId);
        await Create(paths, k, t, n.Length == 0 ? null : n, mkId);
    }

    private static async Task Create(IReadOnlyList<string> paths, ReportKind kind, string title, string? note, string maker)
    {
        if (M.RecordingKey is not { } key) { M.Flash("Buka vault dulu"); return; }
        string folder;
        List<ReportItem> items;
        try
        {
            (folder, items) = await Task.Run(() =>
            {
                Directory.CreateDirectory(ReportRoot);
                var name = ReportBuilder.FolderName(DateTime.Now, title);
                var dir = Path.Combine(ReportRoot, name);
                for (var i = 2; Directory.Exists(dir); i++) dir = Path.Combine(ReportRoot, $"{name}-{i}");
                Directory.CreateDirectory(Path.Combine(dir, "gambar"));
                var rows = new List<(string Id, ShotMeta Meta, byte[] Png)>();
                foreach (var p in paths)
                {
                    using var fs = File.OpenRead(p);
                    var (meta, png) = ShotFile.ReadAll(fs, key);
                    rows.Add((ShotFile.Id(p), meta, png));
                }
                var list = new List<ReportItem>();
                foreach (var (r, i) in rows.OrderBy(r => r.Meta.Time).Select((r, i) => (r, i)))
                {
                    var file = ReportBuilder.ImageFile(i, r.Id);
                    File.WriteAllBytes(Path.Combine(dir, file.Replace('/', '\\')), r.Png);
                    list.Add(new ReportItem(r.Id, file, r.Meta));
                }
                File.WriteAllText(Path.Combine(dir, ReportBuilder.MaterialsFile), ReportBuilder.Materials(title, kind, note, list), new UTF8Encoding(false));
                return (dir, list);
            });
        }
        catch (Exception e) { M.Flash("Laporan gagal dibuat: " + e.Message); return; }
        finally { CryptographicOperations.ZeroMemory(key); }

        if (maker == SimpleId)
        {
            var now = DateTimeOffset.Now;
            File.WriteAllText(Path.Combine(folder, "laporan.md"), ReportBuilder.SimpleMarkdown(title, kind, note, now, items), new UTF8Encoding(false));
            File.WriteAllText(Path.Combine(folder, "laporan.html"), ReportBuilder.SimpleHtml(title, kind, note, now, items), new UTF8Encoding(false));
            M.Audit("report.create", folder, $"{ReportBuilder.KindLabel(kind)} · {items.Count} gambar · sederhana");
            M.Flash($"Laporan dibuat: {Path.GetFileName(folder)}");
            Ui.OpenFolder(folder);
            return;
        }

        // Agen AI: tugas ditulis di folder kerja agen, folder laporan diberikan lewat --add-dir
        var work = Path.Combine(Config.LocalDir, "agent", maker);
        Directory.CreateDirectory(work);
        File.WriteAllText(Path.Combine(work, ReportBuilder.TaskFile), ReportBuilder.AgentTask(title, kind, note, folder, items), new UTF8Encoding(false));
        if (AgentLauncher.Open(M, maker, new AgentLauncher.AgentStart(ReportBuilder.AgentPrompt, [folder])) is { } err)
        {
            M.Flash(err);
            return;
        }
        M.Audit("report.create", folder, $"{ReportBuilder.KindLabel(kind)} · {items.Count} gambar · agen {maker}");
        M.Flash($"Agen menyusun laporan di {Path.GetFileName(folder)} — lihat tab agen");
    }
}
