using System;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;

/// <summary>
/// Sync vault ke Nextcloud lewat WebDAV. Login memakai Nextcloud Login Flow v2: pengguna login (termasuk 2FA)
/// di browser, GoShell menerima app password khusus yang bisa dicabut dari Settings → Security.
/// Yang diunggah hanya vault yang sudah terenkripsi di perangkat (Argon2id + XChaCha20-Poly1305).
/// </summary>
internal static class Nextcloud
{
    private const string Target = "GoShell/nextcloud";
    private const string Folder = "GoShell";
    private const string FileName = "vault.goshell";

    /// <summary>Kredensial tersimpan (Credential Manager, DPAPI).</summary>
    public sealed record Account(string Server, string LoginName, string AppPassword)
    {
        public string Display => $"{LoginName} @ {new Uri(Server).Host}";
    }

    /// <summary>Handle salinan di server: ETag dipakai untuk If-Match (cegah menimpa perubahan perangkat lain).</summary>
    public sealed record RemoteFile(string? ETag);

    private static readonly HttpClient Http = new(new HttpClientHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromSeconds(60) };
    private const string UserAgent = "GoShell (Windows)";

    public static Account? Current
    {
        get
        {
            var raw = CredentialStore.Read(Target);
            if (raw == null) return null;
            try { return JsonSerializer.Deserialize<Account>(raw); } catch { return null; }
        }
    }

    public static bool Connected => Current != null;

    /// <summary>Normalkan & validasi URL server: wajib https (kecuali localhost untuk uji), tanpa path login.</summary>
    public static string NormalizeServer(string input)
    {
        var s = input.Trim().TrimEnd('/');
        if (!s.Contains("://")) s = "https://" + s;
        if (!Uri.TryCreate(s, UriKind.Absolute, out var u) || string.IsNullOrEmpty(u.Host))
            throw new Exception("Alamat server Nextcloud tidak valid");
        var local = u.Host is "localhost" or "127.0.0.1";
        if (u.Scheme != Uri.UriSchemeHttps && !(local && u.Scheme == Uri.UriSchemeHttp))
            throw new Exception("Server Nextcloud wajib memakai HTTPS");
        if (!string.IsNullOrEmpty(u.UserInfo)) throw new Exception("Jangan sertakan username/password di alamat server");
        var path = u.AbsolutePath.TrimEnd('/');
        foreach (var cut in new[] { "/index.php", "/login" }) { var i = path.IndexOf(cut, StringComparison.OrdinalIgnoreCase); if (i >= 0) path = path[..i]; }
        return $"{u.Scheme}://{u.Authority}{path}";
    }

