using System;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Web.WebView2.Core;

namespace GoShell.Views;

/// <summary>
/// Pengaturan "Tampilan Terminal": tema bawaan, font, ukuran, jarak baris, ketebalan, teks tebal lebih terang,
/// dan Sorot Otomatis — dengan pratinjau xterm langsung (contoh output nginx & log).
/// </summary>
internal sealed class TerminalLookCard : Grid
{
    private readonly WebView2 _preview = new() { Height = 236 };
    private bool _previewReady;

    private static AppModel M => App.Model;

    public TerminalLookCard()
    {
        // Tema bawaan untuk host yang temanya "Otomatis"
        var themeBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        themeBox.Items.Add(new ComboBoxItem { Content = "Otomatis (ikut mode terang/gelap)", Tag = "" });
        foreach (var t in TerminalThemes.All) themeBox.Items.Add(new ComboBoxItem { Content = t.Name, Tag = t.Id });
        themeBox.SelectedIndex = Math.Max(0, Array.FindIndex(TerminalThemes.All, t => t.Id == TerminalLook.DefaultTheme) + 1);
        themeBox.SelectionChanged += (_, _) =>
        {
            var id = (themeBox.SelectedItem as ComboBoxItem)?.Tag as string;
            Settings.Set(TerminalLook.KeyDefaultTheme, string.IsNullOrEmpty(id) ? null : id);
            foreach (var s in M.Sessions) if (s.ThemeId == null) s.PushTheme();
            Push();
        };

        var fontBox = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        var fonts = TerminalLook.InstalledMonoFonts();
        if (!fonts.Contains(TerminalLook.Font, StringComparer.OrdinalIgnoreCase)) fonts.Insert(0, TerminalLook.Font);
        foreach (var f in fonts)
            fontBox.Items.Add(new ComboBoxItem
            {
                // Font bawaan GoShell hanya dimuat di terminal (web font); di daftar ini dipratinjau dengan Cascadia
                Content = new TextBlock { Text = TerminalLook.Label(f), FontFamily = new Microsoft.UI.Xaml.Media.FontFamily(TerminalLook.Bundled.Any(b => b.Family == f) ? "Cascadia Mono" : f) },
                Tag = f,
            });
        fontBox.SelectedIndex = Math.Max(0, fonts.FindIndex(f => f.Equals(TerminalLook.Font, StringComparison.OrdinalIgnoreCase)));
        fontBox.SelectionChanged += (_, _) => { if ((fontBox.SelectedItem as ComboBoxItem)?.Tag is string f) Save(TerminalLook.KeyFont, f); };

        ComboBox Pick(string[] labels, object[] values, object current, Action<object> set)
        {
            var b = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
            for (int i = 0; i < labels.Length; i++) b.Items.Add(new ComboBoxItem { Content = labels[i], Tag = values[i] });
            var idx = Array.FindIndex(values, v => Equals(v, current));
            b.SelectedIndex = idx >= 0 ? idx : 0;
            b.SelectionChanged += (_, _) => { if ((b.SelectedItem as ComboBoxItem)?.Tag is { } v) set(v); };
            return b;
        }
        double[] sizes = [10, 11, 12, 12.5, 13, 13.5, 14, 15, 16, 18, 20, 22, 24];
        var curSize = TerminalLook.Size;
        if (!sizes.Contains(curSize)) sizes = [.. sizes.Append(curSize).OrderBy(x => x)];
        var sizeBox = Pick(sizes.Select(TerminalLook.SizeText).ToArray(), sizes.Cast<object>().ToArray(), curSize,
            v => { TerminalLook.SetSize((double)v); Apply(); });
        var lineBox = Pick(["Rapat (1,0)", "Standar (1,12)", "Lega (1,25)", "Sangat lega (1,4)"], [100, 112, 125, 140],
            (int)Math.Round(TerminalLook.LineHeight * 100), v => Save(TerminalLook.KeyLineHeight, v));
        var weightBox = Pick(["Normal", "Medium", "SemiBold"], ["normal", "500", "600"], TerminalLook.Weight, v => Save(TerminalLook.KeyWeight, v));
        var boldBox = Pick(["Bold", "SemiBold", "ExtraBold"], ["bold", "600", "800"], TerminalLook.WeightBold, v => Save(TerminalLook.KeyWeightBold, v));

        var bright = new ToggleSwitch { IsOn = TerminalLook.BoldBright, OnContent = "", OffContent = "", MinWidth = 0 };
        bright.Toggled += (_, _) => Save(TerminalLook.KeyBoldBright, bright.IsOn);

        string[] hlIds = ["off", "light", "full"];
        var hlDesc = Ui.Secondary("", 11.5, true);
        void Desc(string id) => hlDesc.Text = id switch
        {
            "off" => "Output tampil apa adanya, hanya warna dari server.",
            "light" => "Hanya kata penting: error/failed/denied (merah), warning (kuning), ok/success/active (hijau).",
            _ => "Plus IP, tanggal & jam, method & kode HTTP, URL, path file, ukuran/persen, UUID/hash — mirip ccze.",
        };
        Desc(TerminalLook.Highlight);
        var hlSeg = Ui.Segmented(["Mati", "Ringan", "Lengkap"], Math.Max(0, Array.IndexOf(hlIds, TerminalLook.Highlight)), i =>
        {
            Desc(hlIds[i]);
            Save(TerminalLook.KeyHighlight, hlIds[i]);
        });
        hlSeg.Width = 300;

        static UIElement Field(string caption, UIElement control) => Ui.Col(4, Ui.Caps(caption), control);

        var previewHost = new Border
        {
            CornerRadius = new CornerRadius(10), BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
            Child = _preview,
        };

        var col = Ui.Col(12,
            Ui.Text("Tampilan Terminal", 15, FontWeights.SemiBold),
            Ui.Columns("*,*", 12, Field("Tema bawaan", themeBox), Field("Font", fontBox)),
            Ui.Columns("*,*,*,*", 12, Field("Ukuran", sizeBox), Field("Jarak baris", lineBox), Field("Ketebalan", weightBox), Field("Teks tebal", boldBox)),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Sun, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Teks tebal sekaligus lebih terang", 13, FontWeights.Medium),
                    Ui.Secondary("Teks tebal dari server memakai versi terang warnanya sehingga lebih menonjol.", 11.5, true)),
                bright),
            Ui.Divider(),
            Ui.Columns("Auto,*,Auto", 12, Ui.Icon(G.Bolt, 18, Theme.AccentBrush),
                Ui.Col(1, Ui.Text("Sorot Otomatis", 13, FontWeights.Medium), hlDesc), hlSeg),
            Ui.Secondary("Hanya mewarnai teks yang belum berwarna, mati sendiri di vim/nano/htop, dan tidak mengubah teks yang disalin maupun rekaman sesi. Bisa diubah per tab lewat menu Autocomplete di bilah tab.", 11.5, true),
            Ui.Caps("Pratinjau"),
            previewHost,
            Ui.Secondary("Font yang tampil adalah font monospace yang terpasang di Windows. Untuk ikon prompt starship / powerlevel10k, pasang varian \"Nerd Font\" lalu pilih di sini. Ukuran juga bisa diubah dengan Ctrl + / Ctrl − / Ctrl 0 di terminal.", 11.5, true));
        Children.Add(Ui.Card(col, 18, 14));
        Loaded += async (_, _) => await InitPreview();
    }

    private void Save(string key, object value) { Settings.Set(key, value); Apply(); }

    /// <summary>Terapkan ke semua tab terminal yang terbuka + pratinjau.</summary>
    private void Apply()
    {
        foreach (var s in M.Sessions) s.PushLook();
        Push();
    }

    private async System.Threading.Tasks.Task InitPreview()
    {
        if (_preview.CoreWebView2 != null) return;
        try
        {
            await _preview.EnsureCoreWebView2Async();
            var core = _preview.CoreWebView2;
            core.Settings.AreDefaultContextMenusEnabled = false;
            core.Settings.AreDevToolsEnabled = false;
            core.Settings.IsZoomControlEnabled = false;
            core.SetVirtualHostNameToFolderMapping("goshell.terminal", Path.Combine(AppContext.BaseDirectory, "Assets", "terminal"), CoreWebView2HostResourceAccessKind.DenyCors);
            core.WebMessageReceived += (_, _) => { _previewReady = true; Push(); };
            _preview.Source = new Uri("https://goshell.terminal/preview.html");
        }
        catch { _preview.Visibility = Visibility.Collapsed; }
    }

    private void Push()
    {
        if (!_previewReady || _preview.CoreWebView2 == null) return;
        var d = TerminalThemes.Get(null);
        _preview.DefaultBackgroundColor = Theme.Hex(d.Bg);
        _preview.CoreWebView2.PostWebMessageAsJson(JsonSerializer.Serialize(new { theme = TerminalThemes.ToXterm(d), look = TerminalLook.Message(d) }));
    }
}
