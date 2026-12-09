using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace GoShell;

// AGEN-AI — klasifikasi perintah agen AI (docs/RENCANA-AGEN-AI.md §7.1).
// Saat ini hanya di C# (Windows); dipindah ke core Rust (ai_policy.rs) saat Linux/Android menyusul.
// Tanpa ketergantungan UI (diuji unit). Klasifikasi hanya membaca TEKS perintah (best effort, lihat §4 A3):
// alias/fungsi/skrip di server tidak terlihat, jadi persetujuan manusia tetap pengaman utama.

// Uncertain ("tidak pasti"): GoShell tidak bisa memastikan apa yang dijalankan (nama program dari variabel/substitusi,
// eval/source, kode interpreter sebaris, sed w/e, awk system(), teks dialirkan ke shell) — pengguna diminta membaca teliti.
internal enum AgentClass { ReadOnly, Normal, Sensitive, Uncertain, Dangerous, Interactive }

internal sealed record AgentVerdict(AgentClass Class, string? Reason)
{
    public string Label => Class switch
    {
        AgentClass.ReadOnly => "baca-saja",
        AgentClass.Normal => "normal",
        AgentClass.Sensitive => "sensitif",
        AgentClass.Uncertain => "tidak pasti",
        AgentClass.Dangerous => "berbahaya",
        _ => "interaktif",
    };
}

internal static class AgentPolicy
{
    // ---------------------------------------------------------------- aturan teks utuh

    private static readonly (Regex Re, string Why)[] DangerExtra =
    [
        (new(@"\b(curl|wget|fetch)\b[^|;&]*\|\s*(sudo\s+(-\S+\s+)*)?(ba|z|da|k)?sh\b|\b(curl|wget)\b[^|;&]*\|\s*(sudo\s+)?(python\d?|perl|ruby|node|php)\b", RegexOptions.Compiled),
            "mengunduh lalu langsung menjalankan skrip dari internet"),
        (new(@"\b(ba|z|da)?sh\s+<\(\s*(curl|wget)\b|\b(curl|wget)\b[^;|]*&&\s*(sudo\s+)?(ba|z|da)?sh\b|\bsource\s+<\(\s*(curl|wget)\b", RegexOptions.Compiled),
            "mengunduh lalu langsung menjalankan skrip dari internet"),
        (new(@"\bpip\d?\s+install\b[^;|&]*\b(https?|git\+\w+)://", RegexOptions.Compiled), "memasang paket Python langsung dari URL"),
        (new(@"(>|\btee\b|\bsed\s+(-\S*\s+)*-i|\b(cp|mv|rm|chmod|chown|ln|truncate|install)\b|\b(vi|vim|nano)\b)[^;|&]*(/etc/ssh/sshd_config|/etc/sudoers|authorized_keys)|(/etc/ssh/sshd_config|/etc/sudoers|authorized_keys)[^;|&]*(\btee\b|>)", RegexOptions.Compiled),
            "mengubah konfigurasi akses SSH/sudo"),
        (new(@"(^|[;&|]\s*|\bsudo\s+)passwd\b", RegexOptions.Compiled), "mengganti kata sandi pengguna"),
        (new(@"\bcrontab\s+(-\S+\s+)*-r\b", RegexOptions.Compiled), "menghapus semua jadwal cron"),
        (new(@"\bjournalctl\b[^;|&]*--(vacuum-\w+|rotate)\b", RegexOptions.Compiled), "menghapus/merotasi log systemd"),
        (new(@"\b(apt|apt-get|aptitude|dnf|yum|zypper|apk|pacman)\b[^;|&]*\s(remove|purge|autoremove|erase|del|-R\w*)\b", RegexOptions.Compiled), "menghapus paket sistem"),
        (new(@"\bdocker\b[^;|&]*\s(rm|rmi|kill)\b|\bdocker\s+(system|volume|image|container|network)\s+(prune|rm)\b|\bdocker\s+compose\b[^;|&]*\sdown\b[^;|&]*(-v|--volumes)\b", RegexOptions.Compiled),
            "menghapus container/volume/image Docker"),
        (new(@"\bkubectl\b[^;|&]*\s(delete|drain|cordon)\b", RegexOptions.Compiled), "menghapus/menguras sumber daya Kubernetes"),
        (new(@"\bgit\b[^;|&]*\s(reset\s+--hard|clean\s+-\w*f|push\s+[^;|&]*(--force|-f)\b)", RegexOptions.Compiled), "membuang perubahan git secara permanen"),
        (new(@"\bfind\b[^;|&]*\s-delete\b", RegexOptions.Compiled), "menghapus semua berkas hasil pencarian find (find -delete)"),
        (new(@"\bfind\b[^;|&]*\s-(exec|execdir|ok|okdir)\s+(sudo\s+)?(\S*/)?(rm|shred|unlink|rmdir)\b", RegexOptions.Compiled), "menghapus semua berkas hasil pencarian find (find -exec rm)"),
        (new(@"\bxargs\b[^;|&]*?\s(sudo\s+)?(\S*/)?(rm|shred|unlink|rmdir|kill|pkill)\b", RegexOptions.Compiled), "menghapus berkas atau menghentikan proses secara massal lewat xargs"),
        (new(@"(^|[;&|]\s*|\bsudo\s+)kill\s+(-\S+\s+)*-?1\s*($|[;&|])", RegexOptions.Compiled), "menghentikan proses init (PID 1) atau semua proses"),
        (new(@"\b(pkill|killall)\b[^;|&]*\s(-\S+\s+)*(sshd|systemd|init|dbus-daemon)\b", RegexOptions.Compiled), "menghentikan proses inti sistem — akses ke server bisa terputus"),
        (new(@"\b(ba|z|da|k)?sh\s+(-\S+\s+)*-c\s+[""']?\$\(\s*(curl|wget)\b", RegexOptions.Compiled), "mengunduh lalu langsung menjalankan skrip dari internet"),
    ];

