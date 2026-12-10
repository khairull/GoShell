using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Windows.Services.Store;

namespace GoShell;

/// <summary>
/// Pembaruan in-app versi Microsoft Store lewat <see cref="StoreContext"/>: cek saat app dibuka (setelah jeda), tiap
/// 6 jam, dan manual dari halaman/dialog Tentang; pasang dengan progres di banner shell; opsional pasang diam-diam saat
/// jendela ditutup. Hanya aktif pada build Store (<see cref="Config.IsStoreBuild"/>) yang benar-benar berjalan sebagai
/// paket MSIX. Build installer/Debug tidak pernah memanggil StoreContext (kecuali mode demo Debug yang memalsukan semua).
/// Semua exception ditangkap dan dicatat ke error.log — Store offline/tidak tersedia tidak boleh membuat app crash.
/// </summary>
internal static class StoreUpdate
{
    /// <summary>Kategori <see cref="AppModel.Changed"/> saat status pembaruan berubah.</summary>
    public const string ChangedEvent = "storeupdate";

    private static readonly Lazy<bool> Packaged = new(DetectStorePackage);

    /// <summary>Mode demo Debug: GOSHELL_DEMO_STOREUPDATE=1 | mandatory — pembaruan palsu, Store tidak dipanggil.</summary>
    public static bool IsDemo { get; } = DetectDemo();

    /// <summary>Fitur pembaruan in-app aktif (build Store terpaket, atau mode demo Debug).</summary>
    public static bool Enabled => IsDemo || Packaged.Value;

    public static StoreUpdateStage Stage { get; private set; } = StoreUpdateStage.Idle;
    public static StoreUpdateInfo? Info { get; private set; }
    /// <summary>Fraksi tahap berjalan (unduh atau pasang), 0–1.</summary>
    public static double Progress { get; private set; }
    public static string? Error { get; private set; }
    /// <summary>Waktu cek terakhir yang berhasil.</summary>
    public static DateTimeOffset? LastCheck { get; private set; }

    private static DateTimeOffset? _lastAttempt;
    private static DateTimeOffset? _snoozedUntil;
    private static StoreContext? _ctx;
    private static IReadOnlyList<StorePackageUpdate> _updates = [];
    private static DispatcherTimer? _timer;
    private static bool _started, _preparedShutdown;

    public static bool BannerVisible =>
        Enabled && StoreUpdateLogic.BannerVisible(Stage, Info, Settings.Str(Settings.StoreDismissedVersion), _snoozedUntil, DateTimeOffset.Now);

    public static bool Busy => Stage is StoreUpdateStage.Checking or StoreUpdateStage.Downloading or StoreUpdateStage.Installing;

    /// <summary>Bisa dipasang sekarang (ada pembaruan dan tidak sedang memproses).</summary>
    public static bool CanInstall => Enabled && Info != null && Stage is StoreUpdateStage.Available or StoreUpdateStage.Failed;

    // MARK: Deteksi

    private static bool DetectStorePackage()
    {
        var store = Config.IsStoreBuild; // variabel lokal: hindari peringatan kode tak terjangkau pada build non-Store
        if (!store) return false;
        try { return Windows.ApplicationModel.Package.Current?.Id != null; }
        catch { return false; } // tanpa identitas paket (dijalankan langsung dari folder build)
    }

    private static bool DetectDemo()
    {
#if DEBUG
        return Environment.GetEnvironmentVariable("GOSHELL_DEMO_STOREUPDATE") is "1" or "mandatory";
#else
        return false;
#endif
    }

    // MARK: Jadwal cek

    /// <summary>Dipanggil saat shell tampil (vault terbuka). Idempoten: cek pertama setelah jeda, lalu jadwal 6 jam.</summary>
    public static void Start()
    {
        if (_started || !Enabled) return;
        _started = true;
        try
        {
            _timer = new DispatcherTimer { Interval = StoreUpdateLogic.TimerTick };
            _timer.Tick += (_, _) =>
            {
                if (!Busy && StoreUpdateLogic.DueForCheck(_lastAttempt, LastCheck, DateTimeOffset.Now)) Check(false);
            };
            _timer.Start();
            _ = Task.Delay(StoreUpdateLogic.StartupDelay).ContinueWith(_ => Post(() => { if (_lastAttempt == null) Check(false); }));
        }
        catch (Exception e) { LogError("mulai", e); }
    }

