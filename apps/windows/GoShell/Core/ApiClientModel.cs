using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;


internal sealed record ApiResponseResult(
    int StatusCode,
    string Reason,
    long ElapsedMs,
    long SizeBytes,
    string Body,
    byte[] RawBytes,
    string ContentType,
    List<(string Name, string Value)> Headers,
    List<(string Name, string Value)> Cookies,
    List<ApiAssertionResult> TestResults,
    List<(string VarName, string Value)> ExtractedVars,
    string? Error = null,
    List<string>? ScriptLogs = null);

/// <summary>
/// Klien API lengkap ala Postman: koleksi request, multi-tab, riwayat, environment `{{var}}`, auto-ekstrak variabel,
/// multipart upload, SSL/timeout/proxy SOCKS5 tunnel GoShell, Cookie Jar, Preview & simpan file biner,
/// Assertions & Collection Runner, impor/ekspor Postman v2.1 & OpenAPI 3.0, generator snippet 6 bahasa,
/// serta berbagi koleksi API ke Team.
/// </summary>
internal static class ApiClientEngine
{
    private static readonly JsonSerializerOptions JsonOpts = new() { WriteIndented = true };
    private static CookieContainer _cookies = new();

    public static CookieContainer SessionCookies => _cookies;
    public static void ClearCookies() => _cookies = new CookieContainer();

