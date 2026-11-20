using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace GoShell;

/// <summary>
/// Rekam output terminal ke file (seperti "Session logging" PuTTY/MobaXterm).
/// Bawaan: teks bersih (escape ANSI dibuang, CRLF dinormalkan, backspace diterapkan) agar mudah dibaca & di-grep.
/// Mode mentah: byte apa adanya (bisa diputar ulang dengan <c>cat</c> di terminal).
/// </summary>
internal sealed class SessionRecorder : IDisposable
{
    private readonly StreamWriter _w;
    private readonly bool _raw;
    private readonly object _lock = new();
    private bool _closed;

    public string FilePath { get; }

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

    private SessionRecorder(string path, bool raw, string header)
    {
        FilePath = path;
        _raw = raw;
        _w = new StreamWriter(new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.Read), new UTF8Encoding(false)) { AutoFlush = true };
        if (!raw) _w.Write(header);
    }

    public static SessionRecorder Start(string label, string address)
    {
        var dir = Dir;
        Directory.CreateDirectory(dir);
        var safe = new string(label.Select(c => char.IsLetterOrDigit(c) || c is '-' or '_' or '.' ? c : '_').ToArray()).Trim('_', '.');
        if (safe.Length == 0) safe = "sesi";
        var stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss");
        var path = Path.Combine(dir, $"{safe}_{stamp}.log");
        for (var i = 2; File.Exists(path); i++) path = Path.Combine(dir, $"{safe}_{stamp}-{i}.log");
        var raw = Settings.Bool(Settings.LogRaw, false);
        var header = $"# GoShell — rekaman sesi {label} ({address})\n# Mulai: {DateTime.Now:yyyy-MM-dd HH:mm:ss zzz}\n\n";
        return new SessionRecorder(path, raw, header);
    }

    public void Write(string s)
    {
        lock (_lock)
        {
            if (_closed) return;
            try { _w.Write(_raw ? s : Clean(s)); } catch { }
        }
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
            if (c == '\r') { if (i + 1 < s.Length && s[i + 1] == '\n') continue; continue; }
            if (c == '\b') { if (sb.Length > 0 && sb[^1] != '\n') sb.Length--; continue; }
            if (c == '\a' || c == '\x00' || c == '\x0E' || c == '\x0F') continue;
            sb.Append(c);
        }
        return sb.ToString();
    }

    public void Dispose()
    {
        lock (_lock)
        {
            if (_closed) return;
            _closed = true;
            try
            {
                if (!_raw) _w.Write($"\n\n# Selesai: {DateTime.Now:yyyy-MM-dd HH:mm:ss zzz}\n");
                _w.Dispose();
            }
            catch { }
        }
    }
}