    /// <summary>Cek pembaruan tanpa menunggu (aman dipanggil dari handler UI).</summary>
    public static void Check(bool manual) => Fire(() => CheckAsync(manual), "cek");

    /// <summary>Pasang pembaruan tanpa menunggu (aman dipanggil dari handler UI).</summary>
    public static void Install() => Fire(InstallAsync, "pasang");

    public static async Task CheckAsync(bool manual)
    {
        if (!Enabled || Busy) return;
        var before = Stage;
        var now = DateTimeOffset.Now;
        _lastAttempt = now;
        Stage = StoreUpdateStage.Checking;
        Error = null;
        Raise();
        try
        {
            StoreUpdateInfo? info;
#if DEBUG
            if (IsDemo)
            {
                await Task.Delay(900);
                info = DemoInfo();
            }
            else
#endif
            {
                var updates = await Context().GetAppAndOptionalStorePackageUpdatesAsync();
                _updates = updates?.ToList() ?? [];
                info = StoreUpdateLogic.Summarize(_updates.Select(u => (VersionOf(u), u.Mandatory)));
            }
            LastCheck = now;
            Info = info;
            Stage = info == null ? StoreUpdateStage.UpToDate : StoreUpdateStage.Available;
            // Cek manual menemukan versi yang dulu dipilih "Nanti": tampilkan lagi
            if (manual && info != null) { _snoozedUntil = null; Settings.Set(Settings.StoreDismissedVersion, null); }
            if (manual && info == null) App.Model.Flash("GoShell sudah versi terbaru");
        }
        catch (Exception e)
        {
            LogError("cek", e);
            if (manual)
            {
                Error = StoreUpdateLogic.CheckFailedMessage;
                Stage = Info != null ? StoreUpdateStage.Available : StoreUpdateStage.Failed;
            }
            else Stage = before == StoreUpdateStage.Checking ? StoreUpdateStage.Idle : before; // cek otomatis gagal: diam
        }
        finally { Raise(); }
#if DEBUG
        if (DemoAutoInstall && Stage == StoreUpdateStage.Available && !_demoAutoDone)
        {
            _demoAutoDone = true;
            _ = Task.Delay(1500).ContinueWith(_ => Post(Install));
        }
#endif
    }

    // MARK: Banner

    /// <summary>Tombol "Nanti": pembaruan biasa disembunyikan untuk versi ini; pembaruan wajib hanya 30 menit.</summary>
    public static void Later()
    {
        if (Info is not { } info) return;
        try
        {
            var (snooze, dismiss) = StoreUpdateLogic.Later(info, DateTimeOffset.Now);
            _snoozedUntil = snooze;
            if (dismiss != null) Settings.Set(Settings.StoreDismissedVersion, dismiss);
            if (Stage == StoreUpdateStage.Failed) { Stage = StoreUpdateStage.Available; Error = null; }
            if (snooze is { } until)
                _ = Task.Delay(until - DateTimeOffset.Now + TimeSpan.FromSeconds(1)).ContinueWith(_ => Post(Raise));
        }
        catch (Exception e) { LogError("nanti", e); }
        Raise();
    }

    // MARK: Pemasangan

    /// <summary>Pekerjaan aktif yang akan terputus (dibaca dari model, tidak diubah).</summary>
    private static ActiveWork CurrentWork()
    {
        var m = App.Model;
        int agents = 0;
        try { agents = AgentHub.Enabled ? AgentHub.Active().Count : 0; } catch { }
        return new ActiveWork(
            Ssh: m.Sessions.Count(s => !s.IsLocal && s.State != TerminalSession.Status.Disconnected),
            Local: m.Sessions.Count(s => s.IsLocal),
            Sftp: (m.Sftp.State == SftpModel.Status.Connected ? 1 : 0) + (m.Sftp.LeftState == SftpModel.Status.Connected ? 1 : 0),
            Transfers: m.Sftp.Transfers.Count(t => t.Status == Transfer.State.Running),
            Tunnels: m.Tunnels.RunningCount,
            Agents: agents,
            Databases: m.DbWorkspaces.Count);
    }

