using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Database: daftar koneksi, atau workspace ala phpMyAdmin untuk koneksi yang terbuka.</summary>
internal sealed class DatabasePage : PageBase
{
    private DbWorkspace? _ws;
    private readonly Action _wsChanged;
    private string _treeFilter = "";
    private string _overviewFilter = "";
    private int _scopeFilter;
    private TextBox? _sqlBox;

    public DatabasePage() : base("data", "db", "nav")
    {
        _wsChanged = () => DispatcherQueue.TryEnqueue(RenderWorkspace);
        Unloaded += (_, _) => { if (_ws != null) _ws.Changed -= _wsChanged; };
        Render();
    }

    protected override void Render()
    {
        if (_ws != M.DbWorkspace)
        {
            if (_ws != null) _ws.Changed -= _wsChanged;
            _ws = M.DbWorkspace;
            if (_ws != null) _ws.Changed += _wsChanged;
        }
        if (_ws == null) RenderList(); else RenderWorkspace();
    }

    /// <summary>Lapis 1: Baris Tab Koneksi Database di atas halaman (bisa buka banyak server/engine sekaligus).</summary>
    private UIElement? BuildConnectionTabBar()
    {
        if (M.DbWorkspaces.Count == 0) return null;
        var row = Ui.Row(4);
        foreach (var w in M.DbWorkspaces)
        {
            var wsItem = w;
            var active = M.ActiveDbWorkspaceId == wsItem.Id;
            var preset = DbPreset.Find(wsItem.Conn);
            var dotColor = wsItem.State switch
            {
                DbWorkspace.Status.Ready => Theme.Green,
                DbWorkspace.Status.Failed => "#E5484D",
                _ => Theme.Orange,
            };
            var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(dotColor) };
            var badge = new Border
            {
                Background = Theme.Brush(preset.Color, 0.2), CornerRadius = new CornerRadius(4), Padding = new Thickness(4, 1, 4, 1),
                Child = Ui.Text(preset.Abbr, 9.5, FontWeights.Bold, Theme.Brush(preset.Color))
            };
            var title = Ui.Text(wsItem.Conn.Title(), 12, active ? FontWeights.SemiBold : FontWeights.Normal, active ? Theme.Text : Theme.Text2)
                .With(t => { t.MaxWidth = 170; t.TextTrimming = TextTrimming.CharacterEllipsis; });
            var close = Ui.IconBtn(G.Close, "Tutup koneksi database ini", () => M.CloseDatabase(wsItem), size: 9);
            close.Padding = new Thickness(4, 2, 4, 2);

            var tabBtn = Ui.Plain(Ui.Row(6, dot, badge, title), () => M.ActivateDatabase(wsItem), new Thickness(8, 5, 4, 5));
            var pill = new Border
            {
                Background = active ? Theme.Card : Theme.Ink(0.04),
                BorderBrush = active ? Theme.AccentBrush : Theme.Ink(0.08),
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(8),
                Child = Ui.Row(2, tabBtn, close),
            };
            row.Children.Add(pill);
        }

        // Tombol '+' kembali ke daftar kartu koneksi tanpa menutup tab yang sudah terbuka
        bool onList = M.ActiveDbWorkspaceId == null;
        var addTab = Ui.Plain(Ui.Row(5, Ui.Icon(G.Add, 11, onList ? Theme.AccentBrush : Theme.Text2), Ui.Text("Koneksi", 11.5, onList ? FontWeights.SemiBold : FontWeights.Normal, onList ? Theme.Text : Theme.Text2)),
            () => M.ActivateDatabase(null), new Thickness(8, 5, 8, 5));
        addTab.Background = onList ? Theme.Brush(Theme.Accent, 0.14) : Theme.Ink(0.04);
        addTab.CornerRadius = new CornerRadius(8);
        ToolTipService.SetToolTip(addTab, "Buka daftar koneksi database untuk menambah tab koneksi lain");
        row.Children.Add(addTab);

        var sqlWorkspaces = M.DbWorkspaces.Where(w => w.State == DbWorkspace.Status.Ready && w.Conn.Engine.IsSql()).ToList();
        UIElement? diffBtn = sqlWorkspaces.Count >= 1
            ? Ui.Secondary("Schema Diff", G.Structure, () => _ = SchemaDiffDialog(sqlWorkspaces))
            : null;
        if (diffBtn != null) ToolTipService.SetToolTip(diffBtn, "Bandingkan skema antar-database atau dengan snapshot yang tersimpan");
        if (diffBtn is Button db) db.Padding = new Thickness(9, 4, 9, 5);

