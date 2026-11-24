using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Pemeriksaan pembaruan paket untuk semua server Linux (baca-saja via SSH, tanpa sudo).
/// Menyimpan hasil per host agar kartu host dapat menampilkan ikon/badge penanda paket yang perlu diperbarui.
/// </summary>
internal static class HostUpdates
{
    public enum State { Unknown, Checking, Done, Failed }

    public sealed record Result(State State, ServerUpdateInfo? Info, string? Error, DateTime At);

    private static readonly ConcurrentDictionary<string, Result> Results = new();
    private static readonly SemaphoreSlim Limit = new(5);
    private static int _active;

    public static bool IsChecking => Volatile.Read(ref _active) > 0;
    public static event Action<string>? Changed;

    public static Result? Get(string hostId) => Results.TryGetValue(hostId, out var r) ? r : null;

    public static void Clear() => Results.Clear();

    /// <summary>Periksa pembaruan paket di seluruh host secara paralel (maks. 5 koneksi SSH bersamaan).</summary>
    public static void CheckAll(AppModel model, IEnumerable<Host> hosts)
    {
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
                }
                catch (Exception e)
                {
                    Results[host.Id] = new Result(State.Failed, null, Errors.Text(e), DateTime.UtcNow);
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
