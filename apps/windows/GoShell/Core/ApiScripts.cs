using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading;
using Jint;
using Jint.Runtime;

namespace GoShell;

internal sealed record ApiAssertionResult(string Label, bool Passed, string Detail);

/// <summary>Respons HTTP yang diberikan ke script tes.</summary>
internal sealed record ApiScriptResponse(int Code, string Reason, long ElapsedMs, long SizeBytes, List<(string Name, string Value)> Headers, string Body);

/// <summary>Hasil satu script: error (bila gagal dijalankan), hasil pm.test, dan isi console.</summary>
internal sealed record ApiScriptResult(string? Error, List<ApiAssertionResult> Tests, List<string> Logs);

/// <summary>
/// Script pre-request & tes API Client: JavaScript (mesin Jint, ES2023) dengan subset API Postman (`pm.*`, `tests[...]`,
/// `postman.setEnvironmentVariable`, `require('crypto-js')`) supaya script dari koleksi Postman yang diimpor bisa langsung jalan.
/// Sandbox: tanpa akses CLR/berkas/jaringan, batas waktu 5 detik, memori 64 MB, rekursi 256.
/// </summary>
internal static class ApiScripts
{
    public static readonly TimeSpan Timeout = TimeSpan.FromSeconds(5);

    /// <summary>
    /// Jalankan script pre-request. <paramref name="req"/> (salinan untuk dikirim) boleh diubah script lewat <c>pm.request</c>
    /// (url, method, headers, query, body raw). Perubahan environment ditulis langsung ke <paramref name="env"/>;
    /// <c>pm.variables.set</c> masuk ke <paramref name="locals"/> (berlaku untuk request ini saja).
    /// </summary>
    public static ApiScriptResult RunPreRequest(string script, ApiRequestItem req, ApiEnvironment? env, Func<string, string> resolve,
        Dictionary<string, string> locals, CancellationToken ct = default, ApiRunContext? run = null)
    {
        var state = new JsonObject
        {
            ["url"] = req.Url,
            ["method"] = req.Method,
            ["name"] = req.Name,
            ["headers"] = KvArray(req.Headers),
            ["params"] = KvArray(req.Params),
            ["body"] = new JsonObject { ["mode"] = req.BodyKind, ["raw"] = req.BodyText },
        };
        var r = Run(script, state, null, env, resolve, locals, run, ct);
        if (r.Error == null && r.State is { } s)
        {
            req.Url = s["url"]?.GetValue<string>() ?? req.Url;
            req.Method = (s["method"]?.GetValue<string>() ?? req.Method).ToUpperInvariant();
            req.Headers = ReadKv(s["headers"], req.Headers);
            req.Params = ReadKv(s["params"], req.Params);
            if (s["body"]?["raw"]?.GetValue<string>() is { } raw && raw != req.BodyText)
            {
                req.BodyText = raw;
                if (req.BodyKind == "none") req.BodyKind = raw.TrimStart().StartsWith('{') || raw.TrimStart().StartsWith('[') ? "json" : "raw";
            }
        }
        return new ApiScriptResult(r.Error, r.Tests, r.Logs);
    }

    /// <summary>Jalankan script tes terhadap respons. Hasil <c>pm.test</c> / <c>tests[...]</c> dikembalikan sebagai hasil assertion.</summary>
    public static ApiScriptResult RunTests(string script, ApiRequestItem req, ApiScriptResponse resp, ApiEnvironment? env, Func<string, string> resolve,
        Dictionary<string, string> locals, CancellationToken ct = default, ApiRunContext? run = null)
    {
        var state = new JsonObject
        {
            ["url"] = req.Url, ["method"] = req.Method, ["name"] = req.Name,
            ["headers"] = KvArray(req.Headers), ["params"] = KvArray(req.Params),
            ["body"] = new JsonObject { ["mode"] = req.BodyKind, ["raw"] = req.BodyText },
        };
        var response = new JsonObject
        {
            ["code"] = resp.Code, ["status"] = resp.Reason, ["responseTime"] = resp.ElapsedMs, ["responseSize"] = resp.SizeBytes,
            ["headers"] = new JsonArray(resp.Headers.Select(h => (JsonNode)new JsonObject { ["key"] = h.Name, ["value"] = h.Value, ["disabled"] = false }).ToArray()),
            ["body"] = resp.Body,
        };
        var r = Run(script, state, response, env, resolve, locals, run, ct);
        return new ApiScriptResult(r.Error, r.Tests, r.Logs);
    }

