using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace GoShell;

internal sealed class AuthCancelledException() : Exception("Login dibatalkan");
internal sealed class NotSignedInException() : Exception("Sesi sync berakhir. Masuk lagi untuk melanjutkan sync.");

/// <summary>
/// Login Google (OAuth 2.0 + PKCE). Memakai client ID yang sama dengan versi macOS;
/// redirect lewat skema URL kustom yang didaftarkan ke GoShell, lalu diteruskan ke instance yang sedang jalan.
/// </summary>
internal static class GoogleAuth
{
    public sealed record Result(string Email, string? Name, string? Picture);

    public static string Scheme => string.Join(".", Enumerable.Reverse(Config.GoogleClientID.Split('.')));
    private static string Redirect => Scheme + ":/oauth2redirect";
    private static string PipeName => "goshell-oauth-" + Environment.UserName;
    private static CancellationTokenSource? _pending;

    public static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(60) };

    /// <summary>Dipanggil saat Windows membuka GoShell.exe dengan URL redirect: kirim ke instance utama.</summary>
    public static void ForwardToRunningInstance(string url)
    {
        try
        {
            using var c = new NamedPipeClientStream(".", PipeName, PipeDirection.Out);
            c.Connect(3000);
            var b = Encoding.UTF8.GetBytes(url);
            c.Write(b, 0, b.Length);
        }
        catch { }
    }

    /// <summary>Daftarkan skema URL di HKCU (tanpa admin) agar browser bisa kembali ke app.</summary>
    private static void RegisterScheme()
    {
        var exe = Environment.ProcessPath ?? "";
        using var k = Registry.CurrentUser.CreateSubKey($@"Software\Classes\{Scheme}");
        k.SetValue("", "URL:GoShell");
        k.SetValue("URL Protocol", "");
        using var cmd = k.CreateSubKey(@"shell\open\command");
        cmd.SetValue("", $"\"{exe}\" \"%1\"");
    }

    public static void Cancel() => _pending?.Cancel();

    public static async Task<Result> SignIn()
    {
        if (!Config.GoogleConfigured) throw new Exception("Sync Google Drive belum dikonfigurasi: isi Config.GoogleClientID dengan OAuth Client ID milik GoShell");
        RegisterScheme();
        _pending?.Cancel();
        var cts = new CancellationTokenSource(TimeSpan.FromMinutes(5));
        _pending = cts;

        var verifier = B64Url(RandomNumberGenerator.GetBytes(32));
        var challenge = B64Url(SHA256.HashData(Encoding.ASCII.GetBytes(verifier)));
        var state = B64Url(RandomNumberGenerator.GetBytes(16));
        var q = new Dictionary<string, string>
        {
            ["client_id"] = Config.GoogleClientID, ["redirect_uri"] = Redirect, ["response_type"] = "code",
            ["scope"] = "openid email profile https://www.googleapis.com/auth/drive.appdata",
            ["code_challenge"] = challenge, ["code_challenge_method"] = "S256",
            ["access_type"] = "offline", ["prompt"] = "consent", ["state"] = state,
        };
        var url = "https://accounts.google.com/o/oauth2/v2/auth?" + string.Join("&", q.Select(kv => $"{kv.Key}={Uri.EscapeDataString(kv.Value)}"));

        // Tunggu redirect lewat named pipe
        var wait = Task.Run(async () =>
        {
            using var server = new NamedPipeServerStream(PipeName, PipeDirection.In, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
            await server.WaitForConnectionAsync(cts.Token);
            using var r = new StreamReader(server, Encoding.UTF8);
            return await r.ReadToEndAsync(cts.Token);
        }, cts.Token);
        Ui.Open(url);

        string callback;
        try { callback = await wait; }
        catch (OperationCanceledException) { throw new AuthCancelledException(); }
        finally { if (_pending == cts) _pending = null; }

        var query = ParseQuery(callback);
        if (query.GetValueOrDefault("state") != state) throw new Exception("Respons login tidak cocok, coba lagi");
        if (query.TryGetValue("error", out var err)) throw err == "access_denied" ? new AuthCancelledException() : new Exception("Login gagal: " + err);
        if (!query.TryGetValue("code", out var code)) throw new Exception("Kode otorisasi tidak diterima");

        var form = new FormUrlEncodedContent(new Dictionary<string, string>
        {
            ["code"] = code, ["client_id"] = Config.GoogleClientID, ["redirect_uri"] = Redirect,
            ["grant_type"] = "authorization_code", ["code_verifier"] = verifier,
        });
        var resp = await Http.PostAsync("https://oauth2.googleapis.com/token", form);
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
        var root = doc.RootElement;
        var idToken = root.TryGetProperty("id_token", out var it) ? it.GetString() : null;
        var claims = idToken == null ? null : Claims(idToken);
        if (claims == null || !claims.RootElement.TryGetProperty("email", out var email))
            throw new Exception("Tidak bisa membaca email akun Google");
        GoogleTokens.Store(
            root.TryGetProperty("refresh_token", out var rt) ? rt.GetString() : null,
            root.TryGetProperty("access_token", out var at) ? at.GetString() : null,
            root.TryGetProperty("expires_in", out var ex) ? ex.GetDouble() : 3600);
        App.Window?.BringToFront();
        return new Result(email.GetString()!,
            claims.RootElement.TryGetProperty("name", out var n) ? n.GetString() : null,
            claims.RootElement.TryGetProperty("picture", out var p) ? p.GetString() : null);
    }

    private static Dictionary<string, string> ParseQuery(string url)
    {
        var d = new Dictionary<string, string>();
        var i = url.IndexOf('?');
        if (i < 0) return d;
        foreach (var part in url[(i + 1)..].Trim().Split('&', StringSplitOptions.RemoveEmptyEntries))
        {
            var kv = part.Split('=', 2);
            d[Uri.UnescapeDataString(kv[0])] = kv.Length > 1 ? Uri.UnescapeDataString(kv[1].Replace('+', ' ')) : "";
        }
        return d;
    }

    private static JsonDocument? Claims(string jwt)
    {
        var parts = jwt.Split('.');
        if (parts.Length < 2) return null;
        var b64 = parts[1].Replace('-', '+').Replace('_', '/');
        while (b64.Length % 4 != 0) b64 += "=";
        try { return JsonDocument.Parse(Convert.FromBase64String(b64)); } catch { return null; }
    }

    private static string B64Url(byte[] b) => Convert.ToBase64String(b).Replace('+', '-').Replace('/', '_').TrimEnd('=');
}

