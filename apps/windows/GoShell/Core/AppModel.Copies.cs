using System;
using System.Collections.Generic;
using System.Linq;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>Sumber satu salinan (untuk lencana di kartu gabungan).</summary>
internal readonly record struct CopySource(string? TeamId, string? ProposedTeamId, bool StripSecrets);

/// <summary>
/// Penggabungan tampilan salinan identik: host/snippet/key/forward/DB yang isinya sama dari vault pribadi dan
/// beberapa team tampil sebagai satu kartu. Penyimpanan dan enkripsi tetap per team (tidak berubah).
/// </summary>
internal sealed partial class AppModel
{
    private Dictionary<string, CopyGroup<Host>> _hostGroups = new(StringComparer.Ordinal);
    private Dictionary<string, CopyGroup<Snippet>> _snippetGroups = new(StringComparer.Ordinal);
    private Dictionary<string, CopyGroup<SshKey>> _keyGroups = new(StringComparer.Ordinal);
    private Dictionary<string, CopyGroup<PortForward>> _forwardGroups = new(StringComparer.Ordinal);
    private Dictionary<string, CopyGroup<DbConnection>> _dbGroups = new(StringComparer.Ordinal);

    /// <summary>Satu entri per kelompok salinan identik (salinan utama), urutan asal dipertahankan.</summary>
    public Host[] HostsShown { get; private set; } = [];
    public Snippet[] SnippetsShown { get; private set; } = [];
    public SshKey[] KeysShown { get; private set; } = [];
    public PortForward[] ForwardsShown { get; private set; } = [];
    public DbConnection[] DatabasesShown { get; private set; } = [];

    /// <summary>Boleh menulis salinan ini: pribadi, atau team yang dikelola (Ketua/Admin).</summary>
    public bool CanWriteCopy(string? teamId) => string.IsNullOrEmpty(teamId) || TeamById(teamId)?.Role is TeamRole.Master or TeamRole.Admin;

    private int RankOf(string? teamId, string? proposedTeamId) =>
        CopyGroups.Rank(teamId, proposedTeamId, t => TeamById(t)?.Role is TeamRole.Master or TeamRole.Admin);

    private void RebuildCopyGroups()
    {
        var keyFp = Keys.GroupBy(k => k.Id).ToDictionary(g => g.Key, g => g.First().Fingerprint, StringComparer.Ordinal);
        var hostById = Hosts.GroupBy(h => h.Id).ToDictionary(g => g.Key, g => g.First(), StringComparer.Ordinal);
        string KeyRef(string? id) => id == null ? "" : keyFp.TryGetValue(id, out var fp) ? "fp:" + fp : "id:" + id;
        string HostRef(string? id) => id == null ? "" : hostById.TryGetValue(id, out var h)
            ? $"{h.Hostname.Trim().ToLowerInvariant()}:{h.Port}:{h.Username}"
            : "id:" + id;

        string HostKey(Host h) => CopyGroups.Key("host",
            h.Label.Trim(), h.Hostname.Trim().ToLowerInvariant(), h.Port.ToString(), h.Username, h.Auth.ToString(),
            CopyGroups.Secret(h.Password), KeyRef(h.KeyId), h.AgentForwarding.ToString(), h.X11Forwarding.ToString(),
            h.StartupSnippet, HostRef(h.JumpHostId),
            h.Proxy is { } p ? $"{p.Kind}|{p.Host}|{p.Port}|{p.Username}|{CopyGroups.Secret(p.Password)}" : "",
            string.Join("\u001e", h.Env.Select(e => e.Name + "=" + e.Value)), h.Charset);
        string SnippetKey(Snippet s) => CopyGroups.Key("snippet", s.Label.Trim(), s.Command.Replace("\r\n", "\n").TrimEnd());
        string KeyKey(SshKey k) => CopyGroups.Key("key", k.Label.Trim(), k.Fingerprint, (k.PrivateKey.Length > 0).ToString(), CopyGroups.Secret(k.Passphrase));
        string ForwardKey(PortForward f) => CopyGroups.Key("fwd", f.Label.Trim(), HostRef(f.HostId), f.Kind.ToString(),
            f.BindAddress, f.BindPort.ToString(), f.DestHost.Trim().ToLowerInvariant(), f.DestPort.ToString());
        string DbKey(DbConnection c) => CopyGroups.Key("db", c.Label.Trim(), c.Engine.ToString(), c.Host.Trim().ToLowerInvariant(),
            c.Port.ToString(), c.Username, CopyGroups.Secret(c.Password), c.Database, c.FilePath, c.Tls.ToString(),
            c.TlsVerify.ToString(), CopyGroups.Secret(c.TlsCaPem), HostRef(c.SshHostId));

        static Dictionary<string, CopyGroup<T>> Index<T>(List<CopyGroup<T>> groups, Func<T, string> id)
        {
            var d = new Dictionary<string, CopyGroup<T>>(StringComparer.Ordinal);
            foreach (var g in groups) foreach (var c in g.Copies) d[id(c)] = g;
            return d;
        }

        var hg = CopyGroups.Build(Hosts, HostKey, h => RankOf(h.TeamId, h.ProposedTeamId), h => h.UpdatedAt);
        var sg = CopyGroups.Build(Snippets, SnippetKey, s => RankOf(s.TeamId, s.ProposedTeamId), s => s.UpdatedAt);
        var kg = CopyGroups.Build(Keys, KeyKey, k => RankOf(k.TeamId, k.ProposedTeamId), k => k.UpdatedAt);
        var fg = CopyGroups.Build(Forwards, ForwardKey, f => RankOf(f.TeamId, f.ProposedTeamId), f => f.UpdatedAt);
        var dg = CopyGroups.Build(Databases, DbKey, c => RankOf(c.TeamId, c.ProposedTeamId), c => c.UpdatedAt);
        _hostGroups = Index(hg, h => h.Id); HostsShown = hg.Select(g => g.Primary).ToArray();
        _snippetGroups = Index(sg, s => s.Id); SnippetsShown = sg.Select(g => g.Primary).ToArray();
        _keyGroups = Index(kg, k => k.Id); KeysShown = kg.Select(g => g.Primary).ToArray();
        _forwardGroups = Index(fg, f => f.Id); ForwardsShown = fg.Select(g => g.Primary).ToArray();
        _dbGroups = Index(dg, c => c.Id); DatabasesShown = dg.Select(g => g.Primary).ToArray();
    }

