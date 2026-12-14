using System;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace GoShell;

/// <summary>Keputusan pengaman auto-isi sudo setelah menerima output server.</summary>
internal enum SudoVerdict
{
    /// <summary>Tidak ada yang perlu dilakukan.</summary>
    None,
    /// <summary>Prompt sudo asli server ini: isi password tanpa bertanya.</summary>
    Fill,
    /// <summary>Prompt sudo, tetapi asalnya tidak bisa dipastikan: tanya pengguna dulu.</summary>
    Confirm,
    /// <summary>Prompt sudo untuk user lain: jangan isi (beri tahu pengguna).</summary>
    OtherUser,
}

/// <summary>
/// Logika pengaman auto-isi password sudo, tanpa ketergantungan UI (bisa diuji unit).
/// Aturannya:
/// <list type="bullet">
/// <item>siaga hanya karena perintah yang DIEKSEKUSI pengguna berisi sudo (ketikan/riwayat/tempel/snippet/broadcast),
///   bukan karena teks di output server;</item>
/// <item>prompt harus berupa prompt sudo yang menjadi teks TERAKHIR di layar (belum diikuti baris baru),
///   dan hanya boleh didahului gema perintah itu sendiri — teks prompt yang tercetak dari file/log tidak diisi;</item>
/// <item>diisi diam-diam hanya bila perintah dijalankan dari prompt ASLI server ini (user@host yang dipelajari saat
///   connect), prompt menyebut username host ini, dan panel ini belum pernah menjalankan ssh/telnet/mosh
///   (setelah itu prompt bisa dipalsukan server lain) — selain itu minta konfirmasi;</item>
/// <item>tepat sebelum password dikirim (otomatis maupun lewat konfirmasi), prompt sudo harus masih menunggu.</item>
/// </list>
/// </summary>
internal sealed class SudoGuard
{
    /// <summary>Batas waktu jawaban dialog konfirmasi; sudo bawaan sendiri menunggu ±5 menit.</summary>
    public static readonly TimeSpan ConfirmTimeout = TimeSpan.FromSeconds(60);
    private static readonly TimeSpan ArmWindow = TimeSpan.FromSeconds(15);

    private static readonly Regex AnsiStrip =
        new(@"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]", RegexOptions.Compiled);
    private static readonly Regex SudoCmdRegex =
        new(@"(?:^|[;&|]\s*)sudo\b", RegexOptions.Compiled | RegexOptions.IgnoreCase);
    /// <summary>"sudo" sebagai kata perintah di baris layar (setelah prompt), mis. "admin@web01:~$ sudo su".</summary>
    private static readonly Regex SudoInScreenRegex =
        new(@"(?:^|[\s;&|$#>\]])sudo\b", RegexOptions.Compiled | RegexOptions.IgnoreCase);
    /// <summary>Perintah yang membuka shell di server LAIN dari panel ini.</summary>
    private static readonly Regex NestedCmdRegex =
        new(@"(?:^|[\s;&|$#>\]])(?:ssh|telnet|mosh|autossh|sshpass)(?:\s|$)", RegexOptions.Compiled | RegexOptions.IgnoreCase);
    private static readonly Regex UserAtHostRegex =
        new(@"(?<u>[A-Za-z0-9._-]+)@(?<h>[A-Za-z0-9._-]+)", RegexOptions.Compiled);
    /// <summary>
    /// "[sudo] password for u:" (sudo klasik) atau "[sudo: authenticate] Password:" (sudo-rs — bawaan Ubuntu 25.10+;
    /// tanpa nama user karena selalu meminta password user yang menjalankan sudo).
    /// </summary>
    private static readonly Regex ExplicitPromptRegex =
        new(@"^\[sudo(?<rs>:\s*authenticate)?\]\s*(?:password|kata\s+sandi|passwort|mot\s+de\s+passe)(?:\s+(?:for|untuk|für|de|pour)\s+(?<u>[^:\s]+))?\s*:$",
            RegexOptions.Compiled | RegexOptions.IgnoreCase);
    private static readonly Regex GenericPromptRegex =
        new(@"^(?:password\s+for\s+(?<u>[^:\s]+)|kata\s+sandi\s+untuk\s+(?<u>[^:\s]+)|password)\s*:$",
            RegexOptions.Compiled | RegexOptions.IgnoreCase);
    private static readonly Regex FailRegex =
        new(@"(Sorry,\s*try\s*again|incorrect\s*password|Maaf,\s*coba\s*lagi|authentication\s*failure|authentication\s*failed|incorrect\s*authentication)",
            RegexOptions.Compiled | RegexOptions.IgnoreCase);

