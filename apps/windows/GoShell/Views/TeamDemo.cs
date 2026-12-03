using System;
using System.Collections.Generic;
using System.Linq;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Data team tiruan untuk menguji tampilan halaman Team tanpa server Nextcloud.
/// Aktif hanya bila GOSHELL_DEMO=1 dan GOSHELL_DEMO_TEAM=1 (build Debug/demo); tidak menyentuh vault.
/// </summary>
internal static class TeamDemo
{
    public static readonly bool Enabled =
        Environment.GetEnvironmentVariable("GOSHELL_DEMO") == "1" && Environment.GetEnvironmentVariable("GOSHELL_DEMO_TEAM") == "1";

    private static readonly long Now = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
    private static long DaysAgo(double d) => Now - (long)(d * 86_400_000);

    public static TeamSummary[] Teams { get; } =
    [
        new("demo-csirt", "Tim CSIRT", TeamRole.Master, "nextcloud", "cloud.gorontaloprov.go.id", "yayan", "Yayan", 3, 5, 2, 1),
        new("demo-infra", "Infra Diskominfo", TeamRole.Admin, "nextcloud", "cloud.gorontaloprov.go.id", "budi", "Budi Santoso", 1, 2, 0, 0),
        new("demo-simpeg", "Tim SIMPEG", TeamRole.Member, "nextcloud", "cloud.gorontaloprov.go.id", "sari", "Sari Wahyuni", 2, 0, 0, 0),
    ];

    private static readonly Dictionary<string, List<TeamMemberInfo>> MembersByTeam = new()
    {
        ["demo-csirt"] =
        [
            new("andi", "Andi Nugroho", "andi@gorontaloprov.go.id", TeamRole.Admin, TeamMemberStatus.Active, "SHA256:Q2x1Yk9n…a91f", DaysAgo(40), DaysAgo(39)),
            new("dewi", "Dewi Lestari", "dewi@gorontaloprov.go.id", TeamRole.Member, TeamMemberStatus.Active, "SHA256:Zm9vYmFy…77c2", DaysAgo(30), DaysAgo(29)),
            new("fajar", "", "fajar@gorontaloprov.go.id", TeamRole.Member, TeamMemberStatus.Active, "SHA256:YmF6cXV4…0b3e", DaysAgo(21), DaysAgo(20)),
            new("nina", "Nina Hasan", "", TeamRole.Member, TeamMemberStatus.Active, "SHA256:bmluYWhh…5d10", DaysAgo(12), DaysAgo(11)),
            new("rahmat", "", "", TeamRole.Member, TeamMemberStatus.Pending, "", DaysAgo(3), null),
        ],
        ["demo-infra"] =
        [
            new("yayan", "Yayan", "yayan@gorontaloprov.go.id", TeamRole.Admin, TeamMemberStatus.Active, "SHA256:eWF5YW4x…c0de", DaysAgo(60), DaysAgo(60)),
            new("eko", "Eko Prasetyo", "eko@gorontaloprov.go.id", TeamRole.Member, TeamMemberStatus.Active, "SHA256:ZWtvcHJh…11aa", DaysAgo(50), DaysAgo(49)),
        ],
        ["demo-simpeg"] = [],
    };

    public static readonly List<TeamProposalItem> Proposals =
    [
        new("demo-csirt", "dewi", TeamRecordKind.Host, "p-host-1", "honeypot-01", "csirt@10.20.5.11:22 · grup SOC", true, DaysAgo(1), TeamReviewDecision.Pending),
        new("demo-csirt", "fajar", TeamRecordKind.Snippet, "p-snip-1", "Cek login gagal", "journalctl -u ssh --since today | grep Failed", false, DaysAgo(0.2), TeamReviewDecision.Pending),
        new("demo-csirt", "andi", TeamRecordKind.Database, "p-db-1", "Wazuh indexer", "PostgreSQL · 10.20.5.40:5432", true, DaysAgo(9), TeamReviewDecision.KeepMember),
    ];

    /// <summary>Peta id record → team (simulasi aset yang dibagikan).</summary>
    public static readonly Dictionary<string, string> SharedTeam = new();
    public static readonly HashSet<string> StripSecrets = [];
    public static readonly Dictionary<string, string> ProposedTeam = new();
    private static bool _seeded;

    /// <summary>Bagikan sebagian data demo ke team tiruan (sekali, saat halaman pertama dibuka).</summary>
    public static void Seed(AppModel m)
    {
        if (_seeded) return;
        _seeded = true;
        var hosts = m.Hosts.ToList();
        for (var i = 0; i < hosts.Count; i++)
            SharedTeam[hosts[i].Id] = i % 3 == 2 ? "demo-simpeg" : "demo-csirt";
        if (hosts.Count > 1) StripSecrets.Add(hosts[1].Id);
        if (m.Keys.FirstOrDefault() is { } k) SharedTeam[k.Id] = "demo-csirt";
        foreach (var s in m.Snippets.Take(1)) SharedTeam[s.Id] = "demo-csirt";
        foreach (var s in m.Snippets.Skip(1).Take(1)) ProposedTeam[s.Id] = "demo-simpeg";
        foreach (var f in m.Forwards) SharedTeam[f.Id] = "demo-simpeg";
        foreach (var d in m.Databases.Take(1)) SharedTeam[d.Id] = "demo-csirt";
    }

    public static TeamMemberInfo[] Members(string teamId) => MembersByTeam.TryGetValue(teamId, out var l) ? [.. l] : [];

    public static void SetRole(string teamId, string login, TeamRole role)
    {
        if (!MembersByTeam.TryGetValue(teamId, out var l)) return;
        var i = l.FindIndex(x => x.Login == login);
        if (i >= 0) l[i] = l[i] with { Role = role };
    }

    public static void Remove(string teamId, string login)
    {
        if (MembersByTeam.TryGetValue(teamId, out var l)) l.RemoveAll(x => x.Login == login);
    }

    public static void Decide(TeamProposalItem p, bool integrate)
    {
        var i = Proposals.IndexOf(p);
        if (i < 0) return;
        if (integrate) Proposals.RemoveAt(i);
        else Proposals[i] = p with { Decision = TeamReviewDecision.KeepMember };
    }
}
