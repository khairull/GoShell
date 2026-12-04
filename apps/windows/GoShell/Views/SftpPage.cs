using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// SFTP dua panel: kiri = PC ini atau server lain, kanan = server. Drag & drop antarpanel dan dari File Explorer;
/// antar dua server, data dialirkan lewat PC ini (lihat <see cref="SftpModel.Relay"/>).
/// </summary>
internal sealed class SftpPage : PageBase
{
    /// <summary>Panel tempat sebuah daftar berada.</summary>
    private enum Side { Local, LeftRemote, Right }

    private SftpModel S => M.Sftp;
    private readonly Border _top = new();
    private readonly Border _localPane = new();
    private readonly Border _remotePane = new();
    private readonly Border _transfers = new();
    private readonly Grid _connected;
    private readonly Border _picker = new();
    private ListView? _localList, _remoteList;
    private static readonly CultureInfo Id = new("id-ID");
    private const string DragFormat = "goshell-sftp";

    public SftpPage() : base("sftp", "transfers", "data")
    {
        var panes = Ui.Columns("*,*", 12, _localPane, _remotePane);
        _connected = Ui.Rows("Auto,*,Auto", 12, _top, panes, _transfers);
        _connected.Padding = new Thickness(20, 16, 20, 16);
        Children.Add(_connected);
        Children.Add(_picker);
        Render();
    }

    protected override void OnModelChanged(string what)
    {
        if (what == "transfers") { if (_connected.Visibility == Visibility.Visible) RenderTransfers(); }
        else Render();
    }

    protected override void Render()
    {
        var showPicker = S.State == SftpModel.Status.Idle;
        _picker.Visibility = showPicker ? Visibility.Visible : Visibility.Collapsed;
        _connected.Visibility = showPicker ? Visibility.Collapsed : Visibility.Visible;
        if (showPicker) { RenderPicker(); return; }
        RenderTop();
        if (S.LeftIsRemote) RenderLeftRemote(); else RenderLocal();
        RenderRemote();
        RenderTransfers();
    }

    // MARK: Pilih server

    private void RenderPicker()
    {
        var header = Ui.Header("SFTP", "Kelola file di server: upload, download, ganti nama, atur izin.");
        var col = Ui.Col(22, header);
        if (M.Hosts.Length == 0)
            col.Children.Add(Ui.EmptyState(G.Folder, "Belum ada host", "Tambahkan host dulu di menu Hosts, lalu buka SFTP-nya di sini."));
        else
        {
            col.Children.Add(Ui.Caps("Pilih server"));
            var rep = new ItemsRepeater
            {
                Layout = new UniformGridLayout { MinItemWidth = 240, MinItemHeight = 72, MinColumnSpacing = 12, MinRowSpacing = 12, ItemsStretch = UniformGridLayoutItemsStretch.Fill },
                ItemsSource = M.HostsShown.Select((h, i) =>
                {
                    var row = Ui.Columns("Auto,*,Auto", 12, Ui.TintIcon(G.Folder, h.Color, 38, 15, 10),
                        Ui.Col(2, Ui.Text(h.Title(), 13.5, FontWeights.SemiBold), Ui.Text(h.DisplayAddress(M.HideAddresses), 11, fg: Theme.Text2, mono: true)),
                        Ui.Icon(G.ChevronRight, 11, Theme.Text3));
                    var b = Ui.Plain(row, () => _ = M.OpenSftp(h), new Thickness(14, 12, 14, 12));
                    b.Background = Theme.Card; b.BorderBrush = Theme.CardStroke; b.BorderThickness = new Thickness(1); b.CornerRadius = new CornerRadius(12);
                    b.HorizontalAlignment = HorizontalAlignment.Stretch;
                    Ui.StaggerIn(b, i);
                    return (object)b;
                }).ToList()
            };
            col.Children.Add(rep);
        }
        _picker.Child = Ui.Scroll(col);
    }

    // MARK: Bar atas

