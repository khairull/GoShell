using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Pemeriksaan pembaruan paket untuk semua server Linux (baca-saja via SSH, tanpa sudo).
/// Menyimpan hasil per host (termasuk cache lokal di disk) agar kartu host tetap menampilkan badge paket antar sesi.
/// </summary>
internal static class HostUpdates
{
    public enum State { Unknown, Checking, Done, Failed }

    public sealed record Result(State State, ServerUpdateInfo? Info, string? Error, DateTime At);

    private sealed class CachedEntry
    {
        public string Manager { get; set; } = "";
        public uint Total { get; set; }
        public uint Security { get; set; }
        public bool RebootRequired { get; set; }
        public string[] Packages { get; set; } = [];
        public long CheckedAtTicks { get; set; }
        public ulong? CacheAgeSecs { get; set; }
        public bool Stale { get; set; }
        public string InfoError { get; set; } = "";
        /// <summary>Pesan galat bila pengecekan gagal total (koneksi/timeout); null = berhasil.</summary>
        public string? Failed { get; set; }
    }

    private static readonly ConcurrentDictionary<string, Result> Results = new();
    private static readonly SemaphoreSlim Limit = new(5);
    private static int _active;
    private static bool _loaded;
    private static string CachePath => Path.Combine(Config.LocalDir, "host-updates.json");

    public static bool IsChecking => Volatile.Read(ref _active) > 0;
    public static event Action<string>? Changed;

    private static void EnsureLoaded()
    {
        if (_loaded) return;
        _loaded = true;
        try
        {
            if (!File.Exists(CachePath)) return;
            var map = JsonSerializer.Deserialize<Dictionary<string, CachedEntry>>(File.ReadAllText(CachePath));
            if (map == null) return;
            foreach (var (id, c) in map)
            {
                var at = new DateTime(c.CheckedAtTicks, DateTimeKind.Utc);
                if (c.Failed != null) { Results.TryAdd(id, new Result(State.Failed, null, c.Failed, at)); continue; }
                var info = new ServerUpdateInfo(c.Manager, c.Total, c.Security, c.Packages ?? [], c.RebootRequired,
                    c.CacheAgeSecs, c.Stale, c.InfoError ?? "");
                Results.TryAdd(id, new Result(State.Done, info, null, at));
            }
        }
        catch { }
    }

    private static void SaveCache()
    {
        try
        {
            var map = new Dictionary<string, CachedEntry>();
            foreach (var (id, r) in Results)
            {
                // Hasil gagal ikut disimpan agar kartu tetap menjelaskan kenapa tidak ada info setelah app dibuka ulang
                if (r.State == State.Failed)
                {
                    map[id] = new CachedEntry { Failed = r.Error ?? "Gagal memeriksa pembaruan", CheckedAtTicks = r.At.ToUniversalTime().Ticks };
                    continue;
                }
                if (r.State != State.Done || r.Info == null) continue;
                map[id] = new CachedEntry
                {
                    Manager = r.Info.Manager,
                    Total = r.Info.Total,
                    Security = r.Info.Security,
                    RebootRequired = r.Info.RebootRequired,
                    Packages = r.Info.Packages,
                    CheckedAtTicks = r.At.ToUniversalTime().Ticks,
                    CacheAgeSecs = r.Info.CacheAgeSecs,
                    Stale = r.Info.Stale,
                    InfoError = r.Info.Error,
                };
            }
            File.WriteAllText(CachePath, JsonSerializer.Serialize(map));
        }
        catch { }
    }

    public static Result? Get(string hostId)
    {
        EnsureLoaded();
        return Results.TryGetValue(hostId, out var r) ? r : null;
    }

    public static void Clear()
    {
        Results.Clear();
        try { if (File.Exists(CachePath)) File.Delete(CachePath); } catch { }
    }

    /// <summary>Periksa pembaruan paket di seluruh host secara paralel (maks. 5 koneksi SSH bersamaan).</summary>
    public static void CheckAll(AppModel model, IEnumerable<Host> hosts)
    {
        EnsureLoaded();
        var list = hosts.ToList();
        if (list.Count == 0) { model.Flash("Belum ada host untuk diperiksa"); return; }
        model.Flash($"Memeriksa pembaruan paket di {list.Count} server…");
        foreach (var h in list)
        {
            if (Results.TryGetValue(h.Id, out var cur) && cur.State == State.Checking) continue;
            var target = model.SshTarget(h.Id);
            if (target == null) continue;
            Results[h.Id] = new Result(State.Checking, null, null, DateTime.UtcNow);
            Interlocked.Increment(ref _active);
            Changed?.Invoke(h.Id);
            var host = h;
            _ = Task.Run(async () =>
            {
                await Limit.WaitAsync();
                try
                {
                    var info = await GoshellCoreMethods.CheckServerUpdates(target);
                    Results[host.Id] = new Result(State.Done, info, null, DateTime.UtcNow);
                    SaveCache();
                }
                catch (Exception e)
                {
                    Results[host.Id] = new Result(State.Failed, null, Errors.Text(e), DateTime.UtcNow);
                    SaveCache();
                }
                finally
                {
                    Limit.Release();
                    Interlocked.Decrement(ref _active);
                }
                Changed?.Invoke(host.Id);
            });
        }
    }
}
