using System;
using System.Net;
using System.Net.Sockets;

namespace GoShell;

/// <summary>Pemeriksaan aturan port forwarding sebelum dijalankan (tanpa ketergantungan UI, bisa diuji unit).</summary>
internal static class ForwardCheck
{
    private static string Clean(string addr) => addr.Trim().Trim('[', ']');

    public static bool IsLoopback(string addr)
    {
        var a = Clean(addr);
        if (a.Length == 0 || a.Equals("localhost", StringComparison.OrdinalIgnoreCase)) return true;
        return IPAddress.TryParse(a, out var ip) && IPAddress.IsLoopback(ip);
    }

    public static bool IsAllInterfaces(string addr) => Clean(addr) is "0.0.0.0" or "::" or "*";

    /// <summary>Peringatan bila port yang dibuka bisa dijangkau dari luar PC/server; null bila hanya loopback.</summary>
    public static string? ExposureWarning(string bindAddress, bool remote)
    {
        if (IsLoopback(bindAddress)) return null;
        if (remote)
            return "Port di server akan terbuka untuk jaringan di luar server (bila GatewayPorts di server mengizinkan). Pastikan memang perlu.";
        return IsAllInterfaces(bindAddress)
            ? "Port ini terbuka untuk semua komputer di jaringan, bukan hanya PC ini. Gunakan 127.0.0.1 kecuali memang ingin dibagikan."
            : $"Port ini bisa diakses dari jaringan lewat {Clean(bindAddress)}. Gunakan 127.0.0.1 kecuali memang ingin dibagikan.";
    }

    /// <summary>Pesan bila port lokal sudah dipakai aplikasi lain; null bila bebas atau tidak bisa dicek (nama host).</summary>
    public static string? LocalPortBusy(string bindAddress, int port)
    {
        var a = Clean(bindAddress);
        IPAddress ip;
        if (a.Length == 0 || a.Equals("localhost", StringComparison.OrdinalIgnoreCase)) ip = IPAddress.Loopback;
        else if (a == "*") ip = IPAddress.Any;
        else if (!IPAddress.TryParse(a, out ip!)) return null;
        try
        {
            var l = new TcpListener(ip, port) { ExclusiveAddressUse = true };
            l.Start();
            l.Stop();
            return null;
        }
        catch (SocketException) { return $"Port {port} di PC ini sedang dipakai aplikasi lain. Pilih port lain atau tutup aplikasi itu."; }
    }
}
