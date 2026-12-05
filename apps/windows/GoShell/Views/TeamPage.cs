using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Halaman Team. Kiri: daftar team (+ buat/gabung). Kanan: header team (peran, status sinkron, menu) dan tab
/// Ringkasan · Aset · Anggota · Usulan · Pengaturan. Anggota biasa melihat Ringkasan · Aset team (baca-saja) ·
/// Usulan saya · Pengaturan. Penyimpanan & enkripsi tetap di core (team.rs); halaman ini hanya tampilan.
/// </summary>
internal sealed class TeamPage : PageBase
{
    private enum Tab { Summary, Assets, Members, Proposals, Settings }

    private string? _selectedId;
    private Tab _tab = Tab.Summary;
    private bool _busy;

    // Tab Aset
    private List<AssetDraft>? _drafts;
    private string? _draftsTeam;
    private int _assetKind;           // 0 = semua jenis, lalu indeks AssetKinds
    private string _assetQuery = "";
    private string _assetGroup = AllGroups;
    private int _assetStatus;         // 0 semua, 1 dibagikan, 2 belum, 3 dibagikan dengan rahasia
    private Border? _assetFooter;
    private const string AllGroups = "__ALL__", NoGroup = "__NONE__";

    // Tab Anggota & Usulan
    private string _memberQuery = "";
    private int _propView;            // 0 baru, 1 dibiarkan milik anggota
    private string? _propMember;

    private static readonly CultureInfo Id = new("id-ID");

    private static readonly (TeamRecordKind? Kind, string Name, string Glyph, string Hex)[] AssetKinds =
    [
        (TeamRecordKind.Host, "Hosts", G.Server, "#3FD0B4"),
        (TeamRecordKind.SshKey, "SSH key", G.Key, "#F2A65A"),
        (TeamRecordKind.Snippet, "Snippet", G.Code, "#9D7CF2"),
        (TeamRecordKind.PortForward, "Forward", G.Forward, "#5B9CF5"),
        (TeamRecordKind.Database, "Database", G.Database, "#E879C6"),
        (null, "Koleksi API", G.Globe, "#8BD450"),
    ];

    public TeamPage() : base("data", "sync")
    {
        if (TeamDemo.Enabled)
        {
            TeamDemo.Seed(M);
            if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_TEAMSEL") is { } sel && int.TryParse(sel, out var si) && si < TeamDemo.Teams.Length)
                _selectedId = TeamDemo.Teams[si].Id;
            if (Enum.TryParse<Tab>(Environment.GetEnvironmentVariable("GOSHELL_DEMO_TEAMTAB"), true, out var tab)) _tab = tab;
        }
        Render();
    }

    // MARK: Sumber data (asli atau demo)

    private TeamSummary[] Teams => TeamDemo.Enabled ? TeamDemo.Teams : M.Teams;
    private static bool Connected => TeamDemo.Enabled || Nextcloud.Connected;
    private TeamMemberInfo[] Members(string teamId) => TeamDemo.Enabled ? TeamDemo.Members(teamId) : M.TeamMembers(teamId);
    private TeamProposalItem[] Proposals(string teamId) => TeamDemo.Enabled ? [.. TeamDemo.Proposals.Where(p => p.TeamId == teamId)] : M.TeamProposals(teamId);
    private static string? TeamOf(string id, string? teamId) => TeamDemo.Enabled ? TeamDemo.SharedTeam.GetValueOrDefault(id) : teamId;
    private static bool StripOf(string id, bool strip) => TeamDemo.Enabled ? TeamDemo.StripSecrets.Contains(id) : strip;
    private static string? ProposedOf(string id, string? proposed) => TeamDemo.Enabled ? TeamDemo.ProposedTeam.GetValueOrDefault(id) : proposed;
    private DateTimeOffset? LastSync => TeamDemo.Enabled ? DateTimeOffset.Now.AddMinutes(-4) : M.TeamLastSync;

    /// <summary>Record milik team tempat saya hanya anggota (tidak bisa dibagikan ulang).</summary>
    private bool IsMemberRecord(string id, string? teamId) =>
        TeamOf(id, teamId) is { } tid && Teams.FirstOrDefault(t => t.Id == tid)?.Role == TeamRole.Member;

    private static bool IsManager(TeamSummary t) => t.Role is TeamRole.Master or TeamRole.Admin;

    // MARK: Render utama

    protected override void Render()
    {
        Children.Clear();
        _assetFooter = null;

        if (!Connected)
        {
            var goAcc = Ui.Primary("Buka pengaturan akun", G.Cloud, () => M.Navigate(Section.Account));
            Children.Add(Ui.Scroll(Ui.Col(20,
                Ui.Header("Team", "Berbagi host, SSH key, snippet, forwarding, database, dan koleksi API secara terenkripsi."),
                Ui.Card(Ui.Col(10,
                    Ui.Row(8, Ui.Icon(G.Cloud, 18, Theme.AccentBrush), Ui.Text("Hubungkan GoCloud/Nextcloud terlebih dahulu", 15, FontWeights.SemiBold)),
                    Ui.Secondary("Team memakai folder terenkripsi di akun GoCloud/Nextcloud Ketua. Anggota harus login di server yang sama.", 13, true),
                    goAcc.With(b => b.HorizontalAlignment = HorizontalAlignment.Left))))));
            return;
        }

        var teams = Teams;
        if (teams.Length == 0)
        {
            Children.Add(Ui.Scroll(Ui.Col(20,
                Ui.Header("Team", "Berbagi host, SSH key, snippet, forwarding, database, dan koleksi API secara terenkripsi."),
                Ui.EmptyState(G.Team, "Mulai team pertama Anda",
                    "Buat team untuk menjadi Ketua dan membagikan konfigurasi server ke rekan kerja, atau gabung ke team yang sudah ada dengan kode undangan dari Ketua.",
                    Ui.Row(10, Ui.Primary("Buat team", G.Add, () => _ = CreateDialog()), Ui.Secondary("Gabung dengan kode", G.Link, () => _ = JoinDialog()))))));
            return;
        }

        if (_selectedId == null || teams.All(t => t.Id != _selectedId))
        {
            _selectedId = teams[0].Id;
            _tab = Tab.Summary;
        }
        var team = teams.First(t => t.Id == _selectedId);
        if (!IsManager(team) && _tab == Tab.Members) _tab = Tab.Summary;

        Children.Add(Ui.Columns("252,*", 0, Rail(teams), Main(team)));
    }

    private void Select(string teamId)
    {
        if (_selectedId == teamId) return;
        _selectedId = teamId;
        _tab = Tab.Summary;
        _drafts = null;
        _assetKind = 0; _assetQuery = ""; _assetGroup = AllGroups; _assetStatus = 0;
        _memberQuery = ""; _propView = 0; _propMember = null;
        Render();
    }

    private void Go(Tab tab, int assetStatus = -1, int propView = -1)
    {
        _tab = tab;
        if (assetStatus >= 0) { _assetStatus = assetStatus; _assetKind = 0; _assetQuery = ""; _assetGroup = AllGroups; }
        if (propView >= 0) _propView = propView;
        Render();
    }

    // MARK: Daftar team (kiri)

    private UIElement Rail(TeamSummary[] teams)
    {
        var list = Ui.Col(4);
        foreach (var t in teams) list.Children.Add(RailItem(t));

        var create = Ui.Secondary("Buat team", G.Add, () => _ = CreateDialog()).With(b => { b.HorizontalAlignment = HorizontalAlignment.Stretch; b.IsEnabled = !_busy; });
        var join = Ui.Secondary("Gabung dengan kode", G.Link, () => _ = JoinDialog()).With(b => { b.HorizontalAlignment = HorizontalAlignment.Stretch; b.IsEnabled = !_busy; });

        var top = Ui.Col(16,
            Ui.Col(2, Ui.Text("Team", 22, FontWeights.Bold), Ui.Secondary("Berbagi terenkripsi lewat GoCloud/Nextcloud", 12, true)),
            Ui.Col(6, Ui.Caps($"Team saya · {teams.Length}"), list));
        var body = Ui.Rows("*,Auto", 12,
            new ScrollViewer { Content = top, VerticalScrollBarVisibility = ScrollBarVisibility.Auto },
            Ui.Col(8, create, join));
        return new Border
        {
            Child = body, Padding = new Thickness(16, 24, 16, 20), Background = Theme.Panel,
            BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(0, 0, 1, 0),
        };
    }

