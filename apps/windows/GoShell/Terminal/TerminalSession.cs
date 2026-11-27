using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.Web.WebView2.Core;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>Satu tab terminal = satu proses ssh.exe di dalam ConPTY, ditampilkan oleh xterm.js (WebView2).</summary>
internal sealed class TerminalSession
{
    public enum Status { Connecting, Connected, Reconnecting, Disconnected }

    public Guid Id { get; } = Guid.NewGuid();
    public Host Host { get; private set; }
    /// <summary>Shell lokal (PowerShell/CMD/WSL), null = sesi SSH.</summary>
    public LocalShell? Local { get; }
    public bool IsLocal => Local != null;
    public string Title { get; private set; }
    public string? ThemeId { get; private set; }
    public Status State { get; private set; } = Status.Connecting;
    public int? ExitCode { get; private set; }
    public string? ReconnectInfo { get; private set; }
    public bool IsAutoReconnecting => _reconnectCts != null;
    public WebView2 View { get; }
    public event Action? Changed;

    private SshKey? _key;
    private Host? _jump;
    private readonly string? _run;
    private readonly AppModel _model;
    private readonly DispatcherQueue _dq;
    private ITerminalBackend? _pty;
    private SshCommand? _cmd;
    private string? _logId;
    private SessionRecorder? _recorder;
    private bool _x11Missing;

    /// <summary>Folder kerja shell di server (dari OSC 7), bila diketahui.</summary>
    public string? Cwd { get; private set; }

    /// <summary>
    /// Baris pengaturan OSC 7 untuk bash & zsh (hanya untuk sesi ini; .bashrc tidak diubah). Diawali spasi agar
    /// tidak masuk riwayat shell (HISTCONTROL=ignorespace / HIST_IGNORE_SPACE).
    /// </summary>
    private const string CwdSetup =
        @" __gs7(){ printf '\033]7;file://%s%s\033\\' ""${HOSTNAME:-$HOST}"" ""$PWD""; }; if [ -n ""$ZSH_VERSION"" ]; then precmd_functions+=(__gs7); else PROMPT_COMMAND=""__gs7${PROMPT_COMMAND:+;$PROMPT_COMMAND}""; fi; __gs7" + "\r";

    /// <summary>Sedang merekam output ke file.</summary>
    public bool Recording => _recorder != null;
    public string? RecordingPath => _recorder?.FilePath;
    private bool _ready, _gotData, _terminated;
    private int _cols = 100, _rows = 30;
    private readonly StringBuilder _pending = new();
    private bool _flushQueued;

    // Auto-reconnect saat terputus: 3x percobaan cepat (3d, 5d, 5d) lalu 3x jeda 1 menit (60d)
    private const int FastReconnectAttempts = 3;
    private const int SlowReconnectAttempts = 3;
    private const int TotalReconnectAttempts = FastReconnectAttempts + SlowReconnectAttempts;
    private DateTime _connectedSinceUtc = DateTime.MinValue;
    private int _reconnectAttempt;
    private CancellationTokenSource? _reconnectCts;

    // Auto-fill password sudo: deteksi prompt [sudo] (Inggris/Indonesia) maupun Password: setelah perintah sudo
    private readonly StringBuilder _inputLine = new();
    private readonly StringBuilder _outTail = new();
    private DateTime _sudoArmedUntil = DateTime.MinValue;
    private DateTime _lastSudoFillUtc = DateTime.MinValue;
    private bool _sudoFilledForThisCommand;
    private static readonly System.Text.RegularExpressions.Regex AnsiStrip =
        new(@"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]", System.Text.RegularExpressions.RegexOptions.Compiled);
    private static readonly System.Text.RegularExpressions.Regex SudoCmdRegex =
        new(@"(?:^|[;&|]\s*)sudo\b", System.Text.RegularExpressions.RegexOptions.Compiled | System.Text.RegularExpressions.RegexOptions.IgnoreCase);
    private static readonly System.Text.RegularExpressions.Regex ExplicitSudoPromptRegex =
        new(@"\[sudo\]\s*(?:password|kata\s+sandi|passwort|mot\s+de\s+passe)[^:\r\n]*:\s*$",
            System.Text.RegularExpressions.RegexOptions.Compiled | System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.Multiline);
    private static readonly System.Text.RegularExpressions.Regex GenericSudoPromptRegex =
        new(@"(?:password\s+for\s+[^:\r\n]+|kata\s+sandi\s+untuk\s+[^:\r\n]+|^Password)\s*:\s*$",
            System.Text.RegularExpressions.RegexOptions.Compiled | System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.Multiline);
    private static readonly System.Text.RegularExpressions.Regex SudoFailRegex =
        new(@"(Sorry,\s*try\s*again|incorrect\s*password|Maaf,\s*coba\s*lagi|authentication\s*failure)",
            System.Text.RegularExpressions.RegexOptions.Compiled | System.Text.RegularExpressions.RegexOptions.IgnoreCase);

