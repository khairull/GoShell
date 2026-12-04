using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Dispatching;
using uniffi.goshell_core;

namespace GoShell;

internal enum Phase { Welcome, CreatePassword, Restore, Locked, Main }

internal enum Section { Hosts, Keychain, Forwarding, Sftp, Database, Snippets, Dictionary, ApiClient, KnownHosts, Logs, Audit, Team, About, Account }

internal enum SyncKind { Off, Idle, Syncing, Synced, Failed, NeedsLogin, NeedsPassword }

internal static class SectionInfo
{
    public static readonly Section[] Main = [Section.Hosts, Section.Keychain, Section.Forwarding, Section.Sftp, Section.Database, Section.Snippets, Section.Dictionary, Section.ApiClient, Section.KnownHosts, Section.Logs, Section.Audit, Section.Team];
    public static readonly Section[] Community = [Section.About];

    public static string Title(this Section s) => s switch
    {
        Section.Hosts => "Hosts", Section.Keychain => "Keychain", Section.Forwarding => "Port Forwarding", Section.Sftp => "SFTP",
        Section.Database => "Database", Section.Snippets => "Snippets", Section.Dictionary => "Kamus CLI", Section.ApiClient => "API Client", Section.KnownHosts => "Known Hosts", Section.Logs => "Logs",
        Section.Audit => "Audit", Section.Team => "Team", Section.About => "Tentang", _ => "Akun",
    };

    public static string Glyph(this Section s) => s switch
    {
        Section.Hosts => G.Server, Section.Keychain => G.Key, Section.Forwarding => G.Forward, Section.Sftp => G.Folder,
        Section.Database => G.Database, Section.Snippets => G.Code, Section.Dictionary => "\uE82D", Section.ApiClient => G.Globe, Section.KnownHosts => G.Fingerprint, Section.Logs => G.History,
        Section.Audit => G.Shield, Section.Team => G.Team, Section.About => G.Info, _ => G.Person,
    };

    public static string Tint(this Section s) => s switch
    {
        Section.Hosts => "#3B82F6", Section.Keychain => "#F59E0B", Section.Forwarding => "#10B981", Section.Sftp => "#06B6D4",
        Section.Database => "#F97316", Section.Snippets => "#8B5CF6", Section.Dictionary => "#14B8A6", Section.ApiClient => "#EC4899", Section.KnownHosts => "#F43F5E", Section.Logs => "#64748B",
        Section.Audit => "#0EA5E9", Section.Team => "#A855F7", Section.About => "#6366F1", _ => "#14B8A6",
    };
}

/// <summary>State utama app. Semua data persisten lewat Vault (goshell-core, Rust) — sama dengan AppModel.swift.</summary>
internal sealed partial class AppModel
{
    public Phase Phase { get; private set; }
    public Section Section { get; private set; } = Section.Hosts;
    public Host[] Hosts { get; private set; } = [];
    public SshKey[] Keys { get; private set; } = [];
    public Snippet[] Snippets { get; private set; } = [];
    public PortForward[] Forwards { get; private set; } = [];
    public SessionLog[] Logs { get; private set; } = [];
    public DbConnection[] Databases { get; private set; } = [];
    public TeamSummary[] Teams { get; private set; } = [];
    public List<DbWorkspace> DbWorkspaces { get; } = [];
    public Guid? ActiveDbWorkspaceId { get; private set; }
    public DbWorkspace? DbWorkspace => ActiveDbWorkspaceId is { } id ? DbWorkspaces.FirstOrDefault(w => w.Id == id) : null;

    public string? AccountEmail { get; private set; }
    public string? PendingAccountEmail { get; set; }
    public byte[]? PendingRemoteBlob { get; set; }
    public string? ProfileName { get; private set; } = Settings.Str(Settings.ProfileName);

    public List<TerminalSession> Sessions { get; } = [];
    public Guid? ActiveSessionId { get; private set; }

    /// <summary>Panel Info server (spesifikasi & grafik) untuk host di tab aktif.</summary>
    public bool ShowServerInfo { get; private set; }
    public ServerStats? ServerStats { get; private set; }

    /// <summary>Panel cepat Kamus CLI & Shortcut di sisi kanan terminal aktif.</summary>
    public bool ShowDictionary { get; private set; }

    public void ToggleDictionary(bool? show = null)
    {
        ShowDictionary = show ?? !ShowDictionary;
        Raise("dictionary");
    }

    public void ToggleServerInfo(bool? show = null)
    {
        ShowServerInfo = show ?? !ShowServerInfo;
        SyncServerStats();
        Raise("serverinfo");
    }

    /// <summary>Hubungkan / putus panel Info server mengikuti tab aktif.</summary>
    public void SyncServerStats()
    {
        var s = ActiveSession;
        if (!ShowServerInfo || s == null || s.IsLocal || SshTarget(s.Host.Id) is not { } target)
        {
            if (ServerStats == null) return;
            ServerStats.Stop();
            ServerStats = null;
            Raise("serverinfo");
            return;
        }
        if (ServerStats?.Host.Id == s.Host.Id) return;
        ServerStats?.Stop();
        ServerStats = new ServerStats(s.Host);
        ServerStats.Start(target);
        Raise("serverinfo");
    }

    public void RetryServerStats()
    {
        if (ServerStats is { } st && SshTarget(st.Host.Id) is { } t) st.Retry(t);
    }
    public HashSet<string> Selection { get; } = [];
    public string? Toast { get; private set; }
    public Host? EditingHost { get; private set; }

    public SyncKind Sync { get; private set; } = SyncKind.Off;
    public DateTimeOffset? LastSynced { get; private set; }
    public string? SyncError { get; private set; }
    public AvailableUpdate? Update { get; private set; }
    public bool UpdateDismissed { get; set; }

    public TunnelManager Tunnels { get; } = new();
    public SftpModel Sftp { get; }

    public bool IsDark { get; private set; } = true;
    public string Appearance { get; private set; } = Settings.Str(Settings.Appearance) ?? "dark";

    /// <summary>Kategori perubahan: phase, data, nav, sessions, toast, sync, update, editing, selection, theme, db, sftp, tunnels.</summary>
    public event Action<string>? Changed;

    private Vault? _vault;
    private CancellationTokenSource? _syncCts;
    private Microsoft.UI.Xaml.DispatcherTimer? _autoSyncTimer;
    private readonly DispatcherQueue _dq;
    private readonly Windows.UI.ViewManagement.UISettings _ui = new();

    public AppModel()
    {
        _dq = DispatcherQueue.GetForCurrentThread();
        Phase = GoshellCoreMethods.VaultExists(Config.VaultPath) ? Phase.Locked : Phase.Welcome;
        Sftp = new SftpModel(this);
        Sftp.Finished += OnTransferFinished;
        Tunnels.Changed += () => Raise("tunnels");
        IsDark = ComputeDark();
        _ui.ColorValuesChanged += (_, _) => _dq.TryEnqueue(() =>
        {
            var d = ComputeDark();
            if (d != IsDark) { IsDark = d; Raise("theme"); }
        });
    }

    public void Raise(string what) => Changed?.Invoke(what);

    // MARK: Tampilan

    private bool ComputeDark()
    {
        if (Appearance == "light") return false;
        if (Appearance == "dark") return true;
        var bg = _ui.GetColorValue(Windows.UI.ViewManagement.UIColorType.Background);
        return bg.R < 128;
    }

    public void SetAppearance(string mode)
    {
        Appearance = mode;
        Settings.Set(Settings.Appearance, mode);
        IsDark = ComputeDark();
        foreach (var s in Sessions) if (s.ThemeId == null) s.PushTheme();
        Raise("theme");
    }

