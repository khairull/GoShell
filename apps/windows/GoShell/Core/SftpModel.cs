using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Dispatching;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>Satu file / folder di panel lokal atau server.</summary>
internal sealed record FileItem(string Name, string Path, bool IsDir, ulong Size, DateTimeOffset? Modified, uint Permissions);

/// <summary>Satu transfer (upload / download).</summary>
internal sealed class Transfer
{
    public enum Kind { Upload, Download, Relay }
    public enum State { Running, Done, Failed, Cancelled }
    public Guid Id { get; } = Guid.NewGuid();
    public Kind Direction { get; init; }
    public string Name { get; init; } = "";
    /// <summary>Untuk transfer antar server: "server A → server B".</summary>
    public string Route { get; init; } = "";
    public ulong Done { get; set; }
    public ulong Total { get; set; }
    public string CurrentFile { get; set; } = "";
    public State Status { get; set; } = State.Running;
    public string? Error { get; set; }
    public double Fraction => Total == 0 ? (Status == State.Done ? 1 : 0) : Math.Min(1, (double)Done / Total);
}

/// <summary>Jembatan progress dari core (thread Rust) ke UI, dengan throttle ±15 fps.</summary>
internal sealed class ProgressBridge(Transfer t, DispatcherQueue dq, Action changed) : TransferProgress
{
    private volatile bool _cancelled;
    private DateTime _last = DateTime.MinValue;
    private readonly object _lock = new();

    public void Cancel() => _cancelled = true;
    public bool IsCancelled() => _cancelled;

    public void OnProgress(ulong done, ulong total, string currentFile)
    {
        lock (_lock)
        {
            var now = DateTime.UtcNow;
            if ((now - _last).TotalMilliseconds < 66 && done != total) return;
            _last = now;
        }
        dq.TryEnqueue(() => { t.Done = done; t.Total = total; t.CurrentFile = currentFile; changed(); });
    }
}

/// <summary>Model SFTP dua panel (lokal & server) — padanan SftpModel.swift.</summary>
internal sealed class SftpModel
{
    public enum Status { Idle, Connecting, Connected, Failed }

    private readonly AppModel _model;
    private SftpClient? _client;
    private readonly Dictionary<Guid, ProgressBridge> _bridges = [];
    private readonly DispatcherQueue _dq;

    public Host? Host { get; private set; }
    public Status State { get; private set; } = Status.Idle;
    public string? FailMessage { get; private set; }
    public string RemotePath { get; private set; } = "";
    /// <summary>Folder home di server (diisi saat connect).</summary>
    public string HomePath { get; private set; } = "/";
    /// <summary>Transfer selesai / gagal / dibatalkan (untuk notifikasi dari luar halaman SFTP).</summary>
    public event Action<Transfer>? Finished;
    public List<FileItem> RemoteItems { get; private set; } = [];
    public bool RemoteLoading { get; private set; }
    public string LocalPath { get; private set; } = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
    public List<FileItem> LocalItems { get; private set; } = [];
    public bool ShowHidden { get; private set; }
    public List<Transfer> Transfers { get; } = [];
    public string? Error { get; private set; }

    public sealed record WatchedFile(string LocalPath, string RemoteDir, string RemotePath, string FileName);
    private readonly List<(WatchedFile Info, FileSystemWatcher Watcher, System.Threading.CancellationTokenSource? Debounce)> _watches = [];
    public IReadOnlyList<WatchedFile> ActiveWatches => _watches.Select(w => w.Info).ToList();

    public SftpModel(AppModel model)
    {
        _model = model;
        _dq = DispatcherQueue.GetForCurrentThread();
        ReloadLocal();
    }

    private void Raise() => _model.Raise("sftp");
    private void RaiseTransfers() => _model.Raise("transfers");

