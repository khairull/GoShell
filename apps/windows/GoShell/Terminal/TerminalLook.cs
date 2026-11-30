using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace GoShell;

/// <summary>
/// Tampilan terminal global: font, ukuran, jarak baris, ketebalan, teks tebal = lebih terang, tema bawaan,
/// dan Sorot Otomatis (pewarnaan output polos ala ccze). Disimpan di pengaturan lokal PC ini.
/// </summary>
internal static class TerminalLook
{
    public const string KeyFont = "terminal.font";
    public const string KeySize = "terminal.fontSize";          // disimpan ×10 (mis. 135 = 13,5 pt)
    public const string KeyLineHeight = "terminal.lineHeight";  // ×100 (mis. 112)
    public const string KeyWeight = "terminal.fontWeight";      // normal | 500 | 600
    public const string KeyWeightBold = "terminal.fontWeightBold"; // bold | 600 | 800
    public const string KeyBoldBright = "terminal.boldBright";
    public const string KeyHighlight = "terminal.highlight";    // off | light | full
    public const string KeyDefaultTheme = "terminal.defaultTheme";

    public const double DefaultSize = 13.5;
    public const double DefaultLineHeight = 1.12;

    /// <summary>Font monospace yang dikenal; ditampilkan bila terpasang di Windows.</summary>
    private static readonly string[] Known =
    [
        "Cascadia Mono", "Cascadia Code", "Consolas", "JetBrains Mono", "Fira Code", "Fira Mono", "Source Code Pro", "Hack",
        "IBM Plex Mono", "Roboto Mono", "Ubuntu Mono", "DejaVu Sans Mono", "Iosevka", "Victor Mono", "Inconsolata",
        "Noto Sans Mono", "Lucida Console", "Courier New",
    ];

    /// <summary>Font yang ikut dibawa GoShell (Assets/terminal/fonts, SIL OFL): nama keluarga CSS → label.</summary>
    public const string BundledJetBrains = "GoShell JetBrains Mono";
    public const string BundledNerd = "GoShell JetBrains Mono Nerd";
    public static readonly (string Family, string Label)[] Bundled =
    [
        (BundledJetBrains, "JetBrains Mono — bawaan GoShell"),
        (BundledNerd, "JetBrains Mono Nerd Font — bawaan GoShell (ikon prompt)"),
    ];

    public static string Label(string family) => Bundled.FirstOrDefault(b => b.Family == family).Label ?? family;

    public static string Font => Settings.Str(KeyFont) is { Length: > 0 } f ? f : "Cascadia Mono";
    public static double Size => Math.Clamp(Settings.Int(KeySize, (int)(DefaultSize * 10)) / 10.0, 8, 32);
    public static double LineHeight => Math.Clamp(Settings.Int(KeyLineHeight, (int)(DefaultLineHeight * 100)) / 100.0, 1.0, 1.6);
    public static string Weight => Settings.Str(KeyWeight) ?? "normal";
    public static string WeightBold => Settings.Str(KeyWeightBold) ?? "bold";
    public static bool BoldBright => Settings.Bool(KeyBoldBright, true);
    public static string Highlight => Settings.Str(KeyHighlight) switch { "off" => "off", "full" => "full", _ => "light" };
    public static string? DefaultTheme => Settings.Str(KeyDefaultTheme) is { Length: > 0 } t ? t : null;

    public static void SetSize(double pt) => Settings.Set(KeySize, (int)Math.Round(Math.Clamp(pt, 8, 32) * 10));

    /// <summary>Daftar keluarga font untuk CSS: font pilihan → Cascadia → Consolas → monospace.</summary>
    public static string CssFamily(string? font = null)
    {
        // Nerd Font bawaan sebagai cadangan terakhir: ikon prompt (starship/powerlevel10k) tetap tampil apa pun font utamanya
        var list = new List<string> { font ?? Font, "Cascadia Mono", "Consolas", BundledNerd };
        return string.Join(", ", list.Distinct(StringComparer.OrdinalIgnoreCase).Select(f => "\"" + f.Replace("\"", "") + "\"")) + ", monospace";
    }

    /// <summary>Pesan "look" untuk terminal (xterm.js).</summary>
    public static object Message(TerminalThemes.Def theme, string? highlightOverride = null) => new
    {
        t = "look",
        fontFamily = CssFamily(),
        fontSize = Size,
        lineHeight = LineHeight,
        fontWeight = Weight,
        fontWeightBold = WeightBold,
        boldBright = BoldBright,
        highlight = highlightOverride ?? Highlight,
        glow = theme.Glow,
    };

    private static List<string>? _installed;

    /// <summary>Font monospace yang terpasang (dibaca dari registri font Windows, per mesin & per pengguna).</summary>
    public static List<string> InstalledMonoFonts()
    {
        if (_installed != null) return _installed;
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var root in new[] { Registry.LocalMachine, Registry.CurrentUser })
        {
            try
            {
                using var k = root.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts");
                if (k == null) continue;
                foreach (var v in k.GetValueNames())
                {
                    // "JetBrains Mono Bold Italic (TrueType)" → "JetBrains Mono"
                    var n = Regex.Replace(v, @"\s*\((TrueType|OpenType|All res)\)\s*$", "", RegexOptions.IgnoreCase);
                    foreach (var part in n.Split('&').Select(p => p.Trim()))
                    {
                        var fam = Regex.Replace(part, @"\s+(Thin|ExtraLight|Extra Light|Light|SemiLight|Regular|Medium|SemiBold|Semibold|Bold|ExtraBold|Extra Bold|Black|Italic|Oblique|Retina|Book)(\s.*)?$", "", RegexOptions.IgnoreCase).Trim();
                        if (fam.Length == 0) continue;
                        if (Known.Any(x => x.Equals(fam, StringComparison.OrdinalIgnoreCase))
                            || Regex.IsMatch(fam, @"\b(Mono|Code|Console|Nerd Font|NF|Term)\b", RegexOptions.IgnoreCase))
                            names.Add(fam);
                    }
                }
            }
            catch { }
        }
        // Urutan: daftar dikenal dulu (sesuai urutan), lalu sisanya alfabetis (termasuk varian Nerd Font)
        var ordered = Known.Where(names.Contains).ToList();
        ordered.AddRange(names.Where(n => !Known.Contains(n, StringComparer.OrdinalIgnoreCase)).OrderBy(n => n, StringComparer.OrdinalIgnoreCase));
        if (!ordered.Contains("Cascadia Mono", StringComparer.OrdinalIgnoreCase)) ordered.Insert(0, "Cascadia Mono");
        // Font bawaan GoShell selalu tersedia, ditaruh setelah Cascadia
        ordered.InsertRange(Math.Min(1, ordered.Count), Bundled.Select(b => b.Family));
        return _installed = ordered;
    }

    public static string SizeText(double pt) => pt.ToString("0.#", CultureInfo.GetCultureInfo("id-ID")) + " pt";
}
