using System;
using System.IO.Ports;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GoShell.Views;

/// <summary>Dialog membuka tab Telnet dan Serial (COM).</summary>
internal static class ConnectDialogs
{
    public static async Task Telnet()
    {
        var host = Ui.Field("Host / IP (mis. 192.168.1.1)", Settings.Str("telnet.lastHost") ?? "", mono: true);
        var port = Ui.Number(double.TryParse(Settings.Str("telnet.lastPort"), out var lp) ? lp : 23, 1, 65535, 110);
        var warn = new InfoBar
        {
            IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = "Telnet tidak terenkripsi",
            Message = "Login dan semua data terkirim apa adanya dan bisa disadap. Gunakan hanya untuk perangkat lama di jaringan tepercaya; pakai SSH bila perangkat mendukung.",
        };
        var d = Ui.Dialog("Telnet", Ui.Col(10, warn, Ui.Columns("*,Auto", 8, host, port)).With(c => c.Width = 440), "Hubungkan");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        var h = host.Text.Trim();
        var p = (int)(double.IsNaN(port.Value) ? 23 : port.Value);
        try { uniffi.goshell_core.GoshellCoreMethods.ValidateHost(HostExt.Blank() with { Hostname = h, Port = (ushort)p }); }
        catch (Exception e) { App.Model.Flash(Errors.Text(e)); return; }
        Settings.Set("telnet.lastHost", h);
        Settings.Set("telnet.lastPort", p.ToString());
        var shell = new LocalShell($"telnet:{h}:{p}", $"Telnet {h}", "telnet")
        {
            Backend = (cols, rows) => new TelnetBackend(h, p, cols, rows),
            Target = $"telnet://{h}:{p}",
        };
        App.Model.OpenLocalTerminal(shell);
    }

    public static async Task Serial()
    {
        var ports = SerialPort.GetPortNames().OrderBy(x => x.Length).ThenBy(x => x).ToArray();
        if (ports.Length == 0)
        {
            await Ui.Dialog("Serial (COM)", Ui.Secondary("Tidak ada port COM di PC ini. Sambungkan kabel USB-serial/konsol lalu coba lagi (cek Device Manager → Ports).", 13, true).With(t => t.MaxWidth = 380), null, "Tutup").ShowAsync();
            return;
        }
        var portBox = new ComboBox { ItemsSource = ports, SelectedItem = ports.Contains(Settings.Str("serial.lastPort")) ? Settings.Str("serial.lastPort") : ports[0], MinWidth = 140 };
        var bauds = new[] { 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600 };
        var baud = new ComboBox { ItemsSource = bauds, SelectedItem = int.TryParse(Settings.Str("serial.lastBaud"), out var lb) && bauds.Contains(lb) ? lb : 9600, MinWidth = 140 };
        var frame = new ComboBox { ItemsSource = new[] { "8N1", "7E1", "7O1", "8E1", "8O1", "8N2" }, SelectedItem = "8N1", MinWidth = 100 };
        var flow = new ComboBox { ItemsSource = new[] { "Tanpa", "RTS/CTS", "XON/XOFF" }, SelectedItem = "Tanpa", MinWidth = 120 };
        Grid Row(string label, FrameworkElement c) => Ui.Columns("110,*", 8, Ui.Text(label, 13, fg: Theme.Text2).With(t => t.VerticalAlignment = VerticalAlignment.Center), c);
        var col = Ui.Col(10, Row("Port", portBox), Row("Baud rate", baud), Row("Data/paritas/stop", frame), Row("Flow control", flow),
            Ui.Secondary("Konsol Cisco/MikroTik/Juniper umumnya 9600 8N1 tanpa flow control.", 11.5, true));
        col.Width = 380;
        var d = Ui.Dialog("Serial (COM)", col, "Buka");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;

        var name = (string)portBox.SelectedItem;
        var b = (int)baud.SelectedItem;
        var f = (string)frame.SelectedItem;
        var dataBits = f[0] - '0';
        var parity = f[1] switch { 'E' => Parity.Even, 'O' => Parity.Odd, _ => Parity.None };
        var stop = f[2] == '2' ? StopBits.Two : StopBits.One;
        var hs = (string)flow.SelectedItem switch { "RTS/CTS" => Handshake.RequestToSend, "XON/XOFF" => Handshake.XOnXOff, _ => Handshake.None };
        Settings.Set("serial.lastPort", name);
        Settings.Set("serial.lastBaud", b.ToString());
        var shell = new LocalShell($"serial:{name}", $"{name} {b}", "serial")
        {
            Backend = (_, _) => new SerialBackend(name, b, parity, dataBits, stop, hs),
            Target = $"{name} {b} {f}",
        };
        App.Model.OpenLocalTerminal(shell);
    }
}
