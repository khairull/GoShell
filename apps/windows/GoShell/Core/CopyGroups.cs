using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace GoShell;

/// <summary>
/// Sekelompok salinan dengan isi identik (mis. host yang sama dari vault pribadi, Team A, dan Team B).
/// Penyimpanan tetap per salinan (tiap team terenkripsi dengan kuncinya sendiri); yang digabung hanya tampilannya.
/// </summary>
internal sealed class CopyGroup<T>
{
    /// <summary>Salinan yang dipakai untuk tampilan, connect, dan sebagai dasar edit.</summary>
    public T Primary { get; }
    /// <summary>Semua salinan, Primary paling depan.</summary>
    public IReadOnlyList<T> Copies { get; }
    public bool IsMerged => Copies.Count > 1;

    public CopyGroup(IReadOnlyList<T> copies)
    {
        Copies = copies;
        Primary = copies[0];
    }
}

/// <summary>Pengelompokan salinan identik. Logika murni (tanpa UI) — diuji di GoShell.Tests.</summary>
internal static class CopyGroups
{
    /// <summary>
    /// Kelompokkan <paramref name="items"/> menurut kunci isi. Urutan kelompok mengikuti kemunculan pertama
    /// (urutan asal dipertahankan), dan di dalam kelompok salinan diurutkan menurut <paramref name="rank"/>
    /// (kecil = lebih diutamakan) lalu <paramref name="updatedAt"/> terbaru.
    /// Item dengan kunci kosong tidak pernah digabung.
    /// </summary>
    public static List<CopyGroup<T>> Build<T>(IEnumerable<T> items, Func<T, string> contentKey, Func<T, int> rank, Func<T, long> updatedAt)
    {
        var order = new List<string>();
        var buckets = new Dictionary<string, List<T>>(StringComparer.Ordinal);
        int solo = 0;
        foreach (var it in items)
        {
            var k = contentKey(it);
            if (string.IsNullOrEmpty(k)) k = "\u0000solo" + solo++;
            if (!buckets.TryGetValue(k, out var list))
            {
                buckets[k] = list = [];
                order.Add(k);
            }
            list.Add(it);
        }
        return order.Select(k => new CopyGroup<T>(buckets[k].OrderBy(rank).ThenByDescending(updatedAt).ToList())).ToList();
    }

    /// <summary>
    /// Prioritas sumber: 0 = pribadi, 1 = usulan pribadi ke team, 2 = team yang dikelola (Ketua/Admin), 3 = team sebagai anggota.
    /// </summary>
    public static int Rank(string? teamId, string? proposedTeamId, Func<string, bool> canManageTeam)
    {
        if (string.IsNullOrEmpty(teamId)) return string.IsNullOrEmpty(proposedTeamId) ? 0 : 1;
        return canManageTeam(teamId) ? 2 : 3;
    }

    /// <summary>Kunci isi dari daftar bagian. Bagian rahasia di-hash (tidak pernah tersimpan/ditampilkan apa adanya).</summary>
    public static string Key(params string?[] parts)
    {
        var sb = new StringBuilder();
        foreach (var p in parts) sb.Append(p ?? "\u0001").Append('\u001f');
        return Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(sb.ToString())));
    }

    /// <summary>Sidik rahasia untuk pembanding (bukan untuk disimpan): kosong = tidak ada.</summary>
    public static string Secret(string? value) =>
        string.IsNullOrEmpty(value) ? "" : Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes("goshell-copy-cmp:" + value)))[..16];

    public static (T? Saved, int Teams) Reconcile<T>(IReadOnlyList<T> copies, T edited, IReadOnlyList<string> teams, IReadOnlyList<string> proposed,
        Func<T, string> id, Func<T, string?> team, Func<T, T, T> withContent, Func<T, string?, string?, bool, T> withScope,
        Func<T, T?> save, Action<T> delete, Func<string?, bool> canWrite) where T : class
    {
        var writable = copies.Where(c => canWrite(team(c))).ToList();
        var primaryId = copies.Count > 0 ? id(copies[0]) : "";
        T? saved = null;
        var usedIds = new HashSet<string>(StringComparer.Ordinal);
        int shared = 0;

        T Content(T copy) => id(copy) == primaryId ? edited : withContent(copy, edited);
        void Keep(T? s, bool primary)
        {
            if (s == null) return;
            usedIds.Add(id(s));
            if (primary) saved = s; else saved ??= s;
        }

        if (teams.Count > 0)
        {
            foreach (var t in teams)
            {
                // Salinan team ini sudah ada → perbarui; bila belum, pindahkan salinan pribadi utama ke team ini
                // (perilaku lama "bagikan ke team"), selain itu buat salinan baru.
                var existing = writable.FirstOrDefault(c => team(c) == t && !usedIds.Contains(id(c)));
                var personalPrimary = writable.FirstOrDefault(c => id(c) == primaryId && string.IsNullOrEmpty(team(c)) && !usedIds.Contains(id(c)));
                var target = existing ?? personalPrimary;
                var next = target != null ? withScope(Content(target), t, null, true) : withScope(edited, t, null, false);
                Keep(save(next), target != null && id(target) == primaryId);
                shared++;
            }
        }
        else if (proposed.Count > 0)
        {
            var first = true;
            foreach (var pt in proposed)
            {
                var target = first ? writable.FirstOrDefault(c => id(c) == primaryId) : null;
                var next = target != null ? withScope(Content(target), null, pt, true) : withScope(edited, null, pt, false);
                Keep(save(next), first);
                first = false;
            }
        }
        // Salinan pribadi lain (bukan team) ikut diperbarui isinya
        foreach (var c in writable.Where(c => string.IsNullOrEmpty(team(c)) && !usedIds.Contains(id(c))).ToList())
            Keep(save(withScope(Content(c), null, null, true)), id(c) == primaryId);
        // Salinan team yang dicentang-hapus: cabut. Bila tidak ada yang tersisa, jadikan pribadi (seperti perilaku lama).
        foreach (var c in writable.Where(c => !string.IsNullOrEmpty(team(c)) && !usedIds.Contains(id(c))).ToList())
        {
            if (usedIds.Count == 0 && teams.Count == 0 && proposed.Count == 0) Keep(save(withScope(Content(c), null, null, true)), true);
            else delete(c);
        }
        if (copies.Count == 0 && teams.Count == 0 && proposed.Count == 0) Keep(save(edited), true);
        return (saved, shared);
    }
}
