using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Halaman Team: buat team (Ketua), gabung dengan kode undangan (Anggota), kelola aset team massal
/// (Hosts, SSH Keys, Snippets, Port Forwarding, Database), kelola anggota, tinjau usulan anggota
/// (Integrasikan / Biarkan milik anggota), lihat Data Anggota (baca-saja), serta keluarkan anggota
/// dengan rotasi kunci team.
/// </summary>
internal sealed class TeamPage : PageBase
{
    private readonly StackPanel _body = Ui.Col(20);
    private string? _selectedId;
    private bool _busy;

    public TeamPage() : base("data", "sync")
    {
        var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        _body.Padding = new Thickness(28, 24, 28, 60);
        scroll.Content = _body;
        Children.Add(scroll);
        Render();
    }

    protected override void Render()
    {
        _body.Children.Clear();

        var ncConnected = Nextcloud.Connected;
        var syncBtn = Ui.Secondary(_busy ? "Menyinkronkan…" : "Sinkronkan Team", G.Sync, () => _ = SyncTeams());
        syncBtn.IsEnabled = !_busy && ncConnected && M.Teams.Length > 0;
        var joinBtn = Ui.Secondary("Gabung Team…", G.Link, () => _ = JoinDialog());
        joinBtn.IsEnabled = !_busy && ncConnected;
        var createBtn = Ui.Primary("Buat Team", G.Add, () => _ = CreateDialog());
        createBtn.IsEnabled = !_busy && ncConnected;

        _body.Children.Add(Ui.Header(
            "Team",
            "Berbagi host, SSH key, snippet, forwarding & database secara terenkripsi (tanpa fingerprint/known_hosts).",
            syncBtn, joinBtn, createBtn));

        if (!ncConnected)
        {
            var goAcc = Ui.Primary("Buka Pengaturan Akun", G.Cloud, () => M.Navigate(Section.Account));
            _body.Children.Add(Ui.Card(Ui.Col(10,
                Ui.Row(8, Ui.Icon(G.Cloud, 18, Theme.Brush(Theme.Accent)), Ui.Text("Hubungkan GoCloud/Nextcloud terlebih dahulu", 15, FontWeights.SemiBold)),
                Ui.Secondary("Fitur Team v0.2.2 menggunakan berbagi folder terenkripsi lewat GoCloud/Nextcloud (dukungan Google Drive menyusul di versi berikutnya).", 13, true),
                goAcc.With(b => b.HorizontalAlignment = HorizontalAlignment.Left))));
            return;
        }

        if (M.Teams.Length == 0)
        {
            _body.Children.Add(Ui.EmptyState(G.Team, "Belum ada team",
                "Buat team baru untuk menjadi Ketua dan membagikan konfigurasi server ke anggota, atau gabung ke team yang sudah ada memakai kode undangan.",
                Ui.Row(10, Ui.Primary("Buat Team", G.Add, () => _ = CreateDialog()), Ui.Secondary("Gabung Team…", G.Link, () => _ = JoinDialog()))));
            return;
        }

        if (_selectedId == null || !M.Teams.Any(t => t.Id == _selectedId))
            _selectedId = M.Teams[0].Id;

        if (M.Teams.Length > 1)
        {
            var pills = Ui.Row(8);
            foreach (var t in M.Teams)
            {
                var cur = t.Id == _selectedId;
                var tid = t.Id;
                var label = t.Name + (t.PendingProposals > 0 ? $" ({t.PendingProposals})" : "");
                var b = cur
                    ? Ui.Primary(label, G.Team, () => { _selectedId = tid; Render(); })
                    : Ui.Secondary(label, G.Team, () => { _selectedId = tid; Render(); });
                pills.Children.Add(b);
            }
            _body.Children.Add(pills);
        }

        var team = M.Teams.First(t => t.Id == _selectedId);
        _body.Children.Add(OverviewCard(team));

        if (team.Role is TeamRole.Master or TeamRole.Admin)
        {
            _body.Children.Add(SharedAssetsCard(team));
            _body.Children.Add(MembersCard(team));
            var allProps = M.TeamProposals(team.Id);
            var pending = allProps.Where(p => p.Decision == TeamReviewDecision.Pending).ToArray();
            var kept = allProps.Where(p => p.Decision == TeamReviewDecision.KeepMember).ToArray();
            _body.Children.Add(ProposalsCard(team, pending));
            _body.Children.Add(MemberDataCard(team, kept));
        }
        else
        {
            _body.Children.Add(MemberInfoCard(team));
        }
    }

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

    private string ResolveMemberLabel(string teamId, string login)
    {
        if (M.TeamMembers(teamId).FirstOrDefault(m => m.Login.Equals(login, StringComparison.OrdinalIgnoreCase)) is { } m)
            return MemberTitle(m);
        return login;
    }