/// <summary>Refresh token Google di Windows Credential Manager; access token hanya di memori.</summary>
internal static class GoogleTokens
{
    private const string Target = "GoShell/google-refresh-token";
    private static string? _access;
    private static DateTime _expiry = DateTime.MinValue;

    public static bool HasRefreshToken => CredentialStore.Read(Target) != null;

    public static void Store(string? refresh, string? access, double expiresIn)
    {
        if (refresh != null) CredentialStore.Save(Target, Encoding.UTF8.GetBytes(refresh));
        if (access != null) { _access = access; _expiry = DateTime.UtcNow.AddSeconds(expiresIn - 60); }
    }

    public static void Forget()
    {
        _access = null;
        _expiry = DateTime.MinValue;
        CredentialStore.Delete(Target);
    }

    public static async Task<string> ValidAccessToken()
    {
        if (_access != null && DateTime.UtcNow < _expiry) return _access;
        var raw = CredentialStore.Read(Target) ?? throw new NotSignedInException();
        var form = new FormUrlEncodedContent(new Dictionary<string, string>
        {
            ["client_id"] = Config.GoogleClientID, ["grant_type"] = "refresh_token", ["refresh_token"] = Encoding.UTF8.GetString(raw),
        });
        var resp = await GoogleAuth.Http.PostAsync("https://oauth2.googleapis.com/token", form);
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
        if (!doc.RootElement.TryGetProperty("access_token", out var at))
        {
            if ((int)resp.StatusCode == 400) Forget();
            throw new NotSignedInException();
        }
        Store(null, at.GetString(), doc.RootElement.TryGetProperty("expires_in", out var e) ? e.GetDouble() : 3600);
        return _access!;
    }
}

