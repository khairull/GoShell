using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace GoShell;

// Model data API Client = format kanonik lintas platform yang disimpan di field vault `api_store_json`.
// Field ini disinkron last-writer-wins antara GoShell Windows, Linux, dan Android (Android hanya membaca), jadi:
//  - nama properti PascalCase di bawah adalah kontrak bersama — jangan diganti nama;
//  - tambahan field harus opsional (punya nilai bawaan);
//  - properti yang tidak dikenal ditampung `Extra` agar tidak hilang saat disimpan ulang oleh versi yang lebih lama.
// Validasi, normalisasi, dan migrasi format lama GoShell Linux ≤ 0.8.2 dilakukan core Rust (`core/src/api_store.rs`)
// setiap kali vault membaca/menyimpan field ini — C# cukup (de)serialisasi kelas di bawah.

internal sealed class ApiKv
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Key { get; set; } = "";
    public string Value { get; set; } = "";
    public bool Enabled { get; set; } = true;
    public bool IsSecret { get; set; }
    /// <summary>Catatan bebas per baris (kolom Keterangan di tabel Params/Headers).</summary>
    public string Description { get; set; } = "";
}

internal sealed class ApiMultipartField
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Key { get; set; } = "";
    public string Kind { get; set; } = "text"; // text | file
    public string Value { get; set; } = "";     // nilai teks atau path file lokal
    public bool Enabled { get; set; } = true;
}

internal sealed class ApiExtractor
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string JsonPath { get; set; } = ""; // mis. data.token atau access_token atau items[0].id
    public string VarName { get; set; } = "";  // nama variabel environment tujuan
    public bool Enabled { get; set; } = true;
}

internal sealed class ApiAssertion
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Kind { get; set; } = "status"; // status | contains | json_eq | json_exists
    public string Target { get; set; } = "";     // path JSON untuk json_eq / json_exists
    public string Expected { get; set; } = "200";
    public bool Enabled { get; set; } = true;
}

internal sealed class ApiRequestItem
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Id { get; set; } = Guid.NewGuid().ToString();
    public string Name { get; set; } = "Request baru";
    public string Collection { get; set; } = "Umum";
    public string Method { get; set; } = "GET";
    public string Url { get; set; } = "https://";
    public List<ApiKv> Params { get; set; } = [];
    public List<ApiKv> Headers { get; set; } = [];
    public string AuthKind { get; set; } = "none"; // none | bearer | basic | apikey | oauth2 | jwt | cookie | digest | ntlm
    public string AuthToken { get; set; } = "";
    public string AuthUser { get; set; } = "";
    public string AuthPass { get; set; } = "";
    public string ApiKeyName { get; set; } = "X-API-Key";
    public string ApiKeyIn { get; set; } = "header"; // header | query
    public string OAuthTokenUrl { get; set; } = "";
    public string OAuthClientId { get; set; } = "";
    public string OAuthClientSecret { get; set; } = "";
    public string OAuthScope { get; set; } = "";
    public string OAuthGrant { get; set; } = "client_credentials"; // client_credentials | password | authorization_code
    public string OAuthAuthUrl { get; set; } = "";       // endpoint otorisasi (authorization_code)
    public string OAuthRedirectUri { get; set; } = "";   // kosong = http://127.0.0.1:<port acak>/callback
    public bool OAuthUsePkce { get; set; } = true;
    public string OAuthRefreshToken { get; set; } = "";
    public long OAuthExpiresAtMs { get; set; }            // 0 = tidak diketahui; token diperbarui otomatis bila ada refresh token
    public string JwtAlgorithm { get; set; } = "HS256";   // HS256/384/512 | RS256/384/512 | ES256/384
    public string JwtSecret { get; set; } = "";           // secret HMAC, atau private key PEM untuk RS/ES
    public bool JwtSecretBase64 { get; set; }
    public string JwtPayload { get; set; } = "{\n  \"sub\": \"\"\n}";
    public string JwtHeaderPrefix { get; set; } = "Bearer"; // kosong = token tanpa awalan
    public bool JwtAddIat { get; set; } = true;
    public int JwtExpSecs { get; set; } = 3600;          // 0 = tanpa exp otomatis
    public string CookieValue { get; set; } = "";        // mis. session=abc; csrftoken=xyz
    public string BodyKind { get; set; } = "none"; // none | json | raw | form | multipart | graphql | binary
    public string BodyText { get; set; } = "";
    public string BodyFile { get; set; } = "";           // path berkas lokal untuk body biner (BodyKind = binary)
    public string GraphqlVars { get; set; } = "{\n  \n}";
    public List<ApiKv> FormFields { get; set; } = [];
    public List<ApiMultipartField> MultipartFields { get; set; } = [];
    public List<ApiExtractor> Extractors { get; set; } = [];
    public List<ApiAssertion> Assertions { get; set; } = [];
    public string PreRequestScript { get; set; } = "";   // JavaScript (subset API Postman pm.*), dijalankan sebelum request dikirim
    public string TestScript { get; set; } = "";         // JavaScript, dijalankan setelah respons diterima (pm.test, pm.expect)
    public bool AllowInsecureSsl { get; set; }
    public int TimeoutSecs { get; set; } = 60;
    public string ProxyUrl { get; set; } = ""; // mis. socks5://127.0.0.1:1080 atau http://127.0.0.1:8080
    public string ClientCertPath { get; set; } = "";     // mTLS: berkas .pfx/.p12, atau sertifikat .pem/.crt
    public string ClientKeyPath { get; set; } = "";      // mTLS: private key .pem/.key (kosong bila ada di berkas sertifikat/PFX)
    public string ClientCertPassword { get; set; } = ""; // mTLS: password PFX atau private key PEM terenkripsi
}

internal sealed class ApiEnvironment
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Id { get; set; } = Guid.NewGuid().ToString();
    public string Name { get; set; } = "Default";
    public List<ApiKv> Variables { get; set; } = [];
}

internal sealed class ApiHistoryEntry
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public string Id { get; set; } = Guid.NewGuid().ToString();
    public long TimestampMs { get; set; }
    public string Method { get; set; } = "GET";
    public string Url { get; set; } = "";
    public int StatusCode { get; set; }
    public long ElapsedMs { get; set; }
    public ApiRequestItem Snapshot { get; set; } = new();
}

internal sealed class ApiStoreData
{
    /// <summary>Properti yang tidak dikenal versi ini (mis. dari versi/platform lain) — disimpan & ditulis ulang apa adanya.</summary>
    [JsonExtensionData] public Dictionary<string, JsonElement>? Extra { get; set; }

    public List<ApiRequestItem> Requests { get; set; } = [];
    public List<ApiEnvironment> Environments { get; set; } = [];
    public string? ActiveEnvId { get; set; }
    public List<ApiHistoryEntry> History { get; set; } = [];
}
