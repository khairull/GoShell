using System;
using System.Collections.Generic;
using System.Linq;
using GoShell;

/// <summary>Uji penggabungan tampilan salinan identik & penyimpanan serempak antar-team.</summary>
internal static class CopyTests
{
    private sealed record R(string Id, string? Team, string? Proposed, string Label, long Updated = 1, string Secret = "");

    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    // Team "A" & "B" dikelola (Ketua/Admin), "M" hanya anggota
    private static bool CanWrite(string? team) => team is null or "A" or "B";
    private static int Rank(R r) => CopyGroups.Rank(r.Team, r.Proposed, t => t is "A" or "B");
    private static string Key(R r) => CopyGroups.Key(r.Label, CopyGroups.Secret(r.Secret));

    /// <summary>Vault tiruan: simpan/hapus mencatat perubahan.</summary>
    private sealed class Store
    {
        public readonly Dictionary<string, R> Items = new();
        public readonly List<string> Deleted = [];
        private int _next = 100;
        public Store(params R[] rs) { foreach (var r in rs) Items[r.Id] = r; }
        public R? Save(R r)
        {
            var id = r.Id.Length == 0 ? "n" + _next++ : r.Id;
            var s = r with { Id = id };
            Items[id] = s;
            return s;
        }
        public void Delete(R r) { Items.Remove(r.Id); Deleted.Add(r.Id); }
        public (R? Saved, int Teams) Apply(IReadOnlyList<R> copies, R edited, string[] teams, string[]? proposed = null) =>
            CopyGroups.Reconcile(copies, edited, teams, proposed ?? [], x => x.Id, x => x.Team,
                (sib, ed) => ed with { Id = sib.Id, Team = sib.Team, Proposed = sib.Proposed },
                (x, t, p, existing) => x with { Id = existing ? x.Id : "", Team = t, Proposed = p },
                Save, Delete, CanWrite);
    }

    private static IReadOnlyList<R> Group(params R[] rs) =>
        CopyGroups.Build(rs, Key, Rank, r => r.Updated).Single().Copies;

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("salinan: isi identik digabung, pribadi jadi utama", () =>
        {
            var g = CopyGroups.Build(new[]
            {
                new R("m1", "M", null, "web"), new R("a1", "A", null, "web"), new R("p1", null, null, "web"), new R("x", null, null, "db"),
            }, Key, Rank, r => r.Updated);
            True(g.Count == 2, "dua kelompok");
            True(g[0].Primary.Id == "p1" && g[0].Copies.Select(c => c.Id).SequenceEqual(new[] { "p1", "a1", "m1" }), "urutan: pribadi, dikelola, anggota");
            True(g[1].Primary.Id == "x" && !g[1].IsMerged, "item berbeda tidak digabung");
        });

        yield return ("salinan: isi beda (mis. password) tetap terpisah", () =>
        {
            var g = CopyGroups.Build(new[] { new R("a", "A", null, "web", Secret: "pw1"), new R("b", "B", null, "web", Secret: "pw2") }, Key, Rank, r => r.Updated);
            True(g.Count == 2, "password beda → dua kartu");
        });

        yield return ("salinan: kunci kosong tidak pernah digabung", () =>
        {
            var g = CopyGroups.Build(new[] { new R("a", null, null, ""), new R("b", null, null, "") }, _ => "", Rank, r => r.Updated);
            True(g.Count == 2, "kunci kosong");
        });

        yield return ("simpan: edit kartu gabungan memperbarui semua salinan yang boleh ditulis, bukan milik anggota", () =>
        {
            var p = new R("p", null, null, "web"); var a = new R("a", "A", null, "web"); var m = new R("m", "M", null, "web");
            var st = new Store(p, a, m);
            var (saved, n) = st.Apply(Group(p, a, m), p with { Label = "web-baru" }, ["A"]);
            True(st.Items["p"].Label == "web-baru" && st.Items["p"].Team == null, "pribadi diperbarui & tetap pribadi");
            True(st.Items["a"].Label == "web-baru" && st.Items["a"].Team == "A", "salinan team A diperbarui");
            True(st.Items["m"].Label == "web", "salinan anggota tidak disentuh");
            True(st.Deleted.Count == 0 && n == 1 && saved?.Id == "p", "tidak ada yang dihapus; utama = pribadi");
        });

        yield return ("simpan: centang team baru → salinan baru; hapus centang → salinan team itu dicabut", () =>
        {
            var a = new R("a", "A", null, "web");
            var st = new Store(a);
            st.Apply(Group(a), a, ["A", "B"]);
            True(st.Items.Values.Count(x => x.Team == "B") == 1 && st.Items.Count == 2, "salinan B dibuat");
            var copies = Group(st.Items.Values.ToArray());
            st.Apply(copies, copies[0], ["B"]);
            True(st.Deleted.Contains("a") && st.Items.Values.Single().Team == "B", "salinan A dicabut, B tersisa");
        });

        yield return ("simpan: semua centang dihapus → salinan terakhir jadi pribadi (tidak hilang)", () =>
        {
            var a = new R("a", "A", null, "web"); var b = new R("b", "B", null, "web");
            var st = new Store(a, b);
            var (saved, _) = st.Apply(Group(a, b), a, []);
            True(st.Items.Count == 1 && st.Items.Values.Single().Team == null, "satu salinan pribadi tersisa");
            True(saved != null && saved.Team == null, "hasil = pribadi");
        });

        yield return ("simpan: item pribadi dibagikan ke 2 team → dipindah ke team pertama + salinan team kedua", () =>
        {
            var p = new R("p", null, null, "web");
            var st = new Store(p);
            var (_, n) = st.Apply(Group(p), p, ["A", "B"]);
            True(n == 2 && st.Items["p"].Team == "A" && st.Items.Values.Count(x => x.Team == "B") == 1 && st.Items.Count == 2, "perilaku lama dipertahankan");
        });

        yield return ("simpan: item baru tanpa team & dengan team", () =>
        {
            var st = new Store();
            var (s1, _) = st.Apply([], new R("", null, null, "baru"), []);
            True(s1 != null && s1.Team == null && st.Items.Count == 1, "item pribadi baru");
            var (s2, n) = st.Apply([], new R("", null, null, "baru2"), ["A", "B"]);
            True(n == 2 && s2 != null && st.Items.Values.Count(x => x.Label == "baru2") == 2, "dua salinan team");
        });

        yield return ("simpan: usulan ke team (bukan pengelola) memakai salinan utama", () =>
        {
            var p = new R("p", null, null, "web");
            var st = new Store(p);
            st.Apply(Group(p), p, [], ["M"]);
            True(st.Items["p"].Proposed == "M" && st.Items.Count == 1, "usulan pada salinan yang sama");
        });
    }
}