    /// <summary>Pola teks utuh yang membuat isi perintah tidak bisa dipastikan.</summary>
    private static readonly (Regex Re, string Why)[] UncertainRaw =
    [
        (new(@"\|\s*(sudo\s+(-\S+\s+)*)?(ba|z|da|k)?sh\b(?!\s+-\w*c)", RegexOptions.Compiled), "mengalirkan teks keluaran perintah lain ke shell untuk dijalankan"),
        (new(@"\|\s*(sudo\s+(-\S+\s+)*)?(python[\d.]*|perl|ruby|node|php)\s*(-\s*)?($|[;&|])", RegexOptions.Compiled), "mengalirkan teks ke interpreter untuk dijalankan"),
    ];

    /// <summary>Server yang shell-nya bukan POSIX (pembungkus perintah agen memakai printf dan { … }).</summary>
    private static readonly Regex NonPosixOs = new(
        @"(?i)\b(windows|mikrotik|routeros|cisco|ios[ -]?x[er]|nx-?os|junos|fortios|fortigate|pan-?os|vrp|comware|arubaos)\b", RegexOptions.Compiled);

    /// <summary>Alasan server tidak didukung agen berdasarkan OS yang terdeteksi, atau null.</summary>
    public static string? UnsupportedOs(string? os) =>
        !string.IsNullOrWhiteSpace(os) && NonPosixOs.IsMatch(os)
            ? $"Server ini ({os.Trim()}) tidak memakai shell POSIX. Agen GoShell saat ini hanya mendukung server Linux/Unix (sh/bash/zsh)."
            : null;

    /// <summary>Program pengolah teks: argumennya teks/pola, jadi tidak diperiksa ulang dalam bentuk ternormalisasi.</summary>
    private static readonly HashSet<string> TextPrograms = ["echo", "printf", "grep", "egrep", "fgrep", "zgrep", "rg", "ag", "ack", "sed", "awk", "gawk", "mawk", "nawk", "logger", "git", "wall", "jq", "yq"];
    private static readonly HashSet<string> GrepPrograms = ["grep", "egrep", "fgrep", "zgrep", "rg", "ag", "ack"];
    private static readonly HashSet<string> Shells = ["sh", "bash", "zsh", "dash", "ksh", "fish", "ash"];
    private static readonly Regex Interpreters = new(@"^(python[\d.]*|perl|ruby|node|nodejs|php[\d.]*|lua[\d.]*|Rscript|bun|tclsh|pwsh)$", RegexOptions.Compiled);
    private static readonly Regex InlineCodeFlag = new(@"^-[a-zA-Z]*[ceEpr]$|^--(eval|print|command)(=|$)", RegexOptions.Compiled);
    private static readonly Regex SecretWord = new(@"(?i)pass|secret|token|api.?key|private|credential|BEGIN .*KEY|AKIA|bearer", RegexOptions.Compiled);
    private static readonly Regex AwkRisky = new(@"system\s*\(|\|\s*&?\s*""|""\s*\|\s*getline|\bprintf?\b[^;}]*>>?\s*[""$a-zA-Z_(]", RegexOptions.Compiled);
    private const string SedAddr = @"(?:\d+|\$|/(?:[^/\\]|\\.)*/)";
    private static readonly Regex SedRisky = new(
        @"(?:^|[;{}\n])\s*(?:" + SedAddr + @"(?:\s*,\s*" + SedAddr + @")?)?\s*!?\s*[wWe](?:\s|$)|s(.)(?:(?!\1)[^\\]|\\.)*\1(?:(?!\1)[^\\]|\\.)*\1[gpIiMm0-9]*[ew]",
        RegexOptions.Compiled);

    private static readonly Regex SensitivePath = new(
        @"(/etc/g?shadow-?\b|/etc/sudoers|\.htpasswd\b|\bdebian\.cnf\b|/etc/ssl/private\b|/etc/letsencrypt/(live|archive)\b|\.npmrc\b|\.pypirc\b|\.docker/config\.json\b|/\.ssh/(?!known_hosts\b)[^\s'""]*(?<!\.pub)(?=$|[\s'""])|\bid_(rsa|dsa|ecdsa|ed25519)\b(?!\.pub)|\.(pem|key|p12|pfx|jks|kdbx|keystore)\b|(^|[\s/'""=])\.env(\.[\w-]+)?\b|\bwp-config\.php\b|\bdatabase\.yml\b|\bsecrets?\.(ya?ml|json|toml)\b|\bcredentials(\.json)?\b|\.(bash|zsh|mysql|psql|python|node_repl)_history\b|\.pgpass\b|\.my\.cnf\b|\.netrc\b|\.git-credentials\b|\.aws/credentials\b|\.kube/config\b|/proc/(\d+|self)/environ\b|(^|\s)/root(/|\s|$))",
        RegexOptions.Compiled | RegexOptions.IgnoreCase);

