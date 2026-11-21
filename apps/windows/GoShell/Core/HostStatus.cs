using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Linq;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Threading;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Status online host untuk halaman Hosts. Dua metode, masing-masing bisa dinyalakan di Pengaturan (bawaan mati):
/// ping ICMP dan TCP ke port SSH (sambung lalu langsung tutup — tanpa login, tanpa mengubah apa pun di server).
/// Host lewat jump host / proxy tidak dicek langsung (alamatnya memang tidak terjangkau langsung dari PC ini).
/// </summary>
internal static class HostStatus
{
    public enum State { Unknown, Checking, Online, Offline, Indirect }

    public sealed record Result(State State, string Detail, DateTime At);

    private static readonly ConcurrentDictionary<string, Result> Results = new();
    private static readonly SemaphoreSlim Limit = new(12);
    private static readonly TimeSpan MinInterval = TimeSpan.FromSeconds(30);

    public static bool PingEnabled => Settings.Bool(Settings.StatusPing, false);
    public static bool TcpEnabled => Settings.Bool(Settings.StatusTcp, false);
    public static bool Enabled => PingEnabled || TcpEnabled;

    /// <summary>Dipanggil (di thread mana pun) setiap ada hasil baru.</summary>
    public static event Action<string>? Changed;

    public static Result? Get(string hostId) => Enabled && Results.TryGetValue(hostId, out var r) ? r : null;

    public static void Clear() => Results.Clear();

    /// <summary>Cek semua host (paralel, maks. 12 sekaligus). Host yang baru dicek &lt; 30 detik lalu dilewati kecuali <paramref name="force"/>.</summary>
    public static void CheckAll(IEnumerable<Host> hosts, bool force = false)
    {
        if (!Enabled) return;
        foreach (var h in hosts)
        {
            if (!force && Results.TryGetValue(h.Id, out var r) && r.State != State.Checking && DateTime.UtcNow - r.At < MinInterval) continue;
            if (Results.TryGetValue(h.Id, out var cur) && cur.State == State.Checking) continue;
            Results[h.Id] = new Result(State.Checking, "Memeriksa…", DateTime.UtcNow);
            Changed?.Invoke(h.Id);
            var host = h;
            _ = Task.Run(async () =>
            {
                await Limit.WaitAsync();
                try { Results[host.Id] = await Check(host); }
                catch (Exception e) { Results[host.Id] = new Result(State.Offline, e.Message, DateTime.UtcNow); }
                finally { Limit.Release(); }
                Changed?.Invoke(host.Id);
            });
        }
    }

    private static async Task<Result> Check(Host h)
    {
        if (!string.IsNullOrEmpty(h.JumpHostId) || (h.Proxy is { } p && !string.IsNullOrWhiteSpace(p.Host)))
            return new Result(State.Indirect, "Lewat jump host / proxy — tidak dicek langsung", DateTime.UtcNow);
        var host = h.Hostname.Trim();
        var parts = new List<string>();
        bool? ping = null, tcp = null;
        if (PingEnabled)
        {
            try
            {
                using var pinger = new Ping();
                var reply = await pinger.SendPingAsync(host, 2000);
                ping = reply.Status == IPStatus.Success;
                parts.Add(ping == true ? $"ping {reply.RoundtripTime} ms" : $"ping gagal ({reply.Status})");
            }
            catch (Exception e) { ping = false; parts.Add("ping gagal (" + (e.InnerException?.Message ?? e.Message) + ")"); }
        }
        if (TcpEnabled)
        {
            var sw = System.Diagnostics.Stopwatch.StartNew();
            try
            {
                using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(3));
                using var client = new TcpClient();
                await client.ConnectAsync(host, h.Port, cts.Token);
                tcp = true;
                parts.Add($"port SSH {h.Port} terbuka ({sw.ElapsedMilliseconds} ms)");
            }
            catch (OperationCanceledException) { tcp = false; parts.Add($"port SSH {h.Port}: waktu habis"); }
            catch (Exception e) { tcp = false; parts.Add($"port SSH {h.Port}: " + (e is SocketException se ? se.SocketErrorCode.ToString() : e.Message)); }
        }
        // Bila TCP dicek, itulah penentu "bisa diakses SSH"; ping saja hanya menandakan host hidup.
        var online = tcp ?? ping ?? false;
        return new Result(online ? State.Online : State.Offline, string.Join(" · ", parts), DateTime.UtcNow);
    }
}
