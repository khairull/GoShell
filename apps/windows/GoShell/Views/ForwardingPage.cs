using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Aturan port forwarding (-L / -R / -D) yang bisa dinyalakan dengan satu saklar.</summary>
internal sealed class ForwardingPage : PageBase
{
    private readonly StackPanel _list = Ui.Col(10);
    private readonly Border _headerHost = new();
    private int _scopeFilter;

    public ForwardingPage() : base("data", "tunnels")
    {
        Children.Add(Ui.Scroll(Ui.Col(22, _headerHost, _list)));
        Render();
    }

    protected override void Render()
    {
        var add = Ui.Primary("Aturan Baru", G.Add, () => _ = Editor(HostExt.BlankForward(M.Hosts.FirstOrDefault()?.Id ?? "")));
        add.IsEnabled = M.Hosts.Length > 0;
        _headerHost.Child = Ui.Header("Port Forwarding", "Teruskan port lewat SSH — buka database, dashboard, atau proxy SOCKS dengan aman.",
            TeamUi.ScopeFilter(_scopeFilter, i => { _scopeFilter = i; Render(); }), add);
        _list.Children.Clear();
        var items = M.ForwardsShown.Where(f => AppModel.MatchScope(_scopeFilter, M.SourcesOf(f))).ToArray();
        if (M.Forwards.Length == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Forward, "Belum ada aturan",
                M.Hosts.Length == 0 ? "Tambahkan host dulu, lalu buat aturan port forwarding." : "Contoh: teruskan 127.0.0.1:5433 ke database PostgreSQL di server.",
                M.Hosts.Length == 0 ? null : Ui.Primary("Aturan Baru", G.Add, () => _ = Editor(HostExt.BlankForward(M.Hosts[0].Id)))));
            return;
        }
        if (items.Length == 0)
        {
            _list.Children.Add(Ui.Secondary("Tidak ada aturan pada filter ini.").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.Margin = new Thickness(0, 60, 0, 0); }));
            return;
        }
        for (int i = 0; i < items.Length; i++)
        {
            var row = Row(items[i]);
            _list.Children.Add(row);
            Ui.StaggerIn(row, i);
        }
    }

    private FrameworkElement Row(PortForward f)
    {
        var host = M.HostById(f.HostId);
        var st = M.Tunnels.StatusOf(f.Id);
        var running = M.Tunnels.IsRunning(f.Id);
        var color = f.Kind switch { ForwardKind.Local => "#10B981", ForwardKind.Remote => "#5B9CF5", _ => "#9D7CF2" };
        var glyph = f.Kind switch { ForwardKind.Local => G.Next, ForwardKind.Remote => G.Back, _ => G.Globe };
        var icon = Ui.TintIcon(glyph, color, 40, 15, 11);
        var summary = Ui.Text(f.Summary(host?.Title() ?? "host terhapus", M.HideAddresses), 12, fg: Theme.Text2, mono: true);
        UIElement? state = st?.State switch
        {
            TunnelManager.State.Starting => Ui.Row(6, new ProgressRing { Width = 12, Height = 12, IsActive = true }, Ui.Text("Menghubungkan…", 11.5, fg: Theme.Text2)),
            TunnelManager.State.Running => Ui.Row(6, new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.Green) }.With(Ui.Pulse),
                Ui.Text("Aktif", 11.5, FontWeights.SemiBold, Theme.Brush(Theme.Green))),
            TunnelManager.State.Failed => Ui.Row(6, Ui.Icon(G.Warning, 12, Theme.Brush(Theme.Orange)), Ui.Text(st.Message ?? "Gagal", 11.5, fg: Theme.Brush(Theme.Orange)).With(t => t.MaxWidth = 420)),
            _ => null,
        };
        var isMemberRo = M.IsMemberTeamRecord(f.TeamId);
        var head = Ui.Row(8, Ui.Text(string.IsNullOrEmpty(f.Label) ? f.Kind.Short() : f.Label, 14, FontWeights.SemiBold));
        foreach (var b in TeamUi.Badges(M.SourcesOf(f))) head.Children.Add(b);
        head.Children.Add(Ui.Badge(f.Kind.Short(), color));
        var info = Ui.Col(4, head, summary, state);
        var toggle = new ToggleSwitch { IsOn = running, OnContent = "", OffContent = "", MinWidth = 0 };
        toggle.Toggled += (_, _) => { if (toggle.IsOn != M.Tunnels.IsRunning(f.Id)) M.ToggleTunnel(f); };
        var copy = f.Kind == ForwardKind.Remote ? null : Ui.IconBtn(G.Copy, "Salin alamat lokal", () => { Ui.CopyText($"{f.BindAddress}:{f.BindPort}"); M.Flash("Alamat disalin"); });
        var actions = Ui.Row(4, copy, Ui.IconBtn(G.Edit, isMemberRo ? "Lihat" : "Edit", () => _ = Editor(f)),
            isMemberRo ? null : Ui.IconBtn(G.Delete, "Hapus", async () =>
            {
                var copies = M.CopiesOf(f);
                if (await Ui.Confirm("Hapus aturan ini?", M.DeleteNote(copies, x => x.TeamId, "Tunnel yang sedang berjalan akan dihentikan.")))
                    M.DeleteCopies(copies, x => x.TeamId, M.Delete);
            }, Theme.Brush("#E5484D")),
            toggle);
        return Ui.HoverCard(Ui.Columns("Auto,*,Auto", 14, icon, info, actions), 14);
    }

    private async Task Editor(PortForward original)
    {
        var f = original;
        var label = Ui.Field("Nama (mis. Postgres produksi)", f.Label);
        var host = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, Header = "Lewat host" };
        foreach (var h in M.HostsShown) host.Items.Add(new ComboBoxItem { Content = h.Title(), Tag = h.Id });
        host.SelectedItem = host.Items.OfType<ComboBoxItem>().FirstOrDefault(i => (string)i.Tag == f.HostId) ?? host.Items.FirstOrDefault();
        var kindBox = new Border();
        var explain = Ui.Secondary("", 12, true);
        var bindAddr = Ui.Field("Alamat", f.BindAddress, mono: true);
        var bindPort = Ui.Number(f.BindPort, 1, 65535, 100);
        var destHost = Ui.Field("Host tujuan", f.DestHost, mono: true);
        var destPort = Ui.Number(f.DestPort, 1, 65535, 100);
        var destRow = Ui.Columns("*,Auto", 8, destHost, destPort);
        var bindTitle = Ui.Text("", 12, FontWeights.SemiBold);
        var destTitle = Ui.Text("", 12, FontWeights.SemiBold);
        var exposure = Ui.Text("", 12, fg: Theme.Brush("#F97316"), wrap: true);
        void RenderExposure()
        {
            var w = ForwardCheck.ExposureWarning(bindAddr.Text, f.Kind == ForwardKind.Remote);
            exposure.Text = w == null ? "" : "⚠ " + w;
            exposure.Visibility = w == null ? Visibility.Collapsed : Visibility.Visible;
        }
        bindAddr.TextChanged += (_, _) => RenderExposure();
        void RenderKind()
        {
            kindBox.Child = Ui.Segmented(["Local (-L)", "Remote (-R)", "SOCKS (-D)"], (int)f.Kind, i => { f = f with { Kind = (ForwardKind)i }; RenderKind(); });
            explain.Text = f.Kind.Explanation();
            bindTitle.Text = f.Kind == ForwardKind.Remote ? "Port di server" : "Port di PC ini";
            destTitle.Text = f.Kind == ForwardKind.Remote ? "Tujuan di sisi PC ini" : "Tujuan (dilihat dari server)";
            destRow.Visibility = destTitle.Visibility = f.Kind == ForwardKind.Dynamic ? Visibility.Collapsed : Visibility.Visible;
            RenderExposure();
        }
        RenderKind();
        ContentDialog? d = null;
        var groupCopies = string.IsNullOrEmpty(original.Id) ? (IReadOnlyList<PortForward>)[] : M.CopiesOf(original);
        var (teamCard, isRo, teamSel) = TeamUi.ScopePickerMulti(TeamRecordKind.PortForward, f.Id, f.TeamId, f.ProposedTeamId, false, false,
            _ => d?.Hide(), M.WritableTeamIds(groupCopies, x => x.TeamId));
        var content = Ui.Col(10, teamCard, label, host, kindBox, explain, bindTitle, Ui.Columns("*,Auto", 8, bindAddr, bindPort), exposure, destTitle, destRow);
        content.Width = 460;
        d = Ui.Dialog(string.IsNullOrEmpty(original.Id) ? "Aturan baru" : "Edit aturan", new ScrollViewer { Content = content, MaxHeight = 540 }, isRo ? null : "Simpan");
        if (await d.ShowAsync() != ContentDialogResult.Primary || isRo) return;
        var saved = f with
        {
            Label = label.Text.Trim(), HostId = (host.SelectedItem as ComboBoxItem)?.Tag as string ?? f.HostId,
            BindAddress = bindAddr.Text.Trim().Length == 0 ? "127.0.0.1" : bindAddr.Text.Trim(),
            BindPort = (ushort)(double.IsNaN(bindPort.Value) ? 8080 : bindPort.Value),
            DestHost = destHost.Text.Trim().Length == 0 ? "localhost" : destHost.Text.Trim(),
            DestPort = (ushort)(double.IsNaN(destPort.Value) ? 80 : destPort.Value),
            TeamId = teamSel.PrimaryTeamId, ProposedTeamId = teamSel.PrimaryProposedTeamId,
        };
        var wasRunning = M.Tunnels.IsRunning(original.Id);
        if (wasRunning) M.Tunnels.Stop(original.Id);
        var (_, teamCount) = M.SaveCopies(groupCopies, saved, teamSel.TeamIds, teamSel.TeamIds.Count == 0 ? teamSel.ProposedTeamIds : [],
            x => x.Id, x => x.TeamId, (sib, ed) => AppModel.CopyContent(sib, ed, original),
            (x, t, p, existing) => x with { Id = existing ? x.Id : "", TeamId = t, ProposedTeamId = p },
            M.Save, M.Delete);
        if (teamCount > 1) M.Flash($"Aturan “{saved.Label}” dibagikan ke {teamCount} team");
        if (wasRunning && M.Forwards.FirstOrDefault(x => x.Id == original.Id) is { } updated) M.ToggleTunnel(updated);
    }
}