    private static readonly HashSet<string> SensitivePrograms = ["env", "printenv", "history", "mysqldump", "mariadb-dump", "pg_dump", "pg_dumpall", "mongodump", "mongoexport", "redis-cli"];

    // ---------------------------------------------------------------- per bagian (segmen)

    private static readonly HashSet<string> Editors = ["vi", "vim", "nvim", "view", "nano", "pico", "emacs", "joe", "mcedit", "micro", "ed", "visudo", "vipw", "vigr"];
    private static readonly HashSet<string> Pagers = ["less", "more", "most", "man", "info", "pg"];
    private static readonly HashSet<string> Tuis = ["htop", "btop", "atop", "nmon", "glances", "nload", "iftop", "nethogs", "mc", "ranger", "ncdu", "tmux", "screen", "byobu", "watch", "alsamixer", "tig", "lazygit", "lazydocker", "k9s"];
    private static readonly HashSet<string> RemoteShells = ["ssh", "telnet", "ftp", "sftp", "lftp", "nc", "ncat", "socat", "mosh"];
    private static readonly HashSet<string> Repls = ["python", "python2", "python3", "node", "irb", "ruby", "perl", "php", "lua", "R", "ghci", "bc"];

    /// <summary>Program baca-saja + syarat argumennya. Tidak ada di daftar = Normal.</summary>
    private static readonly Dictionary<string, Func<string[], bool>> ReadOnlyPrograms = new()
    {
        ["ls"] = _ => true, ["ll"] = _ => true, ["dir"] = _ => true, ["tree"] = _ => true,
        ["cat"] = _ => true, ["head"] = _ => true, ["wc"] = _ => true, ["nl"] = _ => true,
        ["tail"] = a => !a.Any(x => x is "-f" or "-F" or "--follow" or "--retry" || Regex.IsMatch(x, "^-[a-zA-Z]*[fF]")),
        ["grep"] = _ => true, ["egrep"] = _ => true, ["fgrep"] = _ => true, ["zgrep"] = _ => true, ["rg"] = _ => true,
        ["df"] = _ => true, ["du"] = _ => true, ["free"] = _ => true, ["uptime"] = _ => true, ["ps"] = _ => true,
        ["pgrep"] = _ => true, ["pstree"] = _ => true, ["whoami"] = _ => true, ["id"] = _ => true, ["groups"] = _ => true,
        ["uname"] = _ => true, ["pwd"] = _ => true, ["which"] = _ => true, ["whereis"] = _ => true, ["type"] = _ => true,
        ["stat"] = _ => true, ["file"] = _ => true, ["lsblk"] = _ => true, ["lscpu"] = _ => true, ["lsmem"] = _ => true,
        ["lspci"] = _ => true, ["lsusb"] = _ => true, ["lsof"] = _ => true, ["ss"] = _ => true, ["netstat"] = _ => true,
        ["findmnt"] = _ => true, ["blkid"] = _ => true, ["nproc"] = _ => true, ["arch"] = _ => true,
        ["last"] = _ => true, ["lastlog"] = _ => true, ["w"] = _ => true, ["who"] = _ => true, ["users"] = _ => true,
        ["sestatus"] = _ => true, ["getenforce"] = _ => true, ["echo"] = _ => true, ["printf"] = _ => true,
        ["true"] = _ => true, ["test"] = _ => true, ["["] = _ => true, ["sleep"] = _ => true, ["md5sum"] = _ => true,
        ["sha256sum"] = _ => true, ["sha1sum"] = _ => true, ["readlink"] = _ => true, ["realpath"] = _ => true,
        ["basename"] = _ => true, ["dirname"] = _ => true, ["dig"] = _ => true, ["nslookup"] = _ => true,
        ["host"] = _ => true, ["getent"] = _ => true, ["vmstat"] = _ => true, ["iostat"] = _ => true,
        ["mpstat"] = _ => true, ["sar"] = _ => true, ["sort"] = _ => true, ["uniq"] = _ => true, ["cut"] = _ => true,
        ["tr"] = _ => true, ["column"] = _ => true, ["jq"] = _ => true, ["diff"] = _ => true, ["cmp"] = _ => true,
        ["zcat"] = _ => true, ["hostname"] = a => a.All(x => x.StartsWith('-')),
        ["date"] = a => !a.Any(x => x is "-s" or "--set" || x.StartsWith("--set=")),
        ["dmesg"] = a => !a.Any(x => x is "-c" or "-C" or "--clear" or "--read-clear" or "-w" or "--follow" or "-W" or "--follow-new"),
        ["mount"] = a => a.Length == 0 || a.All(x => x is "-l" or "-t" || !x.StartsWith('/')) && !a.Any(x => x.StartsWith('/')),
        ["top"] = a => a.Any(x => x.StartsWith("-b") || x.Contains('b') && x.StartsWith('-')) && a.Any(x => x.StartsWith("-n") || x.Contains('n') && x.StartsWith('-')),
        ["find"] = a => !a.Any(x => x is "-delete" or "-exec" or "-execdir" or "-ok" or "-okdir" or "-fprint" or "-fprint0" or "-fprintf" or "-fls"),
        ["ip"] = a => IpReadOnly(a),
        ["systemctl"] = a => Sub(a) is "status" or "is-active" or "is-enabled" or "is-failed" or "list-units" or "list-unit-files" or "list-timers" or "list-sockets" or "list-dependencies" or "show" or "cat" or "--version" or "--failed",
        ["service"] = a => a.Length >= 2 && a[1] == "status" || a.Length == 1 && a[0] == "--status-all",
        ["journalctl"] = a => !a.Any(x => Regex.IsMatch(x, "^-[a-zA-Z]*f[a-zA-Z]*$") || x is "--follow" or "--flush" or "--sync" or "--rotate" || x.StartsWith("--vacuum")),
        ["docker"] = a => Sub(a) switch
        {
            "ps" or "images" or "version" or "info" or "top" or "port" or "df" => true,
            "logs" => !a.Any(x => x is "-f" or "--follow"),
            "stats" => a.Contains("--no-stream"),
            "compose" => a.Length >= 2 && a[1] is "ps" or "ls" or "config" or "version" || a.Length >= 2 && a[1] == "logs" && !a.Any(x => x is "-f" or "--follow"),
            _ => false,
        },
        ["nginx"] = a => a.Length > 0 && a.All(x => x is "-t" or "-T" or "-v" or "-V" or "-q"),
        ["apache2ctl"] = a => a.Length > 0 && a.All(x => x is "-t" or "-S" or "-v" or "-V" or "-M" or "configtest"),
        ["apachectl"] = a => a.Length > 0 && a.All(x => x is "-t" or "-S" or "-v" or "-V" or "-M" or "configtest"),
        ["httpd"] = a => a.Length > 0 && a.All(x => x is "-t" or "-S" or "-v" or "-V" or "-M"),
        ["apt"] = a => Sub(a) is "list" or "show" or "policy" or "search" or "depends" or "rdepends",
        ["apt-cache"] = a => Sub(a) is "policy" or "show" or "search" or "depends" or "rdepends" or "madison" or "showpkg",
        ["dpkg"] = a => a.Length > 0 && a[0] is "-l" or "-L" or "-s" or "-S" or "--list" or "--status" or "--listfiles" or "--search" or "--get-selections" or "--print-architecture",
        ["dpkg-query"] = _ => true,
        ["rpm"] = a => a.Length > 0 && a[0].StartsWith("-q"),
        ["dnf"] = a => Sub(a) is "list" or "info" or "check-update" or "repolist" or "search" or "provides" or "history",
        ["yum"] = a => Sub(a) is "list" or "info" or "check-update" or "repolist" or "search" or "provides" or "history",
        ["timedatectl"] = a => a.Length == 0 || a[0] is "status" or "show",
        ["hostnamectl"] = a => a.Length == 0 || a[0] is "status",
        ["ufw"] = a => a.Length >= 1 && a[0] == "status",
        ["firewall-cmd"] = a => a.Length > 0 && a.All(x => x.StartsWith("--list") || x.StartsWith("--get") || x is "--state" || x.StartsWith("--zone") || x.StartsWith("--query")),
        ["crontab"] = a => a.Length > 0 && a.All(x => x is "-l" || x == "-u" || !x.StartsWith('-')) && a.Contains("-l"),
        ["ping"] = a => a.Any(x => x == "-c" || x.StartsWith("-c")),
        ["php"] = a => a.Length > 0 && a.All(x => x is "-v" or "-m" or "-i" or "--version" or "--ini"),
        ["node"] = a => a.Length > 0 && a.All(x => x is "-v" or "--version"),
        ["python3"] = a => a.Length > 0 && a.All(x => x is "-V" or "--version"),
        ["python"] = a => a.Length > 0 && a.All(x => x is "-V" or "--version"),
        ["git"] = a => Sub(a) switch
        {
            "status" or "log" or "diff" or "show" or "rev-parse" or "describe" or "blame" or "shortlog" => true,
            // branch/tag/remote hanya bila sekadar menampilkan daftar (tanpa nama baru / -d / add)
            "branch" or "tag" or "remote" => a.Skip(1).All(x => x is "-a" or "-r" or "-v" or "-vv" or "--list" or "-l" or "--all"),
            _ => false,
        },
        ["kubectl"] = a => Sub(a) is "get" or "describe" or "top" or "version" or "explain" or "api-resources" || Sub(a) == "logs" && !a.Any(x => x is "-f" or "--follow"),
        ["certbot"] = a => Sub(a) is "certificates" || a.Contains("--dry-run") && Sub(a) == "renew",
    };