    public bool HideAddresses
    {
        get => Settings.Bool(Settings.HideAddresses, true);
        set { Settings.Set(Settings.HideAddresses, value); Raise("data"); }
    }

#if DEBUG
    /// <summary>Vault contoh untuk tes tampilan (hanya build debug, folder GOSHELL_DATA_DIR).</summary>
    public void LoadDemo()
    {
        var path = Config.VaultPath;
        var v = File.Exists(path) ? Vault.Unlock(path, "demo-password-123") : Vault.Create(path, "demo-password-123");
        if (v.Hosts().Length == 0)
        {
            var samples = new[] {
                ("prod-api", "10.0.1.10", "Production", new[] { "api", "prod" }, "#3FD0B4", "ubuntu"),
                ("prod-db", "10.0.1.20", "Production", new[] { "postgres" }, "#F0616D", "postgres"),
                ("staging", "staging.goshell.local", "Staging", new[] { "web" }, "#5B9CF5", "deploy"),
                ("homelab", "192.168.1.5", (string?)null, new[] { "pi" }, "#9D7CF2", "pi"),
            };
            foreach (var (label, hostname, group, tags, color, user) in samples)
                v.UpsertHost(HostExt.Blank() with { Label = label, Hostname = hostname, Group = group, Tags = tags, Color = color, Username = user });
            v.GenerateKey("Laptop Windows");
            var hs = v.Hosts();
            v.UpsertSnippet(new Snippet("", "Cek disk", "df -h", null, null, null, false, 0, false));
            v.UpsertSnippet(new Snippet("", "Update sistem", "sudo apt update && sudo apt upgrade -y", null, null, null, false, 0, false));
            v.UpsertForward(new PortForward("", "Postgres prod", hs[1].Id, ForwardKind.Local, "127.0.0.1", 5433, "localhost", 5432, null, null, null, false, 0, false));
            var l = v.StartLog(hs[0].Id, hs[0].Title(), hs[0].Address());
            v.FinishLog(l, 0);
            v.UpsertDatabase(new DbConnection("", "Produksi API", DbEngine.Postgres, "10.0.1.20", 5432, "postgres", null, "app", "", true, true, null, hs[0].Id, "#336791", null, null, null, false, 0, false));
            v.UpsertDatabase(new DbConnection("", "Cache", DbEngine.Redis, "127.0.0.1", 6379, "", null, "0", "", false, true, null, null, "#DC382D", null, null, null, false, 0, false));
        }
        var env = Environment.GetEnvironmentVariable("GOSHELL_TEST_HOST");
        if (env is { Length: > 0 })
        {
            // GOSHELL_TEST_HOST=user@host:port ; GOSHELL_TEST_PW=password ; GOSHELL_TEST_KEY=path private key
            var at = env.IndexOf('@'); var colon = env.LastIndexOf(':');
            var h = HostExt.Blank() with
            {
                Label = "server-tes", Username = env[..at], Hostname = env[(at + 1)..colon], Port = ushort.Parse(env[(colon + 1)..]), Color = "#F2A65A",
                Password = Environment.GetEnvironmentVariable("GOSHELL_TEST_PW"),
            };
            if (Environment.GetEnvironmentVariable("GOSHELL_TEST_KEY") is { Length: > 0 } kp)
            {
                var pem = File.ReadAllText(kp);
                var k = v.Keys().FirstOrDefault(x => x.Label == "tes-terminal" && x.PrivateKey.Trim() == pem.Trim())
                        ?? v.ImportKey("tes-terminal", pem, Environment.GetEnvironmentVariable("GOSHELL_TEST_KEYPASS"));
                h = h with { Auth = AuthMethod.Key, KeyId = k.Id };
            }
            // GOSHELL_TEST_PROXY=socks5|http,host,port,user,pass
            if (Environment.GetEnvironmentVariable("GOSHELL_TEST_PROXY") is { Length: > 0 } px && px.Split(',') is { Length: 5 } pp)
                h = h with { Proxy = new HostProxy(pp[0] == "http" ? ProxyKind.Http : ProxyKind.Socks5, pp[1], ushort.Parse(pp[2]), pp[3], pp[4]) };
            // GOSHELL_TEST_JUMP=user@host:port,password → server-tes lewat jump host "jump-tes"
            if (Environment.GetEnvironmentVariable("GOSHELL_TEST_JUMP") is { Length: > 0 } jv && jv.Split(',', 2) is [var jaddr, var jpw])
            {
                var ja = jaddr.IndexOf('@'); var jc = jaddr.LastIndexOf(':');
                var jh = HostExt.Blank() with
                {
                    Label = "jump-tes", Username = jaddr[..ja], Hostname = jaddr[(ja + 1)..jc], Port = ushort.Parse(jaddr[(jc + 1)..]),
                    Color = "#9D7CF2", Password = jpw,
                };
                var oldJ = v.Hosts().FirstOrDefault(x => x.Label == "jump-tes");
                var savedJ = v.UpsertHost(oldJ == null ? jh : jh with { Id = oldJ.Id });
                h = h with { JumpHostId = savedJ.Id };
            }
            if (Environment.GetEnvironmentVariable("GOSHELL_TEST_X11") == "1") h = h with { X11Forwarding = true };
            var old = v.Hosts().FirstOrDefault(x => x.Label == "server-tes");
            v.UpsertHost(old == null ? h : h with { Id = old.Id });
        }
        // GOSHELL_TEST_HOST2=user@host:port (password GOSHELL_TEST_PW) → host "server-tes2" untuk uji SFTP antar server
        if (Environment.GetEnvironmentVariable("GOSHELL_TEST_HOST2") is { Length: > 0 } env2)
        {
            var at = env2.IndexOf('@'); var colon = env2.LastIndexOf(':');
            var h2 = HostExt.Blank() with
            {
                Label = "server-tes2", Username = env2[..at], Hostname = env2[(at + 1)..colon], Port = ushort.Parse(env2[(colon + 1)..]), Color = "#5AB0F2",
                Password = Environment.GetEnvironmentVariable("GOSHELL_TEST_PW"),
            };
            var old2 = v.Hosts().FirstOrDefault(x => x.Label == "server-tes2");
            v.UpsertHost(old2 == null ? h2 : h2 with { Id = old2.Id });
        }
        // GOSHELL_DEMO_COPIES=1 : buat salinan identik (host & snippet) untuk menguji kartu gabungan
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_COPIES") == "1" && v.Hosts().Count(x => x.Label == "prod-api") == 1)
        {
            var src = v.Hosts().First(x => x.Label == "prod-api");
            v.UpsertHost(src with { Id = "" });
            if (v.Snippets().FirstOrDefault() is { } sn) v.UpsertSnippet(sn with { Id = "" });
        }
        Open(v);
        // GOSHELL_DEMO_API=<base url> : isi API Client dengan koleksi contoh (hanya bila masih kosong)
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_API") is { Length: > 0 } apiBase && string.IsNullOrEmpty(GetApiStore()))
        {
            var st = new ApiStoreData();
            var prod = new ApiEnvironment { Name = "Produksi", Variables = [new ApiKv { Key = "base_url", Value = apiBase }, new ApiKv { Key = "unit", Value = "BKD" }, new ApiKv { Key = "token", Value = "demo-token" }] };
            st.Environments.Add(prod);
            st.Environments.Add(new ApiEnvironment { Name = "Staging", Variables = [new ApiKv { Key = "base_url", Value = "https://staging.contoh.go.id" }] });
            st.ActiveEnvId = prod.Id;
            st.Requests.Add(new ApiRequestItem
            {
                Name = "Daftar pegawai", Collection = "SIMPEG", Method = "GET", Url = "{{base_url}}/pegawai.json",
                Params = [new ApiKv { Key = "unit", Value = "{{unit}}", Description = "Kode OPD" }, new ApiKv { Key = "page", Value = "1" }],
                Headers = [new ApiKv { Key = "Accept", Value = "application/json" }], AuthKind = "bearer", AuthToken = "{{token}}",
            });
            st.Requests.Add(new ApiRequestItem { Name = "Login SSO", Collection = "SIMPEG", Method = "POST", Url = "{{base_url}}/login", BodyKind = "json", BodyText = "{\n  \"username\": \"demo\"\n}" });
            st.Requests.Add(new ApiRequestItem { Name = "Ubah data pegawai", Collection = "SIMPEG", Method = "PUT", Url = "{{base_url}}/pegawai/1" });
            st.Requests.Add(new ApiRequestItem { Name = "Hapus cuti", Collection = "SIMPEG", Method = "DELETE", Url = "{{base_url}}/cuti/7" });
            st.Requests.Add(new ApiRequestItem { Name = "Status dokumen", Collection = "Besign", Method = "GET", Url = "{{base_url}}/dokumen/123/status" });
            st.Requests.Add(new ApiRequestItem { Name = "Cari halaman", Collection = "Wiki GraphQL", Method = "POST", Url = "{{base_url}}/graphql", BodyKind = "graphql", BodyText = "query { pages { list { id title } } }" });
            SaveApiStore(System.Text.Json.JsonSerializer.Serialize(st));
        }
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_SECTION") is { Length: > 0 } sec && Enum.TryParse<Section>(sec, true, out var s)) Navigate(s);
        var test = Hosts.FirstOrDefault(x => x.Label == "server-tes");
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_LIGHT") == "1") SetAppearance("light");
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_EDIT") is "1" or "test") Edit(Environment.GetEnvironmentVariable("GOSHELL_DEMO_EDIT") == "test" ? test : Hosts.FirstOrDefault());
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_SFTP") == "1" && test != null) _ = DemoSftp(test);
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_TUNNEL") is { Length: > 0 } tport && test != null)
        {
            // Tunnel tes: 127.0.0.1:<tport> → 127.0.0.1:<port ssh server> lewat server-tes
            var f = Forwards.FirstOrDefault(x => x.Label == "tunnel-tes") ?? _vault!.UpsertForward(new PortForward("", "tunnel-tes", test.Id, ForwardKind.Local, "127.0.0.1", ushort.Parse(tport), "127.0.0.1", test.Port, null, null, null, false, 0, false));
            Reload();
            Navigate(Section.Forwarding);
            ToggleTunnel(f);
        }
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DB") == "1")
        {
            if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBTREE") is "0" or "1") Settings.Set(Settings.DbShowTree, Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBTREE") == "1");
            var file = Path.Combine(Config.DataDir, "toko.sqlite");
            var conn = Databases.FirstOrDefault(x => x.Label == "Toko Lokal") ?? _vault!.UpsertDatabase(new DbConnection("", "Toko Lokal", DbEngine.Sqlite, "", 0, "", null, "", file, false, true, null, null, "#0F80CC", null, null, null, false, 0, false));
            Reload();
            _ = Task.Run(async () =>
            {
                if (!File.Exists(file))
                {
                    var s = await DbSession.Connect(conn, null);
                    await s.Run("CREATE TABLE produk (id INTEGER PRIMARY KEY, nama TEXT, harga INTEGER, stok INTEGER, kategori TEXT)");
                    await s.Run("CREATE TABLE pelanggan (id INTEGER PRIMARY KEY, nama TEXT, kota TEXT)");
                    await s.Run("CREATE TABLE pesanan (id INTEGER PRIMARY KEY, pelanggan_id INTEGER NOT NULL REFERENCES pelanggan(id), produk_id INTEGER NOT NULL REFERENCES produk(id), jumlah INTEGER NOT NULL DEFAULT 1, tanggal TEXT)");
                    await s.Run("CREATE INDEX ix_pesanan_tanggal ON pesanan (tanggal)");
                    await s.Run("CREATE VIEW stok_rendah AS SELECT * FROM produk WHERE stok < 10");
                    await s.Run("INSERT INTO produk (nama, harga, stok, kategori) VALUES ('Kopi Gayo 250g', 85000, 42, 'Minuman'), ('Teh Tarik', 18000, 7, 'Minuman'), ('Keripik Pisang', 22000, 120, 'Camilan'), ('Kue Adee', 35000, NULL, 'Kue'), ('Madu Hutan', 120000, 5, 'Herbal'), ('Kopi Ulee Kareng', 65000, 31, 'Minuman')");
                }
            }).ContinueWith(_ => _dq.TryEnqueue(async () =>
            {
                await OpenDatabase(conn);
                var mode = Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBTAB");
                if (DbWorkspace is { } ws && ws.DbTables.TryGetValue("main", out var tables) && tables.FirstOrDefault(x => x.Name == "produk") is { } t && mode != "overview")
                {
                    if (mode == "sql") { ws.CurrentTab = DbWorkspace.Tab.Sql; ws.Query = "SELECT nama, harga, stok, kategori FROM produk ORDER BY harga DESC;"; await ws.OpenTable(t, "main"); await ws.SetTab(DbWorkspace.Tab.Sql); await ws.Run(); }
                    else if (mode == "structure") { await ws.OpenTable(t, "main"); await ws.SetTab(DbWorkspace.Tab.Structure); }
                    else if (mode == "diagram")
                    {
                        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBMETA") == "1")
                        {
                            var meta = DbMetaStore.Get(conn.Id, "main");
                            meta.Colors["pesanan"] = "#F97316"; meta.Colors["pelanggan"] = "#3B82F6";
                            meta.Groups["pesanan"] = "Transaksi"; meta.Groups["pelanggan"] = "Transaksi";
                            meta.TableNotes["pesanan"] = "Pesanan pelanggan per produk";
                            meta.ColumnNotes["pesanan.jumlah"] = "Jumlah unit yang dipesan";
                            meta.Positions["produk"] = new DiagramPos { X = 20, Y = 40 };
                            meta.Positions["pesanan"] = new DiagramPos { X = 420, Y = 80 };
                            meta.Positions["pelanggan"] = new DiagramPos { X = 820, Y = 80 };
                            meta.Positions["stok_rendah"] = new DiagramPos { X = 20, Y = 330 };
                            DbMetaStore.Save(meta);
                            DbMetaStore.Invalidate(); // pastikan dibaca ulang dari vault
                        }
                        await ws.OpenTable(t, "main"); await ws.SetTab(DbWorkspace.Tab.Diagram);
                    }
                    else if (mode == "search")
                    {
                        // GOSHELL_DEMO_DBFIND=kolom=nilai;kolom=nilai ; GOSHELL_DEMO_DBSUBMIT=1 ; GOSHELL_DEMO_DBQUICK=teks
                        await ws.OpenTable(t, "main"); await ws.SetTab(DbWorkspace.Tab.Search);
                        foreach (var pair in (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBFIND") ?? "").Split(';', StringSplitOptions.RemoveEmptyEntries))
                            if (pair.Split('=', 2) is [var k, var v] && ws.SearchForm.FirstOrDefault(x => x.Column == k) is { } fld) fld.Value = v;
                        await ws.SetTab(DbWorkspace.Tab.Search);
                        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBSUBMIT") == "1") await ws.SubmitSearch();
                        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_DBQUICK") is { Length: > 0 } q) { ws.QuickSearch = q; await ws.SubmitQuickSearch(); }
                    }
                    else await ws.OpenTable(t, "main");
                }
            }));
        }
        // GOSHELL_DEMO_LOCAL=powershell|cmd|wsl|pwsh : buka terminal lokal (GOSHELL_DEMO_RUN dikirim setelah siap)
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_LOCAL") is { Length: > 0 } ls)
            OpenLocalTerminal(LocalShell.Available.FirstOrDefault(x => x.Id == ls), Environment.GetEnvironmentVariable("GOSHELL_DEMO_RUN"));
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_CONNECT") == "1" && Hosts.FirstOrDefault(x => x.Label == "server-tes") is { } t)
        {
            Connect([t.Id], Environment.GetEnvironmentVariable("GOSHELL_DEMO_RUN"));
            if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_INFO") == "1") ToggleServerInfo(true);
            // GOSHELL_DEMO_TYPE = ketikan dipisah "|" (\r = Enter, <accept> = terima saran autocomplete)
            var steps = (Environment.GetEnvironmentVariable("GOSHELL_DEMO_TYPE") ?? "").Split('|').Select(x => x.Replace("\\r", "\r")).ToList();
            for (int i = 0; i < steps.Count; i++)
            {
                var step = steps[i];
                if (step.Length == 0) continue;
                _ = Task.Delay(4000 + i * 1300).ContinueWith(_ => _dq.TryEnqueue(() =>
                {
                    if (step == "<accept>") ActiveSession?.DebugAccept(); else ActiveSession?.Send(step);
                }));
            }
        }
    }
#endif

