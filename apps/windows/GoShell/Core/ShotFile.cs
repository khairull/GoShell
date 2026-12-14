using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace GoShell;

/// <summary>Metadata satu skrinsut (blok 0 berkas .gsshot). Nama properti JSON mengikuti docs/RENCANA-SKRINSUT.md §3.3.</summary>
internal sealed class ShotMeta
{
    [JsonPropertyName("v")] public int V { get; set; } = 1;
    [JsonPropertyName("waktu")] public DateTimeOffset Time { get; set; }
    /// <summary>Menu saat diambil, mis. "Terminal", "SFTP", "Database".</summary>
    [JsonPropertyName("menu")] public string Menu { get; set; } = "";
    /// <summary>"tampilan" | "jendela" | "terminal".</summary>
    [JsonPropertyName("sumber")] public string Source { get; set; } = "";
    /// <summary>Label server (bukan host/IP), bila ada.</summary>
    [JsonPropertyName("server")] public string? Server { get; set; }
    [JsonPropertyName("tab")] public string? Tab { get; set; }
    [JsonPropertyName("catatan")] public string? Note { get; set; }
    [JsonPropertyName("lebar")] public int Width { get; set; }
    [JsonPropertyName("tinggi")] public int Height { get; set; }
    /// <summary>Teks layar terminal yang terlihat (sudah disaring SecretRedact), hanya untuk sumber "terminal".</summary>
    [JsonPropertyName("teks")] public string? Text { get; set; }
    /// <summary>Id skrinsut asal bila ini salinan hasil suntingan (samarkan/potong) di galeri.</summary>
    [JsonPropertyName("asal")] public string? Origin { get; set; }
    /// <summary>Ada area yang sudah disamarkan (ditutup warna padat).</summary>
    [JsonPropertyName("disamarkan")] public bool Redacted { get; set; }
    /// <summary>Label agen bila skrinsut diambil oleh Agen AI (alat skrinsut_terminal, dengan persetujuan).</summary>
    [JsonPropertyName("agen")] public string? Agent { get; set; }
}

/// <summary>
/// Berkas skrinsut terenkripsi <c>.gsshot</c>:
/// <code>
/// header : "GSSH" | ver:1 | fileId:16                                  (21 byte)
/// blok i : len:u32 LE | nonce:12 | ciphertext | tag:16                 (AES-256-GCM, AAD = header | i)
///          blok 0 = JSON ShotMeta, blok 1 = PNG
/// </code>
/// Kunci per berkas = HMAC-SHA256(recording_key, "GoShell gsshot file" | fileId) — pola sama dengan .gslog, jadi
/// hanya terbuka dengan vault yang sama. Metadata di blok terpisah agar galeri bisa membaca daftar tanpa
/// mendekripsi gambar.
/// </summary>
internal static class ShotFile
{
    public const string Extension = ".gsshot";
    private static readonly byte[] Magic = "GSSH"u8.ToArray();
    private const byte Version = 1;
    private const int HeaderLen = 4 + 1 + 16;
    private const int MaxMetaBytes = 4 * 1024 * 1024;
    private const int MaxPngBytes = 256 * 1024 * 1024;

    private static readonly JsonSerializerOptions Json = new() { DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull };

    private static byte[] FileKey(byte[] master, ReadOnlySpan<byte> fileId) =>
        HMACSHA256.HashData(master, (byte[])[.. "GoShell gsshot file"u8.ToArray(), .. fileId.ToArray()]);