    private static string Sub(string[] a) => a.FirstOrDefault(x => !x.StartsWith('-')) ?? (a.Length > 0 ? a[0] : "");

    private static bool IpReadOnly(string[] a)
    {
        var rest = a.Where(x => !x.StartsWith('-')).ToArray();
        if (rest.Length == 0) return false;
        if (rest[0] is not ("a" or "addr" or "address" or "r" or "ro" or "route" or "l" or "link" or "n" or "neigh" or "neighbor" or "rule" or "-br")) return false;
        return rest.Length == 1 || rest[1] is "show" or "list" or "ls" or "get";
    }

    /// <summary>Klasifikasi satu perintah (boleh berantai). Bila ragu, hasilnya kelas yang lebih ketat.</summary>
    public static AgentVerdict Classify(string command) => Classify(command, 0);

    private const int MaxDepth = 3;

    private static AgentVerdict Classify(string command, int depth)
    {
        var cmd = (command ?? "").Replace("\r\n", "\n").Trim();
        if (cmd.Length == 0) return new(AgentClass.Normal, "perintah kosong");

        // 1) Berbahaya: aturan bersama CommandSafety + tambahan khusus agen
        if (DangerOf(cmd) is { } why) return new(AgentClass.Dangerous, why);

        var segments = Split(cmd, out var hasRedirect, out var hasSubstitution, out var unbalanced);
        AgentVerdict? worst = null;
        foreach (var seg in segments)
        {
            var v = ClassifySegment(seg, depth);
            if (v.Class == AgentClass.Interactive) return v;
            worst = Worse(worst, v);
        }
        worst ??= new(AgentClass.Normal, null);
        if (worst.Class == AgentClass.Dangerous) return worst;

        // 2) Tidak pasti: teks dialirkan ke shell/interpreter
        if (Rank(worst.Class) < Rank(AgentClass.Uncertain))
            foreach (var (re, w) in UncertainRaw)
                if (re.IsMatch(cmd)) { worst = Uncertain($"Perintah ini {w}"); break; }

        // 3) Sensitif: path rahasia di mana pun dalam perintah
        if (Rank(worst.Class) < Rank(AgentClass.Sensitive) && SensitivePath.Match(cmd) is { Success: true } m)
            worst = new(AgentClass.Sensitive, $"Membaca/menyentuh data rahasia ({m.Value.Trim()}) — isinya akan dikirim ke penyedia AI.");

        // 4) Baca-saja hanya bila tanpa redirect/tee/substitusi dan teks bisa diurai dengan yakin
        if (worst.Class == AgentClass.ReadOnly && (hasRedirect || hasSubstitution || unbalanced || cmd.Contains("<<")))
            worst = new(AgentClass.Normal, hasRedirect ? "menulis ke berkas (redirect)" : hasSubstitution ? "memakai substitusi perintah" : "susunan perintah rumit");
        return worst;
    }

