using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Integrasi resmi **JumpServer PAM (v3 / v4) + Gateway Koko**:
/// - Login via API (`/api/v1/authentication/auth/` + dukungan challenge MFA `/api/v1/authentication/mfa/challenge/` atau Private Token)
/// - Tarik daftar server/aset yang diizinkan untuk akun pengguna (`/api/v1/perms/users/self/assets/`)
/// - Buat kartu Host di GoShell yang langsung terhubung lewat gateway Koko (`jms_user#akun_server@ip_server` di port Koko 2222)
///   sehingga izin terpusat, audit perintah, dan video replay sesi JumpServer tetap berjalan 100%.
/// </summary>
internal static class JumpServerClient
{
    public sealed record JmsAsset(
        string Id,
        string Name,
        string Address,
        string Platform,
        string NodeGroup,
        List<string> Accounts);

    public static async Task<string> AuthenticateAsync(string baseUrl, string username, string password, string? mfaCode, bool allowInsecureSsl)
    {
        var rootUrl = NormalizeBase(baseUrl);
        var cookies = new CookieContainer();
        using var handler = new SocketsHttpHandler { CookieContainer = cookies, UseCookies = true, AllowAutoRedirect = true };
        if (allowInsecureSsl)
            handler.SslOptions = new System.Net.Security.SslClientAuthenticationOptions { RemoteCertificateValidationCallback = (_, _, _, _) => true };
        using var http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(25) };
        http.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));

        var authPayload = JsonSerializer.Serialize(new { username = username.Trim(), password });
        using var resp = await http.PostAsync($"{rootUrl}/api/v1/authentication/auth/", new StringContent(authPayload, Encoding.UTF8, "application/json"));
        var body = await resp.Content.ReadAsStringAsync();

        using var doc = JsonDocument.Parse(string.IsNullOrWhiteSpace(body) ? "{}" : body);
        var el = doc.RootElement;

        if (el.TryGetProperty("token", out var tokEl) && tokEl.ValueKind == JsonValueKind.String && !string.IsNullOrEmpty(tokEl.GetString()))
            return tokEl.GetString()!;

        // Cek apakah server meminta tantangan MFA (JumpServer v3/v4 mengembalikan mfa_types / error mfa)
        // Hanya field respons yang spesifik — bukan sembarang teks "mfa" di body (mis. pesan error lain) yang memicu dialog OTP
        static bool Str(JsonElement e, string name, out string v)
        {
            v = e.ValueKind == JsonValueKind.Object && e.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.String ? p.GetString() ?? "" : "";
            return v.Length > 0;
        }
        bool needsMfa = el.ValueKind == JsonValueKind.Object && (
            el.TryGetProperty("mfa_types", out _)
            || (Str(el, "error", out var errCode) && errCode.StartsWith("mfa", StringComparison.OrdinalIgnoreCase))
            || (el.TryGetProperty("data", out var dataEl) && dataEl.ValueKind == JsonValueKind.Object && dataEl.TryGetProperty("choices", out _)));

        if (needsMfa)
        {
            var code = string.IsNullOrWhiteSpace(mfaCode)
                ? await AskpassBroker.PromptOtpOnUiAsync(new Uri(rootUrl).Host, "Masukkan kode MFA / OTP JumpServer:")
                : mfaCode.Trim();
            if (string.IsNullOrWhiteSpace(code))
                throw new InvalidOperationException("Akun JumpServer mewajibkan kode MFA / OTP.");

            var mfaPayload = JsonSerializer.Serialize(new { type = "otp", code });
            using var mfaResp = await http.PostAsync($"{rootUrl}/api/v1/authentication/mfa/challenge/", new StringContent(mfaPayload, Encoding.UTF8, "application/json"));
            var mfaBody = await mfaResp.Content.ReadAsStringAsync();
            using var mfaDoc = JsonDocument.Parse(string.IsNullOrWhiteSpace(mfaBody) ? "{}" : mfaBody);
            if (mfaDoc.RootElement.TryGetProperty("token", out var mfaTok) && !string.IsNullOrEmpty(mfaTok.GetString()))
                return mfaTok.GetString()!;
            throw new InvalidOperationException($"Verifikasi MFA JumpServer gagal (HTTP {(int)mfaResp.StatusCode}): {TrimErr(mfaBody)}");
        }

        throw new InvalidOperationException($"Login JumpServer gagal (HTTP {(int)resp.StatusCode}): {TrimErr(body)}");
    }

    public static async Task<List<JmsAsset>> FetchMyAssetsAsync(string baseUrl, string token, bool allowInsecureSsl)
    {
        var rootUrl = NormalizeBase(baseUrl);
        using var handler = new SocketsHttpHandler { AllowAutoRedirect = true };
        if (allowInsecureSsl)
            handler.SslOptions = new System.Net.Security.SslClientAuthenticationOptions { RemoteCertificateValidationCallback = (_, _, _, _) => true };
        using var http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(30) };
        http.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token.Trim());
        http.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));

        using var resp = await http.GetAsync($"{rootUrl}/api/v1/perms/users/self/assets/?limit=500&offset=0");
        if (resp.StatusCode == HttpStatusCode.Unauthorized)
        {
            // Fallback JumpServer Private Token memakai skema "Token <key>"
            http.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Token", token.Trim());
            using var resp2 = await http.GetAsync($"{rootUrl}/api/v1/perms/users/self/assets/?limit=500&offset=0");
            return await ParseAssetsResponseAsync(resp2);
        }
        return await ParseAssetsResponseAsync(resp);
    }

    private static async Task<List<JmsAsset>> ParseAssetsResponseAsync(HttpResponseMessage resp)
    {
        var body = await resp.Content.ReadAsStringAsync();
        if (!resp.IsSuccessStatusCode)
            throw new InvalidOperationException($"Gagal mengambil daftar aset JumpServer (HTTP {(int)resp.StatusCode}): {TrimErr(body)}");

        using var doc = JsonDocument.Parse(body);
        var root = doc.RootElement;
        var arr = root.ValueKind == JsonValueKind.Array
            ? root
            : (root.TryGetProperty("results", out var res) && res.ValueKind == JsonValueKind.Array ? res : default);

        var list = new List<JmsAsset>();
        if (arr.ValueKind != JsonValueKind.Array) return list;

        foreach (var el in arr.EnumerateArray())
        {
            var id = Str(el, "id");
            var name = Str(el, "name");
            if (string.IsNullOrEmpty(name)) name = Str(el, "hostname");
            var addr = Str(el, "address");
            if (string.IsNullOrEmpty(addr)) addr = Str(el, "ip");
            if (string.IsNullOrEmpty(addr)) continue;

            var platform = "";
            if (el.TryGetProperty("platform", out var pf))
            {
                if (pf.ValueKind == JsonValueKind.String) platform = pf.GetString() ?? "";
                else if (pf.ValueKind == JsonValueKind.Object) platform = Str(pf, "name");
            }

            var nodeGroup = "JumpServer";
            if (el.TryGetProperty("nodes_display", out var nd) && nd.ValueKind == JsonValueKind.Array && nd.GetArrayLength() > 0)
            {
                var firstNode = nd[0].GetString()?.Trim('/') ?? "";
                if (!string.IsNullOrEmpty(firstNode)) nodeGroup = $"JumpServer / {firstNode.Replace("/", " · ")}";
            }

            var accounts = new List<string>();
            foreach (var accField in new[] { "permed_accounts", "accounts" })
            {
                if (!el.TryGetProperty(accField, out var accArr) || accArr.ValueKind != JsonValueKind.Array) continue;
                foreach (var a in accArr.EnumerateArray())
                {
                    var u = a.ValueKind == JsonValueKind.String ? a.GetString() : Str(a, "username");
                    if (string.IsNullOrEmpty(u) && a.ValueKind == JsonValueKind.Object) u = Str(a, "name");
                    if (!string.IsNullOrWhiteSpace(u) && !u.StartsWith('@') && !accounts.Contains(u, StringComparer.OrdinalIgnoreCase))
                        accounts.Add(u);
                }
            }
            if (accounts.Count == 0) accounts.Add("root");

            list.Add(new JmsAsset(id, string.IsNullOrEmpty(name) ? addr : name, addr, platform, nodeGroup, accounts));
        }
        return list;
    }

    public static (int Added, int Updated) ImportToGoShell(
        AppModel model,
        List<JmsAsset> assets,
        string kokoHost,
        ushort kokoPort,
        string jmsUsername,
        string? jmsPasswordToSave,
        string preferredSystemUser,
        bool createInteractiveMenuHost)
    {
        int added = 0, updated = 0;
        var cleanKoko = kokoHost.Trim();
        var cleanJmsUser = jmsUsername.Trim();

        // Opsional: 1 kartu khusus Menu Interaktif Koko (`Host>`)
        if (createInteractiveMenuHost)
        {
            var menuExisting = model.Hosts.FirstOrDefault(h =>
                h.Hostname.Equals(cleanKoko, StringComparison.OrdinalIgnoreCase) && h.Port == kokoPort && h.Username.Equals(cleanJmsUser, StringComparison.OrdinalIgnoreCase));
            var menuHost = (menuExisting ?? HostExt.Blank()) with
            {
                Label = $"JumpServer Koko ({cleanKoko})",
                Hostname = cleanKoko,
                Port = kokoPort,
                Username = cleanJmsUser,
                Auth = AuthMethod.Password,
                Password = !string.IsNullOrEmpty(jmsPasswordToSave) ? jmsPasswordToSave : menuExisting?.Password,
                Group = "JumpServer",
                Tags = ["jumpserver", "koko-menu"],
                Color = "#14B8A6",
            };
            if (model.Save(menuHost) != null) { if (menuExisting == null) added++; else updated++; }
        }

        foreach (var a in assets)
        {
            var sysUser = !string.IsNullOrWhiteSpace(preferredSystemUser) && a.Accounts.Contains(preferredSystemUser, StringComparer.OrdinalIgnoreCase)
                ? a.Accounts.First(x => x.Equals(preferredSystemUser, StringComparison.OrdinalIgnoreCase))
                : a.Accounts.FirstOrDefault(x => x.Equals("root", StringComparison.OrdinalIgnoreCase))
                  ?? a.Accounts.FirstOrDefault(x => x.Equals("ubuntu", StringComparison.OrdinalIgnoreCase))
                  ?? a.Accounts[0];

            // Format Direct Login resmi Koko: <jms_user>#<system_user>@<asset_ip>
            var kokoUsername = $"{cleanJmsUser}#{sysUser}@{a.Address}";
            var existing = model.Hosts.FirstOrDefault(h =>
                h.Hostname.Equals(cleanKoko, StringComparison.OrdinalIgnoreCase) && h.Port == kokoPort && h.Username.Equals(kokoUsername, StringComparison.OrdinalIgnoreCase));

            var tags = new List<string> { "jumpserver" };
            if (!string.IsNullOrWhiteSpace(a.Platform)) tags.Add(a.Platform.ToLowerInvariant());

            var draft = (existing ?? HostExt.Blank()) with
            {
                Label = $"{a.Name} ({a.Address})",
                Hostname = cleanKoko,
                Port = kokoPort,
                Username = kokoUsername,
                Auth = AuthMethod.Password,
                Password = !string.IsNullOrEmpty(jmsPasswordToSave) ? jmsPasswordToSave : existing?.Password,
                Group = a.NodeGroup,
                Tags = [.. tags],
                Os = string.IsNullOrWhiteSpace(a.Platform) ? existing?.Os : a.Platform,
                Color = "#0EA5E9",
            };
            if (model.Save(draft) != null)
            {
                if (existing == null) added++; else updated++;
            }
        }
        return (added, updated);
    }

    private static string NormalizeBase(string url)
    {
        var u = url.Trim().TrimEnd('/');
        if (!u.StartsWith("http://", StringComparison.OrdinalIgnoreCase) && !u.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
            u = "https://" + u;
        return u;
    }

    private static string Str(JsonElement el, string prop) =>
        el.TryGetProperty(prop, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    private static string TrimErr(string s) => s.Length > 180 ? s[..180] + "…" : s;
}
