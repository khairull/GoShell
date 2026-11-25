using System;
using System.Collections.Concurrent;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace GoShell;

/// <summary>
/// Rahasia untuk ssh.exe (password host/jump, passphrase file key sesi, password proxy) TIDAK lagi ditaruh di
/// environment proses ssh. Rahasia tetap di proses GoShell utama; ssh.exe memanggil GoShell.exe sebagai askpass,
/// dan askpass itu bertanya lewat named pipe (hanya user ini, <see cref="PipeOptions.CurrentUserOnly"/>) dengan
/// token acak per sesi. Environment ssh hanya berisi nama pipe + token, yang dicabut saat sesi selesai.
/// Keputusan "prompt mana mendapat rahasia apa" dibuat di sini, bukan di proses askpass.
/// </summary>
internal static class AskpassBroker
{
    /// <summary>Rahasia satu sesi ssh beserta pemiliknya.</summary>
    public sealed class Grant
    {
        public string? TargetHost, Password, KeyFile, KeyPass;
        public string? JumpHost, JumpPassword, JumpKeyFile, JumpKeyPass;
        public string? ProxyPassword;

        public bool Empty =>
            string.IsNullOrEmpty(Password) && string.IsNullOrEmpty(KeyPass) && string.IsNullOrEmpty(JumpPassword) &&
            string.IsNullOrEmpty(JumpKeyPass) && string.IsNullOrEmpty(ProxyPassword);
    }

    public const string PipeEnv = "GOSHELL_ASKPASS_PIPE";
    public const string TokenEnv = "GOSHELL_ASKPASS_TOKEN";

    private static readonly ConcurrentDictionary<string, Grant> Grants = new();
    private static readonly string Pipe = $"goshell-askpass-{Environment.ProcessId}-{Convert.ToHexString(RandomNumberGenerator.GetBytes(8)).ToLowerInvariant()}";
    private static readonly object Gate = new();
    private static bool _started;

    public static string PipeName => Pipe;

