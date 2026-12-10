using System;
using System.Runtime.InteropServices;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using GoShell.Views;

namespace GoShell;

public sealed partial class MainWindow : Window
{
    private FrameworkElement? _current;
    private Phase? _shownPhase;
    private bool _closingForUpdate;

    public MainWindow()
    {
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        AppWindow.SetIcon("Assets/goshell.ico");
        // Ukuran AppWindow dalam piksel fisik: kalikan skala layar (mis. 200%), batasi ke area kerja, taruh di tengah
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;
        if (scale <= 0) scale = 1;
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        int w = Math.Min((int)(1280 * scale), area.Width), h = Math.Min((int)(820 * scale), area.Height);
        AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(area.X + (area.Width - w) / 2, area.Y + (area.Height - h) / 2, w, h));
        if (AppWindow.Presenter is OverlappedPresenter p)
        {
            p.PreferredMinimumWidth = Math.Min((int)(980 * scale), area.Width);
            p.PreferredMinimumHeight = Math.Min((int)(620 * scale), area.Height);
        }
        // Tinggi tombol jendela (min/max/close) disamakan dengan baris judul 34 px. Mode "Tall" (48 px) membuat
        // tombol jendela turun melewati baris judul dan menabrak bilah tab / tombol "+" di bawahnya.
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Standard;
        ApplyCaptureProtection();
        InstallSecurityWatchers();
        // Versi Store + opsi "Pasang pembaruan saat GoShell ditutup": sembunyikan jendela, kunci vault (sesi & tunnel
        // ditutup), pasang diam-diam dengan batas waktu, lalu tutup sungguhan. Tanpa pembaruan tertunda: tutup biasa.
        AppWindow.Closing += async (_, e) =>
        {
            if (_closingForUpdate || !StoreUpdate.ShouldInstallOnClose) return;
            e.Cancel = true;
            _closingForUpdate = true;
            try
            {
                AppWindow.Hide();
                if (App.Model.Phase == Phase.Main) App.Model.Lock();
                await StoreUpdate.InstallOnCloseAsync();
            }
            catch (Exception ex) { StoreUpdate.LogError("tutup-jendela", ex); }
            try { Close(); } catch (Exception ex) { StoreUpdate.LogError("tutup-jendela", ex); }
        };
        Closed += (_, _) =>
        {
            _idleTimer?.Stop();
            try { WTSUnRegisterSessionNotification(Hwnd); } catch { }
            App.Model.Tunnels.StopAll();
            foreach (var s in App.Model.Sessions) s.Terminate();
        };