    private static string? DangerOf(string cmd)
    {
        if (CommandSafety.DangerReason(cmd) is { } why) return why;
        foreach (var (re, w) in DangerExtra)
            if (re.IsMatch(cmd)) return $"Perintah ini {w}.";
        return null;
    }

    private static AgentVerdict Uncertain(string why) =>
        new(AgentClass.Uncertain, why.TrimEnd('.') + " — GoShell tidak bisa memastikan apa yang sebenarnya dijalankan; baca dengan teliti.");

    private static AgentVerdict Worse(AgentVerdict? a, AgentVerdict b) => a == null || Rank(b.Class) > Rank(a.Class) ? b : a;

    private static int Rank(AgentClass c) => c switch
    {
        AgentClass.ReadOnly => 0,
        AgentClass.Normal => 1,
        AgentClass.Sensitive => 2,
        AgentClass.Uncertain => 3,
        AgentClass.Dangerous => 4,
        _ => 5,
    };

    private static AgentVerdict ClassifySegment(string[] tokens, int depth)
    {
        var t = tokens.ToList();
        var sudo = false;
        while (true)
        {
            // Lewati penetapan variabel (FOO=bar cmd) dan prefiks yang tidak mengubah sifat perintah
            while (t.Count > 0 && (Regex.IsMatch(t[0], @"^[A-Za-z_][A-Za-z0-9_]*=") || t[0] is "time" or "nice" or "ionice" or "command" or "builtin" or "exec" or "nohup" or "stdbuf"))
                t.RemoveAt(0);
            if (t.Count == 0) return sudo ? new(AgentClass.Normal, "memakai sudo") : new(AgentClass.ReadOnly, null);

            if (t[0] is "sudo" or "doas")
            {
                sudo = true;
                t.RemoveAt(0);
                // Opsi sudo (sebagian butuh argumen)
                while (t.Count > 0 && t[0].StartsWith('-'))
                {
                    var o = t[0]; t.RemoveAt(0);
                    if (o is "-i" or "-s" or "--login" or "--shell") return new(AgentClass.Interactive, "Membuka shell root interaktif. Jalankan perintahnya langsung dengan sudo (mis. sudo systemctl status nginx).");
                    if (o is "-u" or "-g" or "-C" or "-D" or "-h" or "-p" or "-r" or "-t" or "-U" && t.Count > 0) t.RemoveAt(0);
                }
                if (t.Count == 0) return new(AgentClass.Normal, null);
                continue;
            }
            if (t[0] == "timeout")
            {
                t.RemoveAt(0);
                while (t.Count > 0 && t[0].StartsWith('-'))
                {
                    var o = t[0]; t.RemoveAt(0);
                    if (o is "-s" or "-k" or "--signal" or "--kill-after" && t.Count > 0) t.RemoveAt(0);
                }
                if (t.Count > 0) t.RemoveAt(0); // durasi
                continue;
            }
            if (t[0] == "env")
            {
                // env [opsi] [VAR=nilai…] perintah → yang dinilai perintahnya; env saja → menampilkan lingkungan
                var j = 1;
                while (j < t.Count && (t[j].StartsWith('-') || t[j].Contains('=')))
                {
                    if (t[j] is "-u" or "--unset" or "-C" or "--chdir") j++;
                    j++;
                }
                if (j >= t.Count) break;
                t.RemoveRange(0, j);
                continue;
            }
            break;
        }

        var prog = t[0];
        var slash = prog.LastIndexOf('/');
        if (slash >= 0 && slash < prog.Length - 1) prog = prog[(slash + 1)..];
        var args = t.Skip(1).ToArray();
        AgentVerdict Done(AgentVerdict v) => sudo && Rank(v.Class) < Rank(AgentClass.Normal) ? new(AgentClass.Normal, "memakai sudo") : v;

        // Nama program yang disamarkan dengan kutip/backslash (r''m, \rm, "rm") hilang saat diurai → periksa ulang
        // bentuk ternormalisasi. Program pengolah teks dilewati: argumennya pola/teks, bukan perintah.
        if (!TextPrograms.Contains(prog) && DangerOf(string.Join(' ', t)) is { } why) return new(AgentClass.Dangerous, why);

        if (Interactive(prog, args) is { } hint) return new(AgentClass.Interactive, hint);
        if (prog.Length > 0 && (prog[0] is '$' or '`' || prog.Contains("$(")))
            return Uncertain("Nama program berasal dari variabel atau substitusi perintah");
        if (prog == "eval") return Uncertain("eval menjalankan teks yang baru disusun saat perintah berjalan");
        if (prog is "source" or "." && args.Length > 0) return Uncertain($"Menjalankan skrip {args[0]} di shell aktif tanpa diperiksa");

        // sh -c '…' / su -c '…' → nilai perintah di dalamnya
        if (Shells.Contains(prog) || prog == "su")
        {
            var ci = Array.FindIndex(args, a => a is "-c" or "--command" || Regex.IsMatch(a, "^-[a-zA-Z]*c$"));
            if (ci >= 0 && ci + 1 < args.Length)
            {
                if (depth >= MaxDepth) return Uncertain("Perintah bersarang terlalu dalam");
                var inner = Classify(args[ci + 1], depth + 1);
                if (prog == "su" && Rank(inner.Class) < Rank(AgentClass.Normal)) inner = new(AgentClass.Normal, "memakai su");
                return Done(inner);
            }
        }
        // xargs perintah → nilai perintahnya
        if (prog == "xargs")
        {
            var i = 0;
            while (i < args.Length && args[i].StartsWith('-'))
            {
                if (args[i] is "-I" or "-n" or "-P" or "-d" or "-L" or "-s" or "-a" or "-E" or "--delimiter" or "--max-args" or "--max-procs" or "--arg-file" or "--replace") i++;
                i++;
            }
            if (i >= args.Length) return Done(new(AgentClass.ReadOnly, null)); // xargs tanpa perintah = echo
            if (depth >= MaxDepth) return Uncertain("Perintah bersarang terlalu dalam");
            return Done(ClassifySegment(args[i..], depth + 1));
        }
        // find … -exec perintah {} ; → nilai perintahnya (minimal normal)
        if (prog == "find")
        {
            AgentVerdict? w = null;
            for (var i = 0; i < args.Length; i++)
            {
                if (args[i] is not ("-exec" or "-execdir" or "-ok" or "-okdir")) continue;
                var end = Array.FindIndex(args, i + 1, a => a is ";" or "+");
                var inner = args[(i + 1)..(end < 0 ? args.Length : end)];
                if (inner.Length > 0) w = Worse(w, depth >= MaxDepth ? Uncertain("Perintah bersarang terlalu dalam") : ClassifySegment(inner, depth + 1));
            }
            if (w != null)
            {
                if (w.Class == AgentClass.Interactive) return w;
                return Done(Worse(new(AgentClass.Normal, "find -exec menjalankan perintah untuk tiap berkas"), w));
            }
        }
        // Kode interpreter sebaris: python -c, perl -e, node -e, php -r, ruby -e …
        if (Interpreters.IsMatch(prog) && args.Any(a => InlineCodeFlag.IsMatch(a)))
            return Uncertain($"Menjalankan kode {prog} langsung dari baris perintah — isinya tidak dianalisis");
        if (prog is "awk" or "gawk" or "mawk" or "nawk" && AwkScript(args) is { } awk && AwkRisky.IsMatch(awk))
            return Uncertain("Skrip awk menjalankan perintah lain atau menulis berkas");
        if (prog == "sed" && SedScripts(args).Any(s => SedRisky.IsMatch(s)))
            return Uncertain("Skrip sed menulis berkas lain (perintah w) atau menjalankan perintah (perintah e)");

        if (prog is "set" or "export" or "declare" && args.Length == 0)
            return new(AgentClass.Sensitive, "Menampilkan variabel lingkungan (bisa berisi token/kata sandi) — isinya akan dikirim ke penyedia AI.");
        if (SensitivePrograms.Contains(prog) && !(prog == "redis-cli" && args.Length > 0 && !args.Any(a => a.Equals("config", StringComparison.OrdinalIgnoreCase) || a.Equals("keys", StringComparison.OrdinalIgnoreCase) || a.Equals("get", StringComparison.OrdinalIgnoreCase))))
            return new(AgentClass.Sensitive, prog is "env" or "printenv" ? "Menampilkan variabel lingkungan (bisa berisi token/kata sandi) — isinya akan dikirim ke penyedia AI." : $"Mengambil data/riwayat ({prog}) — isinya akan dikirim ke penyedia AI.");
        if (prog == "docker" && Sub(args) == "inspect") return new(AgentClass.Sensitive, "docker inspect memuat variabel lingkungan container (bisa berisi rahasia).");
        if (GrepPrograms.Contains(prog) && args.Any(a => SecretWord.IsMatch(a)))
            return new(AgentClass.Sensitive, "Mencari kata sandi/token/kunci — hasilnya (hanya disaring sebagian) akan dikirim ke penyedia AI.");
        if (sudo) return new(AgentClass.Normal, "memakai sudo");
        return ReadOnlyPrograms.TryGetValue(prog, out var ok) && ok(args) ? new(AgentClass.ReadOnly, null) : new(AgentClass.Normal, null);
    }