        var scroller = new ScrollViewer
        {
            Content = row,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        };
        var bar = Ui.Columns("*,Auto", 8, scroller, diffBtn);
        bar.Padding = new Thickness(14, 7, 14, 7);
        return new Border
        {
            Child = bar,
            Background = Theme.Panel,
            BorderBrush = Theme.Ink(0.08),
            BorderThickness = new Thickness(0, 0, 0, 1),
        };
    }

    // MARK: Daftar koneksi

    private static Border EngineBadge(DbPreset p, double size = 40) => new()
    {
        Width = size, Height = size, CornerRadius = new CornerRadius(size * 0.26), Background = Theme.TintGradient(p.Color),
        Child = new TextBlock { Text = p.Abbr, FontSize = size * 0.36, FontWeight = FontWeights.Bold, Foreground = Theme.Brush("#FFFFFF"), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
    };

    private void RenderList()
    {
        Children.Clear();
        var impMenu = new MenuFlyout();
        void AddImp(string text, string glyph, Action act)
        {
            var mi = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
            mi.Click += (_, _) => act();
            impMenu.Items.Add(mi);
        }
        AddImp("Pindai Klien Lokal (TablePlus / DBeaver / DBX)…", G.Search, () => _ = ScanLocalDbClientsDialog());
        AddImp("Tempel Connection URI / .env (postgres://, mysql://, redis://)…", G.Globe, () => _ = ImportUriDialog());
        impMenu.Items.Add(new MenuFlyoutSeparator());
        AddImp("Impor dari Navicat (.ncx XML + dekripsi password)…", G.Upload, () => _ = ImportDbFileDialog("Navicat (.ncx)", [".ncx", ".xml"]));
        AddImp("Impor dari TablePlus (Connections.plist / .tableplusconnection)…", G.Upload, () => _ = ImportDbFileDialog("TablePlus", [".plist", ".tableplusconnection", ".xml"]));
        AddImp("Impor dari DBX / DBeaver / JSON…", G.Upload, () => _ = ImportDbFileDialog("DBX / DBeaver / JSON", [".json"]));
        impMenu.Items.Add(new MenuFlyoutSeparator());
        AddImp("Ekspor Daftar Koneksi (JSON)…", G.Download, () => _ = ExportDbConnectionsDialog());

        var importBtn = Ui.ToolIcon(G.Upload, "Impor / Ekspor Koneksi Database (Navicat, TablePlus, DBX, DBeaver, URI)", () => { });
        importBtn.Flyout = impMenu;

        var previewBtn = Ui.ToolIcon(G.Document, "Pratinjau cepat file lokal (.csv, .json, .sqlite)", () => _ = PreviewLocalDataFileDialog());
        var snapDiffBtn = Ui.ToolIcon(G.Structure, "Schema Diff & snapshot skema (bandingkan tanpa harus membuka koneksi)",
            () => _ = SchemaDiffDialog(M.DbWorkspaces.Where(w => w.State == DbWorkspace.Status.Ready && w.Conn.Engine.IsSql()).ToList()));

        var header = Ui.Header("Database", "PostgreSQL, MySQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse — multi-tab, langsung atau lewat tunnel SSH.",
            TeamUi.ScopeFilter(_scopeFilter, i => { _scopeFilter = i; RenderList(); }),
            previewBtn,
            snapDiffBtn,
            importBtn,
            Ui.Primary("Baru", G.Add, () => _ = PickEngine()).With(b => ToolTipService.SetToolTip(b, "Tambah Koneksi Database Baru")));
        var col = Ui.Col(22, header);
        var dbs = M.DatabasesShown.Where(c => AppModel.MatchScope(_scopeFilter, M.SourcesOf(c))).ToArray();
        if (M.Databases.Length == 0)
            col.Children.Add(Ui.EmptyState(G.Database, "Belum ada koneksi database", "Simpan koneksi database (password ikut terenkripsi di vault), atau impor langsung dari Navicat, TablePlus, DBX, DBeaver, maupun Connection URI.",
                Ui.Primary("Koneksi Baru", G.Add, () => _ = PickEngine())));
        else if (dbs.Length == 0)
            col.Children.Add(Ui.Secondary("Tidak ada koneksi database pada filter ini.").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.Margin = new Thickness(0, 60, 0, 0); }));
        else
        {
            var rep = new ItemsRepeater
            {
                // Tinggi cukup untuk 3 baris meta (alamat, tunnel, database) + tombol, agar kartu tidak terpotong
                Layout = new UniformGridLayout { MinItemWidth = 280, MinItemHeight = 204, MinColumnSpacing = 14, MinRowSpacing = 14, ItemsStretch = UniformGridLayoutItemsStretch.Fill },
                ItemsSource = dbs.Select((c, i) => (object)Card(c, i)).ToList()
            };
            col.Children.Add(rep);
        }
        var scroll = Ui.Scroll(col);
        if (BuildConnectionTabBar() is { } tabBar)
            Children.Add(Ui.Rows("Auto,*", 0, tabBar, scroll));
        else
            Children.Add(scroll);
    }

    private FrameworkElement Card(DbConnection c, int index)
    {
        var p = DbPreset.Find(c);
        var where = c.Engine == DbEngine.Sqlite ? c.FilePath : (M.HideAddresses && c.Host != "127.0.0.1" && c.Host != "localhost" ? "••••••••" : c.Host) + (c.Port > 0 ? $":{c.Port}" : "");
        var tunnel = M.HostById(c.SshHostId);
        // Teks panjang dipotong rapi (…) dengan tooltip berisi teks lengkap — bukan terpotong tanpa tanda
        static TextBlock Fit(TextBlock t)
        {
            t.TextTrimming = TextTrimming.CharacterEllipsis;
            t.TextWrapping = TextWrapping.NoWrap;
            t.MinWidth = 0;
            ToolTipService.SetToolTip(t, t.Text);
            return t;
        }
        static Grid Line(string glyph, TextBlock text) => Ui.Columns("Auto,*", 6, Ui.Icon(glyph, 11, Theme.Text3), Fit(text));
        bool isOpen = M.DbWorkspaces.Any(w => w.Conn.Id == c.Id);
        var info = Ui.Col(3,
            Ui.Row(6, new UIElement?[] { Fit(Ui.Text(c.Title(), 15, FontWeights.SemiBold)), isOpen ? Ui.Badge("Terbuka", Theme.Green) : null }.Concat(TeamUi.Badges(M.SourcesOf(c))).ToArray()),
            Fit(Ui.Text(p.Name, 11.5, fg: Theme.Text2)));
        var isMemberRo = M.IsMemberTeamRecord(c.TeamId);
        var top = Ui.Columns("Auto,*,Auto", 12, EngineBadge(p), info, Ui.Row(2,
            Ui.IconBtn(G.Edit, isMemberRo ? "Lihat / kredensial" : "Edit", () => _ = Editor(c)),
            isMemberRo ? null : Ui.IconBtn(G.Delete, "Hapus", async () =>
            {
                var copies = M.CopiesOf(c);
                if (await Ui.Confirm($"Hapus koneksi “{c.Title()}”?", M.DeleteNote(copies, x => x.TeamId, "Koneksi dan password-nya dihapus dari vault.")))
                    M.DeleteCopies(copies, x => x.TeamId, M.Delete);
            }, Theme.Brush("#E5484D"))));
        var meta = Ui.Col(4,
            Line(c.Engine == DbEngine.Sqlite ? G.Document : G.Globe, Ui.Text(where, 11.5, fg: Theme.Text2, mono: true)),
            tunnel != null ? Line(G.Forward, Ui.Text($"Tunnel SSH lewat {tunnel.Title()}", 11.5, fg: Theme.Text2)) : null,
            string.IsNullOrEmpty(c.Database) ? null : Line(G.Database, Ui.Text(c.Database, 11.5, fg: Theme.Text2)));
        var open = Ui.Primary(isOpen ? "Buka Tab Aktif" : "Buka", G.Bolt, () => _ = M.OpenDatabase(c)).With(b => b.HorizontalAlignment = HorizontalAlignment.Stretch);
        var openNew = isOpen ? Ui.IconBtn(G.Add, "Buka di tab koneksi baru", () => _ = M.OpenDatabase(c, forceNewTab: true)) : null;
        var foot = openNew != null ? (UIElement)Ui.Columns("*,Auto", 6, open, openNew) : open;
        // Tombol "Buka" selalu di dasar kartu walau baris meta lebih sedikit
        var card = Ui.HoverCard(Ui.Rows("Auto,*,Auto", 12, top, meta, foot), 16, 16);
        card.DoubleTapped += (_, _) => _ = M.OpenDatabase(c);
        Ui.HoverLift(card);
        Ui.StaggerIn(card, index);
        return card;
    }

    private async Task PickEngine()
    {
        ContentDialog? d = null;
        var grid = new ItemsRepeater
        {
            Layout = new UniformGridLayout { MinItemWidth = 168, MinItemHeight = 64, MinColumnSpacing = 8, MinRowSpacing = 8, ItemsStretch = UniformGridLayoutItemsStretch.Fill },
            ItemsSource = DbPreset.All.Select(p =>
            {
                var row = Ui.Columns("Auto,*", 10, EngineBadge(p, 34), Ui.Col(1, Ui.Text(p.Name, 12.5, FontWeights.SemiBold), Ui.Text(p.Hint, 10.5, fg: Theme.Text2)));
                var b = Ui.Plain(row, () => { d?.Hide(); _ = Editor(DbExt.Blank(p)); }, new Thickness(10));
                b.Background = Theme.Card; b.BorderBrush = Theme.CardStroke; b.BorderThickness = new Thickness(1); b.CornerRadius = new CornerRadius(10);
                b.HorizontalAlignment = HorizontalAlignment.Stretch;
                return (object)b;
            }).ToList()
        };
        var content = new ScrollViewer { Content = grid, Height = 420, Width = 560 };
        d = Ui.Dialog("Pilih database", content, null);
        d.Resources["ContentDialogMaxWidth"] = 640.0;
        await d.ShowAsync();
    }

    private async Task Editor(DbConnection original)
    {
        var c = original;
        var p = DbPreset.Find(c);
        var label = Ui.Field("Nama (mis. DB produksi)", c.Label);
        var file = Ui.Field("Path file .sqlite / .db", c.FilePath, mono: true);
        var pickFile = Ui.Secondary("Pilih…", null, async () =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            picker.FileTypeFilter.Add("*");
            var f = await picker.PickSingleFileAsync();
            if (f != null) { file.Text = f.Path; if (label.Text.Length == 0) label.Text = Path.GetFileNameWithoutExtension(f.Name); }
        });
        var host = Ui.Field(c.Engine == DbEngine.Mongodb ? "Host atau URI mongodb+srv://" : "Host", c.Host, mono: true);
        var port = Ui.Number(c.Port, 0, 65535, 100);
        var user = Ui.Field("Username", c.Username);
        var pass = new PasswordBox { PlaceholderText = "Password", Password = c.Password ?? "", PasswordRevealMode = PasswordRevealMode.Peek };
        var db = Ui.Field(c.Engine == DbEngine.Redis ? "Nomor database (0–15)" : "Database (kosong = semua)", c.Database);
        var tls = new ToggleSwitch { IsOn = c.Tls, OnContent = "TLS / SSL", OffContent = "TLS / SSL" };
        // Opsi TLS (docs/RANCANGAN.md §8.3): validasi sertifikat default aktif, CA internal opsional
        var verify = new ToggleSwitch { IsOn = c.TlsVerify, OnContent = "Validasi sertifikat server", OffContent = "Validasi sertifikat server" };
        var ca = new TextBox
        {
            PlaceholderText = "CA tambahan (opsional) — tempel sertifikat PEM\n-----BEGIN CERTIFICATE-----", Text = c.TlsCaPem ?? "",
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, Height = 96, FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Cascadia Mono, Consolas"), FontSize = 11,
        };
        var pickCa = Ui.Secondary("Muat dari file…", G.Document, async () =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            foreach (var ext in new[] { ".pem", ".crt", ".cer" }) picker.FileTypeFilter.Add(ext);
            var f = await picker.PickSingleFileAsync();
            if (f != null) ca.Text = await File.ReadAllTextAsync(f.Path);
        });
        var insecure = new InfoBar
        {
            IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = "Sertifikat tidak divalidasi",
            Message = "Koneksi tetap terenkripsi, tetapi tidak terlindung dari serangan man-in-the-middle. Gunakan hanya untuk server internal dengan sertifikat self-signed, atau lebih baik isi CA di bawah.",
        };
        var plain = new InfoBar
        {
            IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Informational,
            Message = "Tanpa TLS, password dan data dikirim tanpa enkripsi. Aktifkan TLS atau gunakan tunnel SSH untuk server di jaringan yang tidak tepercaya.",
        };
        var tlsBox = Ui.Col(8, verify, insecure, ca, pickCa);
        void UpdateTls()
        {
            tlsBox.Visibility = tls.IsOn ? Visibility.Visible : Visibility.Collapsed;
            insecure.Visibility = tls.IsOn && !verify.IsOn ? Visibility.Visible : Visibility.Collapsed;
        }
        tls.Toggled += (_, _) => UpdateTls();
        verify.Toggled += (_, _) => UpdateTls();
        UpdateTls();
        var tunnel = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        tunnel.Items.Add(new ComboBoxItem { Content = "Tanpa tunnel — koneksi langsung", Tag = "" });
        foreach (var h in M.HostsShown) tunnel.Items.Add(new ComboBoxItem { Content = $"Lewat {h.Title()}", Tag = h.Id });
        tunnel.SelectedItem = tunnel.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == (c.SshHostId ?? "")) ?? tunnel.Items[0];
        var tunnelNote = Ui.Secondary("Host & port di atas dilihat dari sisi server SSH, biasanya 127.0.0.1.", 11.5, true);
        void UpdateNote() => tunnelNote.Visibility = string.IsNullOrEmpty((tunnel.SelectedItem as ComboBoxItem)?.Tag as string) ? Visibility.Collapsed : Visibility.Visible;
        tunnel.SelectionChanged += (_, _) => UpdateNote();
        UpdateNote();
        var result = new InfoBar { IsOpen = false, IsClosable = false };
        var testing = new ProgressRing { Width = 14, Height = 14, IsActive = false };

        ContentDialog? d = null;
        var groupCopies = string.IsNullOrEmpty(original.Id) ? (IReadOnlyList<DbConnection>)[] : M.CopiesOf(original);
        var memberCopy = !string.IsNullOrEmpty(original.Id) && M.IsMemberTeamRecord(original.TeamId);
        var (teamCard, isReadOnly, teamSel) = TeamUi.ScopePickerMulti(TeamRecordKind.Database, c.Id, c.TeamId, c.ProposedTeamId, c.StripSecrets, true,
            _ => d?.Hide(), M.WritableTeamIds(groupCopies, x => x.TeamId));

        DbConnection Current() => c with
        {
            Label = label.Text.Trim(), FilePath = file.Text.Trim(), Host = host.Text.Trim(),
            Port = (ushort)(double.IsNaN(port.Value) ? 0 : port.Value), Username = user.Text.Trim(),
            Password = pass.Password.Length == 0 ? null : pass.Password, Database = db.Text.Trim(), Tls = tls.IsOn,
            TlsVerify = verify.IsOn, TlsCaPem = string.IsNullOrWhiteSpace(ca.Text) ? null : ca.Text.Trim(),
            SshHostId = (tunnel.SelectedItem as ComboBoxItem)?.Tag is string s && s.Length > 0 ? s : null,
            TeamId = isReadOnly ? c.TeamId : teamSel.PrimaryTeamId,
            ProposedTeamId = isReadOnly ? c.ProposedTeamId : teamSel.PrimaryProposedTeamId,
            StripSecrets = isReadOnly ? c.StripSecrets : teamSel.StripSecrets,
        };

        var test = Ui.Secondary("Tes koneksi", G.Forward, async () =>
        {
            testing.IsActive = true;
            try
            {
                var x = Current();
                var s = await HostKeys.Connect("tunnel database", () => DbSession.Connect(x, M.SshTarget(x.SshHostId)));
                int n = 0;
                try { n = (await s.Tables()).Length; } catch { }
                result.Severity = InfoBarSeverity.Success;
                result.Message = $"Berhasil tersambung — {n} tabel/koleksi/key ditemukan";
            }
            catch (Exception e)
            {
                result.Severity = InfoBarSeverity.Warning;
                result.Message = Errors.Text(e);
            }
            result.IsOpen = true;
            testing.IsActive = false;
        });

        var col = Ui.Col(10, Ui.Row(10, EngineBadge(p, 30), Ui.Text(p.Name, 14, FontWeights.SemiBold)), teamCard, label);
        if (c.Engine == DbEngine.Sqlite) col.Children.Add(Ui.Columns("*,Auto", 8, file, pickFile));
        else
        {
            col.Children.Add(Ui.Columns("*,Auto", 8, host, port));
            if (c.Engine != DbEngine.Redis || true) col.Children.Add(Ui.Columns("*,*", 8, user, RevealGuard.Wrap(pass, "password database")));
            col.Children.Add(db);
            col.Children.Add(Ui.Card(Ui.Col(6, Ui.Text("Keamanan koneksi", 12, FontWeights.SemiBold), tls, tlsBox), 12, 10));
            col.Children.Add(Ui.Card(Ui.Col(6, Ui.Text("Tunnel SSH", 12, FontWeights.SemiBold), tunnel, tunnelNote), 12, 10));
            // Info "tanpa TLS" hanya relevan untuk koneksi langsung
            void UpdatePlain() => plain.Visibility = !tls.IsOn && string.IsNullOrEmpty((tunnel.SelectedItem as ComboBoxItem)?.Tag as string) ? Visibility.Visible : Visibility.Collapsed;
            tls.Toggled += (_, _) => UpdatePlain();
            tunnel.SelectionChanged += (_, _) => UpdatePlain();
            UpdatePlain();
            col.Children.Add(plain);
        }
        col.Children.Add(result);
        col.Children.Add(Ui.Row(8, test, testing));
        col.Width = 480;
        d = Ui.Dialog(string.IsNullOrEmpty(original.Id) ? "Koneksi baru" : "Edit koneksi", new ScrollViewer { Content = col, MaxHeight = 560 }, isReadOnly ? null : "Simpan & Buka");
        if (!isReadOnly) d.SecondaryButtonText = "Simpan";
        var r = await d.ShowAsync();
        if (r == ContentDialogResult.None) return;
        var saved = Current();
        if (saved.Label.Length == 0) saved = saved with { Label = saved.Title() };
        DbConnection? conn;
        if (isReadOnly || memberCopy)
        {
            // Salinan team sebagai anggota (isi kredensial sendiri): hanya salinan ini yang disimpan
            conn = M.Save(saved);
        }
        else
        {
            var strip = teamSel.StripSecrets;
            (conn, var teamCount) = M.SaveCopies(groupCopies, saved, teamSel.TeamIds, teamSel.TeamIds.Count == 0 ? teamSel.ProposedTeamIds : [],
                x => x.Id, x => x.TeamId, (sib, ed) => AppModel.CopyContent(sib, ed, original),
                (x, t, p, existing) => x with { Id = existing ? x.Id : "", TeamId = t, ProposedTeamId = p, StripSecrets = t != null && strip },
                M.Save, M.Delete);
            if (teamCount > 1) M.Flash($"Koneksi “{saved.Label}” dibagikan ke {teamCount} team");
        }
        if (r == ContentDialogResult.Primary && conn != null) await M.OpenDatabase(conn);
    }

    // MARK: Workspace

    private void RenderWorkspace()
    {
        var ws = _ws;
        if (ws == null) { RenderList(); return; }
        Children.Clear();
        var topBar = BuildConnectionTabBar();
        UIElement body;
        if (ws.State == DbWorkspace.Status.Connecting)
        {
            body = Ui.Col(12, new ProgressRing { IsActive = true, Width = 34, Height = 34 }, Ui.Secondary($"Menyambung ke {ws.Conn.Title()}…"))
                .With(c => { c.HorizontalAlignment = HorizontalAlignment.Center; c.VerticalAlignment = VerticalAlignment.Center; });
        }
        else if (ws.State == DbWorkspace.Status.Failed)
        {
            body = Ui.Col(12,
                Ui.Icon(G.Warning, 34, Theme.Brush(Theme.Orange)).With(i => i.HorizontalAlignment = HorizontalAlignment.Center),
                Ui.Text("Gagal tersambung", 18, FontWeights.Bold).With(t => t.HorizontalAlignment = HorizontalAlignment.Center),
                Ui.Secondary(ws.FailMessage ?? "", 13, true).With(t => { t.MaxWidth = 480; t.TextAlignment = TextAlignment.Center; t.HorizontalAlignment = HorizontalAlignment.Center; }),
                Ui.Row(8, Ui.Primary("Coba lagi", G.Refresh, () => _ = ws.Connect(M.SshTarget(ws.Conn.SshHostId))), Ui.Secondary("Tutup Tab", null, () => M.CloseDatabase(ws)))
                    .With(r => r.HorizontalAlignment = HorizontalAlignment.Center))
                .With(c => { c.HorizontalAlignment = HorizontalAlignment.Center; c.VerticalAlignment = VerticalAlignment.Center; });
        }
        else
        {
            var main = Main(ws);
            // Daftar database & tabel di kiri bisa disembunyikan (diingat antar sesi)
            body = Settings.Bool(Settings.DbShowTree, true) ? Ui.Columns("268,*", 0, Tree(ws), main) : Ui.Columns("*", 0, main);
        }
        Children.Add(topBar != null ? Ui.Rows("Auto,*", 0, topBar, body) : body);
    }

    private UIElement Tree(DbWorkspace ws)
    {
        var p = DbPreset.Find(ws.Conn);
        var head = Ui.Columns("Auto,*,Auto", 10, EngineBadge(p, 30), Ui.Col(1, Ui.Text(ws.Conn.Title(), 13, FontWeights.SemiBold), Ui.Text(p.Name, 10.5, fg: Theme.Text2)),
            Ui.IconBtn(G.Close, "Tutup koneksi", () => M.CloseDatabase(ws), size: 10));
        var list = Ui.Col(1);
        var search = new TextBox { PlaceholderText = "Cari tabel…", Text = _treeFilter };
        search.TextChanged += (_, _) => { _treeFilter = search.Text; RefreshTreeList(ws, list); };
        RefreshTreeList(ws, list);
        var root = Ui.Rows("Auto,Auto,*", 10, head, search, new ScrollViewer { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
        root.Padding = new Thickness(12);
        return new Border { Child = root, Background = Theme.Panel, BorderBrush = Theme.Ink(0.07), BorderThickness = new Thickness(0, 0, 1, 0) };
    }

    private void RefreshTreeList(DbWorkspace ws, StackPanel list)
    {
        list.Children.Clear();
        list.Children.Add(Ui.Caps("Database").With(t => t.Margin = new Thickness(8, 4, 0, 4)));
        foreach (var db in ws.UserDatabases) AddDbNode(ws, list, db);
        var sys = ws.SystemDbs;
        if (sys.Count > 0)
        {
            var sysHead = Ui.Plain(Ui.Row(6, Ui.Icon(ws.ShowSystem ? G.ChevronDown : G.ChevronRight, 9, Theme.Text3), Ui.Caps("Sistem"), Ui.Pill(sys.Count.ToString())),
                () => { ws.ShowSystem = !ws.ShowSystem; RefreshTreeList(ws, list); }, new Thickness(8, 8, 8, 4));
            sysHead.HorizontalAlignment = HorizontalAlignment.Stretch;
            list.Children.Add(sysHead);
            if (ws.ShowSystem) foreach (var db in sys) AddDbNode(ws, list, db);
        }
    }

    private void AddDbNode(DbWorkspace ws, StackPanel list, string db)
    {
        var expanded = ws.Expanded.Contains(db);
        var tables = ws.DbTables.TryGetValue(db, out var t) ? t : null;
        var filter = _treeFilter.Trim();
        var shownTables = tables?.Where(x => filter.Length == 0 || x.Name.Contains(filter, StringComparison.OrdinalIgnoreCase)).ToList();
        if (filter.Length > 0 && shownTables is { Count: 0 } && !db.Contains(filter, StringComparison.OrdinalIgnoreCase)) return;
        var selected = ws.SelectedDb == db && ws.SelectedTable == null;
        var chevron = Ui.IconBtn(expanded ? G.ChevronDown : G.ChevronRight, expanded ? "Tutup" : "Buka", () => _ = ws.Toggle(db), size: 9);
        chevron.Padding = new Thickness(4);
        var count = tables != null ? Ui.Text(tables.Length.ToString(), 10, FontWeights.SemiBold, Theme.Text2) : ws.LoadingDbs.Contains(db) ? (UIElement)new ProgressRing { Width = 10, Height = 10, IsActive = true } : null;
        var label = Ui.Plain(Ui.Columns("Auto,*,Auto", 7, Ui.Icon(G.Database, 12, Theme.Brush(selected ? Theme.Accent : "#F97316")),
            Ui.Text(db, 12.5, selected ? FontWeights.SemiBold : FontWeights.Normal), count), () => _ = ws.SelectDatabase(db), new Thickness(6, 5, 8, 5));
        label.HorizontalAlignment = HorizontalAlignment.Stretch;
        label.Background = selected ? Theme.Brush(Theme.Accent, 0.12) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        if (ws.ActiveDatabase == db) ToolTipService.SetToolTip(label, "Database aktif");
        list.Children.Add(Ui.Columns("Auto,*", 0, chevron, label));
        if (!expanded || shownTables == null) return;
        if (shownTables.Count == 0)
        {
            list.Children.Add(Ui.Text("Tidak ada tabel", 11, fg: Theme.Text3).With(x => x.Margin = new Thickness(40, 2, 0, 4)));
            return;
        }
        foreach (var table in shownTables.Take(800))
        {
            var sel = ws.SelectedDb == db && ws.SelectedTable?.Name == table.Name && ws.SelectedTable?.Schema == table.Schema;
            var row = Ui.Columns("Auto,*,Auto", 7, Ui.Icon(table.IsView ? G.Eye : G.Table, 11, sel ? Theme.AccentBrush : Theme.Text2),
                Ui.Text(table.Name, 12, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2),
                table.RowsText() is { } rt ? Ui.Text(rt, 10, fg: Theme.Text3) : null);
            var b = Ui.Plain(row, () =>
            {
                var ctrl = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
                _ = ctrl ? ws.OpenTableInNewTab(table, db) : ws.OpenTable(table, db);
            }, new Thickness(30, 4, 8, 4));
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            b.Background = sel ? Theme.Brush(Theme.Accent, 0.12) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            var tm = new MenuFlyout();
            var mNew = new MenuFlyoutItem { Text = "Buka di Tab Baru", Icon = new FontIcon { Glyph = G.Add } };
            mNew.Click += (_, _) => _ = ws.OpenTableInNewTab(table, db);
            tm.Items.Add(mNew);
            if (!table.IsView && ws.Conn.Engine.IsSql())
            {
                var mDdl = new MenuFlyoutItem { Text = "Lihat DDL…", Icon = new FontIcon { Glyph = G.Code } };
                mDdl.Click += (_, _) => _ = ShowDdl(ws, table);
                tm.Items.Add(mDdl);
            }
            b.ContextFlyout = tm;
            ToolTipService.SetToolTip(b, "Klik untuk buka · Ctrl+Klik atau klik kanan untuk Tab Baru");
            list.Children.Add(b);
        }
    }

    private UIElement Main(DbWorkspace ws)
    {
        // Breadcrumb
        var crumbs = Ui.Row(6, Ui.Plain(Ui.Row(6, Ui.Icon(G.Server, 11, Theme.Text2), Ui.Text("Server", 12.5, fg: Theme.Text2)), ws.ShowServer, new Thickness(4)));
        if (ws.SelectedDb is { } sdb)
        {
            crumbs.Children.Add(Ui.Icon(G.ChevronRight, 9, Theme.Text3));
            crumbs.Children.Add(Ui.Plain(Ui.Row(6, Ui.Icon(G.Database, 11, Theme.Brush("#F97316")), Ui.Text(sdb, 12.5, ws.SelectedTable == null ? FontWeights.SemiBold : FontWeights.Normal)),
                () => _ = ws.SelectDatabase(sdb), new Thickness(4)));
        }
        if (ws.SelectedTable is { } st)
        {
            crumbs.Children.Add(Ui.Icon(G.ChevronRight, 9, Theme.Text3));
            crumbs.Children.Add(Ui.Row(6, Ui.Icon(st.IsView ? G.Eye : G.Table, 11, Theme.AccentBrush), Ui.Text(st.Name, 12.5, FontWeights.SemiBold)));
        }
        var showTree = Settings.Bool(Settings.DbShowTree, true);
        var treeBtn = Ui.IconBtn(showTree ? "\uE89F" : "\uE8A0", showTree ? "Sembunyikan daftar tabel (Ctrl+Alt+S)" : "Tampilkan daftar tabel (Ctrl+Alt+S)", ToggleTree);
        var treeKey = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.S, Modifiers = Windows.System.VirtualKeyModifiers.Control | Windows.System.VirtualKeyModifiers.Menu };
        treeKey.Invoked += (_, e) => { e.Handled = true; ToggleTree(); };
        treeBtn.KeyboardAccelerators.Add(treeKey);
        treeBtn.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
        crumbs.Children.Insert(0, treeBtn);
        // Tombol tutup koneksi ada di kepala daftar tabel; saat daftar disembunyikan, tampilkan di sini
        if (!showTree) crumbs.Children.Insert(0, Ui.IconBtn(G.Back, "Tutup koneksi", () => M.CloseDatabase(ws)));
        var exportBtn = ws.ShownResult is { Columns.Length: > 0 } ? ExportMenu(ws) : null;
        var ddlBtn = ws.SelectedTable is { IsView: false } && ws.Conn.Engine.IsSql()
            ? Ui.Secondary("DDL", G.Code, () => _ = ShowDdl(ws)) : null;
        var actions = Ui.Row(6,
            ws.Running ? new ProgressRing { Width = 16, Height = 16, IsActive = true } : null,
            ws.Running && ws.CanCancel ? Ui.IconBtn(G.Close, "Batalkan kueri yang sedang berjalan", () => _ = ws.CancelAsync()) : null,
            Ui.IconBtn(G.Refresh, "Muat ulang", () => _ = ws.Refresh()),
            ddlBtn,
            exportBtn);
        var top = Ui.Columns("*,Auto", 8, crumbs, actions);

        // Lapis 2: Baris Sub-Tab (multi tabel & multi lembar SQL dalam 1 koneksi)
        var subRow = Ui.Row(4);
        foreach (var sub in ws.SubTabs)
        {
            var s = sub;
            var on = ws.ActiveSubTab == s;
            var glyph = s.IsSqlOnly ? G.Code : (s.SelectedTable != null ? (s.SelectedTable.IsView ? G.Eye : G.Table) : G.Database);
            var stBtn = Ui.Plain(Ui.Row(5, Ui.Icon(glyph, 11, on ? Theme.AccentBrush : Theme.Text2),
                Ui.Text(s.Title, 11.5, on ? FontWeights.SemiBold : FontWeights.Normal, on ? Theme.Text : Theme.Text2)),
                () => _ = ws.SwitchSubTab(s), new Thickness(8, 4, 4, 4));
            var sClose = ws.SubTabs.Count > 1 ? Ui.IconBtn(G.Close, "Tutup sub-tab", () => ws.CloseSubTab(s), size: 8.5).With(x => x.Padding = new Thickness(3, 1, 4, 1)) : null;
            subRow.Children.Add(new Border
            {
                Background = on ? Theme.Brush(Theme.Accent, 0.14) : Theme.Ink(0.04),
                BorderBrush = on ? Theme.Brush(Theme.Accent, 0.4) : Theme.Ink(0.06),
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(7),
                Child = sClose != null ? (UIElement)Ui.Row(1, stBtn, sClose) : stBtn,
            });
        }
        var newSqlTabBtn = Ui.Plain(Ui.Row(4, Ui.Icon(G.Add, 10, Theme.AccentBrush), Ui.Text("SQL", 11.5, FontWeights.SemiBold, Theme.AccentBrush)),
            () => ws.NewSqlTab(), new Thickness(8, 4, 8, 4));
        newSqlTabBtn.Background = Theme.Brush(Theme.Accent, 0.08);
        newSqlTabBtn.CornerRadius = new CornerRadius(7);
        ToolTipService.SetToolTip(newSqlTabBtn, "Buka lembar kueri SQL baru di tab terpisah");
        subRow.Children.Add(newSqlTabBtn);
        var subBar = new ScrollViewer
        {
            Content = subRow,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollMode = ScrollMode.Disabled,
        };

        // Tab mode dalam sub-tab (Ringkasan / Telusuri / Struktur / Cari / SQL / Diagram)
        var tabs = Ui.Row(4);
        foreach (var t in ws.AvailableTabs)
        {
            var on = ws.CurrentTab == t;
            var b = Ui.Plain(Ui.Row(7, Ui.Icon(DbWorkspace.TabGlyph(t), 12, on ? Theme.AccentBrush : Theme.Text2), Ui.Text(DbWorkspace.TabTitle(t), 13, on ? FontWeights.SemiBold : FontWeights.Normal, on ? Theme.Text : Theme.Text2)),
                () => _ = ws.SetTab(t), new Thickness(12, 7, 12, 7));
            if (on) { b.Background = Theme.Ink(0.08); }
            tabs.Children.Add(b);
        }

        UIElement content = ws.CurrentTab switch
        {
            DbWorkspace.Tab.Browse => Browse(ws),
            DbWorkspace.Tab.Structure => StructureView(ws),
            DbWorkspace.Tab.Search => SearchForm(ws),
            DbWorkspace.Tab.Sql => Sql(ws),
            DbWorkspace.Tab.Diagram => Diagram(ws),
            _ => ws.Conn.Engine == DbEngine.Redis
                ? RedisWorkspaceView(ws)
                : (ws.SelectedDb == null ? ServerOverview(ws) : DbOverview(ws)),
        };
        var error = ws.Error is { } e ? new InfoBar { Severity = InfoBarSeverity.Error, Message = e, IsOpen = true, IsClosable = true }.With(i => i.Closed += (_, _) => ws.Error = null) : null;
        var root = Ui.Rows("Auto,Auto,Auto,Auto,*", 8, top, subBar, tabs, error, content);
        root.Padding = new Thickness(20, 12, 20, 16);
        return root;
    }

    private static new UIElement Loading(DbWorkspace ws) => ws.Running
        ? new ProgressRing { IsActive = true, Width = 28, Height = 28, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
        : new Border();

    private UIElement Browse(DbWorkspace ws)
    {
        if (ws.Page is not { } page) return Loading(ws);
        var shown = (ulong)page.Rows.Length;
        var size = ws.PageSize;
        var total = ws.TotalRows;
        var id = new CultureInfo("id-ID");
        var range = shown == 0 ? "0 baris" : $"Baris {(ws.Offset + 1).ToString("N0", id)}–{(ws.Offset + shown).ToString("N0", id)}";
        var of = total is { } t ? $" dari {(ws.TotalIsEstimate ? "±" : "")}{t.ToString("N0", id)}" : "";
        var info = Ui.Row(6, Ui.Text(range + of, 12.5, FontWeights.Medium), Ui.Text($"· {page.ElapsedMs} ms", 12, fg: Theme.Text2));
        var sizeBox = new ComboBox { MinWidth = 140 };
        foreach (var n in new uint[] { 25, 50, 100, 250, 500 }) sizeBox.Items.Add(new ComboBoxItem { Content = $"{n} / halaman", Tag = n });
        sizeBox.SelectedItem = sizeBox.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (uint)i.Tag == size);
        sizeBox.SelectionChanged += (_, _) => { if (sizeBox.SelectedItem is ComboBoxItem { Tag: uint n } && n != ws.PageSize) _ = ws.SetPageSize(n); };
        var hasPrev = ws.Offset > 0;
        var hasNext = total is { } tt ? ws.Offset + shown < tt : shown == size;
        ulong lastOffset = total is { } t2 && t2 > 0 ? (t2 - 1) / size * size : ws.Offset;
        var pageNo = total is { } t3 ? $"{ws.Offset / size + 1} / {Math.Max(1, (t3 + size - 1) / size)}" : $"{ws.Offset / size + 1}";
        Button Nav(string g, string tip, bool en, Func<Task> a) => Ui.IconBtn(g, tip, () => _ = a()).With(b => b.IsEnabled = en);
        var pager = Ui.Row(2,
            Nav(G.First, "Halaman pertama", hasPrev, () => ws.GoToPage(0)),
            Nav(G.Prev, "Sebelumnya", hasPrev, () => ws.GoToPage(ws.Offset >= size ? ws.Offset - size : 0)),
            Ui.Text(pageNo, 12, fg: Theme.Text2).With(x => x.Margin = new Thickness(8, 0, 8, 0)),
            Nav(G.NextPage, "Berikutnya", hasNext, () => ws.GoToPage(ws.Offset + size)),
            Nav(G.Last, "Halaman terakhir", hasNext && total != null, () => ws.GoToPage(lastOffset)));
        var bar = Ui.Columns("*,Auto,Auto", 10, info, sizeBox, pager);
        UIElement grid = page.Rows.Length == 0 && page.Columns.Length > 0 && ws.IsFiltered
            ? Ui.Secondary("Tidak ada baris yang cocok", 13).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; })
            : new ResultGrid(page, ws.Offset, editableWs: ws);

        UIElement? stagingBar = null;
        if (ws.HasStagedChanges)
        {
            var previewBtn = Ui.Secondary("Pratinjau SQL", G.Code, () => _ = PreviewStagedSqlDialog(ws));
            var discardBtn = Ui.Secondary("Batalkan", G.Close, ws.DiscardStaged);
            var commitBtn = Ui.Primary("Simpan Perubahan (Ctrl+S)", G.Save, () => _ = CommitStaged(ws));
            var stagedParts = new List<string>();
            if (ws.StagedInserts.Count > 0) stagedParts.Add($"+{ws.StagedInserts.Count} baris baru");
            if (ws.StagedCells.Count > 0) stagedParts.Add($"{ws.StagedCells.Count} sel diedit");
            if (ws.StagedDeletes.Count > 0) stagedParts.Add($"{ws.StagedDeletes.Count} baris hapus");
            stagingBar = new Border
            {
                Background = Theme.Brush("#F59E0B", 0.14),
                BorderBrush = Theme.Brush("#F59E0B", 0.4),
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(10),
                Padding = new Thickness(12, 8, 12, 8),
                Child = Ui.Columns("*,Auto,Auto,Auto", 8,
                    Ui.Row(8, Ui.Icon(G.Edit, 13, Theme.Brush("#F59E0B")),
                        Ui.Text($"{string.Join(" · ", stagedParts)} (belum dieksekusi)", 12.5, FontWeights.SemiBold)),
                    previewBtn, discardBtn, commitBtn),
            };
        }

        if (!ws.Conn.Engine.IsSql()) return Ui.Rows("Auto,*", 10, bar, grid);
        var root = stagingBar != null
            ? Ui.Rows("Auto,Auto,Auto,*", 10, BrowseBar(ws), stagingBar, bar, grid)
            : Ui.Rows("Auto,Auto,*", 10, BrowseBar(ws), bar, grid);
        if (ws.HasStagedChanges)
        {
            var ctrlS = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.S, Modifiers = Windows.System.VirtualKeyModifiers.Control };
            ctrlS.Invoked += (ks, e) => { e.Handled = true; _ = CommitStaged(ws); };
            root.KeyboardAccelerators.Add(ctrlS);
            root.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
        }
        return root;
    }

    private async Task PreviewStagedSqlDialog(DbWorkspace ws)
    {
        var sqls = await ws.BuildStagedSqlAsync();
        var tb = new TextBox { IsReadOnly = true, AcceptsReturn = true, FontFamily = Theme.MonoFont, FontSize = 12, Height = 260, Width = 580 };
        tb.Text = string.Join("\r\n", sqls);
        UIElement body = tb;
        if (ws.StagedWithoutPk)
        {
            var warn = Ui.Text(ws.Dialect is SqlDialect.Other or SqlDialect.ClickHouse
                    ? "⚠ Tabel ini tidak punya primary key. Baris lain yang isinya sama persis bisa ikut terubah/terhapus."
                    : "⚠ Tabel ini tidak punya primary key. Tiap perubahan dibatasi satu baris, tetapi bila ada baris kembar, baris yang terkena bisa bukan yang Anda lihat.",
                12, fg: Theme.Brush("#F97316"), wrap: true);
            warn.MaxWidth = 580;
            body = Ui.Col(8, warn, tb);
        }
        var dlg = Ui.Dialog($"Pratinjau SQL ({sqls.Count} pernyataan)", body, "Eksekusi Sekarang", "Tutup");
        if (await dlg.ShowAsync() == ContentDialogResult.Primary) await CommitStaged(ws);
    }

    private async Task CommitStaged(DbWorkspace ws)
    {
        try
        {
            var n = await ws.CommitStagedAsync();
            if (n > 0) M.Flash($"{n} perubahan berhasil disimpan ke database");
        }
        catch (Exception e) { M.Flash("Gagal menyimpan perubahan: " + Errors.Text(e)); }
    }

    private void ToggleTree()
    {
        Settings.Set(Settings.DbShowTree, !Settings.Bool(Settings.DbShowTree, true));
        RenderWorkspace();
    }

    /// <summary>Cari cepat di semua kolom + keterangan filter aktif.</summary>
    private UIElement BrowseBar(DbWorkspace ws)
    {
        var box = new TextBox { PlaceholderText = "Cari di tabel ini (semua kolom) — Enter", Text = ws.QuickSearch, Width = 320 };
        box.TextChanged += (_, _) => ws.QuickSearch = box.Text;
        box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; _ = ws.SubmitQuickSearch(); } };
        var left = Ui.Row(10, box);
        if (ws.IsFiltered)
        {
            var summary = Ui.Text(ws.FilterSummary, 12.5, fg: Theme.Text2).With(t => { t.TextTrimming = TextTrimming.CharacterEllipsis; t.MaxWidth = 420; });
            left.Children.Add(Ui.Row(6, Ui.Icon(G.Filter, 12, Theme.AccentBrush), summary,
                Ui.Plain(Ui.Text("Hapus filter", 12.5, fg: Theme.AccentBrush), () => _ = ws.ClearFilters(), new Thickness(4))));
        }
        var perColumn = Ui.Plain(Ui.Row(6, Ui.Icon(G.Search, 12, Theme.Text2), Ui.Text("Cari per kolom", 12.5, fg: Theme.Text2)),
            () => _ = ws.SetTab(DbWorkspace.Tab.Search), new Thickness(6, 4, 6, 4));
        var importDataBtn = ws.SelectedTable is { IsView: false }
            ? Ui.Secondary("Impor CSV/JSON", G.Upload, () => _ = ImportTableDataDialog(ws)) : null;
        var addRowBtn = ws.SelectedTable is { IsView: false }
            ? Ui.Primary("Tambah Baris", G.Add, () => _ = InsertRowDialog(ws)) : null;
        return Ui.Columns("*,Auto,Auto,Auto", 8, left, perColumn, importDataBtn, addRowBtn);
    }

    /// <summary>Tab "Cari" ala phpMyAdmin: satu baris per kolom — operator & nilai — lalu Kirim.</summary>
    private UIElement SearchForm(DbWorkspace ws)
    {
        if (ws.SearchForm.Count == 0) return Loading(ws);
        const string cols = "170,120,170,*";
        var list = Ui.Col(0);
        list.Children.Add(Ui.Columns(cols, 12, Ui.Caps("Kolom"), Ui.Caps("Jenis"), Ui.Caps("Operator"), Ui.Caps("Nilai"))
            .With(g => g.Padding = new Thickness(14, 10, 14, 8)));
        var count = Ui.Text("", 12.5, fg: Theme.Text2);
        void UpdateCount()
        {
            var n = ws.SearchForm.Count(f => f.IsActive);
            count.Text = n == 0 ? "Belum ada syarat — Kirim menampilkan semua baris" : $"{n} syarat";
        }
        foreach (var f in ws.SearchForm)
        {
            var op = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
            foreach (var o in f.Ops) op.Items.Add(o);
            op.SelectedItem = f.Op;
            var value = Ui.Field(Placeholder(f), f.Value, mono: true);
            value.IsEnabled = f.NeedsValue;
            op.SelectionChanged += (_, _) =>
            {
                f.Op = op.SelectedItem as string ?? "=";
                value.IsEnabled = f.NeedsValue;
                value.PlaceholderText = Placeholder(f);
                UpdateCount();
            };
            value.TextChanged += (_, _) => { f.Value = value.Text; UpdateCount(); };
            value.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; _ = ws.SubmitSearch(); } };
            var row = Ui.Columns(cols, 12,
                Ui.Text(f.Column, 13, FontWeights.SemiBold).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                Ui.Text(f.Type, 12, fg: Theme.Text2).With(t => { t.FontFamily = Theme.MonoFont; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
                op, value);
            row.Padding = new Thickness(14, 5, 14, 5);
            list.Children.Add(new Border { Height = 1, Background = Theme.Ink(0.06) });
            list.Children.Add(row);
        }
        UpdateCount();
        var card = new Border { Child = list, Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(12) };
        var hint = Ui.Row(8, Ui.Icon(G.Search, 12, Theme.Text2), Ui.Secondary("Kueri dengan contoh — isi kolom yang ingin dicari, kosongkan sisanya. Wildcard: %", 12.5));
        var reset = Ui.Secondary("Reset", null, () => { foreach (var f in ws.SearchForm) f.Value = ""; RenderWorkspace(); });
        var send = Ui.Primary("Kirim", G.Search, () => _ = ws.SubmitSearch());
        var footer = Ui.Columns("*,Auto,Auto", 8, count, reset, send);
        return Ui.Rows("Auto,*,Auto", 12, hint, Ui.Scroll(card, 0), footer);
    }

    private static string Placeholder(DbWorkspace.SearchField f) => f.Op switch
    {
        "IN (...)" or "NOT IN (...)" => "nilai1, nilai2, …",
        "BETWEEN" or "NOT BETWEEN" => "awal, akhir",
        "LIKE" or "NOT LIKE" => "mis. abc%",
        _ => f.NeedsValue ? "" : "—",
    };

    private UIElement Sql(DbWorkspace ws)
    {
        var box = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, PlaceholderText = ws.Conn.Engine.Placeholder(),
            FontFamily = Theme.MonoFont, FontSize = 13, Height = 130, IsSpellCheckEnabled = false
        };
        box.Text = ws.Query;
        box.TextChanged += (_, _) => ws.Query = box.Text;
        string GetTargetSql() => box.SelectionLength > 0 ? box.SelectedText : box.Text;
        var run = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.Enter, Modifiers = Windows.System.VirtualKeyModifiers.Control };
        run.Invoked += (s, e) => { e.Handled = true; _ = RunSqlWithGuardAsync(ws, GetTargetSql()); };
        box.KeyboardAccelerators.Add(run);
        _sqlBox = box;
        var hist = new DropDownButton { Content = Ui.Row(6, Ui.Icon(G.History, 12), Ui.Text("Riwayat", 12.5)), IsEnabled = ws.History.Count > 0 };
        var hf = new MenuFlyout();
        foreach (var h in ws.History)
        {
            var i = new MenuFlyoutItem { Text = h.Length > 90 ? h[..90] + "…" : h };
            i.Click += (_, _) => { ws.Query = h; box.Text = h; };
            hf.Items.Add(i);
        }
        if (ws.History.Count > 0)
        {
            hf.Items.Add(new MenuFlyoutSeparator());
            var clr = new MenuFlyoutItem { Text = "Hapus riwayat koneksi ini", Icon = new FontIcon { Glyph = G.Delete } };
            clr.Click += (_, _) => { DbMetaStore.ClearHistory(ws.Conn.Id); RenderWorkspace(); };
            hf.Items.Add(clr);
        }
        hist.Flyout = hf;
        var fmtBtn = Ui.Secondary("Format", G.Sparkle, () => { var f = FormatSql(box.Text); ws.Query = f; box.Text = f; });

        // Autocomplete cepat: sisipkan nama tabel dari database aktif
        UIElement? tblMenuBtn = null;
        if (ws.SelectedDb is { } sdb && ws.DbTables.TryGetValue(sdb, out var sTbls) && sTbls.Length > 0)
        {
            var tf = new MenuFlyout();
            foreach (var tblItem in sTbls.Take(40))
            {
                var tn = tblItem.Name;
                var mi = new MenuFlyoutItem { Text = tn, Icon = new FontIcon { Glyph = G.Table } };
                mi.Click += (_, _) =>
                {
                    var pos = box.SelectionStart;
                    box.Text = box.Text.Insert(Math.Clamp(pos, 0, box.Text.Length), tn);
                    ws.Query = box.Text;
                    box.Focus(FocusState.Programmatic);
                };
                tf.Items.Add(mi);
            }
            var dbBtn = new DropDownButton { Content = Ui.Row(6, Ui.Icon(G.Table, 12), Ui.Text("Tabel", 12.5)), Flyout = tf };
            tblMenuBtn = dbBtn;
        }

        // Kueri Tersimpan (Saved Queries ala Navicat/TablePlus)
        var savedMap = DbWorkspace.LoadSavedQueries();
        var savedFlyout = new MenuFlyout();
        var saveCur = new MenuFlyoutItem { Text = "Simpan kueri saat ini…", Icon = new FontIcon { Glyph = G.Save } };
        saveCur.Click += async (_, _) =>
        {
            if (string.IsNullOrWhiteSpace(box.Text)) return;
            var nm = Ui.Field("Nama kueri (mis. Laporan Bulanan)");
            var dlg = Ui.Dialog("Simpan Kueri Favorit", nm, "Simpan");
            if (await dlg.ShowAsync() == ContentDialogResult.Primary && nm.Text.Trim().Length > 0)
            {
                DbWorkspace.SaveNamedQuery(nm.Text.Trim(), box.Text);
                M.Flash($"Kueri “{nm.Text.Trim()}” disimpan");
                RenderWorkspace();
            }
        };
        savedFlyout.Items.Add(saveCur);
        if (savedMap.Count > 0)
        {
            savedFlyout.Items.Add(new MenuFlyoutSeparator());
            foreach (var (qName, qSql) in savedMap.OrderBy(k => k.Key))
            {
                var sub = new MenuFlyoutSubItem { Text = qName, Icon = new FontIcon { Glyph = G.Code } };
                var mLoad = new MenuFlyoutItem { Text = "Muat ke editor", Icon = new FontIcon { Glyph = G.Play } };
                mLoad.Click += (_, _) => { ws.Query = qSql; box.Text = qSql; };
                var mDel = new MenuFlyoutItem { Text = "Hapus", Icon = new FontIcon { Glyph = G.Delete } };
                mDel.Click += (_, _) => { DbWorkspace.DeleteNamedQuery(qName); RenderWorkspace(); };
                sub.Items.Add(mLoad);
                sub.Items.Add(mDel);
                savedFlyout.Items.Add(sub);
            }
        }
        var savedBtn = new DropDownButton { Content = Ui.Row(6, Ui.Icon(G.Save, 12), Ui.Text($"Tersimpan ({savedMap.Count})", 12.5)), Flyout = savedFlyout };

        var importSqlBtn = Ui.Secondary("Impor .sql", G.Upload, async () =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            picker.FileTypeFilter.Add(".sql"); picker.FileTypeFilter.Add(".txt");
            var f = await picker.PickSingleFileAsync();
            if (f != null) { var txt = await File.ReadAllTextAsync(f.Path); ws.Query = txt; box.Text = txt.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n"); M.Flash($"Dimuat: {f.Name}"); }
        });
        var explainBtn = ws.Conn.Engine.IsSql()
            ? Ui.Secondary("Explain", G.Search, () => _ = ws.RunExplainAsync(GetTargetSql())).With(b => { b.IsEnabled = !ws.Running; ToolTipService.SetToolTip(b, "Analisis rencana eksekusi kueri (EXPLAIN / EXPLAIN ANALYZE)"); })
            : null;
        var runBtn = Ui.Primary("Jalankan", G.Play, () => _ = RunSqlWithGuardAsync(ws, GetTargetSql()));
        ToolTipService.SetToolTip(runBtn, "Ctrl+Enter · blok sebagian teks untuk menjalankan kueri terpilih saja");
        runBtn.IsEnabled = !ws.Running;
        // Saat kueri berjalan, tombol Jalankan diganti Batal (bila engine mendukung pembatalan)
        UIElement runOrCancel = ws.Running && ws.CanCancel
            ? Ui.Secondary("Batal", G.Close, () => _ = ws.CancelAsync()).With(b => ToolTipService.SetToolTip(b, "Hentikan kueri di server"))
            : runBtn;
        var activeRes = ws.ShowingExplain ? ws.ExplainResult : ws.Result;
        UIElement status = activeRes is { } r
            ? Ui.Row(6,
                ws.ShowingExplain ? Ui.Badge("EXPLAIN", Theme.Accent2) : null,
                Ui.Text(r.Columns.Length == 0 ? (r.Affected is { } a ? $"{a} baris terpengaruh" : "Selesai") : $"{r.Rows.Length:N0} baris" + (r.Truncated ? " (dipotong)" : ""), 12.5, FontWeights.Medium),
                Ui.Text($"· {r.ElapsedMs} ms", 12, fg: Theme.Text2))
            : Ui.Text("Tulis query lalu tekan Jalankan (blok sebagian teks untuk Run Selected)", 12, fg: Theme.Text2);
        var bar = Ui.Columns("*,Auto,Auto,Auto,Auto,Auto,Auto,Auto", 6, status, tblMenuBtn, savedBtn, importSqlBtn, fmtBtn, hist, explainBtn, runOrCancel);
        UIElement? explainWarn = ws.ShowingExplain && DbWorkspace.HasFullTableScan(ws.ExplainResult)
            ? new InfoBar
            {
                Severity = InfoBarSeverity.Warning,
                IsOpen = true,
                IsClosable = false,
                Title = "Terdeteksi Full Table Scan",
                Message = "Rencana eksekusi menunjukkan pemindaian penuh tabel (Seq Scan / ALL / SCAN). Pertimbangkan menambahkan indeks pada kolom filter/JOIN.",
            }
            : null;
        UIElement result = activeRes is { } res ? new ResultGrid(res) : new Border();
        return explainWarn != null
            ? Ui.Rows("Auto,Auto,Auto,*", 8, box, bar, explainWarn, result)
            : Ui.Rows("Auto,Auto,*", 10, box, bar, result);
    }

    private UIElement ServerOverview(DbWorkspace ws)
    {
        var head = Ui.Col(3, Ui.Text("Pilih database", 18, FontWeights.Bold), Ui.Secondary($"{ws.UserDatabases.Count} database pengguna · {ws.SystemDbs.Count} database sistem"));
        var rep = new ItemsRepeater
        {
            Layout = new UniformGridLayout { MinItemWidth = 200, MinItemHeight = 64, MinColumnSpacing = 10, MinRowSpacing = 10, ItemsStretch = UniformGridLayoutItemsStretch.Fill },
            ItemsSource = ws.UserDatabases.Concat(ws.ShowSystem ? ws.SystemDbs : []).Select((db, i) =>
            {
                var n = ws.DbTables.TryGetValue(db, out var t) ? $"{t.Length} tabel" : "";
                var b = Ui.Plain(Ui.Columns("Auto,*", 10, Ui.TintIcon(G.Database, "#F97316", 32, 13, 9), Ui.Col(1, Ui.Text(db, 13, FontWeights.SemiBold).With(t => { t.TextTrimming = TextTrimming.CharacterEllipsis; ToolTipService.SetToolTip(t, db); }), Ui.Text(n, 11, fg: Theme.Text2))),
                    () => _ = ws.SelectDatabase(db), new Thickness(12));
                b.Background = Theme.Card; b.BorderBrush = Theme.CardStroke; b.BorderThickness = new Thickness(1); b.CornerRadius = new CornerRadius(12);
                b.HorizontalAlignment = HorizontalAlignment.Stretch;
                Ui.StaggerIn(b, i);
                return (object)b;
            }).ToList()
        };
        return new ScrollViewer { Content = Ui.Col(16, head, rep) };
    }

    private UIElement DbOverview(DbWorkspace ws)
    {
        var db = ws.SelectedDb!;
        var tables = ws.DbTables.TryGetValue(db, out var t) ? t : null;
        if (tables == null) return Loading(ws);
        var totalRows = tables.Sum(x => (decimal)(x.Rows ?? 0));
        var totalSize = tables.Aggregate(0UL, (a, x) => a + (x.SizeBytes ?? 0));
        var id = new CultureInfo("id-ID");
        UIElement Stat(string label, string value, string glyph) => Ui.Card(Ui.Row(10, Ui.Icon(glyph, 16, Theme.AccentBrush), Ui.Col(1, Ui.Text(value, 16, FontWeights.Bold), Ui.Text(label, 11, fg: Theme.Text2))), 12, 12);
        var stats = Ui.Row(10, Stat("Tabel", tables.Count(x => !x.IsView).ToString(), G.Table), Stat("View", tables.Count(x => x.IsView).ToString(), G.Eye),
            Stat("Perkiraan baris", totalRows.ToString("N0", id), G.List), Stat("Ukuran", totalSize > 0 ? Ui.Bytes(totalSize) : "—", G.Database));
        var filter = new TextBox { PlaceholderText = "Filter tabel", Text = _overviewFilter, Width = 220 };
        var listHost = new Border();
        void RenderRows()
        {
            var f = _overviewFilter.Trim();
            var shown = tables.Where(x => f.Length == 0 || x.Name.Contains(f, StringComparison.OrdinalIgnoreCase)).ToList();
            var header = Ui.Columns("*,80,110,100", 10, Ui.Caps("Tabel"), Ui.Caps("Tipe"), Ui.Caps("Baris").With(x => x.HorizontalAlignment = HorizontalAlignment.Right), Ui.Caps("Ukuran").With(x => x.HorizontalAlignment = HorizontalAlignment.Right));
            header.Padding = new Thickness(12, 0, 12, 4);
            var rows = new ItemsRepeater
            {
                ItemsSource = Enumerable.Range(0, shown.Count).ToList(),
                ItemTemplate = new RowFactory(i =>
                {
                    var x = shown[i];
                    var row = Ui.Columns("*,80,110,100", 10,
                        Ui.Row(8, Ui.Icon(x.IsView ? G.Eye : G.Table, 12, Theme.Text2), Ui.Text(x.Name, 12.5, FontWeights.Medium)),
                        Ui.Text(x.IsView ? "View" : "Tabel", 11.5, fg: Theme.Text2),
                        Ui.Text(x.RowsText() ?? "—", 11.5, fg: Theme.Text2, mono: true).With(y => y.HorizontalAlignment = HorizontalAlignment.Right),
                        Ui.Text(x.SizeText() ?? "—", 11.5, fg: Theme.Text2, mono: true).With(y => y.HorizontalAlignment = HorizontalAlignment.Right));
                    var b = Ui.Plain(row, () => _ = ws.OpenTable(x, db), new Thickness(12, 7, 12, 7));
                    b.HorizontalAlignment = HorizontalAlignment.Stretch;
                    ToolTipService.SetToolTip(b, "Telusuri →");
                    return b;
                })
            };
            listHost.Child = shown.Count == 0
                ? Ui.Secondary(tables.Length == 0 ? "Database ini belum punya tabel" : "Tidak ada tabel yang cocok").With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.Margin = new Thickness(0, 40, 0, 0); })
                : Ui.Rows("Auto,*", 0, header, new ScrollViewer { Content = rows });
        }
        filter.TextChanged += (_, _) => { _overviewFilter = filter.Text; RenderRows(); };
        RenderRows();
        UIElement? dumpBtn = ws.Conn.Engine.IsSql()
            ? Ui.Secondary("SQL Dump Database (.sql)…", G.Download, async () =>
            {
                var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"{db}-dump-{DateTime.Now:yyyyMMdd}" };
                WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
                picker.FileTypeChoices.Add("SQL Dump", [".sql"]);
                var file = await picker.PickSaveFileAsync();
                if (file == null) return;
                M.Flash($"Menyiapkan SQL Dump untuk “{db}”…");
                DumpReport rep;
                try
                {
                    await using var writer = new StreamWriter(file.Path, false, new System.Text.UTF8Encoding(false)) { NewLine = "\n" };
                    rep = await ws.ExportDatabaseDumpAsync(writer, msg => M.Flash($"SQL Dump: {msg}"));
                }
                catch (Exception e) { M.Flash($"SQL Dump gagal: {Errors.Text(e)}"); return; }
                var summary = $"{rep.Tables} tabel, {rep.Rows:N0} baris disimpan ke {file.Name}.";
                if (rep.Failed.Count == 0 && rep.Unordered.Count == 0) { M.Flash($"SQL Dump selesai: {summary}"); return; }
                var detail = summary;
                if (rep.Failed.Count > 0)
                    detail += $"\n\nTIDAK LENGKAP — {rep.Failed.Count} tabel gagal dibaca:\n• " + string.Join("\n• ", rep.Failed);
                if (rep.Unordered.Count > 0)
                    detail += $"\n\nTabel tanpa primary key (dibaca per halaman tanpa urutan pasti; bila data berubah selama dump, baris bisa dobel/terlewat):\n• " + string.Join("\n• ", rep.Unordered);
                var box = new TextBox { Text = detail.Replace("\n", "\r\n"), IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, MaxHeight = 360, Width = 560 };
                ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
                await Ui.Dialog(rep.Failed.Count > 0 ? "SQL Dump tidak lengkap" : "SQL Dump selesai dengan catatan", box, null, "Tutup").ShowAsync();
            })
            : null;
        var card = Ui.Card(Ui.Rows("Auto,*", 10, Ui.Columns("*,Auto,Auto", 8, Ui.Text(db, 15, FontWeights.SemiBold), dumpBtn, filter), listHost), 12, 12);
        return Ui.Rows("Auto,*", 12, stats, card);
    }

    private UIElement Diagram(DbWorkspace ws)
    {
        if (ws.DiagramLoading || ws.DiagramSnapshot == null || ws.DiagramDb != ws.SelectedDb)
            return Ui.Col(10, new ProgressRing { IsActive = true, Width = 28, Height = 28 }, Ui.Secondary(ws.DiagramProgress ?? "Memuat skema, indeks & relasi tabel untuk diagram…"))
                .With(c => { c.HorizontalAlignment = HorizontalAlignment.Center; c.VerticalAlignment = VerticalAlignment.Center; });
        return new DbDiagramView(ws, ws.DiagramSnapshot);
    }

    private UIElement ExportMenu(DbWorkspace ws)
    {
        var b = new DropDownButton
        {
            Content = Ui.Row(6, Ui.Icon(G.Export, 13, Theme.Text), Ui.Text("Ekspor", 13, FontWeights.SemiBold)),
            Background = Theme.Ink(0.07), BorderBrush = Theme.Ink(0.08), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8), Padding = new Thickness(12, 6, 12, 7),
        };
        var f = new MenuFlyout();
        void Add(string t, string g, Func<Task> act) { var i = new MenuFlyoutItem { Text = t, Icon = new FontIcon { Glyph = g } }; i.Click += (_, _) => _ = act(); f.Items.Add(i); }
        Add("Ekspor CSV…", G.Table, () => ExportCsv(ws));
        Add("Ekspor JSON…", G.Code, () => ExportFile(ws, ".json", "JSON", r => DbWorkspace.ToJson(r)));
        Add("Ekspor SQL INSERT…", G.Database, () => ExportFile(ws, ".sql", "SQL", r => ws.ToSqlInserts(r, ws.SelectedTable?.Name ?? "tabel")));
        Add("Ekspor Markdown Table (.md)…", G.Document, () => ExportFile(ws, ".md", "Markdown", r => DbWorkspace.ToMarkdown(r)));
        f.Items.Add(new MenuFlyoutSeparator());
        Add("Salin sebagai Markdown Table", G.Copy, () => { if (ws.ShownResult is { } r) { Ui.CopyText(DbWorkspace.ToMarkdown(r)); M.Flash("Tabel Markdown disalin"); } return Task.CompletedTask; });
        Add("Salin sebagai TSV (Excel / Sheets)", G.Copy, () => { if (ws.ShownResult is { } r) { Ui.CopyText(DbWorkspace.ToTsv(r)); M.Flash("TSV disalin — siap paste ke Excel"); } return Task.CompletedTask; });
        Add("Salin sebagai JSON", G.Copy, () => { if (ws.ShownResult is { } r) { Ui.CopyText(DbWorkspace.ToJson(r)); M.Flash("JSON disalin"); } return Task.CompletedTask; });
        Add("Salin sebagai SQL INSERT", G.Copy, () => { if (ws.ShownResult is { } r) { Ui.CopyText(ws.ToSqlInserts(r, ws.SelectedTable?.Name ?? "tabel")); M.Flash("SQL INSERT disalin"); } return Task.CompletedTask; });
        b.Flyout = f;
        return b;
    }

    private async Task ExportFile(DbWorkspace ws, string ext, string label, Func<QueryResult, string> format)
    {
        if (ws.ShownResult is not { } r || r.Columns.Length == 0) return;
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = ws.SelectedTable?.Name ?? "hasil" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add(label, [ext]);
        var f = await picker.PickSaveFileAsync();
        if (f == null) return;
        await File.WriteAllTextAsync(f.Path, format(r), new System.Text.UTF8Encoding(false));
        M.Flash($"Disimpan ke {f.Name}");
    }

    private async Task ShowDdl(DbWorkspace ws, DbTable? tableOverride = null)
    {
        var t = tableOverride ?? ws.SelectedTable;
        if (t == null) return;
        try
        {
            var ddl = await ws.TableDdlAsync(t);
            var box = new TextBox { IsReadOnly = true, AcceptsReturn = true, FontFamily = Theme.MonoFont, FontSize = 12, Height = 320, Width = 580 };
            box.Text = ddl.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            var d = Ui.Dialog($"DDL — {t.Name}", box, "Salin DDL", "Tutup");
            if (await d.ShowAsync() == ContentDialogResult.Primary) { Ui.CopyText(ddl); M.Flash("DDL disalin"); }
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    /// <summary>Tambah baris baru ala Navicat/TablePlus dengan pratinjau SQL sebelum eksekusi.</summary>
    private async Task InsertRowDialog(DbWorkspace ws)
    {
        if (ws.SelectedTable is not { } t) return;
        if (ws.Structure == null) await ws.LoadStructure(t);
        if (ws.Structure is not { } st || st.Rows.Length == 0) { M.Flash("Struktur kolom tidak tersedia"); return; }

        var inputs = new List<(string Col, TextBox Box)>();
        var list = Ui.Col(8);
        foreach (var row in st.Rows)
        {
            var col = row.Length > 0 ? row[0] ?? "" : "";
            var typ = row.Length > 1 ? row[1] ?? "" : "";
            if (col.Length == 0) continue;
            var tb = Ui.Field($"{typ} (kosongkan = DEFAULT / NULL)", mono: true);
            inputs.Add((col, tb));
            list.Children.Add(Ui.Columns("160,*", 10, Ui.Text(col, 12.5, FontWeights.SemiBold), tb));
        }
        var preview = new TextBox { IsReadOnly = true, AcceptsReturn = true, FontFamily = Theme.MonoFont, FontSize = 11.5, Height = 70 };
        string BuildInsert()
        {
            var cols = new List<string>();
            var vals = new List<string>();
            foreach (var (c, b) in inputs)
            {
                if (string.IsNullOrEmpty(b.Text)) continue;
                cols.Add(ws.QuoteIdent(c));
                vals.Add(b.Text.Equals("NULL", StringComparison.OrdinalIgnoreCase) ? "NULL" : ws.SqlLiteral(b.Text));
            }
            var tbl = ws.QualTable(t.Schema, t.Name);
            return cols.Count == 0 ? $"-- Isi minimal satu kolom untuk INSERT ke {tbl}" : $"INSERT INTO {tbl} ({string.Join(", ", cols)}) VALUES ({string.Join(", ", vals)});";
        }
        foreach (var (_, b) in inputs) b.TextChanged += (_, _) => preview.Text = BuildInsert();
        preview.Text = BuildInsert();

        var content = Ui.Col(10, new ScrollViewer { Content = list, MaxHeight = 320 }, Ui.Caps("Pratinjau SQL"), preview);
        content.Width = 540;
        var d = Ui.Dialog($"Tambah Baris — {t.Name}", content, "Eksekusi INSERT");
        d.SecondaryButtonText = "+ Ke Staging (Hijau)";
        var res = await d.ShowAsync();
        if (res == ContentDialogResult.None) return;
        if (res == ContentDialogResult.Secondary)
        {
            var map = new Dictionary<string, string?>();
            foreach (var (c, b) in inputs)
            {
                if (string.IsNullOrEmpty(b.Text)) continue;
                map[c] = b.Text.Equals("NULL", StringComparison.OrdinalIgnoreCase) ? null : b.Text;
            }
            if (map.Count == 0) return;
            ws.StageInsertRow(map);
            M.Flash("Baris baru ditambahkan ke staging (hijau) — tekan Ctrl+S untuk menyimpan");
            return;
        }
        var sql = BuildInsert();
        if (sql.StartsWith("--")) return;
        try
        {
            await ws.ExecuteSqlDirectAsync(sql);
            M.Flash($"Baris berhasil ditambahkan ke {t.Name}");
            await ws.LoadPage(t);
        }
        catch (Exception e) { M.Flash("INSERT gagal: " + Errors.Text(e)); }
    }

    private static string FormatSql(string sql)
    {
        if (string.IsNullOrWhiteSpace(sql)) return sql;
        var s = System.Text.RegularExpressions.Regex.Replace(sql.Trim(), @"\s+", " ");
        foreach (var kw in new[] { "SELECT", "FROM", "WHERE", "INNER JOIN", "LEFT JOIN", "RIGHT JOIN", "JOIN", "GROUP BY", "ORDER BY", "HAVING", "LIMIT", "OFFSET", "VALUES", "SET" })
            s = System.Text.RegularExpressions.Regex.Replace(s, $@"\b{kw}\b", $"\n{kw}", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
        return s.TrimStart();
    }

    private async Task ExportCsv(DbWorkspace ws)
    {
        if (ws.ShownResult is not { } r || r.Columns.Length == 0) return;
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = (ws.SelectedTable?.Name ?? "hasil") };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add("CSV", [".csv"]);
        var f = await picker.PickSaveFileAsync();
        if (f == null) return;
        await File.WriteAllTextAsync(f.Path, DbWorkspace.ToCsv(r), new System.Text.UTF8Encoding(true));
        M.Flash($"Disimpan ke {f.Name}");
    }

    // MARK: Fitur Adopsi DBX — Guard SQL Destruktif, Struktur (Indexes+FK), Redis Workspace, Impor & Schema Diff

    private async Task RunSqlWithGuardAsync(DbWorkspace ws, string sql)
    {
        if (string.IsNullOrWhiteSpace(sql)) return;
        if (DbWorkspace.AnalyzeDestructiveSql(sql) is { } reason)
        {
            var preview = new TextBox { IsReadOnly = true, AcceptsReturn = true, FontFamily = Theme.MonoFont, FontSize = 12, MaxHeight = 140, Width = 480 };
            preview.Text = sql.Trim().Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            var warn = Ui.Col(10,
                new InfoBar { Severity = InfoBarSeverity.Warning, IsOpen = true, IsClosable = false, Title = "Konfirmasi Kueri Berbahaya", Message = reason },
                Ui.Secondary($"Target: {ws.Conn.Title()} ({ws.SelectedDb ?? ws.ActiveDatabase ?? "-"})", 12),
                preview);
            var dlg = Ui.Dialog("Peringatan Kueri Destruktif", warn, "Tetap Jalankan", "Batal");
            if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;
        }
        await ws.Run(sql);
    }

    private UIElement StructureView(DbWorkspace ws)
    {
        if (ws.Structure is not { } s) return Loading(ws);
        var col = Ui.Col(14,
            Ui.Col(6, Ui.Caps($"Kolom ({s.Rows.Length})"), new ResultGrid(s, 0, "Kunci").With(g => g.MaxHeight = 360)));

        if (ws.Indexes is { Columns.Length: > 0, Rows.Length: > 0 } idx)
            col.Children.Add(Ui.Col(6, Ui.Caps($"Indexes ({idx.Rows.Length})"), new ResultGrid(idx).With(g => g.MaxHeight = 220)));

        if (ws.TableForeignKeys is { Length: > 0 } fks)
        {
            var fkCols = new[] { "Constraint", "Tabel Asal", "Kolom Asal", "Tabel Tujuan", "Kolom Tujuan" };
            var fkRows = fks.Select(f => new string?[] { f.ConstraintName, f.FromTable, f.FromColumn, f.ToTable, f.ToColumn }).ToArray();
            col.Children.Add(Ui.Col(6, Ui.Caps($"Foreign Keys ({fks.Length})"), new ResultGrid(new QueryResult(fkCols, fkRows, null, 0, false)).With(g => g.MaxHeight = 200)));
        }
        return new ScrollViewer { Content = col, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    }

    private UIElement RedisWorkspaceView(DbWorkspace ws)
    {
        var patBox = new TextBox { PlaceholderText = "Pola key SCAN (mis. user:*, session:*, *)", Text = ws.RedisPattern, Width = 280, FontFamily = Theme.MonoFont };
        patBox.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; _ = ws.RedisScanAsync(patBox.Text); } };
        var scanBtn = Ui.Primary("SCAN", G.Search, () => _ = ws.RedisScanAsync(patBox.Text));
        var addKeyBtn = Ui.Secondary("+ Key Baru", G.Add, () => _ = RedisAddKeyDialog(ws));
        var topBar = Ui.Columns("Auto,Auto,*,Auto", 8, patBox, scanBtn, Ui.Text($"{ws.RedisKeys.Count} key ditemukan", 12, fg: Theme.Text2).With(t => t.VerticalAlignment = VerticalAlignment.Center), addKeyBtn);

        var keyList = Ui.Col(2);
        foreach (var k in ws.RedisKeys.Take(400))
        {
            var keyName = k;
            var sel = ws.SelectedRedisKey?.Key == keyName;
            var b = Ui.Plain(Ui.Row(6, Ui.Icon(G.Key, 11, sel ? Theme.AccentBrush : Theme.Text3),
                Ui.Text(keyName, 12, sel ? FontWeights.SemiBold : FontWeights.Normal, sel ? Theme.Text : Theme.Text2, mono: true).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis)),
                () => _ = ws.RedisInspectKeyAsync(keyName), new Thickness(8, 5, 8, 5));
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            b.Background = sel ? Theme.Brush(Theme.Accent, 0.14) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            keyList.Children.Add(b);
        }
        if (ws.RedisKeys.Count == 0)
            keyList.Children.Add(Ui.Secondary("Klik SCAN untuk memuat key dengan aman (non-blocking).", 12, true).With(t => t.Margin = new Thickness(8)));
        var leftCard = Ui.Card(new ScrollViewer { Content = keyList, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }, 10, 6);

        UIElement rightPanel;
        if (ws.SelectedRedisKey is { } info)
        {
            var typeColor = info.Type switch
            {
                "STRING" => "#3B82F6", "HASH" => "#8B5CF6", "LIST" => "#10B981", "SET" => "#F59E0B", "ZSET" => "#EC4899", _ => "#64748B",
            };
            var ttlBox = Ui.Field("TTL detik (-1 = permanen)", info.Ttl.ToString(), mono: true);
            ttlBox.Width = 140;
            var valBox = new TextBox
            {
                AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, FontSize = 12.5,
                IsReadOnly = info.Type != "STRING",
            };
            valBox.Text = info.FullValue.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            var saveBtn = info.Type == "STRING"
                ? Ui.Primary("Simpan", G.Save, async () =>
                {
                    long? ttl = long.TryParse(ttlBox.Text.Trim(), out var tv) ? tv : null;
                    await ws.RedisSetStringAsync(info.Key, valBox.Text.Replace("\r\n", "\n"), ttl);
                    M.Flash($"Key “{info.Key}” disimpan");
                })
                : null;
            var delBtn = Ui.Secondary("Hapus Key", G.Delete, async () =>
            {
                if (!await Ui.Confirm($"Hapus Redis key “{info.Key}”?", "Key akan langsung dihapus dari server Redis.")) return;
                await ws.RedisDeleteKeyAsync(info.Key);
                M.Flash($"Key “{info.Key}” dihapus");
            });
            var detailHead = Ui.Columns("Auto,*,Auto,Auto,Auto", 8,
                Ui.Badge(info.Type, typeColor),
                Ui.Text(info.Key, 13.5, FontWeights.SemiBold, mono: true).With(t => { t.VerticalAlignment = VerticalAlignment.Center; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
                ttlBox, saveBtn, delBtn);
            rightPanel = Ui.Card(Ui.Rows("Auto,*", 10, detailHead, valBox), 10, 12);
        }
        else
        {
            rightPanel = Ui.Card(Ui.Secondary("Pilih key di sebelah kiri untuk melihat tipe, TTL, dan isi nilai (JSON otomatis dirapikan).").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.VerticalAlignment = VerticalAlignment.Center; }), 10, 16);
        }

        return Ui.Rows("Auto,*", 10, topBar, Ui.Columns("300,*", 10, leftCard, rightPanel));
    }

    private async Task RedisAddKeyDialog(DbWorkspace ws)
    {
        var kBox = Ui.Field("Nama key (mis. app:config:mode)", mono: true);
        var vBox = new TextBox { PlaceholderText = "Nilai string / JSON…", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, Height = 120 };
        var ttlBox = Ui.Field("TTL detik (opsional, kosong = permanen)", mono: true);
        var col = Ui.Col(8, kBox, vBox, ttlBox);
        col.Width = 440;
        var dlg = Ui.Dialog("Tambah Redis Key (STRING)", col, "Simpan");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(kBox.Text)) return;
        long? ttl = long.TryParse(ttlBox.Text.Trim(), out var tv) ? tv : null;
        await ws.RedisSetStringAsync(kBox.Text.Trim(), vBox.Text.Replace("\r\n", "\n"), ttl);
        M.Flash($"Key “{kBox.Text.Trim()}” ditambahkan");
    }

    private async Task ScanLocalDbClientsDialog()
    {
        var found = DbConnectionImporter.ScanLocalClients();
        if (found.Count == 0)
        {
            M.Flash("Tidak ditemukan konfigurasi lokal TablePlus, DBeaver, atau DBX di PC ini — gunakan menu Impor file");
            return;
        }
        var checks = new List<(DbConnectionImporter.DiscoveredSource Src, CheckBox Cb)>();
        var list = Ui.Col(8, Ui.Secondary("Klien database berikut terdeteksi di PC ini. Centang sumber yang ingin diimpor ke Vault GoShell:", 12.5, true));
        foreach (var src in found)
        {
            var cb = new CheckBox { Content = $"{src.ToolName}  —  {src.FilePath}", IsChecked = true };
            checks.Add((src, cb));
            list.Children.Add(cb);
        }
        list.Width = 520;
        var dlg = Ui.Dialog("Pindai Otomatis Klien Database Lokal", list, "Impor Terpilih");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        int totalAdd = 0, totalSkip = 0, totalSsh = 0;
        foreach (var (src, cb) in checks.Where(x => x.Cb.IsChecked == true))
        {
            try
            {
                var parsed = DbConnectionImporter.ParseFile(src.FilePath, await File.ReadAllTextAsync(src.FilePath));
                var (a, s, ssh) = DbConnectionImporter.ImportToModel(M, parsed);
                totalAdd += a; totalSkip += s; totalSsh += ssh;
            }
            catch { }
        }
        M.Flash($"Impor selesai: {totalAdd} koneksi DB baru" + (totalSsh > 0 ? $", {totalSsh} host SSH tunnel" : "") + (totalSkip > 0 ? $" ({totalSkip} dilewati)" : ""));
    }

    private async Task ImportUriDialog()
    {
        var box = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 12, Height = 150, Width = 520,
            PlaceholderText = "Tempel 1 atau banyak Connection URI (atau baris .env):\npostgres://user:pass@10.10.1.5:5432/prod?sslmode=require\nDATABASE_URL=mysql://root:secret@127.0.0.1:3306/app\nredis://:pass@10.10.1.8:6379/0",
        };
        var dlg = Ui.Dialog("Impor dari Connection URI / .env", box, "Impor");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        var parsed = DbConnectionImporter.ParseUriLines(box.Text);
        if (parsed.Count == 0) { M.Flash("Tidak ada URI database yang valid terdeteksi"); return; }
        var (a, s, _) = DbConnectionImporter.ImportToModel(M, parsed);
        M.Flash($"Impor URI selesai: {a} koneksi DB ditambahkan" + (s > 0 ? $" ({s} duplikat dilewati)" : ""));
    }

    private async Task ImportDbFileDialog(string label, string[] extensions)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        foreach (var ext in extensions) picker.FileTypeFilter.Add(ext);
        picker.FileTypeFilter.Add("*");
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        try
        {
            var txt = await File.ReadAllTextAsync(file.Path);
            var parsed = DbConnectionImporter.ParseFile(file.Path, txt);
            if (parsed.Count == 0) { M.Flash($"Tidak ada profil koneksi ditemukan di {file.Name}"); return; }
            var (a, s, ssh) = DbConnectionImporter.ImportToModel(M, parsed);
            M.Flash($"Impor {label}: {a} koneksi DB baru" + (ssh > 0 ? $", {ssh} host SSH tunnel" : "") + (s > 0 ? $" ({s} dilewati)" : ""));
        }
        catch (Exception e) { M.Flash($"Gagal impor {label}: {Errors.Text(e)}"); }
    }

    private async Task ExportDbConnectionsDialog()
    {
        if (M.Databases.Length == 0) { M.Flash("Belum ada koneksi database untuk diekspor"); return; }
        var includePw = new CheckBox { Content = "Sertakan password (hati-hati: file JSON tidak terenkripsi)", IsChecked = false };
        var dlg = Ui.Dialog("Ekspor Daftar Koneksi Database (JSON)", Ui.Col(8, Ui.Secondary($"Mengekspor {M.Databases.Length} koneksi database ke format JSON yang kompatibel dengan GoShell & DBX.", 12.5, true), includePw), "Ekspor…");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"goshell-databases-{DateTime.Now:yyyyMMdd}" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add("JSON", [".json"]);
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        await File.WriteAllTextAsync(file.Path, DbConnectionImporter.ExportToJson(M.Databases, includePw.IsChecked == true), new System.Text.UTF8Encoding(false));
        M.Flash($"Daftar koneksi diekspor ke {file.Name}");
    }

    private async Task PreviewLocalDataFileDialog()
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        foreach (var e in new[] { ".csv", ".json", ".sqlite", ".sqlite3", ".db" }) picker.FileTypeFilter.Add(e);
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        var ext = Path.GetExtension(file.Path).ToLowerInvariant();
        if (ext is ".sqlite" or ".sqlite3" or ".db")
        {
            var tempConn = DbExt.Blank(DbPreset.ForEngine(DbEngine.Sqlite)) with { Label = file.Name, FilePath = file.Path };
            await M.OpenDatabase(tempConn, forceNewTab: true);
            return;
        }
        try
        {
            var txt = await File.ReadAllTextAsync(file.Path);
            var res = ext == ".json" ? DbWorkspace.ParseJsonToResult(txt) : DbWorkspace.ParseCsvToResult(txt);
            var grid = new ResultGrid(res) { Height = 440, Width = 780 };
            var copyMd = Ui.Secondary("Salin Markdown", G.Copy, () => { Ui.CopyText(DbWorkspace.ToMarkdown(res)); M.Flash("Tabel Markdown disalin"); });
            var info = Ui.Columns("*,Auto", 8, Ui.Secondary($"{res.Rows.Length:N0} baris · {res.Columns.Length} kolom · {file.Path}", 12), copyMd);
            var dlg = Ui.Dialog($"Pratinjau File — {file.Name}", Ui.Col(10, info, grid), null, "Tutup");
            dlg.Resources["ContentDialogMaxWidth"] = 860.0;
            await dlg.ShowAsync();
        }
        catch (Exception e) { M.Flash("Gagal pratinjau file: " + Errors.Text(e)); }
    }

    private async Task ImportTableDataDialog(DbWorkspace ws)
    {
        if (ws.SelectedTable is not { } t) return;
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeFilter.Add(".csv");
        picker.FileTypeFilter.Add(".json");
        var file = await picker.PickSingleFileAsync();
        if (file == null) return;
        try
        {
            var txt = await File.ReadAllTextAsync(file.Path);
            var parsed = Path.GetExtension(file.Path).Equals(".json", StringComparison.OrdinalIgnoreCase)
                ? DbWorkspace.ParseJsonToResult(txt)
                : DbWorkspace.ParseCsvToResult(txt);
            if (parsed.Columns.Length == 0 || parsed.Rows.Length == 0) { M.Flash("File tidak berisi baris data"); return; }

            var previewGrid = new ResultGrid(new QueryResult(parsed.Columns, parsed.Rows.Take(50).ToArray(), null, 0, parsed.Rows.Length > 50)) { Height = 300, Width = 660 };
            var col = Ui.Col(10,
                Ui.Secondary($"Akan menyisipkan {parsed.Rows.Length:N0} baris ({parsed.Columns.Length} kolom: {string.Join(", ", parsed.Columns)}) ke tabel “{t.Name}”.", 12.5, true),
                previewGrid);
            var dlg = Ui.Dialog($"Impor {file.Name} → {t.Name}", col, $"Impor {parsed.Rows.Length:N0} Baris");
            dlg.Resources["ContentDialogMaxWidth"] = 740.0;
            if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

            M.Flash($"Mengimpor {parsed.Rows.Length:N0} baris ke {t.Name}…");
            var n = await ws.ImportResultIntoTableAsync(t, parsed);
            M.Flash($"Berhasil mengimpor {n:N0} baris ke tabel “{t.Name}”");
        }
        catch (Exception e) { M.Flash("Impor data gagal: " + Errors.Text(e)); }
    }

    private sealed record DiffSide(string Label, DbWorkspace? Ws, SnapshotInfo? Snap)
    {
        public async Task<SchemaSnapshot> GetAsync() =>
            Ws != null ? await Ws.CaptureSchemaAsync() : SchemaSnapshotStore.Load(Snap!.Path);
    }

    /// <summary>
    /// Schema Diff: bandingkan dua sumber — tab database yang sedang terbuka ("live") maupun snapshot tersimpan —
    /// lalu susun draf SQL migrasi untuk sisi target (perintah DROP dikomentari).
    /// </summary>
    private async Task SchemaDiffDialog(List<DbWorkspace> sqlWorkspaces)
    {
        var srcBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        var dstBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        var summary = Ui.Secondary("Pilih Sumber (acuan) & Target, lalu klik Bandingkan.", 12, true);

        void Fill(int srcSel = 0, int dstSel = 1)
        {
            var sides = new List<DiffSide>();
            foreach (var w in sqlWorkspaces)
                sides.Add(new DiffSide($"● Live: {w.Conn.Title()} ({w.SelectedDb ?? w.ActiveDatabase ?? "-"})", w, null));
            foreach (var sn in SchemaSnapshotStore.List())
                sides.Add(new DiffSide($"📷 Snapshot: {sn.Title} · {sn.Tables} tabel", null, sn));
            foreach (var box in new[] { srcBox, dstBox })
            {
                box.Items.Clear();
                foreach (var sd in sides) box.Items.Add(new ComboBoxItem { Content = sd.Label, Tag = sd });
            }
            if (sides.Count > 0) srcBox.SelectedIndex = Math.Clamp(srcSel, 0, sides.Count - 1);
            if (sides.Count > 1) dstBox.SelectedIndex = Math.Clamp(dstSel, 0, sides.Count - 1);
            if (sides.Count < 2)
                summary.Text = "Perlu dua sumber: buka 2 tab database SQL, atau ambil snapshot dulu (tombol Snapshot di tab Diagram / menu Snapshot di sini).";
        }
        Fill();
        DiffSide? Sel(ComboBox b) => (b.SelectedItem as ComboBoxItem)?.Tag as DiffSide;

        var snapMenu = new MenuFlyout();
        void MI(string text, string glyph, Func<Task> act)
        {
            var mi = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
            mi.Click += async (_, _) => { try { await act(); } catch (Exception e) { summary.Text = Errors.Text(e); } };
            snapMenu.Items.Add(mi);
        }
        MI("Ambil snapshot dari Sumber (live)", G.History, async () =>
        {
            if (Sel(srcBox) is not { Ws: { } w }) { summary.Text = "Pilih tab database live sebagai Sumber untuk diambil snapshot-nya."; return; }
            summary.Text = "Mengambil snapshot…";
            var snap = await w.CaptureSchemaAsync();
            SchemaSnapshotStore.Save(snap, w.Conn.Id);
            Fill(srcBox.SelectedIndex, dstBox.SelectedIndex);
            summary.Text = $"Snapshot {snap.Database} ({snap.Tables.Count} tabel) disimpan.";
        });
        MI("Impor snapshot (.json)…", G.Upload, async () =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            picker.FileTypeFilter.Add(".json");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            if (await picker.PickSingleFileAsync() is not { } f) return;
            SchemaSnapshotStore.Import(f.Path);
            Fill(srcBox.SelectedIndex, dstBox.SelectedIndex);
            summary.Text = $"Snapshot {f.Name} diimpor.";
        });
        MI("Ekspor Sumber sebagai snapshot (.json)…", G.Download, async () =>
        {
            if (Sel(srcBox) is not { } sd) return;
            var snap = await sd.GetAsync();
            var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"snapshot-{snap.Database}-{snap.TakenAt:yyyyMMdd-HHmm}" };
            picker.FileTypeChoices.Add("Snapshot skema GoShell", [".json"]);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            if (await picker.PickSaveFileAsync() is not { } f) return;
            SchemaSnapshotStore.Export(snap, f.Path);
            summary.Text = $"Snapshot diekspor ke {f.Name} (struktur saja, tanpa data & kredensial).";
        });
        snapMenu.Items.Add(new MenuFlyoutSeparator());
        MI("Hapus snapshot Sumber", G.Delete, () =>
        {
            if (Sel(srcBox) is not { Snap: { } sn }) { summary.Text = "Pilih snapshot sebagai Sumber untuk dihapus."; return Task.CompletedTask; }
            SchemaSnapshotStore.Delete(sn.Path);
            Fill();
            summary.Text = "Snapshot dihapus.";
            return Task.CompletedTask;
        });
        var snapBtn = new DropDownButton
        {
            Content = Ui.Row(6, Ui.Icon(G.History, 13, Theme.Text), Ui.Text("Snapshot", 13, FontWeights.SemiBold)),
            Flyout = snapMenu,
            Background = Theme.Ink(0.07), BorderBrush = Theme.Ink(0.08), BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(8),
        };

        var diffList = Ui.Col(4);
        var sqlOut = new TextBox { IsReadOnly = true, AcceptsReturn = true, FontFamily = Theme.MonoFont, FontSize = 11.5, Height = 190 };
        var busy = new ProgressRing { Width = 16, Height = 16, IsActive = false };

        var swapBtn = Ui.IconBtn(G.Sync, "Tukar Sumber & Target", () =>
        {
            var (a, b) = (srcBox.SelectedIndex, dstBox.SelectedIndex);
            srcBox.SelectedIndex = b; dstBox.SelectedIndex = a;
        });
        var runDiffBtn = Ui.Primary("Bandingkan", G.Structure, async () =>
        {
            if (Sel(srcBox) is not { } s || Sel(dstBox) is not { } d) return;
            if (srcBox.SelectedIndex == dstBox.SelectedIndex) { summary.Text = "Pilih dua sumber yang berbeda."; return; }
            busy.IsActive = true;
            diffList.Children.Clear();
            summary.Text = "Membaca skema kedua sisi…";
            try
            {
                var src = await s.GetAsync();
                var dst = await d.GetAsync();
                var (diffs, migSql) = SchemaDiff.Compare(src, dst);
                int add = diffs.Count(x => x.Kind == "+"), chg = diffs.Count(x => x.Kind == "~"), del = diffs.Count(x => x.Kind == "-");
                summary.Text = diffs.Count == 0
                    ? "Skema identik — tidak ada perbedaan tabel, kolom, indeks, maupun relasi."
                    : $"{diffs.Count} perbedaan: {add} perlu ditambah, {chg} berubah, {del} hanya ada di target.";
                if (src.Warnings.Concat(dst.Warnings).Distinct().ToList() is { Count: > 0 } warn)
                    summary.Text += "  ⚠ " + string.Join(" ", warn.Take(2));
                foreach (var item in diffs.Take(300))
                {
                    var clr = item.Kind == "+" ? Theme.Green : item.Kind == "~" ? Theme.Orange : "#E5484D";
                    diffList.Children.Add(Ui.Columns("Auto,Auto,*", 8, Ui.Badge(item.Kind, clr), Ui.Text(item.Table, 12, FontWeights.SemiBold, mono: true),
                        Ui.Text(item.Detail, 12, fg: Theme.Text2).With(t => t.TextWrapping = TextWrapping.Wrap)));
                }
                if (diffs.Count > 300) diffList.Children.Add(Ui.Secondary($"… {diffs.Count - 300} perbedaan lainnya ada di draf SQL.", 11.5));
                sqlOut.Text = migSql.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            }
            catch (Exception e) { summary.Text = "Gagal membandingkan: " + Errors.Text(e); }
            busy.IsActive = false;
        });

        var body = Ui.Col(10,
            Ui.Columns("*,Auto,*", 8, Ui.Col(4, Ui.Caps("Sumber (acuan)"), srcBox), swapBtn.With(b => b.VerticalAlignment = VerticalAlignment.Bottom), Ui.Col(4, Ui.Caps("Target (disesuaikan)"), dstBox)),
            Ui.Columns("Auto,Auto,*,Auto", 8, runDiffBtn, busy, summary, snapBtn),
            new ScrollViewer { Content = diffList, MaxHeight = 200 },
            Ui.Caps("Draf SQL migrasi untuk Target (periksa dulu sebelum dijalankan)"),
            sqlOut);
        body.Width = 760;
        var dlg = Ui.Dialog("Schema Diff", body, "Salin SQL Migrasi", "Tutup");
        dlg.Resources["ContentDialogMaxWidth"] = 840.0;
        if (await dlg.ShowAsync() == ContentDialogResult.Primary && !string.IsNullOrWhiteSpace(sqlOut.Text))
        {
            Ui.CopyText(sqlOut.Text);
            M.Flash("Skrip SQL Migrasi disalin ke clipboard");
        }
    }
}
