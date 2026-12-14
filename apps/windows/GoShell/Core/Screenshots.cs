using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Security.Cryptography;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.Web.WebView2.Core;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace GoShell;

internal enum ShotKind { View, Window }

/// <summary>
/// Skrinsut GoShell (docs/RENCANA-SKRINSUT.md). Hanya memotret jendela GoShell sendiri dengan merender ulang isinya —
/// tanpa Windows.Graphics.Capture, jadi tidak perlu kapabilitas/izin baru di build Store:
/// XAML lewat <see cref="RenderTargetBitmap"/>, area WebView2 (terminal, diagram) lewat CapturePreviewAsync lalu ditempel.
/// Hasil disimpan terenkripsi (<see cref="ShotFile"/>) di <c>LocalDir\screenshots\yyyy-MM\</c>.
/// </summary>
internal static class Screenshots
{
    private static AppModel M => App.Model;
    private static bool _busy;

    public static string Dir => Path.Combine(Config.LocalDir, "screenshots");

    /// <summary>Klik tombol kamera: terminal aktif bila tab terminal sedang tampil, selain itu tampilan halaman.</summary>
    public static Task QuickAsync(bool copy = false) =>
        M.ActiveSession is { } s ? TakeTerminalAsync(s, copy) : TakeAsync(ShotKind.View, copy);

    /// <summary>Skrinsut area konten (tanpa sidebar) atau seluruh jendela.</summary>
    public static async Task TakeAsync(ShotKind kind, bool copy = false)
    {
        if (!Ready() || App.Window is not { } w) return;
        var target = kind == ShotKind.Window ? w.Content as FrameworkElement : w.ShotContentArea;
        if (target == null || target.ActualWidth < 1 || target.ActualHeight < 1) { M.Flash("Tidak ada tampilan untuk diambil"); return; }
        _busy = true;
        try
        {
            var shown = HideRevealedPasswords(target);
            byte[] png; int pw, ph;
            try
            {
                if (shown.Count > 0) await Task.Delay(80); // beri waktu kolom kata sandi digambar ulang
                (png, pw, ph) = await CaptureElementAsync(target);
            }
            finally { foreach (var pb in shown) pb.PasswordRevealMode = PasswordRevealMode.Visible; }
            var active = M.ActiveSession;
            var meta = new ShotMeta
            {
                Time = DateTimeOffset.Now, Menu = MenuName(), Source = kind == ShotKind.Window ? "jendela" : "tampilan",
                Server = active == null ? null : ServerLabel(active), Tab = active?.Title, Width = pw, Height = ph,
                Text = active == null ? null : await TerminalText(active),
            };
            await SaveAsync(meta, png, copy);
        }
        catch (Exception e) { Fail(e); }
        finally { _busy = false; }
    }

    /// <summary>Skrinsut satu tab terminal (gambar xterm + teks layar yang terlihat, tersaring).</summary>
    public static async Task TakeTerminalAsync(TerminalSession s, bool copy = false)
    {
        if (!Ready()) return;
        _busy = true;
        try
        {
            if (await CaptureTerminal(s) is not { } r) { M.Flash("Terminal belum siap"); return; }
            await SaveAsync(r.Meta, r.Png, copy);
        }
        catch (Exception e) { Fail(e); }
        finally { _busy = false; }
    }

    private static async Task<(ShotMeta Meta, byte[] Png)?> CaptureTerminal(TerminalSession s)
    {
        if (s.View.Visibility != Visibility.Visible) { M.Activate(s); await Task.Delay(250); }
        if (s.View.CoreWebView2 == null || s.View.ActualWidth < 1) return null;
        using var ms = new InMemoryRandomAccessStream();
        await Preview(s.View, ms);
        var png = await ReadAll(ms);
        ms.Seek(0);
        var dec = await BitmapDecoder.CreateAsync(ms);
        var meta = new ShotMeta
        {
            Time = DateTimeOffset.Now, Menu = "Terminal", Source = "terminal", Server = ServerLabel(s), Tab = s.Title,
            Width = (int)dec.PixelWidth, Height = (int)dec.PixelHeight, Text = await TerminalText(s),
        };
        return (meta, png);
    }

