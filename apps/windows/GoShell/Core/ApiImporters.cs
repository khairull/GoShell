using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using YamlDotNet.Core;
using YamlDotNet.RepresentationModel;

namespace GoShell;

// Impor berkas API dari luar: OpenAPI 3.x / Swagger 2.0 (JSON atau YAML) dan HAR (rekaman DevTools browser).
// Murni (tanpa UI/jaringan) agar bisa diuji. KEAMANAN: berkas impor berasal dari pihak luar — path berkas lokal
// tidak pernah disalin (body biner/multipart file dikosongkan) agar koleksi jahat tidak bisa mengirim berkas pengguna.

internal static class ApiImporters
{
    private const int MaxYamlNodes = 500_000;
    private const int MaxHarEntries = 5_000;

    // ---------------------------------------------------------------- YAML → JSON

    /// <summary>Ubah dokumen YAML (dokumen pertama) menjadi teks JSON. Skalar polos dikenali sebagai angka/bool/null seperti YAML 1.2.</summary>
    public static string YamlToJson(string yaml)
    {
        var stream = new YamlStream();
        try { stream.Load(new StringReader(yaml)); }
        catch (YamlException e) { throw new InvalidOperationException($"YAML tidak valid (baris {e.Start.Line}): {e.InnerException?.Message ?? e.Message}"); }
        if (stream.Documents.Count == 0) throw new InvalidOperationException("Berkas YAML kosong");
        int budget = MaxYamlNodes;
        var node = Convert(stream.Documents[0].RootNode, ref budget, 0);
        return node?.ToJsonString() ?? "null";
    }

    private static JsonNode? Convert(YamlNode n, ref int budget, int depth)
    {
        // Alias YAML menunjuk node yang sama: tiap pemakaian disalin ulang, jadi batasi total node (anti "billion laughs")
        if (--budget < 0) throw new InvalidOperationException("Berkas YAML terlalu besar atau memakai alias berulang secara berlebihan");
        if (depth > 200) throw new InvalidOperationException("Berkas YAML terlalu dalam");
        switch (n)
        {
            case YamlMappingNode m:
                var o = new JsonObject();
                foreach (var (k, v) in m.Children)
                {
                    var key = k is YamlScalarNode ks ? ks.Value ?? "" : k.ToString();
                    if (key == "<<" && v is YamlMappingNode merge)
                    {
                        // Kunci gabungan YAML: salin isi mapping yang dirujuk tanpa menimpa kunci yang sudah ada
                        foreach (var (mk, mv) in merge.Children)
                        {
                            var mkey = mk is YamlScalarNode mks ? mks.Value ?? "" : mk.ToString();
                            if (!o.ContainsKey(mkey)) o[mkey] = Convert(mv, ref budget, depth + 1);
                        }
                        continue;
                    }
                    o[key] = Convert(v, ref budget, depth + 1);
                }
                return o;
            case YamlSequenceNode s:
                var a = new JsonArray();
                foreach (var c in s.Children) a.Add(Convert(c, ref budget, depth + 1));
                return a;
            case YamlScalarNode sc:
                var val = sc.Value ?? "";
                if (sc.Style != ScalarStyle.Plain) return JsonValue.Create(val);
                if (val is "" or "~" or "null" or "Null" or "NULL") return null;
                if (val is "true" or "True" or "TRUE") return JsonValue.Create(true);
                if (val is "false" or "False" or "FALSE") return JsonValue.Create(false);
                if (Regex.IsMatch(val, @"^-?(0|[1-9][0-9]*)$") && long.TryParse(val, out var l)) return JsonValue.Create(l);
                if (Regex.IsMatch(val, @"^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?$")
                    && double.TryParse(val, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var d))
                    return JsonValue.Create(d);
                return JsonValue.Create(val);
            default:
                return null;
        }
    }

    /// <summary>Teks yang bukan diawali <c>{</c>/<c>[</c> diperlakukan sebagai YAML lalu diubah ke JSON.</summary>
    public static string NormalizeToJson(string text)
    {
        var t = text.TrimStart('﻿', ' ', '\t', '\r', '\n');
        return t.StartsWith('{') || t.StartsWith('[') ? text.TrimStart('﻿') : YamlToJson(text);
    }

    // ---------------------------------------------------------------- OpenAPI 3.x / Swagger 2.0

    private static readonly string[] HttpMethods = ["get", "post", "put", "patch", "delete", "head", "options", "trace"];

