using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using uniffi.goshell_core;

namespace GoShell;

internal static class Config
{
    /// <summary>OAuth Client ID Google milik GoShell (tipe "iOS"/installed app). Kosong = sync Google Drive nonaktif.
    /// Diisi saat build: <c>dotnet publish -p:GoogleClientID=...</c> (lihat docs/RANCANGAN.md §9).</summary>
    public static readonly string GoogleClientID =
        typeof(Config).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyMetadataAttribute), false)
            .OfType<System.Reflection.AssemblyMetadataAttribute>()
            .FirstOrDefault(a => a.Key == "GoogleClientID")?.Value?.Trim() ?? "";
    /// <summary>Client secret OAuth tipe Desktop (diisi saat build, -p:GoogleClientSecret=...). Untuk app desktop nilai
    /// ini tidak rahasia menurut Google; tetap tidak disimpan di repo.</summary>
    public static readonly string GoogleClientSecret =
        typeof(Config).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyMetadataAttribute), false)
            .OfType<System.Reflection.AssemblyMetadataAttribute>()
            .FirstOrDefault(a => a.Key == "GoogleClientSecret")?.Value?.Trim() ?? "";
    public static bool GoogleConfigured => GoogleClientID.Length > 0 && GoogleClientSecret.Length > 0;

    private static string Meta(string key) =>
        typeof(Config).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyMetadataAttribute), false)
            .OfType<System.Reflection.AssemblyMetadataAttribute>()
            .FirstOrDefault(a => a.Key == key)?.Value?.Trim() ?? "";

    /// <summary>Repo rilis resmi ("pemilik/nama") untuk updater. Diisi saat build (-p:UpdateRepo=...).</summary>
    public static readonly string UpdateRepo = Meta("UpdateRepo");
    /// <summary>Kunci publik Ed25519 (format OpenSSH) penanda tangan SHA256SUMS.txt. Diisi saat build (-p:UpdatePublicKey=...).</summary>
    public static readonly string UpdatePublicKey = Meta("UpdatePublicKey");
    /// <summary>Build versi Microsoft Store (MSIX): update hanya lewat Store.</summary>
    public const bool IsStoreBuild =
#if STORE_BUILD
        true;
#else
        false;
#endif
    /// <summary>Updater hanya aktif bila repo resmi DAN kunci penanda tangan ditanam di build ini (tidak pernah di versi Store).</summary>
    public static bool UpdatesConfigured =>
        !IsStoreBuild &&
        System.Text.RegularExpressions.Regex.IsMatch(UpdateRepo, @"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$") && UpdatePublicKey.StartsWith("ssh-ed25519 ");
    /// <summary>Halaman proyek, hanya bila repo resmi diatur saat build (kosong = tautan disembunyikan).
    /// Tidak ada alamat bawaan agar app tidak mengarahkan pengguna ke repo yang bukan milik GoShell.</summary>
    public static string RepoUrl => UpdatesConfigured ? $"https://github.com/{UpdateRepo}" : "";
    public static string Website => RepoUrl;
    public static string GitHub => RepoUrl;
    public static string Issues => RepoUrl.Length > 0 ? RepoUrl + "/issues" : "";
    public static string Releases => RepoUrl.Length > 0 ? RepoUrl + "/releases" : "";
    public static string Privacy => RepoUrl.Length > 0 ? RepoUrl + "/blob/main/docs/PRIVASI.md" : "";
    public static string Terms => RepoUrl.Length > 0 ? RepoUrl + "/blob/main/LICENSE" : "";

    /// <summary>Data tersinkron (vault) di %APPDATA%\GoShell.</summary>
    public static string DataDir
    {
        get
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "GoShell");
#if DEBUG
            if (Environment.GetEnvironmentVariable("GOSHELL_DATA_DIR") is { Length: > 0 } test) dir = test;
#endif
            Directory.CreateDirectory(dir);
            return dir;
        }
    }

    /// <summary>Data khusus perangkat ini (pengaturan, riwayat, key sementara) di %LOCALAPPDATA%\GoShell.</summary>
    public static string LocalDir
    {
        get
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "GoShell");
#if DEBUG
            if (Environment.GetEnvironmentVariable("GOSHELL_DATA_DIR") is { Length: > 0 } test) dir = Path.Combine(test, "local");