    /// <summary>
    /// AGEN-AI: skrinsut tab server milik agen (alat skrinsut_terminal, sesudah persetujuan). Disimpan ke galeri seperti
    /// skrinsut biasa (ditandai nama agen) tanpa flyout. Null bila tab belum siap.
    /// </summary>
    internal static async Task<(string Path, ShotMeta Meta, byte[] Png)?> TakeForAgentAsync(TerminalSession s, string agent, string? note)
    {
        if (_busy || M.Phase != Phase.Main) return null;
        _busy = true;
        try
        {
            if (await CaptureTerminal(s) is not { } r) return null;
            r.Meta.Agent = agent;
            if (!string.IsNullOrWhiteSpace(note)) r.Meta.Note = AgentText.Clip(AgentText.Visible(note).Trim(), 300);
            var key = M.RecordingKey;
            if (key == null) return null;
            string path;
            try { path = await Task.Run(() => ShotFile.Save(Dir, key, r.Meta, r.Png)); }
            finally { CryptographicOperations.ZeroMemory(key); }
            M.Audit("screenshot.take", ShotFile.Id(path), $"Terminal · terminal · {r.Meta.Server} · oleh agen {agent}");
            M.Flash($"🤖 {agent} mengambil skrinsut {r.Meta.Server} (tersimpan di galeri)");
            return (path, r.Meta, r.Png);
        }
        finally { _busy = false; }
    }

    private static bool Ready()
    {
        if (_busy) return false;
        if (M.Phase != Phase.Main) { M.Flash("Buka vault dulu untuk mengambil skrinsut"); return false; }
        return true;
    }

    private static void Fail(Exception e)
    {
        M.Flash("Skrinsut gagal: " + e.Message);
        try { File.AppendAllText(Path.Combine(Config.LocalDir, "error.log"), $"{DateTime.Now:s} skrinsut: {e}\n"); } catch { }
    }

    private static string MenuName() => M.ActiveSession != null ? "Terminal" : M.Section.Title();

    private static string ServerLabel(TerminalSession s) => s.IsLocal ? s.Local!.Name : s.Host.Title();

    private static async Task<string?> TerminalText(TerminalSession s)
    {
        var t = await s.ReadViewportAsync();
        if (string.IsNullOrWhiteSpace(t)) return null;
        t = SecretRedact.Apply(t.TrimEnd());
        return t.Length > 200_000 ? t[^200_000..] : t;
    }

    private static async Task SaveAsync(ShotMeta meta, byte[] png, bool copy)
    {
        var key = M.RecordingKey;
        if (key == null) { M.Flash("Buka vault dulu untuk mengambil skrinsut"); return; }
        string path;
        try { path = await Task.Run(() => ShotFile.Save(Dir, key, meta, png)); }
        finally { CryptographicOperations.ZeroMemory(key); }
        M.Audit("screenshot.take", ShotFile.Id(path), $"{meta.Menu} · {meta.Source}" + (meta.Server is { } sv ? $" · {sv}" : ""));
        if (copy || Settings.Bool(Settings.ShotAutoCopy, false)) await CopyImage(png);
        App.Window?.ShotTaken(path, meta, png, copy || Settings.Bool(Settings.ShotAutoCopy, false));
    }

    // ================================================================ penangkapan

    /// <summary>Render elemen (XAML) lalu tempel isi setiap WebView2 yang terlihat di posisinya. Hasil PNG + ukuran piksel.</summary>
    public static async Task<(byte[] Png, int W, int H)> CaptureElementAsync(FrameworkElement target)
    {
        var rtb = new RenderTargetBitmap();
        await rtb.RenderAsync(target);
        int w = rtb.PixelWidth, h = rtb.PixelHeight;
        if (w <= 0 || h <= 0) throw new InvalidOperationException("tampilan kosong");
        var px = (await rtb.GetPixelsAsync()).ToArray();
        FlattenOnto(px, Theme.Bg.Color);
        var scale = w / target.ActualWidth;
        foreach (var (wv, clip) in VisibleWebViews(target))
        {
            var p = wv.TransformToVisual(target).TransformPoint(new Point(0, 0));
            int x = (int)Math.Round(p.X * scale), y = (int)Math.Round(p.Y * scale);
            int rw = (int)Math.Round(wv.ActualWidth * scale), rh = (int)Math.Round(wv.ActualHeight * scale);
            if (rw <= 0 || rh <= 0) continue;
            byte[] img;
            try { img = await WebViewPixels(wv, rw, rh); }
            catch { continue; } // WebView2 yang belum siap dibiarkan seperti hasil render XAML
            var c = new Rect(clip.X * scale, clip.Y * scale, clip.Width * scale, clip.Height * scale);
            Blit(px, w, h, img, rw, rh, x, y, c);
        }
        return (await EncodePng(px, w, h, scale), w, h);
    }