    private readonly string _username;
    private readonly Func<DateTime> _now;
    private readonly StringBuilder _inputLine = new();
    private readonly StringBuilder _outTail = new();     // output sejak Enter terakhir
    private readonly StringBuilder _screenTail = new();  // output terakhir (perkiraan isi layar)
    private int _esc;                                    // 0 normal, 1 setelah ESC, 2 di dalam CSI/SS3
    private bool _edited;                                // baris ini memakai panah/riwayat: ketikan tidak utuh
    private DateTime _armedUntil = DateTime.MinValue;
    private DateTime _promptAt = DateTime.MinValue;
    private DateTime _lastFill = DateTime.MinValue;
    private bool _done;
    private bool _awaiting;
    private string _command = "";
    private bool _atHome;

    public SudoGuard(string? username, Func<DateTime>? now = null)
    {
        _username = username ?? "";
        _now = now ?? (() => DateTime.UtcNow);
    }

    /// <summary>Host prompt asli (bagian "host" dari user@host) yang dipelajari dari Enter pertama.</summary>
    public string? HomeHost { get; private set; }
    /// <summary>Panel ini pernah menjalankan ssh/telnet/mosh: prompt sesudahnya bisa milik server lain.</summary>
    public bool Nested { get; private set; }
    /// <summary>Alasan konfirmasi terakhir (untuk ditampilkan di dialog).</summary>
    public string Reason { get; private set; } = "";
    /// <summary>Username di prompt sudo terakhir yang ditolak (verdict OtherUser).</summary>
    public string PromptUser { get; private set; } = "";
    public bool AwaitingConfirm => _awaiting && !_done && _now() - _promptAt <= ConfirmTimeout;

    /// <summary>Catat ketikan pengguna (atau broadcast/snippet) sebelum dikirim ke server.</summary>
    /// <param name="screenLine">Baris layar saat Enter dari xterm (prompt + perintah); null = perkiraan dari output.</param>
    public void OnInput(string input, string? screenLine = null)
    {
        foreach (var ch in input)
        {
            // Urutan escape (panah, Home/End, dsb.) bukan teks perintah; isi baris diambil dari layar
            if (_esc == 1) { _esc = ch is '[' or 'O' ? 2 : 0; continue; }
            if (_esc == 2) { if (ch is >= '@' and <= '~') _esc = 0; continue; }
            if (ch == '\x1b') { _esc = 1; _edited = true; continue; }

            if (ch is '\r' or '\n') OnEnter(screenLine);
            else if (ch is '\u0003' or '\u0015') // Ctrl+C / Ctrl+U
            {
                _inputLine.Clear();
                _edited = false;
                Reset();
            }
            else if (ch is '\x7f' or '\b') { if (_inputLine.Length > 0) _inputLine.Length--; }
            else if (!char.IsControl(ch) && _inputLine.Length < 512) _inputLine.Append(ch);
        }
    }

    private void OnEnter(string? screenLine)
    {
        var typed = _inputLine.ToString().Trim();
        _inputLine.Clear();
        var screen = (screenLine ?? LastScreenLine()).Trim();
        LearnHomePrompt(screen);
        Reset();

        var fromScreen = CommandFromScreen(screen);
        // Ketikan utuh (tanpa panah/riwayat) paling akurat: gema di layar bisa belum lengkap saat Enter
        var typedSudo = SudoCmdRegex.IsMatch(typed);
        var command = typedSudo && !_edited ? typed : fromScreen.Length > 0 ? fromScreen : typed;
        _edited = false;
        // ssh dari riwayat (panah atas) tidak terlihat di ketikan, jadi baris layar juga diperiksa.
        // Salah deteksi hanya membuat GoShell bertanya dulu (arah aman).
        if (NestedCmdRegex.IsMatch(typed) || NestedCmdRegex.IsMatch(screen)) Nested = true;
        if (!typedSudo && fromScreen.Length == 0) return;

        _armedUntil = _now() + ArmWindow;
        _outTail.Clear();
        _command = command;
        _atHome = IsHomePrompt(screen);
    }

    private void Reset()
    {
        _armedUntil = DateTime.MinValue;
        _done = false;
        _awaiting = false;
    }

    /// <summary>Hentikan siaga untuk perintah ini (tidak akan mengisi lagi sampai Enter berikutnya).</summary>
    public void Disarm()
    {
        _done = true;
        _awaiting = false;
        _armedUntil = DateTime.MinValue;
    }

    /// <summary>Password sudah (akan) dikirim untuk perintah ini.</summary>
    public void MarkFilled()
    {
        Disarm();
        _lastFill = _now();
    }

