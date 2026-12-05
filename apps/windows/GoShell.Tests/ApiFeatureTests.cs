using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using GoShell;

/// <summary>Uji fitur API Client Windows: folder bertingkat (`Core/ApiFolders.cs`) autentikasi (`Core/ApiAuth.cs`), dan script (`Core/ApiScripts.cs`).</summary>
internal static class ApiFeatureTests
{
    private static void Eq<T>(T expected, T actual, string what)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new Exception($"{what}: diharapkan «{expected}», didapat «{actual}»");
    }

    private static ApiRequestItem R(string name, string col) => new() { Name = name, Collection = col };

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("api folder: path dinormalkan (spasi, garis miring ganda, kosong = Umum)", () =>
        {
            Eq("A / B / C", ApiFolders.Normalize(" A/B /  C "), "normalisasi");
            Eq("A / B", ApiFolders.Normalize("A // B/"), "segmen kosong");
            Eq("Umum", ApiFolders.Normalize(""), "kosong");
            Eq("Umum", ApiFolders.Normalize(null), "null");
            Eq("A / B", ApiFolders.Join("A", "B"), "join");
            Eq("A", ApiFolders.Parent("A / B"), "parent");
            Eq(null, ApiFolders.Parent("A"), "parent teratas");
            Eq("B", ApiFolders.Leaf("A / B"), "leaf");
            Eq(2, ApiFolders.Depth("A/B/C"), "kedalaman");
        });

        yield return ("api folder: IsUnder tidak salah cocok dengan nama berawalan sama", () =>
        {
            Eq(true, ApiFolders.IsUnder("Auth / Token", "auth"), "anak (abaikan huruf besar)");
            Eq(true, ApiFolders.IsUnder("Auth", "Auth"), "diri sendiri");
            Eq(false, ApiFolders.IsUnder("Authz / X", "Auth"), "awalan nama mirip");
            Eq(false, ApiFolders.IsUnder("Auth", "Auth / Token"), "induk bukan anak");
        });

        yield return ("api folder: Reparent memindah/ganti nama subtree, path lain tetap", () =>
        {
            Eq("Baru / Token / X", ApiFolders.Reparent("Lama / Token / X", "Lama", "Baru"), "subtree");
            Eq("Lain", ApiFolders.Reparent("Lain", "Lama", "Baru"), "di luar folder");
            Eq("P / Q / Token", ApiFolders.Reparent("Auth / Token", "Auth", "P / Q"), "pindah ke folder lain");
        });

        yield return ("api folder: pohon mengikuti urutan kemunculan & menghitung request rekursif", () =>
        {
            var reqs = new List<ApiRequestItem>
            {
                R("r1", "SIMPEG / Auth"), R("r2", "SIMPEG"), R("r3", "Besign"), R("r4", "simpeg / auth / Token"), R("r5", "SIMPEG / Pegawai"),
            };
            var tree = ApiFolders.BuildTree(reqs);
            Eq(2, tree.Count, "jumlah koleksi");
            Eq("SIMPEG", tree[0].Name, "koleksi pertama");
            Eq(4, tree[0].AllRequests().Count, "request rekursif SIMPEG");
            Eq("r2", tree[0].Requests.Single().Name, "request langsung di koleksi");
            Eq("Auth", tree[0].Children[0].Name, "folder pertama");
            Eq("SIMPEG / Auth / Token", tree[0].Children[0].Children[0].Path, "path subfolder (huruf dari kemunculan pertama)");
            Eq("Pegawai", tree[0].Children[1].Name, "folder kedua");
            var all = ApiFolders.AllFolders(reqs);
            Eq(true, all.Contains("SIMPEG / Auth / Token") && all.Contains("Besign") && all.Count == 5, "daftar semua folder");
        });

        yield return ("api folder: path relatif untuk ekspor subfolder", () =>
        {
            Eq("Token|X", string.Join("|", ApiFolders.Relative("A / Auth / Token / X", "A / Auth")), "relatif");
            Eq(0, ApiFolders.Relative("A / Auth", "A / Auth").Length, "langsung di folder");
        });
        yield return ("api auth: JWT HS256 cocok dengan contoh jwt.io", () =>
        {
            var tok = ApiAuth.SignJwt("HS256", "your-256-bit-secret", false,
                "{\"sub\":\"1234567890\",\"name\":\"John Doe\",\"iat\":1516239022}", addIat: false, expSecs: 0);
            Eq("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c", tok, "token");
        });

        yield return ("api auth: JWT iat/exp otomatis tidak menimpa klaim yang sudah ada", () =>
        {
            var now = DateTimeOffset.FromUnixTimeSeconds(1_700_000_000);
            var p1 = ApiAuth.DecodeJwt(ApiAuth.SignJwt("HS256", "k", false, "{\"sub\":\"a\"}", true, 600, now))!.Value.Payload;
            Eq("{\"sub\":\"a\",\"iat\":1700000000,\"exp\":1700000600}", p1, "iat + exp");
            var p2 = ApiAuth.DecodeJwt(ApiAuth.SignJwt("HS256", "k", false, "{\"iat\":5,\"exp\":9}", true, 600, now))!.Value.Payload;
            Eq("{\"iat\":5,\"exp\":9}", p2, "klaim manual dipertahankan");
            var b64 = ApiAuth.SignJwt("HS256", Convert.ToBase64String(Encoding.UTF8.GetBytes("k")), true, "{}", false, 0);
            Eq(ApiAuth.SignJwt("HS256", "k", false, "{}", false, 0), b64, "secret base64 = secret teks yang sama");
        });

        yield return ("api auth: JWT RS256 & ES256 bisa diverifikasi dengan public key", () =>
        {
            using var rsa = RSA.Create(2048);
            var t1 = ApiAuth.SignJwt("RS256", rsa.ExportPkcs8PrivateKeyPem(), false, "{\"a\":1}", false, 0).Split('.');
            Eq(true, rsa.VerifyData(Encoding.ASCII.GetBytes(t1[0] + "." + t1[1]), ApiAuth.FromB64Url(t1[2]), HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1), "verifikasi RS256");
            using var ec = ECDsa.Create(ECCurve.NamedCurves.nistP256);
            var t2 = ApiAuth.SignJwt("ES256", ec.ExportECPrivateKeyPem(), false, "{\"a\":1}", false, 0).Split('.');
            var sig = ApiAuth.FromB64Url(t2[2]);
            Eq(64, sig.Length, "panjang tanda tangan ES256 (r||s)");
            Eq(true, ec.VerifyData(Encoding.ASCII.GetBytes(t2[0] + "." + t2[1]), sig, HashAlgorithmName.SHA256), "verifikasi ES256");
        });

        yield return ("api auth: JWT dengan input salah memberi pesan jelas", () =>
        {
            foreach (var (alg, secret, payload, want) in new[]
            {
                ("HS256", "k", "[1]", "objek JSON"), ("HS256", "k", "{rusak", "bukan JSON"), ("HS256", "", "{}", "Secret JWT kosong"),
                ("RS256", "bukan pem", "{}", "PEM"), ("XX1", "k", "{}", "tidak didukung"),
            })
            {
                try { ApiAuth.SignJwt(alg, secret, false, payload, false, 0); throw new Exception($"{alg}/{payload}: seharusnya gagal"); }
                catch (InvalidOperationException e) when (e.Message.Contains(want)) { }
            }
        });

        yield return ("api auth: PKCE S256 sesuai contoh RFC 7636", () =>
        {
            Eq("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", ApiAuth.PkceChallenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "challenge");
            var (v, c) = ApiAuth.CreatePkce();
            Eq(43, v.Length, "panjang verifier");
            Eq(ApiAuth.PkceChallenge(v), c, "pasangan acak konsisten");
        });

        yield return ("api auth: header Cookie dari teks bebas / salinan DevTools", () =>
        {
            Eq("a=1; b=2", ApiAuth.CookieHeader("Cookie: a=1; b=2"), "salinan DevTools");
            Eq("a=1; b=x=y", ApiAuth.CookieHeader("a=1\n# komentar\n\nb=x=y;"), "per baris + komentar");
            Eq("", ApiAuth.CookieHeader("  "), "kosong");
        });

        yield return ("api auth: URL otorisasi & redirect loopback", () =>
        {
            var u = ApiAuth.BuildAuthorizeUrl("https://sso.x/auth?tenant=1", "cli d", "http://127.0.0.1:5000/callback", "openid profile", "st", "ch");
            Eq("https://sso.x/auth?tenant=1&response_type=code&client_id=cli%20d&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback&state=st&scope=openid%20profile&code_challenge=ch&code_challenge_method=S256", u, "url");
            Eq(true, ApiAuth.TryParseLoopbackRedirect("http://localhost:8765/cb", out _), "localhost");
            Eq(true, ApiAuth.TryParseLoopbackRedirect("http://127.0.0.1:1/cb", out _), "127.0.0.1");
            Eq(false, ApiAuth.TryParseLoopbackRedirect("https://127.0.0.1:1/cb", out _), "https ditolak (listener tidak memakai TLS)");
            Eq(false, ApiAuth.TryParseLoopbackRedirect("http://evil.com:80/cb", out _), "host luar ditolak");
        });

        yield return ("api auth: respons token OAuth dibaca, error server diteruskan", () =>
        {
            var now = DateTimeOffset.FromUnixTimeMilliseconds(1_000_000);
            var t = ApiAuth.ParseTokenResponse(200, "{\"access_token\":\"A\",\"refresh_token\":\"R\",\"expires_in\":\"60\"}", now);
            Eq("A", t.AccessToken, "access");
            Eq("R", t.RefreshToken, "refresh");
            Eq(1_060_000L, t.ExpiresAtMs, "kedaluwarsa (expires_in string)");
            Eq(0L, ApiAuth.ParseTokenResponse(200, "{\"access_token\":\"A\"}").ExpiresAtMs, "tanpa expires_in");
            try { ApiAuth.ParseTokenResponse(400, "{\"error\":\"invalid_grant\",\"error_description\":\"kode kedaluwarsa\"}"); throw new Exception("harus gagal"); }
            catch (InvalidOperationException e) { Eq("invalid_grant: kode kedaluwarsa", e.Message, "pesan error"); }
            try { ApiAuth.ParseTokenResponse(502, "<html>"); throw new Exception("harus gagal"); }
            catch (InvalidOperationException e) when (e.Message.StartsWith("HTTP 502")) { }
            Eq(true, ApiAuth.IsExpiring(1_020_000, now), "kedaluwarsa dalam 30 detik");
            Eq(false, ApiAuth.IsExpiring(1_100_000, now), "masih berlaku");
            Eq(false, ApiAuth.IsExpiring(0, now), "tidak diketahui = tidak di-refresh");
        });
        yield return ("api script: pre-request mengubah environment, header, URL, dan variabel lokal", () =>
        {
            var env = new ApiEnvironment { Name = "Dev", Variables = [new ApiKv { Key = "base", Value = "https://x", IsSecret = true }] };
            var req = new ApiRequestItem { Url = "{{base}}/a", Method = "get", Headers = [new ApiKv { Key = "X-Old", Value = "1" }] };
            var locals = new Dictionary<string, string>();
            var r = ApiScripts.RunPreRequest("""
                pm.environment.set("ts", 123);
                pm.environment.set("base", pm.environment.get("base") + "/v2");
                pm.variables.set("page", 2);
                pm.request.headers.upsert({ key: "X-Sig", value: CryptoJS.SHA256("abc").toString() });
                pm.request.headers.remove("x-old");
                pm.request.url = pm.request.url.toString() + "?q=1";
                pm.request.method = "post";
                pm.request.body.raw = JSON.stringify({ a: 1 });
                console.log("env", pm.environment.name, { n: 1 });
                """, req, env, s => s, locals);
            Eq(null, r.Error, "error");
            Eq("123", env.Variables.Single(v => v.Key == "ts").Value, "env.set angka jadi string");
            Eq("https://x/v2", env.Variables.Single(v => v.Key == "base").Value, "env diperbarui");
            Eq(true, env.Variables.Single(v => v.Key == "base").IsSecret, "IsSecret dipertahankan");
            Eq("2", locals["page"], "variabel lokal");
            Eq("X-Sig=ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", string.Join(",", req.Headers.Select(h => $"{h.Key}={h.Value}")), "header");
            Eq("{{base}}/a?q=1", req.Url, "url");
            Eq("POST", req.Method, "method");
            Eq("{\"a\":1}", req.BodyText, "body");
            Eq("json", req.BodyKind, "body none -> json");
            Eq("env Dev {\"n\":1}", r.Logs.Single(), "console.log");
        });

        yield return ("api script: tes pm.test/pm.expect, status, JSON, header, dan tests[] lama", () =>
        {
            var env = new ApiEnvironment { Name = "Dev" };
            var resp = new ApiScriptResponse(201, "Created", 42, 30, [("Content-Type", "application/json; charset=utf-8")], "{\"id\":7,\"tags\":[\"a\",\"b\"],\"user\":{\"name\":\"Ani\"}}");
            var r = ApiScripts.RunTests("""
                pm.test("status", () => pm.response.to.have.status(201));
                pm.test("ok", () => pm.response.to.be.ok);
                pm.test("json", () => {
                    const j = pm.response.json();
                    pm.expect(j).to.have.property("id", 7);
                    pm.expect(j.tags).to.include("b").and.to.have.lengthOf(2);
                    pm.expect(j.user).to.eql({ name: "Ani" });
                    pm.expect(j.id).to.be.a("number").and.above(5);
                    pm.expect(j.missing).to.not.exist;
                });
                pm.test("header", () => pm.expect(pm.response.headers.get("content-type")).to.include("json"));
                pm.test("gagal", () => pm.expect(pm.response.code).to.equal(200));
                pm.test("waktu", () => pm.expect(pm.response.responseTime).to.be.below(100));
                tests["legacy"] = responseCode.code === 201 && JSON.parse(responseBody).id === 7;
                pm.environment.set("uid", pm.response.json().id);
                """, new ApiRequestItem(), resp, env, s => s, []);
            Eq(null, r.Error, "error");
            Eq("status:True,ok:True,json:True,header:True,gagal:False,waktu:True,legacy:True", string.Join(",", r.Tests.Select(t => $"{t.Label}:{t.Passed}")), "hasil");
            Eq("expected 201 to equal 200", r.Tests.Single(t => t.Label == "gagal").Detail, "pesan gagal");
            Eq("7", env.Variables.Single(v => v.Key == "uid").Value, "env dari tes");
        });

        yield return ("api script: CryptoJS-lite cocok dengan vektor standar", () =>
        {
            var r = ApiScripts.RunTests("""
                const C = require('crypto-js');
                pm.test("hmac", () => pm.expect(C.HmacSHA256("The quick brown fox jumps over the lazy dog", "key").toString())
                    .to.equal("f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"));
                pm.test("md5", () => pm.expect(C.MD5("").toString()).to.equal("d41d8cd98f00b204e9800998ecf8427e"));
                pm.test("b64", () => pm.expect(C.enc.Base64.stringify(C.enc.Utf8.parse("hello"))).to.equal("aGVsbG8="));
                pm.test("hmac b64", () => pm.expect(C.HmacSHA1("a", "k").toString(C.enc.Base64).length).to.equal(28));
                pm.test("btoa", () => pm.expect(atob(btoa("user:pass"))).to.equal("user:pass"));
                """, new ApiRequestItem(), new ApiScriptResponse(200, "OK", 1, 0, [], ""), null, s => s, []);
            Eq(null, r.Error, "error");
            Eq(true, r.Tests.Count == 5 && r.Tests.All(t => t.Passed), string.Join("; ", r.Tests.Select(t => $"{t.Label}={t.Passed} {t.Detail}")));
        });

        yield return ("api script: sandbox — sintaks salah, require asing, loop tak berujung, tanpa environment", () =>
        {
            var req = new ApiRequestItem();
            var e1 = ApiScripts.RunPreRequest("pm.environment.set(", req, null, s => s, []).Error;
            Eq(true, e1 != null && e1.StartsWith("Sintaks script salah"), "sintaks: " + e1);
            var e2 = ApiScripts.RunPreRequest("require('fs')", req, null, s => s, []).Error;
            Eq(true, e2 != null && e2.Contains("tidak didukung"), "require: " + e2);
            var e3 = ApiScripts.RunPreRequest("System.IO.File.ReadAllText('C:/x')", req, null, s => s, []).Error;
            Eq(true, e3 != null, "akses CLR ditolak");
            var sw = System.Diagnostics.Stopwatch.StartNew();
            var e4 = ApiScripts.RunPreRequest("while (true) {}", req, null, s => s, []).Error;
            Eq(true, e4 != null && sw.Elapsed < TimeSpan.FromSeconds(8), $"loop dihentikan: {e4} ({sw.Elapsed.TotalSeconds:0.0} dtk)");
            var r5 = ApiScripts.RunPreRequest("pm.environment.set('a', 1)", req, null, s => s, []);
            Eq(true, r5.Error == null && r5.Logs.Single().Contains("belum ada environment aktif"), "tanpa env: peringatan");
        });
    }
}
