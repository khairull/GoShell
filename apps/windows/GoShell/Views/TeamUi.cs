using System;
using System.Linq;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Komponen UI bersama untuk badge, filter, dan pemilih kepemilikan Team di Database, Keychain, Snippets, dan Forwarding.</summary>
internal static class TeamUi
{
    public static UIElement? Badge(string? teamId, string? proposedTeamId, bool stripSecrets = false)
    {
        var m = App.Model;
        if (!string.IsNullOrEmpty(teamId))
        {
            var name = m.TeamById(teamId)?.Name ?? "Team";
            return Ui.Badge(stripSecrets ? $"{name} · isi kredensial" : name, "#A855F7");
        }
        if (!string.IsNullOrEmpty(proposedTeamId))
            return Ui.Badge("Usulan Team", Theme.Orange);
        return null;
    }

    public static UIElement? ScopeFilter(int current, Action<int> onChanged)
    {
        if (App.Model.Teams.Length == 0) return null;
        return Ui.Segmented(["Semua", "Pribadi", "Team"], current, onChanged).With(s => s.Width = 175);
    }

    public static bool MatchScope(int filter, string? teamId) => filter switch
    {
        1 => string.IsNullOrEmpty(teamId),
        2 => !string.IsNullOrEmpty(teamId),
        _ => true,
    };

    /// <summary>
    /// Kartu pemilih Team untuk dialog editor (Database, Snippet, PortForward, Keychain).
    /// Mengembalikan UIElement (atau null jika user belum tergabung di team mana pun) dan `isReadOnly` untuk anggota.
    /// </summary>
    public static (UIElement? Card, bool IsMemberReadOnly) ScopePicker(
        TeamRecordKind kind,
        string recordId,
        string? initialTeamId,
        string? initialProposedId,
        bool initialStripSecrets,
        bool canStripSecrets,
        Action<string?, string?, bool> onChanged,
        Action? onDuplicated = null)
    {
        var m = App.Model;
        if (m.Teams.Length == 0) return (null, false);

        var isNew = string.IsNullOrEmpty(recordId);
        var isMemberRo = !isNew && m.IsMemberTeamRecord(initialTeamId);
        if (isMemberRo)
        {
            var tname = m.TeamById(initialTeamId)?.Name ?? "Team";
            var msg = initialStripSecrets && canStripSecrets
                ? $"Item dari team “{tname}” (tanpa rahasia). Anda dapat mengisi password Anda sendiri, atau menduplikatnya sebagai pribadi."
                : $"Item dari team “{tname}” bersifat baca-saja untuk anggota.";
            var dup = Ui.Secondary("Duplikat sebagai pribadi", G.Copy, () =>
            {
                if (m.TeamDuplicateAsPersonal(kind, recordId) != null)
                {
                    m.Flash("Item diduplikat sebagai pribadi");
                    onDuplicated?.Invoke();
                }
            });
            var card = Ui.Card(Ui.Col(8,
                Ui.Row(6, Ui.Badge("TEAM", "#A855F7"), initialStripSecrets && canStripSecrets ? Ui.Badge("ISI KREDENSIAL SENDIRI", Theme.Orange) : Ui.Badge("BACA-SAJA", "#64748B")),
                Ui.Secondary(msg, 12, true),
                dup.With(b => b.HorizontalAlignment = HorizontalAlignment.Left)), 12, 10);
            return (card, !(initialStripSecrets && canStripSecrets));
        }

        var teamId = initialTeamId;
        var proposedId = initialProposedId;
        var strip = initialStripSecrets;
        var masterTeams = m.Teams.Where(t => t.Role is TeamRole.Master or TeamRole.Admin).ToArray();
        var memberTeams = m.Teams.Where(t => t.Role == TeamRole.Member).ToArray();
        var col = Ui.Col(8, Ui.Text("Team", 12, FontWeights.SemiBold));

        if (masterTeams.Length > 0)
        {
            var cb = new ComboBox { Header = "Bagikan ke team (Ketua / Admin)", HorizontalAlignment = HorizontalAlignment.Stretch };
            cb.Items.Add("Pribadi (tidak dibagikan)");
            foreach (var t in masterTeams) cb.Items.Add(t.Name);
            var idx = string.IsNullOrEmpty(teamId) ? 0 : Array.FindIndex(masterTeams, t => t.Id == teamId) + 1;
            cb.SelectedIndex = Math.Max(0, idx);

            CheckBox? stripBox = null;
            if (canStripSecrets)
            {
                stripBox = new CheckBox
                {
                    Content = "Tanpa rahasia (anggota isi kredensial sendiri)",
                    IsChecked = strip,
                    Visibility = cb.SelectedIndex > 0 ? Visibility.Visible : Visibility.Collapsed,
                };
                stripBox.Checked += (_, _) => { strip = true; onChanged(teamId, proposedId, strip); };
                stripBox.Unchecked += (_, _) => { strip = false; onChanged(teamId, proposedId, strip); };
            }
            cb.SelectionChanged += (_, _) =>
            {
                teamId = cb.SelectedIndex <= 0 ? null : masterTeams[cb.SelectedIndex - 1].Id;
                if (teamId != null) proposedId = null;
                if (stripBox != null) stripBox.Visibility = teamId != null ? Visibility.Visible : Visibility.Collapsed;
                onChanged(teamId, proposedId, strip);
            };
            col.Children.Add(cb);
            if (stripBox != null) col.Children.Add(stripBox);
        }

        if (memberTeams.Length > 0 && string.IsNullOrEmpty(teamId))
        {
            var cb = new ComboBox { Header = "Usulkan ke team (Anggota)", HorizontalAlignment = HorizontalAlignment.Stretch };
            cb.Items.Add("Pribadi saja (tidak dikirim ke ketua)");
            foreach (var t in memberTeams) cb.Items.Add($"Usulkan ke {t.Name}");
            var idx = string.IsNullOrEmpty(proposedId) ? 0 : Array.FindIndex(memberTeams, t => t.Id == proposedId) + 1;
            cb.SelectedIndex = Math.Max(0, idx);
            cb.SelectionChanged += (_, _) =>
            {
                proposedId = cb.SelectedIndex <= 0 ? null : memberTeams[cb.SelectedIndex - 1].Id;
                onChanged(teamId, proposedId, strip);
            };
            col.Children.Add(cb);
        }

        return (Ui.Card(col, 12, 10), false);
    }
}