    public async Task Connect(Host host, SshKey? key)
    {
        await Disconnect();
        Host = host;
        State = Status.Connecting;
        Raise();
        // Target lengkap (termasuk jump host) dari host tersimpan
        var target = _model.SshTarget(host.Id) ?? new SshTarget(host.Hostname, host.Port, host.Username,
            host.Auth == AuthMethod.Password ? host.Password : null,
            host.Auth == AuthMethod.Key ? key?.PrivateKey : null,
            host.Auth == AuthMethod.Key ? key?.Passphrase : null, true, host.Proxy, null);
        try
        {
            var c = await HostKeys.Connect("SFTP", () => SftpClient.Connect(target));
            _client = c;
            var home = await c.Home();
            HomePath = home;
            State = Status.Connected;
            Raise();
            await OpenRemote(home);
        }
        catch (Exception e)
        {
            State = Status.Failed;
            FailMessage = Errors.Text(e);
            Raise();
        }
    }

    public async Task Disconnect()
    {
        StopAllWatches();
        foreach (var b in _bridges.Values) b.Cancel();
        if (_client is { } c) { try { await c.Close(); } catch { } }
        _client = null;
        RemoteItems = [];
        RemotePath = "";
        State = Status.Idle;
        Host = null;
        Raise();
    }

    // MARK: Server

