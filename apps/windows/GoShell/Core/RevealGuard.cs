using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell;

/// <summary>
/// Penjaga "tampilkan kata sandi": kata sandi yang tersimpan di vault hanya bisa dilihat setelah verifikasi
/// master password atau Windows Hello. Setelah lolos, izin berlaku selama durasi yang diatur di Pengaturan
/// (Keamanan → Lama kata sandi terlihat); setelah itu semua kolom yang sedang terlihat otomatis disembunyikan lagi.
/// </summary>
internal static class RevealGuard
{
    public const string KeySeconds = "security.revealSeconds";
    public static readonly (int Seconds, string Label)[] Choices =
        [(15, "15 detik"), (30, "30 detik"), (60, "1 menit"), (120, "2 menit"), (300, "5 menit"), (900, "15 menit")];

    public static int Seconds => Choices.Any(c => c.Seconds == Settings.Int(KeySeconds, 60)) ? Settings.Int(KeySeconds, 60) : 60;

    private static DateTime _until = DateTime.MinValue;
    private static int _failures;
    private static DateTime _blockedUntil = DateTime.MinValue;
    private static bool _asking;
    private static readonly List<WeakReference<PasswordBox>> _shown = [];
    private static DispatcherTimer? _timer;

    private static AppModel M => App.Model;

    public static bool Active => DateTime.UtcNow < _until;

    /// <summary>Cabut izin & sembunyikan semua kata sandi yang terlihat (mis. saat vault dikunci).</summary>
    public static void Revoke()
    {
        _until = DateTime.MinValue;
        HideAll();
    }

    private static void HideAll()
    {
        foreach (var w in _shown)
            if (w.TryGetTarget(out var pb)) pb.PasswordRevealMode = PasswordRevealMode.Hidden;
        _shown.Clear();
        _timer?.Stop();
        Changed?.Invoke();
    }

    /// <summary>Dipanggil saat status terlihat berubah agar ikon mata ikut diperbarui.</summary>
    public static event Action? Changed;

    /// <summary>Pastikan izin aktif: bila belum, minta master password atau Windows Hello lewat flyout di ikon mata
    /// (bukan ContentDialog, karena kolom kata sandi sering berada di dalam dialog lain).</summary>
    public static async Task<bool> EnsureAsync(string what, FrameworkElement anchor)
    {
        if (Active) return true;
        if (_asking) return false;
        _asking = true;
        try { return await AskAsync(what, anchor); }
        finally { _asking = false; }
    }

    private static void Grant(string method, string what)
    {
        _until = DateTime.UtcNow.AddSeconds(Seconds);
        _failures = 0;
        M.Audit("secret.reveal", what, $"diverifikasi dengan {method}; terlihat {Seconds} detik");
        _timer ??= new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _timer.Tick -= OnTick;
        _timer.Tick += OnTick;
        _timer.Start();
        Changed?.Invoke();
    }

    private static void OnTick(object? s, object e)
    {
        if (!Active) HideAll();
    }

