using System;
using System.Linq;
using System.Numerics;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Composition;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.UI;
using Windows.UI.Text;

namespace GoShell;

/// <summary>Pembuat elemen UI kecil supaya halaman bisa ditulis ringkas dalam C#.</summary>
internal static class Ui
{
    public static T With<T>(this T e, Action<T> a) { a(e); return e; }

    public static TextBlock Text(string s, double size = 13, FontWeight? weight = null, Brush? fg = null, bool wrap = false, bool mono = false)
    {
        var t = new TextBlock { Text = s, FontSize = size, Foreground = fg ?? Theme.Text, VerticalAlignment = VerticalAlignment.Center };
        if (weight is { } w) t.FontWeight = w;
        if (wrap) t.TextWrapping = TextWrapping.WrapWholeWords; else t.TextTrimming = TextTrimming.CharacterEllipsis;
        if (mono) t.FontFamily = Theme.MonoFont;
        return t;
    }

    public static TextBlock Title(string s, double size = 26) => Text(s, size, FontWeights.Bold);
    public static TextBlock Secondary(string s, double size = 13, bool wrap = false) => Text(s, size, fg: Theme.Text2, wrap: wrap);
    public static TextBlock Caps(string s) => new()
    {
        Text = s.ToUpperInvariant(), FontSize = 10.5, FontWeight = FontWeights.SemiBold, CharacterSpacing = 120,
        Foreground = Theme.Text3, VerticalAlignment = VerticalAlignment.Center
    };

    public static FontIcon Icon(string glyph, double size = 14, Brush? fg = null) => new()
    {
        Glyph = glyph, FontSize = size, Foreground = fg ?? Theme.Text, VerticalAlignment = VerticalAlignment.Center
    };