    private UIElement OverviewCard(TeamSummary t)
    {
        var roleBadge = t.Role switch
        {
            TeamRole.Master => Ui.Badge("KETUA", "#A855F7"),
            TeamRole.Admin => Ui.Badge("ADMIN", "#3B82F6"),
            _ => Ui.Badge("ANGGOTA", "#06B6D4"),
        };
        var epochBadge = Ui.Pill($"Kunci Epoch {t.Epoch}");
        var titleRow = Ui.Row(8, Ui.Text(t.Name, 17, FontWeights.Bold), roleBadge, epochBadge);
        var masterLabel = MasterLabel(t);
        var meta = Ui.Secondary(
            $"Ketua: {masterLabel}  ·  Server: {t.Server}  ·  Fingerprint server tetap diverifikasi mandiri per perangkat.",
            12, true);

        // Admin tidak bisa membubarkan/menghapus Tim — hanya Ketua Tim yang berhak
        Button dangerBtn = t.Role == TeamRole.Master
            ? Ui.Secondary("Bubarkan Team", G.Delete, () => _ = Dissolve(t), Theme.Brush("#E5484D"))
            : Ui.Secondary("Keluar Team", G.SignOut, () => _ = Leave(t), Theme.Brush("#E5484D"));
        dangerBtn.IsEnabled = !_busy;

        return Ui.Card(Ui.Columns("*,Auto", 12, Ui.Col(4, titleRow, meta), dangerBtn));
    }

    private UIElement SharedAssetsCard(TeamSummary t)
    {
        int nHosts = M.Hosts.Count(x => x.TeamId == t.Id);
        int nKeys = M.Keys.Count(x => x.TeamId == t.Id);
        int nSnip = M.Snippets.Count(x => x.TeamId == t.Id);
        int nFwd = M.Forwards.Count(x => x.TeamId == t.Id);
        int nDb = M.Databases.Count(x => x.TeamId == t.Id);
        int nApi = ApiClientEngine.ParseTeamApiCollections(M.TeamApiBundles().FirstOrDefault(b => b.TeamId == t.Id)?.Json).Count;
        int total = nHosts + nKeys + nSnip + nFwd + nDb + nApi;

        var manageBtn = Ui.Primary("Kelola Aset Team…", G.Apps, () => _ = ManageAssetsDialog(t));
        manageBtn.IsEnabled = !_busy;

        var head = Ui.Columns("*,Auto", 12,
            Ui.Col(2,
                Ui.Row(8, Ui.Text("Aset Dibagikan ke Team", 15, FontWeights.SemiBold), Ui.Pill($"{total} item")),
                Ui.Secondary("Semua anggota yang bergabung ke team ini otomatis menerima seluruh aset yang dibagikan di sini (kecuali fingerprint/known_hosts).", 12, true)),
            manageBtn);

        var pills = Ui.Row(8,
            Ui.Pill($"Hosts: {nHosts}/{M.Hosts.Count(x => !M.IsMemberTeamRecord(x.TeamId))}"),
            Ui.Pill($"SSH Keys: {nKeys}/{M.Keys.Count(x => !M.IsMemberTeamRecord(x.TeamId))}"),
            Ui.Pill($"Snippets: {nSnip}/{M.Snippets.Count(x => !M.IsMemberTeamRecord(x.TeamId))}"),
            Ui.Pill($"Forwards: {nFwd}/{M.Forwards.Count(x => !M.IsMemberTeamRecord(x.TeamId))}"),
            Ui.Pill($"Database: {nDb}/{M.Databases.Count(x => !M.IsMemberTeamRecord(x.TeamId))}"),
            Ui.Pill($"Koleksi API: {nApi}"));

        var note = total == 0
            ? Ui.Text("Belum ada aset yang dibagikan. Klik \"Kelola Aset Team…\" untuk memilih host, SSH key, snippet, forwarding, atau database sekaligus (bisa filter per grup).", 12.5, fg: Theme.Brush(Theme.Orange), wrap: true)
            : Ui.Secondary("Anda dapat memilih banyak aset sekaligus berdasarkan grup, pencarian, atau menandai item tertentu \"Tanpa rahasia\".", 12, true);

        return Ui.Card(Ui.Col(10, head, pills, note));
    }

    private UIElement MembersCard(TeamSummary t)
    {
        var members = M.TeamMembers(t.Id);
        var isMaster = t.Role == TeamRole.Master;
        var inviteBtn = Ui.Primary("Undang Anggota…", G.Add, () => _ = InviteDialog(t));
        inviteBtn.IsEnabled = !_busy;
        var head = Ui.Columns("*,Auto", 12,
            Ui.Col(2, Ui.Text($"Anggota Team ({members.Length + 1})", 15, FontWeights.SemiBold),
                Ui.Secondary(
                    isMaster
                        ? "Undangan memakai kode sekali pakai. Ketua Tim dapat menetapkan peran Admin pada anggota aktif."
                        : "Admin dapat mengelola aset & anggota biasa, tetapi tidak dapat menghapus Ketua Tim atau membubarkan Tim.",
                    12, true)),
            inviteBtn);

        var list = Ui.Col(8);

        // Baris Ketua Tim (selalu tampil di atas, tidak pernah punya tombol hapus)
        var masterLabel = MasterLabel(t);
        list.Children.Add(Ui.HoverCard(Ui.Columns("*,Auto", 12,
            Ui.Col(2,
                Ui.Row(8, Ui.Text(masterLabel, 13.5, FontWeights.SemiBold), Ui.Badge("KETUA", "#A855F7")),
                Ui.Text(masterLabel.Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase) ? "Pemilik & pengelola utama tim" : $"Akun: {t.MasterLogin}", 11.5, fg: Theme.Text2)),
            Ui.Pill("Dilindungi")), 10, 10));