    public static ApiStoreData Load(AppModel model)
    {
        try
        {
            // Core Rust (`api_store.rs`) selalu mengembalikan format kanonik lintas platform; format lama GoShell Linux
            // ≤ 0.8.2 sudah dimigrasi di sana.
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
        if (data.History.Count > 50) data.History.RemoveRange(50, data.History.Count - 50);
        model.SaveApiStore(JsonSerializer.Serialize(data));
    }

    public static ApiRequestItem CloneRequest(ApiRequestItem src, string? newName = null, string? newCollection = null)
    {
        var copy = JsonSerializer.Deserialize<ApiRequestItem>(JsonSerializer.Serialize(src)) ?? new ApiRequestItem();
        copy.Id = Guid.NewGuid().ToString();
        if (newName != null) copy.Name = newName;
        if (newCollection != null) copy.Collection = newCollection;
        return copy;
    }

    /// <summary>Snapshot ringkas untuk riwayat (memangkas body > 8 KB agar ukuran vault tidak membengkak).</summary>
    public static ApiRequestItem CreateHistorySnapshot(ApiRequestItem src)
    {
        var copy = CloneRequest(src);
        if (copy.BodyText.Length > 8192)
            copy.BodyText = copy.BodyText[..8192] + "\n/* ... dipotong di riwayat (> 8 KB) ... */";
        return copy;
    }

    public static ApiRequestItem StripSecrets(ApiRequestItem src)
    {
        var copy = CloneRequest(src);
        copy.AuthToken = "";
        copy.AuthPass = "";
        copy.OAuthClientSecret = "";
        copy.OAuthRefreshToken = "";
        copy.OAuthExpiresAtMs = 0;
        copy.JwtSecret = "";
        copy.CookieValue = "";
        copy.ClientCertPassword = "";
        copy.ClientCertPath = "";  // path lokal tidak berguna di komputer lain & bisa membocorkan nama pengguna
        copy.ClientKeyPath = "";
        copy.Extra = null; // field dari versi/platform lain bisa saja berisi rahasia yang tidak dikenali di sini
        foreach (var h in copy.Headers)
        {
            if (h.Key.Equals("Authorization", StringComparison.OrdinalIgnoreCase)
                || h.Key.Equals("Cookie", StringComparison.OrdinalIgnoreCase)
                || h.Key.Contains("api-key", StringComparison.OrdinalIgnoreCase)
                || h.Key.Contains("token", StringComparison.OrdinalIgnoreCase)
                || h.Key.Contains("secret", StringComparison.OrdinalIgnoreCase))
            {
                h.Value = "";
            }
        }
        return copy;
    }

    public static string ResolveVars(string input, ApiEnvironment? env)
    {
        if (string.IsNullOrEmpty(input)) return input;
        return Regex.Replace(input, @"\{\{\s*(\$?[A-Za-z0-9_.-]+)\s*\}\}", m =>
        {
            var key = m.Groups[1].Value;
            return key switch
            {
                "$guid" or "$uuid" => Guid.NewGuid().ToString(),
                "$timestamp" => DateTimeOffset.UtcNow.ToUnixTimeSeconds().ToString(),
                "$isoTimestamp" => DateTimeOffset.UtcNow.ToString("O"),
                "$randomInt" => Random.Shared.Next(1, 10000).ToString(),
                _ => env?.Variables.FirstOrDefault(v => v.Enabled && v.Key == key)?.Value ?? m.Value,
            };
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

    /// <summary>
    /// Kirim request: refresh token OAuth bila perlu → script pre-request (pada salinan request) → HTTP → assertion &
    /// extractor → script tes. Perubahan environment dari script/extractor ditulis ke <paramref name="env"/>.
    /// </summary>
    public static async Task<ApiResponseResult> SendAsync(ApiRequestItem original, ApiEnvironment? env, CancellationToken ct, ApiRunContext? run = null)
    {
        var data = run?.Data ?? ApiRunContext.Single.Data;
        // OAuth 2.0: perbarui access token yang (hampir) kedaluwarsa memakai refresh token sebelum mengirim
        if (original.AuthKind == "oauth2")
        {
            try { await RefreshOAuth2IfNeededAsync(original, env, ct); }
            catch (Exception e) when (e is not OperationCanceledException)
            {
                return EmptyError("Refresh token gagal", 0, "Gagal memperbarui access token OAuth 2.0: " + e.Message + ". Klik Ambil Access Token di tab Auth.");
            }
        }

        var logs = new List<string>();
        var locals = new Dictionary<string, string>();
        string Resolve(string s) => ResolveVars(s, WithLocals(env, locals, data));
        var req = original;
        if (!string.IsNullOrWhiteSpace(original.PreRequestScript))
        {
            req = CloneRequest(original);
            req.Id = original.Id;
            var pre = ApiScripts.RunPreRequest(original.PreRequestScript, req, env, Resolve, locals, ct, run);
            logs.AddRange(pre.Logs);
            if (pre.Error != null)
                return EmptyError("Script pre-request gagal", 0, "Script pre-request gagal: " + pre.Error) with { TestResults = pre.Tests, ScriptLogs = logs };
        }

        var result = await SendHttpAsync(req, WithLocals(env, locals, data), env, ct);

        if (!string.IsNullOrWhiteSpace(original.TestScript) && result.Error == null)
        {
            var tr = ApiScripts.RunTests(original.TestScript, req,
                new ApiScriptResponse(result.StatusCode, result.Reason, result.ElapsedMs, result.SizeBytes, result.Headers, result.Body), env, Resolve, locals, ct, run);
            logs.AddRange(tr.Logs);
            var tests = result.TestResults.Concat(tr.Tests).ToList();
            if (tr.Error != null) tests.Add(new ApiAssertionResult("Script tes", false, tr.Error));
            result = result with { TestResults = tests };
        }
        return logs.Count > 0 ? result with { ScriptLogs = logs } : result;
    }

    /// <summary>
    /// Environment sementara untuk substitusi {{var}}, urutan prioritas seperti Postman: variabel lokal script
    /// (<c>pm.variables.set</c>) → kolom berkas data runner (iterasi) → environment aktif.
    /// </summary>
    private static ApiEnvironment? WithLocals(ApiEnvironment? env, Dictionary<string, string> locals, IReadOnlyDictionary<string, string>? data = null)
    {
        if (locals.Count == 0 && (data == null || data.Count == 0)) return env;
        var merged = new ApiEnvironment { Id = env?.Id ?? "", Name = env?.Name ?? "" };
        merged.Variables.AddRange(locals.Select(kv => new ApiKv { Key = kv.Key, Value = kv.Value, Enabled = true }));
        if (data != null) merged.Variables.AddRange(data.Select(kv => new ApiKv { Key = kv.Key, Value = kv.Value, Enabled = true }));
        if (env != null) merged.Variables.AddRange(env.Variables);
        return merged;
    }

    /// <param name="env">Environment untuk substitusi {{var}} (bisa berisi variabel lokal script).</param>
    /// <param name="targetEnv">Environment asli tujuan extractor.</param>
    private static async Task<ApiResponseResult> SendHttpAsync(ApiRequestItem req, ApiEnvironment? env, ApiEnvironment? targetEnv, CancellationToken ct)
    {
        var sw = Stopwatch.StartNew();
        System.Security.Cryptography.X509Certificates.X509Certificate2? clientCert = null;
        try
        {
            var url = BuildUrl(req, env);
            if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || (uri.Scheme != "http" && uri.Scheme != "https"))
                return EmptyError("URL tidak valid", 0, "URL harus diawali http:// atau https://");

            // SocketsHttpHandler di .NET 10 mendukung proxy socks5://, socks4://, dan http:// secara native penuh
            using var handler = new SocketsHttpHandler
            {
                AllowAutoRedirect = true,
                CookieContainer = _cookies,
                UseCookies = true,
                AutomaticDecompression = DecompressionMethods.All,
            };
            if (req.AuthKind is "digest" or "ntlm")
            {
                // Handler menjawab tantangan 401 WWW-Authenticate Digest/NTLM sendiri, hanya untuk host request ini
                handler.Credentials = new CredentialCache
                {
                    { new Uri(uri.GetLeftPart(UriPartial.Authority)), req.AuthKind == "digest" ? "Digest" : "NTLM",
                      new NetworkCredential(ResolveVars(req.AuthUser, env), ResolveVars(req.AuthPass, env)) },
                };
                handler.PreAuthenticate = false;
            }
            if (req.AllowInsecureSsl)
                handler.SslOptions.RemoteCertificateValidationCallback = (_, _, _, _) => true;
            if (!string.IsNullOrWhiteSpace(req.ClientCertPath))
            {
                try { clientCert = LoadClientCert(req, env); }
                catch (InvalidOperationException e) { return EmptyError("Sertifikat klien", sw.ElapsedMilliseconds, e.Message); }
                handler.SslOptions.ClientCertificates = new System.Security.Cryptography.X509Certificates.X509CertificateCollection { clientCert };
            }

            var proxyRaw = ResolveVars(req.ProxyUrl.Trim(), env);
            if (!string.IsNullOrEmpty(proxyRaw))
            {
                if (!Uri.TryCreate(proxyRaw, UriKind.Absolute, out var proxyUri))
                    return EmptyError("Proxy tidak valid", 0, $"Alamat proxy tidak valid: {proxyRaw}");
                handler.Proxy = new WebProxy(proxyUri);
                handler.UseProxy = true;
            }

            using var client = new HttpClient(handler)
            {
                Timeout = TimeSpan.FromSeconds(Math.Clamp(req.TimeoutSecs <= 0 ? 60 : req.TimeoutSecs, 5, 300)),
            };

            using var msg = new HttpRequestMessage(new HttpMethod(req.Method.ToUpperInvariant()), uri);
            foreach (var h in req.Headers.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
                msg.Headers.TryAddWithoutValidation(ResolveVars(h.Key.Trim(), env), ResolveVars(h.Value, env));

            switch (req.AuthKind)
            {
                case "bearer" or "oauth2" when !string.IsNullOrEmpty(req.AuthToken):
                    msg.Headers.Authorization = new AuthenticationHeaderValue("Bearer", ResolveVars(req.AuthToken, env));
                    break;
                case "basic":
                    var raw = $"{ResolveVars(req.AuthUser, env)}:{ResolveVars(req.AuthPass, env)}";
                    msg.Headers.Authorization = new AuthenticationHeaderValue("Basic", Convert.ToBase64String(Encoding.UTF8.GetBytes(raw)));
                    break;
                case "apikey" when req.ApiKeyIn == "header" && !string.IsNullOrWhiteSpace(req.ApiKeyName):
                    msg.Headers.TryAddWithoutValidation(ResolveVars(req.ApiKeyName, env), ResolveVars(req.AuthToken, env));
                    break;
                case "jwt":
                    string jwt;
                    try { jwt = BuildJwt(req, env); }
                    catch (InvalidOperationException e) { return EmptyError("JWT tidak valid", sw.ElapsedMilliseconds, e.Message); }
                    msg.Headers.Remove("Authorization");
                    msg.Headers.TryAddWithoutValidation("Authorization", JwtHeaderValue(req, jwt));
                    break;
                case "cookie":
                    var cookie = ApiAuth.CookieHeader(ResolveVars(req.CookieValue, env));
                    if (cookie.Length > 0) msg.Headers.TryAddWithoutValidation("Cookie", cookie);
                    break;
            }

            if (req.BodyKind == "json" && !string.IsNullOrEmpty(req.BodyText))
                msg.Content = new StringContent(ResolveVars(req.BodyText, env), Encoding.UTF8, "application/json");
            else if (req.BodyKind == "graphql")
            {
                object? varsObj = null;
                var rawVars = ResolveVars(req.GraphqlVars.Trim(), env);
                if (!string.IsNullOrWhiteSpace(rawVars))
                {
                    try { varsObj = JsonSerializer.Deserialize<JsonElement>(rawVars); } catch { }
                }
                var gqlPayload = JsonSerializer.Serialize(new { query = ResolveVars(req.BodyText, env), variables = varsObj });
                msg.Content = new StringContent(gqlPayload, Encoding.UTF8, "application/json");
            }
            else if (req.BodyKind == "raw" && !string.IsNullOrEmpty(req.BodyText))
                msg.Content = new StringContent(ResolveVars(req.BodyText, env), Encoding.UTF8, "text/plain");
            else if (req.BodyKind == "form")
            {
                var pairs = req.FormFields.Where(f => f.Enabled && !string.IsNullOrWhiteSpace(f.Key))
                    .Select(f => new KeyValuePair<string, string>(ResolveVars(f.Key, env), ResolveVars(f.Value, env)));
                msg.Content = new FormUrlEncodedContent(pairs);
            }
            else if (req.BodyKind == "multipart")
            {
                var mp = new MultipartFormDataContent();
                foreach (var f in req.MultipartFields.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
                {
                    var fk = ResolveVars(f.Key, env);
                    var fv = ResolveVars(f.Value, env);
                    if (f.Kind == "file")
                    {
                        if (!File.Exists(fv))
                            return EmptyError("File tidak ditemukan", sw.ElapsedMilliseconds, $"File unggahan tidak ditemukan: {fv}");
                        var fileBytes = await File.ReadAllBytesAsync(fv, ct);
                        var content = new ByteArrayContent(fileBytes);
                        content.Headers.ContentType = new MediaTypeHeaderValue("application/octet-stream");
                        mp.Add(content, fk, Path.GetFileName(fv));
                    }
                    else
                    {
                        mp.Add(new StringContent(fv, Encoding.UTF8), fk);
                    }
                }
                msg.Content = mp;
            }
            else if (req.BodyKind == "binary")
            {
                var path = ResolveVars(req.BodyFile, env).Trim().Trim('"');
                if (path.Length == 0)
                    return EmptyError("Body biner kosong", sw.ElapsedMilliseconds, "Pilih berkas untuk body biner di tab Body");
                if (!File.Exists(path))
                    return EmptyError("File tidak ditemukan", sw.ElapsedMilliseconds, $"Berkas body biner tidak ditemukan: {path}");
                var bin = new ByteArrayContent(await File.ReadAllBytesAsync(path, ct));
                bin.Headers.ContentType = MediaTypeHeaderValue.Parse(ApiAuth.GuessContentType(path));
                msg.Content = bin;
            }

            // Header Content-Type tulisan pengguna milik konten (HttpRequestMessage.Headers menolaknya diam-diam):
            // pasang ke konten agar mis. application/xml pada body Raw benar-benar terkirim
            if (msg.Content != null && req.BodyKind != "multipart"
                && req.Headers.LastOrDefault(h => h.Enabled && h.Key.Trim().Equals("Content-Type", StringComparison.OrdinalIgnoreCase)) is { } userCt
                && ResolveVars(userCt.Value, env).Trim() is { Length: > 0 } ctv)
            {
                msg.Content.Headers.Remove("Content-Type");
                msg.Content.Headers.TryAddWithoutValidation("Content-Type", ctv);
            }

            using var resp = await client.SendAsync(msg, ct);
            var bytes = await resp.Content.ReadAsByteArrayAsync(ct);
            sw.Stop();
            var ctype = resp.Content.Headers.ContentType?.ToString() ?? "";
            var body = IsTextual(ctype) ? Encoding.UTF8.GetString(bytes) : $"[Data biner {bytes.LongLength:N0} byte · {ctype}]";
            var headers = new List<(string, string)>();
            foreach (var h in resp.Headers) headers.Add((h.Key, string.Join(", ", h.Value)));
            foreach (var h in resp.Content.Headers) headers.Add((h.Key, string.Join(", ", h.Value)));

            var cookies = new List<(string, string)>();
            try
            {
                foreach (Cookie c in _cookies.GetCookies(uri))
                    cookies.Add((c.Name, $"{c.Value}" + (string.IsNullOrEmpty(c.Domain) ? "" : $"  ({c.Domain}{c.Path})")));
            }
            catch { }

            var extracted = (int)resp.StatusCode is >= 200 and < 300
                ? ApplyExtractors(req, body, targetEnv)
                : [];
            var prelim = new ApiResponseResult((int)resp.StatusCode, resp.ReasonPhrase ?? "", sw.ElapsedMilliseconds, bytes.LongLength, body, bytes, ctype, headers, cookies, [], extracted);
            var tests = EvaluateAssertions(req, prelim, env);
            return prelim with { TestResults = tests };
        }
        catch (OperationCanceledException)
        {
            return EmptyError("Dibatalkan / Timeout", sw.ElapsedMilliseconds, "Permintaan dibatalkan atau melewati batas waktu");
        }
        catch (Exception e)
        {
            return EmptyError("Gagal", sw.ElapsedMilliseconds, e.InnerException?.Message ?? e.Message);
        }
        finally
        {
            clientCert?.Dispose();
        }
    }

    /// <summary>Sertifikat klien mTLS request (path & password boleh memakai {{variabel}}).</summary>
    internal static System.Security.Cryptography.X509Certificates.X509Certificate2 LoadClientCert(ApiRequestItem req, ApiEnvironment? env) =>
        ApiAuth.LoadClientCertificate(ResolveVars(req.ClientCertPath, env), ResolveVars(req.ClientKeyPath, env), ResolveVars(req.ClientCertPassword, env));

    /// <summary>Batas waktu cadangan di sisi UI: timeout request + 15 detik (penangkal proses jaringan yang macet sinkron).</summary>
    public static TimeSpan HardLimit(ApiRequestItem req) => TimeSpan.FromSeconds(Math.Clamp(req.TimeoutSecs <= 0 ? 60 : req.TimeoutSecs, 5, 300) + 15);

    /// <summary>
    /// Kirim di thread pool lalu tunggu dengan pembatalan & batas waktu cadangan. Pembatalan langsung memutus penantian
    /// walaupun proses jaringan di belakangnya masih tertahan (mis. deteksi proxy otomatis WPAD yang memblokir sinkron).
    /// </summary>
    public static async Task<ApiResponseResult> SendDetachedAsync(ApiRequestItem req, ApiEnvironment? env, CancellationToken ct, ApiRunContext? run = null)
    {
        var sw = Stopwatch.StartNew();
        try
        {
            return await Task.Run(() => SendAsync(req, env, ct, run), ct).WaitAsync(HardLimit(req), ct);
        }
        catch (OperationCanceledException)
        {
            return EmptyError("Dibatalkan", sw.ElapsedMilliseconds, "Permintaan dibatalkan");
        }
        catch (TimeoutException)
        {
            return EmptyError("Timeout", sw.ElapsedMilliseconds,
                "Tidak ada jawaban dalam batas waktu. Bila jaringan memakai proxy, isi alamat proxy di tab Opsi agar tidak bergantung pada deteksi proxy otomatis Windows.");
        }
    }

    private static ApiResponseResult EmptyError(string reason, long ms, string error) =>
        new(0, reason, ms, 0, "", [], "", [], [], [], [], error);

    public static bool IsTextual(string contentType)
    {
        if (string.IsNullOrWhiteSpace(contentType)) return true;
        var ct = contentType.ToLowerInvariant();
        return ct.Contains("json") || ct.Contains("text/") || ct.Contains("xml") || ct.Contains("javascript")
            || ct.Contains("html") || ct.Contains("urlencoded") || ct.Contains("graphql") || ct.Contains("yaml");
    }

    public static bool IsImage(string contentType) => contentType.StartsWith("image/", StringComparison.OrdinalIgnoreCase);
    public static bool IsHtml(string contentType) => contentType.Contains("text/html", StringComparison.OrdinalIgnoreCase);

    /// <summary>Ambil nilai dari JSON menggunakan path titik/indeks sederhana (mis. `data.token`, `items[0].id`).</summary>
    public static bool TryExtractJsonPath(string json, string path, out string value)
    {
        value = "";
        if (string.IsNullOrWhiteSpace(json) || string.IsNullOrWhiteSpace(path)) return false;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var cur = doc.RootElement;
            var clean = path.Trim().TrimStart('$', '.');
            foreach (var seg in clean.Split('.', StringSplitOptions.RemoveEmptyEntries))
            {
                var idxM = Regex.Match(seg, @"^([^\[\]]*)\[(\d+)\]$");
                if (idxM.Success)
                {
                    var prop = idxM.Groups[1].Value;
                    var idx = int.Parse(idxM.Groups[2].Value);
                    if (!string.IsNullOrEmpty(prop))
                    {
                        if (cur.ValueKind != JsonValueKind.Object || !cur.TryGetProperty(prop, out cur)) return false;
                    }
                    if (cur.ValueKind != JsonValueKind.Array || idx < 0 || idx >= cur.GetArrayLength()) return false;
                    cur = cur[idx];
                }
                else
                {
                    if (cur.ValueKind != JsonValueKind.Object || !cur.TryGetProperty(seg, out cur)) return false;
                }
            }
            value = cur.ValueKind switch
            {
                JsonValueKind.String => cur.GetString() ?? "",
                JsonValueKind.Null or JsonValueKind.Undefined => "",
                _ => cur.GetRawText(),
            };
            return true;
        }
        catch { return false; }
    }

    public static List<(string VarName, string Value)> ApplyExtractors(ApiRequestItem req, string body, ApiEnvironment? env)
    {
        var applied = new List<(string, string)>();
        if (env == null || req.Extractors.Count == 0) return applied;
        foreach (var ex in req.Extractors.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.JsonPath) && !string.IsNullOrWhiteSpace(x.VarName)))
        {
            if (!TryExtractJsonPath(body, ex.JsonPath, out var val)) continue;
            var name = ex.VarName.Trim();
            var existing = env.Variables.FirstOrDefault(v => v.Key == name);
            if (existing != null) { existing.Value = val; existing.Enabled = true; }
            else env.Variables.Add(new ApiKv { Key = name, Value = val, Enabled = true });
            applied.Add((name, val));
        }
        return applied;
    }

    public static List<ApiAssertionResult> EvaluateAssertions(ApiRequestItem req, ApiResponseResult resp, ApiEnvironment? env)
    {
        var list = new List<ApiAssertionResult>();
        foreach (var a in req.Assertions.Where(x => x.Enabled))
        {
            var exp = ResolveVars(a.Expected, env);
            switch (a.Kind)
            {
                case "status":
                    var okSt = int.TryParse(exp.Trim(), out var want) && resp.StatusCode == want;
                    list.Add(new ApiAssertionResult($"Status == {exp}", okSt, okSt ? $"HTTP {resp.StatusCode}" : $"Dapat HTTP {resp.StatusCode}, harap {exp}"));
                    break;
                case "contains":
                    var okC = resp.Body.Contains(exp, StringComparison.OrdinalIgnoreCase);
                    list.Add(new ApiAssertionResult($"Body memuat \"{exp}\"", okC, okC ? "Ditemukan" : "Teks tidak ditemukan di body"));
                    break;
                case "json_exists":
                    var okE = TryExtractJsonPath(resp.Body, a.Target, out var ev);
                    list.Add(new ApiAssertionResult($"JSON ada: {a.Target}", okE, okE ? $"Nilai: {(ev.Length > 60 ? ev[..60] + "…" : ev)}" : $"Path '{a.Target}' tidak ditemukan"));
                    break;
                case "json_eq":
                    var found = TryExtractJsonPath(resp.Body, a.Target, out var actual);
                    var okEq = found && string.Equals(actual, exp, StringComparison.Ordinal);
                    list.Add(new ApiAssertionResult($"JSON {a.Target} == {exp}", okEq, found ? $"Nilai aktual: {actual}" : $"Path '{a.Target}' tidak ditemukan"));
                    break;
            }
        }
        return list;
    }

    public static string PrettyJson(string raw)
    {
        try
        {
            // Sebagian server mengirim BOM UTF-8 di awal body; JsonDocument menolaknya
            using var doc = JsonDocument.Parse(raw.TrimStart('﻿'));
            return JsonSerializer.Serialize(doc.RootElement, JsonOpts);
        }
        catch { return raw; }
    }

    // ---------------------------------------------------------------- Impor & Ekspor Postman v2.1 & OpenAPI 3.0

    /// <summary>
    /// Ekspor ke Postman Collection v2.1. Subfolder (path `Collection` di bawah <paramref name="collectionName"/>) menjadi
    /// folder Postman bertingkat; nama koleksi Postman = segmen terakhir path folder yang diekspor.
    /// </summary>
    public static string ExportPostmanV21(string collectionName, IEnumerable<ApiRequestItem> requests, bool stripSecrets = false)
    {
        var entries = requests.Select(r => (Rel: ApiFolders.Relative(r.Collection, collectionName), Req: stripSecrets ? StripSecrets(r) : r)).ToList();
        List<object> Level(List<(string[] Rel, ApiRequestItem Req)> list, int depth)
        {
            var result = new List<object>();
            var folders = new List<(string Name, List<(string[] Rel, ApiRequestItem Req)> Items)>();
            foreach (var e in list)
            {
                if (e.Rel.Length <= depth) { result.Add(PostmanItem(e.Req)); continue; }
                var name = e.Rel[depth];
                var idx = folders.FindIndex(f => f.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
                if (idx < 0)
                {
                    folders.Add((name, []));
                    result.Add(name); // penanda posisi folder, diganti di bawah
                    idx = folders.Count - 1;
                }
                folders[idx].Items.Add(e);
            }
            for (int i = 0; i < result.Count; i++)
                if (result[i] is string fname)
                {
                    var f = folders.First(x => x.Name == fname);
                    result[i] = new { name = f.Name, item = Level(f.Items, depth + 1) };
                }
            return result;
        }
        var doc = new
        {
            info = new
            {
                name = string.IsNullOrWhiteSpace(collectionName) ? "GoShell Collection" : ApiFolders.Leaf(collectionName),
                schema = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
            },
            item = Level(entries, 0),
        };
        return JsonSerializer.Serialize(doc, JsonOpts);
    }

    private static object PostmanItem(ApiRequestItem r)
    {
        {
            object? body = r.BodyKind switch
            {
                "json" => new { mode = "raw", raw = r.BodyText, options = new { raw = new { language = "json" } } },
                "raw" => new { mode = "raw", raw = r.BodyText },
                "form" => new { mode = "urlencoded", urlencoded = r.FormFields.Select(f => new { key = f.Key, value = f.Value, disabled = !f.Enabled }).ToList() },
                "multipart" => new { mode = "formdata", formdata = r.MultipartFields.Select(f => new { key = f.Key, value = f.Kind == "text" ? f.Value : "", src = f.Kind == "file" ? f.Value : "", type = f.Kind, disabled = !f.Enabled }).ToList() },
                "binary" => new { mode = "file", file = new { src = r.BodyFile } },
                _ => null,
            };
            object? auth = r.AuthKind switch
            {
                "bearer" => new { type = "bearer", bearer = new[] { new { key = "token", value = r.AuthToken, type = "string" } } },
                "basic" => new { type = "basic", basic = new[] { new { key = "username", value = r.AuthUser, type = "string" }, new { key = "password", value = r.AuthPass, type = "string" } } },
                "apikey" => new { type = "apikey", apikey = new[] { new { key = "key", value = r.ApiKeyName, type = "string" }, new { key = "value", value = r.AuthToken, type = "string" }, new { key = "in", value = r.ApiKeyIn, type = "string" } } },
                "digest" => new { type = "digest", digest = PmFields(("username", r.AuthUser), ("password", r.AuthPass)) },
                "ntlm" => new { type = "ntlm", ntlm = PmFields(("username", r.AuthUser), ("password", r.AuthPass)) },
                "jwt" => new
                {
                    type = "jwt",
                    jwt = PmFields(("algorithm", r.JwtAlgorithm), ("secret", r.JwtSecret), ("isSecretBase64Encoded", r.JwtSecretBase64),
                        ("payload", r.JwtPayload), ("addTokenTo", "header"), ("headerPrefix", r.JwtHeaderPrefix), ("privateKey", r.JwtAlgorithm.StartsWith("HS") ? "" : r.JwtSecret)),
                },
                "oauth2" => new
                {
                    type = "oauth2",
                    oauth2 = PmFields(("accessToken", r.AuthToken), ("tokenType", "Bearer"), ("addTokenTo", "header"),
                        ("grant_type", r.OAuthGrant switch { "password" => "password_credentials", "authorization_code" => r.OAuthUsePkce ? "authorization_code_with_pkce" : "authorization_code", _ => "client_credentials" }),
                        ("accessTokenUrl", r.OAuthTokenUrl), ("authUrl", r.OAuthAuthUrl), ("redirect_uri", r.OAuthRedirectUri), ("clientId", r.OAuthClientId),
                        ("clientSecret", r.OAuthClientSecret), ("scope", r.OAuthScope), ("username", r.OAuthGrant == "password" ? r.AuthUser : ""),
                        ("password", r.OAuthGrant == "password" ? r.AuthPass : "")),
                },
                _ => null,
            };
            // Postman tidak punya jenis auth Cookie: ekspor sebagai header Cookie biasa
            var headers = r.Headers.Select(h => new { key = h.Key, value = h.Value, disabled = !h.Enabled }).ToList();
            if (r.AuthKind == "cookie" && ApiAuth.CookieHeader(r.CookieValue) is { Length: > 0 } ck && !r.Headers.Any(h => h.Key.Equals("Cookie", StringComparison.OrdinalIgnoreCase)))
                headers.Add(new { key = "Cookie", value = ck, disabled = false });
            var item = new Dictionary<string, object?>
            {
                ["name"] = r.Name,
                ["request"] = new
                {
                    method = r.Method,
                    header = headers,
                    url = new
                    {
                        raw = r.Url,
                        query = r.Params.Select(p => new { key = p.Key, value = p.Value, disabled = !p.Enabled }).ToList(),
                    },
                    body,
                    auth,
                },
            };
            var events = new List<object>();
            if (!string.IsNullOrWhiteSpace(r.PreRequestScript)) events.Add(PostmanEvent("prerequest", r.PreRequestScript));
            if (!string.IsNullOrWhiteSpace(r.TestScript)) events.Add(PostmanEvent("test", r.TestScript));
            if (events.Count > 0) item["event"] = events;
            return item;
        }
    }

    private static object PostmanEvent(string listen, string script) => new
    {
        listen,
        script = new { type = "text/javascript", exec = script.Replace("\r\n", "\n").Split('\n') },
    };

    /// <summary>Script Postman (`event[].script.exec`, array baris atau string) untuk satu jenis event.</summary>
    private static string ReadPostmanScript(JsonElement el, string listen)
    {
        if (!el.TryGetProperty("event", out var evs) || evs.ValueKind != JsonValueKind.Array) return "";
        var parts = new List<string>();
        foreach (var ev in evs.EnumerateArray())
        {
            if (!(ev.TryGetProperty("listen", out var l) && l.GetString() == listen)) continue;
            if (ev.TryGetProperty("disabled", out var d) && d.ValueKind == JsonValueKind.True) continue;
            if (!ev.TryGetProperty("script", out var sc) || !sc.TryGetProperty("exec", out var ex)) continue;
            var text = ex.ValueKind == JsonValueKind.Array
                ? string.Join("\n", ex.EnumerateArray().Select(x => x.ValueKind == JsonValueKind.String ? x.GetString() : ""))
                : ex.ValueKind == JsonValueKind.String ? ex.GetString() ?? "" : "";
            if (!string.IsNullOrWhiteSpace(text)) parts.Add(text);
        }
        return string.Join("\n", parts);
    }

    /// <summary>Gabung script warisan (koleksi → folder) dengan script request, urutan sama seperti Postman menjalankannya.</summary>
    private static string ChainScripts(string inherited, string own, string label)
    {
        if (string.IsNullOrWhiteSpace(inherited)) return own;
        if (string.IsNullOrWhiteSpace(own)) return inherited;
        return inherited + $"\n\n// ---- {label} ----\n" + own;
    }

    /// <summary>Impor berkas koleksi: Postman v2.1, OpenAPI 3.x / Swagger 2.0 (JSON atau YAML), HAR, bundle Team, atau JSON GoShell.</summary>
    public static (List<ApiRequestItem> Requests, string SourceKind) ImportCollectionJson(string json)
    {
        var isYaml = !json.TrimStart('\uFEFF', ' ', '\t', '\r', '\n').StartsWith('{') && !json.TrimStart('\uFEFF', ' ', '\t', '\r', '\n').StartsWith('[');
        json = ApiImporters.NormalizeToJson(json);
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("goshell_team_api", out _) && root.TryGetProperty("collections", out var cols) && cols.ValueKind == JsonValueKind.Array)
        {
            var merged = new List<ApiRequestItem>();
            foreach (var c in cols.EnumerateArray())
            {
                if (c.TryGetProperty("postmanJson", out var pj) && pj.ValueKind == JsonValueKind.String && pj.GetString() is { } s)
                {
                    try { merged.AddRange(ImportCollectionJson(s).Requests); } catch { }
                }
            }
            return (merged, "Team Bundle");
        }
        if (root.ValueKind == JsonValueKind.Object && (root.TryGetProperty("openapi", out _) || root.TryGetProperty("swagger", out _)))
            return (ApiImporters.ImportOpenApi(root), (root.TryGetProperty("swagger", out _) ? "Swagger 2.0" : "OpenAPI") + (isYaml ? " YAML" : ""));
        if (ApiImporters.IsHar(root))
            return (ApiImporters.ImportHar(root), "HAR");
        if (root.ValueKind != JsonValueKind.Object && root.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException("Format berkas tidak dikenali.");
        if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("item", out _))
            return (ImportPostman(root), "Postman v2.1");
        if (root.ValueKind == JsonValueKind.Array)
        {
            var direct = JsonSerializer.Deserialize<List<ApiRequestItem>>(json);
            if (direct != null) return (direct, "GoShell JSON");
        }
        throw new InvalidOperationException("Format berkas tidak dikenali (mendukung Postman Collection v2.1, OpenAPI 3.x / Swagger 2.0 JSON/YAML, dan HAR).");
    }

    public static string BuildJwt(ApiRequestItem req, ApiEnvironment? env) =>
        ApiAuth.SignJwt(req.JwtAlgorithm, ResolveVars(req.JwtSecret, env), req.JwtSecretBase64, ResolveVars(req.JwtPayload, env), req.JwtAddIat, req.JwtExpSecs);

    private static string JwtHeaderValue(ApiRequestItem req, string jwt) =>
        string.IsNullOrWhiteSpace(req.JwtHeaderPrefix) ? jwt : $"{req.JwtHeaderPrefix.Trim()} {jwt}";

    /// <summary>
    /// Ambil Access Token OAuth 2.0 sesuai <see cref="ApiRequestItem.OAuthGrant"/>: client_credentials, password
    /// (memakai AuthUser/AuthPass), atau authorization_code (+ PKCE) lewat browser dengan redirect loopback.
    /// Hasil (access token, refresh token, waktu kedaluwarsa) disimpan ke request.
    /// </summary>
    public static async Task FetchOAuth2TokenAsync(ApiRequestItem req, ApiEnvironment? env, CancellationToken ct)
    {
        var tokenUrl = ResolveVars(req.OAuthTokenUrl.Trim(), env);
        if (!Uri.TryCreate(tokenUrl, UriKind.Absolute, out var uri) || (uri.Scheme != "http" && uri.Scheme != "https"))
            throw new InvalidOperationException("Token URL OAuth 2.0 tidak valid");
        var form = new List<KeyValuePair<string, string>>();
        var scope = ResolveVars(req.OAuthScope.Trim(), env);
        switch (req.OAuthGrant)
        {
            case "password":
                form.Add(new("grant_type", "password"));
                form.Add(new("username", ResolveVars(req.AuthUser, env)));
                form.Add(new("password", ResolveVars(req.AuthPass, env)));
                if (scope.Length > 0) form.Add(new("scope", scope));
                break;
            case "authorization_code":
                var (code, redirect, verifier) = await AuthorizeInBrowserAsync(req, env, ct);
                form.Add(new("grant_type", "authorization_code"));
                form.Add(new("code", code));
                form.Add(new("redirect_uri", redirect));
                if (verifier != null) form.Add(new("code_verifier", verifier));
                break;
            default:
                form.Add(new("grant_type", "client_credentials"));
                if (scope.Length > 0) form.Add(new("scope", scope));
                break;
        }
        AddClientAuth(form, req, env);
        ApplyToken(req, await PostTokenAsync(req, uri, form, ct));
    }

    /// <summary>Perbarui token memakai refresh token bila token kedaluwarsa (atau <paramref name="force"/>). True bila diperbarui.</summary>
    public static async Task<bool> RefreshOAuth2IfNeededAsync(ApiRequestItem req, ApiEnvironment? env, CancellationToken ct, bool force = false)
    {
        if (string.IsNullOrWhiteSpace(req.OAuthRefreshToken)) return false;
        if (!force && !ApiAuth.IsExpiring(req.OAuthExpiresAtMs)) return false;
        var tokenUrl = ResolveVars(req.OAuthTokenUrl.Trim(), env);
        if (!Uri.TryCreate(tokenUrl, UriKind.Absolute, out var uri)) throw new InvalidOperationException("Token URL OAuth 2.0 tidak valid");
        var form = new List<KeyValuePair<string, string>>
        {
            new("grant_type", "refresh_token"),
            new("refresh_token", ResolveVars(req.OAuthRefreshToken, env)),
        };
        AddClientAuth(form, req, env);
        ApplyToken(req, await PostTokenAsync(req, uri, form, ct));
        return true;
    }

    private static void AddClientAuth(List<KeyValuePair<string, string>> form, ApiRequestItem req, ApiEnvironment? env)
    {
        var id = ResolveVars(req.OAuthClientId, env);
        var secret = ResolveVars(req.OAuthClientSecret, env);
        if (id.Length > 0) form.Add(new("client_id", id));
        if (secret.Length > 0) form.Add(new("client_secret", secret));
    }

    private static void ApplyToken(ApiRequestItem req, ApiAuth.TokenResult t)
    {
        req.AuthToken = t.AccessToken;
        if (!string.IsNullOrEmpty(t.RefreshToken)) req.OAuthRefreshToken = t.RefreshToken;
        req.OAuthExpiresAtMs = t.ExpiresAtMs;
    }

    private static async Task<ApiAuth.TokenResult> PostTokenAsync(ApiRequestItem req, Uri tokenUri, List<KeyValuePair<string, string>> form, CancellationToken ct)
    {
        using var handler = new SocketsHttpHandler();
        if (req.AllowInsecureSsl)
            handler.SslOptions = new System.Net.Security.SslClientAuthenticationOptions { RemoteCertificateValidationCallback = (_, _, _, _) => true };
        using var http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(30) };
        using var msg = new HttpRequestMessage(HttpMethod.Post, tokenUri) { Content = new FormUrlEncodedContent(form) };
        msg.Headers.Accept.ParseAdd("application/json");
        using var resp = await http.SendAsync(msg, ct);
        var body = await resp.Content.ReadAsStringAsync(ct);
        return ApiAuth.ParseTokenResponse((int)resp.StatusCode, body);
    }

    /// <summary>
    /// Alur authorization_code: buka halaman login di browser, tangkap redirect di listener loopback lokal (RFC 8252),
    /// verifikasi <c>state</c>, lalu kembalikan kode otorisasi. Batas waktu 5 menit.
    /// </summary>
    private static async Task<(string Code, string Redirect, string? Verifier)> AuthorizeInBrowserAsync(ApiRequestItem req, ApiEnvironment? env, CancellationToken ct)
    {
        var authUrl = ResolveVars(req.OAuthAuthUrl.Trim(), env);
        if (!Uri.TryCreate(authUrl, UriKind.Absolute, out var au) || (au.Scheme != "https" && au.Scheme != "http"))
            throw new InvalidOperationException("Auth URL OAuth 2.0 tidak valid");
        System.Net.Sockets.TcpListener listener;
        string redirect;
        var custom = ResolveVars(req.OAuthRedirectUri.Trim(), env);
        if (custom.Length == 0)
        {
            listener = new System.Net.Sockets.TcpListener(IPAddress.Loopback, 0);
            listener.Start();
            redirect = $"http://127.0.0.1:{((IPEndPoint)listener.LocalEndpoint).Port}/callback";
        }
        else
        {
            if (!ApiAuth.TryParseLoopbackRedirect(custom, out var ru))
                throw new InvalidOperationException("Redirect URI harus http://127.0.0.1:<port>/… atau http://localhost:<port>/… agar bisa ditangkap GoShell");
            var ip = ru.Host.Equals("localhost", StringComparison.OrdinalIgnoreCase) ? IPAddress.Loopback : IPAddress.Parse(ru.Host.Trim('[', ']'));
            listener = new System.Net.Sockets.TcpListener(ip, ru.Port);
            try { listener.Start(); }
            catch (System.Net.Sockets.SocketException) { throw new InvalidOperationException($"Port {ru.Port} sedang dipakai aplikasi lain"); }
            redirect = custom;
        }
        try
        {
            var (verifier, challenge) = req.OAuthUsePkce ? ApiAuth.CreatePkce() : (null, null);
            var state = ApiAuth.B64Url(System.Security.Cryptography.RandomNumberGenerator.GetBytes(16));
            Ui.Open(ApiAuth.BuildAuthorizeUrl(authUrl, ResolveVars(req.OAuthClientId, env), redirect, ResolveVars(req.OAuthScope, env), state, challenge));
            using var cts = CancellationTokenSource.CreateLinkedTokenSource(ct);
            cts.CancelAfter(TimeSpan.FromMinutes(5));
            Dictionary<string, string> query;
            try { query = await GoogleAuth.WaitForRedirect(listener, state, cts.Token, "Login OAuth selesai"); }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested) { throw new InvalidOperationException("Login di browser tidak selesai dalam 5 menit"); }
            if (query.TryGetValue("error", out var err))
                throw new InvalidOperationException(query.TryGetValue("error_description", out var d) ? $"{err}: {d}" : err);
            if (!query.TryGetValue("code", out var code) || code.Length == 0) throw new InvalidOperationException("Kode otorisasi tidak diterima");
            App.Window?.BringToFront();
            return (code, redirect, verifier);
        }
        finally { listener.Stop(); }
    }