    public static List<ApiRequestItem> ImportOpenApi(JsonElement root)
    {
        var isV2 = root.TryGetProperty("swagger", out _);
        var title = Str(root, "info", "title") is { Length: > 0 } t ? t.Replace(" / ", " - ") : "OpenAPI";
        var baseUrl = isV2 ? SwaggerBaseUrl(root) : OpenApiBaseUrl(root);
        var list = new List<ApiRequestItem>();
        if (!root.TryGetProperty("paths", out var paths) || paths.ValueKind != JsonValueKind.Object) return list;

        foreach (var pathProp in paths.EnumerateObject())
        {
            if (pathProp.Value.ValueKind != JsonValueKind.Object) continue;
            var pathItem = Deref(root, pathProp.Value);
            var pathParams = pathItem.TryGetProperty("parameters", out var pp) && pp.ValueKind == JsonValueKind.Array ? pp.EnumerateArray().ToList() : [];
            foreach (var mProp in pathItem.EnumerateObject())
            {
                var method = mProp.Name.ToLowerInvariant();
                if (!HttpMethods.Contains(method) || mProp.Value.ValueKind != JsonValueKind.Object) continue;
                var op = mProp.Value;
                var summary = Str(op, "summary");
                var opId = Str(op, "operationId");
                var tag = op.TryGetProperty("tags", out var tg) && tg.ValueKind == JsonValueKind.Array && tg.GetArrayLength() > 0 ? tg[0].GetString() : null;
                var req = new ApiRequestItem
                {
                    Name = !string.IsNullOrWhiteSpace(summary) ? summary! : !string.IsNullOrWhiteSpace(opId) ? opId! : $"{method.ToUpperInvariant()} {pathProp.Name}",
                    Collection = string.IsNullOrWhiteSpace(tag) ? title : ApiFolders.Join(title, tag!.Replace(" / ", " - ")),
                    Method = method.ToUpperInvariant(),
                    // /users/{id} → /users/{{id}}: parameter path menjadi variabel environment
                    Url = baseUrl + Regex.Replace(pathProp.Name, @"\{([^{}/]+)\}", "{{$1}}"),
                };

                // Parameter op menimpa parameter path-level dengan nama & lokasi yang sama
                var pars = new List<JsonElement>();
                var opPars = op.TryGetProperty("parameters", out var opp) && opp.ValueKind == JsonValueKind.Array ? opp.EnumerateArray().Select(p => Deref(root, p)).ToList() : [];
                pars.AddRange(opPars);
                foreach (var p in pathParams.Select(p => Deref(root, p)))
                    if (!opPars.Any(o => Str(o, "name") == Str(p, "name") && Str(o, "in") == Str(p, "in"))) pars.Add(p);

                foreach (var p in pars)
                {
                    var pin = Str(p, "in");
                    var pname = Str(p, "name") ?? "";
                    if (pname.Length == 0) continue;
                    var required = p.TryGetProperty("required", out var rq) && rq.ValueKind == JsonValueKind.True;
                    var desc = Str(p, "description") ?? "";
                    var schema = p.TryGetProperty("schema", out var sch) ? sch : p; // Swagger 2: tipe langsung di parameter
                    var sample = ParamSample(root, p, schema);
                    switch (pin)
                    {
                        case "query":
                            req.Params.Add(new ApiKv { Key = pname, Value = sample, Enabled = required || sample.Length > 0, Description = desc });
                            break;
                        case "header" when !pname.Equals("Authorization", StringComparison.OrdinalIgnoreCase):
                            req.Headers.Add(new ApiKv { Key = pname, Value = sample, Enabled = required || sample.Length > 0, Description = desc });
                            break;
                        case "body" when isV2:
                            req.BodyKind = "json";
                            req.BodyText = Pretty(Example(root, schema, 0, []));
                            break;
                        case "formData" when isV2:
                            if (Str(p, "type") == "file")
                            {
                                req.BodyKind = "multipart";
                                req.MultipartFields.Add(new ApiMultipartField { Key = pname, Kind = "file", Value = "" });
                            }
                            else if (req.BodyKind == "multipart")
                                req.MultipartFields.Add(new ApiMultipartField { Key = pname, Kind = "text", Value = sample });
                            else
                            {
                                req.BodyKind = "form";
                                req.FormFields.Add(new ApiKv { Key = pname, Value = sample, Enabled = true, Description = desc });
                            }
                            break;
                    }
                }
                if (isV2 && req.BodyKind == "multipart" && req.FormFields.Count > 0)
                {
                    // Ada field file: field teks yang terlanjur masuk form pindah ke multipart
                    req.MultipartFields.InsertRange(0, req.FormFields.Select(f => new ApiMultipartField { Key = f.Key, Kind = "text", Value = f.Value }));
                    req.FormFields.Clear();
                }

                if (!isV2 && op.TryGetProperty("requestBody", out var rbRaw))
                    ApplyRequestBody(root, Deref(root, rbRaw), req);

                ApplySecurity(root, op, isV2, req);
                list.Add(req);
            }
        }
        return list;
    }