    /// <summary>Skrip awk (argumen bukan-opsi pertama), atau null bila memakai -f berkas.</summary>
    private static string? AwkScript(string[] a)
    {
        for (var i = 0; i < a.Length; i++)
        {
            if (a[i] is "-f" or "--file") return null;
            if (a[i] is "-v" or "-F" or "--assign" or "--field-separator") { i++; continue; }
            if (a[i].StartsWith('-')) continue;
            return a[i];
        }
        return null;
    }

    /// <summary>Skrip sed: nilai -e/--expression, atau argumen bukan-opsi pertama bila tanpa -e/-f.</summary>
    private static IEnumerable<string> SedScripts(string[] a)
    {
        var list = new List<string>();
        var explicitScript = false;
        string? firstPlain = null;
        for (var i = 0; i < a.Length; i++)
        {
            if (a[i] is "-e" or "--expression") { explicitScript = true; if (i + 1 < a.Length) list.Add(a[++i]); continue; }
            if (a[i].StartsWith("--expression=")) { explicitScript = true; list.Add(a[i]["--expression=".Length..]); continue; }
            if (a[i] is "-f" or "--file") { explicitScript = true; i++; continue; }
            if (a[i] is "-l" or "--line-length") { i++; continue; }
            if (a[i].StartsWith('-')) continue;
            firstPlain ??= a[i];
        }
        if (!explicitScript && firstPlain != null) list.Add(firstPlain);
        return list;
    }