    // ---------------------------------------------------------------- Postman Environment (.postman_environment.json) & Multi-Koleksi Team

    public static string ExportPostmanEnv(ApiEnvironment env, bool stripSecrets = false)
    {
        var doc = new
        {
            id = env.Id,
            name = env.Name,
            values = env.Variables.Select(v => new
            {
                key = v.Key,
                value = stripSecrets && v.IsSecret ? "" : v.Value,
                type = v.IsSecret ? "secret" : "default",
                enabled = v.Enabled,
            }).ToList(),
            _postman_variable_scope = "environment",
        };
        return JsonSerializer.Serialize(doc, JsonOpts);
    }

    public static ApiEnvironment ImportPostmanEnv(string json)
    {
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        var env = new ApiEnvironment
        {
            Name = root.TryGetProperty("name", out var n) ? n.GetString() ?? "Impor Env" : "Impor Env",
        };
        if (root.TryGetProperty("values", out var arr) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (var el in arr.EnumerateArray())
            {
                env.Variables.Add(new ApiKv
                {
                    Key = el.TryGetProperty("key", out var k) ? k.GetString() ?? "" : "",
                    Value = el.TryGetProperty("value", out var v) ? v.GetString() ?? "" : "",
                    IsSecret = el.TryGetProperty("type", out var t) && t.GetString() == "secret",
                    Enabled = !(el.TryGetProperty("enabled", out var en) && en.ValueKind == JsonValueKind.False),
                });
            }
        }
        return env;
    }

