using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.RegularExpressions;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

// AGEN-AI — halaman "Agen AI" di sidebar: mulai agen, agen yang sedang berjalan, riwayat perintah agen
// (dari audit, kind `ai.*`), dan ringkasan cara kerja/pengaman (docs/RENCANA-AGEN-AI.md §0).
internal sealed class AgentPage : PageBase
{
    private static readonly CultureInfo Id = new("id-ID");

    private readonly StackPanel _launch = Ui.Col(10);
    private readonly StackPanel _active = Ui.Col(8);
    private readonly StackPanel _history = Ui.Col(6);
    private DateTime _historyLoadedUtc = DateTime.MinValue;

    public AgentPage() : base("sessions", "data", "agent")
    {
        var refresh = Ui.IconBtn(G.Refresh, "Muat ulang", () => { RenderHistory(); Render(); }).With(b => b.Background = Theme.Ink(0.07));
        var header = Ui.Header("Agen AI",
            "CLI agen AI resmi bekerja di servermu lewat tab terminal yang terlihat — setiap perintah menunggu persetujuanmu", refresh);
        var auditLink = Ui.Secondary("Lihat semua di Audit", G.Shield, () => M.Navigate(Section.Audit));
        var historyHead = Ui.Columns("*,Auto", 8, Heading("Riwayat perintah agen (7 hari)"), auditLink);
        Children.Add(Ui.Page(header, Ui.Col(22,
            Ui.Col(10, Heading("Mulai agen"), _launch),
            Ui.Col(10, Heading("Agen aktif"), _active),
            Ui.Col(10, historyHead, _history),
            Ui.Col(10, Heading("Cara kerja & pengaman"), HowItWorks()))));
        Render();
        RenderHistory();
    }

    private static TextBlock Heading(string title) => Ui.Text(title, 15, FontWeights.SemiBold);

    // Agen mulai/selesai menjalankan perintah: cukup perbarui daftar agen aktif
    protected override void OnModelChanged(string what) { if (what == "agent") RenderActive(); else Render(); }

    protected override void Render()
    {
        RenderLaunch();
        RenderActive();
        // Riwayat dibaca dari audit terenkripsi: jangan setiap perubahan status tab
        if (DateTime.UtcNow - _historyLoadedUtc > TimeSpan.FromSeconds(3)) RenderHistory();
    }

    private static string? Installed(string agent) => agent switch
    {
        "claude" => AgentLauncher.FindClaude(),
        "codex" => AgentLauncher.FindCodex(),
        "antigravity" => AgentLauncher.FindAntigravity(),
        _ => null,
    };

    private static string InstallHint(string agent) => agent switch
    {
        "claude" => "Pasang dari situs resmi Anthropic (perintah instal ada di dokumentasi Claude Code).",
        "codex" => "Pasang Codex CLI resmi dari OpenAI, mis. npm install -g @openai/codex.",
        _ => "Pasang Antigravity CLI (agy) dari situs resmi Google Antigravity.",
    };

    private void RenderLaunch()
    {
        _launch.Children.Clear();
        var grid = new Grid { ColumnSpacing = 10 };
        var active = AgentHub.Active();
        for (var i = 0; i < AgentLauncher.Agents.Length; i++)
        {
            var (id, label) = AgentLauncher.Agents[i];
            var color = AgentHub.ColorOf(id);
            var exe = Installed(id);
            var running = active.Count(c => c.Agent == id);
            var status = exe == null ? "Belum terpasang" : running > 0 ? $"Terpasang · {running} berjalan" : "Terpasang";
            UIElement action = exe == null
                ? Ui.Secondary("Cara pasang", G.Info, () => M.Flash(InstallHint(id)))
                : Ui.Primary(running > 0 && id == "antigravity" ? "Buka tab" : "Buka", G.Play, () => Open(id));
            var card = Ui.Card(Ui.Col(10,
                Ui.Columns("Auto,*", 10, Ui.TintIcon(G.Robot, color, 30, 14),
                    Ui.Col(1, Ui.Text(label, 14, FontWeights.SemiBold), Ui.Text(status, 11.5, fg: exe == null ? Theme.Text2 : Theme.Brush(Theme.Green)))),
                action), 14, 12);
            if (exe != null) ToolTipService.SetToolTip(card, exe);
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(card, i);
            grid.Children.Add(card);
        }
        _launch.Children.Add(grid);
    }

