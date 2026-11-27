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
    private int _reqTab;  // 0=Params, 1=Auth, 2=Headers, 3=Body, 4=Tests & Ekstrak, 5=Opsi
    private int _respTab; // 0=Pretty, 1=Raw, 2=Preview, 3=Headers, 4=Cookies, 5=Tests

    private readonly Grid _leftHost = new();
    private readonly Grid _rightHost = new();

    private static readonly string[] Methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

    public ApiClientPage() : base("data")
    {
        _store = ApiClientEngine.Load(M);
        if (_store.Requests.FirstOrDefault() is { } first)
            OpenInTab(first, readOnlyTeam: false);
        var split = Ui.Columns("280,*", 0, _leftHost, _rightHost);
        Children.Add(split);
        Render();
    }

    private ApiEnvironment? ActiveEnv => _store.Environments.FirstOrDefault(e => e.Id == _store.ActiveEnvId) ?? _store.Environments.FirstOrDefault();

    private void Persist()
    {
        if (!_activeIsReadOnlyTeam) ApiClientEngine.Save(M, _store);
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
        if (_active?.Id == req.Id)
        {
            _active = _openTabs.Count > 0 ? _openTabs[Math.Max(0, idx - 1)] : null;
            _activeIsReadOnlyTeam = _active != null && !_store.Requests.Any(x => x.Id == _active.Id);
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
        _ => "#64748B",
    };

    protected override void Render()
    {
        RenderSidebar();
        RenderWorkspace();
    }

    // ---------------------------------------------------------------- Sidebar (Koleksi + Team + Riwayat)

    private void RenderSidebar()
    {
        var newBtn = Ui.Primary("Baru", G.Add, CreateNewRequest);

        // Menu Impor (cURL / Postman v2.1 / OpenAPI 3.0)
        var importMenu = new MenuFlyout();
        var mCurl = new MenuFlyoutItem { Text = "Impor dari cURL…" };
        mCurl.Click += (_, _) => _ = ImportCurlDialog();
        var mJson = new MenuFlyoutItem { Text = "Impor Postman v2.1 / OpenAPI 3.0 (.json)…" };
        mJson.Click += (_, _) => _ = ImportCollectionFile();
        importMenu.Items.Add(mCurl);
        importMenu.Items.Add(mJson);
        var importBtn = Ui.IconBtn(G.Download, "Impor cURL / Postman / OpenAPI…", () => { });
        importBtn.Flyout = importMenu;

        var envBtn = Ui.IconBtn(G.Globe, "Kelola Environment & Variabel {{var}}…", () => _ = EnvDialog());
        var head = Ui.Columns("*,Auto,Auto,Auto", 4, Ui.Text("API Client", 15, FontWeights.Bold), importBtn, envBtn, newBtn);

        // Pemilih Environment aktif
        var envPick = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, PlaceholderText = "Tanpa environment" };
        envPick.Items.Add("(Tanpa environment)");
        foreach (var e in _store.Environments) envPick.Items.Add(e.Name);
        var eIdx = _store.ActiveEnvId == null ? 0 : _store.Environments.FindIndex(e => e.Id == _store.ActiveEnvId) + 1;
        envPick.SelectedIndex = Math.Max(0, eIdx);
        envPick.SelectionChanged += (_, _) =>
        {
            _store.ActiveEnvId = envPick.SelectedIndex <= 0 ? null : _store.Environments[envPick.SelectedIndex - 1].Id;
            ApiClientEngine.Save(M, _store);
        };

        // Tab Koleksi | Riwayat + Kotak Pencarian
        var sideSeg = Ui.Segmented(["Koleksi", $"Riwayat ({_store.History.Count})"], _sideTab, i => { _sideTab = i; RenderSidebar(); });
        var searchBox = Ui.Field("Cari request atau URL…", _search);
        searchBox.TextChanged += (_, _) => { _search = searchBox.Text; RenderSidebarListOnly(); };

        _sideListHost.Children.Clear();
        RenderSidebarListOnly();

        var panel = Ui.Rows("Auto,Auto,Auto,Auto,*", 8, head, envPick, sideSeg, searchBox,
            new ScrollViewer { Content = _sideListHost, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
        panel.Padding = new Thickness(12);
        _leftHost.Children.Clear();
        _leftHost.Children.Add(new Border { Child = panel, Background = Theme.Panel, BorderBrush = Theme.Ink(0.07), BorderThickness = new Thickness(0, 0, 1, 0) });
    }

    private readonly Grid _sideListHost = new();

    private void RenderSidebarListOnly()
    {
        var list = Ui.Col(4);
        var q = _search.Trim();

        if (_sideTab == 1)
        {
            if (_store.History.Count > 0)
            {
                var clr = Ui.Secondary("Bersihkan Riwayat", G.Delete, () =>
                {
                    _store.History.Clear();
                    ApiClientEngine.Save(M, _store);
                    RenderSidebar();
                });
                clr.HorizontalAlignment = HorizontalAlignment.Stretch;
                list.Children.Add(clr);
            }
            var items = _store.History.Where(h => q.Length == 0 || h.Url.Contains(q, StringComparison.OrdinalIgnoreCase) || h.Method.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();
            if (items.Count == 0)
                list.Children.Add(Ui.Secondary("Belum ada riwayat request.", 12).With(x => x.Margin = new Thickness(6, 12, 0, 0)));
            foreach (var h in items)
            {
                var entry = h;
                var mBadge = Ui.Text(entry.Method.Length > 4 ? entry.Method[..3] : entry.Method, 10, FontWeights.Bold, Theme.Brush(MethodColor(entry.Method)), mono: true).With(x => x.Width = 34);
                var stColor = entry.StatusCode is >= 200 and < 300 ? Theme.Green : entry.StatusCode == 0 ? Theme.Orange : "#EF4444";
                var stText = Ui.Text(entry.StatusCode > 0 ? $"{entry.StatusCode}" : "ERR", 10, FontWeights.Bold, Theme.Brush(stColor), mono: true);
                var info = Ui.Col(1,
                    Ui.Text(entry.Url, 11.5, fg: Theme.Text, mono: true).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                    Ui.Secondary($"{Ui.Relative(Ui.FromMs(entry.TimestampMs))} · {entry.ElapsedMs} ms", 10.5));
                var row = Ui.Columns("Auto,*,Auto", 6, mBadge, info, stText);
                var btn = Ui.Plain(row, () =>
                {
                    var clone = ApiClientEngine.CloneRequest(entry.Snapshot, $"{entry.Snapshot.Name} (Riwayat)");
                    _store.Requests.Insert(0, clone);
                    OpenInTab(clone, readOnlyTeam: false);
                    ApiClientEngine.Save(M, _store);
                    Render();
                }, new Thickness(8, 6, 8, 6));
                btn.HorizontalAlignment = HorizontalAlignment.Stretch;
                list.Children.Add(btn);
            }
        }
        else
        {
            var masterTeams = M.Teams.Where(t => t.Role == TeamRole.Master).ToList();
            var filtered = _store.Requests.Where(r => q.Length == 0
                || r.Name.Contains(q, StringComparison.OrdinalIgnoreCase)
                || r.Url.Contains(q, StringComparison.OrdinalIgnoreCase)
                || r.Collection.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();

            foreach (var grp in filtered.GroupBy(r => string.IsNullOrWhiteSpace(r.Collection) ? "Umum" : r.Collection))
            {
                var colName = grp.Key;
                var colReqs = grp.ToList();
                var runCol = Ui.IconBtn(G.Play, $"Jalankan semua ({colReqs.Count}) request di koleksi ini", () => _ = RunCollectionDialog(colName, colReqs), size: 11);
                var expCol = Ui.IconBtn(G.Download, "Ekspor koleksi ke Postman v2.1 (.json)…", () => _ = ExportCollectionFile(colName, colReqs), size: 11);
                UIElement? shareCol = masterTeams.Count > 0
                    ? Ui.IconBtn(G.Team, "Bagikan koleksi ini ke Team…", () => _ = ShareCollectionToTeamDialog(colName, colReqs, masterTeams), size: 11)
                    : null;
                var grpRow = Ui.Columns("*,Auto,Auto,Auto", 2,
                    Ui.Caps($"{colName} ({colReqs.Count})").With(x => x.VerticalAlignment = VerticalAlignment.Center),
                    runCol, expCol, shareCol);
                grpRow.Margin = new Thickness(6, 10, 0, 2);
                list.Children.Add(grpRow);

                foreach (var req in colReqs)
                {
                    var r = req;
                    var sel = _active?.Id == r.Id;
                    var mBadge = Ui.Text(r.Method.Length > 4 ? r.Method[..3] : r.Method, 10, FontWeights.Bold, Theme.Brush(MethodColor(r.Method)), mono: true).With(x => x.Width = 34);
                    var dup = Ui.IconBtn(G.Copy, "Duplikat", () =>
                    {
                        var copy = ApiClientEngine.CloneRequest(r, r.Name + " (salinan)");
                        var idx = _store.Requests.IndexOf(r);
                        _store.Requests.Insert(Math.Max(0, idx + 1), copy);
                        OpenInTab(copy, readOnlyTeam: false);
                        ApiClientEngine.Save(M, _store);
                        Render();
                    }, size: 10);
                    var del = Ui.IconBtn(G.Delete, "Hapus", () =>
                    {
                        _store.Requests.Remove(r);
                        CloseTab(r);
                        ApiClientEngine.Save(M, _store);
                        Render();
                    }, Theme.Brush("#E5484D"), size: 10);
                    var row = Ui.Columns("Auto,*,Auto,Auto", 4, mBadge,
                        Ui.Text(r.Name, 12.5, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                        dup, del);
                    var b = Ui.Plain(row, () => { OpenInTab(r, readOnlyTeam: false); Render(); }, new Thickness(8, 5, 4, 5));
                    b.HorizontalAlignment = HorizontalAlignment.Stretch;
                    b.Background = sel ? Theme.Ink(0.09) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                    list.Children.Add(b);
                }
            }

            // Koleksi bersama dari Team (baca-saja, dapat langsung dijalankan atau disalin ke pribadi)
            var teamBundles = M.TeamApiBundles();
            foreach (var tb in teamBundles)
            {
                List<ApiRequestItem>? sharedReqs = null;
                try { sharedReqs = ApiClientEngine.ImportCollectionJson(tb.Json).Requests; } catch { }
                if (sharedReqs == null || sharedReqs.Count == 0) continue;
                var visible = sharedReqs.Where(r => q.Length == 0 || r.Name.Contains(q, StringComparison.OrdinalIgnoreCase) || r.Url.Contains(q, StringComparison.OrdinalIgnoreCase)).ToList();
                if (visible.Count == 0) continue;

                var tHead = Ui.Row(6, Ui.Icon(G.Team, 11, Theme.Brush(Theme.Accent)), Ui.Caps($"TEAM: {tb.TeamName} ({visible.Count})"));
                tHead.Margin = new Thickness(6, 12, 0, 4);
                list.Children.Add(tHead);

                foreach (var sr in visible)
                {
                    var r = sr;
                    var sel = _active?.Id == r.Id;
                    var mBadge = Ui.Text(r.Method.Length > 4 ? r.Method[..3] : r.Method, 10, FontWeights.Bold, Theme.Brush(MethodColor(r.Method)), mono: true).With(x => x.Width = 34);
                    var copyPersonal = Ui.IconBtn(G.Copy, "Salin ke koleksi pribadi", () =>
                    {
                        var clone = ApiClientEngine.CloneRequest(r, r.Name, $"Team · {tb.TeamName}");
                        _store.Requests.Insert(0, clone);
                        OpenInTab(clone, readOnlyTeam: false);
                        ApiClientEngine.Save(M, _store);
                        Render();
                        M.Flash($"\"{r.Name}\" disalin ke koleksi pribadi");
                    }, size: 10);
                    var row = Ui.Columns("Auto,*,Auto", 4, mBadge,
                        Ui.Text(r.Name, 12.5, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                        copyPersonal);
                    var b = Ui.Plain(row, () => { OpenInTab(r, readOnlyTeam: true); Render(); }, new Thickness(8, 5, 4, 5));
                    b.HorizontalAlignment = HorizontalAlignment.Stretch;
                    b.Background = sel ? Theme.Ink(0.09) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                    list.Children.Add(b);
                }
            }
        }

        _sideListHost.Children.Clear();
        _sideListHost.Children.Add(list);
    }

    private void CreateNewRequest()
    {
        var r = new ApiRequestItem { Name = "Request baru", Collection = _active?.Collection ?? "Umum", Method = "GET", Url = "https://" };
        _store.Requests.Insert(0, r);
        OpenInTab(r, readOnlyTeam: false);
        ApiClientEngine.Save(M, _store);
        Render();
    }

    // ---------------------------------------------------------------- Workspace (Multi-Tab + Request + Response)

    private void RenderWorkspace()
    {
        _rightHost.Children.Clear();
        if (_active is not { } req)
        {
            _rightHost.Children.Add(Ui.EmptyState(G.Globe, "Belum ada request terbuka",
                "Pilih request di kiri, buat baru, atau impor cURL / Postman v2.1 / OpenAPI 3.0.",
                Ui.Primary("Request Baru", G.Add, CreateNewRequest)));
            return;
        }

        // 1. Multi-Tab Strip (#3)
        var tabRow = Ui.Row(4);
        foreach (var t in _openTabs)
        {
            var tabReq = t;
            var isAct = tabReq.Id == req.Id;
            var mTag = Ui.Text(tabReq.Method.Length > 4 ? tabReq.Method[..3] : tabReq.Method, 9.5, FontWeights.Bold, Theme.Brush(MethodColor(tabReq.Method)), mono: true);
            var closeT = Ui.IconBtn(G.Close, "Tutup tab", () => CloseTab(tabReq), size: 9);
            var tabInner = Ui.Row(6, mTag, Ui.Text(tabReq.Name, 12, isAct ? FontWeights.SemiBold : FontWeights.Normal, isAct ? Theme.Text : Theme.Text2), closeT);
            var tabBtn = Ui.Plain(tabInner, () =>
            {
                _active = tabReq;
                _activeIsReadOnlyTeam = !_store.Requests.Any(x => x.Id == tabReq.Id);
                Render();
            }, new Thickness(10, 4, 4, 4));
            tabBtn.Background = isAct ? Theme.Ink(0.11) : Theme.Ink(0.03);
            tabRow.Children.Add(tabBtn);
        }
        tabRow.Children.Add(Ui.IconBtn(G.Add, "Tab request baru", CreateNewRequest, size: 11));
        var tabScroll = new ScrollViewer
        {
            Content = tabRow,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        };

        // 2. Baris Meta (Nama, Koleksi, Badge Team, Generator Kode 6 bahasa)
        var nameBox = Ui.Field("Nama request", req.Name, width: 210);
        nameBox.IsReadOnly = _activeIsReadOnlyTeam;
        nameBox.TextChanged += (_, _) => { req.Name = nameBox.Text; Persist(); };

        var colBox = Ui.Field("Koleksi", req.Collection, width: 150);
        colBox.IsReadOnly = _activeIsReadOnlyTeam;
        colBox.TextChanged += (_, _) => { req.Collection = colBox.Text; Persist(); };

        UIElement? teamNote = _activeIsReadOnlyTeam
            ? Ui.Badge("Koleksi Team (baca-saja)", Theme.Accent)
            : null;

        // Menu Salin Kode (#12)
        var codeMenu = new MenuFlyout();
        foreach (var (id, label) in new[] { ("curl", "cURL"), ("python", "Python (requests)"), ("javascript", "JavaScript (fetch)"), ("go", "Go (net/http)"), ("csharp", "C# (HttpClient)"), ("php", "PHP (cURL)") })
        {
            var langId = id;
            var langLbl = label;
            var mi = new MenuFlyoutItem { Text = langLbl };
            mi.Click += (_, _) =>
            {
                var code = ApiClientEngine.GenerateSnippet(langId, req, ActiveEnv);
                Ui.CopyText(code);
                M.Flash($"Snippet {langLbl} disalin ke clipboard");
            };
            codeMenu.Items.Add(mi);
        }
        var copyCodeBtn = Ui.Secondary("Salin Kode ▾", G.Copy, () => { });
        copyCodeBtn.Flyout = codeMenu;

        var metaRow = Ui.Columns("Auto,Auto,Auto,*,Auto", 8, nameBox, colBox, teamNote, new Border(), copyCodeBtn);

        // 3. Baris Method + URL + Kirim
        var methodBox = new ComboBox { Width = 112 };
        foreach (var m in Methods) methodBox.Items.Add(m);
        methodBox.SelectedItem = Methods.Contains(req.Method) ? req.Method : "GET";
        methodBox.SelectionChanged += (_, _) => { req.Method = methodBox.SelectedItem as string ?? "GET"; Persist(); RenderSidebar(); };

        var urlBox = Ui.Field("https://api.contoh.go.id/v1/status (mendukung {{variabel}})", req.Url, mono: true);
        urlBox.TextChanged += (_, _) => { req.Url = urlBox.Text; Persist(); };
        urlBox.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter && !_sending) { e.Handled = true; _ = Send(req); } };

        var sendBtn = _sending
            ? Ui.Secondary("Batal", G.Close, () => _sendCts?.Cancel(), Theme.Brush("#E5484D"))
            : Ui.Primary("Kirim", G.Play, () => _ = Send(req));
        var urlRow = Ui.Columns("Auto,*,Auto", 8, methodBox, urlBox, sendBtn);

        // 4. Tab Request (6 tab: Params, Auth, Headers, Body, Tests & Ekstrak, Opsi)
        var testCount = req.Assertions.Count(x => x.Enabled) + req.Extractors.Count(x => x.Enabled);
        var optTag = req.AllowInsecureSsl || !string.IsNullOrWhiteSpace(req.ProxyUrl) || req.TimeoutSecs != 60 ? "Opsi ●" : "Opsi";
        var reqTabs = Ui.Segmented([
            $"Params ({req.Params.Count(x => x.Enabled && x.Key.Length > 0)})",
            "Auth",
            $"Headers ({req.Headers.Count(x => x.Enabled && x.Key.Length > 0)})",
            "Body",
            $"Tests ({testCount})",
            optTag,
        ], _reqTab, i => { _reqTab = i; RenderWorkspace(); });
        reqTabs.Width = 580;
        reqTabs.HorizontalAlignment = HorizontalAlignment.Left;

        UIElement reqBody = _reqTab switch
        {
            0 => KvEditor(req.Params, "Parameter query (key / value)"),
            1 => AuthEditor(req),
            2 => KvEditor(req.Headers, "Header HTTP (mis. Accept: application/json)"),
            3 => BodyEditor(req),
            4 => TestsAndExtractorsEditor(req),
            _ => OptionsEditor(req),
        };
        var reqCard = Ui.Card(Ui.Rows("Auto,*", 10, reqTabs, new ScrollViewer { Content = reqBody, Height = 195, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }), 12, 12);

        // 5. Panel Response
        var respCard = ResponsePanel(req);

        var root = Ui.Rows("Auto,Auto,Auto,Auto,*", 10, tabScroll, metaRow, urlRow, reqCard, respCard);
        root.Padding = new Thickness(18, 12, 18, 14);
        _rightHost.Children.Add(root);
    }

    // ---------------------------------------------------------------- Request Editors

    private UIElement KvEditor(List<ApiKv> list, string hint)
    {
        var col = Ui.Col(6);
        for (int i = 0; i < list.Count; i++)
        {
            var kv = list[i];
            var en = new CheckBox { IsChecked = kv.Enabled, MinWidth = 0 };
            en.Checked += (_, _) => { kv.Enabled = true; Persist(); };
            en.Unchecked += (_, _) => { kv.Enabled = false; Persist(); };
            var k = Ui.Field("Key", kv.Key, mono: true);
            k.TextChanged += (_, _) => { kv.Key = k.Text; Persist(); };
            var v = Ui.Field("Value (mendukung {{var}})", kv.Value, mono: true);
            v.TextChanged += (_, _) => { kv.Value = v.Text; Persist(); };
            var rm = Ui.IconBtn(G.Delete, "Hapus", () => { list.Remove(kv); Persist(); RenderWorkspace(); }, Theme.Brush("#E5484D"), size: 11);
            col.Children.Add(Ui.Columns("Auto,*,*,Auto", 6, en, k, v, rm));
        }
        var add = Ui.Secondary("Tambah baris", G.Add, () => { list.Add(new ApiKv()); Persist(); RenderWorkspace(); });
        col.Children.Add(Ui.Columns("Auto,*", 10, add, Ui.Secondary(hint, 11.5)));
        return col;
    }

    private UIElement AuthEditor(ApiRequestItem req)
    {
        var kinds = new[] { ("none", "Tanpa Auth"), ("bearer", "Bearer"), ("basic", "Basic"), ("apikey", "API Key"), ("oauth2", "OAuth 2.0") };
        var idx = Array.FindIndex(kinds, x => x.Item1 == req.AuthKind);
        var seg = Ui.Segmented(kinds.Select(x => x.Item2).ToArray(), Math.Max(0, idx), i => { req.AuthKind = kinds[i].Item1; Persist(); RenderWorkspace(); });
        seg.HorizontalAlignment = HorizontalAlignment.Left;
        var col = Ui.Col(10, seg);
        if (req.AuthKind == "bearer")
        {
            var tok = Ui.Field("Token (mendukung {{token}})", req.AuthToken, mono: true);
            tok.TextChanged += (_, _) => { req.AuthToken = tok.Text; Persist(); };
            col.Children.Add(tok);
        }
        else if (req.AuthKind == "basic")
        {
            var u = Ui.Field("Username", req.AuthUser, mono: true);
            u.TextChanged += (_, _) => { req.AuthUser = u.Text; Persist(); };
            var p = new PasswordBox { PlaceholderText = "Password", Password = req.AuthPass, PasswordRevealMode = PasswordRevealMode.Peek };
            p.PasswordChanged += (_, _) => { req.AuthPass = p.Password; Persist(); };
            col.Children.Add(Ui.Columns("*,*", 8, u, p));
        }
        else if (req.AuthKind == "apikey")
        {
            var n = Ui.Field("Nama key (mis. X-API-Key)", req.ApiKeyName, mono: true);
            n.TextChanged += (_, _) => { req.ApiKeyName = n.Text; Persist(); };
            var val = Ui.Field("Nilai key", req.AuthToken, mono: true);
            val.TextChanged += (_, _) => { req.AuthToken = val.Text; Persist(); };
            var where = Ui.Segmented(["Header", "Query"], req.ApiKeyIn == "query" ? 1 : 0, i => { req.ApiKeyIn = i == 1 ? "query" : "header"; Persist(); });
            where.Width = 170;
            col.Children.Add(Ui.Columns("*,*,Auto", 8, n, val, where));
        }
        else if (req.AuthKind == "oauth2")
        {
            var tUrl = Ui.Field("Token URL (mis. https://sso.contoh.go.id/oauth/token)", req.OAuthTokenUrl, mono: true);
            tUrl.TextChanged += (_, _) => { req.OAuthTokenUrl = tUrl.Text; Persist(); };
            var cid = Ui.Field("Client ID", req.OAuthClientId, mono: true);
            cid.TextChanged += (_, _) => { req.OAuthClientId = cid.Text; Persist(); };
            var csec = new PasswordBox { PlaceholderText = "Client Secret", Password = req.OAuthClientSecret, PasswordRevealMode = PasswordRevealMode.Peek };
            csec.PasswordChanged += (_, _) => { req.OAuthClientSecret = csec.Password; Persist(); };
            var scope = Ui.Field("Scope (opsional)", req.OAuthScope, mono: true);
            scope.TextChanged += (_, _) => { req.OAuthScope = scope.Text; Persist(); };
            var tok = Ui.Field("Access Token aktif (otomatis terisi setelah Ambil Token)", req.AuthToken, mono: true);
            tok.TextChanged += (_, _) => { req.AuthToken = tok.Text; Persist(); };
            var fetchBtn = Ui.Primary("Ambil Access Token", G.Key, async () =>
            {
                try
                {
                    var accessToken = await ApiClientEngine.FetchOAuth2ClientCredentialsAsync(req, ActiveEnv);
                    req.AuthToken = accessToken;
                    tok.Text = accessToken;
                    Persist();
                    M.Flash("Access Token OAuth 2.0 berhasil diambil");
                }
                catch (Exception ex) { M.Flash("OAuth 2.0 gagal: " + ex.Message); }
            });
            col.Children.Add(Ui.Columns("*,*", 8, tUrl, scope));
            col.Children.Add(Ui.Columns("*,*,Auto", 8, cid, csec, fetchBtn));
            col.Children.Add(tok);
        }
        else
        {
            col.Children.Add(Ui.Secondary("Request dikirim tanpa header autentikasi otomatis.", 12));
        }
        return col;
    }

    private UIElement BodyEditor(ApiRequestItem req)
    {
        var kinds = new[] { ("none", "None"), ("json", "JSON"), ("graphql", "GraphQL"), ("raw", "Raw Text"), ("form", "x-www-form"), ("multipart", "multipart/form-data") };
        var idx = Array.FindIndex(kinds, x => x.Item1 == req.BodyKind);
        var seg = Ui.Segmented(kinds.Select(x => x.Item2).ToArray(), Math.Max(0, idx), i => { req.BodyKind = kinds[i].Item1; Persist(); RenderWorkspace(); });
        seg.HorizontalAlignment = HorizontalAlignment.Left;

        if (req.BodyKind == "none") return Ui.Col(8, seg, Ui.Secondary("Request tanpa body.", 12));
        if (req.BodyKind == "form") return Ui.Col(8, seg, KvEditor(req.FormFields, "Field form URL-encoded"));
        if (req.BodyKind == "multipart") return Ui.Col(8, seg, MultipartEditor(req.MultipartFields));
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

        var dynForwards = M.Forwards.Where(f => f.Kind == ForwardKind.Dynamic).ToList();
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
        return col;
    }

    // ---------------------------------------------------------------- Response Panel (#9 Cookies, #10 Preview & Save, #11 Tests)

    private UIElement ResponsePanel(ApiRequestItem req)
    {
        if (_sending)
            return Ui.Card(Ui.Col(10, new ProgressRing { IsActive = true, Width = 28, Height = 28 }, Ui.Secondary("Mengirim request…")).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; }), 16, 12);

        if (!_responses.TryGetValue(req.Id, out var resp))
            return Ui.Card(Ui.Secondary("Klik Kirim (atau tekan Enter di kolom URL) untuk melihat respons server.", 13).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; }), 16, 12);

        if (resp.Error != null)
            return Ui.Card(Ui.Col(8, Ui.Row(8, Ui.Icon(G.Warning, 16, Theme.Brush(Theme.Orange)), Ui.Text(resp.Reason, 14, FontWeights.Bold)), Ui.Secondary(resp.Error, 12.5, true)), 16, 12);

        var stColor = resp.StatusCode is >= 200 and < 300 ? Theme.Green : resp.StatusCode is >= 300 and < 400 ? "#3B82F6" : "#EF4444";
        var badges = Ui.Row(6,
            Ui.Badge($"{resp.StatusCode} {resp.Reason}", stColor),
            Ui.Pill($"{resp.ElapsedMs} ms"),
            Ui.Pill(Ui.Bytes((ulong)Math.Max(0, resp.SizeBytes))));

        var passCnt = resp.TestResults.Count(t => t.Passed);
        var testLabel = resp.TestResults.Count > 0 ? $"Tests ({passCnt}/{resp.TestResults.Count})" : "Tests";
        var tabs = Ui.Segmented(["Pretty", "Raw", "Preview", $"Headers ({resp.Headers.Count})", $"Cookies ({resp.Cookies.Count})", testLabel], _respTab, i => { _respTab = i; RenderWorkspace(); });
        tabs.Width = 500;

        var saveFileBtn = Ui.IconBtn(G.Download, "Simpan respons ke file…", () => _ = SaveResponseFile(resp));
        var copyResp = Ui.Secondary("Salin", G.Copy, () => { Ui.CopyText(resp.Body); M.Flash("Respons disalin"); });
        var top = Ui.Columns("Auto,*,Auto,Auto,Auto", 6, tabs, new Border(), badges, saveFileBtn, copyResp);

        UIElement bodyView;
        if (_respTab == 2)
        {
            bodyView = BuildPreview(resp);
        }
        else if (_respTab == 3)
        {
            var hc = Ui.Col(4);
            foreach (var (k, v) in resp.Headers)
                hc.Children.Add(Ui.Columns("220,*", 10, Ui.Text(k, 12, FontWeights.SemiBold, mono: true), Ui.Text(v, 12, fg: Theme.Text2, mono: true, wrap: true).With(t => t.IsTextSelectionEnabled = true)));
            bodyView = new ScrollViewer { Content = hc, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }
        else if (_respTab == 4)
        {
            var cc = Ui.Col(6);
            cc.Children.Add(Ui.Columns("*,Auto", 8,
                Ui.Secondary("Cookie Jar aktif otomatis selama sesi GoShell (termasuk Set-Cookie dari server).", 11.5),
                Ui.Secondary("Hapus Semua Cookies", G.Delete, () => { ApiClientEngine.ClearCookies(); M.Flash("Cookie Jar dikosongkan"); })));
            if (resp.Cookies.Count == 0)
                cc.Children.Add(Ui.Secondary("Tidak ada cookie untuk domain ini.", 12));
            foreach (var (k, v) in resp.Cookies)
                cc.Children.Add(Ui.Columns("200,*", 10, Ui.Text(k, 12, FontWeights.SemiBold, mono: true), Ui.Text(v, 12, fg: Theme.Text2, mono: true, wrap: true).With(t => t.IsTextSelectionEnabled = true)));
            bodyView = new ScrollViewer { Content = cc, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }
        else if (_respTab == 5)
        {
            var tc = Ui.Col(6);
            if (resp.ExtractedVars.Count > 0)
            {
                tc.Children.Add(Ui.Caps("VARIABEL DIEKSTRAK KE ENVIRONMENT"));
                foreach (var (vn, vv) in resp.ExtractedVars)
                    tc.Children.Add(Ui.Row(8, Ui.Badge($"{{{{{vn}}}}}", Theme.Accent), Ui.Text(vv.Length > 80 ? vv[..80] + "…" : vv, 12, mono: true, fg: Theme.Text2)));
            }
            if (resp.TestResults.Count == 0)
                tc.Children.Add(Ui.Secondary("Belum ada assertion pada request ini. Tambahkan di tab Tests di atas.", 12));
            foreach (var tr in resp.TestResults)
                tc.Children.Add(Ui.Row(8, Ui.Badge(tr.Passed ? "PASS" : "FAIL", tr.Passed ? Theme.Green : "#EF4444"), Ui.Text(tr.Label, 12.5, FontWeights.SemiBold), Ui.Secondary(tr.Detail, 12)));
            bodyView = new ScrollViewer { Content = tc, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }
        else
        {
            var txt = _respTab == 0 ? ApiClientEngine.PrettyJson(resp.Body) : resp.Body;
            var tb = new TextBox
            {
                IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap,
                FontFamily = Theme.MonoFont, FontSize = 12,
            };
            tb.Text = txt.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            bodyView = tb;
            ScrollViewer.SetVerticalScrollBarVisibility(bodyView, ScrollBarVisibility.Auto);
            ScrollViewer.SetHorizontalScrollBarVisibility(bodyView, ScrollBarVisibility.Auto);
        }

        return Ui.Card(Ui.Rows("Auto,*", 10, top, bodyView), 12, 12);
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

    private async Task Send(ApiRequestItem req)
    {
        _sendCts?.Cancel();
        _sendCts = new CancellationTokenSource();
        _sending = true;
        RenderWorkspace();
        try
        {
            var resp = await ApiClientEngine.SendAsync(req, ActiveEnv, _sendCts.Token);
            _responses[req.Id] = resp;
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
        finally
        {
            _sending = false;
            Render();
        }
    }

    private async Task RunCollectionDialog(string colName, List<ApiRequestItem> reqs)
    {
        var list = Ui.Col(6);
        var statusTxt = Ui.Secondary($"Menjalankan {reqs.Count} request berurutan…", 12.5);
        var content = Ui.Col(10, statusTxt, new ScrollViewer { Content = list, MaxHeight = 360 });
        content.Width = 560;
        var cts = new CancellationTokenSource();
        var dlg = Ui.Dialog($"Collection Runner — {colName}", content, null, "Tutup");
        dlg.Closed += (_, _) => cts.Cancel();

        _ = Task.Run(async () =>
        {
            int okAll = 0, failAll = 0;
            foreach (var r in reqs)
            {
                if (cts.IsCancellationRequested) break;
                var resp = await ApiClientEngine.SendAsync(r, ActiveEnv, cts.Token);
                _responses[r.Id] = resp;
                var testsOk = resp.Error == null && (resp.TestResults.Count == 0 ? resp.StatusCode is >= 200 and < 400 : resp.TestResults.All(t => t.Passed));
                if (testsOk) okAll++; else failAll++;
                DispatcherQueue.TryEnqueue(() =>
                {
                    var badgeColor = testsOk ? Theme.Green : "#EF4444";
                    var st = resp.Error != null ? "ERR" : $"{resp.StatusCode}";
                    var detail = resp.TestResults.Count > 0 ? $"Tests {resp.TestResults.Count(t => t.Passed)}/{resp.TestResults.Count}" : $"{resp.ElapsedMs} ms";
                    list.Children.Add(Ui.Columns("Auto,Auto,*,Auto", 8,
                        Ui.Badge(st, badgeColor),
                        Ui.Text(r.Method, 11, FontWeights.Bold, Theme.Brush(MethodColor(r.Method)), mono: true),
                        Ui.Text(r.Name, 12.5),
                        Ui.Secondary(detail, 11.5)));
                    statusTxt.Text = $"Selesai {okAll + failAll}/{reqs.Count} · Lulus: {okAll} · Gagal: {failAll}";
                });
            }
            DispatcherQueue.TryEnqueue(() => ApiClientEngine.Save(M, _store));
        });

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
        picker.FileTypeFilter.Add(".json");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        try
        {
            var raw = await File.ReadAllTextAsync(file.Path);
            var (reqs, kind) = ApiClientEngine.ImportCollectionJson(raw);
            if (reqs.Count == 0) { M.Flash("Tidak ada request ditemukan di berkas JSON tersebut"); return; }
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
        var picker = new FileSavePicker { SuggestedFileName = colName.Replace('/', '-').Replace(' ', '_') + ".postman_collection" };
        picker.FileTypeChoices.Add("Postman Collection v2.1", [".json"]);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Window!));
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        var json = ApiClientEngine.ExportPostmanV21(colName, reqs);
        await File.WriteAllTextAsync(file.Path, json);
        M.Flash($"Koleksi \"{colName}\" diekspor (Postman v2.1)");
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

    private async Task EnvDialog()
    {
        var env = ActiveEnv ?? new ApiEnvironment { Name = "Default" };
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
                    valBox = pb;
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
