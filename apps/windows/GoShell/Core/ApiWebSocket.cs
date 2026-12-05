using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.WebSockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;

internal enum ApiWsState { Closed, Connecting, Open }

/// <summary>Satu entri log WebSocket. <see cref="Kind"/>: "in", "out", atau "sys" (status/galat).</summary>
internal sealed record ApiWsMessage(DateTimeOffset At, string Kind, string Text, int SizeBytes, bool Binary = false);

/// <summary>
/// Koneksi WebSocket API Client (URL ws:// / wss://). Header, auth (Bearer/Basic/API Key/OAuth 2.0/JWT/Cookie/Digest/NTLM),
/// cookie jar, proxy, dan opsi SSL request dipakai saat handshake. Log menyimpan 1.000 pesan terbaru.
/// Script pre-request/tes tidak dijalankan untuk WebSocket.
/// </summary>
internal sealed class ApiWsSession : IDisposable
{
    public const int MaxLog = 1000;
    private const int MaxMessageBytes = 4 * 1024 * 1024;

    private readonly object _gate = new();
    private readonly List<ApiWsMessage> _log = [];
    private ClientWebSocket? _socket;
    private CancellationTokenSource? _cts;
    private readonly SemaphoreSlim _sendLock = new(1, 1);

    public ApiWsSession(string requestId) => RequestId = requestId;

    public string RequestId { get; }
    public ApiWsState State { get; private set; }
    public string Url { get; private set; } = "";
    public string? SubProtocol { get; private set; }
    /// <summary>Bertambah setiap ada pesan baru; dipakai UI untuk menambah baris tanpa menggambar ulang semua.</summary>
    public int TotalMessages { get; private set; }

    /// <summary>Dipanggil dari thread latar setiap log/status berubah. Argumen: true bila status koneksi berubah.</summary>
    public event Action<bool>? Changed;

    public static bool IsWebSocketUrl(string url)
    {
        var u = (url ?? "").TrimStart();
        return u.StartsWith("ws://", StringComparison.OrdinalIgnoreCase) || u.StartsWith("wss://", StringComparison.OrdinalIgnoreCase);
    }

    public List<ApiWsMessage> Snapshot()
    {
        lock (_gate) return [.. _log];
    }

    public void ClearLog()
    {
        lock (_gate) _log.Clear();
        Changed?.Invoke(true);
    }

    private void Add(string kind, string text, int size = 0, bool binary = false)
    {
        lock (_gate)
        {
            _log.Add(new ApiWsMessage(DateTimeOffset.Now, kind, text, size, binary));
            if (_log.Count > MaxLog) _log.RemoveRange(0, _log.Count - MaxLog);
            TotalMessages++;
        }
        Changed?.Invoke(false);
    }

    private void SetState(ApiWsState s)
    {
        State = s;
        Changed?.Invoke(true);
    }

    public async Task ConnectAsync(ApiRequestItem req, ApiEnvironment? env)
    {
        await CloseAsync();
        var url = ApiClientEngine.BuildUrl(req, env);
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || (uri.Scheme != "ws" && uri.Scheme != "wss"))
        {
            Add("sys", "URL WebSocket tidak valid (harus diawali ws:// atau wss://): " + url);
            return;
        }
        Url = url;
        SubProtocol = null;
        SetState(ApiWsState.Connecting);
        var cts = new CancellationTokenSource();
        _cts = cts;
        var ws = new ClientWebSocket();
        _socket = ws;
        try
        {
            if (req.AuthKind == "oauth2") await ApiClientEngine.RefreshOAuth2IfNeededAsync(req, env, cts.Token);
            var o = ws.Options;
            o.KeepAliveInterval = TimeSpan.FromSeconds(30);
            o.Cookies = ApiClientEngine.SessionCookies;
            foreach (var (k, v) in ApiClientEngine.EffectiveHeaders(req, env))
            {
                if (k.Equals("Content-Type", StringComparison.OrdinalIgnoreCase)) continue;
                if (k.Equals("Sec-WebSocket-Protocol", StringComparison.OrdinalIgnoreCase))
                {
                    foreach (var p in v.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)) o.AddSubProtocol(p);
                    continue;
                }
                try { o.SetRequestHeader(k, v); }
                catch (ArgumentException) { Add("sys", $"Header \"{k}\" diatur otomatis oleh WebSocket dan diabaikan"); }
            }
            if (req.AuthKind is "digest" or "ntlm")
                o.Credentials = new NetworkCredential(ApiClientEngine.ResolveVars(req.AuthUser, env), ApiClientEngine.ResolveVars(req.AuthPass, env));
            var proxy = ApiClientEngine.ResolveVars(req.ProxyUrl.Trim(), env);
            if (proxy.Length > 0)
            {
                if (!Uri.TryCreate(proxy, UriKind.Absolute, out var pu)) throw new InvalidOperationException("Alamat proxy tidak valid: " + proxy);
                o.Proxy = new WebProxy(pu);
            }
            if (req.AllowInsecureSsl) o.RemoteCertificateValidationCallback = (_, _, _, _) => true;
            if (!string.IsNullOrWhiteSpace(req.ClientCertPath))
                o.ClientCertificates.Add(ApiClientEngine.LoadClientCert(req, env)); // mTLS (handshake memakai sertifikat klien yang sama dengan HTTP)