    public TerminalSession(Host host, SshKey? key, Host? jump, string? run, AppModel model, LocalShell? local = null)
    {
        Host = host; _key = key; _jump = jump; _run = run; _model = model; Local = local;
        Title = host.Title();
        ThemeId = host.TerminalTheme;
        _dq = DispatcherQueue.GetForCurrentThread();
        View = new WebView2 { DefaultBackgroundColor = Theme.Hex(TerminalThemes.Get(ThemeId).Bg) };
        _ = InitAsync();
    }

    private async Task InitAsync()
    {
        try
        {
            await View.EnsureCoreWebView2Async();
        }
        catch (Exception e)
        {
            _model.Flash("WebView2 Runtime tidak tersedia: " + e.Message);
            return;
        }
        var core = View.CoreWebView2;
        var s = core.Settings;
        s.AreDefaultContextMenusEnabled = false;
        s.AreDevToolsEnabled = false;
        s.IsStatusBarEnabled = false;
        s.IsZoomControlEnabled = false;
        s.AreBrowserAcceleratorKeysEnabled = false;
        s.IsPasswordAutosaveEnabled = false;
        s.IsGeneralAutofillEnabled = false;
        var dir = Path.Combine(AppContext.BaseDirectory, "Assets", "terminal");
        core.SetVirtualHostNameToFolderMapping("goshell.terminal", dir, CoreWebView2HostResourceAccessKind.DenyCors);
        core.WebMessageReceived += OnMessage;
        // Tautan di terminal tidak dibuka di dalam WebView
        core.NewWindowRequested += (_, a) => { a.Handled = true; Ui.Open(a.Uri); };
        core.NavigationStarting += (_, a) => { if (!a.Uri.StartsWith("https://goshell.terminal/")) { a.Cancel = true; Ui.Open(a.Uri); } };
        View.Source = new Uri("https://goshell.terminal/terminal.html");
    }