    private UIElement RailItem(TeamSummary t)
    {
        var sel = t.Id == _selectedId;
        var sub = IsManager(t) ? $"{RoleText(t.Role)} · {t.MemberCount + 1} orang" : $"{RoleText(t.Role)} · Ketua {MasterLabel(t)}";
        var attention = IsManager(t) ? (int)t.PendingProposals + Members(t.Id).Count(m => m.Status == TeamMemberStatus.Pending) : 0;
        var content = Ui.Columns("Auto,*,Auto", 10,
            Ui.TintIcon(G.Team, RoleHex(t.Role), 30, 14, 9),
            Ui.Col(1,
                Ui.Text(t.Name, 13.5, FontWeights.SemiBold).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis),
                Ui.Text(sub, 11.5, fg: Theme.Text2).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis)),
            attention > 0 ? Ui.Badge(attention.ToString(), Theme.Orange) : null);
        var b = Ui.Plain(content, () => Select(t.Id), new Thickness(8, 8, 8, 8));
        b.HorizontalAlignment = HorizontalAlignment.Stretch;
        if (sel)
        {
            b.Background = Theme.Ink(0.08);
            b.Resources["ButtonBackgroundPointerOver"] = Theme.Ink(0.1);
        }
        ToolTipService.SetToolTip(b, attention > 0 ? $"{t.Name} — {attention} perlu ditindaklanjuti" : t.Name);
        return b;
    }

    // MARK: Area kanan: header, tab, isi

    private UIElement Main(TeamSummary t)
    {
        var manager = IsManager(t);
        if (_tab == Tab.Assets && manager)
            _assetFooter = new Border
            {
                Padding = new Thickness(28, 12, 28, 12), Background = Theme.Panel,
                BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(0, 1, 0, 0), Visibility = Visibility.Collapsed,
            };

        UIElement content = _tab switch
        {
            Tab.Assets => manager ? AssetsTab(t) : MemberAssetsTab(t),
            Tab.Members => MembersTab(t),
            Tab.Proposals => manager ? ProposalsTab(t) : MyProposalsTab(t),
            Tab.Settings => SettingsTab(t),
            _ => manager ? SummaryTab(t) : MemberSummaryTab(t),
        };

        var head = new Border { Child = Ui.Col(16, TeamHeader(t), TabBar(t)), Padding = new Thickness(28, 22, 28, 0) };
        var scroll = new ScrollViewer
        {
            Content = new Border { Child = content, Padding = new Thickness(28, 18, 28, 40) },
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollMode = ScrollMode.Disabled,
        };
        return Ui.Rows("Auto,*,Auto", 0, head, scroll, _assetFooter);
    }

    private UIElement TeamHeader(TeamSummary t)
    {
        var last = LastSync;
        var (glyph, hex, text) = _busy
            ? (G.Sync, Theme.Accent2, "Menyinkronkan…")
            : last is { } l ? (G.Check, Theme.Green, $"Tersinkron {Ui.Relative(l)}") : (G.Warning, Theme.Orange, "Belum disinkronkan di perangkat ini");
        var status = Ui.Row(6, Ui.Icon(glyph, 12, Theme.Brush(hex)), Ui.Text($"{text}  ·  {t.Server}", 12, fg: Theme.Text2));
        ToolTipService.SetToolTip(status, "Sinkronisasi team berjalan untuk semua team sekaligus");

        var sync = Ui.Secondary(_busy ? "Menyinkronkan…" : "Sinkronkan", G.Sync, () => _ = SyncTeams()).With(b => b.IsEnabled = !_busy);

        var menu = new MenuFlyout();
        if (IsManager(t)) menu.Items.Add(MenuItem("Undang anggota…", G.Add, () => _ = InviteDialog(t)));
        menu.Items.Add(MenuItem("Pengaturan team", G.Info, () => Go(Tab.Settings)));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(t.Role == TeamRole.Master
            ? MenuItem("Bubarkan team…", G.Delete, () => _ = Dissolve(t), danger: true)
            : MenuItem("Keluar dari team…", G.SignOut, () => _ = Leave(t), danger: true));
        var more = Ui.IconBtn(G.More, "Lainnya", () => { }).With(b => { b.Flyout = menu; b.IsEnabled = !_busy; });

        return Ui.Columns("Auto,*,Auto,Auto", 12,
            Ui.TintIcon(G.Team, RoleHex(t.Role), 42, 19, 12),
            Ui.Col(3,
                Ui.Row(10, Ui.Text(t.Name, 20, FontWeights.Bold).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis), RoleBadge(t.Role)),
                status),
            sync, more);
    }

    private UIElement TabBar(TeamSummary t)
    {
        var manager = IsManager(t);
        var items = new List<(Tab Tab, string Label, UIElement? Count)>
        {
            (Tab.Summary, "Ringkasan", null),
            (Tab.Assets, manager ? "Aset" : "Aset team", Ui.Pill(SharedCount(t).ToString())),
        };
        if (manager)
        {
            var members = Members(t.Id);
            items.Add((Tab.Members, "Anggota", Ui.Pill((members.Length + 1).ToString())));
            var pending = Proposals(t.Id).Count(p => p.Decision == TeamReviewDecision.Pending);
            items.Add((Tab.Proposals, "Usulan", pending > 0 ? Ui.Badge(pending.ToString(), Theme.Orange) : null));
        }
        else
        {
            var mine = MyProposals(t).Count;
            items.Add((Tab.Proposals, "Usulan saya", mine > 0 ? Ui.Pill(mine.ToString()) : null));
        }
        items.Add((Tab.Settings, "Pengaturan", null));

        var row = Ui.Row(2);
        foreach (var (tab, label, count) in items)
        {
            var on = tab == _tab;
            var content = Ui.Col(8,
                Ui.Row(6, Ui.Text(label, 13.5, on ? FontWeights.SemiBold : FontWeights.Normal, on ? Theme.Text : Theme.Text2), count),
                new Border { Height = 2, CornerRadius = new CornerRadius(1), Background = on ? Theme.AccentBrush : new SolidColorBrush(Microsoft.UI.Colors.Transparent) });
            var tabLocal = tab;
            row.Children.Add(Ui.Plain(content, () => Go(tabLocal), new Thickness(10, 6, 10, 0)).With(b => b.CornerRadius = new CornerRadius(6, 6, 0, 0)));
        }
        return new Border { Child = row, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(0, 0, 0, 1) };
    }

    // MARK: Ringkasan

    private UIElement SummaryTab(TeamSummary t)
    {
        var members = Members(t.Id);
        var active = members.Where(m => m.Status == TeamMemberStatus.Active).ToArray();
        var pendingInv = members.Where(m => m.Status == TeamMemberStatus.Pending).ToArray();
        var props = Proposals(t.Id);
        var newProps = props.Count(p => p.Decision == TeamReviewDecision.Pending);
        var shared = SharedCount(t);
        var withSecrets = SharedWithSecrets(t);

        var tiles = Ui.Columns("*,*,*,*", 12,
            StatTile(G.Person, Theme.Accent, "Anggota aktif", (active.Length + 1).ToString(), "termasuk Ketua", () => Go(Tab.Members)),
            StatTile(G.Link, Theme.Orange, "Undangan menunggu", pendingInv.Length.ToString(), pendingInv.Length > 0 ? "kode belum dipakai" : "tidak ada", () => Go(Tab.Members)),
            StatTile(G.Apps, Theme.Accent2, "Aset dibagikan", shared.ToString(), withSecrets > 0 ? $"{withSecrets} dengan rahasia" : "tanpa rahasia", () => Go(Tab.Assets)),
            StatTile(G.Bolt, Theme.Accent3, "Usulan baru", newProps.ToString(), newProps > 0 ? "menunggu review" : "semua sudah ditinjau", () => Go(Tab.Proposals, propView: 0)));

        var col = Ui.Col(18, tiles);

        // Langkah awal untuk team yang baru dibuat
        if (shared == 0 || active.Length == 0)
        {
            var steps = Ui.Col(4,
                Step(1, shared > 0, "Pilih aset yang dibagikan", "Host, SSH key, snippet, forward, database, atau koleksi API.",
                    shared > 0 ? null : Ui.Secondary("Pilih aset", G.Apps, () => Go(Tab.Assets))),
                Step(2, members.Length > 0, "Undang anggota", "Masukkan username/email GoCloud/Nextcloud, lalu kirim kode sekali pakai lewat jalur terpisah.",
                    members.Length > 0 ? null : Ui.Secondary("Undang", G.Add, () => _ = InviteDialog(t))),
                Step(3, active.Length > 0, "Anggota bergabung", "Anggota memasukkan kode di menu Team → Gabung dengan kode, lalu sinkronkan.", null));
            col.Children.Add(Block("Langkah awal", null, steps));
        }

        var todo = Ui.Col(0);
        void Todo(string glyph, string hex, string text, string? sub, UIElement? action) =>
            todo.Children.Add(ListRow(Ui.Columns("Auto,*,Auto", 12, Ui.TintIcon(glyph, hex, 28, 13, 8),
                Ui.Col(1, Ui.Text(text, 13, FontWeights.SemiBold, wrap: true), sub == null ? null : Ui.Text(sub, 11.5, fg: Theme.Text2, wrap: true)), action)));

        if (newProps > 0)
            Todo(G.Bolt, Theme.Accent3, $"{newProps} usulan anggota menunggu review", "Integrasikan ke data team atau biarkan tetap milik anggota.",
                Ui.Primary("Tinjau", null, () => Go(Tab.Proposals, propView: 0)));
        foreach (var inv in pendingInv)
        {
            var login = inv.Login;
            Todo(G.Link, Theme.Orange, $"Undangan untuk {MemberTitle(inv)} belum dipakai", $"Diundang {Ui.Relative(Ui.FromMs(inv.InvitedAt))}. Buat kode baru bila kode lama hilang.",
                Ui.Secondary("Kode baru", G.Refresh, () => _ = ReinviteMember(t, login)).With(b => b.IsEnabled = !_busy));
        }
        if (withSecrets > 0)
            Todo(G.Key, Theme.Orange, $"{withSecrets} aset dibagikan beserta rahasia", "Password/private key ikut terkirim ke semua anggota. Tandai \"Tanpa rahasia\" bila anggota memakai kredensial sendiri.",
                Ui.Secondary("Lihat", null, () => Go(Tab.Assets, assetStatus: 3)));
        if (t.KeptMemberItems > 0)
            Todo(G.Person, Theme.Accent2, $"{t.KeptMemberItems} item tetap milik anggota", "Terlihat baca-saja oleh pengelola dan bisa diintegrasikan kapan saja.",
                Ui.Secondary("Lihat", null, () => Go(Tab.Proposals, propView: 1)));

        col.Children.Add(todo.Children.Count == 0
            ? Block("Perlu tindakan", null, Ui.Row(8, Ui.Icon(G.Check, 14, Theme.Brush(Theme.Green)), Ui.Secondary("Tidak ada yang perlu ditindaklanjuti.", 13)))
            : Block("Perlu tindakan", Ui.Pill(todo.Children.Count.ToString()), todo));

        col.Children.Add(Block("Isi team", null, Composition(t)));
        return col;
    }

    private UIElement MemberSummaryTab(TeamSummary t)
    {
        var shared = SharedCount(t);
        var mine = MyProposals(t).Count;
        var tiles = Ui.Columns("*,*,*", 12,
            StatTile(G.Apps, Theme.Accent2, "Aset diterima", shared.ToString(), "baca-saja", () => Go(Tab.Assets)),
            StatTile(G.Bolt, Theme.Accent3, "Usulan saya", mine.ToString(), mine > 0 ? "menunggu ditinjau" : "belum ada", () => Go(Tab.Proposals)),
            StatTile(G.Person, RoleHex(TeamRole.Master), "Ketua", MasterLabel(t), "pengelola team", () => Go(Tab.Settings)));

        var how = Ui.Col(10,
            Bullet(G.Lock, "Aset team bersifat baca-saja dan diperbarui otomatis setiap sinkron."),
            Bullet(G.Key, "Item bertanda \"Tanpa rahasia\" tidak membawa password/key — isi kredensial Anda sendiri di editornya."),
            Bullet(G.Bolt, "Ingin menambah server ke team? Buka editor item pribadi → bagian Team → \"Usulkan ke team\"."),
            Bullet(G.Fingerprint, "Fingerprint server tidak dibagikan; GoShell tetap meminta verifikasi saat pertama kali terhubung."));

        return Ui.Col(18, tiles, Block("Cara kerja team", null, how), Block("Isi team", null, Composition(t)));
    }

    private UIElement Composition(TeamSummary t)
    {
        var wrap = Ui.Wrap(8, 8);
        foreach (var (kind, name, glyph, hex) in AssetKinds)
        {
            var n = kind == null ? ApiCount(t) : SharedOfKind(t, kind.Value);
            wrap.Children.Add(new Border
            {
                Background = Theme.Ink(0.05), CornerRadius = new CornerRadius(10), Padding = new Thickness(10, 7, 12, 7),
                Child = Ui.Row(8, Ui.TintIcon(glyph, hex, 22, 11, 6), Ui.Text(name, 12.5), Ui.Text(n.ToString(), 12.5, FontWeights.SemiBold)),
            });
        }
        return wrap;
    }

    // MARK: Aset (pengelola)

    private sealed class AssetDraft
    {
        public required int KindIndex;
        public TeamRecordKind? Kind => AssetKinds[KindIndex].Kind;
        public required string Id;
        public required string Title;
        public required string Subtitle;
        public required string Group;
        public required string SearchBlob;
        public required bool CanStripSecrets;
        public List<ApiRequestItem>? ApiRequests;
        public bool InTeam;
        public bool StripSecrets;
        public readonly bool OrigInTeam;
        public readonly bool OrigStripSecrets;

        public AssetDraft(bool inTeam, bool strip)
        {
            InTeam = OrigInTeam = inTeam;
            StripSecrets = OrigStripSecrets = strip;
        }

        public bool Changed => InTeam != OrigInTeam || (InTeam && StripSecrets != OrigStripSecrets);
    }

    private void EnsureDrafts(TeamSummary t)
    {
        if (_drafts != null && _draftsTeam == t.Id && _drafts.Any(d => d.Changed)) return;
        _draftsTeam = t.Id;
        var drafts = _drafts = [];
        foreach (var h in M.Hosts.Where(x => !IsMemberRecord(x.Id, x.TeamId)))
            drafts.Add(new AssetDraft(TeamOf(h.Id, h.TeamId) == t.Id, StripOf(h.Id, h.StripSecrets))
            {
                KindIndex = 0, Id = h.Id, Title = h.Title(),
                Subtitle = $"{h.Username}@{h.Hostname}" + (h.Port == 22 ? "" : $":{h.Port}") + (string.IsNullOrEmpty(h.Group) ? "" : $" · {h.Group}"),
                Group = string.IsNullOrWhiteSpace(h.Group) ? "" : h.Group!,
                SearchBlob = $"{h.Label} {h.Hostname} {h.Username} {h.Group} {h.Os} {string.Join(' ', h.Tags)}".ToLowerInvariant(),
                CanStripSecrets = true,
            });
        foreach (var k in M.Keys.Where(x => !IsMemberRecord(x.Id, x.TeamId)))
            drafts.Add(new AssetDraft(TeamOf(k.Id, k.TeamId) == t.Id, StripOf(k.Id, k.StripSecrets))
            {
                KindIndex = 1, Id = k.Id, Title = k.Label, Subtitle = $"{k.KeyType} · {k.Fingerprint}", Group = "",
                SearchBlob = $"{k.Label} {k.KeyType} {k.Fingerprint}".ToLowerInvariant(), CanStripSecrets = true,
            });
        foreach (var s in M.Snippets.Where(x => !IsMemberRecord(x.Id, x.TeamId)))
            drafts.Add(new AssetDraft(TeamOf(s.Id, s.TeamId) == t.Id, false)
            {
                KindIndex = 2, Id = s.Id, Title = s.Label, Subtitle = s.Command.Length > 80 ? s.Command[..80] + "…" : s.Command, Group = "",
                SearchBlob = $"{s.Label} {s.Command}".ToLowerInvariant(), CanStripSecrets = false,
            });
        foreach (var f in M.Forwards.Where(x => !IsMemberRecord(x.Id, x.TeamId)))
            drafts.Add(new AssetDraft(TeamOf(f.Id, f.TeamId) == t.Id, false)
            {
                KindIndex = 3, Id = f.Id, Title = f.Label, Subtitle = $"{f.BindAddress}:{f.BindPort} → {f.DestHost}:{f.DestPort}", Group = "",
                SearchBlob = $"{f.Label} {f.BindAddress} {f.DestHost}".ToLowerInvariant(), CanStripSecrets = false,
            });
        foreach (var c in M.Databases.Where(x => !IsMemberRecord(x.Id, x.TeamId)))
            drafts.Add(new AssetDraft(TeamOf(c.Id, c.TeamId) == t.Id, StripOf(c.Id, c.StripSecrets))
            {
                KindIndex = 4, Id = c.Id, Title = c.Title(), Subtitle = $"{c.Engine} · {c.Host}:{c.Port}", Group = "",
                SearchBlob = $"{c.Label} {c.Engine} {c.Host} {c.Database}".ToLowerInvariant(), CanStripSecrets = true,
            });

        // Koleksi API Client pribadi (beberapa koleksi bisa dibagikan ke team)
        var apiStore = ApiClientEngine.Load(M);
        var sharedApi = SharedApi(t).ToDictionary(e => e.Name, e => e, StringComparer.OrdinalIgnoreCase);
        foreach (var grp in apiStore.Requests.GroupBy(r => ApiFolders.Top(r.Collection), StringComparer.OrdinalIgnoreCase)) // dibagikan per koleksi teratas, subfolder ikut
        {
            var hit = sharedApi.TryGetValue(grp.Key, out var entry);
            var reqs = grp.ToList();
            drafts.Add(new AssetDraft(hit, hit ? entry!.StripSecrets : true)
            {
                KindIndex = 5, Id = grp.Key, Title = grp.Key, Subtitle = $"{reqs.Count} request API", Group = "",
                SearchBlob = $"{grp.Key} {string.Join(' ', reqs.Select(r => r.Name + " " + r.Url))}".ToLowerInvariant(),
                CanStripSecrets = true, ApiRequests = reqs,
            });
        }
    }

    private UIElement AssetsTab(TeamSummary t)
    {
        EnsureDrafts(t);
        var drafts = _drafts!;
        var chips = Ui.Wrap(6, 6);
        var list = Ui.Col(6);
        var counter = Ui.Text("", 12, fg: Theme.Text2);

        var hostGroups = drafts.Where(d => d.KindIndex == 0 && d.Group.Length > 0)
            .Select(d => d.Group).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(x => x).ToList();
        var groupCombo = new ComboBox { Width = 160 };
        groupCombo.Items.Add("Semua grup");
        groupCombo.Items.Add("(Tanpa grup)");
        foreach (var g in hostGroups) groupCombo.Items.Add(g);
        groupCombo.SelectedIndex = _assetGroup == AllGroups ? 0 : _assetGroup == NoGroup ? 1 : Math.Max(0, hostGroups.IndexOf(_assetGroup) + 2);

        var statusCombo = new ComboBox { Width = 200 };
        foreach (var s in new[] { "Semua status", "Dibagikan", "Belum dibagikan", "Dibagikan dengan rahasia" }) statusCombo.Items.Add(s);
        statusCombo.SelectedIndex = _assetStatus;

        List<AssetDraft> Visible()
        {
            var q = _assetQuery.Trim().ToLowerInvariant();
            return drafts.Where(d =>
                (_assetKind == 0 || d.KindIndex == _assetKind - 1)
                && (d.KindIndex != 0 || _assetGroup == AllGroups || (_assetGroup == NoGroup ? d.Group.Length == 0 : d.Group.Equals(_assetGroup, StringComparison.OrdinalIgnoreCase)))
                && _assetStatus switch { 1 => d.InTeam, 2 => !d.InTeam, 3 => d.InTeam && d.CanStripSecrets && !d.StripSecrets, _ => true }
                && (q.Length == 0 || d.SearchBlob.Contains(q))).ToList();
        }

        void RefreshChips()
        {
            chips.Children.Clear();
            for (var i = 0; i <= AssetKinds.Length; i++)
            {
                var idx = i;
                var name = i == 0 ? "Semua" : AssetKinds[i - 1].Name;
                var all = drafts.Count(d => i == 0 || d.KindIndex == i - 1);
                var on = drafts.Count(d => (i == 0 || d.KindIndex == i - 1) && d.InTeam);
                var label = $"{name}  {on}/{all}";
                chips.Children.Add(i == _assetKind
                    ? Ui.Primary(label, i == 0 ? null : AssetKinds[i - 1].Glyph, () => { _assetKind = idx; RefreshAll(); }).With(b => b.Padding = new Thickness(10, 5, 10, 6))
                    : Ui.Secondary(label, i == 0 ? null : AssetKinds[i - 1].Glyph, () => { _assetKind = idx; RefreshAll(); }).With(b => b.Padding = new Thickness(10, 5, 10, 6)));
            }
            groupCombo.Visibility = _assetKind == 1 && hostGroups.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        void RefreshList()
        {
            list.Children.Clear();
            var vis = Visible();
            counter.Text = $"{vis.Count} item tampil";
            if (vis.Count == 0)
            {
                list.Children.Add(Ui.Secondary(drafts.Count == 0
                    ? "Belum ada data pribadi untuk dibagikan. Tambahkan host, key, snippet, forward, atau database terlebih dahulu."
                    : "Tidak ada item yang cocok dengan filter.", 12.5, true).With(x => x.Margin = new Thickness(4, 16, 4, 16)));
                return;
            }
            foreach (var d in vis) list.Children.Add(AssetRow(d, RefreshAll));
        }

        void RefreshAll() { RefreshChips(); RefreshList(); RefreshAssetFooter(t); }

        var search = Ui.Search("Cari nama, IP, grup, tag…", _assetQuery, q => { _assetQuery = q; RefreshList(); }, 260);
        groupCombo.SelectionChanged += (_, _) =>
        {
            _assetGroup = groupCombo.SelectedIndex switch { 1 => NoGroup, var i when i >= 2 => hostGroups[i - 2], _ => AllGroups };
            RefreshList();
        };
        statusCombo.SelectionChanged += (_, _) => { _assetStatus = Math.Max(0, statusCombo.SelectedIndex); RefreshList(); };

        var bulk = Ui.Columns("Auto,Auto,Auto,*", 8,
            Ui.Secondary("Bagikan yang tampil", G.Check, () => { foreach (var d in Visible()) d.InTeam = true; RefreshAll(); }),
            Ui.Secondary("Cabut yang tampil", G.Close, () => { foreach (var d in Visible()) d.InTeam = false; RefreshAll(); }),
            Ui.Secondary("Tanpa rahasia", G.EyeOff, () => { foreach (var d in Visible().Where(x => x.InTeam && x.CanStripSecrets)) d.StripSecrets = true; RefreshAll(); })
                .With(b => ToolTipService.SetToolTip(b, "Item yang tampil & dibagikan dikirim tanpa password/private key")),
            counter.With(x => { x.HorizontalAlignment = HorizontalAlignment.Right; x.VerticalAlignment = VerticalAlignment.Center; }));

        RefreshAll();
        return Ui.Col(14,
            Ui.Secondary("Centang item untuk dibagikan ke semua anggota team ini. Perubahan baru dikirim setelah Simpan & sinkronkan.", 12.5, true),
            chips,
            Ui.Row(8, search, groupCombo, statusCombo),
            bulk,
            list);
    }

    private UIElement AssetRow(AssetDraft d, Action changed)
    {
        var (_, _, glyph, hex) = AssetKinds[d.KindIndex];
        var cb = new CheckBox { IsChecked = d.InTeam, MinWidth = 0, Padding = new Thickness(0), VerticalAlignment = VerticalAlignment.Center };
        cb.Checked += (_, _) => { d.InTeam = true; changed(); };
        cb.Unchecked += (_, _) => { d.InTeam = false; changed(); };

        UIElement? state = null;
        if (d.InTeam && d.CanStripSecrets)
            state = d.StripSecrets ? Ui.Badge("TANPA RAHASIA", "#94A3B8") : Ui.Badge("DENGAN RAHASIA", Theme.Orange);
        var changedBadge = d.Changed ? Ui.Badge(d.InTeam == d.OrigInTeam ? "DIUBAH" : d.InTeam ? "AKAN DIBAGIKAN" : "AKAN DICABUT", Theme.Accent2) : null;

        CheckBox? strip = null;
        if (d.CanStripSecrets && d.InTeam)
        {
            strip = new CheckBox { Content = "Tanpa rahasia", IsChecked = d.StripSecrets, MinWidth = 0 };
            ToolTipService.SetToolTip(strip, "Password/private key tidak ikut dikirim; anggota mengisi kredensial sendiri");
            strip.Checked += (_, _) => { d.StripSecrets = true; changed(); };
            strip.Unchecked += (_, _) => { d.StripSecrets = false; changed(); };
        }

        return new Border
        {
            Background = d.InTeam ? Theme.Ink(0.045) : Theme.Ink(0.02), CornerRadius = new CornerRadius(10),
            BorderBrush = d.Changed ? Theme.Brush(Theme.Accent2, 0.5) : Theme.CardStroke, BorderThickness = new Thickness(1),
            Padding = new Thickness(12, 8, 12, 8),
            Child = Ui.Columns("Auto,Auto,*,Auto", 12,
                cb,
                Ui.TintIcon(glyph, hex, 28, 13, 8),
                Ui.Col(1,
                    Ui.Row(6, Ui.Text(d.Title, 13, FontWeights.SemiBold), _assetKind == 0 ? Ui.Pill(AssetKinds[d.KindIndex].Name) : null, state, changedBadge),
                    Ui.Text(d.Subtitle, 11, fg: Theme.Text2, mono: true).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis)),
                strip),
        };
    }

    private void RefreshAssetFooter(TeamSummary t)
    {
        if (_assetFooter == null || _drafts == null) return;
        var changes = _drafts.Count(d => d.Changed);
        if (changes == 0) { _assetFooter.Visibility = Visibility.Collapsed; return; }
        var adds = _drafts.Count(d => d.InTeam && !d.OrigInTeam);
        var removes = _drafts.Count(d => !d.InTeam && d.OrigInTeam);
        var detail = string.Join(" · ", new[]
        {
            adds > 0 ? $"{adds} dibagikan" : null,
            removes > 0 ? $"{removes} dicabut" : null,
            changes - adds - removes > 0 ? $"{changes - adds - removes} diubah" : null,
        }.Where(x => x != null));
        _assetFooter.Child = Ui.Columns("Auto,*,Auto,Auto", 12,
            Ui.Icon(G.Info, 16, Theme.Brush(Theme.Accent2)),
            Ui.Col(1, Ui.Text($"{changes} perubahan belum disimpan", 13, FontWeights.SemiBold), Ui.Text(detail, 11.5, fg: Theme.Text2)),
            Ui.Secondary("Batalkan", null, () => { _drafts = null; Render(); }).With(b => b.IsEnabled = !_busy),
            Ui.Primary("Simpan & sinkronkan", G.Sync, () => _ = SaveAssets(t)).With(b => b.IsEnabled = !_busy));
        _assetFooter.Visibility = Visibility.Visible;
    }

    private async Task SaveAssets(TeamSummary t)
    {
        if (_drafts == null) return;
        var drafts = _drafts;
        if (TeamDemo.Enabled)
        {
            foreach (var d in drafts.Where(d => d.Changed && d.Kind != null))
            {
                if (d.InTeam) TeamDemo.SharedTeam[d.Id] = t.Id; else TeamDemo.SharedTeam.Remove(d.Id);
                if (d.InTeam && d.StripSecrets) TeamDemo.StripSecrets.Add(d.Id); else TeamDemo.StripSecrets.Remove(d.Id);
            }
            M.Flash("Mode demo: perubahan aset disimpan di memori");
            _drafts = null; Render();
            return;
        }

        var updates = drafts.Where(d => d.Kind != null && d.Changed)
            .Select(d => new TeamAssetUpdate(d.Kind!.Value, d.Id, d.InTeam, d.StripSecrets)).ToArray();
        var apiChanged = drafts.Any(d => d.Kind == null && d.Changed);
        if (updates.Length == 0 && !apiChanged) { M.Flash("Tidak ada perubahan aset team"); return; }

        _busy = true; Render();
        try
        {
            uint changed = 0;
            if (updates.Length > 0) changed += M.TeamApplyAssetUpdates(t.Id, updates);
            if (apiChanged)
            {
                var entries = drafts.Where(d => d.Kind == null && d.InTeam && d.ApiRequests != null)
                    .Select(d => new ApiClientEngine.SharedApiCollectionEntry(d.Title, d.StripSecrets,
                        ApiClientEngine.ExportPostmanV21(d.Title, d.ApiRequests!, stripSecrets: d.StripSecrets)))
                    .ToList();
                M.TeamSetApiShared(t.Id, ApiClientEngine.BuildTeamApiCollectionsJson(entries));
                changed++;
            }
            _drafts = null;
            await M.TeamSyncAll();
            M.Flash($"{changed} aset team diperbarui & disinkronkan ke GoCloud/Nextcloud");
        }
        catch (Exception e) { M.Flash("Gagal menyinkronkan aset team: " + Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    // MARK: Aset team (anggota, baca-saja)

    private sealed record ReadItem(int KindIndex, string Title, string Subtitle, bool Strip, string Blob);

    private List<ReadItem> TeamItems(TeamSummary t)
    {
        var items = new List<ReadItem>();
        foreach (var h in M.Hosts.Where(x => TeamOf(x.Id, x.TeamId) == t.Id))
            items.Add(new(0, h.Title(), $"{h.Username}@{h.Hostname}" + (h.Port == 22 ? "" : $":{h.Port}"), StripOf(h.Id, h.StripSecrets), $"{h.Label} {h.Hostname} {h.Group}"));
        foreach (var k in M.Keys.Where(x => TeamOf(x.Id, x.TeamId) == t.Id))
            items.Add(new(1, k.Label, $"{k.KeyType} · {k.Fingerprint}", StripOf(k.Id, k.StripSecrets), k.Label));
        foreach (var s in M.Snippets.Where(x => TeamOf(x.Id, x.TeamId) == t.Id))
            items.Add(new(2, s.Label, s.Command.Length > 80 ? s.Command[..80] + "…" : s.Command, false, $"{s.Label} {s.Command}"));
        foreach (var f in M.Forwards.Where(x => TeamOf(x.Id, x.TeamId) == t.Id))
            items.Add(new(3, f.Label, $"{f.BindAddress}:{f.BindPort} → {f.DestHost}:{f.DestPort}", false, f.Label));
        foreach (var c in M.Databases.Where(x => TeamOf(x.Id, x.TeamId) == t.Id))
            items.Add(new(4, c.Title(), $"{c.Engine} · {c.Host}:{c.Port}", StripOf(c.Id, c.StripSecrets), $"{c.Label} {c.Host}"));
        foreach (var a in SharedApi(t))
            items.Add(new(5, a.Name, "Koleksi API Client", a.StripSecrets, a.Name));
        return items;
    }

    private UIElement MemberAssetsTab(TeamSummary t)
    {
        var items = TeamItems(t);
        var list = Ui.Col(6);
        var query = "";
        void Refresh()
        {
            list.Children.Clear();
            var q = query.Trim().ToLowerInvariant();
            var vis = items.Where(i => q.Length == 0 || i.Blob.ToLowerInvariant().Contains(q) || i.Subtitle.ToLowerInvariant().Contains(q)).ToList();
            if (vis.Count == 0)
            {
                list.Children.Add(Ui.Secondary(items.Count == 0 ? "Ketua belum membagikan aset ke team ini. Sinkronkan untuk memeriksa pembaruan." : "Tidak ada item yang cocok.", 12.5, true)
                    .With(x => x.Margin = new Thickness(4, 16, 4, 16)));
                return;
            }
            foreach (var grp in vis.GroupBy(i => i.KindIndex).OrderBy(g => g.Key))
            {
                list.Children.Add(Ui.Caps($"{AssetKinds[grp.Key].Name} · {grp.Count()}").With(x => x.Margin = new Thickness(2, 8, 0, 2)));
                foreach (var i in grp)
                    list.Children.Add(ListRow(Ui.Columns("Auto,*,Auto", 12,
                        Ui.TintIcon(AssetKinds[i.KindIndex].Glyph, AssetKinds[i.KindIndex].Hex, 28, 13, 8),
                        Ui.Col(1, Ui.Text(i.Title, 13, FontWeights.SemiBold), Ui.Text(i.Subtitle, 11, fg: Theme.Text2, mono: true).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis)),
                        i.Strip ? Ui.Badge("TANPA RAHASIA", "#94A3B8").With(b => ToolTipService.SetToolTip(b, "Isi kredensial Anda sendiri di editor item ini")) : null)));
            }
        }
        Refresh();
        return Ui.Col(14,
            Ui.Columns("*,Auto", 10,
                Ui.Secondary($"Aset dari {MasterLabel(t)}. Baca-saja; berubah otomatis saat Ketua memperbarui dan Anda sinkron.", 12.5, true),
                Ui.Search("Cari aset…", "", q => { query = q; Refresh(); }, 240)),
            list);
    }

    // MARK: Anggota

    private UIElement MembersTab(TeamSummary t)
    {
        var isMaster = t.Role == TeamRole.Master;
        var members = Members(t.Id);
        var list = Ui.Col(6);

        bool Match(TeamMemberInfo m)
        {
            var q = _memberQuery.Trim();
            return q.Length == 0 || $"{m.DisplayName} {m.Email} {m.Login}".Contains(q, StringComparison.OrdinalIgnoreCase);
        }

        void Refresh()
        {
            list.Children.Clear();
            var active = members.Where(m => m.Status == TeamMemberStatus.Active && Match(m)).ToArray();
            var pending = members.Where(m => m.Status == TeamMemberStatus.Pending && Match(m)).ToArray();
            var masterLabel = MasterLabel(t);
            var showMaster = _memberQuery.Trim().Length == 0 || $"{masterLabel} {t.MasterLogin}".Contains(_memberQuery.Trim(), StringComparison.OrdinalIgnoreCase);

            list.Children.Add(Ui.Caps($"Aktif · {active.Length + (showMaster ? 1 : 0)}").With(x => x.Margin = new Thickness(2, 4, 0, 2)));
            if (showMaster)
                list.Children.Add(ListRow(Ui.Columns("Auto,*,Auto", 12,
                    Ui.Avatar(masterLabel, t.MasterLogin, 34),
                    Ui.Col(2, Ui.Row(8, Ui.Text(masterLabel, 13.5, FontWeights.SemiBold), RoleBadge(TeamRole.Master)),
                        Ui.Text(masterLabel.Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase) ? "Pemilik team" : $"Pemilik team · akun {t.MasterLogin}", 11.5, fg: Theme.Text2)),
                    Ui.Pill("Dilindungi"))));
            foreach (var m in active) list.Children.Add(MemberRow(t, m, isMaster));
            if (active.Length == 0 && _memberQuery.Trim().Length == 0)
                list.Children.Add(Ui.Secondary("Belum ada anggota aktif selain Ketua.", 12.5).With(x => x.Margin = new Thickness(4, 6, 4, 6)));

            if (pending.Length > 0)
            {
                list.Children.Add(Ui.Caps($"Undangan menunggu · {pending.Length}").With(x => x.Margin = new Thickness(2, 14, 0, 2)));
                foreach (var m in pending) list.Children.Add(MemberRow(t, m, isMaster));
            }
            if (list.Children.Count <= 1 && !showMaster)
                list.Children.Add(Ui.Secondary("Tidak ada anggota yang cocok.", 12.5));
        }

        Refresh();
        var invite = Ui.Primary("Undang anggota", G.Add, () => _ = InviteDialog(t)).With(b => b.IsEnabled = !_busy);
        var legend = Ui.Secondary(isMaster
            ? "Ketua menetapkan Admin dari daftar peran. Admin mengelola aset & anggota biasa, tetapi tidak bisa mengeluarkan Ketua/Admin atau membubarkan team."
            : "Sebagai Admin Anda dapat mengundang dan mengeluarkan anggota biasa. Pengeluaran diselesaikan (rotasi kunci) di perangkat Ketua saat Ketua sinkron.", 12, true);
        return Ui.Col(14,
            Ui.Columns("*,Auto", 10, Ui.Search("Cari nama atau email…", _memberQuery, q => { _memberQuery = q; Refresh(); }, 280).With(s => s.HorizontalAlignment = HorizontalAlignment.Left), invite),
            list,
            legend);
    }

    private UIElement MemberRow(TeamSummary t, TeamMemberInfo m, bool viewerIsMaster)
    {
        var login = m.Login;
        var title = MemberTitle(m);
        var active = m.Status == TeamMemberStatus.Active;
        var isAdmin = m.Role == TeamRole.Admin;
        var email = !string.IsNullOrWhiteSpace(m.Email) && !m.Email.Equals(title, StringComparison.OrdinalIgnoreCase) ? m.Email : null;

        var sub = active
            ? string.Join("  ·  ", new[] { email, m.JoinedAt is { } j ? "bergabung " + Ui.FromMs(j).LocalDateTime.ToString("d MMM yyyy", Id) : null }.Where(x => x != null))
            : string.Join("  ·  ", new[] { email, $"diundang {Ui.Relative(Ui.FromMs(m.InvitedAt))}", "kode belum dimasukkan" }.Where(x => x != null));
        if (sub.Length == 0) sub = $"akun {login}";

        // Ketua bisa mengeluarkan semua anggota; Admin hanya anggota biasa
        var canRemove = viewerIsMaster || !isAdmin;

        UIElement role;
        if (viewerIsMaster && active)
        {
            var combo = new ComboBox { Width = 124, VerticalAlignment = VerticalAlignment.Center, IsEnabled = !_busy };
            combo.Items.Add("Anggota");
            combo.Items.Add("Admin");
            combo.SelectedIndex = isAdmin ? 1 : 0;
            combo.SelectionChanged += (_, _) => SetMemberRole(t, m, combo.SelectedIndex == 1 ? TeamRole.Admin : TeamRole.Member);
            ToolTipService.SetToolTip(combo, "Peran anggota");
            role = combo;
        }
        else role = active ? RoleBadge(m.Role) : Ui.Badge("MENUNGGU", Theme.Orange);

        var menu = new MenuFlyout();
        if (active && m.Fingerprint.Length > 0)
            menu.Items.Add(MenuItem("Salin sidik identitas", G.Fingerprint, () => { Ui.CopyText(m.Fingerprint); M.Flash("Sidik identitas disalin"); }));
        if (!active)
            menu.Items.Add(MenuItem("Buat kode undangan baru", G.Refresh, () => _ = ReinviteMember(t, login)));
        if (canRemove)
        {
            if (menu.Items.Count > 0) menu.Items.Add(new MenuFlyoutSeparator());
            menu.Items.Add(MenuItem(active ? "Keluarkan dari team…" : "Batalkan undangan…", G.Delete, () => _ = RemoveMember(t, login, title), danger: true));
        }
        var more = menu.Items.Count == 0 ? null : Ui.IconBtn(G.More, "Aksi anggota", () => { }).With(b => { b.Flyout = menu; b.IsEnabled = !_busy; });

        UIElement? reinvite = active ? null : Ui.Secondary("Kode baru", G.Refresh, () => _ = ReinviteMember(t, login)).With(b => b.IsEnabled = !_busy);

        var name = Ui.Col(2,
            Ui.Row(8, Ui.Text(title, 13.5, FontWeights.SemiBold)),
            Ui.Text(sub, 11.5, fg: Theme.Text2).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis));
        if (active && m.Fingerprint.Length > 0) ToolTipService.SetToolTip(name, $"Akun {login}\nSidik identitas: {m.Fingerprint}");

        return ListRow(Ui.Columns("Auto,*,Auto,Auto,Auto", 12,
            Ui.Avatar(title, active ? (m.Email.Length > 0 ? m.Email : login) : null, 34),
            name, reinvite, role, more));
    }

    // MARK: Usulan (pengelola)

    private UIElement ProposalsTab(TeamSummary t)
    {
        var all = Proposals(t.Id);
        var pending = all.Where(p => p.Decision == TeamReviewDecision.Pending).ToArray();
        var kept = all.Where(p => p.Decision == TeamReviewDecision.KeepMember).ToArray();
        var source = _propView == 0 ? pending : kept;

        var logins = source.Select(p => p.MemberLogin).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(x => x).ToList();
        if (_propMember != null && !logins.Contains(_propMember, StringComparer.OrdinalIgnoreCase)) _propMember = null;
        var vis = source.Where(p => _propMember == null || p.MemberLogin.Equals(_propMember, StringComparison.OrdinalIgnoreCase)).ToArray();

        var seg = Ui.Segmented([$"Baru · {pending.Length}", $"Milik anggota · {kept.Length}"], _propView, i => { _propView = i; _propMember = null; Render(); });
        seg.Width = 340;
        seg.HorizontalAlignment = HorizontalAlignment.Left;

        var memberCombo = new ComboBox { Width = 200, VerticalAlignment = VerticalAlignment.Center };
        memberCombo.Items.Add("Semua anggota");
        foreach (var l in logins) memberCombo.Items.Add(ResolveMemberLabel(t.Id, l));
        memberCombo.SelectedIndex = _propMember == null ? 0 : logins.FindIndex(l => l.Equals(_propMember, StringComparison.OrdinalIgnoreCase)) + 1;
        memberCombo.SelectionChanged += (_, _) => { _propMember = memberCombo.SelectedIndex <= 0 ? null : logins[memberCombo.SelectedIndex - 1]; Render(); };
        memberCombo.Visibility = logins.Count > 1 ? Visibility.Visible : Visibility.Collapsed;

        UIElement? bulk = _propView == 0 && vis.Length > 1
            ? Ui.Secondary($"Integrasikan semua ({vis.Length})", G.Check, () => _ = IntegrateAll(t, vis)).With(b => b.IsEnabled = !_busy)
            : null;

        var list = Ui.Col(8);
        if (vis.Length == 0)
            list.Children.Add(Ui.EmptyState(_propView == 0 ? G.Check : G.Person,
                _propView == 0 ? "Tidak ada usulan baru" : "Belum ada item milik anggota",
                _propView == 0 ? "Anggota mengusulkan item pribadinya lewat editor → bagian Team. Sinkronkan untuk memeriksa usulan terbaru."
                               : "Usulan yang Anda biarkan menjadi milik anggota akan tampil di sini secara baca-saja."));
        else
            foreach (var p in vis) list.Children.Add(ProposalRow(t, p, keptView: _propView == 1));

        return Ui.Col(14,
            Ui.Columns("Auto,*,Auto,Auto", 10, seg, null, memberCombo, bulk),
            Ui.Secondary(_propView == 0
                ? "Integrasikan = item menjadi data team dan dikirim ke semua anggota. Biarkan = tetap milik anggota, tetap terlihat baca-saja oleh pengelola."
                : "Item ini tetap milik anggota. Anda bisa mengintegrasikannya ke data team kapan saja.", 12.5, true),
            list);
    }

    private UIElement ProposalRow(TeamSummary t, TeamProposalItem p, bool keptView)
    {
        var k = KindIndex(p.Kind);
        var info = Ui.Col(3,
            Ui.Row(6, Ui.Text(p.Label, 13.5, FontWeights.SemiBold), Ui.Pill(AssetKinds[k].Name),
                p.HasSecrets ? Ui.Badge("BERISI RAHASIA", Theme.Orange) : null),
            Ui.Text($"dari {ResolveMemberLabel(t.Id, p.MemberLogin)}  ·  {Ui.Relative(Ui.FromMs(p.UpdatedAt))}", 11.5, fg: Theme.Text2),
            Ui.Text(p.Summary, 11.5, fg: Theme.Text2, mono: true).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis));

        var strip = new CheckBox { Content = "Tanpa rahasia", IsChecked = false, MinWidth = 0, VerticalAlignment = VerticalAlignment.Center };
        ToolTipService.SetToolTip(strip, "Password/private key tidak ikut dibagikan ke anggota lain");
        var integrate = Ui.Primary("Integrasikan", G.Check, () => Decide(t, p, true, strip.IsChecked == true)).With(b => b.IsEnabled = !_busy);
        UIElement? keep = keptView ? null : Ui.Secondary("Biarkan", null, () => Decide(t, p, false, false))
            .With(b => { b.IsEnabled = !_busy; ToolTipService.SetToolTip(b, "Biarkan tetap milik anggota (baca-saja bagi pengelola)"); });

        return ListRow(Ui.Columns("Auto,*,Auto", 12,
            Ui.TintIcon(AssetKinds[k].Glyph, AssetKinds[k].Hex, 32, 14, 9),
            info,
            Ui.Row(8, p.HasSecrets ? strip : null, keep, integrate)));
    }

    private void Decide(TeamSummary t, TeamProposalItem p, bool integrate, bool stripSecrets)
    {
        try
        {
            if (TeamDemo.Enabled) { TeamDemo.Decide(p, integrate); Render(); }
            else M.TeamDecideProposal(t.Id, p.MemberLogin, p.Kind, p.RecordId, integrate, stripSecrets);
            M.Flash(integrate ? $"“{p.Label}” diintegrasikan ke data team — sinkronkan agar diterima anggota" : $"“{p.Label}” dibiarkan sebagai milik anggota");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    private async Task IntegrateAll(TeamSummary t, TeamProposalItem[] items)
    {
        var secrets = items.Count(p => p.HasSecrets);
        if (!await Ui.Confirm($"Integrasikan {items.Length} usulan?",
            "Semua item yang tampil menjadi data team dan dikirim ke semua anggota pada sinkron berikutnya."
            + (secrets > 0 ? $"\n\n{secrets} item berisi rahasia (password/key) dan akan ikut dibagikan. Integrasikan satu per satu bila ingin memilih \"Tanpa rahasia\"." : ""),
            "Integrasikan", destructive: false)) return;
        foreach (var p in items)
        {
            try
            {
                if (TeamDemo.Enabled) TeamDemo.Decide(p, true);
                else M.TeamDecideProposal(t.Id, p.MemberLogin, p.Kind, p.RecordId, integrate: true, stripSecrets: false);
            }
            catch (Exception e) { M.Flash(Errors.Text(e)); return; }
        }
        M.Flash($"{items.Length} usulan diintegrasikan — sinkronkan agar diterima anggota");
        Render();
    }

    // MARK: Usulan saya (anggota)

    private sealed record MyItem(int KindIndex, string Title, string Subtitle);

    private List<MyItem> MyProposals(TeamSummary t)
    {
        var l = new List<MyItem>();
        foreach (var h in M.Hosts.Where(x => ProposedOf(x.Id, x.ProposedTeamId) == t.Id)) l.Add(new(0, h.Title(), $"{h.Username}@{h.Hostname}"));
        foreach (var k in M.Keys.Where(x => ProposedOf(x.Id, x.ProposedTeamId) == t.Id)) l.Add(new(1, k.Label, k.KeyType.ToString()));
        foreach (var s in M.Snippets.Where(x => ProposedOf(x.Id, x.ProposedTeamId) == t.Id)) l.Add(new(2, s.Label, s.Command.Length > 80 ? s.Command[..80] + "…" : s.Command));
        foreach (var f in M.Forwards.Where(x => ProposedOf(x.Id, x.ProposedTeamId) == t.Id)) l.Add(new(3, f.Label, $"{f.BindAddress}:{f.BindPort} → {f.DestHost}:{f.DestPort}"));
        foreach (var c in M.Databases.Where(x => ProposedOf(x.Id, x.ProposedTeamId) == t.Id)) l.Add(new(4, c.Title(), $"{c.Engine} · {c.Host}:{c.Port}"));
        return l;
    }

    private UIElement MyProposalsTab(TeamSummary t)
    {
        var items = MyProposals(t);
        var list = Ui.Col(6);
        if (items.Count == 0)
            list.Children.Add(Ui.EmptyState(G.Bolt, "Belum ada usulan",
                "Buka editor host, SSH key, snippet, forward, atau database pribadi Anda → bagian Team → pilih \"Usulkan ke team\" lalu simpan dan sinkronkan."));
        foreach (var i in items)
            list.Children.Add(ListRow(Ui.Columns("Auto,*,Auto", 12,
                Ui.TintIcon(AssetKinds[i.KindIndex].Glyph, AssetKinds[i.KindIndex].Hex, 28, 13, 8),
                Ui.Col(1, Ui.Text(i.Title, 13, FontWeights.SemiBold), Ui.Text(i.Subtitle, 11, fg: Theme.Text2, mono: true).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis)),
                Ui.Badge("DIUSULKAN", Theme.Accent3))));
        return Ui.Col(14,
            Ui.Secondary($"Item pribadi yang Anda usulkan ke team ini. {MasterLabel(t)} memutuskan apakah item diintegrasikan ke data team atau tetap milik Anda.", 12.5, true),
            list);
    }

    // MARK: Pengaturan

    private UIElement SettingsTab(TeamSummary t)
    {
        UIElement Kv(string k, UIElement v) => Ui.Columns("180,*", 12, Ui.Text(k, 12.5, fg: Theme.Text2), v);
        var info = Ui.Col(10,
            Kv("Nama team", Ui.Text(t.Name, 13, FontWeights.SemiBold)),
            Kv("Peran Anda", RoleBadge(t.Role).With(b => b.HorizontalAlignment = HorizontalAlignment.Left)),
            Kv("Ketua", Ui.Text(MasterLabel(t) + (MasterLabel(t).Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase) ? "" : $"  ({t.MasterLogin})"), 13)),
            Kv("Server", Ui.Text($"{t.Server}  ·  GoCloud/Nextcloud", 13)),
            Kv("Anggota", Ui.Text(IsManager(t) ? $"{t.MemberCount + 1} orang (termasuk Ketua)" : "Daftar anggota hanya terlihat oleh Ketua & Admin", 13)),
            Kv("Versi kunci enkripsi", Ui.Col(2, Ui.Text($"Versi {t.Epoch}", 13),
                Ui.Secondary("Naik otomatis setiap ada anggota yang dikeluarkan, sehingga anggota lama tidak bisa membaca data baru.", 11.5, true))));

        var roles = Ui.Col(10,
            RoleLine(TeamRole.Master, "Mengelola aset dan anggota, menetapkan Admin, meninjau usulan. Satu-satunya yang bisa membubarkan team."),
            RoleLine(TeamRole.Admin, "Mengelola aset, mengundang dan mengeluarkan anggota biasa, meninjau usulan. Tidak bisa mengeluarkan Ketua/Admin atau membubarkan team."),
            RoleLine(TeamRole.Member, "Menerima aset team (baca-saja) dan mengusulkan item pribadi untuk ditinjau."));

        var security = Ui.Col(10,
            Bullet(G.Lock, "Data team dienkripsi end-to-end dengan kunci team; server GoCloud/Nextcloud hanya menyimpan berkas terenkripsi."),
            Bullet(G.Link, "Kode undangan sekali pakai dan tidak pernah disimpan di server — kirim lewat jalur terpisah."),
            Bullet(G.Fingerprint, "Fingerprint/known_hosts tidak dibagikan; tiap perangkat memverifikasi server sendiri."));

        var isMaster = t.Role == TeamRole.Master;
        var danger = new Border
        {
            CornerRadius = new CornerRadius(14), Padding = new Thickness(16), BorderThickness = new Thickness(1),
            BorderBrush = Theme.Brush(Theme.Red, 0.45), Background = Theme.Brush(Theme.Red, 0.05),
            Child = Ui.Columns("*,Auto", 12,
                Ui.Col(3,
                    Ui.Text(isMaster ? "Bubarkan team" : "Keluar dari team", 14, FontWeights.SemiBold),
                    Ui.Secondary(isMaster
                        ? "Mencabut akses semua anggota dan menghapus folder team di Nextcloud. Anda memilih apakah aset kembali menjadi pribadi atau dihapus."
                        : "Semua data team ini dihapus dari perangkat Anda. Data pribadi Anda tetap aman.", 12, true)),
                isMaster
                    ? Ui.Secondary("Bubarkan…", G.Delete, () => _ = Dissolve(t), Theme.Brush(Theme.Red)).With(b => b.IsEnabled = !_busy)
                    : Ui.Secondary("Keluar…", G.SignOut, () => _ = Leave(t), Theme.Brush(Theme.Red)).With(b => b.IsEnabled = !_busy)),
        };

        return Ui.Col(18,
            Block("Informasi team", null, info),
            Block("Hak akses peran", null, roles),
            Block("Keamanan", null, security),
            Ui.Col(8, Ui.Caps("Zona berbahaya"), danger));
    }

    // MARK: Komponen kecil

    private static Border Block(string title, UIElement? trailing, UIElement body) =>
        Ui.Card(Ui.Col(12, Ui.Row(8, Ui.Text(title, 15, FontWeights.SemiBold), trailing), body));

    private static Border ListRow(UIElement content) => Ui.HoverCard(content, 10, 10).With(b => b.Padding = new Thickness(12, 9, 12, 9));

    private static Button StatTile(string glyph, string hex, string label, string value, string sub, Action click)
    {
        var content = Ui.Col(6,
            Ui.Row(8, Ui.TintIcon(glyph, hex, 24, 12, 7), Ui.Text(label, 12, fg: Theme.Text2)),
            Ui.Text(value, 24, FontWeights.Bold).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis),
            Ui.Text(sub, 11.5, fg: Theme.Text2).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis));
        var b = Ui.Plain(content, click, new Thickness(14, 12, 14, 12));
        b.HorizontalAlignment = HorizontalAlignment.Stretch;
        b.Background = Theme.Card;
        b.BorderBrush = Theme.CardStroke;
        b.BorderThickness = new Thickness(1);
        b.CornerRadius = new CornerRadius(12);
        b.Resources["ButtonBackgroundPointerOver"] = Theme.CardHover;
        return b;
    }

    private static UIElement Step(int n, bool done, string title, string sub, UIElement? action)
    {
        UIElement mark = done
            ? Ui.TintIcon(G.Check, Theme.Green, 26, 12, 13)
            : new Border
            {
                Width = 26, Height = 26, CornerRadius = new CornerRadius(13), BorderThickness = new Thickness(1.5), BorderBrush = Theme.Ink(0.25),
                Child = Ui.Text(n.ToString(), 12, FontWeights.SemiBold, Theme.Text2).With(x => { x.HorizontalAlignment = HorizontalAlignment.Center; x.VerticalAlignment = VerticalAlignment.Center; }),
            };
        return Ui.Columns("Auto,*,Auto", 12, mark,
            Ui.Col(1, Ui.Text(title, 13, FontWeights.SemiBold, done ? Theme.Text2 : Theme.Text), Ui.Text(sub, 11.5, fg: Theme.Text2, wrap: true)),
            action).With(g => g.Padding = new Thickness(0, 6, 0, 6));
    }

    private static UIElement Bullet(string glyph, string text) =>
        Ui.Columns("Auto,*", 10, Ui.Icon(glyph, 14, Theme.Text2).With(i => i.Margin = new Thickness(0, 2, 0, 0)), Ui.Text(text, 12.5, wrap: true));

    private static UIElement RoleLine(TeamRole role, string text) =>
        Ui.Columns("90,*", 12, RoleBadge(role).With(b => { b.HorizontalAlignment = HorizontalAlignment.Left; b.VerticalAlignment = VerticalAlignment.Top; b.Margin = new Thickness(0, 2, 0, 0); }),
            Ui.Text(text, 12.5, wrap: true));

    private static MenuFlyoutItem MenuItem(string text, string glyph, Action click, bool danger = false)
    {
        var item = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = glyph } };
        if (danger) item.Foreground = Theme.Brush(Theme.Red);
        item.Click += (_, _) => click();
        return item;
    }

    private static string RoleText(TeamRole r) => r switch { TeamRole.Master => "Ketua", TeamRole.Admin => "Admin", _ => "Anggota" };
    private static string RoleHex(TeamRole r) => r switch { TeamRole.Master => "#A855F7", TeamRole.Admin => "#3B82F6", _ => "#06B6D4" };
    private static Border RoleBadge(TeamRole r) => Ui.Badge(RoleText(r).ToUpperInvariant(), RoleHex(r));

    private static int KindIndex(TeamRecordKind k) => Array.FindIndex(AssetKinds, x => x.Kind == k);

    private IEnumerable<ApiClientEngine.SharedApiCollectionEntry> SharedApi(TeamSummary t) =>
        TeamDemo.Enabled ? [] : ApiClientEngine.ParseTeamApiCollections(M.TeamApiBundles().FirstOrDefault(b => b.TeamId == t.Id)?.Json);

    private int ApiCount(TeamSummary t) => SharedApi(t).Count();

    private int SharedOfKind(TeamSummary t, TeamRecordKind k) => k switch
    {
        TeamRecordKind.Host => M.Hosts.Count(x => TeamOf(x.Id, x.TeamId) == t.Id),
        TeamRecordKind.SshKey => M.Keys.Count(x => TeamOf(x.Id, x.TeamId) == t.Id),
        TeamRecordKind.Snippet => M.Snippets.Count(x => TeamOf(x.Id, x.TeamId) == t.Id),
        TeamRecordKind.PortForward => M.Forwards.Count(x => TeamOf(x.Id, x.TeamId) == t.Id),
        _ => M.Databases.Count(x => TeamOf(x.Id, x.TeamId) == t.Id),
    };

    private int SharedCount(TeamSummary t) =>
        AssetKinds.Where(k => k.Kind != null).Sum(k => SharedOfKind(t, k.Kind!.Value)) + ApiCount(t);

    private int SharedWithSecrets(TeamSummary t) =>
        M.Hosts.Count(x => TeamOf(x.Id, x.TeamId) == t.Id && !StripOf(x.Id, x.StripSecrets))
        + M.Keys.Count(x => TeamOf(x.Id, x.TeamId) == t.Id && !StripOf(x.Id, x.StripSecrets))
        + M.Databases.Count(x => TeamOf(x.Id, x.TeamId) == t.Id && !StripOf(x.Id, x.StripSecrets))
        + SharedApi(t).Count(a => !a.StripSecrets);

    private static string MemberTitle(TeamMemberInfo m) =>
        !string.IsNullOrWhiteSpace(m.DisplayName) && !m.DisplayName.Trim().Equals(m.Login, StringComparison.OrdinalIgnoreCase)
            ? m.DisplayName.Trim()
            : !string.IsNullOrWhiteSpace(m.Email) ? m.Email.Trim()
            : !string.IsNullOrWhiteSpace(m.DisplayName) ? m.DisplayName.Trim()
            : m.Login;

    private string MasterLabel(TeamSummary t)
    {
        if (!string.IsNullOrWhiteSpace(t.MasterDisplay) && !t.MasterDisplay.Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase))
            return t.MasterDisplay;
        if (t.Role == TeamRole.Master)
        {
            if (Nextcloud.Current is { } nc && !nc.PreferredName.Equals(nc.LoginName, StringComparison.OrdinalIgnoreCase))
                return nc.PreferredName;
            if (!string.IsNullOrWhiteSpace(M.ProfileName) && !M.ProfileName.Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase))
                return M.ProfileName;
        }
        return string.IsNullOrWhiteSpace(t.MasterDisplay) ? t.MasterLogin : t.MasterDisplay;
    }

    private string ResolveMemberLabel(string teamId, string login) =>
        Members(teamId).FirstOrDefault(m => m.Login.Equals(login, StringComparison.OrdinalIgnoreCase)) is { } m ? MemberTitle(m) : login;

    // MARK: Aksi & dialog

    private void SetMemberRole(TeamSummary t, TeamMemberInfo member, TeamRole role)
    {
        if (member.Role == role) return;
        try
        {
            if (TeamDemo.Enabled) TeamDemo.SetRole(t.Id, member.Login, role);
            else M.TeamSetMemberRole(t.Id, member.Login, role);
            var who = MemberTitle(member);
            M.Flash(role == TeamRole.Admin
                ? $"“{who}” ditetapkan sebagai Admin — sinkronkan agar berlaku di perangkatnya"
                : $"Peran Admin “{who}” dicabut menjadi Anggota — sinkronkan untuk memperbarui");
            if (TeamDemo.Enabled) Render();
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); Render(); }
    }

    private async Task SyncTeams()
    {
        if (TeamDemo.Enabled) { M.Flash("Mode demo: sinkronisasi team disimulasikan"); return; }
        _busy = true; Render();
        try
        {
            var r = await M.TeamSyncAll();
            var parts = new List<string>();
            if (r.MembersActivated > 0) parts.Add($"{r.MembersActivated} anggota baru aktif");
            if (r.NewProposals > 0) parts.Add($"{r.NewProposals} usulan baru");
            if (r.LocalChanged && parts.Count == 0 && r.RevokedTeams.Length == 0) parts.Add("data team diperbarui");
            M.Flash(parts.Count > 0 ? "Sync team: " + string.Join(", ", parts) : "Sync team selesai (tidak ada perubahan)");
            if (AppModel.RevokedNotice(r) is { } revoked) await ShowInfo("Akses Team Dicabut", revoked);
            if (r.Warnings.Length > 0)
                await ShowInfo("Peringatan Sync Team", string.Join("\n• ", new[] { "" }.Concat(r.Warnings)).TrimStart());
        }
        catch (Exception e) { M.Flash("Sync team gagal: " + Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task CreateDialog()
    {
        if (TeamDemo.Enabled) { M.Flash("Mode demo: membuat team tidak tersedia"); return; }
        var box = Ui.Field("Nama team (mis. Tim CSIRT)");
        var dlg = Ui.Dialog("Buat team baru",
            Ui.Col(8, Ui.Secondary("Akun GoCloud/Nextcloud Anda menjadi Ketua team ini. Setelah dibuat, pilih aset yang dibagikan lalu undang anggota.", 12.5, true), box),
            "Buat team");
        dlg.DefaultButton = ContentDialogButton.Primary;
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        _busy = true; Render();
        try
        {
            var t = await M.TeamCreate(box.Text);
            _selectedId = t.Id;
            _tab = Tab.Summary;
            M.Flash($"Team “{t.Name}” dibuat — ikuti langkah awal di Ringkasan");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task InviteDialog(TeamSummary t)
    {
        var box = Ui.Field("Username atau email akun GoCloud/Nextcloud");
        var dlg = Ui.Dialog($"Undang anggota ke {t.Name}",
            Ui.Col(8,
                Ui.Secondary($"Akun harus terdaftar di server yang sama ({t.Server}). Anggota yang bergabung otomatis menerima semua aset yang dibagikan ke team ini.", 12.5, true),
                box),
            "Buat kode undangan");
        dlg.DefaultButton = ContentDialogButton.Primary;
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        await Invite(t, box.Text.Trim());
    }

    private Task ReinviteMember(TeamSummary t, string memberLogin) => Invite(t, memberLogin);

    private async Task Invite(TeamSummary t, string login)
    {
        if (TeamDemo.Enabled)
        {
            await ShowInviteCodeDialog(new TeamInviteResult("DEMO-ABCD-EFGH", login));
            return;
        }
        _busy = true; Render();
        try { await ShowInviteCodeDialog(await M.TeamInvite(t.Id, login)); }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task ShowInviteCodeDialog(TeamInviteResult inv)
    {
        var codeBox = new TextBox { Text = inv.InviteCode, IsReadOnly = true, FontFamily = Theme.MonoFont, FontSize = 18 };
        var copy = Ui.Secondary("Salin kode", G.Copy, () =>
        {
            Ui.CopySecret(inv.InviteCode, clearAfterSeconds: 60);
            M.Flash("Kode undangan disalin (otomatis dibersihkan dari clipboard dalam 60 dtk)");
        });
        var dlg = Ui.Dialog("Kode undangan sekali pakai",
            Ui.Col(10,
                Ui.Secondary($"Kirimkan kode ini kepada {inv.MemberLogin} lewat jalur terpisah (chat/telepon). Kode tidak pernah disimpan di server.", 12.5, true),
                Ui.Columns("*,Auto", 8, codeBox, copy),
                Ui.Secondary("Anggota memasukkan kode di menu Team → Gabung dengan kode, lalu Anda sinkronkan agar statusnya menjadi aktif.", 12, true)),
            null, "Tutup");
        await dlg.ShowAsync();
    }

    private async Task JoinDialog()
    {
        if (TeamDemo.Enabled) { M.Flash("Mode demo: gabung team tidak tersedia"); return; }
        var box = Ui.Field("ABCD-EFGH-JKLM", mono: true);
        var dlg = Ui.Dialog("Gabung dengan kode",
            Ui.Col(8, Ui.Secondary("Masukkan kode undangan sekali pakai dari Ketua team. Pastikan Anda login di server GoCloud/Nextcloud yang sama.", 12.5, true), box),
            "Gabung");
        dlg.DefaultButton = ContentDialogButton.Primary;
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        _busy = true; Render();
        try
        {
            var t = await M.TeamJoin(box.Text);
            _selectedId = t.Id;
            _tab = Tab.Summary;
            M.Flash($"Berhasil bergabung ke team “{t.Name}”");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task RemoveMember(TeamSummary t, string login, string title)
    {
        var byAdmin = t.Role == TeamRole.Admin;
        if (!await Ui.Confirm($"Keluarkan {title} dari {t.Name}?",
            byAdmin
                ? "Anggota langsung disembunyikan dari daftar. Pencabutan share dan rotasi kunci team dikerjakan otomatis oleh Ketua pada sync berikutnya di perangkat Ketua."
                : "Akses share dicabut dan kunci enkripsi team dirotasi untuk anggota yang tersisa. Data team di perangkat anggota itu dihapus otomatis.",
            "Keluarkan")) return;
        if (TeamDemo.Enabled) { TeamDemo.Remove(t.Id, login); M.Flash($"{title} dikeluarkan (demo)"); Render(); return; }
        _busy = true; Render();
        try
        {
            var exposed = await M.TeamRemoveMember(t.Id, login);
            if (byAdmin) _ = M.TeamSyncAll().ContinueWith(_ => { }); // kirim permintaan ke Ketua secepatnya
            M.Flash(byAdmin ? $"{title} dikeluarkan — menunggu Ketua merotasi kunci" : $"{title} dikeluarkan & kunci team dirotasi");
            if (exposed.Length > 0)
                await ShowInfo("Peringatan rotasi kredensial",
                    (byAdmin ? "Setelah Ketua merotasi kunci" : "Kunci team sudah dirotasi") + ", tetapi anggota yang keluar mungkin masih menyimpan salinan kredensial berikut yang pernah dibagikan:\n\n• "
                    + string.Join("\n• ", exposed) + "\n\nDisarankan mengganti password / SSH key di server terkait untuk pencabutan penuh.");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task Leave(TeamSummary t)
    {
        if (TeamDemo.Enabled) { M.Flash("Mode demo: keluar team tidak tersedia"); return; }
        if (!await Ui.Confirm($"Keluar dari team “{t.Name}”?",
            "Semua data milik team ini akan dihapus dari perangkat Anda. Data pribadi Anda tetap aman.", "Keluar")) return;
        _busy = true; Render();
        try
        {
            await M.TeamLeave(t.Id);
            _selectedId = null;
            M.Flash($"Anda keluar dari team “{t.Name}”");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task Dissolve(TeamSummary t)
    {
        if (TeamDemo.Enabled) { M.Flash("Mode demo: membubarkan team tidak tersedia"); return; }
        var keep = new RadioButton { Content = "Kembalikan aset team menjadi data pribadi saya", IsChecked = true, GroupName = "dissolve" };
        var del = new RadioButton { Content = "Hapus semua aset team (host, key, snippet, forward, DB)", GroupName = "dissolve" };
        var body = Ui.Col(10,
            Ui.Secondary("Semua share anggota dicabut dan folder team di Nextcloud dihapus. Pada sync berikutnya, data team "
                + "di perangkat anggota & Admin ikut dihapus otomatis.", 12.5, true),
            Ui.Caps("Aset team milik Anda"),
            keep, del,
            Ui.Secondary("Menghapus tidak bisa diurungkan. Host/SSH key pribadi yang hanya ikut terbawa (mis. jump host) tidak ikut terhapus.", 11.5, true));
        body.Width = 460;
        var dlg = Ui.Dialog($"Bubarkan team “{t.Name}”?", body, "Bubarkan");
        dlg.PrimaryButtonStyle = Ui.DangerStyle();
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;
        var deleteAssets = del.IsChecked == true;
        if (deleteAssets && !await Ui.Confirm("Hapus semua aset team?",
            "Semua host, SSH key, snippet, port forward, dan koneksi DB milik team ini akan dihapus dari vault Anda dan tidak bisa dikembalikan.",
            "Hapus", destructive: true)) return;
        _busy = true; Render();
        try
        {
            var exposed = await M.TeamDissolve(t.Id, deleteAssets);
            _selectedId = null;
            M.Flash($"Team “{t.Name}” dibubarkan" + (deleteAssets ? " & asetnya dihapus" : " — aset kembali menjadi pribadi"));
            if (exposed.Length > 0)
                await ShowInfo("Rotasi kredensial disarankan",
                    "Anggota mungkin masih menyimpan salinan kredensial berikut yang pernah dibagikan lewat team ini:\n\n• "
                    + string.Join("\n• ", exposed)
                    + "\n\nGanti password / SSH key di server terkait agar akses lama benar-benar tertutup.");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private static async Task ShowInfo(string title, string message)
    {
        var dlg = Ui.Dialog(title, new ScrollViewer { MaxHeight = 320, Content = Ui.Text(message, 12.5, wrap: true) }, null, "Mengerti");
        await dlg.ShowAsync();
    }
}