    /// <summary><paramref name="url"/> berada di bawah <paramref name="server"/> (asal & path dasar sama persis).</summary>
    internal static bool SameServer(string url, string server)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var u) || !Uri.TryCreate(server, UriKind.Absolute, out var s)) return false;
        if (!string.IsNullOrEmpty(u.UserInfo)) return false;
        if (Uri.Compare(u, s, UriComponents.SchemeAndServer, UriFormat.SafeUnescaped, StringComparison.OrdinalIgnoreCase) != 0) return false;
        var basePath = s.AbsolutePath.TrimEnd('/') + "/";
        return u.AbsolutePath.StartsWith(basePath, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Login Flow v2: buka browser, tunggu pengguna login (maks. 20 menit), simpan app password.</summary>
    public static async Task<Account> SignIn(string serverInput, CancellationToken ct)
    {
        var server = NormalizeServer(serverInput);
        using var start = new HttpRequestMessage(HttpMethod.Post, $"{server}/index.php/login/v2");
        start.Headers.UserAgent.ParseAdd(UserAgent);
        using var resp = await Http.SendAsync(start, ct);
        if (!resp.IsSuccessStatusCode) throw new Exception($"Server tidak mendukung login aplikasi (HTTP {(int)resp.StatusCode}). Pastikan alamatnya server Nextcloud.");
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync(ct));
        var loginUrl = doc.RootElement.GetProperty("login").GetString()!;
        var token = doc.RootElement.GetProperty("poll").GetProperty("token").GetString()!;
        var endpoint = doc.RootElement.GetProperty("poll").GetProperty("endpoint").GetString()!;
        // Halaman login & polling harus di server yang sama persis (skema + host + port + path dasar).
        // Bukan sekadar StartsWith: "https://cloud.x" juga cocok dengan "https://cloud.x.evil.com".
        if (!SameServer(loginUrl, server) || !SameServer(endpoint, server))
            throw new Exception("Respons login tidak berasal dari server yang sama");
        Ui.Open(loginUrl);

        var deadline = DateTime.UtcNow.AddMinutes(20);
        while (DateTime.UtcNow < deadline)
        {
            await Task.Delay(2000, ct);
            using var poll = new HttpRequestMessage(HttpMethod.Post, endpoint)
            {
                Content = new FormUrlEncodedContent([new("token", token)]),
            };
            poll.Headers.UserAgent.ParseAdd(UserAgent);
            using var pr = await Http.SendAsync(poll, ct);
            if (pr.StatusCode == HttpStatusCode.NotFound) continue; // belum login
            if (!pr.IsSuccessStatusCode) throw new Exception($"Login Nextcloud gagal (HTTP {(int)pr.StatusCode})");
            using var r = JsonDocument.Parse(await pr.Content.ReadAsStringAsync(ct));
            // App password hanya dipakai untuk server yang dipilih pengguna, bukan alamat lain dari respons
            var returned = NormalizeServer(r.RootElement.GetProperty("server").GetString() ?? server);
            if (!string.Equals(returned, server, StringComparison.OrdinalIgnoreCase))
                throw new Exception($"Server mengembalikan alamat lain ({returned}); login dibatalkan");
            var acc = new Account(
                server,
                r.RootElement.GetProperty("loginName").GetString() ?? throw new Exception("loginName kosong"),
                r.RootElement.GetProperty("appPassword").GetString() ?? throw new Exception("appPassword kosong"));
            CredentialStore.Save(Target, JsonSerializer.SerializeToUtf8Bytes(acc));
            return acc;
        }
        throw new AuthCancelledException();
    }

    /// <summary>Putuskan: cabut app password di server (best effort), lalu hapus dari PC ini.</summary>
    public static async Task SignOut()
    {
        if (Current is { } a)
        {
            try
            {
                using var req = Authed(a, HttpMethod.Delete, $"{a.Server}/ocs/v2.php/core/apppassword");
                req.Headers.Add("OCS-APIRequest", "true");
                using var _ = await Http.SendAsync(req);
            }
            catch { }
        }
        CredentialStore.Delete(Target);
    }

    private static HttpRequestMessage Authed(Account a, HttpMethod m, string url)
    {
        var req = new HttpRequestMessage(m, url);
        req.Headers.UserAgent.ParseAdd(UserAgent);
        req.Headers.Authorization = new AuthenticationHeaderValue("Basic", Convert.ToBase64String(Encoding.UTF8.GetBytes($"{a.LoginName}:{a.AppPassword}")));
        return req;
    }

    private static Account Need() => Current ?? throw new NotSignedInException();

    private static string DavDir(Account a) => $"{a.Server}/remote.php/dav/files/{Uri.EscapeDataString(a.LoginName)}/{Folder}";
    private static string DavFile(Account a) => $"{DavDir(a)}/{FileName}";

    private static void Check(HttpResponseMessage r, string what)
    {
        if (r.StatusCode == HttpStatusCode.Unauthorized) { CredentialStore.Delete(Target); throw new NotSignedInException(); }
        if (!r.IsSuccessStatusCode) throw new Exception($"Nextcloud: {what} gagal (HTTP {(int)r.StatusCode})");
    }

    public static async Task<RemoteFile?> Find()
    {
        var a = Need();
        using var req = Authed(a, HttpMethod.Head, DavFile(a));
        using var r = await Http.SendAsync(req);
        if (r.StatusCode == HttpStatusCode.NotFound) return null;
        Check(r, "cek vault");
        return new RemoteFile(r.Headers.ETag?.Tag);
    }

    public static async Task<byte[]> Download(RemoteFile _)
    {
        var a = Need();
        using var req = Authed(a, HttpMethod.Get, DavFile(a));
        using var r = await Http.SendAsync(req);
        Check(r, "unduh vault");
        return await r.Content.ReadAsByteArrayAsync();
    }

    /// <summary>Unggah vault terenkripsi. Bila <paramref name="replacing"/> punya ETag, unggahan ditolak (412) kalau server sudah berubah.</summary>
    public static async Task Upload(byte[] blob, RemoteFile? replacing)
    {
        var a = Need();
        using (var mk = Authed(a, new HttpMethod("MKCOL"), DavDir(a)))
        using (var mr = await Http.SendAsync(mk))
        {
            // 201 dibuat, 405 sudah ada
            if (mr.StatusCode == HttpStatusCode.Unauthorized) Check(mr, "buat folder");
        }
        using var req = Authed(a, HttpMethod.Put, DavFile(a));
        req.Content = new ByteArrayContent(blob);
        req.Content.Headers.ContentType = new MediaTypeHeaderValue("application/octet-stream");
        if (replacing?.ETag is { } tag) req.Headers.TryAddWithoutValidation("If-Match", tag);
        else req.Headers.TryAddWithoutValidation("If-None-Match", "*"); // file baru: jangan timpa bila ternyata sudah ada
        using var r = await Http.SendAsync(req);
        if (r.StatusCode == HttpStatusCode.PreconditionFailed)
            throw new Exception("Salinan vault di Nextcloud baru saja berubah dari perangkat lain — sync akan diulang");
        Check(r, "unggah vault");
    }
}