    public static StackPanel Row(double spacing, params UIElement?[] kids)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, Spacing = spacing, VerticalAlignment = VerticalAlignment.Center };
        foreach (var k in kids) if (k != null) p.Children.Add(k);
        return p;
    }

    public static StackPanel Col(double spacing, params UIElement?[] kids)
    {
        var p = new StackPanel { Orientation = Orientation.Vertical, Spacing = spacing };
        foreach (var k in kids) if (k != null) p.Children.Add(k);
        return p;
    }

    /// <summary>Grid satu baris dengan definisi kolom, mis. "Auto,*,Auto".</summary>
    public static Grid Columns(string spec, double spacing, params UIElement?[] kids)
    {
        var g = new Grid { ColumnSpacing = spacing };
        foreach (var part in spec.Split(','))
        {
            var p = part.Trim();
            g.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = p == "Auto" ? GridLength.Auto
                    : p.EndsWith('*') ? new GridLength(p.Length == 1 ? 1 : double.Parse(p[..^1]), GridUnitType.Star)
                    : new GridLength(double.Parse(p))
            });
        }
        for (int i = 0; i < kids.Length; i++)
        {
            if (kids[i] is not FrameworkElement k) continue;
            Grid.SetColumn(k, i);
            g.Children.Add(k);
        }
        return g;
    }

    public static Grid Rows(string spec, double spacing, params UIElement?[] kids)
    {
        var g = new Grid { RowSpacing = spacing };
        foreach (var part in spec.Split(','))
        {
            var p = part.Trim();
            g.RowDefinitions.Add(new RowDefinition
            {
                Height = p == "Auto" ? GridLength.Auto
                    : p.EndsWith('*') ? new GridLength(p.Length == 1 ? 1 : double.Parse(p[..^1]), GridUnitType.Star)
                    : new GridLength(double.Parse(p))
            });
        }
        for (int i = 0; i < kids.Length; i++)
        {
            if (kids[i] is not FrameworkElement k) continue;
            Grid.SetRow(k, i);
            g.Children.Add(k);
        }
        return g;
    }

    public static Border Card(UIElement child, double pad = 16, double radius = 14) => new()
    {
        Child = child, Padding = new Thickness(pad), CornerRadius = new CornerRadius(radius),
        Background = Theme.Card, BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1)
    };

    /// <summary>Kartu yang sedikit terangkat saat disorot.</summary>
    public static Border HoverCard(UIElement child, double pad = 12, double radius = 12)
    {
        var b = Card(child, pad, radius);
        b.PointerEntered += (_, _) => { b.Background = Theme.CardHover; b.BorderBrush = Theme.Ink(0.14); };
        b.PointerExited += (_, _) => { b.Background = Theme.Card; b.BorderBrush = Theme.CardStroke; };
        return b;
    }

    public static Border Badge(string text, string hex = Theme.Accent) => new()
    {
        Background = Theme.Brush(hex, 0.15), CornerRadius = new CornerRadius(6), Padding = new Thickness(6, 1, 6, 2),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock { Text = text, FontSize = 10, FontWeight = FontWeights.SemiBold, Foreground = Theme.Brush(hex), CharacterSpacing = 40 }
    };

    public static Border Pill(string text, Brush? fg = null) => new()
    {
        Background = Theme.Ink(0.08), CornerRadius = new CornerRadius(9), Padding = new Thickness(7, 1, 7, 2),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock { Text = text, FontSize = 10.5, FontWeight = FontWeights.SemiBold, Foreground = fg ?? Theme.Text2 }
    };

    private static UIElement Label(string text, string? glyph, Brush fg)
    {
        if (glyph == null) return new TextBlock { Text = text, Foreground = fg, FontWeight = FontWeights.SemiBold };
        if (string.IsNullOrEmpty(text)) return Icon(glyph, 13, fg);
        return Row(7, Icon(glyph, 13, fg), new TextBlock { Text = text, Foreground = fg, FontWeight = FontWeights.SemiBold });
    }

    /// <summary>Tombol utama: gradien brand, teks gelap.</summary>
    public static Button Primary(string text, string? glyph, Action click, bool large = false)
    {
        var fg = new SolidColorBrush(Color.FromArgb(220, 6, 18, 16));
        var b = new Button
        {
            Content = Label(text, glyph, fg), Background = Theme.BrandGradient, Foreground = fg, BorderThickness = new Thickness(0),
            CornerRadius = new CornerRadius(large ? 10 : 8), Padding = large ? new Thickness(18, 10, 18, 10) : new Thickness(12, 6, 12, 7),
            FontWeight = FontWeights.SemiBold
        };
        var hover = Theme.BrandGradient;
        hover.Opacity = 0.88;
        b.Resources["ButtonBackgroundPointerOver"] = hover;
        b.Resources["ButtonBackgroundPressed"] = Theme.BrandGradient.With(g => g.Opacity = 0.75);
        b.Resources["ButtonForegroundPointerOver"] = fg;
        b.Resources["ButtonForegroundPressed"] = fg;
        b.Resources["ButtonBackgroundDisabled"] = Theme.BrandGradient.With(g => g.Opacity = 0.4);
        b.Click += (_, _) => click();
        return b;
    }

    public static Button Secondary(string text, string? glyph, Action click, Brush? fg = null)
    {
        var f = fg ?? Theme.Text;
        var b = new Button
        {
            Content = Label(text, glyph, f), Background = Theme.Ink(0.07), BorderBrush = Theme.Ink(0.08), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8), Padding = new Thickness(12, 6, 12, 7), Foreground = f
        };
        b.Resources["ButtonBackgroundPointerOver"] = Theme.Ink(0.12);
        b.Resources["ButtonBackgroundPressed"] = Theme.Ink(0.16);
        b.Resources["ButtonForegroundPointerOver"] = f;
        b.Click += (_, _) => click();
        return b;
    }

    public static Button IconBtn(string glyph, string tip, Action click, Brush? fg = null, double size = 13)
    {
        var b = new Button
        {
            Content = Icon(glyph, size, fg ?? Theme.Text2), Background = new SolidColorBrush(Colors.Transparent),
            BorderThickness = new Thickness(0), Padding = new Thickness(7), CornerRadius = new CornerRadius(7), MinWidth = 0, MinHeight = 0
        };
        b.Resources["ButtonBackgroundPointerOver"] = Theme.Ink(0.08);
        b.Resources["ButtonBackgroundPressed"] = Theme.Ink(0.12);
        ToolTipService.SetToolTip(b, tip);
        // Tombol ikon tanpa teks: nama untuk pembaca layar & UI Automation diambil dari tooltip
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
        b.Click += (_, _) => click();
        return b;
    }

    /// <summary>Tombol datar transparan berisi elemen bebas.</summary>
    public static Button Plain(UIElement content, Action click, Thickness? pad = null)
    {
        var b = new Button
        {
            Content = content, Background = new SolidColorBrush(Colors.Transparent), BorderThickness = new Thickness(0),
            Padding = pad ?? new Thickness(8, 6, 8, 6), CornerRadius = new CornerRadius(8),
            HorizontalContentAlignment = HorizontalAlignment.Stretch, MinWidth = 0, MinHeight = 0
        };
        b.Resources["ButtonBackgroundPointerOver"] = Theme.Ink(0.06);
        b.Resources["ButtonBackgroundPressed"] = Theme.Ink(0.1);
        b.Click += (_, _) => click();
        return b;
    }

    public static TextBox Field(string placeholder, string text = "", bool mono = false, double? width = null)
    {
        var t = new TextBox { PlaceholderText = placeholder, Text = text };
        if (mono) t.FontFamily = Theme.MonoFont;
        if (width is { } w) t.Width = w;
        return t;
    }

    public static NumberBox Number(double value, double min = 0, double max = 65535, double width = 110) => new()
    {
        Value = value, Minimum = min, Maximum = max, Width = width, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Hidden,
        NumberFormatter = new Windows.Globalization.NumberFormatting.DecimalFormatter { FractionDigits = 0, IsGrouped = false }
    };

    public static AutoSuggestBox Search(string placeholder, string text, Action<string> changed, double width = 220)
    {
        var s = new AutoSuggestBox { PlaceholderText = placeholder, Text = text, Width = width, QueryIcon = new SymbolIcon(Symbol.Find) };
        s.TextChanged += (_, a) => { if (a.Reason == AutoSuggestionBoxTextChangeReason.UserInput) changed(s.Text); };
        return s;
    }

    /// <summary>Panel yang membungkus elemen ke baris baru bila lebar layar/jendela sempit (anti-terpotong).</summary>
    internal sealed class WrapLayoutPanel : Panel
    {
        public double HorizontalSpacing { get; set; } = 6;
        public double VerticalSpacing { get; set; } = 6;
        public bool RightAlign { get; set; }

        protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size availableSize)
        {
            double maxW = double.IsInfinity(availableSize.Width) ? double.MaxValue : availableSize.Width;
            double lineW = 0, lineH = 0, totalW = 0, totalH = 0;
            foreach (var child in Children)
            {
                if (child.Visibility == Visibility.Collapsed) continue;
                child.Measure(new Windows.Foundation.Size(maxW, availableSize.Height));
                var sz = child.DesiredSize;
                if (lineW > 0 && lineW + HorizontalSpacing + sz.Width > maxW)
                {
                    totalW = Math.Max(totalW, lineW);
                    totalH += lineH + VerticalSpacing;
                    lineW = sz.Width;
                    lineH = sz.Height;
                }
                else
                {
                    lineW = lineW == 0 ? sz.Width : lineW + HorizontalSpacing + sz.Width;
                    lineH = Math.Max(lineH, sz.Height);
                }
            }
            totalW = Math.Max(totalW, lineW);
            totalH += lineH;
            return new Windows.Foundation.Size(totalW, totalH);
        }

        protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size finalSize)
        {
            var lines = new System.Collections.Generic.List<(System.Collections.Generic.List<UIElement> Items, double Width, double Height)>();
            var cur = new System.Collections.Generic.List<UIElement>();
            double lineW = 0, lineH = 0;
            foreach (var child in Children)
            {
                if (child.Visibility == Visibility.Collapsed) continue;
                var sz = child.DesiredSize;
                if (cur.Count > 0 && lineW + HorizontalSpacing + sz.Width > finalSize.Width + 0.5)
                {
                    lines.Add((cur, lineW, lineH));
                    cur = [child];
                    lineW = sz.Width;
                    lineH = sz.Height;
                }
                else
                {
                    cur.Add(child);
                    lineW = cur.Count == 1 ? sz.Width : lineW + HorizontalSpacing + sz.Width;
                    lineH = Math.Max(lineH, sz.Height);
                }
            }
            if (cur.Count > 0) lines.Add((cur, lineW, lineH));

            double y = 0;
            foreach (var (items, w, h) in lines)
            {
                double x = RightAlign && finalSize.Width > w ? finalSize.Width - w : 0;
                foreach (var child in items)
                {
                    var sz = child.DesiredSize;
                    double cy = y + Math.Max(0, (h - sz.Height) / 2);
                    child.Arrange(new Windows.Foundation.Rect((float)x, (float)cy, (float)sz.Width, (float)sz.Height));
                    x += sz.Width + HorizontalSpacing;
                }
                y += h + VerticalSpacing;
            }
            return finalSize;
        }
    }

    public static Panel Wrap(double hSpacing = 6, double vSpacing = 6, bool rightAlign = false, params UIElement?[] kids)
    {
        var p = new WrapLayoutPanel { HorizontalSpacing = hSpacing, VerticalSpacing = vSpacing, RightAlign = rightAlign };
        foreach (var k in kids) if (k != null) p.Children.Add(k);
        return p;
    }

    /// <summary>Tombol ikon berkotak rapi (konsisten untuk toolbar header yang responsif).</summary>
    public static Button ToolIcon(string glyph, string tip, Action click, Brush? fg = null, bool active = false)
    {
        var b = IconBtn(glyph, tip, click, active ? Theme.AccentBrush : fg, 13.5);
        b.Background = active ? Theme.Brush(Theme.Accent, 0.14) : Theme.Ink(0.07);
        b.BorderBrush = active ? Theme.Brush(Theme.Accent, 0.4) : Theme.Ink(0.08);
        b.BorderThickness = new Thickness(1);
        b.CornerRadius = new CornerRadius(8);
        b.Padding = new Thickness(8, 7, 8, 7);
        return b;
    }

    /// <summary>Header halaman responsif: otomatis membungkus tombol ke baris baru bila jendela sempit.</summary>
    public static Grid Header(string title, string subtitle, params UIElement?[] trailing)
    {
        var left = Col(2, Title(title), Secondary(subtitle).With(t => t.TextWrapping = TextWrapping.WrapWholeWords));
        left.MinWidth = 160;
        var right = Wrap(6, 6, true, trailing);
        right.VerticalAlignment = VerticalAlignment.Center;
        var g = new Grid { ColumnSpacing = 14, RowSpacing = 10 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(left, 0); Grid.SetColumn(left, 0);
        Grid.SetRow(right, 0); Grid.SetColumn(right, 1);
        g.Children.Add(left);
        g.Children.Add(right);
        g.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 760;
            Grid.SetRow(right, narrow ? 1 : 0);
            Grid.SetColumn(right, narrow ? 0 : 1);
            Grid.SetColumnSpan(right, narrow ? 2 : 1);
            if (right is WrapLayoutPanel wp) wp.RightAlign = !narrow;
        };
        return g;
    }

    public static UIElement EmptyState(string glyph, string title, string text, UIElement? action = null)
    {
        var icon = new Border
        {
            Width = 76, Height = 76, CornerRadius = new CornerRadius(22), Background = Theme.Ink(0.05), HorizontalAlignment = HorizontalAlignment.Center,
            Child = new FontIcon { Glyph = glyph, FontSize = 32, Foreground = Theme.BrandGradient }
        };
        var p = Col(10, icon, Text(title, 18, FontWeights.Bold).With(t => t.HorizontalAlignment = HorizontalAlignment.Center),
            Secondary(text, 13, true).With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.TextAlignment = TextAlignment.Center; t.MaxWidth = 380; }));
        if (action is FrameworkElement a) { a.HorizontalAlignment = HorizontalAlignment.Center; a.Margin = new Thickness(0, 8, 0, 0); p.Children.Add(a); }
        p.Margin = new Thickness(0, 60, 0, 0);
        p.HorizontalAlignment = HorizontalAlignment.Center;
        Float(icon);
        return p;
    }

    /// <summary>Ikon berkotak gradien (seperti ikon menu sidebar).</summary>
    public static Border TintIcon(string glyph, string hex, double size = 24, double glyphSize = 12, double radius = 7) => new()
    {
        Width = size, Height = size, CornerRadius = new CornerRadius(radius), Background = Theme.TintGradient(hex),
        Child = new FontIcon { Glyph = glyph, FontSize = glyphSize, Foreground = new SolidColorBrush(Colors.White) }
    };

    public static Border Avatar(string? name, string? email, double size)
    {
        var s = (name ?? email ?? "?").Trim();
        var initial = s.Length > 0 ? s[..1].ToUpperInvariant() : "?";
        return new Border
        {
            Width = size, Height = size, CornerRadius = new CornerRadius(size / 2), Background = email == null ? Theme.Ink(0.1) : Theme.BrandGradient,
            Child = email == null
                ? new FontIcon { Glyph = G.Person, FontSize = size * 0.45, Foreground = Theme.Text2 }
                : new TextBlock { Text = initial, FontSize = size * 0.42, FontWeight = FontWeights.Bold, Foreground = new SolidColorBrush(Color.FromArgb(210, 0, 0, 0)), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
        };
    }

    public static ScrollViewer Scroll(UIElement content, double pad = 28) => new()
    {
        Content = new Border { Child = content, Padding = new Thickness(pad) },
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollMode = ScrollMode.Disabled
    };

    /// <summary>
    /// Tata letak halaman: header (judul + toolbar) tetap di atas, hanya <paramref name="body"/> yang menggulir.
    /// Jarak header→isi sama dengan <c>Scroll(Col(gap, header, body))</c> agar tampilan awal tidak berubah.
    /// </summary>
    public static Grid Page(UIElement header, UIElement body, double gap = 22, double pad = 28, double padTop = 28, double padBottom = 28)
    {
        const double headGap = 14; // sisa jarak di bawah header; isi terpotong di garis ini saat digulir
        var top = new Border { Child = header, Padding = new Thickness(pad, padTop, pad, Math.Min(gap, headGap)) };
        var scroll = new ScrollViewer
        {
            Content = new Border { Child = body, Padding = new Thickness(pad, Math.Max(0, gap - headGap), pad, padBottom) },
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollMode = ScrollMode.Disabled
        };
        return Rows("Auto,*", 0, top, scroll);
    }

    public static Border Divider() => new() { Height = 1, Background = Theme.Ink(0.07) };

    /// <summary>Saklar segmen (mis. Password / SSH Key / Agent).</summary>
    public static Grid Segmented(string[] labels, int selected, Action<int> changed)
    {
        var g = new Grid { Background = Theme.Ink(0.06), CornerRadius = new CornerRadius(9), Padding = new Thickness(3), ColumnSpacing = 2 };
        for (int i = 0; i < labels.Length; i++)
        {
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var idx = i;
            var on = i == selected;
            var b = new Button
            {
                Content = new TextBlock { Text = labels[i], FontSize = 12.5, FontWeight = on ? FontWeights.SemiBold : FontWeights.Normal, Foreground = on ? Theme.Text : Theme.Text2 },
                HorizontalAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(6, 5, 6, 5), CornerRadius = new CornerRadius(7),
                Background = on ? (Theme.Dark ? Theme.Ink(0.14) : new SolidColorBrush(Colors.White)) : new SolidColorBrush(Colors.Transparent),
                BorderThickness = new Thickness(0)
            };
            b.Resources["ButtonBackgroundPointerOver"] = on ? b.Background : Theme.Ink(0.05);
            b.Click += (_, _) => changed(idx);
            Grid.SetColumn(b, i);
            g.Children.Add(b);
        }
        return g;
    }

    public static XamlRoot Root => App.Window!.Content.XamlRoot;

    public static async Task<bool> Confirm(string title, string message, string primary = "Hapus", bool destructive = true)
    {
        var d = new ContentDialog
        {
            Title = title, Content = new TextBlock { Text = message, TextWrapping = TextWrapping.WrapWholeWords },
            PrimaryButtonText = primary, CloseButtonText = "Batal", DefaultButton = ContentDialogButton.Close, XamlRoot = Root,
            RequestedTheme = App.Model.IsDark ? ElementTheme.Dark : ElementTheme.Light
        };
        if (destructive) d.PrimaryButtonStyle = DangerStyle();
        return await d.ShowAsync() == ContentDialogResult.Primary;
    }

    public static Style DangerStyle()
    {
        var s = new Style(typeof(Button));
        s.Setters.Add(new Setter(Control.BackgroundProperty, Theme.Brush("#E5484D")));
        s.Setters.Add(new Setter(Control.ForegroundProperty, new SolidColorBrush(Colors.White)));
        return s;
    }

    public static ContentDialog Dialog(string title, UIElement content, string? primary, string close = "Batal") => new()
    {
        Title = title, Content = content, PrimaryButtonText = primary ?? "", CloseButtonText = close,
        DefaultButton = primary != null ? ContentDialogButton.Primary : ContentDialogButton.Close, XamlRoot = Root,
        RequestedTheme = App.Model.IsDark ? ElementTheme.Dark : ElementTheme.Light
    };

    public static void CopyText(string s)
    {
        for (int attempt = 0; attempt < 4; attempt++)
        {
            try
            {
                var dp = new Windows.ApplicationModel.DataTransfer.DataPackage();
                dp.SetText(s);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(dp);
                Windows.ApplicationModel.DataTransfer.Clipboard.Flush();
                return;
            }
            catch when (attempt < 3)
            {
                System.Threading.Thread.Sleep(25);
            }
            catch { return; }
        }
    }

    /// <summary>
    /// Salin rahasia (password, token, kode undangan) tanpa masuk ke Windows Clipboard History (Win+V) / Cloud Sync,
    /// dan hapus otomatis dari clipboard setelah <paramref name="clearAfterSeconds"/> detik bila isinya belum berganti.
    /// </summary>
    public static void CopySecret(string s, int clearAfterSeconds = 30)
    {
        var dp = new Windows.ApplicationModel.DataTransfer.DataPackage();
        dp.SetText(s);
        var opts = new Windows.ApplicationModel.DataTransfer.ClipboardContentOptions
        {
            IsAllowedInHistory = false,
            IsRoamable = false,
        };
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContentWithOptions(dp, opts);
        if (clearAfterSeconds <= 0) return;
        _ = Task.Delay(TimeSpan.FromSeconds(clearAfterSeconds)).ContinueWith(_ =>
        {
            App.Window?.DispatcherQueue.TryEnqueue(async () =>
            {
                try
                {
                    var cur = await PasteText();
                    if (cur == s) Windows.ApplicationModel.DataTransfer.Clipboard.Clear();
                }
                catch { }
            });
        });
    }

    public static async Task<string?> PasteText()
    {
        var c = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
        if (!c.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Text)) return null;
        try { return await c.GetTextAsync(); } catch { return null; }
    }

    /// <summary>
    /// Buka tautan web di browser. Hanya http/https: skema lain (file:, ms-*, search-ms:, UNC \\host\share, dll.)
    /// bisa menjalankan program atau membuka berkas jaringan, jadi ditolak — sumbernya bisa saja output server.
    /// </summary>
    public static void Open(string url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var u) || (u.Scheme != Uri.UriSchemeHttps && u.Scheme != Uri.UriSchemeHttp) ||
            u.IsUnc || string.IsNullOrEmpty(u.Host))
        {
            App.Model?.Flash("Tautan diblokir (hanya http/https yang dibuka): " + (url.Length > 80 ? url[..80] + "…" : url));
            return;
        }
        try { System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(u.AbsoluteUri) { UseShellExecute = true }); } catch { }
    }

    /// <summary>Buka folder lokal di File Explorer (hanya folder yang ada, bukan berkas/URL).</summary>
    public static void OpenFolder(string dir)
    {
        try
        {
            var full = System.IO.Path.GetFullPath(dir);
            if (full.StartsWith(@"\\") || !System.IO.Directory.Exists(full)) return;
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe") { ArgumentList = { full }, UseShellExecute = false });
        }
        catch { }
    }

    // MARK: Animasi

    /// <summary>Muncul berurutan: fade + naik sedikit.</summary>
    public static void StaggerIn(UIElement e, int index, double baseDelay = 0)
    {
        var v = ElementCompositionPreview.GetElementVisual(e);
        var c = v.Compositor;
        var delay = TimeSpan.FromMilliseconds(Math.Min(index, 14) * 28 + baseDelay * 1000);
        var ease = c.CreateCubicBezierEasingFunction(new Vector2(0.2f, 0.9f), new Vector2(0.3f, 1f));
        var fade = c.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0, 0); fade.InsertKeyFrame(1, 1, ease);
        fade.Duration = TimeSpan.FromMilliseconds(380); fade.DelayTime = delay;
        fade.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
        var rise = c.CreateVector3KeyFrameAnimation();
        rise.InsertKeyFrame(0, new Vector3(0, 10, 0)); rise.InsertKeyFrame(1, Vector3.Zero, ease);
        rise.Duration = TimeSpan.FromMilliseconds(460); rise.DelayTime = delay;
        rise.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
        ElementCompositionPreview.SetIsTranslationEnabled(e, true);
        v.StartAnimation("Opacity", fade);
        v.StartAnimation("Translation", rise);
    }

    /// <summary>Melayang naik-turun pelan (ikon empty state).</summary>
    public static void Float(UIElement e)
    {
        ElementCompositionPreview.SetIsTranslationEnabled(e, true);
        var v = ElementCompositionPreview.GetElementVisual(e);
        var a = v.Compositor.CreateVector3KeyFrameAnimation();
        a.InsertKeyFrame(0, new Vector3(0, -5, 0)); a.InsertKeyFrame(0.5f, new Vector3(0, 5, 0)); a.InsertKeyFrame(1, new Vector3(0, -5, 0));
        a.Duration = TimeSpan.FromSeconds(4); a.IterationBehavior = AnimationIterationBehavior.Forever;
        v.StartAnimation("Translation", a);
    }

    /// <summary>Kartu terangkat & membesar sedikit saat hover.</summary>
    public static void HoverLift(UIElement e, float lift = -2)
    {
        ElementCompositionPreview.SetIsTranslationEnabled(e, true);
        var v = ElementCompositionPreview.GetElementVisual(e);
        void To(float y)
        {
            var a = v.Compositor.CreateVector3KeyFrameAnimation();
            a.InsertKeyFrame(1, new Vector3(0, y, 0));
            a.Duration = TimeSpan.FromMilliseconds(160);
            v.StartAnimation("Translation", a);
        }
        e.PointerEntered += (_, _) => To(lift);
        e.PointerExited += (_, _) => To(0);
    }

    /// <summary>Denyut (titik status "menghubungkan").</summary>
    public static void Pulse(UIElement e)
    {
        var v = ElementCompositionPreview.GetElementVisual(e);
        var a = v.Compositor.CreateScalarKeyFrameAnimation();
        a.InsertKeyFrame(0, 1); a.InsertKeyFrame(0.5f, 0.3f); a.InsertKeyFrame(1, 1);
        a.Duration = TimeSpan.FromMilliseconds(1100); a.IterationBehavior = AnimationIterationBehavior.Forever;
        v.StartAnimation("Opacity", a);
    }

    public static void Spin(UIElement e)
    {
        if (e is FrameworkElement f) f.SizeChanged += (_, _) => ElementCompositionPreview.GetElementVisual(e).CenterPoint = new Vector3((float)f.ActualWidth / 2, (float)f.ActualHeight / 2, 0);
        var v = ElementCompositionPreview.GetElementVisual(e);
        var a = v.Compositor.CreateScalarKeyFrameAnimation();
        a.InsertKeyFrame(0, 0); a.InsertKeyFrame(1, 360, v.Compositor.CreateLinearEasingFunction());
        a.Duration = TimeSpan.FromSeconds(1); a.IterationBehavior = AnimationIterationBehavior.Forever;
        v.StartAnimation("RotationAngleInDegrees", a);
    }

    public static string Bytes(ulong n)
    {
        string[] u = ["B", "KB", "MB", "GB", "TB"];
        double v = n; int i = 0;
        while (v >= 1000 && i < u.Length - 1) { v /= 1000; i++; }
        return i == 0 ? $"{n} B" : $"{v:0.#} {u[i]}";
    }

    public static string Relative(DateTimeOffset d)
    {
        var s = DateTimeOffset.Now - d;
        if (s.TotalSeconds < 60) return "baru saja";
        if (s.TotalMinutes < 60) return $"{(int)s.TotalMinutes} mnt lalu";
        if (s.TotalHours < 24) return $"{(int)s.TotalHours} jam lalu";
        if (s.TotalDays < 30) return $"{(int)s.TotalDays} hari lalu";
        return d.LocalDateTime.ToString("d MMM yyyy", new System.Globalization.CultureInfo("id-ID"));
    }

    public static DateTimeOffset FromMs(long ms) => DateTimeOffset.FromUnixTimeMilliseconds(ms);
}