    private void RenderTop()
    {
        var h = S.Host;
        UIElement status = S.State switch
        {
            SftpModel.Status.Connecting => Ui.Row(6, new ProgressRing { Width = 14, Height = 14, IsActive = true }, Ui.Text("Menyambung…", 12, fg: Theme.Text2)),
            SftpModel.Status.Failed => Ui.Row(6, Ui.Icon(G.Warning, 12, Theme.Brush(Theme.Orange)), Ui.Text(S.FailMessage ?? "Gagal", 12, fg: Theme.Brush(Theme.Orange)).With(t => t.MaxWidth = 520)),
            _ => Ui.Row(6, new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.Green) }, Ui.Text("Tersambung", 12, fg: Theme.Brush(Theme.Green))),
        };
        var title = Ui.Row(10, Ui.TintIcon(G.Folder, h?.Color ?? Theme.Accent, 30, 13, 8), Ui.Col(1, Ui.Text(h?.Title() ?? "SFTP", 15, FontWeights.Bold), status));
        var hidden = new ToggleSwitch { IsOn = S.ShowHidden, OnContent = "File tersembunyi", OffContent = "File tersembunyi", MinWidth = 0 };
        hidden.Toggled += (_, _) => { if (hidden.IsOn != S.ShowHidden) S.SetShowHidden(hidden.IsOn); };
        var actions = Ui.Row(8, hidden,
            S.State == SftpModel.Status.Failed && h != null ? Ui.Secondary("Coba lagi", G.Refresh, () => _ = M.OpenSftp(h)) : null,
            Ui.Secondary("Daftar server", G.Server, () => _ = S.Disconnect()),
            h != null ? Ui.Secondary("Terminal", G.Terminal, () => M.Connect([h.Id])) : null);
        var row = Ui.Columns("*,Auto", 12, title, actions);
        var err = S.Error is { } e ? new InfoBar { Severity = InfoBarSeverity.Warning, Message = e, IsOpen = true, IsClosable = false } : null;
        UIElement? watchBar = null;
        if (S.ActiveWatches.Count > 0)
        {
            var pills = Ui.Row(6, Ui.Icon(G.Sync, 12, Theme.AccentBrush), Ui.Text($"Auto-upload aktif ({S.ActiveWatches.Count}):", 12, FontWeights.SemiBold));
            foreach (var w in S.ActiveWatches)
            {
                var lp = w.LocalPath;
                var b = Ui.Secondary($"{w.FileName} ×", null, () => S.StopWatch(lp));
                b.Padding = new Thickness(8, 2, 8, 3);
                ToolTipService.SetToolTip(b, $"Memantau {w.RemotePath} — klik untuk hentikan pantau");
                pills.Children.Add(b);
            }
            watchBar = new Border { Child = pills, Padding = new Thickness(10, 6, 10, 6), CornerRadius = new CornerRadius(8), Background = Theme.Brush(Theme.Accent, 0.1) };
        }
        _top.Child = Ui.Col(8, row, err, watchBar);
    }

    // MARK: Panel

    private Border Pane(string title, string glyph, string path, Action up, Action home, Action refresh, Action<string> go, Action newFolder, ListView list, UIElement? extra, UIElement? source = null)
    {
        var pathBox = new TextBox { Text = path, FontFamily = Theme.MonoFont, FontSize = 12 };
        pathBox.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) go(pathBox.Text.Trim()); };
        var tools = Ui.Row(2, Ui.IconBtn(G.Up, "Folder induk", up), Ui.IconBtn(G.Home, "Folder rumah", home),
            Ui.IconBtn(G.Refresh, "Muat ulang", refresh), Ui.IconBtn(G.NewFolder, "Folder baru", newFolder));
        var head = Ui.Columns("Auto,*,Auto", 8, Ui.Row(7, Ui.Icon(glyph, 13, Theme.AccentBrush), source ?? Ui.Text(title, 13, FontWeights.SemiBold)), new Border(), extra);
        var bar = Ui.Columns("*,Auto", 6, pathBox, tools);
        var cols = Ui.Columns("26,*,90,130,90", 8, new Border(), Ui.Caps("Nama"), Ui.Caps("Ukuran").With(t => t.HorizontalAlignment = HorizontalAlignment.Right), Ui.Caps("Diubah"), Ui.Caps(glyph == G.Server ? "Izin" : ""));
        cols.Padding = new Thickness(12, 0, 12, 0);
        var root = Ui.Rows("Auto,Auto,Auto,*", 8, head, bar, cols, list);
        return new Border { Child = root, Padding = new Thickness(12), CornerRadius = new CornerRadius(14), Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1) };
    }

    /// <summary>Kirim item dari satu panel ke panel seberang (upload / download / antar server).</summary>
    private void SendAcross(Side from, List<FileItem> items) => _ = SendAcrossAsync(from, items);

    private async Task SendAcrossAsync(Side from, List<FileItem> items)
    {
        if (items.Count == 0) return;
        try
        {
            switch (from)
            {
                case Side.Local:
                    if (!S.Connected) return;
                    if (await ResolveConflicts(items, false, S.RemotePath) is { Count: > 0 } up) S.Upload(up.Select(f => f.Path).ToList());
                    break;
                case Side.LeftRemote:
                    if (!(S.Connected && S.LeftConnected)) return;
                    if (await ResolveConflicts(items, false, S.RemotePath) is { Count: > 0 } toRight) S.Relay(true, toRight);
                    break;
                case Side.Right:
                    if (S.LeftIsRemote)
                    {
                        if (S.LeftConnected && await ResolveConflicts(items, true, S.LeftPath) is { Count: > 0 } toLeft) S.Relay(false, toLeft);
                    }
                    else S.Download(items); // unduhan ke PC tidak pernah menimpa (nama dibuat unik)
                    break;
            }
        }
        catch (Exception e) { M.Flash("SFTP: " + Errors.Text(e)); }
    }

    /// <summary>Unggah berkas dari Explorer ke panel server, dengan konfirmasi bila nama sudah ada.</summary>
    private async Task UploadPathsAsync(Side side, List<string> paths)
    {
        var items = paths.Select(p => new FileItem(System.IO.Path.GetFileName(p.TrimEnd('\\')), p, System.IO.Directory.Exists(p), 0, null, 0)).ToList();
        var left = side == Side.LeftRemote;
        if (await ResolveConflicts(items, left, left ? S.LeftPath : S.RemotePath) is not { Count: > 0 } ok) return;
        var okPaths = ok.Select(i => i.Path).ToList();
        if (left) S.UploadLeft(okPaths); else S.Upload(okPaths);
    }

    /// <summary>
    /// Cek nama yang sudah ada di folder tujuan. Tidak ada bentrok → semua item; bentrok → tanya Timpa / Lewati / Batal.
    /// Hasil null atau kosong = tidak ada yang dikirim.
    /// </summary>
    private async Task<List<FileItem>?> ResolveConflicts(List<FileItem> items, bool leftTarget, string dir)
    {
        var existing = await S.ExistingNamesAsync(leftTarget, dir);
        var dup = items.Where(i => existing.Contains(i.Name)).ToList();
        if (dup.Count == 0) return items;
        var names = string.Join("\n", dup.Take(8).Select(i => "• " + i.Name)) + (dup.Count > 8 ? $"\n… dan {dup.Count - 8} lainnya" : "");
        var body = Ui.Secondary($"Sudah ada di {dir}:\n{names}\n\nFile lama baru diganti setelah unggahan selesai, jadi tetap utuh bila dibatalkan. " +
            "Untuk folder, isinya digabung dan file bernama sama ditimpa.", 12.5, true);
        body.MaxWidth = 460;
        var d = Ui.Dialog(dup.Count == 1 ? $"“{dup[0].Name}” sudah ada" : $"{dup.Count} item sudah ada", body, "Timpa");
        if (dup.Count < items.Count) d.SecondaryButtonText = "Lewati yang sudah ada";
        return await d.ShowAsync() switch
        {
            ContentDialogResult.Primary => items,
            ContentDialogResult.Secondary => items.Except(dup).ToList(),
            _ => null,
        };
    }

    private ListView MakeList(List<FileItem> items, Side side)
    {
        var remote = side != Side.Local;
        var lv = new ListView { SelectionMode = ListViewSelectionMode.Extended, CanDragItems = true, AllowDrop = true, IsDoubleTapEnabled = true };
        foreach (var it in items) lv.Items.Add(new ListViewItem { Content = Row(it, remote), Tag = it, Padding = new Thickness(4, 0, 4, 0), MinHeight = 32 });
        var loading = side switch { Side.Right => S.RemoteLoading, Side.LeftRemote => S.LeftLoading || S.LeftState == SftpModel.Status.Connecting, _ => false };
        if (items.Count == 0)
            lv.Header = Ui.Secondary(loading ? "Memuat…" : "Folder kosong", 12).With(t => { t.Margin = new Thickness(14, 10, 0, 0); });
        lv.DoubleTapped += (_, e) =>
        {
            if (lv.SelectedItem is ListViewItem { Tag: FileItem f })
            {
                if (f.IsDir)
                {
                    if (side == Side.Right) _ = S.OpenRemote(f.Path);
                    else if (side == Side.LeftRemote) _ = S.OpenLeft(f.Path);
                    else S.OpenLocal(f.Path);
                }
                else SendAcross(side, [f]);
            }
        };
        lv.DragItemsStarting += (_, e) =>
        {
            var paths = e.Items.OfType<ListViewItem>().Select(i => ((FileItem)i.Tag).Path).ToList();
            e.Data.SetData(DragFormat, side + "\n" + string.Join("\n", paths));
            e.Data.RequestedOperation = DataPackageOperation.Copy;
        };
        lv.DragOver += (_, e) =>
        {
            var ok = e.DataView.Contains(DragFormat) || (remote && e.DataView.Contains(StandardDataFormats.StorageItems));
            e.AcceptedOperation = ok ? DataPackageOperation.Copy : DataPackageOperation.None;
            if (ok) e.DragUIOverride.Caption = side switch
            {
                Side.Local => "Download ke sini",
                Side.LeftRemote => $"Kirim ke {S.LeftHost?.Title()}",
                _ => $"Kirim ke {S.Host?.Title()}",
            };
        };
        lv.Drop += async (_, e) =>
        {
            if (e.DataView.Contains(DragFormat))
            {
                var text = (string)await e.DataView.GetDataAsync(DragFormat);
                var lines = text.Split('\n');
                if (!Enum.TryParse<Side>(lines[0], out var from) || from == side) return;
                var paths = lines.Skip(1).Where(p => p.Length > 0).ToHashSet();
                var source = from switch { Side.Right => S.RemoteItems, Side.LeftRemote => S.LeftItems, _ => S.LocalItems };
                SendAcross(from, source.Where(i => paths.Contains(i.Path)).ToList());
            }
            else if (remote && e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                var items = await e.DataView.GetStorageItemsAsync();
                var paths = items.Select(i => i.Path).ToList();
                await UploadPathsAsync(side, paths);
            }
        };
        lv.ContextFlyout = side switch { Side.Right => RemoteMenu(lv), Side.LeftRemote => LeftRemoteMenu(lv), _ => LocalMenu(lv) };
        return lv;
    }

    /// <summary>Pemilih isi panel: kiri = PC ini atau host; kanan = host.</summary>
    private UIElement SourcePicker(bool left)
    {
        var current = left ? (S.LeftHost?.Title() ?? "PC ini") : (S.Host?.Title() ?? "Server");
        var b = new DropDownButton
        {
            Content = Ui.Text(current, 13, FontWeights.SemiBold).With(t => { t.MaxWidth = 220; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
            Padding = new Thickness(8, 3, 8, 4), Background = Theme.Ink(0.05), BorderThickness = new Thickness(0), CornerRadius = new CornerRadius(7),
        };
        ToolTipService.SetToolTip(b, left ? "Pilih isi panel kiri: PC ini atau server lain" : "Ganti server di panel kanan");
        var f = new MenuFlyout();
        if (left)
        {
            var pc = new MenuFlyoutItem { Text = "PC ini", Icon = new FontIcon { Glyph = G.Home } };
            pc.Click += (_, _) => _ = S.ConnectLeft(null);
            f.Items.Add(pc);
            f.Items.Add(new MenuFlyoutSeparator());
        }
        foreach (var h in M.HostsShown)
        {
            var host = h;
            var it = new MenuFlyoutItem { Text = h.Title(), Icon = new FontIcon { Glyph = G.Server } };
            if ((left ? S.LeftHost?.Id : S.Host?.Id) == h.Id) it.FontWeight = FontWeights.SemiBold;
            it.Click += (_, _) => _ = left ? S.ConnectLeft(host) : M.OpenSftp(host);
            f.Items.Add(it);
        }
        b.Flyout = f;
        return b;
    }

    private static List<FileItem> Selected(ListView lv) => lv.SelectedItems.OfType<ListViewItem>().Select(i => (FileItem)i.Tag).ToList();

    private UIElement Row(FileItem f, bool remote)
    {
        var icon = Ui.Icon(f.IsDir ? G.Folder : G.Document, 14, f.IsDir ? Theme.Brush("#F2C55A") : Theme.Text2);
        var size = Ui.Text(f.IsDir ? "—" : Ui.Bytes(f.Size), 11.5, fg: Theme.Text2).With(t => t.HorizontalAlignment = HorizontalAlignment.Right);
        var mod = Ui.Text(f.Modified?.LocalDateTime.ToString("d MMM yy HH.mm", Id) ?? "", 11.5, fg: Theme.Text2);
        var perm = Ui.Text(remote ? SftpModel.PermissionString(f.Permissions, f.IsDir) : "", 11, fg: Theme.Text3, mono: true);
        return Ui.Columns("26,*,90,130,90", 8, icon, Ui.Text(f.Name, 12.5), size, mod, perm);
    }

    private void RenderLocal()
    {
        _localList = MakeList(S.LocalItems, Side.Local);
        _localPane.Child = Pane("PC ini", G.Home, S.LocalPath, S.LocalUp,
            () => S.OpenLocal(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile)), S.ReloadLocal,
            p => { if (System.IO.Directory.Exists(p)) S.OpenLocal(p); }, () => _ = NewFolder(Side.Local), _localList,
            Ui.Primary("Upload →", G.Upload, () => SendAcross(Side.Local, Selected(_localList!))).With(b => b.IsEnabled = S.Connected),
            SourcePicker(left: true));
    }

    /// <summary>Panel kiri berupa server kedua (transfer antar server).</summary>
    private void RenderLeftRemote()
    {
        _localList = MakeList(S.LeftItems, Side.LeftRemote);
        UIElement? status = S.LeftState switch
        {
            SftpModel.Status.Connecting => Ui.Row(6, new ProgressRing { Width = 12, Height = 12, IsActive = true }, Ui.Text("Menyambung…", 11.5, fg: Theme.Text2)),
            SftpModel.Status.Failed => Ui.Row(6, Ui.Icon(G.Warning, 12, Theme.Brush(Theme.Orange)),
                Ui.Text(S.LeftFailMessage ?? "Gagal", 11.5, fg: Theme.Brush(Theme.Orange)).With(t => { t.MaxWidth = 260; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
                S.LeftHost is { } lh ? Ui.Secondary("Coba lagi", G.Refresh, () => _ = S.ConnectLeft(lh)) : null),
            _ => null,
        };
        var send = Ui.Primary("Kirim", G.Next, () => SendAcross(Side.LeftRemote, Selected(_localList!)))
            .With(b => { b.IsEnabled = S.Connected && S.LeftConnected; ToolTipService.SetToolTip(b, $"Salin ke {S.Host?.Title()} (lewat PC ini)"); });
        _localPane.Child = Pane("Server", G.Server, S.LeftPath, () => _ = S.LeftRemoteUp(), () => _ = S.LeftRemoteHome(), () => _ = S.RefreshLeft(),
            p => _ = S.OpenLeft(p), () => _ = NewFolder(Side.LeftRemote), _localList,
            status is null ? send : Ui.Row(8, status, send), SourcePicker(left: true));
    }

    private void RenderRemote()
    {
        _remoteList = MakeList(S.RemoteItems, Side.Right);
        var toLeft = S.LeftIsRemote
            ? Ui.Primary("Kirim", G.Back, () => SendAcross(Side.Right, Selected(_remoteList!)))
                .With(b => { b.IsEnabled = S.Connected && S.LeftConnected; ToolTipService.SetToolTip(b, $"Salin ke {S.LeftHost?.Title()} (lewat PC ini)"); })
            : Ui.Primary("← Download", G.Download, () => SendAcross(Side.Right, Selected(_remoteList!))).With(b => b.IsEnabled = S.Connected);
        _remotePane.Child = Pane("Server", G.Server, S.RemotePath, () => _ = S.RemoteUp(), () => _ = S.RemoteHome(), () => _ = S.RefreshRemote(),
            p => _ = S.OpenRemote(p), () => _ = NewFolder(Side.Right), _remoteList, toLeft, SourcePicker(left: false));
    }

    private MenuFlyout LeftRemoteMenu(ListView lv)
    {
        var f = new MenuFlyout();
        void Item(string t, string g, Action<List<FileItem>> a, bool single = false)
        {
            var i = new MenuFlyoutItem { Text = t, Icon = new FontIcon { Glyph = g } };
            i.Click += (_, _) => { var sel = Selected(lv); if (sel.Count > 0 && (!single || sel.Count == 1)) a(sel); };
            f.Items.Add(i);
        }
        Item($"Kirim ke {S.Host?.Title() ?? "panel kanan"}", G.Forward, sel => SendAcross(Side.LeftRemote, sel));
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Buka folder", G.Folder, sel => { if (sel[0].IsDir) _ = S.OpenLeft(sel[0].Path); }, true);
        Item("Ganti nama…", G.Rename, sel => _ = Rename(sel[0], Side.LeftRemote), true);
        Item("Izin (chmod)…", G.Permissions, sel => _ = Chmod(sel[0], Side.LeftRemote), true);
        Item("Salin path", G.Copy, sel => Ui.CopyText(string.Join("\n", sel.Select(x => x.Path))));
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Hapus", G.Delete, async sel =>
        {
            if (await Ui.Confirm(sel.Count == 1 ? $"Hapus “{sel[0].Name}”?" : $"Hapus {sel.Count} item?", $"File di {S.LeftHost?.Title()} akan dihapus permanen (folder beserta isinya)."))
                await S.DeleteLeft(sel);
        });
        return f;
    }

    private MenuFlyout RemoteMenu(ListView lv)
    {
        var f = new MenuFlyout();
        void Item(string t, string g, Action<List<FileItem>> a, bool single = false)
        {
            var i = new MenuFlyoutItem { Text = t, Icon = new FontIcon { Glyph = g } };
            i.Click += (_, _) => { var sel = Selected(lv); if (sel.Count > 0 && (!single || sel.Count == 1)) a(sel); };
            f.Items.Add(i);
        }
        Item(S.LeftIsRemote ? $"Kirim ke {S.LeftHost?.Title()}" : "Download", S.LeftIsRemote ? G.Back : G.Download, sel => SendAcross(Side.Right, sel));
        Item("Edit di GoShell…", G.Edit, sel => { if (!sel[0].IsDir) _ = EditRemoteFile(sel[0]); }, true);
        Item("Buka di app bawaan (auto-upload)", G.Document, sel => { if (!sel[0].IsDir) _ = OpenExternal(sel[0], false); }, true);
        Item("Buka dengan… (auto-upload)", G.Apps, sel => { if (!sel[0].IsDir) _ = OpenExternal(sel[0], true); }, true);
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Buka folder", G.Folder, sel => { if (sel[0].IsDir) _ = S.OpenRemote(sel[0].Path); }, true);
        Item("Ganti nama…", G.Rename, sel => _ = Rename(sel[0], Side.Right), true);
        Item("Izin (chmod)…", G.Permissions, sel => _ = Chmod(sel[0], Side.Right), true);
        Item("Salin path", G.Copy, sel => Ui.CopyText(string.Join("\n", sel.Select(x => x.Path))));
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Hapus", G.Delete, async sel =>
        {
            if (await Ui.Confirm(sel.Count == 1 ? $"Hapus “{sel[0].Name}”?" : $"Hapus {sel.Count} item?", "File di server akan dihapus permanen (folder beserta isinya)."))
                await S.DeleteRemote(sel);
        });
        return f;
    }

    private MenuFlyout LocalMenu(ListView lv)
    {
        var f = new MenuFlyout();
        void Item(string t, string g, Action<List<FileItem>> a, bool single = false)
        {
            var i = new MenuFlyoutItem { Text = t, Icon = new FontIcon { Glyph = g } };
            i.Click += (_, _) => { var sel = Selected(lv); if (sel.Count > 0 && (!single || sel.Count == 1)) a(sel); };
            f.Items.Add(i);
        }
        Item("Upload ke server", G.Upload, sel => SendAcross(Side.Local, sel));
        Item("Ganti nama…", G.Rename, sel => _ = Rename(sel[0], Side.Local), true);
        Item("Tampilkan di File Explorer", G.Folder, sel =>
        {
            try { System.Diagnostics.Process.Start("explorer.exe", $"/select,\"{sel[0].Path}\""); } catch { }
        }, true);
        f.Items.Add(new MenuFlyoutSeparator());
        Item("Hapus", G.Delete, async sel =>
        {
            if (await Ui.Confirm(sel.Count == 1 ? $"Hapus “{sel[0].Name}”?" : $"Hapus {sel.Count} item?", "File di PC ini akan dihapus permanen."))
                S.DeleteLocal(sel);
        });
        return f;
    }

    private async Task NewFolder(Side side)
    {
        var name = Ui.Field("Nama folder");
        var d = Ui.Dialog("Folder baru", name, "Buat");
        name.Loaded += (_, _) => name.Focus(FocusState.Programmatic);
        if (await d.ShowAsync() != ContentDialogResult.Primary || name.Text.Trim().Length == 0) return;
        if (side == Side.Right) await S.MkdirRemote(name.Text.Trim());
        else if (side == Side.LeftRemote) await S.MkdirLeft(name.Text.Trim());
        else S.MkdirLocal(name.Text.Trim());
    }

    private async Task OpenExternal(FileItem item, bool openWith)
    {
        try { await S.OpenExternalWithAutoUploadAsync(item, openWith); }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    /// <summary>Editor teks bawaan SFTP: unduh ke sementara, edit dengan pencarian & Ctrl+S, langsung unggah balik saat disimpan.</summary>
    private async Task EditRemoteFile(FileItem item)
    {
        if (item.Size > 5 * 1024 * 1024)
        {
            M.Flash("File terlalu besar untuk editor bawaan (> 5 MB). Gunakan \"Buka dengan…\" atau Download.");
            return;
        }
        const ulong MaxEditBytes = 10UL * 1024 * 1024;
        if (item.Size > MaxEditBytes)
        {
            M.Flash($"“{item.Name}” terlalu besar untuk editor bawaan ({item.Size / 1048576.0:N1} MB, maks 10 MB). Gunakan Buka dengan aplikasi.");
            return;
        }
        string localFile;
        try
        {
            M.Flash($"Membuka “{item.Name}”…");
            localFile = await S.DownloadForEditAsync(item);
        }
        catch (Exception e) { M.Flash("Gagal membuka file: " + Errors.Text(e)); return; }

        try
        {
            // Hanya teks UTF-8 yang dibuka, agar berkas Latin-1/biner tidak rusak saat disimpan; BOM dipertahankan.
            var bytes = await System.IO.File.ReadAllBytesAsync(localFile);
            var hasBom = bytes.Length >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF;
            string origText;
            try { origText = new System.Text.UTF8Encoding(false, true).GetString(bytes, hasBom ? 3 : 0, bytes.Length - (hasBom ? 3 : 0)); }
            catch (System.Text.DecoderFallbackException) { origText = "\0"; }
            if (origText.Contains('\0'))
            {
                M.Flash($"“{item.Name}” bukan teks UTF-8 (biner atau encoding lain). Agar isinya tidak rusak, buka dengan aplikasi lain.");
                return;
            }
            var baseline = (item.Modified, item.Size);
            var overwriteConfirmed = false;
            var usesCrlf = origText.Contains("\r\n");
            // Normalisasi ke CRLF untuk tampilan TextBox WinUI 3, dan pastikan AcceptsReturn=true diset SEBELUM Text
            // (jika Text diset saat AcceptsReturn masih false, WinUI 3 memotong semua baris setelah baris pertama!).
            var displayText = origText.Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
            var lineCount = displayText.Length == 0 ? 1 : displayText.Split("\r\n").Length;
            var remoteDir = item.Path.TrimEnd('/').LastIndexOf('/') is var idx && idx > 0 ? item.Path[..idx] : "/";
            var status = Ui.Secondary($"{item.Path}  ·  {lineCount:N0} baris  ·  {origText.Length:N0} karakter", 11.5);
            var findBox = Ui.Field("Cari teks…", width: 220);
            var editor = new TextBox
            {
                AcceptsReturn = true,
                TextWrapping = TextWrapping.NoWrap,
                FontFamily = Theme.MonoFont,
                FontSize = 12.5,
                Height = 460,
                IsSpellCheckEnabled = false,
            };
            editor.Text = displayText;
            ScrollViewer.SetVerticalScrollBarVisibility(editor, ScrollBarVisibility.Auto);
            ScrollViewer.SetHorizontalScrollBarVisibility(editor, ScrollBarVisibility.Auto);

            void DoFind()
            {
                var q = findBox.Text;
                if (string.IsNullOrEmpty(q)) return;
                var start = Math.Min(editor.Text.Length, editor.SelectionStart + editor.SelectionLength);
                var pos = editor.Text.IndexOf(q, start, StringComparison.OrdinalIgnoreCase);
                if (pos < 0 && start > 0) pos = editor.Text.IndexOf(q, 0, StringComparison.OrdinalIgnoreCase);
                if (pos >= 0) { editor.Focus(FocusState.Programmatic); editor.Select(pos, q.Length); }
                else M.Flash($"“{q}” tidak ditemukan");
            }
            var findNext = Ui.Secondary("Cari", G.Search, DoFind);
            findBox.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) DoFind(); };

            async Task<bool> SaveToServer()
            {
                try
                {
                    // Berkas berubah di server sejak dibuka (orang lain / proses lain)? Minta tekan Simpan sekali lagi.
                    var cur = await S.StatRemoteAsync(item.Path);
                    if (!overwriteConfirmed && cur != null && (cur.Modified != baseline.Modified || cur.Size != baseline.Size))
                    {
                        overwriteConfirmed = true;
                        status.Text = $"Berkas di server berubah sejak dibuka ({cur.Modified?.ToLocalTime():HH:mm:ss}). Tekan Simpan sekali lagi untuk menimpanya.";
                        M.Flash($"“{item.Name}” berubah di server — tekan Simpan lagi untuk menimpa");
                        return false;
                    }
                    var text = editor.Text.Replace("\r\n", "\n").Replace("\r", "\n");
                    var lines = text.Length == 0 ? 1 : text.Split('\n').Length;
                    if (usesCrlf) text = text.Replace("\n", "\r\n");
                    await System.IO.File.WriteAllTextAsync(localFile, text, new System.Text.UTF8Encoding(hasBom));
                    await S.UploadEditedFileAsync(localFile, remoteDir);
                    if (await S.StatRemoteAsync(item.Path) is { } saved) baseline = (saved.Modified, saved.Size);
                    overwriteConfirmed = false;
                    status.Text = $"Tersimpan ke server ({DateTime.Now:HH:mm:ss}) · {lines:N0} baris · {text.Length:N0} karakter";
                    M.Flash($"“{item.Name}” disimpan ke server");
                    return true;
                }
                catch (Exception ex)
                {
                    status.Text = "Gagal menyimpan: " + Errors.Text(ex);
                    M.Flash("Gagal menyimpan: " + Errors.Text(ex));
                    return false;
                }
            }

            var saveNowBtn = Ui.Secondary("Simpan (Ctrl+S)", G.Save, () => _ = SaveToServer());
            var topBar = Ui.Columns("*,Auto,Auto,Auto", 8, status, findBox, findNext, saveNowBtn);
            var content = Ui.Col(10, topBar, editor);
            content.MinWidth = 760;

            var d = new ContentDialog
            {
                Title = $"Edit — {item.Name}",
                Content = content,
                PrimaryButtonText = "Simpan & Tutup",
                CloseButtonText = "Tutup",
                DefaultButton = ContentDialogButton.None,
                XamlRoot = App.Window?.Content?.XamlRoot,
            };
            d.Resources["ContentDialogMaxWidth"] = 900.0;
            d.PrimaryButtonClick += async (_, a) =>
            {
                var def = a.GetDeferral();
                if (!await SaveToServer()) a.Cancel = true;
                def.Complete();
            };
            var ctrlS = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.S, Modifiers = Windows.System.VirtualKeyModifiers.Control };
            ctrlS.Invoked += (ks, e) => { _ = SaveToServer(); e.Handled = true; };
            content.KeyboardAccelerators.Add(ctrlS);
            content.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;

            await d.ShowAsync();
        }
        finally
        {
            try { System.IO.Directory.Delete(System.IO.Path.GetDirectoryName(localFile)!, true); } catch { }
        }
    }

    private async Task Rename(FileItem item, Side side)
    {
        var name = Ui.Field("Nama baru", item.Name);
        var d = Ui.Dialog("Ganti nama", name, "Simpan");
        name.Loaded += (_, _) => { name.Focus(FocusState.Programmatic); name.SelectAll(); };
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        if (side == Side.Right) await S.RenameRemote(item, name.Text.Trim());
        else if (side == Side.LeftRemote) await S.RenameLeft(item, name.Text.Trim());
        else S.RenameLocal(item, name.Text.Trim());
    }

    private async Task Chmod(FileItem item, Side side)
    {
        var mode = item.Permissions & 0x1FF;
        var boxes = new List<CheckBox>();
        var grid = new Grid { ColumnSpacing = 8, RowSpacing = 4 };
        string[] who = ["Pemilik", "Grup", "Lainnya"];
        string[] what = ["Baca", "Tulis", "Jalankan"];
        for (int c = 0; c < 4; c++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = c == 0 ? new GridLength(80) : GridLength.Auto });
        for (int r = 0; r < 4; r++) grid.RowDefinitions.Add(new RowDefinition());
        var octal = Ui.Field("", Convert.ToString(mode, 8).PadLeft(3, '0'), mono: true, width: 90);
        void UpdateOctal()
        {
            uint m = 0;
            for (int i = 0; i < 9; i++) if (boxes[i].IsChecked == true) m |= 1u << (8 - i);
            octal.Text = Convert.ToString(m, 8).PadLeft(3, '0');
        }
        for (int c = 0; c < 3; c++) { var t = Ui.Caps(what[c]); Grid.SetColumn(t, c + 1); grid.Children.Add(t); }
        for (int r = 0; r < 3; r++)
        {
            var l = Ui.Text(who[r], 12.5); Grid.SetRow(l, r + 1); grid.Children.Add(l);
            for (int c = 0; c < 3; c++)
            {
                var bit = 8 - (r * 3 + c);
                var cb = new CheckBox { IsChecked = (mode & (1u << bit)) != 0, MinWidth = 0 };
                cb.Click += (_, _) => UpdateOctal();
                Grid.SetRow(cb, r + 1); Grid.SetColumn(cb, c + 1);
                grid.Children.Add(cb);
                boxes.Add(cb);
            }
        }
        var content = Ui.Col(12, Ui.Text(item.Name, 13, FontWeights.SemiBold, mono: true), grid, Ui.Row(8, Ui.Text("Oktal", 12.5), octal));
        var d = Ui.Dialog("Izin file", content, "Terapkan");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        try
        {
            var mode2 = Convert.ToUInt32(octal.Text.Trim(), 8);
            if (side == Side.LeftRemote) await S.ChmodLeft(item, mode2); else await S.ChmodRemote(item, mode2);
        }
        catch { M.Flash("Format oktal tidak valid (mis. 755)"); }
    }

    // MARK: Transfer

    private void RenderTransfers()
    {
        if (S.Transfers.Count == 0) { _transfers.Child = null; _transfers.Visibility = Visibility.Collapsed; return; }
        _transfers.Visibility = Visibility.Visible;
        var head = Ui.Columns("*,Auto", 8, Ui.Row(8, Ui.Text("Transfer", 13, FontWeights.SemiBold), Ui.Pill(S.Transfers.Count(t => t.Status == Transfer.State.Running) + " berjalan")),
            Ui.Secondary("Bersihkan", null, S.ClearFinished));
        var list = Ui.Col(6);
        foreach (var t in S.Transfers.Take(30))
        {
            var bar = new ProgressBar { Maximum = 1, Value = t.Fraction, Height = 4 };
            var (text, color) = t.Status switch
            {
                Transfer.State.Running => (t.Total > 0 ? $"{Ui.Bytes(t.Done)} / {Ui.Bytes(t.Total)}" : "Menyiapkan…", Theme.Accent2),
                Transfer.State.Done => ("Selesai", Theme.Green),
                Transfer.State.Cancelled => ("Dibatalkan", "#94A3B8"),
                _ => (t.Error ?? "Gagal", Theme.Orange),
            };
            if (t.Status != Transfer.State.Running) bar.Foreground = Theme.Brush(color);
            var cancel = t.Status == Transfer.State.Running ? Ui.IconBtn(G.Close, "Batalkan", () => S.Cancel(t), size: 10) : null;
            var row = Ui.Columns("Auto,180,*,220,Auto", 10,
                Ui.Icon(t.Direction switch { Transfer.Kind.Upload => G.Upload, Transfer.Kind.Relay => G.Sync, _ => G.Download }, 13, Theme.AccentBrush),
                Ui.Col(0, Ui.Text(t.Name, 12.5, FontWeights.Medium).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis),
                    t.Route.Length > 0 ? Ui.Text(t.Route, 10.5, fg: Theme.Text3).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis) : null), bar, Ui.Text(text, 11.5, fg: Theme.Brush(color)).With(x => x.HorizontalAlignment = HorizontalAlignment.Right), cancel);
            if (t.Status == Transfer.State.Running && t.CurrentFile.Length > 0) ToolTipService.SetToolTip(row, t.CurrentFile);
            list.Children.Add(row);
        }
        _transfers.Child = Ui.Card(Ui.Col(8, head, new ScrollViewer { Content = list, MaxHeight = 150 }), 12, 12);
    }
}
