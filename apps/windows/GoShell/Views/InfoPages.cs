using System;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Server yang sudah dipercaya (%USERPROFILE%\.ssh\known_hosts).</summary>
internal sealed class KnownHostsPage : PageBase
{
    private readonly StackPanel _list = Ui.Col(8);
    private string _query = "";

    public KnownHostsPage() : base("data", "sync")
    {
        var header = Ui.Header("Known Hosts", "Kunci server yang sudah dipercaya — tersimpan terenkripsi di vault dan ikut sync antar perangkat",
            Ui.Search("Cari host…", "", q => { _query = q; Render(); }, 180),
            Ui.Secondary("Impor ~/.ssh/known_hosts", G.Download, () =>
            {
                var n = M.ImportUserKnownHosts();
                M.Flash(n > 0 ? $"{n} kunci host diimpor" : "Tidak ada kunci baru untuk diimpor");
                Render();
            }));
        Children.Add(Ui.Page(header, _list));
        Render();
    }

    private static string Short(string algorithm) => algorithm.Replace("ssh-", "").Replace("ecdsa-sha2-", "").ToUpperInvariant();

    protected override void Render()
    {
        _list.Children.Clear();
        var entries = M.KnownHosts();
        var conflicts = M.KnownHostConflicts().ToHashSet(StringComparer.OrdinalIgnoreCase);
        if (conflicts.Count > 0)
        {
            var warn = Ui.Card(Ui.Columns("Auto,*", 10, Ui.Icon(G.Warning, 18, Theme.Brush(Theme.Orange)),
                Ui.Col(2, Ui.Text($"{conflicts.Count} host punya lebih dari satu kunci tepercaya", 13, FontWeights.SemiBold, Theme.Brush(Theme.Orange)),
                    Ui.Secondary("Biasanya karena kunci server berganti dan dua perangkat mempercayai kunci yang berbeda. Koneksi ke host ini ditolak sampai " +
                                 "kunci yang salah dihapus. Verifikasi fingerprint lewat jalur lain (mis. admin server), lalu hapus yang tidak cocok.", 11.5, true))), 14, 12);
            _list.Children.Add(warn);
        }
        if (entries.Length == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Fingerprint, "Belum ada known host", "Fingerprint server tercatat di sini setelah kamu memverifikasi dan mempercayainya saat connect pertama kali."));
            return;
        }
        var q = _query.ToLowerInvariant();
        var shown = entries.Where(e => q.Length == 0 || e.Host.ToLowerInvariant().Contains(q) || e.Algorithm.ToLowerInvariant().Contains(q)).ToList();
        for (int i = 0; i < shown.Count; i++)
        {
            var e = shown[i];
            var conflict = conflicts.Contains($"{e.Host}:{e.Port}");
            var name = M.HideAddresses ? "••••••" : (e.Port == 22 ? e.Host : $"[{e.Host}]:{e.Port}");
            var icon = new Border
            {
                Width = 34, Height = 34, CornerRadius = new CornerRadius(9), Background = Theme.Ink(0.06),
                Child = new FontIcon { Glyph = conflict ? G.Warning : G.Fingerprint, FontSize = 17, Foreground = conflict ? Theme.Brush(Theme.Orange) : Theme.BrandGradient }
            };
            var meta = $"Dipercaya {Ui.Relative(Ui.FromMs(e.AddedAt))}" + (string.IsNullOrEmpty(e.Device) ? "" : $" di {e.Device}");
            var info = Ui.Col(3,
                Ui.Row(8, Ui.Text(name, 13, FontWeights.SemiBold), Ui.Badge(Short(e.Algorithm), Theme.Accent2), conflict ? Ui.Badge("KONFLIK", Theme.Orange) : null),
                Ui.Text(e.Fingerprint, 11, fg: Theme.Text2, mono: true).With(t => { t.IsTextSelectionEnabled = true; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
                Ui.Text(meta, 10.5, fg: Theme.Text3));
            var del = Ui.IconBtn(G.Delete, "Hapus kunci ini", async () =>
            {
                if (!await Ui.Confirm("Hapus kunci host ini?", "Saat connect berikutnya kamu akan diminta memverifikasi fingerprint server lagi. Penghapusan ikut tersinkron ke perangkat lain.")) return;
                M.DeleteKnownHost(e);
                M.Flash("Kunci host dihapus");
            }, Theme.Brush("#E5484D"));
            var card = Ui.HoverCard(Ui.Columns("Auto,*,Auto", 12, icon, info, del), 12);
            _list.Children.Add(card);
            Ui.StaggerIn(card, i);
        }
    }
}

/// <summary>Riwayat sesi SSH: kapan, ke mana, berapa lama, dan hasilnya.</summary>
internal sealed class LogsPage : PageBase
{
    private readonly StackPanel _list = Ui.Col(18);
    private static readonly CultureInfo Id = new("id-ID");

    public LogsPage() : base("data", "logs", "sessions")
    {
        var clear = Ui.Secondary("Bersihkan", G.Delete, async () =>
        {
            if (await Ui.Confirm("Hapus semua riwayat sesi?", "Riwayat di semua perangkat yang tersinkron ikut terhapus.", "Hapus semua")) M.ClearLogs();
        });
        var header = Ui.Header("Logs", "Riwayat sesi SSH di semua perangkat yang tersinkron", clear);
        Children.Add(Ui.Page(header, _list));
        Render();
    }

