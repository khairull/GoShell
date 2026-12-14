using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Rect = Windows.Foundation.Rect;

namespace GoShell;

/// <summary>
/// Samarkan & potong skrinsut di galeri (docs/RENCANA-SKRINSUT.md tahap 3). Seret kotak di gambar: mode "Samarkan" menutup
/// area dengan warna padat, mode "Potong" memilih area yang dipertahankan. Hasil selalu disimpan sebagai salinan baru
/// (terenkripsi); skrinsut asli bisa ikut dihapus.
/// </summary>
internal static class ShotEditDialog
{
    private static AppModel M => App.Model;

    public static async Task Show(string path, ShotMeta meta, byte[] png)
    {
        var w = meta.Width > 0 ? meta.Width : 1;
        var h = meta.Height > 0 ? meta.Height : 1;
        // Gambar disesuaikan ke ukuran jendela agar kotak centang di bawahnya tetap terlihat tanpa menggulir
        var win = App.Window?.Bounds ?? new Windows.Foundation.Rect(0, 0, 1200, 800);
        double MaxW = Math.Clamp(win.Width - 120, 300, 900), MaxH = Math.Clamp(win.Height - 400, 150, 500);
        var f = Math.Min(1, Math.Min(MaxW / w, MaxH / h));
        double dw = Math.Round(w * f), dh = Math.Round(h * f);

        var redacts = new List<Rect>();
        Rect? crop = null;
        var history = new Stack<string>(); // "r" = samarkan terakhir, "c" = potong (nilai sebelumnya disimpan terpisah)
        var cropHistory = new Stack<Rect?>();

        var img = new Image { Source = await Screenshots.ToImage(png), Width = dw, Height = dh, Stretch = Stretch.Fill };
        var overlay = new Canvas { Width = dw, Height = dh, Background = new SolidColorBrush(Colors.Transparent) };
        var stage = new Grid { Width = dw, Height = dh, HorizontalAlignment = HorizontalAlignment.Left, Children = { img, overlay } };

        var redactMode = new RadioButton { Content = "Samarkan area", IsChecked = true, GroupName = "shotedit", MinWidth = 0 };
        var cropMode = new RadioButton { Content = "Potong", GroupName = "shotedit", MinWidth = 0 };
        var keepText = new CheckBox { Content = "Pertahankan teks terminal pada salinan", IsChecked = false };
        var deleteOriginal = new CheckBox { Content = "Hapus skrinsut asli setelah salinan tersimpan", IsChecked = false };
        var d = Ui.Dialog("Samarkan / potong skrinsut", new StackPanel(), "Simpan sebagai salinan", "Batal");
        d.Resources["ContentDialogMaxWidth"] = 1000.0;

        void Redraw()
        {
            overlay.Children.Clear();
            foreach (var r in redacts)
            {
                var box = new Rectangle { Width = r.Width, Height = r.Height, Fill = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 0x2A, 0x2A, 0x2A)) };
                Canvas.SetLeft(box, r.X); Canvas.SetTop(box, r.Y);
                overlay.Children.Add(box);
            }
            if (crop is { } c)
            {
                // Area yang dibuang digelapkan, area yang dipertahankan diberi garis putus-putus
                foreach (var dark in new[] { new Rect(0, 0, dw, c.Y), new Rect(0, c.Y + c.Height, dw, Math.Max(0, dh - c.Y - c.Height)),
                             new Rect(0, c.Y, c.X, c.Height), new Rect(c.X + c.Width, c.Y, Math.Max(0, dw - c.X - c.Width), c.Height) })
                {
                    if (dark.Width <= 0 || dark.Height <= 0) continue;
                    var shade = new Rectangle { Width = dark.Width, Height = dark.Height, Fill = new SolidColorBrush(Windows.UI.Color.FromArgb(150, 0, 0, 0)) };
                    Canvas.SetLeft(shade, dark.X); Canvas.SetTop(shade, dark.Y);
                    overlay.Children.Add(shade);
                }
                var frame = new Rectangle { Width = c.Width, Height = c.Height, Stroke = Theme.AccentBrush, StrokeThickness = 2, StrokeDashArray = [4, 3] };
                Canvas.SetLeft(frame, c.X); Canvas.SetTop(frame, c.Y);
                overlay.Children.Add(frame);
            }
            d.IsPrimaryButtonEnabled = redacts.Count > 0 || crop != null;
        }

        // Seret untuk membuat kotak
        Windows.Foundation.Point? start = null;
        Rectangle? rubber = null;
        Rect Norm(Windows.Foundation.Point a, Windows.Foundation.Point b)
        {
            double x1 = Math.Clamp(Math.Min(a.X, b.X), 0, dw), y1 = Math.Clamp(Math.Min(a.Y, b.Y), 0, dh);
            double x2 = Math.Clamp(Math.Max(a.X, b.X), 0, dw), y2 = Math.Clamp(Math.Max(a.Y, b.Y), 0, dh);
            return new Rect(x1, y1, x2 - x1, y2 - y1);
        }
        overlay.PointerPressed += (_, e) =>
        {
            start = e.GetCurrentPoint(overlay).Position;
            overlay.CapturePointer(e.Pointer);
            rubber = new Rectangle { Stroke = redactMode.IsChecked == true ? new SolidColorBrush(Colors.OrangeRed) : Theme.AccentBrush, StrokeThickness = 2 };
            overlay.Children.Add(rubber);
            e.Handled = true;
        };
        overlay.PointerMoved += (_, e) =>
        {
            if (start is not { } s0 || rubber == null) return;
            var r = Norm(s0, e.GetCurrentPoint(overlay).Position);
            Canvas.SetLeft(rubber, r.X); Canvas.SetTop(rubber, r.Y);
            rubber.Width = r.Width; rubber.Height = r.Height;
        };
        overlay.PointerReleased += (_, e) =>
        {
            if (start is not { } s0) return;
            var r = Norm(s0, e.GetCurrentPoint(overlay).Position);
            start = null; rubber = null;
            overlay.ReleasePointerCapture(e.Pointer);
            if (r.Width >= 4 && r.Height >= 4)
            {
                if (redactMode.IsChecked == true) { redacts.Add(r); history.Push("r"); }
                else { cropHistory.Push(crop); crop = r; history.Push("c"); }
            }
            Redraw();
        };

        var undo = Ui.Secondary("Urungkan", null, () =>
        {
            if (history.Count == 0) return;
            if (history.Pop() == "r") redacts.RemoveAt(redacts.Count - 1);
            else crop = cropHistory.Pop();
            Redraw();
        });
        var reset = Ui.Secondary("Reset", null, () => { redacts.Clear(); crop = null; history.Clear(); cropHistory.Clear(); Redraw(); });

        var col = Ui.Col(10,
            Ui.Secondary("Seret kotak di gambar. Samarkan = area ditutup warna padat (permanen pada salinan, tidak bisa dipulihkan). " +
                         "Potong = area yang dipertahankan. Hasil disimpan sebagai skrinsut baru; yang asli tetap ada kecuali dicentang di bawah.", 11.5, true),
            Ui.Row(12, redactMode, cropMode, undo, reset),
            new ScrollViewer { Content = stage, MaxHeight = MaxH + 20, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto },
            meta.Text is { Length: > 0 } ? keepText : null,
            meta.Text is { Length: > 0 } ? Ui.Secondary("Teks terminal bisa berisi informasi yang baru saja kamu samarkan di gambar — bawaan: tidak disertakan.", 11, true) : null,
            deleteOriginal);
        d.Content = new ScrollViewer { Content = col, MaxHeight = Math.Max(300, win.Height - 160) };
        Redraw();

        var result = await d.ShowAsync();
        if (result != ContentDialogResult.Primary || (redacts.Count == 0 && crop == null)) { _ = ScreenshotsDialog.Show(); return; }

        // Koordinat tampilan → piksel gambar
        PixelRect ToPx(Rect r) => new((int)Math.Floor(r.X / f), (int)Math.Floor(r.Y / f), (int)Math.Ceiling(r.Width / f), (int)Math.Ceiling(r.Height / f));
        try
        {
            var (px, pw, ph) = await Screenshots.DecodePixels(png);
            ImageEdit.Redact(px, pw, ph, redacts.Select(ToPx));
            var (outPx, ow, oh) = crop is { } c ? ImageEdit.Crop(px, pw, ph, ToPx(c)) : (px, pw, ph);
            var outPng = await Screenshots.EncodePng(outPx, ow, oh);
            var newMeta = ImageEdit.EditedCopy(meta, ShotFile.Id(path), ow, oh, redacts.Count, crop != null, keepText.IsChecked == true, DateTimeOffset.Now);
            if (M.RecordingKey is not { } key) { M.Flash("Buka vault dulu"); return; }
            string newPath;
            try { newPath = await Task.Run(() => ShotFile.Save(Screenshots.Dir, key, newMeta, outPng)); }
            finally { CryptographicOperations.ZeroMemory(key); }
            M.Audit("screenshot.redact", ShotFile.Id(newPath), $"dari {ShotFile.Id(path)} · {newMeta.Note}");
            if (deleteOriginal.IsChecked == true)
            {
                try { File.Delete(path); M.Audit("screenshot.delete", ShotFile.Id(path), "diganti salinan " + ShotFile.Id(newPath)); }
                catch (Exception e) { M.Flash("Skrinsut asli gagal dihapus: " + e.Message); }
            }
            M.Flash($"Salinan tersimpan: {ShotFile.Id(newPath)}");
        }
        catch (Exception e) { M.Flash("Gagal menyimpan salinan: " + e.Message); }
        _ = ScreenshotsDialog.Show();
    }
}