    private void OnMessage(CoreWebView2 sender, CoreWebView2WebMessageReceivedEventArgs args)
    {
        using var doc = JsonDocument.Parse(args.WebMessageAsJson);
        var m = doc.RootElement;
        switch (m.GetProperty("t").GetString())
        {
            case "ready":
                _ready = true;
                _cols = m.GetProperty("cols").GetInt32();
                _rows = m.GetProperty("rows").GetInt32();
                PushTheme();
                PushConfig();
                Start();
                break;
            case "in":
                var input = m.GetProperty("d").GetString() ?? "";
                TrackSudoCommandInput(input);
                _pty?.Write(input);
                // Broadcast (multi-exec): ketikan di terminal aktif ikut dikirim ke target — kecuali balasan otomatis
                // terminal (laporan kursor dsb.) yang hanya relevan untuk server panel ini
                var auto = m.TryGetProperty("auto", out var au) && au.ValueKind == JsonValueKind.True;
                if (!auto && _model.Broadcast && _model.ActiveSessionId == Id)
                    foreach (var target in _model.BroadcastTargets(this)) target.WriteInput(input);
                break;
            case "resize":
                _cols = m.GetProperty("cols").GetInt32();
                _rows = m.GetProperty("rows").GetInt32();
                _pty?.Resize(_cols, _rows);
                break;
            case "title":
                var t = m.GetProperty("s").GetString();
                // ConPTY mengirim judul jendela console (path ssh.exe) — abaikan, pakai judul dari server saja
                if (!string.IsNullOrWhiteSpace(t) && !t.Contains(":\\") && !t.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
                { Title = t; Changed?.Invoke(); }
                break;
            case "hist":
                CommandHistory.Add(m.GetProperty("cmd").GetString() ?? "", Host.Id);
                break;
            case "copy":
                Ui.CopyText(m.GetProperty("s").GetString() ?? "");
                break;
            case "paste":
                _ = PasteAsync();
                break;
            case "menu":
                ShowMenu(m.GetProperty("x").GetDouble(), m.GetProperty("y").GetDouble(), m.GetProperty("sel").GetBoolean());
                break;
            case "key":
                _model.HandleTerminalShortcut(m.GetProperty("k").GetString() ?? "");
                break;
            case "focused":
                _model.PaneFocused(this);
                break;
            case "drop":
                // File yang diseret ke terminal: SSH → upload ke folder kerja; lokal → tempel path-nya
                var dropped = (args.AdditionalObjects ?? (System.Collections.Generic.IReadOnlyList<object>)[])
                    .OfType<CoreWebView2File>().Select(f => f.Path).Where(p => !string.IsNullOrEmpty(p)).ToList();
                if (dropped.Count == 0) break;
                if (IsLocal) Post(new { t = "paste", d = string.Join(" ", dropped.Select(p => p.Contains(' ') ? $"\"{p}\"" : p)) });
                else _ = _model.UploadToTerminal(this, dropped);
                break;
            case "cwd":
                var path = m.GetProperty("path").GetString();
                if (!string.IsNullOrEmpty(path) && path != Cwd) { Cwd = path; _model.TerminalCwdChanged(this); }
                break;
        }
    }

    private void Post(object o)
    {
        if (!_ready || View.CoreWebView2 == null) return;
        View.CoreWebView2.PostWebMessageAsJson(JsonSerializer.Serialize(o));
    }

    public void PushTheme()
    {
        var d = TerminalThemes.Get(ThemeId);
        View.DefaultBackgroundColor = Theme.Hex(d.Bg);
        Post(new { t = "theme", theme = TerminalThemes.ToXterm(d), light = d.IsLight });
    }

    public void PushConfig() => Post(new
    {
        // Mode Linux: popup autocomplete mati kecuali dinyalakan sendiri oleh pengguna
        t = "cfg", enabled = Settings.Bool(Settings.Autocomplete, !Settings.Bool(Settings.LinuxMode, true)), hostId = Host.Id,
        linuxMode = Settings.Bool(Settings.LinuxMode, true),
        history = CommandHistory.Commands(Host.Id), common = CommonCommands,
        snippets = _model.Snippets.Select(s => new { label = s.Label, command = s.Command }).ToArray()
    });

    private bool _pasting;

    private async Task PasteAsync()
    {
        if (_pasting) return;
        _pasting = true;
        try
        {
            var text = await Ui.PasteText();
            if (string.IsNullOrEmpty(text)) return;
            text = text.Replace("\r\n", "\n");
            // Teks multi-baris bisa langsung dieksekusi shell baris demi baris: minta konfirmasi dulu
            var lines = text.TrimEnd('\n').Split('\n');
            if (lines.Length > 1 && Settings.Bool(Settings.ConfirmMultiline, true))
            {
                var preview = string.Join("\n", lines.Take(6).Select(l => l.Length > 90 ? l[..90] + "…" : l)) + (lines.Length > 6 ? $"\n… (+{lines.Length - 6} baris)" : "");
                if (!await Ui.Confirm($"Tempel {lines.Length} baris?", $"Setiap baris bisa langsung dijalankan di server.\n\n{preview}", "Tempel", false)) return;
            }
            Post(new { t = "paste", d = text });
        }
        finally { _pasting = false; }
    }

    private void ShowMenu(double x, double y, bool hasSelection)
    {
        var f = new MenuFlyout();
        var copy = new MenuFlyoutItem { Text = "Salin", IsEnabled = hasSelection, Icon = new FontIcon { Glyph = G.Copy } };
        copy.Click += (_, _) => Post(new { t = "copySel" });
        var paste = new MenuFlyoutItem { Text = "Tempel", Icon = new FontIcon { Glyph = "" } };
        paste.Click += (_, _) => _ = PasteAsync();
        var all = new MenuFlyoutItem { Text = "Pilih Semua" };
        all.Click += (_, _) => Post(new { t = "selectAll" });
        var clear = new MenuFlyoutItem { Text = "Bersihkan layar" };
        clear.Click += (_, _) => Send("\u000C");
        f.Items.Add(copy); f.Items.Add(paste); f.Items.Add(all);
        f.Items.Add(new MenuFlyoutSeparator()); f.Items.Add(clear);
        var rec = new MenuFlyoutItem { Text = Recording ? "Hentikan rekam sesi" : "Rekam sesi ke file…", Icon = new FontIcon { Glyph = Recording ? G.Stop : G.Save } };
        rec.Click += (_, _) => { if (Recording) StopRecording(); else StartRecording(); };
        var folder = new MenuFlyoutItem { Text = "Buka folder log" };
        folder.Click += (_, _) => { System.IO.Directory.CreateDirectory(SessionRecorder.Dir); Ui.OpenFolder(SessionRecorder.Dir); };
        f.Items.Add(new MenuFlyoutSeparator()); f.Items.Add(rec); f.Items.Add(folder);
        if (!IsLocal)
        {
            var up = new MenuFlyoutItem { Text = "Upload file ke folder ini…", Icon = new FontIcon { Glyph = G.Upload } };
            up.Click += (_, _) => _ = Views.TerminalTransfer.Upload(this);
            var down = new MenuFlyoutItem { Text = "Download dari folder ini…", Icon = new FontIcon { Glyph = G.Download } };
            down.Click += (_, _) => _ = Views.TerminalTransfer.Download(this);
            f.Items.Add(new MenuFlyoutSeparator()); f.Items.Add(up); f.Items.Add(down);
        }
        if (State is Status.Disconnected or Status.Reconnecting)
        {
            var re = new MenuFlyoutItem { Text = State == Status.Reconnecting ? "Sambung ulang sekarang" : "Sambung ulang", Icon = new FontIcon { Glyph = G.Refresh } };
            re.Click += (_, _) => Reconnect();
            f.Items.Add(re);
        }
        if (State == Status.Reconnecting)
        {
            var cancel = new MenuFlyoutItem { Text = "Batalkan sambung ulang otomatis", Icon = new FontIcon { Glyph = G.Stop } };
            cancel.Click += (_, _) => CancelAutoReconnect();
            f.Items.Add(cancel);
        }
        f.ShowAt(View, new FlyoutShowOptions { Position = new Windows.Foundation.Point(x, y) });
    }

    /// <summary>Kirim input langsung ke proses (dipakai broadcast); tidak melewati xterm.js terminal ini.</summary>
    public void WriteInput(string data) => _pty?.Write(data);

    // MARK: Rekam sesi

    private string RecordTarget => IsLocal ? Local!.Name : $"{Host.Username}@{Host.Hostname}:{Host.Port}";

    public void StartRecording()
    {
        if (_recorder != null) return;
        try
        {
            var key = _model.RecordingKey ?? throw new InvalidOperationException("Vault terkunci");
            try { _recorder = SessionRecorder.Start(Title, RecordTarget, key); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            _model.Audit("session.log.start", RecordTarget, _recorder.FilePath);
            _model.Flash($"Merekam sesi ke {System.IO.Path.GetFileName(_recorder.FilePath)}");
        }
        catch (Exception e)
        {
            _recorder = null;
            _model.Flash($"Gagal mulai rekam: {e.Message}");
        }
        Changed?.Invoke();
        _model.SessionStatusChanged();
    }

    public void StopRecording()
    {
        if (_recorder is not { } r) return;
        _recorder = null;
        r.Dispose();
        _model.Audit("session.log.stop", RecordTarget, r.FilePath);
        _model.Flash($"Rekaman terenkripsi disimpan: {System.IO.Path.GetFileName(r.FilePath)}");
        Changed?.Invoke();
        _model.SessionStatusChanged();
    }

    public void ApplyTheme(string? id) { ThemeId = id; PushTheme(); Changed?.Invoke(); }

    /// <summary>Kirim teks seolah diketik (snippet) — ikut dilacak autocomplete & deteksi sudo.</summary>
    public void Send(string text)
    {
        TrackSudoCommandInput(text);
        Post(new { t = "input", d = text });
    }

    private string? CurrentHostPassword() => _model.HostById(Host.Id)?.Password ?? Host.Password;

    private void TrackSudoCommandInput(string input)
    {
        if (IsLocal) return;
        foreach (var ch in input)
        {
            if (ch is '\r' or '\n')
            {
                var line = _inputLine.ToString().Trim();
                _inputLine.Clear();
                // Reset flag pada setiap Enter baru (termasuk saat pengguna memakai panah atas / tab-complete)
                _sudoFilledForThisCommand = false;
                if (line.Length > 0 && SudoCmdRegex.IsMatch(line))
                {
                    _sudoArmedUntil = DateTime.UtcNow.AddSeconds(15);
                    _outTail.Clear();
                }
            }
            else if (ch is '\u0003' or '\u0015') // Ctrl+C / Ctrl+U
            {
                _inputLine.Clear();
                _sudoArmedUntil = DateTime.MinValue;
                _sudoFilledForThisCommand = false;
            }
            else if (ch is '\x7f' or '\b')
            {
                if (_inputLine.Length > 0) _inputLine.Length--;
            }
            else if (!char.IsControl(ch))
            {
                if (_inputLine.Length < 512) _inputLine.Append(ch);
            }
        }
    }

    private void MaybeAutoFillSudoPassword(string chunk)
    {
        if (IsLocal || !Settings.Bool(Settings.AutoSudoPassword, true)) return;

        var clean = AnsiStrip.Replace(chunk, "");
        if (clean.Length == 0) return;
        _outTail.Append(clean);
        if (_outTail.Length > 400) _outTail.Remove(0, _outTail.Length - 400);

        // Jika pengguna memanggil `sudo` lewat panah atas (riwayat) / paste, tangkap dari echo terminal
        if (clean.Contains("sudo ", StringComparison.OrdinalIgnoreCase) || clean.Contains("sudo\r", StringComparison.OrdinalIgnoreCase))
            _sudoArmedUntil = DateTime.UtcNow.AddSeconds(15);

        if (_sudoFilledForThisCommand) return;
        if ((DateTime.UtcNow - _lastSudoFillUtc).TotalSeconds < 3.0) return;

        var tail = _outTail.ToString();
        // Jangan isi ulang bila sudo baru saja menolak password (cegah loop & lockout PAM)
        if (SudoFailRegex.IsMatch(tail))
        {
            _sudoFilledForThisCommand = true;
            _sudoArmedUntil = DateTime.MinValue;
            return;
        }

        // Ambil baris terakhir yang tidak kosong (ConPTY kadang menambahkan spasi kanan)
        var trimmedTail = tail.TrimEnd(' ', '\t');
        bool isExplicitSudo = ExplicitSudoPromptRegex.IsMatch(trimmedTail);
        bool isArmedGeneric = DateTime.UtcNow <= _sudoArmedUntil && GenericSudoPromptRegex.IsMatch(trimmedTail);
        if (!isExplicitSudo && !isArmedGeneric) return;

        var pw = CurrentHostPassword();
        if (string.IsNullOrEmpty(pw)) return;

        _sudoFilledForThisCommand = true;
        _sudoArmedUntil = DateTime.MinValue;
        _lastSudoFillUtc = DateTime.UtcNow;
        _outTail.Clear();
        // Jeda 80ms agar sudo selesai mematikan echo PTY sebelum password dikirim
        _ = Task.Delay(80).ContinueWith(_ => _dq.TryEnqueue(() =>
        {
            if (State == Status.Connected && _pty != null && !string.IsNullOrEmpty(pw))
            {
                _pty.Write(pw + "\r");
                _model.Flash("Password sudo diisi otomatis");
            }
        }));
    }

#if DEBUG
    public void DebugAccept() => Post(new { t = "acceptAc" });
#endif

    public void Focus()
    {
        View.Focus(FocusState.Programmatic);
        Post(new { t = "focus" });
    }

    // MARK: Proses

    private void Start()
    {
        _terminated = false;
        _gotData = false;
        if (Local is { } shell)
        {
            State = Status.Connecting;
            ExitCode = null;
            Changed?.Invoke();
            var env = new System.Collections.Generic.Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (System.Collections.DictionaryEntry e in Environment.GetEnvironmentVariables()) env[(string)e.Key] = (string?)e.Value ?? "";
            env["TERM"] = "xterm-256color";
            env["COLORTERM"] = "truecolor";
            env["TERM_PROGRAM"] = "GoShell";
            try
            {
                ITerminalBackend pty;
                if (shell.Backend is { } make)
                {
                    // Telnet / serial: tanpa ConPTY
                    pty = make(_cols, _rows);
                    _model.Audit(shell.Path + ".open", shell.Target ?? shell.Name);
                }
                else pty = PtyProcess.Start(shell.CommandLine, env, _cols, _rows, Environment.GetFolderPath(Environment.SpecialFolder.UserProfile));
                pty.Output += OnOutput;
                pty.Exited += code => _dq.TryEnqueue(() => { if (_pty == pty) Ended(code); });
                _pty = pty;
            }
            catch (Exception e)
            {
                Write($"\r\n\x1b[31mGagal menjalankan {shell.Name}: {e.Message}\x1b[0m\r\n");
                Ended(255);
            }
            return;
        }
        if (!SshCommand.SshAvailable)
        {
            Write("\r\n\x1b[33mOpenSSH Client belum terpasang di Windows ini.\x1b[0m\r\nPasang lewat Settings → System → Optional features → OpenSSH Client.\r\n");
            State = Status.Disconnected; Changed?.Invoke();
            return;
        }
        // Selalu pakai data host terbaru (mis. setelah host beralih ke SSH key atau password diganti) — penting
        // untuk "Hubungkan ulang" di tab yang dibuat sebelum perubahan itu
        if (_model.HostById(Host.Id) is { } fresh)
        {
            Host = fresh;
            _key = _model.KeyById(fresh.KeyId);
            _jump = _model.HostById(fresh.JumpHostId);
        }
        try { _cmd = new SshCommand(Host, _key, _jump); }
        catch (Exception e)
        {
            Write($"\r\n\x1b[31mHost tidak valid: {Errors.Text(e)}\x1b[0m\r\n");
            State = Status.Disconnected; Changed?.Invoke();
            return;
        }
        // Peringatan X11 ditampilkan setelah data pertama (lihat Flush)
        _x11Missing = Host.X11Forwarding && !X11.ServerRunning();
        State = Status.Connecting;
        ExitCode = null;
        Changed?.Invoke();
        _logId = _model.LogStart(Host);
        if (Settings.Bool(Settings.LogAll, false) && _recorder == null) StartRecording();
        try
        {
            var pty = PtyProcess.Start(_cmd.CommandLine, _cmd.Env, _cols, _rows);
            pty.Output += OnOutput;
            pty.Exited += code => _dq.TryEnqueue(() => { if (_pty == pty) Ended(code); });
            _pty = pty;
        }
        catch (Exception e)
        {
            Write($"\r\n\x1b[31mGagal menjalankan ssh: {e.Message}\x1b[0m\r\n");
            Ended(255);
        }
    }

    private void OnOutput(string s)
    {
        _recorder?.Write(s);
        lock (_pending)
        {
            _pending.Append(s);
            if (_flushQueued) return;
            _flushQueued = true;
        }
        _dq.TryEnqueue(Flush);
    }

    private void Flush()
    {
        string data;
        lock (_pending)
        {
            data = _pending.ToString();
            _pending.Clear();
            _flushQueued = false;
        }
        if (data.Length == 0) return;
        Write(data);
        MaybeAutoFillSudoPassword(data);
        if (!_gotData)
        {
            _gotData = true;
            _connectedSinceUtc = DateTime.UtcNow;
            ReconnectInfo = null;
            // Notifikasi app (teks yang disisipkan ke layar ConPTY akan tertimpa saat ConPTY menggambar ulang)
            if (_x11Missing)
                _model.Flash($"X11: X server tidak terdeteksi di {X11.Display} — jalankan VcXsrv, X410, atau Xming");
            State = Status.Connected;
            Changed?.Invoke();
            _model.SessionStatusChanged();
            // Lacak folder kerja (opsional): pasang OSC 7 di shell server sebelum perintah awal
            if (!IsLocal && Settings.Bool(Settings.TrackCwd, false))
                _ = Task.Delay(350).ContinueWith(_ => _dq.TryEnqueue(() => WriteInput(CwdSetup)));
            var commands = new[] { Host.StartupSnippet, _run }.Where(c => !string.IsNullOrEmpty(c)).ToList();
            for (int i = 0; i < commands.Count; i++)
            {
                var cmd = commands[i]!;
                _ = Task.Delay(600 + i * 300).ContinueWith(_ => _dq.TryEnqueue(() => Send(cmd + "\r")));
            }
        }
    }

    private void Write(string s) => Post(new { t = "out", d = s });

    private void Ended(int code)
    {
        Flush();
        StopRecording();
        _cmd?.Cleanup();
        _model.LogEnd(_logId, code);
        _logId = null;
        _pty?.Dispose();
        _pty = null;
        ExitCode = code;

        // Sesi SSH yang terputus tidak normal (exit code != 0) → auto-reconnect 3x cepat lalu 3x jeda 1 menit
        if (!IsLocal && !_terminated && code != 0 && Settings.Bool(Settings.TerminalAutoReconnect, true))
        {
            // Hanya reset penghitung bila sesi sempat tersambung stabil (>= 8 detik),
            // agar error koneksi awal (mis. Connection timed out / refused) tidak me-reset loop
            if (_connectedSinceUtc != DateTime.MinValue && (DateTime.UtcNow - _connectedSinceUtc).TotalSeconds >= 8)
                _reconnectAttempt = 0;
            _connectedSinceUtc = DateTime.MinValue;

            if (_reconnectAttempt < TotalReconnectAttempts)
            {
                ScheduleAutoReconnect(code);
                return;
            }

            State = Status.Disconnected;
            ReconnectInfo = null;
            Write("\r\n\x1b[31m— koneksi terputus setelah 6 percobaan (3× cepat + 3× jeda 1 menit). Klik kanan → Sambung ulang untuk mencoba lagi —\x1b[0m\r\n");
            Changed?.Invoke();
            _model.SessionStatusChanged();
            return;
        }

        _connectedSinceUtc = DateTime.MinValue;
        _reconnectAttempt = 0;
        ReconnectInfo = null;
        State = Status.Disconnected;
        Write("\r\n\x1b[2m— sesi berakhir —\x1b[0m\r\n");
        Changed?.Invoke();
        _model.SessionStatusChanged();
    }

    private void ScheduleAutoReconnect(int code)
    {
        _reconnectCts?.Cancel();
        _reconnectCts?.Dispose();
        var cts = _reconnectCts = new CancellationTokenSource();

        _reconnectAttempt++;
        bool phase1 = _reconnectAttempt <= FastReconnectAttempts;
        int delaySec = phase1 ? (_reconnectAttempt == 1 ? 3 : 5) : 60;
        int phaseAttempt = phase1 ? _reconnectAttempt : _reconnectAttempt - FastReconnectAttempts;

        State = Status.Reconnecting;
        ReconnectInfo = phase1
            ? $"Menyambung ulang ({phaseAttempt}/{FastReconnectAttempts}) dalam {delaySec}d…"
            : $"Menyambung ulang jeda 1 menit ({phaseAttempt}/{SlowReconnectAttempts})…";

        Write(phase1
            ? $"\r\n\x1b[33m⟳ Koneksi terputus (kode {code}). Sambung ulang otomatis ({phaseAttempt}/{FastReconnectAttempts}) dalam {delaySec} detik…\x1b[0m\r\n"
            : $"\r\n\x1b[33m⟳ Percobaan awal gagal. Sambung ulang otomatis jeda 1 menit ({phaseAttempt}/{SlowReconnectAttempts}) dalam 60 detik…\x1b[0m\r\n");

        Changed?.Invoke();
        _model.SessionStatusChanged();

        _ = Task.Delay(TimeSpan.FromSeconds(delaySec), cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled) return;
            _dq.TryEnqueue(() =>
            {
                if (_terminated || _reconnectCts != cts) return;
                _reconnectCts = null;
                cts.Dispose();
                Write($"\x1b[36m⟳ Menghubungkan ulang ke {Host.Title()}…\x1b[0m\r\n");
                Start();
            });
        });
    }

