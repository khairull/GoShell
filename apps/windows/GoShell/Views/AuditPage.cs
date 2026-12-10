using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Audit log terenkripsi perangkat ini (docs/RANCANGAN.md §8.4): filter rentang & jenis,
/// status integritas rantai, dan ekspor CSV.
/// </summary>
internal sealed class AuditPage : PageBase
{
    private static readonly CultureInfo Id = new("id-ID");
    private static readonly (string Label, int Days)[] Ranges = [("24 jam", 1), ("7 hari", 7), ("30 hari", 30), ("90 hari", 90), ("1 tahun", 365)];

    /// <summary>Kelompok jenis kejadian untuk filter (prefix `kind`).</summary>
    private static readonly (string Label, string? Prefix)[] Kinds =
        [("Semua", null), ("SSH", "ssh."), ("Host key", "hostkey."), ("SFTP", "sftp."), ("Database", "db."), ("Vault & key", "vault.|key.|host."), ("Agen AI", "ai."), ("Sync & lainnya", "sync.|audit.|update.")];

    private readonly StackPanel _summary = Ui.Col(10);
    private readonly StackPanel _list = Ui.Col(6);
    private readonly Border _rangeHost = new();
    private int _range = 1, _kind;
    private string _query = "";
    private bool _failedOnly;
    private bool _dismissedIntegrityWarn;
    private AuditReport? _report;

    public AuditPage() : base("data")
    {
        var export = Ui.Primary("Ekspor CSV", G.Export, () => _ = Export());
        var refresh = Ui.IconBtn(G.Refresh, "Muat ulang", () => { _dismissedIntegrityWarn = false; Load(); M.Flash("Audit dimuat ulang"); }).With(b => b.Background = Theme.Ink(0.07));
        var header = Ui.Header("Audit", "Jejak aktivitas di PC ini — terenkripsi, tahan ubah, tidak ikut sync", refresh, export);

        BuildRange();
        var kind = new ComboBox { MinWidth = 170 };
        foreach (var k in Kinds) kind.Items.Add(k.Label);
        kind.SelectedIndex = 0;
        kind.SelectionChanged += (_, _) => { _kind = Math.Max(0, kind.SelectedIndex); RenderList(); };
        var failed = new CheckBox { Content = "Hanya yang gagal", MinWidth = 0 };
        failed.Checked += (_, _) => { _failedOnly = true; RenderList(); };
        failed.Unchecked += (_, _) => { _failedOnly = false; RenderList(); };
        var search = Ui.Search("Cari target / detail…", "", q => { _query = q; RenderList(); }, 220);
        var filters = Ui.Row(10, _rangeHost, kind, failed, search);
        filters.VerticalAlignment = VerticalAlignment.Center;

        Children.Add(Ui.Page(Ui.Col(18, header, filters), Ui.Col(18, _summary, _list), gap: 18));
        Load();
    }

    protected override void Render() => Load();

    /// <summary>Ui.Segmented tidak menyimpan state: bangun ulang agar sorotan pindah.</summary>
    private void BuildRange() =>
        _rangeHost.Child = Ui.Segmented(Ranges.Select(r => r.Label).ToArray(), _range, i => { _range = i; BuildRange(); Load(); });

    private DateTimeOffset From => DateTimeOffset.Now.AddDays(-Ranges[_range].Days);

    private void Load()
    {
        try { _report = M.AuditEntries(From, DateTimeOffset.Now.AddMinutes(1)); }
        catch (Exception e) { _report = null; M.Flash(Errors.Text(e)); }
        RenderSummary();
        RenderList();
    }

