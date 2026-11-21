using System;
using System.Collections.Concurrent;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Ikon kartu host. Pilihan global di Pengaturan (<see cref="Settings.HostIcon"/>) dan bisa ditimpa per host
/// (<c>Host.Icon</c>): <c>default</c> (ikon server), <c>os</c> (otomatis sesuai OS server yang terdeteksi),
/// <c>glyph:&lt;kode&gt;</c> (ikon bawaan tertentu), atau <c>image:&lt;data URL&gt;</c> (gambar kecil).
/// </summary>
internal static class HostIcons
{
    public static string Global => Settings.Str(Settings.HostIcon) is { Length: > 0 } g ? g : "default";

    public static string Effective(Host h) => h.Icon is { Length: > 0 } i ? i : Global;

    /// <summary>Ikon bawaan yang bisa dipilih.</summary>
    public static readonly (string Glyph, string Name)[] Glyphs =
    [
        (G.Server, "Server"), (G.Globe, "Web"), (G.Database, "Database"), (G.Cloud, "Cloud"), (G.Terminal, "Terminal"),
        (G.Code, "Kode"), (G.Shield, "Keamanan"), (G.Home, "Rumah"), (G.Lock, "Kunci"), (G.Bolt, "Cepat"),
        (G.Apps, "Aplikasi"), (G.Folder, "File"), (G.Sync, "Sinkron"), (G.Forward, "Gateway"), (G.Heart, "Favorit"), (G.Sparkle, "Spesial"),
    ];

    /// <summary>OS → (singkatan, warna) untuk ikon otomatis.</summary>
    private static readonly (string Match, string Abbr, string Color)[] OsStyles =
    [
        ("ubuntu", "Ub", "#E95420"), ("debian", "Deb", "#A80030"), ("rocky", "Ro", "#10B981"), ("alma", "Al", "#0F4266"),
        ("centos", "Cen", "#932279"), ("red hat", "RH", "#EE0000"), ("rhel", "RH", "#EE0000"), ("fedora", "Fe", "#294172"),
        ("oracle", "OL", "#C74634"), ("amazon", "AL", "#FF9900"), ("suse", "SU", "#73BA25"), ("alpine", "Alp", "#0D597F"),
        ("arch", "Ar", "#1793D1"), ("mint", "Mi", "#87CF3E"), ("kali", "Ka", "#367BF0"), ("raspbian", "Pi", "#C51A4A"),
        ("freebsd", "BSD", "#AB2B28"), ("openbsd", "BSD", "#F2CA30"), ("mac", "mac", "#8E8E93"), ("proxmox", "PVE", "#E57000"),
        ("mikrotik", "MT", "#293239"), ("routeros", "MT", "#293239"), ("windows", "Win", "#0078D4"), ("linux", "Lnx", "#F5C211"),
    ];

    public static (string Abbr, string Color)? OsStyle(string? os)
    {
        if (string.IsNullOrWhiteSpace(os)) return null;
        var l = os.ToLowerInvariant();
        foreach (var (m, a, c) in OsStyles) if (l.Contains(m)) return (a, c);
        return null;
    }

    /// <summary>
    /// Tag OS ringkas dari nama lengkap: "Ubuntu 24.04.1 LTS" → "Ubuntu 24.04", "Debian GNU/Linux 12 (bookworm)" →
    /// "Debian 12", "Rocky Linux 9.3 (Blue Onyx)" → "Rocky 9.3". Null bila tidak dikenali.
    /// </summary>
    public static string? OsTag(string? os)
    {
        if (string.IsNullOrWhiteSpace(os)) return null;
        var clean = Regex.Replace(os, @"\(.*?\)", " ");
        clean = Regex.Replace(clean, @"\b(GNU/Linux|Linux|Server|LTS|release)\b", " ", RegexOptions.IgnoreCase);
        var name = clean.Split(' ', StringSplitOptions.RemoveEmptyEntries).FirstOrDefault(w => !char.IsDigit(w[0]));
        if (name == null) return null;
        if (name.Equals("Red", StringComparison.OrdinalIgnoreCase)) name = "RHEL";
        var ver = Regex.Match(clean, @"\b(\d+)(\.\d+)?").Value;
        var tag = (name + (ver.Length > 0 ? " " + ver : "")).Trim();
        return tag.Length is > 0 and <= 40 ? tag : null;
    }

    private static readonly ConcurrentDictionary<int, BitmapImage> ImageCache = new();

    private static BitmapImage? Bitmap(string dataUrl)
    {
        var key = dataUrl.GetHashCode();
        if (ImageCache.TryGetValue(key, out var cached)) return cached;
        try
        {
            var b64 = dataUrl[(dataUrl.IndexOf(',') + 1)..];
            var bytes = Convert.FromBase64String(b64);
            var bmp = new BitmapImage();
            using var ms = new MemoryStream(bytes);
            bmp.SetSource(ms.AsRandomAccessStream());
            ImageCache[key] = bmp;
            return bmp;
        }
        catch { return null; }
    }

    /// <summary>Isi kotak ikon + latar (gradien) untuk host.</summary>
    public static (UIElement Child, Brush Background) Render(Host h, double size, bool selected)
    {
        var fg = Theme.Brush("#000000", 0.72);
        if (selected) return (new FontIcon { Glyph = G.Check, FontSize = size * 0.38, Foreground = fg }, Theme.BrandGradient);
        var mode = Effective(h);
        if (mode.StartsWith("image:") && Bitmap(mode[6..]) is { } bmp)
        {
            var img = new Image { Source = bmp, Stretch = Stretch.UniformToFill, Width = size, Height = size };
            return (new Border { CornerRadius = new CornerRadius(size * 0.28), Child = img }, Theme.TintGradient(h.Color));
        }
        if (mode.StartsWith("glyph:") && mode.Length > 6)
            return (new FontIcon { Glyph = mode[6..], FontSize = size * 0.38, Foreground = fg }, Theme.TintGradient(h.Color));
        if (mode == "os" && OsStyle(h.Os) is { } os)
            return (new TextBlock
            {
                Text = os.Abbr, FontSize = size * (os.Abbr.Length > 2 ? 0.27 : 0.34), FontWeight = FontWeights.Bold,
                Foreground = Theme.Brush("#FFFFFF"), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center
            }, Theme.TintGradient(os.Color));
        return (new FontIcon { Glyph = G.Server, FontSize = size * 0.38, Foreground = fg }, Theme.TintGradient(h.Color));
    }

