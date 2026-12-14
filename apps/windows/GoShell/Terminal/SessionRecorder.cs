using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace GoShell;

/// <summary>
/// Rekam output terminal ke file (seperti "Session logging" PuTTY/MobaXterm) — selalu TERENKRIPSI.
///
/// Format <c>.gslog</c>:
/// <code>
/// header : "GSLG" | ver:1 | flags:1 (bit0 = mentah/ANSI) | fileId:16          (22 byte)
/// chunk* : len:u32le | nonce:12 | ciphertext(len) | tag:16                    (AES-256-GCM)
///          AAD = header | index:u64le | final:1  (final=1 hanya pada potongan terakhir)
/// </code>
/// Kunci per file = HMAC-SHA256(kunci rekaman, "GoShell gslog file" | fileId); kunci rekaman berasal dari vault
/// (<c>Vault.recording_key</c>), jadi rekaman hanya bisa dibaca dengan vault yang sama. Urutan potongan
/// diautentikasi (index), dan potongan "final" menandai rekaman yang ditutup dengan benar — rekaman yang terpotong
/// (app ditutup paksa) tetap terbaca sampai potongan terakhir yang utuh.
///
/// Bawaan: teks bersih (escape ANSI dibuang, CRLF dinormalkan, backspace diterapkan). Mode mentah: byte apa adanya.
/// Rotasi: bila satu file melewati batas ukuran (pengaturan), rekaman berlanjut ke file "-partN" berikutnya.
/// </summary>
internal sealed class SessionRecorder : IDisposable
{
    public const string Extension = ".gslog";
    private static readonly byte[] Magic = "GSLG"u8.ToArray();
    private const int HeaderLen = 4 + 1 + 1 + 16;
    private const int FlushBytes = 16 * 1024;
    private static readonly TimeSpan FlushEvery = TimeSpan.FromSeconds(3);

    private readonly bool _raw;
    private readonly byte[] _masterKey;
    private readonly string _baseName, _dir, _label, _address;
    private readonly long _maxFileBytes;
    private readonly object _lock = new();
    private readonly StringBuilder _buf = new();
    private readonly Timer _timer;
    private FileStream? _fs;
    private byte[] _header = [];
    private byte[] _fileKey = [];
    private ulong _index;
    private long _written;
    private int _part = 1;
    private bool _closed;

    /// <summary>File yang sedang ditulis (berubah saat rotasi).</summary>
    public string FilePath { get; private set; } = "";

    /// <summary>File rekaman yang sedang terbuka (tidak boleh dihapus oleh pembersihan otomatis).</summary>
    private static readonly HashSet<string> OpenFiles = new(StringComparer.OrdinalIgnoreCase);
    public static bool IsOpen(string path) { lock (OpenFiles) return OpenFiles.Contains(Path.GetFullPath(path)); }