    public static byte[] Encrypt(byte[] masterKey, ShotMeta meta, byte[] png)
    {
        if (masterKey.Length != 32) throw new InvalidOperationException("Vault terkunci — skrinsut tidak bisa dienkripsi");
        var fileId = RandomNumberGenerator.GetBytes(16);
        byte[] header = [.. Magic, Version, .. fileId];
        var key = FileKey(masterKey, fileId);
        try
        {
            using var ms = new MemoryStream();
            ms.Write(header);
            WriteBlock(ms, key, header, 0, JsonSerializer.SerializeToUtf8Bytes(meta, Json));
            WriteBlock(ms, key, header, 1, png);
            return ms.ToArray();
        }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    private static void WriteBlock(Stream s, byte[] key, byte[] header, byte index, byte[] plain)
    {
        var nonce = RandomNumberGenerator.GetBytes(12);
        var ct = new byte[plain.Length];
        var tag = new byte[16];
        using (var gcm = new AesGcm(key, 16)) gcm.Encrypt(nonce, plain, ct, tag, (byte[])[.. header, index]);
        Span<byte> len = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(len, (uint)(12 + ct.Length + 16));
        s.Write(len);
        s.Write(nonce);
        s.Write(ct);
        s.Write(tag);
    }

    /// <summary>Dekripsi metadata saja (cepat, untuk daftar galeri).</summary>
    public static ShotMeta ReadMeta(Stream s, byte[] masterKey) => Read(s, masterKey, false).Meta;

    /// <summary>Dekripsi metadata + PNG.</summary>
    public static (ShotMeta Meta, byte[] Png) ReadAll(Stream s, byte[] masterKey)
    {
        var (meta, png) = Read(s, masterKey, true);
        return (meta, png!);
    }

    private static (ShotMeta Meta, byte[]? Png) Read(Stream s, byte[] masterKey, bool withPng)
    {
        var header = new byte[HeaderLen];
        s.ReadExactly(header);
        if (!header.AsSpan(0, 4).SequenceEqual(Magic)) throw new InvalidDataException("Bukan berkas skrinsut GoShell");
        if (header[4] != Version) throw new InvalidDataException($"Versi skrinsut {header[4]} belum didukung — perbarui GoShell");
        var key = FileKey(masterKey, header.AsSpan(5, 16));
        try
        {
            var metaBytes = ReadBlock(s, key, header, 0, MaxMetaBytes);
            var meta = JsonSerializer.Deserialize<ShotMeta>(metaBytes, Json) ?? throw new InvalidDataException("Metadata skrinsut kosong");
            return (meta, withPng ? ReadBlock(s, key, header, 1, MaxPngBytes) : null);
        }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    private static byte[] ReadBlock(Stream s, byte[] key, byte[] header, byte index, int max)
    {
        Span<byte> lenBuf = stackalloc byte[4];
        s.ReadExactly(lenBuf);
        var len = BinaryPrimitives.ReadUInt32LittleEndian(lenBuf);
        if (len < 28 || len > (uint)max + 28) throw new InvalidDataException("Berkas skrinsut rusak");
        var block = new byte[len];
        s.ReadExactly(block);
        var plain = new byte[len - 28];
        try
        {
            using var gcm = new AesGcm(key, 16);
            gcm.Decrypt(block.AsSpan(0, 12), block.AsSpan(12, plain.Length), block.AsSpan(12 + plain.Length, 16), plain, (byte[])[.. header, index]);
        }
        catch (CryptographicException)
        {
            throw new InvalidDataException("Skrinsut tidak bisa dibuka — rusak atau dibuat dengan vault lain");
        }
        return plain;
    }

    // ================================================================ berkas di disk

    /// <summary>Simpan ke <c>dir\yyyy-MM\yyyyMMdd-HHmmss[-n].gsshot</c> (tulis ke berkas sementara lalu ganti nama).</summary>
    public static string Save(string dir, byte[] masterKey, ShotMeta meta, byte[] png)
    {
        var sub = Path.Combine(dir, meta.Time.ToLocalTime().ToString("yyyy-MM"));
        Directory.CreateDirectory(sub);
        var stamp = meta.Time.ToLocalTime().ToString("yyyyMMdd-HHmmss");
        var path = Path.Combine(sub, stamp + Extension);
        for (var i = 2; File.Exists(path); i++) path = Path.Combine(sub, $"{stamp}-{i}{Extension}");
        WriteAtomic(path, Encrypt(masterKey, meta, png));
        return path;
    }

    /// <summary>Tulis ulang berkas yang sudah ada dengan metadata baru (mis. catatan diubah).</summary>
    public static void Rewrite(string path, byte[] masterKey, Func<ShotMeta, ShotMeta> change)
    {
        (ShotMeta meta, byte[] png) r;
        using (var fs = File.OpenRead(path)) r = ReadAll(fs, masterKey);
        WriteAtomic(path, Encrypt(masterKey, change(r.meta), r.png));
    }

    private static void WriteAtomic(string path, byte[] bytes)
    {
        var tmp = path + ".tmp";
        File.WriteAllBytes(tmp, bytes);
        File.Move(tmp, path, overwrite: true);
    }

    /// <summary>Id skrinsut = nama berkas tanpa ekstensi (unik karena berisi detik + akhiran).</summary>
    public static string Id(string path) => Path.GetFileNameWithoutExtension(path);

    public static IEnumerable<string> List(string dir) =>
        Directory.Exists(dir) ? Directory.EnumerateFiles(dir, "*" + Extension, SearchOption.AllDirectories) : [];

    /// <summary>
    /// Berkas yang harus dihapus pemeliharaan otomatis: lebih tua dari <paramref name="days"/> hari (0 = tidak pernah),
    /// lalu yang terlama sampai total ≤ <paramref name="maxBytes"/> (0 = tanpa batas).
    /// </summary>
    public static List<string> Expired(IEnumerable<(string Path, long Size, DateTime WriteUtc)> files, int days, long maxBytes, DateTime nowUtc)
    {
        var rest = files.OrderBy(f => f.WriteUtc).ToList();
        var gone = new List<string>();
        if (days > 0)
        {
            var cutoff = nowUtc.AddDays(-days);
            foreach (var f in rest.Where(f => f.WriteUtc < cutoff).ToList()) { gone.Add(f.Path); rest.Remove(f); }
        }
        if (maxBytes > 0)
        {
            var total = rest.Sum(f => f.Size);
            foreach (var f in rest)
            {
                if (total <= maxBytes) break;
                total -= f.Size;
                gone.Add(f.Path);
            }
        }
        return gone;
    }

    /// <summary>Nama aman untuk berkas ekspor, mis. "20261214-101500_Terminal_web-01".</summary>
    public static string ExportName(string id, ShotMeta m)
    {
        var parts = new[] { id, m.Menu, m.Server }.Where(p => !string.IsNullOrWhiteSpace(p));
        var s = string.Join("_", parts);
        var sb = new StringBuilder();
        foreach (var c in s) sb.Append(char.IsLetterOrDigit(c) || c is '-' or '_' or '.' ? c : '_');
        return sb.ToString().Trim('_', '.');
    }
}