    public static async Task InstallAsync()
    {
        if (!CanInstall) return;
        try
        {
            if (StoreUpdateLogic.ActiveWorkMessage(CurrentWork()) is { } msg
                && !await Ui.Confirm("Tutup GoShell untuk memperbarui?", msg, "Perbarui & tutup GoShell")) return;
        }
        catch (Exception e) { LogError("konfirmasi", e); return; } // mis. dialog lain sedang terbuka

        Stage = StoreUpdateStage.Downloading;
        Progress = 0;
        Error = null;
        _preparedShutdown = false;
        Raise();
#if DEBUG
        if (IsDemo) { await SimulateInstallAsync(); return; }
#endif
        var restartRegistered = false;
        try
        {
            if (_updates.Count == 0) throw new InvalidOperationException("daftar paket pembaruan kosong");
            var ctx = Context();
            // Agar GoShell dibuka lagi setelah Store menutupnya untuk memasang (bukan saat crash/hang/reboot)
            try { restartRegistered = RegisterApplicationRestart(null, RestartNoCrash | RestartNoHang | RestartNoReboot) == 0; }
            catch (Exception e) { LogError("restart", e); }
            var op = ctx.RequestDownloadAndInstallStorePackageUpdatesAsync(_updates);
            op.Progress = (_, st) => Post(() => OnProgress(st.TotalDownloadProgress, st.PackageUpdateState == StorePackageUpdateState.Deploying));
            var result = await op;
            var state = result.OverallState;
            if (state == StorePackageUpdateState.Completed)
            {
                Stage = StoreUpdateStage.Installed;
                Progress = 1;
                return;
            }
            Unregister(ref restartRegistered);
            if (state == StorePackageUpdateState.Canceled)
            {
                Stage = StoreUpdateStage.Available;
                App.Model.Flash("Pembaruan dibatalkan");
            }
            else
            {
                Stage = StoreUpdateStage.Failed;
                Error = StoreUpdateLogic.ResultMessage(state.ToString());
                LogError("pasang", new Exception($"OverallState={state}"));
            }
        }
        catch (Exception e)
        {
            LogError("pasang", e);
            Unregister(ref restartRegistered);
            Stage = StoreUpdateStage.Failed;
            Error = StoreUpdateLogic.InstallFailedMessage;
        }
        finally { Raise(); }
    }

    private static void OnProgress(double total, bool deploying)
    {
        if (Stage is not (StoreUpdateStage.Downloading or StoreUpdateStage.Installing)) return;
        var (stage, fraction) = StoreUpdateLogic.MapProgress(total, deploying);
        Stage = stage;
        Progress = fraction;
        if (stage == StoreUpdateStage.Installing && !IsDemo && !_preparedShutdown)
        {
            _preparedShutdown = true;
            PrepareForShutdown();
        }
        Raise();
    }

    /// <summary>Store akan menutup proses: hentikan tunnel & sesi dengan rapi (rekaman/log sesi ditutup).</summary>
    private static void PrepareForShutdown()
    {
        try
        {
            var m = App.Model;
            m.Tunnels.StopAll();
            foreach (var s in m.Sessions.ToList()) s.Terminate();
        }
        catch (Exception e) { LogError("tutup-sesi", e); }
    }

    /// <summary>Opsi "Pasang pembaruan saat GoShell ditutup" aktif dan ada pembaruan tertunda.</summary>
    public static bool ShouldInstallOnClose =>
        Enabled && !IsDemo && Info != null && _updates.Count > 0 && Stage is StoreUpdateStage.Available or StoreUpdateStage.Failed
        && Settings.Bool(Settings.StoreInstallOnClose, false);

    /// <summary>
    /// Pasang diam-diam saat jendela ditutup (jendela sudah disembunyikan pemanggil). Dibatasi
    /// <see cref="StoreUpdateLogic.InstallOnCloseLimit"/>; GoShell tidak dibuka ulang sesudahnya.
    /// </summary>
    public static async Task InstallOnCloseAsync()
    {
        try
        {
            var ctx = Context();
            if (!ctx.CanSilentlyDownloadStorePackageUpdates)
            {
                LogError("tutup", new Exception("Store tidak mengizinkan unduhan diam-diam saat ini"));
                return;
            }
            try { UnregisterApplicationRestart(); } catch { }
            var op = ctx.TrySilentDownloadAndInstallStorePackageUpdatesAsync(_updates);
            var task = op.AsTask();
            if (await Task.WhenAny(task, Task.Delay(StoreUpdateLogic.InstallOnCloseLimit)) != task)
            {
                try { op.Cancel(); } catch { }
                LogError("tutup", new TimeoutException("pemasangan saat tutup melewati batas waktu, dibatalkan"));
                return;
            }
            var result = await task;
            if (result.OverallState != StorePackageUpdateState.Completed)
                LogError("tutup", new Exception($"OverallState={result.OverallState}"));
        }
        catch (Exception e) { LogError("tutup", e); }
    }