    // MARK: Vault

    public void SetPhase(Phase p) { Phase = p; Raise("phase"); }

    public async Task CreateVault(string password)
    {
        var path = Config.VaultPath;
        var v = await Task.Run(() => Vault.Create(path, password));
        if (PendingAccountEmail != null) v.SetAccountEmail(PendingAccountEmail);
        Open(v);
        HelloUnlock.Forget(); // vault baru: kunci Hello lama tidak berlaku
        _ = AutoEnableHello();
    }

    /// <summary>
    /// Setelah vault dibuat/dipulihkan di perangkat ini: aktifkan Windows Hello otomatis (bila tersedia) agar kunci
    /// vault terlindungi TPM dan vault bisa dibuka tanpa mengetik master password. Bisa dimatikan di Akun.
    /// </summary>
    private async Task AutoEnableHello()
    {
        try
        {
            if (_vault == null || HelloUnlock.HasStoredKey || !await HelloUnlock.IsAvailable()) return;
            await EnableHello(true);
            if (HelloUnlock.HasStoredKey) Flash("Windows Hello aktif — vault berikutnya bisa dibuka dengan PIN/sidik jari");
        }
        catch { }
    }

    public async Task Unlock(string password)
    {
        var path = Config.VaultPath;
        var v = await Task.Run(() => Vault.Unlock(path, password));
        Open(v);
    }

    /// <summary>Pulihkan vault dari Google Drive di perangkat ini.</summary>
    public async Task Restore(string password)
    {
        if (PendingRemoteBlob == null) return;
        var path = Config.VaultPath;
        await File.WriteAllBytesAsync(path, PendingRemoteBlob);
        try
        {
            var v = await Task.Run(() => Vault.Unlock(path, password));
            if (PendingAccountEmail != null) v.SetAccountEmail(PendingAccountEmail);
            PendingRemoteBlob = null;
            Open(v);
            _ = AutoEnableHello();
        }
        catch
        {
            try { File.Delete(path); } catch { }
            throw;
        }
    }

    public async Task UnlockWithHello()
    {
        var key = await HelloUnlock.Retrieve();
        var path = Config.VaultPath;
        Vault v;
        try { v = await Task.Run(() => Vault.UnlockWithKey(path, key)); }
        finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
        Open(v);
    }

    /// <summary>Aktifkan/matikan Windows Hello. Mengaktifkan memunculkan verifikasi Hello untuk membungkus kunci.</summary>
    public async Task EnableHello(bool on)
    {
        try
        {
            if (on && _vault != null)
            {
                await StoreHelloKey(_vault);
                Audit("hello.enable", "", "kunci vault dibungkus kunci Windows Hello");
            }
            else
            {
                HelloUnlock.Forget();
                Audit("hello.disable", "");
            }
        }
        catch (AuthCancelledException) { }
        catch (Exception e) { Flash("Windows Hello: " + e.Message); }
        Raise("data");
    }

    private static async Task StoreHelloKey(Vault v)
    {
        var key = v.ExportKey();
        try { await HelloUnlock.Store(key); }
        finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
    }

    /// <summary>Kunci vault berubah (ganti / ikut password): bungkus ulang kunci Hello, atau matikan Hello bila gagal.</summary>
    private async Task RewrapHello(Vault v)
    {
        if (!HelloUnlock.HasStoredKey) return;
        try { await StoreHelloKey(v); }
        catch
        {
            HelloUnlock.Forget();
            Flash("Windows Hello dimatikan karena master password berubah — aktifkan lagi di Akun");
        }
    }

    private byte[]? _recordingKey;

    /// <summary>Salinan kunci rekaman sesi (pemanggil wajib mengosongkannya). Null bila vault terkunci.</summary>
    public byte[]? RecordingKey => _recordingKey == null ? null : (byte[])_recordingKey.Clone();

    /// <summary>Cek master password tanpa mengunci/membuka ulang vault (untuk konfirmasi aksi sensitif).</summary>
    public bool VerifyMasterPassword(string password) => _vault?.VerifyPassword(password) ?? false;

    public void Lock()
    {
        RevealGuard.Revoke();
        Sftp.StopAllWatches();
        SftpModel.CleanupStaleEditTemp();
        _ = Sftp.DisconnectAll();
        foreach (var s in Sessions) s.Terminate();
        Tunnels.StopAll();
        _syncCts?.Cancel();
        _apiSyncCts?.Cancel();
        _autoSyncTimer?.Stop();
        _autoSyncTimer = null;
        Sessions.Clear();
        ActiveSessionId = null;
        try { _vault?.Audit("vault.lock", "", "", true); _vault?.Dispose(); } catch { }
        _vault = null;
        _khWatcher?.Dispose(); _khWatcher = null;
        if (_recordingKey != null) { System.Security.Cryptography.CryptographicOperations.ZeroMemory(_recordingKey); _recordingKey = null; }
        Hosts = []; Keys = []; Snippets = []; Forwards = []; Logs = []; Databases = []; Teams = [];
        foreach (var w in DbWorkspaces) w.Dispose();
        DbWorkspaces.Clear();
        ActiveDbWorkspaceId = null;
        EditingHost = null;
        Selection.Clear();
        Raise("sessions");
        SetPhase(Phase.Locked);
    }

    private void Open(Vault v)
    {
        _vault = v;
        SftpModel.CleanupStaleEditTemp();
        EnableAudit(v);
        try { _recordingKey = v.RecordingKey(); } catch { _recordingKey = null; }
        InitKnownHosts(v);
        LogMaintenance.StartSchedule();
        _ = Task.Run(LogMaintenance.Run);
        Reload();
        AccountEmail = v.AccountEmail();
        Sync = AccountEmail == null ? SyncKind.Off : SyncKind.Idle;
        SetPhase(Phase.Main);
        if (AccountEmail != null) SyncNow();
        _ = RefreshNextcloudProfileIfNeededAsync();
        StartAutoSync();
        _ = CheckForUpdates(false);
    }

    private async Task RefreshNextcloudProfileIfNeededAsync()
    {
        if (Nextcloud.Current is not { } nc) return;
        bool needsFetch = string.IsNullOrWhiteSpace(nc.DisplayName)
            || nc.DisplayName.Trim().Equals(nc.LoginName, StringComparison.OrdinalIgnoreCase)
            || string.IsNullOrWhiteSpace(nc.Email);
        var active = needsFetch ? (await Nextcloud.RefreshProfileAsync() ?? nc) : nc;
        if (ProfileName != active.PreferredName)
        {
            SaveProfile(active.PreferredName, null);
            Raise("sync");
            Raise("data");
        }
    }

    private DateTimeOffset _rateLimitUntil = DateTimeOffset.MinValue;
    private CancellationTokenSource? _apiSyncCts;

    /// <summary>Sinkronisasi cloud + team berkala (setiap 5 menit + jitter 0–30 dtk) agar tidak membebani WebDAV Nextcloud.</summary>
    private void StartAutoSync()
    {
        _autoSyncTimer?.Stop();
        _autoSyncTimer = new Microsoft.UI.Xaml.DispatcherTimer { Interval = TimeSpan.FromSeconds(300 + Random.Shared.Next(0, 31)) };
        _autoSyncTimer.Tick += (_, _) =>
        {
            if (_vault == null || Sync == SyncKind.Syncing) return;
            if (DateTimeOffset.UtcNow < _rateLimitUntil) return;
            if (AccountEmail != null && SyncStore.Providers.Any(SyncStore.HasCredentials))
                SyncNow();
        };
        _autoSyncTimer.Start();
    }

    public async Task CheckForUpdates(bool manual)
    {
        if (!Config.UpdatesConfigured)
        {
            if (manual) Flash("Pembaruan otomatis tidak aktif di build ini (repo rilis resmi & kunci tanda tangan belum diatur)");
            return;
        }
        try
        {
            var u = await UpdateChecker.Check();
            Update = u;
            if (u != null) UpdateDismissed = false;
            Raise("update");
            if (manual && u == null) Flash($"GoShell {Config.Version} sudah versi terbaru");
        }
        catch
        {
            if (manual) Flash("Gagal memeriksa pembaruan");
        }
    }

