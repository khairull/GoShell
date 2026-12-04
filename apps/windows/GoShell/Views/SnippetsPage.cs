using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Penyimpanan cakupan server per snippet (kosong = Global, terisi = khusus server tertentu).</summary>
internal static class SnippetScopes
{
    private static string StorePath => Path.Combine(Config.DataDir, "snippet-scopes.json");
    private static Dictionary<string, List<string>>? _cache;

    private static Dictionary<string, List<string>> Map()
    {
        if (_cache != null) return _cache;
        try
        {
            if (File.Exists(StorePath))
                _cache = JsonSerializer.Deserialize<Dictionary<string, List<string>>>(File.ReadAllText(StorePath)) ?? [];
            else _cache = [];
        }
        catch { _cache = []; }
        return _cache;
    }

    private static void Save()
    {
        try
        {
            Directory.CreateDirectory(Config.DataDir);
            File.WriteAllText(StorePath, JsonSerializer.Serialize(Map(), new JsonSerializerOptions { WriteIndented = true }));
        }
        catch { }
    }

    public static IReadOnlyList<string> GetHosts(string snippetId) =>
        !string.IsNullOrEmpty(snippetId) && Map().TryGetValue(snippetId, out var list) ? list : [];

    public static bool IsGlobal(string snippetId) => GetHosts(snippetId).Count == 0;

    public static bool MatchesHost(string snippetId, string? hostId)
    {
        var list = GetHosts(snippetId);
        if (list.Count == 0) return true;
        return !string.IsNullOrEmpty(hostId) && list.Contains(hostId);
    }

    public static void SetHosts(string snippetId, IEnumerable<string>? hostIds)
    {
        if (string.IsNullOrEmpty(snippetId)) return;
        var clean = (hostIds ?? []).Where(x => !string.IsNullOrWhiteSpace(x)).Distinct().ToList();
        var map = Map();
        if (clean.Count == 0) map.Remove(snippetId);
        else map[snippetId] = clean;
        Save();
    }

    public static void Remove(string snippetId)
    {
        if (string.IsNullOrEmpty(snippetId)) return;
        if (Map().Remove(snippetId)) Save();
    }
}

/// <summary>Perintah tersimpan: jalankan di tab aktif atau di banyak host sekaligus.</summary>
internal sealed class SnippetsPage : PageBase
{
    private readonly StackPanel _list = Ui.Col(10);
    private readonly Border _headerHost = new();
    private string _query = "";
    private int _scopeFilter;

    public SnippetsPage() : base("data", "sessions")
    {
        Children.Add(Ui.Scroll(Ui.Col(22, _headerHost, _list)));
        Render();
    }

    protected override void Render()
    {
        _headerHost.Child = Ui.Header("Snippets", "Perintah yang sering dipakai — jalankan di tab aktif atau di banyak server sekaligus.",
            TeamUi.ScopeFilter(_scopeFilter, i => { _scopeFilter = i; Render(); }),
            Ui.Search("Cari snippet…", _query, q => { _query = q; RenderListOnly(); }, 190),
            Ui.Primary("Snippet Baru", G.Add, () => _ = Editor(HostExt.BlankSnippet())));
        RenderListOnly();
    }