    private static string OpenApiBaseUrl(JsonElement root)
    {
        if (!root.TryGetProperty("servers", out var srvs) || srvs.ValueKind != JsonValueKind.Array || srvs.GetArrayLength() == 0) return "{{base_url}}";
        var s = srvs[0];
        var url = (Str(s, "url") ?? "").TrimEnd('/');
        // Variabel server {region} diisi nilai default-nya
        if (s.TryGetProperty("variables", out var vars) && vars.ValueKind == JsonValueKind.Object)
            foreach (var v in vars.EnumerateObject())
                url = url.Replace("{" + v.Name + "}", Str(v.Value, "default") ?? "");
        if (url.Length == 0 || url.StartsWith('/')) return "{{base_url}}" + url;
        return url;
    }

    private static string SwaggerBaseUrl(JsonElement root)
    {
        var basePath = (Str(root, "basePath") ?? "").TrimEnd('/');
        var host = Str(root, "host");
        if (string.IsNullOrWhiteSpace(host)) return "{{base_url}}" + basePath;
        var scheme = root.TryGetProperty("schemes", out var sc) && sc.ValueKind == JsonValueKind.Array && sc.GetArrayLength() > 0
            ? (sc.EnumerateArray().Any(x => x.GetString() == "https") ? "https" : sc[0].GetString() ?? "https")
            : "https";
        return $"{scheme}://{host}{basePath}";
    }

    private static void ApplyRequestBody(JsonElement root, JsonElement rb, ApiRequestItem req)
    {
        if (!rb.TryGetProperty("content", out var content) || content.ValueKind != JsonValueKind.Object) return;
        var types = content.EnumerateObject().ToList();
        var json = types.FirstOrDefault(c => c.Name.Contains("json", StringComparison.OrdinalIgnoreCase));
        var form = types.FirstOrDefault(c => c.Name.Equals("application/x-www-form-urlencoded", StringComparison.OrdinalIgnoreCase));
        var multi = types.FirstOrDefault(c => c.Name.StartsWith("multipart/", StringComparison.OrdinalIgnoreCase));
        if (json.Value.ValueKind == JsonValueKind.Object)
        {
            req.BodyKind = "json";
            req.BodyText = Pretty(MediaExample(root, json.Value) ?? new JsonObject());
            if (!json.Name.Equals("application/json", StringComparison.OrdinalIgnoreCase))
                req.Headers.Add(new ApiKv { Key = "Content-Type", Value = json.Name, Enabled = true });
        }
        else if (form.Value.ValueKind == JsonValueKind.Object || multi.Value.ValueKind == JsonValueKind.Object)
        {
            var media = form.Value.ValueKind == JsonValueKind.Object ? form.Value : multi.Value;
            var schema = media.TryGetProperty("schema", out var s) ? Deref(root, s) : default;
            var props = schema.ValueKind == JsonValueKind.Object && schema.TryGetProperty("properties", out var pr) && pr.ValueKind == JsonValueKind.Object
                ? pr.EnumerateObject().ToList() : [];
            if (form.Value.ValueKind == JsonValueKind.Object)
            {
                req.BodyKind = "form";
                foreach (var p in props) req.FormFields.Add(new ApiKv { Key = p.Name, Value = Scalar(Example(root, p.Value, 1, [])), Enabled = true });
            }
            else
            {
                req.BodyKind = "multipart";
                foreach (var p in props)
                {
                    var ps = Deref(root, p.Value);
                    var isFile = Str(ps, "format") is "binary" or "base64" || (Str(ps, "type") == "array" && ps.TryGetProperty("items", out var it) && Str(Deref(root, it), "format") == "binary");
                    req.MultipartFields.Add(new ApiMultipartField { Key = p.Name, Kind = isFile ? "file" : "text", Value = isFile ? "" : Scalar(Example(root, p.Value, 1, [])) });
                }
            }
        }
        else if (types.Count > 0)
        {
            var first = types[0];
            var schema = first.Value.TryGetProperty("schema", out var s) ? Deref(root, s) : default;
            if (first.Name == "application/octet-stream" || Str(schema, "format") == "binary")
            {
                req.BodyKind = "binary";
                req.BodyFile = "";
            }
            else
            {
                req.BodyKind = "raw";
                req.BodyText = MediaExample(root, first.Value) is JsonValue v && v.TryGetValue<string>(out var str) ? str : "";
            }
            req.Headers.Add(new ApiKv { Key = "Content-Type", Value = first.Name, Enabled = true });
        }
    }