    public static string DefaultDir => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "GoShell Logs");

    public static string Dir
    {
        get
        {
            var d = Settings.Str(Settings.LogDir);
            return string.IsNullOrWhiteSpace(d) ? DefaultDir : d;
        }
    }

    // CSI (ESC [ ... final), OSC (ESC ] ... BEL/ST), DCS/SOS/PM/APC (ESC P/X/^/_ ... ST), dan escape 2-byte lain
    private static readonly Regex Ansi = new(
        @"\x1B(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1B]*(?:\x07|\x1B\\)|[PX^_][^\x1B]*\x1B\\|[@-Z\\-_]|[()][0-9A-Za-z])",
        RegexOptions.Compiled);

    private static readonly Regex CursorForward = new(@"\x1B\[(\d*)C", RegexOptions.Compiled);

    private SessionRecorder(string dir, string baseName, bool raw, byte[] masterKey, string label, string address)
    {
        _dir = dir; _baseName = baseName; _raw = raw; _masterKey = masterKey; _label = label; _address = address;
        _maxFileBytes = Math.Max(1, Settings.Int(Settings.LogMaxFileMb, 10)) * 1024L * 1024L;
        OpenNext();
        _timer = new Timer(_ => Flush(false), null, FlushEvery, FlushEvery);
    }

    /// <summary>Mulai rekam. <paramref name="recordingKey"/> = kunci rekaman dari vault (32 byte).</summary>
    public static SessionRecorder Start(string label, string address, byte[] recordingKey)
    {
        if (recordingKey.Length != 32) throw new InvalidOperationException("Vault terkunci — rekaman tidak bisa dienkripsi");
        var dir = Dir;
        Directory.CreateDirectory(dir);
        var safe = new string(label.Select(c => char.IsLetterOrDigit(c) || c is '-' or '_' or '.' ? c : '_').ToArray()).Trim('_', '.');
        if (safe.Length == 0) safe = "sesi";
        var stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss");
        var baseName = $"{safe}_{stamp}";
        for (var i = 2; File.Exists(Path.Combine(dir, baseName + Extension)); i++) baseName = $"{safe}_{stamp}-{i}";
        return new SessionRecorder(dir, baseName, Settings.Bool(Settings.LogRaw, false), (byte[])recordingKey.Clone(), label, address);
    }

    private void OpenNext()
    {
        var name = _part == 1 ? _baseName : $"{_baseName}-part{_part}";
        FilePath = Path.Combine(_dir, name + Extension);
        var fileId = RandomNumberGenerator.GetBytes(16);
        _header = [.. Magic, 1, (byte)(_raw ? 1 : 0), .. fileId];
        _fileKey = FileKey(_masterKey, fileId);
        _index = 0;
        _written = 0;
        _fs = new FileStream(FilePath, FileMode.CreateNew, FileAccess.Write, FileShare.Read);
        _fs.Write(_header);
        _fs.Flush();
        lock (OpenFiles) OpenFiles.Add(Path.GetFullPath(FilePath));
        if (!_raw)
        {
            var cont = _part > 1 ? $" — lanjutan bagian {_part}" : "";
            _buf.Append($"# GoShell — rekaman sesi {_label} ({_address}){cont}\n# Mulai: {DateTime.Now:yyyy-MM-dd HH:mm:ss zzz}\n\n");
        }
    }

    private static byte[] FileKey(byte[] master, byte[] fileId) =>
        HMACSHA256.HashData(master, (byte[])[.. "GoShell gslog file"u8.ToArray(), .. fileId]);

    private static byte[] Aad(byte[] header, ulong index, bool final)
    {
        var aad = new byte[header.Length + 9];
        header.CopyTo(aad, 0);
        BinaryPrimitives.WriteUInt64LittleEndian(aad.AsSpan(header.Length), index);
        aad[^1] = (byte)(final ? 1 : 0);
        return aad;
    }

    public void Write(string s)
    {
        lock (_lock)
        {
            if (_closed) return;
            _buf.Append(_raw ? s : Clean(s));
            if (_buf.Length >= FlushBytes) Flush(false);
        }
    }

    /// <summary>Enkripsi isi buffer sebagai satu potongan. Rotasi ke file baru bila melewati batas ukuran.</summary>
    private void Flush(bool final)
    {
        lock (_lock)
        {
            if (_fs == null || (_buf.Length == 0 && !final)) return;
            try
            {
                var plain = Encoding.UTF8.GetBytes(_buf.ToString());
                _buf.Clear();
                WriteChunk(plain, final);
                CryptographicOperations.ZeroMemory(plain);
                if (!final && _written >= _maxFileBytes)
                {
                    if (!_raw) _buf.Append($"\n# Berlanjut di bagian {_part + 1}\n");
                    CloseFile();
                    _part++;
                    OpenNext();
                }
            }
            catch { }
        }
    }

    private void WriteChunk(byte[] plain, bool final)
    {
        var nonce = RandomNumberGenerator.GetBytes(12);
        var ct = new byte[plain.Length];
        var tag = new byte[16];
        using (var gcm = new AesGcm(_fileKey, 16)) gcm.Encrypt(nonce, plain, ct, tag, Aad(_header, _index, final));
        Span<byte> len = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(len, (uint)ct.Length);
        _fs!.Write(len);
        _fs.Write(nonce);
        _fs.Write(ct);
        _fs.Write(tag);
        _fs.Flush();
        _index++;
        _written += 4 + 12 + ct.Length + 16;
    }

    /// <summary>Tutup file sekarang dengan potongan "final".</summary>
    private void CloseFile()
    {
        if (_fs == null) return;
        var plain = Encoding.UTF8.GetBytes(_buf.ToString());
        _buf.Clear();
        WriteChunk(plain, true);
        _fs.Dispose();
        _fs = null;
        CryptographicOperations.ZeroMemory(_fileKey);
        lock (OpenFiles) OpenFiles.Remove(Path.GetFullPath(FilePath));
    }

    /// <summary>Buang escape ANSI, normalkan baris baru, terapkan backspace.</summary>
    public static string Clean(string s)
    {
        // ConPTY menggambar spasi sebagai "geser kursor ke kanan" (ESC [ n C): jadikan spasi lagi
        s = CursorForward.Replace(s, m => new string(' ', int.TryParse(m.Groups[1].Value, out var n) && n > 0 ? Math.Min(n, 200) : 1));
        s = Ansi.Replace(s, "");
        var sb = new StringBuilder(s.Length);
        for (var i = 0; i < s.Length; i++)
        {
            var c = s[i];
            if (c == '\r') continue;
            if (c == '\b') { if (sb.Length > 0 && sb[^1] != '\n') sb.Length--; continue; }
            if (c == '\a' || c == '\x00' || c == '\x0E' || c == '\x0F') continue;
            sb.Append(c);
        }
        return sb.ToString();
    }

    public void Dispose()
    {
        _timer.Dispose();
        lock (_lock)
        {
            if (_closed) return;
            _closed = true;
            try
            {
                if (!_raw) _buf.Append($"\n\n# Selesai: {DateTime.Now:yyyy-MM-dd HH:mm:ss zzz}\n");
                CloseFile();
            }
            catch { }
            CryptographicOperations.ZeroMemory(_masterKey);
        }
        _ = System.Threading.Tasks.Task.Run(LogMaintenance.Run);
    }

    // ---- Membaca ----

    /// <summary>Hasil dekripsi rekaman.</summary>
    public sealed record Decrypted(byte[] Content, bool Raw, bool Complete);

    /// <summary>Buka rekaman <c>.gslog</c>. Melempar bila kunci salah / bukan file rekaman GoShell.</summary>
    public static Decrypted Decrypt(string path, byte[] recordingKey)
    {
        // FileShare.ReadWrite: rekaman yang sedang berjalan tetap bisa dibaca (sampai potongan terakhir yang utuh)
        byte[] data;
        using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
        {
            data = new byte[fs.Length];
            fs.ReadExactly(data);
        }
        if (data.Length < HeaderLen || !data.AsSpan(0, 4).SequenceEqual(Magic) || data[4] != 1)
            throw new InvalidDataException("Bukan file rekaman GoShell (.gslog)");
        var header = data[..HeaderLen];
        var key = FileKey(recordingKey, header[6..]);
        var outp = new MemoryStream();
        var pos = HeaderLen;
        ulong index = 0;
        var complete = false;
        try
        {
            using var gcm = new AesGcm(key, 16);
            while (pos + 4 + 12 + 16 <= data.Length)
            {
                var len = (int)BinaryPrimitives.ReadUInt32LittleEndian(data.AsSpan(pos));
                if (len < 0 || pos + 4 + 12 + len + 16 > data.Length) break; // potongan terakhir terpotong
                var nonce = data.AsSpan(pos + 4, 12);
                var ct = data.AsSpan(pos + 16, len);
                var tag = data.AsSpan(pos + 16 + len, 16);
                var plain = new byte[len];
                bool ok = false, final = false;
                foreach (var f in new[] { false, true })
                {
                    try { gcm.Decrypt(nonce, ct, tag, plain, Aad(header, index, f)); ok = true; final = f; break; }
                    catch (AuthenticationTagMismatchException) { }
                }
                if (!ok)
                {
                    if (index == 0) throw new CryptographicException("Rekaman tidak bisa dibuka dengan vault ini (kunci berbeda atau file rusak)");
                    break;
                }
                outp.Write(plain);
                pos += 4 + 12 + len + 16;
                index++;
                if (final) { complete = true; break; }
            }
        }
        finally { CryptographicOperations.ZeroMemory(key); }
        return new Decrypted(outp.ToArray(), (header[5] & 1) == 1, complete);
    }

    /// <summary>Enkripsi file rekaman teks lama (versi sebelum enkripsi) menjadi .gslog. Mengembalikan path baru.</summary>
    public static string EncryptLegacy(string legacyPath, byte[] recordingKey)
    {
        var bytes = File.ReadAllBytes(legacyPath);
        var raw = !(bytes.Length > 2 && Encoding.UTF8.GetString(bytes, 0, Math.Min(bytes.Length, 64)).StartsWith("# GoShell"));
        var dir = Path.GetDirectoryName(legacyPath)!;
        var baseName = Path.GetFileNameWithoutExtension(legacyPath);
        var target = Path.Combine(dir, baseName + Extension);
        for (var i = 2; File.Exists(target); i++) target = Path.Combine(dir, $"{baseName}-{i}{Extension}");
        var fileId = RandomNumberGenerator.GetBytes(16);
        byte[] header = [.. Magic, 1, (byte)(raw ? 1 : 0), .. fileId];
        var key = FileKey(recordingKey, fileId);
        try
        {
            using var fs = new FileStream(target, FileMode.CreateNew, FileAccess.Write, FileShare.None);
            fs.Write(header);
            const int chunk = 64 * 1024;
            ulong index = 0;
            using var gcm = new AesGcm(key, 16);
            Span<byte> len = stackalloc byte[4];
            for (var off = 0; off < bytes.Length || index == 0; off += chunk)
            {
                var n = Math.Min(chunk, bytes.Length - off);
                var final = off + n >= bytes.Length;
                var nonce = RandomNumberGenerator.GetBytes(12);
                var ct = new byte[n];
                var tag = new byte[16];
                gcm.Encrypt(nonce, bytes.AsSpan(off, n), ct, tag, Aad(header, index, final));
                BinaryPrimitives.WriteUInt32LittleEndian(len, (uint)n);
                fs.Write(len); fs.Write(nonce); fs.Write(ct); fs.Write(tag);
                index++;
                if (final) break;
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(bytes);
        }
        File.SetLastWriteTime(target, File.GetLastWriteTime(legacyPath));
        return target;
    }
}