    private void RenderSummary()
    {
        _summary.Children.Clear();
        if (_report == null)
        {
            _summary.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = "Audit log tidak tersedia", Message = "Buka kunci vault untuk membaca audit log." });
            return;
        }
        if (_report.Verified)
        {
            var bar = new InfoBar
            {
                IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Success,
                Title = "Integritas terverifikasi",
                Message = $"{_report.Entries.Length} kejadian dalam {Ranges[_range].Label} terakhir — rantai hash utuh, tidak ada baris yang diubah, dihapus, atau ditukar."
            };
            _summary.Children.Add(bar);
        }
        else if (!_dismissedIntegrityWarn)
        {
            var resetBtn = Ui.Secondary("Hapus & Reset Log", G.Delete, () => _ = ResetAuditLogsAsync());
            var bar = new InfoBar
            {
                IsOpen = true,
                IsClosable = true,
                Severity = InfoBarSeverity.Error,
                Title = "Integritas BERMASALAH",
                Message = string.Join("\n", _report.Problems.Take(6)) + (_report.Problems.Length > 6 ? $"\n… dan {_report.Problems.Length - 6} masalah lain" : ""),
                ActionButton = resetBtn,
            };
            bar.Closed += (_, _) => _dismissedIntegrityWarn = true;
            _summary.Children.Add(bar);
        }

        // Ringkasan per kelompok
        var stats = new Grid { ColumnSpacing = 10 };
        (string label, int n, string tint)[] items =
        [
            ("Sesi & koneksi SSH", Count("ssh."), "#3B82F6"), ("SFTP", Count("sftp."), "#06B6D4"),
            ("Database", Count("db."), "#F97316"), ("Gagal", _report.Entries.Count(e => !e.Ok), "#E5484D"),
        ];
        for (int i = 0; i < items.Length; i++)
        {
            stats.ColumnDefinitions.Add(new ColumnDefinition());
            var c = Ui.Card(Ui.Col(4, Ui.Text(items[i].n.ToString(), 20, FontWeights.Bold, Theme.Brush(items[i].tint)), Ui.Secondary(items[i].label, 12)), 12, 12);
            Grid.SetColumn(c, i);
            stats.Children.Add(c);
        }
        _summary.Children.Add(stats);
    }

    private int Count(string prefix) => _report?.Entries.Count(e => e.Kind.StartsWith(prefix, StringComparison.Ordinal)) ?? 0;

    private IEnumerable<AuditEntry> Filtered()
    {
        if (_report == null) return [];
        var prefixes = Kinds[_kind].Prefix?.Split('|');
        var q = _query.Trim().ToLowerInvariant();
        return _report.Entries
            .Where(e => prefixes == null || prefixes.Any(p => e.Kind.StartsWith(p, StringComparison.Ordinal)))
            .Where(e => !_failedOnly || !e.Ok)
            .Where(e => q.Length == 0 || e.Target.ToLowerInvariant().Contains(q) || e.Detail.ToLowerInvariant().Contains(q) || e.Kind.Contains(q))
            .OrderByDescending(e => e.Ts);
    }

    private void RenderList()
    {
        _list.Children.Clear();
        var rows = Filtered().Take(500).ToList();
        if (rows.Count == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Shield, "Tidak ada kejadian", "Belum ada aktivitas yang cocok dengan filter ini."));
            return;
        }
        foreach (var day in rows.GroupBy(e => Ui.FromMs(e.Ts).LocalDateTime.Date))
        {
            var title = day.Key == DateTime.Today ? "Hari ini" : day.Key == DateTime.Today.AddDays(-1) ? "Kemarin" : day.Key.ToString("dddd, d MMMM yyyy", Id);
            _list.Children.Add(Ui.Caps(title).With(t => t.Margin = new Thickness(0, 8, 0, 2)));
            foreach (var e in day) _list.Children.Add(Row(e));
        }
        if (rows.Count == 500) _list.Children.Add(Ui.Secondary("Menampilkan 500 kejadian terbaru. Ekspor CSV untuk data lengkap.", 12));
    }

    private UIElement Row(AuditEntry e)
    {
        var tint = e.Kind.Split('.')[0] switch
        {
            "ssh" => "#3B82F6", "hostkey" => "#EC4899", "sftp" => "#06B6D4", "db" => "#F97316",
            "vault" or "key" or "host" => "#F59E0B", _ => "#64748B",
        };
        var time = Ui.Text(Ui.FromMs(e.Ts).LocalDateTime.ToString("HH.mm.ss", Id), 12, fg: Theme.Text2, mono: true).With(t => t.Width = 64);
        var kind = new Border { Width = 150, Child = Ui.Badge(e.Kind, tint).With(b => b.HorizontalAlignment = HorizontalAlignment.Left) };
        var target = M.HideAddresses && e.Target.Contains('@') ? e.Target[..(e.Target.IndexOf('@') + 1)] + "••••••••" : e.Target;
        var info = Ui.Col(2,
            Ui.Text(target.Length > 0 ? target : "—", 12.5, FontWeights.Medium).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
            e.Detail.Length == 0 ? null : Ui.Text(e.Detail, 11.5, fg: Theme.Text2, mono: true).With(t => { t.TextTrimming = TextTrimming.CharacterEllipsis; t.IsTextSelectionEnabled = true; ToolTipService.SetToolTip(t, e.Detail); }));
        var status = Ui.Icon(e.Ok ? G.Check : G.Warning, 13, Theme.Brush(e.Ok ? Theme.Green : "#E5484D"));
        return Ui.HoverCard(Ui.Columns("Auto,Auto,*,Auto", 12, time, kind, info, status), 10);
    }

    private async Task ResetAuditLogsAsync()
    {
        if (!await Ui.Confirm(
                "Hapus & reset audit log bermasalah?",
                "Berkas audit log lama di PC ini (yang rusak atau dibuat dengan kunci vault sebelumnya) akan dihapus, lalu rantai audit baru akan dimulai ulang.",
                "Hapus & Reset")) return;
        try
        {
            if (System.IO.Directory.Exists(Config.AuditDir))
            {
                foreach (var f in System.IO.Directory.GetFiles(Config.AuditDir, "audit-*.log"))
                    try { System.IO.File.Delete(f); } catch { }
            }
            M.ApplyAuditRetention();
            M.Audit("audit.reset", "local", "Log audit bermasalah dibersihkan & rantai baru dimulai");
            _dismissedIntegrityWarn = false;
            Load();
            M.Flash("Audit log bermasalah berhasil dihapus & dimulai ulang");
        }
        catch (Exception e) { M.Flash("Gagal mereset audit log: " + Errors.Text(e)); }
    }

    private async Task Export()
    {
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"goshell-audit-{DateTime.Now:yyyyMMdd-HHmm}" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add("CSV (Excel)", [".csv"]);
        var f = await picker.PickSaveFileAsync();
        if (f == null) return;
        try
        {
            var path = f.Path;
            var n = await Task.Run(() => M.ExportAudit(path, From, DateTimeOffset.Now.AddMinutes(1)));
            M.Flash($"{n} kejadian diekspor ke {f.Name}");
            Load();
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }
}