/// <summary>Akses vault.goshell di appDataFolder Google Drive (folder tersembunyi khusus app).</summary>
internal static class DriveClient
{
    public const string FileName = "vault.goshell";
    public sealed record RemoteFile(string Id);

    public static async Task<RemoteFile?> Find()
    {
        var q = Uri.EscapeDataString($"name = '{FileName}' and trashed = false");
        var url = $"https://www.googleapis.com/drive/v3/files?spaces=appDataFolder&q={q}&fields=files(id,modifiedTime)&orderBy=modifiedTime%20desc";
        var data = await Send(new HttpRequestMessage(HttpMethod.Get, url));
        using var doc = JsonDocument.Parse(data);
        var files = doc.RootElement.GetProperty("files");
        return files.GetArrayLength() == 0 ? null : new RemoteFile(files[0].GetProperty("id").GetString()!);
    }

    public static Task<byte[]> Download(RemoteFile f) =>
        Send(new HttpRequestMessage(HttpMethod.Get, $"https://www.googleapis.com/drive/v3/files/{f.Id}?alt=media"));

    public static async Task Upload(byte[] blob, RemoteFile? replacing)
    {
        if (replacing != null)
        {
            var req = new HttpRequestMessage(HttpMethod.Patch, $"https://www.googleapis.com/upload/drive/v3/files/{replacing.Id}?uploadType=media")
            { Content = new ByteArrayContent(blob) };
            req.Content.Headers.ContentType = new MediaTypeHeaderValue("application/octet-stream");
            await Send(req);
            return;
        }
        var multi = new MultipartContent("related", "goshell-" + Guid.NewGuid().ToString("N"));
        var meta = new StringContent($"{{\"name\":\"{FileName}\",\"parents\":[\"appDataFolder\"]}}", Encoding.UTF8, "application/json");
        var body = new ByteArrayContent(blob);
        body.Headers.ContentType = new MediaTypeHeaderValue("application/octet-stream");
        multi.Add(meta); multi.Add(body);
        await Send(new HttpRequestMessage(HttpMethod.Post, "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart") { Content = multi });
    }

    private static async Task<byte[]> Send(HttpRequestMessage req)
    {
        req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", await GoogleTokens.ValidAccessToken());
        var resp = await GoogleAuth.Http.SendAsync(req);
        var data = await resp.Content.ReadAsByteArrayAsync();
        if (!resp.IsSuccessStatusCode)
        {
            if ((int)resp.StatusCode == 401) { GoogleTokens.Forget(); throw new NotSignedInException(); }
            var msg = Encoding.UTF8.GetString(data);
            throw new Exception($"Google Drive error {(int)resp.StatusCode}: {msg[..Math.Min(200, msg.Length)]}");
        }
        return data;
    }
}

/// <summary>
/// Buka vault dengan Windows Hello. Kunci vault TIDAK disimpan mentah: ia dibungkus (AES-256-GCM) dengan kunci
/// yang diturunkan dari tanda tangan kunci Windows Hello (KeyCredential, kunci privat RSA di TPM / Passport KSP).
/// Tanda tangan hanya bisa dibuat setelah pengguna lolos verifikasi Hello (PIN/wajah/sidik jari), sehingga
/// program lain yang membaca Credential Manager hanya mendapat blob terenkripsi.
///
/// Format blob di Credential Manager <c>GoShell/vault-key</c>:
/// <c>"GSH2" | challenge:32 | nonce:12 | ciphertext:32 | tag:16</c>.
/// Kunci bungkus = SHA-256("GoShell Hello wrap v1" | tanda tangan RSA PKCS#1 v1.5 atas challenge) — tanda tangan
/// ini deterministik untuk kunci & challenge yang sama.
/// </summary>
internal static class HelloUnlock
{
    private const string Target = "GoShell/vault-key";
    private const string KeyName = "GoShell vault";
    private static readonly byte[] Magic = "GSH2"u8.ToArray();
    private static readonly byte[] WrapLabel = "GoShell Hello wrap v1"u8.ToArray();
    private const int BlobLen = 4 + 32 + 12 + 32 + 16;