    private void Open(string agent)
    {
        // Antigravity hanya boleh satu tab (konfigurasi MCP global): bila sudah berjalan, buka tab yang ada
        if (agent == "antigravity" && AgentHub.Active().FirstOrDefault(c => c.Agent == agent)?.AgentTab is { } t && M.Sessions.Contains(t))
        {
            M.Activate(t);
            return;
        }
        if (AgentLauncher.Open(M, agent) is { } err) M.Flash(err);
    }

    private void RenderActive()
    {
        _active.Children.Clear();
        var agents = AgentHub.Active().Where(c => c.AgentTab != null && M.Sessions.Contains(c.AgentTab)).ToList();
        if (agents.Count == 0)
        {
            _active.Children.Add(Ui.Secondary("Belum ada agen yang berjalan. Buka salah satu agen di atas.", 13, true));
            return;
        }
        foreach (var ctx in agents)
        {
            var color = AgentHub.ColorOf(ctx);
            var servers = M.Sessions.Where(s => s.Agent?.Owner == ctx).ToList();
            var lines = Ui.Col(3, Ui.Text(ctx.Label, 13.5, FontWeights.SemiBold));
            if (servers.Count == 0) lines.Children.Add(Ui.Secondary("Belum mengakses server", 12));
            foreach (var s in servers)
            {
                var st = s.Agent!;
                var (state, tint) = st.TakenOver ? ("diambil alih kamu", Theme.Orange)
                    : st.Current is { } c ? ("menjalankan: " + AgentText.Clip(c.Command, 70), Theme.Accent)
                    : ("siaga", Theme.Green);
                var row = Ui.Row(6, Ui.Icon(G.Server, 11, Theme.Text2), Ui.Text(s.Title, 12, FontWeights.Medium),
                    Ui.Text("· " + state, 12, fg: Theme.Brush(tint)).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis));
                // Tombol langsung per server (tanpa harus klik kanan tab yang sedang sibuk)
                Button? act = st.TakenOver ? Ui.Secondary("Kembalikan ke agen", G.Robot, () => AgentHub.GiveBack(s))
                    : st.Current != null ? Ui.Secondary("Batalkan perintah", G.Stop, () => AgentHub.Interrupt(s))
                    : null;
                act?.With(b => { b.Padding = new Thickness(8, 2, 8, 2); b.FontSize = 11.5; });
                lines.Children.Add(Ui.Columns("*,Auto", 8, Ui.Plain(row, () => M.Activate(s), new Thickness(0, 1, 0, 1)), act));
            }
            var open = Ui.Secondary("Buka tab", G.Terminal, () => M.Activate(ctx.AgentTab!));
            var stop = Ui.Secondary("Hentikan", G.Stop, () => AgentHub.Stop(ctx), Theme.Brush("#E5484D"));
            ToolTipService.SetToolTip(stop, "Cabut akses agen ke semua server dan batalkan perintah yang berjalan");
            _active.Children.Add(Ui.HoverCard(Ui.Columns("Auto,*,Auto", 12,
                Ui.TintIcon(G.Robot, color, 30, 14).With(b => b.VerticalAlignment = VerticalAlignment.Top), lines, Ui.Row(6, open, stop)), 12));
        }
    }

    private static (string Label, string Tint) KindOf(string kind) => kind switch
    {
        "ai.exec" => ("dijalankan", "#10B981"),
        "ai.denied" => ("ditolak", "#E5484D"),
        "ai.interrupt" => ("dibatalkan", "#F97316"),
        "ai.takeover" => ("diambil alih", "#F97316"),
        "ai.release" => ("dikembalikan", "#64748B"),
        "ai.kill" => ("agen dihentikan", "#E5484D"),
        "ai.agent.start" => ("agen dibuka", "#6366F1"),
        "ai.tab.open" => ("tab server dibuka", "#3B82F6"),
        _ => (kind.StartsWith("ai.", StringComparison.Ordinal) ? kind[3..] : kind, "#64748B"),
    };

    private static readonly Regex NoiseDetail = new(@"^(output [0-9a-f]{16}|pipe goshell-bridge-\S+)$", RegexOptions.Compiled);

    private void RenderHistory()
    {
        _historyLoadedUtc = DateTime.UtcNow;
        _history.Children.Clear();
        AuditReport? report;
        try { report = M.AuditEntries(DateTimeOffset.Now.AddDays(-7), DateTimeOffset.Now.AddMinutes(1)); }
        catch (Exception e) { report = null; AgentHub.LogError("halaman agen: baca audit", e); }
        var rows = report?.Entries.Where(e => e.Kind.StartsWith("ai.", StringComparison.Ordinal)).OrderByDescending(e => e.Ts).Take(40).ToList() ?? [];
        if (rows.Count == 0)
        {
            _history.Children.Add(Ui.Secondary(report == null ? "Audit log tidak bisa dibaca." : "Belum ada aktivitas agen dalam 7 hari terakhir.", 13, true));
            return;
        }
        foreach (var e in rows)
        {
            var (label, tint) = KindOf(e.Kind);
            // Bagian teknis audit (hash output, nama pipe) tidak perlu di sini; lengkapnya tetap di halaman Audit
            var detail = string.Join(" · ", e.Detail.Split(" · ").Where(x => !NoiseDetail.IsMatch(x)));
            var when = Ui.FromMs(e.Ts).LocalDateTime;
            var time = Ui.Text(when.Date == DateTime.Today ? when.ToString("HH.mm", Id) : when.ToString("d MMM HH.mm", Id), 12, fg: Theme.Text2, mono: true).With(t => t.Width = 92);
            var kind = new Border { Width = 128, Child = Ui.Badge(label, tint).With(b => b.HorizontalAlignment = HorizontalAlignment.Left) };
            var info = Ui.Col(2,
                Ui.Text(e.Target.Length > 0 ? e.Target : "—", 12.5, FontWeights.Medium).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                detail.Length == 0 ? null : Ui.Text(detail, 11.5, fg: Theme.Text2, mono: true).With(t =>
                {
                    t.TextTrimming = TextTrimming.CharacterEllipsis;
                    t.IsTextSelectionEnabled = true;
                    ToolTipService.SetToolTip(t, e.Detail);
                }));
            var ok = Ui.Icon(e.Ok ? G.Check : G.Warning, 13, Theme.Brush(e.Ok ? Theme.Green : "#E5484D"));
            _history.Children.Add(Ui.HoverCard(Ui.Columns("Auto,Auto,*,Auto", 12, time, kind, info, ok), 10));
        }
    }

    private static UIElement HowItWorks()
    {
        string[] points =
        [
            "Agen hanya menyentuh server lewat GoShell: perintahnya diketik di tab terminal yang terlihat, berdampingan dengan tab agen.",
            "Setiap perintah menunggu persetujuanmu — bisa diedit atau ditolak. Perintah berbahaya, sensitif, atau tidak pasti diberi tanda.",
            "Ketik apa pun di tab server = ambil alih; agen berhenti mengetik di tab itu sampai kamu mengembalikannya (klik kanan tab).",
            "Output disaring (kata sandi, token, kunci privat) sebelum dikirim ke penyedia AI. Kredensial server tetap di vault.",
            "Hentikan agen di sini atau dengan menutup tab agen: akses ke semua server langsung dicabut.",
            "Semua aktivitas agen tercatat di Audit. Pengaturan agen hanya di PC ini — tidak ikut sync atau Team.",
        ];
        var col = Ui.Col(8);
        foreach (var p in points)
            col.Children.Add(Ui.Columns("Auto,*", 10, Ui.Icon(G.Check, 12, Theme.Brush(Theme.Green)).With(i => i.VerticalAlignment = VerticalAlignment.Top),
                Ui.Secondary(p, 13, true)));
        return Ui.Card(col, 16, 12);
    }
}
