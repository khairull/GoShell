using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace GoShell.Views;

/// <summary>Dasar halaman: render ulang saat kategori perubahan tertentu terjadi.</summary>
internal abstract class PageBase : Grid
{
    protected readonly AppModel M = App.Model;
    private readonly HashSet<string> _watch;
    private bool _subscribed;

    protected PageBase(params string[] watch)
    {
        _watch = [.. watch];
        Subscribe();
        Loaded += (_, _) => Subscribe();
        Unloaded += (_, _) => { if (_subscribed) { M.Changed -= OnChange; _subscribed = false; } };
    }

    private void Subscribe()
    {
        if (_subscribed) return;
        M.Changed += OnChange;
        _subscribed = true;
    }

    private void OnChange(string what) { if (_watch.Contains(what)) OnModelChanged(what); }

    protected virtual void OnModelChanged(string what) => Render();

    protected abstract void Render();
}

/// <summary>Jendela utama setelah vault terbuka: sidebar, strip tab, konten, inspector host.</summary>
internal sealed class ShellPage : Grid
{
    private readonly AppModel M = App.Model;
    private readonly Border _sidebar = new();
    private readonly Border _tabStrip = new() { Height = 44 };
    private readonly Grid _content = new();
    private readonly Grid _terminals = new();
    private readonly Border _inspector = new() { Width = 392 };
    private readonly Border _serverPanel = new() { Visibility = Visibility.Collapsed };
    private readonly Border _dictPanel = new() { Visibility = Visibility.Collapsed };
    /// <summary>Banner pembaruan Microsoft Store (Core/StoreUpdate.cs), di bawah strip tab.</summary>
    private readonly Border _updateBanner = new() { Visibility = Visibility.Collapsed };
    // AGEN-AI: bilah "tab ini diambil alih" + tombol Kembalikan ke agen (tanpa harus klik kanan tab)
    private readonly Border _agentBanner = new() { Visibility = Visibility.Collapsed };
    private string? _agentBannerKey;
    /// <summary>AGEN-AI: bagian tab yang berubah saat agen mulai/selesai menjalankan perintah (diperbarui di tempat).</summary>
    private sealed class AgentTabParts
    {
        public required Border Host;
        public required Button Chip;
        public required string BaseTip;
        public AgentHub.TabMark Shown;
    }
    private readonly Dictionary<Guid, AgentTabParts> _agentParts = [];
    private ProgressBar? _updateBar;
    private TextBlock? _updateDetail;
    private string? _updateKey;
    private CliDictionaryView? _dictView;
    private ServerStats? _shownStats;
    private readonly Border _toast = new()
    {
        HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom,
        Margin = new Thickness(0, 0, 0, 26), Padding = new Thickness(16, 9, 16, 10), CornerRadius = new CornerRadius(20),
        Visibility = Visibility.Collapsed, IsHitTestVisible = false
    };
    private readonly Action<string> _onChange;
    private Section? _shownSection;
    private bool _shownHome = true;
    private bool _compactTabTools;
    private int _shownAgents;

