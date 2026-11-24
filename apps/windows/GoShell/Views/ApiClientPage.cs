using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GoShell.Views;

/// <summary>
/// Klien API ala Postman: koleksi request, environment variabel `{{var}}`, metode HTTP,
/// tab Params / Auth / Headers / Body, panel Response (status, waktu, ukuran, Pretty JSON / Raw / Headers),
/// impor & salin cURL. Semua data tersimpan terenkripsi di Vault dan ikut tersinkron.
/// </summary>
internal sealed class ApiClientPage : PageBase
{
    private ApiStoreData _store = new();
    private ApiRequestItem? _active;
    private ApiResponseResult? _response;
    private CancellationTokenSource? _sendCts;
    private bool _sending;
    private int _reqTab; // 0=Params, 1=Auth, 2=Headers, 3=Body
    private int _respTab; // 0=Pretty, 1=Raw, 2=Headers

    private readonly Grid _leftHost = new();
    private readonly Grid _rightHost = new();

    private static readonly string[] Methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

    public ApiClientPage() : base("data")
    {
        _store = ApiClientEngine.Load(M);
        _active = _store.Requests.FirstOrDefault();
        var split = Ui.Columns("260,*", 0, _leftHost, _rightHost);
        Children.Add(split);
        Render();
    }

    private ApiEnvironment? ActiveEnv => _store.Environments.FirstOrDefault(e => e.Id == _store.ActiveEnvId) ?? _store.Environments.FirstOrDefault();

    private void Persist() => ApiClientEngine.Save(M, _store);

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

    private void RenderSidebar()
    {
        var newBtn = Ui.Primary("Baru", G.Add, () =>
        {
            var r = new ApiRequestItem { Name = "Request baru", Collection = _active?.Collection ?? "Umum", Method = "GET", Url = "https://" };
            _store.Requests.Insert(0, r);
            _active = r;
            _response = null;
            Persist();
            Render();
        });
        var importCurl = Ui.IconBtn(G.Download, "Impor dari cURL…", () => _ = ImportCurlDialog());
        var envBtn = Ui.IconBtn(G.Globe, "Kelola Environment & Variabel {{var}}…", () => _ = EnvDialog());
        var head = Ui.Columns("*,Auto,Auto,Auto", 4, Ui.Text("API Client", 15, FontWeights.Bold), importCurl, envBtn, newBtn);

        // Pemilih Environment aktif
        var envPick = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, PlaceholderText = "Tanpa environment" };
        envPick.Items.Add("(Tanpa environment)");
        foreach (var e in _store.Environments) envPick.Items.Add(e.Name);
        var eIdx = _store.ActiveEnvId == null ? 0 : _store.Environments.FindIndex(e => e.Id == _store.ActiveEnvId) + 1;
        envPick.SelectedIndex = Math.Max(0, eIdx);
        envPick.SelectionChanged += (_, _) =>
        {
            _store.ActiveEnvId = envPick.SelectedIndex <= 0 ? null : _store.Environments[envPick.SelectedIndex - 1].Id;
            Persist();
        };

        var list = Ui.Col(4);
        foreach (var grp in _store.Requests.GroupBy(r => string.IsNullOrWhiteSpace(r.Collection) ? "Umum" : r.Collection))
        {
            list.Children.Add(Ui.Caps(grp.Key).With(x => x.Margin = new Thickness(6, 10, 0, 4)));
            foreach (var req in grp)
            {
                var r = req;
                var sel = _active?.Id == r.Id;
                var mBadge = Ui.Text(r.Method.Length > 4 ? r.Method[..3] : r.Method, 10, FontWeights.Bold, Theme.Brush(MethodColor(r.Method)), mono: true).With(x => x.Width = 36);
                var del = Ui.IconBtn(G.Delete, "Hapus", () =>
                {
                    _store.Requests.Remove(r);
                    if (_active?.Id == r.Id) { _active = _store.Requests.FirstOrDefault(); _response = null; }
                    Persist();
                    Render();
                }, Theme.Brush("#E5484D"), size: 10);
                var row = Ui.Columns("Auto,*,Auto", 6, mBadge, Ui.Text(r.Name, 12.5, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2), del);
                var b = Ui.Plain(row, () => { _active = r; _response = null; Render(); }, new Thickness(8, 5, 4, 5));
                b.HorizontalAlignment = HorizontalAlignment.Stretch;
                b.Background = sel ? Theme.Ink(0.09) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                list.Children.Add(b);
            }
        }