            using var connectCts = CancellationTokenSource.CreateLinkedTokenSource(cts.Token);
            connectCts.CancelAfter(TimeSpan.FromSeconds(Math.Clamp(req.TimeoutSecs <= 0 ? 60 : req.TimeoutSecs, 5, 300)));
            await ws.ConnectAsync(uri, connectCts.Token);
            SubProtocol = string.IsNullOrEmpty(ws.SubProtocol) ? null : ws.SubProtocol;
            Add("sys", $"Tersambung ke {url}" + (SubProtocol != null ? $" (subprotokol {SubProtocol})" : ""));
            SetState(ApiWsState.Open);
            _ = Task.Run(() => ReceiveLoop(ws, cts.Token));
        }
        catch (Exception e)
        {
            var msg = e is OperationCanceledException ? (cts.IsCancellationRequested ? "Koneksi dibatalkan" : "Handshake melewati batas waktu")
                : e is WebSocketException we && we.InnerException != null ? $"{we.Message} ({we.InnerException.Message})" : e.Message;
            Add("sys", "Gagal tersambung: " + msg);
            ws.Dispose();
            if (ReferenceEquals(_socket, ws)) _socket = null;
            SetState(ApiWsState.Closed);
        }
    }

    private async Task ReceiveLoop(ClientWebSocket ws, CancellationToken ct)
    {
        var buf = new byte[64 * 1024];
        var msg = new List<byte>();
        try
        {
            while (ws.State == WebSocketState.Open && !ct.IsCancellationRequested)
            {
                msg.Clear();
                WebSocketReceiveResult r;
                var truncated = false;
                do
                {
                    r = await ws.ReceiveAsync(buf, ct);
                    if (r.MessageType == WebSocketMessageType.Close) break;
                    if (msg.Count + r.Count <= MaxMessageBytes) msg.AddRange(buf.AsSpan(0, r.Count).ToArray());
                    else truncated = true;
                } while (!r.EndOfMessage);

                if (r.MessageType == WebSocketMessageType.Close)
                {
                    var why = string.IsNullOrEmpty(r.CloseStatusDescription) ? "" : $": {r.CloseStatusDescription}";
                    Add("sys", $"Server menutup koneksi ({(int?)r.CloseStatus ?? 0} {r.CloseStatus}{why})");
                    try { await ws.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, "", CancellationToken.None); } catch { }
                    break;
                }
                var bytes = msg.ToArray();
                var note = truncated ? $"  … [dipotong, pesan > {MaxMessageBytes / 1024 / 1024} MB]" : "";
                if (r.MessageType == WebSocketMessageType.Text)
                    Add("in", Encoding.UTF8.GetString(bytes) + note, bytes.Length);
                else
                    Add("in", $"[biner {bytes.Length:N0} byte] {Convert.ToHexString(bytes, 0, Math.Min(64, bytes.Length))}{(bytes.Length > 64 ? "…" : "")}{note}", bytes.Length, binary: true);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception e) when (e is WebSocketException or ObjectDisposedException or System.IO.IOException)
        {
            if (!ct.IsCancellationRequested) Add("sys", "Koneksi terputus: " + e.Message);
        }
        finally
        {
            if (ReferenceEquals(_socket, ws))
            {
                _socket = null;
                SetState(ApiWsState.Closed);
            }
            ws.Dispose();
        }
    }

    public async Task<bool> SendAsync(string text)
    {
        var ws = _socket;
        if (ws == null || ws.State != WebSocketState.Open) { Add("sys", "Belum tersambung"); return false; }
        var bytes = Encoding.UTF8.GetBytes(text);
        await _sendLock.WaitAsync();
        try
        {
            await ws.SendAsync(bytes, WebSocketMessageType.Text, true, _cts?.Token ?? CancellationToken.None);
            Add("out", text, bytes.Length);
            return true;
        }
        catch (Exception e)
        {
            Add("sys", "Gagal mengirim: " + e.Message);
            return false;
        }
        finally { _sendLock.Release(); }
    }

    public async Task CloseAsync()
    {
        var ws = _socket;
        var cts = _cts;
        if (ws == null) return;
        _socket = null;
        try
        {
            if (ws.State == WebSocketState.Open)
            {
                using var t = new CancellationTokenSource(TimeSpan.FromSeconds(3));
                await ws.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, "Ditutup GoShell", t.Token);
            }
        }
        catch { }
        cts?.Cancel();
        ws.Dispose();
        Add("sys", "Koneksi ditutup");
        SetState(ApiWsState.Closed);
    }

    public void Dispose()
    {
        Changed = null;
        _cts?.Cancel();
        try { _socket?.Abort(); _socket?.Dispose(); } catch { }
        _socket = null;
    }
}