    /// <summary>Unduh pembaruan, verifikasi SHA-256, lalu jalankan installer. Gagal → buka halaman rilis.</summary>
    public async Task DownloadUpdate(AvailableUpdate u)
    {
        if (u.Download == null || u.Checksums == null || u.Signature == null) { Ui.Open(u.Page); return; }
        Flash($"Mengunduh GoShell {u.Version}…");
        try
        {
            var path = await UpdateChecker.DownloadVerified(u);
            Audit("update.download", u.Version, path);
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch (Exception e)
        {
            Audit("update.download", u.Version, e.Message, false);
            HostKeys.Alert("GoShell — Pembaruan", e.Message + "\n\nHalaman rilis akan dibuka.");
            Ui.Open(u.Page);
        }
    }

    private void Reload()
    {
        if (_vault == null) return;
        Hosts = _vault.Hosts();
        Keys = _vault.Keys();
        Snippets = _vault.Snippets();
        Forwards = _vault.Forwards();
        Logs = _vault.Logs();
        Databases = _vault.Databases();
        Teams = _vault.Teams();
        RebuildCopyGroups();
    }

    /// <summary>Setelah setiap perubahan data: muat ulang tampilan & jadwalkan sync.</summary>
    // MARK: Known hosts (tersimpan di vault, ikut sync)

    /// <summary>Berkas known_hosts untuk ssh.exe — ditulis ulang dari vault (bukan ~/.ssh/known_hosts).</summary>
    public static string KnownHostsPath => Path.Combine(Config.LocalDir, "known_hosts");
    private static string KnownHostsSnapshot => Path.Combine(Config.LocalDir, "known_hosts.exported");
    private HashSet<string> _khExported = [];
    private FileSystemWatcher? _khWatcher;

    public KnownHost[] KnownHosts() => _vault?.KnownHosts() ?? [];
    public string[] KnownHostConflicts() => _vault?.KnownHostConflicts() ?? [];

    /// <summary>
    /// Aktifkan known_hosts di vault untuk semua koneksi core, impor ~/.ssh/known_hosts sekali (migrasi dari 0.1),
    /// lalu tulis berkas untuk ssh.exe.
    /// </summary>
    private void InitKnownHosts(Vault v)
    {
        try
        {
            v.EnableKnownHosts();
            if (!Settings.Bool(Settings.KnownHostsMigrated, false))
            {
                var user = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".ssh", "known_hosts");
                if (File.Exists(user))
                {
                    var n = v.ImportKnownHostsFile(user);
                    Audit("hostkey.import", user, $"{n} kunci host diimpor ke vault");
                }
                Settings.Set(Settings.KnownHostsMigrated, true);
            }
            try { _khExported = File.Exists(KnownHostsSnapshot) ? [.. File.ReadAllLines(KnownHostsSnapshot)] : []; } catch { _khExported = []; }
            SyncKnownHostsFile();
            // ssh.exe menambah baris saat pengguna menerima host baru di terminal: bawa langsung ke vault
            _khWatcher?.Dispose();
            _khWatcher = new FileSystemWatcher(Path.GetDirectoryName(KnownHostsPath)!, Path.GetFileName(KnownHostsPath))
            {
                NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size | NotifyFilters.FileName,
            };
            void OnKh(object? _, FileSystemEventArgs __) =>
                _ = Task.Delay(300).ContinueWith(_ => _dq.TryEnqueue(() => { if (HasNewKnownHostLines()) SyncKnownHostsFile(); }));
            _khWatcher.Changed += OnKh;
            _khWatcher.Created += OnKh;
            _khWatcher.EnableRaisingEvents = true;
        }
        catch (Exception e) { Flash("Known hosts: " + Errors.Text(e)); }
    }

    /// <summary>Ada baris di berkas known_hosts ssh.exe yang belum berasal dari ekspor GoShell terakhir.</summary>
    private bool HasNewKnownHostLines()
    {
        try
        {
            return File.ReadAllLines(KnownHostsPath).Select(l => l.Trim())
                .Any(l => l.Length > 0 && !l.StartsWith('#') && !_khExported.Contains(l));
        }
        catch { return false; }
    }

