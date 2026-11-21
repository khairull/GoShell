using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Susun argumen OpenSSH bawaan Windows dari data host.
/// - Data host divalidasi di core (validate_host) dan tujuan ditaruh setelah "--" (cegah argument injection).
/// - Host baru dikonfirmasi pengguna (StrictHostKeyChecking=ask): di terminal lewat prompt OpenSSH,
///   atau lewat dialog fingerprint bila askpass aktif.
/// - Password / passphrase dikirim lewat helper askpass (GoShell.exe sendiri), bukan argumen, dan hanya
///   untuk prompt milik host tujuan / key sesi ini (tidak ke jump host).
/// - Parameter proxy lewat environment, bukan di dalam ProxyCommand (cegah injeksi perintah).
/// </summary>
internal sealed class SshCommand
{
    public List<string> Args { get; } = [];
    public Dictionary<string, string> Env { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> TempFiles { get; } = [];

    public static string SshExe
    {
        get
        {
            var p = Path.Combine(Environment.SystemDirectory, "OpenSSH", "ssh.exe");
            return File.Exists(p) ? p : "ssh.exe";
        }
    }

    public static bool SshAvailable => File.Exists(Path.Combine(Environment.SystemDirectory, "OpenSSH", "ssh.exe"));

    /// <param name="noTty">true untuk proses tanpa terminal (port forwarding): semua prompt lewat askpass/dialog.</param>
    public SshCommand(Host host, SshKey? key, Host? jump, IEnumerable<string>? extra = null, bool noTty = false)
    {
        GoshellCoreMethods.ValidateHost(host);
        if (jump != null) GoshellCoreMethods.ValidateHost(jump);
        if (extra != null) Args.AddRange(extra);
        Args.AddRange(["-p", host.Port.ToString(), "-o", "ServerAliveInterval=30",
            // Host baru harus dikonfirmasi pengguna; fingerprint berubah selalu ditolak OpenSSH.
            "-o", "StrictHostKeyChecking=ask"]);
#if DEBUG
        if (Environment.GetEnvironmentVariable("GOSHELL_TEST_KNOWN_HOSTS") is { Length: > 0 } kh) Args.AddRange(["-o", $"UserKnownHostsFile={kh}"]);
#endif
        if (!string.IsNullOrEmpty(host.Username)) Args.AddRange(["-l", host.Username]);
        if (host.AgentForwarding) Args.Add("-A");
        // X11: trusted (-Y) karena OpenSSH Windows tidak punya xauth untuk forwarding untrusted (-X)
        if (host.X11Forwarding) Args.AddRange(["-Y", "-o", "ForwardX11Trusted=yes"]);
        // Jump host: ProxyCommand eksplisit (bukan -J) agar kebijakan host key GoShell juga berlaku untuk
        // jump host, dan jump host bisa memakai key-nya sendiri. Data sudah divalidasi (ValidateHost).
        string? jumpKeyFile = null;
        SshKey? jumpKey = null;
        if (jump != null)
        {
            var jargs = new List<string> { "-o", "StrictHostKeyChecking=ask", "-o", "ServerAliveInterval=30" };
#if DEBUG
            if (Environment.GetEnvironmentVariable("GOSHELL_TEST_KNOWN_HOSTS") is { Length: > 0 } jkh) jargs.AddRange(["-o", $"UserKnownHostsFile={jkh}"]);
#endif
            if (!string.IsNullOrEmpty(jump.Username)) jargs.AddRange(["-l", jump.Username]);
            jargs.AddRange(["-p", jump.Port.ToString()]);
            if (jump.Auth == AuthMethod.Key && App.Model.KeyById(jump.KeyId) is { } jk && WriteKey(jk) is { } jf)
            {
                TempFiles.Add(jf);
                jumpKeyFile = jf;
                jumpKey = jk;
                jargs.AddRange(["-i", jf, "-o", "IdentitiesOnly=yes"]);
            }
            else if (jump.Auth == AuthMethod.Password)
                jargs.AddRange(["-o", "PreferredAuthentications=password,keyboard-interactive,publickey"]);
            jargs.AddRange(["-W", "%h:%p", "--", jump.Hostname.Trim()]);
            Args.AddRange(["-o", "ProxyCommand=" + Quote(SshExe) + " " + string.Join(" ", jargs.Select(Quote))]);
        }
        // Proxy SOCKS5/HTTP: GoShell.exe sendiri jadi ProxyCommand (lihat Program.cs).
        // Semua parameter proxy lewat environment; ProxyCommand hanya berisi path exe + token %h %p.
        var proxyEnv = new Dictionary<string, string>();
        if (jump == null && host.Proxy is { } p && !string.IsNullOrWhiteSpace(p.Host) && Environment.ProcessPath is { } self)
        {
            Args.AddRange(["-o", $"ProxyCommand=\"{self}\" --goshell-proxy %h %p"]);
            proxyEnv["GOSHELL_PROXY_KIND"] = p.Kind == ProxyKind.Http ? "http" : "socks5";
            proxyEnv["GOSHELL_PROXY_HOST"] = p.Host.Trim();
            proxyEnv["GOSHELL_PROXY_PORT"] = p.Port.ToString();
            if (!string.IsNullOrEmpty(p.Username)) proxyEnv["GOSHELL_PROXY_USER"] = p.Username;
            if (!string.IsNullOrEmpty(p.Password)) proxyEnv["GOSHELL_PROXY_PASS"] = p.Password;
        }
        string? keyFile = null;

        string? secret = null;
        switch (host.Auth)
        {
            case AuthMethod.Password:
                secret = host.Password;
                Args.AddRange(["-o", "PreferredAuthentications=password,keyboard-interactive,publickey"]);
                break;
            case AuthMethod.Key:
                if (key != null && WriteKey(key) is { } file)
                {
                    TempFiles.Add(file);
                    keyFile = file;
                    Args.AddRange(["-i", file, "-o", "IdentitiesOnly=yes"]);
                    secret = key.Passphrase;
                }
                break;
        }
        foreach (var e in host.Env.Where(e => !string.IsNullOrEmpty(e.Name)))
            Args.AddRange(["-o", $"SetEnv={e.Name}={e.Value}"]);
        // "--": apa pun isinya, tujuan tidak pernah ditafsirkan sebagai opsi ssh
        Args.Add("--");
        Args.Add(host.Hostname.Trim());

        foreach (DictionaryEntry e in Environment.GetEnvironmentVariables()) Env[(string)e.Key] = (string?)e.Value ?? "";
        Env["TERM"] = "xterm-256color";
        Env["COLORTERM"] = "truecolor";
        Env["LANG"] = host.Charset.Equals("UTF-8", StringComparison.OrdinalIgnoreCase) ? "en_US.UTF-8" : "C";
        foreach (var (k, v) in proxyEnv) Env[k] = v;
        if (host.X11Forwarding) Env["DISPLAY"] = X11.Display;
        // Askpass dipakai bila ada rahasia tersimpan atau tidak ada terminal. Tanpa keduanya, ssh bertanya
        // langsung di tab terminal (termasuk konfirmasi fingerprint host baru).
        // Rahasia jump host (password, atau passphrase key-nya) hanya untuk prompt jump host itu sendiri
        var jumpSecret = jump?.Auth switch { AuthMethod.Password => jump.Password, AuthMethod.Key => jumpKey?.Passphrase, _ => null };
        if ((!string.IsNullOrEmpty(secret) || !string.IsNullOrEmpty(jumpSecret) || noTty) && Environment.ProcessPath is { } exe)
        {
            Env["SSH_ASKPASS"] = exe;
            Env["SSH_ASKPASS_REQUIRE"] = "force";
            // DISPLAY wajib ada agar ssh memakai askpass; jangan timpa DISPLAY X11
            if (!Env.TryGetValue("DISPLAY", out var disp) || string.IsNullOrEmpty(disp)) Env["DISPLAY"] = ":0";
            Env["GOSHELL_ASKPASS"] = "1";
            Env["GOSHELL_TARGET_HOST"] = host.Hostname.Trim();
            if (keyFile != null) Env["GOSHELL_KEYFILE"] = keyFile;
            if (!string.IsNullOrEmpty(secret)) Env["GOSHELL_SECRET"] = secret;
            if (!string.IsNullOrEmpty(jumpSecret))
            {
                Env["GOSHELL_JUMP_HOST"] = jump!.Hostname.Trim();
                Env["GOSHELL_JUMP_SECRET"] = jumpSecret;
                if (jumpKeyFile != null) Env["GOSHELL_JUMP_KEYFILE"] = jumpKeyFile;
            }
        }
    }

    /// <summary>Baris perintah lengkap (dengan kutip ala Windows).</summary>
    public string CommandLine => Quote(SshExe) + " " + string.Join(" ", Args.Select(Quote));

    public void Cleanup()
    {
        foreach (var f in TempFiles) try { File.Delete(f); } catch { }
        TempFiles.Clear();
    }

    /// <summary>Kutip satu argumen sesuai aturan CommandLineToArgvW.</summary>
    public static string Quote(string a)
    {
        if (a.Length > 0 && a.IndexOfAny([' ', '\t', '"']) < 0) return a;
        var sb = new StringBuilder("\"");
        int slashes = 0;
        foreach (var ch in a)
        {
            if (ch == '\\') { slashes++; continue; }
            if (ch == '"') { sb.Append('\\', slashes * 2 + 1); slashes = 0; sb.Append('"'); continue; }
            sb.Append('\\', slashes); slashes = 0; sb.Append(ch);
        }
        sb.Append('\\', slashes * 2).Append('"');
        return sb.ToString();
    }

    /// <summary>Tulis private key ke file sementara yang hanya bisa dibaca user ini (syarat OpenSSH Windows).</summary>
    private static string? WriteKey(SshKey key)
    {
        try
        {
            var dir = Path.Combine(Config.LocalDir, "session-keys");
            Directory.CreateDirectory(dir);
            var path = Path.Combine(dir, Guid.NewGuid().ToString("N"));
            var pem = key.PrivateKey.EndsWith('\n') ? key.PrivateKey : key.PrivateKey + "\n";
            // File dibuat langsung dengan izin khusus user ini (tanpa warisan), syarat OpenSSH Windows
            var sec = new FileSecurity();
            sec.SetAccessRuleProtection(true, false);
            var me = WindowsIdentity.GetCurrent().User!;
            sec.AddAccessRule(new FileSystemAccessRule(me, FileSystemRights.FullControl, AccessControlType.Allow));
            using (var fs = new FileInfo(path).Create(FileMode.CreateNew, FileSystemRights.FullControl, FileShare.None, 4096, FileOptions.None, sec))
            {
                var bytes = new UTF8Encoding(false).GetBytes(pem.Replace("\r\n", "\n"));
                fs.Write(bytes, 0, bytes.Length);
            }
            return path;
        }
        catch { return null; }
    }

    /// <summary>Bersihkan sisa key sementara dari sesi sebelumnya (mis. app ditutup paksa).</summary>
    public static void CleanupStaleKeys()
    {
        try
        {
            var dir = Path.Combine(Config.LocalDir, "session-keys");
            if (!Directory.Exists(dir)) return;
            foreach (var f in Directory.GetFiles(dir)) try { File.Delete(f); } catch { }
        }
        catch { }
    }
}