    private static JsonNode? MediaExample(JsonElement root, JsonElement media)
    {
        if (media.TryGetProperty("example", out var ex)) return JsonNode.Parse(ex.GetRawText());
        if (media.TryGetProperty("examples", out var exs) && exs.ValueKind == JsonValueKind.Object)
            foreach (var e in exs.EnumerateObject())
            {
                var d = Deref(root, e.Value);
                if (d.TryGetProperty("value", out var v)) return JsonNode.Parse(v.GetRawText());
            }
        return media.TryGetProperty("schema", out var s) ? Example(root, s, 0, []) : null;
    }

    private static string ParamSample(JsonElement root, JsonElement param, JsonElement schema)
    {
        if (param.TryGetProperty("example", out var ex)) return Scalar(JsonNode.Parse(ex.GetRawText()));
        var s = Deref(root, schema);
        if (s.TryGetProperty("example", out var se)) return Scalar(JsonNode.Parse(se.GetRawText()));
        if (s.TryGetProperty("default", out var df)) return Scalar(JsonNode.Parse(df.GetRawText()));
        if (s.TryGetProperty("enum", out var en) && en.ValueKind == JsonValueKind.Array && en.GetArrayLength() > 0) return Scalar(JsonNode.Parse(en[0].GetRawText()));
        return "";
    }

    /// <summary>Contoh nilai dari skema JSON (example → default → enum → tipe), mengikuti $ref dengan pelindung siklus.</summary>
    private static JsonNode? Example(JsonElement root, JsonElement schemaRaw, int depth, HashSet<string> seen)
    {
        if (schemaRaw.ValueKind != JsonValueKind.Object || depth > 8) return null;
        string? refName = schemaRaw.TryGetProperty("$ref", out var rf) ? rf.GetString() : null;
        if (refName != null)
        {
            if (seen.Contains(refName)) return null;
            seen = [.. seen, refName];
        }
        var s = Deref(root, schemaRaw);
        if (s.TryGetProperty("example", out var ex)) return JsonNode.Parse(ex.GetRawText());
        if (s.TryGetProperty("default", out var df)) return JsonNode.Parse(df.GetRawText());
        if (s.TryGetProperty("enum", out var en) && en.ValueKind == JsonValueKind.Array && en.GetArrayLength() > 0) return JsonNode.Parse(en[0].GetRawText());
        if (s.TryGetProperty("allOf", out var all) && all.ValueKind == JsonValueKind.Array)
        {
            var merged = new JsonObject();
            foreach (var part in all.EnumerateArray())
                if (Example(root, part, depth + 1, seen) is JsonObject po)
                    foreach (var (k, v) in po) merged[k] = v?.DeepClone();
            return merged;
        }
        foreach (var alt in new[] { "oneOf", "anyOf" })
            if (s.TryGetProperty(alt, out var arr) && arr.ValueKind == JsonValueKind.Array && arr.GetArrayLength() > 0)
                return Example(root, arr[0], depth + 1, seen);

        var type = Str(s, "type");
        if (type == null && s.TryGetProperty("type", out var tArr) && tArr.ValueKind == JsonValueKind.Array)
            type = tArr.EnumerateArray().Select(x => x.GetString()).FirstOrDefault(x => x != "null");
        if (type == null && s.TryGetProperty("properties", out _)) type = "object";
        switch (type)
        {
            case "object":
                var o = new JsonObject();
                if (s.TryGetProperty("properties", out var props) && props.ValueKind == JsonValueKind.Object)
                    foreach (var p in props.EnumerateObject())
                    {
                        var ps = Deref(root, p.Value);
                        if (ps.TryGetProperty("readOnly", out var ro) && ro.ValueKind == JsonValueKind.True) continue;
                        o[p.Name] = Example(root, p.Value, depth + 1, seen);
                    }
                return o;
            case "array":
                var item = s.TryGetProperty("items", out var it) ? Example(root, it, depth + 1, seen) : null;
                return item == null ? new JsonArray() : new JsonArray(item);
            case "integer": return JsonValue.Create(0);
            case "number": return JsonValue.Create(0);
            case "boolean": return JsonValue.Create(true);
            case "string":
                return JsonValue.Create(Str(s, "format") switch
                {
                    "date-time" => "2024-01-01T00:00:00Z",
                    "date" => "2024-01-01",
                    "email" => "user@example.com",
                    "uuid" => "00000000-0000-0000-0000-000000000000",
                    "uri" or "url" => "https://example.com",
                    "binary" or "byte" => "",
                    _ => "string",
                });
            default: return null;
        }
    }