        if (members.Length == 0)
        {
            list.Children.Add(Ui.Secondary("Belum ada anggota lain. Klik \"Undang Anggota…\" untuk menambahkan akun GoCloud/Nextcloud.", 12.5));
        }
        else
        {
            foreach (var m in members)
            {
                var member = m;
                var memberLogin = m.Login;
                var title = MemberTitle(m);
                var isActive = m.Status == TeamMemberStatus.Active;
                var isAdmin = m.Role == TeamRole.Admin;
                var roleBadge = isAdmin ? Ui.Badge("ADMIN", "#3B82F6") : Ui.Badge("ANGGOTA", "#06B6D4");
                var statusBadge = isActive
                    ? Ui.Badge("AKTIF", Theme.Green)
                    : Ui.Badge("MENUNGGU GABUNG", Theme.Orange);

                var emailPart = !string.IsNullOrWhiteSpace(m.Email) && !m.Email.Equals(title, StringComparison.OrdinalIgnoreCase)
                    ? $"{m.Email}  ·  " : "";
                var sub = isActive
                    ? $"{emailPart}Sidik identitas: {m.Fingerprint}"
                    : $"{emailPart}Menunggu anggota memasukkan kode undangan & sinkronisasi";

                UIElement? roleBtn = null;
                if (isMaster && isActive)
                {
                    var nextRole = isAdmin ? TeamRole.Member : TeamRole.Admin;
                    roleBtn = Ui.Secondary(isAdmin ? "Cabut Admin" : "Jadikan Admin", G.Shield, () => SetMemberRole(t, member, nextRole))
                        .With(b => b.IsEnabled = !_busy);
                }

                UIElement? reinvite = !isActive
                    ? Ui.Secondary("Kode Baru…", G.Refresh, () => _ = ReinviteMember(t, memberLogin)).With(b => b.IsEnabled = !_busy)
                    : null;

                // Ketua bisa mengeluarkan semua anggota; Admin hanya boleh mengeluarkan Anggota biasa (tidak bisa hapus Ketua/Admin)
                var canRemove = isMaster || (!isAdmin && !memberLogin.Equals(t.MasterLogin, StringComparison.OrdinalIgnoreCase));
                UIElement? rm = canRemove
                    ? Ui.Secondary(isActive ? "Keluarkan" : "Batalkan", G.Delete, () => _ = RemoveMember(t, memberLogin), Theme.Brush("#E5484D")).With(b => b.IsEnabled = !_busy)
                    : null;

                list.Children.Add(Ui.HoverCard(Ui.Columns("*,Auto", 12,
                    Ui.Col(2, Ui.Row(8, Ui.Text(title, 13.5, FontWeights.SemiBold), roleBadge, statusBadge), Ui.Text(sub, 11.5, fg: Theme.Text2)),
                    Ui.Row(6, roleBtn, reinvite, rm)), 10, 10));
            }
        }
        return Ui.Card(Ui.Col(12, head, list));
    }

    private void SetMemberRole(TeamSummary t, TeamMemberInfo member, TeamRole role)
    {
        try
        {
            M.TeamSetMemberRole(t.Id, member.Login, role);
            var who = MemberTitle(member);
            M.Flash(role == TeamRole.Admin
                ? $"“{who}” ditetapkan sebagai Admin — sinkronkan agar berlaku di perangkatnya"
                : $"Peran Admin “{who}” dicabut menjadi Anggota — sinkronkan untuk memperbarui");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    private UIElement ProposalsCard(TeamSummary t, TeamProposalItem[] pending)
    {
        var head = Ui.Col(2,
            Ui.Row(8, Ui.Text("Usulan Anggota Menunggu Review", 15, FontWeights.SemiBold),
                pending.Length > 0 ? Ui.Badge($"{pending.Length} BARU", Theme.Orange) : Ui.Pill("0")),
            Ui.Secondary("Pilih apakah item usulan anggota diintegrasikan ke data team (tersebar ke semua anggota) atau dibiarkan menjadi data anggota saja.", 12, true));

        var list = Ui.Col(8);
        if (pending.Length == 0)
        {
            list.Children.Add(Ui.Secondary("Tidak ada usulan baru. Klik \"Sinkronkan Team\" untuk memeriksa usulan terbaru dari anggota.", 12.5));
        }
        else
        {
            foreach (var p in pending)
                list.Children.Add(ProposalRow(t, p, isKeptView: false));
        }
        return Ui.Card(Ui.Col(12, head, list));
    }

    private UIElement MemberDataCard(TeamSummary t, TeamProposalItem[] kept)
    {
        var head = Ui.Col(2,
            Ui.Row(8, Ui.Text("Data Anggota (Baca-saja)", 15, FontWeights.SemiBold), Ui.Pill(kept.Length.ToString())),
            Ui.Secondary("Item yang dibiarkan menjadi milik anggota saja. Tetap terlihat oleh ketua secara baca-saja dan dapat diintegrasikan kapan saja.", 12, true));

        var list = Ui.Col(8);
        if (kept.Length == 0)
        {
            list.Children.Add(Ui.Secondary("Belum ada item di daftar Data Anggota.", 12.5));
        }
        else
        {
            foreach (var p in kept)
                list.Children.Add(ProposalRow(t, p, isKeptView: true));
        }
        return Ui.Card(Ui.Col(12, head, list));
    }

    private UIElement ProposalRow(TeamSummary t, TeamProposalItem p, bool isKeptView)
    {
        var kindBadge = Ui.Badge(KindText(p.Kind), "#3B82F6");
        var whoBadge = Ui.Pill($"dari {ResolveMemberLabel(t.Id, p.MemberLogin)}");
        var secretBadge = p.HasSecrets ? Ui.Badge("BERISI RAHASIA", Theme.Orange) : null;
        var info = Ui.Col(3,
            Ui.Row(6, Ui.Text(p.Label, 13.5, FontWeights.SemiBold), kindBadge, whoBadge, secretBadge),
            Ui.Text(p.Summary, 11.5, fg: Theme.Text2, mono: true));

        var stripBox = new CheckBox { Content = "Tanpa rahasia", IsChecked = false, MinWidth = 0 };
        ToolTipService.SetToolTip(stripBox, "Jika dicentang, password/private key tidak ikut dibagikan ke anggota lain");
        var intBtn = Ui.Primary("Integrasikan", G.Check, () =>
        {
            M.TeamDecideProposal(t.Id, p.MemberLogin, p.Kind, p.RecordId, integrate: true, stripSecrets: stripBox.IsChecked == true);
            M.Flash($"“{p.Label}” diintegrasikan ke data team — sinkronkan agar diterima anggota");
        });
        var actions = Ui.Row(8, p.HasSecrets ? stripBox : null, intBtn);
        if (!isKeptView)
        {
            actions.Children.Add(Ui.Secondary("Biarkan milik anggota", null, () =>
            {
                M.TeamDecideProposal(t.Id, p.MemberLogin, p.Kind, p.RecordId, integrate: false, stripSecrets: false);
                M.Flash($"“{p.Label}” dibiarkan sebagai data anggota (baca-saja)");
            }));
        }
        return Ui.HoverCard(Ui.Columns("*,Auto", 12, info, actions), 10, 10);
    }

    private UIElement MemberInfoCard(TeamSummary t)
    {
        var teamHosts = M.Hosts.Count(h => h.TeamId == t.Id);
        var teamKeys = M.Keys.Count(k => k.TeamId == t.Id);
        var teamSnip = M.Snippets.Count(s => s.TeamId == t.Id);
        var teamFwd = M.Forwards.Count(f => f.TeamId == t.Id);
        var teamDb = M.Databases.Count(d => d.TeamId == t.Id);
        var proposedHosts = M.Hosts.Count(h => h.ProposedTeamId == t.Id);
        return Ui.Card(Ui.Col(10,
            Ui.Text("Peran Anggota", 15, FontWeights.SemiBold),
            Ui.Row(8,
                Ui.Pill($"Hosts: {teamHosts}"),
                Ui.Pill($"SSH Keys: {teamKeys}"),
                Ui.Pill($"Snippets: {teamSnip}"),
                Ui.Pill($"Forwards: {teamFwd}"),
                Ui.Pill($"Database: {teamDb}")),
            Ui.Secondary($"Anda menerima aset team di atas secara otomatis dari ketua ({MasterLabel(t)}). Semua data team bersifat baca-saja; untuk item bertanda \"Tanpa rahasia\", Anda dapat mengisi kredensial Anda sendiri di editor host.", 13, true),
            Ui.Secondary($"Host pribadi yang sedang diusulkan ke team ini: {proposedHosts}. Untuk mengusulkan host pribadi baru, buka editor Host → bagian Team → pilih \"Usulkan ke team\".", 13, true),
            Ui.Secondary("Fingerprint / known_hosts server tidak dibagikan dari ketua — GoShell tetap meminta verifikasi fingerprint saat Anda pertama kali terhubung ke server.", 12, true)));
    }

    private static string KindText(TeamRecordKind k) => k switch
    {
        TeamRecordKind.Host => "HOST",
        TeamRecordKind.SshKey => "SSH KEY",
        TeamRecordKind.Snippet => "SNIPPET",
        TeamRecordKind.PortForward => "FORWARD",
        _ => "DATABASE",
    };

    // MARK: Dialog Kelola Aset Team (skala banyak host)

    private sealed class AssetDraft
    {
        public TeamRecordKind? Kind; // null = Koleksi API Client
        public bool IsApiCollection => Kind == null;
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
    }

    private async Task ManageAssetsDialog(TeamSummary t)
    {
        var drafts = new List<AssetDraft>();
        foreach (var h in M.Hosts.Where(x => !M.IsMemberTeamRecord(x.TeamId)))
            drafts.Add(new AssetDraft(h.TeamId == t.Id, h.StripSecrets)
            {
                Kind = TeamRecordKind.Host, Id = h.Id, Title = h.Title(),
                Subtitle = $"{h.Username}@{h.Hostname}" + (h.Port == 22 ? "" : $":{h.Port}") + (string.IsNullOrEmpty(h.Group) ? "" : $" · {h.Group}"),
                Group = string.IsNullOrWhiteSpace(h.Group) ? "" : h.Group!,
                SearchBlob = $"{h.Label} {h.Hostname} {h.Username} {h.Group} {h.Os} {string.Join(' ', h.Tags)}".ToLowerInvariant(),
                CanStripSecrets = true,
            });
        foreach (var k in M.Keys.Where(x => !M.IsMemberTeamRecord(x.TeamId)))
            drafts.Add(new AssetDraft(k.TeamId == t.Id, k.StripSecrets)
            {
                Kind = TeamRecordKind.SshKey, Id = k.Id, Title = k.Label,
                Subtitle = $"{k.KeyType} · {k.Fingerprint}", Group = "",
                SearchBlob = $"{k.Label} {k.KeyType} {k.Fingerprint}".ToLowerInvariant(),
                CanStripSecrets = true,
            });
        foreach (var s in M.Snippets.Where(x => !M.IsMemberTeamRecord(x.TeamId)))
            drafts.Add(new AssetDraft(s.TeamId == t.Id, false)
            {
                Kind = TeamRecordKind.Snippet, Id = s.Id, Title = s.Label,
                Subtitle = s.Command.Length > 70 ? s.Command[..70] + "…" : s.Command, Group = "",
                SearchBlob = $"{s.Label} {s.Command}".ToLowerInvariant(),
                CanStripSecrets = false,
            });
        foreach (var f in M.Forwards.Where(x => !M.IsMemberTeamRecord(x.TeamId)))
            drafts.Add(new AssetDraft(f.TeamId == t.Id, false)
            {
                Kind = TeamRecordKind.PortForward, Id = f.Id, Title = f.Label,
                Subtitle = $"{f.BindAddress}:{f.BindPort} → {f.DestHost}:{f.DestPort}", Group = "",
                SearchBlob = $"{f.Label} {f.BindAddress} {f.DestHost}".ToLowerInvariant(),
                CanStripSecrets = false,
            });
        foreach (var c in M.Databases.Where(x => !M.IsMemberTeamRecord(x.TeamId)))
            drafts.Add(new AssetDraft(c.TeamId == t.Id, c.StripSecrets)
            {
                Kind = TeamRecordKind.Database, Id = c.Id, Title = c.Title(),
                Subtitle = $"{c.Engine} · {c.Host}:{c.Port}", Group = "",
                SearchBlob = $"{c.Label} {c.Engine} {c.Host} {c.Database}".ToLowerInvariant(),
                CanStripSecrets = true,
            });

        // Koleksi API Client pribadi (mendukung multi-koleksi dibagikan ke team)
        var apiStore = ApiClientEngine.Load(M);
        var sharedApiMap = ApiClientEngine.ParseTeamApiCollections(M.TeamApiBundles().FirstOrDefault(b => b.TeamId == t.Id)?.Json)
            .ToDictionary(e => e.Name, e => e, StringComparer.OrdinalIgnoreCase);
        foreach (var grp in apiStore.Requests.GroupBy(r => string.IsNullOrWhiteSpace(r.Collection) ? "Umum" : r.Collection))
        {
            var colName = grp.Key;
            var colReqs = grp.ToList();
            var sharedHit = sharedApiMap.TryGetValue(colName, out var existingEntry);
            drafts.Add(new AssetDraft(sharedHit, sharedHit ? existingEntry!.StripSecrets : true)
            {
                Kind = null, Id = colName, Title = colName,
                Subtitle = $"{colReqs.Count} request API", Group = "",
                SearchBlob = $"{colName} {string.Join(' ', colReqs.Select(r => r.Name + " " + r.Url))}".ToLowerInvariant(),
                CanStripSecrets = true,
                ApiRequests = colReqs,
            });
        }

        TeamRecordKind? curKind = TeamRecordKind.Host;
        var query = "";
        var groupFilter = "__ALL__";
        var statusFilter = 0; // 0=Semua, 1=Dibagikan, 2=Belum

        var tabBar = Ui.Row(6);
        var listPanel = Ui.Col(4);
        var summaryText = Ui.Text("", 12, FontWeights.SemiBold, Theme.AccentBrush);

        var hostGroups = drafts.Where(d => d.Kind == TeamRecordKind.Host && d.Group.Length > 0)
            .Select(d => d.Group).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(x => x).ToList();
        var groupCombo = new ComboBox { Width = 150 };
        groupCombo.Items.Add("Semua grup");
        groupCombo.Items.Add("(Tanpa grup)");
        foreach (var g in hostGroups) groupCombo.Items.Add(g);
        groupCombo.SelectedIndex = 0;

        var statusCombo = new ComboBox { Width = 140 };
        statusCombo.Items.Add("Semua status");
        statusCombo.Items.Add("Dibagikan");
        statusCombo.Items.Add("Belum dibagikan");
        statusCombo.SelectedIndex = 0;

        var searchBox = Ui.Field("Cari nama, IP, grup, tag…", width: 220);

        List<AssetDraft> Visible()
        {
            var q = query.Trim().ToLowerInvariant();
            return drafts.Where(d =>
                d.Kind == curKind
                && (curKind != TeamRecordKind.Host || groupFilter == "__ALL__" || (groupFilter == "__NONE__" ? d.Group.Length == 0 : d.Group.Equals(groupFilter, StringComparison.OrdinalIgnoreCase)))
                && (statusFilter == 0 || (statusFilter == 1 ? d.InTeam : !d.InTeam))
                && (q.Length == 0 || d.SearchBlob.Contains(q))
            ).ToList();
        }

        void RefreshTabs()
        {
            tabBar.Children.Clear();
            var kinds = new (TeamRecordKind? Kind, string Name)[] {
                (TeamRecordKind.Host, "Hosts"),
                (TeamRecordKind.SshKey, "SSH Keys"),
                (TeamRecordKind.Snippet, "Snippets"),
                (TeamRecordKind.PortForward, "Forwards"),
                (TeamRecordKind.Database, "Database"),
                (null, "Koleksi API"),
            };
            foreach (var (k, name) in kinds)
            {
                var all = drafts.Count(d => d.Kind == k);
                var sel = drafts.Count(d => d.Kind == k && d.InTeam);
                var label = $"{name} ({sel}/{all})";
                var kindLocal = k;
                var b = k == curKind
                    ? Ui.Primary(label, null, () => { curKind = kindLocal; RefreshAll(); })
                    : Ui.Secondary(label, null, () => { curKind = kindLocal; RefreshAll(); });
                b.Padding = new Thickness(10, 5, 10, 6);
                tabBar.Children.Add(b);
            }
            groupCombo.Visibility = curKind == TeamRecordKind.Host ? Visibility.Visible : Visibility.Collapsed;
            var totalSel = drafts.Count(d => d.InTeam);
            var totalChanged = drafts.Count(d => d.InTeam != d.OrigInTeam || (d.InTeam && d.StripSecrets != d.OrigStripSecrets));
            summaryText.Text = $"Total dibagikan: {totalSel} aset" + (totalChanged > 0 ? $"  ·  {totalChanged} perubahan" : "");
        }

        void RefreshList()
        {
            listPanel.Children.Clear();
            var vis = Visible();
            if (vis.Count == 0)
            {
                listPanel.Children.Add(Ui.Secondary("Tidak ada item yang cocok dengan filter.", 12.5).With(x => x.Margin = new Thickness(4, 16, 4, 16)));
                return;
            }
            foreach (var item in vis)
            {
                var d = item;
                var cb = new CheckBox
                {
                    IsChecked = d.InTeam,
                    MinWidth = 0,
                    Content = Ui.Col(1,
                        Ui.Text(d.Title, 13, FontWeights.SemiBold),
                        Ui.Text(d.Subtitle, 11, fg: Theme.Text2, mono: true))
                };
                CheckBox? strip = null;
                if (d.CanStripSecrets)
                {
                    strip = new CheckBox
                    {
                        Content = "Tanpa rahasia",
                        IsChecked = d.StripSecrets,
                        IsEnabled = d.InTeam,
                        MinWidth = 0,
                    };
                    strip.Checked += (_, _) => { d.StripSecrets = true; RefreshTabs(); };
                    strip.Unchecked += (_, _) => { d.StripSecrets = false; RefreshTabs(); };
                }
                cb.Checked += (_, _) => { d.InTeam = true; if (strip != null) strip.IsEnabled = true; RefreshTabs(); };
                cb.Unchecked += (_, _) => { d.InTeam = false; if (strip != null) strip.IsEnabled = false; RefreshTabs(); };

                listPanel.Children.Add(new Border
                {
                    Background = Theme.Ink(0.03),
                    CornerRadius = new CornerRadius(8),
                    Padding = new Thickness(10, 6, 10, 6),
                    Child = Ui.Columns("*,Auto", 10, cb, strip),
                });
            }
        }

        void RefreshAll() { RefreshTabs(); RefreshList(); }

        searchBox.TextChanged += (_, _) => { query = searchBox.Text; RefreshList(); };
        groupCombo.SelectionChanged += (_, _) =>
        {
            groupFilter = groupCombo.SelectedIndex switch { 0 => "__ALL__", 1 => "__NONE__", var i when i >= 2 => hostGroups[i - 2], _ => "__ALL__" };
            RefreshList();
        };
        statusCombo.SelectionChanged += (_, _) => { statusFilter = statusCombo.SelectedIndex; RefreshList(); };

        var selectAllVis = Ui.Secondary("Pilih semua yang tampil", G.Check, () =>
        {
            foreach (var d in Visible()) d.InTeam = true;
            RefreshAll();
        });
        var clearAllVis = Ui.Secondary("Batalkan yang tampil", G.Close, () =>
        {
            foreach (var d in Visible()) d.InTeam = false;
            RefreshAll();
        });
        var filterRow = Ui.Row(8, searchBox, groupCombo, statusCombo);
        var bulkRow = Ui.Columns("Auto,Auto,*", 8, selectAllVis, clearAllVis, summaryText.With(x => x.HorizontalAlignment = HorizontalAlignment.Right));

        var scroll = new ScrollViewer { Height = 340, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Content = listPanel };
        var content = Ui.Col(10, tabBar, filterRow, bulkRow, scroll);
        content.MinWidth = 640;

        RefreshAll();

        var dlg = new ContentDialog
        {
            Title = $"Kelola Aset Team — {t.Name}",
            Content = content,
            PrimaryButtonText = "Simpan & Sinkronkan",
            CloseButtonText = "Batal",
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = App.Window?.Content?.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 760.0;

        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        var updates = drafts
            .Where(d => d.Kind != null && (d.InTeam != d.OrigInTeam || (d.InTeam && d.StripSecrets != d.OrigStripSecrets)))
            .Select(d => new TeamAssetUpdate(d.Kind!.Value, d.Id, d.InTeam, d.StripSecrets))
            .ToArray();

        var apiChanged = drafts.Any(d => d.IsApiCollection && (d.InTeam != d.OrigInTeam || (d.InTeam && d.StripSecrets != d.OrigStripSecrets)));

        if (updates.Length == 0 && !apiChanged) { M.Flash("Tidak ada perubahan aset team"); return; }

        _busy = true; Render();
        try
        {
            uint changed = 0;
            if (updates.Length > 0)
                changed += M.TeamApplyAssetUpdates(t.Id, updates);
            if (apiChanged)
            {
                var apiEntries = drafts.Where(d => d.IsApiCollection && d.InTeam && d.ApiRequests != null)
                    .Select(d => new ApiClientEngine.SharedApiCollectionEntry(
                        d.Title,
                        d.StripSecrets,
                        ApiClientEngine.ExportPostmanV21(d.Title, d.ApiRequests!, stripSecrets: d.StripSecrets)))
                    .ToList();
                M.TeamSetApiShared(t.Id, ApiClientEngine.BuildTeamApiCollectionsJson(apiEntries));
                changed++;
            }
            await M.TeamSyncAll();
            M.Flash($"{changed} aset team diperbarui & disinkronkan ke GoCloud/Nextcloud");
        }
        catch (Exception e) { M.Flash("Gagal menyinkronkan aset team: " + Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    // MARK: Aksi & Dialog lain

    private async Task SyncTeams()
    {
        _busy = true; Render();
        try
        {
            var r = await M.TeamSyncAll();
            var parts = new List<string>();
            if (r.MembersActivated > 0) parts.Add($"{r.MembersActivated} anggota baru aktif");
            if (r.NewProposals > 0) parts.Add($"{r.NewProposals} usulan baru");
            if (r.LocalChanged && parts.Count == 0 && r.RevokedTeams.Length == 0) parts.Add("data team diperbarui");
            var msg = parts.Count > 0 ? "Sync team: " + string.Join(", ", parts) : "Sync team selesai (tidak ada perubahan)";
            M.Flash(msg);
            if (AppModel.RevokedNotice(r) is { } revoked) await ShowInfo("Akses Team Dicabut", revoked);
            if (r.Warnings.Length > 0)
                await ShowInfo("Peringatan Sync Team", string.Join("\n• ", new[] { "" }.Concat(r.Warnings)).TrimStart());
        }
        catch (Exception e) { M.Flash("Sync team gagal: " + Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task CreateDialog()
    {
        var box = Ui.Field("Nama team (mis. Tim CSIRT)");
        var dlg = new ContentDialog
        {
            Title = "Buat Team Baru",
            Content = Ui.Col(8, Ui.Secondary("Akun GoCloud/Nextcloud Anda akan menjadi Ketua team ini.", 12.5, true), box),
            PrimaryButtonText = "Buat Team", CloseButtonText = "Batal", DefaultButton = ContentDialogButton.Primary,
            XamlRoot = App.Window?.Content?.XamlRoot,
        };
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        _busy = true; Render();
        try
        {
            var t = await M.TeamCreate(box.Text);
            _selectedId = t.Id;
            M.Flash($"Team “{t.Name}” dibuat — klik Kelola Aset Team untuk memilih server yang dibagikan");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task InviteDialog(TeamSummary t)
    {
        var box = Ui.Field("Username atau email akun GoCloud/Nextcloud");
        var dlg = new ContentDialog
        {
            Title = $"Undang Anggota ke {t.Name}",
            Content = Ui.Col(8,
                Ui.Secondary($"Masukkan username atau email akun terdaftar di server yang sama ({t.Server}). Anggota yang bergabung otomatis menerima semua aset yang dibagikan ke team ini.", 12.5, true),
                box),
            PrimaryButtonText = "Buat Kode Undangan", CloseButtonText = "Batal", DefaultButton = ContentDialogButton.Primary,
            XamlRoot = App.Window?.Content?.XamlRoot,
        };
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        _busy = true; Render();
        try
        {
            var inv = await M.TeamInvite(t.Id, box.Text);
            await ShowInviteCodeDialog(inv);
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task ReinviteMember(TeamSummary t, string memberLogin)
    {
        _busy = true; Render();
        try
        {
            var inv = await M.TeamInvite(t.Id, memberLogin);
            await ShowInviteCodeDialog(inv);
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task ShowInviteCodeDialog(TeamInviteResult inv)
    {
        var codeBox = new TextBox { Text = inv.InviteCode, IsReadOnly = true, FontFamily = Theme.MonoFont, FontSize = 18 };
        var copy = Ui.Secondary("Salin Kode", G.Copy, () =>
        {
            Ui.CopySecret(inv.InviteCode, clearAfterSeconds: 60);
            M.Flash("Kode undangan disalin (otomatis dibersihkan dari clipboard dalam 60 dtk)");
        });
        var resDlg = new ContentDialog
        {
            Title = "Kode Undangan Sekali Pakai",
            Content = Ui.Col(10,
                Ui.Secondary($"Kirimkan kode ini kepada {inv.MemberLogin} lewat jalur terpisah (chat/telepon). Kode ini tidak pernah disimpan di server.", 12.5, true),
                Ui.Columns("*,Auto", 8, codeBox, copy)),
            CloseButtonText = "Tutup", XamlRoot = App.Window?.Content?.XamlRoot,
        };
        await resDlg.ShowAsync();
    }

    private async Task JoinDialog()
    {
        var box = Ui.Field("Kode undangan (mis. ABCD-EFGH-JKLM)", mono: true);
        var dlg = new ContentDialog
        {
            Title = "Gabung Team",
            Content = Ui.Col(8,
                Ui.Secondary("Masukkan kode undangan sekali pakai yang diberikan oleh Ketua team. Pastikan Anda login di server GoCloud/Nextcloud yang sama.", 12.5, true),
                box),
            PrimaryButtonText = "Gabung", CloseButtonText = "Batal", DefaultButton = ContentDialogButton.Primary,
            XamlRoot = App.Window?.Content?.XamlRoot,
        };
        if (await dlg.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(box.Text)) return;
        _busy = true; Render();
        try
        {
            var t = await M.TeamJoin(box.Text);
            _selectedId = t.Id;
            M.Flash($"Berhasil bergabung ke team “{t.Name}”");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task RemoveMember(TeamSummary t, string login)
    {
        var byAdmin = t.Role == TeamRole.Admin;
        if (!await Ui.Confirm($"Keluarkan {login} dari {t.Name}?",
            byAdmin
                ? "Anggota langsung disembunyikan dari daftar. Pencabutan share dan rotasi kunci team dikerjakan otomatis oleh Ketua Tim pada sync berikutnya di perangkat Ketua."
                : "Akses share akan dicabut dan kunci enkripsi team akan dirotasi untuk anggota yang tersisa. Data team di perangkat anggota itu dihapus otomatis.")) return;
        _busy = true; Render();
        try
        {
            var exposed = await M.TeamRemoveMember(t.Id, login);
            if (byAdmin) _ = M.TeamSyncAll().ContinueWith(_ => { }); // kirim permintaan ke Ketua secepatnya
            M.Flash(byAdmin ? $"{login} dikeluarkan — menunggu Ketua Tim merotasi kunci" : $"{login} dikeluarkan & kunci team dirotasi");
            if (exposed.Length > 0)
            {
                var body = (byAdmin ? "Setelah Ketua Tim merotasi kunci" : "Kunci team sudah dirotasi") + ", tetapi anggota yang keluar mungkin masih menyimpan salinan kredensial berikut yang pernah dibagikan:\n\n• "
                    + string.Join("\n• ", exposed)
                    + "\n\nDisarankan mengganti password / SSH key di server terkait untuk pencabutan penuh.";
                await ShowInfo("Peringatan Rotasi Kredensial", body);
            }
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private async Task Leave(TeamSummary t)
    {
        if (!await Ui.Confirm($"Keluar dari team “{t.Name}”?",
            "Semua data milik team ini akan dihapus dari perangkat Anda. Data pribadi Anda tetap aman.")) return;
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
                await ShowInfo("Rotasi Kredensial Disarankan",
                    "Anggota mungkin masih menyimpan salinan kredensial berikut yang pernah dibagikan lewat team ini:\n\n• "
                    + string.Join("\n• ", exposed)
                    + "\n\nGanti password / SSH key di server terkait agar akses lama benar-benar tertutup.");
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
        finally { _busy = false; Render(); }
    }

    private static async Task ShowInfo(string title, string message)
    {
        var dlg = new ContentDialog
        {
            Title = title,
            Content = new ScrollViewer { MaxHeight = 320, Content = Ui.Text(message, 12.5, wrap: true) },
            CloseButtonText = "Mengerti",
            XamlRoot = App.Window?.Content?.XamlRoot,
        };
        await dlg.ShowAsync();
    }
}