    public IReadOnlyList<Host> CopiesOf(Host h) => _hostGroups.TryGetValue(h.Id, out var g) ? g.Copies : [h];
    public IReadOnlyList<Snippet> CopiesOf(Snippet s) => _snippetGroups.TryGetValue(s.Id, out var g) ? g.Copies : [s];
    public IReadOnlyList<SshKey> CopiesOf(SshKey k) => _keyGroups.TryGetValue(k.Id, out var g) ? g.Copies : [k];
    public IReadOnlyList<PortForward> CopiesOf(PortForward f) => _forwardGroups.TryGetValue(f.Id, out var g) ? g.Copies : [f];
    public IReadOnlyList<DbConnection> CopiesOf(DbConnection c) => _dbGroups.TryGetValue(c.Id, out var g) ? g.Copies : [c];

    public IEnumerable<CopySource> SourcesOf(Host h) => CopiesOf(h).Select(x => new CopySource(x.TeamId, x.ProposedTeamId, x.StripSecrets));
    public IEnumerable<CopySource> SourcesOf(Snippet s) => CopiesOf(s).Select(x => new CopySource(x.TeamId, x.ProposedTeamId, x.StripSecrets));
    public IEnumerable<CopySource> SourcesOf(SshKey k) => CopiesOf(k).Select(x => new CopySource(x.TeamId, x.ProposedTeamId, x.StripSecrets));
    public IEnumerable<CopySource> SourcesOf(PortForward f) => CopiesOf(f).Select(x => new CopySource(x.TeamId, x.ProposedTeamId, x.StripSecrets));
    public IEnumerable<CopySource> SourcesOf(DbConnection c) => CopiesOf(c).Select(x => new CopySource(x.TeamId, x.ProposedTeamId, x.StripSecrets));

    /// <summary>Kelompok cocok dengan filter cakupan (Semua / Pribadi / Team) bila salah satu salinannya cocok.</summary>
    public static bool MatchScope(int filter, IEnumerable<CopySource> sources) =>
        sources.Any(s => filter switch { 1 => string.IsNullOrEmpty(s.TeamId), 2 => !string.IsNullOrEmpty(s.TeamId), _ => true });

    /// <summary>Tim (id) dari salinan yang boleh ditulis, untuk pilihan awal pemilih team di editor.</summary>
    public List<string> WritableTeamIds<T>(IReadOnlyList<T> copies, Func<T, string?> team) =>
        copies.Select(team).Where(t => !string.IsNullOrEmpty(t) && CanWriteCopy(t)).Cast<string>().Distinct().ToList();

    /// <summary>Isi hasil edit untuk salinan host lain: identitas salinan dipertahankan; key/jump host hanya diganti bila diubah.</summary>
    public static Host CopyContent(Host sibling, Host edited, Host original) => edited with
    {
        Id = sibling.Id, TeamId = sibling.TeamId, ProposedTeamId = sibling.ProposedTeamId, Origin = sibling.Origin,
        StripSecrets = sibling.StripSecrets, UpdatedAt = sibling.UpdatedAt, Deleted = false,
        KeyId = edited.KeyId == original.KeyId ? sibling.KeyId : edited.KeyId,
        JumpHostId = edited.JumpHostId == original.JumpHostId ? sibling.JumpHostId : edited.JumpHostId,
    };