    /// <summary>Blob terbungkus yang valid. Format lama (kunci mentah) langsung dihapus.</summary>
    private static byte[]? Stored()
    {
        var b = CredentialStore.Read(Target);
        if (b == null) return null;
        if (b.Length == BlobLen && b.AsSpan(0, 4).SequenceEqual(Magic)) return b;
        CredentialStore.Delete(Target); // versi lama menyimpan kunci vault mentah: buang
        return null;
    }

    public static bool HasStoredKey => Stored() != null;

    public static async Task<bool> IsAvailable()
    {
        try { return await Windows.Security.Credentials.KeyCredentialManager.IsSupportedAsync(); }
        catch { return false; }
    }

    /// <summary>Bungkus & simpan kunci vault. Memunculkan verifikasi Windows Hello.</summary>
    public static async Task Store(byte[] vaultKey)
    {
        if (vaultKey.Length != 32) throw new ArgumentException("Panjang kunci vault tidak valid");
        var cred = await OpenOrCreate();
        var challenge = RandomNumberGenerator.GetBytes(32);
        var wrap = await WrapKey(cred, challenge);
        try
        {
            var nonce = RandomNumberGenerator.GetBytes(12);
            var ct = new byte[32];
            var tag = new byte[16];
            using (var gcm = new AesGcm(wrap, 16)) gcm.Encrypt(nonce, vaultKey, ct, tag, Magic);
            CredentialStore.Save(Target, [.. Magic, .. challenge, .. nonce, .. ct, .. tag]);
        }
        finally { CryptographicOperations.ZeroMemory(wrap); }
    }

    public static void Forget()
    {
        CredentialStore.Delete(Target);
        try { _ = Windows.Security.Credentials.KeyCredentialManager.DeleteAsync(KeyName); } catch { }
    }

    /// <summary>Verifikasi Windows Hello lalu buka bungkus kunci vault.</summary>
    public static async Task<byte[]> Retrieve()
    {
        var b = Stored() ?? throw new Exception("Kunci Windows Hello tidak ditemukan — buka dengan master password");
        var open = await Windows.Security.Credentials.KeyCredentialManager.OpenAsync(KeyName);
        if (open.Status != Windows.Security.Credentials.KeyCredentialStatus.Success)
            throw new Exception("Kunci Windows Hello GoShell tidak tersedia — buka dengan master password lalu aktifkan ulang Hello");
        var wrap = await WrapKey(open.Credential, b.AsSpan(4, 32).ToArray());
        try
        {
            var key = new byte[32];
            using var gcm = new AesGcm(wrap, 16);
            try { gcm.Decrypt(b.AsSpan(36, 12), b.AsSpan(48, 32), b.AsSpan(80, 16), key, Magic); }
            catch (AuthenticationTagMismatchException) { throw new Exception("Kunci Windows Hello tidak cocok — buka dengan master password lalu aktifkan ulang Hello"); }
            return key;
        }
        finally { CryptographicOperations.ZeroMemory(wrap); }
    }

    // App desktop (bukan MSIX) tidak bisa menautkan dialog Hello ke jendelanya: dialog muncul di belakang tanpa
    // fokus. Cari jendela dialog kredensial Windows lalu bawa ke depan selama operasi Hello berjalan.
    [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern IntPtr FindWindow(string? cls, string? title);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr h);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern bool BringWindowToTop(IntPtr h);

