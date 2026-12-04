using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>SSH key tersimpan terenkripsi di vault: generate Ed25519, import, ganti nama, salin public key.</summary>
internal sealed class KeychainPage : PageBase
{
    private readonly StackPanel _list = Ui.Col(10);
    private readonly Border _headerHost = new();
    private int _scopeFilter;

    public KeychainPage() : base("data")
    {
        Children.Add(Ui.Scroll(Ui.Col(22, _headerHost, _list)));
        Render();
    }

    protected override void Render()
    {
        _headerHost.Child = Ui.Header("Keychain", "SSH key tersimpan terenkripsi di vault. Pakai di host lewat Credentials → SSH Key.",
            TeamUi.ScopeFilter(_scopeFilter, i => { _scopeFilter = i; Render(); }),
            Ui.Secondary("Import", G.Download, () => _ = ImportDialog()),
            Ui.Primary("Generate Key", G.Sparkle, () => _ = GenerateDialog()));
        _list.Children.Clear();
        // Salinan key identik (pribadi / beberapa team) tampil sebagai satu baris
        var keys = M.KeysShown.Where(k => AppModel.MatchScope(_scopeFilter, M.SourcesOf(k))).ToArray();
        if (M.Keys.Length == 0)
        {
            _list.Children.Add(Ui.EmptyState(G.Key, "Belum ada SSH key", "Generate key Ed25519 baru atau import dari %USERPROFILE%\\.ssh.",
                Ui.Primary("Generate Key", G.Sparkle, () => _ = GenerateDialog())));
            return;
        }
        if (keys.Length == 0)
        {
            _list.Children.Add(Ui.Secondary("Tidak ada SSH key pada filter ini.").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.Margin = new Thickness(0, 60, 0, 0); }));
            return;
        }
        for (int i = 0; i < keys.Length; i++)
        {
            var row = KeyRow(keys[i]);
            _list.Children.Add(row);
            Ui.StaggerIn(row, i);
        }
    }

    private FrameworkElement KeyRow(SshKey k)
    {
        var icon = Ui.TintIcon(G.Key, "#F59E0B", 40, 16, 11);
        var copyIds = M.CopiesOf(k).Select(x => x.Id).ToHashSet();
        var used = M.HostsShown.Count(h => h.KeyId != null && copyIds.Contains(h.KeyId));
        var title = Ui.Text(k.Label, 14, FontWeights.SemiBold);
        var titleBox = new Grid { Children = { title } };
        title.DoubleTapped += (_, _) => StartRename(titleBox, k);
        ToolTipService.SetToolTip(title, "Klik dua kali untuk ganti nama");
        var isMemberRo = M.IsMemberTeamRecord(k.TeamId);
        var info = Ui.Col(3,
            Ui.Row(8, new UIElement?[] { titleBox }.Concat(TeamUi.Badges(M.SourcesOf(k)))
                .Append(Ui.Badge(k.KeyType.Replace("ssh-", "").ToUpperInvariant(), Theme.Accent2)).Append(used > 0 ? Ui.Pill($"{used} host") : null).ToArray()),
            Ui.Text(k.Fingerprint, 11, fg: Theme.Text2, mono: true).With(t => t.IsTextSelectionEnabled = true));
        var copy = Ui.Secondary("Salin public key", G.Copy, () => { Ui.CopyText(k.PublicKey); M.Flash("Public key disalin"); });
        var teamBtn = M.Teams.Length > 0 ? Ui.IconBtn(G.Team, "Pengaturan Team", () => _ = KeyTeamDialog(k)) : null;
        var rename = isMemberRo ? null : Ui.IconBtn(G.Rename, "Ganti nama", () => StartRename(titleBox, k));
        var del = isMemberRo ? null : Ui.IconBtn(G.Delete, "Hapus key", async () =>
        {
            var msg = used > 0 ? $"Key ini dipakai {used} host. Host tersebut tidak bisa login dengan key sampai kamu memilih key lain." : "Key akan dihapus dari vault di semua perangkat.";
            var copies = M.CopiesOf(k);
            if (await Ui.Confirm($"Hapus “{k.Label}”?", M.DeleteNote(copies, x => x.TeamId, msg))) M.DeleteCopies(copies, x => x.TeamId, M.DeleteKey);
        }, Theme.Brush("#E5484D"));
        var install = Ui.Primary("Pasang ke server…", G.Upload, () => _ = InstallDialog(k));
        ToolTipService.SetToolTip(install, "Tambahkan public key ini ke ~/.ssh/authorized_keys server (seperti ssh-copy-id)");
        var row = Ui.Columns("Auto,*,Auto", 14, icon, info, Ui.Row(4, install, copy, teamBtn, rename, del));
        var card = Ui.HoverCard(row, 14);
        card.ContextFlyout = new MenuFlyout
        {
            Items =
            {
                new MenuFlyoutItem { Text = "Salin public key" }.With(i => i.Click += (_, _) => { Ui.CopyText(k.PublicKey); M.Flash("Public key disalin"); }),
                new MenuFlyoutItem { Text = "Salin fingerprint" }.With(i => i.Click += (_, _) => Ui.CopyText(k.Fingerprint)),
                new MenuFlyoutItem { Text = "Pasang ke server…" }.With(i => i.Click += (_, _) => _ = InstallDialog(k)),
            }
        };
        return card;
    }

    /// <summary>
    /// Terapkan centang team ke semua salinan key yang boleh ditulis: salinan team yang masih dicentang dipertahankan,
    /// team baru dibuatkan salinan, team yang dicentang-hapus dicabut (salinannya dihapus; bila tak tersisa, jadi pribadi).
    /// </summary>
    private void ApplyKeyTeamScope(SshKey k, TeamScopeSelection sel)
    {
        var copies = M.CopiesOf(k).Where(c => M.CanWriteCopy(c.TeamId)).ToList();
        var used = new HashSet<string>(StringComparer.Ordinal);
        int shared = 0;
        if (sel.TeamIds.Count > 0)
        {
            foreach (var t in sel.TeamIds)
            {
                var target = copies.FirstOrDefault(c => c.TeamId == t && !used.Contains(c.Id))
                    ?? copies.FirstOrDefault(c => c.Id == k.Id && string.IsNullOrEmpty(c.TeamId) && !used.Contains(c.Id));
                var id = target?.Id ?? M.ImportKey(k.Label, k.PrivateKey, k.Passphrase).Id;
                M.TeamSetRecordScope(TeamRecordKind.SshKey, id, t, null, sel.StripSecrets);
                used.Add(id);
                shared++;
            }
        }
        else if (sel.ProposedTeamIds.Count > 0)
        {
            var first = true;
            foreach (var pt in sel.ProposedTeamIds)
            {
                var id = first && copies.FirstOrDefault(c => c.Id == k.Id) is { } prim ? prim.Id : M.ImportKey(k.Label, k.PrivateKey, k.Passphrase).Id;
                M.TeamSetRecordScope(TeamRecordKind.SshKey, id, null, pt, false);
                used.Add(id);
                first = false;
            }
        }
        foreach (var c in copies.Where(c => string.IsNullOrEmpty(c.TeamId) && !used.Contains(c.Id)))
        {
            if (sel.TeamIds.Count == 0 && sel.ProposedTeamIds.Count == 0 && !string.IsNullOrEmpty(c.ProposedTeamId))
                M.TeamSetRecordScope(TeamRecordKind.SshKey, c.Id, null, null, false);
            used.Add(c.Id);
        }
        foreach (var c in copies.Where(c => !string.IsNullOrEmpty(c.TeamId) && !used.Contains(c.Id)))
        {
            if (used.Count == 0) { M.TeamSetRecordScope(TeamRecordKind.SshKey, c.Id, null, null, false); used.Add(c.Id); }
            else M.DeleteKey(c);
        }
        if (shared > 1) M.Flash($"SSH key “{k.Label}” dibagikan ke {shared} team");
    }

    private async Task KeyTeamDialog(SshKey k)
    {
        ContentDialog? d = null;
        var (card, isRo, sel) = TeamUi.ScopePickerMulti(TeamRecordKind.SshKey, k.Id, k.TeamId, k.ProposedTeamId, k.StripSecrets, true,
            _ => d?.Hide(), M.WritableTeamIds(M.CopiesOf(k), x => x.TeamId));
        if (card == null) return;
        d = Ui.Dialog($"Team — {k.Label}", card.With(c => ((FrameworkElement)c).Width = 420), isRo ? null : "Simpan");
        if (await d.ShowAsync() == ContentDialogResult.Primary && !isRo)
        {
            ApplyKeyTeamScope(k, sel);
            if (sel.TotalSelected <= 1) M.Flash("Pengaturan team SSH key disimpan");
        }
    }

    /// <summary>
    /// Pasang public key ke server tersimpan (seperti ssh-copy-id): login dengan kredensial host saat ini, tambahkan
    /// key ke ~/.ssh/authorized_keys bila belum ada. Opsional: host itu langsung beralih login memakai key ini.
    /// Private key tetap hanya di vault terenkripsi.
    /// </summary>
    private async Task InstallDialog(SshKey k)
    {
        var hosts = M.HostsShown.OrderBy(h => h.Title(), StringComparer.OrdinalIgnoreCase).ToList();
        if (hosts.Count == 0) { M.Flash("Belum ada host. Tambahkan host dulu."); return; }
        var pick = new ComboBox { PlaceholderText = "Pilih host", MinWidth = 380, HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var h in hosts) pick.Items.Add($"{h.Title()} — {h.Address()}");
        var switchAuth = new CheckBox { Content = "Setelah terpasang, host ini login memakai key ini", IsChecked = true };
        var status = Ui.Text("", 12, wrap: true);
        var busy = new ProgressRing { Width = 16, Height = 16, IsActive = false };
        var content = Ui.Col(10,
            Ui.Secondary($"Public key “{k.Label}” ({k.Fingerprint}) ditambahkan ke ~/.ssh/authorized_keys di server. Login memakai kredensial host yang tersimpan; private key tidak pernah dikirim.", 12.5, true),
            pick, switchAuth, Ui.Row(8, busy, status));
        var d = Ui.Dialog("Pasang key ke server", content.With(c => c.Width = 440), "Pasang");
        d.PrimaryButtonClick += async (s, a) =>
        {
            var deferral = a.GetDeferral();
            a.Cancel = true;
            try
            {
                if (pick.SelectedIndex < 0) { status.Text = "Pilih host dulu"; return; }
                var h = hosts[pick.SelectedIndex];
                if (M.SshTarget(h.Id) is not { } target) { status.Text = "Host tidak ditemukan"; return; }
                busy.IsActive = true; s.IsPrimaryButtonEnabled = false;
                status.Text = $"Menyambung ke {h.Title()}…";
                var r = await HostKeys.Connect("pasang key", () => GoshellCoreMethods.InstallPublicKey(target, k.PublicKey));
                M.Audit("key.install", h.Title(), r.AlreadyPresent ? "sudah ada" : k.Fingerprint);
                if (switchAuth.IsChecked == true && (h.Auth != AuthMethod.Key || h.KeyId != k.Id))
                    M.Save(h with { Auth = AuthMethod.Key, KeyId = k.Id });
                M.Flash(r.AlreadyPresent ? $"Key sudah terpasang di {h.Title()}" : $"Key terpasang di {h.Title()}");
                a.Cancel = false;
                s.Hide();
            }
            catch (Exception e) { status.Text = "Gagal: " + Errors.Text(e); status.Foreground = Theme.Brush(Theme.Orange); }
            finally { busy.IsActive = false; s.IsPrimaryButtonEnabled = true; deferral.Complete(); }
        };
        await d.ShowAsync();
    }

    private void StartRename(Grid box, SshKey k)
    {
        var tb = new TextBox { Text = k.Label, MinWidth = 200 };
        void Commit()
        {
            var v = tb.Text.Trim();
            // Ganti nama semua salinan yang boleh ditulis agar tetap tampil sebagai satu
            if (v.Length > 0 && v != k.Label) { foreach (var c in M.CopiesOf(k).Where(c => M.CanWriteCopy(c.TeamId))) M.RenameKey(c, v); }
            else Render();
        }
        tb.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter) Commit();
            else if (e.Key == Windows.System.VirtualKey.Escape) Render();
        };
        tb.LostFocus += (_, _) => Commit();
        box.Children.Clear();
        box.Children.Add(tb);
        tb.Loaded += (_, _) => { tb.Focus(FocusState.Programmatic); tb.SelectAll(); };
    }

    private async Task GenerateDialog()
    {
        var label = Ui.Field("Label (mis. Laptop kantor)", Environment.MachineName);
        var (teamCard, _, teamSel) = TeamUi.ScopePickerMulti(TeamRecordKind.SshKey, "", null, null, false, true);
        var content = Ui.Col(10, Ui.Secondary("Membuat pasangan key Ed25519 baru — cepat, aman, dan didukung semua server modern.", 13, true), teamCard, label);
        content.Width = 440;
        var d = Ui.Dialog("Generate SSH key", new ScrollViewer { Content = content, MaxHeight = 520 }, "Generate");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        SshKey k;
        try
        {
            k = M.GenerateKey(label.Text.Trim().Length == 0 ? "key" : label.Text.Trim());
            if (teamSel.TotalSelected > 0) ApplyKeyTeamScope(k, teamSel);
        }
        catch (Exception e) { M.Flash(Errors.Text(e)); return; }
        var pub = new TextBox { Text = k.PublicKey, IsReadOnly = true, TextWrapping = TextWrapping.Wrap, FontFamily = Theme.MonoFont, FontSize = 11.5 };
        var done = Ui.Dialog("Key berhasil dibuat", Ui.Col(10,
            Ui.Secondary("Private key tersimpan terenkripsi di vault (tidak pernah ditulis polos ke disk). Pasang public key ke server, atau salin untuk ditambahkan manual ke ~/.ssh/authorized_keys.", 13, true), pub), "Pasang ke server…", "Tutup");
        done.SecondaryButtonText = "Salin public key";
        var res = await done.ShowAsync();
        if (res == ContentDialogResult.Primary) await InstallDialog(k);
        else if (res == ContentDialogResult.Secondary) { Ui.CopyText(k.PublicKey); M.Flash("Public key disalin"); }
    }

    private async Task ImportDialog()
    {
        var label = Ui.Field("Label");
        var key = new TextBox { PlaceholderText = "-----BEGIN OPENSSH PRIVATE KEY----- / RSA PEM / PuTTY .ppk", AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap, FontFamily = Theme.MonoFont, FontSize = 11, Height = 150 };
        var pass = new PasswordBox { PlaceholderText = "Passphrase (jika ada)" };
        var passField = RevealGuard.Wrap(pass, "passphrase");
        var error = new InfoBar { Severity = InfoBarSeverity.Error, IsClosable = false, IsOpen = false };
        var (teamCard, _, teamSel) = TeamUi.ScopePickerMulti(TeamRecordKind.SshKey, "", null, null, false, true);
        var pick = Ui.Secondary("Pilih file…", G.Folder, async () =>
        {
            var p = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(p, App.Window!.Hwnd);
            p.FileTypeFilter.Add("*");
            var f = await p.PickSingleFileAsync();
            if (f == null) return;
            try
            {
                key.Text = await File.ReadAllTextAsync(f.Path);
                if (label.Text.Length == 0) label.Text = Path.GetFileNameWithoutExtension(f.Name);
            }
            catch (Exception e) { error.Message = e.Message; error.IsOpen = true; }
        });
        var content = Ui.Col(10, Ui.Secondary("Pilih file private key (mis. %USERPROFILE%\\.ssh\\id_ed25519) atau tempel isinya. Format OpenSSH, PEM (RSA/PKCS#8), atau PuTTY .ppk.", 13, true),
            teamCard, label, key, passField, pick, error);
        content.Width = 460;
        var d = Ui.Dialog("Import SSH key", new ScrollViewer { Content = content, MaxHeight = 540 }, "Import");
        d.PrimaryButtonClick += (s, a) =>
        {
            try
            {
                var imported = M.ImportKey(label.Text.Trim().Length == 0 ? "key" : label.Text.Trim(), key.Text, pass.Password.Length == 0 ? null : pass.Password);
                if (teamSel.TotalSelected > 0) ApplyKeyTeamScope(imported, teamSel);
                if (teamSel.TotalSelected <= 1) M.Flash("Key berhasil diimport");
            }
            catch (Exception e) { error.Message = Errors.Text(e); error.IsOpen = true; a.Cancel = true; }
        };
        await d.ShowAsync();
    }
}
