using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using GoShell;

/// <summary>Uji runner berkas data (`Core/ApiRunData.cs`), impor OpenAPI/Swagger YAML & HAR (`Core/ApiImporters.cs`), dan sertifikat klien mTLS (`Core/ApiAuth.cs`).</summary>
internal static class ApiImportRunnerTests
{
    private static void Eq<T>(T expected, T actual, string what)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new Exception($"{what}: diharapkan «{expected}», didapat «{actual}»");
    }

    private static List<ApiRequestItem> ImportOpenApiText(string text)
    {
        using var doc = JsonDocument.Parse(ApiImporters.NormalizeToJson(text));
        return ApiImporters.ImportOpenApi(doc.RootElement);
    }

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("api runner: CSV — kutip, koma & baris baru dalam kutip, pemisah titik koma, BOM", () =>
        {
            var rows = ApiRunData.Parse("\uFEFFemail,nama,catatan\r\na@b.c,\"Ani, S.Kom\",\"baris1\nbaris2\"\r\nx@y.z,Budi,\"kata \"\"kutip\"\"\"\r\n\r\n", "data.csv");
            Eq(2, rows.Count, "jumlah baris (baris kosong diabaikan)");
            Eq("Ani, S.Kom", rows[0]["nama"], "koma dalam kutip");
            Eq("baris1\nbaris2", rows[0]["catatan"], "baris baru dalam kutip");
            Eq("kata \"kutip\"", rows[1]["catatan"], "kutip ganda di-escape");
            var semi = ApiRunData.Parse("id;kode\n1;A\n2;B", "x.csv");
            Eq("B", semi[1]["kode"], "pemisah titik koma");
            var shortRow = ApiRunData.Parse("a,b,c\n1", "x.csv");
            Eq("", shortRow[0]["c"], "kolom kurang = kosong");
            var bad = false;
            try { ApiRunData.Parse("a\n\"tidak ditutup", "x.csv"); } catch (InvalidOperationException) { bad = true; }
            Eq(true, bad, "kutip tidak ditutup ditolak");
        });

        yield return ("api runner: JSON data, jumlah iterasi & baris per iterasi, laporan", () =>
        {
            var rows = ApiRunData.Parse("[{\"id\": 7, \"aktif\": true, \"nama\": \"Ani\", \"tags\": [1,2]}, {\"id\": 8}]", "data.json");
            Eq("7", rows[0]["id"], "angka jadi teks");
            Eq("true", rows[0]["aktif"], "bool jadi teks");
            Eq("[1,2]", rows[0]["tags"], "array jadi JSON");
            Eq(1, ApiRunData.Parse("{\"a\":1}", "x.json").Count, "objek tunggal = satu iterasi");
            Eq(2, ApiRunData.IterationCount(0, 2), "iterasi bawaan = jumlah baris");
            Eq(5, ApiRunData.IterationCount(5, 2), "iterasi pilihan pengguna");
            Eq(1, ApiRunData.IterationCount(0, 0), "tanpa data = 1");
            Eq("8", ApiRunData.RowFor(rows, 4)["id"], "iterasi melebihi baris memakai baris terakhir");
            var report = JsonDocument.Parse(ApiRunData.ReportJson("Koleksi", DateTimeOffset.UnixEpoch, 1234, 2,
            [
                new ApiRunEntry(0, "Login", "POST", "https://x/login", 200, 10, true, null, [new ApiAssertionResult("ok", true, "lolos")]),
                new ApiRunEntry(1, "Login", "POST", "https://x/login", 500, 30, false, null, [new ApiAssertionResult("ok", false, "gagal")]),
                new ApiRunEntry(1, "Chat", "WS", "ws://x", 0, 0, true, null, [], Skipped: true),
            ])).RootElement.GetProperty("summary");
            Eq(2, report.GetProperty("requests").GetInt32(), "request (tanpa yang dilewati)");
            Eq(1, report.GetProperty("failed").GetInt32(), "gagal");
            Eq(1, report.GetProperty("skipped").GetInt32(), "dilewati");
            Eq(1, report.GetProperty("testsFailed").GetInt32(), "tes gagal");
            Eq(20L, report.GetProperty("avgMs").GetInt64(), "rata-rata");
        });

        yield return ("api runner: pm.iterationData, pm.info.iteration & {{kolom}} dari berkas data", () =>
        {
            var ctx = new ApiRunContext(2, 5, new Dictionary<string, string> { ["email"] = "ani@x.id", ["token"] = "dari-data" });
            var locals = new Dictionary<string, string>();
            var req = new ApiRequestItem { Url = "https://x/{{email}}" };
            var env = new ApiEnvironment { Variables = [new ApiKv { Key = "token", Value = "dari-env" }] };
            var r = ApiScripts.RunPreRequest("""
                pm.variables.set('iter', pm.info.iteration + '/' + pm.info.iterationCount);
                pm.variables.set('mail', pm.iterationData.get('email'));
                pm.variables.set('tok', pm.variables.get('token'));
                pm.variables.set('ada', String(pm.iterationData.has('nope')));
                """, req, env, s => s, locals, default, ctx);
            Eq(null, r.Error, "error");
            Eq("2/5", locals["iter"], "pm.info.iteration");
            Eq("ani@x.id", locals["mail"], "pm.iterationData.get");
            Eq("dari-data", locals["tok"], "data mengalahkan environment");
            Eq("false", locals["ada"], "has");
        });

        yield return ("api impor: YAML → JSON (tipe skalar, kutip, anchor & merge key, pelindung alias berlebihan)", () =>
        {
            var j = JsonDocument.Parse(ApiImporters.YamlToJson("""
                base: &b
                  port: 8080
                  ssl: true
                srv:
                  <<: *b
                  name: "123"
                  ratio: 0.5
                  none: ~
                  list: [a, 2]
                """)).RootElement;
            Eq(8080, j.GetProperty("srv").GetProperty("port").GetInt32(), "merge key + angka");
            Eq(JsonValueKind.True, j.GetProperty("srv").GetProperty("ssl").ValueKind, "bool");
            Eq("123", j.GetProperty("srv").GetProperty("name").GetString(), "angka berkutip tetap teks");
            Eq(0.5, j.GetProperty("srv").GetProperty("ratio").GetDouble(), "desimal");
            Eq(JsonValueKind.Null, j.GetProperty("srv").GetProperty("none").ValueKind, "null");
            Eq(2, j.GetProperty("srv").GetProperty("list")[1].GetInt32(), "flow sequence");
            var bomb = "a: &a [x,x,x,x,x,x,x,x,x,x]\nb: &b [*a,*a,*a,*a,*a,*a,*a,*a,*a,*a]\nc: &c [*b,*b,*b,*b,*b,*b,*b,*b,*b,*b]\n"
                + "d: &d [*c,*c,*c,*c,*c,*c,*c,*c,*c,*c]\ne: &e [*d,*d,*d,*d,*d,*d,*d,*d,*d,*d]\nf: [*e,*e,*e,*e,*e,*e,*e,*e,*e,*e]\n";
            var stopped = false;
            try { ApiImporters.YamlToJson(bomb); } catch (InvalidOperationException) { stopped = true; }
            Eq(true, stopped, "alias berlapis dihentikan");
        });

        yield return ("api impor: OpenAPI 3 YAML — server var, path param, contoh body dari $ref, auth bearer & OAuth2", () =>
        {
            var reqs = ImportOpenApiText("""
                openapi: 3.0.3
                info: { title: SIMPEG API }
                servers:
                  - url: https://{env}.contoh.go.id/v1
                    variables: { env: { default: api } }
                security: [ { bearerAuth: [] } ]
                components:
                  securitySchemes:
                    bearerAuth: { type: http, scheme: bearer }
                    oauth: { type: oauth2, flows: { clientCredentials: { tokenUrl: https://sso/token, scopes: { read: r } } } }
                  schemas:
                    Pegawai:
                      type: object
                      properties:
                        id: { type: integer, readOnly: true }
                        nip: { type: string, example: "1987" }
                        email: { type: string, format: email }
                        atasan: { $ref: '#/components/schemas/Pegawai' }
                paths:
                  /pegawai/{nip}:
                    parameters:
                      - { name: nip, in: path, required: true, schema: { type: string } }
                    get:
                      tags: [Pegawai]
                      operationId: getPegawai
                      parameters:
                        - { name: expand, in: query, schema: { type: string, enum: [unit, jabatan] } }
                    put:
                      summary: Ubah pegawai
                      security: [ { oauth: [read] } ]
                      requestBody:
                        content:
                          application/json:
                            schema: { $ref: '#/components/schemas/Pegawai' }
                  /unggah:
                    post:
                      security: [ {} ]
                      requestBody:
                        content:
                          application/octet-stream: { schema: { type: string, format: binary } }
                """);
            Eq(3, reqs.Count, "jumlah operasi");
            var get = reqs.Single(r => r.Method == "GET");
            Eq("getPegawai", get.Name, "nama dari operationId");
            Eq("SIMPEG API / Pegawai", get.Collection, "folder dari tag");
            Eq("https://api.contoh.go.id/v1/pegawai/{{nip}}", get.Url, "server var + path param");
            Eq("unit", get.Params.Single().Value, "contoh query dari enum");
            Eq("bearer", get.AuthKind, "security global");
            var put = reqs.Single(r => r.Method == "PUT");
            var body = JsonDocument.Parse(put.BodyText).RootElement;
            Eq("1987", body.GetProperty("nip").GetString(), "contoh dari example");
            Eq("user@example.com", body.GetProperty("email").GetString(), "format email");
            Eq(false, body.TryGetProperty("id", out _), "readOnly dilewati");
            Eq(JsonValueKind.Null, body.GetProperty("atasan").ValueKind, "$ref ke diri sendiri dihentikan (null) tanpa macet");
            Eq("oauth2", put.AuthKind, "security operasi");
            Eq("client_credentials", put.OAuthGrant, "alur OAuth2");
            Eq("https://sso/token", put.OAuthTokenUrl, "token URL");
            var up = reqs.Single(r => r.Method == "POST");
            Eq("binary", up.BodyKind, "octet-stream jadi body biner");
            Eq("", up.BodyFile, "path berkas tidak diisi dari berkas impor");
            Eq("none", up.AuthKind, "security: [{}] = tanpa auth");
        });

        yield return ("api impor: Swagger 2.0 — host/basePath, body param, formData file, apiKey query", () =>
        {
            var reqs = ImportOpenApiText("""
                {"swagger":"2.0","info":{"title":"Lama"},"host":"old.example.com","basePath":"/api","schemes":["http","https"],
                 "securityDefinitions":{"k":{"type":"apiKey","name":"key","in":"query"}},
                 "definitions":{"Login":{"type":"object","properties":{"user":{"type":"string"},"remember":{"type":"boolean"}}}},
                 "paths":{
                   "/login":{"post":{"security":[{"k":[]}],"parameters":[{"in":"body","name":"b","schema":{"$ref":"#/definitions/Login"}}]}},
                   "/foto":{"post":{"consumes":["multipart/form-data"],"parameters":[
                      {"in":"formData","name":"judul","type":"string"},{"in":"formData","name":"file","type":"file"}]}}}}
                """);
            var login = reqs.Single(r => r.Url.EndsWith("/login"));
            Eq("https://old.example.com/api/login", login.Url, "skema https diutamakan");
            Eq(true, JsonDocument.Parse(login.BodyText).RootElement.GetProperty("remember").GetBoolean(), "contoh body dari definitions");
            Eq("apikey", login.AuthKind, "apiKey");
            Eq("query", login.ApiKeyIn, "apiKey di query");
            var foto = reqs.Single(r => r.Url.EndsWith("/foto"));
            Eq("multipart", foto.BodyKind, "formData file = multipart");
            Eq("judul,file", string.Join(",", foto.MultipartFields.Select(f => f.Key)), "urutan field");
            Eq("file", foto.MultipartFields[1].Kind, "field berkas");
        });

        yield return ("api impor: HAR — query terurai, header semu/hop dibuang, body JSON & form", () =>
        {
            var har = """
                {"log":{"version":"1.2","entries":[
                  {"request":{"method":"POST","url":"https://api.x.id/v1/login?lang=id&q=a%20b","headers":[
                     {"name":":authority","value":"api.x.id"},{"name":"Host","value":"api.x.id"},{"name":"Content-Length","value":"20"},
                     {"name":"Content-Type","value":"application/json"},{"name":"Authorization","value":"Bearer abc"}],
                   "queryString":[{"name":"lang","value":"id"},{"name":"q","value":"a%20b"}],
                   "postData":{"mimeType":"application/json","text":"{\"u\":\"ani\"}"}}},
                  {"request":{"method":"POST","url":"https://api.x.id/form","headers":[{"name":"Content-Type","value":"application/x-www-form-urlencoded"}],
                   "postData":{"mimeType":"application/x-www-form-urlencoded","text":"a=1&b=dua+tiga"}}},
                  {"request":{"method":"GET","url":"data:image/png;base64,AAA","headers":[]}},
                  {"request":{"method":"POST","url":"https://api.x.id/up","headers":[],
                   "postData":{"mimeType":"multipart/form-data; boundary=x","params":[{"name":"f","fileName":"C:\\rahasia.txt"},{"name":"t","value":"hai"}]}}}
                ]}}
                """;
            var (reqs, kind) = (ApiImporters.ImportHar(JsonDocument.Parse(har).RootElement), "HAR");
            Eq(3, reqs.Count, "URL non-http dilewati");
            var login = reqs[0];
            Eq("https://api.x.id/v1/login", login.Url, "query dipisah dari URL");
            Eq("a b", login.Params.Single(p => p.Key == "q").Value, "query di-decode");
            Eq("Authorization", string.Join(",", login.Headers.Select(h => h.Key)), "header semu/hop/Content-Type JSON dibuang");
            Eq("json", login.BodyKind, "body JSON");
            Eq("HAR / api.x.id", login.Collection, "folder per host");
            Eq("dua tiga", reqs[1].FormFields.Single(f => f.Key == "b").Value, "form di-decode");
            Eq("", reqs[2].MultipartFields.Single(f => f.Key == "f").Value, "nama berkas lokal tidak disalin");
            Eq("hai", reqs[2].MultipartFields.Single(f => f.Key == "t").Value, "field teks multipart");
        });

        yield return ("api mTLS: muat PFX berpassword, PEM cert+key terpisah, tolak sertifikat tanpa key", () =>
        {
            var dir = Path.Combine(Path.GetTempPath(), "goshell-mtls-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                using var rsa = RSA.Create(2048);
                var cr = new CertificateRequest("CN=goshell-uji", rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
                using var self = cr.CreateSelfSigned(DateTimeOffset.UtcNow.AddDays(-1), DateTimeOffset.UtcNow.AddDays(30));
                var pfx = Path.Combine(dir, "klien.pfx");
                File.WriteAllBytes(pfx, self.Export(X509ContentType.Pkcs12, "rahasia"));
                using (var c = ApiAuth.LoadClientCertificate(pfx, "", "rahasia")) Eq(true, c.HasPrivateKey && c.Subject == "CN=goshell-uji", "PFX");
                var wrong = false;
                try { ApiAuth.LoadClientCertificate(pfx, "", "salah").Dispose(); } catch (InvalidOperationException) { wrong = true; }
                Eq(true, wrong, "password PFX salah ditolak");

                var crt = Path.Combine(dir, "klien.crt");
                var key = Path.Combine(dir, "klien.key");
                File.WriteAllText(crt, self.ExportCertificatePem());
                File.WriteAllText(key, rsa.ExportPkcs8PrivateKeyPem());
                using (var c = ApiAuth.LoadClientCertificate(crt, key, "")) Eq(true, c.HasPrivateKey, "PEM cert + key");
                var enc = Path.Combine(dir, "klien-enc.key");
                File.WriteAllText(enc, rsa.ExportEncryptedPkcs8PrivateKeyPem("pw123", new PbeParameters(PbeEncryptionAlgorithm.Aes256Cbc, HashAlgorithmName.SHA256, 10000)));
                using (var c = ApiAuth.LoadClientCertificate(crt, enc, "pw123")) Eq(true, c.HasPrivateKey, "PEM key terenkripsi");

                var noKey = false;
                try { ApiAuth.LoadClientCertificate(crt, "", "").Dispose(); } catch (InvalidOperationException) { noKey = true; }
                Eq(true, noKey, "sertifikat tanpa key ditolak");
                Eq("image/png", ApiAuth.GuessContentType("C:/a/b.PNG"), "Content-Type dari ekstensi");
                Eq("application/octet-stream", ApiAuth.GuessContentType("firmware.bin"), "bawaan biner");
            }
            finally { try { Directory.Delete(dir, true); } catch { } }
        });
    }
}