    private static JsonArray KvArray(IEnumerable<ApiKv> list) =>
        new(list.Select(k => (JsonNode)new JsonObject { ["key"] = k.Key, ["value"] = k.Value, ["disabled"] = !k.Enabled }).ToArray());

    private static List<ApiKv> ReadKv(JsonNode? arr, List<ApiKv> old)
    {
        if (arr is not JsonArray a) return old;
        var list = new List<ApiKv>();
        foreach (var n in a)
        {
            if (n is not JsonObject o) continue;
            var key = o["key"]?.ToString() ?? "";
            var prev = old.FirstOrDefault(x => x.Key.Equals(key, StringComparison.OrdinalIgnoreCase));
            list.Add(new ApiKv
            {
                Key = key, Value = o["value"]?.ToString() ?? "",
                Enabled = !(o["disabled"] is JsonValue dv && dv.TryGetValue<bool>(out var d) && d),
                Description = prev?.Description ?? "", IsSecret = prev?.IsSecret ?? false,
            });
        }
        return list;
    }

    private sealed record RunResult(string? Error, List<ApiAssertionResult> Tests, List<string> Logs, JsonObject? State);

    private static RunResult Run(string script, JsonObject request, JsonObject? response, ApiEnvironment? env, Func<string, string> resolve,
        Dictionary<string, string> locals, ApiRunContext? run, CancellationToken ct)
    {
        run ??= ApiRunContext.Single;
        var tests = new List<ApiAssertionResult>();
        var logs = new List<string>();
        JsonObject? outState = null;
        using var engine = new Engine(o => o
            .TimeoutInterval(Timeout)
            .LimitMemory(64_000_000)
            .LimitRecursion(256)
            .MaxStatements(10_000_000)
            .CancellationToken(ct));

        engine.SetValue("__envName", env?.Name ?? "");
        engine.SetValue("__envGet", new Func<string, string?>(k => env?.Variables.FirstOrDefault(v => v.Enabled && v.Key == k)?.Value));
        engine.SetValue("__envHas", new Func<string, bool>(k => env?.Variables.Any(v => v.Enabled && v.Key == k) == true));
        engine.SetValue("__envSet", new Action<string, string>((k, v) =>
        {
            if (env == null) { logs.Add($"[peringatan] pm.environment.set(\"{k}\") diabaikan: belum ada environment aktif"); return; }
            var e = env.Variables.FirstOrDefault(x => x.Key == k);
            if (e != null) { e.Value = v; e.Enabled = true; }
            else env.Variables.Add(new ApiKv { Key = k, Value = v, Enabled = true });
        }));
        engine.SetValue("__envUnset", new Action<string>(k => env?.Variables.RemoveAll(x => x.Key == k)));
        engine.SetValue("__envObject", new Func<string>(() => JsonSerializer.Serialize(
            (env?.Variables ?? []).Where(v => v.Enabled && v.Key.Length > 0).GroupBy(v => v.Key).ToDictionary(g => g.Key, g => g.Last().Value))));
        engine.SetValue("__localGet", new Func<string, string?>(k => locals.TryGetValue(k, out var v) ? v : null));
        engine.SetValue("__localSet", new Action<string, string>((k, v) => locals[k] = v));
        engine.SetValue("__localObject", new Func<string>(() => JsonSerializer.Serialize(locals)));
        engine.SetValue("__localUnset", new Action<string>(k => locals.Remove(k)));
        engine.SetValue("__resolve", new Func<string, string>(s => resolve(s)));
        engine.SetValue("__iter", run.Iteration);
        engine.SetValue("__iterCount", run.IterationCount);
        engine.SetValue("__dataGet", new Func<string, string?>(k => run.Data.TryGetValue(k, out var v) ? v : null));
        engine.SetValue("__dataObject", new Func<string>(() => JsonSerializer.Serialize(run.Data)));
        engine.SetValue("__log", new Action<string, string>((lvl, msg) =>
        {
            if (logs.Count < 500) logs.Add(lvl == "log" ? msg : $"[{lvl}] {msg}");
        }));
        engine.SetValue("__test", new Action<string, bool, string>((name, ok, detail) => tests.Add(new ApiAssertionResult(name, ok, detail))));
        engine.SetValue("__out", new Action<string>(json => outState = JsonNode.Parse(json) as JsonObject));
        engine.SetValue("__b64FromUtf8", new Func<string, string>(s => Convert.ToBase64String(Encoding.UTF8.GetBytes(s))));
        engine.SetValue("__utf8FromB64", new Func<string, string>(b => Encoding.UTF8.GetString(Convert.FromBase64String(b))));
        engine.SetValue("__latin1FromB64", new Func<string, string>(b => Encoding.Latin1.GetString(Convert.FromBase64String(b))));
        engine.SetValue("__b64FromLatin1", new Func<string, string>(s =>
        {
            if (s.Any(c => c > 0xFF)) throw new JavaScriptException("btoa: karakter di luar Latin-1 (pakai encodeURIComponent dulu)");
            return Convert.ToBase64String(Encoding.Latin1.GetBytes(s));
        }));
        engine.SetValue("__hexFromB64", new Func<string, string>(b => Convert.ToHexString(Convert.FromBase64String(b)).ToLowerInvariant()));
        engine.SetValue("__b64FromHex", new Func<string, string>(h => Convert.ToBase64String(Convert.FromHexString(h))));
        engine.SetValue("__hash", new Func<string, string, string>((alg, b64) =>
        {
            var data = Convert.FromBase64String(b64);
            return Convert.ToBase64String(alg switch
            {
                "MD5" => MD5.HashData(data), "SHA1" => SHA1.HashData(data), "SHA256" => SHA256.HashData(data),
                "SHA384" => SHA384.HashData(data), "SHA512" => SHA512.HashData(data),
                _ => throw new JavaScriptException("Algoritma hash tidak didukung: " + alg),
            });
        }));
        engine.SetValue("__hmac", new Func<string, string, string, string>((alg, keyB64, dataB64) =>
        {
            var key = Convert.FromBase64String(keyB64);
            var data = Convert.FromBase64String(dataB64);
            return Convert.ToBase64String(alg switch
            {
                "MD5" => HMACMD5.HashData(key, data), "SHA1" => HMACSHA1.HashData(key, data), "SHA256" => HMACSHA256.HashData(key, data),
                "SHA384" => HMACSHA384.HashData(key, data), "SHA512" => HMACSHA512.HashData(key, data),
                _ => throw new JavaScriptException("Algoritma HMAC tidak didukung: " + alg),
            });
        }));
        engine.SetValue("__uuid", new Func<string>(() => Guid.NewGuid().ToString()));
        engine.SetValue("__requestJson", request.ToJsonString());
        engine.SetValue("__responseJson", response?.ToJsonString() ?? "null");

        try
        {
            engine.Execute(Prelude);
            engine.Execute(script);
            engine.Execute(Epilogue);
            return new RunResult(null, tests, logs, outState);
        }
        catch (JavaScriptException e) when (e.Error.IsObject() && e.Error.AsObject().Get("name").ToString() == "SyntaxError")
        {
            return new RunResult("Sintaks script salah: " + e.Message, tests, logs, null);
        }
        catch (JavaScriptException e)
        {
            return new RunResult($"{e.Message}{(e.Location.Start.Line > 0 ? $" (baris {e.Location.Start.Line})" : "")}", tests, logs, null);
        }
        catch (Acornima.ParseErrorException e)
        {
            return new RunResult("Sintaks script salah: " + e.Message, tests, logs, null);
        }
        catch (TimeoutException) { return new RunResult($"Script melewati batas waktu {Timeout.TotalSeconds:0} detik", tests, logs, null); }
        catch (MemoryLimitExceededException) { return new RunResult("Script melewati batas memori 64 MB", tests, logs, null); }
        catch (RecursionDepthOverflowException) { return new RunResult("Rekursi script terlalu dalam", tests, logs, null); }
        catch (StatementsCountOverflowException) { return new RunResult("Script menjalankan terlalu banyak perintah (kemungkinan loop tak berujung)", tests, logs, null); }
        catch (ExecutionCanceledException) { throw new OperationCanceledException(ct); }
        catch (OperationCanceledException) { throw; }
        catch (Exception e) { return new RunResult(e.Message, tests, logs, null); }
    }

