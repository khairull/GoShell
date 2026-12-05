using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Klien API lengkap ala Postman: multi-tab, koleksi & riwayat, pencarian, duplikat, environment `{{var}}`,
/// auto-ekstrak variabel, multipart upload, opsi SSL/timeout/proxy SOCKS5 tunnel SSH, Cookie Jar,
/// Preview HTML/Gambar & simpan file biner, Assertions + Collection Runner, impor/ekspor Postman v2.1 & OpenAPI 3.0,
/// generator kode 6 bahasa, dan berbagi koleksi API ke Team.
/// </summary>
internal sealed class ApiClientPage : PageBase
{
    private ApiStoreData _store = new();
    private readonly List<ApiRequestItem> _openTabs = [];
    private readonly Dictionary<string, ApiResponseResult> _responses = [];
    private ApiRequestItem? _active;
    private bool _activeIsReadOnlyTeam;
    private CancellationTokenSource? _sendCts;
    private bool _sending;
    private int _sideTab; // 0=Koleksi, 1=Riwayat
    private string _search = "";
    private int _reqTab;  // 0=Params, 1=Auth, 2=Headers, 3=Body, 4=Script, 5=Tests & Ekstrak, 6=Opsi
    private int _scriptTab; // 0=Pre-request, 1=Tes
    private int _respTab; // 0=Body, 1=Headers, 2=Cookies, 3=Tests
    private int _bodyMode; // 0=Pretty, 1=Raw, 2=Preview
    private string _respFind = "";
    private int _findFrom;
    private readonly HashSet<string> _collapsed = new(StringComparer.OrdinalIgnoreCase); // koleksi yang dilipat
    private readonly HashSet<string> _scratch = []; // tab dari Riwayat yang belum disimpan ke koleksi
    private readonly HashSet<string> _dirty = [];   // request diubah sejak terakhir dikirim
    private double _reqPaneHeight = 290;
    private bool _bulkEdit;
    private int _undoToken;
    private TextBox? _searchBox, _nameBox, _urlBox;
    private Border _undoHost = new();
    private Border _tabHost = new();

    private readonly Dictionary<string, ApiWsSession> _ws = [];
    private StackPanel? _wsList;
    private ScrollViewer? _wsScroll;
    private string? _wsListFor;
    private int _wsRendered;

    private readonly Grid _leftHost = new();
    private readonly Grid _rightHost = new();

    private static readonly string[] Methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

    public ApiClientPage() : base("data")
    {
        _store = ApiClientEngine.Load(M);
        if (_store.Requests.FirstOrDefault() is { } first)
            OpenInTab(first, readOnlyTeam: false);
        var split = Ui.Columns("300,*", 0, _leftHost, _rightHost);
        Children.Add(split);
        Render();
        AddShortcuts();
        Unloaded += (_, _) =>
        {
            foreach (var s in _ws.Values) { _ = s.CloseAsync(); s.Dispose(); }
            _ws.Clear();
        };
#if DEBUG
        // Mode demo: kirim request pertama otomatis untuk memeriksa tampilan respons
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_API_SEND") == "1" && _active != null)
        {
            var sent = false;
            Loaded += (_, _) => { if (sent) return; sent = true; _ = Send(_active); };
        }
#endif
    }

    private ApiEnvironment? ActiveEnv => _store.Environments.FirstOrDefault(e => e.Id == _store.ActiveEnvId) ?? _store.Environments.FirstOrDefault();

    private void Persist()
    {
        if (_activeIsReadOnlyTeam) return;
        if (_active != null) MarkDirty(_active);
        ApiClientEngine.Save(M, _store);
    }

    private void OpenInTab(ApiRequestItem req, bool readOnlyTeam)
    {
        if (!_openTabs.Any(t => t.Id == req.Id)) _openTabs.Add(req);
        _active = req;
        _activeIsReadOnlyTeam = readOnlyTeam;
    }

    private void CloseTab(ApiRequestItem req)
    {
        var idx = _openTabs.FindIndex(t => t.Id == req.Id);
        if (idx < 0) return;
        _openTabs.RemoveAt(idx);
        _responses.Remove(req.Id);
        if (_ws.Remove(req.Id, out var wsSession)) { _ = wsSession.CloseAsync(); wsSession.Dispose(); }
        _scratch.Remove(req.Id);
        _dirty.Remove(req.Id);
        if (_active?.Id == req.Id)
        {
            _active = _openTabs.Count > 0 ? _openTabs[Math.Max(0, idx - 1)] : null;
            _activeIsReadOnlyTeam = _active != null && IsTeamOnly(_active);
        }
        Render();
    }

    private static string MethodColor(string m) => m.ToUpperInvariant() switch
    {
        "GET" => "#10B981",
        "POST" => "#F59E0B",
        "PUT" => "#3B82F6",
        "PATCH" => "#A855F7",
        "DELETE" => "#EF4444",
        "WS" => "#0EA5E9",
        _ => "#64748B",
    };

    protected override void Render()
    {
        RenderSidebar();
        RenderWorkspace();
    }

    // ---------------------------------------------------------------- Helper tampilan

    /// <summary>Request WebSocket: URL (setelah substitusi {{var}}) diawali ws:// atau wss://.</summary>
    private bool IsWs(ApiRequestItem r)
    {
        if (ApiWsSession.IsWebSocketUrl(r.Url)) return true;
        if (!r.Url.Contains("{{")) return false;
        try { return ApiWsSession.IsWebSocketUrl(ApiClientEngine.ResolveVars(r.Url, ActiveEnv)); } catch { return false; }
    }

    private string MethodLabel(ApiRequestItem r) => IsWs(r) ? "WS" : r.Method;

    private bool IsTeamOnly(ApiRequestItem r) => !_store.Requests.Any(x => x.Id == r.Id) && !_scratch.Contains(r.Id);

    private static void Detach(FrameworkElement e)
    {
        switch (e.Parent)
        {
            case Panel p: p.Children.Remove(e); break;
            case Border b: b.Child = null; break;
            case ScrollViewer s: s.Content = null; break;
            case ContentControl c: c.Content = null; break;
        }
    }

    private static MenuFlyoutItem MenuItem(string text, string glyph, Action click, string? accel = null, bool danger = false)
    {
        var mi = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
        if (accel != null) mi.KeyboardAcceleratorTextOverride = accel;
        if (danger) mi.Foreground = Theme.Brush("#E5484D");
        mi.Click += (_, _) => click();
        return mi;
    }

    /// <summary>TextBox tanpa bingkai (dipakai di sel tabel, breadcrumb, dan bar URL).</summary>
    private static TextBox Bare(TextBox t)
    {
        var clear = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        t.BorderThickness = new Thickness(0);
        t.Background = clear;
        foreach (var k in new[] { "TextControlBorderBrush", "TextControlBorderBrushPointerOver", "TextControlBorderBrushFocused", "TextControlElevationBorderBrush", "TextControlElevationBorderFocusedBrush" })
            t.Resources[k] = clear;
        t.Resources["TextControlBackgroundPointerOver"] = Theme.Ink(0.04);
        t.Resources["TextControlBackgroundFocused"] = Theme.Ink(0.06);
        return t;
    }

    private static TextBox Cell(string placeholder, string text, bool mono)
    {
        var t = Bare(Ui.Field(placeholder, text, mono));
        t.FontSize = 12.5;
        t.MinHeight = 34;
        t.Padding = new Thickness(8, 7, 8, 6);
        return t;
    }

    private static TextBlock MethodText(string method, double size = 10.5) =>
        Ui.Text(method.Length > 4 ? method[..3] : method, size, FontWeights.Bold, Theme.Brush(MethodColor(method)), mono: true);