        App.Model.Changed += what =>
        {
            if (what == "phase") Route();
            else if (what == "theme") ApplyTheme(true);
        };
        AddAccelerators();
        ApplyTheme(false);
#if DEBUG
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO") == "1")
        {
            try { App.Model.LoadDemo(); }
            catch (Exception e) { System.IO.File.AppendAllText(System.IO.Path.Combine(Config.LocalDir, "error.log"), $"demo: {e}\n"); }
        }
#endif
        Route();
    }

    private void ApplyTheme(bool rebuild)
    {
        var dark = App.Model.IsDark;
        Root.RequestedTheme = dark ? ElementTheme.Dark : ElementTheme.Light;
        Root.Background = Theme.Bg;
        TitleText.Foreground = Theme.Text;
        var tb = AppWindow.TitleBar;
        tb.ButtonForegroundColor = dark ? Colors.White : Colors.Black;
        tb.ButtonBackgroundColor = Colors.Transparent;
        tb.ButtonInactiveBackgroundColor = Colors.Transparent;
        tb.ButtonHoverBackgroundColor = dark ? Windows.UI.Color.FromArgb(30, 255, 255, 255) : Windows.UI.Color.FromArgb(20, 0, 0, 0);
        tb.ButtonInactiveForegroundColor = dark ? Windows.UI.Color.FromArgb(120, 255, 255, 255) : Windows.UI.Color.FromArgb(120, 0, 0, 0);
        // Shell menggambar ulang sendiri (view terminal tidak boleh dibuat ulang); onboarding dibuat ulang
        if (rebuild && _current is OnboardingPage) { _shownPhase = null; Route(); }
    }

    /// <summary>Terkunci / onboarding → layar sambutan; terbuka → shell utama.</summary>
    private void Route()
    {
        var phase = App.Model.Phase;
        if (_shownPhase == phase && _current != null) return;
        if (_current is ShellPage oldShell) oldShell.Detach();
        if (_current is OnboardingPage oldOnb) oldOnb.Detach();
        _shownPhase = phase;
        FrameworkElement next = phase == Phase.Main ? new ShellPage() : new OnboardingPage();
        PageHost.Children.Clear();
        PageHost.Children.Add(next);
        _current = next;
        TitleText.Visibility = phase == Phase.Main ? Visibility.Collapsed : Visibility.Visible;
    }

    private void AddAccelerators()
    {
        void Add(VirtualKey key, VirtualKeyModifiers mods, Action a)
        {
            var k = new KeyboardAccelerator { Key = key, Modifiers = mods };
            k.Invoked += (_, e) => { if (App.Model.Phase == Phase.Main) { a(); e.Handled = true; } };
            Root.KeyboardAccelerators.Add(k);
        }
        var m = App.Model;
        Add(VirtualKey.N, VirtualKeyModifiers.Control, () => { m.Navigate(Section.Hosts); m.Edit(HostExt.Blank()); });
        Add(VirtualKey.L, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, m.Lock);
        Add(VirtualKey.B, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => (_current as ShellPage)?.ToggleSidebar());
        Add(VirtualKey.W, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, m.CloseActive);
        Add(VirtualKey.T, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => m.OpenLocalTerminal());
        Add(VirtualKey.I, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => { if (m.ActiveSession is { IsLocal: false }) m.ToggleServerInfo(); });
        Add(VirtualKey.K, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () =>
        {
            if (m.ActiveSessionId != null) m.ToggleDictionary();
            else m.Navigate(Section.Dictionary);
        });
        Add(VirtualKey.Tab, VirtualKeyModifiers.Control, () => m.CycleTab(1));
        Add(VirtualKey.Tab, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => m.CycleTab(-1));
        for (int i = 0; i <= 9; i++)
        {
            var n = i;
            Add(VirtualKey.Number0 + i, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => m.FocusTab(n));
        }
        Root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
    }

    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hWnd);
    [DllImport("user32.dll")] private static extern bool SetWindowDisplayAffinity(IntPtr hWnd, uint dwAffinity);
    [DllImport("user32.dll")] private static extern bool GetLastInputInfo(ref LASTINPUTINFO plii);
    [DllImport("wtsapi32.dll")] private static extern bool WTSRegisterSessionNotification(IntPtr hWnd, int dwFlags);
    [DllImport("wtsapi32.dll")] private static extern bool WTSUnRegisterSessionNotification(IntPtr hWnd);
    [DllImport("comctl32.dll")] private static extern bool SetWindowSubclass(IntPtr hWnd, SubclassProc pfnSubclass, nuint uIdSubclass, nuint dwRefData);
    [DllImport("comctl32.dll")] private static extern nint DefSubclassProc(IntPtr hWnd, uint uMsg, nint wParam, nint lParam);

    private delegate nint SubclassProc(IntPtr hWnd, uint uMsg, nint wParam, nint lParam, nuint uIdSubclass, nuint dwRefData);

    [StructLayout(LayoutKind.Sequential)]
    private struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }

    private DispatcherTimer? _idleTimer;
    private SubclassProc? _subclassProc;

    public IntPtr Hwnd => WinRT.Interop.WindowNative.GetWindowHandle(this);

    /// <summary>Terapkan perlindungan screen-share / screenshot (WDA_EXCLUDEFROMCAPTURE = 0x11).</summary>
    public void ApplyCaptureProtection()
    {
        try { SetWindowDisplayAffinity(Hwnd, Settings.Bool(Settings.HideFromCapture, false) ? 0x00000011u : 0u); } catch { }
    }

    private void InstallSecurityWatchers()
    {
        // 1. Pantau Win+L (WM_WTSSESSION_CHANGE = 0x02B1, WTS_SESSION_LOCK = 0x7)
        try
        {
            _subclassProc = (hWnd, uMsg, wParam, lParam, id, data) =>
            {
                if (uMsg == 0x02B1 && (int)wParam == 0x7 && App.Model.Phase == Phase.Main && Settings.Bool(Settings.LockOnSessionLock, false))
                {
                    DispatcherQueue.TryEnqueue(() =>
                    {
                        if (App.Model.Phase == Phase.Main)
                        {
                            App.Model.Audit("vault.autolock", "session_lock", "Windows terkunci (Win+L)");
                            App.Model.Lock();
                        }
                    });
                }
                return DefSubclassProc(hWnd, uMsg, wParam, lParam);
            };
            SetWindowSubclass(Hwnd, _subclassProc, 1, 0);
            WTSRegisterSessionNotification(Hwnd, 0);
        }
        catch { }

        // 2. Pantau ketidakaktifan (idle) input sistem tiap 15 detik
        _idleTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(15) };
        _idleTimer.Tick += (_, _) =>
        {
            if (App.Model.Phase != Phase.Main) return;
            var mins = Settings.Int(Settings.AutoLockMinutes, Settings.AutoLockDefault);
            if (mins <= 0) return;
            var lii = new LASTINPUTINFO { cbSize = (uint)Marshal.SizeOf<LASTINPUTINFO>() };
            if (!GetLastInputInfo(ref lii)) return;
            var idleMs = unchecked((uint)Environment.TickCount - lii.dwTime);
            if (idleMs >= (ulong)mins * 60_000UL)
            {
                App.Model.Audit("vault.autolock", "idle", $"tidak aktif selama {mins} menit");
                App.Model.Lock();
            }
        };
        _idleTimer.Start();
    }

    public void BringToFront()
    {
        ShowWindow(Hwnd, 9);
        SetForegroundWindow(Hwnd);
    }
}
