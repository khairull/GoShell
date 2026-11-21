using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell.Views;

/// <summary>
/// Upload/download langsung dari terminal lewat SFTP ke folder kerja terminal (pengganti Zmodem rz/sz:
/// ConPTY Windows tidak meneruskan data biner Zmodem dengan utuh).
/// </summary>
internal static class TerminalTransfer
{
    private static AppModel M => App.Model;

    public static async Task Upload(TerminalSession s)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        picker.FileTypeFilter.Add("*");
        var files = await picker.PickMultipleFilesAsync();
        if (files == null || files.Count == 0) return;
        await M.UploadToTerminal(s, files.Select(f => f.Path).ToList());
    }

    public static async Task Download(TerminalSession s)
    {
        var dir = await M.SftpFolderFor(s);
        if (dir == null) return;
        await M.Sftp.OpenRemote(dir);
        var items = M.Sftp.RemoteItems.ToList();
        if (items.Count == 0) { M.Flash($"{dir} kosong"); return; }

        var list = new ListView { SelectionMode = ListViewSelectionMode.Multiple, MaxHeight = 320, MinWidth = 420 };
        foreach (var i in items)
            list.Items.Add(new ListViewItem
            {
                Tag = i,
                Content = Ui.Columns("Auto,*,Auto", 8, Ui.Icon(i.IsDir ? G.Folder : G.Document, 13, Theme.Text2),
                    Ui.Text(i.Name, 13).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis),
                    Ui.Text(i.IsDir ? "folder" : Ui.Bytes(i.Size), 11.5, fg: Theme.Text2)),
            });
        var target = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads");
        var targetText = Ui.Text(target, 12, fg: Theme.Text2, mono: true).With(t => t.TextTrimming = TextTrimming.CharacterEllipsis);
        var change = Ui.Secondary("Ganti…", G.Folder, async () =>
        {
            var fp = new Windows.Storage.Pickers.FolderPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(fp, App.Window!.Hwnd);
            fp.FileTypeFilter.Add("*");
            if (await fp.PickSingleFolderAsync() is { } f) { target = f.Path; targetText.Text = target; }
        });
        var col = Ui.Col(10, Ui.Text($"Pilih dari {dir}", 13, FontWeights.SemiBold), list,
            Ui.Columns("Auto,*,Auto", 8, Ui.Text("Simpan ke", 12.5), targetText, change));
        var d = Ui.Dialog($"Download dari {s.Title}", col, "Download");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        var chosen = list.SelectedItems.OfType<ListViewItem>().Select(x => (FileItem)x.Tag).ToList();
        if (chosen.Count == 0) return;
        Directory.CreateDirectory(target);
        M.Sftp.Download(chosen, target);
        M.Flash($"Mengunduh {chosen.Count} item ke {target}…");
    }
}