/// <summary>
/// Pemeliharaan log: hapus rekaman lebih tua dari N hari, batasi total ukuran folder rekaman (hapus yang terlama),
/// dan enkripsi rekaman teks lama. Dijalankan saat vault dibuka, setiap jam, dan setiap kali rekaman selesai.
/// </summary>
internal static class LogMaintenance
{
    private static readonly SemaphoreSlim Busy = new(1, 1);
    private static Timer? _timer;

    public static void StartSchedule()
    {
        _timer ??= new Timer(_ => Run(), null, TimeSpan.FromMinutes(1), TimeSpan.FromHours(1));
    }

    /// <summary>File rekaman lama berformat teks (dibuat GoShell sebelum enkripsi): "nama_yyyyMMdd-HHmmss*.log".</summary>
    private static readonly Regex LegacyName = new(@"_\d{8}-\d{6}(-\d+)?\.log$", RegexOptions.IgnoreCase);

    public static int LegacyCount()
    {
        try { return Directory.Exists(SessionRecorder.Dir) ? Directory.GetFiles(SessionRecorder.Dir, "*.log").Count(f => LegacyName.IsMatch(f)) : 0; }
        catch { return 0; }
    }

    public static void Run()
    {
        if (!Busy.Wait(0)) return;
        try
        {
            Screenshots.Cleanup();
            var dir = SessionRecorder.Dir;
            if (!Directory.Exists(dir)) return;
            var deleted = 0;

            // 1. Enkripsi rekaman teks lama (bila vault terbuka)
            if (App.Model?.RecordingKey is { } key)
            {
                var migrated = 0;
                foreach (var f in Directory.GetFiles(dir, "*.log").Where(f => LegacyName.IsMatch(f)))
                {
                    try
                    {
                        SessionRecorder.EncryptLegacy(f, key);
                        File.Delete(f);
                        migrated++;
                    }
                    catch { }
                }
                CryptographicOperations.ZeroMemory(key);
                if (migrated > 0) App.Model?.Audit("session.log.encrypt_legacy", dir, $"{migrated} rekaman teks lama dienkripsi");
            }

            var files = Directory.GetFiles(dir, "*" + SessionRecorder.Extension)
                .Where(f => !SessionRecorder.IsOpen(f))
                .Select(f => new FileInfo(f))
                .OrderBy(f => f.LastWriteTimeUtc)
                .ToList();

            // 2. Umur maksimum
            var days = Settings.Int(Settings.LogRetentionDays, 30);
            if (days > 0)
            {
                var cutoff = DateTime.UtcNow.AddDays(-days);
                foreach (var f in files.Where(f => f.LastWriteTimeUtc < cutoff).ToList())
                {
                    try { f.Delete(); files.Remove(f); deleted++; } catch { }
                }
            }

            // 3. Total ukuran maksimum: hapus yang terlama dulu
            var maxTotal = Settings.Int(Settings.LogMaxTotalMb, 500) * 1024L * 1024L;
            if (maxTotal > 0)
            {
                var total = files.Sum(f => f.Length);
                foreach (var f in files.ToList())
                {
                    if (total <= maxTotal) break;
                    try { total -= f.Length; f.Delete(); deleted++; } catch { }
                }
            }
            if (deleted > 0) App.Model?.Audit("session.log.cleanup", dir, $"{deleted} rekaman dihapus otomatis (umur > {days} hari / batas total)");
        }
        catch { }
        finally { Busy.Release(); }
    }
}
