using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GoShell;

/// <summary>Galeri skrinsut terenkripsi (.gsshot): lihat, catatan, salin, ekspor PNG, hapus (docs/RENCANA-SKRINSUT.md §2.3).</summary>
internal static class ScreenshotsDialog
{
    private static AppModel M => App.Model;
    private const int PageSize = 24;
    private static string _filter = "";

    private sealed record Item(string Path, ShotMeta Meta, long Size);

    private static byte[]? Key()
    {
        var key = M.RecordingKey;
        if (key == null) M.Flash("Buka vault dulu");
        return key;
    }

    /// <summary>Metadata semua skrinsut, terbaru dulu. Berkas yang tidak bisa dibuka (vault lain / rusak) dilewati.</summary>
    private static List<Item> Load(byte[] key)
    {
        var list = new List<Item>();
        foreach (var f in ShotFile.List(Screenshots.Dir))
        {
            try
            {
                using var fs = File.OpenRead(f);
                list.Add(new Item(f, ShotFile.ReadMeta(fs, key), fs.Length));
            }
            catch { }
        }
        return list.OrderByDescending(i => i.Meta.Time).ToList();
    }

    /// <summary>Galeri. <paramref name="select"/> = mode pilih untuk "Buat laporan" (klik kartu = pilih/batal).</summary>
    public static async Task Show(bool select = false, IReadOnlyList<string>? preselected = null)
    {
        if (Key() is not { } key) return;
        List<Item> all;
        try { all = await Task.Run(() => Load(key)); }
        finally { CryptographicOperations.ZeroMemory(key); }

        var list = new StackPanel { Spacing = 10 };
        var scroll = new ScrollViewer { Content = list, MaxHeight = 520, MinWidth = 820 };
        // Mode pilih: tombol utama "Buat laporan" sejak awal (jadi tombol bawaan, bergaya aksen)
        var d = Ui.Dialog("Skrinsut (terenkripsi)", scroll, select ? "Buat laporan" : null, "Tutup");
        d.Resources["ContentDialogMaxWidth"] = 1000.0;
        var chosen = new HashSet<string>(preselected ?? [], StringComparer.OrdinalIgnoreCase);
        bool report = false;
        // Pindah ke mode pilih = tutup lalu buka ulang dialog dalam mode pilih (tombol & judul disusun sejak awal)
        bool toSelect = false;

        var menus = all.Select(i => i.Meta.Menu).Where(m => m.Length > 0).Distinct().OrderBy(m => m).ToList();
        if (_filter.Length > 0 && !menus.Contains(_filter)) _filter = "";
        var shown = PageSize;

        void Mode()
        {
            d.Title = select ? "Pilih skrinsut untuk laporan" : "Skrinsut (terenkripsi)";
            d.PrimaryButtonText = select ? $"Buat laporan ({chosen.Count})" : "";
            d.CloseButtonText = select ? "Batal" : "Tutup";
        }

        void Fill()
        {
            list.Children.Clear();
            // ComboBox filter dibuat ulang tiap render: elemen yang masih punya induk lama tidak boleh dipasang ke baris baru
            var filter = new ComboBox { MinWidth = 180 };
            filter.Items.Add("Semua menu");
            foreach (var m in menus) filter.Items.Add(m);
            filter.SelectedIndex = _filter.Length == 0 ? 0 : menus.IndexOf(_filter) + 1;
            filter.SelectionChanged += (_, _) =>
            {
                _filter = filter.SelectedIndex <= 0 ? "" : menus[filter.SelectedIndex - 1];
                shown = PageSize;
                Fill();
            };
            Mode();
            var items = _filter.Length == 0 ? all : all.Where(i => i.Meta.Menu == _filter).ToList();
            var info = select
                ? Ui.Secondary("Klik skrinsut untuk memilih / membatalkan, lalu \"Buat laporan\". Urutan di laporan mengikuti waktu.", 11.5, true)
                : Ui.Secondary($"{all.Count} skrinsut · {all.Sum(i => i.Size) / 1024.0 / 1024.0:0.0} MB · hanya bisa dibuka dari GoShell dengan vault ini. " +
                    "Penghapusan otomatis diatur di Akun → Penyimpanan log.", 11.5, true);
            UIElement? toReport = select || all.Count == 0 ? null : Ui.Secondary("Buat laporan…", G.Document, () => { toSelect = true; d.Hide(); });
            list.Children.Add(Ui.Columns("*,Auto,Auto", 10, info, toReport, filter));
            if (items.Count == 0) list.Children.Add(Ui.Secondary(all.Count == 0
                ? "Belum ada skrinsut. Klik ikon kamera di kanan atas atau tekan Ctrl+Shift+S." : "Tidak ada skrinsut untuk menu ini.", 13));
            foreach (var day in items.Take(shown).GroupBy(i => i.Meta.Time.ToLocalTime().Date))
            {
                list.Children.Add(Ui.Text(day.Key.ToString("dddd, d MMMM yyyy", new System.Globalization.CultureInfo("id-ID")), 13, FontWeights.SemiBold));
                var wrap = Ui.Wrap(10, 10);
                foreach (var it in day)
                {
                    Button? card = null;
                    void Mark()
                    {
                        var on = chosen.Contains(it.Path);
                        card!.BorderBrush = on ? Theme.AccentBrush : Theme.Ink(0.08);
                        card.BorderThickness = new Thickness(on ? 2 : 1);
                        card.Background = on ? Theme.Brush(Theme.Accent, 0.12) : Theme.Ink(0.03);
                    }
                    card = Card(it, () =>
                    {
                        if (!select) { d.Hide(); _ = View(it.Path); return; }
                        if (!chosen.Remove(it.Path)) chosen.Add(it.Path);
                        Mark();
                        Mode();
                    });
                    if (select) Mark();
                    wrap.Children.Add(card);
                }
                list.Children.Add(wrap);
            }
            if (items.Count > shown)
                list.Children.Add(Ui.Secondary($"Muat lebih banyak ({items.Count - shown} lagi)", null, () => { shown += PageSize; Fill(); }));
        }
        // Tanpa pilihan, klik "Buat laporan" hanya memberi tahu dan dialog tetap terbuka
        d.PrimaryButtonClick += (_, e) =>
        {
            if (select && chosen.Count == 0) { e.Cancel = true; App.Model.Flash("Pilih minimal satu skrinsut dulu"); return; }
            report = select;
        };
        Fill();
        await d.ShowAsync();
        if (toSelect) { await Show(select: true); return; }
        if (report)
            await ReportDialog.Show(all.Where(i => chosen.Contains(i.Path)).Select(i => i.Path).ToList());
    }