    private static async Task<T> WithPromptInFront<T>(Windows.Foundation.IAsyncOperation<T> op)
    {
        var task = op.AsTask();
        _ = Task.Run(async () =>
        {
            for (var i = 0; i < 40 && !task.IsCompleted; i++)
            {
                var h = FindWindow("Credential Dialog Xaml Host", null);
                if (h != IntPtr.Zero) { BringWindowToTop(h); SetForegroundWindow(h); return; }
                await Task.Delay(100);
            }
        });
        return await task;
    }

    private static async Task<Windows.Security.Credentials.KeyCredential> OpenOrCreate()
    {
        var open = await Windows.Security.Credentials.KeyCredentialManager.OpenAsync(KeyName);
        if (open.Status == Windows.Security.Credentials.KeyCredentialStatus.Success) return open.Credential;
        var created = await WithPromptInFront(Windows.Security.Credentials.KeyCredentialManager.RequestCreateAsync(KeyName,
            Windows.Security.Credentials.KeyCredentialCreationOption.ReplaceExisting));
        return created.Status switch
        {
            Windows.Security.Credentials.KeyCredentialStatus.Success => created.Credential,
            Windows.Security.Credentials.KeyCredentialStatus.UserCanceled => throw new AuthCancelledException(),
            var s => throw new Exception($"Windows Hello gagal membuat kunci ({s})"),
        };
    }

    private static async Task<byte[]> WrapKey(Windows.Security.Credentials.KeyCredential cred, byte[] challenge)
    {
        var r = await WithPromptInFront(cred.RequestSignAsync(Windows.Security.Cryptography.CryptographicBuffer.CreateFromByteArray(challenge)));
        if (r.Status == Windows.Security.Credentials.KeyCredentialStatus.UserCanceled) throw new AuthCancelledException();
        if (r.Status != Windows.Security.Credentials.KeyCredentialStatus.Success) throw new Exception($"Verifikasi Windows Hello gagal ({r.Status})");
        Windows.Security.Cryptography.CryptographicBuffer.CopyToByteArray(r.Result, out var sig);
        try { return SHA256.HashData([.. WrapLabel, .. sig]); }
        finally { CryptographicOperations.ZeroMemory(sig); }
    }
}

/// <param name="Checksums">URL SHA256SUMS.txt di rilis yang sama (wajib untuk download di dalam app).</param>
/// <param name="Signature">URL SHA256SUMS.txt.sig (tanda tangan Ed25519, wajib).</param>
internal sealed record AvailableUpdate(string Version, string Notes, string Page, string? Download, string? Checksums = null, string? Signature = null);

internal static class UpdateChecker
{
    public static bool IsNewer(string remote, string local)
    {
        static int[] Parts(string v) => v.TrimStart('v', 'V').Split('.').Select(p => int.TryParse(new string(p.TakeWhile(char.IsDigit).ToArray()), out var n) ? n : 0).ToArray();
        var a = Parts(remote); var b = Parts(local);
        for (int i = 0; i < Math.Max(a.Length, b.Length); i++)
        {
            var x = i < a.Length ? a[i] : 0; var y = i < b.Length ? b[i] : 0;
            if (x != y) return x > y;
        }
        return false;
    }