    public static string Describe(string? mode) => mode switch
    {
        null or "" => "Ikuti pengaturan global",
        "default" => "Default (ikon server)",
        "os" => "Otomatis sesuai OS server",
        var m when m.StartsWith("glyph:") => "Ikon " + (Glyphs.FirstOrDefault(g => g.Glyph == m[6..]).Name ?? "tertentu"),
        var m when m.StartsWith("image:") => "Gambar",
        _ => "Default",
    };

    /// <summary>
    /// Dialog pilih ikon. <paramref name="perHost"/> menambahkan opsi "ikuti pengaturan global".
    /// Mengembalikan nilai baru ("" = ikuti global), atau null bila dibatalkan.
    /// </summary>
    public static async Task<string?> Pick(string? current, bool perHost)
    {
        string? result = null;
        var col = Ui.Col(10);
        ContentDialog d = null!;
        void Choose(string v) { result = v; d.Hide(); }
        if (perHost) col.Children.Add(Ui.Secondary("Ikuti pengaturan global (" + Describe(Global) + ")", null, () => Choose("")));
        col.Children.Add(Ui.Row(8,
            Ui.Secondary("Default", G.Server, () => Choose("default")),
            Ui.Secondary("Otomatis sesuai OS", G.Sparkle, () => Choose("os"))));
        col.Children.Add(Ui.Secondary("Ikon tertentu:", 12));
        var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 52, ItemHeight = 52, MaximumRowsOrColumns = 8 };
        foreach (var (glyph, name) in Glyphs)
        {
            var b = Ui.IconBtn(glyph, name, () => Choose("glyph:" + glyph), size: 18);
            b.Width = 46; b.Height = 46;
            if (current == "glyph:" + glyph) b.BorderBrush = Theme.AccentBrush;
            grid.Children.Add(b);
        }
        col.Children.Add(grid);
        var err = Ui.Text("", 11.5, fg: Theme.Brush(Theme.Orange), wrap: true);
        col.Children.Add(Ui.Row(8, Ui.Secondary("Pilih gambar…", G.Folder, async () =>
        {
            var url = await PickImage();
            if (url == null) return;
            if (url.StartsWith("!")) { err.Text = url[1..]; return; }
            Choose("image:" + url);
        }), Ui.Secondary("PNG/JPG, otomatis diperkecil ke 64×64", 11)));
        col.Children.Add(err);
        d = Ui.Dialog("Pilih ikon host", col.With(c => c.Width = 440), null);
        await d.ShowAsync();
        return result;
    }

    /// <summary>Pilih gambar lalu perkecil ke 64×64 PNG (data URL). "!pesan" bila gagal.</summary>
    private static async Task<string?> PickImage()
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        foreach (var ext in new[] { ".png", ".jpg", ".jpeg" }) picker.FileTypeFilter.Add(ext);
        var f = await picker.PickSingleFileAsync();
        if (f == null) return null;
        try
        {
            using var src = await f.OpenReadAsync();
            var dec = await Windows.Graphics.Imaging.BitmapDecoder.CreateAsync(src);
            var mem = new Windows.Storage.Streams.InMemoryRandomAccessStream();
            var enc = await Windows.Graphics.Imaging.BitmapEncoder.CreateForTranscodingAsync(mem, dec);
            var scale = 64.0 / Math.Max(dec.PixelWidth, dec.PixelHeight);
            enc.BitmapTransform.ScaledWidth = (uint)Math.Max(1, Math.Round(dec.PixelWidth * Math.Min(1, scale)));
            enc.BitmapTransform.ScaledHeight = (uint)Math.Max(1, Math.Round(dec.PixelHeight * Math.Min(1, scale)));
            enc.BitmapTransform.InterpolationMode = Windows.Graphics.Imaging.BitmapInterpolationMode.Fant;
            await enc.FlushAsync();
            // Transcode mempertahankan format asal; paksa PNG agar seragam
            mem.Seek(0);
            var dec2 = await Windows.Graphics.Imaging.BitmapDecoder.CreateAsync(mem);
            var px = await dec2.GetSoftwareBitmapAsync(Windows.Graphics.Imaging.BitmapPixelFormat.Bgra8, Windows.Graphics.Imaging.BitmapAlphaMode.Premultiplied);
            var png = new Windows.Storage.Streams.InMemoryRandomAccessStream();
            var enc2 = await Windows.Graphics.Imaging.BitmapEncoder.CreateAsync(Windows.Graphics.Imaging.BitmapEncoder.PngEncoderId, png);
            enc2.SetSoftwareBitmap(px);
            await enc2.FlushAsync();
            var bytes = new byte[png.Size];
            png.Seek(0);
            using (var rs = png.AsStreamForRead()) await rs.ReadExactlyAsync(bytes);
            var url = "data:image/png;base64," + Convert.ToBase64String(bytes);
            return url.Length > 96 * 1024 ? "!Gambar terlalu besar setelah diperkecil" : url;
        }
        catch (Exception e) { return "!Gambar tidak bisa dibaca: " + e.Message; }
    }
}