    protected override void Render()
    {
        _list.Children.Clear();
        if (M.Logs.Length == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Clock, "Belum ada riwayat", "Setiap sesi SSH yang kamu buka akan tercatat di sini."));
            return;
        }
        int n = 0;
        foreach (var day in M.Logs.GroupBy(l => Ui.FromMs(l.StartedAt).LocalDateTime.Date).OrderByDescending(g => g.Key))
        {
            var title = day.Key == DateTime.Today ? "Hari ini" : day.Key == DateTime.Today.AddDays(-1) ? "Kemarin" : day.Key.ToString("dddd, d MMMM yyyy", Id);
            var col = Ui.Col(6, Ui.Caps(title));
            foreach (var l in day)
            {
                var row = Row(l);
                col.Children.Add(row);
                Ui.StaggerIn(row, n++);
            }
            _list.Children.Add(col);
        }
    }

    private FrameworkElement Row(SessionLog l)
    {
        var host = M.HostById(l.HostId);
        (string text, string color) status;
        if (l.EndedAt == null)
        {
            var live = M.Sessions.Any(s => s.Host.Id == l.HostId && s.State != TerminalSession.Status.Connecting);
            status = live ? ("Berjalan", Theme.Green) : ("Terputus", "#94A3B8");
        }
        else status = l.ExitCode switch
        {
            0 => ("Selesai", Theme.Accent),
            255 => ("Gagal connect", Theme.Orange),
            int c => ($"Keluar ({c})", "#EAB308"),
            null => ("Ditutup", "#94A3B8"),
        };
        var start = Ui.FromMs(l.StartedAt);
        var end = l.EndedAt is { } e ? Ui.FromMs(e) : DateTimeOffset.Now;
        var secs = Math.Max(0, (end - start).TotalSeconds);
        var dur = secs >= 3600 ? $"{(int)(secs / 3600)}j {(int)(secs % 3600 / 60)}m" : $"{(int)(secs / 60)}m {(int)(secs % 60)}d";
        var addr = l.Address;
        if (M.HideAddresses && addr.IndexOf('@') is var at and >= 0) addr = addr[..(at + 1)] + "••••••••";
        var dot = new Border { Width = 10, Height = 10, CornerRadius = new CornerRadius(5), Background = Theme.Brush(host?.Color ?? "#94A3B8") };
        var info = Ui.Col(2, Ui.Text(l.HostLabel, 13, FontWeights.SemiBold), Ui.Text(addr, 11, fg: Theme.Text2, mono: true));
        var time = Ui.Text(start.LocalDateTime.ToString("HH.mm", Id), 12, fg: Theme.Text2);
        var duration = Ui.Text(dur, 12, fg: Theme.Text2, mono: true).With(t => { t.Width = 70; t.TextAlignment = TextAlignment.Right; });
        var badge = new Border { Width = 110, Child = Ui.Badge(status.text, status.color).With(b => b.HorizontalAlignment = HorizontalAlignment.Right) };
        UIElement? again = host == null ? null : Ui.IconBtn(G.Bolt, "Connect lagi", () => M.Connect([host.Id]), Theme.AccentBrush);
        return Ui.HoverCard(Ui.Columns("Auto,*,Auto,Auto,Auto,Auto", 12, dot, info, time, duration, badge, again ?? new Border { Width = 30 }), 12);
    }
}

/// <summary>Profil akun, status sync, Windows Hello, kunci & keluar.</summary>
internal sealed class AccountPage : PageBase
{
    private readonly StackPanel _body = Ui.Col(18);

    public AccountPage() : base("data", "sync")
    {
        Children.Add(Ui.Scroll(_body));
        Render();
    }

