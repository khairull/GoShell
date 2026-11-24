using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Dispatching;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>Menjalankan aturan port forwarding sebagai proses `ssh -N` di latar belakang (dengan auto-reconnect eksponensial).</summary>
internal sealed class TunnelManager
{
    public enum State { Starting, Running, Failed }
    public sealed record Status(State State, string? Message = null);

    private sealed class Spec(PortForward f, Host host, SshKey? key, Host? jump)
    {
        public PortForward Forward { get; } = f;
        public Host Host { get; } = host;
        public SshKey? Key { get; } = key;
        public Host? Jump { get; } = jump;
        public bool WasEstablished { get; set; }
        public int RetryCount { get; set; }
        public CancellationTokenSource? RetryCts { get; set; }
    }

    private readonly Dictionary<string, Status> _states = [];
    private readonly Dictionary<string, (Process p, SshCommand cmd, List<string> err)> _procs = [];
    private readonly Dictionary<string, Spec> _specs = [];
    public event Action? Changed;

    public Status? StatusOf(string id) => _states.TryGetValue(id, out var s) ? s : null;
    public bool IsRunning(string id) => _states.TryGetValue(id, out var s) && s.State != State.Failed;
    public int RunningCount => _states.Values.Count(s => s.State != State.Failed);

    public void Start(PortForward f, Host host, SshKey? key, Host? jump)
    {
        Stop(f.Id);
        var specObj = new Spec(f, host, key, jump);
        _specs[f.Id] = specObj;
        LaunchProcess(specObj);
    }

    private void LaunchProcess(Spec sp)
    {
        var f = sp.Forward;
        string[] spec = f.Kind switch
        {
            ForwardKind.Local => new[] { "-L", $"{f.BindAddress}:{f.BindPort}:{f.DestHost}:{f.DestPort}" },
            ForwardKind.Remote => new[] { "-R", $"{f.BindAddress}:{f.BindPort}:{f.DestHost}:{f.DestPort}" },
            _ => new[] { "-D", $"{f.BindAddress}:{f.BindPort}" },
        };
        SshCommand cmd;
        try
        {
            cmd = new SshCommand(sp.Host, sp.Key, sp.Jump,
                new[] { "-N", "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=20", "-o", "ServerAliveCountMax=3", "-o", "BatchMode=no" }.Concat(spec),
                noTty: true);
        }
        catch (Exception e)
        {
            _states[f.Id] = new Status(State.Failed, Errors.Text(e));
            Changed?.Invoke();
            return;
        }
        var psi = new ProcessStartInfo(SshCommand.SshExe)
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true,
            RedirectStandardOutput = true, RedirectStandardInput = true
        };
        foreach (var a in cmd.Args) psi.ArgumentList.Add(a);
        psi.Environment.Clear();
        foreach (var kv in cmd.Env) psi.Environment[kv.Key] = kv.Value;

        var dq = App.Window?.DispatcherQueue ?? DispatcherQueue.GetForCurrentThread();
        var err = new List<string>();
        var p = new Process { StartInfo = psi, EnableRaisingEvents = true };
        var id = f.Id;
        p.ErrorDataReceived += (_, e) => { if (!string.IsNullOrWhiteSpace(e.Data)) lock (err) err.Add(e.Data.Trim()); };
        p.Exited += (_, _) => dq?.TryEnqueue(() => Ended(id, p));
        try
        {
            p.Start();
            p.BeginErrorReadLine();
            _procs[id] = (p, cmd, err);
            _states[id] = new Status(State.Starting, sp.RetryCount > 0 ? $"Menyambung ulang ({sp.RetryCount}/5)…" : null);
            Changed?.Invoke();
            // Jika setelah 2,5 detik proses masih hidup, tunnel dianggap aktif.
            _ = Task.Delay(2500).ContinueWith(_ => dq?.TryEnqueue(() =>
            {
                if (_procs.TryGetValue(id, out var x) && x.p == p && !p.HasExited)
                {
                    sp.WasEstablished = true;
                    sp.RetryCount = 0;
                    _states[id] = new Status(State.Running);
                    Changed?.Invoke();
                }
            }));
        }
        catch (Exception e)
        {
            cmd.Cleanup();
            _states[id] = new Status(State.Failed, e.Message);
            Changed?.Invoke();
        }
    }

    public void Stop(string id)
    {
        if (_specs.Remove(id, out var sp))
            sp.RetryCts?.Cancel();
        if (_procs.Remove(id, out var x))
        {
            try { if (!x.p.HasExited) x.p.Kill(true); } catch { }
            x.cmd.Cleanup();
        }
        _states.Remove(id);
        Changed?.Invoke();
    }

    public void StopAll()
    {
        foreach (var id in _specs.Keys.Concat(_procs.Keys).Distinct().ToList()) Stop(id);
    }

    private void Ended(string id, Process p)
    {
        if (!_procs.TryGetValue(id, out var x) || x.p != p) return; // dihentikan manual
        _procs.Remove(id);
        x.cmd.Cleanup();
        string msg;
        lock (x.err) msg = x.err.LastOrDefault() ?? "";

        if (_specs.TryGetValue(id, out var sp) && sp.WasEstablished && sp.RetryCount < 5 && Settings.Bool(Settings.TunnelAutoReconnect, true))
        {
            sp.RetryCount++;
            int[] delays = [3, 6, 12, 24, 45];
            var waitSec = delays[Math.Min(sp.RetryCount - 1, delays.Length - 1)];
            _states[id] = new Status(State.Starting, $"Terputus — menyambung ulang dalam {waitSec} dtk ({sp.RetryCount}/5)…");
            Changed?.Invoke();
            sp.RetryCts?.Cancel();
            var cts = sp.RetryCts = new CancellationTokenSource();
            var dq = App.Window?.DispatcherQueue;
            _ = Task.Delay(TimeSpan.FromSeconds(waitSec), cts.Token).ContinueWith(t =>
            {
                if (!t.IsCanceled && _specs.ContainsKey(id))
                    dq?.TryEnqueue(() => LaunchProcess(sp));
            });
            return;
        }

        _specs.Remove(id);
        _states[id] = new Status(State.Failed, msg.Length == 0 ? $"ssh keluar dengan kode {p.ExitCode}" : msg);
        Changed?.Invoke();
    }
}