    private const string Epilogue = """
        for (const k of Object.keys(tests)) __test(k, !!tests[k], tests[k] ? 'lolos' : 'gagal');
        __out(JSON.stringify(__S));
        """;

    /// <summary>Lingkungan pm.* (subset Postman), chai-lite untuk pm.expect, CryptoJS-lite, console, btoa/atob.</summary>
    private const string Prelude = """
        'use strict';
        const __S = JSON.parse(__requestJson);
        const __R = JSON.parse(__responseJson);
        var tests = {};
        const __str = v => (v === undefined || v === null) ? '' : (typeof v === 'object' ? JSON.stringify(v) : String(v));
        const __fmt = v => { try { const s = JSON.stringify(v); return s === undefined ? String(v) : s; } catch (e) { return String(v); } };

        var console = {};
        for (const lvl of ['log', 'info', 'warn', 'error', 'debug'])
            console[lvl] = (...a) => __log(lvl, a.map(x => typeof x === 'string' ? x : __fmt(x)).join(' '));

        var btoa = s => __b64FromLatin1(String(s));
        var atob = s => __latin1FromB64(String(s));

        class AssertionError extends Error { constructor(m) { super(m); this.name = 'AssertionError'; } }
        function __deepEq(a, b) {
            if (a === b) return true;
            if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return Number.isNaN(a) && Number.isNaN(b);
            if (Array.isArray(a) !== Array.isArray(b)) return false;
            const ka = Object.keys(a), kb = Object.keys(b);
            return ka.length === kb.length && ka.every(k => __deepEq(a[k], b[k]));
        }
        function __typeOf(v) { return v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v; }

        function expect(val, msg) {
            const f = { neg: false, deep: false };
            const A = {};
            const ok = (cond, m, mn) => {
                if (f.neg ? cond : !cond) throw new AssertionError((msg ? msg + ': ' : '') + (f.neg ? (mn || m.replace(' to ', ' to not ')) : m));
                return A;
            };
            for (const c of ['to', 'be', 'been', 'is', 'that', 'which', 'and', 'has', 'have', 'with', 'at', 'of', 'same', 'does', 'still', 'also'])
                Object.defineProperty(A, c, { get: () => A });
            Object.defineProperty(A, 'not', { get: () => { f.neg = !f.neg; return A; } });
            Object.defineProperty(A, 'deep', { get: () => { f.deep = true; return A; } });
            const getter = (name, fn) => Object.defineProperty(A, name, { get: fn });
            getter('ok', () => ok(!!val, `expected ${__fmt(val)} to be truthy`, `expected ${__fmt(val)} to be falsy`));
            getter('true', () => ok(val === true, `expected ${__fmt(val)} to be true`));
            getter('false', () => ok(val === false, `expected ${__fmt(val)} to be false`));
            getter('null', () => ok(val === null, `expected ${__fmt(val)} to be null`));
            getter('undefined', () => ok(val === undefined, `expected ${__fmt(val)} to be undefined`));
            getter('NaN', () => ok(Number.isNaN(val), `expected ${__fmt(val)} to be NaN`));
            getter('exist', () => ok(val !== null && val !== undefined, `expected ${__fmt(val)} to exist`));
            getter('empty', () => ok(val !== null && val !== undefined && (typeof val === 'string' || Array.isArray(val) ? val.length === 0 : Object.keys(val).length === 0),
                `expected ${__fmt(val)} to be empty`));
            const eq = e => ok(f.deep ? __deepEq(val, e) : val === e, `expected ${__fmt(val)} to equal ${__fmt(e)}`);
            A.equal = A.equals = A.eq = eq;
            A.eql = A.eqls = e => ok(__deepEq(val, e), `expected ${__fmt(val)} to deeply equal ${__fmt(e)}`);
            A.above = A.gt = A.greaterThan = n => ok(val > n, `expected ${__fmt(val)} to be above ${n}`);
            A.below = A.lt = A.lessThan = n => ok(val < n, `expected ${__fmt(val)} to be below ${n}`);
            A.least = A.gte = n => ok(val >= n, `expected ${__fmt(val)} to be at least ${n}`);
            A.most = A.lte = n => ok(val <= n, `expected ${__fmt(val)} to be at most ${n}`);
            A.within = (a, b) => ok(val >= a && val <= b, `expected ${__fmt(val)} to be within ${a}..${b}`);
            A.include = A.includes = A.contain = A.contains = x => ok(
                typeof val === 'string' ? val.includes(x)
                : Array.isArray(val) ? val.some(v => f.deep ? __deepEq(v, x) : v === x)
                : (val && typeof val === 'object' && x && typeof x === 'object') ? Object.keys(x).every(k => __deepEq(val[k], x[k])) : false,
                `expected ${__fmt(val)} to include ${__fmt(x)}`);
            A.property = function (name, v) {
                const has = val !== null && val !== undefined && (name in Object(val));
                if (arguments.length > 1) {
                    ok(has && (f.deep ? __deepEq(val[name], v) : val[name] === v), `expected ${__fmt(val)} to have property ${__fmt(name)} of ${__fmt(v)}`);
                    return A;
                }
                ok(has, `expected ${__fmt(val)} to have property ${__fmt(name)}`);
                return f.neg ? A : expect(val[name], msg);
            };
            A.lengthOf = n => ok(val !== null && val !== undefined && val.length === n, `expected ${__fmt(val)} to have length ${n} but got ${val && val.length}`);
            A.a = A.an = t => ok(__typeOf(val) === String(t).toLowerCase(), `expected ${__fmt(val)} to be a ${t} (got ${__typeOf(val)})`);
            A.match = re => ok(re.test(String(val)), `expected ${__fmt(val)} to match ${re}`);
            A.oneOf = list => ok(list.some(x => f.deep ? __deepEq(x, val) : x === val), `expected ${__fmt(val)} to be one of ${__fmt(list)}`);
            A.instanceOf = A.instanceof = C => ok(val instanceof C, `expected ${__fmt(val)} to be an instance of ${C && C.name}`);
            A.keys = (...ks) => { const list = ks.length === 1 && Array.isArray(ks[0]) ? ks[0] : ks;
                return ok(val && list.every(k => k in Object(val)), `expected ${__fmt(val)} to have keys ${__fmt(list)}`); };
            A.string = s => ok(typeof val === 'string' && val.includes(s), `expected ${__fmt(val)} to contain string ${__fmt(s)}`);
            return A;
        }

        function __kvList(arr) {
            const find = k => arr.find(x => !x.disabled && x.key.toLowerCase() === String(k).toLowerCase());
            return {
                get: k => { const h = find(k); return h ? h.value : undefined; },
                has: (k, v) => { const h = find(k); return !!h && (v === undefined || h.value === String(v)); },
                add: h => { arr.push({ key: String(h.key), value: __str(h.value), disabled: !!h.disabled }); },
                upsert: h => { const e = arr.find(x => x.key.toLowerCase() === String(h.key).toLowerCase());
                    if (e) { e.value = __str(h.value); e.disabled = false; } else arr.push({ key: String(h.key), value: __str(h.value), disabled: false }); },
                remove: k => { for (let i = arr.length - 1; i >= 0; i--) if (arr[i].key.toLowerCase() === String(k).toLowerCase()) arr.splice(i, 1); },
                toObject: () => { const o = {}; for (const x of arr) if (!x.disabled) o[x.key] = x.value; return o; },
                all: () => arr.filter(x => !x.disabled).map(x => ({ key: x.key, value: x.value })),
                each: fn => arr.filter(x => !x.disabled).forEach(x => fn({ key: x.key, value: x.value })),
                count: () => arr.filter(x => !x.disabled).length,
            };
        }

        const __env = {
            get name() { return __envName; },
            get: k => { const v = __envGet(String(k)); return v === null ? undefined : v; },
            set: (k, v) => __envSet(String(k), __str(v)),
            unset: k => __envUnset(String(k)),
            has: k => __envHas(String(k)),
            toObject: () => JSON.parse(__envObject()),
            replaceIn: s => __resolve(String(s)),
        };
        const __vars = {
            get: k => { const l = __localGet(String(k)); if (l !== null) return l; const d = __dataGet(String(k)); if (d !== null) return d; return __env.get(k); },
            set: (k, v) => __localSet(String(k), __str(v)),
            unset: k => __localUnset(String(k)),
            has: k => __localGet(String(k)) !== null || __dataGet(String(k)) !== null || __env.has(k),
            toObject: () => Object.assign(__env.toObject(), JSON.parse(__dataObject()), JSON.parse(__localObject())),
            replaceIn: s => __resolve(String(s)),
        };

        const __urlObj = {
            toString: () => __S.url,
            update: v => { __S.url = String(v); },
            query: __kvList(__S.params),
            getHost: () => { const m = /^[a-z]+:\/\/([^\/:?#]+)/i.exec(__S.url); return m ? m[1] : ''; },
        };
        const __request = {
            get method() { return __S.method; }, set method(v) { __S.method = String(v).toUpperCase(); },
            get name() { return __S.name; },
            headers: __kvList(__S.headers),
            body: {
                get mode() { return __S.body.mode; },
                get raw() { return __S.body.raw; }, set raw(v) { __S.body.raw = __str(v); },
                update: v => { __S.body.raw = __str(v); },
                toString: () => __S.body.raw,
            },
            addHeader: h => __request.headers.add(h),
            removeHeader: k => __request.headers.remove(k),
            addQueryParams: list => (Array.isArray(list) ? list : [list]).forEach(q => __urlObj.query.add(q)),
        };
        Object.defineProperty(__request, 'url', { get: () => __urlObj, set: v => { __S.url = String(v); } });

        let __response;
        if (__R) {
            const statusChecks = {
                get ok() { if (__R.code < 200 || __R.code > 299) throw new AssertionError(`expected response to be ok (2xx) but got ${__R.code}`); return true; },
                get success() { return statusChecks.ok; },
                get error() { if (__R.code < 400) throw new AssertionError(`expected response to be an error (4xx/5xx) but got ${__R.code}`); return true; },
                get clientError() { if (__R.code < 400 || __R.code > 499) throw new AssertionError(`expected 4xx but got ${__R.code}`); return true; },
                get serverError() { if (__R.code < 500) throw new AssertionError(`expected 5xx but got ${__R.code}`); return true; },
                get json() { try { JSON.parse(__R.body); } catch (e) { throw new AssertionError('expected response body to be valid JSON'); } return true; },
            };
            __response = {
                code: __R.code, status: __R.status, responseTime: __R.responseTime, responseSize: __R.responseSize,
                headers: __kvList(__R.headers),
                text: () => __R.body,
                json: () => JSON.parse(__R.body),
                to: {
                    have: {
                        status: s => { if (typeof s === 'number' ? __R.code !== s : __R.status !== s)
                            throw new AssertionError(`expected response to have status ${s} but got ${__R.code} ${__R.status}`); return true; },
                        header: (k, v) => { const h = __response.headers.get(k);
                            if (h === undefined) throw new AssertionError(`expected response to have header ${k}`);
                            if (v !== undefined && h !== String(v)) throw new AssertionError(`expected header ${k} to be ${v} but got ${h}`); return true; },
                        body: b => { if (b === undefined ? __R.body.length === 0 : __R.body !== String(b)) throw new AssertionError('response body does not match'); return true; },
                        jsonBody: (path, v) => { const j = JSON.parse(__R.body); if (path === undefined) return true;
                            const got = String(path).split('.').reduce((o, k) => o == null ? undefined : o[k], j);
                            if (got === undefined) throw new AssertionError(`expected JSON body to have ${path}`);
                            if (v !== undefined && !__deepEq(got, v)) throw new AssertionError(`expected ${path} to be ${__fmt(v)} but got ${__fmt(got)}`); return true; },
                    },
                    be: statusChecks,
                },
            };
        }

        var pm = {
            environment: __env,
            variables: __vars,
            collectionVariables: __env,  // GoShell: variabel koleksi & global disimpan di environment aktif
            globals: __env,
            request: __request,
            response: __response,
            info: { get requestName() { return __S.name; }, iteration: __iter, iterationCount: __iterCount, eventName: __R ? 'test' : 'prerequest' },
            iterationData: {
                get: k => { const v = __dataGet(String(k)); return v === null ? undefined : v; },
                has: k => __dataGet(String(k)) !== null,
                toObject: () => JSON.parse(__dataObject()),
                toJSON: () => JSON.parse(__dataObject()),
            },
            expect: expect,
            test: (name, fn) => {
                try { const r = fn && fn(); __test(String(name), true, 'lolos'); return r; }
                catch (e) { __test(String(name), false, e && e.message ? e.message : String(e)); }
            },
            sendRequest: () => { throw new Error('pm.sendRequest belum didukung di GoShell'); },
        };
        pm.test.skip = name => __test(String(name) + ' (dilewati)', true, 'dilewati');

        var postman = {
            setEnvironmentVariable: (k, v) => __env.set(k, v),
            getEnvironmentVariable: k => __env.get(k),
            clearEnvironmentVariable: k => __env.unset(k),
            setGlobalVariable: (k, v) => __env.set(k, v),
            getGlobalVariable: k => __env.get(k),
        };
        var environment = __env.toObject();
        var globals = environment;
        var request = { url: __S.url, method: __S.method, headers: __request.headers.toObject(), data: __S.body.raw, name: __S.name };
        var responseBody, responseCode, responseHeaders, responseTime;
        if (__R) {
            responseBody = __R.body;
            responseCode = { code: __R.code, name: __R.status };
            responseHeaders = __response.headers.toObject();
            responseTime = __R.responseTime;
        }

        // CryptoJS-lite: hash/HMAC + enc Hex/Base64/Utf8/Latin1 (subset crypto-js yang lazim dipakai script Postman)
        const __WA = b64 => ({ __b64: b64, sigBytes: atob(b64).length,
            toString(enc) { return (enc || CryptoJS.enc.Hex).stringify(this); },
            concat(o) { return __WA(btoa(atob(this.__b64) + atob(__toWA(o).__b64))); } });
        const __toWA = x => (x && x.__b64 !== undefined) ? x : __WA(__b64FromUtf8(String(x)));
        var CryptoJS = {
            enc: {
                Hex: { stringify: w => __hexFromB64(w.__b64), parse: h => __WA(__b64FromHex(String(h))) },
                Base64: { stringify: w => w.__b64, parse: s => __WA(String(s)) },
                Utf8: { stringify: w => __utf8FromB64(w.__b64), parse: s => __WA(__b64FromUtf8(String(s))) },
                Latin1: { stringify: w => atob(w.__b64), parse: s => __WA(btoa(String(s))) },
            },
        };
        for (const a of ['MD5', 'SHA1', 'SHA256', 'SHA384', 'SHA512']) {
            CryptoJS[a] = m => __WA(__hash(a, __toWA(m).__b64));
            CryptoJS['Hmac' + a] = (m, k) => __WA(__hmac(a, __toWA(k).__b64, __toWA(m).__b64));
        }
        var require = name => {
            if (name === 'crypto-js') return CryptoJS;
            if (name === 'uuid') return { v4: __uuid };
            throw new Error(`require('${name}') tidak didukung di GoShell (tersedia: crypto-js, uuid)`);
        };
        """;
}