    // MARK: Bantuan

    private static StoreContext Context()
    {
        if (_ctx != null) return _ctx;
        var ctx = StoreContext.GetDefault();
        // App desktop: dialog Store butuh jendela induk
        if (App.Window is { } w) WinRT.Interop.InitializeWithWindow.Initialize(ctx, w.Hwnd);
        return _ctx = ctx;
    }

    private static string VersionOf(StorePackageUpdate u)
    {
        try
        {
            var v = u.Package.Id.Version;
            return StoreUpdateLogic.VersionText(v.Major, v.Minor, v.Build, v.Revision);
        }
        catch (Exception e) { LogError("versi", e); return "baru"; }
    }

    private static void Unregister(ref bool registered)
    {
        if (!registered) return;
        registered = false;
        try { UnregisterApplicationRestart(); } catch { }
    }

    private static void Raise()
    {
        try { App.Model?.Raise(ChangedEvent); }
        catch (Exception e) { LogError("raise", e); }
    }

    /// <summary>Jalankan di thread UI (callback progres & Task.Delay datang dari thread lain).</summary>
    private static void Post(Action a)
    {
        try
        {
            App.Window?.DispatcherQueue.TryEnqueue(() =>
            {
                try { a(); } catch (Exception e) { LogError("ui", e); }
            });
        }
        catch (Exception e) { LogError("post", e); }
    }

    private static async void Fire(Func<Task> f, string where)
    {
        try { await f(); }
        catch (Exception e) { LogError(where, e); }
    }

    internal static void LogError(string where, Exception e)
    {
        try { File.AppendAllText(Path.Combine(Config.LocalDir, "error.log"), $"{DateTime.Now:O} store-update {where}: {e}\n\n"); } catch { }
    }

#if DEBUG
    private static StoreUpdateInfo DemoInfo()
    {
        var v = Version.TryParse(Config.Version, out var cur) ? cur : new Version(0, 0, 0);
        var next = StoreUpdateLogic.VersionText(v.Major, v.Minor, Math.Max(0, v.Build) + 1, 0);
        return new StoreUpdateInfo(next, Environment.GetEnvironmentVariable("GOSHELL_DEMO_STOREUPDATE") == "mandatory", 1);
    }

    /// <summary>Progres palsu unduh → pasang; Store tidak dipanggil, tidak ada yang ditutup.</summary>
    private static async Task SimulateInstallAsync()
    {
        try
        {
            var steps = Environment.GetEnvironmentVariable("GOSHELL_DEMO_STOREUPDATE_SLOW") == "1" ? 250 : 50;
            for (int i = 1; i <= steps; i++)
            {
                await Task.Delay(160);
                OnProgress((double)i / steps, false);
            }
            Stage = StoreUpdateStage.Available;
            Progress = 0;
            App.Model.Flash("Mode demo: pemasangan disimulasikan — Microsoft Store tidak dipanggil");
        }
        catch (Exception e) { LogError("demo", e); Stage = StoreUpdateStage.Available; }
        finally { Raise(); }
    }

    /// <summary>Uji visual: GOSHELL_DEMO_STOREUPDATE_AUTO=1 memulai simulasi pasang otomatis setelah pembaruan ditemukan.</summary>
    private static bool _demoAutoDone;
    internal static bool DemoAutoInstall =>IsDemo && Environment.GetEnvironmentVariable("GOSHELL_DEMO_STOREUPDATE_AUTO") == "1";
#endif

    // RegisterApplicationRestart: GoShell dibuka lagi bila ditutup untuk pembaruan (bukan crash/hang/reboot)
    private const int RestartNoCrash = 1, RestartNoHang = 2, RestartNoReboot = 8;
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern int RegisterApplicationRestart(string? pwzCommandline, int dwFlags);
    [DllImport("kernel32.dll")] private static extern int UnregisterApplicationRestart();
}
