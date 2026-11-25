using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI.Text;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>Pabrik elemen baris untuk ItemsRepeater (baris dibuat hanya saat terlihat).</summary>
internal sealed class RowFactory(Func<int, UIElement> build) : IElementFactory
{
    public UIElement GetElement(ElementFactoryGetArgs args) => build((int)args.Data);
    public void RecycleElement(ElementFactoryRecycleArgs args) { }
}

/// <summary>
/// Tabel hasil query ala TablePlus: header tetap + klik kolom untuk Sort ASC/DESC, baris tervirtualisasi,
/// klik sel untuk salin, klik 2× sel untuk edit inline (staging), klik kanan baris untuk hapus/salin JSON.
/// </summary>
internal sealed class ResultGrid : Grid
{
    private const double RowHeight = 28;

    public ResultGrid(QueryResult r, ulong rowOffset = 0, string? highlightColumn = null, DbWorkspace? editableWs = null)
    {
        var cols = r.Columns;
        var widths = new double[cols.Length];
        for (int c = 0; c < cols.Length; c++)
        {
            var len = cols[c].Length + 3;
            foreach (var row in r.Rows.Take(200)) len = Math.Max(len, Math.Min(60, row.Length > c ? (row[c]?.Length ?? 4) : 0));
            widths[c] = Math.Clamp(len * 7.4 + 26, 76, 380);
            if (cols[c] == highlightColumn) widths[c] = 112;
        }
        const double numWidth = 54;
        var total = numWidth + widths.Sum();

        bool canSort = editableWs != null && editableWs.Conn.Engine.IsSql() && editableWs.CurrentTab == DbWorkspace.Tab.Browse && editableWs.Filters.Length == 0;
        bool canEdit = editableWs != null && editableWs.Conn.Engine.IsSql() && editableWs.CurrentTab == DbWorkspace.Tab.Browse && editableWs.SelectedTable is { IsView: false };

        var header = new StackPanel { Orientation = Orientation.Horizontal, Height = 32, Background = Theme.Ink(0.05) };
        header.Children.Add(Cell("#", numWidth, Theme.Text3, FontWeights.SemiBold, right: true));
        for (int c = 0; c < cols.Length; c++)
        {
            var colName = cols[c];
            var sortMark = editableWs?.SortColumn == colName ? (editableWs.SortDesc ? " ▼" : " ▲") : "";
            var hCell = Cell(colName + sortMark, widths[c], editableWs?.SortColumn == colName ? Theme.AccentBrush : Theme.Text, FontWeights.SemiBold);
            if (canSort)
            {
                var btn = Ui.Plain(hCell, () => _ = editableWs!.ToggleSortAsync(colName), new Thickness(0));
                btn.Width = widths[c];
                btn.Height = 32;
                ToolTipService.SetToolTip(btn, $"Urutkan berdasarkan {colName} (klik lagi untuk balik / reset)");
                header.Children.Add(btn);
            }
            else
            {
                header.Children.Add(hCell);
            }
        }

        var copied = new Border
        {
            Visibility = Visibility.Collapsed, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, 0, 12), Padding = new Thickness(12, 6, 12, 7), CornerRadius = new CornerRadius(14),
            Background = Theme.Dark ? Theme.Brush("#1B222C", 0.97) : Theme.Brush("#FFFFFF"), BorderBrush = Theme.Ink(0.1), BorderThickness = new Thickness(1)
        };

        int stagedInsertCount = canEdit ? editableWs!.StagedInserts.Count : 0;
        int totalDisplayRows = r.Rows.Length + stagedInsertCount;

