using System;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;

namespace GoShell;

/// <summary>Modal kecil "Tentang": logo, status pembaruan, versi, dan pengembang — tidak ada info lain.</summary>
internal static class AboutDialog
{
    private static AppModel M => App.Model;

    public static async Task Show()
    {
        ContentDialog d = null!;
        var logo = new Image { Source = new BitmapImage(new Uri("ms-appx:///Assets/logo.png")), Width = 64, Height = 64, HorizontalAlignment = HorizontalAlignment.Center };

        Grid Row(string glyph, string tint, string title, UIElement value) =>
            Ui.Columns("Auto,*,Auto", 10, Ui.Icon(glyph, 14, Theme.Brush(tint)), Ui.Text(title, 12.5, fg: Theme.Text2), value);

        // Versi
        var version = Row(G.Info, Theme.Accent2, "Versi",
            Ui.Text($"{Config.Version} · core {uniffi.goshell_core.GoshellCoreMethods.CoreVersion()}", 12.5, FontWeights.SemiBold, mono: true));

        // Pembaruan
        var updateValue = Ui.Row(6);
        void FillUpdate()
        {
            updateValue.Children.Clear();
            if (!Config.UpdatesConfigured)
                updateValue.Children.Add(Ui.Text("Pembaruan otomatis tidak aktif di build ini", 12, fg: Theme.Text3));
            else if (M.Update is { } u)
            {
                updateValue.Children.Add(Ui.Text($"Versi {u.Version} tersedia", 12.5, FontWeights.SemiBold, Theme.Brush(Theme.Orange)));
                updateValue.Children.Add(Ui.Primary("Unduh", G.Download, () => { d.Hide(); _ = M.DownloadUpdate(u); }));
            }
            else
            {
                updateValue.Children.Add(Ui.Text("Versi terbaru", 12.5, fg: Theme.Brush(Theme.Green)));
                updateValue.Children.Add(Ui.Secondary("Periksa", null, async () =>
                {
                    await M.CheckForUpdates(true);
                    FillUpdate();
                }));
            }
        }
        FillUpdate();
        var update = Row(G.Sparkle, Theme.Accent, "Pembaruan", updateValue);

        // Pengembang
        var dev = Ui.Plain(Ui.Text("eLKhair Dev.", 12.5, FontWeights.SemiBold, Theme.Brush(Theme.Accent3)), () => Ui.Open("https://elkhair.my.id"), new Thickness(0));
        ToolTipService.SetToolTip(dev, "https://elkhair.my.id");
        var developer = Row(G.Person, Theme.Accent3, "Pengembang", dev);

        // Hanya logo + pembaruan, versi, pengembang
        var body = Ui.Col(14, logo, update, version, developer);
        body.Width = 380;
        d = Ui.Dialog("Tentang", body, null, "Tutup");
        await d.ShowAsync();
    }
}