    public sealed record SharedApiCollectionEntry(string Name, bool StripSecrets, string PostmanJson);

    public static List<SharedApiCollectionEntry> ParseTeamApiCollections(string? rawJson)
    {
        var list = new List<SharedApiCollectionEntry>();
        if (string.IsNullOrWhiteSpace(rawJson)) return list;
        try
        {
            using var doc = JsonDocument.Parse(rawJson);
            var root = doc.RootElement;
            if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("goshell_team_api", out _) && root.TryGetProperty("collections", out var cols) && cols.ValueKind == JsonValueKind.Array)
            {
                foreach (var c in cols.EnumerateArray())
                {
                    var nm = c.TryGetProperty("name", out var n) ? n.GetString() ?? "Umum" : "Umum";
                    var st = c.TryGetProperty("stripSecrets", out var s) && s.ValueKind == JsonValueKind.True;
                    var pj = c.TryGetProperty("postmanJson", out var p) ? p.GetString() ?? "" : "";
                    if (!string.IsNullOrEmpty(pj)) list.Add(new SharedApiCollectionEntry(nm, st, pj));
                }
                return list;
            }
            // Kompatibilitas mundur format koleksi tunggal v0.3.1
            if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("item", out _))
            {
                var nm = root.TryGetProperty("info", out var info) && info.TryGetProperty("name", out var n) ? n.GetString() ?? "Umum" : "Umum";
                list.Add(new SharedApiCollectionEntry(nm, false, rawJson));
            }
        }
        catch { }
        return list;
    }

    public static string? BuildTeamApiCollectionsJson(IEnumerable<SharedApiCollectionEntry> entries)
    {
        var arr = entries.ToList();
        if (arr.Count == 0) return null;
        return JsonSerializer.Serialize(new
        {
            goshell_team_api = 2,
            collections = arr.Select(e => new { name = e.Name, stripSecrets = e.StripSecrets, postmanJson = e.PostmanJson }).ToList(),
        });
    }

    private static List<ApiRequestItem> ImportPostman(JsonElement root)
    {
        var colName = root.TryGetProperty("info", out var info) && info.TryGetProperty("name", out var n) ? n.GetString() ?? "Impor Postman" : "Impor Postman";
        var list = new List<ApiRequestItem>();
        // Auth folder/koleksi Postman diwariskan ke request yang tidak punya auth sendiri (atau bertipe "inherit")
        static JsonElement? AuthOf(JsonElement el) =>
            el.TryGetProperty("auth", out var a) && a.ValueKind == JsonValueKind.Object
            && !(a.TryGetProperty("type", out var t) && t.GetString() == "inherit") ? a : null;
        void Walk(JsonElement arr, string prefix, JsonElement? inheritedAuth, string preInherited, string testInherited)
        {
            if (arr.ValueKind != JsonValueKind.Array) return;
            foreach (var it in arr.EnumerateArray())
            {
                var name = it.TryGetProperty("name", out var nm) ? nm.GetString() ?? "Request" : "Request";
                if (it.TryGetProperty("item", out var sub) && sub.ValueKind == JsonValueKind.Array)
                {
                    Walk(sub, $"{prefix} / {name}", AuthOf(it) ?? inheritedAuth,
                        ChainScripts(preInherited, ReadPostmanScript(it, "prerequest"), $"folder {name}"),
                        ChainScripts(testInherited, ReadPostmanScript(it, "test"), $"folder {name}"));
                    continue;
                }
                if (!it.TryGetProperty("request", out var reqEl) || reqEl.ValueKind != JsonValueKind.Object) continue;
                var req = new ApiRequestItem
                {
                    Name = name,
                    Collection = prefix,
                    PreRequestScript = ChainScripts(preInherited, ReadPostmanScript(it, "prerequest"), "request"),
                    TestScript = ChainScripts(testInherited, ReadPostmanScript(it, "test"), "request"),
                    Method = reqEl.TryGetProperty("method", out var m) ? (m.GetString() ?? "GET").ToUpperInvariant() : "GET",
                };
                if (reqEl.TryGetProperty("url", out var urlEl))
                {
                    if (urlEl.ValueKind == JsonValueKind.String) req.Url = urlEl.GetString() ?? "";
                    else if (urlEl.ValueKind == JsonValueKind.Object)
                    {
                        if (urlEl.TryGetProperty("raw", out var rawU)) req.Url = rawU.GetString() ?? "";
                        if (urlEl.TryGetProperty("query", out var qArr) && qArr.ValueKind == JsonValueKind.Array)
                        {
                            foreach (var q in qArr.EnumerateArray())
                                req.Params.Add(new ApiKv
                                {
                                    Key = q.TryGetProperty("key", out var k) ? k.GetString() ?? "" : "",
                                    Value = q.TryGetProperty("value", out var v) ? v.GetString() ?? "" : "",
                                    Enabled = !(q.TryGetProperty("disabled", out var dis) && dis.ValueKind == JsonValueKind.True),
                                });
                            // Bersihkan query string dari raw URL bila sudah dipisah ke Params agar tidak dobel
                            var qIdx = req.Url.IndexOf('?');
                            if (qIdx > 0 && req.Params.Count > 0) req.Url = req.Url[..qIdx];
                        }
                    }
                }
                if (reqEl.TryGetProperty("header", out var hArr) && hArr.ValueKind == JsonValueKind.Array)
                {
                    foreach (var h in hArr.EnumerateArray())
                        req.Headers.Add(new ApiKv
                        {
                            Key = h.TryGetProperty("key", out var k) ? k.GetString() ?? "" : "",
                            Value = h.TryGetProperty("value", out var v) ? v.GetString() ?? "" : "",
                            Enabled = !(h.TryGetProperty("disabled", out var dis) && dis.ValueKind == JsonValueKind.True),
                        });
                }
                if (reqEl.TryGetProperty("body", out var bEl) && bEl.ValueKind == JsonValueKind.Object)
                {
                    var mode = bEl.TryGetProperty("mode", out var bm) ? bm.GetString() ?? "" : "";
                    if (mode == "raw" && bEl.TryGetProperty("raw", out var br))
                    {
                        req.BodyText = br.GetString() ?? "";
                        req.BodyKind = req.BodyText.TrimStart().StartsWith('{') || req.BodyText.TrimStart().StartsWith('[') ? "json" : "raw";
                    }
                    else if (mode == "file")
                    {
                        // KEAMANAN: path berkas lokal (`file.src`) dari koleksi luar tidak disalin — pengguna memilih berkas sendiri
                        req.BodyKind = "binary";
                        req.BodyFile = "";
                    }
                    else if (mode == "urlencoded" && bEl.TryGetProperty("urlencoded", out var bf) && bf.ValueKind == JsonValueKind.Array)
                    {
                        req.BodyKind = "form";
                        foreach (var f in bf.EnumerateArray())
                            req.FormFields.Add(new ApiKv
                            {
                                Key = f.TryGetProperty("key", out var k) ? k.GetString() ?? "" : "",
                                Value = f.TryGetProperty("value", out var v) ? v.GetString() ?? "" : "",
                                Enabled = !(f.TryGetProperty("disabled", out var dis) && dis.ValueKind == JsonValueKind.True),
                            });
                    }
                    else if (mode == "formdata" && bEl.TryGetProperty("formdata", out var bmArr) && bmArr.ValueKind == JsonValueKind.Array)
                    {
                        req.BodyKind = "multipart";
                        foreach (var f in bmArr.EnumerateArray())
                        {
                            var kind = f.TryGetProperty("type", out var t) && t.GetString() == "file" ? "file" : "text";
                            // KEAMANAN: Jangan pernah menyalin path file lokal (`src`) dari koleksi impor pihak luar!
                            // Mencegah koleksi jahat mencuri file lokal saat pengguna menekan Kirim / Run Collection.
                            var val = kind == "file"
                                ? ""
                                : (f.TryGetProperty("value", out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "");
                            req.MultipartFields.Add(new ApiMultipartField
                            {
                                Key = f.TryGetProperty("key", out var k) ? k.GetString() ?? "" : "",
                                Kind = kind,
                                Value = val,
                                Enabled = !(f.TryGetProperty("disabled", out var dis) && dis.ValueKind == JsonValueKind.True),
                            });
                        }
                    }
                }
                if ((AuthOf(reqEl) ?? inheritedAuth) is { } aEl)
                {
                    var at = aEl.TryGetProperty("type", out var t) ? t.GetString() ?? "none" : "none";
                    if (at == "bearer" && aEl.TryGetProperty("bearer", out var ba))
                    {
                        req.AuthKind = "bearer";
                        req.AuthToken = ReadPostmanAuthField(ba, "token");
                    }
                    else if (at == "basic" && aEl.TryGetProperty("basic", out var bs))
                    {
                        req.AuthKind = "basic";
                        req.AuthUser = ReadPostmanAuthField(bs, "username");
                        req.AuthPass = ReadPostmanAuthField(bs, "password");
                    }
                    else if (at == "apikey" && aEl.TryGetProperty("apikey", out var ak))
                    {
                        req.AuthKind = "apikey";
                        req.ApiKeyName = ReadPostmanAuthField(ak, "key");
                        req.AuthToken = ReadPostmanAuthField(ak, "value");
                        var loc = ReadPostmanAuthField(ak, "in");
                        req.ApiKeyIn = loc == "query" ? "query" : "header";
                    }
                    else if (at is "digest" or "ntlm" && aEl.TryGetProperty(at, out var dg))
                    {
                        req.AuthKind = at;
                        req.AuthUser = ReadPostmanAuthField(dg, "username");
                        req.AuthPass = ReadPostmanAuthField(dg, "password");
                    }
                    else if (at == "jwt" && aEl.TryGetProperty("jwt", out var jw))
                    {
                        req.AuthKind = "jwt";
                        var alg = ReadPostmanAuthField(jw, "algorithm").ToUpperInvariant();
                        req.JwtAlgorithm = ApiAuth.JwtAlgorithms.Contains(alg) ? alg : "HS256";
                        req.JwtSecret = req.JwtAlgorithm.StartsWith("HS") ? ReadPostmanAuthField(jw, "secret") : ReadPostmanAuthField(jw, "privateKey");
                        req.JwtSecretBase64 = ReadPostmanAuthField(jw, "isSecretBase64Encoded") == "true";
                        var pl = ReadPostmanAuthField(jw, "payload");
                        if (pl.Length > 0) req.JwtPayload = pl;
                        var jwtPrefix = ReadPostmanAuthField(jw, "headerPrefix");
                        req.JwtHeaderPrefix = jwtPrefix.Length > 0 ? jwtPrefix : "Bearer";
                        req.JwtAddIat = false; // payload Postman sudah lengkap; jangan menambah klaim diam-diam
                        req.JwtExpSecs = 0;
                    }
                    else if (at == "oauth2" && aEl.TryGetProperty("oauth2", out var o2))
                    {
                        req.AuthKind = "oauth2";
                        req.AuthToken = ReadPostmanAuthField(o2, "accessToken");
                        req.OAuthTokenUrl = ReadPostmanAuthField(o2, "accessTokenUrl");
                        req.OAuthAuthUrl = ReadPostmanAuthField(o2, "authUrl");
                        req.OAuthRedirectUri = ReadPostmanAuthField(o2, "redirect_uri");
                        req.OAuthClientId = ReadPostmanAuthField(o2, "clientId");
                        req.OAuthClientSecret = ReadPostmanAuthField(o2, "clientSecret");
                        req.OAuthScope = ReadPostmanAuthField(o2, "scope");
                        var g = ReadPostmanAuthField(o2, "grant_type");
                        req.OAuthGrant = g switch { "password_credentials" => "password", "authorization_code" or "authorization_code_with_pkce" or "implicit" => "authorization_code", _ => "client_credentials" };
                        req.OAuthUsePkce = g != "authorization_code";
                        if (req.OAuthGrant == "password")
                        {
                            req.AuthUser = ReadPostmanAuthField(o2, "username");
                            req.AuthPass = ReadPostmanAuthField(o2, "password");
                        }
                    }
                }
                list.Add(req);
            }
        }
        Walk(root.GetProperty("item"), colName, AuthOf(root),
            ChainScripts("", ReadPostmanScript(root, "prerequest"), "koleksi"), ChainScripts("", ReadPostmanScript(root, "test"), "koleksi"));
        return list;
    }

    private static List<object> PmFields(params (string Key, object Value)[] fields) =>
        fields.Select(f => (object)new { key = f.Key, value = f.Value, type = f.Value is bool ? "boolean" : "string" }).ToList();

    private static string ReadPostmanAuthField(JsonElement arr, string key)
    {
        if (arr.ValueKind != JsonValueKind.Array) return "";
        foreach (var el in arr.EnumerateArray())
            if (el.TryGetProperty("key", out var k) && k.GetString() == key && el.TryGetProperty("value", out var v))
                return v.ValueKind switch
                {
                    JsonValueKind.String => v.GetString() ?? "",
                    JsonValueKind.True => "true",
                    JsonValueKind.False => "false",
                    JsonValueKind.Null or JsonValueKind.Undefined => "",
                    _ => v.GetRawText(),
                };
        return "";
    }

    // ---------------------------------------------------------------- Code Snippet Generator (6 bahasa)

    public static string GenerateSnippet(string lang, ApiRequestItem req, ApiEnvironment? env) => lang.ToLowerInvariant() switch
    {
        "python" => ToPython(req, env),
        "javascript" => ToJavaScript(req, env),
        "go" => ToGo(req, env),
        "csharp" => ToCSharp(req, env),
        "php" => ToPhp(req, env),
        _ => ToCurl(req, env),
    };

    /// <summary>Header efektif (header aktif + header auth + Content-Type JSON). Dipakai generator kode & handshake WebSocket.</summary>
    internal static List<(string Key, string Value)> EffectiveHeaders(ApiRequestItem req, ApiEnvironment? env)
    {
        var list = req.Headers.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key))
            .Select(x => (ResolveVars(x.Key.Trim(), env), ResolveVars(x.Value, env))).ToList();
        if (req.AuthKind == "bearer" && !string.IsNullOrEmpty(req.AuthToken))
            list.Add(("Authorization", $"Bearer {ResolveVars(req.AuthToken, env)}"));
        else if (req.AuthKind == "basic")
            list.Add(("Authorization", "Basic " + Convert.ToBase64String(Encoding.UTF8.GetBytes($"{ResolveVars(req.AuthUser, env)}:{ResolveVars(req.AuthPass, env)}"))));
        else if (req.AuthKind == "apikey" && req.ApiKeyIn == "header" && !string.IsNullOrWhiteSpace(req.ApiKeyName))
            list.Add((ResolveVars(req.ApiKeyName, env), ResolveVars(req.AuthToken, env)));
        else if (req.AuthKind == "oauth2" && !string.IsNullOrEmpty(req.AuthToken))
            list.Add(("Authorization", $"Bearer {ResolveVars(req.AuthToken, env)}"));
        else if (req.AuthKind == "jwt")
        {
            try { list.Add(("Authorization", JwtHeaderValue(req, BuildJwt(req, env)))); }
            catch (InvalidOperationException) { list.Add(("Authorization", $"{req.JwtHeaderPrefix} <JWT tidak valid>".Trim())); }
        }
        else if (req.AuthKind == "cookie" && ApiAuth.CookieHeader(ResolveVars(req.CookieValue, env)) is { Length: > 0 } ck)
            list.Add(("Cookie", ck));
        if (req.BodyKind == "json" && !list.Any(h => h.Item1.Equals("Content-Type", StringComparison.OrdinalIgnoreCase)))
            list.Add(("Content-Type", "application/json"));
        return list;
    }

    public static string ToCurl(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder();
        sb.Append($"curl -X {req.Method.ToUpperInvariant()} \"{BuildUrl(req, env)}\"");
        if (req.AllowInsecureSsl) sb.Append(" -k");
        if (req.AuthKind is "digest" or "ntlm")
            sb.Append($" \\\n  --{req.AuthKind} -u \"{ResolveVars(req.AuthUser, env)}:{ResolveVars(req.AuthPass, env)}\"");
        var proxy = ResolveVars(req.ProxyUrl.Trim(), env);
        if (!string.IsNullOrEmpty(proxy)) sb.Append($" \\\n  --proxy \"{proxy}\"");
        foreach (var (k, v) in EffectiveHeaders(req, env))
            sb.Append($" \\\n  -H \"{k}: {v}\"");
        if (req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText))
            sb.Append($" \\\n  -d '{ResolveVars(req.BodyText, env).Replace("'", "'\\''")}'");
        else if (req.BodyKind == "form")
            foreach (var f in req.FormFields.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
                sb.Append($" \\\n  --data-urlencode \"{ResolveVars(f.Key, env)}={ResolveVars(f.Value, env)}\"");
        else if (req.BodyKind == "multipart")
            foreach (var f in req.MultipartFields.Where(x => x.Enabled && !string.IsNullOrWhiteSpace(x.Key)))
                sb.Append(f.Kind == "file"
                    ? $" \\\n  -F \"{ResolveVars(f.Key, env)}=@{ResolveVars(f.Value, env)}\""
                    : $" \\\n  -F \"{ResolveVars(f.Key, env)}={ResolveVars(f.Value, env)}\"");
        else if (req.BodyKind == "binary" && !string.IsNullOrWhiteSpace(req.BodyFile))
            sb.Append($" \\\n  --data-binary \"@{ResolveVars(req.BodyFile, env)}\"");
        if (!string.IsNullOrWhiteSpace(req.ClientCertPath))
            sb.Append($" \\\n  --cert \"{ResolveVars(req.ClientCertPath, env)}\"" + (string.IsNullOrWhiteSpace(req.ClientKeyPath) ? "" : $" --key \"{ResolveVars(req.ClientKeyPath, env)}\""));
        return sb.ToString();
    }

    private static string ToPython(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder("import requests\n\n");
        sb.AppendLine($"url = {JsonSerializer.Serialize(BuildUrl(req, env))}");
        var hs = EffectiveHeaders(req, env);
        if (hs.Count > 0)
        {
            sb.AppendLine("headers = {");
            foreach (var (k, v) in hs) sb.AppendLine($"    {JsonSerializer.Serialize(k)}: {JsonSerializer.Serialize(v)},");
            sb.AppendLine("}");
        }
        var args = new List<string> { "url" };
        if (hs.Count > 0) args.Add("headers=headers");
        if (req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText))
        {
            sb.AppendLine($"payload = {JsonSerializer.Serialize(ResolveVars(req.BodyText, env))}");
            args.Add("data=payload");
        }
        if (req.AllowInsecureSsl) args.Add("verify=False");
        sb.AppendLine($"resp = requests.request({JsonSerializer.Serialize(req.Method.ToUpperInvariant())}, {string.Join(", ", args)})");
        sb.AppendLine("print(resp.status_code, resp.text)");
        return sb.ToString();
    }

    private static string ToJavaScript(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder();
        sb.AppendLine($"const res = await fetch({JsonSerializer.Serialize(BuildUrl(req, env))}, {{");
        sb.AppendLine($"  method: {JsonSerializer.Serialize(req.Method.ToUpperInvariant())},");
        var hs = EffectiveHeaders(req, env);
        if (hs.Count > 0)
        {
            sb.AppendLine("  headers: {");
            foreach (var (k, v) in hs) sb.AppendLine($"    {JsonSerializer.Serialize(k)}: {JsonSerializer.Serialize(v)},");
            sb.AppendLine("  },");
        }
        if (req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText))
            sb.AppendLine($"  body: {JsonSerializer.Serialize(ResolveVars(req.BodyText, env))},");
        sb.AppendLine("});");
        sb.AppendLine("console.log(res.status, await res.text());");
        return sb.ToString();
    }

    private static string ToGo(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder("package main\n\nimport (\n\t\"fmt\"\n\t\"io\"\n\t\"net/http\"\n");
        var hasBody = req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText);
        if (hasBody) sb.AppendLine("\t\"strings\"");
        sb.AppendLine(")\n\nfunc main() {");
        var bodyExpr = hasBody ? $"strings.NewReader({JsonSerializer.Serialize(ResolveVars(req.BodyText, env))})" : "nil";
        sb.AppendLine($"\treq, _ := http.NewRequest({JsonSerializer.Serialize(req.Method.ToUpperInvariant())}, {JsonSerializer.Serialize(BuildUrl(req, env))}, {bodyExpr})");
        foreach (var (k, v) in EffectiveHeaders(req, env))
            sb.AppendLine($"\treq.Header.Set({JsonSerializer.Serialize(k)}, {JsonSerializer.Serialize(v)})");
        sb.AppendLine("\tresp, err := http.DefaultClient.Do(req)");
        sb.AppendLine("\tif err != nil { panic(err) }");
        sb.AppendLine("\tdefer resp.Body.Close()");
        sb.AppendLine("\tb, _ := io.ReadAll(resp.Body)");
        sb.AppendLine("\tfmt.Println(resp.StatusCode, string(b))");
        sb.AppendLine("}");
        return sb.ToString();
    }

    private static string ToCSharp(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder("using var http = new HttpClient();\n");
        sb.AppendLine($"using var req = new HttpRequestMessage(HttpMethod.{ToPascal(req.Method)}, {JsonSerializer.Serialize(BuildUrl(req, env))});");
        foreach (var (k, v) in EffectiveHeaders(req, env))
            if (!k.Equals("Content-Type", StringComparison.OrdinalIgnoreCase))
                sb.AppendLine($"req.Headers.TryAddWithoutValidation({JsonSerializer.Serialize(k)}, {JsonSerializer.Serialize(v)});");
        if (req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText))
            sb.AppendLine($"req.Content = new StringContent({JsonSerializer.Serialize(ResolveVars(req.BodyText, env))}, System.Text.Encoding.UTF8, \"{(req.BodyKind == "json" ? "application/json" : "text/plain")}\");");
        sb.AppendLine("using var resp = await http.SendAsync(req);");
        sb.AppendLine("Console.WriteLine($\"{(int)resp.StatusCode} {await resp.Content.ReadAsStringAsync()}\");");
        return sb.ToString();
    }

    private static string ToPhp(ApiRequestItem req, ApiEnvironment? env)
    {
        var sb = new StringBuilder("<?php\n$ch = curl_init();\n");
        sb.AppendLine($"curl_setopt($ch, CURLOPT_URL, {JsonSerializer.Serialize(BuildUrl(req, env))});");
        sb.AppendLine($"curl_setopt($ch, CURLOPT_CUSTOMREQUEST, {JsonSerializer.Serialize(req.Method.ToUpperInvariant())});");
        sb.AppendLine("curl_setopt($ch, CURLOPT_RETURNTRANSFER, true);");
        var hs = EffectiveHeaders(req, env);
        if (hs.Count > 0)
        {
            sb.AppendLine("curl_setopt($ch, CURLOPT_HTTPHEADER, [");
            foreach (var (k, v) in hs) sb.AppendLine($"    {JsonSerializer.Serialize($"{k}: {v}")},");
            sb.AppendLine("]);");
        }
        if (req.BodyKind is "json" or "raw" && !string.IsNullOrEmpty(req.BodyText))
            sb.AppendLine($"curl_setopt($ch, CURLOPT_POSTFIELDS, {JsonSerializer.Serialize(ResolveVars(req.BodyText, env))});");
        if (req.AllowInsecureSsl) sb.AppendLine("curl_setopt($ch, CURLOPT_SSL_VERIFYPEER, false);");
        sb.AppendLine("$out = curl_exec($ch);");
        sb.AppendLine("echo $out;");
        return sb.ToString();
    }

    private static string ToPascal(string m) => m.Length == 0 ? "Get" : char.ToUpperInvariant(m[0]) + m[1..].ToLowerInvariant();

    /// <summary>Impor perintah cURL menjadi ApiRequestItem.</summary>
    public static ApiRequestItem FromCurl(string curl)
    {
        var item = new ApiRequestItem { Name = "Impor cURL", Method = "GET", Url = "" };
        var clean = curl.Replace("\\\r\n", " ").Replace("\\\n", " ").Trim();
        var urlM = Regex.Match(clean, @"['""]?(https?://[^\s'""]+)['""]?");
        if (urlM.Success) item.Url = urlM.Groups[1].Value;
        var methM = Regex.Match(clean, @"(?:-X|--request)\s+([A-Z]+)", RegexOptions.IgnoreCase);
        if (methM.Success) item.Method = methM.Groups[1].Value.ToUpperInvariant();
        if (Regex.IsMatch(clean, @"(?:^|\s)(-k|--insecure)(?:\s|$)")) item.AllowInsecureSsl = true;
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
