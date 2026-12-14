using System;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GoShell;

// AGEN-AI — kartu persetujuan perintah agen (docs/RENCANA-AGEN-AI.md §7.3). MVP: hanya di desktop,
// mode "tanya" untuk semua perintah. Perintah bisa diedit sebelum dijalankan; kedaluwarsa 5 menit = ditolak.
internal static class AgentApproval
{
    public static readonly TimeSpan Timeout = TimeSpan.FromMinutes(5);
    private static readonly SemaphoreSlim One = new(1, 1);

    /// <summary>Perintah yang disetujui (mungkin sudah diedit), atau null bila ditolak/kedaluwarsa.</summary>
    public static async Task<string?> Ask(string agent, string server, string command, string reason, AgentVerdict verdict)
    {
        var deadline = DateTime.UtcNow + Timeout;
#if DEBUG
        // Uji otomatis (build Debug + vault demo saja): GOSHELL_DEMO_AGENT_APPROVE=1 setujui, 0 tolak
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO") == "1" && Environment.GetEnvironmentVariable("GOSHELL_DEMO_AGENT_APPROVE") is { } auto && auto is "1" or "0")
        {
            await Task.Delay(300);
            return auto == "1" ? command : null;
        }
#endif
        if (!await One.WaitAsync(Timeout)) return null;
        try
        {
            var (badgeText, badgeColor) = verdict.Class switch
            {
                AgentClass.Dangerous => ("BERBAHAYA", Theme.Red),
                AgentClass.Sensitive => ("SENSITIF", Theme.Orange),
                AgentClass.Uncertain => ("TIDAK PASTI", "#F97316"),
                AgentClass.ReadOnly => ("baca-saja", Theme.Green),
                _ => ("normal", "#94A3B8"),
            };
            var badge = new Border
            {
                Background = Theme.Brush(badgeColor, 0.18), CornerRadius = new CornerRadius(4), Padding = new Thickness(6, 1, 6, 2),
                Child = Ui.Text(badgeText, 11, FontWeights.SemiBold, Theme.Brush(badgeColor)),
            };
            var panel = new StackPanel { Spacing = 10, MinWidth = 460 };
            panel.Children.Add(Ui.Row(8, Ui.Text("Server:", 13, null, Theme.Text2), Ui.Text(server, 13, FontWeights.SemiBold), badge));
            if (!string.IsNullOrWhiteSpace(reason))
                panel.Children.Add(Ui.Text("Alasan agen: " + AgentText.Visible(reason).Trim(), 13, null, Theme.Text2, wrap: true));
            var box = new TextBox
            {
                Text = command, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, MinHeight = 64, MaxHeight = 240,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"), FontSize = 13, IsSpellCheckEnabled = false,
            };
            ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
            panel.Children.Add(box);
            if (verdict.Reason != null && verdict.Class is AgentClass.Dangerous or AgentClass.Sensitive or AgentClass.Uncertain)
                panel.Children.Add(Ui.Text("⚠ " + verdict.Reason, 13, FontWeights.SemiBold, Theme.Brush(badgeColor), wrap: true));
            panel.Children.Add(Ui.Text(
                "Perintah diketik ke tab terminal server dan terlihat di sana. Kamu bisa mengeditnya dulu. " +
                "Ingat: agen bisa terpengaruh isi server (log/berkas) — periksa perintah sebelum menyetujui.",
                12, null, Theme.Text2, wrap: true));

            var d = Ui.Dialog($"🤖 {agent} meminta izin menjalankan perintah", panel, "Jalankan", "Tolak");
            d.DefaultButton = ContentDialogButton.Close; // Enter tidak langsung menyetujui
            if (verdict.Class == AgentClass.Dangerous) d.PrimaryButtonStyle = Ui.DangerStyle();
            App.Model.Flash($"🤖 {agent} meminta izin menjalankan perintah di {server}");

            var remaining = deadline - DateTime.UtcNow;
            if (remaining <= TimeSpan.Zero) return null;
            using var cts = new CancellationTokenSource(remaining);
            var dq = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            using var reg = cts.Token.Register(() => dq.TryEnqueue(() => { try { d.Hide(); } catch { } }));
            while (true)
            {
                try
                {
                    var r = await d.ShowAsync();
                    if (cts.IsCancellationRequested || r != ContentDialogResult.Primary) return null;
                    var text = box.Text.Replace("\r\n", "\n").Replace('\r', '\n').Trim();
                    return text.Length == 0 ? null : text;
                }
                catch (Exception) when (!cts.IsCancellationRequested)
                {
                    // Dialog lain sedang terbuka (WinUI hanya mengizinkan satu): tunggu lalu coba lagi
                    await Task.Delay(1000);
                }
                catch (Exception) { return null; }
            }
        }
        finally { One.Release(); }
    }

    /// <summary>Persetujuan alat ambil_skrinsut: daftar gambar + peringatan bahwa gambar dikirim ke layanan AI agen.</summary>
    public static async Task<bool> AskShots(string agent, string reason, System.Collections.Generic.IReadOnlyList<string> shots,
        string? title = null, string? warning = null)
    {
#if DEBUG
        if (Environment.GetEnvironmentVariable("GOSHELL_DEMO") == "1" && Environment.GetEnvironmentVariable("GOSHELL_DEMO_AGENT_APPROVE") is { } auto && auto is "1" or "0")
        {
            await Task.Delay(300);
            return auto == "1";
        }
#endif
        if (!await One.WaitAsync(Timeout)) return false;
        try
        {
            var panel = new StackPanel { Spacing = 10, MinWidth = 480 };
            if (!string.IsNullOrWhiteSpace(reason))
                panel.Children.Add(Ui.Text("Alasan agen: " + AgentText.Visible(reason).Trim(), 13, null, Theme.Text2, wrap: true));
            var list = new StackPanel { Spacing = 4 };
            foreach (var s in shots) list.Children.Add(Ui.Text("• " + AgentText.Visible(s), 12, null, null, wrap: true));
            panel.Children.Add(new ScrollViewer { Content = list, MaxHeight = 260 });
            panel.Children.Add(Ui.Text(warning ??
                $"⚠ {shots.Count} gambar (beserta catatan dan teks terminal tersaring) akan disalin tanpa enkripsi ke folder kerja agen " +
                "dan dikirim ke layanan AI agen (Anthropic / OpenAI / Google). Gambar tidak bisa disaring otomatis — pastikan tidak " +
                "ada rahasia yang terlihat.", 12.5, FontWeights.SemiBold, Theme.Brush(Theme.Orange), wrap: true));
            var d = Ui.Dialog(title ?? $"🤖 {agent} meminta {shots.Count} skrinsut", panel, "Berikan", "Tolak");
            d.DefaultButton = ContentDialogButton.Close;
            App.Model.Flash($"🤖 {agent} meminta skrinsut");
            using var cts = new CancellationTokenSource(Timeout);
            var dq = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            using var reg = cts.Token.Register(() => dq.TryEnqueue(() => { try { d.Hide(); } catch { } }));
            while (true)
            {
                try { return await d.ShowAsync() == ContentDialogResult.Primary && !cts.IsCancellationRequested; }
                catch (Exception) when (!cts.IsCancellationRequested) { await Task.Delay(1000); }
                catch (Exception) { return false; }
            }
        }
        finally { One.Release(); }
    }
}
