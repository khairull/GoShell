using System;
using System.Net.Sockets;

namespace GoShell;

/// <summary>
/// X11 forwarding: GoShell tidak memaketkan X server — pengguna menjalankan VcXsrv, X410, atau Xming.
/// OpenSSH Windows tidak punya xauth, jadi dipakai forwarding trusted (-Y).
/// </summary>
internal static class X11
{
    public static string Display
    {
        get
        {
            var d = Settings.Str(Settings.X11Display);
            return string.IsNullOrWhiteSpace(d) ? "localhost:0.0" : d.Trim();
        }
    }

    /// <summary>Host & port TCP X server dari DISPLAY (mis. localhost:0.0 → 127.0.0.1:6000).</summary>
    public static (string Host, int Port) Endpoint()
    {
        var d = Display;
        var colon = d.LastIndexOf(':');
        var host = colon > 0 ? d[..colon] : "127.0.0.1";
        if (host is "" or "localhost") host = "127.0.0.1";
        var num = colon >= 0 ? d[(colon + 1)..].Split('.')[0] : "0";
        return (host, 6000 + (int.TryParse(num, out var n) ? n : 0));
    }

    /// <summary>Ada X server yang mendengar di DISPLAY? (cek koneksi TCP singkat)</summary>
    public static bool ServerRunning()
    {
        try
        {
            var (host, port) = Endpoint();
            using var c = new TcpClient();
            return c.ConnectAsync(host, port).Wait(TimeSpan.FromMilliseconds(400)) && c.Connected;
        }
        catch { return false; }
    }
}