#endif
            Directory.CreateDirectory(dir);
            return dir;
        }
    }

    public static string VaultPath => Path.Combine(DataDir, "vault.goshell");

    /// <summary>Awalan bawaan alamat server GoCloud/Nextcloud (pengguna melengkapi domainnya).</summary>
    public const string NextcloudServer = "https://";

    /// <summary>Audit log per perangkat (terenkripsi, tidak disinkron).</summary>
    public static string AuditDir => Path.Combine(LocalDir, "audit");
    public const uint AuditRetentionMonths = 12;

    public static string Version => typeof(Config).Assembly.GetName().Version?.ToString(3) ?? "0.0.0";
}

/// <summary>Pengaturan lokal (pengganti UserDefaults/AppStorage).</summary>
internal static class Settings
{
    private static Dictionary<string, JsonElement>? _cache;
    private static string FilePath => Path.Combine(Config.LocalDir, "settings.json");

    private static Dictionary<string, JsonElement> All
    {
        get
        {
            if (_cache != null) return _cache;
            try { _cache = JsonSerializer.Deserialize<Dictionary<string, JsonElement>>(File.ReadAllText(FilePath)); } catch { }
            return _cache ??= [];
        }
    }

    public static bool Bool(string key, bool fallback) =>
        All.TryGetValue(key, out var v) && (v.ValueKind == JsonValueKind.True || v.ValueKind == JsonValueKind.False) ? v.GetBoolean() : fallback;

