using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;

internal sealed class ApiKv
{
    public string Key { get; set; } = "";
    public string Value { get; set; } = "";
    public bool Enabled { get; set; } = true;
}

internal sealed class ApiRequestItem
{
    public string Id { get; set; } = Guid.NewGuid().ToString();
    public string Name { get; set; } = "Request baru";
    public string Collection { get; set; } = "Umum";
    public string Method { get; set; } = "GET";
    public string Url { get; set; } = "https://";
    public List<ApiKv> Params { get; set; } = [];
    public List<ApiKv> Headers { get; set; } = [];
    public string AuthKind { get; set; } = "none"; // none | bearer | basic | apikey
    public string AuthToken { get; set; } = "";
    public string AuthUser { get; set; } = "";
    public string AuthPass { get; set; } = "";
    public string ApiKeyName { get; set; } = "X-API-Key";
    public string ApiKeyIn { get; set; } = "header"; // header | query
    public string BodyKind { get; set; } = "none"; // none | json | raw | form
    public string BodyText { get; set; } = "";
    public List<ApiKv> FormFields { get; set; } = [];
}

internal sealed class ApiEnvironment
{
    public string Id { get; set; } = Guid.NewGuid().ToString();
    public string Name { get; set; } = "Default";
    public List<ApiKv> Variables { get; set; } = [];
}

internal sealed class ApiStoreData
{
    public List<ApiRequestItem> Requests { get; set; } = [];
    public List<ApiEnvironment> Environments { get; set; } = [];
    public string? ActiveEnvId { get; set; }
}

internal sealed record ApiResponseResult(
    int StatusCode,
    string Reason,
    long ElapsedMs,
    long SizeBytes,
    string Body,
    string ContentType,
    List<(string Name, string Value)> Headers,
    string? Error = null);

/// <summary>
/// Klien API ala Postman: koleksi request, environment variabel `{{var}}`, autentikasi Bearer/Basic/API Key,
/// eksekusi HTTP + pengukur waktu, impor & ekspor cURL. Semua koleksi & rahasia disimpan terenkripsi di Vault.
/// </summary>
internal static class ApiClientEngine
{
    private static readonly HttpClient Http = new(new HttpClientHandler { AllowAutoRedirect = true })
    {
        Timeout = TimeSpan.FromSeconds(60),
    };

    private static readonly JsonSerializerOptions JsonOpts = new() { WriteIndented = true };

    public static ApiStoreData Load(AppModel model)
    {
        try
        {
            var raw = model.GetApiStore();
            if (!string.IsNullOrWhiteSpace(raw) && JsonSerializer.Deserialize<ApiStoreData>(raw) is { } d)
                return d;
        }
        catch { }
        return new ApiStoreData
        {
            Environments = [new ApiEnvironment { Name = "Lokal", Variables = [new ApiKv { Key = "base_url", Value = "https://httpbin.org" }] }],
            Requests = [new ApiRequestItem { Name = "Contoh GET", Collection = "Contoh", Method = "GET", Url = "{{base_url}}/get" }],
        };
    }

    public static void Save(AppModel model, ApiStoreData data)
    {
        model.SaveApiStore(JsonSerializer.Serialize(data));
    }

    public static string ResolveVars(string input, ApiEnvironment? env)
    {
        if (string.IsNullOrEmpty(input) || env == null) return input;
        return Regex.Replace(input, @"\{\{\s*([A-Za-z0-9_.-]+)\s*\}\}", m =>
        {
            var key = m.Groups[1].Value;
            var hit = env.Variables.FirstOrDefault(v => v.Enabled && v.Key == key);
            return hit != null ? hit.Value : m.Value;
        });
    }

