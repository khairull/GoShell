using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Hasil pilihan multi-team pada editor item.</summary>
internal sealed class TeamScopeSelection
{
    public List<string> TeamIds { get; } = [];
    public List<string> ProposedTeamIds { get; } = [];
    public bool StripSecrets { get; set; }

    public string? PrimaryTeamId => TeamIds.Count > 0 ? TeamIds[0] : null;
    public string? PrimaryProposedTeamId => TeamIds.Count == 0 && ProposedTeamIds.Count > 0 ? ProposedTeamIds[0] : null;
    public IEnumerable<string> ExtraTeamIds => TeamIds.Skip(1);
    public IEnumerable<string> ExtraProposedTeamIds => TeamIds.Count == 0 ? ProposedTeamIds.Skip(1) : [];
    public int TotalSelected => TeamIds.Count > 0 ? TeamIds.Count : ProposedTeamIds.Count;
}

/// <summary>Komponen UI bersama untuk badge, filter, dan pemilih kepemilikan Team di Host, Database, Keychain, Snippets, dan Forwarding.</summary>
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

    /// <summary>Lencana semua sumber salinan (pribadi tidak diberi lencana): Team A, Team B, Usulan Team.</summary>
    public static IEnumerable<UIElement> Badges(IEnumerable<CopySource> sources)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var s in sources)
        {
            var key = (s.TeamId ?? "") + "|" + (s.ProposedTeamId ?? "");
            if (!seen.Add(key)) continue;
            if (Badge(s.TeamId, s.ProposedTeamId, s.StripSecrets) is { } b) yield return b;
        }
    }

    public static bool MatchScope(int filter, string? teamId) => filter switch
    {
        1 => string.IsNullOrEmpty(teamId),
        2 => !string.IsNullOrEmpty(teamId),
        _ => true,
    };

    /// <summary>
    /// Kartu pemilih multi-team untuk dialog/panel editor (Host, Database, Snippet, PortForward, Keychain).
    /// Mendukung pemilihan beberapa team sekaligus dengan checkbox.
    /// </summary>
    public static (UIElement? Card, bool IsMemberReadOnly, TeamScopeSelection Selection) ScopePickerMulti(
        TeamRecordKind kind,
        string recordId,
        string? initialTeamId,
        string? initialProposedId,
        bool initialStripSecrets,
        bool canStripSecrets,
        Action<string>? onDuplicated = null,
        IEnumerable<string>? initialTeamIds = null)
    {
        var sel = new TeamScopeSelection { StripSecrets = initialStripSecrets };
        if (!string.IsNullOrEmpty(initialTeamId)) sel.TeamIds.Add(initialTeamId);
        // Kartu gabungan: centang semua team tempat salinan identiknya sudah ada
        foreach (var t in initialTeamIds ?? []) if (!sel.TeamIds.Contains(t)) sel.TeamIds.Add(t);
        if (!string.IsNullOrEmpty(initialProposedId)) sel.ProposedTeamIds.Add(initialProposedId);

        var m = App.Model;
        if (m.Teams.Length == 0) return (null, false, sel);

        var isNew = string.IsNullOrEmpty(recordId);
        var isMemberRo = !isNew && m.IsMemberTeamRecord(initialTeamId);
        if (isMemberRo)
        {
            var tname = m.TeamById(initialTeamId)?.Name ?? "Team";
            var msg = initialStripSecrets && canStripSecrets
                ? $"Item dari team “{tname}” (tanpa rahasia). Anda dapat mengisi kredensial Anda sendiri, atau menduplikatnya sebagai pribadi."
                : $"Item dari team “{tname}” bersifat baca-saja untuk anggota.";
            var dup = Ui.Secondary("Duplikat sebagai pribadi", G.Copy, () =>
            {
                if (m.TeamDuplicateAsPersonal(kind, recordId) is { } newId)
                {
                    m.Flash("Item diduplikat sebagai pribadi");
                    onDuplicated?.Invoke(newId);
                }
            });
            var card = Ui.Card(Ui.Col(8,
                Ui.Row(6, Ui.Badge("TEAM", "#A855F7"), initialStripSecrets && canStripSecrets ? Ui.Badge("ISI KREDENSIAL SENDIRI", Theme.Orange) : Ui.Badge("BACA-SAJA", "#64748B")),
                Ui.Secondary(msg, 12, true),
                dup.With(b => b.HorizontalAlignment = HorizontalAlignment.Left)), 12, 10);
            return (card, !(initialStripSecrets && canStripSecrets), sel);
        }

        var masterTeams = m.Teams.Where(t => t.Role is TeamRole.Master or TeamRole.Admin).ToArray();
        var memberTeams = m.Teams.Where(t => t.Role == TeamRole.Member).ToArray();
        var col = Ui.Col(8, Ui.Text("Team", 12, FontWeights.SemiBold));

        // Pastikan urutan TeamIds tetap menjaga initialTeamId di indeks 0 jika masih dipilih
        void SetChecked(List<string> list, string id, bool check, string? keepFirst)
        {
            if (check)
            {
                if (!list.Contains(id))
                {
                    if (id == keepFirst) list.Insert(0, id);
                    else list.Add(id);
                }
            }
            else
            {
                list.Remove(id);
            }
        }

        var multiHint = Ui.Secondary("", 11.5, true);
        multiHint.Visibility = Visibility.Collapsed;
        CheckBox? stripBox = null;
        StackPanel? memberSection = null;

        void RefreshDynamic()
        {
            if (stripBox != null) stripBox.Visibility = sel.TeamIds.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (memberSection != null) memberSection.Visibility = sel.TeamIds.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            var count = sel.TotalSelected;
            if (count > 1)
            {
                multiHint.Text = sel.TeamIds.Count > 1
                    ? $"Dipilih {count} team — item akan dibagikan ke masing-masing team yang dicentang."
                    : $"Dipilih {count} team — usulan akan dikirim ke masing-masing team yang dicentang.";
                multiHint.Visibility = Visibility.Visible;
            }
            else
            {
                multiHint.Visibility = Visibility.Collapsed;
            }
        }

        if (masterTeams.Length > 0)
        {
            var checks = new List<CheckBox>();
            var headerRow = Ui.Columns("*,Auto", 8,
                Ui.Secondary("Bagikan ke team (Ketua / Admin) — kosongkan jika pribadi", 11.5, true),
                masterTeams.Length > 1
                    ? Ui.Plain(Ui.Text("Pilih semua", 11, FontWeights.SemiBold, Theme.AccentBrush), () =>
                    {
                        bool allChecked = checks.All(c => c.IsChecked == true);
                        foreach (var cb in checks) cb.IsChecked = !allChecked;
                    }, new Thickness(4, 1, 4, 1))
                    : new Border());
            col.Children.Add(headerRow);

            var listPanel = Ui.Col(2);
            foreach (var t in masterTeams)
            {
                var teamId = t.Id;
                var cb = new CheckBox
                {
                    Content = t.Name,
                    IsChecked = sel.TeamIds.Contains(teamId),
                    MinWidth = 0,
                };
                cb.Checked += (_, _) =>
                {
                    SetChecked(sel.TeamIds, teamId, true, initialTeamId);
                    sel.ProposedTeamIds.Clear();
                    RefreshDynamic();
                };
                cb.Unchecked += (_, _) =>
                {
                    SetChecked(sel.TeamIds, teamId, false, initialTeamId);
                    RefreshDynamic();
                };
                checks.Add(cb);
                listPanel.Children.Add(cb);
            }
            col.Children.Add(masterTeams.Length > 4
                ? new ScrollViewer { Content = listPanel, MaxHeight = 132 }
                : listPanel);

            if (canStripSecrets)
            {
                stripBox = new CheckBox
                {
                    Content = "Tanpa rahasia (anggota isi kredensial sendiri)",
                    IsChecked = sel.StripSecrets,
                };
                stripBox.Checked += (_, _) => sel.StripSecrets = true;
                stripBox.Unchecked += (_, _) => sel.StripSecrets = false;
                col.Children.Add(stripBox);
            }
        }

        if (memberTeams.Length > 0)
        {
            var checks = new List<CheckBox>();
            var headerRow = Ui.Columns("*,Auto", 8,
                Ui.Secondary("Usulkan ke team (Anggota) — kosongkan jika pribadi saja", 11.5, true),
                memberTeams.Length > 1
                    ? Ui.Plain(Ui.Text("Pilih semua", 11, FontWeights.SemiBold, Theme.AccentBrush), () =>
                    {
                        bool allChecked = checks.All(c => c.IsChecked == true);
                        foreach (var cb in checks) cb.IsChecked = !allChecked;
                    }, new Thickness(4, 1, 4, 1))
                    : new Border());
            var listPanel = Ui.Col(2);
            foreach (var t in memberTeams)
            {
                var teamId = t.Id;
                var cb = new CheckBox
                {
                    Content = $"Usulkan ke {t.Name}",
                    IsChecked = sel.ProposedTeamIds.Contains(teamId),
                    MinWidth = 0,
                };
                cb.Checked += (_, _) =>
                {
                    SetChecked(sel.ProposedTeamIds, teamId, true, initialProposedId);
                    RefreshDynamic();
                };
                cb.Unchecked += (_, _) =>
                {
                    SetChecked(sel.ProposedTeamIds, teamId, false, initialProposedId);
                    RefreshDynamic();
                };
                checks.Add(cb);
                listPanel.Children.Add(cb);
            }
            memberSection = Ui.Col(4, headerRow, memberTeams.Length > 4
                ? new ScrollViewer { Content = listPanel, MaxHeight = 132 }
                : listPanel);
            col.Children.Add(memberSection);
        }

        col.Children.Add(multiHint);
        RefreshDynamic();
        return (Ui.Card(col, 12, 10), false, sel);
    }
}