    public static int Int(string key, int fallback) =>
        All.TryGetValue(key, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : fallback;

    public static string? Str(string key) => All.TryGetValue(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    public static void Set(string key, object? value)
    {
        if (value == null) All.Remove(key);
        else All[key] = JsonSerializer.SerializeToElement(value);
        try { File.WriteAllText(FilePath, JsonSerializer.Serialize(All)); } catch { }
    }

    public const string Appearance = "appearance";        // system | light | dark
    public const string HideAddresses = "hideAddresses";
    public const string HostLayout = "hostLayout";        // grid | list
    public const string Autocomplete = "terminal.autocomplete";
    public const string ProfileName = "profile.name";
    public const string ProfilePicture = "profile.picture";
    public const string DbShowTree = "db.showTree";
    public const string LinuxMode = "terminal.linuxMode";                // keyboard & mouse ala PuTTY/Termius (default aktif)
    public const string ConfirmMultiline = "terminal.confirmMultiline";  // konfirmasi tempel multi-baris (default aktif)
    public const string LogAll = "terminal.logAll";                      // rekam semua sesi otomatis (default mati)
    public const string LogDir = "terminal.logDir";                      // folder log sesi (kosong = Dokumen\GoShell Logs)
    public const string LogRaw = "terminal.logRaw";                      // simpan mentah dengan escape ANSI (default: teks bersih)
    public const string SidebarCollapsed = "ui.sidebarCollapsed";       // menu kiri diciutkan (ikon saja)
    public const string StatusPing = "hosts.statusPing";                 // cek online dengan ping ICMP (default mati)
    public const string StatusTcp = "hosts.statusTcp";                   // cek online dengan TCP ke port SSH (default mati)
    public const string HostIcon = "hosts.icon";                         // ikon host global: default | os | glyph:<kode> | image:<data URL>
    public const string AutoOsTag = "hosts.autoOsTag";                   // deteksi OS saat connect → tag otomatis (default aktif)
    public const string HostGrouping = "hosts.grouping";                 // pengelompokan daftar host: group | os
    public const string HostSort = "hosts.sort";                         // urutan daftar host: recent (default) | name
    public const string KnownHostsMigrated = "knownhosts.migrated";     // ~/.ssh/known_hosts sudah diimpor ke vault (sekali)
    public const string LogRetentionDays = "logs.retentionDays";         // hapus rekaman lebih tua dari N hari (0 = tidak pernah; default 30)
    public const string LogMaxFileMb = "logs.maxFileMb";                 // rotasi: ukuran maks satu file rekaman (default 10 MB)
    public const string LogMaxTotalMb = "logs.maxTotalMb";               // total maks folder rekaman, hapus terlama (0 = tanpa batas; default 500)
    public const string AuditRetentionMonths = "audit.retentionMonths";  // simpan audit log N bulan (0 = selamanya; default 12)
    public const string TrackCwd = "terminal.trackCwd";                  // lacak folder kerja (OSC 7) agar SFTP ikut terminal
    public const string AutoSudoPassword = "terminal.autoSudoPassword";  // isi otomatis password host saat diminta sudo (default aktif)
    public const string X11Display = "x11.display";                      // DISPLAY untuk X11 forwarding (bawaan localhost:0.0)
    public const string History = "terminal.history";                    // simpan riwayat perintah (default aktif)
    public const string LocalShell = "terminal.localShell";              // shell bawaan tab terminal lokal
    public const string AutoLockMinutes = "security.autoLockMinutes";    // kunci vault otomatis saat idle N menit (0 = mati)
    /// <summary>Bawaan kunci otomatis: 15 menit (sebelumnya mati). Pengguna tetap bisa memilih "Tidak pernah".</summary>
    public const int AutoLockDefault = 15;
    public const string LockOnSessionLock = "security.lockOnSessionLock";// kunci vault saat layar Windows dikunci (Win+L)
    public const string HideFromCapture = "security.hideFromCapture";    // sembunyikan jendela dari tangkapan layar / screen-share
    public const string TunnelAutoReconnect = "tunnels.autoReconnect";   // sambung ulang otomatis port forwarding bila putus
    public const string TerminalAutoReconnect = "terminal.autoReconnect";// sambung ulang otomatis sesi SSH bila terputus (default aktif)
}

/// <summary>Pesan error dari goshell-core dalam bahasa Indonesia (binding C# tidak membawa pesannya).</summary>
internal static class Errors
{
    public static string Text(Exception e) => e switch
    {
        AggregateException a when a.InnerException != null => Text(a.InnerException),
        CoreException.WrongPassword => "Master password salah",
        CoreException.AlreadyExists => "Vault sudah ada",
        CoreException.NotFound => "Data tidak ditemukan",
        CoreException.WeakPassword => "Master password minimal 10 karakter",
        CoreException.KeyMismatch => "Salinan vault di cloud memakai master password lain",
        CoreException.VaultTooNew v => $"Vault ini dibuat oleh GoShell versi yang lebih baru (skema {v.found}, didukung {v.supported}). Perbarui GoShell.",
        CoreException.CloudAuth ca => $"Sesi login {SyncStore.Display(ca.provider)} berakhir — hubungkan ulang di Akun",
        CoreException.RateLimited rl => $"{SyncStore.Display(rl.provider)} membatasi permintaan sementara (HTTP 429) — coba lagi dalam {Math.Ceiling(rl.retryAfterSecs / 60.0)} menit",
        CoreException.Cloud cl => $"Cloud: {cl.msg}",
        CoreException.SyncConflict => "Salinan vault di cloud baru saja berubah dari perangkat lain — sync akan diulang",
        CoreException.HostKeyConflict hc => $"Ada lebih dari satu kunci tepercaya untuk {hc.host}:{hc.port} ({hc.fingerprints}). Selesaikan di halaman Known Hosts.",
        CoreException.InvalidKey k => $"SSH key tidak valid: {k.msg}",
        CoreException.Corrupt c => $"File vault rusak: {c.msg}",
        CoreException.Ssh s => $"Koneksi SSH gagal: {s.msg}",
        CoreException.Proxy px => $"Proxy: {px.msg}",
        CoreException.AuthFailed => "Login ditolak server — periksa username, password, atau key",
        CoreException.HostKeyChanged h => $"Kunci server {h.host}:{h.port} berubah (sekarang {h.fingerprint})! Bisa jadi server diganti atau ada serangan man-in-the-middle. Verifikasi lewat jalur lain, lalu hapus entri lama di Known Hosts.",
        CoreException.UnknownHostKey u => $"Server {u.host}:{u.port} belum dikenal dan tidak dipercaya (fingerprint {u.fingerprint})",
        CoreException.InteractiveAuth ia => $"Server meminta verifikasi tambahan yang tidak bisa dijawab otomatis: {ia.prompt}. Gunakan tab terminal.",
        CoreException.Invalid inv => $"Data tidak valid: {inv.msg}",
        CoreException.UnsafePath up => $"Nama file dari server ditolak ({up.reason}): {up.name}",
        CoreException.Db d => $"Database: {d.msg}",
        CoreException.Cancelled => "Transfer dibatalkan",
        CoreException.Io io => $"Gagal membaca/menulis file: {io.msg}",
        _ => e.Message
    };
}

/// <summary>Riwayat perintah per host — hanya di perangkat ini, tidak ikut sync.</summary>
internal static class CommandHistory
{
    private const int Limit = 500;
    private static Dictionary<string, List<string>>? _cache;

    private static string FilePath
    {
        get
        {
#if DEBUG
            if (Environment.GetEnvironmentVariable("GOSHELL_HISTORY_DIR") is { Length: > 0 } d) return Path.Combine(d, "command-history.json");
#endif
            return Path.Combine(Config.LocalDir, "command-history.json");
        }
    }

    private static Dictionary<string, List<string>> All()
    {
        if (_cache != null) return _cache;
        try { _cache = JsonSerializer.Deserialize<Dictionary<string, List<string>>>(File.ReadAllText(FilePath)); } catch { }
        return _cache ??= [];
    }

    public static List<string> Commands(string hostId) => All().TryGetValue(hostId, out var l) ? l : [];

    public static void Add(string command, string hostId)
    {
        var cmd = command.Trim();
        // Perintah diawali spasi tidak disimpan (HISTCONTROL=ignorespace), begitu juga yang memuat rahasia
        if (!Enabled || cmd.Length < 2 || command.StartsWith(' ') || LooksSecret(cmd)) return;
        var map = All();
        if (!map.TryGetValue(hostId, out var list)) map[hostId] = list = [];
        list.Remove(cmd);
        list.Insert(0, cmd);
        if (list.Count > Limit) list.RemoveRange(Limit, list.Count - Limit);
        try { File.WriteAllText(FilePath, JsonSerializer.Serialize(map)); } catch { }
    }

    public static void Clear()
    {
        _cache = [];
        try { File.Delete(FilePath); } catch { }
    }

    public static int Count => All().Values.Sum(l => l.Count);

    /// <summary>Riwayat bisa dimatikan lewat pengaturan "terminal.history".</summary>
    public static bool Enabled => Settings.Bool(Settings.History, true);

    private static readonly System.Text.RegularExpressions.Regex Secret = new(
        @"(?ix)
          (^|\s)-p\S                                   # mysql -pRahasia
        | --?(password|passwd|pass|token|secret|api[-_]?key)(=|\s)
        | \b(password|passwd|pwd|token|secret|api[-_]?key|access[-_]?key|private[-_]?key)\s*[=:]
        | \b[A-Z0-9_]*(PASSWORD|PASSWD|TOKEN|SECRET|API_KEY|ACCESS_KEY)[A-Z0-9_]*=
        | ://[^/\s:@]+:[^@\s]+@                      # user:pass@ di URL
        | \b(AKIA|ASIA)[A-Z0-9]{16}\b                # AWS access key
        | \bgh[pousr]_[A-Za-z0-9]{20,}                # GitHub token
        | \bBearer\s+\S{12,}",
        System.Text.RegularExpressions.RegexOptions.Compiled);

    /// <summary>Heuristik perintah berisi rahasia (password di argumen, token, URL dengan kredensial).</summary>
    public static bool LooksSecret(string cmd) => Secret.IsMatch(cmd);
}

/// <summary>Windows Credential Manager (pengganti Keychain macOS).</summary>
internal static class CredentialStore
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct CREDENTIAL
    {
        public uint Flags, Type;
        public string TargetName, Comment;
        public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
        public uint CredentialBlobSize;
        public IntPtr CredentialBlob;
        public uint Persist, AttributeCount;
        public IntPtr Attributes;
        public string? TargetAlias, UserName;
    }

    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredWriteW(ref CREDENTIAL cred, uint flags);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredReadW(string target, uint type, uint flags, out IntPtr cred);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredDeleteW(string target, uint type, uint flags);
    [DllImport("advapi32.dll")]
    private static extern void CredFree(IntPtr cred);

    private const uint Generic = 1, LocalMachine = 2;

    /// <summary>
    /// Build debug dengan folder data uji (GOSHELL_DATA_DIR) memakai target kredensial TERPISAH, agar uji tidak pernah
    /// membaca/menimpa kredensial GoShell asli (app password GoCloud/Nextcloud, token Google, kunci Windows Hello).
    /// </summary>
    internal static string Scoped(string target)
    {
#if DEBUG
        if (Environment.GetEnvironmentVariable("GOSHELL_DATA_DIR") is { Length: > 0 } dir)
            return "GoShellTest-" + Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(dir.ToLowerInvariant())))[..10] + "/" + target;
#endif
        return target;
    }

    public static void Save(string target, byte[] secret)
    {
        target = Scoped(target);
        var blob = Marshal.AllocHGlobal(secret.Length);
        try
        {
            Marshal.Copy(secret, 0, blob, secret.Length);
            var c = new CREDENTIAL
            {
                Type = Generic, TargetName = target, CredentialBlobSize = (uint)secret.Length, CredentialBlob = blob,
                Persist = LocalMachine, UserName = Environment.UserName, Comment = "GoShell"
            };
            CredWriteW(ref c, 0);
        }
        finally { Marshal.FreeHGlobal(blob); }
    }

    public static byte[]? Read(string target)
    {
        target = Scoped(target);
        if (!CredReadW(target, Generic, 0, out var p)) return null;
        try
        {
            var c = Marshal.PtrToStructure<CREDENTIAL>(p);
            var data = new byte[c.CredentialBlobSize];
            if (c.CredentialBlobSize > 0) Marshal.Copy(c.CredentialBlob, data, 0, data.Length);
            return data;
        }
        finally { CredFree(p); }
    }

    public static void Delete(string target) => CredDeleteW(Scoped(target), Generic, 0);
}

