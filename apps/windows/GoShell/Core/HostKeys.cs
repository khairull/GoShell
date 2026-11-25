using System;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Verifikasi fingerprint server (docs/RANCANGAN.md §8.1).
/// Dipakai dua jalur: koneksi core (SFTP, tunnel DB, info server) lewat <see cref="Connect{T}"/>,
/// dan prompt konfirmasi OpenSSH yang datang lewat askpass (lihat Program.cs).
/// Memakai MessageBox Win32 agar bisa dipanggil juga dari proses askpass yang tidak punya UI WinUI.
/// </summary>
internal static class HostKeys
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBoxW(IntPtr hWnd, string text, string caption, uint type);

    private const uint MB_YESNO = 0x4, MB_OK = 0x0, MB_ICONWARNING = 0x30, MB_ICONERROR = 0x10,
        MB_DEFBUTTON2 = 0x100, MB_SETFOREGROUND = 0x10000, MB_TOPMOST = 0x40000;
    private const int IDYES = 6;

    private const string Advice =
        "Cocokkan fingerprint ini dengan yang diberikan administrator server, misalnya hasil perintah\n" +
        "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub di server tersebut.\n\n" +
        "Jangan lanjutkan bila fingerprint tidak bisa dipastikan.";

    /// <summary>Tanya pengguna apakah server baru dipercaya. Default tombol = Tidak.</summary>
    public static bool ConfirmNew(string host, ushort port, string algorithm, string fingerprint, string via)
    {
        var text = $"Server {host}:{port} belum dikenal ({via}).\n\nFingerprint {algorithm}:\n{fingerprint}\n\n{Advice}\n\nPercayai server ini dan lanjutkan?";
        return MessageBoxW(IntPtr.Zero, text, "GoShell — Verifikasi server", MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) == IDYES;
    }

    /// <summary>Konfirmasi untuk prompt OpenSSH ("Are you sure you want to continue connecting").</summary>
    public static bool ConfirmOpenSsh(string prompt)
    {
        var text = $"{prompt.Trim()}\n\n{Advice}\n\nPercayai server ini dan lanjutkan?";
        return MessageBoxW(IntPtr.Zero, text, "GoShell — Verifikasi server", MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) == IDYES;
    }

    public static void Alert(string title, string message) =>
        MessageBoxW(IntPtr.Zero, message, title, MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);

    public static void ShowChanged(string message) =>
        MessageBoxW(IntPtr.Zero, message, "GoShell — Kunci server berubah!", MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);

    /// <summary>
    /// Jalankan koneksi core; bila server belum dikenal, tampilkan fingerprint, simpan ke known_hosts
    /// bila disetujui, lalu ulangi sekali. Kunci yang berubah tidak pernah bisa diterima dari sini.
    /// </summary>
    public static async Task<T> Connect<T>(string via, Func<Task<T>> connect)
    {
        // Lewat jump host, jump host dan tujuan bisa sama-sama belum dikenal: verifikasi satu per satu
        for (var attempt = 0; ; attempt++)
        {
            try
            {
                return await connect();
            }
            catch (CoreException.UnknownHostKey u) when (attempt < 3)
            {
                if (!ConfirmNew(u.host, u.port, u.algorithm, u.fingerprint, via)) throw;
                GoshellCoreMethods.KnownHostsTrust(u.host, u.port, u.pubkey);
            }
            catch (CoreException.InteractiveAuth ia) when (attempt < 3)
            {
                var otp = await AskpassBroker.PromptOtpOnUiAsync(via, ia.prompt);
                if (string.IsNullOrWhiteSpace(otp)) throw;
                GoshellCoreMethods.SupplyNextOtp(otp);
            }
            catch (CoreException.HostKeyChanged c)
            {
                ShowChanged(Errors.Text(c));
                throw;
            }
        }
    }
}