    public static string BuildUrl(ApiRequestItem req, ApiEnvironment? env)
    {
        var baseUrl = ResolveVars(req.Url.Trim(), env);
        var q = req.Params.Where(p => p.Enabled && !string.IsNullOrWhiteSpace(p.Key))
            .Select(p => $"{Uri.EscapeDataString(ResolveVars(p.Key, env))}={Uri.EscapeDataString(ResolveVars(p.Value, env))}")
            .ToList();
        if (req.AuthKind == "apikey" && req.ApiKeyIn == "query" && !string.IsNullOrWhiteSpace(req.ApiKeyName))
            q.Add($"{Uri.EscapeDataString(ResolveVars(req.ApiKeyName, env))}={Uri.EscapeDataString(ResolveVars(req.AuthToken, env))}");
        if (q.Count == 0) return baseUrl;
        return baseUrl + (baseUrl.Contains('?') ? "&" : "?") + string.Join("&", q);
    }

    public static async Task<ApiResponseResult> SendAsync(ApiRequestItem req, ApiEnvironment? env, CancellationToken ct)
    {
        var sw = Stopwatch.StartNew();
        try
        {
            var url = BuildUrl(req, env);
            if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || (uri.Scheme != "http" && uri.Scheme != "https"))
                return new ApiResponseResult(0, "URL tidak valid", 0, 0, "", "", [], "URL harus diawali http:// atau https://");

            using var msg = new HttpRequestMessage(new HttpMethod(req.Method.ToUpperInvariant()), uri);
            foreach (var h in req.Headers.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
            {
                var k = ResolveVars(h.Key.Trim(), env);
                var v = ResolveVars(h.Value, env);
                msg.Headers.TryAddWithoutValidation(k, v);
            }
            switch (req.AuthKind)
            {
                case "bearer" when !string.IsNullOrEmpty(req.AuthToken):
                    msg.Headers.Authorization = new AuthenticationHeaderValue("Bearer", ResolveVars(req.AuthToken, env));
                    break;
                case "basic":
                    var raw = $"{ResolveVars(req.AuthUser, env)}:{ResolveVars(req.AuthPass, env)}";
                    msg.Headers.Authorization = new AuthenticationHeaderValue("Basic", Convert.ToBase64String(Encoding.UTF8.GetBytes(raw)));
                    break;
                case "apikey" when req.ApiKeyIn == "header" && !string.IsNullOrWhiteSpace(req.ApiKeyName):
                    msg.Headers.TryAddWithoutValidation(ResolveVars(req.ApiKeyName, env), ResolveVars(req.AuthToken, env));
                    break;
            }

            if (req.BodyKind == "json" && !string.IsNullOrEmpty(req.BodyText))
                msg.Content = new StringContent(ResolveVars(req.BodyText, env), Encoding.UTF8, "application/json");
            else if (req.BodyKind == "raw" && !string.IsNullOrEmpty(req.BodyText))
                msg.Content = new StringContent(ResolveVars(req.BodyText, env), Encoding.UTF8, "text/plain");
            else if (req.BodyKind == "form")
            {
                var pairs = req.FormFields.Where(f => f.Enabled && !string.IsNullOrWhiteSpace(f.Key))
                    .Select(f => new KeyValuePair<string, string>(ResolveVars(f.Key, env), ResolveVars(f.Value, env)));
                msg.Content = new FormUrlEncodedContent(pairs);
            }

            using var resp = await Http.SendAsync(msg, ct);
            var bytes = await resp.Content.ReadAsByteArrayAsync(ct);
            sw.Stop();
            var body = Encoding.UTF8.GetString(bytes);
            var ctype = resp.Content.Headers.ContentType?.ToString() ?? "";
            var headers = new List<(string, string)>();
            foreach (var h in resp.Headers) headers.Add((h.Key, string.Join(", ", h.Value)));
            foreach (var h in resp.Content.Headers) headers.Add((h.Key, string.Join(", ", h.Value)));
            return new ApiResponseResult((int)resp.StatusCode, resp.ReasonPhrase ?? "", sw.ElapsedMilliseconds, bytes.LongLength, body, ctype, headers);
        }
        catch (OperationCanceledException)
        {
            return new ApiResponseResult(0, "Dibatalkan", sw.ElapsedMilliseconds, 0, "", "", [], "Permintaan dibatalkan");
        }
        catch (Exception e)
        {
            return new ApiResponseResult(0, "Gagal", sw.ElapsedMilliseconds, 0, "", "", [], e.InnerException?.Message ?? e.Message);
        }
    }

