using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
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
/// Login Google (OAuth 2.0 + PKCE + state) dengan OAuth Client ID tipe **Desktop** dan redirect loopback
/// (<c>http://127.0.0.1:&lt;port acak&gt;</c>, cara resmi Google untuk aplikasi desktop). Listener TCP hanya di 127.0.0.1,
/// hanya menerima satu redirect yang <c>state</c>-nya cocok, lalu ditutup. Client secret tipe Desktop menurut Google
/// tidak rahasia (bisa diekstrak dari app); keamanan login dijamin PKCE.
/// </summary>
internal static class GoogleAuth
{
    public sealed record Result(string Email, string? Name, string? Picture);

    private static CancellationTokenSource? _pending;

    public static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(60) };

    public static void Cancel() => _pending?.Cancel();

    /// <summary>
    /// Hapus skema URL redirect OAuth lama (<c>com.googleusercontent.apps.*</c> di HKCU\Software\Classes) yang dulu
    /// didaftarkan GoShell / installer versi sebelum login loopback. Hanya kunci bernilai "URL:GoShell" yang perintahnya
    /// menjalankan GoShell.exe yang dihapus. Best-effort, dipanggil sekali saat start.
    /// </summary>
    public static void RemoveLegacyUrlScheme()
    {
        try
        {
            using var classes = Registry.CurrentUser.OpenSubKey(@"Software\Classes", writable: true);
            if (classes == null) return;
            foreach (var name in classes.GetSubKeyNames())
            {
                if (!name.StartsWith("com.googleusercontent.apps.", StringComparison.OrdinalIgnoreCase)) continue;
                using (var k = classes.OpenSubKey(name))
                using (var cmd = k?.OpenSubKey(@"shell\open\command"))
                {
                    if (k?.GetValue("") as string != "URL:GoShell") continue;
                    if (cmd?.GetValue("") is not string c || !c.Contains("GoShell.exe", StringComparison.OrdinalIgnoreCase)) continue;
                }
                classes.DeleteSubKeyTree(name, throwOnMissingSubKey: false);
            }
        }
        catch { }
    }

    public static async Task<Result> SignIn()
    {
        if (!Config.GoogleConfigured) throw new Exception("Sync Google Drive belum dikonfigurasi di build ini (OAuth Client ID & secret Desktop)");
        _pending?.Cancel();
        var cts = new CancellationTokenSource(TimeSpan.FromMinutes(5));
        _pending = cts;

        var listener = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
        listener.Start();
        var port = ((System.Net.IPEndPoint)listener.LocalEndpoint).Port;
        var redirect = $"http://127.0.0.1:{port}";
        try
        {
            var verifier = B64Url(RandomNumberGenerator.GetBytes(32));
            var challenge = B64Url(SHA256.HashData(Encoding.ASCII.GetBytes(verifier)));
            var state = B64Url(RandomNumberGenerator.GetBytes(16));
            var q = new Dictionary<string, string>
            {
                ["client_id"] = Config.GoogleClientID, ["redirect_uri"] = redirect, ["response_type"] = "code",
                ["scope"] = "openid email profile https://www.googleapis.com/auth/drive.appdata",
                ["code_challenge"] = challenge, ["code_challenge_method"] = "S256",
                ["access_type"] = "offline", ["prompt"] = "consent", ["state"] = state,
            };
            Ui.Open("https://accounts.google.com/o/oauth2/v2/auth?" + string.Join("&", q.Select(kv => $"{kv.Key}={Uri.EscapeDataString(kv.Value)}")));

            Dictionary<string, string> query;
            try { query = await WaitForRedirect(listener, state, cts.Token); }
            catch (OperationCanceledException) { throw new AuthCancelledException(); }

            if (query.TryGetValue("error", out var err)) throw err == "access_denied" ? new AuthCancelledException() : new Exception("Login gagal: " + err);
            if (!query.TryGetValue("code", out var code)) throw new Exception("Kode otorisasi tidak diterima");

            var form = new FormUrlEncodedContent(new Dictionary<string, string>
            {
                ["code"] = code, ["client_id"] = Config.GoogleClientID, ["client_secret"] = Config.GoogleClientSecret,
                ["redirect_uri"] = redirect, ["grant_type"] = "authorization_code", ["code_verifier"] = verifier,
            });
            var resp = await Http.PostAsync("https://oauth2.googleapis.com/token", form);
            using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
            var root = doc.RootElement;
            if (!resp.IsSuccessStatusCode)
                throw new Exception("Google menolak login: " + (root.TryGetProperty("error_description", out var d) ? d.GetString() : root.TryGetProperty("error", out var e) ? e.GetString() : resp.StatusCode.ToString()));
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
        finally
        {
            listener.Stop();
            if (_pending == cts) _pending = null;
        }
    }

    /// <summary>
    /// Terima koneksi di listener loopback sampai datang redirect berisi <c>state</c> yang cocok (permintaan lain,
    /// mis. favicon, dijawab 404). Balas halaman singkat lalu tutup.
    /// </summary>
    private static async Task<Dictionary<string, string>> WaitForRedirect(System.Net.Sockets.TcpListener listener, string state, CancellationToken ct)
    {
        while (true)
        {
            using var client = await listener.AcceptTcpClientAsync(ct);
            // Batas waktu per koneksi: klien lokal yang tersambung tanpa mengirim apa pun (atau berhenti di tengah) tidak
            // boleh menahan loop â€” ReadTimeout tidak berlaku untuk ReadAsync. Koneksi bermasalah dilewati, listener tetap menunggu.
            using var conn = CancellationTokenSource.CreateLinkedTokenSource(ct);
            conn.CancelAfter(TimeSpan.FromSeconds(5));
            Dictionary<string, string>? result = null;
            try
            {
                var stream = client.GetStream();
                var buf = new byte[8192];
                var n = 0;
                // Baca sampai baris permintaan lengkap (atau buffer penuh / koneksi ditutup)
                while (n < buf.Length)
                {
                    var r = await stream.ReadAsync(buf.AsMemory(n), conn.Token);
                    if (r == 0) break;
                    n += r;
                    if (buf.AsSpan(0, n).IndexOf("\r\n"u8) >= 0) break;
                }
                var line = Encoding.ASCII.GetString(buf, 0, n).Split("\r\n", 2)[0];   // GET /?code=..&state=.. HTTP/1.1
                var parts = line.Split(' ');
                var query = parts.Length >= 2 && parts[0] == "GET" ? ParseQuery(parts[1]) : [];
                var ok = query.GetValueOrDefault("state") == state && (query.ContainsKey("code") || query.ContainsKey("error"));
                if (ok) result = query;   // tetap dipakai walau balasan ke browser gagal terkirim
                var html = ok
                    ? "<!doctype html><meta charset=utf-8><title>GoShell</title><body style=\"font-family:Segoe UI;background:#0f131a;color:#e6edf3;text-align:center;padding-top:15vh\"><h2>Login Google selesai</h2><p>Silakan kembali ke GoShell. Tab ini boleh ditutup.</p></body>"
                    : "";
                var body = Encoding.UTF8.GetBytes(html);
                var resp = ok
                    ? $"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {body.Length}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n"
                    : "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                await stream.WriteAsync(Encoding.ASCII.GetBytes(resp), conn.Token);
                if (body.Length > 0) await stream.WriteAsync(body, conn.Token);
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested) { }
            catch (IOException) { }
            catch (System.Net.Sockets.SocketException) { }
            if (result != null) return result;
        }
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
            ["client_id"] = Config.GoogleClientID, ["client_secret"] = Config.GoogleClientSecret,
            ["grant_type"] = "refresh_token", ["refresh_token"] = Encoding.UTF8.GetString(raw),
        });
        var resp = await GoogleAuth.Http.PostAsync("https://oauth2.googleapis.com/token", form);
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
        if (!doc.RootElement.TryGetProperty("access_token", out var at))
        {
            // Token tidak lagi berlaku (dicabut/kedaluwarsa = invalid_grant) atau milik client OAuth lain — mis. refresh
            // token dari client ID lama sebelum pindah ke client Desktop (invalid_client/unauthorized_client, bisa 401).
            // Hapus supaya pengguna diminta login ulang, bukan terjebak di "sesi berakhir" terus-menerus.
            var error = doc.RootElement.TryGetProperty("error", out var er) && er.ValueKind == JsonValueKind.String ? er.GetString() : null;
            if ((int)resp.StatusCode is 400 or 401 || error is "invalid_grant" or "invalid_client" or "unauthorized_client")
                Forget();
            throw new NotSignedInException();
        }
        Store(null, at.GetString(), doc.RootElement.TryGetProperty("expires_in", out var e) ? e.GetDouble() : 3600);
        return _access!;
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
    // Build uji (GOSHELL_DATA_DIR) memakai kunci Hello terpisah dari aplikasi asli
    private static string KeyName => CredentialStore.Scoped("GoShell vault");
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

    /// <summary>
    /// Verifikasi kehadiran pengguna dengan Windows Hello (PIN / sidik jari / wajah) untuk aksi sensitif, tanpa
    /// membutuhkan kunci vault: menandatangani challenge acak memakai kunci Hello terpisah "GoShell verify".
    /// Membuat kunci itu (pertama kali) juga memunculkan verifikasi Hello.
    /// </summary>
    public static async Task VerifyUserAsync()
    {
        var name = CredentialStore.Scoped("GoShell verify");
        var open = await Windows.Security.Credentials.KeyCredentialManager.OpenAsync(name);
        if (open.Status != Windows.Security.Credentials.KeyCredentialStatus.Success)
        {
            var created = await WithPromptInFront(Windows.Security.Credentials.KeyCredentialManager.RequestCreateAsync(name,
                Windows.Security.Credentials.KeyCredentialCreationOption.ReplaceExisting));
            if (created.Status == Windows.Security.Credentials.KeyCredentialStatus.UserCanceled) throw new AuthCancelledException();
            if (created.Status != Windows.Security.Credentials.KeyCredentialStatus.Success) throw new Exception($"Verifikasi Windows Hello gagal ({created.Status})");
            return;
        }
        var r = await WithPromptInFront(open.Credential.RequestSignAsync(
            Windows.Security.Cryptography.CryptographicBuffer.CreateFromByteArray(RandomNumberGenerator.GetBytes(32))));
        if (r.Status == Windows.Security.Credentials.KeyCredentialStatus.UserCanceled) throw new AuthCancelledException();
        if (r.Status != Windows.Security.Credentials.KeyCredentialStatus.Success) throw new Exception($"Verifikasi Windows Hello gagal ({r.Status})");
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