    public ShellPage()
    {
        M.SidebarToggleRequested += ToggleSidebar;
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SidebarCollapsed ? CollapsedWidth : ExpandedWidth) });
        ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        SetColumn(_sidebar, 0);
        // AGEN-AI: bilah ambil alih MENGAMBANG di atas terminal — bila ikut tata letak, ukuran terminal berubah dan ConPTY
        // menggambar ulang layar (gema pembungkus perintah agen yang disembunyikan ikut muncul)
        _agentBanner.HorizontalAlignment = HorizontalAlignment.Right;
        _agentBanner.VerticalAlignment = VerticalAlignment.Top;
        _agentBanner.Margin = new Thickness(0, 8, 22, 0);
        var body = new Grid { Children = { _content, _terminals, _serverPanel, _dictPanel, _agentBanner } };
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        SetColumnSpan(_content, 3);
        SetColumn(_serverPanel, 1);
        SetColumn(_dictPanel, 2);
        var main = Ui.Rows("Auto,Auto,*", 0, _tabStrip, _updateBanner, body);
        ContentArea = main;
        SetColumn(main, 1);
        SetColumn(_inspector, 2);
        Children.Add(_sidebar);
        Children.Add(main);
        Children.Add(_inspector);
        var toastLayer = new Grid { IsHitTestVisible = false, Children = { _toast } };
        SetColumnSpan(toastLayer, 3);
        Children.Add(toastLayer);

        _onChange = OnChange;
        M.Changed += _onChange;
        _tabStrip.SizeChanged += (_, e) =>
        {
            var compact = e.NewSize.Width < 780;
            if (compact != _compactTabTools) { _compactTabTools = compact; RenderTabs(); }
        };
        Retheme();
        SyncTerminals();
        StoreUpdate.Start(); // versi Store: cek pembaruan beberapa detik setelah shell tampil, lalu tiap 6 jam
    }

    /// <summary>Area konten (bilah tab + halaman/terminal, tanpa sidebar & inspector) untuk skrinsut "tampilan ini".</summary>
    public FrameworkElement ContentArea { get; private set; } = null!;

    public void Detach()
    {
        M.Changed -= _onChange;
        M.SidebarToggleRequested -= ToggleSidebar;
    }

    /// <summary>Gambar ulang semua bagian (mis. setelah ganti tema terang/gelap). View terminal tidak dibuat ulang.</summary>
    public void Retheme()
    {
        Background = Theme.Bg;
        _sidebar.Background = Theme.Panel;
        _sidebar.BorderBrush = Theme.Ink(0.06);
        _sidebar.BorderThickness = new Thickness(0, 0, 1, 0);
        _inspector.Background = Theme.Panel;
        _inspector.BorderBrush = Theme.Ink(0.07);
        _inspector.BorderThickness = new Thickness(1, 0, 0, 0);
        _toast.Background = Theme.Dark ? Theme.Brush("#1B222C", 0.97) : Theme.Brush("#FFFFFF", 0.98);
        _toast.BorderBrush = Theme.Ink(0.1);
        _toast.BorderThickness = new Thickness(1);
        _shownSection = null;
        RenderSidebar();
        RenderTabs();
        RenderContent();
        RenderInspector();
        RenderUpdateBanner(force: true);
        foreach (var s in M.Sessions) if (s.ThemeId == null) s.PushTheme();
    }

    private void OnChange(string what)
    {
        switch (what)
        {
            case "theme": Retheme(); break;
            case "nav": RenderSidebar(); RenderTabs(); RenderContent(); RenderServerPanel(); RenderDictionaryPanel(); break;
            case "data": case "sync": RenderSidebar(); RenderTabs(); break;
            case "sessions": SyncTerminals(); RenderTabs(); RenderContent(); if (AgentHub.Active().Count != _shownAgents) RenderSidebar(); M.SyncServerStats(); RenderServerPanel(); RenderDictionaryPanel(); break;
            case "pane": LayoutTerminals(); RenderTabs(); M.SyncServerStats(); RenderServerPanel(); break;
            case "serverinfo": RenderTabs(); RenderServerPanel(); break;
            case "dictionary": RenderTabs(); RenderDictionaryPanel(); break;
            case "session": RenderTabs(); break;
            case "agent": UpdateAgentMarks(); break;
            case "editing": RenderInspector(); break;
            case "toast": RenderToast(); break;
            case StoreUpdate.ChangedEvent: RenderUpdateBanner(); break;
            case "db": if (M.Section == Section.Database) { _shownSection = null; RenderContent(); } break;
        }
    }

    // MARK: Sidebar

    private const double ExpandedWidth = 236, CollapsedWidth = 68;
    private static bool SidebarCollapsed => Settings.Bool(Settings.SidebarCollapsed, false);

    /// <summary>Ciutkan / lebarkan menu kiri (Ctrl+Shift+B). Pilihan diingat.</summary>
    public void ToggleSidebar()
    {
        Settings.Set(Settings.SidebarCollapsed, !SidebarCollapsed);
        ColumnDefinitions[0].Width = new GridLength(SidebarCollapsed ? CollapsedWidth : ExpandedWidth);
        RenderSidebar();
    }

    private Button CollapseButton()
    {
        var b = Ui.IconBtn(SidebarCollapsed ? "\uE76C" : "\uE76B", SidebarCollapsed ? "Lebarkan menu (Ctrl+Shift+B)" : "Ciutkan menu (Ctrl+Shift+B)", ToggleSidebar, size: 11);
        return b;
    }

    /// <summary>ScrollViewer vertikal dengan clipping ketat agar item menu tidak pernah bertumpuk dengan footer/quickbar saat jendela kecil.</summary>
    private static ScrollViewer ClippedScroll(UIElement content, Thickness pad)
    {
        var sv = new ScrollViewer
        {
            Content = content,
            Padding = pad,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollMode = ScrollMode.Enabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Disabled,
        };
        sv.SizeChanged += (_, e) => sv.Clip = new RectangleGeometry
        {
            Rect = new Windows.Foundation.Rect(0, 0, Math.Max(0, e.NewSize.Width), Math.Max(0, e.NewSize.Height))
        };
        return sv;
    }

    private void RenderCollapsedSidebar()
    {
        var logo = new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Assets/logo.png")), Width = 30, Height = 30, HorizontalAlignment = HorizontalAlignment.Center };
        var header = Ui.Col(6, logo, CollapseButton().With(b => b.HorizontalAlignment = HorizontalAlignment.Center));
        header.Margin = new Thickness(0, 2, 0, 8);
        var list = Ui.Col(2);
        foreach (var s in SectionInfo.Main)
        {
            var selected = M.ActiveSessionId == null && M.Section == s;
            var icon = Ui.TintIcon(s.Glyph(), s.Tint());
            icon.HorizontalAlignment = HorizontalAlignment.Center;
            var n = Badge(s);
            var grid = new Grid { Children = { icon } };
            if (n > 0)
                grid.Children.Add(new Border
                {
                    Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(s.Tint()),
                    HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, -1, 6, 0)
                });
            var b = Ui.Plain(grid, () => M.Navigate(s), new Thickness(0, 5, 0, 5));
            b.Height = 34;
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            b.Background = selected ? Theme.Ink(0.09) : new SolidColorBrush(Colors.Transparent);
            b.CornerRadius = new CornerRadius(10);
            ToolTipService.SetToolTip(b, n > 0 ? $"{s.Title()} ({n})" : s.Title());
            list.Children.Add(b);
        }
        var scroll = ClippedScroll(list, new Thickness(10, 0, 10, 0));
        var avatar = Ui.Plain(Ui.Avatar(M.ProfileName, M.AccountEmail, 28).With(a => a.HorizontalAlignment = HorizontalAlignment.Center), () => M.Navigate(Section.Account), new Thickness(5));
        avatar.HorizontalAlignment = HorizontalAlignment.Center;
        avatar.Margin = new Thickness(0, 0, 0, 8);
        ToolTipService.SetToolTip(avatar, $"{M.ProfileName ?? M.AccountEmail ?? "Tanpa akun"} · {M.SyncStatusText}");
        var quick = QuickBar(vertical: true);
        quick.Margin = new Thickness(0, 6, 0, 4);
        _sidebar.Child = Ui.Rows("Auto,*,Auto,Auto", 0, header, scroll, quick, avatar);
    }

    /// <summary>
    /// Ikon cepat (gaya garis, warna mengikuti varian tema): Pengaturan, Sinkron, Kunci, Tentang.
    /// </summary>
    private Grid QuickBar(bool vertical)
    {
        Button Btn(string glyph, string tint, string tip, Action click)
        {
            var b = Ui.IconBtn(glyph, tip, click, Theme.Brush(tint), size: vertical ? 14 : 15);
            b.Width = vertical ? 38 : 40; b.Height = vertical ? 32 : 36;
            b.HorizontalAlignment = HorizontalAlignment.Center;
            b.BorderBrush = Theme.Brush(tint, 0.35);
            b.BorderThickness = new Thickness(1);
            b.CornerRadius = new CornerRadius(10);
            b.Background = Theme.Brush(tint, 0.08);
            b.Resources["ButtonBackgroundPointerOver"] = Theme.Brush(tint, 0.18);
            b.Resources["ButtonBackgroundPressed"] = Theme.Brush(tint, 0.26);
            return b;
        }
        var syncWarn = M.Sync is SyncKind.Failed or SyncKind.NeedsLogin or SyncKind.NeedsPassword;
        var buttons = new[]
        {
            Btn("\uE713", Theme.Accent3, "Pengaturan", () => M.Navigate(Section.Account)),
            Btn(G.Sync, syncWarn ? Theme.Orange : Theme.Accent2,
                M.AccountEmail == null ? "Sinkron — hubungkan GoCloud/Nextcloud atau Google Drive" : $"Sinkronkan sekarang ({M.SyncStatusText})",
                () => { if (M.AccountEmail == null || syncWarn) M.Navigate(Section.Account); else M.SyncNow(); }),
            Btn(G.Lock, Theme.Orange, "Kunci vault (Ctrl+Shift+L)", M.Lock),
            Btn(G.Info, Theme.Accent, "Tentang", () => _ = AboutDialog.Show()),
        };
        var g = new Grid { RowSpacing = vertical ? 4 : 6, ColumnSpacing = 6 };
        for (int i = 0; i < buttons.Length; i++)
        {
            if (vertical) { g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto }); Grid.SetRow(buttons[i], i); }
            else { g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) }); Grid.SetColumn(buttons[i], i); buttons[i].HorizontalAlignment = HorizontalAlignment.Stretch; buttons[i].Width = double.NaN; }
            g.Children.Add(buttons[i]);
        }
        if (vertical) g.HorizontalAlignment = HorizontalAlignment.Center;
        return g;
    }

    private void RenderSidebar()
    {
        _shownAgents = AgentHub.Active().Count; // AGEN-AI: lencana jumlah agen di menu Agen AI
        if (SidebarCollapsed) { RenderCollapsedSidebar(); return; }
        var logo = new Image { Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(new Uri("ms-appx:///Assets/logo.png")), Width = 34, Height = 34 };
        var version = new Border
        {
            Background = Theme.Brush(Theme.Accent, 0.14), CornerRadius = new CornerRadius(8), Padding = new Thickness(5, 0, 5, 1),
            Child = new TextBlock { Text = Config.Version, FontSize = 9.5, FontFamily = Theme.MonoFont, FontWeight = FontWeights.SemiBold, Foreground = Theme.AccentBrush }
        };
        var name = Ui.Col(1, Ui.Text("GoShell", 15, FontWeights.Bold), Ui.Row(5, Ui.Text("SSH Client", 10.5, fg: Theme.Text2), version));
        var header = Ui.Columns("Auto,*,Auto,Auto", 6, logo, name, AppearanceButton(), CollapseButton());
        header.Margin = new Thickness(16, 2, 10, 12);

        var list = Ui.Col(3);
        list.Children.Add(QuickBar(vertical: false).With(g => g.Margin = new Thickness(2, 0, 2, 10)));
        foreach (var s in SectionInfo.Main) list.Children.Add(SidebarRow(s));
        var scroll = ClippedScroll(list, new Thickness(10, 0, 10, 0));

        var bottom = Ui.Col(0);
        bottom.Children.Add(AccountFooter());

        _sidebar.Child = Ui.Rows("Auto,*,Auto", 0, header, scroll, bottom);
    }

    private int Badge(Section s) => s switch
    {
        // Hitungan kartu yang tampil (salinan identik dihitung satu)
        Section.Hosts => M.HostsShown.Length, Section.Keychain => M.KeysShown.Length, Section.Snippets => M.SnippetsShown.Length,
        Section.Forwarding => M.ForwardsShown.Length, Section.Database => M.DatabasesShown.Length,
        Section.Team => M.Teams.Sum(t => (int)t.PendingProposals) is var p && p > 0 ? p : M.Teams.Length,
        Section.Agent => AgentHub.Active().Count, // AGEN-AI: jumlah agen yang berjalan
        _ => 0,
    };

    private UIElement SidebarRow(Section s)
    {
        var selected = M.ActiveSessionId == null && M.Section == s;
        var icon = Ui.TintIcon(s.Glyph(), s.Tint());
        var title = Ui.Text(s.Title(), 13, selected ? FontWeights.SemiBold : FontWeights.Medium, selected ? Theme.Text : Theme.Text2);
        var n = Badge(s);
        UIElement? badge = n > 0 ? Ui.Pill(n.ToString()) : null;
        var row = Ui.Columns("Auto,*,Auto", 11, icon, title, badge);
        var bar = new Border { Width = 3, Height = 16, CornerRadius = new CornerRadius(2), Background = Theme.Brush(s.Tint()), HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(-8, 0, 0, 0), Visibility = selected ? Visibility.Visible : Visibility.Collapsed };
        var b = Ui.Plain(new Grid { Children = { row, bar } }, () => { M.Navigate(s); }, new Thickness(8, 6, 8, 6));
        b.Height = 38;
        b.HorizontalAlignment = HorizontalAlignment.Stretch;
        b.Background = selected ? Theme.Ink(0.09) : new SolidColorBrush(Colors.Transparent);
        b.CornerRadius = new CornerRadius(10);
        return b;
    }

    private Button AppearanceButton()
    {
        var glyph = M.Appearance switch { "light" => G.Sun, "system" => G.Contrast, _ => G.Moon };
        var b = Ui.IconBtn(glyph, "Tampilan", () => { });
        var f = new MenuFlyout();
        foreach (var (mode, title, g) in new[] { ("system", "Ikuti sistem", G.Contrast), ("light", "Terang", G.Sun), ("dark", "Gelap", G.Moon) })
        {
            var item = new ToggleMenuFlyoutItem { Text = title, IsChecked = M.Appearance == mode, Icon = new FontIcon { Glyph = g } };
            item.Click += (_, _) => M.SetAppearance(mode);
            f.Items.Add(item);
        }
        b.Flyout = f;
        return b;
    }

    private UIElement AccountFooter()
    {
        var avatar = Ui.Avatar(M.ProfileName, M.AccountEmail, 30);
        var failed = M.Sync is SyncKind.Failed or SyncKind.NeedsLogin or SyncKind.NeedsPassword;
        var status = Ui.Text(M.SyncStatusText, 11, fg: failed ? Theme.Brush(Theme.Orange) : Theme.Text2);
        var text = Ui.Col(1, Ui.Text(M.ProfileName ?? M.AccountEmail ?? "Tanpa akun", 12, FontWeights.Medium), status);
        var row = Ui.Columns("Auto,*", 10, avatar, text);
        var card = Ui.Plain(row, () => M.Navigate(Section.Account), new Thickness(12));
        card.Background = Theme.Ink(0.03);
        card.CornerRadius = new CornerRadius(10);
        card.Margin = new Thickness(10);
        card.HorizontalAlignment = HorizontalAlignment.Stretch;
        if (M.SyncError is { } err) ToolTipService.SetToolTip(card, err);
        return card;
    }

    private async System.Threading.Tasks.Task ConnectGoogle()
    {
        try { await M.SignInGoogle(); }
        catch (AuthCancelledException) { }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    // MARK: Strip tab

    private void RenderTabs()
    {
        _agentParts.Clear();
        RenderAgentBanner();
        var home = TabChip(M.ActiveSessionId == null, Ui.Icon(G.Apps, 13), M.ShowHome, null);
        ToolTipService.SetToolTip(home, "Daftar host (Ctrl+Shift+0)");
        var tabs = Ui.Row(6);
        // AGEN-AI: tab agen lalu tab server yang dikendalikannya diletakkan berurutan (tanpa bingkai kelompok)
        var agentGroups = AgentHub.Enabled ? AgentHub.Groups(M.Sessions) : [];
        var grouped = agentGroups.SelectMany(g => g.Tabs).ToHashSet();
        for (int i = 0; i < M.Sessions.Count; i++)
        {
            var s = M.Sessions[i];
            if (!grouped.Contains(s)) { tabs.Children.Add(SessionTab(s, i)); continue; }
            var g = agentGroups.FirstOrDefault(x => x.Tabs[0] == s);
            if (g.Ctx != null) foreach (var t in g.Tabs) tabs.Children.Add(SessionTab(t, M.Sessions.IndexOf(t)));
        }
        var tabScroll = new ScrollViewer
        {
            Content = tabs, HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Enabled, VerticalScrollMode = ScrollMode.Disabled
        };
        tabScroll.SizeChanged += (_, e) => tabScroll.Clip = new RectangleGeometry
        {
            Rect = new Windows.Foundation.Rect(0, 0, Math.Max(0, e.NewSize.Width), Math.Max(0, e.NewSize.Height))
        };
        var compact = _compactTabTools;
        var toolPad = compact ? new Thickness(7, 5, 7, 5) : new Thickness(10, 5, 10, 5);
        var right = Ui.Row(compact ? 3 : 6);
        if (M.ActiveSession is { IsLocal: false })
        {
            var on = M.ShowServerInfo;
            var infoContent = compact
                ? (UIElement)Ui.Icon("\uE9D9", 13, on ? Theme.AccentBrush : Theme.Text2)
                : Ui.Row(6, Ui.Icon("\uE9D9", 12, on ? Theme.AccentBrush : Theme.Text2), Ui.Text("Info server", 12, on ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal, on ? Theme.AccentBrush : Theme.Text2));
            var info = Ui.Plain(infoContent, () => M.ToggleServerInfo(), toolPad);
            if (on) info.Background = Theme.Brush(Theme.Accent, 0.14);
            ToolTipService.SetToolTip(info, "Info server — spesifikasi & grafik (Ctrl+Shift+I)");
            right.Children.Add(info);
        }
        if (M.ActiveSessionId != null)
        {
            // Broadcast / multi-exec: oranye saat aktif
            var bcContent = compact
                ? (UIElement)Ui.Icon("", 13, M.Broadcast ? Theme.Brush(Theme.Orange) : Theme.Text2)
                : Ui.Row(6, Ui.Icon("", 12, M.Broadcast ? Theme.Brush(Theme.Orange) : Theme.Text2),
                    Ui.Text(M.Broadcast ? "Broadcast AKTIF" : "Broadcast", 12, M.Broadcast ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
                        M.Broadcast ? Theme.Brush(Theme.Orange) : Theme.Text2));
            var bc = Ui.Plain(bcContent, () => _ = M.ToggleBroadcast(), toolPad);
            if (M.Broadcast) bc.Background = Theme.Brush(Theme.Orange, 0.16);
            ToolTipService.SetToolTip(bc, M.Broadcast ? "Broadcast AKTIF (klik untuk matikan)" : "Broadcast — kirim ketikan ke semua panel split / terminal tersambung");
            right.Children.Add(bc);
            right.Children.Add(AutocompleteMenu(compact));
            var activeHostId = M.ActiveSession?.IsLocal == false ? M.ActiveSession.Host.Id : null;
            // Host aktif bisa berupa salinan mana pun dari kartu host yang sama
            var activeHostIds = M.ActiveSession?.IsLocal == false && M.HostById(activeHostId) is { } ah ? M.CopiesOf(ah).Select(x => (string?)x.Id).ToList() : [activeHostId];
            var matchingSnippets = M.SnippetsShown.Where(s => M.CopiesOf(s).Any(c => activeHostIds.Any(hid => SnippetScopes.MatchesHost(c.Id, hid)))).ToList();
            if (matchingSnippets.Count > 0)
            {
                var sn = new DropDownButton
                {
                    Content = compact ? (UIElement)Ui.Icon(G.Code, 13) : Ui.Row(6, Ui.Icon(G.Code, 12), Ui.Text("Snippet", 12)),
                    Padding = compact ? new Thickness(6, 4, 6, 4) : new Thickness(8, 4, 8, 4),
                    Background = new SolidColorBrush(Colors.Transparent), BorderThickness = new Thickness(0)
                };
                var f = new MenuFlyout();
                var specific = matchingSnippets.Where(s => !SnippetScopes.IsGlobal(s.Id)).ToList();
                var global = matchingSnippets.Where(s => SnippetScopes.IsGlobal(s.Id)).ToList();
                foreach (var s in specific)
                {
                    var item = new MenuFlyoutItem { Text = $"★ {s.Label}", Icon = new FontIcon { Glyph = G.Server } };
                    item.Click += (_, _) => _ = SnippetsPage.RunInActiveAsync(s);
                    f.Items.Add(item);
                }
                if (specific.Count > 0 && global.Count > 0) f.Items.Add(new MenuFlyoutSeparator());
                foreach (var s in global)
                {
                    var item = new MenuFlyoutItem { Text = s.Label };
                    item.Click += (_, _) => _ = SnippetsPage.RunInActiveAsync(s);
                    f.Items.Add(item);
                }
                sn.Flyout = f;
                ToolTipService.SetToolTip(sn, "Snippet — jalankan perintah cepat di tab ini");
                right.Children.Add(sn);
            }
            // Akses cepat Kamus CLI & Shortcut di kanan atas terminal
            var dictOn = M.ShowDictionary;
            var dictContent = compact
                ? (UIElement)Ui.Icon("\uE82D", 13, dictOn ? Theme.AccentBrush : Theme.Text2)
                : Ui.Row(6,
                    Ui.Icon("\uE82D", 12, dictOn ? Theme.AccentBrush : Theme.Text2),
                    Ui.Text("Kamus", 12, dictOn ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal, dictOn ? Theme.AccentBrush : Theme.Text2));
            var dictBtn = Ui.Plain(dictContent, () => M.ToggleDictionary(), toolPad);
            if (dictOn) dictBtn.Background = Theme.Brush(Theme.Accent, 0.14);
            ToolTipService.SetToolTip(dictBtn, "Kamus cepat CLI & Shortcut Nano / Vim / Ubuntu (Ctrl+Shift+K)");
            right.Children.Add(dictBtn);
        }
        // Terminal lokal: klik = shell bawaan, panah = pilih shell (pilihan diingat)
        var add = new SplitButton { Content = Ui.Icon(G.Add, 12), Padding = new Thickness(8, 4, 8, 4), Height = 30 };
        add.Click += (_, _) => M.OpenLocalTerminal();
        var addMenu = new MenuFlyout();
        foreach (var sh in LocalShell.Available)
        {
            var it = new MenuFlyoutItem { Text = sh.Name + (sh.Id == LocalShell.Default.Id ? "  (bawaan)" : "") };
            it.Click += (_, _) => { Settings.Set(Settings.LocalShell, sh.Id); M.OpenLocalTerminal(sh); };
            addMenu.Items.Add(it);
        }
        addMenu.Items.Add(new MenuFlyoutSeparator());
        var telnet = new MenuFlyoutItem { Text = "Telnet…", Icon = new FontIcon { Glyph = G.Globe } };
        telnet.Click += (_, _) => _ = ConnectDialogs.Telnet();
        var serial = new MenuFlyoutItem { Text = "Serial (COM)…", Icon = new FontIcon { Glyph = "" } };
        serial.Click += (_, _) => _ = ConnectDialogs.Serial();
        addMenu.Items.Add(telnet);
        addMenu.Items.Add(serial);
        if (AgentHub.Enabled) // AGEN-AI: satu pintu ke halaman Agen AI (peluncuran, agen aktif, riwayat)
        {
            addMenu.Items.Add(new MenuFlyoutSeparator());
            var agentItem = new MenuFlyoutItem { Text = "Agen AI…", Icon = new FontIcon { Glyph = G.Robot } };
            agentItem.Click += (_, _) => M.Navigate(Section.Agent);
            addMenu.Items.Add(agentItem);
        }
        add.Flyout = addMenu;
        ToolTipService.SetToolTip(add, $"Terminal lokal — {LocalShell.Default.Name} (Ctrl+Shift+T)");
        var tabsAndAdd = Ui.Columns("*,Auto", 6, tabScroll, add);
        tabsAndAdd.HorizontalAlignment = HorizontalAlignment.Stretch;
        var strip = Ui.Columns("Auto,*,Auto", 6, home, tabsAndAdd, right);
        strip.Padding = new Thickness(10, 0, 10, 0);
        _tabStrip.Child = strip;
        _tabStrip.Background = Theme.Dark ? Theme.Brush("#0D1117") : Theme.Brush("#EEF1F5");
        _tabStrip.BorderBrush = Theme.Ink(0.07);
        _tabStrip.BorderThickness = new Thickness(0, 0, 0, 1);
    }

    private static Button TabChip(bool active, UIElement content, Action select, string? tip)
    {
        var b = Ui.Plain(content, select, new Thickness(10, 0, 10, 0));
        b.Height = 30;
        b.Background = active ? Theme.Ink(0.1) : new SolidColorBrush(Colors.Transparent);
        b.BorderBrush = active ? Theme.Ink(0.08) : new SolidColorBrush(Colors.Transparent);
        b.BorderThickness = new Thickness(1);
        if (tip != null) ToolTipService.SetToolTip(b, tip);
        return b;
    }

    private UIElement SessionTab(TerminalSession s, int index)
    {
        var active = M.ActiveSessionId == s.Id;
        var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4) };
        dot.Background = s.State switch
        {
            TerminalSession.Status.Connected => Theme.Brush(Theme.Green),
            TerminalSession.Status.Reconnecting => Theme.Brush(Theme.Orange),
            TerminalSession.Status.Connecting => Theme.Brush(s.Host.Color, 0.7),
            _ => Theme.Ink(0.3),
        };
        if (s.State is TerminalSession.Status.Connecting or TerminalSession.Status.Reconnecting && !s.IsLocal) Ui.Pulse(dot);
        var agentMark = AgentHub.Enabled ? AgentHub.Mark(s, M.Sessions) : null; // AGEN-AI
        // AGEN-AI: ikon agen bisa diklik (menu agen tanpa klik kanan); dibungkus Border agar bisa diganti di tempat
        Border? agentHost = agentMark is { } amh ? new Border { Child = AgentIcon(s, amh) } : null;
        UIElement mark = agentMark is { IsAgentTab: true } ? agentHost!
            : s.IsLocal ? Ui.Icon(G.Terminal, 11, active ? Theme.Text : Theme.Text2) : dot;
        if (M.Broadcast && M.ActiveSession is { } src && (s.Id == src.Id || M.BroadcastTargets(src).Contains(s)))
            mark = Ui.Row(4, mark, Ui.Icon("", 10, Theme.Brush(Theme.Orange)));
        // Penanda rekam sesi (merah) agar selalu terlihat bahwa output sedang disimpan ke file
        if (s.Recording) mark = Ui.Row(4, mark, new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush("#E5484D") }.With(b => ToolTipService.SetToolTip(b, $"Merekam ke {s.RecordingPath}")));
        var title = Ui.Text(agentMark?.Title ?? s.Title, 12, FontWeights.Medium, active ? Theme.Text : Theme.Text2).With(t => t.MaxWidth = 150);
        // AGEN-AI: tab server yang dikendalikan agen — penanda kecil sesudah judul (robot / tangan bila diambil alih)
        UIElement? agentTag = agentMark is { IsAgentTab: false } ? agentHost : null;
        var close = Ui.IconBtn(G.Close, "Tutup tab (Ctrl+Shift+W)", () => M.Close(s), size: 8);
        close.Padding = new Thickness(4);
        close.Opacity = active ? 1 : 0.5;
        var tip = s.Host.DisplayAddress(M.HideAddresses)
            + (string.IsNullOrEmpty(s.ReconnectInfo) ? "" : $"  ·  {s.ReconnectInfo}")
            + (index < 9 ? $"  ·  Ctrl+Shift+{index + 1}" : "");
        if (s.IsLocal) tip = s.Local!.Name + (index < 9 ? $"  ·  Ctrl+Shift+{index + 1}" : "");
        var baseTip = tip;
        if (agentMark is { } am2) tip = am2.Tip + "\n" + tip;
        var chip = TabChip(active, Ui.Row(7, mark, title, agentTag, close), () => M.Activate(s), tip);
        if (agentMark is { } am4) _agentParts[s.Id] = new AgentTabParts { Host = agentHost!, Chip = chip, BaseTip = baseTip, Shown = am4 };
        if (agentMark is { } am3) { chip.BorderBrush = Theme.Brush(am3.Color, active ? 0.9 : 0.6); chip.BorderThickness = new Thickness(0, 0, 0, 2); } // AGEN-AI: garis bawah warna agen
        var menu = new MenuFlyout();
        void Item(string t, Action a) { var i = new MenuFlyoutItem { Text = t }; i.Click += (_, _) => a(); menu.Items.Add(i); }
        Item(s.IsLocal ? "Buka ulang" : s.State == TerminalSession.Status.Reconnecting ? "Sambung ulang sekarang" : "Sambung ulang", s.Reconnect);
        if (s.State == TerminalSession.Status.Reconnecting)
            Item("Batalkan sambung ulang otomatis", s.CancelAutoReconnect);
        Item(s.Recording ? "Hentikan rekam sesi" : "Rekam sesi ke file", () => { if (s.Recording) s.StopRecording(); else s.StartRecording(); });
        // Split pane: tampilkan sesi lain di samping sesi ini
        var others = M.Sessions.Where(o => o.Id != s.Id && !(M.InSplit(s) && M.InSplit(o))).ToList();
        if (others.Count > 0)
        {
            var sub = new MenuFlyoutSubItem { Text = "Split dengan…", Icon = new FontIcon { Glyph = G.Grid } };
            foreach (var o in others)
            {
                var it = new MenuFlyoutItem { Text = o.Title };
                it.Click += (_, _) => M.SplitWith(s, o);
                sub.Items.Add(it);
            }
            menu.Items.Add(sub);
        }
        if (M.InSplit(s))
        {
            Item(M.SplitSideBySide ? "Susun atas-bawah" : "Susun berdampingan", M.ToggleSplitOrientation);
            Item("Keluarkan dari split", () => M.Unsplit(s));
            Item("Tutup semua split", M.ClearSplit);
        }
        Item("Duplikat tab", () => { if (s.Local is { } l) M.OpenLocalTerminal(l); else M.Connect([s.Host.Id]); });
        if (!s.IsLocal)
        {
            Item(s.Cwd != null ? $"Buka SFTP di {s.Cwd}" : "Buka SFTP", () => _ = M.OpenSftpHere(s));
            Item("Upload file ke folder terminal…", () => _ = TerminalTransfer.Upload(s));
            Item("Download dari folder terminal…", () => _ = TerminalTransfer.Download(s));
        }
        // AGEN-AI: kendali manusia atas agen (menu yang sama dengan klik ikon agen di tab)
        if (s.Agent != null || AgentHub.AgentOf(s) != null)
        {
            menu.Items.Add(new MenuFlyoutSeparator());
            AddAgentItems(menu, s);
        }
        menu.Items.Add(new MenuFlyoutSeparator());
        Item("Tutup", () => M.Close(s));
        // Isi menu agen dibaca saat dibuka, jadi tetap benar walau status agen berubah tanpa render ulang tab
        menu.Opening += (_, _) =>
        {
            for (var i = menu.Items.Count - 1; i >= 0; i--) if (menu.Items[i].Tag as string == "agent") menu.Items.RemoveAt(i);
            var tmp = new MenuFlyout();
            AddAgentItems(tmp, s);
            var at = menu.Items.IndexOf(menu.Items.OfType<MenuFlyoutItem>().Last(i => i.Text == "Tutup")) - 1;
            foreach (var it in tmp.Items.ToList()) { tmp.Items.Remove(it); menu.Items.Insert(at++, it); }
        };
        chip.ContextFlyout = menu;
        return chip;
    }

    /// <summary>AGEN-AI: item menu kendali agen untuk tab server yang dikendalikan agen atau tab agen itu sendiri.</summary>
    private void AddAgentItems(MenuFlyout menu, TerminalSession s)
    {
        void Item(string t, string glyph, Action a)
        {
            var i = new MenuFlyoutItem { Text = t, Tag = "agent", Icon = new FontIcon { Glyph = glyph } };
            i.Click += (_, _) => a();
            menu.Items.Add(i);
        }
        if (s.Agent is { } st)
        {
            if (st.TakenOver) Item("Kembalikan ke agen", G.Robot, () => AgentHub.GiveBack(s));
            else if (st.Current != null) Item("Batalkan perintah agen (Ctrl+C)", G.Stop, () => AgentHub.Interrupt(s));
            Item($"Hentikan agen {st.Owner.Label}", G.Close, () => AgentHub.Stop(st.Owner));
        }
        else if (AgentHub.AgentOf(s) is { } ctx)
        {
            foreach (var t in M.Sessions.Where(t => t.Agent?.Owner == ctx && t.Agent.TakenOver).ToList())
                Item($"Kembalikan {t.Title} ke agen", G.Robot, () => AgentHub.GiveBack(t));
            Item($"Hentikan agen {ctx.Label} (cabut akses ke server)", G.Close, () => AgentHub.Stop(ctx));
        }
    }

    /// <summary>AGEN-AI: ikon agen di tab — tombol kecil yang membuka menu agen (alternatif klik kanan).</summary>
    private Button AgentIcon(TerminalSession s, AgentHub.TabMark m)
    {
        var glyph = m.IsAgentTab ? G.Robot : m.TakenOver ? G.Person : G.Robot;
        var icon = Ui.Icon(glyph, m.IsAgentTab ? 12 : 10, Theme.Brush(m.TakenOver ? Theme.Orange : m.Color));
        if (m.Busy) Ui.Pulse(icon);
        var b = new Button
        {
            Content = icon, Background = new SolidColorBrush(Colors.Transparent), BorderThickness = new Thickness(0),
            Padding = new Thickness(3), CornerRadius = new CornerRadius(5), MinWidth = 0, MinHeight = 0, VerticalAlignment = VerticalAlignment.Center,
        };
        b.Resources["ButtonBackgroundPointerOver"] = Theme.Ink(0.12);
        b.Resources["ButtonBackgroundPressed"] = Theme.Ink(0.18);
        ToolTipService.SetToolTip(b, "Menu agen: " + (m.TakenOver ? "kembalikan ke agen, hentikan agen" : m.Busy ? "batalkan perintah, hentikan agen" : "hentikan agen"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, "Menu agen");
        b.Click += (_, _) =>
        {
            var menu = new MenuFlyout();
            AddAgentItems(menu, s);
            if (menu.Items.Count > 0) menu.ShowAt(b);
        };
        return b;
    }

    /// <summary>
    /// AGEN-AI: agen mulai/selesai menjalankan perintah — perbarui ikon & tooltip tab di tempat. Baris tab TIDAK digambar
    /// ulang (dulu: tab berkedip dan menu klik kanan yang sedang terbuka tertutup setiap perintah agen).
    /// </summary>
    private void UpdateAgentMarks()
    {
        foreach (var s in M.Sessions)
        {
            var m = AgentHub.Enabled ? AgentHub.Mark(s, M.Sessions) : null;
            _agentParts.TryGetValue(s.Id, out var parts);
            if ((m == null) != (parts == null) || (m is { } mm && parts != null && (mm.IsAgentTab != parts.Shown.IsAgentTab || mm.Title != parts.Shown.Title)))
            {
                RenderTabs(); // struktur berubah (tab baru dikendalikan/dilepas agen): render penuh
                return;
            }
            if (m is not { } mk || parts == null) continue;
            if (mk.Busy != parts.Shown.Busy || mk.TakenOver != parts.Shown.TakenOver || mk.Color != parts.Shown.Color)
                parts.Host.Child = AgentIcon(s, mk); // ikon baru hanya saat status berubah (animasi denyut tidak diulang)
            if (mk.Tip != parts.Shown.Tip) ToolTipService.SetToolTip(parts.Chip, mk.Tip + "\n" + parts.BaseTip);
            parts.Shown = mk;
        }
        RenderAgentBanner();
    }

    /// <summary>AGEN-AI: bilah di atas terminal saat tab aktif (atau panel split) sedang diambil alih dari agen.</summary>
    private void RenderAgentBanner()
    {
        var taken = M.VisiblePanes.Where(p => p.Agent is { TakenOver: true }).ToList();
        if (taken.Count == 0 && M.ActiveSession is { Agent.TakenOver: true } a) taken.Add(a);
        if (M.ActiveSessionId == null) taken.Clear();
        var key = string.Join("|", taken.Select(t => t.Id));
        if (key == _agentBannerKey) return;
        _agentBannerKey = key;
        if (taken.Count == 0) { _agentBanner.Child = null; _agentBanner.Visibility = Visibility.Collapsed; return; }
        var row = Ui.Row(10);
        row.Children.Add(Ui.Icon(G.Person, 13, Theme.Brush(Theme.Orange)));
        var who = taken.Count == 1 ? $"Diambil alih dari agen {taken[0].Agent!.Owner.Label}" : $"{taken.Count} tab diambil alih dari agen";
        var label = Ui.Text(who, 12.5, fg: Theme.Text).With(t => t.VerticalAlignment = VerticalAlignment.Center);
        ToolTipService.SetToolTip(label, "Agen tidak mengetik di tab ini sampai dikembalikan.");
        row.Children.Add(label);
        foreach (var t in taken)
            row.Children.Add(Ui.Secondary(taken.Count == 1 ? "Kembalikan ke agen" : $"Kembalikan {t.Title}", G.Robot, () => AgentHub.GiveBack(t)));
        _agentBanner.Child = row;
        _agentBanner.Padding = new Thickness(14, 6, 8, 6);
        _agentBanner.CornerRadius = new CornerRadius(10);
        _agentBanner.Background = Theme.Brush(Theme.Dark ? "#2A1F14" : "#FFF4E8"); // padat: terminal di bawahnya tidak tembus
        _agentBanner.BorderBrush = Theme.Brush(Theme.Orange, 0.6);
        _agentBanner.BorderThickness = new Thickness(1);
        _agentBanner.Visibility = Visibility.Visible;
    }

    private static string LevelName(string id) => id switch { "off" => "mati", "full" => "lengkap", _ => "ringan" };

    private UIElement AutocompleteMenu(bool compact = false)
    {
        var on = Settings.Bool(Settings.Autocomplete, !Settings.Bool(Settings.LinuxMode, true));
        var b = new DropDownButton
        {
            Content = compact
                ? (UIElement)Ui.Icon(on ? "" : "", 13, on ? Theme.AccentBrush : Theme.Text2)
                : Ui.Row(6, Ui.Icon(on ? "" : "", 12, on ? Theme.AccentBrush : Theme.Text2), Ui.Text("Autocomplete", 12, fg: on ? Theme.AccentBrush : Theme.Text2)),
            Padding = compact ? new Thickness(6, 4, 6, 4) : new Thickness(8, 4, 8, 4),
            Background = new SolidColorBrush(Colors.Transparent), BorderThickness = new Thickness(0)
        };
        var f = new MenuFlyout();
        var toggle = new ToggleMenuFlyoutItem { Text = "Saran perintah saat mengetik", IsChecked = on };
        toggle.Click += (_, _) => { Settings.Set(Settings.Autocomplete, toggle.IsChecked); M.PushAutocompleteConfig(); RenderTabs(); };
        var clear = new MenuFlyoutItem { Text = $"Hapus riwayat perintah ({CommandHistory.Count})", Icon = new FontIcon { Glyph = G.Delete } };
        clear.Click += async (_, _) =>
        {
            if (await Ui.Confirm("Hapus semua riwayat perintah?", "Riwayat hanya tersimpan di PC ini dan dipakai untuk saran autocomplete."))
            { CommandHistory.Clear(); M.PushAutocompleteConfig(); }
        };
        f.Items.Add(toggle); f.Items.Add(new MenuFlyoutSeparator()); f.Items.Add(clear);
        // Sorot Otomatis untuk tab aktif (sementara, tidak mengubah pengaturan global)
        if (M.ActiveSession is { } active)
        {
            f.Items.Add(new MenuFlyoutSeparator());
            var hlSub = new MenuFlyoutSubItem { Text = "Sorot Otomatis (tab ini)", Icon = new FontIcon { Glyph = G.Bolt } };
            foreach (var (id, label) in new[] { ((string?)null, $"Ikut pengaturan ({LevelName(TerminalLook.Highlight)})"), ("off", "Mati"), ("light", "Ringan"), ("full", "Lengkap") })
            {
                var it = new RadioMenuFlyoutItem { Text = label, GroupName = "hl", IsChecked = active.HighlightOverride == id };
                it.Click += (_, _) => { active.HighlightOverride = id; active.PushLook(); };
                hlSub.Items.Add(it);
            }
            f.Items.Add(hlSub);
        }
        b.Flyout = f;
        ToolTipService.SetToolTip(b, "Saran perintah dari riwayat, snippet, dan perintah umum");
        return b;
    }

    // MARK: Konten

    private void RenderServerPanel()
    {
        var st = M.ActiveSessionId != null ? M.ServerStats : null;
        if (st == _shownStats) return;
        _shownStats = st;
        _serverPanel.Child = st == null ? null : new ServerInfoPanel(st);
        _serverPanel.Visibility = st == null ? Visibility.Collapsed : Visibility.Visible;
        if (st != null) Ui.StaggerIn(_serverPanel, 0);
    }

    private void RenderDictionaryPanel()
    {
        var show = M.ActiveSessionId != null && M.ShowDictionary;
        if (show)
        {
            _dictView ??= new CliDictionaryView(compact: true);
            _dictPanel.Child = _dictView;
            if (_dictPanel.Visibility != Visibility.Visible)
            {
                _dictPanel.Visibility = Visibility.Visible;
                Ui.StaggerIn(_dictPanel, 0);
            }
            _dictView.FocusSearch();
        }
        else
        {
            _dictPanel.Visibility = Visibility.Collapsed;
        }
    }

    private void SyncTerminals()
    {
        // Tambahkan view baru, buang view sesi yang sudah ditutup
        foreach (var s in M.Sessions)
            if (!_terminals.Children.Contains(s.View)) _terminals.Children.Add(s.View);
        foreach (var v in _terminals.Children.OfType<WebView2>().ToList())
            if (!M.Sessions.Any(s => s.View == v)) _terminals.Children.Remove(v);
        LayoutTerminals();
        M.ActiveSession?.Focus();
        _terminals.Visibility = M.ActiveSessionId == null ? Visibility.Collapsed : Visibility.Visible;
    }

    private readonly List<Border> _paneFrames = [];

    /// <summary>Satu terminal penuh, atau 2–4 panel (split) dengan bingkai aksen pada panel aktif.</summary>
    private void LayoutTerminals()
    {
        var panes = M.VisiblePanes;
        foreach (var f in _paneFrames) _terminals.Children.Remove(f);
        _paneFrames.Clear();
        _terminals.RowDefinitions.Clear();
        _terminals.ColumnDefinitions.Clear();
        _terminals.RowSpacing = _terminals.ColumnSpacing = 0;

        if (panes.Count < 2)
        {
            foreach (var s in M.Sessions)
            {
                s.View.Visibility = s.Id == M.ActiveSessionId ? Visibility.Visible : Visibility.Collapsed;
                s.View.Margin = new Thickness(0);
                SetRow(s.View, 0); SetColumn(s.View, 0);
            }
            return;
        }

        // 2 panel: berdampingan atau atas-bawah; 3–4 panel: grid 2×2
        int cols = panes.Count == 2 ? (M.SplitSideBySide ? 2 : 1) : 2;
        int rows = panes.Count == 2 ? (M.SplitSideBySide ? 1 : 2) : 2;
        for (int c = 0; c < cols; c++) _terminals.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (int r = 0; r < rows; r++) _terminals.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        _terminals.RowSpacing = _terminals.ColumnSpacing = 2;

        foreach (var s in M.Sessions) if (!panes.Contains(s)) s.View.Visibility = Visibility.Collapsed;
        for (int i = 0; i < panes.Count; i++)
        {
            var s = panes[i];
            int row = i / cols, col = i % cols;
            s.View.Visibility = Visibility.Visible;
            s.View.Margin = new Thickness(2);
            SetRow(s.View, row); SetColumn(s.View, col);
            // 3 panel: panel ketiga melebar di baris bawah
            SetColumnSpan(s.View, panes.Count == 3 && i == 2 ? 2 : 1);
            var active = s.Id == M.ActiveSessionId;
            var frame = new Border
            {
                BorderThickness = new Thickness(active || M.Broadcast ? 2 : 1), CornerRadius = new CornerRadius(4), IsHitTestVisible = false,
                BorderBrush = M.Broadcast && !active ? Theme.Brush(Theme.Orange) : active ? Theme.AccentBrush : Theme.Ink(0.12),
            };
            SetRow(frame, row); SetColumn(frame, col); SetColumnSpan(frame, GetColumnSpan(s.View));
            _paneFrames.Add(frame);
            _terminals.Children.Add(frame);
        }
    }

    private void RenderContent()
    {
        var home = M.ActiveSessionId == null;
        _terminals.Visibility = home ? Visibility.Collapsed : Visibility.Visible;
        LayoutTerminals();
        _content.Visibility = home ? Visibility.Visible : Visibility.Collapsed;
        if (!home) { _shownHome = false; return; }
        if (_shownSection == M.Section && _shownHome && _content.Children.Count > 0) return;
        _shownSection = M.Section;
        _shownHome = true;
        FrameworkElement page = M.Section switch
        {
            Section.Hosts => new HostsPage(),
            Section.Keychain => new KeychainPage(),
            Section.Forwarding => new ForwardingPage(),
            Section.Sftp => new SftpPage(),
            Section.Database => new DatabasePage(),
            Section.Snippets => new SnippetsPage(),
            Section.Dictionary => new CliDictionaryPage(),
            Section.ApiClient => new ApiClientPage(),
            Section.KnownHosts => new KnownHostsPage(),
            Section.Logs => new LogsPage(),
            Section.Audit => new AuditPage(),
            Section.Team => new TeamPage(),
            Section.About => new AboutPage(),
            Section.Agent => new AgentPage(), // AGEN-AI
            _ => new AccountPage(),
        };
        _content.Children.Clear();
        _content.Children.Add(page);
        var v = Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.GetElementVisual(page);
        var a = v.Compositor.CreateScalarKeyFrameAnimation();
        a.InsertKeyFrame(0, 0); a.InsertKeyFrame(1, 1);
        a.Duration = TimeSpan.FromMilliseconds(220);
        v.StartAnimation("Opacity", a);
    }

    private void RenderInspector()
    {
        if (M.EditingHost is { } h)
        {
            var wasHidden = _inspector.Visibility == Visibility.Collapsed || _inspector.Child == null;
            _inspector.Child = new HostEditor(h);
            _inspector.Visibility = Visibility.Visible;
            if (wasHidden)
            {
                var v = Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.GetElementVisual(_inspector);
                Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.SetIsTranslationEnabled(_inspector, true);
                var a = v.Compositor.CreateVector3KeyFrameAnimation();
                a.InsertKeyFrame(0, new System.Numerics.Vector3(60, 0, 0)); a.InsertKeyFrame(1, System.Numerics.Vector3.Zero);
                a.Duration = TimeSpan.FromMilliseconds(260);
                v.StartAnimation("Translation", a);
            }
        }
        else
        {
            _inspector.Child = null;
            _inspector.Visibility = Visibility.Collapsed;
        }
    }

    /// <summary>
    /// Banner "GoShell x.y.z tersedia — Perbarui sekarang / Nanti". Pembaruan wajib berwarna merah dan "Nanti" hanya
    /// menyembunyikan sementara. Saat mengunduh/memasang, tombol diganti progres. Wadah dibuat ulang bila tahapnya
    /// berubah; selama progres berjalan hanya nilai bilah & teks yang diperbarui.
    /// </summary>
    private void RenderUpdateBanner(bool force = false)
    {
        if (!StoreUpdate.BannerVisible || StoreUpdate.Info is not { } info)
        {
            _updateBanner.Child = null;
            _updateBanner.Visibility = Visibility.Collapsed;
            _updateKey = null;
            return;
        }
        var stage = StoreUpdate.Stage;
        var key = $"{stage}|{info}|{StoreUpdate.Progress <= 0}";
        if (!force && key == _updateKey && _updateBar != null && _updateDetail != null)
        {
            _updateBar.Value = StoreUpdate.Progress;
            _updateDetail.Text = StoreUpdateLogic.BannerDetail(info, stage, StoreUpdate.Progress, StoreUpdate.Error);
            return;
        }
        _updateKey = key;
        _updateBar = null;
        var alarm = info.Mandatory || stage == StoreUpdateStage.Failed;
        var tint = alarm ? Theme.Red : Theme.Accent;
        var icon = Ui.Icon(alarm ? G.Warning : G.Download, 16, Theme.Brush(tint));
        var title = Ui.Text(StoreUpdateLogic.BannerTitle(info), 13, FontWeights.SemiBold, info.Mandatory ? Theme.Brush(Theme.Red) : Theme.Text);
        var detail = Ui.Text(StoreUpdateLogic.BannerDetail(info, stage, StoreUpdate.Progress, StoreUpdate.Error), 11.5, fg: Theme.Text2)
            .With(t => t.TextTrimming = TextTrimming.CharacterEllipsis);
        UIElement? actions = null;
        if (stage is StoreUpdateStage.Downloading or StoreUpdateStage.Installing)
        {
            var bar = _updateBar = new ProgressBar
            {
                Width = 220, Minimum = 0, Maximum = 1, Value = StoreUpdate.Progress, VerticalAlignment = VerticalAlignment.Center,
                IsIndeterminate = StoreUpdate.Progress <= 0, Foreground = Theme.Brush(tint)
            };
            var label = Ui.Text(stage == StoreUpdateStage.Installing ? "Memasang" : "Mengunduh", 11.5, FontWeights.Medium, Theme.Brush(tint));
            actions = Ui.Row(10, label, bar);
        }
        else if (stage != StoreUpdateStage.Installed)
        {
            var installText = stage == StoreUpdateStage.Failed ? "Coba lagi" : "Perbarui sekarang";
            Button install;
            if (info.Mandatory)
            {
                install = Ui.Secondary(installText, G.Download, StoreUpdate.Install, Theme.Brush(Theme.Red));
                install.BorderBrush = Theme.Brush(Theme.Red, 0.55);
                install.Background = Theme.Brush(Theme.Red, 0.12);
            }
            else install = Ui.Primary(installText, G.Download, StoreUpdate.Install);
            install.IsEnabled = stage != StoreUpdateStage.Checking;
            var later = Ui.Secondary(StoreUpdateLogic.LaterLabel(info), null, StoreUpdate.Later);
            ToolTipService.SetToolTip(later, info.Mandatory
                ? $"Pembaruan wajib — banner muncul lagi dalam {(int)StoreUpdateLogic.MandatorySnooze.TotalMinutes} menit"
                : "Sembunyikan untuk versi ini. Bisa dipasang kapan saja dari halaman Tentang.");
            actions = Ui.Row(8, install, later);
        }
        _updateDetail = detail;
        var row = Ui.Columns("Auto,*,Auto", 12, icon, Ui.Col(1, title, detail), actions);
        row.VerticalAlignment = VerticalAlignment.Center;
        var wasHidden = _updateBanner.Visibility == Visibility.Collapsed;
        _updateBanner.Child = row;
        _updateBanner.Padding = new Thickness(16, 8, 12, 8);
        _updateBanner.Background = Theme.Brush(tint, Theme.Dark ? 0.12 : 0.10);
        _updateBanner.BorderBrush = Theme.Brush(tint, alarm ? 0.5 : 0.3);
        _updateBanner.BorderThickness = new Thickness(0, 0, 0, 1);
        _updateBanner.Visibility = Visibility.Visible;
        if (wasHidden) Ui.StaggerIn(_updateBanner, 0);
    }

    private void RenderToast()
    {
        if (M.Toast is { } t)
        {
            _toast.Child = Ui.Row(8, Ui.Icon(G.Info, 13, Theme.AccentBrush), Ui.Text(t, 13, FontWeights.Medium).With(x => x.MaxWidth = 560));
            _toast.Visibility = Visibility.Visible;
            Ui.StaggerIn(_toast, 0);
        }
        else _toast.Visibility = Visibility.Collapsed;
    }
}