    /// <summary>Proses potongan output server; kembalikan apa yang harus dilakukan.</summary>
    public SudoVerdict OnOutput(string chunk)
    {
        var clean = AnsiStrip.Replace(chunk, "");
        if (clean.Length == 0) return SudoVerdict.None;
        _screenTail.Append(clean);
        if (_screenTail.Length > 2000) _screenTail.Remove(0, _screenTail.Length - 2000);
        if (_now() > _armedUntil || _done || _awaiting) return SudoVerdict.None;
        _outTail.Append(clean);
        if (_outTail.Length > 600) _outTail.Remove(0, _outTail.Length - 600);
        if (_now() - _lastFill < TimeSpan.FromSeconds(3)) return SudoVerdict.None;

        var tail = _outTail.ToString();
        // Sudo baru saja menolak password → berhenti (cegah loop & lockout PAM)
        if (FailRegex.IsMatch(tail)) { Disarm(); return SudoVerdict.None; }

        var segments = tail.Split('\n');
        // Prompt harus teks TERAKHIR di layar: "[sudo] ...:\n" (sudah diikuti baris baru) adalah teks biasa
        var m = MatchPrompt(CleanLine(segments[^1]));
        if (m == null) return SudoVerdict.None;
        // Sebelum prompt hanya boleh ada gema perintah (atau potongan akhirnya bila gema terlambat datang)
        foreach (var raw in segments.Take(segments.Length - 1))
        {
            var o = CleanLine(raw);
            if (o.Length == 0) continue;
            if (_command.Length == 0 ||
                !(o.EndsWith(_command, StringComparison.OrdinalIgnoreCase) || _command.EndsWith(o, StringComparison.OrdinalIgnoreCase)))
            {
                Disarm();
                return SudoVerdict.None;
            }
        }

        var user = m.Groups["u"].Success ? m.Groups["u"].Value : "";
        if (user.Length > 0 && !user.Equals(_username, StringComparison.OrdinalIgnoreCase))
        {
            Disarm();
            PromptUser = user;
            return SudoVerdict.OtherUser;
        }

        // sudo-rs tidak menyebut nama user; penanda "[sudo: authenticate]" sudah memastikan ini prompt sudo
        var sudoRs = m.Groups["rs"].Success;
        if (_atHome && !Nested && (user.Length > 0 || sudoRs)) return SudoVerdict.Fill;

        _awaiting = true;
        _promptAt = _now();
        Reason = HomeHost == null ? "prompt shell tidak dikenali (tidak memuat user@host)"
            : Nested ? "panel ini pernah menjalankan ssh/telnet ke server lain, jadi prompt bisa berasal dari server lain"
            : !_atHome ? $"perintah tidak dijalankan dari prompt {_username}@{HomeHost}"
            : "prompt \"Password:\" tidak menyebut nama user (bisa milik program lain)";
        return SudoVerdict.Confirm;
    }

    /// <summary>Prompt sudo masih menunggu jawaban: teks terakhir di layar masih berupa prompt sudo.</summary>
    public bool PromptStillWaiting()
    {
        var t = _screenTail.ToString();
        var i = t.LastIndexOf('\n');
        return MatchPrompt(CleanLine(i >= 0 ? t[(i + 1)..] : t)) != null;
    }

    private static Match? MatchPrompt(string line)
    {
        if (line.Length == 0) return null;
        var m = ExplicitPromptRegex.Match(line);
        if (!m.Success) m = GenericPromptRegex.Match(line);
        return m.Success ? m : null;
    }

    private string LastScreenLine()
    {
        var t = _screenTail.ToString();
        var i = t.LastIndexOf('\n');
        return CleanLine(i >= 0 ? t[(i + 1)..] : t);
    }

    private void LearnHomePrompt(string screen)
    {
        if (HomeHost != null || _username.Length == 0) return;
        foreach (Match m in UserAtHostRegex.Matches(screen))
        {
            if (m.Index > 60) break;
            if (m.Groups["u"].Value.Equals(_username, StringComparison.OrdinalIgnoreCase)) { HomeHost = m.Groups["h"].Value; return; }
        }
    }

    private bool IsHomePrompt(string screen)
    {
        if (HomeHost == null || _username.Length == 0) return false;
        var token = $"{_username}@{HomeHost}";
        var idx = screen.IndexOf(token, StringComparison.OrdinalIgnoreCase);
        if (idx < 0 || idx > 60) return false;
        var end = idx + token.Length; // harus batas prompt, bukan mis. "admin@web01x"
        if (end < screen.Length && (char.IsLetterOrDigit(screen[end]) || screen[end] is '.' or '-' or '_')) return false;
        var s = SudoInScreenRegex.Match(screen);
        return !s.Success || idx < s.Index;
    }

    /// <summary>Perintah sudo di baris layar, mulai dari kata "sudo" (kosong bila tidak ada).</summary>
    private static string CommandFromScreen(string screen)
    {
        var s = SudoInScreenRegex.Match(screen);
        if (!s.Success) return "";
        var start = s.Index + (screen[s.Index] is 's' or 'S' ? 0 : 1);
        return screen[start..].Trim();
    }

    private static string CleanLine(string l)
    {
        // ConPTY/readline kadang menimpa baris dengan \r: ambil bagian terakhir yang terlihat
        var r = l.TrimEnd(' ', '\t', '\r').LastIndexOf('\r');
        if (r >= 0) l = l[(r + 1)..];
        return l.Trim(' ', '\t', '\r');
    }
}
