using System;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell;

/// <summary>Daftar rekaman sesi terenkripsi (.gslog): buka (dekripsi di memori), ekspor ke teks, hapus.</summary>
internal static class RecordingsDialog
{
    private static AppModel M => App.Model;

    public static async Task Show()
    {
        var list = new StackPanel { Spacing = 6 };
        var scroll = new ScrollViewer { Content = list, MaxHeight = 460, MinWidth = 640 };
        var d = Ui.Dialog("Rekaman sesi (terenkripsi)", scroll, null, "Tutup");
        d.Resources["ContentDialogMaxWidth"] = 900.0;

        void Fill()
        {
            list.Children.Clear();
            var dir = SessionRecorder.Dir;
            var files = Directory.Exists(dir)
                ? Directory.GetFiles(dir, "*" + SessionRecorder.Extension).Select(f => new FileInfo(f)).OrderByDescending(f => f.LastWriteTime).ToList()
                : [];
            list.Children.Add(Ui.Secondary($"Folder: {dir} · {files.Count} rekaman · {files.Sum(f => f.Length) / 1024.0 / 1024.0:0.0} MB. " +
                "Isi hanya bisa dibaca dari GoShell dengan vault ini.", 11.5, true));
            if (files.Count == 0) list.Children.Add(Ui.Secondary("Belum ada rekaman.", 13));
            foreach (var f in files)
            {
                var path = f.FullName;
                var open = SessionRecorder.IsOpen(path);
                var info = Ui.Col(2, Ui.Text(f.Name, 12.5, FontWeights.Medium, mono: true),
                    Ui.Secondary($"{f.LastWriteTime:yyyy-MM-dd HH:mm} · {f.Length / 1024.0:0.#} KB{(open ? " · sedang merekam" : "")}", 11));
                var row = Ui.Columns("*,Auto,Auto,Auto", 6, info,
                    Ui.Secondary("Buka", null, () => { d.Hide(); _ = View(path); }),
                    Ui.Secondary("Ekspor…", null, () => { d.Hide(); _ = Export(path); }),
                    Ui.Secondary("Hapus", null, async () =>
                    {
                        if (open) { M.Flash("Rekaman ini masih berjalan — hentikan dulu"); return; }
                        d.Hide();
                        if (await Ui.Confirm("Hapus rekaman?", $"{f.Name} akan dihapus permanen."))
                        {
                            try { File.Delete(path); M.Audit("session.log.delete", path); } catch (Exception e) { M.Flash(e.Message); }
                        }
                        _ = Show();
                    }, Theme.Brush(Theme.Red)));
                list.Children.Add(Ui.Card(row, 10, 10));
            }
        }

        Fill();
        await d.ShowAsync();
    }

    private static SessionRecorder.Decrypted? Decrypt(string path)
    {
        var key = M.RecordingKey;
        if (key == null) { M.Flash("Buka vault dulu"); return null; }
        try { return SessionRecorder.Decrypt(path, key); }
        catch (Exception e) { M.Flash(e.Message); return null; }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    private static async Task View(string path)
    {
        var r = await Task.Run(() => Decrypt(path));
        if (r == null) { _ = Show(); return; }
        var text = Encoding.UTF8.GetString(r.Content);
        if (r.Raw) text = SessionRecorder.Clean(text);
        const int max = 1_000_000;
        var cut = text.Length > max;
        if (cut) text = text[^max..];
        // TextBox WinUI memakai \r sebagai pemisah baris
        text = text.Replace("\r\n", "\n").Replace("\n", "\r");
        var box = new TextBox
        {
            Text = text, IsReadOnly = true, AcceptsReturn = true, TextWrapping = TextWrapping.NoWrap,
            FontFamily = Theme.MonoFont, FontSize = 12, MinWidth = 820, Height = 480,
        };
        ScrollViewer.SetHorizontalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        var live = SessionRecorder.IsOpen(path);
        var note = (cut ? "Ditampilkan 1 juta karakter terakhir. " : "") +
                   (live ? "Rekaman masih berjalan — ditampilkan sampai data yang sudah tersimpan." :
                    r.Complete ? "" : "Rekaman tidak ditutup normal (app ditutup paksa?) — isi sampai bagian terakhir yang utuh.");
        var col = Ui.Col(8, box);
        if (note.Length > 0) col.Children.Insert(0, Ui.Secondary(note, 11.5, true));
        M.Audit("session.log.view", path);
        var d = Ui.Dialog(Path.GetFileName(path), col, null, "Tutup");
        d.Resources["ContentDialogMaxWidth"] = 1000.0;
        await d.ShowAsync();
        box.Text = "";
        _ = Show();
    }

    private static async Task Export(string path)
    {
        if (!await Ui.Confirm("Ekspor tanpa enkripsi?",
                "File hasil ekspor berupa TEKS BIASA (tidak terenkripsi) dan bisa berisi data sensitif yang tampil di layar. " +
                "Simpan di lokasi aman dan hapus bila sudah tidak dipakai.", "Lanjut ekspor", destructive: true))
        { _ = Show(); return; }
        var r = await Task.Run(() => Decrypt(path));
        if (r == null) return;
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = Path.GetFileNameWithoutExtension(path) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeChoices.Add(r.Raw ? "Log mentah (ANSI)" : "Teks", [r.Raw ? ".log" : ".txt"]);
        var f = await picker.PickSaveFileAsync();
        if (f != null)
        {
            try
            {
                await File.WriteAllBytesAsync(f.Path, r.Content);
                M.Audit("session.log.export", path, f.Path);
                M.Flash($"Rekaman diekspor (tidak terenkripsi) ke {f.Name}");
            }
            catch (Exception e) { M.Flash(e.Message); }
        }
        CryptographicOperations.ZeroMemory(r.Content);
    }
}