    public async Task OpenRemote(string path)
    {
        if (_client == null) return;
        RemoteLoading = true; Raise();
        try
        {
            var entries = await _client.List(path);
            RemotePath = path;
            RemoteItems = entries.Where(e => ShowHidden || !e.Name.StartsWith('.'))
                .Select(e => new FileItem(e.Name, e.Path, e.IsDir, e.Size, e.Modified > 0 ? DateTimeOffset.FromUnixTimeSeconds(e.Modified) : null, e.Permissions))
                .OrderBy(e => !e.IsDir).ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase).ToList();
        }
        catch (Exception e) { FlashError(e); }
        RemoteLoading = false;
        Raise();
    }

    public Task RefreshRemote() => OpenRemote(RemotePath);

    public Task RemoteUp()
    {
        if (RemotePath == "/" || RemotePath == "") return Task.CompletedTask;
        var i = RemotePath.TrimEnd('/').LastIndexOf('/');
        return OpenRemote(i <= 0 ? "/" : RemotePath[..i]);
    }

    public async Task RemoteHome()
    {
        if (_client == null) return;
        try { await OpenRemote(await _client.Home()); } catch { }
    }

    public async Task MkdirRemote(string name)
    {
        if (_client == null || name.Length == 0) return;
        try { await _client.Mkdir(Join(RemotePath, name)); await RefreshRemote(); } catch (Exception e) { FlashError(e); }
    }

    public async Task RenameRemote(FileItem item, string name)
    {
        if (_client == null || name.Length == 0 || name == item.Name) return;
        try { await _client.Rename(item.Path, Join(RemotePath, name)); await RefreshRemote(); } catch (Exception e) { FlashError(e); }
    }

    public async Task ChmodRemote(FileItem item, uint mode)
    {
        if (_client == null) return;
        try { await _client.Chmod(item.Path, mode); await RefreshRemote(); } catch (Exception e) { FlashError(e); }
    }

    public async Task MoveRemote(IEnumerable<string> paths, string dir)
    {
        if (_client == null) return;
        foreach (var p in paths)
        {
            try { await _client.Rename(p, Join(dir, p.TrimEnd('/').Split('/').Last())); } catch (Exception e) { FlashError(e); }
        }
        await RefreshRemote();
    }

    public async Task DeleteRemote(IEnumerable<FileItem> items)
    {
        if (_client == null) return;
        foreach (var i in items)
        {
            try { await _client.Remove(i.Path); } catch (Exception e) { FlashError(e); }
        }
        await RefreshRemote();
    }

    // MARK: Lokal

    public void ReloadLocal()
    {
        var items = new List<FileItem>();
        try
        {
            var dir = new DirectoryInfo(LocalPath);
            foreach (var e in dir.EnumerateFileSystemInfos())
            {
                var hidden = e.Attributes.HasFlag(FileAttributes.Hidden) || e.Attributes.HasFlag(FileAttributes.System) || e.Name.StartsWith('.');
                if (hidden && !ShowHidden) continue;
                var isDir = e is DirectoryInfo;
                items.Add(new FileItem(e.Name, e.FullName, isDir, isDir ? 0 : (ulong)((FileInfo)e).Length, e.LastWriteTime, 0));
            }
        }
        catch (Exception ex) { FlashError(ex); }
        LocalItems = items.OrderBy(e => !e.IsDir).ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase).ToList();
        Raise();
    }

    public void OpenLocal(string path) { LocalPath = path; ReloadLocal(); }

    public void LocalUp()
    {
        var parent = Directory.GetParent(LocalPath);
        if (parent != null) OpenLocal(parent.FullName);
    }

    public void SetShowHidden(bool on)
    {
        ShowHidden = on;
        ReloadLocal();
        _ = RefreshRemote();
        if (LeftConnected) _ = RefreshLeft();
    }

    public void MkdirLocal(string name)
    {
        try { Directory.CreateDirectory(System.IO.Path.Combine(LocalPath, name)); } catch (Exception e) { FlashError(e); }
        ReloadLocal();
    }

    public void DeleteLocal(IEnumerable<FileItem> items)
    {
        foreach (var i in items)
        {
            try { if (i.IsDir) Directory.Delete(i.Path, true); else File.Delete(i.Path); } catch (Exception e) { FlashError(e); }
        }
        ReloadLocal();
    }

    public void RenameLocal(FileItem item, string name)
    {
        if (name.Length == 0 || name == item.Name) return;
        var dest = System.IO.Path.Combine(System.IO.Path.GetDirectoryName(item.Path)!, name);
        try { if (item.IsDir) Directory.Move(item.Path, dest); else File.Move(item.Path, dest); } catch (Exception e) { FlashError(e); }
        ReloadLocal();
    }

    // MARK: Transfer

    public bool Connected => _client != null;

    public void Upload(IEnumerable<string> paths, string? into = null)
    {
        if (_client == null) return;
        var client = _client;
        var dir = into ?? RemotePath;
        foreach (var p in paths)
        {
            var t = new Transfer { Direction = Transfer.Kind.Upload, Name = System.IO.Path.GetFileName(p.TrimEnd('\\')) };
            Start(t, b => client.Upload(p, dir, b), async () => { if (RemotePath == dir) await RefreshRemote(); });
        }
    }

    public void Download(IEnumerable<FileItem> items, string? into = null)
    {
        if (_client == null) return;
        var client = _client;
        var dir = into ?? LocalPath;
        foreach (var i in items)
        {
            var t = new Transfer { Direction = Transfer.Kind.Download, Name = i.Name };
            Start(t, b => client.Download(i.Path, dir, b), () => { if (LocalPath == dir) ReloadLocal(); return Task.CompletedTask; });
        }
    }

    /// <summary>Nama berkas/folder yang sudah ada di folder server (kanan, atau kiri bila <paramref name="left"/>).</summary>
    public async Task<HashSet<string>> ExistingNamesAsync(bool left, string dir)
    {
        var c = left ? _leftClient : _client;
        if (c == null) return [];
        try { return (await c.List(dir)).Select(e => e.Name).ToHashSet(StringComparer.Ordinal); }
        catch (Exception) { return []; } // daftar gagal dibaca: unggahan tetap aman karena file lama baru diganti setelah lengkap
    }

    /// <summary>Info terkini satu berkas di server kanan (null bila tidak ada / gagal dibaca).</summary>
    public async Task<FileItem?> StatRemoteAsync(string path)
    {
        if (_client == null) return null;
        var idx = path.TrimEnd('/').LastIndexOf('/');
        var dir = idx > 0 ? path[..idx] : "/";
        var name = path[(idx + 1)..];
        try
        {
            var e = (await _client.List(dir)).FirstOrDefault(x => x.Name == name);
            return e == null ? null : new FileItem(e.Name, e.Path, e.IsDir, e.Size, e.Modified > 0 ? DateTimeOffset.FromUnixTimeSeconds(e.Modified) : null, e.Permissions);
        }
        catch (Exception) { return null; }
    }

    public void Cancel(Transfer t) { if (_bridges.TryGetValue(t.Id, out var b)) b.Cancel(); }

    public void ClearFinished()
    {
        Transfers.RemoveAll(t => t.Status != Transfer.State.Running);
        RaiseTransfers();
    }

    // MARK: Panel kiri sebagai server (transfer antar server)

    /// <summary>Host di panel kiri; null = panel kiri menampilkan PC ini.</summary>
    public Host? LeftHost { get; private set; }
    public Status LeftState { get; private set; } = Status.Idle;
    public string? LeftFailMessage { get; private set; }
    public string LeftPath { get; private set; } = "";
    public string LeftHomePath { get; private set; } = "/";
    public List<FileItem> LeftItems { get; private set; } = [];
    public bool LeftLoading { get; private set; }
    private SftpClient? _leftClient;
    public bool LeftIsRemote => LeftHost != null;
    public bool LeftConnected => _leftClient != null;

    private SshTarget TargetFor(Host host)
    {
        var key = _model.KeyById(host.KeyId);
        return _model.SshTarget(host.Id) ?? new SshTarget(host.Hostname, host.Port, host.Username,
            host.Auth == AuthMethod.Password ? host.Password : null,
            host.Auth == AuthMethod.Key ? key?.PrivateKey : null,
            host.Auth == AuthMethod.Key ? key?.Passphrase : null, true, host.Proxy, null);
    }

    /// <summary>Panel kiri menjadi server lain (sesi SFTP kedua). null = kembali ke PC ini.</summary>
    public async Task ConnectLeft(Host? host)
    {
        await DisconnectLeft();
        if (host == null) { Raise(); return; }
        LeftHost = host;
        LeftState = Status.Connecting;
        Raise();
        try
        {
            var target = TargetFor(host);
            var c = await HostKeys.Connect("SFTP", () => SftpClient.Connect(target));
            _leftClient = c;
            LeftHomePath = await c.Home();
            LeftState = Status.Connected;
            Raise();
            await OpenLeft(LeftHomePath);
        }
        catch (Exception e)
        {
            LeftState = Status.Failed;
            LeftFailMessage = Errors.Text(e);
            Raise();
        }
    }

    public async Task DisconnectLeft()
    {
        if (_leftClient is { } c) { try { await c.Close(); } catch { } }
        _leftClient = null;
        LeftHost = null;
        LeftState = Status.Idle;
        LeftFailMessage = null;
        LeftItems = [];
        LeftPath = "";
        Raise();
    }

    /// <summary>Tutup kedua sesi (mis. saat vault dikunci).</summary>
    public async Task DisconnectAll()
    {
        await DisconnectLeft();
        await Disconnect();
    }

    public async Task OpenLeft(string path)
    {
        if (_leftClient == null) return;
        LeftLoading = true; Raise();
        try
        {
            var entries = await _leftClient.List(path);
            LeftPath = path;
            LeftItems = entries.Where(e => ShowHidden || !e.Name.StartsWith('.'))
                .Select(e => new FileItem(e.Name, e.Path, e.IsDir, e.Size, e.Modified > 0 ? DateTimeOffset.FromUnixTimeSeconds(e.Modified) : null, e.Permissions))
                .OrderBy(e => !e.IsDir).ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase).ToList();
        }
        catch (Exception e) { FlashError(e); }
        LeftLoading = false;
        Raise();
    }

    public Task RefreshLeft() => OpenLeft(LeftPath);

    public Task LeftRemoteUp()
    {
        if (LeftPath == "/" || LeftPath == "") return Task.CompletedTask;
        var i = LeftPath.TrimEnd('/').LastIndexOf('/');
        return OpenLeft(i <= 0 ? "/" : LeftPath[..i]);
    }

    public Task LeftRemoteHome() => OpenLeft(LeftHomePath);

    public async Task MkdirLeft(string name)
    {
        if (_leftClient == null || name.Length == 0) return;
        try { await _leftClient.Mkdir(Join(LeftPath, name)); await RefreshLeft(); } catch (Exception e) { FlashError(e); }
    }

    public async Task RenameLeft(FileItem item, string name)
    {
        if (_leftClient == null || name.Length == 0 || name == item.Name) return;
        try { await _leftClient.Rename(item.Path, Join(LeftPath, name)); await RefreshLeft(); } catch (Exception e) { FlashError(e); }
    }

    public async Task ChmodLeft(FileItem item, uint mode)
    {
        if (_leftClient == null) return;
        try { await _leftClient.Chmod(item.Path, mode); await RefreshLeft(); } catch (Exception e) { FlashError(e); }
    }

    public async Task DeleteLeft(IEnumerable<FileItem> items)
    {
        if (_leftClient == null) return;
        foreach (var i in items)
        {
            try { await _leftClient.Remove(i.Path); } catch (Exception e) { FlashError(e); }
        }
        await RefreshLeft();
    }

    /// <summary>Unggah file dari PC (mis. seret dari File Explorer) ke folder panel kiri yang berupa server.</summary>
    public void UploadLeft(IEnumerable<string> paths)
    {
        if (_leftClient == null) return;
        var client = _leftClient;
        var dir = LeftPath;
        foreach (var p in paths)
        {
            var t = new Transfer { Direction = Transfer.Kind.Upload, Name = System.IO.Path.GetFileName(p.TrimEnd('\\')), Route = $"PC ini → {LeftHost?.Title()}" };
            Start(t, b => client.Upload(p, dir, b), async () => { if (LeftPath == dir) await RefreshLeft(); });
        }
    }

    /// <summary>Progress dua tahap (unduh lalu unggah) digabung menjadi satu bilah 0–100%.</summary>
    private sealed class PhaseProgress(ProgressBridge bridge, int phase) : TransferProgress
    {
        public bool IsCancelled() => bridge.IsCancelled();
        public void OnProgress(ulong done, ulong total, string currentFile) =>
            bridge.OnProgress(phase == 0 ? done : total + done, total * 2, (phase == 0 ? "Mengambil: " : "Mengirim: ") + currentFile);
    }

    private static string RelayRoot => System.IO.Path.Combine(Config.LocalDir, "sftp-relay");

    /// <summary>
    /// Salin antar server (kiri ↔ kanan). Data lewat PC ini: diunduh ke folder sementara pribadi (%LOCALAPPDATA%\GoShell),
    /// lalu diunggah ke tujuan, dan folder sementara langsung dihapus — kredensial server tidak pernah dikirim ke server lain.
    /// </summary>
    public void Relay(bool leftToRight, IEnumerable<FileItem> items, string? into = null)
    {
        var src = leftToRight ? _leftClient : _client;
        var dst = leftToRight ? _client : _leftClient;
        if (src == null || dst == null) return;
        var dir = into ?? (leftToRight ? RemotePath : LeftPath);
        var route = $"{(leftToRight ? LeftHost : Host)?.Title()} → {(leftToRight ? Host : LeftHost)?.Title()}";
        foreach (var item in items)
        {
            var t = new Transfer { Direction = Transfer.Kind.Relay, Name = item.Name, Route = route };
            Start(t, async b =>
            {
                var tmp = System.IO.Path.Combine(RelayRoot, Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(tmp);
                try
                {
                    await src.Download(item.Path, tmp, new PhaseProgress(b, 0));
                    if (b.IsCancelled()) throw new CoreException.Cancelled();
                    await dst.Upload(System.IO.Path.Combine(tmp, item.Name), dir, new PhaseProgress(b, 1));
                }
                finally
                {
                    try { Directory.Delete(tmp, true); } catch { }
                }
            }, async () =>
            {
                if (leftToRight && RemotePath == dir) await RefreshRemote();
                if (!leftToRight && LeftPath == dir) await RefreshLeft();
            });
        }
    }

    // MARK: Editor bawaan & "Buka dengan…" (auto-upload saat simpan)

    private sealed class NullProgress : TransferProgress
    {
        public bool IsCancelled() => false;
        public void OnProgress(ulong done, ulong total, string currentFile) { }
    }

    private static string RemoteParentDir(string remotePath)
    {
        var i = remotePath.TrimEnd('/').LastIndexOf('/');
        return i <= 0 ? "/" : remotePath[..i];
    }

    /// <summary>Unduh satu file remote ke folder sementara khusus edit; kembalikan path file lokalnya.</summary>
    public async Task<string> DownloadForEditAsync(FileItem item)
    {
        if (_client == null) throw new InvalidOperationException("SFTP belum tersambung");
        var tempDir = System.IO.Path.Combine(Config.LocalDir, "sftp-edit", Guid.NewGuid().ToString("N")[..10]);
        Directory.CreateDirectory(tempDir);
        await _client.Download(item.Path, tempDir, new NullProgress());
        var localFile = System.IO.Path.Combine(tempDir, item.Name);
        if (!File.Exists(localFile)) throw new FileNotFoundException("File gagal diunduh untuk diedit", localFile);
        return localFile;
    }

    /// <summary>Unggah ulang satu file lokal ke folder remote asalnya (menggantikan file di server).</summary>
    public async Task UploadEditedFileAsync(string localPath, string remoteDir)
    {
        if (_client == null) throw new InvalidOperationException("SFTP belum tersambung");
        await _client.Upload(localPath, remoteDir, new NullProgress());
        if (RemotePath == remoteDir) await RefreshRemote();
    }

    /// <summary>Unduh file remote, buka dengan aplikasi eksternal (atau dialog "Open With"), lalu pantau perubahan untuk auto-upload.</summary>
    public async Task OpenExternalWithAutoUploadAsync(FileItem item, bool openWithDialog)
    {
        var localFile = await DownloadForEditAsync(item);
        var remoteDir = RemoteParentDir(item.Path);
        var dir = System.IO.Path.GetDirectoryName(localFile)!;
        var watcher = new FileSystemWatcher(dir, item.Name)
        {
            NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size | NotifyFilters.FileName,
            EnableRaisingEvents = true,
        };
        var info = new WatchedFile(localFile, remoteDir, item.Path, item.Name);
        System.Threading.CancellationTokenSource? debounce = null;
        void OnChanged(object? _, FileSystemEventArgs __)
        {
            debounce?.Cancel();
            var cts = debounce = new System.Threading.CancellationTokenSource();
            _ = Task.Delay(600, cts.Token).ContinueWith(async t =>
            {
                if (t.IsCanceled || _client == null) return;
                try
                {
                    await UploadEditedFileAsync(localFile, remoteDir);
                    _dq.TryEnqueue(() => _model.Flash($"SFTP: “{item.Name}” otomatis diunggah ke server"));
                }
                catch (Exception ex)
                {
                    _dq.TryEnqueue(() => _model.Flash($"SFTP gagal auto-upload “{item.Name}”: {Errors.Text(ex)}"));
                }
            });
        }
        watcher.Changed += OnChanged;
        watcher.Created += OnChanged;
        watcher.Renamed += (s, e) => OnChanged(s, e);
        _watches.Add((info, watcher, debounce));
        Raise();

        try
        {
            var ext = System.IO.Path.GetExtension(localFile).ToLowerInvariant();
            var isExecutable = DangerousExtensions.Contains(ext);
            if (openWithDialog || isExecutable)
            {
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("rundll32.exe", $"shell32.dll,OpenAs_RunDLL \"{localFile}\"") { UseShellExecute = true });
                _model.Flash(isExecutable && !openWithDialog
                    ? $"File “{item.Name}” berpotensi dapat dieksekusi ({ext}) — dialihkan ke dialog 'Buka dengan…' demi keamanan"
                    : $"Membuka “{item.Name}” — perubahan akan otomatis diunggah saat disimpan");
            }
            else
            {
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(localFile) { UseShellExecute = true });
                _model.Flash($"Membuka “{item.Name}” — perubahan akan otomatis diunggah saat disimpan");
            }
        }
        catch (Exception ex)
        {
            StopWatch(localFile);
            throw new Exception($"Gagal membuka aplikasi eksternal: {ex.Message}");
        }
    }

    private static readonly HashSet<string> DangerousExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".exe", ".msi", ".msp", ".bat", ".cmd", ".ps1", ".psm1", ".vbs", ".vbe", ".js", ".jse",
        ".wsf", ".wsh", ".scr", ".com", ".pif", ".hta", ".cpl", ".msc", ".jar", ".reg", ".lnk", ".url",
    };

    public static void CleanupStaleEditTemp()
    {
        try
        {
            var root = System.IO.Path.Combine(Config.LocalDir, "sftp-edit");
            if (Directory.Exists(root)) Directory.Delete(root, true);
            // Sisa folder sementara transfer antar server (mis. app ditutup di tengah transfer)
            if (Directory.Exists(RelayRoot)) Directory.Delete(RelayRoot, true);
        }
        catch { }
    }

    public void StopWatch(string localPath)
    {
        var idx = _watches.FindIndex(w => w.Info.LocalPath == localPath);
        if (idx < 0) return;
        var w = _watches[idx];
        _watches.RemoveAt(idx);
        try { w.Debounce?.Cancel(); w.Watcher.Dispose(); } catch { }
        try { Directory.Delete(System.IO.Path.GetDirectoryName(localPath)!, true); } catch { }
        Raise();
    }

    public void StopAllWatches()
    {
        foreach (var w in _watches.ToList()) StopWatch(w.Info.LocalPath);
    }

    private void Start(Transfer t, Func<ProgressBridge, Task> work, Func<Task> onDone)
    {
        var bridge = new ProgressBridge(t, _dq, RaiseTransfers);
        _bridges[t.Id] = bridge;
        Transfers.Insert(0, t);
        RaiseTransfers();
        _ = Run();
        async Task Run()
        {
            try
            {
                await work(bridge);
                t.Status = Transfer.State.Done;
                if (t.Total > 0) t.Done = t.Total;
            }
            catch (CoreException.Cancelled) { t.Status = Transfer.State.Cancelled; }
            catch (Exception e) { t.Status = Transfer.State.Failed; t.Error = Errors.Text(e); }
            _bridges.Remove(t.Id);
            RaiseTransfers();
            Finished?.Invoke(t);
            await onDone();
        }
    }

    private void FlashError(Exception e)
    {
        var msg = Errors.Text(e);
        Error = msg;
        Raise();
        _ = Task.Delay(4000).ContinueWith(_ => _dq.TryEnqueue(() => { if (Error == msg) { Error = null; Raise(); } }));
    }

    private static string Join(string dir, string name) => dir.EndsWith('/') ? dir + name : dir + "/" + name;

    public static string PermissionString(uint mode, bool isDir)
    {
        var chars = new (uint bit, char c)[] { (0x100, 'r'), (0x80, 'w'), (0x40, 'x'), (0x20, 'r'), (0x10, 'w'), (0x8, 'x'), (0x4, 'r'), (0x2, 'w'), (0x1, 'x') };
        return (isDir ? "d" : "-") + new string(chars.Select(x => (mode & x.bit) != 0 ? x.c : '-').ToArray());
    }
}