    protected override void Render()
    {
        _body.Children.Clear();
        _body.MaxWidth = 720;
        _body.HorizontalAlignment = HorizontalAlignment.Left;

        // Profil
        var avatar = Ui.Avatar(M.ProfileName, M.AccountEmail, 64);
        var name = Ui.Col(3, Ui.Text(M.ProfileName ?? M.AccountEmail ?? "Tanpa akun", 22, FontWeights.Bold),
            Ui.Secondary(M.AccountEmail ?? "Data hanya tersimpan di PC ini. Hubungkan GoCloud/Nextcloud untuk sync antar perangkat.", 13, true));
        _body.Children.Add(Ui.Card(Ui.Columns("Auto,*", 16, avatar, name), 20, 16));

        // Statistik
        var stats = new Grid { ColumnSpacing = 10 };
        (string label, int value, string glyph, string tint)[] items =
        [
            ("Host", M.HostsShown.Length, G.Server, "#3B82F6"), ("SSH key", M.KeysShown.Length, G.Key, "#F59E0B"),
            ("Snippet", M.SnippetsShown.Length, G.Code, "#8B5CF6"), ("Database", M.DatabasesShown.Length, G.Database, "#F97316"),
        ];
        for (int i = 0; i < items.Length; i++)
        {
            stats.ColumnDefinitions.Add(new ColumnDefinition());
            var it = items[i];
            var c = Ui.Card(Ui.Col(6, Ui.TintIcon(it.glyph, it.tint, 26, 12), Ui.Text(it.value.ToString(), 20, FontWeights.Bold), Ui.Secondary(it.label, 12)), 14, 12);
            Grid.SetColumn(c, i);
            stats.Children.Add(c);
        }
        _body.Children.Add(stats);

        // Sync — GoCloud/Nextcloud dan Google Drive bisa aktif bersamaan
        var syncCol = Ui.Col(10, Ui.Text("Sync antar perangkat", 15, FontWeights.SemiBold),
            Ui.Secondary("Vault yang sudah terenkripsi di PC ini disalin ke penyimpananmu sendiri, sehingga host & key ikut di perangkat lain. " +
                         "Bila GoCloud/Nextcloud dan Google Drive sama-sama terhubung, keduanya selalu berisi vault yang sama. Penyedia penyimpanan tidak bisa membacanya.", 12.5, true));
        if (M.AccountEmail != null)
        {
            var warn = M.Sync is SyncKind.Failed or SyncKind.NeedsLogin or SyncKind.NeedsPassword;
            var st = Ui.Row(8, Ui.Icon(warn ? G.Warning : G.Cloud, 14, warn ? Theme.Brush(Theme.Orange) : Theme.AccentBrush), Ui.Text(M.SyncStatusText, 13));
            var actions = Ui.Row(8);
            if (M.Sync == SyncKind.NeedsPassword) actions.Children.Add(Ui.Primary("Masukkan master password baru", G.Key, () => _ = AdoptRemote()));
            else actions.Children.Add(Ui.Secondary("Sinkronkan sekarang", G.Sync, M.SyncNow));
            syncCol.Children.Add(Ui.Columns("*,Auto", 8, st, actions));
            if (M.SyncError is { } err) syncCol.Children.Add(Ui.Text(err, 12, fg: Theme.Brush(Theme.Orange), wrap: true));
        }
        UIElement ProviderRow(SyncProvider p, string glyph, string desc, Func<Task> connect)
        {
            var on = SyncStore.Has(p);
            var needsLogin = on && !SyncStore.HasCredentials(p);
            var sub = !on ? desc : needsLogin ? "Sesi login berakhir — masuk ulang" : (SyncStore.Account(p) ?? "Terhubung");
            UIElement button = !on || needsLogin
                ? Ui.Primary(needsLogin ? "Masuk ulang" : "Hubungkan", glyph, () => _ = connect())
                : Ui.Secondary("Putuskan", null, async () =>
                {
                    var msg = p == SyncProvider.Nextcloud
                        ? "App password GoShell di GoCloud/Nextcloud akan dicabut. Salinan vault terenkripsi di GoCloud/Nextcloud tidak dihapus."
                        : "Login Google di PC ini dilupakan. Salinan vault terenkripsi di Drive tidak dihapus.";
                    if (await Ui.Confirm($"Putuskan {SyncStore.NameOf(p)}?", msg, "Putuskan")) { M.Disconnect(p); Render(); }
                }, Theme.Brush("#E5484D"));
            var dot = new Border { Width = 8, Height = 8, CornerRadius = new CornerRadius(4), VerticalAlignment = VerticalAlignment.Center,
                Background = Theme.Brush(!on ? "#7A8594" : needsLogin ? Theme.Orange : Theme.Green) };
            return Ui.Columns("Auto,Auto,*,Auto", 10, Ui.Icon(glyph, 18, Theme.AccentBrush), dot,
                Ui.Col(1, Ui.Text(SyncStore.NameOf(p), 13, FontWeights.Medium), Ui.Secondary(sub, 11.5, true)), button);
        }
        syncCol.Children.Add(Ui.Divider());
        syncCol.Children.Add(ProviderRow(SyncProvider.Nextcloud, G.Cloud, "Nextcloud Pemprov (gocloud.gorontaloprov.go.id) atau server Nextcloud lain", ConnectNextcloud));
        if (Config.GoogleConfigured || SyncStore.Has(SyncProvider.Google))
        {
            syncCol.Children.Add(Ui.Divider());
            syncCol.Children.Add(ProviderRow(SyncProvider.Google, G.Globe, "Folder tersembunyi aplikasi di Google Drive milikmu", Connect));
        }
        _body.Children.Add(Ui.Card(syncCol, 18, 14));

        // Terminal
        ToggleSwitch Toggle(string key, bool fallback = true)
        {
            var t = new ToggleSwitch { IsOn = Settings.Bool(key, fallback), OnContent = "", OffContent = "", MinWidth = 0 };
            t.Toggled += (_, _) => { Settings.Set(key, t.IsOn); foreach (var s in M.Sessions) s.PushConfig(); };
            return t;
        }
        var puttyRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Terminal, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Mode terminal Linux (PuTTY / Termius)", 13, FontWeights.Medium),
                Ui.Secondary("Ctrl+C selalu interrupt, Ctrl+Shift+C/V atau Ctrl/Shift+Insert untuk salin/tempel, blok = salin, klik kanan / tengah = tempel (Shift + klik kanan = menu), popup autocomplete mati. Matikan untuk gaya Windows Terminal.", 11.5, true)),
            Toggle(Settings.LinuxMode));
        var multiRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Warning, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Konfirmasi tempel beberapa baris", 13, FontWeights.Medium),
                Ui.Secondary("Tampilkan pratinjau sebelum menempel teks multi-baris, karena setiap baris bisa langsung dijalankan.", 11.5, true)),
            Toggle(Settings.ConfirmMultiline));
        var cwdRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Folder, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Lacak folder terminal (SFTP ikut cd)", 13, FontWeights.Medium),
                Ui.Secondary("Saat connect, GoShell mengirim satu baris pengaturan ke bash/zsh (hanya untuk sesi itu, tidak masuk riwayat, .bashrc tidak diubah) agar SFTP mengikuti folder terminal.", 11.5, true)),
            Toggle(Settings.TrackCwd, false));
        var sudoRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Key, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Isi otomatis password saat diminta sudo", 13, FontWeights.Medium),
                Ui.Secondary("Setelah Anda menjalankan perintah sudo dan server meminta password, GoShell otomatis mengisi password host dari Vault (maks. 1× per perintah agar tidak mengulang bila password berbeda).", 11.5, true)),
            Toggle(Settings.AutoSudoPassword, true));
        var logAll = new ToggleSwitch { IsOn = Settings.Bool(Settings.LogAll, false), OnContent = "", OffContent = "", MinWidth = 0 };
        logAll.Toggled += (_, _) => { Settings.Set(Settings.LogAll, logAll.IsOn); M.Audit("settings.log", "", logAll.IsOn ? "rekam semua sesi: aktif" : "rekam semua sesi: mati"); };
        var logRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Save, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Rekam semua sesi ke file", 13, FontWeights.Medium),
                Ui.Secondary($"Folder: {SessionRecorder.Dir}. Rekaman DIENKRIPSI (AES-256-GCM, kunci dari vault) — hanya bisa dibaca lewat GoShell: Akun → Penyimpanan log → Lihat rekaman. Per sesi: klik kanan tab → Rekam sesi.", 11.5, true)),
            logAll);
        var logRaw = new CheckBox { Content = "Simpan mentah (dengan kode warna ANSI)", IsChecked = Settings.Bool(Settings.LogRaw, false), MinWidth = 0 };
        logRaw.Checked += (_, _) => Settings.Set(Settings.LogRaw, true);
        logRaw.Unchecked += (_, _) => Settings.Set(Settings.LogRaw, false);
        var pickDir = Ui.Secondary("Ganti folder…", G.Folder, async () =>
        {
            var picker = new Windows.Storage.Pickers.FolderPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
            picker.FileTypeFilter.Add("*");
            var f = await picker.PickSingleFolderAsync();
            if (f != null) { Settings.Set(Settings.LogDir, f.Path); Render(); }
        });
        var openDir = Ui.Secondary("Buka folder", null, () => { System.IO.Directory.CreateDirectory(SessionRecorder.Dir); Ui.OpenFolder(SessionRecorder.Dir); });
        _body.Children.Add(Ui.Card(Ui.Col(12, Ui.Text("Terminal", 15, FontWeights.SemiBold), puttyRow, Ui.Divider(), multiRow, Ui.Divider(), cwdRow, Ui.Divider(), sudoRow, Ui.Divider(), logRow, Ui.Row(10, logRaw, pickDir, openDir)), 18, 14));
        _body.Children.Add(new TerminalLookCard());

        // Hosts: status online, ikon, tag OS
        var hostIconBtn = Ui.Secondary(HostIcons.Describe(HostIcons.Global), null, async () =>
        {
            if (await HostIcons.Pick(HostIcons.Global, perHost: false) is { Length: > 0 } v)
            {
                Settings.Set(Settings.HostIcon, v == "default" ? null : v);
                M.Audit("settings.hosts", "icon", HostIcons.Describe(v));
                Render();
            }
        });
        ToggleSwitch StatusToggle(string key) => Toggle(key, false).With(t => t.Toggled += (_, _) =>
        {
            HostStatus.Clear();
            HostStatus.CheckAll(M.Hosts, force: true);
        });
        var hostsCard = Ui.Col(12, Ui.Text("Hosts", 15, FontWeights.SemiBold),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Globe, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Cek online: ping (ICMP)", 13, FontWeights.Medium),
                    Ui.Secondary("Saat halaman Hosts dibuka & tiap menit, kirim ping ke setiap host. Server yang memblokir ping akan tampak offline.", 11.5, true)),
                StatusToggle(Settings.StatusPing)),
            Ui.Divider(),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Terminal, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Cek online: TCP ke port SSH", 13, FontWeights.Medium),
                    Ui.Secondary("Sambung TCP ke port SSH lalu langsung ditutup (tanpa login). Bila aktif, inilah penentu status online. Host lewat jump/proxy tidak dicek langsung.", 11.5, true)),
                StatusToggle(Settings.StatusTcp)),
            Ui.Divider(),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Tag, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Tag OS otomatis", 13, FontWeights.Medium),
                    Ui.Secondary("Saat connect, versi OS server dibaca (koneksi SSH terpisah dengan kredensial host yang sama) dan dijadikan tag, mis. \"Ubuntu 24.04\". Hosts bisa dikelompokkan per OS.", 11.5, true)),
                Toggle(Settings.AutoOsTag)),
            Ui.Divider(),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Sparkle, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Ikon host (global)", 13, FontWeights.Medium),
                    Ui.Secondary("Default, otomatis sesuai OS, ikon tertentu, atau gambar. Tiap host bisa menimpa lewat editor host / klik kanan → Ganti ikon.", 11.5, true)),
                hostIconBtn));
        _body.Children.Add(Ui.Card(hostsCard, 18, 14));

        // Penyimpanan log: rotasi & penghapusan otomatis
        ComboBox Choice(string key, int fallback, (int Value, string Label)[] options, Action? changed = null)
        {
            var cur = Settings.Int(key, fallback);
            var cb = new ComboBox { MinWidth = 150 };
            foreach (var o in options) cb.Items.Add(o.Label);
            var idx = Array.FindIndex(options, o => o.Value == cur);
            cb.SelectedIndex = idx >= 0 ? idx : Array.FindIndex(options, o => o.Value == fallback);
            cb.SelectionChanged += (_, _) =>
            {
                if (cb.SelectedIndex < 0) return;
                Settings.Set(key, options[cb.SelectedIndex].Value);
                M.Audit("settings.logs", key, options[cb.SelectedIndex].Label);
                changed?.Invoke();
            };
            return cb;
        }
        UIElement Row(string glyph, string title, string sub, UIElement control) =>
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(glyph, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text(title, 13, FontWeights.Medium), Ui.Secondary(sub, 11.5, true)), control);
        var retention = Choice(Settings.LogRetentionDays, 30,
            [(7, "7 hari"), (14, "14 hari"), (30, "30 hari"), (90, "90 hari"), (180, "180 hari"), (365, "1 tahun"), (0, "Tidak pernah")],
            () => _ = System.Threading.Tasks.Task.Run(LogMaintenance.Run));
        var maxFile = Choice(Settings.LogMaxFileMb, 10, [(1, "1 MB"), (5, "5 MB"), (10, "10 MB"), (50, "50 MB"), (100, "100 MB")]);
        var maxTotal = Choice(Settings.LogMaxTotalMb, 500,
            [(100, "100 MB"), (500, "500 MB"), (1024, "1 GB"), (5120, "5 GB"), (0, "Tanpa batas")],
            () => _ = System.Threading.Tasks.Task.Run(LogMaintenance.Run));
        var auditKeep = Choice(Settings.AuditRetentionMonths, (int)Config.AuditRetentionMonths,
            [(3, "3 bulan"), (6, "6 bulan"), (12, "12 bulan"), (24, "24 bulan"), (60, "5 tahun"), (0, "Selamanya")],
            () => M.ApplyAuditRetention());
        var shotKeep = Choice(Settings.ShotRetentionDays, 90,
            [(7, "7 hari"), (30, "30 hari"), (90, "90 hari"), (180, "180 hari"), (365, "1 tahun"), (0, "Tidak pernah")],
            () => _ = System.Threading.Tasks.Task.Run(LogMaintenance.Run));
        var shotMax = Choice(Settings.ShotMaxTotalMb, 1024,
            [(200, "200 MB"), (500, "500 MB"), (1024, "1 GB"), (5120, "5 GB"), (0, "Tanpa batas")],
            () => _ = System.Threading.Tasks.Task.Run(LogMaintenance.Run));
        var shotCopy = new ToggleSwitch { IsOn = Settings.Bool(Settings.ShotAutoCopy, false), OnContent = "", OffContent = "", MinWidth = 0 };
        shotCopy.Toggled += (_, _) => { Settings.Set(Settings.ShotAutoCopy, shotCopy.IsOn); M.Audit("settings.logs", Settings.ShotAutoCopy, shotCopy.IsOn ? "aktif" : "mati"); };
        var legacy = LogMaintenance.LegacyCount();
        var logCard = Ui.Col(12, Ui.Text("Penyimpanan log", 15, FontWeights.SemiBold),
            Row(G.Delete, "Hapus rekaman sesi otomatis", "Rekaman lebih tua dari ini dihapus. Diperiksa saat vault dibuka, setiap jam, dan setiap rekaman selesai.", retention),
            Ui.Divider(),
            Row(G.Save, "Rotasi: ukuran maks per file", "Rekaman panjang dilanjutkan ke file baru (…-part2, -part3) setelah ukuran ini.", maxFile),
            Ui.Divider(),
            Row(G.Folder, "Batas total folder rekaman", "Bila terlampaui, rekaman terlama dihapus lebih dulu.", maxTotal),
            Ui.Divider(),
            Row(G.Lock, "Simpan audit log", "Audit log terenkripsi per bulan; bulan yang lebih tua dihapus.", auditKeep),
            Ui.Divider(),
            Row(G.Camera, "Hapus skrinsut otomatis", "Skrinsut (ikon kamera / Ctrl+Shift+S) disimpan terenkripsi; yang lebih tua dari ini dihapus.", shotKeep),
            Ui.Divider(),
            Row(G.Folder, "Batas total folder skrinsut", "Bila terlampaui, skrinsut terlama dihapus lebih dulu.", shotMax),
            Ui.Divider(),
            Row(G.Copy, "Salin skrinsut ke clipboard otomatis", "Setiap skrinsut juga disalin sebagai gambar (tidak masuk riwayat / clipboard awan).", shotCopy),
            Ui.Row(10,
                Ui.Secondary("Lihat rekaman…", G.Save, () => _ = RecordingsDialog.Show()),
                Ui.Secondary("Lihat skrinsut…", G.Camera, () => _ = ScreenshotsDialog.Show()),
                Ui.Secondary("Bersihkan sekarang", null, () => _ = System.Threading.Tasks.Task.Run(() => { LogMaintenance.Run(); App.Window?.DispatcherQueue.TryEnqueue(() => { M.Flash("Pemeliharaan log selesai"); Render(); }); }))));
        if (legacy > 0)
            logCard.Children.Insert(1, Ui.Text($"⚠ {legacy} rekaman lama masih berupa teks biasa — akan dienkripsi otomatis (klik \"Bersihkan sekarang\" untuk segera).", 11.5, fg: Theme.Brush(Theme.Orange), wrap: true));
        _body.Children.Add(Ui.Card(logCard, 18, 14));

        // Keamanan
        var hello = new ToggleSwitch { IsOn = HelloUnlock.HasStoredKey, OnContent = "", OffContent = "", MinWidth = 0, IsEnabled = false };
        _ = EnableHelloToggle(hello);
        hello.Toggled += async (_, _) =>
        {
            if (hello.IsOn == HelloUnlock.HasStoredKey) return;
            hello.IsEnabled = false;
            await M.EnableHello(hello.IsOn);
            hello.IsOn = HelloUnlock.HasStoredKey; // batal / gagal: kembalikan posisi
            hello.IsEnabled = true;
        };
        var helloRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Hello, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Buka dengan Windows Hello", 13, FontWeights.Medium), Ui.Secondary("Kunci vault dibungkus kunci Windows Hello (TPM) di PC ini", 11.5)), hello);
        var pwRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Key, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Master password", 13, FontWeights.Medium), Ui.Secondary("Ganti password & salt vault. Perangkat lain akan diminta password baru saat sync.", 11.5, true)),
            Ui.Secondary("Ganti…", null, () => _ = ChangePassword()));
        var history = new ToggleSwitch { IsOn = CommandHistory.Enabled, OnContent = "", OffContent = "", MinWidth = 0 };
        history.Toggled += (_, _) => { Settings.Set(Settings.History, history.IsOn); M.Audit("settings.history", "", history.IsOn ? "riwayat perintah aktif" : "riwayat perintah nonaktif"); };
        var historyRow = Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.History, 18, Theme.AccentBrush),
            Ui.Col(1, Ui.Text("Simpan riwayat perintah terminal", 13, FontWeights.Medium),
                Ui.Secondary($"Untuk autocomplete, hanya di PC ini. Perintah berisi password/token tidak pernah disimpan. Tersimpan: {CommandHistory.Count} perintah.", 11.5, true)),
            history);
        var clearHistory = Ui.Secondary("Hapus riwayat perintah", G.Delete, async () =>
        {
            if (!await Ui.Confirm("Hapus riwayat perintah?", "Riwayat autocomplete di PC ini dihapus. Tidak bisa dibatalkan.", "Hapus")) return;
            CommandHistory.Clear();
            M.Audit("settings.history", "", "riwayat perintah dihapus");
            M.Flash("Riwayat perintah dihapus");
            Render();
        });
        var lockBtn = Ui.Secondary("Kunci vault sekarang  (Ctrl+Shift+L)", G.Lock, M.Lock);
        var buttons = Ui.Row(8, lockBtn, clearHistory);

        var autoLockChoice = Choice(Settings.AutoLockMinutes, Settings.AutoLockDefault,
            [(0, "Tidak pernah"), (5, "5 menit"), (10, "10 menit"), (15, "15 menit"), (30, "30 menit"), (60, "1 jam")]);
        var autoLockRow = Row(G.Clock, "Kunci otomatis saat tidak aktif (idle)",
            "Kunci vault & tutup sesi otomatis bila mouse/keyboard PC tidak disentuh selama waktu ini.", autoLockChoice);

        var revealChoice = Choice(RevealGuard.KeySeconds, 60, RevealGuard.Choices, RevealGuard.Revoke);
        var revealRow = Row(G.Eye, "Lama kata sandi terlihat",
            "Klik ikon mata di kolom kata sandi meminta master password atau Windows Hello. Setelah lolos, kata sandi boleh dilihat selama waktu ini, lalu disembunyikan lagi otomatis.", revealChoice);

        var sessionLockSw = new ToggleSwitch { IsOn = Settings.Bool(Settings.LockOnSessionLock, false), OnContent = "", OffContent = "", MinWidth = 0 };
        sessionLockSw.Toggled += (_, _) => { Settings.Set(Settings.LockOnSessionLock, sessionLockSw.IsOn); M.Audit("settings.security", "lockOnSessionLock", sessionLockSw.IsOn ? "aktif" : "mati"); };
        var sessionLockRow = Row(G.Lock, "Kunci vault saat layar Windows dikunci (Win+L)",
            "Segera mengunci vault begitu kamu menekan Win+L atau layar masuk Lock Screen.", sessionLockSw);

        var antiCaptureSw = new ToggleSwitch { IsOn = Settings.Bool(Settings.HideFromCapture, false), OnContent = "", OffContent = "", MinWidth = 0 };
        antiCaptureSw.Toggled += (_, _) =>
        {
            Settings.Set(Settings.HideFromCapture, antiCaptureSw.IsOn);
            App.Window?.ApplyCaptureProtection();
            M.Audit("settings.security", "hideFromCapture", antiCaptureSw.IsOn ? "aktif" : "mati");
        };
        var antiCaptureRow = Row(G.Shield, "Mode anti-intip (sembunyikan dari screen-share / screenshot)",
            "Jendela GoShell tampak hitam di Zoom, Meet, Teams, OBS, dan Snipping Tool (WDA_EXCLUDEFROMCAPTURE).", antiCaptureSw);

        var termReconnSw = new ToggleSwitch { IsOn = Settings.Bool(Settings.TerminalAutoReconnect, true), OnContent = "", OffContent = "", MinWidth = 0 };
        termReconnSw.Toggled += (_, _) => Settings.Set(Settings.TerminalAutoReconnect, termReconnSw.IsOn);
        var termReconnRow = Row(G.Terminal, "Sambung ulang otomatis Terminal SSH",
            "Jika sesi SSH terputus mendadak, coba sambung ulang otomatis 3 kali cepat, lalu 3 kali lagi dengan jeda 1 menit.", termReconnSw);

        var tunnelReconnSw = new ToggleSwitch { IsOn = Settings.Bool(Settings.TunnelAutoReconnect, true), OnContent = "", OffContent = "", MinWidth = 0 };
        tunnelReconnSw.Toggled += (_, _) => Settings.Set(Settings.TunnelAutoReconnect, tunnelReconnSw.IsOn);
        var tunnelReconnRow = Row(G.Forward, "Sambung ulang otomatis Port Forwarding",
            "Jika tunnel SSH terputus mendadak karena jaringan berganti, coba sambung ulang otomatis hingga 5 kali.", tunnelReconnSw);

        var backupNote = Ui.Secondary("Cadangan lokal terenkripsi otomatis aktif: GoShell menyimpan hingga 5 salinan berotasi (vault.goshell.bak1..bak5) di folder data.", 11.5, true);

        _body.Children.Add(Ui.Card(Ui.Col(12, Ui.Text("Keamanan", 15, FontWeights.SemiBold),
            helloRow, Ui.Divider(), pwRow, Ui.Divider(),
            autoLockRow, Ui.Divider(), revealRow, Ui.Divider(), sessionLockRow, Ui.Divider(), antiCaptureRow, Ui.Divider(), termReconnRow, Ui.Divider(), tunnelReconnRow, Ui.Divider(),
            historyRow, backupNote, buttons), 18, 14));

        // Pembaruan aplikasi (hanya versi Microsoft Store; mode demo Debug ikut menampilkan untuk uji)
        if (Config.IsStoreBuild || StoreUpdate.IsDemo)
        {
            var onCloseSw = new ToggleSwitch { IsOn = Settings.Bool(Settings.StoreInstallOnClose, false), OnContent = "", OffContent = "", MinWidth = 0 };
            onCloseSw.Toggled += (_, _) =>
            {
                Settings.Set(Settings.StoreInstallOnClose, onCloseSw.IsOn);
                M.Audit("settings.update", "installOnClose", onCloseSw.IsOn ? "aktif" : "mati");
            };
            var onCloseRow = Row(G.Download, "Pasang pembaruan saat GoShell ditutup",
                $"Bila Microsoft Store punya versi baru, GoShell mengunduh dan memasangnya diam-diam setelah jendela ditutup (paling lama {(int)StoreUpdateLogic.InstallOnCloseLimit.TotalMinutes} menit, GoShell tidak dibuka ulang).", onCloseSw);
            var checkBtn = Ui.Secondary("Periksa pembaruan", G.Sync, () => StoreUpdate.Check(true));
            checkBtn.IsEnabled = StoreUpdate.Enabled;
            _body.Children.Add(Ui.Card(Ui.Col(12, Ui.Text("Pembaruan aplikasi", 15, FontWeights.SemiBold),
                onCloseRow, Ui.Columns("Auto,*", 10, checkBtn, Ui.Secondary(Config.UpdateHint, 11.5, true).With(t => t.VerticalAlignment = VerticalAlignment.Center))), 18, 14));
        }

        // Keluar
        var outCol = Ui.Col(10, Ui.Text("Keluar", 15, FontWeights.SemiBold),
            Ui.Secondary("Keluar memutus sync dan mengunci vault. Pilih hapus jika PC ini bukan milikmu.", 12.5, true),
            Ui.Row(8,
                Ui.Secondary("Keluar", G.SignOut, async () => { if (await Ui.Confirm("Keluar dari akun?", "Vault dikunci dan sync diputus. Data tetap terenkripsi di PC ini.", "Keluar", false)) M.SignOut(false); }),
                Ui.Secondary("Keluar & hapus data dari PC ini", G.Delete, async () =>
                {
                    if (await Ui.Confirm("Hapus semua data dari PC ini?", $"Vault lokal dan kunci Windows Hello dihapus. Salinan terenkripsi di {SyncStore.Name} tidak dihapus, jadi bisa dipulihkan dengan login lagi.", "Hapus & keluar"))
                        M.SignOut(true);
                }, Theme.Brush("#E5484D"))));
        _body.Children.Add(Ui.Card(outCol, 18, 14));
        Ui.StaggerIn(_body, 0);
    }

    private static PasswordBox Pw(string placeholder) => new() { PlaceholderText = placeholder, PasswordRevealMode = PasswordRevealMode.Peek, Width = 360 };

    private async Task ChangePassword()
    {
        var oldPw = Pw("Master password sekarang");
        var newPw = Pw("Master password baru (min. 10 karakter)");
        var confirm = Pw("Ulangi master password baru");
        var error = new InfoBar { IsOpen = false, IsClosable = false, Severity = InfoBarSeverity.Error };
        var busy = new ProgressRing { Width = 16, Height = 16, IsActive = false };
        var note = Ui.Secondary(M.AccountEmail != null
            ? $"Salinan di {SyncStore.Name} digabung dulu, lalu diganti dengan vault ber-password baru. Perangkat lain akan diminta password baru."
            : "Vault di PC ini dienkripsi ulang dengan password dan salt baru.", 12, true).With(t => t.MaxWidth = 360);
        var d = Ui.Dialog("Ganti master password", Ui.Col(10, note, oldPw, newPw, confirm, error, busy), "Ganti password");
        d.PrimaryButtonClick += async (s, args) =>
        {
            var deferral = args.GetDeferral();
            try
            {
                error.IsOpen = false;
                if (newPw.Password != confirm.Password) throw new Exception("Konfirmasi password baru tidak sama");
                if (newPw.Password.Length < 10) throw new Exception("Master password baru minimal 10 karakter");
                if (newPw.Password == oldPw.Password) throw new Exception("Password baru harus berbeda dari yang lama");
                busy.IsActive = true; s.IsPrimaryButtonEnabled = false;
                await M.ChangePassword(oldPw.Password, newPw.Password);
                M.Flash("Master password diganti");
            }
            catch (Exception e)
            {
                args.Cancel = true;
                error.Message = Errors.Text(e); error.IsOpen = true;
            }
            finally { busy.IsActive = false; s.IsPrimaryButtonEnabled = true; deferral.Complete(); }
        };
        await d.ShowAsync();
        Render();
    }

    private async Task AdoptRemote()
    {
        var pw = Pw("Master password baru");
        var error = new InfoBar { IsOpen = false, IsClosable = false, Severity = InfoBarSeverity.Error };
        var busy = new ProgressRing { Width = 16, Height = 16, IsActive = false };
        var note = Ui.Secondary("Master password vault diganti di perangkat lain. Masukkan password baru itu; data di PC ini digabung dan vault lokal ikut memakai password baru.", 12, true).With(t => t.MaxWidth = 360);
        var d = Ui.Dialog("Master password baru", Ui.Col(10, note, pw, error, busy), "Lanjutkan sync");
        d.PrimaryButtonClick += async (s, args) =>
        {
            var deferral = args.GetDeferral();
            try
            {
                error.IsOpen = false; busy.IsActive = true; s.IsPrimaryButtonEnabled = false;
                await M.AdoptRemotePassword(pw.Password);
                M.Flash("Vault mengikuti master password baru");
            }
            catch (Exception e)
            {
                args.Cancel = true;
                error.Message = e is CoreException.WrongPassword ? "Master password salah" : Errors.Text(e); error.IsOpen = true;
            }
            finally { busy.IsActive = false; s.IsPrimaryButtonEnabled = true; deferral.Complete(); }
        };
        await d.ShowAsync();
        Render();
    }

    private static async Task EnableHelloToggle(ToggleSwitch t) => t.IsEnabled = await HelloUnlock.IsAvailable() || HelloUnlock.HasStoredKey;

    private async Task ConnectNextcloud()
    {
        var (ok, _) = await NextcloudLogin.Run();
        if (ok) M.Flash($"Tersambung ke GoCloud/Nextcloud sebagai {SyncStore.Account(SyncProvider.Nextcloud)}");
        Render();
    }

    private async Task Connect()
    {
        try { await M.SignInGoogle(); }
        catch (AuthCancelledException) { }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }
}

