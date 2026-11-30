using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GoShell.Views;

/// <summary>Halaman penuh Kamus CLI & Shortcut di menu Sidebar kiri.</summary>
internal sealed class CliDictionaryPage : PageBase
{
    public CliDictionaryPage() : base("sessions")
    {
        Render();
    }

    protected override void Render()
    {
        Children.Clear();
        Children.Add(new CliDictionaryView(compact: false));
    }
}

/// <summary>
/// Komponen interaktif Kamus CLI & Shortcut (Nano, Vim, Bash, Ubuntu, Systemd, Jaringan, Disk, Docker, Database, CSIRT).
/// Dipakai di 2 tempat:
/// 1) Panel samping cepat di kanan atas Terminal (<c>compact: true</c>, Ctrl+Shift+K)
/// 2) Halaman penuh menu Kamus CLI di Sidebar (<c>compact: false</c>)
/// </summary>
internal sealed class CliDictionaryView : Grid
{
    private readonly AppModel M = App.Model;
    private readonly bool _compact;
    private string _category = "all";
    private string _query = "";

    private readonly StackPanel _catRow = new() { Orientation = Orientation.Horizontal, Spacing = 6, Margin = new Thickness(0, 0, 0, 16) };
    private readonly StackPanel _listHost = new() { Spacing = 8 };
    private readonly TextBox _searchBox;
    private TextBlock? _countLabel;

