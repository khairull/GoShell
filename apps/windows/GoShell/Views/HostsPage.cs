using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using Windows.UI.Core;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Daftar host: grid / list, grup, cari, multi-pilih (Ctrl+klik), klik dua kali untuk connect.</summary>
internal sealed class HostsPage : PageBase
{
    private string _query = "";
    private int _scopeFilter; // 0 = Semua, 1 = Pribadi, 2 = Team
    private readonly StackPanel _groups = new() { Spacing = 26 };
    private readonly Border _selectionBar = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, 0, 24) };
    private TextBlock? _subtitle;

    private bool IsGrid => (Settings.Str(Settings.HostLayout) ?? "grid") == "grid";
    private static bool GroupByOs => Settings.Str(Settings.HostGrouping) == "os";
    private static bool SortByRecent => (Settings.Str(Settings.HostSort) ?? "recent") == "recent";

    /// <summary>Titik status online per host (diperbarui di tempat, tanpa menggambar ulang halaman).</summary>
    private readonly Dictionary<string, Border> _dots = [];
    private readonly DispatcherTimer _statusTimer = new() { Interval = TimeSpan.FromSeconds(60) };

    public HostsPage() : base("data", "selection", "sessions", "logs", "editing")
    {
        Loaded += (_, _) =>
        {
            HostStatus.Changed += OnStatus;
            HostUpdates.Changed += OnUpdateStatus;
            _statusTimer.Start();
            HostStatus.CheckAll(M.Hosts);
        };
        Unloaded += (_, _) => { HostStatus.Changed -= OnStatus; HostUpdates.Changed -= OnUpdateStatus; _statusTimer.Stop(); };
        _statusTimer.Tick += (_, _) => HostStatus.CheckAll(M.Hosts);
        var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        var body = Ui.Col(26);
        body.Padding = new Thickness(28, 24, 28, 100);
        body.Children.Add(Header());
        body.Children.Add(_groups);
        scroll.Content = body;
        Children.Add(scroll);
        Children.Add(_selectionBar);
        Render();
    }

    private UIElement Header()
    {
        _subtitle = Ui.Secondary("");
        var left = Ui.Col(2, Ui.Title("Hosts").With(t => t.TextTrimming = TextTrimming.None), _subtitle);
        left.MinWidth = 110;
        ToolTipService.SetToolTip(left, "Ctrl+klik untuk memilih beberapa host · klik dua kali untuk connect");

        var vpnBadge = BuildVpnBadge();

        // Filter Team (Semua / Pribadi / Team) — tombol ikon + menu flyout agar ringkas & tidak terpotong
        Button? scopeBtn = null;
        if (M.Teams.Length > 0)
        {
            var scopeMenu = new MenuFlyout();
            var scopeItems = new (int Idx, string Label, string Glyph)[]
            {
                (0, "Semua Host", G.Apps),
                (1, "Host Pribadi", G.Person),
                (2, "Host Team", G.Team),
            };
            foreach (var (idx, lbl, gl) in scopeItems)
            {
                var i = idx;
                var mi = new MenuFlyoutItem { Text = (_scopeFilter == i ? "✓ " : "") + lbl, Icon = new FontIcon { Glyph = gl } };
                mi.Click += (_, _) => { _scopeFilter = i; RerenderHeader(); };
                scopeMenu.Items.Add(mi);
            }
            var scopeGlyph = _scopeFilter == 1 ? G.Person : _scopeFilter == 2 ? G.Team : G.Filter;
            var scopeTip = _scopeFilter == 1 ? "Filter: Pribadi (klik untuk ubah)" : _scopeFilter == 2 ? "Filter: Team (klik untuk ubah)" : "Filter: Semua Host (Pribadi & Team)";
            scopeBtn = Ui.ToolIcon(scopeGlyph, scopeTip, () => { }, active: _scopeFilter != 0);
            scopeBtn.Flyout = scopeMenu;
        }

        // Pengelompokan (Grup / OS) — tombol ikon toggle
        var grouping = Ui.ToolIcon(
            GroupByOs ? G.Server : G.Folder,
            GroupByOs ? "Dikelompokkan per OS — klik untuk kelompokkan per Grup" : "Dikelompokkan per Grup — klik untuk kelompokkan per OS",
            () => { Settings.Set(Settings.HostGrouping, GroupByOs ? "group" : "os"); RerenderHeader(); },
            active: GroupByOs);

        // Urutan (Terbaru diakses [default] / Nama A–Z) — tombol ikon toggle
        var sortBtn = Ui.ToolIcon(
            SortByRecent ? G.Clock : "\uE8CB",
            SortByRecent ? "Urutan: Terbaru diakses — klik untuk urutkan A–Z" : "Urutan: Nama (A–Z) — klik untuk urutkan terbaru diakses",
            () => { Settings.Set(Settings.HostSort, SortByRecent ? "name" : "recent"); RerenderHeader(); },
            active: SortByRecent);

        // Layout (Grid / List) — tombol ikon toggle
        var layout = Ui.ToolIcon(
            IsGrid ? G.Grid : G.List,
            IsGrid ? "Tampilan Grid — klik untuk beralih ke List" : "Tampilan List — klik untuk beralih ke Grid",
            () => { Settings.Set(Settings.HostLayout, IsGrid ? "list" : "grid"); RerenderHeader(); });
        layout.Name = "layoutSwitch";

        // Sembunyikan / tampilkan alamat
        var eye = Ui.ToolIcon(M.HideAddresses ? G.EyeOff : G.Eye, M.HideAddresses ? "Tampilkan alamat host" : "Sembunyikan alamat host", () => { M.HideAddresses = !M.HideAddresses; RerenderHeader(); }, active: M.HideAddresses);

        // Refresh status online
        var refresh = Ui.ToolIcon(G.Refresh, "Periksa status online semua host", () => HostStatus.CheckAll(M.Hosts, force: true));
        refresh.Visibility = HostStatus.Enabled ? Visibility.Visible : Visibility.Collapsed;

        // Cek update paket server — tombol ikon (tampilkan ProgressRing saat berjalan)
        var checkUpd = Ui.ToolIcon(G.Download, HostUpdates.IsChecking ? "Sedang memeriksa update paket server…" : "Periksa paket yang perlu diperbarui di seluruh server (baca-saja via SSH)",
            () => { HostUpdates.CheckAll(M, M.Hosts); RerenderHeader(); });
        if (HostUpdates.IsChecking)
            checkUpd.Content = new ProgressRing { Width = 14, Height = 14, IsActive = true };
        checkUpd.IsEnabled = M.Hosts.Length > 0 && !HostUpdates.IsChecking;

        var impMenu = new MenuFlyout();
        var mJms = new MenuFlyoutItem { Text = "Sinkron / Impor dari JumpServer (Gateway Koko)…", Icon = new FontIcon { Glyph = G.Shield } };
        mJms.Click += (_, _) => _ = ImportJumpServerDialog();
        impMenu.Items.Add(mJms);
        impMenu.Items.Add(new MenuFlyoutSeparator());

        var mDefCfg = new MenuFlyoutItem { Text = "Impor otomatis ~/.ssh/config", Icon = new FontIcon { Glyph = G.Terminal } };
        mDefCfg.Click += async (_, _) =>
        {
            var path = SshImporter.DefaultSshConfigPath;
            if (!System.IO.File.Exists(path)) { M.Flash("Berkas ~/.ssh/config tidak ditemukan di PC ini"); return; }
            var (added, keys, skipped) = SshImporter.ImportSshConfig(M, await System.IO.File.ReadAllTextAsync(path));
            M.Flash($"Impor selesai: {added} host baru" + (keys > 0 ? $", {keys} SSH key" : "") + (skipped.Count > 0 ? $" ({skipped.Count} dilewati)" : ""));
        };
        var mPickCfg = new MenuFlyoutItem { Text = "Impor berkas SSH Config…", Icon = new FontIcon { Glyph = G.Folder } };
        mPickCfg.Click += async (_, _) =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            picker.FileTypeFilter.Add("*");
            var f = await picker.PickSingleFileAsync();
            if (f == null) return;
            var (added, keys, skipped) = SshImporter.ImportSshConfig(M, await System.IO.File.ReadAllTextAsync(f.Path));
            M.Flash($"Impor selesai: {added} host baru" + (keys > 0 ? $", {keys} SSH key" : "") + (skipped.Count > 0 ? $" ({skipped.Count} dilewati)" : ""));
        };
        var mCsv = new MenuFlyoutItem { Text = "Impor dari CSV (label,hostname,port,username,group,tags)…", Icon = new FontIcon { Glyph = G.Table } };
        mCsv.Click += async (_, _) =>
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            picker.FileTypeFilter.Add(".csv");
            picker.FileTypeFilter.Add(".txt");
            var f = await picker.PickSingleFileAsync();
            if (f == null) return;
            var (added, skipped) = SshImporter.ImportCsv(M, await System.IO.File.ReadAllTextAsync(f.Path));
            M.Flash($"Impor CSV selesai: {added} host baru" + (skipped.Count > 0 ? $" ({skipped.Count} dilewati)" : ""));
        };
        impMenu.Items.Add(mDefCfg);
        impMenu.Items.Add(mPickCfg);
        impMenu.Items.Add(new MenuFlyoutSeparator());
        impMenu.Items.Add(mCsv);
        var importBtn = Ui.ToolIcon(G.Upload, "Impor Host (JumpServer Koko / ~/.ssh/config / CSV)", () => { });
        importBtn.Flyout = impMenu;

        var search = Ui.Search("Cari host, IP, tag…", _query, q => { _query = q; Render(); }, M.EditingHost == null ? 190 : 150);
        var add = Ui.Primary("Baru", G.Add, () => M.Edit(HostExt.Blank()));
        ToolTipService.SetToolTip(add, "Tambah Host Baru (Ctrl+N)");

        var right = Ui.Wrap(6, 6, true, vpnBadge, scopeBtn, sortBtn, grouping, layout, eye, refresh, checkUpd, importBtn, search, add);
        right.VerticalAlignment = VerticalAlignment.Center;

        var hdr = new Grid { Name = "header", ColumnSpacing = 12, RowSpacing = 10 };
        hdr.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        hdr.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        hdr.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        hdr.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(left, 0); Grid.SetColumn(left, 0);
        Grid.SetRow(right, 0); Grid.SetColumn(right, 1);
        hdr.Children.Add(left);
        hdr.Children.Add(right);
        hdr.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 780;
            Grid.SetRow(right, narrow ? 1 : 0);
            Grid.SetColumn(right, narrow ? 0 : 1);
            Grid.SetColumnSpan(right, narrow ? 2 : 1);
            if (right is Ui.WrapLayoutPanel wp) wp.RightAlign = !narrow;
        };
        return hdr;
    }

    private void RerenderHeader()
    {
        if (Children[0] is ScrollViewer { Content: StackPanel body })
        {
            body.Children[0] = Header();
            Render();
        }
    }

    private Host[] Filtered()
    {
        IEnumerable<Host> list = M.Hosts;
        if (_scopeFilter == 1) list = list.Where(h => string.IsNullOrEmpty(h.TeamId));
        else if (_scopeFilter == 2) list = list.Where(h => !string.IsNullOrEmpty(h.TeamId));
        var q = _query.Trim().ToLowerInvariant();
        if (q.Length == 0) return list.ToArray();
        return list.Where(h => new[] { h.Label, h.Hostname, h.Username, h.Group ?? "", h.Os ?? "" }.Concat(h.Tags).Any(s => s.ToLowerInvariant().Contains(q))).ToArray();
    }

    protected override void OnModelChanged(string what)
    {
        if (what == "editing") RerenderHeader(); else Render();
    }

    protected override void Render()
    {
        if (_subtitle != null)
        {
            var online = M.OnlineCount;
            var up = HostStatus.Enabled ? M.Hosts.Count(h => HostStatus.Get(h.Id)?.State == HostStatus.State.Online) : 0;
            _subtitle.Text = $"{M.Hosts.Length} server" + (online > 0 ? $"  ·  ● {online} terhubung" : "") + (up > 0 ? $"  ·  {up} online" : "");
        }
        _groups.Children.Clear();
        _dots.Clear();
        var hosts = Filtered();
        if (M.Hosts.Length == 0)
        {
            _groups.Children.Add(Ui.EmptyState(G.Server, "Belum ada host", "Tambahkan server pertamamu, lalu connect dengan satu klik.",
                Ui.Primary("Tambah host", G.Add, () => M.Edit(HostExt.Blank()))));
        }
        else if (hosts.Length == 0)
        {
            _groups.Children.Add(Ui.Secondary($"Tidak ada host yang cocok dengan “{_query}”").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.Margin = new Thickness(0, 60, 0, 0); }));
        }
        else
        {
            var lastAccess = new Dictionary<string, long>(StringComparer.Ordinal);
            foreach (var log in M.Logs)
            {
                if (!lastAccess.TryGetValue(log.HostId, out var prev) || log.StartedAt > prev)
                    lastAccess[log.HostId] = log.StartedAt;
            }
            var nowMs = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
            foreach (var s in M.Sessions)
            {
                if (!s.IsLocal && (!lastAccess.TryGetValue(s.Host.Id, out var prev) || nowMs > prev))
                    lastAccess[s.Host.Id] = nowMs;
            }
            long AccessOf(Host h) => lastAccess.TryGetValue(h.Id, out var ts) ? ts : 0L;

            var rawGroups = hosts.GroupBy(h => GroupByOs ? HostIcons.OsTag(h.Os) ?? "" : string.IsNullOrWhiteSpace(h.Group) ? "" : h.Group!);
            var groups = SortByRecent
                ? rawGroups.OrderByDescending(g => g.Max(AccessOf)).ThenBy(g => g.Key == "" ? 1 : 0).ThenBy(g => g.Key, StringComparer.OrdinalIgnoreCase)
                : rawGroups.OrderBy(g => g.Key == "" ? 1 : 0).ThenBy(g => g.Key, StringComparer.OrdinalIgnoreCase);

            int n = 0;
            foreach (var g in groups)
            {
                var ordered = SortByRecent
                    ? g.OrderByDescending(AccessOf).ThenBy(h => h.Title(), StringComparer.OrdinalIgnoreCase).ToList()
                    : g.OrderBy(h => h.Title(), StringComparer.OrdinalIgnoreCase).ToList();
                var title = Ui.Row(8, Ui.Caps(g.Key == "" ? (GroupByOs ? "OS belum terdeteksi" : "Hosts") : g.Key), Ui.Pill(ordered.Count.ToString()));
                var line = new Border { Height = 1, Background = Theme.Ink(0.07), VerticalAlignment = VerticalAlignment.Center };
                var head = Ui.Columns("Auto,*", 10, title, line);
                UIElement items;
                if (IsGrid)
                {
                    var rep = new ItemsRepeater
                    {
                        Layout = new UniformGridLayout { MinItemWidth = 260, MinItemHeight = 182, MinColumnSpacing = 14, MinRowSpacing = 14, ItemsStretch = UniformGridLayoutItemsStretch.Fill },
                        ItemsSource = ordered.Select(h => (object)Tile(h, true, n++)).ToList()
                    };
                    items = rep;
                }
                else
                {
                    var col = Ui.Col(6);
                    foreach (var h in ordered) col.Children.Add(Tile(h, false, n++));
                    items = col;
                }
                _groups.Children.Add(Ui.Col(12, head, items));
            }
        }
        RenderSelectionBar(hosts);
    }

    private static bool CtrlDown() =>
        InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);

    private string AuthLabel(Host h) => h.Auth switch { AuthMethod.Password => "Password", AuthMethod.Key => "SSH Key", _ => "Agent" };
    private string AuthGlyph(Host h) => h.Auth switch { AuthMethod.Password => G.Lock, AuthMethod.Key => G.Key, _ => G.Person };

    private FrameworkElement Tile(Host h, bool grid, int index)
    {
        var selected = M.Selection.Contains(h.Id);
        var open = M.OpenSessions(h.Id);
        var live = open.Count > 0;
        double size = grid ? 46 : 34;

        var (glyph, bg) = HostIcons.Render(h, size, selected);
        var iconBox = new Border
        {
            Width = size, Height = size, CornerRadius = new CornerRadius(size * 0.28),
            Background = bg, BorderBrush = Theme.Brush("#FFFFFF", 0.25), BorderThickness = new Thickness(1), Child = glyph
        };
        var icon = new Grid { Width = size, Height = size, Children = { iconBox } };
        if (HostStatus.Enabled)
        {
            var dot = new Border
            {
                Width = size * 0.26, Height = size * 0.26, CornerRadius = new CornerRadius(size), BorderBrush = Theme.Bg, BorderThickness = new Thickness(2),
                HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, -4, -4)
            };
            _dots[h.Id] = dot;
            UpdateDot(dot, HostStatus.Get(h.Id));
            icon.Children.Add(dot);
        }
        if (live)
            icon.Children.Add(new Border
            {
                Width = size * 0.28, Height = size * 0.28, CornerRadius = new CornerRadius(size), Background = Theme.Brush(Theme.Green),
                BorderBrush = Theme.Bg, BorderThickness = new Thickness(2), HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, -4, -4, 0)
            });
        iconBox.Tapped += (_, e) => { M.ToggleSelect(h.Id); e.Handled = true; };

        var title = Ui.Text(h.Title(), grid ? 15 : 13, FontWeights.SemiBold);
        var addr = Ui.Text(h.DisplayAddress(M.HideAddresses), grid ? 12 : 11, fg: Theme.Text2, mono: true);
        var connect = Ui.Primary(grid ? "Connect" : "", G.Bolt, () => _ = ConnectOrAsk(h));
        connect.Padding = new Thickness(10, 4, 10, 5);
        ToolTipService.SetToolTip(connect, "Connect");
        var edit = Ui.IconBtn(G.Edit, "Edit", () => M.Edit(h));

        var tags = Ui.Row(5);
        if (!string.IsNullOrEmpty(h.TeamId))
        {
            var tname = M.TeamById(h.TeamId)?.Name ?? "Team";
            tags.Children.Add(Ui.Badge(h.StripSecrets ? $"{tname} · isi kredensial" : tname, "#A855F7"));
        }
        else if (!string.IsNullOrEmpty(h.ProposedTeamId))
        {
            tags.Children.Add(Ui.Badge("Usulan Team", Theme.Orange));
        }
        if (UpdateBadge(h.Id) is { } ub) tags.Children.Add(ub);
        foreach (var t in h.Tags.Take(grid ? 3 : 4))
            tags.Children.Add(new Border
            {
                Background = Theme.Brush(h.Color, 0.13), CornerRadius = new CornerRadius(9), Padding = new Thickness(7, 2, 7, 3),
                Child = new TextBlock { Text = t, FontSize = 10, FontWeight = FontWeights.Medium, Foreground = Theme.Brush(h.Color) }
            });
        if (h.Tags.Length == 0 && grid) tags.Children.Add(Ui.Row(5, Ui.Icon(AuthGlyph(h), 10, Theme.Text3), Ui.Text(AuthLabel(h), 10, fg: Theme.Text3)));

        UIElement content;
        if (grid)
        {
            var actions = Ui.Row(2, edit, Ui.IconBtn(G.Copy, "Duplikat", () => Duplicate(h)));
            actions.Opacity = 0;
            var chip = StatusChip(h, open);
            var top = Ui.Columns("Auto,*,Auto", 8, icon, new Border(), new Grid { Children = { chip, actions } });
            var bottom = Ui.Columns("*,Auto", 8, tags, connect);
            content = Ui.Col(12, top, Ui.Col(3, title, addr), bottom);
            content = new Border { Padding = new Thickness(16), Child = content };
            var card = MakeCard(content, 16, selected, h);
            card.PointerEntered += (_, _) => { if (M.Selection.Count == 0) { actions.Opacity = 1; chip.Opacity = 0; } };
            card.PointerExited += (_, _) => { actions.Opacity = 0; chip.Opacity = 1; };
            Ui.StaggerIn(card, index);
            return card;
        }
        else
        {
            var authL = Ui.Row(5, Ui.Icon(AuthGlyph(h), 11, Theme.Text3), Ui.Text(AuthLabel(h), 11, fg: Theme.Text3));
            authL.Width = 90;
            var chip = StatusChip(h, open);
            var row = Ui.Columns("Auto,Auto,*,Auto,Auto,Auto", 14, icon, Ui.Col(1, title, addr).With(c => c.MinWidth = 180), tags, authL, chip, Ui.Row(4, edit, connect));
            var card = MakeCard(new Border { Padding = new Thickness(12, 9, 12, 9), Child = row }, 12, selected, h);
            Ui.StaggerIn(card, index);
            return card;
        }
    }

    private Border MakeCard(UIElement content, double radius, bool selected, Host h)
    {
        var card = new Border
        {
            Child = content, CornerRadius = new CornerRadius(radius), Background = Theme.Card,
            BorderBrush = selected ? Theme.AccentBrush : Theme.CardStroke, BorderThickness = new Thickness(selected ? 2 : 1)
        };
        card.PointerEntered += (_, _) => { card.Background = Theme.CardHover; if (!selected) card.BorderBrush = Theme.Brush(h.Color, 0.45); };
        card.PointerExited += (_, _) => { card.Background = Theme.Card; if (!selected) card.BorderBrush = Theme.CardStroke; };
        Ui.HoverLift(card);
        card.Tapped += (_, _) => { if (CtrlDown() || M.Selection.Count > 0) M.ToggleSelect(h.Id); };
        card.DoubleTapped += (_, _) => { if (M.Selection.Count == 0) _ = ConnectOrAsk(h); };
        card.ContextFlyout = Menu(h);
        return card;
    }

    private UIElement StatusChip(Host h, List<TerminalSession> open)
    {
        if (open.Count > 0)
        {
            var dot = new Border { Width = 6, Height = 6, CornerRadius = new CornerRadius(3), Background = Theme.Brush(Theme.Green) };
            Ui.Pulse(dot);
            var chip = Ui.Plain(Ui.Row(5, dot, Ui.Text(open.Count == 1 ? "1 sesi aktif" : $"{open.Count} sesi aktif", 10, FontWeights.SemiBold, Theme.Brush(Theme.Green))),
                () => _ = ConnectOrAsk(h), new Thickness(8, 3, 8, 4));
            chip.Background = Theme.Brush(Theme.Green, 0.12);
            chip.CornerRadius = new CornerRadius(10);
            chip.VerticalAlignment = VerticalAlignment.Top;
            ToolTipService.SetToolTip(chip, "Klik: buka sesi aktif atau buat sesi baru");
            return chip;
        }
        var last = M.Logs.FirstOrDefault(l => l.HostId == h.Id);
        if (last != null)
        {
            var b = new Border
            {
                Background = Theme.Ink(0.05), CornerRadius = new CornerRadius(10), Padding = new Thickness(8, 3, 8, 4), VerticalAlignment = VerticalAlignment.Top,
                Child = Ui.Text(Ui.Relative(Ui.FromMs(last.StartedAt)), 10, FontWeights.Medium, Theme.Text3)
            };
            ToolTipService.SetToolTip(b, "Terakhir connect");
            return b;
        }
        return Ui.Text("Belum pernah", 10, FontWeights.Medium, Theme.Text3).With(t => t.VerticalAlignment = VerticalAlignment.Top);
    }

    private MenuFlyout Menu(Host h)
    {
        var f = new MenuFlyout();
        void Item(string t, string glyph, Action a)
        {
            var i = new MenuFlyoutItem { Text = t, Icon = new FontIcon { Glyph = glyph } };
            i.Click += (_, _) => a();
            f.Items.Add(i);
        }
        Item("Connect", G.Bolt, () => _ = ConnectOrAsk(h));
        Item("Sesi baru", G.Add, () => M.Connect([h.Id]));
        if (HostStatus.Enabled) Item("Periksa status online", G.Refresh, () => HostStatus.CheckAll([h], force: true));
        Item("Ganti ikon…", G.Sparkle, async () =>
        {
            if (await HostIcons.Pick(h.Icon, perHost: true) is { } v && M.HostById(h.Id) is { } cur) M.Save(cur with { Icon = v.Length == 0 ? null : v });
        });
        Item("Buka SFTP", G.Folder, () => _ = M.OpenSftp(h));
        Item("Edit", G.Edit, () => M.Edit(h));
        Item("Duplikat", G.Copy, () => Duplicate(h));
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Salin alamat", G.Link, () => { Ui.CopyText(h.Address()); M.Flash("Alamat disalin"); });
        f.Items.Add(new MenuFlyoutSeparator());
        var del = new MenuFlyoutItem { Text = "Hapus", Icon = new FontIcon { Glyph = G.Delete }, Foreground = Theme.Brush("#E5484D") };
        del.Click += async (_, _) => { if (await Ui.Confirm($"Hapus host “{h.Title()}”?", "Host akan dihapus dari vault di semua perangkat yang tersinkron.")) M.Delete(h); };
        f.Items.Add(del);
        return f;
    }

    private void OnUpdateStatus(string hostId) => DispatcherQueue.TryEnqueue(() =>
    {
        Render();
        if (!HostUpdates.IsChecking) RerenderHeader();
    });

    private static UIElement? UpdateBadge(string hostId)
    {
        var r = HostUpdates.Get(hostId);
        if (r == null) return null;
        if (r.State == HostUpdates.State.Checking)
            return Ui.Pill("Cek update…");
        if (r.State == HostUpdates.State.Failed)
        {
            var b = Ui.Badge("Cek gagal", "#64748B");
            ToolTipService.SetToolTip(b, (r.Error ?? "Gagal memeriksa pembaruan") + "\n\nDicek " + Ago(r.At));
            return b;
        }
        if (r.Info is not { } info) return null;
        var footer = "\n\nDicek " + Ago(r.At)
            + (info.CacheAgeSecs is { } age ? (age == 0 ? " · daftar paket baru diambil dari repo" : $" · data paket dari {AgeText(age)} lalu") : "");
        // Manajer paket tidak dikenali (mis. Gentoo, NixOS, macOS)
        if (string.IsNullOrEmpty(info.Manager))
        {
            var un = Ui.Badge("Tidak didukung", "#64748B");
            ToolTipService.SetToolTip(un, "Manajer paket server ini belum didukung untuk cek update.\n" +
                "Didukung: apt, dnf, yum, zypper, pacman, apk, xbps, pkg (FreeBSD)." + footer);
            return un;
        }
        // Manajer paket gagal membaca repo dan tidak ada paket yang terbaca
        if (info.Error.Length > 0 && info.Total == 0)
        {
            var fb = Ui.Badge("Cek gagal", "#64748B");
            ToolTipService.SetToolTip(fb, $"{info.Manager} gagal membaca daftar pembaruan:\n{info.Error}" + footer);
            return fb;
        }
        var staleNote = info.Stale
            ? $"\n⚠ Data paket di server sudah lama atau tidak ada; perbarui dulu dengan sudo ({RefreshHint(info.Manager)}) agar hasil akurat."
            : "";
        if (info.Total == 0 && !info.RebootRequired)
        {
            if (info.Stale)
            {
                var st = Ui.Badge("? Data lama", Theme.Orange);
                ToolTipService.SetToolTip(st, $"Tidak ada update di data paket ({info.Manager}), tetapi data itu belum tentu terbaru." + staleNote + footer);
                return st;
            }
            var ok = Ui.Badge("✓ Terbaru", Theme.Green);
            ToolTipService.SetToolTip(ok, $"Semua paket ({info.Manager}) sudah terbaru" + footer);
            return ok;
        }
        var color = info.Security > 0 || info.RebootRequired ? "#E5484D" : Theme.Orange;
        var text = info.Total > 0
            ? (info.Security > 0 ? $"↑ {info.Total} ({info.Security} sec)" : $"↑ {info.Total} update")
            : "↻ Perlu reboot";
        if (info.Total > 0 && info.RebootRequired) text += " · ↻";
        if (info.Stale) text += " ?";
        var badge = Ui.Badge(text, color);
        var tip = $"{info.Total} paket perlu diperbarui ({info.Manager})"
            + (info.Security > 0 ? $" — {info.Security} keamanan" : "")
            + (info.RebootRequired ? "\n⚠ Server perlu reboot (kernel/pustaka inti sudah diperbarui)" : "")
            + staleNote
            + (info.Packages.Length > 0 ? "\n\n" + string.Join("\n", info.Packages.Take(20)) + (info.Total > 20 ? $"\n… dan {info.Total - 20} lainnya" : "") : "")
            + footer;
        ToolTipService.SetToolTip(badge, tip);
        return badge;
    }

    private static string RefreshHint(string manager) => manager switch
    {
        "apt" => "sudo apt update",
        "apk" => "sudo apk update",
        "pacman" => "sudo pacman -Sy, atau pasang pacman-contrib",
        "zypper" => "sudo zypper refresh",
        "pkg" => "sudo pkg update",
        "dnf" => "sudo dnf makecache",
        "yum" => "sudo yum makecache",
        _ => "refresh repo",
    };

    private static string AgeText(ulong secs) => secs switch
    {
        < 3600 => $"{Math.Max(1, secs / 60)} menit",
        < 86400 => $"{secs / 3600} jam",
        _ => $"{secs / 86400} hari",
    };

    private static string Ago(DateTime atUtc)
    {
        var d = DateTime.UtcNow - atUtc.ToUniversalTime();
        return d.TotalMinutes < 1 ? "baru saja" : d.TotalHours < 1 ? $"{(int)d.TotalMinutes} menit lalu"
            : d.TotalDays < 1 ? $"{(int)d.TotalHours} jam lalu" : $"{(int)d.TotalDays} hari lalu";
    }

    private void OnStatus(string hostId) => DispatcherQueue.TryEnqueue(() =>
    {
        if (_dots.TryGetValue(hostId, out var dot)) UpdateDot(dot, HostStatus.Get(hostId));
        if (_subtitle != null && HostStatus.Enabled)
        {
            var online = M.OnlineCount;
            var up = M.Hosts.Count(h => HostStatus.Get(h.Id)?.State == HostStatus.State.Online);
            _subtitle.Text = $"{M.Hosts.Length} server" + (online > 0 ? $"  ·  ● {online} terhubung" : "") + (up > 0 ? $"  ·  {up} online" : "");
        }
    });

    private static void UpdateDot(Border dot, HostStatus.Result? r)
    {
        var (color, text) = r?.State switch
        {
            HostStatus.State.Online => (Theme.Green, "Online"),
            HostStatus.State.Offline => (Theme.Red, "Offline"),
            HostStatus.State.Checking => ("#8A94A6", "Memeriksa…"),
            HostStatus.State.Indirect => ("#5B9CF5", "Tidak dicek langsung"),
            _ => ("#8A94A6", "Belum dicek"),
        };
        dot.Background = Theme.Brush(color);
        dot.Opacity = r?.State == HostStatus.State.Checking ? 0.5 : 1;
        ToolTipService.SetToolTip(dot, r == null ? text : $"{text} — {r.Detail}");
    }

    /// <summary>Indikator ikon ringkas VPN FortiClient / GlobalProtect di header Hosts.</summary>
    private UIElement? BuildVpnBadge()
    {
        var vpn = VpnDetector.Detect();
        if (vpn.IsConnected)
        {
            var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.Green) };
            var pill = Ui.Plain(
                Ui.Row(5, Ui.Icon(G.Shield, 13, Theme.Brush(Theme.Green)), dot),
                RerenderHeader, new Thickness(8, 7, 8, 7));
            pill.Background = Theme.Brush(Theme.Green, 0.14);
            pill.BorderBrush = Theme.Brush(Theme.Green, 0.4);
            pill.BorderThickness = new Thickness(1);
            pill.CornerRadius = new CornerRadius(8);
            ToolTipService.SetToolTip(pill, $"VPN Tersambung: {vpn.ActiveProvider} · {vpn.TunnelIp}\n({vpn.AdapterName}) — klik untuk segarkan status");
            return pill;
        }
        if (vpn.InstalledClients.Count > 0)
        {
            var menu = new MenuFlyout();
            foreach (var app in vpn.InstalledClients)
            {
                var client = app;
                var mi = new MenuFlyoutItem { Text = $"Buka {client.Name}", Icon = new FontIcon { Glyph = G.Shield } };
                mi.Click += (_, _) =>
                {
                    if (VpnDetector.LaunchClient(client, out var err)) M.Flash($"Membuka {client.Name}…");
                    else M.Flash($"Gagal membuka {client.Name}" + (string.IsNullOrEmpty(err) ? "" : $": {err}"));
                };
                menu.Items.Add(mi);
            }
            menu.Items.Add(new MenuFlyoutSeparator());
            var mRef = new MenuFlyoutItem { Text = "Periksa ulang status VPN", Icon = new FontIcon { Glyph = G.Refresh } };
            mRef.Click += (_, _) => RerenderHeader();
            menu.Items.Add(mRef);

            var names = string.Join(" / ", vpn.InstalledClients.Select(c => c.Name));
            var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.Orange) };
            var btn = Ui.Plain(Ui.Row(5, Ui.Icon(G.Shield, 13, Theme.Brush(Theme.Orange)), dot), () => { }, new Thickness(8, 7, 8, 7));
            btn.Background = Theme.Brush(Theme.Orange, 0.12);
            btn.BorderBrush = Theme.Brush(Theme.Orange, 0.4);
            btn.BorderThickness = new Thickness(1);
            btn.CornerRadius = new CornerRadius(8);
            btn.Flyout = menu;
            ToolTipService.SetToolTip(btn, $"VPN Mati ({names}) — klik untuk membuka klien VPN");
            return btn;
        }
        return null;
    }

    private async System.Threading.Tasks.Task ImportJumpServerDialog()
    {
        var webUrl = Ui.Field("URL Web JumpServer (mis. https://jms.gorontaloprov.go.id)", Settings.Str("jms.url") ?? "https://", mono: true);
        var kokoHost = Ui.Field("Host Gateway Koko (kosongkan = otomatis sama dengan domain URL)", Settings.Str("jms.kokoHost") ?? "", mono: true);
        var kokoPort = Ui.Number(Settings.Int("jms.kokoPort", 2222), 1, 65535, 110);
        var authMode = 0; // 0 = Username + Password (+ MFA), 1 = Private Token
        var jmsUser = Ui.Field("Username JumpServer", Settings.Str("jms.user") ?? "", mono: true);
        var jmsPass = new PasswordBox { PlaceholderText = "Password JumpServer (atau Private Token pada mode Token)", PasswordRevealMode = PasswordRevealMode.Peek };
        var prefSysUser = Ui.Field("Akun server prioritas (mis. root atau ubuntu)", "root", mono: true);
        var savePwCb = new CheckBox { Content = "Simpan password JumpServer di Vault (agar langsung login ke Koko)", IsChecked = true };
        var menuHostCb = new CheckBox { Content = "Sekalian buat 1 kartu \"Menu Interaktif Koko\" (Host>)", IsChecked = true };
        var sslCb = new CheckBox { Content = "Abaikan verifikasi SSL API JumpServer (khusus sertifikat internal/self-signed)", IsChecked = false };
        var errBar = new InfoBar { Severity = InfoBarSeverity.Warning, IsClosable = false, IsOpen = false };
        var busy = new ProgressRing { Width = 18, Height = 18, IsActive = false };

        var modeSeg = Ui.Segmented(["Login Akun (+ MFA)", "Private Token"], 0, i =>
        {
            authMode = i;
            jmsPass.PlaceholderText = i == 0 ? "Password akun JumpServer" : "Private Token / Bearer Token JumpServer";
            savePwCb.Visibility = i == 0 ? Visibility.Visible : Visibility.Collapsed;
        });

        var col = Ui.Col(9,
            Ui.Secondary("Menarik semua server yang diizinkan untuk akun Anda di JumpServer, lalu membuat kartu Host via Gateway Koko (format user#akun@ip port 2222). Hak akses, audit perintah, dan video replay JumpServer tetap berjalan 100%.", 12, true),
            webUrl,
            Ui.Columns("*,Auto", 8, kokoHost, kokoPort),
            modeSeg,
            Ui.Columns("*,*", 8, jmsUser, prefSysUser),
            RevealGuard.Wrap(jmsPass, "password JumpServer"),
            savePwCb,
            menuHostCb,
            sslCb,
            Ui.Row(8, busy, errBar));
        col.Width = 500;

        var dlg = Ui.Dialog("Sinkron Aset dari JumpServer (Gateway Koko)", new ScrollViewer { Content = col, MaxHeight = 540 }, "Sinkronkan Aset");
        dlg.PrimaryButtonClick += async (s, a) =>
        {
            var def = a.GetDeferral();
            a.Cancel = true;
            errBar.IsOpen = false;
            try
            {
                var url = webUrl.Text.Trim();
                var user = jmsUser.Text.Trim();
                if (url.Length < 8 || string.IsNullOrEmpty(user) || string.IsNullOrEmpty(jmsPass.Password))
                    throw new InvalidOperationException("Lengkapi URL JumpServer, Username, dan Password/Token.");

                var fullUrl = url.StartsWith("http", StringComparison.OrdinalIgnoreCase) ? url : "https://" + url;
                if (!Uri.TryCreate(fullUrl, UriKind.Absolute, out var parsedUri))
                    throw new InvalidOperationException("URL JumpServer tidak valid.");

                var kHost = string.IsNullOrWhiteSpace(kokoHost.Text) ? parsedUri.Host : kokoHost.Text.Trim();
                var kPort = (ushort)(double.IsNaN(kokoPort.Value) ? 2222 : kokoPort.Value);

                busy.IsActive = true;
                s.IsPrimaryButtonEnabled = false;

                var token = authMode == 1
                    ? jmsPass.Password.Trim()
                    : await JumpServerClient.AuthenticateAsync(fullUrl, user, jmsPass.Password, null, sslCb.IsChecked == true);

                var assets = await JumpServerClient.FetchMyAssetsAsync(fullUrl, token, sslCb.IsChecked == true);
                if (assets.Count == 0 && menuHostCb.IsChecked != true)
                    throw new InvalidOperationException("Tidak ada aset yang ditemukan untuk akun ini di JumpServer.");

                Settings.Set("jms.url", fullUrl);
                Settings.Set("jms.kokoHost", kokoHost.Text.Trim());
                Settings.Set("jms.kokoPort", (int)kPort);
                Settings.Set("jms.user", user);

                var pwToStore = authMode == 0 && savePwCb.IsChecked == true ? jmsPass.Password : null;
                var (added, updated) = JumpServerClient.ImportToGoShell(
                    M, assets, kHost, kPort, user, pwToStore, prefSysUser.Text.Trim(), menuHostCb.IsChecked == true);

                M.Flash($"JumpServer disinkronkan: {added} host baru, {updated} diperbarui (lewat Koko {kHost}:{kPort})");
                a.Cancel = false;
                s.Hide();
            }
            catch (Exception ex)
            {
                errBar.Message = ex.Message;
                errBar.IsOpen = true;
            }
            finally
            {
                busy.IsActive = false;
                s.IsPrimaryButtonEnabled = true;
                def.Complete();
            }
        };
        await dlg.ShowAsync();
    }

    /// <summary>Connect: cek pengingat VPN bila host bertanda VPN/JumpServer, lalu buka atau pilih sesi aktif.</summary>
    private async System.Threading.Tasks.Task ConnectOrAsk(Host h)
    {
        if (VpnDetector.HostSuggestsVpn(h))
        {
            var vpn = VpnDetector.Detect();
            if (!vpn.IsConnected && vpn.InstalledClients.Count > 0)
            {
                var client = vpn.InstalledClients[0];
                var msg = Ui.Secondary(
                    $"Host “{h.Title()}” bertanda menggunakan jalur VPN / JumpServer, sedangkan {client.Name} di PC ini terdeteksi belum tersambung.\n\nJika Anda sedang berada di luar jaringan kantor, nyalakan VPN terlebih dahulu.",
                    13, true);
                var vpnDlg = Ui.Dialog("VPN Belum Tersambung", msg.With(t => t.MaxWidth = 420), "Tetap Connect", "Batal");
                vpnDlg.SecondaryButtonText = $"Buka {client.Name}";
                var res = await vpnDlg.ShowAsync();
                if (res == ContentDialogResult.Secondary)
                {
                    if (VpnDetector.LaunchClient(client, out var err)) M.Flash($"Membuka {client.Name}…");
                    else M.Flash($"Gagal membuka {client.Name}" + (string.IsNullOrEmpty(err) ? "" : $": {err}"));
                    return;
                }
                if (res != ContentDialogResult.Primary) return;
            }
        }
        var open = M.OpenSessions(h.Id);
        if (open.Count == 0) { M.Connect([h.Id]); return; }
        TerminalSession? pick = null;
        var fresh = false;
        ContentDialog d = null!;
        var col = Ui.Col(8, Ui.Secondary(open.Count == 1 ? $"“{h.Title()}” sudah punya 1 sesi terbuka." : $"“{h.Title()}” sudah punya {open.Count} sesi terbuka.", 13, true));
        foreach (var s in open)
        {
            var state = s.State switch
            {
                TerminalSession.Status.Connected => "tersambung",
                TerminalSession.Status.Reconnecting => "menyambung ulang…",
                _ => "menyambung…",
            };
            var b = Ui.Secondary($"Buka sesi aktif: {s.Title} ({state})", G.Terminal, () => { pick = s; d.Hide(); });
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            col.Children.Add(b);
        }
        var nb = Ui.Primary("Buka sesi baru", G.Add, () => { fresh = true; d.Hide(); });
        nb.HorizontalAlignment = HorizontalAlignment.Stretch;
        col.Children.Add(nb);
        d = Ui.Dialog("Sesi sudah terbuka", col.With(c => c.Width = 380), null);
        await d.ShowAsync();
        if (pick != null) M.Activate(pick);
        else if (fresh) M.Connect([h.Id]);
    }

    private void Duplicate(Host h)
    {
        var copy = h with { Id = "", Label = h.Title() + " (salinan)" };
        if (M.Save(copy) is { } saved) M.Flash($"“{saved.Title()}” dibuat");
    }

    private void RenderSelectionBar(Host[] visible)
    {
        if (M.Selection.Count == 0) { _selectionBar.Visibility = Visibility.Collapsed; return; }
        var count = new Border
        {
            Background = Theme.BrandGradient, CornerRadius = new CornerRadius(11), Padding = new Thickness(8, 1, 8, 2),
            Child = Ui.Text(M.Selection.Count.ToString(), 12, FontWeights.Bold, Theme.Brush("#000000", 0.8))
        };
        var row = Ui.Row(10, count, Ui.Text("host dipilih", 13),
            Ui.Secondary("Pilih semua", null, () => M.SetSelection(visible.Select(h => h.Id))),
            Ui.Secondary("Batal", null, () => M.SetSelection([])),
            Ui.Primary("Connect semua", G.Bolt, () => M.Connect(M.Hosts.Where(h => M.Selection.Contains(h.Id)).Select(h => h.Id).ToList())));
        _selectionBar.Child = row;
        _selectionBar.Padding = new Thickness(14, 10, 10, 10);
        _selectionBar.CornerRadius = new CornerRadius(14);
        _selectionBar.Background = Theme.Dark ? Theme.Brush("#161B23", 0.97) : Theme.Brush("#FFFFFF", 0.98);
        _selectionBar.BorderBrush = Theme.Ink(0.1);
        _selectionBar.BorderThickness = new Thickness(1);
        _selectionBar.Shadow = new ThemeShadow();
        _selectionBar.Translation = new System.Numerics.Vector3(0, 0, 24);
        if (_selectionBar.Visibility == Visibility.Collapsed) { _selectionBar.Visibility = Visibility.Visible; Ui.StaggerIn(_selectionBar, 0); }
    }
}