    private static string? Interactive(string prog, string[] a)
    {
        if (Editors.Contains(prog)) return $"Editor {prog} interaktif tidak bisa dipakai agen. Ubah berkas dengan sed -i, tee, atau cat <<'EOF' > berkas.";
        if (Pagers.Contains(prog)) return $"{prog} membuka pager interaktif. Pakai cat/head/tail atau opsi --no-pager.";
        if (Tuis.Contains(prog)) return $"{prog} adalah tampilan interaktif penuh layar. Pakai padanan sekali jalan (mis. top -b -n1, ps aux, df -h).";
        if (RemoteShells.Contains(prog)) return $"{prog} membuka koneksi interaktif ke mesin lain dari dalam server — tidak diizinkan untuk agen.";
        if (prog == "top" && !(a.Any(x => x.StartsWith('-') && x.Contains('b')))) return "top tanpa -b interaktif. Pakai: top -b -n1 | head -40";
        if (prog == "iotop" && !a.Any(x => x is "-b" or "--batch")) return "iotop tanpa -b interaktif. Pakai: iotop -b -n 3";
        if (prog is "tail" && a.Any(x => x is "-f" or "-F" or "--follow" || Regex.IsMatch(x, "^-[a-zA-Z]*[fF]"))) return "tail -f tidak pernah selesai. Pakai tail -n 100.";
        if (prog is "journalctl" && a.Any(x => x is "--follow" || Regex.IsMatch(x, "^-[a-zA-Z]*f[a-zA-Z]*$"))) return "journalctl -f tidak pernah selesai. Pakai journalctl -n 100 --no-pager.";
        if (prog is "docker" or "kubectl" or "podman")
        {
            var sub = Sub(a);
            if (sub is "logs" && a.Any(x => x is "-f" or "--follow")) return $"{prog} logs -f tidak pernah selesai. Pakai --tail 100.";
            if (sub is "exec" or "run" or "attach" && a.Any(x => x is "-it" or "-ti" or "-i" or "--interactive" or "-t" or "--tty") || sub == "attach") return $"{prog} {sub} interaktif tidak bisa dipakai agen. Jalankan perintahnya langsung, mis. {prog} exec <nama> sh -c '…'.";
            if (prog == "docker" && sub == "compose" && a.Contains("logs") && a.Any(x => x is "-f" or "--follow")) return "docker compose logs -f tidak pernah selesai. Pakai --tail 100.";
        }
        if (prog is "mysql" or "mariadb" && !a.Any(x => x is "-e" or "--execute" || x.StartsWith("--execute=") || x.StartsWith("-e"))) return $"{prog} tanpa -e membuka konsol interaktif. Pakai: {prog} -e \"SELECT …\".";
        if (prog is "psql" && !a.Any(x => x is "-c" or "-f" or "--command" or "--file" || x.StartsWith("--command=") || x.StartsWith("-c"))) return "psql tanpa -c membuka konsol interaktif. Pakai: psql -c \"SELECT …\".";
        if (prog is "redis-cli" && a.All(x => x.StartsWith('-') || x is "-h" or "-p" or "-a" or "-n")) return "redis-cli tanpa perintah membuka konsol interaktif. Pakai: redis-cli INFO.";
        if (prog is "mongo" or "mongosh" && !a.Any(x => x is "--eval" || x.EndsWith(".js"))) return $"{prog} tanpa --eval membuka konsol interaktif.";
        if (prog is "sqlite3" && a.Count(x => !x.StartsWith('-')) < 2) return "sqlite3 tanpa query membuka konsol interaktif. Pakai: sqlite3 berkas.db \"SELECT …\".";
        if (Repls.Contains(prog) && a.Length == 0) return $"{prog} tanpa argumen membuka REPL interaktif.";
        if (prog is "su" && !a.Any(x => x is "-c" or "--command")) return "su tanpa -c membuka shell baru. Pakai sudo <perintah>.";
        if (prog is "crontab" && a.Contains("-e")) return "crontab -e membuka editor. Pakai: (crontab -l; echo '…') | crontab -";
        if (prog is "bash" or "sh" or "zsh" or "dash" or "fish" or "ksh" && a.Length == 0) return $"{prog} tanpa argumen membuka shell baru.";
        if (prog is "passwd" or "adduser" && a.Length == 0) return $"{prog} meminta input interaktif.";
        return null;
    }

