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
        BuildTitleTools();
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
        if (_camera != null) _camera.Content = Ui.Icon(G.Camera, 14, Theme.Text2);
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
        if (_camera != null) _camera.Visibility = phase == Phase.Main ? Visibility.Visible : Visibility.Collapsed;
    }

    // MARK: Skrinsut (docs/RENCANA-SKRINSUT.md)

    private SplitButton? _camera;

    /// <summary>Area "tampilan ini": konten shell tanpa sidebar; di luar shell = seluruh jendela.</summary>
    public FrameworkElement ShotContentArea => (_current as ShellPage)?.ContentArea ?? Root;

    private void BuildTitleTools()
    {
        _camera = new SplitButton
        {
            Padding = new Thickness(8, 2, 6, 2), Height = 28, MinWidth = 0, VerticalAlignment = VerticalAlignment.Center,
            Background = new SolidColorBrush(Colors.Transparent), BorderThickness = new Thickness(0),
            Content = Ui.Icon(G.Camera, 14, Theme.Text2),
        };
        ToolTipService.SetToolTip(_camera, "Skrinsut (Ctrl+Shift+S) — terminal aktif atau tampilan ini; panah untuk pilihan lain");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_camera, "Skrinsut");
        _camera.Click += (_, _) => _ = Screenshots.QuickAsync();
        var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        MenuFlyoutItem Item(string text, string? glyph, string? keys, Action a)
        {
            var i = new MenuFlyoutItem { Text = text, KeyboardAcceleratorTextOverride = keys ?? "" };
            if (glyph != null) i.Icon = new FontIcon { Glyph = glyph };
            i.Click += (_, _) => a();
            menu.Items.Add(i);
            return i;
        }
        Item("Skrinsut tampilan ini", G.Camera, "Ctrl+Shift+S", () => _ = Screenshots.TakeAsync(ShotKind.View));
        Item("Skrinsut seluruh jendela", G.Apps, "Ctrl+Shift+Alt+S", () => _ = Screenshots.TakeAsync(ShotKind.Window));
        var term = Item("Skrinsut terminal aktif", G.Terminal, null, () => { if (App.Model.ActiveSession is { } s) _ = Screenshots.TakeTerminalAsync(s); });
        Item("Salin ke clipboard", G.Copy, null, () => _ = Screenshots.QuickAsync(copy: true));
        menu.Items.Add(new MenuFlyoutSeparator());
        Item("Galeri skrinsut…", G.Folder, null, () => _ = ScreenshotsDialog.Show());
        Item("Buat laporan dari skrinsut…", G.Document, null, () => _ = ScreenshotsDialog.Show(select: true));
        menu.Opening += (_, _) => term.IsEnabled = App.Model.ActiveSession != null;
        _camera.Flyout = menu;
        _camera.Visibility = Visibility.Collapsed;
        TitleTools.Children.Add(_camera);

        // Ruang tombol jendela (min/max/close) dihitung dari RightInset (piksel fisik) agar kamera tidak tertutup
        void Inset()
        {
            var scale = Root.XamlRoot?.RasterizationScale ?? 1;
            if (scale > 0 && AppWindow.TitleBar.RightInset > 0) CaptionSpace.Width = new GridLength(AppWindow.TitleBar.RightInset / scale);
            Passthrough();
        }
        // Daftarkan alat title bar sebagai area klik (passthrough). Tanpa ini Windows kadang memperlakukan seluruh baris
        // judul sebagai area seret (mis. setelah tab terminal dibuka) sehingga tombol kamera tidak bisa diklik.
        void Passthrough()
        {
            try
            {
                if (Root.XamlRoot is not { } xr || TitleTools.ActualWidth < 1) return;
                var scale = xr.RasterizationScale;
                var p = TitleTools.TransformToVisual(null).TransformPoint(new Windows.Foundation.Point(0, 0));
                var r = new Windows.Graphics.RectInt32((int)(p.X * scale), (int)(p.Y * scale),
                    (int)Math.Ceiling(TitleTools.ActualWidth * scale), (int)Math.Ceiling(TitleTools.ActualHeight * scale));
                Microsoft.UI.Input.InputNonClientPointerSource.GetForWindowId(AppWindow.Id)
                    .SetRegionRects(Microsoft.UI.Input.NonClientRegionKind.Passthrough, [r]);
            }
            catch { }
        }
        Root.Loaded += (_, _) => { Inset(); Root.XamlRoot.Changed += (_, _) => Inset(); };
        Root.SizeChanged += (_, _) => Inset();
        TitleTools.SizeChanged += (_, _) => Passthrough();
    }

    /// <summary>Sesudah skrinsut tersimpan: kilatan singkat + flyout (gambar mini, catatan, galeri).</summary>
    internal async void ShotTaken(string path, ShotMeta meta, byte[] png, bool copied)
    {
        try
        {
            var flash = new Border { Background = new SolidColorBrush(Colors.White), Opacity = 0.35, IsHitTestVisible = false };
            Grid.SetRowSpan(flash, 2);
            Root.Children.Add(flash);
            _ = System.Threading.Tasks.Task.Delay(140).ContinueWith(_ => DispatcherQueue.TryEnqueue(() => Root.Children.Remove(flash)));
            if (_camera is not { Visibility: Visibility.Visible }) { App.Model.Flash("Skrinsut tersimpan"); return; }

            var img = new Image { MaxWidth = 300, MaxHeight = 180, Stretch = Stretch.Uniform, HorizontalAlignment = HorizontalAlignment.Left };
            img.Source = await Screenshots.ToImage(png, 600);
            var note = new TextBox { PlaceholderText = "Catatan (opsional), lalu Enter", Width = 300 };
            var fly = new Flyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
            async void SaveNote()
            {
                var text = note.Text.Trim();
                fly.Hide();
                if (text.Length == 0) return;
                var key = App.Model.RecordingKey;
                if (key == null) return;
                try
                {
                    await System.Threading.Tasks.Task.Run(() => ShotFile.Rewrite(path, key, m => { m.Note = text; return m; }));
                    App.Model.Flash("Catatan skrinsut disimpan");
                }
                catch (Exception e) { App.Model.Flash("Catatan gagal disimpan: " + e.Message); }
                finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            }
            // KeyUp, bukan KeyDown: bila flyout ditutup saat KeyDown, fokus kembali ke tombol kamera dan Enter yang sama
            // memicu skrinsut baru.
            note.KeyDown += (_, e) => { if (e.Key == VirtualKey.Enter) e.Handled = true; };
            note.KeyUp += (_, e) => { if (e.Key == VirtualKey.Enter) { e.Handled = true; SaveNote(); } };
            var info = $"Skrinsut tersimpan · {meta.Menu}" + (meta.Server is { } sv ? $" · {sv}" : "") + (copied ? " · disalin ke clipboard" : "");
            fly.Content = Ui.Col(8,
                Ui.Text(info, 12.5, Microsoft.UI.Text.FontWeights.SemiBold, wrap: true).With(t => t.MaxWidth = 300),
                img, note,
                Ui.Row(8,
                    Ui.Secondary("Simpan catatan", G.Save, SaveNote),
                    Ui.Secondary("Galeri…", G.Folder, () => { fly.Hide(); _ = ScreenshotsDialog.Show(); })));
            fly.ShowAt(_camera);
            // Tutup sendiri bila tidak dipakai; tetap terbuka selama catatan sedang diketik
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(6) };
            timer.Tick += (_, _) =>
            {
                timer.Stop();
                if (note.FocusState == FocusState.Unfocused && note.Text.Length == 0) fly.Hide();
            };
            fly.Closed += (_, _) => timer.Stop();
            timer.Start();
        }
        catch (Exception e) { App.Model.Flash("Skrinsut tersimpan"); System.IO.File.AppendAllText(System.IO.Path.Combine(Config.LocalDir, "error.log"), $"skrinsut-flyout: {e}\n"); }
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
        Add(VirtualKey.S, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, () => _ = Screenshots.TakeAsync(ShotKind.View));
        Add(VirtualKey.S, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift | VirtualKeyModifiers.Menu, () => _ = Screenshots.TakeAsync(ShotKind.Window));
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