    private static Button Card(Item it, Action open)
    {
        var img = new Image { Width = 236, Height = 132, Stretch = Stretch.Uniform };
        _ = LoadThumb(it.Path, img);
        var m = it.Meta;
        var sub = string.Join(" · ", new[] { m.Time.ToLocalTime().ToString("HH:mm:ss"), m.Menu, m.Server }.Where(s => !string.IsNullOrEmpty(s)));
        var col = Ui.Col(4,
            new Border { Child = img, Background = Theme.Ink(0.05), CornerRadius = new CornerRadius(6) },
            Ui.Text(sub, 12, FontWeights.Medium).With(t => { t.MaxWidth = 236; t.TextTrimming = TextTrimming.CharacterEllipsis; }),
            m.Note is { Length: > 0 } n ? Ui.Secondary(n, 11.5).With(t => { t.MaxWidth = 236; t.TextTrimming = TextTrimming.CharacterEllipsis; }) : null);
        var b = Ui.Plain(col, open, new Thickness(8));
        b.Background = Theme.Ink(0.03);
        b.BorderBrush = Theme.Ink(0.08);
        b.BorderThickness = new Thickness(1);
        b.CornerRadius = new CornerRadius(8);
        ToolTipService.SetToolTip(b, $"{ShotFile.Id(it.Path)} · {m.Width}×{m.Height} · {it.Size / 1024.0:0} KB" + (m.Text != null ? " · ada teks terminal" : "")
            + (m.Redacted ? " · ada area disamarkan" : "") + (m.Agent is { } ag ? $" · diambil agen {ag}" : ""));
        return b;
    }