    /// <summary>WebView2 yang terlihat di dalam <paramref name="root"/> beserta area tampaknya (dipotong ScrollViewer induk),
    /// dalam koordinat root (DIP).</summary>
    private static List<(WebView2 View, Rect Clip)> VisibleWebViews(FrameworkElement root)
    {
        var found = new List<(WebView2, Rect)>();
        void Walk(DependencyObject d, Rect clip)
        {
            if (d is UIElement u && (u.Visibility != Visibility.Visible || u.Opacity <= 0)) return;
            if (d is FrameworkElement fe && d != root && fe is ScrollViewer or ScrollContentPresenter)
                clip = Intersect(clip, Bounds(fe, root));
            if (d is WebView2 wv)
            {
                if (wv.CoreWebView2 != null && wv.ActualWidth > 0 && wv.ActualHeight > 0)
                {
                    var c = Intersect(clip, Bounds(wv, root));
                    if (c.Width > 0 && c.Height > 0) found.Add((wv, c));
                }
                return;
            }
            var n = VisualTreeHelper.GetChildrenCount(d);
            for (var i = 0; i < n; i++) Walk(VisualTreeHelper.GetChild(d, i), clip);
        }
        Walk(root, new Rect(0, 0, root.ActualWidth, root.ActualHeight));
        return found;
    }

    private static Rect Bounds(FrameworkElement e, UIElement root)
    {
        var p = e.TransformToVisual(root).TransformPoint(new Point(0, 0));
        return new Rect(p.X, p.Y, e.ActualWidth, e.ActualHeight);
    }

    private static Rect Intersect(Rect a, Rect b)
    {
        double x1 = Math.Max(a.X, b.X), y1 = Math.Max(a.Y, b.Y);
        double x2 = Math.Min(a.X + a.Width, b.X + b.Width), y2 = Math.Min(a.Y + a.Height, b.Y + b.Height);
        return x2 > x1 && y2 > y1 ? new Rect(x1, y1, x2 - x1, y2 - y1) : new Rect(0, 0, 0, 0);
    }