    /// <summary>Impor manual ~/.ssh/known_hosts (mis. setelah memakai ssh di luar GoShell).</summary>
    public uint ImportUserKnownHosts()
    {
        if (_vault == null) return 0;
        var user = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".ssh", "known_hosts");
        if (!File.Exists(user)) return 0;
        var n = _vault.ImportKnownHostsFile(user);
        Audit("hostkey.import", user, $"{n} kunci host diimpor ke vault");
        SyncKnownHostsFile();
        if (n > 0) { Raise("data"); ScheduleSync(); }
        return n;
    }

    public void DeleteKnownHost(KnownHost k)
    {
        if (_vault == null) return;
        try { _vault.DeleteKnownHost(k.Id); } catch (Exception e) { Flash(Errors.Text(e)); return; }
        SyncKnownHostsFile();
        Raise("data");
        ScheduleSync();
    }

    /// <summary>
    /// Selaraskan berkas known_hosts ssh.exe dengan vault: baris yang BARU ditambahkan ssh.exe sejak ekspor terakhir
    /// (host baru yang diterima pengguna di terminal) diimpor ke vault; lalu berkas ditulis ulang dari vault.
    /// Baris lama tidak diimpor ulang, sehingga host yang dihapus (di PC ini atau perangkat lain) tidak hidup lagi.
    /// </summary>
    public void SyncKnownHostsFile()
    {
        if (_vault is not { } v) return;
        try
        {
            var path = KnownHostsPath;
            var changed = false;
            if (File.Exists(path))
            {
                var added = File.ReadAllLines(path).Select(l => l.Trim())
                    .Where(l => l.Length > 0 && !l.StartsWith('#') && !_khExported.Contains(l)).Distinct().ToList();
                if (added.Count > 0)
                {
                    var tmp = path + ".baru";
                    File.WriteAllLines(tmp, added);
                    try
                    {
                        var n = v.ImportKnownHostsFile(tmp);
                        if (n > 0) { changed = true; Audit("hostkey.trusted", "ssh.exe", $"{n} kunci host baru dari terminal disimpan ke vault"); }
                    }
                    finally { try { File.Delete(tmp); } catch { } }
                }
            }
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            v.ExportKnownHostsFile(path);
            _khExported = [.. File.ReadAllLines(path).Select(l => l.Trim()).Where(l => l.Length > 0)];
            File.WriteAllLines(KnownHostsSnapshot, _khExported);
            if (changed) { Raise("data"); ScheduleSync(); }
        }
        catch { }
    }

    private void DataChanged()
    {
        Reload();
        Raise("data");
        foreach (var s in Sessions) s.PushConfig();
        ScheduleSync();
    }

    // MARK: Akun Google & sync

    private void SaveProfile(string? name, string? picture)
    {
        Settings.Set(Settings.ProfileName, name);
        Settings.Set(Settings.ProfilePicture, picture);
        ProfileName = name;
    }

    /// <summary>Login Google. Jika vault sudah ada di Drive (dan belum ada vault lokal), kembalikan true (perlu dipulihkan).</summary>
    public async Task<bool> SignInGoogle()
    {
        var r = await GoogleAuth.SignIn();
        SyncStore.Add(SyncProvider.Google);
        if (ProfileName == null) SaveProfile(r.Name, r.Picture);
        Audit("sync.connect", r.Email, "Google Drive");
        return await AfterConnect(r.Email, SyncProvider.Google);
    }

    /// <summary>
    /// Login GoCloud/Nextcloud (Login Flow v2). Jika vault sudah ada di sana dan belum ada vault lokal, kembalikan true (perlu dipulihkan).
    /// </summary>
    public async Task<bool> SignInNextcloud(string server, CancellationToken ct)
    {
        var acc = await Nextcloud.SignIn(server, ct);
        SyncStore.Add(SyncProvider.Nextcloud);
        SaveProfile(acc.PreferredName, null);
        Audit("sync.connect", acc.Display, "GoCloud/Nextcloud (Login Flow v2, app password)");
        return await AfterConnect(acc.Display, SyncProvider.Nextcloud);
    }

    /// <summary>Setelah satu penyedia terhubung: vault terbuka → sync; belum ada vault → cek salinan untuk dipulihkan.</summary>
    private async Task<bool> AfterConnect(string account, SyncProvider provider)
    {
        if (_vault != null)
        {
            if (AccountEmail == null) { _vault.SetAccountEmail(account); AccountEmail = account; }
            Sync = SyncKind.Idle;
            Raise("sync");
            SyncNow();
            return false;
        }
        PendingAccountEmail = account;
        if (await SyncStore.Fetch(provider) is { } blob)
        {
            PendingRemoteBlob = blob;
            return true;
        }
        return false;
    }

    /// <summary>Putuskan satu penyedia (GoCloud/Nextcloud: cabut app password di server; Google: lupakan token).</summary>
    public void Disconnect(SyncProvider p)
    {
        Audit("sync.disconnect", SyncStore.Account(p) ?? AccountEmail ?? "", SyncStore.NameOf(p));
        _ = SyncStore.SignOut(p);
        SyncStore.Remove(p);
        if (SyncStore.Providers.Count == 0) { DisconnectAll(); return; }
        if (p == SyncProvider.Nextcloud && SyncStore.Account(SyncProvider.Nextcloud) == null) SaveProfile(null, null);
        Sync = SyncKind.Idle; SyncError = null;
        Raise("sync");
    }

    /// <summary>Putuskan semua penyedia sync.</summary>
    public void DisconnectAll()
    {
        foreach (var p in SyncStore.Providers.ToList())
        {
            Audit("sync.disconnect", SyncStore.Account(p) ?? AccountEmail ?? "", SyncStore.NameOf(p));
            _ = SyncStore.SignOut(p);
            SyncStore.Remove(p);
        }
        GoogleTokens.Forget();
        SaveProfile(null, null);
        try { _vault?.SetAccountEmail(null); } catch { }
        AccountEmail = null;
        Sync = SyncKind.Off;
        Raise("sync");
    }

    /// <summary>Keluar: putuskan sync & kunci; jika deleteLocal, hapus vault & kunci Hello dari PC ini.</summary>
    public void SignOut(bool deleteLocal)
    {
        DisconnectAll();
        Lock();
        if (!deleteLocal) return;
        try { File.Delete(Config.VaultPath); } catch { }
        HelloUnlock.Forget();
        PendingRemoteBlob = null;
        PendingAccountEmail = null;
        SetPhase(Phase.Welcome);
    }

    private void ScheduleSync()
    {
        if (AccountEmail == null || DateTimeOffset.UtcNow < _rateLimitUntil) return;
        _syncCts?.Cancel();
        var cts = _syncCts = new CancellationTokenSource();
        _ = Task.Delay(2500, cts.Token).ContinueWith(t => { if (!t.IsCanceled) _dq.TryEnqueue(() => _ = PerformSync(cts.Token)); });
    }

    public void SyncNow()
    {
        if (AccountEmail == null) return;
        _syncCts?.Cancel();
        var cts = _syncCts = new CancellationTokenSource();
        _ = PerformSync(cts.Token);
    }

    /// <summary>Penyedia yang sesi login-nya habis (perlu masuk ulang).</summary>
    public SyncProvider? NeedsLoginProvider { get; private set; }

    /// <summary>
    /// Sync ke semua penyedia: (1) tarik & gabungkan salinan dari setiap penyedia, (2) unggah hasil gabungan ke
    /// penyedia yang belum punya / tertinggal. Dengan begitu GoCloud/Nextcloud dan Google Drive selalu berisi vault yang sama.
    /// </summary>
    private async Task PerformSync(CancellationToken ct)
    {
        if (_vault == null) return;
        var vault = _vault;
        var providers = SyncStore.Providers;
        var missing = providers.Where(p => !SyncStore.HasCredentials(p)).ToList();
        NeedsLoginProvider = missing.Count > 0 ? missing[0] : null;
        var active = providers.Where(SyncStore.HasCredentials).ToList();
        if (active.Count == 0) { Sync = providers.Count == 0 ? SyncKind.Off : SyncKind.NeedsLogin; Raise("sync"); return; }
        Sync = SyncKind.Syncing; Raise("sync");
        SyncProvider? current = null;
        try
        {
            var cores = new List<CloudProvider>();
            foreach (var p in active) { current = p; cores.Add(await SyncStore.ToCore(p)); }
            current = null;
            if (ct.IsCancellationRequested) return;
            // Gabung semua salinan lalu unggah ke penyedia yang tertinggal — dikerjakan core (audit sync.pull/push di sana)
            var report = await vault.Sync([.. cores]);
            var changed = report.LocalChanged;
            // Ikut sinkronkan team Nextcloud bila ada team aktif
            string? teamNotice = null;
            if (Nextcloud.Current is { } nc && vault.Teams().Length > 0)
            {
                try
                {
                    var tr = await vault.TeamSyncAll(nc.ToCore());
                    changed |= tr.LocalChanged;
                    if (RevokedNotice(tr) is { } revoked) teamNotice = revoked;
                    else if (tr.NewProposals > 0) teamNotice =$"Team: {tr.NewProposals} usulan baru dari anggota menunggu review";
                    else if (tr.MembersActivated > 0) teamNotice = $"Team: {tr.MembersActivated} anggota baru bergabung";
                    else if (tr.LocalChanged) teamNotice = "Team: ada pembaruan aset dari ketua";
                }
                catch (CoreException.CloudAuth) { throw; }
                catch (CoreException.RateLimited) { throw; }
                catch { }
            }
            if (changed) { DbMetaStore.Invalidate(); Reload(); SyncKnownHostsFile(); Raise("data"); }
            if (teamNotice != null) Flash(teamNotice);
            _rateLimitUntil = DateTimeOffset.MinValue;
            Sync = NeedsLoginProvider != null ? SyncKind.NeedsLogin : SyncKind.Synced;
            LastSynced = DateTimeOffset.Now; SyncError = null;
        }
        catch (CoreException.RateLimited e)
        {
            var wait = Math.Max(60UL, e.retryAfterSecs);
            _rateLimitUntil = DateTimeOffset.UtcNow.AddSeconds(wait);
            Sync = SyncKind.Failed;
            SyncError = $"{SyncStore.Display(e.provider)} membatasi permintaan sementara (HTTP 429). Sync otomatis dijeda {Math.Ceiling(wait / 60.0)} menit.";
        }
        catch (CoreException.CloudAuth e)
        {
            // Login penyedia itu habis / app password dicabut: lupakan kredensial lokalnya, minta login ulang
            var p = SyncStore.FromName(e.provider);
            if (p == SyncProvider.Nextcloud) Nextcloud.Forget();
            Sync = SyncKind.NeedsLogin; NeedsLoginProvider = p;
        }
        catch (NotSignedInException) { Sync = SyncKind.NeedsLogin; NeedsLoginProvider = current; }
        catch (CoreException.KeyMismatch)
        {
            // Master password diganti di perangkat lain: minta password baru lalu AdoptRemote
            Sync = SyncKind.NeedsPassword;
            SyncError = "Master password vault diganti di perangkat lain. Masukkan master password yang baru untuk melanjutkan sync.";
            Audit("sync.pull", AccountEmail ?? "", "salinan cloud memakai master password lain", false);
        }
        catch (CoreException.VaultTooNew)
        {
            Sync = SyncKind.Failed;
            SyncError = "Salinan vault di cloud dibuat oleh GoShell versi yang lebih baru. Perbarui GoShell di PC ini agar bisa sync.";
        }
        catch (Exception e) { Sync = SyncKind.Failed; SyncError = (current is { } c ? SyncStore.NameOf(c) + ": " : "") + Errors.Text(e); }
        Raise("sync");
    }

    // MARK: Master password

    /// <summary>
    /// Ganti master password. Bila sync aktif: tarik & gabungkan salinan di semua penyedia dulu (supaya perubahan
    /// dari perangkat lain tidak hilang), ganti password, lalu unggah vault baru ke semua penyedia. Kunci Windows
    /// Hello ikut diperbarui.
    /// </summary>
    public async Task ChangePassword(string oldPassword, string newPassword)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        try { await ChangePasswordCore(_vault, oldPassword, newPassword); }
        catch
        {
            if (Sync == SyncKind.Syncing) { Sync = SyncKind.Idle; Raise("sync"); }
            throw;
        }
    }

    private async Task ChangePasswordCore(Vault vault, string oldPassword, string newPassword)
    {
        _syncCts?.Cancel();
        List<SyncProvider> active = AccountEmail == null ? [] : SyncStore.Providers.Where(SyncStore.HasCredentials).ToList();
        if (active.Count == 0)
        {
            await Task.Run(() => vault.ChangePassword(oldPassword, newPassword));
            await RewrapHello(vault);
            return;
        }
        // Satu langkah di core: gabung semua salinan → ganti password → unggah dengan If-Match; perubahan perangkat
        // lain yang masuk di sela proses digabung memakai kunci lama (tidak ada yang tertimpa diam-diam).
        Sync = SyncKind.Syncing; Raise("sync");
        var report = await vault.ChangePasswordSynced(oldPassword, newPassword, await SyncStore.ToCore(active)); // KeyMismatch → pemanggil
        await RewrapHello(vault);
        if (report.LocalChanged) { Reload(); SyncKnownHostsFile(); Raise("data"); }
        Sync = SyncKind.Synced; LastSynced = DateTimeOffset.Now; SyncError = null; Raise("sync");
    }

    /// <summary>Lanjutkan sync setelah master password diganti di perangkat lain.</summary>
    public async Task AdoptRemotePassword(string newPassword)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var vault = _vault;
        byte[]? blob = null;
        foreach (var p in SyncStore.Providers.Where(SyncStore.HasCredentials))
        {
            if (await SyncStore.Fetch(p) is not { } b) continue;
            try { vault.MergeRemote(b); }
            catch (CoreException.KeyMismatch) { blob = b; break; }
        }
        if (blob == null) throw new Exception($"Salinan vault dengan password baru tidak ditemukan di {SyncStore.Name}");
        await Task.Run(() => vault.AdoptRemote(blob, newPassword));
        await RewrapHello(vault);
        Reload(); Raise("data");
        Sync = SyncKind.Idle; SyncError = null; Raise("sync");
        SyncNow(); // gabungkan & samakan semua penyedia dengan kunci baru
    }

    // MARK: Audit

    public AuditReport? AuditEntries(DateTimeOffset from, DateTimeOffset to)
    {
        if (_vault == null) return null;
        PendingAudit.Drain((k, t, d, o) => { try { _vault.Audit(k, t, d, o); } catch { } });
        return _vault.AuditEntries(from.ToUnixTimeMilliseconds(), to.ToUnixTimeMilliseconds());
    }

    public uint ExportAudit(string path, DateTimeOffset from, DateTimeOffset to)
        => _vault?.AuditExportCsv(path, from.ToUnixTimeMilliseconds(), to.ToUnixTimeMilliseconds()) ?? 0;

    // MARK: API Client (ala Postman)

    public string? GetApiStore() => _vault?.ApiStore();
    public void SaveApiStore(string json)
    {
        try
        {
            _vault?.SetApiStore(json);
            // Debounce 15 detik agar ketikan di API Client tidak memicu rentetan upload WebDAV
            _apiSyncCts?.Cancel();
            var cts = _apiSyncCts = new CancellationTokenSource();
            _ = Task.Delay(15_000, cts.Token).ContinueWith(t => { if (!t.IsCanceled) _dq.TryEnqueue(ScheduleSync); });
        }
        catch { }
    }

    // MARK: Metadata diagram database (tata letak, warna/grup, keterangan) — ikut sync

    public string? GetDbMeta() => _vault?.DbMeta();
    public void SaveDbMeta(string json)
    {
        try
        {
            _vault?.SetDbMeta(json);
            _apiSyncCts?.Cancel();
            var cts = _apiSyncCts = new CancellationTokenSource();
            _ = Task.Delay(15_000, cts.Token).ContinueWith(t => { if (!t.IsCanceled) _dq.TryEnqueue(ScheduleSync); });
        }
        catch { }
    }

    public TeamApiBundle[] TeamApiBundles() => _vault?.TeamApiBundles() ?? [];

    public void TeamSetApiShared(string teamId, string? json)
    {
        if (_vault == null) return;
        _vault.TeamSetApiShared(teamId, json);
        DataChanged();
    }

    // MARK: Team (Nextcloud)

    private const string TeamLastSyncKey = "team.lastSync";

    /// <summary>Waktu sync team terakhir yang berhasil di perangkat ini (null = belum pernah).</summary>
    public DateTimeOffset? TeamLastSync =>
        long.TryParse(Settings.Str(TeamLastSyncKey), out var ms) ? DateTimeOffset.FromUnixTimeMilliseconds(ms) : null;

    public TeamSummary? TeamById(string? id) => string.IsNullOrEmpty(id) ? null : Teams.FirstOrDefault(t => t.Id == id);
    public bool IsMemberTeamRecord(string? teamId) => TeamById(teamId)?.Role == TeamRole.Member;
    public TeamMemberInfo[] TeamMembers(string teamId) => _vault?.TeamMembers(teamId) ?? [];
    public TeamProposalItem[] TeamProposals(string teamId) => _vault?.TeamProposals(teamId) ?? [];

    private static NextcloudAccount RequireNextcloud() =>
        (Nextcloud.Current ?? throw new Exception("Hubungkan akun GoCloud/Nextcloud terlebih dahulu di menu Akun.")).ToCore();

    public async Task<TeamSummary> TeamCreate(string name)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var t = await _vault.TeamCreate(name, RequireNextcloud());
        DataChanged();
        return t;
    }

    public async Task<TeamInviteResult> TeamInvite(string teamId, string memberLogin)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var r = await _vault.TeamInvite(teamId, memberLogin, RequireNextcloud());
        DataChanged();
        return r;
    }

    public async Task<TeamSummary> TeamJoin(string inviteCode)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var t = await _vault.TeamJoin(inviteCode, RequireNextcloud());
        DataChanged();
        return t;
    }

    public async Task<TeamSyncReport> TeamSyncAll()
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var r = await _vault.TeamSyncAll(RequireNextcloud());
        Settings.Set(TeamLastSyncKey, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds().ToString());
        Reload();
        Raise("data");
        return r;
    }

    public void TeamDecideProposal(string teamId, string memberLogin, TeamRecordKind kind, string recordId, bool integrate, bool stripSecrets)
    {
        if (_vault == null) return;
        _vault.TeamDecideProposal(teamId, memberLogin, kind, recordId, integrate, stripSecrets);
        DataChanged();
    }

    public void TeamSetRecordScope(TeamRecordKind kind, string recordId, string? teamId, string? proposedTeamId, bool stripSecrets)
    {
        if (_vault == null) return;
        _vault.TeamSetRecordScope(kind, recordId, teamId, proposedTeamId, stripSecrets);
        DataChanged();
    }

    public uint TeamApplyAssetUpdates(string teamId, TeamAssetUpdate[] updates)
    {
        if (_vault == null) return 0;
        var n = _vault.TeamApplyAssetUpdates(teamId, updates);
        DataChanged();
        return n;
    }

    public string? TeamDuplicateAsPersonal(TeamRecordKind kind, string recordId)
    {
        if (_vault == null) return null;
        var id = _vault.TeamDuplicateAsPersonal(kind, recordId);
        DataChanged();
        return id;
    }

    public async Task<string[]> TeamRemoveMember(string teamId, string memberLogin)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var exposed = await _vault.TeamRemoveMember(teamId, memberLogin, RequireNextcloud());
        DataChanged();
        return exposed;
    }

    public void TeamSetMemberRole(string teamId, string memberLogin, TeamRole role)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        _vault.TeamSetMemberRole(teamId, memberLogin, role);
        DataChanged();
    }

    public async Task TeamLeave(string teamId)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        await _vault.TeamLeave(teamId, RequireNextcloud());
        DataChanged();
    }

    /// <summary>Bubarkan team. <paramref name="deleteAssets"/>: hapus aset team (true) atau kembalikan ke pribadi (false).
    /// Mengembalikan kredensial yang pernah terbagi ke anggota (sebaiknya dirotasi).</summary>
    public async Task<string[]> TeamDissolve(string teamId, bool deleteAssets)
    {
        if (_vault == null) throw new InvalidOperationException("Vault terkunci");
        var exposed = await _vault.TeamDissolve(teamId, RequireNextcloud(), deleteAssets);
        DataChanged();
        return exposed;
    }

    /// <summary>Pesan untuk team yang aksesnya dicabut (dibubarkan / dikeluarkan) dan datanya sudah dibersihkan.</summary>
    public static string? RevokedNotice(TeamSyncReport r) => r.RevokedTeams.Length == 0 ? null
        : $"Akses ke team {string.Join(", ", r.RevokedTeams.Select(n => $"“{n}”"))} dicabut (team dibubarkan atau Anda dikeluarkan). Data team itu sudah dihapus dari perangkat ini; data pribadi Anda tetap.";

    public string SyncStatusText => Sync switch
    {
        SyncKind.Off => "Lokal saja",
        SyncKind.Idle => "Siap sync",
        SyncKind.Syncing => "Menyinkronkan…",
        SyncKind.Synced => LastSynced is { } d && DateTimeOffset.Now - d < TimeSpan.FromMinutes(1) ? "Tersinkron" : $"Sinkron {Ui.Relative(LastSynced ?? DateTimeOffset.Now)}",
        SyncKind.Failed => "Sync gagal — klik untuk ulang",
        SyncKind.NeedsPassword => "Perlu master password baru",
        _ => $"Masuk ulang {(NeedsLoginProvider is { } np ? SyncStore.NameOf(np) : SyncStore.Name)}",
    };

    // MARK: Navigasi

    public void Navigate(Section s)
    {
        Section = s;
        ActiveSessionId = null;
        CloseTerminalSidePanels();
        Raise("nav");
    }

    public void ShowHome()
    {
        ActiveSessionId = null;
        CloseTerminalSidePanels();
        Raise("nav");
    }

    private void CloseTerminalSidePanels()
    {
        ShowDictionary = false;
        if (ShowServerInfo || ServerStats != null)
        {
            ShowServerInfo = false;
            ServerStats?.Stop();
            ServerStats = null;
        }
    }

    public void Edit(Host? h) { EditingHost = h; Raise("editing"); }

    public void ToggleSelect(string id)
    {
        if (!Selection.Remove(id)) Selection.Add(id);
        Raise("selection");
    }

    public void SetSelection(IEnumerable<string> ids) { Selection.Clear(); foreach (var i in ids) Selection.Add(i); Raise("selection"); }

    // MARK: Hosts

    public Host? Save(Host host)
    {
        if (_vault == null) return null;
        try
        {
            var saved = _vault.UpsertHost(host);
            foreach (var s in Sessions.Where(s => s.Host.Id == saved.Id && s.ThemeId != saved.TerminalTheme)) s.ApplyTheme(saved.TerminalTheme);
            DataChanged();
            return saved;
        }
        catch (Exception e) { Flash(Errors.Text(e)); return null; }
    }

    public void Delete(Host host)
    {
        try { _vault?.DeleteHost(host.Id); } catch { }
        Selection.Remove(host.Id);
        if (EditingHost?.Id == host.Id) Edit(null);
        DataChanged();
    }

    public Host? HostById(string? id) => id == null ? null : Hosts.FirstOrDefault(h => h.Id == id);
    public SshKey? KeyById(string? id) => id == null ? null : Keys.FirstOrDefault(k => k.Id == id);

    // MARK: Keychain

    public SshKey GenerateKey(string label)
    {
        var k = _vault!.GenerateKey(label);
        DataChanged();
        return k;
    }

    public SshKey ImportKey(string label, string privateKey, string? passphrase)
    {
        var k = _vault!.ImportKey(label, privateKey, passphrase);
        DataChanged();
        return k;
    }

    public void RenameKey(SshKey k, string label) { try { _vault?.RenameKey(k.Id, label); } catch { } DataChanged(); }
    public void DeleteKey(SshKey k) { try { _vault?.DeleteKey(k.Id); } catch { } DataChanged(); }

    // MARK: Snippets

    public Snippet? Save(Snippet s) { try { var r = _vault?.UpsertSnippet(s); DataChanged(); return r; } catch (Exception e) { Flash(Errors.Text(e)); return null; } }
    public void Delete(Snippet s) { try { _vault?.DeleteSnippet(s.Id); } catch { } DataChanged(); }

    public void RunInActiveSession(Snippet s) => ActiveSession?.Send(s.Command + "\r");

    // MARK: Port forwarding

    public PortForward? Save(PortForward f) { try { var r = _vault?.UpsertForward(f); DataChanged(); return r; } catch (Exception e) { Flash(Errors.Text(e)); return null; } }

    public void Delete(PortForward f)
    {
        Tunnels.Stop(f.Id);
        try { _vault?.DeleteForward(f.Id); } catch { }
        DataChanged();
    }

    public void ToggleTunnel(PortForward f)
    {
        if (Tunnels.IsRunning(f.Id)) Tunnels.Stop(f.Id);
        else if (HostById(f.HostId) is { } h)
        {
            if (f.Kind != ForwardKind.Remote && ForwardCheck.LocalPortBusy(f.BindAddress, f.BindPort) is { } busy) { Flash(busy); return; }
            Tunnels.Start(f, h, KeyById(h.KeyId), HostById(h.JumpHostId));
        }
        else Flash("Host untuk aturan ini sudah tidak ada");
    }

    // MARK: Database

    public DbConnection? Save(DbConnection c) { try { var r = _vault?.UpsertDatabase(c); DataChanged(); return r; } catch (Exception e) { Flash(Errors.Text(e)); return null; } }

    public void Delete(DbConnection c)
    {
        foreach (var w in DbWorkspaces.Where(x => x.Conn.Id == c.Id).ToList())
            CloseDatabase(w);
        try { _vault?.DeleteDatabase(c.Id); } catch { }
        DataChanged();
    }

    public async Task OpenDatabase(DbConnection c, bool forceNewTab = false)
    {
        if (!forceNewTab && !string.IsNullOrEmpty(c.Id) && DbWorkspaces.FirstOrDefault(w => w.Conn.Id == c.Id) is { } existing)
        {
            ActiveDbWorkspaceId = existing.Id;
            Section = Section.Database;
            ActiveSessionId = null;
            Raise("nav");
            Raise("db");
            return;
        }
        var ws = new DbWorkspace(c);
        DbWorkspaces.Add(ws);
        ActiveDbWorkspaceId = ws.Id;
        Section = Section.Database;
        ActiveSessionId = null;
        Raise("nav");
        Raise("db");
        await ws.Connect(SshTarget(c.SshHostId));
    }

    public void ActivateDatabase(DbWorkspace? ws)
    {
        ActiveDbWorkspaceId = ws?.Id;
        Section = Section.Database;
        ActiveSessionId = null;
        Raise("db");
    }

    public void CloseDatabase(DbWorkspace? target = null)
    {
        var ws = target ?? DbWorkspace;
        if (ws == null) { ActiveDbWorkspaceId = null; Raise("db"); return; }
        var idx = DbWorkspaces.IndexOf(ws);
        ws.Dispose();
        if (idx >= 0) DbWorkspaces.RemoveAt(idx);
        if (ActiveDbWorkspaceId == ws.Id)
            ActiveDbWorkspaceId = DbWorkspaces.Count == 0 ? null : DbWorkspaces[Math.Max(0, idx - 1)].Id;
        Raise("db");
    }

    /// <summary>Target SSH dari host tersimpan (untuk tunnel database & SFTP).</summary>
    public SshTarget? SshTarget(string? id)
    {
        if (HostById(id) is not { } h) return null;
        var k = KeyById(h.KeyId);
        JumpTarget? jump = null;
        if (HostById(h.JumpHostId) is { } j && j.Id != h.Id)
        {
            var jk = KeyById(j.KeyId);
            jump = new JumpTarget(j.Hostname, j.Port, j.Username,
                j.Auth == AuthMethod.Password ? j.Password : null,
                j.Auth == AuthMethod.Key ? jk?.PrivateKey : null,
                j.Auth == AuthMethod.Key ? jk?.Passphrase : null, true, j.Proxy);
        }
        return new SshTarget(h.Hostname, h.Port, h.Username,
            h.Auth == AuthMethod.Password ? h.Password : null,
            h.Auth == AuthMethod.Key ? k?.PrivateKey : null,
            h.Auth == AuthMethod.Key ? k?.Passphrase : null, true, jump == null ? h.Proxy : null, jump);
    }

    // MARK: SFTP

    /// <summary>Folder kerja terminal berubah (OSC 7): SFTP ke host yang sama ikut pindah folder.</summary>
    public void TerminalCwdChanged(TerminalSession s)
    {
        Raise("pane"); // label menu tab ("Buka SFTP di <folder>") ikut diperbarui
        if (s.Cwd is not { } cwd || s.Id != ActiveSessionId) return;
        if (Sftp.Host?.Id == s.Host.Id && Sftp.State == SftpModel.Status.Connected && Sftp.RemotePath != cwd)
            _ = Sftp.OpenRemote(cwd);
    }

    // MARK: Transfer dari terminal (pengganti rz/sz)

    /// <summary>
    /// Pastikan SFTP tersambung ke host sesi ini (tanpa pindah halaman) dan kembalikan folder kerja terminal,
    /// atau folder home bila folder kerja belum diketahui. Null bila tidak bisa (sesi lokal/Telnet/serial, gagal connect).
    /// </summary>
    public async Task<string?> SftpFolderFor(TerminalSession s)
    {
        if (s.IsLocal) { Flash("Upload/download hanya untuk sesi SSH"); return null; }
        if (Sftp.Host?.Id != s.Host.Id || Sftp.State != SftpModel.Status.Connected)
        {
            Flash($"Menyambungkan SFTP ke {s.Title}…");
            await Sftp.Connect(s.Host, KeyById(s.Host.KeyId));
        }
        if (Sftp.State != SftpModel.Status.Connected) { Flash(Sftp.FailMessage ?? "SFTP gagal tersambung"); return null; }
        if (s.Cwd is { } cwd) return cwd;
        Flash("Folder kerja terminal belum diketahui — memakai folder home (aktifkan \"Lacak folder terminal\" di Akun → Terminal)");
        return Sftp.HomePath;
    }

    /// <summary>Unggah file/folder lokal ke folder kerja terminal.</summary>
    public async Task UploadToTerminal(TerminalSession s, IReadOnlyList<string> paths)
    {
        if (paths.Count == 0) return;
        var dir = await SftpFolderFor(s);
        if (dir == null) return;
        Sftp.Upload(paths, dir);
        Flash($"Mengunggah {paths.Count} item ke {dir}…");
    }

    private void OnTransferFinished(Transfer t)
    {
        var what = t.Direction == Transfer.Kind.Upload ? "Upload" : "Download";
        Flash(t.Status switch
        {
            Transfer.State.Done => $"{what} selesai: {t.Name}",
            Transfer.State.Cancelled => $"{what} dibatalkan: {t.Name}",
            _ => $"{what} gagal: {t.Name} — {t.Error}",
        });
    }

    /// <summary>Buka SFTP ke host sesi ini, langsung di folder kerja terminal bila diketahui.</summary>
    public async Task OpenSftpHere(TerminalSession s)
    {
        if (Sftp.Host?.Id != s.Host.Id || Sftp.State != SftpModel.Status.Connected) await OpenSftp(s.Host);
        else { Section = Section.Sftp; ActiveSessionId = null; Raise("nav"); }
        if (s.Cwd is { } cwd && Sftp.State == SftpModel.Status.Connected) await Sftp.OpenRemote(cwd);
    }

    public async Task OpenSftp(Host h)
    {
        Section = Section.Sftp;
        ActiveSessionId = null;
        Raise("nav");
        await Sftp.Connect(h, KeyById(h.KeyId));
    }

    /// <summary>
    /// Demo: buka SFTP server-tes; GOSHELL_DEMO_SFTP_LEFT=1 → panel kiri server-tes2;
    /// GOSHELL_DEMO_RELAY=&lt;nama&gt; → salin berkas/folder itu dari kiri ke kanan (uji transfer antar server).
    /// </summary>
    private async Task DemoSftp(Host test)
    {
        await OpenSftp(test);
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_SFTP_LEFT") != "1") return;
        if (Hosts.FirstOrDefault(x => x.Label == "server-tes2") is not { } h2) return;
        await Sftp.ConnectLeft(h2);
        // "<nama" = arah kanan → kiri
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO_RELAY") is not { Length: > 0 } name) return;
        var ltr = !name.StartsWith('<');
        name = name.TrimStart('<');
        if ((ltr ? Sftp.LeftItems : Sftp.RemoteItems).FirstOrDefault(i => i.Name == name) is { } item)
            Sftp.Relay(ltr, [item]);
    }

    // MARK: Logs

    /// <summary>Aktifkan audit log terenkripsi di %LOCALAPPDATA%\GoShell\audit (docs/RANCANGAN.md §8.4).</summary>
    private static void EnableAudit(Vault v)
    {
        try { v.EnableAudit(Config.AuditDir, (uint)Math.Max(0, Settings.Int(Settings.AuditRetentionMonths, (int)Config.AuditRetentionMonths))); }
        catch (Exception e)
        {
            try { File.AppendAllText(Path.Combine(Config.LocalDir, "error.log"), $"{DateTime.Now:O} audit: {Errors.Text(e)}\n"); } catch { }
        }
    }

    /// <summary>Terapkan ulang masa simpan audit log (memangkas file lama sekarang juga).</summary>
    public void ApplyAuditRetention()
    {
        if (_vault != null) EnableAudit(_vault);
    }

    /// <summary>Catat kejadian sisi app ke audit log (tidak pernah melempar exception).</summary>
    public void Audit(string kind, string target, string detail = "", bool ok = true)
    {
        if (_vault == null) return;
        PendingAudit.Drain((k, t, d, o) => { try { _vault.Audit(k, t, d, o); } catch { } });
        try { _vault.Audit(kind, target, detail, ok); } catch { }
    }

    public string? LogStart(Host h)
    {
        Audit("ssh.session.start", $"{h.Username}@{h.Hostname}:{h.Port}", h.Title());
        try { var id = _vault?.StartLog(h.Id, h.Title(), h.Address()); Reload(); Raise("logs"); return id; } catch { return null; }
    }

    public void LogEnd(string? id, int? code)
    {
        if (id == null || _vault == null) return;
        var log = Logs.FirstOrDefault(l => l.Id == id);
        Audit("ssh.session.end", log?.Address ?? id, $"{log?.HostLabel} · exit code {code?.ToString() ?? "-"}".TrimStart(' ', '·'), code is null or 0);
        try { _vault.FinishLog(id, code); } catch { }
        Reload();
        Raise("logs");
        ScheduleSync();
    }

    public void ClearLogs() { try { _vault?.ClearLogs(); } catch { } DataChanged(); }

    // MARK: Sesi

    /// <summary>Buka satu tab per host. `run` = perintah yang dikirim setelah tersambung.</summary>
    public void Connect(IEnumerable<string> ids, string? run = null)
    {
        var targets = ids.Select(HostById).OfType<Host>().ToList();
        if (targets.Count == 0) return;
        TerminalSession? first = null;
        foreach (var h in targets)
        {
            var s = new TerminalSession(h, KeyById(h.KeyId), HostById(h.JumpHostId), run, this);
            s.Changed += () => Raise("session");
            Sessions.Add(s);
            first ??= s;
        }
        ActiveSessionId = first!.Id;
        Selection.Clear();
        Raise("sessions");
        Raise("selection");
    }

    /// <summary>Buka tab terminal lokal (PowerShell / CMD / WSL).</summary>
    public void OpenLocalTerminal(LocalShell? shell = null, string? run = null)
    {
        shell ??= LocalShell.Default;
        var s = new TerminalSession(shell.AsHost(), null, null, run, this, shell);
        s.Changed += () => Raise("session");
        Sessions.Add(s);
        ActiveSessionId = s.Id;
        Raise("sessions");
    }

    public void Close(TerminalSession s)
    {
        s.Terminate();
        var idx = Sessions.IndexOf(s);
        if (idx < 0) return;
        Sessions.RemoveAt(idx);
        RemoveFromSplit(s.Id);
        if (Broadcast && Sessions.Count(x => x.State == TerminalSession.Status.Connected) < 2) Broadcast = false;
        if (ActiveSessionId == s.Id) ActiveSessionId = Sessions.Count == 0 ? null : Sessions[Math.Max(0, idx - 1)].Id;
        Raise("sessions");
    }

    public void Activate(TerminalSession s) { ActiveSessionId = s.Id; Raise("sessions"); s.Focus(); }

    // MARK: Split pane

    /// <summary>Sesi yang ditampilkan bersama (maks. 4). Tampil sebagai split bila sesi aktif termasuk di dalamnya.</summary>
    public List<Guid> SplitIds { get; } = [];
    /// <summary>true = berdampingan (kiri-kanan), false = atas-bawah. Berlaku untuk 2 panel; 3–4 panel = grid 2×2.</summary>
    public bool SplitSideBySide { get; private set; } = true;
    public const int MaxPanes = 4;

    public bool InSplit(TerminalSession s) => SplitIds.Contains(s.Id);

    /// <summary>Sesi yang sedang tampil sebagai panel (urut sesuai tab), atau kosong bila tidak sedang split.</summary>
    public List<TerminalSession> VisiblePanes =>
        ActiveSessionId is { } aid && SplitIds.Contains(aid) && SplitIds.Count >= 2
            ? Sessions.Where(s => SplitIds.Contains(s.Id)).ToList()
            : [];

    /// <summary>Tampilkan <paramref name="other"/> di samping <paramref name="s"/>.</summary>
    public void SplitWith(TerminalSession s, TerminalSession other)
    {
        if (s.Id == other.Id) return;
        // Mulai grup baru bila s belum ada di grup yang sedang ada
        if (!SplitIds.Contains(s.Id)) { SplitIds.Clear(); SplitIds.Add(s.Id); }
        if (!SplitIds.Contains(other.Id))
        {
            if (SplitIds.Count >= MaxPanes) { Flash($"Maksimal {MaxPanes} panel"); return; }
            SplitIds.Add(other.Id);
        }
        ActiveSessionId = s.Id;
        Raise("sessions");
        s.Focus();
    }

    public void RemoveFromSplit(Guid id)
    {
        if (!SplitIds.Remove(id)) return;
        if (SplitIds.Count < 2) SplitIds.Clear();
    }

    public void Unsplit(TerminalSession s)
    {
        RemoveFromSplit(s.Id);
        Raise("sessions");
    }

    public void ClearSplit() { SplitIds.Clear(); Raise("sessions"); }

    public void ToggleSplitOrientation() { SplitSideBySide = !SplitSideBySide; Raise("sessions"); }

    // MARK: Broadcast (multi-exec)

    /// <summary>Ketikan di terminal aktif ikut dikirim ke <see cref="BroadcastTargets"/>.</summary>
    public bool Broadcast { get; private set; }

    /// <summary>Target broadcast: panel lain dalam split bila sedang split, selain itu semua sesi lain yang tersambung.</summary>
    public List<TerminalSession> BroadcastTargets(TerminalSession from)
    {
        var panes = VisiblePanes;
        var pool = panes.Count >= 2 ? panes : Sessions.Where(s => s.State == TerminalSession.Status.Connected).ToList();
        return pool.Where(s => s.Id != from.Id).ToList();
    }

    public async Task ToggleBroadcast()
    {
        if (Broadcast)
        {
            Broadcast = false;
            Audit("terminal.broadcast", "", "mati");
            Raise("sessions");
            return;
        }
        if (ActiveSession is not { } from) return;
        var targets = BroadcastTargets(from);
        if (targets.Count == 0) { Flash("Tidak ada terminal lain yang tersambung untuk broadcast"); return; }
        var names = string.Join(", ", targets.Select(t => t.Title));
        if (!await Ui.Confirm("Aktifkan broadcast?",
                $"Semua yang kamu ketik di terminal aktif juga dikirim ke {targets.Count} terminal lain:\n{names}\n\nPerintah yang salah akan langsung berlaku di semua server tersebut.",
                "Aktifkan", false)) return;
        Broadcast = true;
        Audit("terminal.broadcast", from.Title, $"aktif → {names}");
        Raise("sessions");
    }

    // MARK: Konfirmasi auto-isi sudo (digabung untuk broadcast)

    private readonly List<(TerminalSession Session, string Reason)> _sudoAsks = [];
    private bool _sudoAskScheduled;
    private bool _sudoDialogOpen;

    /// <summary>
    /// Panel yang prompt sudo-nya tidak bisa dipastikan milik server panel itu (ssh bersarang / prompt tak dikenal)
    /// meminta konfirmasi. Permintaan dari beberapa panel (broadcast) dalam ~1 detik digabung jadi satu dialog;
    /// permintaan yang datang saat dialog terbuka ditampilkan setelah dialog itu ditutup.
    /// </summary>
    public void RequestSudoConfirm(TerminalSession s, string reason)
    {
        if (_sudoAsks.Any(a => a.Session == s)) return;
        _sudoAsks.Add((s, reason));
        ScheduleSudoConfirm(1000);
    }

    private void ScheduleSudoConfirm(int delayMs)
    {
        if (_sudoAskScheduled || _sudoDialogOpen) return;
        _sudoAskScheduled = true;
        _ = Task.Delay(delayMs).ContinueWith(_ => _dq.TryEnqueue(() => _ = ShowSudoConfirm()));
    }

    private async Task ShowSudoConfirm()
    {
        _sudoAskScheduled = false;
        // Permintaan yang kedaluwarsa / sudah dijawab dengan mengetik sendiri dibuang
        _sudoAsks.RemoveAll(a => !a.Session.SudoAwaitingConfirm);
        if (_sudoAsks.Count == 0 || _sudoDialogOpen) return;
        var asks = _sudoAsks.ToList();
        var boxes = new List<(TerminalSession S, Microsoft.UI.Xaml.Controls.CheckBox Box)>();
        var col = Ui.Col(8, Ui.Secondary("Server berikut meminta password sudo, tetapi GoShell tidak bisa memastikan prompt-nya " +
                                          "berasal dari server panel itu sendiri. Isi hanya bila kamu yakin.", 12.5, true));
        foreach (var (s, reason) in asks)
        {
            var cb = new Microsoft.UI.Xaml.Controls.CheckBox
            {
                IsChecked = false,
                Content = Ui.Col(1, Ui.Text($"Isi password {s.Host.Title()} ({s.Host.Username}@{s.Host.Hostname})", 13), Ui.Secondary(reason, 11, true)),
            };
            boxes.Add((s, cb));
            col.Children.Add(cb);
        }
        col.Children.Add(Ui.Secondary($"Dialog ini tertutup sendiri setelah {(int)SudoGuard.ConfirmTimeout.TotalSeconds} detik. " +
                                      "Password dikirim hanya bila prompt sudo masih menunggu.", 11, true));
        var d = Ui.Dialog(asks.Count == 1 ? "Isi password sudo?" : $"Isi password sudo untuk {asks.Count} server?", col.With(c => c.Width = 460), "Isi yang dicentang", "Lewati");
        Microsoft.UI.Xaml.Controls.ContentDialogResult res;
        _sudoDialogOpen = true;
        try
        {
            // Jangan biarkan dialog menggantung: setelah batas waktu, tutup (= Lewati)
            _ = Task.Delay(SudoGuard.ConfirmTimeout).ContinueWith(_ => _dq.TryEnqueue(() => { try { d.Hide(); } catch { } }));
            res = await d.ShowAsync();
        }
        catch (Exception)
        {
            // WinUI hanya mengizinkan satu ContentDialog terbuka (mis. sedang ada prompt password SSH): coba lagi nanti
            _sudoDialogOpen = false;
            ScheduleSudoConfirm(1500);
            return;
        }
        _sudoDialogOpen = false;
        var ok = res == Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary;
        foreach (var (s, cb) in boxes)
        {
            _sudoAsks.RemoveAll(a => a.Session == s);
            s.ConfirmSudoFill(ok && cb.IsChecked == true);
        }
        if (_sudoAsks.Count > 0) ScheduleSudoConfirm(300);
    }

    /// <summary>Dipanggil saat pengguna mengklik/mengetik di sebuah panel: jadikan panel aktif tanpa keluar dari split.</summary>
    public void PaneFocused(TerminalSession s)
    {
        if (ActiveSessionId == s.Id || !InSplit(s)) return;
        ActiveSessionId = s.Id;
        Raise("pane");
    }

    public TerminalSession? ActiveSession => Sessions.FirstOrDefault(s => s.Id == ActiveSessionId);

    public void CloseActive() { if (ActiveSession is { } s) Close(s); }

    public void FocusTab(int n)
    {
        if (n == 0) { ShowHome(); return; }
        if (n >= 1 && n <= Sessions.Count) Activate(Sessions[n - 1]);
    }

    public void CycleTab(int dir)
    {
        if (Sessions.Count == 0) return;
        var i = Sessions.FindIndex(s => s.Id == ActiveSessionId);
        var next = i < 0 ? 0 : (i + dir + Sessions.Count) % Sessions.Count;
        Activate(Sessions[next]);
    }

    public void SessionStatusChanged()
    {
        Raise("sessions");
        // ssh.exe menulis host baru yang diterima pengguna ke berkas known_hosts GoShell: bawa ke vault
        SyncKnownHostsFile();
        foreach (var s in Sessions.Where(s => !s.IsLocal && s.State == TerminalSession.Status.Connected)) MaybeDetectOs(s.Host.Id);
    }

    private readonly HashSet<string> _osChecked = [];

    /// <summary>
    /// Setelah terminal tersambung: ambil versi OS server (koneksi SSH terpisah lewat core, kredensial host yang
    /// sama, sekali per host per sesi app) lalu jadikan tag otomatis — mis. "Ubuntu 24.04" — untuk pengelompokan.
    /// Gagal (mis. login butuh OTP / password tidak tersimpan) = diam saja.
    /// </summary>
    private void MaybeDetectOs(string hostId)
    {
        if (!Settings.Bool(Settings.AutoOsTag, true) || !_osChecked.Add(hostId)) return;
        if (SshTarget(hostId) is not { } target) return;
        _ = Task.Run(async () =>
        {
            await Task.Delay(4000);
            try
            {
                var m = await ServerMonitor.Connect(target);
                try
                {
                    var info = await m.Info();
                    _dq.TryEnqueue(() => ApplyOs(hostId, info.Os));
                }
                finally { await m.Close(); }
            }
            catch { }
        });
    }

    private void ApplyOs(string hostId, string os)
    {
        os = os.Trim();
        if (HostById(hostId) is not { } h || os.Length == 0 || os.Length > 120) return;
        if (IsMemberTeamRecord(h.TeamId)) return;
        var oldTag = HostIcons.OsTag(h.Os);
        var newTag = HostIcons.OsTag(os);
        var tags = h.Tags.Where(t => oldTag == null || !t.Equals(oldTag, StringComparison.OrdinalIgnoreCase)).ToList();
        if (newTag != null && !tags.Contains(newTag, StringComparer.OrdinalIgnoreCase)) tags.Add(newTag);
        if (h.Os == os && tags.SequenceEqual(h.Tags)) return;
        if (Save(h with { Os = os, Tags = [.. tags] }) != null) Audit("host.os", h.Title(), os);
    }

    /// <summary>Sesi terminal yang masih terbuka (menyambung / tersambung) untuk host ini.</summary>
    public List<TerminalSession> OpenSessions(string hostId) =>
        Sessions.Where(s => !s.IsLocal && s.Host.Id == hostId && s.State != TerminalSession.Status.Disconnected).ToList();

    /// <summary>Pintasan Ctrl+Shift+B dari terminal: ShellPage menciutkan/melebarkan menu kiri.</summary>
    public event Action? SidebarToggleRequested;

    public void HandleTerminalShortcut(string k)
    {
        switch (k)
        {
            case "nextTab": CycleTab(1); break;
            case "prevTab": CycleTab(-1); break;
            case "close": CloseActive(); break;
            case "lock": Lock(); break;
            case "sidebar": SidebarToggleRequested?.Invoke(); break;
            case "dictionary": ToggleDictionary(); break;
            default:
                if (k.StartsWith("tab") && int.TryParse(k[3..], out var n)) FocusTab(n);
                break;
        }
    }

    public void PushAutocompleteConfig() { foreach (var s in Sessions) s.PushConfig(); }

    public int OnlineCount => Sessions.Where(s => s.State == TerminalSession.Status.Connected).Select(s => s.Host.Id).Distinct().Count();

    public void Flash(string message)
    {
        Toast = message;
        Raise("toast");
        _ = Task.Delay(2600).ContinueWith(_ => _dq.TryEnqueue(() => { if (Toast == message) { Toast = null; Raise("toast"); } }));
    }
}