    private static async Task<bool> AskAsync(string what, FrameworkElement anchor)
    {
        // Windows Hello tersedia bila sudah diatur di Windows (PIN/sidik jari/wajah), walau belum dipakai membuka vault
        bool helloReady = await HelloUnlock.IsAvailable();
        var tcs = new TaskCompletionSource<bool>();
        var pw = new PasswordBox { PlaceholderText = "Master password", PasswordRevealMode = PasswordRevealMode.Hidden };
        var err = Ui.Text("", 12, fg: Theme.Brush(Theme.Red)).With(t => { t.TextWrapping = TextWrapping.Wrap; t.Visibility = Visibility.Collapsed; });
        var busy = new ProgressRing { Width = 16, Height = 16, IsActive = false };
        var flyout = new Flyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
        void Fail(string msg) { err.Text = msg; err.Visibility = Visibility.Visible; busy.IsActive = false; }

        async Task VerifyPassword()
        {
            if (DateTime.UtcNow < _blockedUntil)
            {
                Fail($"Terlalu banyak percobaan salah. Coba lagi dalam {(int)Math.Ceiling((_blockedUntil - DateTime.UtcNow).TotalSeconds)} detik.");
                return;
            }
            var entered = pw.Password;
            if (entered.Length == 0) { Fail("Isi master password dulu."); return; }
            busy.IsActive = true;
            var good = await Task.Run(() => M.VerifyMasterPassword(entered));
            if (good) { Grant("master password", what); tcs.TrySetResult(true); flyout.Hide(); return; }
            _failures++;
            if (_failures >= 5) { _blockedUntil = DateTime.UtcNow.AddSeconds(30); _failures = 0; }
            M.Audit("secret.reveal", what, "master password salah", false);
            pw.Password = "";
            Fail("Master password salah.");
        }

        async Task VerifyHello()
        {
            busy.IsActive = true;
            try
            {
                if (HelloUnlock.HasStoredKey)
                {
                    // Hello pembuka vault: buka bungkus kunci vault sebagai bukti
                    var key = await HelloUnlock.Retrieve();
                    Array.Clear(key);
                }
                else await HelloUnlock.VerifyUserAsync();
                Grant("Windows Hello", what);
                tcs.TrySetResult(true);
                flyout.Hide();
            }
            catch (AuthCancelledException) { Fail("Verifikasi Windows Hello dibatalkan."); }
            catch (Exception e) { Fail("Windows Hello: " + e.Message); }
        }

        pw.KeyDown += async (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; await VerifyPassword(); } };
        var verifyBtn = Ui.Primary("Verifikasi", G.Lock, () => _ = VerifyPassword());
        var helloBtn = Ui.Secondary("Windows Hello", G.Fingerprint, () => _ = VerifyHello());
        if (!helloReady)
        {
            helloBtn.IsEnabled = false;
            ToolTipService.SetToolTip(helloBtn, "Windows Hello belum diatur di PC ini (Pengaturan Windows → Akun → Opsi masuk)");
        }
        var body = Ui.Col(10,
            Ui.Text("Tampilkan kata sandi", 14, FontWeights.SemiBold),
            Ui.Secondary($"Untuk melihat {what}, pilih salah satu: master password atau Windows Hello. Setelah itu kata sandi terlihat selama {Label(Seconds)}, lalu disembunyikan lagi.", 12, true),
            pw, err,
            Ui.Row(8, verifyBtn, helloBtn, busy),
            helloReady ? null : Ui.Secondary("Windows Hello belum diatur di PC ini — atur PIN/sidik jari di Pengaturan Windows → Akun → Opsi masuk.", 11, true));
        body.Width = 340;
        flyout.Content = body;
        flyout.Closed += (_, _) => tcs.TrySetResult(false);
        pw.Loaded += (_, _) => pw.Focus(FocusState.Programmatic);
        flyout.ShowAt(anchor);
        return await tcs.Task;
    }

    public static string Label(int seconds) => Choices.FirstOrDefault(c => c.Seconds == seconds).Label ?? $"{seconds} detik";

    /// <summary>
    /// Bungkus kolom kata sandi dengan ikon mata. Kata sandi yang berasal dari vault (sudah terisi saat dibuka)
    /// butuh verifikasi; kata sandi yang baru diketik di form ini boleh langsung dilihat.
    /// </summary>
    public static Grid Wrap(PasswordBox pb, string what = "kata sandi tersimpan")
    {
        pb.PasswordRevealMode = PasswordRevealMode.Hidden;
        var fromVault = pb.Password.Length > 0;
        var eye = new Button
        {
            Width = 32, Height = 32, Padding = new Thickness(0), Margin = new Thickness(4, 0, 0, 0),
            Background = Theme.Ink(0.05), BorderThickness = new Thickness(0), CornerRadius = new CornerRadius(6),
            VerticalAlignment = VerticalAlignment.Center,
        };
        void Refresh()
        {
            var shown = pb.PasswordRevealMode == PasswordRevealMode.Visible;
            eye.Content = Ui.Icon(shown ? G.EyeOff : G.Eye, 13, shown ? Theme.AccentBrush : Theme.Text2);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(eye, shown ? "Sembunyikan kata sandi" : "Tampilkan kata sandi");
            ToolTipService.SetToolTip(eye, shown
                ? "Sembunyikan kata sandi"
                : fromVault && !Active ? "Tampilkan kata sandi (perlu master password atau Windows Hello)" : "Tampilkan kata sandi");
        }
        eye.Click += async (_, _) =>
        {
            if (pb.PasswordRevealMode == PasswordRevealMode.Visible)
            {
                pb.PasswordRevealMode = PasswordRevealMode.Hidden;
                Refresh();
                return;
            }
            if (fromVault && !await EnsureAsync(what, eye)) return;
            pb.PasswordRevealMode = PasswordRevealMode.Visible;
            if (fromVault) _shown.Add(new WeakReference<PasswordBox>(pb));
            Refresh();
        };
        Action changed = () => eye.DispatcherQueue?.TryEnqueue(Refresh);
        Changed += changed;
        pb.Unloaded += (_, _) => { Changed -= changed; pb.PasswordRevealMode = PasswordRevealMode.Hidden; };
        Refresh();
        var g = new Grid { ColumnSpacing = 0 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        if (pb.Width > 0 && !double.IsNaN(pb.Width)) { g.Width = pb.Width + 36; pb.Width = double.NaN; }
        Grid.SetColumn(eye, 1);
        g.Children.Add(pb);
        g.Children.Add(eye);
        return g;
    }
}
