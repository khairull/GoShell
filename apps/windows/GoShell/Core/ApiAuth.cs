using System;
using System.Collections.Generic;
using System.Linq;
using System.IO;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GoShell;

/// <summary>
/// Bagian murni (tanpa jaringan/UI) dari autentikasi API Client: pembuatan JWT, PKCE, header Cookie,
/// URL otorisasi OAuth 2.0, dan pembacaan respons token. Dipakai `ApiClientEngine` dan diuji di GoShell.Tests.
/// </summary>
internal static class ApiAuth
{
    public static readonly string[] JwtAlgorithms = ["HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "ES256", "ES384"];

    public static string B64Url(byte[] data) => Convert.ToBase64String(data).TrimEnd('=').Replace('+', '-').Replace('/', '_');

    public static byte[] FromB64Url(string s)
    {
        var t = s.Replace('-', '+').Replace('_', '/');
        return Convert.FromBase64String(t.PadRight(t.Length + (4 - t.Length % 4) % 4, '='));
    }

    /// <summary>
    /// Buat & tandatangani JWT. <paramref name="payloadJson"/> harus objek JSON. Bila <paramref name="addIat"/>, klaim
    /// <c>iat</c> diisi waktu sekarang (kecuali sudah ada); bila <paramref name="expSecs"/> &gt; 0, <c>exp</c> = sekarang + expSecs
    /// (kecuali sudah ada). HS*: secret teks (atau base64). RS*/ES*: private key PEM.
    /// </summary>
    public static string SignJwt(string alg, string secret, bool secretIsBase64, string payloadJson, bool addIat, int expSecs, DateTimeOffset? now = null)
    {
        alg = (alg ?? "").Trim().ToUpperInvariant();
        if (!JwtAlgorithms.Contains(alg)) throw new InvalidOperationException($"Algoritma JWT tidak didukung: {alg}");
        JsonObject payload;
        try
        {
            payload = JsonNode.Parse(string.IsNullOrWhiteSpace(payloadJson) ? "{}" : payloadJson) as JsonObject
                ?? throw new InvalidOperationException("Payload JWT harus berupa objek JSON");
        }
        catch (JsonException e) { throw new InvalidOperationException("Payload JWT bukan JSON yang valid: " + e.Message); }
        var t = (now ?? DateTimeOffset.UtcNow).ToUnixTimeSeconds();
        if (addIat && !payload.ContainsKey("iat")) payload["iat"] = t;
        if (expSecs > 0 && !payload.ContainsKey("exp")) payload["exp"] = t + expSecs;

        var header = new JsonObject { ["alg"] = alg, ["typ"] = "JWT" };
        var signingInput = B64Url(Encoding.UTF8.GetBytes(header.ToJsonString())) + "." + B64Url(Encoding.UTF8.GetBytes(payload.ToJsonString()));
        var data = Encoding.ASCII.GetBytes(signingInput);
        var hash = alg[2..] switch { "256" => HashAlgorithmName.SHA256, "384" => HashAlgorithmName.SHA384, _ => HashAlgorithmName.SHA512 };
        byte[] sig;
        if (alg.StartsWith("HS"))
        {
            if (string.IsNullOrEmpty(secret)) throw new InvalidOperationException("Secret JWT kosong");
            byte[] key;
            try { key = secretIsBase64 ? Convert.FromBase64String(secret.Trim()) : Encoding.UTF8.GetBytes(secret); }
            catch (FormatException) { throw new InvalidOperationException("Secret JWT bukan base64 yang valid"); }
            sig = alg switch
            {
                "HS256" => HMACSHA256.HashData(key, data),
                "HS384" => HMACSHA384.HashData(key, data),
                _ => HMACSHA512.HashData(key, data),
            };
        }
        else if (alg.StartsWith("RS"))
        {
            using var rsa = RSA.Create();
            try { rsa.ImportFromPem(secret); }
            catch (ArgumentException) { throw new InvalidOperationException("Private key RSA (PEM) tidak valid"); }
            sig = rsa.SignData(data, hash, RSASignaturePadding.Pkcs1);
        }
        else
        {
            using var ec = ECDsa.Create();
            try { ec.ImportFromPem(secret); }
            catch (ArgumentException) { throw new InvalidOperationException("Private key EC (PEM) tidak valid"); }
            sig = ec.SignData(data, hash); // format IEEE P1363 (r||s), sesuai JWS
        }
        return signingInput + "." + B64Url(sig);
    }

    /// <summary>Baca header & payload JWT tanpa memverifikasi tanda tangan (untuk ditampilkan).</summary>
    public static (string Header, string Payload)? DecodeJwt(string token)
    {
        var parts = (token ?? "").Trim().Split('.');
        if (parts.Length < 2) return null;
        try
        {
            return (Encoding.UTF8.GetString(FromB64Url(parts[0])), Encoding.UTF8.GetString(FromB64Url(parts[1])));
        }
        catch { return null; }
    }

    /// <summary>Pasangan PKCE S256: (code_verifier, code_challenge).</summary>
    public static (string Verifier, string Challenge) CreatePkce()
    {
        var verifier = B64Url(RandomNumberGenerator.GetBytes(32));
        return (verifier, PkceChallenge(verifier));
    }

    public static string PkceChallenge(string verifier) => B64Url(SHA256.HashData(Encoding.ASCII.GetBytes(verifier)));

    /// <summary>
    /// Normalkan isi auth Cookie menjadi nilai header <c>Cookie</c>: pasangan <c>nama=nilai</c> dipisah <c>;</c> atau baris baru,
    /// baris kosong & komentar (<c>#</c>) dibuang. Awalan "Cookie:" (hasil salin dari DevTools) diabaikan.
    /// </summary>
    public static string CookieHeader(string raw)
    {
        var text = (raw ?? "").Trim();
        if (text.StartsWith("Cookie:", StringComparison.OrdinalIgnoreCase)) text = text[7..];
        var pairs = text.Replace("\r", "\n").Split([';', '\n'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Where(p => p.Length > 0 && !p.StartsWith('#') && p.Contains('='));
        return string.Join("; ", pairs);
    }

    /// <summary>URL otorisasi OAuth 2.0 authorization_code (+ PKCE bila challenge diberikan).</summary>
    public static string BuildAuthorizeUrl(string authUrl, string clientId, string redirectUri, string scope, string state, string? codeChallenge)
    {
        var q = new List<(string, string)>
        {
            ("response_type", "code"), ("client_id", clientId), ("redirect_uri", redirectUri), ("state", state),
        };
        if (!string.IsNullOrWhiteSpace(scope)) q.Add(("scope", scope.Trim()));
        if (!string.IsNullOrEmpty(codeChallenge)) { q.Add(("code_challenge", codeChallenge)); q.Add(("code_challenge_method", "S256")); }
        var sep = authUrl.Contains('?') ? "&" : "?";
        return authUrl.Trim() + sep + string.Join("&", q.Select(p => $"{p.Item1}={Uri.EscapeDataString(p.Item2)}"));
    }

    public sealed record TokenResult(string AccessToken, string? RefreshToken, long ExpiresAtMs);

    /// <summary>Baca respons endpoint token (JSON standar RFC 6749). Melempar pesan yang jelas bila server menolak.</summary>
    public static TokenResult ParseTokenResponse(int status, string body, DateTimeOffset? now = null)
    {
        JsonElement root;
        try { root = JsonDocument.Parse(body).RootElement; }
        catch
        {
            throw new InvalidOperationException($"HTTP {status}: respons token bukan JSON ({(body.Length > 160 ? body[..160] + "…" : body)})");
        }
        string? Str(string k) => root.ValueKind == JsonValueKind.Object && root.TryGetProperty(k, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;
        if (status is < 200 or >= 300 || Str("error") is not null)
        {
            var err = Str("error") ?? $"HTTP {status}";
            var desc = Str("error_description");
            throw new InvalidOperationException(desc is null ? err : $"{err}: {desc}");
        }
        var access = Str("access_token");
        if (string.IsNullOrEmpty(access)) throw new InvalidOperationException("Respons tidak memuat field 'access_token'");
        long exp = 0;
        if (root.TryGetProperty("expires_in", out var ei))
        {
            double secs = ei.ValueKind == JsonValueKind.Number ? ei.GetDouble()
                : ei.ValueKind == JsonValueKind.String && double.TryParse(ei.GetString(), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var d) ? d : 0;
            if (secs > 0) exp = (now ?? DateTimeOffset.UtcNow).ToUnixTimeMilliseconds() + (long)(secs * 1000);
        }
        return new TokenResult(access, Str("refresh_token"), exp);
    }

    /// <summary>True bila token sudah/akan kedaluwarsa dalam 30 detik (dan waktu kedaluwarsanya diketahui).</summary>
    public static bool IsExpiring(long expiresAtMs, DateTimeOffset? now = null) =>
        expiresAtMs > 0 && (now ?? DateTimeOffset.UtcNow).ToUnixTimeMilliseconds() >= expiresAtMs - 30_000;

    /// <summary>Redirect URI harus loopback http (RFC 8252) agar bisa ditangkap listener lokal GoShell.</summary>
    public static bool TryParseLoopbackRedirect(string redirectUri, out Uri uri)
    {
        uri = null!;
        if (!Uri.TryCreate(redirectUri.Trim(), UriKind.Absolute, out var u) || u.Scheme != Uri.UriSchemeHttp) return false;
        if (!(u.IsLoopback || u.Host.Equals("localhost", StringComparison.OrdinalIgnoreCase))) return false;
        uri = u;
        return true;
    }

    // ---------------------------------------------------------------- mTLS (sertifikat klien)

    /// <summary>
    /// Muat sertifikat klien untuk mTLS: PFX/P12 (dengan password opsional), atau PEM sertifikat + private key
    /// (berkas terpisah, atau keduanya dalam satu berkas; key boleh terenkripsi dengan password).
    /// Hasil PEM diekspor ulang ke PKCS#12 karena SChannel Windows tidak bisa memakai key efemeral untuk autentikasi klien.
    /// </summary>
    public static X509Certificate2 LoadClientCertificate(string certPath, string keyPath, string password)
    {
        certPath = certPath.Trim().Trim('"');
        keyPath = keyPath.Trim().Trim('"');
        if (!File.Exists(certPath)) throw new InvalidOperationException("Berkas sertifikat klien tidak ditemukan: " + certPath);
        if (keyPath.Length > 0 && !File.Exists(keyPath)) throw new InvalidOperationException("Berkas private key tidak ditemukan: " + keyPath);
        var pw = string.IsNullOrEmpty(password) ? null : password;
        X509Certificate2 cert;
        try
        {
            var ext = Path.GetExtension(certPath).ToLowerInvariant();
            var head = File.ReadAllBytes(certPath);
            var isPem = head.Length > 10 && Encoding.ASCII.GetString(head, 0, Math.Min(head.Length, 4096)).Contains("-----BEGIN");
            if (!isPem && ext is ".pfx" or ".p12" || !isPem && keyPath.Length == 0)
            {
                cert = X509CertificateLoader.LoadPkcs12(head, pw, X509KeyStorageFlags.UserKeySet);
            }
            else
            {
                var key = keyPath.Length > 0 ? keyPath : null;
                using var pem = pw != null && PemHasEncryptedKey(key ?? certPath)
                    ? X509Certificate2.CreateFromEncryptedPemFile(certPath, pw, key)
                    : X509Certificate2.CreateFromPemFile(certPath, key);
                cert = X509CertificateLoader.LoadPkcs12(pem.Export(X509ContentType.Pkcs12), null, X509KeyStorageFlags.UserKeySet);
            }
        }
        catch (CryptographicException e)
        {
            throw new InvalidOperationException("Sertifikat klien tidak bisa dibaca (password salah atau format tidak didukung): " + e.Message);
        }
        catch (ArgumentException e)
        {
            throw new InvalidOperationException("Sertifikat klien tidak bisa dibaca: " + e.Message);
        }
        if (!cert.HasPrivateKey)
        {
            cert.Dispose();
            throw new InvalidOperationException("Sertifikat klien tidak memuat private key. Pilih berkas .pfx/.p12, atau isi berkas private key (.pem/.key).");
        }
        return cert;
    }

    private static bool PemHasEncryptedKey(string path)
    {
        try { return File.ReadAllText(path).Contains("ENCRYPTED PRIVATE KEY") || File.ReadAllText(path).Contains("Proc-Type: 4,ENCRYPTED"); }
        catch (IOException) { return false; }
    }

    /// <summary>Tebak Content-Type dari ekstensi berkas untuk body biner (bila pengguna tidak menulis header Content-Type).</summary>
    public static string GuessContentType(string path) => Path.GetExtension(path).ToLowerInvariant() switch
    {
        ".json" => "application/json",
        ".xml" => "application/xml",
        ".txt" or ".log" or ".csv" => "text/plain",
        ".html" or ".htm" => "text/html",
        ".pdf" => "application/pdf",
        ".png" => "image/png",
        ".jpg" or ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".svg" => "image/svg+xml",
        ".zip" => "application/zip",
        ".gz" => "application/gzip",
        ".mp4" => "video/mp4",
        ".mp3" => "audio/mpeg",
        _ => "application/octet-stream",
    };
}