        var panel = Ui.Rows("Auto,Auto,*", 10, head, envPick, new ScrollViewer { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
        panel.Padding = new Thickness(12);
        _leftHost.Children.Clear();
        _leftHost.Children.Add(new Border { Child = panel, Background = Theme.Panel, BorderBrush = Theme.Ink(0.07), BorderThickness = new Thickness(0, 0, 1, 0) });
    }

    private void RenderWorkspace()
    {
        _rightHost.Children.Clear();
        if (_active is not { } req)
        {
            _rightHost.Children.Add(Ui.EmptyState(G.Globe, "Belum ada request", "Buat request baru atau impor perintah cURL untuk mulai menguji API.",
                Ui.Primary("Request Baru", G.Add, () =>
                {
                    _active = new ApiRequestItem { Name = "Request pertama", Collection = "Umum", Method = "GET", Url = "https://" };
                    _store.Requests.Add(_active);
                    Persist();
                    Render();
                })));
            return;
        }

        // Baris nama + koleksi + salin cURL
        var nameBox = Ui.Field("Nama request", req.Name, width: 220);
        nameBox.TextChanged += (_, _) => { req.Name = nameBox.Text; Persist(); };
        var colBox = Ui.Field("Koleksi", req.Collection, width: 150);
        colBox.TextChanged += (_, _) => { req.Collection = colBox.Text; Persist(); };
        var copyCurl = Ui.Secondary("Salin cURL", G.Copy, () => { Ui.CopyText(ApiClientEngine.ToCurl(req, ActiveEnv)); M.Flash("Perintah cURL disalin"); });
        var metaRow = Ui.Columns("Auto,Auto,*,Auto", 8, nameBox, colBox, new Border(), copyCurl);

        // Baris Method + URL + Kirim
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

        // Tab Request (Params / Auth / Headers / Body)
        var reqTabs = Ui.Segmented([
            $"Params ({req.Params.Count(x => x.Enabled && x.Key.Length > 0)})",
            "Auth",
            $"Headers ({req.Headers.Count(x => x.Enabled && x.Key.Length > 0)})",
            "Body"
        ], _reqTab, i => { _reqTab = i; RenderWorkspace(); });
        reqTabs.Width = 420;
        reqTabs.HorizontalAlignment = HorizontalAlignment.Left;

        UIElement reqBody = _reqTab switch
        {
            0 => KvEditor(req.Params, "Parameter query (key / value)"),
            1 => AuthEditor(req),
            2 => KvEditor(req.Headers, "Header HTTP (mis. Accept: application/json)"),
            _ => BodyEditor(req),
        };
        var reqCard = Ui.Card(Ui.Rows("Auto,*", 10, reqTabs, new ScrollViewer { Content = reqBody, Height = 190, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }), 12, 12);

        // Panel Response
        var respCard = ResponsePanel();

        var root = Ui.Rows("Auto,Auto,Auto,*", 12, metaRow, urlRow, reqCard, respCard);
        root.Padding = new Thickness(20, 16, 20, 16);
        _rightHost.Children.Add(root);
    }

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
        var kinds = new[] { ("none", "Tanpa Auth"), ("bearer", "Bearer Token"), ("basic", "Basic Auth"), ("apikey", "API Key") };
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
        else
        {
            col.Children.Add(Ui.Secondary("Request dikirim tanpa header autentikasi otomatis.", 12));
        }
        return col;
    }

    private UIElement BodyEditor(ApiRequestItem req)
    {
        var kinds = new[] { ("none", "None"), ("json", "JSON"), ("raw", "Raw Text"), ("form", "x-www-form-urlencoded") };
        var idx = Array.FindIndex(kinds, x => x.Item1 == req.BodyKind);
        var seg = Ui.Segmented(kinds.Select(x => x.Item2).ToArray(), Math.Max(0, idx), i => { req.BodyKind = kinds[i].Item1; Persist(); RenderWorkspace(); });
        seg.HorizontalAlignment = HorizontalAlignment.Left;

        if (req.BodyKind == "none") return Ui.Col(8, seg, Ui.Secondary("Request tanpa body.", 12));
        if (req.BodyKind == "form") return Ui.Col(8, seg, KvEditor(req.FormFields, "Field form URL-encoded"));

        var tb = new TextBox
        {
            Text = req.BodyText, PlaceholderText = req.BodyKind == "json" ? "{\n  \"key\": \"value\"\n}" : "Isi body…",
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 135, IsSpellCheckEnabled = false,
        };
        tb.TextChanged += (_, _) => { req.BodyText = tb.Text; Persist(); };
        var fmt = req.BodyKind == "json" ? Ui.Secondary("Rapikan JSON", G.Sparkle, () => { var p = ApiClientEngine.PrettyJson(tb.Text); req.BodyText = p; tb.Text = p; Persist(); }) : null;
        return Ui.Col(8, Ui.Columns("*,Auto", 8, seg, fmt), tb);
    }