    /// <summary>Tab bergaris bawah (mis. Params · Auth · Headers) dengan penghitung kecil.</summary>
    private static StackPanel UnderlineTabs((string Label, string? Count)[] items, int sel, Action<int> changed)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, VerticalAlignment = VerticalAlignment.Bottom };
        for (int i = 0; i < items.Length; i++)
        {
            var idx = i;
            var on = i == sel;
            var (label, count) = items[i];
            var content = Ui.Row(6,
                Ui.Text(label, 13, on ? FontWeights.SemiBold : FontWeights.Normal, on ? Theme.Text : Theme.Text2),
                count != null ? Ui.Pill(count, on ? Theme.AccentBrush : null) : null);
            var inner = new Border
            {
                Child = content, Padding = new Thickness(10, 10, 10, 9), BorderThickness = new Thickness(0, 0, 0, 2),
                BorderBrush = on ? Theme.AccentBrush : new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            };
            var b = Ui.Plain(inner, () => changed(idx), new Thickness(0));
            b.CornerRadius = new CornerRadius(6, 6, 0, 0);
            row.Children.Add(b);
        }
        return row;
    }

    private static async Task<string?> Prompt(string title, string label, string value, string primary = "Simpan")
    {
        var box = Ui.Field(label, value);
        box.Width = 380;
        box.Loaded += (_, _) => { box.Focus(FocusState.Programmatic); box.SelectAll(); };
        var d = Ui.Dialog(title, box, primary);
        return await d.ShowAsync() == ContentDialogResult.Primary && !string.IsNullOrWhiteSpace(box.Text) ? box.Text.Trim() : null;
    }

    /// <summary>Semua koleksi & folder (path lengkap, mis. "SIMPEG / Auth").</summary>
    private List<string> CollectionNames() => ApiFolders.AllFolders(_store.Requests);

    private List<ApiRequestItem> RequestsUnder(string folder) => _store.Requests.Where(r => ApiFolders.IsUnder(r.Collection, folder)).ToList();

    /// <summary>Label folder di menu: indentasi per tingkat + nama segmen terakhir.</summary>
    private static string FolderLabel(string path) => new string(' ', ApiFolders.Depth(path) * 4) + ApiFolders.Leaf(path);

    private void ShowUndo(string text, Action undo)
    {
        var tok = ++_undoToken;
        var bar = Ui.Columns("*,Auto", 8, Ui.Text(text, 12.5, wrap: true),
            Ui.Secondary("Urungkan", G.Back, () => { _undoHost.Child = null; undo(); }));
        _undoHost.Child = Ui.Card(bar, 10, 10);
        _ = Task.Delay(8000).ContinueWith(_ => DispatcherQueue.TryEnqueue(() => { if (tok == _undoToken) _undoHost.Child = null; }));
    }

    private void AddShortcuts()
    {
        void Add(Windows.System.VirtualKey key, Windows.System.VirtualKeyModifiers mods, Action a)
        {
            var k = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = key, Modifiers = mods };
            k.Invoked += (_, e) => { a(); e.Handled = true; };
            KeyboardAccelerators.Add(k);
        }
        var ctrl = Windows.System.VirtualKeyModifiers.Control;
        Add(Windows.System.VirtualKey.Enter, ctrl, () => { if (_active != null && !_sending) _ = SendOrConnect(_active); });
        Add(Windows.System.VirtualKey.N, ctrl, CreateNewRequest);
        Add(Windows.System.VirtualKey.W, ctrl, () => { if (_active != null) CloseTab(_active); });
        Add(Windows.System.VirtualKey.D, ctrl, () => { if (_active != null && !_activeIsReadOnlyTeam) Duplicate(_active); });
        Add(Windows.System.VirtualKey.K, ctrl, () => _searchBox?.Focus(FocusState.Keyboard));
        Add(Windows.System.VirtualKey.L, ctrl, () => { _urlBox?.Focus(FocusState.Keyboard); _urlBox?.SelectAll(); });
        Add(Windows.System.VirtualKey.F2, Windows.System.VirtualKeyModifiers.None, () => { _nameBox?.Focus(FocusState.Keyboard); _nameBox?.SelectAll(); });
        KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
    }

    // ---------------------------------------------------------------- Sidebar (Koleksi · Riwayat · Environment)

    private void RenderSidebar()
    {
        var newMenu = new MenuFlyout();
        newMenu.Items.Add(MenuItem("Request baru", G.Add, CreateNewRequest, "Ctrl+N"));
        newMenu.Items.Add(MenuItem("Koleksi baru…", G.NewFolder, () => _ = NewCollectionDialog()));
        newMenu.Items.Add(new MenuFlyoutSeparator());
        newMenu.Items.Add(MenuItem("Impor dari cURL…", G.Code, () => _ = ImportCurlDialog()));
        newMenu.Items.Add(MenuItem("Impor Postman v2.1 / OpenAPI 3.0 (.json)…", G.Upload, () => _ = ImportCollectionFile()));
        var newBtn = Ui.Primary("Baru", G.Add, CreateNewRequest);
        var moreNew = Ui.IconBtn(G.ChevronDown, "Request · Koleksi · Impor", () => { }, size: 11);
        moreNew.Flyout = newMenu;
        var head = Ui.Columns("*,Auto,Auto", 2, Ui.Text("API Client", 16, FontWeights.Bold), newBtn, moreNew);

        var sideSeg = Ui.Segmented(["Koleksi", $"Riwayat ({_store.History.Count})", "Environment"], _sideTab, i => { _sideTab = i; RenderSidebar(); });
        var searchBox = Ui.Field(_sideTab == 1 ? "Cari URL di riwayat…   Ctrl+K" : "Cari request, URL, koleksi…   Ctrl+K", _search);
        searchBox.TextChanged += (_, _) => { _search = searchBox.Text; RenderSidebarListOnly(); };
        _searchBox = searchBox;

        // Wadah dibuat baru setiap render: WinUI menolak elemen lama dipasang ke susunan baru
        _sideListHost = new Grid();
        RenderSidebarListOnly();
        var keepUndo = _undoHost.Child;
        _undoHost.Child = null;
        _undoHost = new Border { Child = keepUndo };

        var panel = Ui.Rows("Auto,Auto,Auto,*,Auto", 10, head, sideSeg, _sideTab == 2 ? null : searchBox,
            new ScrollViewer { Content = _sideListHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }, _undoHost);
        panel.Padding = new Thickness(14, 16, 12, 12);
        _leftHost.Children.Clear();
        _leftHost.Children.Add(new Border { Child = panel, Background = Theme.Panel, BorderBrush = Theme.Ink(0.07), BorderThickness = new Thickness(0, 0, 1, 0) });
    }

    private Grid _sideListHost = new();

    private void RenderSidebarListOnly()
    {
        var list = Ui.Col(2);
        var q = _search.Trim();
        if (_sideTab == 1) RenderHistoryList(list, q);
        else if (_sideTab == 2) RenderEnvList(list);
        else RenderCollectionTree(list, q);
        _sideListHost.Children.Clear();
        _sideListHost.Children.Add(list);
    }

    private void RenderCollectionTree(StackPanel list, string q)
    {
        var masterTeams = M.Teams.Where(t => t.Role == TeamRole.Master).ToList();
        var filtered = _store.Requests.Where(r => q.Length == 0
            || r.Name.Contains(q, StringComparison.OrdinalIgnoreCase)
            || r.Url.Contains(q, StringComparison.OrdinalIgnoreCase)
            || r.Collection.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();

        if (filtered.Count == 0)
            list.Children.Add(Ui.Secondary(q.Length > 0 ? "Tidak ada request yang cocok." : "Belum ada request. Klik Baru untuk mulai.", 12, true).With(x => x.Margin = new Thickness(6, 12, 0, 0)));

        foreach (var node in ApiFolders.BuildTree(filtered))
            RenderFolderNode(list, node, 0, q, masterTeams);

        // Koleksi bersama dari Team (baca-saja, dapat langsung dijalankan atau disalin ke pribadi)
        foreach (var tb in M.TeamApiBundles())
        {
            List<ApiRequestItem>? sharedReqs = null;
            try { sharedReqs = ApiClientEngine.ImportCollectionJson(tb.Json).Requests; } catch { }
            if (sharedReqs == null || sharedReqs.Count == 0) continue;
            var visible = sharedReqs.Where(r => q.Length == 0 || r.Name.Contains(q, StringComparison.OrdinalIgnoreCase) || r.Url.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();
            if (visible.Count == 0) continue;
            var key = "team:" + tb.TeamName;
            var open = q.Length > 0 || !_collapsed.Contains(key);
            var headBtn = Ui.Plain(Ui.Columns("Auto,Auto,*,Auto", 6,
                Ui.Icon(open ? G.ChevronDown : G.ChevronRight, 9, Theme.Text3),
                Ui.Icon(G.Team, 11, Theme.AccentBrush), Ui.Caps($"Team · {tb.TeamName}"), Ui.Pill($"{visible.Count}")), () =>
            {
                if (!_collapsed.Add(key)) _collapsed.Remove(key);
                RenderSidebarListOnly();
            }, new Thickness(6, 7, 6, 7));
            headBtn.HorizontalAlignment = HorizontalAlignment.Stretch;
            headBtn.Margin = new Thickness(0, 12, 0, 0);
            list.Children.Add(headBtn);
            if (!open) continue;
            foreach (var sr in visible)
            {
                var r = sr;
                var menu = new MenuFlyout();
                menu.Items.Add(MenuItem("Salin ke koleksi pribadi", G.Copy, () =>
                {
                    var clone = ApiClientEngine.CloneRequest(r, r.Name, $"Team · {tb.TeamName}");
                    _store.Requests.Insert(0, clone);
                    OpenInTab(clone, readOnlyTeam: false);
                    ApiClientEngine.Save(M, _store);
                    Render();
                    M.Flash($"\"{r.Name}\" disalin ke koleksi pribadi");
                }));
                menu.Items.Add(MenuItem("Salin sebagai cURL", G.Code, () => { Ui.CopyText(ApiClientEngine.ToCurl(r, ActiveEnv)); M.Flash("cURL disalin"); }));
                list.Children.Add(RequestRow(r, readOnlyTeam: true, menu));
            }
        }
    }

    /// <summary>Satu koleksi/folder beserta isinya (rekursif). Folder dilipat per path lengkap.</summary>
    private void RenderFolderNode(StackPanel list, ApiFolderNode node, int depth, string q, List<TeamSummary> masterTeams)
    {
        var path = node.Path;
        var all = node.AllRequests();
        var open = q.Length > 0 || !_collapsed.Contains(path);
        var isTop = depth == 0;
        var kind = isTop ? "koleksi" : "folder";

        var menu = new MenuFlyout();
        menu.Items.Add(MenuItem($"Request baru di {kind} ini", G.Add, () => CreateNewRequest(path)));
        menu.Items.Add(MenuItem("Folder baru di dalamnya…", G.NewFolder, async () =>
        {
            var name = await Prompt("Folder baru", $"Nama folder di dalam \"{node.Name}\"", "", "Buat");
            if (name != null) CreateNewRequest(ApiFolders.Join(path, name));
        }));
        menu.Items.Add(MenuItem($"Jalankan semua ({all.Count})", G.Play, () => _ = RunCollectionDialog(path, all)));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(MenuItem($"Ganti nama {kind}…", G.Rename, () => _ = RenameCollectionDialog(path)));
        var move = new MenuFlyoutSubItem { Text = $"Pindahkan {kind} ke", Icon = new FontIcon { Glyph = G.Folder } };
        if (!isTop) move.Items.Add(MenuItem("(Jadikan koleksi teratas)", G.Folder, () => MoveFolder(path, null)));
        foreach (var f in CollectionNames().Where(f => !ApiFolders.IsUnder(f, path) && !ApiFolders.SamePath(f, ApiFolders.Parent(path))))
        {
            var target = f;
            move.Items.Add(MenuItem(FolderLabel(target), G.Folder, () => MoveFolder(path, target)));
        }
        if (move.Items.Count > 0) menu.Items.Add(move);
        menu.Items.Add(MenuItem("Ekspor Postman v2.1 (.json)…", G.Download, () => _ = ExportCollectionFile(path, all)));
        if (isTop && masterTeams.Count > 0)
            menu.Items.Add(MenuItem("Bagikan ke Team…", G.Team, () => _ = ShareCollectionToTeamDialog(path, all, masterTeams)));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(MenuItem($"Hapus {kind}…", G.Delete, () => _ = DeleteCollection(path), danger: true));

        var label = isTop ? (UIElement)Ui.Caps(node.Name) : Ui.Text(node.Name, 12.5, FontWeights.SemiBold, Theme.Text2);
        var headInner = Ui.Columns("Auto,Auto,*,Auto", 6,
            Ui.Icon(open ? G.ChevronDown : G.ChevronRight, 9, Theme.Text3),
            isTop ? null : Ui.Icon(G.Folder, 11, Theme.Text3),
            label,
            Ui.Pill($"{all.Count}"));
        var headBtn = Ui.Plain(headInner, () =>
        {
            if (!_collapsed.Add(path)) _collapsed.Remove(path);
            RenderSidebarListOnly();
        }, new Thickness(6 + depth * 14, isTop ? 7 : 5, 6, isTop ? 7 : 5));
        headBtn.HorizontalAlignment = HorizontalAlignment.Stretch;
        headBtn.ContextFlyout = menu;
        ToolTipService.SetToolTip(headBtn, path);
        var runBtn = Ui.IconBtn(G.Play, $"Jalankan semua ({all.Count})", () => _ = RunCollectionDialog(path, all), size: 10);
        var menuBtn = Ui.IconBtn(G.More, $"Menu {kind}", () => { }, size: 11);
        menuBtn.Flyout = menu;
        var head = Ui.Columns("*,Auto,Auto", 0, headBtn, runBtn, menuBtn);
        head.Margin = new Thickness(0, isTop ? 6 : 0, 0, 0);
        list.Children.Add(head);
        if (!open) return;

        foreach (var req in node.Requests)
            list.Children.Add(RequestRow(req, readOnlyTeam: false, RequestMenu(req), depth));
        foreach (var child in node.Children)
            RenderFolderNode(list, child, depth + 1, q, masterTeams);
    }

    private UIElement RequestRow(ApiRequestItem r, bool readOnlyTeam, MenuFlyout menu, int depth = 0)
    {
        var sel = _active?.Id == r.Id;
        var row = Ui.Columns("40,*", 4, MethodText(MethodLabel(r)),
            Ui.Text(r.Name, 12.5, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2));
        var b = Ui.Plain(row, () => { OpenInTab(r, readOnlyTeam); Render(); }, new Thickness(18 + depth * 14, 6, 8, 6));
        b.HorizontalAlignment = HorizontalAlignment.Stretch;
        b.ContextFlyout = menu;
        b.Background = sel ? Theme.Ink(0.08) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        ToolTipService.SetToolTip(b, $"{r.Method} {r.Url}");
        return new Border
        {
            Child = b, BorderThickness = new Thickness(2, 0, 0, 0), CornerRadius = new CornerRadius(2),
            BorderBrush = sel ? Theme.AccentBrush : new SolidColorBrush(Microsoft.UI.Colors.Transparent),
        };
    }

    private MenuFlyout RequestMenu(ApiRequestItem r)
    {
        var mf = new MenuFlyout();
        mf.Items.Add(MenuItem("Buka", G.Next, () => { OpenInTab(r, readOnlyTeam: false); Render(); }));
        mf.Items.Add(MenuItem("Ganti nama…", G.Rename, () => _ = RenameRequestDialog(r), "F2"));
        mf.Items.Add(MenuItem("Duplikat", G.Copy, () => Duplicate(r), "Ctrl+D"));
        var move = new MenuFlyoutSubItem { Text = "Pindah ke koleksi / folder", Icon = new FontIcon { Glyph = G.Folder } };
        foreach (var c in CollectionNames().Where(c => !ApiFolders.SamePath(c, r.Collection)))
        {
            var target = c;
            move.Items.Add(MenuItem(FolderLabel(target), G.Folder, () => MoveToCollection(r, target)));
        }
        if (move.Items.Count > 0) move.Items.Add(new MenuFlyoutSeparator());
        move.Items.Add(MenuItem("Koleksi baru…", G.NewFolder, async () =>
        {
            var name = await Prompt("Koleksi baru", "Nama koleksi", "");
            if (name != null) MoveToCollection(r, name);
        }));
        mf.Items.Add(move);
        mf.Items.Add(MenuItem("Salin sebagai cURL", G.Code, () => { Ui.CopyText(ApiClientEngine.ToCurl(r, ActiveEnv)); M.Flash("cURL disalin"); }));
        mf.Items.Add(new MenuFlyoutSeparator());
        mf.Items.Add(MenuItem("Hapus", G.Delete, () => DeleteRequest(r), "Del", danger: true));
        return mf;
    }

    private void RenderHistoryList(StackPanel list, string q)
    {
        var items = _store.History.Where(h => q.Length == 0 || h.Url.Contains(q, StringComparison.OrdinalIgnoreCase) || h.Method.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();
        if (items.Count == 0)
        {
            list.Children.Add(Ui.Secondary("Belum ada riwayat request.", 12).With(x => x.Margin = new Thickness(6, 12, 0, 0)));
            return;
        }
        var clr = Ui.Plain(Ui.Row(6, Ui.Icon(G.Delete, 11, Theme.Text3), Ui.Text("Bersihkan riwayat", 12, fg: Theme.Text2)), () =>
        {
            var backup = _store.History.ToList();
            _store.History.Clear();
            ApiClientEngine.Save(M, _store);
            RenderSidebar();
            ShowUndo("Riwayat dibersihkan", () => { _store.History.AddRange(backup); ApiClientEngine.Save(M, _store); RenderSidebar(); });
        }, new Thickness(6, 4, 6, 4));
        clr.HorizontalAlignment = HorizontalAlignment.Right;
        list.Children.Add(clr);

        var today = DateTime.Now.Date;
        foreach (var grp in items.GroupBy(h =>
                 {
                     var d = Ui.FromMs(h.TimestampMs).LocalDateTime.Date;
                     return d == today ? "Hari ini" : d == today.AddDays(-1) ? "Kemarin" : d.ToString("d MMMM yyyy", new System.Globalization.CultureInfo("id-ID"));
                 }))
        {
            list.Children.Add(Ui.Caps(grp.Key).With(x => x.Margin = new Thickness(6, 10, 0, 4)));
            foreach (var h in grp)
            {
                var entry = h;
                var stColor = entry.StatusCode is >= 200 and < 300 ? Theme.Green : entry.StatusCode == 0 ? Theme.Orange : "#EF4444";
                var info = Ui.Col(1,
                    Ui.Text(entry.Url, 11.5, fg: Theme.Text, mono: true),
                    Ui.Secondary($"{Ui.FromMs(entry.TimestampMs).LocalDateTime:HH.mm} · {entry.ElapsedMs} ms", 10.5));
                var row = Ui.Columns("40,*,Auto", 4, MethodText(entry.Method),
                    info, Ui.Text(entry.StatusCode > 0 ? $"{entry.StatusCode}" : "ERR", 10.5, FontWeights.Bold, Theme.Brush(stColor), mono: true));
                var btn = Ui.Plain(row, () => OpenHistory(entry), new Thickness(8, 6, 8, 6));
                btn.HorizontalAlignment = HorizontalAlignment.Stretch;
                ToolTipService.SetToolTip(btn, "Buka sebagai tab sementara (tidak menambah koleksi)");
                list.Children.Add(btn);
            }
        }
    }

    private void RenderEnvList(StackPanel list)
    {
        var active = ActiveEnv;
        list.Children.Add(Ui.Secondary("Variabel dipakai sebagai {{nama}} di URL, header, dan body. Klik untuk mengaktifkan.", 11.5, true).With(x => x.Margin = new Thickness(4, 4, 4, 8)));
        foreach (var e in _store.Environments)
        {
            var env = e;
            var on = active?.Id == env.Id;
            var dot = new Border { Width = 9, Height = 9, CornerRadius = new CornerRadius(5), Background = on ? Theme.Brush(Theme.Green) : Theme.Ink(0.2) };
            var edit = Ui.IconBtn(G.Edit, "Kelola variabel", () => _ = EnvDialog(env), size: 11);
            var row = Ui.Columns("Auto,*,Auto", 10, dot,
                Ui.Col(1, Ui.Text(env.Name, 13, on ? FontWeights.SemiBold : FontWeights.Normal),
                    Ui.Secondary($"{env.Variables.Count(v => v.Enabled && v.Key.Length > 0)} variabel", 11)), edit);
            var b = Ui.Plain(row, () => { _store.ActiveEnvId = env.Id; ApiClientEngine.Save(M, _store); Render(); M.Flash($"Environment aktif: {env.Name}"); }, new Thickness(8, 7, 4, 7));
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            b.Background = on ? Theme.Ink(0.08) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            list.Children.Add(b);
        }
        var add = Ui.Secondary("Environment baru", G.Add, async () =>
        {
            var name = await Prompt("Environment baru", "Nama (mis. Produksi, Staging)", $"Env {_store.Environments.Count + 1}", "Buat");
            if (name == null) return;
            var ne = new ApiEnvironment { Name = name };
            _store.Environments.Add(ne);
            _store.ActiveEnvId = ne.Id;
            ApiClientEngine.Save(M, _store);
            await EnvDialog(ne);
        });
        add.Margin = new Thickness(0, 8, 0, 0);
        list.Children.Add(add);
    }

    // ---------------------------------------------------------------- Aksi request & koleksi

    private void CreateNewRequest() => CreateNewRequest(null);

    private void CreateNewRequest(string? collection)
    {
        var col = ApiFolders.Normalize(collection ?? (_active is { } a && !IsTeamOnly(a) && !_scratch.Contains(a.Id) ? a.Collection : ApiFolders.Default));
        var r = new ApiRequestItem { Name = "Request baru", Collection = col, Method = "GET", Url = "https://" };
        _store.Requests.Insert(0, r);
        ExpandTo(col);
        OpenInTab(r, readOnlyTeam: false);
        ApiClientEngine.Save(M, _store);
        Render();
        _urlBox?.Focus(FocusState.Programmatic);
    }

    private void Duplicate(ApiRequestItem r)
    {
        var copy = ApiClientEngine.CloneRequest(r, r.Name + " (salinan)");
        var idx = _store.Requests.IndexOf(r);
        _store.Requests.Insert(idx < 0 ? 0 : idx + 1, copy);
        OpenInTab(copy, readOnlyTeam: false);
        ApiClientEngine.Save(M, _store);
        Render();
    }

    private void MoveToCollection(ApiRequestItem r, string collection)
    {
        r.Collection = ApiFolders.Normalize(collection);
        ExpandTo(r.Collection);
        ApiClientEngine.Save(M, _store);
        Render();
        M.Flash($"\"{r.Name}\" dipindah ke {r.Collection}");
    }

    /// <summary>Buka lipatan folder beserta semua induknya agar item di dalamnya terlihat.</summary>
    private void ExpandTo(string path)
    {
        for (var p = ApiFolders.Normalize(path); p != null; p = ApiFolders.Parent(p)) _collapsed.Remove(p);
    }

    /// <summary>Pindahkan folder (beserta subfolder & request) ke dalam folder lain, atau jadi koleksi teratas bila target null.</summary>
    private void MoveFolder(string folder, string? targetParent)
    {
        var newPath = targetParent == null ? ApiFolders.Leaf(folder) : ApiFolders.Join(targetParent, ApiFolders.Leaf(folder));
        if (ApiFolders.SamePath(newPath, folder)) return;
        var moved = RequestsUnder(folder);
        foreach (var r in moved) r.Collection = ApiFolders.Reparent(r.Collection, folder, newPath);
        ExpandTo(newPath);
        ApiClientEngine.Save(M, _store);
        Render();
        M.Flash($"Folder \"{ApiFolders.Leaf(folder)}\" dipindah ke {newPath} ({moved.Count} request)");
    }

    private void DeleteRequest(ApiRequestItem r)
    {
        var idx = _store.Requests.IndexOf(r);
        if (idx < 0) return;
        _store.Requests.RemoveAt(idx);
        ApiClientEngine.Save(M, _store);
        CloseTab(r);
        ShowUndo($"\"{r.Name}\" dihapus", () =>
        {
            _store.Requests.Insert(Math.Min(idx, _store.Requests.Count), r);
            ApiClientEngine.Save(M, _store);
            OpenInTab(r, readOnlyTeam: false);
            Render();
        });
    }

    private async Task DeleteCollection(string colName)
    {
        var victims = RequestsUnder(colName);
        if (victims.Count == 0) return;
        var kind = ApiFolders.Depth(colName) == 0 ? "koleksi" : "folder";
        if (!await Ui.Confirm($"Hapus {kind} \"{ApiFolders.Leaf(colName)}\"?", $"{victims.Count} request di {kind} ini (termasuk subfolder) akan dihapus.")) return;
        var snapshot = _store.Requests.ToList();
        _store.Requests.RemoveAll(victims.Contains);
        foreach (var v in victims)
        {
            _openTabs.RemoveAll(t => t.Id == v.Id);
            _responses.Remove(v.Id);
        }
        if (_active != null && victims.Contains(_active)) _active = _openTabs.LastOrDefault();
        ApiClientEngine.Save(M, _store);
        Render();
        ShowUndo($"{(kind == "koleksi" ? "Koleksi" : "Folder")} \"{ApiFolders.Leaf(colName)}\" dihapus", () =>
        {
            _store.Requests.Clear();
            _store.Requests.AddRange(snapshot);
            ApiClientEngine.Save(M, _store);
            Render();
        });
    }

    private async Task RenameCollectionDialog(string colName)
    {
        var isTop = ApiFolders.Depth(colName) == 0;
        var name = await Prompt(isTop ? "Ganti nama koleksi" : "Ganti nama folder", isTop ? "Nama koleksi" : "Nama folder", ApiFolders.Leaf(colName));
        if (name == null) return;
        var parent = ApiFolders.Parent(colName);
        var newPath = parent == null ? ApiFolders.Normalize(name.Replace('/', '-')) : ApiFolders.Join(parent, name.Replace('/', '-'));
        if (newPath == colName) return;
        foreach (var r in RequestsUnder(colName))
            r.Collection = ApiFolders.Reparent(r.Collection, colName, newPath);
        foreach (var c in _collapsed.Where(c => ApiFolders.IsUnder(c, colName)).ToList())
        {
            _collapsed.Remove(c);
            _collapsed.Add(ApiFolders.Reparent(c, colName, newPath));
        }
        ApiClientEngine.Save(M, _store);
        Render();
    }

    private async Task RenameRequestDialog(ApiRequestItem r)
    {
        var name = await Prompt("Ganti nama request", "Nama request", r.Name);
        if (name == null) return;
        r.Name = name;
        ApiClientEngine.Save(M, _store);
        Render();
    }

    private async Task NewCollectionDialog()
    {
        var name = await Prompt("Koleksi baru", "Nama koleksi (mis. SIMPEG, Besign)", "", "Buat");
        if (name != null) CreateNewRequest(name);
    }

    private void OpenHistory(ApiHistoryEntry h)
    {
        var clone = ApiClientEngine.CloneRequest(h.Snapshot, h.Snapshot.Name);
        _scratch.Add(clone.Id);
        OpenInTab(clone, readOnlyTeam: false);
        Render();
    }

    private void SaveScratch(ApiRequestItem req)
    {
        if (!_scratch.Remove(req.Id)) return;
        req.Collection = ApiFolders.Normalize(req.Collection);
        _store.Requests.Insert(0, req);
        ExpandTo(req.Collection);
        ApiClientEngine.Save(M, _store);
        Render();
        M.Flash($"Disimpan ke koleksi {req.Collection}");
    }

    // ---------------------------------------------------------------- Workspace (Tab + Breadcrumb + Bar URL + Panel)

    private void RenderTabs()
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, VerticalAlignment = VerticalAlignment.Bottom };
        foreach (var t in _openTabs)
        {
            var tabReq = t;
            var isAct = tabReq.Id == _active?.Id;
            var dirty = _dirty.Contains(tabReq.Id);
            var name = Ui.Text(tabReq.Name, 12.5, isAct ? FontWeights.SemiBold : FontWeights.Normal, isAct ? Theme.Text : Theme.Text2).With(x => x.MaxWidth = 190);
            if (_scratch.Contains(tabReq.Id)) name.FontStyle = Windows.UI.Text.FontStyle.Italic;
            var closeT = Ui.IconBtn(G.Close, "Tutup tab (Ctrl+W)", () => CloseTab(tabReq), size: 9);
            var inner = Ui.Row(8, MethodText(tabReq.Method, 10),
                name,
                dirty ? new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.Orange) }.With(d => ToolTipService.SetToolTip(d, "Diubah sejak terakhir dikirim")) : null,
                closeT);
            var tabBtn = Ui.Plain(inner, () =>
            {
                _active = tabReq;
                _activeIsReadOnlyTeam = IsTeamOnly(tabReq);
                Render();
            }, new Thickness(12, 6, 4, 6));
            tabBtn.CornerRadius = new CornerRadius(8, 8, 0, 0);
            tabBtn.Background = isAct ? Theme.Bg : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            tabBtn.BorderBrush = isAct ? Theme.Ink(0.1) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            tabBtn.BorderThickness = isAct ? new Thickness(1, 1, 1, 0) : new Thickness(0);
            var menu = new MenuFlyout();
            menu.Items.Add(MenuItem("Tutup", G.Close, () => CloseTab(tabReq), "Ctrl+W"));
            menu.Items.Add(MenuItem("Tutup tab lain", G.Close, () =>
            {
                _openTabs.RemoveAll(x => x.Id != tabReq.Id);
                _active = tabReq;
                _activeIsReadOnlyTeam = IsTeamOnly(tabReq);
                Render();
            }));
            menu.Items.Add(MenuItem("Tutup semua", G.Close, () => { foreach (var x in _openTabs.ToList()) CloseTab(x); }));
            tabBtn.ContextFlyout = menu;
            tabBtn.AddHandler(PointerPressedEvent, new Microsoft.UI.Xaml.Input.PointerEventHandler((s, e) =>
            {
                if (e.GetCurrentPoint(tabBtn).Properties.IsMiddleButtonPressed) { e.Handled = true; CloseTab(tabReq); }
            }), true);
            row.Children.Add(tabBtn);
        }
        row.Children.Add(Ui.IconBtn(G.Add, "Request baru (Ctrl+N)", CreateNewRequest, size: 11).With(b => b.Margin = new Thickness(4, 0, 0, 4)));
        _tabHost.Child = new ScrollViewer
        {
            Content = row, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        };
        _tabHost.Padding = new Thickness(12, 8, 12, 0);
        _tabHost.BorderBrush = Theme.Ink(0.07);
        _tabHost.BorderThickness = new Thickness(0, 0, 0, 1);
    }

    private void MarkDirty(ApiRequestItem req)
    {
        if (_dirty.Add(req.Id)) RenderTabs();
    }

    private void RenderWorkspace()
    {
        _rightHost.Children.Clear();
        if (_active is not { } req)
        {
            _rightHost.Children.Add(Ui.EmptyState(G.Globe, "Belum ada request terbuka",
                "Pilih request di kiri, buat baru (Ctrl+N), atau impor cURL / Postman v2.1 / OpenAPI 3.0.",
                Ui.Primary("Request Baru", G.Add, CreateNewRequest)));
            return;
        }
        _tabHost = new Border();
        RenderTabs();
        var scratch = _scratch.Contains(req.Id);

        // 1. Breadcrumb: Koleksi › Nama  ·  Environment · Kode · Menu
        var colLabel = scratch ? "Riwayat" : _activeIsReadOnlyTeam ? "Team" : ApiFolders.Normalize(req.Collection).Replace(ApiFolders.Sep, " › ");
        var colBtn = new DropDownButton
        {
            Content = Ui.Row(6, Ui.Icon(G.Folder, 12, Theme.Text3), Ui.Text(colLabel, 13, fg: Theme.Text2)),
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), Padding = new Thickness(6, 4, 6, 4),
            IsEnabled = !_activeIsReadOnlyTeam && !scratch,
        };
        ToolTipService.SetToolTip(colBtn, "Pindah ke koleksi / folder lain");
        var colFly = new MenuFlyout();
        foreach (var c in CollectionNames())
        {
            var target = c;
            colFly.Items.Add(new ToggleMenuFlyoutItem { Text = FolderLabel(target), IsChecked = ApiFolders.SamePath(target, req.Collection) }
                .With(x => x.Click += (_, _) => MoveToCollection(req, target)));
        }
        colFly.Items.Add(new MenuFlyoutSeparator());
        colFly.Items.Add(MenuItem("Koleksi baru…", G.NewFolder, async () => { var n = await Prompt("Koleksi baru", "Nama koleksi", ""); if (n != null) MoveToCollection(req, n); }));
        colBtn.Flyout = colFly;

        var nameBox = Bare(Ui.Field("Nama request", req.Name));
        nameBox.FontSize = 16;
        nameBox.FontWeight = FontWeights.SemiBold;
        nameBox.MinWidth = 160;
        nameBox.MaxWidth = 460;
        nameBox.IsReadOnly = _activeIsReadOnlyTeam;
        nameBox.TextChanged += (_, _) => { req.Name = nameBox.Text; Persist(); };
        nameBox.LostFocus += (_, _) => { RenderSidebarListOnly(); RenderTabs(); };
        ToolTipService.SetToolTip(nameBox, "Klik untuk ganti nama (F2)");
        _nameBox = nameBox;

        UIElement? stateBadge = scratch
            ? Ui.Row(8, Ui.Badge("Dari riwayat · belum disimpan", Theme.Orange), Ui.Primary("Simpan ke koleksi", G.Save, () => SaveScratch(req)))
            : _activeIsReadOnlyTeam
                ? Ui.Row(8, Ui.Badge("Koleksi Team · baca-saja", Theme.Accent), Ui.Secondary("Salin ke pribadi", G.Copy, () =>
                {
                    var clone = ApiClientEngine.CloneRequest(req, req.Name, "Team");
                    _store.Requests.Insert(0, clone);
                    OpenInTab(clone, readOnlyTeam: false);
                    ApiClientEngine.Save(M, _store);
                    Render();
                }))
                : null;

        var envFly = new MenuFlyout();
        var activeEnv = ActiveEnv;
        foreach (var e in _store.Environments)
        {
            var env = e;
            envFly.Items.Add(new ToggleMenuFlyoutItem { Text = env.Name, IsChecked = activeEnv?.Id == env.Id }
                .With(x => x.Click += (_, _) => { _store.ActiveEnvId = env.Id; ApiClientEngine.Save(M, _store); Render(); }));
        }
        if (_store.Environments.Count > 0) envFly.Items.Add(new MenuFlyoutSeparator());
        envFly.Items.Add(MenuItem("Kelola variabel…", G.Edit, () => _ = EnvDialog(activeEnv)));
        envFly.Items.Add(MenuItem("Environment baru…", G.Add, () => { _sideTab = 2; RenderSidebar(); }));
        var envBtn = new DropDownButton
        {
            Content = Ui.Row(8,
                new Border { Width = 8, Height = 8, CornerRadius = new CornerRadius(4), Background = activeEnv != null ? Theme.Brush(Theme.Green) : Theme.Ink(0.25) },
                Ui.Text("Env:", 12.5, fg: Theme.Text2), Ui.Text(activeEnv?.Name ?? "Tidak ada", 12.5, FontWeights.SemiBold)),
            Flyout = envFly,
        };

        var codeMenu = new MenuFlyout();
        foreach (var (id, label) in new[] { ("curl", "cURL"), ("python", "Python (requests)"), ("javascript", "JavaScript (fetch)"), ("go", "Go (net/http)"), ("csharp", "C# (HttpClient)"), ("php", "PHP (cURL)") })
        {
            var langId = id;
            var langLbl = label;
            codeMenu.Items.Add(MenuItem(langLbl, G.Code, () =>
            {
                Ui.CopyText(ApiClientEngine.GenerateSnippet(langId, req, ActiveEnv));
                M.Flash($"Snippet {langLbl} disalin ke clipboard");
            }));
        }
        var codeBtn = new DropDownButton { Content = Ui.Row(6, Ui.Icon(G.Code, 12), Ui.Text("Kode", 12.5)), Flyout = codeMenu };
        ToolTipService.SetToolTip(codeBtn, "Salin request sebagai kode");

        var moreMenu = new MenuFlyout();
        if (!_activeIsReadOnlyTeam && !scratch)
        {
            moreMenu.Items.Add(MenuItem("Ganti nama", G.Rename, () => { nameBox.Focus(FocusState.Keyboard); nameBox.SelectAll(); }, "F2"));
            moreMenu.Items.Add(MenuItem("Duplikat", G.Copy, () => Duplicate(req), "Ctrl+D"));
        }
        moreMenu.Items.Add(MenuItem("Salin sebagai cURL", G.Code, () => { Ui.CopyText(ApiClientEngine.ToCurl(req, ActiveEnv)); M.Flash("cURL disalin"); }));
        moreMenu.Items.Add(MenuItem("Tutup tab", G.Close, () => CloseTab(req), "Ctrl+W"));
        if (!_activeIsReadOnlyTeam && !scratch)
        {
            moreMenu.Items.Add(new MenuFlyoutSeparator());
            moreMenu.Items.Add(MenuItem("Hapus request", G.Delete, () => DeleteRequest(req), danger: true));
        }
        var moreBtn = Ui.IconBtn(G.More, "Menu request", () => { });
        moreBtn.Flyout = moreMenu;

        var crumb = Ui.Columns("Auto,Auto,Auto,Auto,*,Auto,Auto,Auto", 6,
            colBtn, Ui.Icon(G.ChevronRight, 9, Theme.Text3), nameBox, stateBadge, new Border(), envBtn, codeBtn, moreBtn);

        // 2. Bar besar: Method · URL · Kirim
        var methodBox = new ComboBox
        {
            Width = 112, BorderThickness = new Thickness(0), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            FontWeight = FontWeights.Bold, FontFamily = Theme.MonoFont, VerticalAlignment = VerticalAlignment.Stretch,
            Foreground = Theme.Brush(MethodColor(req.Method)), IsEnabled = !_activeIsReadOnlyTeam,
        };
        foreach (var m in Methods) methodBox.Items.Add(m);
        methodBox.SelectedItem = Methods.Contains(req.Method) ? req.Method : "GET";
        methodBox.SelectionChanged += (_, _) =>
        {
            req.Method = methodBox.SelectedItem as string ?? "GET";
            methodBox.Foreground = Theme.Brush(MethodColor(req.Method));
            Persist();
            RenderSidebarListOnly();
            RenderTabs();
        };

        var resolved = Ui.Text("", 11.5, fg: Theme.Text3, mono: true);
        void UpdateResolved()
        {
            var has = req.Url.Contains("{{");
            resolved.Visibility = has ? Visibility.Visible : Visibility.Collapsed;
            if (!has) return;
            try { resolved.Text = "→ " + ApiClientEngine.BuildUrl(req, ActiveEnv); } catch { resolved.Text = ""; }
        }

        var urlBox = Bare(Ui.Field("https://api.contoh.go.id/v1/status   ·   tempel perintah curl untuk impor otomatis", req.Url, mono: true));
        urlBox.FontSize = 14;
        urlBox.VerticalAlignment = VerticalAlignment.Center;
        urlBox.IsReadOnly = _activeIsReadOnlyTeam;
        urlBox.TextChanged += (_, _) =>
        {
            var text = urlBox.Text;
            if (text.TrimStart().StartsWith("curl ", StringComparison.OrdinalIgnoreCase))
            {
                // Tempel perintah cURL langsung ke bar URL → isi method, URL, header, dan body
                var p = ApiClientEngine.FromCurl(text);
                req.Method = p.Method;
                req.Url = p.Url;
                if (p.Headers.Count > 0) req.Headers = p.Headers;
                if (p.BodyKind != "none") { req.BodyKind = p.BodyKind; req.BodyText = p.BodyText; }
                if (p.AllowInsecureSsl) req.AllowInsecureSsl = true;
                Persist();
                M.Flash("Perintah cURL diubah menjadi request");
                DispatcherQueue.TryEnqueue(RenderWorkspace);
                return;
            }
            req.Url = text;
            Persist();
            UpdateResolved();
        };
        urlBox.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter && !_sending) { e.Handled = true; _ = SendOrConnect(req); } };
        _urlBox = urlBox;
        UpdateResolved();

        var isWs = IsWs(req);
        var wsState = _ws.TryGetValue(req.Id, out var wsS) ? wsS.State : ApiWsState.Closed;
        var sendBtn = isWs
            ? wsState == ApiWsState.Closed
                ? Ui.Primary("Hubungkan", G.Link, () => _ = SendOrConnect(req), large: true)
                : Ui.Secondary(wsState == ApiWsState.Connecting ? "Batal" : "Putuskan", G.Close, () => _ = wsS!.CloseAsync(), Theme.Brush("#E5484D"))
            : _sending
                ? Ui.Secondary("Batal", G.Close, () => { _sendCts?.Cancel(); if (!_sending) RenderWorkspace(); }, Theme.Brush("#E5484D"))
                : Ui.Primary("Kirim", G.Play, () => _ = Send(req), large: true);
        sendBtn.MinWidth = 120;
        ToolTipService.SetToolTip(sendBtn, isWs ? "Buka / tutup koneksi WebSocket (Enter di bar URL)" : _sending ? "Hentikan request" : "Kirim request (Ctrl+Enter)");

        var bar = new Border
        {
            CornerRadius = new CornerRadius(10), BorderBrush = Theme.Ink(0.12), BorderThickness = new Thickness(1),
            Background = Theme.Card, Padding = new Thickness(4),
            Child = Ui.Columns("Auto,Auto,*,Auto", 4,
                isWs ? new Border { Width = 64, Child = Ui.Text("WS", 13, FontWeights.Bold, Theme.Brush(MethodColor("WS")), mono: true).With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.VerticalAlignment = VerticalAlignment.Center; }) } : methodBox,
                new Border { Width = 1, Background = Theme.Ink(0.1), Margin = new Thickness(0, 6, 4, 6) }, urlBox, sendBtn),
        };

        // 3. Panel request & respons, tingginya diatur dengan garis seret
        var panes = new Grid();
        panes.RowDefinitions.Add(new RowDefinition { Height = new GridLength(_reqPaneHeight) });
        panes.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        panes.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var reqPane = RequestPane(req);
        var splitter = new RowSplitter(() => _reqPaneHeight, h =>
        {
            var max = Math.Max(140, panes.ActualHeight - 140);
            _reqPaneHeight = Math.Clamp(h, 110, max);
            panes.RowDefinitions[0].Height = new GridLength(_reqPaneHeight);
        }, panes);
        var respPane = isWs ? WsPanel(req) : ResponsePanel(req);
        Grid.SetRow(splitter, 1);
        Grid.SetRow(respPane as FrameworkElement, 2);
        panes.Children.Add(reqPane);
        panes.Children.Add(splitter);
        panes.Children.Add(respPane);

        var ws = Ui.Rows("Auto,Auto,Auto,*", 10, crumb, bar, resolved, panes);
        ws.Padding = new Thickness(20, 12, 20, 16);
        var root = Ui.Rows("Auto,*", 0, _tabHost, ws);
        _rightHost.Children.Add(root);
    }

    private FrameworkElement RequestPane(ApiRequestItem req)
    {
        var testCount = req.Assertions.Count(x => x.Enabled) + req.Extractors.Count(x => x.Enabled);
        var pCount = req.Params.Count(x => x.Enabled && x.Key.Length > 0);
        var hCount = req.Headers.Count(x => x.Enabled && x.Key.Length > 0);
        string? authLbl = req.AuthKind switch
        {
            "bearer" => "Bearer", "basic" => "Basic", "apikey" => "Key", "oauth2" => "OAuth", "jwt" => "JWT", "cookie" => "Cookie",
            "digest" => "Digest", "ntlm" => "NTLM", _ => null,
        };
        string? bodyLbl = req.BodyKind switch { "json" => "JSON", "graphql" => "GQL", "raw" => "Raw", "form" => "Form", "multipart" => "File", "binary" => "Biner", _ => null };
        var optOn = req.AllowInsecureSsl || !string.IsNullOrWhiteSpace(req.ProxyUrl) || req.TimeoutSecs != 60 || !string.IsNullOrWhiteSpace(req.ClientCertPath);
        var tabs = UnderlineTabs([
            ("Params", pCount > 0 ? $"{pCount}" : null), ("Auth", authLbl), ("Headers", hCount > 0 ? $"{hCount}" : null),
            ("Body", bodyLbl), ("Script", ScriptCount(req) is > 0 and var sc ? $"{sc}" : null),
            ("Tests", testCount > 0 ? $"{testCount}" : null), ("Opsi", optOn ? "●" : null),
        ], _reqTab, i => { _reqTab = i; RenderWorkspace(); });

        UIElement? bulkBtn = _reqTab is 0 or 2
            ? Ui.Plain(Ui.Row(6, Ui.Icon(_bulkEdit ? G.Table : G.Text, 11, Theme.Text3), Ui.Text(_bulkEdit ? "Tampilan tabel" : "Edit massal", 12, fg: Theme.Text2)),
                () => { _bulkEdit = !_bulkEdit; RenderWorkspace(); }, new Thickness(8, 4, 8, 4))
            : null;
        var head = Ui.Columns("*,Auto", 8, tabs, bulkBtn);
        head.Padding = new Thickness(8, 0, 8, 0);

        UIElement body = _reqTab switch
        {
            0 => KvEditor(req.Params, "Parameter query"),
            1 => AuthEditor(req),
            2 => KvEditor(req.Headers, "Header HTTP"),
            3 => BodyEditor(req),
            4 => ScriptEditor(req),
            5 => TestsAndExtractorsEditor(req),
            _ => OptionsEditor(req),
        };
        var scroll = new ScrollViewer { Content = body, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Padding = new Thickness(14, 10, 14, 12) };
        var col = Ui.Rows("Auto,Auto,*", 0, head, Ui.Divider(), scroll);
        return new Border
        {
            Child = col, CornerRadius = new CornerRadius(10), Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
        };
    }

    /// <summary>Garis seret horizontal untuk mengatur tinggi panel di atasnya.</summary>
    private sealed class RowSplitter : Grid
    {
        public RowSplitter(Func<double> get, Action<double> set, UIElement relativeTo)
        {
            Height = 12;
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            ProtectedCursor = Microsoft.UI.Input.InputSystemCursor.Create(Microsoft.UI.Input.InputSystemCursorShape.SizeNorthSouth);
            var grip = new Border
            {
                Width = 44, Height = 4, CornerRadius = new CornerRadius(2), Background = Theme.Ink(0.18),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            };
            Children.Add(grip);
            ToolTipService.SetToolTip(this, "Seret untuk mengatur tinggi panel");
            double startY = 0, startH = 0;
            var drag = false;
            PointerPressed += (_, e) => { drag = true; startY = e.GetCurrentPoint(relativeTo).Position.Y; startH = get(); CapturePointer(e.Pointer); e.Handled = true; };
            PointerMoved += (_, e) => { if (drag) set(startH + e.GetCurrentPoint(relativeTo).Position.Y - startY); };
            PointerReleased += (_, e) => { drag = false; ReleasePointerCapture(e.Pointer); };
            PointerCaptureLost += (_, _) => drag = false;
            PointerEntered += (_, _) => grip.Background = Theme.AccentBrush;
            PointerExited += (_, _) => { if (!drag) grip.Background = Theme.Ink(0.18); };
        }
    }

    // ---------------------------------------------------------------- Request Editors

    /// <summary>
    /// Tabel Key / Value / Keterangan. Baris kosong paling bawah otomatis menjadi baris baru saat diketik,
    /// sehingga tidak perlu menekan "Tambah baris". Mode "Edit massal" menampilkan teks `key: value` per baris.
    /// </summary>
    private UIElement KvEditor(List<ApiKv> list, string hint)
    {
        if (_bulkEdit) return BulkEditor(list, hint);
        var table = Ui.Col(0);
        var header = Ui.Columns("36,*,*,0.7*,36", 4, new Border(), Ui.Caps("Key"), Ui.Caps("Value"), Ui.Caps("Keterangan"), new Border());
        header.Padding = new Thickness(0, 0, 0, 6);
        table.Children.Add(header);
        table.Children.Add(Ui.Divider());

        void AddRow(ApiKv? existing)
        {
            var ghost = existing == null;
            var item = existing ?? new ApiKv();
            var added = !ghost;
            var cb = new CheckBox { IsChecked = ghost ? false : item.Enabled, MinWidth = 0, IsEnabled = !ghost, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(6, 0, 0, 0) };
            var k = Cell("Key", item.Key, mono: true);
            var v = Cell("Value  ·  {{variabel}} didukung", item.Value, mono: true);
            var d = Cell("Keterangan", item.Description, mono: false);
            d.Foreground = Theme.Text2;
            Border? rowBorder = null;
            var rm = Ui.IconBtn(G.Delete, "Hapus baris", () =>
            {
                list.Remove(item);
                if (rowBorder != null) table.Children.Remove(rowBorder);
                Persist();
            }, Theme.Brush("#E5484D"), size: 11);
            rm.Opacity = ghost ? 0 : 0.7;
            rm.IsHitTestVisible = !ghost;

            void EnsureAdded()
            {
                if (added) return;
                added = true;
                item.Enabled = true;
                list.Add(item);
                cb.IsEnabled = true;
                cb.IsChecked = true;
                rm.Opacity = 0.7;
                rm.IsHitTestVisible = true;
                AddRow(null); // baris kosong baru di bawahnya
            }

            cb.Checked += (_, _) => { if (!added) return; item.Enabled = true; Persist(); };
            cb.Unchecked += (_, _) => { if (!added) return; item.Enabled = false; Persist(); };
            k.TextChanged += (_, _) => { item.Key = k.Text; if (k.Text.Length > 0) EnsureAdded(); if (added) Persist(); };
            v.TextChanged += (_, _) => { item.Value = v.Text; if (v.Text.Length > 0) EnsureAdded(); if (added) Persist(); };
            d.TextChanged += (_, _) => { item.Description = d.Text; if (d.Text.Length > 0) EnsureAdded(); if (added) Persist(); };

            var row = Ui.Columns("36,*,*,0.7*,36", 4, cb, k, v, d, rm);
            rowBorder = new Border { Child = row, BorderBrush = Theme.Ink(0.05), BorderThickness = new Thickness(0, 0, 0, 1) };
            table.Children.Add(rowBorder);
        }

        foreach (var kv in list.ToList()) AddRow(kv);
        AddRow(null);
        return table;
    }

    /// <summary>Edit massal: satu baris `key: value`, awali `//` untuk menonaktifkan.</summary>
    private UIElement BulkEditor(List<ApiKv> list, string hint)
    {
        var tb = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12.5, MinHeight = 180, IsSpellCheckEnabled = false,
            PlaceholderText = "Authorization: Bearer {{token}}\nAccept: application/json\n// X-Debug: 1   ← diawali // = nonaktif",
        };
        tb.Text = string.Join("\r", list.Where(x => x.Key.Length > 0 || x.Value.Length > 0).Select(x => (x.Enabled ? "" : "// ") + x.Key + ": " + x.Value));
        tb.TextChanged += (_, _) =>
        {
            var old = list.ToDictionary(x => x.Key, x => x.Description, StringComparer.OrdinalIgnoreCase);
            var parsed = new List<ApiKv>();
            foreach (var raw in tb.Text.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n'))
            {
                var line = raw.Trim();
                if (line.Length == 0) continue;
                var enabled = true;
                if (line.StartsWith("//")) { enabled = false; line = line[2..].TrimStart(); }
                var idx = line.IndexOf(':');
                var key = (idx < 0 ? line : line[..idx]).Trim();
                var val = idx < 0 ? "" : line[(idx + 1)..].Trim();
                if (key.Length == 0) continue;
                parsed.Add(new ApiKv { Key = key, Value = val, Enabled = enabled, Description = old.GetValueOrDefault(key, "") });
            }
            list.Clear();
            list.AddRange(parsed);
            Persist();
        };
        return Ui.Col(8, Ui.Secondary($"{hint}: satu baris per item, format key: value. Awali // untuk menonaktifkan.", 11.5, true), tb);
    }

    private static readonly (string Id, string Label)[] AuthKinds =
    [
        ("none", "Tanpa Auth"), ("bearer", "Bearer Token"), ("basic", "Basic Auth"), ("apikey", "API Key"), ("jwt", "JWT (dibuat otomatis)"),
        ("oauth2", "OAuth 2.0"), ("cookie", "Cookie"), ("digest", "Digest Auth"), ("ntlm", "NTLM (Windows)"),
    ];

    private CancellationTokenSource? _oauthCts;

    private static TextBox MultiLine(string placeholder, string text, double height)
    {
        var t = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = height,
            IsSpellCheckEnabled = false, PlaceholderText = placeholder, Text = text,
        };
        ScrollViewer.SetHorizontalScrollBarVisibility(t, ScrollBarVisibility.Auto);
        return t;
    }

    private Grid SecretBox(string placeholder, string value, Action<string> changed, string what)
    {
        var p = new PasswordBox { PlaceholderText = placeholder, Password = value, PasswordRevealMode = PasswordRevealMode.Peek };
        p.PasswordChanged += (_, _) => { changed(p.Password); Persist(); };
        return RevealGuard.Wrap(p, what);
    }

    private UIElement AuthEditor(ApiRequestItem req)
    {
        var combo = new ComboBox { MinWidth = 230 };
        foreach (var k in AuthKinds) combo.Items.Add(k.Label);
        combo.SelectedIndex = Math.Max(0, Array.FindIndex(AuthKinds, x => x.Id == req.AuthKind));
        combo.SelectionChanged += (_, _) =>
        {
            if (combo.SelectedIndex < 0 || AuthKinds[combo.SelectedIndex].Id == req.AuthKind) return;
            req.AuthKind = AuthKinds[combo.SelectedIndex].Id;
            Persist();
            RenderWorkspace();
        };
        var col = Ui.Col(10, Ui.Row(10, Ui.Text("Jenis autentikasi", 12.5, fg: Theme.Text2).With(t => t.VerticalAlignment = VerticalAlignment.Center), combo));

        UIElement UserPass(string what)
        {
            var u = Ui.Field("Username", req.AuthUser, mono: true);
            u.TextChanged += (_, _) => { req.AuthUser = u.Text; Persist(); };
            return Ui.Columns("*,*", 8, u, SecretBox("Password", req.AuthPass, v => req.AuthPass = v, what));
        }

        switch (req.AuthKind)
        {
            case "bearer":
            {
                var tok = Ui.Field("Token (mendukung {{token}})", req.AuthToken, mono: true);
                tok.TextChanged += (_, _) => { req.AuthToken = tok.Text; Persist(); };
                col.Children.Add(tok);
                break;
            }
            case "basic":
                col.Children.Add(UserPass("password Basic Auth"));
                break;
            case "digest" or "ntlm":
                col.Children.Add(UserPass(req.AuthKind == "digest" ? "password Digest Auth" : "password NTLM"));
                col.Children.Add(Ui.Secondary(req.AuthKind == "digest"
                    ? "GoShell menjawab tantangan 401 WWW-Authenticate: Digest dari server secara otomatis. Kredensial hanya dikirim ke host URL request ini."
                    : "Untuk server IIS/SharePoint/Exchange. Isi username dengan DOMAIN\\user bila perlu. Kredensial hanya dikirim ke host URL request ini.", 11.5, true));
                break;
            case "apikey":
            {
                var n = Ui.Field("Nama key (mis. X-API-Key)", req.ApiKeyName, mono: true);
                n.TextChanged += (_, _) => { req.ApiKeyName = n.Text; Persist(); };
                var val = Ui.Field("Nilai key", req.AuthToken, mono: true);
                val.TextChanged += (_, _) => { req.AuthToken = val.Text; Persist(); };
                var where = Ui.Segmented(["Header", "Query"], req.ApiKeyIn == "query" ? 1 : 0, i => { req.ApiKeyIn = i == 1 ? "query" : "header"; Persist(); });
                where.Width = 170;
                col.Children.Add(Ui.Columns("*,*,Auto", 8, n, val, where));
                break;
            }
            case "cookie":
            {
                var box = MultiLine("session=abc123; csrftoken=xyz\n# atau satu pasangan nama=nilai per baris (boleh tempel \"Cookie: …\" dari DevTools)", req.CookieValue, 110);
                box.TextChanged += (_, _) => { req.CookieValue = box.Text; Persist(); };
                col.Children.Add(box);
                col.Children.Add(Ui.Secondary("Dikirim sebagai header Cookie, digabung dengan cookie jar sesi. Mendukung {{variabel}}. Dihapus saat koleksi dibagikan dengan opsi hapus rahasia.", 11.5, true));
                break;
            }
            case "jwt":
                JwtEditor(req, col);
                break;
            case "oauth2":
                OAuth2Editor(req, col);
                break;
            default:
                col.Children.Add(Ui.Secondary("Request dikirim tanpa header autentikasi otomatis.", 12));
                break;
        }
        return col;
    }

    private void JwtEditor(ApiRequestItem req, StackPanel col)
    {
        var alg = new ComboBox { MinWidth = 120 };
        foreach (var a in ApiAuth.JwtAlgorithms) alg.Items.Add(a);
        alg.SelectedItem = ApiAuth.JwtAlgorithms.Contains(req.JwtAlgorithm) ? req.JwtAlgorithm : "HS256";
        alg.SelectionChanged += (_, _) =>
        {
            if (alg.SelectedItem is not string v || v == req.JwtAlgorithm) return;
            var kindChanged = v[..2] != req.JwtAlgorithm[..2];
            req.JwtAlgorithm = v;
            Persist();
            if (kindChanged) RenderWorkspace(); // HS ↔ RS/ES: kolom secret berganti
        };
        var prefix = Ui.Field("Awalan header (kosong = tanpa awalan)", req.JwtHeaderPrefix, mono: true);
        prefix.TextChanged += (_, _) => { req.JwtHeaderPrefix = prefix.Text; Persist(); };
        col.Children.Add(Ui.Columns("Auto,*", 8, alg, prefix));

        if (req.JwtAlgorithm.StartsWith("HS"))
        {
            var b64 = new CheckBox { Content = "Secret dalam base64", IsChecked = req.JwtSecretBase64, MinWidth = 0 };
            b64.Checked += (_, _) => { req.JwtSecretBase64 = true; Persist(); };
            b64.Unchecked += (_, _) => { req.JwtSecretBase64 = false; Persist(); };
            col.Children.Add(Ui.Columns("*,Auto", 10, SecretBox("Secret HMAC (mendukung {{variabel}})", req.JwtSecret, v => req.JwtSecret = v, "secret JWT"), b64));
        }
        else
        {
            var pem = MultiLine("-----BEGIN PRIVATE KEY-----\n…\n-----END PRIVATE KEY-----", req.JwtSecret, 100);
            pem.TextChanged += (_, _) => { req.JwtSecret = pem.Text; Persist(); };
            col.Children.Add(Ui.Col(4, Ui.Caps(req.JwtAlgorithm.StartsWith("RS") ? "PRIVATE KEY RSA (PEM)" : "PRIVATE KEY EC (PEM)"), pem));
        }

        var payload = MultiLine("{\n  \"sub\": \"{{user_id}}\",\n  \"role\": \"admin\"\n}", req.JwtPayload, 120);
        payload.TextChanged += (_, _) => { req.JwtPayload = payload.Text; Persist(); };
        var iat = new CheckBox { Content = "Tambah iat otomatis", IsChecked = req.JwtAddIat, MinWidth = 0 };
        iat.Checked += (_, _) => { req.JwtAddIat = true; Persist(); };
        iat.Unchecked += (_, _) => { req.JwtAddIat = false; Persist(); };
        var exp = Ui.Field("exp (detik, 0 = tanpa)", req.JwtExpSecs.ToString(), mono: true, width: 150);
        exp.TextChanged += (_, _) => { if (int.TryParse(exp.Text.Trim(), out var n) && n >= 0) { req.JwtExpSecs = n; Persist(); } };
        var copyBtn = Ui.Secondary("Salin token", G.Copy, () =>
        {
            try { Ui.CopyText(ApiClientEngine.BuildJwt(req, ActiveEnv)); M.Flash("Token JWT disalin"); }
            catch (InvalidOperationException e) { M.Flash("JWT tidak valid: " + e.Message); }
        });
        col.Children.Add(Ui.Col(4, Ui.Caps("PAYLOAD (JSON · MENDUKUNG {{VARIABEL}})"), payload));
        col.Children.Add(Ui.Row(12, iat, exp, copyBtn));
        col.Children.Add(Ui.Secondary("Token dibuat & ditandatangani ulang setiap kali request dikirim, lalu dipasang di header Authorization.", 11.5, true));
    }

    private void OAuth2Editor(ApiRequestItem req, StackPanel col)
    {
        var grants = new[] { ("client_credentials", "Client Credentials"), ("authorization_code", "Authorization Code (browser)"), ("password", "Password") };
        var grant = new ComboBox { MinWidth = 240 };
        foreach (var g in grants) grant.Items.Add(g.Item2);
        grant.SelectedIndex = Math.Max(0, Array.FindIndex(grants, g => g.Item1 == req.OAuthGrant));
        grant.SelectionChanged += (_, _) =>
        {
            if (grant.SelectedIndex < 0 || grants[grant.SelectedIndex].Item1 == req.OAuthGrant) return;
            req.OAuthGrant = grants[grant.SelectedIndex].Item1;
            Persist();
            RenderWorkspace();
        };
        col.Children.Add(Ui.Row(10, Ui.Text("Grant type", 12.5, fg: Theme.Text2).With(t => t.VerticalAlignment = VerticalAlignment.Center), grant));

        var tUrl = Ui.Field("Token URL (mis. https://sso.contoh.go.id/oauth/token)", req.OAuthTokenUrl, mono: true);
        tUrl.TextChanged += (_, _) => { req.OAuthTokenUrl = tUrl.Text; Persist(); };
        var scope = Ui.Field("Scope (opsional)", req.OAuthScope, mono: true);
        scope.TextChanged += (_, _) => { req.OAuthScope = scope.Text; Persist(); };
        if (req.OAuthGrant == "authorization_code")
        {
            var aUrl = Ui.Field("Auth URL (halaman login, mis. https://sso.contoh.go.id/oauth/authorize)", req.OAuthAuthUrl, mono: true);
            aUrl.TextChanged += (_, _) => { req.OAuthAuthUrl = aUrl.Text; Persist(); };
            col.Children.Add(Ui.Columns("*,*", 8, aUrl, tUrl));
            var redir = Ui.Field("Redirect URI (kosong = http://127.0.0.1:<port acak>/callback)", req.OAuthRedirectUri, mono: true);
            redir.TextChanged += (_, _) => { req.OAuthRedirectUri = redir.Text; Persist(); };
            var pkce = new CheckBox { Content = "PKCE (S256)", IsChecked = req.OAuthUsePkce, MinWidth = 0 };
            pkce.Checked += (_, _) => { req.OAuthUsePkce = true; Persist(); };
            pkce.Unchecked += (_, _) => { req.OAuthUsePkce = false; Persist(); };
            col.Children.Add(Ui.Columns("*,*,Auto", 8, redir, scope, pkce));
        }
        else
            col.Children.Add(Ui.Columns("*,*", 8, tUrl, scope));
        if (req.OAuthGrant == "password")
        {
            var u = Ui.Field("Username pengguna", req.AuthUser, mono: true);
            u.TextChanged += (_, _) => { req.AuthUser = u.Text; Persist(); };
            col.Children.Add(Ui.Columns("*,*", 8, u, SecretBox("Password pengguna", req.AuthPass, v => req.AuthPass = v, "password OAuth")));
        }

        var cid = Ui.Field("Client ID", req.OAuthClientId, mono: true);
        cid.TextChanged += (_, _) => { req.OAuthClientId = cid.Text; Persist(); };
        var tok = Ui.Field("Access Token aktif (terisi otomatis setelah Ambil Token)", req.AuthToken, mono: true);
        tok.TextChanged += (_, _) => { req.AuthToken = tok.Text; Persist(); };
        var expiry = Ui.Secondary(OAuthExpiryText(req), 11.5, true);

        var fetchBtn = Ui.Primary(_oauthCts != null ? "Menunggu…" : "Ambil Access Token", G.Key, async () =>
        {
            if (_oauthCts != null) { _oauthCts.Cancel(); return; }
            _oauthCts = new CancellationTokenSource();
            if (req.OAuthGrant == "authorization_code") M.Flash("Selesaikan login di browser. Klik tombol lagi untuk membatalkan.");
            try
            {
                await ApiClientEngine.FetchOAuth2TokenAsync(req, ActiveEnv, _oauthCts.Token);
                tok.Text = req.AuthToken;
                Persist();
                M.Flash(string.IsNullOrEmpty(req.OAuthRefreshToken) ? "Access Token OAuth 2.0 berhasil diambil" : "Access Token & refresh token OAuth 2.0 berhasil diambil");
            }
            catch (OperationCanceledException) { M.Flash("Pengambilan token dibatalkan"); }
            catch (Exception ex) { M.Flash("OAuth 2.0 gagal: " + ex.Message); }
            finally
            {
                _oauthCts?.Dispose();
                _oauthCts = null;
                if (_active == req) RenderWorkspace();
            }
        });
        col.Children.Add(Ui.Columns("*,*,Auto", 8, cid, SecretBox("Client Secret (kosong untuk public client)", req.OAuthClientSecret, v => req.OAuthClientSecret = v, "client secret OAuth"), fetchBtn));
        col.Children.Add(tok);

        var refreshBtn = string.IsNullOrEmpty(req.OAuthRefreshToken) ? null : Ui.Secondary("Refresh sekarang", G.Refresh, async () =>
        {
            try
            {
                await ApiClientEngine.RefreshOAuth2IfNeededAsync(req, ActiveEnv, CancellationToken.None, force: true);
                Persist();
                M.Flash("Access Token diperbarui dengan refresh token");
            }
            catch (Exception ex) { M.Flash("Refresh token gagal: " + ex.Message); }
            if (_active == req) RenderWorkspace();
        });
        col.Children.Add(Ui.Columns("*,Auto", 8, expiry, refreshBtn));
    }

    private static string OAuthExpiryText(ApiRequestItem req)
    {
        var refresh = string.IsNullOrEmpty(req.OAuthRefreshToken) ? "" : " Refresh token tersimpan: token diperbarui otomatis sebelum request dikirim bila kedaluwarsa.";
        if (string.IsNullOrEmpty(req.AuthToken)) return "Belum ada token." + refresh;
        if (req.OAuthExpiresAtMs <= 0) return "Masa berlaku token tidak diketahui." + refresh;
        var left = Ui.FromMs(req.OAuthExpiresAtMs) - DateTimeOffset.UtcNow;
        var when = Ui.FromMs(req.OAuthExpiresAtMs).LocalDateTime.ToString("d MMM HH.mm", new System.Globalization.CultureInfo("id-ID"));
        return (left <= TimeSpan.Zero ? $"Token kedaluwarsa ({when})." : $"Token berlaku sampai {when} (±{(int)Math.Ceiling(left.TotalMinutes)} menit lagi).") + refresh;
    }

    private static int ScriptCount(ApiRequestItem r) =>
        (string.IsNullOrWhiteSpace(r.PreRequestScript) ? 0 : 1) + (string.IsNullOrWhiteSpace(r.TestScript) ? 0 : 1);

    private static readonly (string Label, string Code)[] PreSnippets =
    [
        ("Set variabel environment", "pm.environment.set(\"nama\", \"nilai\");"),
        ("Header X-Request-Id acak", "pm.request.headers.upsert({ key: \"X-Request-Id\", value: require('uuid').v4() });"),
        ("Tanda tangan HMAC-SHA256 + timestamp",
            "const ts = Math.floor(Date.now() / 1000).toString();\nconst body = pm.request.body.raw || \"\";\n" +
            "const sig = CryptoJS.HmacSHA256(ts + body, pm.environment.get(\"api_secret\")).toString(CryptoJS.enc.Hex);\n" +
            "pm.request.headers.upsert({ key: \"X-Timestamp\", value: ts });\npm.request.headers.upsert({ key: \"X-Signature\", value: sig });"),
        ("Variabel lokal request ini", "pm.variables.set(\"halaman\", \"1\"); // dipakai sebagai {{halaman}} hanya untuk request ini"),
        ("Tulis ke console", "console.log(\"URL:\", pm.request.url.toString());"),
    ];

    private static readonly (string Label, string Code)[] TestSnippets =
    [
        ("Status 200", "pm.test(\"Status 200\", () => {\n    pm.response.to.have.status(200);\n});"),
        ("Waktu respons < 500 ms", "pm.test(\"Respons < 500 ms\", () => {\n    pm.expect(pm.response.responseTime).to.be.below(500);\n});"),
        ("Field JSON ada", "pm.test(\"Ada field id\", () => {\n    pm.expect(pm.response.json()).to.have.property(\"id\");\n});"),
        ("Nilai field JSON", "pm.test(\"status = ok\", () => {\n    pm.expect(pm.response.json().status).to.eql(\"ok\");\n});"),
        ("Simpan token ke environment", "const data = pm.response.json();\npm.environment.set(\"token\", data.access_token || data.token);"),
        ("Header Content-Type JSON", "pm.test(\"Content-Type JSON\", () => {\n    pm.expect(pm.response.headers.get(\"Content-Type\")).to.include(\"application/json\");\n});"),
    ];

    private UIElement ScriptEditor(ApiRequestItem req)
    {
        var pre = _scriptTab == 0;
        var seg = Ui.Segmented([
            "Pre-request" + (string.IsNullOrWhiteSpace(req.PreRequestScript) ? "" : " ●"),
            "Tes" + (string.IsNullOrWhiteSpace(req.TestScript) ? "" : " ●"),
        ], _scriptTab, i => { _scriptTab = i; RenderWorkspace(); });
        seg.Width = 240;
        var box = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12.5, MinHeight = 190,
            IsSpellCheckEnabled = false, IsReadOnly = _activeIsReadOnlyTeam,
            PlaceholderText = pre
                ? "// Dijalankan sebelum request dikirim (JavaScript, API Postman pm.*)\n// pm.environment.set(\"ts\", Date.now());\n// pm.request.headers.upsert({ key: \"X-Sig\", value: CryptoJS.SHA256(\"a\").toString() });"
                : "// Dijalankan setelah respons diterima\n// pm.test(\"Status 200\", () => pm.response.to.have.status(200));\n// pm.environment.set(\"token\", pm.response.json().token);",
            Text = (pre ? req.PreRequestScript : req.TestScript).Replace("\r\n", "\n").Replace("\n", "\r"),
        };
        ScrollViewer.SetHorizontalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        box.TextChanged += (_, _) =>
        {
            var text = box.Text.Replace("\r\n", "\n").Replace('\r', '\n');
            if (pre) req.PreRequestScript = text; else req.TestScript = text;
            Persist();
        };
        // Tab menyisipkan 4 spasi (bukan pindah fokus)
        box.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Tab) return;
            e.Handled = true;
            var at = box.SelectionStart;
            box.Text = box.Text.Remove(at, box.SelectionLength).Insert(at, "    ");
            box.SelectionStart = at + 4;
        };

        var snippets = new MenuFlyout();
        foreach (var (label, code) in pre ? PreSnippets : TestSnippets)
        {
            var c = code;
            snippets.Items.Add(MenuItem(label, G.Code, () =>
            {
                var cur = box.Text.TrimEnd('\r', '\n', ' ');
                box.Text = (cur.Length > 0 ? cur + "\r\r" : "") + c.Replace("\n", "\r");
                box.SelectionStart = box.Text.Length;
                box.Focus(FocusState.Programmatic);
            }));
        }
        var snipBtn = new DropDownButton { Content = Ui.Row(6, Ui.Icon(G.Code, 12), Ui.Text("Sisipkan contoh", 12.5)), Flyout = snippets, IsEnabled = !_activeIsReadOnlyTeam };
        var head = Ui.Columns("Auto,*,Auto", 8, seg, new Border(), snipBtn);
        var help = Ui.Secondary(
            "JavaScript (ES2023) dengan API Postman: pm.environment / pm.variables (get, set, unset), pm.request (url, method, headers, body.raw), " +
            "pm.response (code, json(), text(), headers, to.have.status), pm.test + pm.expect (gaya chai), console.log, btoa/atob, " +
            "require('crypto-js') & require('uuid'). Script dari koleksi Postman ikut diimpor. Sandbox: tanpa akses berkas/jaringan, batas 5 detik.", 11.5, true);
        return Ui.Col(8, head, box, help);
    }

    private UIElement BodyEditor(ApiRequestItem req)
    {
        var kinds = new[] { ("none", "None"), ("json", "JSON"), ("graphql", "GraphQL"), ("raw", "Raw Text"), ("form", "x-www-form"), ("multipart", "multipart/form-data"), ("binary", "Biner") };
        var idx = Array.FindIndex(kinds, x => x.Item1 == req.BodyKind);
        var seg = Ui.Segmented(kinds.Select(x => x.Item2).ToArray(), Math.Max(0, idx), i => { req.BodyKind = kinds[i].Item1; Persist(); RenderWorkspace(); });
        seg.HorizontalAlignment = HorizontalAlignment.Left;

        if (req.BodyKind == "none") return Ui.Col(8, seg, Ui.Secondary("Request tanpa body.", 12));
        if (req.BodyKind == "form") return Ui.Col(8, seg, KvEditor(req.FormFields, "Field form URL-encoded"));
        if (req.BodyKind == "multipart") return Ui.Col(8, seg, MultipartEditor(req.MultipartFields));
        if (req.BodyKind == "binary") return Ui.Col(8, seg, BinaryBodyEditor(req));
        if (req.BodyKind == "graphql")
        {
            var qBox = new TextBox
            {
                AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 138, IsSpellCheckEnabled = false,
                PlaceholderText = "query ($id: ID!) {\n  user(id: $id) { id name }\n}",
            };
            qBox.Text = req.BodyText;
            qBox.TextChanged += (_, _) => { req.BodyText = qBox.Text; Persist(); };

            var vBox = new TextBox
            {
                AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 138, IsSpellCheckEnabled = false,
                PlaceholderText = "{\n  \"id\": \"1\"\n}",
            };
            vBox.Text = req.GraphqlVars;
            vBox.TextChanged += (_, _) => { req.GraphqlVars = vBox.Text; Persist(); };

            return Ui.Col(8, seg, Ui.Columns("2*,*", 8,
                Ui.Col(4, Ui.Caps("QUERY GRAPHQL"), qBox),
                Ui.Col(4, Ui.Caps("VARIABLES (JSON)"), vBox)));
        }

        var tb = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 138, IsSpellCheckEnabled = false,
            PlaceholderText = req.BodyKind == "json" ? "{\n  \"key\": \"value\"\n}" : "Isi body…",
        };
        tb.Text = req.BodyText;
        tb.TextChanged += (_, _) => { req.BodyText = tb.Text; Persist(); };
        var fmt = req.BodyKind == "json" ? Ui.Secondary("Rapikan JSON", G.Sparkle, () => { var p = ApiClientEngine.PrettyJson(tb.Text); req.BodyText = p; tb.Text = p; Persist(); }) : null;
        return Ui.Col(8, Ui.Columns("*,Auto", 8, seg, fmt), tb);
    }

    private UIElement MultipartEditor(List<ApiMultipartField> fields)
    {
        var col = Ui.Col(6);
        foreach (var field in fields)
        {
            var f = field;
            var en = new CheckBox { IsChecked = f.Enabled, MinWidth = 0 };
            en.Checked += (_, _) => { f.Enabled = true; Persist(); };
            en.Unchecked += (_, _) => { f.Enabled = false; Persist(); };
            var k = Ui.Field("Nama field", f.Key, mono: true);
            k.TextChanged += (_, _) => { f.Key = k.Text; Persist(); };
            var kindPick = new ComboBox { Width = 86 };
            kindPick.Items.Add("Teks");
            kindPick.Items.Add("File");
            kindPick.SelectedIndex = f.Kind == "file" ? 1 : 0;
            kindPick.SelectionChanged += (_, _) => { f.Kind = kindPick.SelectedIndex == 1 ? "file" : "text"; Persist(); RenderWorkspace(); };
            var v = Ui.Field(f.Kind == "file" ? "Path file lokal…" : "Nilai teks…", f.Value, mono: true);
            v.TextChanged += (_, _) => { f.Value = v.Text; Persist(); };
            UIElement? pickBtn = f.Kind == "file"
                ? Ui.Secondary("Pilih File…", G.Folder, () => _ = PickMultipartFile(f))
                : null;
            var rm = Ui.IconBtn(G.Delete, "Hapus", () => { fields.Remove(f); Persist(); RenderWorkspace(); }, Theme.Brush("#E5484D"), size: 11);
            col.Children.Add(Ui.Columns("Auto,160,Auto,*,Auto,Auto", 6, en, k, kindPick, v, pickBtn, rm));
        }
        var add = Ui.Secondary("Tambah field", G.Add, () => { fields.Add(new ApiMultipartField()); Persist(); RenderWorkspace(); });
        col.Children.Add(Ui.Columns("Auto,*", 10, add, Ui.Secondary("Unggah file & teks sekaligus (multipart/form-data)", 11.5)));
        return col;
    }

    private UIElement BinaryBodyEditor(ApiRequestItem req)
    {
        var path = Ui.Field("Path berkas lokal (mendukung {{variabel}})…", req.BodyFile, mono: true);
        path.IsReadOnly = _activeIsReadOnlyTeam;
        path.TextChanged += (_, _) => { req.BodyFile = path.Text; Persist(); };
        var pick = Ui.Secondary("Pilih Berkas…", G.Folder, async () =>
        {
            if (await PickLocalFile("*") is { } f) { req.BodyFile = f; Persist(); RenderWorkspace(); }
        });
        string info;
        var resolved = ApiClientEngine.ResolveVars(req.BodyFile, ActiveEnv).Trim().Trim('"');
        if (resolved.Length == 0) info = "Isi berkas dikirim apa adanya sebagai body (mis. gambar, PDF, ZIP, firmware).";
        else if (!File.Exists(resolved)) info = "Berkas tidak ditemukan.";
        else
        {
            var userCt = req.Headers.LastOrDefault(h => h.Enabled && h.Key.Trim().Equals("Content-Type", StringComparison.OrdinalIgnoreCase))?.Value;
            info = $"{new FileInfo(resolved).Length:N0} byte · Content-Type: {(string.IsNullOrWhiteSpace(userCt) ? ApiAuth.GuessContentType(resolved) + " (otomatis dari ekstensi; tulis header Content-Type untuk mengganti)" : userCt)}";
        }
        return Ui.Col(8, Ui.Columns("*,Auto", 8, path, pick), Ui.Secondary(info, 11.5));
    }

    /// <summary>Pemilih berkas lokal; mengembalikan path atau null bila dibatalkan.</summary>
    private static async Task<string?> PickLocalFile(params string[] filters)
    {
        var picker = new FileOpenPicker();
        foreach (var f in filters) picker.FileTypeFilter.Add(f);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSingleFileAsync();
        return file?.Path;
    }

    private async Task PickMultipartFile(ApiMultipartField field)
    {
        var picker = new FileOpenPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        field.Value = file.Path;
        Persist();
        RenderWorkspace();
    }

    private UIElement TestsAndExtractorsEditor(ApiRequestItem req)
    {
        var col = Ui.Col(10);

        // 1. Auto-ekstrak variabel dari JSON response (#5)
        col.Children.Add(Ui.Caps("AUTO-EKSTRAK VARIABEL KE ENVIRONMENT AKTIF (SAAT 2xx)"));
        foreach (var ex in req.Extractors)
        {
            var e = ex;
            var en = new CheckBox { IsChecked = e.Enabled, MinWidth = 0 };
            en.Checked += (_, _) => { e.Enabled = true; Persist(); };
            en.Unchecked += (_, _) => { e.Enabled = false; Persist(); };
            var jp = Ui.Field("JSON path (mis. data.token atau access_token)", e.JsonPath, mono: true);
            jp.TextChanged += (_, _) => { e.JsonPath = jp.Text; Persist(); };
            var vn = Ui.Field("Nama variabel (mis. token)", e.VarName, mono: true);
            vn.TextChanged += (_, _) => { e.VarName = vn.Text; Persist(); };
            var rm = Ui.IconBtn(G.Delete, "Hapus", () => { req.Extractors.Remove(e); Persist(); RenderWorkspace(); }, Theme.Brush("#E5484D"), size: 11);
            col.Children.Add(Ui.Columns("Auto,*,*,Auto", 6, en, jp, vn, rm));
        }
        col.Children.Add(Ui.Secondary("Tambah Ekstraktor", G.Add, () => { req.Extractors.Add(new ApiExtractor { JsonPath = "access_token", VarName = "token" }); Persist(); RenderWorkspace(); }));

        col.Children.Add(Ui.Divider());

        // 2. Assertions / Test ringan (#11)
        col.Children.Add(Ui.Caps("ASSERTIONS / TEST OTOMATIS"));
        var aKinds = new[] { ("status", "Status =="), ("contains", "Body memuat"), ("json_exists", "JSON path ada"), ("json_eq", "JSON path ==") };
        foreach (var asrt in req.Assertions)
        {
            var a = asrt;
            var en = new CheckBox { IsChecked = a.Enabled, MinWidth = 0 };
            en.Checked += (_, _) => { a.Enabled = true; Persist(); };
            en.Unchecked += (_, _) => { a.Enabled = false; Persist(); };
            var kPick = new ComboBox { Width = 135 };
            foreach (var (_, lbl) in aKinds) kPick.Items.Add(lbl);
            kPick.SelectedIndex = Math.Max(0, Array.FindIndex(aKinds, x => x.Item1 == a.Kind));
            kPick.SelectionChanged += (_, _) => { a.Kind = aKinds[Math.Max(0, kPick.SelectedIndex)].Item1; Persist(); RenderWorkspace(); };
            var tgt = a.Kind is "json_exists" or "json_eq" ? Ui.Field("JSON path (mis. data.ok)", a.Target, mono: true) : null;
            if (tgt != null) tgt.TextChanged += (_, _) => { a.Target = tgt.Text; Persist(); };
            var exp = a.Kind != "json_exists" ? Ui.Field("Nilai harapan", a.Expected, mono: true) : null;
            if (exp != null) exp.TextChanged += (_, _) => { a.Expected = exp.Text; Persist(); };
            var rm = Ui.IconBtn(G.Delete, "Hapus", () => { req.Assertions.Remove(a); Persist(); RenderWorkspace(); }, Theme.Brush("#E5484D"), size: 11);
            col.Children.Add(Ui.Columns("Auto,Auto,*,*,Auto", 6, en, kPick, tgt, exp, rm));
        }
        col.Children.Add(Ui.Secondary("Tambah Assertion", G.Add, () => { req.Assertions.Add(new ApiAssertion { Kind = "status", Expected = "200" }); Persist(); RenderWorkspace(); }));
        return col;
    }

    private UIElement OptionsEditor(ApiRequestItem req)
    {
        var col = Ui.Col(10);

        // Timeout & SSL (#6)
        var sslCb = new CheckBox { Content = "Abaikan verifikasi sertifikat SSL/TLS (khusus server internal / self-signed)", IsChecked = req.AllowInsecureSsl };
        sslCb.Checked += (_, _) => { req.AllowInsecureSsl = true; Persist(); };
        sslCb.Unchecked += (_, _) => { req.AllowInsecureSsl = false; Persist(); };

        var toBox = Ui.Number(req.TimeoutSecs <= 0 ? 60 : req.TimeoutSecs, 5, 300, 90);
        toBox.ValueChanged += (_, _) => { if (!double.IsNaN(toBox.Value)) { req.TimeoutSecs = (int)Math.Clamp(toBox.Value, 5, 300); Persist(); } };
        var toRow = Ui.Row(10, Ui.Text("Batas waktu (detik):", 12.5), toBox, Ui.Secondary("(5 – 300 detik, bawaan 60)", 11.5));

        // Proxy / Tunnel SSH GoShell (#7)
        var proxyBox = Ui.Field("Contoh: socks5://127.0.0.1:1080 atau http://127.0.0.1:8080 (kosong = langsung)", req.ProxyUrl, mono: true);
        proxyBox.TextChanged += (_, _) => { req.ProxyUrl = proxyBox.Text; Persist(); };

        var dynForwards = M.ForwardsShown.Where(f => f.Kind == ForwardKind.Dynamic).ToList();
        UIElement? tunnelPick = null;
        if (dynForwards.Count > 0)
        {
            var cb = new ComboBox { PlaceholderText = "Pakai Tunnel SOCKS GoShell…", Width = 240 };
            foreach (var f in dynForwards)
            {
                var active = M.Tunnels.IsRunning(f.Id) ? "● Aktif" : "○ Mati";
                cb.Items.Add($"{f.Label} ({f.BindAddress}:{f.BindPort} · {active})");
            }
            cb.SelectionChanged += (_, _) =>
            {
                if (cb.SelectedIndex < 0 || cb.SelectedIndex >= dynForwards.Count) return;
                var f = dynForwards[cb.SelectedIndex];
                var url = $"socks5://{f.BindAddress}:{f.BindPort}";
                req.ProxyUrl = url;
                proxyBox.Text = url;
                Persist();
                if (!M.Tunnels.IsRunning(f.Id))
                    M.Flash($"Proxy diisi {url} — aktifkan tunnel \"{f.Label}\" di menu Port Forwarding sebelum mengirim.");
            };
            tunnelPick = cb;
        }

        col.Children.Add(sslCb);
        col.Children.Add(toRow);
        col.Children.Add(Ui.Caps("PROXY / TUNNEL SSH GOSHELL"));
        col.Children.Add(Ui.Columns("*,Auto", 8, proxyBox, tunnelPick));

        // Sertifikat klien (mTLS)
        col.Children.Add(Ui.Caps("SERTIFIKAT KLIEN (mTLS)"));
        var certBox = Ui.Field("Berkas .pfx / .p12, atau sertifikat .pem / .crt (kosong = tanpa mTLS)", req.ClientCertPath, mono: true);
        certBox.TextChanged += (_, _) => { req.ClientCertPath = certBox.Text; Persist(); };
        var keyBox = Ui.Field("Private key .pem / .key (kosong bila ada di berkas PFX/sertifikat)", req.ClientKeyPath, mono: true);
        keyBox.TextChanged += (_, _) => { req.ClientKeyPath = keyBox.Text; Persist(); };
        var certPick = Ui.Secondary("Pilih…", G.Folder, async () =>
        {
            if (await PickLocalFile(".pfx", ".p12", ".pem", ".crt", ".cer") is { } f) { req.ClientCertPath = f; certBox.Text = f; Persist(); }
        });
        var keyPick = Ui.Secondary("Pilih…", G.Folder, async () =>
        {
            if (await PickLocalFile(".pem", ".key") is { } f) { req.ClientKeyPath = f; keyBox.Text = f; Persist(); }
        });
        var certPw = SecretBox("Password PFX / private key (opsional)", req.ClientCertPassword, v => req.ClientCertPassword = v, "password sertifikat klien");
        var certStatus = Ui.Secondary("Dipakai untuk HTTPS dan WebSocket wss://. Path & password mendukung {{variabel}}.", 11.5);
        var check = Ui.Secondary("Periksa sertifikat", G.Shield, () =>
        {
            try
            {
                using var c = ApiClientEngine.LoadClientCert(req, ActiveEnv);
                certStatus.Text = $"✓ {c.Subject} · berlaku s.d. {c.NotAfter:yyyy-MM-dd} · private key ada";
            }
            catch (Exception e) { certStatus.Text = "✗ " + e.Message; }
        });
        col.Children.Add(Ui.Columns("*,Auto", 8, certBox, certPick));
        col.Children.Add(Ui.Columns("*,Auto", 8, keyBox, keyPick));
        col.Children.Add(Ui.Columns("*,Auto", 8, certPw, check));
        col.Children.Add(certStatus);
        return col;
    }

    // ---------------------------------------------------------------- Response Panel (#9 Cookies, #10 Preview & Save, #11 Tests)

    private FrameworkElement ResponsePanel(ApiRequestItem req)
    {
        Border Shell(UIElement c) => new()
        {
            Child = c, CornerRadius = new CornerRadius(10), Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
        };
        StackPanel Center(params UIElement?[] kids) => Ui.Col(10, kids).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; });

        if (_sending)
            return Shell(Center(new ProgressRing { IsActive = true, Width = 30, Height = 30 },
                Ui.Text("Mengirim request…", 13.5, FontWeights.SemiBold).With(t => t.HorizontalAlignment = HorizontalAlignment.Center),
                Ui.Secondary("Klik Batal di bar atas untuk menghentikan", 12).With(t => t.HorizontalAlignment = HorizontalAlignment.Center)));

        if (!_responses.TryGetValue(req.Id, out var resp))
            return Shell(Center(Ui.Icon(G.Globe, 30, Theme.Text3).With(i => i.HorizontalAlignment = HorizontalAlignment.Center),
                Ui.Text("Kirim request untuk melihat respons", 14, FontWeights.SemiBold).With(t => t.HorizontalAlignment = HorizontalAlignment.Center),
                Ui.Row(6, Ui.Secondary("Tekan", 12), Ui.Pill("Kirim"), Ui.Secondary("atau", 12), Ui.Pill("Ctrl+Enter")).With(r => r.HorizontalAlignment = HorizontalAlignment.Center)));

        if (resp.Error != null)
            return Shell(Ui.Col(10,
                Ui.Row(10, Ui.Icon(G.Warning, 18, Theme.Brush(Theme.Orange)), Ui.Text(resp.Reason, 15, FontWeights.Bold),
                    Ui.Pill($"{resp.ElapsedMs} ms")),
                Ui.Text(resp.Error, 13, fg: Theme.Text2, wrap: true).With(t => t.IsTextSelectionEnabled = true)).With(c => c.Margin = new Thickness(18)));

        var stColor = resp.StatusCode is >= 200 and < 300 ? Theme.Green : resp.StatusCode is >= 300 and < 400 ? "#3B82F6" : "#EF4444";
        var status = new Border
        {
            Background = Theme.Brush(stColor, 0.15), CornerRadius = new CornerRadius(6), Padding = new Thickness(9, 3, 9, 4), VerticalAlignment = VerticalAlignment.Center,
            Child = Ui.Text($"{resp.StatusCode} {resp.Reason}", 12.5, FontWeights.Bold, Theme.Brush(stColor)),
        };
        var meta = Ui.Secondary($"{resp.ElapsedMs} ms  ·  {Ui.Bytes((ulong)Math.Max(0, resp.SizeBytes))}", 12);

        var passCnt = resp.TestResults.Count(t => t.Passed);
        var tabs = UnderlineTabs([
            ("Body", null), ("Headers", $"{resp.Headers.Count}"), ("Cookies", resp.Cookies.Count > 0 ? $"{resp.Cookies.Count}" : null),
            ("Tests", resp.TestResults.Count > 0 ? $"{passCnt}/{resp.TestResults.Count}" : resp.ExtractedVars.Count > 0 ? "var" : resp.ScriptLogs is { Count: > 0 } ? "log" : null),
        ], _respTab, i => { _respTab = i; RenderWorkspace(); });

        var bodyHost = new Border();
        UIElement? modeSeg = null, find = null;
        if (_respTab == 0)
        {
            var seg = Ui.Segmented(["Pretty", "Raw", "Preview"], _bodyMode, i => { _bodyMode = i; bodyHost.Child = BodyView(resp); });
            seg.Width = 210;
            modeSeg = seg;
            var findBox = Ui.Field("Cari di respons…", _respFind);
            findBox.Width = 200;
            ToolTipService.SetToolTip(findBox, "Ketik untuk mencari · Enter = hasil berikutnya");
            findBox.TextChanged += (_, _) => { _respFind = findBox.Text; _findFrom = 0; bodyHost.Child = BodyView(resp); };
            findBox.KeyDown += (_, e) =>
            {
                if (e.Key != Windows.System.VirtualKey.Enter || _respFind.Length == 0) return;
                e.Handled = true;
                _findFrom++;
                bodyHost.Child = BodyView(resp);
            };
            find = findBox;
        }
        var copy = Ui.IconBtn(G.Copy, "Salin body respons", () => { Ui.CopyText(resp.Body); M.Flash("Respons disalin"); });
        var save = Ui.IconBtn(G.Download, "Simpan respons ke file…", () => _ = SaveResponseFile(resp));
        var head = Ui.Columns("Auto,Auto,Auto,*,Auto,Auto,Auto,Auto", 10, status, meta, tabs, new Border(), modeSeg, find, copy, save);
        head.Padding = new Thickness(14, 2, 8, 0);

        bodyHost.Child = _respTab switch
        {
            1 => KvList(resp.Headers, "Tidak ada header."),
            2 => CookiesView(resp),
            3 => TestsView(resp),
            _ => BodyView(resp),
        };
        bodyHost.Padding = new Thickness(_respTab == 0 ? 0 : 14, 0, 0, 0);
        return Shell(Ui.Rows("Auto,Auto,*", 0, head, Ui.Divider(), bodyHost));
    }

    private static bool LooksJson(ApiResponseResult r)
    {
        var t = r.Body.TrimStart('﻿', ' ', '\t', '\r', '\n');
        return r.ContentType.Contains("json", StringComparison.OrdinalIgnoreCase) || t.StartsWith('{') || t.StartsWith('[');
    }

    private UIElement BodyView(ApiResponseResult resp)
    {
        if (_bodyMode == 2) return BuildPreview(resp);
        var json = LooksJson(resp);
        var text = _bodyMode == 0 && json ? ApiClientEngine.PrettyJson(resp.Body) : resp.Body;
        // JSON berwarna untuk ukuran wajar; teks besar / pencarian memakai TextBox agar cepat & bisa disorot
        if (_bodyMode == 0 && json && _respFind.Length == 0 && text.Length <= 300_000)
            return ColoredJson(text);

        var tb = new TextBox
        {
            IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12.5,
            BorderThickness = new Thickness(0), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), Padding = new Thickness(14, 10, 14, 10),
            SelectionHighlightColorWhenNotFocused = Theme.Brush(Theme.Accent, 0.45),
        };
        tb.Text = text.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
        ScrollViewer.SetVerticalScrollBarVisibility(tb, ScrollBarVisibility.Auto);
        ScrollViewer.SetHorizontalScrollBarVisibility(tb, ScrollBarVisibility.Auto);
        if (_respFind.Length > 0)
        {
            var hits = new List<int>();
            for (int i = tb.Text.IndexOf(_respFind, StringComparison.OrdinalIgnoreCase); i >= 0 && hits.Count < 10_000; i = tb.Text.IndexOf(_respFind, i + 1, StringComparison.OrdinalIgnoreCase))
                hits.Add(i);
            if (hits.Count > 0)
            {
                var at = hits[_findFrom % hits.Count];
                tb.Loaded += (_, _) => tb.Select(at, _respFind.Length);
            }
            var info = Ui.Secondary(hits.Count == 0 ? $"Tidak ditemukan: \"{_respFind}\"" : $"{_findFrom % hits.Count + 1} dari {hits.Count} hasil", 11.5);
            info.Margin = new Thickness(14, 8, 0, 0);
            return Ui.Rows("Auto,*", 0, info, tb);
        }
        return tb;
    }

    private static readonly System.Text.RegularExpressions.Regex JsonTok = new(
        "(?<s>\"(?:\\\\.|[^\"\\\\])*\")(?<c>\\s*:)?|(?<n>-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?)|(?<k>\\btrue\\b|\\bfalse\\b|\\bnull\\b)|(?<p>[{}\\[\\],:])|(?<w>\\s+)|(?<o>.)",
        System.Text.RegularExpressions.RegexOptions.Compiled);

    /// <summary>JSON berwarna dengan nomor baris (kunci, string, angka, kata kunci).</summary>
    private static UIElement ColoredJson(string json)
    {
        var dark = Theme.Dark;
        var cKey = Theme.Brush(dark ? "#7DD3FC" : "#0369A1");
        var cStr = Theme.Brush(dark ? "#86EFAC" : "#15803D");
        var cNum = Theme.Brush(dark ? "#FBBF24" : "#B45309");
        var cKw = Theme.Brush(dark ? "#C084FC" : "#7E22CE");
        var cPunct = Theme.Text2;
        var lines = json.Replace("\r\n", "\n").Split('\n');
        var nums = new TextBlock
        {
            Text = string.Join("\n", Enumerable.Range(1, lines.Length)), FontFamily = Theme.MonoFont, FontSize = 12.5, Foreground = Theme.Text3,
            TextAlignment = TextAlignment.Right, LineHeight = 20, LineStackingStrategy = LineStackingStrategy.BlockLineHeight, Margin = new Thickness(0, 0, 16, 0),
        };
        var rtb = new RichTextBlock
        {
            FontFamily = Theme.MonoFont, FontSize = 12.5, LineHeight = 20, LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
            IsTextSelectionEnabled = true, Foreground = Theme.Text, TextWrapping = TextWrapping.NoWrap,
        };
        var para = new Microsoft.UI.Xaml.Documents.Paragraph();
        for (int li = 0; li < lines.Length; li++)
        {
            foreach (System.Text.RegularExpressions.Match m in JsonTok.Matches(lines[li]))
            {
                if (m.Groups["s"].Success)
                {
                    para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Groups["s"].Value, Foreground = m.Groups["c"].Success ? cKey : cStr });
                    if (m.Groups["c"].Success) para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Groups["c"].Value, Foreground = cPunct });
                }
                else if (m.Groups["n"].Success) para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Value, Foreground = cNum });
                else if (m.Groups["k"].Success) para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Value, Foreground = cKw });
                else if (m.Groups["p"].Success) para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Value, Foreground = cPunct });
                else para.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = m.Value });
            }
            if (li < lines.Length - 1) para.Inlines.Add(new Microsoft.UI.Xaml.Documents.LineBreak());
        }
        rtb.Blocks.Add(para);
        var grid = Ui.Columns("Auto,*", 0, nums, rtb);
        grid.Padding = new Thickness(14, 10, 14, 10);
        return new ScrollViewer
        {
            Content = grid, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Enabled,
        };
    }

    private static UIElement KvList(IEnumerable<(string, string)> items, string empty)
    {
        var col = Ui.Col(0);
        foreach (var (k, v) in items)
        {
            var row = Ui.Columns("240,*", 12, Ui.Text(k, 12.5, FontWeights.SemiBold, mono: true),
                Ui.Text(v, 12.5, fg: Theme.Text2, mono: true, wrap: true).With(t => t.IsTextSelectionEnabled = true));
            col.Children.Add(new Border { Child = row, Padding = new Thickness(0, 7, 0, 7), BorderBrush = Theme.Ink(0.05), BorderThickness = new Thickness(0, 0, 0, 1) });
        }
        if (col.Children.Count == 0) col.Children.Add(Ui.Secondary(empty, 12).With(x => x.Margin = new Thickness(0, 12, 0, 0)));
        return new ScrollViewer { Content = col, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Padding = new Thickness(0, 4, 14, 8) };
    }

    private UIElement CookiesView(ApiResponseResult resp)
    {
        var top = Ui.Columns("*,Auto", 8,
            Ui.Secondary("Cookie Jar aktif otomatis selama sesi GoShell (termasuk Set-Cookie dari server).", 11.5, true),
            Ui.Secondary("Hapus semua cookie", G.Delete, () => { ApiClientEngine.ClearCookies(); M.Flash("Cookie Jar dikosongkan"); }));
        top.Margin = new Thickness(0, 10, 14, 4);
        return Ui.Rows("Auto,*", 0, top, KvList(resp.Cookies, "Tidak ada cookie untuk domain ini."));
    }

    private static UIElement TestsView(ApiResponseResult resp)
    {
        var tc = Ui.Col(8);
        if (resp.ExtractedVars.Count > 0)
        {
            tc.Children.Add(Ui.Caps("Variabel diekstrak ke environment"));
            foreach (var (vn, vv) in resp.ExtractedVars)
                tc.Children.Add(Ui.Row(8, Ui.Badge($"{{{{{vn}}}}}", Theme.Accent), Ui.Text(vv.Length > 80 ? vv[..80] + "…" : vv, 12, mono: true, fg: Theme.Text2)));
        }
        if (resp.TestResults.Count == 0)
            tc.Children.Add(Ui.Secondary("Belum ada assertion. Tambahkan di tab Tests atau tulis pm.test di tab Script.", 12));
        foreach (var tr in resp.TestResults)
            tc.Children.Add(Ui.Row(8, Ui.Badge(tr.Passed ? "PASS" : "FAIL", tr.Passed ? Theme.Green : "#EF4444"), Ui.Text(tr.Label, 12.5, FontWeights.SemiBold),
                Ui.Secondary(tr.Detail, 12).With(t => t.IsTextSelectionEnabled = true)));
        if (resp.ScriptLogs is { Count: > 0 } logs)
        {
            tc.Children.Add(Ui.Caps("Console script").With(x => x.Margin = new Thickness(0, 8, 0, 0)));
            tc.Children.Add(new Border
            {
                Background = Theme.Ink(0.04), CornerRadius = new CornerRadius(6), Padding = new Thickness(10, 8, 10, 8),
                Child = Ui.Text(string.Join("\n", logs), 12, fg: Theme.Text2, mono: true, wrap: true).With(t => t.IsTextSelectionEnabled = true),
            });
        }
        return new ScrollViewer { Content = tc, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Padding = new Thickness(0, 12, 14, 8) };
    }

    private static UIElement BuildPreview(ApiResponseResult resp)
    {
        if (ApiClientEngine.IsImage(resp.ContentType) && resp.RawBytes.Length > 0)
        {
            var img = new Image { Stretch = Stretch.Uniform, MaxHeight = 420 };
            _ = LoadImageAsync(img, resp.RawBytes);
            return new ScrollViewer { Content = img, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }
        if (ApiClientEngine.IsHtml(resp.ContentType))
        {
            var wv = new WebView2 { MinHeight = 220 };
            wv.Loaded += async (_, _) =>
            {
                try
                {
                    await wv.EnsureCoreWebView2Async();
                    var s = wv.CoreWebView2.Settings;
                    s.IsScriptEnabled = false;
                    s.AreDefaultScriptDialogsEnabled = false;
                    s.AreDevToolsEnabled = false;
                    s.AreDefaultContextMenusEnabled = false;
                    s.IsPasswordAutosaveEnabled = false;
                    s.IsGeneralAutofillEnabled = false;
                    wv.CoreWebView2.NewWindowRequested += (_, a) => a.Handled = true;
                    wv.CoreWebView2.NavigationStarting += (_, a) =>
                    {
                        if (a.Uri != null && !a.Uri.StartsWith("data:", StringComparison.OrdinalIgnoreCase) && a.Uri != "about:blank")
                            a.Cancel = true;
                    };
                    wv.NavigateToString(resp.Body);
                }
                catch { }
            };
            return wv;
        }
        return Ui.Secondary($"Preview visual tersedia untuk respons gambar (image/*) dan HTML (text/html).\nContent-Type saat ini: {(string.IsNullOrEmpty(resp.ContentType) ? "(kosong)" : resp.ContentType)}\nGunakan tombol Simpan untuk mengunduh file biner (PDF, ZIP, dll.).", 12.5, true)
            .With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; });
    }

    private static async Task LoadImageAsync(Image img, byte[] bytes)
    {
        try
        {
            var bmp = new BitmapImage();
            using var ras = new InMemoryRandomAccessStream();
            await ras.WriteAsync(bytes.AsBuffer());
            ras.Seek(0);
            await bmp.SetSourceAsync(ras);
            img.Source = bmp;
        }
        catch { }
    }

    // ---------------------------------------------------------------- Actions (Send, Runner, Import/Export, Team Share)

    /// <summary>Request HTTP dikirim; request WebSocket dibuka koneksinya (atau, bila sudah tersambung, pesan di kotak tulis dikirim).</summary>
    private async Task SendOrConnect(ApiRequestItem req)
    {
        if (!IsWs(req)) { await Send(req); return; }
        var s = WsSessionFor(req);
        if (s.State == ApiWsState.Open)
        {
            var text = ApiClientEngine.ResolveVars(req.BodyText, ActiveEnv);
            if (text.Length > 0) await s.SendAsync(text);
            return;
        }
        if (s.State == ApiWsState.Connecting) return;
        _dirty.Remove(req.Id);
        await s.ConnectAsync(req, ActiveEnv);
        Persist(); // token OAuth yang diperbarui ikut tersimpan
    }

    private ApiWsSession WsSessionFor(ApiRequestItem req)
    {
        if (_ws.TryGetValue(req.Id, out var s)) return s;
        s = new ApiWsSession(req.Id);
        s.Changed += stateChanged => DispatcherQueue.TryEnqueue(() =>
        {
            if (_active?.Id != s.RequestId) return;
            try
            {
                if (stateChanged || _wsListFor != s.RequestId) RenderWorkspace();
                else AppendWsMessages(s);
            }
            catch (Exception e) { ReportError(e); }
        });
        _ws[req.Id] = s;
        return s;
    }

    private UIElement WsMessageRow(ApiWsMessage m)
    {
        var (badge, color) = m.Kind switch { "out" => ("↑ KIRIM", Theme.Accent), "in" => ("↓ TERIMA", Theme.Green), _ => ("• INFO", Theme.Orange) };
        var text = m.Text.Length > 20_000 ? m.Text[..20_000] + "  … [tampilan dipotong]" : m.Text;
        if (m.Kind != "sys" && !m.Binary && (text.TrimStart().StartsWith('{') || text.TrimStart().StartsWith('[')))
        {
            var pretty = ApiClientEngine.PrettyJson(text);
            if (pretty.Length < 6_000) text = pretty;
        }
        var head = Ui.Row(8, Ui.Badge(badge, color), Ui.Secondary($"{m.At:HH.mm.ss.fff}" + (m.Kind == "sys" ? "" : $" · {Ui.Bytes((ulong)m.SizeBytes)}"), 11));
        var body = Ui.Text(text, 12.5, fg: m.Kind == "sys" ? Theme.Text2 : Theme.Text, mono: m.Kind != "sys", wrap: true).With(t => t.IsTextSelectionEnabled = true);
        return new Border
        {
            Child = Ui.Col(3, head, body), Padding = new Thickness(10, 7, 10, 8), Margin = new Thickness(0, 0, 0, 6), CornerRadius = new CornerRadius(8),
            Background = m.Kind == "out" ? Theme.Brush(Theme.Accent, 0.07) : m.Kind == "in" ? Theme.Ink(0.035) : new SolidColorBrush(Microsoft.UI.Colors.Transparent),
        };
    }

    private void AppendWsMessages(ApiWsSession s)
    {
        if (_wsList == null) return;
        var log = s.Snapshot();
        var fresh = s.TotalMessages - _wsRendered;
        if (fresh <= 0) return;
        if (fresh > log.Count || _wsList.Children.Count + fresh > ApiWsSession.MaxLog) { RenderWorkspace(); return; }
        foreach (var m in log.Skip(log.Count - fresh)) _wsList.Children.Add(WsMessageRow(m));
        _wsRendered = s.TotalMessages;
        _wsScroll?.UpdateLayout();
        _wsScroll?.ChangeView(null, _wsScroll.ScrollableHeight, null, true);
    }

    /// <summary>Panel bawah untuk request WebSocket: status koneksi, log pesan (1.000 terbaru), kotak tulis pesan.</summary>
    private FrameworkElement WsPanel(ApiRequestItem req)
    {
        var s = WsSessionFor(req);
        var log = s.Snapshot();
        var (stText, stColor) = s.State switch
        {
            ApiWsState.Open => ("Tersambung", Theme.Green),
            ApiWsState.Connecting => ("Menyambung…", Theme.Orange),
            _ => ("Terputus", "#64748B"),
        };
        var status = Ui.Badge(stText, stColor);
        var info = Ui.Secondary(s.State == ApiWsState.Open ? s.Url + (s.SubProtocol != null ? $" · {s.SubProtocol}" : "") : "Tekan Hubungkan atau Enter di bar URL. Header, auth, cookie, proxy & opsi SSL request dipakai saat handshake.", 11.5);
        var clear = Ui.IconBtn(G.Delete, "Bersihkan log", () => s.ClearLog());
        var copyAll = Ui.IconBtn(G.Copy, "Salin semua log", () =>
        {
            Ui.CopyText(string.Join("\n", s.Snapshot().Select(m => $"{m.At:HH:mm:ss.fff} [{m.Kind}] {m.Text}")));
            M.Flash("Log WebSocket disalin");
        });
        var head = Ui.Columns("Auto,*,Auto,Auto", 10, status, info, copyAll, clear);
        head.Padding = new Thickness(14, 10, 8, 8);

        var list = Ui.Col(0);
        foreach (var m in log) list.Children.Add(WsMessageRow(m));
        if (log.Count == 0) list.Children.Add(Ui.Secondary("Belum ada pesan.", 12).With(x => x.Margin = new Thickness(4, 6, 0, 0)));
        var scroll = new ScrollViewer { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Padding = new Thickness(14, 4, 14, 6) };
        scroll.Loaded += (_, _) => scroll.ChangeView(null, scroll.ScrollableHeight, null, true);
        _wsList = log.Count == 0 ? null : list;
        _wsScroll = scroll;
        _wsListFor = log.Count == 0 ? null : req.Id;
        _wsRendered = s.TotalMessages;

        var compose = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, FontSize = 12.5, MinHeight = 60, MaxHeight = 160,
            PlaceholderText = "Pesan teks / JSON  ·  {{variabel}} didukung  ·  Ctrl+Enter = kirim", Text = req.BodyText.Replace("\r\n", "\r").Replace("\n", "\r"),
            IsSpellCheckEnabled = false, IsReadOnly = _activeIsReadOnlyTeam,
        };
        compose.TextChanged += (_, _) => { req.BodyText = compose.Text.Replace("\r\n", "\n").Replace('\r', '\n'); Persist(); };
        async Task SendMsg()
        {
            var text = ApiClientEngine.ResolveVars(req.BodyText, ActiveEnv);
            if (text.Length == 0) return;
            await s.SendAsync(text);
        }
        // Ctrl+Enter ditangani akselerator halaman (SendOrConnect): kirim pesan bila sudah tersambung
        var sendBtn = Ui.Primary("Kirim", G.Play, () => _ = SendMsg());
        sendBtn.IsEnabled = s.State == ApiWsState.Open;
        var bottom = Ui.Columns("*,Auto", 8, compose, sendBtn.With(b => b.VerticalAlignment = VerticalAlignment.Bottom));
        bottom.Padding = new Thickness(14, 6, 14, 12);

        return new Border
        {
            Child = Ui.Rows("Auto,Auto,*,Auto,Auto", 0, head, Ui.Divider(), scroll, Ui.Divider(), bottom),
            CornerRadius = new CornerRadius(10), Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
        };
    }

    private async Task Send(ApiRequestItem req)
    {
        _sendCts?.Cancel();
        var cts = new CancellationTokenSource();
        _sendCts = cts;
        _sending = true;
        try { RenderWorkspace(); } catch (Exception e) { ReportError(e); }
        try
        {
            // Kirim di thread latar: UI (termasuk tombol Batal) tetap responsif walau jaringan/proxy tertahan
            var resp = await ApiClientEngine.SendDetachedAsync(req, ActiveEnv, cts.Token);
            if (!ReferenceEquals(cts, _sendCts)) return; // sudah digantikan pengiriman yang lebih baru
            _responses[req.Id] = resp;
            _dirty.Remove(req.Id);
            _findFrom = 0;
            _store.History.Insert(0, new ApiHistoryEntry
            {
                TimestampMs = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),
                Method = req.Method,
                Url = ApiClientEngine.BuildUrl(req, ActiveEnv),
                StatusCode = resp.StatusCode,
                ElapsedMs = resp.ElapsedMs,
                Snapshot = ApiClientEngine.CreateHistorySnapshot(req),
            });
            ApiClientEngine.Save(M, _store);
            if (resp.ExtractedVars.Count > 0)
                M.Flash($"Variabel diperbarui otomatis: {string.Join(", ", resp.ExtractedVars.Select(x => "{{" + x.VarName + "}}"))}");
        }
        catch (Exception e)
        {
            // Send dipanggil fire-and-forget: tanpa ini galat tertelan diam-diam
            ReportError(e);
        }
        finally
        {
            if (ReferenceEquals(cts, _sendCts))
            {
                _sending = false;
                // Area respons digambar lebih dulu: kegagalan menggambar sidebar tidak boleh membuat spinner tertinggal
                try { RenderWorkspace(); } catch (Exception e) { ReportError(e); }
                try { RenderSidebar(); } catch (Exception e) { ReportError(e); }
            }
        }
    }

    private void ReportError(Exception e)
    {
        // Rahasia (token di URL, header Authorization, user:pass@) disamarkan sebelum masuk error.log
        try { File.AppendAllText(Path.Combine(Config.LocalDir, "error.log"), $"{DateTime.Now:O} [API Client] {LogRedact.Apply(e.ToString())}\n\n"); } catch { }
        M.Flash("API Client: " + LogRedact.Apply(e.Message));
    }

    private async Task RunCollectionDialog(string colName, List<ApiRequestItem> reqs)
    {
        // Pengaturan run: berkas data (CSV/JSON) → satu iterasi per baris, jumlah iterasi, jeda, berhenti saat gagal
        List<Dictionary<string, string>> data = [];
        string? dataName = null;
        var iterBox = Ui.Number(1, 1, ApiRunData.MaxIterations, 110);
        var delayBox = Ui.Number(0, 0, 60000, 110);
        var stopCb = new CheckBox { Content = "Berhenti di kegagalan pertama", IsChecked = false };
        var dataInfo = Ui.Secondary("Tanpa berkas data. Kolom berkas CSV/JSON dipakai sebagai {{variabel}} dan pm.iterationData per iterasi.", 11.5);
        dataInfo.TextWrapping = TextWrapping.Wrap;
        Button? clearData = null;
        var pickData = Ui.Secondary("Berkas data…", G.Folder, async () =>
        {
            if (await PickLocalFile(".csv", ".json", ".txt") is not { } f) return;
            try
            {
                data = ApiRunData.Parse(await File.ReadAllTextAsync(f), f);
                dataName = Path.GetFileName(f);
                iterBox.Value = Math.Max(1, data.Count);
                var cols = data.SelectMany(r => r.Keys).Distinct().Take(8).ToList();
                dataInfo.Text = $"{dataName}: {data.Count:N0} baris · kolom: {string.Join(", ", cols)}" + (data.Count > 0 ? $"\nBaris 1: {ApiRunData.Describe(data[0], 90)}" : "");
                if (clearData != null) clearData.Visibility = Visibility.Visible;
            }
            catch (Exception e) { dataInfo.Text = "✗ " + e.Message; }
        });
        clearData = Ui.IconBtn(G.Delete, "Lepas berkas data", () =>
        {
            data = []; dataName = null; iterBox.Value = 1;
            dataInfo.Text = "Tanpa berkas data.";
            clearData!.Visibility = Visibility.Collapsed;
        }, Theme.Brush("#E5484D"), size: 11);
        clearData.Visibility = Visibility.Collapsed;

        var settings = Ui.Col(8,
            Ui.Row(10, Ui.Text("Iterasi:", 12.5), iterBox, Ui.Text("Jeda antar request (ms):", 12.5), delayBox),
            Ui.Row(8, pickData, clearData, stopCb),
            dataInfo);

        var list = Ui.Col(4);
        var statusTxt = Ui.Secondary($"{reqs.Count} request · environment: {ActiveEnv?.Name ?? "(tanpa environment)"}", 12.5);
        var progress = new ProgressBar { Minimum = 0, Maximum = 1, Value = 0, Visibility = Visibility.Collapsed };
        var entries = new List<ApiRunEntry>();
        var started = DateTimeOffset.Now;
        long totalMs = 0;
        int iterations = 1;
        CancellationTokenSource? cts = null;
        Button? exportBtn = null;

        var startBtn = Ui.Primary("Mulai", G.Play, () => { });
        exportBtn = Ui.Secondary("Ekspor hasil (JSON)", G.Save, async () =>
        {
            var picker = new FileSavePicker { SuggestedFileName = ApiFolders.Leaf(colName).Replace(' ', '_') + "-run" };
            picker.FileTypeChoices.Add("Laporan Runner", [".json"]);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
            var file = await picker.PickSaveFileAsync();
            if (file == null) return;
            await File.WriteAllTextAsync(file.Path, ApiRunData.ReportJson(colName, started, totalMs, iterations, entries));
            statusTxt.Text += $" · disimpan ke {file.Name}";
        });
        exportBtn.Visibility = Visibility.Collapsed;

        void AddRow(ApiRunEntry e, ApiRequestItem r)
        {
            var color = e.Skipped ? "#8B8B8B" : e.Passed ? Theme.Green : "#EF4444";
            var st = e.Skipped ? "SKIP" : e.Error != null ? "ERR" : $"{e.Status}";
            var detail = e.Skipped ? "WebSocket dilewati"
                : e.Tests.Count > 0 ? $"Tes {e.Tests.Count(t => t.Passed)}/{e.Tests.Count} · {e.ElapsedMs} ms" : $"{e.ElapsedMs} ms";
            var row = Ui.Columns("Auto,Auto,*,Auto", 8,
                Ui.Badge(st, color),
                Ui.Text(MethodLabel(r), 11, FontWeights.Bold, Theme.Brush(IsWs(r) ? "#0EA5E9" : MethodColor(r.Method)), mono: true),
                Ui.Text(r.Name, 12.5),
                Ui.Secondary(detail, 11.5));
            list.Children.Add(row);
            // Tes/galat yang gagal ditampilkan langsung di bawah barisnya
            if (e.Error != null && !e.Skipped)
                list.Children.Add(Ui.Secondary("    " + e.Error, 11).With(t => { t.Foreground = Theme.Brush("#EF4444"); t.TextWrapping = TextWrapping.Wrap; }));
            foreach (var t in e.Tests.Where(t => !t.Passed).Take(5))
                list.Children.Add(Ui.Secondary($"    ✗ {t.Label}: {t.Detail}", 11).With(x => { x.Foreground = Theme.Brush("#EF4444"); x.TextWrapping = TextWrapping.Wrap; }));
        }

        async Task RunAsync()
        {
            if (cts != null) { cts.Cancel(); return; } // tombol berfungsi sebagai Hentikan saat berjalan
            var myCts = new CancellationTokenSource();
            cts = myCts;
            entries.Clear();
            list.Children.Clear();
            iterations = ApiRunData.IterationCount(double.IsNaN(iterBox.Value) ? 0 : (int)iterBox.Value, data.Count);
            var delay = double.IsNaN(delayBox.Value) ? 0 : (int)Math.Clamp(delayBox.Value, 0, 60000);
            var stopOnFail = stopCb.IsChecked == true;
            var env = ActiveEnv;
            var runData = data;
            settings.Opacity = 0.5; settings.IsHitTestVisible = false;
            startBtn.Content = Ui.Row(6, Ui.Icon(G.Stop, 11, Theme.Brush("#FFFFFF")), Ui.Text("Hentikan", 13, FontWeights.SemiBold, Theme.Brush("#FFFFFF")));
            exportBtn.Visibility = Visibility.Collapsed;
            progress.Visibility = Visibility.Visible;
            progress.Maximum = Math.Max(1, iterations * reqs.Count);
            progress.Value = 0;
            started = DateTimeOffset.Now;
            var sw = System.Diagnostics.Stopwatch.StartNew();
            int ok = 0, fail = 0, done = 0;
            bool stopped = false;

            await Task.Run(async () =>
            {
                for (int it = 0; it < iterations && !stopped; it++)
                {
                    var row = ApiRunData.RowFor(runData, it);
                    var ctx = new ApiRunContext(it, iterations, row);
                    if (iterations > 1 || runData.Count > 0)
                    {
                        var head = $"Iterasi {it + 1}/{iterations}" + (row.Count > 0 ? $" · {ApiRunData.Describe(row)}" : "");
                        DispatcherQueue.TryEnqueue(() => list.Children.Add(Ui.Caps(head).With(c => c.Margin = new Thickness(0, list.Children.Count == 0 ? 0 : 8, 0, 2))));
                    }
                    foreach (var r in reqs)
                    {
                        if (myCts.IsCancellationRequested) { stopped = true; break; }
                        ApiRunEntry entry;
                        if (IsWs(r))
                            entry = new ApiRunEntry(it, r.Name, "WS", r.Url, 0, 0, true, null, [], Skipped: true);
                        else
                        {
                            var resp = await ApiClientEngine.SendDetachedAsync(r, env, myCts.Token, ctx);
                            if (myCts.IsCancellationRequested) { stopped = true; break; }
                            _responses[r.Id] = resp;
                            var passed = resp.Error == null && (resp.TestResults.Count == 0 ? resp.StatusCode is >= 200 and < 400 : resp.TestResults.All(t => t.Passed));
                            entry = new ApiRunEntry(it, r.Name, r.Method, r.Url, resp.StatusCode, resp.ElapsedMs, passed, resp.Error, resp.TestResults);
                            if (passed) ok++; else fail++;
                        }
                        done++;
                        lock (entries) entries.Add(entry);
                        var d = done; int o = ok, f = fail;
                        DispatcherQueue.TryEnqueue(() =>
                        {
                            AddRow(entry, r);
                            progress.Value = d;
                            statusTxt.Text = $"Berjalan {d}/{iterations * reqs.Count} · Lulus: {o} · Gagal: {f}";
                        });
                        if (stopOnFail && !entry.Passed && !entry.Skipped) { stopped = true; break; }
                        if (delay > 0)
                        {
                            try { await Task.Delay(delay, myCts.Token); } catch (OperationCanceledException) { stopped = true; break; }
                        }
                    }
                }
            });

            totalMs = sw.ElapsedMilliseconds;
            cts = null;
            settings.Opacity = 1; settings.IsHitTestVisible = true;
            startBtn.Content = Ui.Row(6, Ui.Icon(G.Play, 11, Theme.Brush("#FFFFFF")), Ui.Text("Jalankan lagi", 13, FontWeights.SemiBold, Theme.Brush("#FFFFFF")));
            progress.Visibility = Visibility.Collapsed;
            exportBtn.Visibility = entries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            var avg = entries.Any(e => !e.Skipped) ? (long)entries.Where(e => !e.Skipped).Average(e => e.ElapsedMs) : 0;
            statusTxt.Text = (stopped ? "Dihentikan" : "Selesai") + $" · {done} request dalam {totalMs / 1000.0:0.0} dtk · Lulus: {ok} · Gagal: {fail} · rata-rata {avg} ms";
            ApiClientEngine.Save(M, _store);
        }
        startBtn.Click += (_, _) => _ = RunAsync();

        var content = Ui.Col(10, settings, Ui.Divider(), Ui.Columns("*,Auto,Auto", 8, statusTxt, exportBtn, startBtn), progress,
            new ScrollViewer { Content = list, MaxHeight = 380 });
        content.Width = 620;
        var dlg = Ui.Dialog($"Collection Runner — {ApiFolders.Leaf(colName)}", content, null, "Tutup");
        dlg.Closed += (_, _) => cts?.Cancel();
        await dlg.ShowAsync();
        RenderWorkspace();
    }

    private async Task SaveResponseFile(ApiResponseResult resp)
    {
        var picker = new FileSavePicker { SuggestedFileName = "response" };
        var ext = resp.ContentType.Contains("json") ? ".json"
            : resp.ContentType.Contains("pdf") ? ".pdf"
            : resp.ContentType.Contains("png") ? ".png"
            : resp.ContentType.Contains("jpeg") ? ".jpg"
            : resp.ContentType.Contains("html") ? ".html" : ".bin";
        picker.FileTypeChoices.Add("File Respons", [ext]);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        await File.WriteAllBytesAsync(file.Path, resp.RawBytes);
        M.Flash($"Respons disimpan ke {file.Name}");
    }

    private async Task ImportCurlDialog()
    {
        var box = new TextBox { PlaceholderText = "Tempel perintah curl di sini…", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 160, Width = 500 };
        var d = Ui.Dialog("Impor dari cURL", box, "Impor");
        if (await d.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        var item = ApiClientEngine.FromCurl(box.Text);
        _store.Requests.Insert(0, item);
        OpenInTab(item, readOnlyTeam: false);
        ApiClientEngine.Save(M, _store);
        Render();
        M.Flash("Request berhasil diimpor dari cURL");
    }

    private async Task ImportCollectionFile()
    {
        var picker = new FileOpenPicker();
        foreach (var ext in new[] { ".json", ".yaml", ".yml", ".har" }) picker.FileTypeFilter.Add(ext);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        try
        {
            var raw = await File.ReadAllTextAsync(file.Path);
            var (reqs, kind) = ApiClientEngine.ImportCollectionJson(raw);
            if (reqs.Count == 0) { M.Flash("Tidak ada request ditemukan di berkas tersebut"); return; }
            _store.Requests.InsertRange(0, reqs);
            OpenInTab(reqs[0], readOnlyTeam: false);
            ApiClientEngine.Save(M, _store);
            Render();
            M.Flash($"Berhasil mengimpor {reqs.Count} request ({kind})");
        }
        catch (Exception e)
        {
            M.Flash("Gagal impor: " + e.Message);
        }
    }

    private async Task ExportCollectionFile(string colName, List<ApiRequestItem> reqs)
    {
        var picker = new FileSavePicker { SuggestedFileName = ApiFolders.Leaf(colName).Replace(' ', '_') + ".postman_collection" };
        picker.FileTypeChoices.Add("Postman Collection v2.1", [".json"]);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        var json = ApiClientEngine.ExportPostmanV21(colName, reqs);
        await File.WriteAllTextAsync(file.Path, json);
        M.Flash($"\"{ApiFolders.Leaf(colName)}\" diekspor (Postman v2.1, subfolder ikut)");
    }

    private async Task ShareCollectionToTeamDialog(string colName, List<ApiRequestItem> reqs, List<TeamSummary> masterTeams)
    {
        var bundles = M.TeamApiBundles();
        var preChecked = new HashSet<string>(
            masterTeams.Where(t => ApiClientEngine.ParseTeamApiCollections(bundles.FirstOrDefault(b => b.TeamId == t.Id)?.Json)
                .Any(e => e.Name.Equals(colName, StringComparison.OrdinalIgnoreCase))).Select(t => t.Id));
        if (preChecked.Count == 0 && masterTeams.Count > 0) preChecked.Add(masterTeams[0].Id);

        var checks = new List<(TeamSummary Team, CheckBox Cb)>();
        var listPanel = Ui.Col(4);
        foreach (var t in masterTeams)
        {
            var cb = new CheckBox { Content = t.Name, IsChecked = preChecked.Contains(t.Id), MinWidth = 0 };
            checks.Add((t, cb));
            listPanel.Children.Add(cb);
        }
        var selectHeader = Ui.Columns("*,Auto", 8,
            Ui.Text("Pilih team tujuan", 12, FontWeights.SemiBold),
            masterTeams.Count > 1
                ? Ui.Plain(Ui.Text("Pilih semua", 11, FontWeights.SemiBold, Theme.AccentBrush), () =>
                {
                    bool all = checks.All(x => x.Cb.IsChecked == true);
                    foreach (var x in checks) x.Cb.IsChecked = !all;
                }, new Thickness(4, 1, 4, 1))
                : new Border());
        var teamBox = Ui.Card(Ui.Col(6, selectHeader,
            masterTeams.Count > 5 ? new ScrollViewer { Content = listPanel, MaxHeight = 160 } : listPanel), 12, 10);

        var stripCb = new CheckBox { Content = "Hapus rahasia (Bearer token, password Basic Auth, header Authorization/API-Key)", IsChecked = true };
        var content = Ui.Col(10,
            Ui.Secondary($"Bagikan koleksi \"{colName}\" ({reqs.Count} request) ke satu atau beberapa team secara terenkripsi:", 12.5, true),
            teamBox, stripCb);
        content.Width = 460;
        var d = Ui.Dialog("Bagikan Koleksi API ke Team", content, "Bagikan");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        var selectedTeams = checks.Where(x => x.Cb.IsChecked == true).Select(x => x.Team).ToList();
        if (selectedTeams.Count == 0) { M.Flash("Pilih minimal satu team"); return; }
        var strip = stripCb.IsChecked == true;
        var exported = ApiClientEngine.ExportPostmanV21(colName, reqs, stripSecrets: strip);
        foreach (var team in selectedTeams)
        {
            var existingRaw = M.TeamApiBundles().FirstOrDefault(b => b.TeamId == team.Id)?.Json;
            var entries = ApiClientEngine.ParseTeamApiCollections(existingRaw);
            entries.RemoveAll(e => e.Name.Equals(colName, StringComparison.OrdinalIgnoreCase));
            entries.Add(new ApiClientEngine.SharedApiCollectionEntry(colName, strip, exported));
            M.TeamSetApiShared(team.Id, ApiClientEngine.BuildTeamApiCollectionsJson(entries));
        }
        M.Flash(selectedTeams.Count == 1
            ? $"Koleksi \"{colName}\" dibagikan ke team {selectedTeams[0].Name}"
            : $"Koleksi \"{colName}\" dibagikan ke {selectedTeams.Count} team");
        RenderSidebar();
    }

    private async Task EnvDialog(ApiEnvironment? target = null)
    {
        var env = target ?? ActiveEnv ?? new ApiEnvironment { Name = "Default" };
        if (!_store.Environments.Contains(env)) _store.Environments.Add(env);
        var nameBox = Ui.Field("Nama environment", env.Name);
        var varsHost = new Border();

        void RefreshVars()
        {
            var col = Ui.Col(6);
            foreach (var item in env.Variables)
            {
                var kv = item;
                var en = new CheckBox { IsChecked = kv.Enabled, MinWidth = 0 };
                en.Checked += (_, _) => kv.Enabled = true;
                en.Unchecked += (_, _) => kv.Enabled = false;
                var k = Ui.Field("Nama variabel", kv.Key, mono: true);
                k.TextChanged += (_, _) => kv.Key = k.Text;

                UIElement valBox;
                if (kv.IsSecret)
                {
                    var pb = new PasswordBox { PlaceholderText = "Nilai rahasia", Password = kv.Value, PasswordRevealMode = PasswordRevealMode.Peek };
                    pb.PasswordChanged += (_, _) => kv.Value = pb.Password;
                    valBox = RevealGuard.Wrap(pb, "nilai variabel rahasia");
                }
                else
                {
                    var tb = Ui.Field("Nilai variabel", kv.Value, mono: true);
                    tb.TextChanged += (_, _) => kv.Value = tb.Text;
                    valBox = tb;
                }

                var secCb = new CheckBox { Content = "Rahasia", IsChecked = kv.IsSecret, MinWidth = 0 };
                secCb.Checked += (_, _) => { kv.IsSecret = true; RefreshVars(); };
                secCb.Unchecked += (_, _) => { kv.IsSecret = false; RefreshVars(); };

                var rm = Ui.IconBtn(G.Delete, "Hapus", () => { env.Variables.Remove(kv); RefreshVars(); }, Theme.Brush("#E5484D"), size: 11);
                col.Children.Add(Ui.Columns("Auto,160,*,Auto,Auto", 6, en, k, valBox, secCb, rm));
            }
            col.Children.Add(Ui.Columns("Auto,*", 10,
                Ui.Secondary("Tambah variabel", G.Add, () => { env.Variables.Add(new ApiKv()); RefreshVars(); }),
                Ui.Secondary("Variabel bawaan dinamis: {{$guid}}, {{$timestamp}}, {{$isoTimestamp}}, {{$randomInt}}", 11)));
            varsHost.Child = col;
        }
        RefreshVars();

        var addEnv = Ui.Secondary("Baru", G.Add, () =>
        {
            var ne = new ApiEnvironment { Name = $"Env {_store.Environments.Count + 1}" };
            _store.Environments.Add(ne);
            _store.ActiveEnvId = ne.Id;
            env = ne;
            nameBox.Text = ne.Name;
            RefreshVars();
        });
        var impEnv = Ui.Secondary("Impor .json…", G.Upload, async () =>
        {
            var picker = new FileOpenPicker();
            picker.FileTypeFilter.Add(".json");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
            var f = await picker.PickSingleFileAsync();
            if (f == null) return;
            try
            {
                var imported = ApiClientEngine.ImportPostmanEnv(await File.ReadAllTextAsync(f.Path));
                _store.Environments.Add(imported);
                _store.ActiveEnvId = imported.Id;
                env = imported;
                nameBox.Text = env.Name;
                RefreshVars();
                M.Flash($"Environment \"{imported.Name}\" diimpor");
            }
            catch (Exception ex) { M.Flash("Gagal impor environment: " + ex.Message); }
        });
        var expEnv = Ui.Secondary("Ekspor .json…", G.Download, async () =>
        {
            var picker = new FileSavePicker { SuggestedFileName = $"{env.Name}.postman_environment" };
            picker.FileTypeChoices.Add("Postman Environment", [".json"]);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
            var f = await picker.PickSaveFileAsync();
            if (f == null) return;
            await File.WriteAllTextAsync(f.Path, ApiClientEngine.ExportPostmanEnv(env));
            M.Flash($"Environment \"{env.Name}\" diekspor");
        });

        var content = Ui.Col(10, Ui.Columns("*,Auto,Auto,Auto", 6, nameBox, impEnv, expEnv, addEnv), new ScrollViewer { Content = varsHost, MaxHeight = 320 });
        content.Width = 620;
        var d = Ui.Dialog("Environment & Variabel", content, "Simpan");
        if (await d.ShowAsync() == ContentDialogResult.Primary)
        {
            env.Name = string.IsNullOrWhiteSpace(nameBox.Text) ? "Default" : nameBox.Text.Trim();
            _store.ActiveEnvId = env.Id;
            ApiClientEngine.Save(M, _store);
            Render();
            M.Flash("Environment disimpan terenkripsi di vault");
        }
    }
}