    /// <summary>Daftarkan rahasia sesi; mengembalikan token untuk environment ssh.</summary>
    public static string Register(Grant g)
    {
        EnsureServer();
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(32)).ToLowerInvariant();
        Grants[token] = g;
        return token;
    }

    public static void Revoke(string? token)
    {
        if (!string.IsNullOrEmpty(token)) Grants.TryRemove(token, out _);
    }

    private static void EnsureServer()
    {
        lock (Gate)
        {
            if (_started) return;
            _started = true;
            // Beberapa instance listener agar beberapa askpass (mis. ssh + ProxyCommand) bisa dilayani bersamaan
            for (var i = 0; i < 4; i++) _ = Task.Run(Listen);
        }
    }

    private static async Task Listen()
    {
        while (true)
        {
            try
            {
                using var server = new NamedPipeServerStream(Pipe, PipeDirection.InOut, NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                await server.WaitForConnectionAsync();
                await Serve(server);
            }
            catch { await Task.Delay(200); }
        }
    }

    private static async Task Serve(NamedPipeServerStream s)
    {
        using var reader = new StreamReader(s, new UTF8Encoding(false), false, 4096, leaveOpen: true);
        var line = await reader.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(10));
        string? answer = null;
        if (line != null && line.Length < 8192)
        {
            using var doc = JsonDocument.Parse(line);
            var r = doc.RootElement;
            var token = r.GetProperty("t").GetString() ?? "";
            if (Grants.TryGetValue(token, out var g))
            {
                var kind = r.GetProperty("k").GetString();
                if (kind == "proxy") answer = g.ProxyPassword;
                else if (kind == "prompt")
                {
                    var promptText = r.GetProperty("p").GetString() ?? "";
                    answer = Answer(promptText, g);
                    // Jika server / gateway Koko JumpServer meminta kode MFA / OTP / Authenticator, tampilkan popup UI interaktif!
                    if (answer == null && IsOtpPrompt(promptText))
                        answer = await PromptOtpOnUiAsync(g.TargetHost ?? g.JumpHost ?? "Server SSH", promptText);
                }
            }
        }
        var reply = JsonSerializer.Serialize(new { ok = answer != null, a = answer ?? "" }) + "\n";
        var bytes = Encoding.UTF8.GetBytes(reply);
        await s.WriteAsync(bytes);
        await s.FlushAsync();
        try { s.WaitForPipeDrain(); } catch { }
    }

    /// <summary>
    /// Rahasia hanya untuk prompt yang jelas milik pemiliknya: password host tujuan → host tujuan, password jump →
    /// jump host, passphrase file key sesi → file itu. Prompt lain (OTP, pertanyaan) ditolak.
    /// </summary>
    internal static string? Answer(string prompt, Grant g)
    {
        var p = prompt.Trim();
        if (p.Contains('\n') || p.Contains('\r')) return null;
        if (IsOtpPrompt(p)) return null;

        var forKey = !string.IsNullOrEmpty(g.KeyPass) && IsPassphrasePrompt(p, g.KeyFile);
        var forJumpKey = !string.IsNullOrEmpty(g.JumpKeyPass) && IsPassphrasePrompt(p, g.JumpKeyFile);
        // Path panjang dipotong OpenSSH sehingga dua file bisa tampak sama: jawab hanya bila tidak ambigu
        if (forKey && forJumpKey) return g.KeyPass == g.JumpKeyPass ? g.KeyPass : null;
        if (forKey) return g.KeyPass;
        if (forJumpKey) return g.JumpKeyPass;

        var toTarget = !string.IsNullOrEmpty(g.Password) && IsPasswordPromptFor(p, g.TargetHost);
        var toJump = !string.IsNullOrEmpty(g.JumpPassword) && IsPasswordPromptFor(p, g.JumpHost);
        // Nama host sama persis (prompt OpenSSH tidak memuat port): hanya jawab bila password-nya identik
        if (toTarget && toJump) return g.Password == g.JumpPassword ? g.Password : null;
        if (toTarget) return g.Password;
        if (toJump) return g.JumpPassword;
        return null;
    }

    /// <summary>
    /// Prompt passphrase lokal OpenSSH untuk <paramref name="keyFile"/>: <c>Enter passphrase for key '&lt;file&gt;':</c>.
    /// OpenSSH memotong nama file di prompt menjadi 100 karakter (<c>%.100s</c>), jadi yang dibandingkan adalah
    /// 100 karakter pertama path.
    /// </summary>
    internal static bool IsPassphrasePrompt(string prompt, string? keyFile)
    {
        if (string.IsNullOrEmpty(keyFile)) return false;
        var shown = keyFile.Length > 100 ? keyFile[..100] : keyFile;
        return Regex.IsMatch(prompt, @"^Enter passphrase for key '" + Regex.Escape(shown) + @"':$", RegexOptions.IgnoreCase);
    }

    /// <summary>
    /// Prompt password OpenSSH milik <paramref name="host"/>, dicocokkan utuh:
    /// - auth password: <c>user@host's password:</c> (dibuat oleh ssh.exe sendiri);
    /// - keyboard-interactive: <c>(user@host) Password:</c> — awalan "(user@host) " dari ssh.exe, sisanya dari
    ///   server dan hanya boleh berupa label password biasa tanpa '@', '(' atau ')'.
    /// </summary>
    internal static bool IsOtpPrompt(string prompt) =>
        Regex.IsMatch(prompt, @"(\b(otp|token|code|kode|verification|one-time|mfa|authenticator|2fa|fortitoken)\b|\[mfa)", RegexOptions.IgnoreCase);

    internal static bool IsPasswordPromptFor(string prompt, string? host)
    {
        if (string.IsNullOrEmpty(host)) return false;
        var h = Regex.Escape(host);
        // Izinkan `@` dan `#` di dalam username agar format JumpServer Koko (`yayan#root@10.10.1.25@jms...`) tetap cocok
        const string user = @"[^\s()']{0,160}";
        if (Regex.IsMatch(prompt, $@"^{user}@{h}'s password:$", RegexOptions.IgnoreCase)) return true;
        return Regex.IsMatch(prompt, $@"^\({user}@{h}\) (password|kata ?sandi)[^@()\n]{{0,40}}:$", RegexOptions.IgnoreCase);
    }

    /// <summary>Tampilkan dialog input kode MFA / OTP 6 digit di jendela utama GoShell.</summary>
    public static Task<string?> PromptOtpOnUiAsync(string targetLabel, string serverPrompt)
    {
        var dq = App.Window?.DispatcherQueue;
        if (dq == null) return Task.FromResult<string?>(null);
        var tcs = new TaskCompletionSource<string?>();
        dq.TryEnqueue(async () =>
        {
            try
            {
                App.Window?.BringToFront();
                var box = Ui.Field("Masukkan kode OTP / MFA (mis. 6 digit)", mono: true);
                var col = Ui.Col(8,
                    Ui.Secondary($"Server ({targetLabel}) meminta verifikasi tambahan:", 12.5, true),
                    Ui.Text(string.IsNullOrWhiteSpace(serverPrompt) ? "[MFA / OTP]:" : serverPrompt.Trim(), 12.5, Microsoft.UI.Text.FontWeights.SemiBold, mono: true),
                    box);
                col.Width = 400;
                var dlg = Ui.Dialog("Verifikasi MFA / OTP", col, "Kirim");
                box.Loaded += (_, _) => box.Focus(Microsoft.UI.Xaml.FocusState.Programmatic);
                box.KeyDown += (_, e) =>
                {
                    if (e.Key == Windows.System.VirtualKey.Enter && !string.IsNullOrWhiteSpace(box.Text))
                    {
                        e.Handled = true;
                        tcs.TrySetResult(box.Text.Trim());
                        dlg.Hide();
                    }
                };
                var res = await dlg.ShowAsync();
                if (res == Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary && !string.IsNullOrWhiteSpace(box.Text))
                    tcs.TrySetResult(box.Text.Trim());
                else
                    tcs.TrySetResult(null);
            }
            catch { tcs.TrySetResult(null); }
        });
        return tcs.Task;
    }

    // ---- Sisi proses askpass / ProxyCommand ----

    /// <summary>Tanya proses GoShell utama. <paramref name="kind"/>: "prompt" atau "proxy".</summary>
    public static string? Ask(string kind, string prompt = "")
    {
        var pipe = Environment.GetEnvironmentVariable(PipeEnv);
        var token = Environment.GetEnvironmentVariable(TokenEnv);
        if (string.IsNullOrEmpty(pipe) || string.IsNullOrEmpty(token) || !pipe.StartsWith("goshell-askpass-")) return null;
        try
        {
            using var c = new NamedPipeClientStream(".", pipe, PipeDirection.InOut, PipeOptions.CurrentUserOnly);
            c.Connect(5000);
            var req = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(new { t = token, k = kind, p = prompt }) + "\n");
            c.Write(req);
            c.Flush();
            using var reader = new StreamReader(c, new UTF8Encoding(false));
            var line = reader.ReadLine();
            if (line == null) return null;
            using var doc = JsonDocument.Parse(line);
            return doc.RootElement.GetProperty("ok").GetBoolean() ? doc.RootElement.GetProperty("a").GetString() : null;
        }
        catch { return null; }
    }
}