/// <summary>Tentang GoShell.</summary>
internal sealed class AboutPage : PageBase
{
    /// <summary>Wadah status pembaruan; dibuat ulang tiap Render (elemen tidak boleh pindah induk).</summary>
    private Border _updateBox = new();

    public AboutPage() : base("data", StoreUpdate.ChangedEvent)
    {
        Render();
    }

    // Progres pembaruan sering berubah: perbarui bagian status saja, tanpa menggambar ulang (dan menganimasikan) halaman
    protected override void OnModelChanged(string what)
    {
        if (what == StoreUpdate.ChangedEvent) RenderUpdate();
        else Render();
    }

    private void RenderUpdate()
    {
        if (!StoreUpdate.Enabled)
        {
            _updateBox.Child = Ui.Row(10, Ui.Icon(G.Sparkle, 14, Theme.AccentBrush), Ui.Text(Config.UpdateHint, 13));
            return;
        }
        var stage = StoreUpdate.Stage;
        var info = StoreUpdate.Info;
        var alarm = stage == StoreUpdateStage.Failed || info?.Mandatory == true && StoreUpdate.CanInstall;
        var status = Ui.Text(StoreUpdateLogic.StatusText(stage, info, StoreUpdate.LastCheck, DateTimeOffset.Now, StoreUpdate.Progress, StoreUpdate.Error),
            13, fg: alarm ? Theme.Brush(Theme.Red) : null, wrap: true).With(t => { t.TextAlignment = TextAlignment.Center; t.MaxWidth = 540; });
        var head = Ui.Row(10, Ui.Icon(alarm ? G.Warning : G.Download, 14, alarm ? Theme.Brush(Theme.Red) : Theme.AccentBrush), status)
            .With(r => r.HorizontalAlignment = HorizontalAlignment.Center);
        var check = Ui.Secondary(stage == StoreUpdateStage.Checking ? "Memeriksa…" : "Periksa pembaruan", G.Sync, () => StoreUpdate.Check(true));
        check.IsEnabled = !StoreUpdate.Busy;
        var buttons = Ui.Row(8, check).With(r => r.HorizontalAlignment = HorizontalAlignment.Center);
        if (StoreUpdate.CanInstall) buttons.Children.Add(Ui.Primary(stage == StoreUpdateStage.Failed ? "Coba lagi" : "Perbarui sekarang", G.Download, StoreUpdate.Install));
        var col = Ui.Col(10, head, buttons);
        if (stage is StoreUpdateStage.Downloading or StoreUpdateStage.Installing)
            col.Children.Add(new ProgressBar { Width = 320, Minimum = 0, Maximum = 1, Value = StoreUpdate.Progress, IsIndeterminate = StoreUpdate.Progress <= 0 });
        _updateBox.Child = col;
    }