    private UIElement ResponsePanel()
    {
        if (_sending)
            return Ui.Card(Ui.Col(10, new ProgressRing { IsActive = true, Width = 28, Height = 28 }, Ui.Secondary("Mengirim request…")).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; }), 16, 12);

        if (_response is not { } resp)
            return Ui.Card(Ui.Secondary("Klik Kirim (atau tekan Enter di kolom URL) untuk melihat respons server.", 13).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; }), 16, 12);

        if (resp.Error != null)
            return Ui.Card(Ui.Col(8, Ui.Row(8, Ui.Icon(G.Warning, 16, Theme.Brush(Theme.Orange)), Ui.Text(resp.Reason, 14, FontWeights.Bold)), Ui.Secondary(resp.Error, 12.5, true)), 16, 12);

        var stColor = resp.StatusCode is >= 200 and < 300 ? Theme.Green : resp.StatusCode is >= 300 and < 400 ? "#3B82F6" : "#EF4444";
        var badges = Ui.Row(8,
            Ui.Badge($"{resp.StatusCode} {resp.Reason}", stColor),
            Ui.Pill($"{resp.ElapsedMs} ms"),
            Ui.Pill(Ui.Bytes((ulong)Math.Max(0, resp.SizeBytes))));
        var tabs = Ui.Segmented(["Pretty", "Raw", $"Headers ({resp.Headers.Count})"], _respTab, i => { _respTab = i; RenderWorkspace(); });
        tabs.Width = 280;
        var copyResp = Ui.Secondary("Salin Body", G.Copy, () => { Ui.CopyText(resp.Body); M.Flash("Respons disalin"); });
        var top = Ui.Columns("Auto,*,Auto,Auto", 8, tabs, new Border(), badges, copyResp);

        UIElement bodyView;
        if (_respTab == 2)
        {
            var hc = Ui.Col(4);
            foreach (var (k, v) in resp.Headers)
                hc.Children.Add(Ui.Columns("220,*", 10, Ui.Text(k, 12, FontWeights.SemiBold, mono: true), Ui.Text(v, 12, fg: Theme.Text2, mono: true, wrap: true).With(t => t.IsTextSelectionEnabled = true)));
            bodyView = new ScrollViewer { Content = hc, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }
        else
        {
            var txt = _respTab == 0 ? ApiClientEngine.PrettyJson(resp.Body) : resp.Body;
            bodyView = new TextBox
            {
                Text = txt, IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap,
                FontFamily = Theme.MonoFont, FontSize = 12,
            };
            ScrollViewer.SetVerticalScrollBarVisibility(bodyView, ScrollBarVisibility.Auto);
            ScrollViewer.SetHorizontalScrollBarVisibility(bodyView, ScrollBarVisibility.Auto);
        }

        return Ui.Card(Ui.Rows("Auto,*", 10, top, bodyView), 12, 12);
    }

    private async Task Send(ApiRequestItem req)
    {
        _sendCts?.Cancel();
        _sendCts = new CancellationTokenSource();
        _sending = true;
        RenderWorkspace();
        try { _response = await ApiClientEngine.SendAsync(req, ActiveEnv, _sendCts.Token); }
        finally { _sending = false; RenderWorkspace(); }
    }

    private async Task ImportCurlDialog()
    {
        var box = new TextBox { PlaceholderText = "Tempel perintah curl di sini…", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 160, Width = 500 };
        var d = Ui.Dialog("Impor dari cURL", box, "Impor");
        if (await d.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        var item = ApiClientEngine.FromCurl(box.Text);
        _store.Requests.Insert(0, item);
        _active = item;
        _response = null;
        Persist();
        Render();
        M.Flash("Request berhasil diimpor dari cURL");
    }

    private async Task EnvDialog()
    {
        var env = ActiveEnv ?? new ApiEnvironment { Name = "Default" };
        if (!_store.Environments.Contains(env)) _store.Environments.Add(env);
        var nameBox = Ui.Field("Nama environment", env.Name);
        var varsHost = new Border();
        void RefreshVars() => varsHost.Child = KvEditor(env.Variables, "Gunakan di URL/Header/Body dengan {{nama_variabel}}");
        RefreshVars();
        var addEnv = Ui.Secondary("Environment Baru", G.Add, () =>
        {
            var ne = new ApiEnvironment { Name = $"Env {_store.Environments.Count + 1}" };
            _store.Environments.Add(ne);
            _store.ActiveEnvId = ne.Id;
            env = ne;
            nameBox.Text = ne.Name;
            RefreshVars();
        });
        var content = Ui.Col(10, Ui.Columns("*,Auto", 8, nameBox, addEnv), new ScrollViewer { Content = varsHost, MaxHeight = 320 });
        content.Width = 560;
        var d = Ui.Dialog("Environment & Variabel", content, "Simpan");
        if (await d.ShowAsync() == ContentDialogResult.Primary)
        {
            env.Name = string.IsNullOrWhiteSpace(nameBox.Text) ? "Default" : nameBox.Text.Trim();
            _store.ActiveEnvId = env.Id;
            Persist();
            Render();
            M.Flash("Environment disimpan terenkripsi di vault");
        }
    }
}