        UIElement BuildRow(int i)
        {
            // Baris baru inline (hijau ala DBX / TablePlus) ditampilkan di bagian bawah sebelum Commit
            if (i >= r.Rows.Length && canEdit)
            {
                int insIdx = i - r.Rows.Length;
                var insMap = editableWs!.StagedInserts[insIdx];
                var ip = new StackPanel { Orientation = Orientation.Horizontal, Height = RowHeight, Background = Theme.Brush("#22C55E", 0.16) };
                ip.Children.Add(Cell("+NEW", numWidth, Theme.Brush("#22C55E"), FontWeights.Bold, right: true, mono: true));
                for (int c = 0; c < cols.Length; c++)
                {
                    var colName = cols[c];
                    insMap.TryGetValue(colName, out var v);
                    var tb = v == null
                        ? Cell("DEFAULT", widths[c], Theme.Brush("#22C55E"), null, italic: true)
                        : Cell(v.Replace('\n', ' ').Replace('\r', ' '), widths[c], Theme.Text, FontWeights.SemiBold, mono: true);
                    var m = new MenuFlyout();
                    var mRm = new MenuFlyoutItem { Text = "Hapus baris baru ini dari staging", Icon = new FontIcon { Glyph = G.Delete } };
                    mRm.Click += (_, _) => editableWs.RemoveStagedInsert(insIdx);
                    m.Items.Add(mRm);
                    tb.ContextFlyout = m;
                    ip.Children.Add(tb);
                }
                return ip;
            }

            var row = r.Rows[i];
            bool rowDeleted = editableWs != null && editableWs.StagedDeletes.Contains(i);
            Brush rowBg = rowDeleted
                ? Theme.Brush("#EF4444", 0.16)
                : (i % 2 == 1 ? Theme.Ink(0.025) : new SolidColorBrush(Microsoft.UI.Colors.Transparent));

            var p = new StackPanel { Orientation = Orientation.Horizontal, Height = RowHeight, Background = rowBg };
            p.Children.Add(Cell((rowOffset + (ulong)i + 1).ToString(), numWidth, rowDeleted ? Theme.Brush("#EF4444") : Theme.Text3, null, right: true, mono: true));

            for (int c = 0; c < cols.Length; c++)
            {
                int rowIdx = i, colIdx = c;
                var colName = cols[c];
                bool isStaged = editableWs != null && editableWs.StagedCells.TryGetValue((rowIdx, colIdx), out var stagedVal);
                var v = isStaged ? editableWs!.StagedCells[(rowIdx, colIdx)] : (c < row.Length ? row[c] : null);

                FrameworkElement cell;
                if (colName == highlightColumn && v is { Length: > 0 })
                {
                    var color = v.StartsWith("PRI") ? "#F59E0B" : v.StartsWith("UNI") ? Theme.Accent3 : Theme.Accent2;
                    var label = v.StartsWith("PRI") ? "PRIMARY" : v.StartsWith("UNI") ? "UNIQUE" : "INDEX";
                    cell = new Border { Width = widths[c], Padding = new Thickness(8, 0, 8, 0), Child = Ui.Badge(label, color).With(b => b.HorizontalAlignment = HorizontalAlignment.Left) };
                }
                else
                {
                    var tb = v == null
                        ? Cell("NULL", widths[c], Theme.Text3, null, italic: true)
                        : Cell(v.Replace('\n', ' ').Replace('\r', ' '), widths[c], rowDeleted ? Theme.Text3 : Theme.Text, isStaged ? FontWeights.SemiBold : null, mono: true);
                    if (rowDeleted) tb.TextDecorations = TextDecorations.Strikethrough;
                    cell = isStaged
                        ? new Border { Width = widths[c], Background = Theme.Brush("#F59E0B", 0.18), Child = tb }
                        : tb;
                }

                var value = v;
                cell.Tapped += (_, _) =>
                {
                    if (value == null) return;
                    Ui.CopyText(value);
                    copied.Child = Ui.Text("Disalin: " + (value.Length > 40 ? value[..40] + "…" : value) + (canEdit ? "  (klik 2× untuk edit)" : ""), 12);
                    copied.Visibility = Visibility.Visible;
                    Ui.StaggerIn(copied, 0);
                    var stamp = value;
                    _ = Task.Delay(1400).ContinueWith(_ => copied.DispatcherQueue.TryEnqueue(() => { if (copied.Child is TextBlock t && t.Text.Contains(stamp.Length > 40 ? stamp[..40] : stamp)) copied.Visibility = Visibility.Collapsed; }));
                };

                if (canEdit)
                {
                    cell.DoubleTapped += (_, e) =>
                    {
                        e.Handled = true;
                        _ = EditCellDialog(editableWs!, rowIdx, colIdx, colName, value);
                    };
                }

                // Menu konteks klik kanan (salin sel, salin baris JSON, edit sel, tandai hapus baris)
                var menu = new MenuFlyout();
                if (value != null)
                {
                    var mCopy = new MenuFlyoutItem { Text = "Salin nilai sel", Icon = new FontIcon { Glyph = G.Copy } };
                    mCopy.Click += (_, _) => Ui.CopyText(value);
                    menu.Items.Add(mCopy);
                }
                var mRowJson = new MenuFlyoutItem { Text = "Salin baris (JSON)", Icon = new FontIcon { Glyph = G.Code } };
                mRowJson.Click += (_, _) =>
                {
                    var dict = new Dictionary<string, string?>();
                    for (int k = 0; k < cols.Length; k++) dict[cols[k]] = k < row.Length ? row[k] : null;
                    Ui.CopyText(JsonSerializer.Serialize(dict, new JsonSerializerOptions { WriteIndented = true }));
                };
                menu.Items.Add(mRowJson);

                if (canEdit)
                {
                    menu.Items.Add(new MenuFlyoutSeparator());
                    var mEdit = new MenuFlyoutItem { Text = $"Edit sel “{colName}”…", Icon = new FontIcon { Glyph = G.Edit } };
                    mEdit.Click += (_, _) => _ = EditCellDialog(editableWs!, rowIdx, colIdx, colName, value);
                    menu.Items.Add(mEdit);

                    var mDel = new MenuFlyoutItem
                    {
                        Text = rowDeleted ? "Batalkan hapus baris ini" : "Tandai hapus baris ini",
                        Icon = new FontIcon { Glyph = rowDeleted ? G.Refresh : G.Delete },
                    };
                    mDel.Click += (_, _) => editableWs!.ToggleStageDelete(rowIdx);
                    menu.Items.Add(mDel);
                }
                cell.ContextFlyout = menu;

                if (v is { Length: > 60 }) ToolTipService.SetToolTip(cell, v.Length > 2000 ? v[..2000] + "…" : v);
                p.Children.Add(cell);
            }
            return p;
        }