    private static void ApplySecurity(JsonElement root, JsonElement op, bool isV2, ApiRequestItem req)
    {
        JsonElement sec = default;
        if (op.TryGetProperty("security", out var os) && os.ValueKind == JsonValueKind.Array) sec = os;
        else if (root.TryGetProperty("security", out var rs) && rs.ValueKind == JsonValueKind.Array) sec = rs;
        if (sec.ValueKind != JsonValueKind.Array || sec.GetArrayLength() == 0) return;
        var first = sec.EnumerateArray().FirstOrDefault(x => x.ValueKind == JsonValueKind.Object && x.EnumerateObject().Any());
        if (first.ValueKind != JsonValueKind.Object) return; // security: [{}] = tanpa auth
        var reqProp = first.EnumerateObject().First();
        var schemes = isV2
            ? (root.TryGetProperty("securityDefinitions", out var sd) ? sd : default)
            : (root.TryGetProperty("components", out var comp) && comp.TryGetProperty("securitySchemes", out var ss) ? ss : default);
        if (schemes.ValueKind != JsonValueKind.Object || !schemes.TryGetProperty(reqProp.Name, out var schemeRaw)) return;
        var scheme = Deref(root, schemeRaw);
        var scopes = reqProp.Value.ValueKind == JsonValueKind.Array ? string.Join(" ", reqProp.Value.EnumerateArray().Select(x => x.GetString())) : "";
        switch (Str(scheme, "type"))
        {
            case "http" when Str(scheme, "scheme")?.Equals("bearer", StringComparison.OrdinalIgnoreCase) == true:
                req.AuthKind = "bearer"; req.AuthToken = "{{token}}"; break;
            case "http" when Str(scheme, "scheme")?.Equals("basic", StringComparison.OrdinalIgnoreCase) == true:
            case "basic":
                req.AuthKind = "basic"; req.AuthUser = "{{username}}"; req.AuthPass = "{{password}}"; break;
            case "http" when Str(scheme, "scheme")?.Equals("digest", StringComparison.OrdinalIgnoreCase) == true:
                req.AuthKind = "digest"; req.AuthUser = "{{username}}"; req.AuthPass = "{{password}}"; break;
            case "apiKey":
                var name = Str(scheme, "name") ?? "X-API-Key";
                if (Str(scheme, "in") == "cookie") { req.AuthKind = "cookie"; req.CookieValue = $"{name}={{{{api_key}}}}"; }
                else { req.AuthKind = "apikey"; req.ApiKeyName = name; req.ApiKeyIn = Str(scheme, "in") == "query" ? "query" : "header"; req.AuthToken = "{{api_key}}"; }
                break;
            case "oauth2":
                req.AuthKind = "oauth2";
                req.OAuthClientId = "{{client_id}}";
                req.OAuthClientSecret = "{{client_secret}}";
                req.OAuthScope = scopes;
                if (isV2)
                {
                    req.OAuthGrant = Str(scheme, "flow") switch { "accessCode" => "authorization_code", "password" => "password", _ => "client_credentials" };
                    req.OAuthTokenUrl = Str(scheme, "tokenUrl") ?? "";
                    req.OAuthAuthUrl = Str(scheme, "authorizationUrl") ?? "";
                }
                else if (scheme.TryGetProperty("flows", out var flows) && flows.ValueKind == JsonValueKind.Object)
                {
                    // Utamakan alur yang bisa berjalan tanpa interaksi
                    var (flowName, grant) = new[] { ("clientCredentials", "client_credentials"), ("authorizationCode", "authorization_code"), ("password", "password") }
                        .FirstOrDefault(f => flows.TryGetProperty(f.Item1, out _));
                    if (flowName != null && flows.TryGetProperty(flowName, out var flow))
                    {
                        req.OAuthGrant = grant;
                        req.OAuthTokenUrl = Str(flow, "tokenUrl") ?? "";
                        req.OAuthAuthUrl = Str(flow, "authorizationUrl") ?? "";
                    }
                }
                break;
            case "openIdConnect":
                req.AuthKind = "oauth2"; req.OAuthGrant = "authorization_code"; req.OAuthClientId = "{{client_id}}"; req.OAuthScope = string.IsNullOrEmpty(scopes) ? "openid" : scopes; break;
        }
    }

