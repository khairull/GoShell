using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using uniffi.goshell_core;

namespace GoShell;

public static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        // 1. Mode ProxyCommand: ssh.exe -o ProxyCommand="GoShell.exe --goshell-proxy %h %p".
        //    Parameter proxy dari environment GOSHELL_PROXY_* (bukan argumen, cegah injeksi perintah).
        //    Salurkan stdin/stdout ke server lewat proxy, tanpa UI. Dicek sebelum askpass karena
        //    environment askpass (GOSHELL_ASKPASS) dari ssh.exe ikut terwarisi ke proses ini.
        if (args.Length >= 3 && args[0] == "--goshell-proxy")
        {
            string Env(string n) => Environment.GetEnvironmentVariable(n) ?? "";
            var proxy = new HostProxy(Env("GOSHELL_PROXY_KIND") == "http" ? ProxyKind.Http : ProxyKind.Socks5, Env("GOSHELL_PROXY_HOST"),
                ushort.TryParse(Env("GOSHELL_PROXY_PORT"), out var pp) ? pp : (ushort)1080,
                Environment.GetEnvironmentVariable("GOSHELL_PROXY_USER"), Environment.GetEnvironmentVariable("GOSHELL_PROXY_PASS"));
            try
            {
                GoshellCoreMethods.ProxyStdio(proxy, args[1], ushort.TryParse(args[2], out var tp) ? tp : (ushort)22);
                return 0;
            }
            catch (Exception e)
            {
                using var err = Console.OpenStandardError();
                var b = Encoding.UTF8.GetBytes("GoShell: " + Errors.Text(e) + "\n");
                err.Write(b, 0, b.Length);
                return 1;
            }
        }

        // 2. Mode askpass: ssh.exe memanggil GoShell.exe untuk konfirmasi host baru atau password/passphrase.
        if (Environment.GetEnvironmentVariable("GOSHELL_ASKPASS") == "1")
        {
            var answer = Askpass.Answer(string.Join(" ", args));
            if (answer == null) return 1;
            using var o = Console.OpenStandardOutput();
            var b = Encoding.UTF8.GetBytes(answer + "\n");
            o.Write(b, 0, b.Length);
            return 0;
        }

        // 3. Redirect login Google dari browser: teruskan ke instance yang sedang jalan.
        if (args.FirstOrDefault(a => a.StartsWith(GoogleAuth.Scheme + ":", StringComparison.OrdinalIgnoreCase)) is { } url)
        {
            GoogleAuth.ForwardToRunningInstance(url);
            return 0;
        }

        // Data WebView2 di %LOCALAPPDATA% (folder app bisa saja read-only)
        Environment.SetEnvironmentVariable("WEBVIEW2_USER_DATA_FOLDER", Path.Combine(Config.LocalDir, "WebView2"));
        SshCommand.CleanupStaleKeys();

        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(p =>
        {
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread()));
            _ = new App();
        });
        return 0;
    }
}

/// <summary>
/// Jawaban askpass untuk ssh.exe. Rahasia hanya diberikan ke prompt yang jelas milik pemiliknya:
/// password host tujuan → host tujuan, password jump host → jump host, passphrase → key sesi ini.
/// Prompt lain (OTP, pertanyaan) ditolak.
/// </summary>
internal static class Askpass
{
    public static string? Answer(string prompt)
    {
        // Konfirmasi host baru dari OpenSSH: "Are you sure you want to continue connecting (yes/no/[fingerprint])?"
        if (prompt.Contains("continue connecting", StringComparison.OrdinalIgnoreCase))
        {
            var trusted = HostKeys.ConfirmOpenSsh(prompt);
            PendingAudit.HostKeyDecision(prompt, trusted);
            return trusted ? "yes" : "no";
        }

        var secret = Environment.GetEnvironmentVariable("GOSHELL_SECRET");
        var jumpSecret = Environment.GetEnvironmentVariable("GOSHELL_JUMP_SECRET");
        if (string.IsNullOrEmpty(secret) && string.IsNullOrEmpty(jumpSecret)) return null;
        var p = prompt.Trim();
        if (p.Contains('\n') || p.Contains('\r')) return null;
        if (Regex.IsMatch(p, @"\b(otp|token|code|kode|verification|one-time)\b", RegexOptions.IgnoreCase)) return null;

        // Passphrase key sementara: prompt lokal OpenSSH persis "Enter passphrase for key '<file>':"
        if (!string.IsNullOrEmpty(secret) && IsPassphrasePrompt(p, Environment.GetEnvironmentVariable("GOSHELL_KEYFILE"))) return secret;
        if (!string.IsNullOrEmpty(jumpSecret) && IsPassphrasePrompt(p, Environment.GetEnvironmentVariable("GOSHELL_JUMP_KEYFILE"))) return jumpSecret;

        // Password: dicocokkan utuh dari awal sampai akhir baris, bukan "mengandung". Teks prompt
        // keyboard-interactive berasal dari server, jadi server (mis. jump host jahat) tidak boleh bisa
        // menyisipkan "@host-tujuan's password" untuk memancing password host lain.
        var toTarget = !string.IsNullOrEmpty(secret) && IsPasswordPromptFor(p, Environment.GetEnvironmentVariable("GOSHELL_TARGET_HOST"));
        var toJump = !string.IsNullOrEmpty(jumpSecret) && IsPasswordPromptFor(p, Environment.GetEnvironmentVariable("GOSHELL_JUMP_HOST"));
        // Nama host sama persis (prompt OpenSSH tidak memuat port): hanya jawab bila password-nya identik
        if (toTarget && toJump) return secret == jumpSecret ? secret : null;
        if (toTarget) return secret;
        if (toJump) return jumpSecret;
        return null;
    }

    internal static bool IsPassphrasePrompt(string prompt, string? keyFile) =>
        !string.IsNullOrEmpty(keyFile) &&
        Regex.IsMatch(prompt, @"^Enter passphrase for key '" + Regex.Escape(keyFile) + @"':$", RegexOptions.IgnoreCase);

    /// <summary>
    /// Prompt password OpenSSH milik <paramref name="host"/>:
    /// - auth password: <c>user@host's password:</c> (dibuat oleh ssh.exe sendiri);
    /// - keyboard-interactive: <c>(user@host) Password:</c> — awalan "(user@host) " dari ssh.exe, sisanya dari
    ///   server dan hanya boleh berupa label password biasa tanpa '@', '(' atau ')'.
    /// </summary>
    internal static bool IsPasswordPromptFor(string prompt, string? host)
    {
        if (string.IsNullOrEmpty(host)) return false;
        var h = Regex.Escape(host);
        const string user = @"[^\s@()']{0,64}";
        if (Regex.IsMatch(prompt, $@"^{user}@{h}'s password:$", RegexOptions.IgnoreCase)) return true;
        return Regex.IsMatch(prompt, $@"^\({user}@{h}\) (password|kata ?sandi)[^@()\n]{{0,40}}:$", RegexOptions.IgnoreCase);
    }
}