    /// <summary>CapturePreviewAsync dengan batas waktu (WebView2 yang tidak sedang dirender bisa tidak pernah menjawab).</summary>
    private static Task Preview(WebView2 wv, IRandomAccessStream ms) =>
        wv.CoreWebView2.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png, ms).AsTask().WaitAsync(TimeSpan.FromSeconds(5));

    private static async Task<byte[]> WebViewPixels(WebView2 wv, int w, int h)
    {
        using var ms = new InMemoryRandomAccessStream();
        await Preview(wv, ms);
        ms.Seek(0);
        var dec = await BitmapDecoder.CreateAsync(ms);
        var tf = new BitmapTransform { ScaledWidth = (uint)w, ScaledHeight = (uint)h, InterpolationMode = BitmapInterpolationMode.Fant };
        var pd = await dec.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, tf,
            ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        var img = pd.DetachPixelData();
        FlattenOnto(img, Theme.Bg.Color);
        return img;
    }

    /// <summary>Tempel gambar src (sw×sh) di (x,y) pada dst (dw×dh), hanya di dalam <paramref name="clip"/> (piksel).</summary>
    private static void Blit(byte[] dst, int dw, int dh, byte[] src, int sw, int sh, int x, int y, Rect clip)
    {
        int x0 = Math.Max(Math.Max(x, 0), (int)Math.Floor(clip.X)), y0 = Math.Max(Math.Max(y, 0), (int)Math.Floor(clip.Y));
        int x1 = Math.Min(Math.Min(x + sw, dw), (int)Math.Ceiling(clip.X + clip.Width));
        int y1 = Math.Min(Math.Min(y + sh, dh), (int)Math.Ceiling(clip.Y + clip.Height));
        if (x1 <= x0 || y1 <= y0) return;
        for (var row = y0; row < y1; row++)
            System.Buffer.BlockCopy(src, ((row - y) * sw + (x0 - x)) * 4, dst, (row * dw + x0) * 4, (x1 - x0) * 4);
    }

    /// <summary>BGRA premultiplied → opak di atas warna latar (area transparan tidak menjadi hitam di PNG).</summary>
    private static void FlattenOnto(byte[] px, Windows.UI.Color bg)
    {
        for (var i = 0; i < px.Length; i += 4)
        {
            var a = px[i + 3];
            if (a == 255) continue;
            var k = 255 - a;
            px[i] = (byte)(px[i] + bg.B * k / 255);
            px[i + 1] = (byte)(px[i + 1] + bg.G * k / 255);
            px[i + 2] = (byte)(px[i + 2] + bg.R * k / 255);
            px[i + 3] = 255;
        }
    }

    /// <summary>PNG → piksel BGRA opak (untuk penyunting galeri).</summary>
    public static async Task<(byte[] Px, int W, int H)> DecodePixels(byte[] png)
    {
        using var ms = new InMemoryRandomAccessStream();
        await ms.WriteAsync(png.AsBuffer());
        ms.Seek(0);
        var dec = await BitmapDecoder.CreateAsync(ms);
        var pd = await dec.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, new BitmapTransform(),
            ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        var px = pd.DetachPixelData();
        FlattenOnto(px, Theme.Bg.Color);
        return (px, (int)dec.PixelWidth, (int)dec.PixelHeight);
    }

    public static Task<byte[]> EncodePng(byte[] px, int w, int h) => EncodePng(px, w, h, 1);

    private static async Task<byte[]> EncodePng(byte[] px, int w, int h, double scale)
    {
        using var ms = new InMemoryRandomAccessStream();
        var enc = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, ms);
        enc.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, (uint)w, (uint)h, 96 * scale, 96 * scale, px);
        await enc.FlushAsync();
        return await ReadAll(ms);
    }

    private static async Task<byte[]> ReadAll(IRandomAccessStream s)
    {
        s.Seek(0);
        var buf = new Windows.Storage.Streams.Buffer((uint)s.Size);
        await s.ReadAsync(buf, (uint)s.Size, InputStreamOptions.None);
        return buf.ToArray();
    }

    /// <summary>Kolom kata sandi yang sedang ditampilkan disembunyikan selama pengambilan.</summary>
    private static List<PasswordBox> HideRevealedPasswords(DependencyObject root)
    {
        var list = new List<PasswordBox>();
        void Walk(DependencyObject d)
        {
            if (d is PasswordBox pb && pb.PasswordRevealMode == PasswordRevealMode.Visible)
            {
                pb.PasswordRevealMode = PasswordRevealMode.Hidden;
                list.Add(pb);
            }
            var n = VisualTreeHelper.GetChildrenCount(d);
            for (var i = 0; i < n; i++) Walk(VisualTreeHelper.GetChild(d, i));
        }
        Walk(root);
        return list;
    }

    // ================================================================ clipboard, galeri, pemeliharaan

    /// <summary>Salin PNG ke clipboard (tidak masuk riwayat / clipboard awan karena bisa berisi data sensitif).</summary>
    public static async Task CopyImage(byte[] png)
    {
        try
        {
            var ms = new InMemoryRandomAccessStream();
            await ms.WriteAsync(png.AsBuffer());
            ms.Seek(0);
            var dp = new Windows.ApplicationModel.DataTransfer.DataPackage();
            dp.SetBitmap(RandomAccessStreamReference.CreateFromStream(ms));
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContentWithOptions(dp,
                new Windows.ApplicationModel.DataTransfer.ClipboardContentOptions { IsAllowedInHistory = false, IsRoamable = false });
        }
        catch (Exception e) { M.Flash("Gagal menyalin gambar: " + e.Message); }
    }

    public static async Task<BitmapImage> ToImage(byte[] png, int decodeWidth = 0)
    {
        var bi = new BitmapImage();
        if (decodeWidth > 0) bi.DecodePixelWidth = decodeWidth;
        using var ms = new InMemoryRandomAccessStream();
        await ms.WriteAsync(png.AsBuffer());
        ms.Seek(0);
        await bi.SetSourceAsync(ms);
        return bi;
    }

    /// <summary>Hapus skrinsut lama (umur & batas total di Akun → Penyimpanan log). Dipanggil LogMaintenance.</summary>
    public static void Cleanup()
    {
        try
        {
            var dir = Dir;
            if (!Directory.Exists(dir)) return;
            var files = ShotFile.List(dir).Select(f => new FileInfo(f)).Select(f => (f.FullName, f.Length, f.LastWriteTimeUtc)).ToList();
            var days = Settings.Int(Settings.ShotRetentionDays, 90);
            var gone = ShotFile.Expired(files, days, Settings.Int(Settings.ShotMaxTotalMb, 1024) * 1024L * 1024L, DateTime.UtcNow);
            var deleted = 0;
            foreach (var f in gone) { try { File.Delete(f); deleted++; } catch { } }
            foreach (var sub in Directory.GetDirectories(dir))
                try { if (!Directory.EnumerateFileSystemEntries(sub).Any()) Directory.Delete(sub); } catch { }
            if (deleted > 0) App.Model?.Audit("screenshot.cleanup", dir, $"{deleted} skrinsut dihapus otomatis (umur > {days} hari / batas total)");
        }
        catch { }
    }
}