    /// <summary>Pecah perintah menjadi segmen token (dipisah ; && || | & baris baru), menghormati kutip.</summary>
    internal static List<string[]> Split(string cmd, out bool hasRedirect, out bool hasSubstitution, out bool unbalanced)
    {
        hasRedirect = false; hasSubstitution = false; unbalanced = false;
        var segs = new List<string[]>();
        var cur = new List<string>();
        var tok = new StringBuilder();
        bool inTok = false;
        char quote = '\0';
        void EndTok() { if (inTok) { cur.Add(tok.ToString()); tok.Clear(); inTok = false; } }
        void EndSeg() { EndTok(); if (cur.Count > 0) segs.Add([.. cur]); cur.Clear(); }
        for (int i = 0; i < cmd.Length; i++)
        {
            var c = cmd[i];
            if (quote != '\0')
            {
                if (c == quote) { quote = '\0'; continue; }
                if (quote == '"' && (c == '`' || c == '$' && i + 1 < cmd.Length && cmd[i + 1] == '(')) hasSubstitution = true;
                if (quote == '"' && c == '\\' && i + 1 < cmd.Length) { tok.Append(cmd[++i]); continue; }
                tok.Append(c);
                continue;
            }
            switch (c)
            {
                case '\'' or '"': quote = c; inTok = true; break;
                case '\\' when i + 1 < cmd.Length: tok.Append(cmd[++i]); inTok = true; break;
                case ' ' or '\t': EndTok(); break;
                case '\n' or ';': EndSeg(); break;
                case '&':
                    if (i + 1 < cmd.Length && cmd[i + 1] == '&') i++;
                    else if (i > 0 && cmd[i - 1] is '>' or '<' || i + 1 < cmd.Length && cmd[i + 1] == '>') { tok.Append(c); inTok = true; break; }
                    EndSeg(); break;
                case '|':
                    if (i + 1 < cmd.Length && cmd[i + 1] == '|') i++;
                    EndSeg(); break;
                case '>':
                    // 2>&1 / 2>/dev/null / >/dev/null tidak dihitung menulis berkas
                    var rest = cmd[(i + 1)..].TrimStart('>', ' ');
                    if (!(rest.StartsWith("&") || rest.StartsWith("/dev/null"))) hasRedirect = true;
                    EndTok(); break;
                case '<':
                    if (i + 1 < cmd.Length && cmd[i + 1] == '(') hasSubstitution = true;
                    EndTok(); break;
                case '`': hasSubstitution = true; tok.Append(c); inTok = true; break;
                case '$' when i + 1 < cmd.Length && cmd[i + 1] == '(': hasSubstitution = true; tok.Append(c); inTok = true; break;
                case '(' or ')' or '{' or '}': EndTok(); break;
                default: tok.Append(c); inTok = true; break;
            }
        }
        if (quote != '\0') unbalanced = true;
        EndSeg();
        // tee berarti menulis berkas
        if (segs.Any(s => s.Length > 0 && s[0] == "tee" || s.Length > 1 && s[0] == "sudo" && s[1] == "tee")) hasRedirect = true;
        return segs;
    }
}