    public static string PrettyJson(string raw)
    {
        try
        {
            using var doc = JsonDocument.Parse(raw);
            return JsonSerializer.Serialize(doc.RootElement, JsonOpts);
        }
        catch { return raw; }
    }

    public static string ToCurl(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder();
        sb.Append($"curl -X {req.Method.ToUpperInvariant()} \"{BuildUrl(req, env)}\"");
        foreach (var h in req.Headers.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
            sb.Append($" \\\n  -H \"{ResolveVars(h.Key, env)}: {ResolveVars(h.Value, env)}\"");
        if (req.AuthKind == "bearer" && !string.IsNullOrEmpty(req.AuthToken))
            sb.Append($" \\\n  -H \"Authorization: Bearer {ResolveVars(req.AuthToken, env)}\"");
        else if (req.AuthKind == "basic")
            sb.Append($" \\\n  -u \"{ResolveVars(req.AuthUser, env)}:{ResolveVars(req.AuthPass, env)}\"");
        else if (req.AuthKind == "apikey" && req.ApiKeyIn == "header")
            sb.Append($" \\\n  -H \"{ResolveVars(req.ApiKeyName, env)}: {ResolveVars(req.AuthToken, env)}\"");
        if (req.BodyKind == "json" && !string.IsNullOrEmpty(req.BodyText))
            sb.Append($" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{ResolveVars(req.BodyText, env).Replace("'", "'\\''")}'");
        else if (req.BodyKind == "raw" && !string.IsNullOrEmpty(req.BodyText))
            sb.Append($" \\\n  -d '{ResolveVars(req.BodyText, env).Replace("'", "'\\''")}'");
        return sb.ToString();
    }

    /// <summary>Impor perintah cURL sederhana menjadi ApiRequestItem.</summary>
    public static ApiRequestItem FromCurl(string curl)
    {
        var item = new ApiRequestItem { Name = "Impor cURL", Method = "GET", Url = "" };
        var clean = curl.Replace("\\\r\n", " ").Replace("\\\n", " ").Trim();
        var urlM = Regex.Match(clean, @"['""]?(https?://[^\s'""]+)['""]?");
        if (urlM.Success) item.Url = urlM.Groups[1].Value;
        var methM = Regex.Match(clean, @"(?:-X|--request)\s+([A-Z]+)", RegexOptions.IgnoreCase);
        if (methM.Success) item.Method = methM.Groups[1].Value.ToUpperInvariant();
        foreach (Match hm in Regex.Matches(clean, @"(?:-H|--header)\s+['""]([^'""]+)['""]"))
        {
            var p = hm.Groups[1].Value.Split(':', 2);
            if (p.Length == 2) item.Headers.Add(new ApiKv { Key = p[0].Trim(), Value = p[1].Trim() });
        }
        var dataM = Regex.Match(clean, @"(?:-d|--data|--data-raw)\s+'([^']*)'|(?:-d|--data|--data-raw)\s+""([^""]*)""");
        if (dataM.Success)
        {
            var body = dataM.Groups[1].Success ? dataM.Groups[1].Value : dataM.Groups[2].Value;
            item.BodyText = body;
            item.BodyKind = body.TrimStart().StartsWith('{') || body.TrimStart().StartsWith('[') ? "json" : "raw";
            if (!methM.Success) item.Method = "POST";
        }
        if (Uri.TryCreate(item.Url, UriKind.Absolute, out var u))
            item.Name = $"{item.Method} {u.AbsolutePath}";
        return item;
    }
}