    private static async Task LoadThumb(string path, Image img)
    {
        if (M.RecordingKey is not { } key) return;
        try
        {
            var png = await Task.Run(() => { using var fs = File.OpenRead(path); return ShotFile.ReadAll(fs, key).Png; });
            img.Source = await Screenshots.ToImage(png, 472);
        }
        catch { }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    private static async Task View(string path)
    {
        if (Key() is not { } key) return;
        ShotMeta meta; byte[] png;
        try { (meta, png) = await Task.Run(() => { using var fs = File.OpenRead(path); return ShotFile.ReadAll(fs, key); }); }
        catch (Exception e) { M.Flash(e.Message); _ = Show(); return; }
        finally { CryptographicOperations.ZeroMemory(key); }

        var img = new Image { Stretch = Stretch.Uniform, MaxWidth = 940, Source = await Screenshots.ToImage(png) };
        var imgScroll = new ScrollViewer
        {
            Content = img, MaxHeight = 460, ZoomMode = ZoomMode.Enabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        };
        var note = new TextBox { Text = meta.Note ?? "", PlaceholderText = "Catatan (opsional)", MinWidth = 600 };
        var info = string.Join(" · ", new[]
        {
            meta.Time.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss"), meta.Menu,
            meta.Source switch { "terminal" => "terminal", "jendela" => "seluruh jendela", _ => "tampilan" },
            meta.Server, $"{meta.Width}×{meta.Height}",
            meta.Redacted ? "ada area disamarkan" : null,
            meta.Origin is { } o ? "salinan dari " + o : null,
            meta.Agent is { } ag ? "diambil agen " + ag : null,
        }.Where(s => !string.IsNullOrEmpty(s)));
        var col = Ui.Col(10, Ui.Secondary(info, 12), new Border { Child = imgScroll, Background = Theme.Ink(0.05), CornerRadius = new CornerRadius(6) }, note);
        if (meta.Text is { Length: > 0 } text)
        {
            var box = new TextBox
            {
                Text = text.Replace("\r\n", "\n").Replace("\n", "\r"), IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap,
                FontFamily = Theme.MonoFont, FontSize = 12, Height = 150,
            };
            ScrollViewer.SetHorizontalScrollBarVisibility(box, ScrollBarVisibility.Auto);
            col.Children.Add(Ui.Secondary("Teks layar terminal (rahasia yang dikenali sudah disamarkan):", 11.5));
            col.Children.Add(box);
        }

        var d = Ui.Dialog(ShotFile.Id(path), new ScrollViewer { Content = col, MaxHeight = 640 }, null, "Tutup");
        d.Resources["ContentDialogMaxWidth"] = 1000.0;
        Func<Task>? next = null; // aksi yang butuh dialog lain dijalankan setelah dialog ini ditutup
        var buttons = Ui.Row(8,
            Ui.Secondary("Salin gambar", G.Copy, () => { _ = Screenshots.CopyImage(png); M.Flash("Gambar disalin ke clipboard"); }),
            meta.Text is { Length: > 0 } t2 ? Ui.Secondary("Salin teks", G.Text, () => { Ui.CopyText(t2); M.Flash("Teks terminal disalin"); }) : null,
            Ui.Secondary("Samarkan / potong…", G.Edit, () => { next = () => ShotEditDialog.Show(path, meta, png); d.Hide(); }),
            Ui.Secondary("Ekspor PNG…", G.Export, () => { next = () => Export(path, meta, png); d.Hide(); }),
            Ui.Secondary("Hapus", G.Delete, () => { next = () => Delete(path); d.Hide(); }, Theme.Brush(Theme.Red)));
        col.Children.Insert(1, buttons);
        await d.ShowAsync();

        var newNote = note.Text.Trim();
        if (newNote != (meta.Note ?? "") && File.Exists(path))
        {
            await SaveNote(path, newNote);
            meta.Note = newNote.Length == 0 ? null : newNote; // salinan suntingan memakai catatan terbaru
        }
        if (next != null) await next();
        else _ = Show();
    }

    private static async Task SaveNote(string path, string note)
    {
        if (Key() is not { } key) return;
        try
        {
            await Task.Run(() => ShotFile.Rewrite(path, key, m => { m.Note = note.Length == 0 ? null : note; return m; }));
            M.Flash("Catatan skrinsut disimpan");
        }
        catch (Exception e) { M.Flash("Catatan gagal disimpan: " + e.Message); }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    private static async Task Delete(string path)
    {
        if (await Ui.Confirm("Hapus skrinsut?", $"{ShotFile.Id(path)} akan dihapus permanen."))
        {
            try { File.Delete(path); M.Audit("screenshot.delete", ShotFile.Id(path)); M.Flash("Skrinsut dihapus"); }
            catch (Exception e) { M.Flash(e.Message); }
        }
        _ = Show();
    }

    private static async Task Export(string path, ShotMeta meta, byte[] png)
    {
        if (!await Ui.Confirm("Ekspor tanpa enkripsi?",
                "Berkas PNG hasil ekspor TIDAK terenkripsi dan bisa berisi data sensitif yang tampil di layar (alamat server, " +
                "isi berkas, data database). Gambar tidak bisa disaring otomatis — periksa dulu sebelum dibagikan.", "Lanjut ekspor", destructive: true))
        { _ = Show(); return; }
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = ShotFile.ExportName(ShotFile.Id(path), meta) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add("Gambar PNG", [".png"]);
        var f = await picker.PickSaveFileAsync();
        if (f != null)
        {
            try
            {
                await File.WriteAllBytesAsync(f.Path, png);
                M.Audit("screenshot.export", ShotFile.Id(path), f.Path);
                M.Flash($"Skrinsut diekspor (tidak terenkripsi) ke {f.Name}");
            }
            catch (Exception e) { M.Flash(e.Message); }
        }
        _ = Show();
    }
}