internal static class HostExt
{
    public static Host Blank() => new(
        Id: "", Hostname: "", Label: "", Group: null, Tags: [], Color: Theme.HostColors[0],
        Port: 22, Username: "root", Auth: AuthMethod.Password, Password: null, KeyId: null,
        AgentForwarding: false, X11Forwarding: false, StartupSnippet: null, JumpHostId: null, Proxy: null, Env: [],
        Charset: "UTF-8", TerminalTheme: null, Icon: null, Os: null,
        TeamId: null, ProposedTeamId: null, Origin: null, StripSecrets: false, UpdatedAt: 0, Deleted: false);

    public static string Title(this Host h) => string.IsNullOrEmpty(h.Label) ? h.Hostname : h.Label;
    public static string Address(this Host h) => $"{h.Username}@{h.Hostname}" + (h.Port == 22 ? "" : $":{h.Port}");
    public static string DisplayAddress(this Host h, bool hidden) => hidden ? $"{h.Username}@••••••••" : h.Address();

    public static Snippet BlankSnippet() => new("", "", "", null, null, null, false, 0, false);

    public static PortForward BlankForward(string hostId) => new("", "", hostId, ForwardKind.Local, "127.0.0.1", 8080, "localhost", 80, null, null, null, false, 0, false);

    public static string Summary(this PortForward f, string via, bool hide)
    {
        var dest = hide && f.Kind == ForwardKind.Local && f.DestHost != "localhost" && f.DestHost != "127.0.0.1" ? "••••" : f.DestHost;
        return f.Kind switch
        {
            ForwardKind.Local => $"{f.BindAddress}:{f.BindPort} → {dest}:{f.DestPort}  via {via}",
            ForwardKind.Remote => $"{via} {f.BindAddress}:{f.BindPort} → {dest}:{f.DestPort}",
            _ => $"SOCKS {f.BindAddress}:{f.BindPort}  via {via}",
        };
    }

    public static string Short(this ForwardKind k) => k switch { ForwardKind.Local => "LOCAL", ForwardKind.Remote => "REMOTE", _ => "SOCKS" };

    public static string Explanation(this ForwardKind k) => k switch
    {
        ForwardKind.Local => "Port di PC ini diteruskan ke tujuan yang bisa dijangkau server. Contoh: 127.0.0.1:5433 → localhost:5432 (database di server).",
        ForwardKind.Remote => "Port di server diteruskan ke tujuan di sisi PC ini. Contoh: membuka web lokal ke server.",
        _ => "Proxy SOCKS di PC ini; semua lalu lintas keluar lewat server. Atur browser ke proxy SOCKS tersebut.",
    };
}