        var repeater = new ItemsRepeater
        {
            ItemsSource = Enumerable.Range(0, totalDisplayRows).ToList(),
            ItemTemplate = new RowFactory(BuildRow),
            Layout = new StackLayout { Orientation = Orientation.Vertical }
        };
        var body = new ScrollViewer { Content = repeater, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollMode = ScrollMode.Disabled, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        var inner = Ui.Rows("Auto,*", 0, header, body);
        inner.Width = total;
        inner.HorizontalAlignment = HorizontalAlignment.Left;
        var outer = new ScrollViewer
        {
            Content = inner, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollMode = ScrollMode.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled
        };
        var frame = new Border
        {
            Child = outer, CornerRadius = new CornerRadius(10), BorderBrush = Theme.CardStroke, BorderThickness = new Thickness(1),
            Background = Theme.Card
        };
        Children.Add(frame);
        if (cols.Length == 0)
        {
            frame.Child = Ui.Secondary(r.Affected is { } a ? $"Berhasil — {a} baris terpengaruh" : "Perintah berhasil dijalankan").With(t => { t.Margin = new Thickness(16); });
        }
        else if (r.Rows.Length == 0)
        {
            Children.Add(Ui.Secondary("0 baris").With(t => { t.HorizontalAlignment = HorizontalAlignment.Center; t.VerticalAlignment = VerticalAlignment.Center; }));
        }
        Children.Add(copied);
    }

    private static async Task EditCellDialog(DbWorkspace ws, int rowIdx, int colIdx, string colName, string? currentVal)
    {
        var nullCb = new CheckBox { Content = "Nilai NULL", IsChecked = currentVal == null };
        var box = new TextBox
        {
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            FontFamily = Theme.MonoFont,
            FontSize = 12.5,
            MinHeight = 84,
            MaxHeight = 260,
            IsEnabled = currentVal != null,
        };
        box.Text = (currentVal ?? "").Replace("\r\n", "\n").Replace("\r", "\n").Replace("\n", "\r\n");
        nullCb.Checked += (_, _) => box.IsEnabled = false;
        nullCb.Unchecked += (_, _) => { box.IsEnabled = true; box.Focus(FocusState.Programmatic); };

        var content = Ui.Col(8,
            Ui.Secondary($"Baris #{(ulong)rowIdx + 1 + ws.Offset} · Perubahan akan masuk daftar tunggu (klik Simpan Perubahan untuk mengeksekusi UPDATE).", 11.5, true),
            nullCb, box);
        content.Width = 460;
        var dlg = Ui.Dialog($"Edit — {colName}", content, "Terapkan");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        var nextVal = nullCb.IsChecked == true ? null : box.Text.Replace("\r\n", "\n");
        ws.StageCell(rowIdx, colIdx, nextVal);
    }

    private static TextBlock Cell(string text, double width, Brush fg, FontWeight? weight, bool right = false, bool mono = false, bool italic = false) => new()
    {
        Text = text, Width = width, Padding = new Thickness(8, 0, 8, 0), VerticalAlignment = VerticalAlignment.Center, FontSize = 12,
        Foreground = fg, FontWeight = weight ?? FontWeights.Normal, TextTrimming = TextTrimming.CharacterEllipsis,
        TextAlignment = right ? TextAlignment.Right : TextAlignment.Left, FontFamily = mono ? Theme.MonoFont : new FontFamily("Segoe UI Variable Text"),
        FontStyle = italic ? Windows.UI.Text.FontStyle.Italic : Windows.UI.Text.FontStyle.Normal
    };
}
