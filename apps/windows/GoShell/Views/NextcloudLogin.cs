using System;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell.Views;

/// <summary>Dialog "Hubungkan Nextcloud": isi alamat server, login di browser (Login Flow v2), tunggu selesai.</summary>
internal static class NextcloudLogin
{
    /// <summary>Kembalikan true bila tersambung; <paramref name="needsRestore"/> = ada vault di server & belum ada vault lokal.</summary>
    public static async Task<(bool ok, bool needsRestore)> Run()
    {
        var initial = Settings.Str("nextcloud.server");
        if (string.IsNullOrWhiteSpace(initial)) initial = Config.NextcloudServer;
        var server = Ui.Field("https://nextcloud.contoh.go.id", initial, mono: true);
        server.Loaded += (_, _) => { server.Focus(FocusState.Programmatic); server.SelectionStart = server.Text.Length; };
        var info = Ui.Secondary("Login dilakukan di browser (termasuk 2FA). GoShell hanya menerima app password khusus yang bisa dicabut dari Settings → Security di Nextcloud. Yang disimpan di Nextcloud hanya vault yang sudah terenkripsi di PC ini (folder GoShell).", 12, true);
        var d = Ui.Dialog("Hubungkan GoCloud/Nextcloud", Ui.Col(10, server, info).With(c => c.Width = 420), "Lanjut ke browser");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return (false, false);
        var url = server.Text.Trim();
        if (url.Equals("https://", StringComparison.OrdinalIgnoreCase) || url.Length <= 8)
        {
            App.Model.Flash("Masukkan alamat lengkap server GoCloud/Nextcloud (mis. https://cloud.domain.go.id)");
            return (false, false);
        }

        using var cts = new CancellationTokenSource();
        var wait = Ui.Dialog("Menunggu login GoCloud/Nextcloud",
            Ui.Col(12, new ProgressRing { IsActive = true, Width = 28, Height = 28 },
                Ui.Secondary("Selesaikan login dan klik \"Grant access\" di browser. Jendela ini tertutup otomatis setelah berhasil.", 12.5, true).With(t => { t.MaxWidth = 360; t.TextAlignment = TextAlignment.Center; })),
            null, "Batal");
        var waitTask = wait.ShowAsync().AsTask();
        _ = waitTask.ContinueWith(_ => cts.Cancel());
        try
        {
            Settings.Set("nextcloud.server", server.Text.Trim());
            var needsRestore = await App.Model.SignInNextcloud(server.Text, cts.Token);
            wait.Hide();
            return (true, needsRestore);
        }
        catch (OperationCanceledException) { return (false, false); }
        catch (AuthCancelledException) { wait.Hide(); return (false, false); }
        catch (Exception e)
        {
            wait.Hide();
            App.Model.Flash(Errors.Text(e));
            return (false, false);
        }
    }
}