    public static async Task<AvailableUpdate?> Check()
    {
        if (!Config.UpdatesConfigured) return null;
        var req = new HttpRequestMessage(HttpMethod.Get, $"https://api.github.com/repos/{Config.UpdateRepo}/releases/latest");
        req.Headers.Accept.ParseAdd("application/vnd.github+json");
        req.Headers.UserAgent.ParseAdd("GoShell-Windows");
        var resp = await GoogleAuth.Http.SendAsync(req);
        if (!resp.IsSuccessStatusCode) return null; // belum ada rilis
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
        var r = doc.RootElement;
        var tag = r.GetProperty("tag_name").GetString() ?? "";
        if (!IsNewer(tag, Config.Version)) return null;
        // Installer sesuai arsitektur proses ini + daftar checksum
        var arch = System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture == System.Runtime.InteropServices.Architecture.Arm64 ? "arm64" : "x64";
        string? dl = null, sums = null, sig = null;
        foreach (var a in r.GetProperty("assets").EnumerateArray())
        {
            var name = a.GetProperty("name").GetString() ?? "";
            var url = a.GetProperty("browser_download_url").GetString();
            if (name.Equals("SHA256SUMS.txt", StringComparison.OrdinalIgnoreCase)) sums = url;
            else if (name.Equals("SHA256SUMS.txt.sig", StringComparison.OrdinalIgnoreCase)) sig = url;
            else if (dl == null && name.EndsWith($"-Windows-{arch}-Setup.exe", StringComparison.OrdinalIgnoreCase)) dl = url;
        }
        // Halaman rilis hanya dibuka bila memang di repo resmi
        var page = r.GetProperty("html_url").GetString() ?? "";
        if (!page.StartsWith($"https://github.com/{Config.UpdateRepo}/", StringComparison.OrdinalIgnoreCase)) page = $"https://github.com/{Config.UpdateRepo}/releases";
        // Unduhan hanya dari github.com (aset rilis), bukan URL lain yang tercantum di respons API
        static string? Gh(string? u) => u != null && u.StartsWith("https://github.com/", StringComparison.OrdinalIgnoreCase) ? u : null;
        return new AvailableUpdate(tag.TrimStart('v', 'V'), r.TryGetProperty("body", out var b) ? b.GetString() ?? "" : "",
            page, Gh(dl), Gh(sums), Gh(sig));
    }

    /// <summary>
    /// Unduh installer ke folder updates di LocalDir. SHA256SUMS.txt hanya dipercaya bila tanda tangan Ed25519-nya
    /// (SHA256SUMS.txt.sig) valid untuk kunci publik yang ditanam di build ini; lalu SHA-256 installer dicocokkan.
    /// File yang tidak cocok dihapus dan dilempar sebagai error.
    /// </summary>
    public static async Task<string> DownloadVerified(AvailableUpdate u)
    {
        if (!Config.UpdatesConfigured) throw new Exception("Updater tidak aktif di build ini");
        if (u.Download == null || u.Checksums == null || u.Signature == null)
            throw new Exception("Rilis ini tidak menyediakan installer + SHA256SUMS.txt + SHA256SUMS.txt.sig");
        var name = Path.GetFileName(new Uri(u.Download).LocalPath);
        var sumsBytes = await GoogleAuth.Http.GetByteArrayAsync(u.Checksums);
        var sigText = await GoogleAuth.Http.GetStringAsync(u.Signature);
        // Melempar CoreException bila tanda tangan tidak cocok
        uniffi.goshell_core.GoshellCoreMethods.VerifyReleaseSignature(Config.UpdatePublicKey, sumsBytes, sigText);
        var sums = Encoding.UTF8.GetString(sumsBytes);
        var expected = sums.Split('\n')
            .Select(l => l.Trim().Split((char[]?)null, 2, StringSplitOptions.RemoveEmptyEntries))
            .Where(p => p.Length == 2 && p[1].TrimStart('*') == name)
            .Select(p => p[0].ToLowerInvariant()).FirstOrDefault()
            ?? throw new Exception($"{name} tidak tercantum di SHA256SUMS.txt");

        var dir = Path.Combine(Config.LocalDir, "updates");
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, name);
        using (var resp = await GoogleAuth.Http.GetAsync(u.Download, HttpCompletionOption.ResponseHeadersRead))
        {
            resp.EnsureSuccessStatusCode();
            await using var fs = File.Create(path);
            await resp.Content.CopyToAsync(fs);
        }
        string actual;
        await using (var fs = File.OpenRead(path)) actual = Convert.ToHexString(await SHA256.HashDataAsync(fs)).ToLowerInvariant();
        if (actual != expected)
        {
            try { File.Delete(path); } catch { }
            throw new Exception($"Checksum installer tidak cocok (diharapkan {expected}, didapat {actual}). Download dibatalkan.");
        }
        return path;
    }
}