    public CliDictionaryView(bool compact)
    {
        _compact = compact;
        if (compact) Width = 380;

        _searchBox = new TextBox
        {
            PlaceholderText = compact
                ? "Cari cepat: cut, root, port, ctrl+u, vim…"
                : "Cari perintah, shortcut, fungsi, atau kata kunci (mis. cut, masuk root, cek port, ctrl+u, simpan paksa)…",
        };
        _searchBox.TextChanged += (_, _) => { _query = _searchBox.Text; RenderEntries(); };
        _searchBox.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter)
            {
                var top = FilteredEntries().FirstOrDefault();
                if (top != null) { e.Handled = true; TriggerPrimaryAction(top); }
            }
            else if (e.Key == Windows.System.VirtualKey.Escape && _compact)
            {
                e.Handled = true;
                M.ToggleDictionary(false);
            }
        };

        Loaded += (_, _) =>
        {
            if (_compact) _searchBox.Focus(FocusState.Programmatic);
        };

        BuildLayout();
        RenderCategories();
        RenderEntries();
    }

    public void FocusSearch() => _searchBox.Focus(FocusState.Programmatic);

    private void BuildLayout()
    {
        UIElement topHeader;
        if (_compact)
        {
            var title = Ui.Row(8,
                Ui.TintIcon("\uE82D", "#14B8A6", 26, 13, 7),
                Ui.Col(0,
                    Ui.Text("Kamus CLI & Shortcut", 13.5, FontWeights.Bold),
                    Ui.Secondary("Klik untuk kirim/tempel ke terminal aktif", 10.5)));
            var addBtn = Ui.IconBtn(G.Add, "Tambah kamus kustom…", () => _ = AddCustomDialog(), size: 11);
            var fullBtn = Ui.IconBtn(G.Apps, "Buka halaman penuh Kamus CLI", () => { M.ToggleDictionary(false); M.Navigate(Section.Dictionary); }, size: 11);
            var closeBtn = Ui.IconBtn(G.Close, "Tutup panel (Ctrl+Shift+K / Esc)", () => M.ToggleDictionary(false), size: 10);
            topHeader = Ui.Columns("*,Auto,Auto,Auto", 4, title, addBtn, fullBtn, closeBtn);
        }
        else
        {
            _countLabel = Ui.Secondary("");
            var addBtn = Ui.Primary("Tambah Kamus Kustom", G.Add, () => _ = AddCustomDialog());
            topHeader = Ui.Columns("*,Auto", 12,
                Ui.Col(2, Ui.Title("Kamus CLI & Shortcut"),
                    Ui.Row(8, Ui.Secondary("Referensi cepat Nano, Vim, Bash, Ubuntu, Jaringan, Docker & CSIRT — salin atau kirim langsung ke terminal aktif."), _countLabel)),
                addBtn);
        }

        var catScroll = new ScrollViewer
        {
            Content = _catRow,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollMode = ScrollMode.Disabled,
            Padding = new Thickness(0),
        };

        var entriesScroll = new ScrollViewer
        {
            Content = _listHost,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Padding = _compact ? new Thickness(0, 0, 4, 12) : new Thickness(0, 0, 6, 32),
        };

        var root = Ui.Rows("Auto,Auto,Auto,*", _compact ? 10 : 14, topHeader, _searchBox, catScroll, entriesScroll);
        root.Padding = _compact ? new Thickness(14, 12, 10, 8) : new Thickness(28, 24, 24, 12);

        if (_compact)
        {
            Background = Theme.Panel;
            BorderBrush = Theme.Ink(0.08);
            BorderThickness = new Thickness(1, 0, 0, 0);
        }
        Children.Add(root);
    }

    private void RenderCategories()
    {
        _catRow.Children.Clear();
        var all = CliDictionary.AllEntries().ToList();
        foreach (var (id, label, tint) in CliDictionary.Categories)
        {
            int count = id switch
            {
                "all" => all.Count,
                "fav" => all.Count(e => CliDictionary.IsFavorite(e.Id)),
                _ => all.Count(e => e.Category.Equals(id, StringComparison.OrdinalIgnoreCase)),
            };
            if (count == 0 && id is "fav" or "Kustom" && _category != id) continue;

            bool active = _category == id;
            var catId = id;
            var text = _compact && id != "all" && id != "fav" ? label : $"{label} ({count})";
            var chip = Ui.Plain(
                Ui.Text(text, _compact ? 11.5 : 12, active ? FontWeights.SemiBold : FontWeights.Normal,
                    active ? new SolidColorBrush(Colors.White) : Theme.Text2),
                () => { _category = catId; RenderCategories(); RenderEntries(); },
                new Thickness(_compact ? 9 : 11, 5, _compact ? 9 : 11, 5));
            chip.CornerRadius = new CornerRadius(14);
            chip.Background = active ? Theme.Brush(tint) : Theme.Ink(0.06);
            _catRow.Children.Add(chip);
        }
    }

    private List<CliEntry> FilteredEntries()
    {
        IEnumerable<CliEntry> src = CliDictionary.AllEntries();
        if (_category == "fav")
            src = src.Where(e => CliDictionary.IsFavorite(e.Id));
        else if (_category != "all")
            src = src.Where(e => e.Category.Equals(_category, StringComparison.OrdinalIgnoreCase));

        var q = _query.Trim();
        if (q.Length > 0)
        {
            var tokens = q.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            src = src.Where(e => tokens.All(tk =>
                e.Code.Contains(tk, StringComparison.OrdinalIgnoreCase)
                || e.Title.Contains(tk, StringComparison.OrdinalIgnoreCase)
                || e.Description.Contains(tk, StringComparison.OrdinalIgnoreCase)
                || e.Category.Contains(tk, StringComparison.OrdinalIgnoreCase)));
        }

        return src
            .OrderByDescending(e => CliDictionary.IsFavorite(e.Id))
            .ToList();
    }

    private void RenderEntries()
    {
        _listHost.Children.Clear();
        var items = FilteredEntries();
        if (_countLabel != null) _countLabel.Text = $"· {items.Count} entri";

        if (items.Count == 0)
        {
            _listHost.Children.Add(Ui.Secondary($"Tidak ada perintah/shortcut yang cocok dengan “{_query}”.", 12.5, true)
                .With(x => x.Margin = new Thickness(4, 24, 4, 0)));
            return;
        }

        if (_category == "all" && string.IsNullOrWhiteSpace(_query) && !_compact)
        {
            foreach (var grp in items.GroupBy(e => CliDictionary.IsFavorite(e.Id) ? "★ Favorit" : CategoryLabel(e.Category)))
            {
                _listHost.Children.Add(Ui.Caps($"{grp.Key} ({grp.Count()})").With(x => x.Margin = new Thickness(2, 10, 0, 2)));
                foreach (var entry in grp)
                    _listHost.Children.Add(BuildEntryCard(entry));
            }
        }
        else
        {
            foreach (var entry in items)
                _listHost.Children.Add(BuildEntryCard(entry));
        }
    }

    private static (string Label, string Tint) CategoryInfo(string cat)
    {
        var hit = CliDictionary.Categories.FirstOrDefault(c => c.Id.Equals(cat, StringComparison.OrdinalIgnoreCase));
        return hit.Id != null ? (hit.Label, hit.Tint) : (cat, "#64748B");
    }

    private static string CategoryLabel(string cat) => CategoryInfo(cat).Label;

    private UIElement BuildEntryCard(CliEntry e)
    {
        var (catLbl, catTint) = CategoryInfo(e.Category);
        bool fav = CliDictionary.IsFavorite(e.Id);
        bool hasTerm = M.ActiveSession != null;

        // Kotak kode/shortcut yang menonjol
        var codePill = new Border
        {
            Background = Theme.Dark ? Theme.Brush("#0D1117") : Theme.Ink(0.06),
            BorderBrush = Theme.Brush(catTint, 0.4),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(7),
            Padding = new Thickness(9, 4, 9, 5),
            HorizontalAlignment = HorizontalAlignment.Left,
            Child = Ui.Text(e.Code, _compact ? 12 : 12.5, FontWeights.Bold, Theme.Brush(catTint), mono: true).With(t =>
            {
                t.TextWrapping = TextWrapping.Wrap;
                t.IsTextSelectionEnabled = true;
            }),
        };

        var favBtn = Ui.Plain(
            Ui.Text(fav ? "★" : "☆", 14, FontWeights.Bold, fav ? Theme.Brush("#F59E0B") : Theme.Text3),
            () => { CliDictionary.ToggleFavorite(e.Id); RenderCategories(); RenderEntries(); },
            new Thickness(5, 1, 5, 1));
        ToolTipService.SetToolTip(favBtn, fav ? "Hapus dari Favorit" : "Sematkan ke Favorit");

        var badges = Ui.Row(6,
            _category == "all" || !string.IsNullOrWhiteSpace(_query) ? Ui.Badge(catLbl, catTint) : null,
            e.IsShortcut ? Ui.Pill("Shortcut") : null,
            e.IsCaution ? Ui.Badge("Hati-hati", "#EF4444") : null);

        // Tombol aksi interaktif
        var actions = Ui.Row(4);
        var copyBtn = Ui.IconBtn(G.Copy, "Salin perintah / shortcut", () =>
        {
            Ui.CopyText(e.Code);
            M.Flash($"Disalin: {e.Code}");
        }, size: 11);
        actions.Children.Add(copyBtn);

        if (hasTerm)
        {
            if (e.IsShortcut)
            {
                if (!string.IsNullOrEmpty(e.KeystrokeSequence))
                {
                    var sendKey = Ui.Secondary(_compact ? "Kirim" : "Kirim Shortcut", G.Terminal, () => SendShortcut(e));
                    sendKey.Padding = new Thickness(8, 3, 8, 4);
                    ToolTipService.SetToolTip(sendKey, $"Kirim sinyal tombol {e.Code} langsung ke terminal aktif ({M.ActiveSession!.Title})");
                    actions.Children.Add(sendKey);
                }
            }
            else
            {
                var insertBtn = Ui.Secondary("Tempel", G.Terminal, () => PasteCommand(e, execute: false));
                insertBtn.Padding = new Thickness(8, 3, 8, 4);
                ToolTipService.SetToolTip(insertBtn, "Masukkan perintah ke baris ketik terminal aktif (tanpa Enter, bisa diedit dulu)");

                var runBtn = Ui.Primary(_compact ? "↵" : "Jalankan ↵", G.Play, () => _ = RunCommandAsync(e));
                runBtn.Padding = new Thickness(8, 3, 8, 4);
                ToolTipService.SetToolTip(runBtn, $"Kirim & jalankan langsung di {M.ActiveSession!.Title}");

                actions.Children.Add(insertBtn);
                actions.Children.Add(runBtn);
            }
        }

        if (e.IsCustom)
        {
            var delBtn = Ui.IconBtn(G.Delete, "Hapus entri kustom", () =>
            {
                CliDictionary.RemoveCustom(e.Id);
                RenderCategories();
                RenderEntries();
            }, Theme.Brush("#E5484D"), size: 10);
            actions.Children.Add(delBtn);
        }

        if (_compact)
        {
            var head = Ui.Columns("*,Auto", 6, Ui.Row(6, favBtn, Ui.Text(e.Title, 12.5, FontWeights.SemiBold).With(t => t.TextWrapping = TextWrapping.Wrap)), badges);
            var codeAndAct = Ui.Columns("*,Auto", 6, codePill, actions);
            var desc = Ui.Secondary(e.Description, 11.5, true);
            return Ui.Card(Ui.Col(6, head, codeAndAct, desc), 11, 10);
        }
        else
        {
            var left = Ui.Col(5,
                Ui.Row(8, favBtn, Ui.Text(e.Title, 13.5, FontWeights.SemiBold), badges),
                codePill,
                Ui.Secondary(e.Description, 12, true));
            return Ui.HoverCard(Ui.Columns("*,Auto", 14, left, actions.With(a => a.VerticalAlignment = VerticalAlignment.Center)), 13, 11);
        }
    }

    private void TriggerPrimaryAction(CliEntry e)
    {
        if (M.ActiveSession != null)
        {
            if (e.IsShortcut && !string.IsNullOrEmpty(e.KeystrokeSequence)) SendShortcut(e);
            else PasteCommand(e, execute: false);
        }
        else
        {
            Ui.CopyText(e.Code);
            M.Flash($"Disalin: {e.Code}");
        }
    }

    private void SendShortcut(CliEntry e)
    {
        if (M.ActiveSession is not { } s || string.IsNullOrEmpty(e.KeystrokeSequence)) return;
        s.Send(e.KeystrokeSequence);
        s.Focus();
        M.Flash($"Shortcut {e.Code} dikirim ke {s.Title}");
    }

    private void PasteCommand(CliEntry e, bool execute)
    {
        if (M.ActiveSession is not { } s) return;
        s.Send(execute ? e.Code + "\r" : e.Code);
        s.Focus();
        if (!execute) M.Flash($"Ditempel ke {s.Title} (tekan Enter untuk menjalankan)");
    }

    private async Task RunCommandAsync(CliEntry e)
    {
        if (M.ActiveSession is not { } s) return;
        if (e.IsCaution)
        {
            if (!await Ui.Confirm($"Jalankan perintah ini di {s.Title}?", $"{e.Code}\n\n{e.Description}", "Jalankan", destructive: false))
                return;
        }
        PasteCommand(e, execute: true);
    }

    /// <summary>Tampilkan byte kontrol secara terbaca, mis. "^X ^S" atau "ESC :wq ⏎".</summary>
    private static string Visible(string seq)
    {
        var sb = new System.Text.StringBuilder();
        foreach (var c in seq)
        {
            sb.Append(c switch
            {
                '\u001b' => "ESC ",
                '\r' => "⏎ ",
                '\t' => "⇥ ",
                '\u007f' => "DEL ",
                '\0' => "^@ ",
                < ' ' => "^" + (char)(c + 64) + " ",
                _ => c.ToString(),
            });
        }
        return sb.ToString().Trim();
    }

    private async Task AddCustomDialog()
    {
        var catPick = new ComboBox { Header = "Kelompok / Kategori", HorizontalAlignment = HorizontalAlignment.Stretch };
        var catIds = CliDictionary.Categories.Where(c => c.Id is not ("all" or "fav")).Select(c => c.Id).ToList();
        foreach (var cid in catIds) catPick.Items.Add(CategoryLabel(cid));
        catPick.SelectedIndex = catIds.IndexOf("Kustom") is var ki && ki >= 0 ? ki : 0;

        var kindSegIdx = 0; // 0 = Command CLI, 1 = Shortcut
        var codeBox = Ui.Field("Perintah atau Shortcut (mis. sudo systemctl reload haproxy  atau  Ctrl+T)", mono: true);
        var titleBox = Ui.Field("Judul singkat (mis. Reload HAProxy tanpa putus koneksi)");
        var descBox = new TextBox
        {
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            PlaceholderText = "Penjelasan singkat kegunaan & catatan penting…",
            MinHeight = 72,
        };
        // Perekam shortcut: fokuskan tombol ini lalu tekan kombinasi (mis. Ctrl+T, atau berurutan Ctrl+X lalu Ctrl+S)
        var recordText = Ui.Text("⌨  Klik di sini lalu tekan kombinasi tombol…", 12.5);
        var recorder = new Button
        {
            Content = recordText,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(10, 8, 10, 8),
        };
        ToolTipService.SetToolTip(recorder, "Tekan beberapa kombinasi berturut-turut untuk urutan tombol. Esc, Enter & Tab ikut terekam.");
        var clearRec = Ui.IconBtn(G.Delete, "Kosongkan shortcut", () => { codeBox.Text = ""; codeBox.Focus(FocusState.Programmatic); }, size: 11);
        var preview = Ui.Secondary("", 11.5, true);
        var hint = Ui.Secondary("Bisa juga diketik: Ctrl+T · Alt+B · Shift+Tab · Ctrl+Up · F5 · Esc :wq Enter (pisahkan dengan spasi untuk urutan).", 11.5, true);
        var recRow = Ui.Columns("*,Auto", 6, recorder, clearRec);
        var shortcutBox = Ui.Col(6, recRow, hint, preview);
        shortcutBox.Visibility = Visibility.Collapsed;

        void UpdatePreview()
        {
            if (kindSegIdx != 1) return;
            if (string.IsNullOrWhiteSpace(codeBox.Text)) { preview.Text = ""; return; }
            preview.Text = KeySequence.TryParse(codeBox.Text, out var seq, out var err)
                ? "Dikirim ke terminal: " + Visible(seq)
                : "⚠ " + err;
        }
        codeBox.TextChanged += (_, _) => UpdatePreview();

        recorder.GotFocus += (_, _) => recordText.Text = "● Merekam… tekan kombinasi tombol";
        recorder.LostFocus += (_, _) => recordText.Text = "⌨  Klik di sini lalu tekan kombinasi tombol…";
        recorder.PreviewKeyDown += (_, e) =>
        {
            static bool Down(Windows.System.VirtualKey k) =>
                Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            var k = e.Key;
            if (k is Windows.System.VirtualKey.Control or Windows.System.VirtualKey.Shift or Windows.System.VirtualKey.Menu
                or Windows.System.VirtualKey.LeftControl or Windows.System.VirtualKey.RightControl
                or Windows.System.VirtualKey.LeftShift or Windows.System.VirtualKey.RightShift
                or Windows.System.VirtualKey.LeftMenu or Windows.System.VirtualKey.RightMenu
                or Windows.System.VirtualKey.LeftWindows or Windows.System.VirtualKey.RightWindows)
                return;
            var name = KeySequence.Describe(k, Down(Windows.System.VirtualKey.Control), Down(Windows.System.VirtualKey.Menu), Down(Windows.System.VirtualKey.Shift));
            e.Handled = true; // jangan sampai Esc/Enter menutup dialog atau Tab memindah fokus
            if (name == null) return;
            codeBox.Text = string.IsNullOrWhiteSpace(codeBox.Text) ? name : codeBox.Text.TrimEnd() + " " + name;
        };

        var kindSeg = Ui.Segmented(["Command CLI", "Shortcut Tombol"], 0, i =>
        {
            kindSegIdx = i;
            shortcutBox.Visibility = i == 1 ? Visibility.Visible : Visibility.Collapsed;
            codeBox.PlaceholderText = i == 1
                ? "Shortcut, mis. Ctrl+T  atau  Ctrl+X Ctrl+S  atau  Esc :wq Enter"
                : "Perintah, mis. sudo systemctl reload haproxy";
            UpdatePreview();
        });

        var col = Ui.Col(10, catPick, kindSeg, codeBox, shortcutBox, titleBox, descBox);
        col.Width = 460;
        var dlg = Ui.Dialog("Tambah Kamus Kustom", col, "Simpan");
        string? keySeq = null;
        dlg.PrimaryButtonClick += (_, args) =>
        {
            keySeq = null;
            if (string.IsNullOrWhiteSpace(codeBox.Text) || string.IsNullOrWhiteSpace(titleBox.Text))
            {
                M.Flash("Isi perintah/shortcut dan judul terlebih dahulu");
                args.Cancel = true;
                return;
            }
            if (kindSegIdx == 1)
            {
                if (!KeySequence.TryParse(codeBox.Text, out var seq, out var err))
                {
                    preview.Text = "⚠ " + err;
                    args.Cancel = true;
                    return;
                }
                keySeq = seq;
            }
        };
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        CliDictionary.AddCustom(new CliEntry
        {
            Category = catIds[Math.Max(0, catPick.SelectedIndex)],
            Code = string.Join(' ', codeBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries)),
            Title = titleBox.Text.Trim(),
            Description = descBox.Text.Trim(),
            IsShortcut = kindSegIdx == 1,
            KeystrokeSequence = kindSegIdx == 1 ? keySeq : null,
        });
        RenderCategories();
        RenderEntries();
        M.Flash("Entri berhasil ditambahkan ke Kamus CLI");
    }
}
