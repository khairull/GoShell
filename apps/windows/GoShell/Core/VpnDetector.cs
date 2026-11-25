using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.NetworkInformation;
using System.Net.Sockets;

namespace GoShell;

/// <summary>
/// Deteksi status VPN perusahaan di Windows — khususnya **FortiClient VPN** dan **Palo Alto GlobalProtect**
/// (serta WireGuard, OpenVPN, Cisco AnyConnect) — lengkap dengan pembuka cepat aplikasi klien VPN.
/// </summary>
internal static class VpnDetector
{
    public sealed record VpnApp(string Name, string ExePath);

    public sealed record VpnStatus(
        bool IsConnected,
        string? ActiveProvider,
        string? TunnelIp,
        string? AdapterName,
        IReadOnlyList<VpnApp> InstalledClients);

    private static readonly (string Label, string[] AdapterKeywords, string[] CandidatePaths)[] KnownVpns =
    [
        (
            "FortiClient",
            ["fortinet", "fortissl", "forticlient", "ftvn"],
            [
                @"C:\Program Files\Fortinet\FortiClient\FortiClient.exe",
                @"C:\Program Files (x86)\Fortinet\FortiClient\FortiClient.exe",
            ]
        ),
        (
            "GlobalProtect",
            ["pangp", "globalprotect", "palo alto"],
            [
                @"C:\Program Files\Palo Alto Networks\GlobalProtect\PanGPA.exe",
                @"C:\Program Files (x86)\Palo Alto Networks\GlobalProtect\PanGPA.exe",
            ]
        ),
        (
            "WireGuard",
            ["wireguard"],
            [@"C:\Program Files\WireGuard\wireguard.exe"]
        ),
        (
            "OpenVPN",
            ["openvpn", "tap-windows", "wintun"],
            [
                @"C:\Program Files\OpenVPN\bin\openvpn-gui.exe",
                @"C:\Program Files\OpenVPN Connect\OpenVPNConnect.exe",
            ]
        ),
        (
            "Cisco AnyConnect",
            ["anyconnect", "cisco secure client"],
            [
                @"C:\Program Files (x86)\Cisco\Cisco AnyConnect Secure Mobility Client\vpnui.exe",
                @"C:\Program Files (x86)\Cisco\Cisco Secure Client\UI\csc_ui.exe",
            ]
        ),
    ];

    public static VpnStatus Detect()
    {
        var installed = new List<VpnApp>();
        foreach (var (label, _, paths) in KnownVpns)
        {
            var hit = paths.FirstOrDefault(File.Exists);
            if (hit != null) installed.Add(new VpnApp(label, hit));
        }

        try
        {
            foreach (var nic in NetworkInterface.GetAllNetworkInterfaces())
            {
                if (nic.OperationalStatus != OperationalStatus.Up) continue;
                if (nic.NetworkInterfaceType == NetworkInterfaceType.Loopback) continue;

                var blob = $"{nic.Name} {nic.Description}".ToLowerInvariant();
                string? matchedProvider = null;
                foreach (var (label, keywords, _) in KnownVpns)
                {
                    if (keywords.Any(blob.Contains)) { matchedProvider = label; break; }
                }
                if (matchedProvider == null && nic.NetworkInterfaceType == NetworkInterfaceType.Ppp)
                    matchedProvider = "VPN";

                if (matchedProvider == null) continue;

                var ip = nic.GetIPProperties().UnicastAddresses
                    .FirstOrDefault(a => a.Address.AddressFamily == AddressFamily.InterNetwork && !a.Address.ToString().StartsWith("169.254."))
                    ?.Address.ToString();

                // Adapter virtual GlobalProtect/FortiClient yang sedang tidak tersambung terkadang tetap berstatus Up tanpa IP tunnel valid
                if (string.IsNullOrEmpty(ip)) continue;

                return new VpnStatus(true, matchedProvider, ip, nic.Description, installed);
            }
        }
        catch { }

        return new VpnStatus(false, null, null, null, installed);
    }

    public static bool LaunchClient(VpnApp app)
    {
        try
        {
            if (!File.Exists(app.ExePath)) return false;
            Process.Start(new ProcessStartInfo(app.ExePath) { UseShellExecute = true });
            return true;
        }
        catch { return false; }
    }

    /// <summary>Cek apakah host ini bertanda butuh VPN (tag `vpn`, `forticlient`, `globalprotect`, atau `jumpserver`).</summary>
    public static bool HostSuggestsVpn(uniffi.goshell_core.Host h) =>
        h.Tags.Any(t => t.Equals("vpn", StringComparison.OrdinalIgnoreCase)
            || t.Equals("forticlient", StringComparison.OrdinalIgnoreCase)
            || t.Equals("globalprotect", StringComparison.OrdinalIgnoreCase)
            || t.Equals("jumpserver", StringComparison.OrdinalIgnoreCase));
}