    protected override void Render()
    {
        Children.Clear();
        var logo = new Image { Source = new BitmapImage(new Uri("ms-appx:///Assets/logo.png")), Width = 96, Height = 96 };
        var title = Ui.Text("GoShell", 34, FontWeights.ExtraBold).With(t => t.HorizontalAlignment = HorizontalAlignment.Center);
        var tagline = Ui.Text("Semua servermu, satu terminal.", 14, fg: Theme.Text2, mono: true).With(t => t.HorizontalAlignment = HorizontalAlignment.Center);
        var badges = Ui.Row(8, Ui.Badge($"VERSI {Config.Version}"), Ui.Badge($"CORE {uniffi.goshell_core.GoshellCoreMethods.CoreVersion()}", Theme.Accent2), Ui.Badge("MIT", Theme.Accent3));
        badges.HorizontalAlignment = HorizontalAlignment.Center;
        var desc = Ui.Secondary("SSH client native untuk Windows (juga tersedia untuk Android & Linux) — gratis, tanpa iklan, tanpa server. Host, SSH key, dan snippet dienkripsi di perangkatmu dan tersinkron lewat GoCloud/Nextcloud dan/atau Google Drive milikmu sendiri.", 13.5, true)
            .With(t => { t.TextAlignment = TextAlignment.Center; t.MaxWidth = 540; t.HorizontalAlignment = HorizontalAlignment.Center; });

        _updateBox = new Border { HorizontalAlignment = HorizontalAlignment.Center };
        RenderUpdate();
        var update = _updateBox;

        var info = Ui.Col(0,
            InfoRow("Antarmuka", "WinUI 3 (native Windows)"),
            InfoRow("Inti", "goshell-core · Rust (vault, sync, keychain)"), InfoRow("Enkripsi", "Argon2id + XChaCha20-Poly1305"),
            InfoRow("Terminal", "xterm.js · ConPTY · OpenSSH"), InfoRow("Sync", "GoCloud/Nextcloud (WebDAV) + Google Drive (appDataFolder), zero-knowledge", true));
        var infoCard = Ui.Card(info, 4).With(c => { c.MaxWidth = 560; c.HorizontalAlignment = HorizontalAlignment.Center; });
        var dev = Ui.Text("eLKhair Dev untuk Godigi", 11, FontWeights.SemiBold, Theme.AccentBrush);
        var copy = Ui.Col(4,
            Ui.Row(4, Ui.Text("Dikembangkan oleh", 11, fg: Theme.Text3), dev).With(r => r.HorizontalAlignment = HorizontalAlignment.Center),
            Ui.Text("© 2026 Kontributor GoShell · Lisensi MIT (lihat LICENSE & NOTICE)", 11, fg: Theme.Text3).With(t => t.HorizontalAlignment = HorizontalAlignment.Center));

        var col = Ui.Col(18, logo, title, tagline, badges, desc, update, infoCard, copy);
        col.Padding = new Thickness(0, 24, 0, 24);
        for (int i = 0; i < col.Children.Count; i++) Ui.StaggerIn(col.Children[i], i);
        Children.Add(Ui.Scroll(col));
    }

    private static UIElement InfoRow(string label, string value, bool last = false) => new Border
    {
        Padding = new Thickness(14, 11, 14, 11), BorderBrush = Theme.Ink(0.06), BorderThickness = new Thickness(0, 0, 0, last ? 0 : 1),
        Child = Ui.Columns("140,*", 10, Ui.Text(label, 13, fg: Theme.Text2), Ui.Text(value, 13, FontWeights.Medium))
    };
}