    public static Snippet CopyContent(Snippet sibling, Snippet edited) => edited with
    {
        Id = sibling.Id, TeamId = sibling.TeamId, ProposedTeamId = sibling.ProposedTeamId, Origin = sibling.Origin,
        StripSecrets = sibling.StripSecrets, UpdatedAt = sibling.UpdatedAt, Deleted = false,
    };

    public static PortForward CopyContent(PortForward sibling, PortForward edited, PortForward original) => edited with
    {
        Id = sibling.Id, TeamId = sibling.TeamId, ProposedTeamId = sibling.ProposedTeamId, Origin = sibling.Origin,
        StripSecrets = sibling.StripSecrets, UpdatedAt = sibling.UpdatedAt, Deleted = false,
        HostId = edited.HostId == original.HostId ? sibling.HostId : edited.HostId,
    };

    public static DbConnection CopyContent(DbConnection sibling, DbConnection edited, DbConnection original) => edited with
    {
        Id = sibling.Id, TeamId = sibling.TeamId, ProposedTeamId = sibling.ProposedTeamId, Origin = sibling.Origin,
        StripSecrets = sibling.StripSecrets, UpdatedAt = sibling.UpdatedAt, Deleted = false,
        SshHostId = edited.SshHostId == original.SshHostId ? sibling.SshHostId : edited.SshHostId,
    };

    /// <summary>Hapus semua salinan yang boleh ditulis; mengembalikan jumlah salinan team-anggota yang tidak bisa dihapus.</summary>
    public int DeleteCopies<T>(IReadOnlyList<T> copies, Func<T, string?> team, Action<T> delete)
    {
        int skipped = 0;
        foreach (var c in copies)
            if (CanWriteCopy(team(c))) delete(c); else skipped++;
        return skipped;
    }

    /// <summary>Teks konfirmasi hapus untuk kartu gabungan (menyebut semua sumber yang ikut terhapus).</summary>
    public string DeleteNote<T>(IReadOnlyList<T> copies, Func<T, string?> team, string baseNote)
    {
        if (copies.Count <= 1) return baseNote;
        var names = copies.Where(c => CanWriteCopy(team(c)))
            .Select(c => team(c) is { Length: > 0 } t ? TeamById(t)?.Name ?? "Team" : "Pribadi").Distinct().ToList();
        var ro = copies.Count(c => !CanWriteCopy(team(c)));
        return baseNote + $"\n\nKartu ini menggabungkan {copies.Count} salinan identik. Yang ikut dihapus: {string.Join(", ", names)}."
            + (ro > 0 ? $" {ro} salinan dari team tempat Anda anggota tetap ada (tidak bisa dihapus dari sini)." : "");
    }

    /// <summary>
    /// Simpan hasil editor ke semua salinan yang boleh ditulis, mengikuti centang team:
    /// salinan team yang masih dicentang diperbarui, team baru dibuatkan salinan, team yang dicentang-hapus dicabut
    /// (salinan team itu dihapus; bila tidak tersisa apa pun, salinan terakhir dikembalikan menjadi pribadi).
    /// Salinan milik team tempat pengguna hanya anggota tidak disentuh.
    /// </summary>
    /// <param name="copies">Salinan kelompok sebelum diedit (kosong untuk item baru).</param>
    /// <param name="edited">Isi hasil editor, berbasis salinan utama.</param>
    /// <param name="teams">Team yang dicentang (kosong = pribadi).</param>
    /// <param name="proposed">Team tujuan usulan (hanya bila <paramref name="teams"/> kosong).</param>
    /// <param name="withContent">Salin isi <c>edited</c> ke salinan lain (pertahankan identitas salinan itu).</param>
    /// <param name="withScope">Set team/usulan sebuah salinan; id kosong = salinan baru.</param>
    /// <returns>Salinan utama yang tersimpan dan jumlah team tempat item dibagikan.</returns>
    public (T? Saved, int Teams) SaveCopies<T>(IReadOnlyList<T> copies, T edited, IReadOnlyList<string> teams, IReadOnlyList<string> proposed,
        Func<T, string> id, Func<T, string?> team, Func<T, T, T> withContent, Func<T, string?, string?, bool, T> withScope,
        Func<T, T?> save, Action<T> delete) where T : class =>
        CopyGroups.Reconcile(copies, edited, teams, proposed, id, team, withContent, withScope, save, delete, CanWriteCopy);
}