    private static readonly JsonElement EmptyObject = JsonDocument.Parse("{}").RootElement.Clone();

    /// <summary>Ikuti <c>$ref</c> lokal (<c>#/components/...</c>, <c>#/definitions/...</c>) maksimal 20 lompatan.</summary>
    private static JsonElement Deref(JsonElement root, JsonElement el)
    {
        for (int i = 0; i < 20 && el.ValueKind == JsonValueKind.Object && el.TryGetProperty("$ref", out var r) && r.GetString() is { } rs && rs.StartsWith("#/"); i++)
        {
            var cur = root;
            foreach (var part in rs[2..].Split('/'))
            {
                var key = Uri.UnescapeDataString(part).Replace("~1", "/").Replace("~0", "~");
                if (cur.ValueKind != JsonValueKind.Object || !cur.TryGetProperty(key, out cur)) return EmptyObject;
            }
            el = cur;
        }
        // Selalu kembalikan objek: pemanggil boleh langsung TryGetProperty walau berkas tidak lengkap/rusak
        return el.ValueKind == JsonValueKind.Object ? el : EmptyObject;
    }

    private static string? Str(JsonElement el, params string[] path)
    {
        foreach (var p in path)
        {
            if (el.ValueKind != JsonValueKind.Object || !el.TryGetProperty(p, out el)) return null;
        }
        return el.ValueKind == JsonValueKind.String ? el.GetString() : null;
    }

    private static string Scalar(JsonNode? n) => n switch
    {
        null => "",
        JsonValue v when v.TryGetValue<string>(out var s) => s,
        _ => n.ToJsonString(),
    };

    private static string Pretty(JsonNode? n) => n?.ToJsonString(new JsonSerializerOptions { WriteIndented = true }) ?? "{\n  \n}";

    // ---------------------------------------------------------------- HAR (HTTP Archive dari DevTools)

    private static readonly HashSet<string> HarSkipHeaders = new(StringComparer.OrdinalIgnoreCase)
    {
        "host", "content-length", "connection", "keep-alive", "transfer-encoding", "upgrade", "te", "proxy-connection",
    };

    public static bool IsHar(JsonElement root) =>
        root.ValueKind == JsonValueKind.Object && root.TryGetProperty("log", out var log) && log.ValueKind == JsonValueKind.Object
        && log.TryGetProperty("entries", out var e) && e.ValueKind == JsonValueKind.Array;