    private void RenderListOnly()
    {
        _list.Children.Clear();
        if (M.Snippets.Length == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Code, "Belum ada snippet", "Simpan perintah yang sering dipakai, lalu jalankan dengan satu klik.",
                Ui.Primary("Snippet Baru", G.Add, () => _ = Editor(HostExt.BlankSnippet()))));
            return;
        }
        var q = _query.Trim();
        // Salinan identik (pribadi / beberapa team) tampil sebagai satu baris
        var items = M.SnippetsShown.Where(s => AppModel.MatchScope(_scopeFilter, M.SourcesOf(s)) && (q.Length == 0 || s.Label.Contains(q, StringComparison.OrdinalIgnoreCase) || s.Command.Contains(q, StringComparison.OrdinalIgnoreCase))).ToList();
        if (items.Count == 0)
        {
            _list.Children.Add(Ui.Secondary("Tidak ada snippet yang cocok.").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.Margin = new Thickness(0, 60, 0, 0); }));
            return;
        }
        for (int i = 0; i < items.Count; i++)
        {
            var row = Row(items[i]);
            _list.Children.Add(row);
            Ui.StaggerIn(row, i);
        }
    }

    private FrameworkElement Row(Snippet s)
    {
        var icon = Ui.TintIcon(G.Code, "#8B5CF6", 40, 15, 11);
        var cmd = new Border
        {
            Background = Theme.Field, CornerRadius = new CornerRadius(7), Padding = new Thickness(9, 5, 9, 6), HorizontalAlignment = HorizontalAlignment.Left,
            Child = Ui.Text(s.Command, 12, fg: Theme.Text2, mono: true)
        };
        var isMemberRo = M.IsMemberTeamRecord(s.TeamId);
        var scopedIds = SnippetScopes.GetHosts(s.Id);
        UIElement scopeBadge;
        if (scopedIds.Count == 0)
        {
            scopeBadge = Ui.Badge("Global", Theme.Accent);
            ToolTipService.SetToolTip(scopeBadge, "Aktif di semua server");
        }
        else
        {
            var hostNames = scopedIds.Select(id => M.HostById(id)?.Title()).Where(n => !string.IsNullOrEmpty(n)).ToList();
            var labelText = hostNames.Count == 1 ? hostNames[0]! : $"{scopedIds.Count} server";
            scopeBadge = Ui.Badge(labelText, Theme.Accent2);
            ToolTipService.SetToolTip(scopeBadge, hostNames.Count > 0 ? "Khusus server: " + string.Join(", ", hostNames) : $"Khusus {scopedIds.Count} server tertentu");
        }
        var head = Ui.Row(8, Ui.Text(s.Label, 14, FontWeights.SemiBold), scopeBadge);
        foreach (var b in TeamUi.Badges(M.SourcesOf(s))) head.Children.Add(b);
        var info = Ui.Col(5, head, cmd);
        var active = M.ActiveSession;
        var inTab = Ui.Secondary("Tab aktif", G.Terminal, async () =>
        {
            if (active == null) return;
            var resolved = await PrepareAsync(s, active.Title);
            if (resolved == null) return;
            active.Send(resolved + "\r");
            M.FocusTab(M.Sessions.IndexOf(active) + 1);
        });
        inTab.IsEnabled = active != null;
        ToolTipService.SetToolTip(inTab, active == null ? "Tidak ada tab terminal yang terbuka" : $"Jalankan di {active.Title}");
        var run = Ui.Primary("Jalankan", G.Play, () => _ = RunDialog(s));
        var actions = Ui.Row(4, inTab, run,
            Ui.IconBtn(G.Copy, "Salin perintah", () => { Ui.CopyText(s.Command); M.Flash("Perintah disalin"); }),
            Ui.IconBtn(G.Edit, isMemberRo ? "Lihat" : "Edit", () => _ = Editor(s)),
            isMemberRo ? null : Ui.IconBtn(G.Delete, "Hapus", async () =>
            {
                var copies = M.CopiesOf(s);
                if (await Ui.Confirm($"Hapus “{s.Label}”?", M.DeleteNote(copies, x => x.TeamId, "Snippet akan dihapus dari semua perangkat.")))
                    M.DeleteCopies(copies, x => x.TeamId, x => { SnippetScopes.Remove(x.Id); M.Delete(x); });
            }, Theme.Brush("#E5484D")));
        return Ui.HoverCard(Ui.Columns("Auto,*,Auto", 14, icon, info, actions), 14);
    }

    /// <summary>Jalankan snippet di tab terminal aktif (menu Snippet di terminal): isi parameter & konfirmasi perintah berisiko.</summary>
    internal static async Task RunInActiveAsync(Snippet s)
    {
        if (App.Model.ActiveSession is not { } active) return;
        var cmd = await PrepareAsync(s, active.Title);
        if (cmd != null) active.Send(cmd + "\r");
    }

    /// <summary>Isi parameter, lalu minta konfirmasi bila perintah terdeteksi berisiko. null = batal.</summary>
    private static async Task<string?> PrepareAsync(Snippet s, string target)
    {
        var resolved = await ResolveParamsAsync(s);
        if (resolved == null) return null;
        if (CommandSafety.DangerReason(resolved) is { } why &&
            !await Ui.Confirm("Jalankan perintah berisiko?", $"{why}\n\n{resolved}\n\nTarget: {target}", "Tetap jalankan"))
            return null;
        return resolved;
    }

    /// <summary>Jika perintah memuat placeholder `{{nama}}` atau `{{nama=bawaan}}`, minta pengguna mengisinya lebih dulu.</summary>
    private static async Task<string?> ResolveParamsAsync(Snippet s)
    {
        var matches = System.Text.RegularExpressions.Regex.Matches(s.Command, @"\{\{\s*([A-Za-z0-9_.-]+)(?:=([^}]*))?\s*\}\}");
        if (matches.Count == 0) return s.Command;

        var vars = new List<(string Name, string DefaultVal)>();
        foreach (System.Text.RegularExpressions.Match m in matches)
        {
            var nm = m.Groups[1].Value;
            var def = m.Groups[2].Success ? m.Groups[2].Value : "";
            if (!vars.Any(v => v.Name == nm)) vars.Add((nm, def));
        }

        var boxes = new Dictionary<string, TextBox>();
        var col = Ui.Col(8, Ui.Secondary("Isi parameter untuk snippet ini sebelum dijalankan:", 12.5, true));
        foreach (var (nm, def) in vars)
        {
            var tb = Ui.Field(nm, def, mono: true);
            boxes[nm] = tb;
            col.Children.Add(Ui.Columns("140,*", 8, Ui.Text(nm, 12.5, FontWeights.SemiBold, mono: true).With(t => t.VerticalAlignment = VerticalAlignment.Center), tb));
        }
        col.Width = 440;
        var dlg = Ui.Dialog($"Parameter — {s.Label}", col, "Jalankan");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return null;

        return System.Text.RegularExpressions.Regex.Replace(s.Command, @"\{\{\s*([A-Za-z0-9_.-]+)(?:=([^}]*))?\s*\}\}", m =>
        {
            var nm = m.Groups[1].Value;
            return boxes.TryGetValue(nm, out var tb) ? tb.Text : m.Value;
        });
    }

    private async Task Editor(Snippet s)
    {
        var label = Ui.Field("Nama (mis. Cek log service)", s.Label);
        var cmd = new TextBox
        {
            AcceptsReturn = true,
            PlaceholderText = "Contoh: sudo journalctl -u {{service=nginx}} -n {{baris=100}}",
            FontFamily = Theme.MonoFont,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 95,
            IsSpellCheckEnabled = false,
        };
        cmd.Text = s.Command.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
        var paramHint = Ui.Secondary("Tip: gunakan {{nama_param}} atau {{nama_param=nilai_awal}} untuk parameter interaktif saat dijalankan.", 11.5, true);
        ContentDialog? d = null;
        var groupCopies = string.IsNullOrEmpty(s.Id) ? (IReadOnlyList<Snippet>)[] : M.CopiesOf(s);
        var (teamCard, isRo, teamSel) = TeamUi.ScopePickerMulti(TeamRecordKind.Snippet, s.Id, s.TeamId, s.ProposedTeamId, false, false,
            _ => d?.Hide(), M.WritableTeamIds(groupCopies, x => x.TeamId));

        // Cakupan server: Global atau Server Tertentu
        // Host khusus disimpan per id salinan; tampilkan sebagai kartu host gabungan
        var scopedIds = SnippetScopes.GetHosts(s.Id);
        var selectedHosts = new HashSet<string>(M.HostsShown.Where(h => M.CopiesOf(h).Any(c => scopedIds.Contains(c.Id))).Select(h => h.Id));
        bool specificMode = selectedHosts.Count > 0;
        var hostChecklist = Ui.Col(4);
        var hostPickerBox = new Border
        {
            Visibility = specificMode ? Visibility.Visible : Visibility.Collapsed,
            Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8), Padding = new Thickness(8),
            Child = new ScrollViewer { Content = hostChecklist, MaxHeight = 140 },
        };
        void RenderHostChecks()
        {
            hostChecklist.Children.Clear();
            if (M.Hosts.Length == 0)
            {
                hostChecklist.Children.Add(Ui.Secondary("Belum ada server tersimpan.", 11.5));
                return;
            }
            foreach (var h in M.HostsShown)
            {
                var hostId = h.Id;
                var cb = new CheckBox
                {
                    Content = $"{h.Title()}" + (string.IsNullOrEmpty(h.Group) ? "" : $"  ·  {h.Group}"),
                    IsChecked = selectedHosts.Contains(hostId),
                    IsEnabled = !isRo,
                    MinWidth = 0,
                };
                cb.Checked += (_, _) => selectedHosts.Add(hostId);
                cb.Unchecked += (_, _) => selectedHosts.Remove(hostId);
                hostChecklist.Children.Add(cb);
            }
        }
        RenderHostChecks();
        var scopeSeg = Ui.Segmented(["Global (Semua Server)", "Server Tertentu"], specificMode ? 1 : 0, i =>
        {
            specificMode = i == 1;
            hostPickerBox.Visibility = specificMode ? Visibility.Visible : Visibility.Collapsed;
        });
        var scopeSection = Ui.Col(6, Ui.Caps("Aktif untuk"), scopeSeg, hostPickerBox);

        var content = Ui.Col(10, teamCard, label, cmd, paramHint, scopeSection);
        content.Width = 460;
        d = Ui.Dialog(string.IsNullOrEmpty(s.Id) ? "Snippet baru" : "Edit snippet", new ScrollViewer { Content = content, MaxHeight = 520 }, isRo ? null : "Simpan");
        label.Loaded += (_, _) => label.Focus(FocusState.Programmatic);
        if (await d.ShowAsync() != ContentDialogResult.Primary || isRo) return;
        if (cmd.Text.Trim().Length == 0) return;

        var finalLabel = label.Text.Trim().Length == 0 ? cmd.Text.Trim().Split('\n')[0] : label.Text.Trim();
        var finalCmd = cmd.Text.TrimEnd().Replace("\r\n", "\n").Replace("\r", "\n");
        // Semua salinan identik yang boleh ditulis ikut diperbarui; team yang dicentang-hapus dicabut
        var edited = s with { Label = finalLabel, Command = finalCmd };
        var (saved, teamCount) = M.SaveCopies(groupCopies, edited, teamSel.TeamIds, teamSel.TeamIds.Count == 0 ? teamSel.ProposedTeamIds : [],
            x => x.Id, x => x.TeamId, AppModel.CopyContent,
            (x, t, p, existing) => x with { Id = existing ? x.Id : "", TeamId = t, ProposedTeamId = p },
            M.Save, x => { SnippetScopes.Remove(x.Id); M.Delete(x); });
        if (saved != null)
            foreach (var c in M.CopiesOf(saved))
                SnippetScopes.SetHosts(c.Id, specificMode ? selectedHosts : null);
        if (teamCount > 1) M.Flash($"Snippet “{finalLabel}” dibagikan ke {teamCount} team");
        RenderListOnly();
    }

    /// <summary>Pilih host, lalu buka satu tab per host yang langsung menjalankan perintah.</summary>
    private async Task RunDialog(Snippet s)
    {
        if (M.Hosts.Length == 0) { M.Flash("Tambahkan host dulu"); return; }
        // Host khusus snippet bisa menunjuk salinan mana pun dari host yang sama: petakan ke kartu yang ditampilkan
        var picked = new HashSet<string>(M.HostsShown.Where(h => M.CopiesOf(h).Any(c => M.CopiesOf(s).Any(sc => SnippetScopes.GetHosts(sc.Id).Contains(c.Id)))).Select(h => h.Id));
        var list = Ui.Col(6);
        Button? runButton = null;
        ContentDialog? d = null;
        void RenderList()
        {
            list.Children.Clear();
            foreach (var h in M.HostsShown)
            {
                var on = picked.Contains(h.Id);
                var row = Ui.Columns("Auto,Auto,*,Auto", 10,
                    Ui.Icon(on ? "" : "", 14, on ? Theme.AccentBrush : Theme.Text2),
                    new Border { Width = 8, Height = 8, CornerRadius = new CornerRadius(4), Background = Theme.Brush(h.Color) },
                    Ui.Text(h.Title(), 13),
                    h.Group is { Length: > 0 } g ? Ui.Text(g, 11, fg: Theme.Text2) : null);
                var b = Ui.Plain(row, () => { if (!picked.Remove(h.Id)) picked.Add(h.Id); RenderList(); }, new Thickness(12, 8, 12, 8));
                b.Background = on ? Theme.Brush(Theme.Accent, 0.1) : Theme.Card;
                b.HorizontalAlignment = HorizontalAlignment.Stretch;
                list.Children.Add(b);
            }
            if (d != null)
            {
                d.PrimaryButtonText = $"Jalankan di {picked.Count} host";
                d.IsPrimaryButtonEnabled = picked.Count > 0;
            }
        }
        var all = Ui.Plain(Ui.Text("Pilih semua / batal", 12.5, fg: Theme.AccentBrush), () =>
        {
            if (picked.Count == M.HostsShown.Length) picked.Clear(); else foreach (var h in M.HostsShown) picked.Add(h.Id);
            RenderList();
        });
        all.HorizontalAlignment = HorizontalAlignment.Left;
        var content = Ui.Col(10, Ui.Text(s.Command, 12, fg: Theme.Text2, mono: true),
            new ScrollViewer { Content = list, Height = 260 }, all);
        content.Width = 460;
        d = Ui.Dialog($"Jalankan “{s.Label}”", content, "Jalankan di 0 host");
        d.IsPrimaryButtonEnabled = false;
        RenderList();
        _ = runButton;
        if (await d.ShowAsync() == ContentDialogResult.Primary && picked.Count > 0)
        {
            var resolved = await PrepareAsync(s, $"{picked.Count} host");
            if (resolved != null)
                M.Connect(M.Hosts.Where(h => picked.Contains(h.Id)).Select(h => h.Id).ToList(), resolved);
        }
    }
}