    public void CancelAutoReconnect()
    {
        if (_reconnectCts == null) return;
        _reconnectCts.Cancel();
        _reconnectCts.Dispose();
        _reconnectCts = null;
        _reconnectAttempt = 0;
        ReconnectInfo = null;
        if (State == Status.Reconnecting)
        {
            State = Status.Disconnected;
            Write("\r\n\x1b[2m— sambung ulang otomatis dibatalkan —\x1b[0m\r\n");
            Changed?.Invoke();
            _model.SessionStatusChanged();
        }
    }

    public void Reconnect()
    {
        _reconnectCts?.Cancel();
        _reconnectCts?.Dispose();
        _reconnectCts = null;
        _reconnectAttempt = 0;
        _connectedSinceUtc = DateTime.MinValue;
        ReconnectInfo = null;
        Kill();
        Post(new { t = "reset" });
        Start();
    }

    private void Kill()
    {
        var p = _pty;
        _pty = null;
        p?.Dispose();
        _cmd?.Cleanup();
        if (_logId != null) { _model.LogEnd(_logId, null); _logId = null; }
    }

    public void Terminate()
    {
        if (_terminated) return;
        _terminated = true;
        _reconnectCts?.Cancel();
        _reconnectCts?.Dispose();
        _reconnectCts = null;
        StopRecording();
        Kill();
        try { View.Close(); } catch { }
    }