    public static List<ApiRequestItem> ImportHar(JsonElement root)
    {
        var list = new List<ApiRequestItem>();
        if (!IsHar(root)) return list;
        var entries = root.GetProperty("log").GetProperty("entries");
        if (entries.GetArrayLength() > MaxHarEntries) throw new InvalidOperationException($"Berkas HAR terlalu besar (maks {MaxHarEntries:N0} request)");
        foreach (var entry in entries.EnumerateArray())
        {
            if (!entry.TryGetProperty("request", out var r) || r.ValueKind != JsonValueKind.Object) continue;
            var rawUrl = Str(r, "url") ?? "";
            if (!Uri.TryCreate(rawUrl, UriKind.Absolute, out var uri) || (uri.Scheme != "http" && uri.Scheme != "https")) continue;
            var method = (Str(r, "method") ?? "GET").ToUpperInvariant();
            var req = new ApiRequestItem
            {
                Name = $"{method} {(uri.AbsolutePath.Length > 60 ? "…" + uri.AbsolutePath[^59..] : uri.AbsolutePath)}",
                Collection = ApiFolders.Join("HAR", uri.Host),
                Method = method,
                Url = uri.GetLeftPart(UriPartial.Path),
            };
            // Query dari queryString HAR (sudah terurai); bila tidak ada, urai dari URL
            if (r.TryGetProperty("queryString", out var qs) && qs.ValueKind == JsonValueKind.Array && qs.GetArrayLength() > 0)
            {
                foreach (var q in qs.EnumerateArray())
                    req.Params.Add(new ApiKv { Key = Str(q, "name") ?? "", Value = Decode(Str(q, "value") ?? ""), Enabled = true });
            }
            else if (uri.Query.Length > 1)
            {
                foreach (var part in uri.Query[1..].Split('&', StringSplitOptions.RemoveEmptyEntries))
                {
                    var kv = part.Split('=', 2);
                    req.Params.Add(new ApiKv { Key = Decode(kv[0]), Value = kv.Length > 1 ? Decode(kv[1]) : "", Enabled = true });
                }
            }
            if (r.TryGetProperty("headers", out var hs) && hs.ValueKind == JsonValueKind.Array)
                foreach (var h in hs.EnumerateArray())
                {
                    var name = Str(h, "name") ?? "";
                    if (name.Length == 0 || name.StartsWith(':') || HarSkipHeaders.Contains(name)) continue;
                    if (req.Headers.Any(x => x.Key.Equals(name, StringComparison.OrdinalIgnoreCase))) continue;
                    req.Headers.Add(new ApiKv { Key = name, Value = Str(h, "value") ?? "", Enabled = true });
                }

            if (r.TryGetProperty("postData", out var pd) && pd.ValueKind == JsonValueKind.Object)
            {
                var mime = (Str(pd, "mimeType") ?? "").ToLowerInvariant();
                var text = Str(pd, "text") ?? "";
                var pars = pd.TryGetProperty("params", out var pa) && pa.ValueKind == JsonValueKind.Array ? pa.EnumerateArray().ToList() : [];
                if (mime.StartsWith("multipart/"))
                {
                    req.BodyKind = "multipart";
                    foreach (var p in pars)
                    {
                        var isFile = !string.IsNullOrEmpty(Str(p, "fileName"));
                        req.MultipartFields.Add(new ApiMultipartField { Key = Str(p, "name") ?? "", Kind = isFile ? "file" : "text", Value = isFile ? "" : Str(p, "value") ?? "" });
                    }
                    // Batas multipart lama tidak berlaku lagi: biarkan HttpClient membuat Content-Type baru
                    req.Headers.RemoveAll(x => x.Key.Equals("Content-Type", StringComparison.OrdinalIgnoreCase));
                }
                else if (mime.Contains("x-www-form-urlencoded"))
                {
                    req.BodyKind = "form";
                    if (pars.Count > 0)
                        foreach (var p in pars) req.FormFields.Add(new ApiKv { Key = Decode(Str(p, "name") ?? ""), Value = Decode(Str(p, "value") ?? ""), Enabled = true });
                    else
                        foreach (var part in text.Split('&', StringSplitOptions.RemoveEmptyEntries))
                        {
                            var kv = part.Split('=', 2);
                            req.FormFields.Add(new ApiKv { Key = Decode(kv[0]), Value = kv.Length > 1 ? Decode(kv[1]) : "", Enabled = true });
                        }
                    req.Headers.RemoveAll(x => x.Key.Equals("Content-Type", StringComparison.OrdinalIgnoreCase));
                }
                else if (text.Length > 0)
                {
                    var looksJson = mime.Contains("json") || text.TrimStart().StartsWith('{') || text.TrimStart().StartsWith('[');
                    req.BodyKind = looksJson ? "json" : "raw";
                    req.BodyText = looksJson ? TryPretty(text) : text;
                    if (looksJson && mime.Length > 0 && !mime.StartsWith("application/json"))
                    { /* biarkan header Content-Type asli (mis. application/vnd.api+json) */ }
                    else if (looksJson) req.Headers.RemoveAll(x => x.Key.Equals("Content-Type", StringComparison.OrdinalIgnoreCase));
                }
            }
            list.Add(req);
        }
        return list;
    }

    private static string Decode(string s)
    {
        try { return Uri.UnescapeDataString(s.Replace('+', ' ')); } catch { return s; }
    }

    private static string TryPretty(string json)
    {
        try { return JsonNode.Parse(json)?.ToJsonString(new JsonSerializerOptions { WriteIndented = true }) ?? json; }
        catch (JsonException) { return json; }
    }
}