    /// <summary>Perintah umum Linux/server untuk saran autocomplete.</summary>
    public static readonly string[] CommonCommands =
    [
        "ls -la", "ls -lah", "cd ..", "cd ~", "pwd", "clear", "exit", "history",
        "cat /etc/os-release", "uname -a", "uptime", "whoami", "hostname -I",
        "df -h", "du -sh *", "du -sh .[!.]* * | sort -h", "free -h", "top", "htop", "ps aux | grep ",
        "kill -9 ", "lsof -i :", "ss -tulpn", "netstat -tulpn", "ip a", "ping -c 4 ", "curl -I ", "wget ",
        "tail -f /var/log/syslog", "tail -n 100 -f ", "journalctl -u ", "journalctl -xe", "dmesg | tail",
        "systemctl status ", "systemctl restart ", "systemctl start ", "systemctl stop ", "systemctl enable ",
        "systemctl list-units --type=service --state=running", "service nginx reload",
        "sudo apt update && sudo apt upgrade -y", "sudo apt install ", "sudo yum install ", "sudo dnf install ",
        "sudo -i", "sudo su -", "chmod +x ", "chmod -R 755 ", "chown -R www-data:www-data ",
        "tar -czvf arsip.tar.gz ", "tar -xzvf ", "unzip ", "zip -r arsip.zip ",
        "find . -name \"*.log\"", "grep -rn \"\" .", "nano ", "vim ", "less ", "mkdir -p ", "rm -rf ", "cp -r ", "mv ",
        "scp ", "rsync -avz ", "ssh-keygen -t ed25519", "crontab -e", "crontab -l",
        "docker ps", "docker ps -a", "docker images", "docker logs -f ", "docker exec -it  bash", "docker compose up -d",
        "docker compose down", "docker compose logs -f", "docker compose ps", "docker system prune -af", "docker stats",
        "git status", "git pull", "git log --oneline -10", "git diff", "git checkout ", "git branch -a",
        "nginx -t", "sudo nginx -t && sudo systemctl reload nginx", "certbot renew --dry-run",
        "pm2 list", "pm2 logs", "pm2 restart all", "php artisan migrate", "php artisan cache:clear",
        "composer install", "npm install", "npm run build", "npm run dev",
        "mysql -u root -p", "psql -U postgres", "redis-cli", "ufw status", "sudo ufw allow ",
        "kubectl get pods -A", "kubectl get svc", "kubectl logs -f ", "kubectl describe pod ",
    ];
}
