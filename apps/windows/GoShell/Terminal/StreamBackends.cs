using System;
using System.Collections.Generic;
using System.IO.Ports;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;

/// <summary>Sumber data sebuah tab terminal: proses ConPTY, koneksi Telnet, atau port serial.</summary>
internal interface ITerminalBackend : IDisposable
{
    event Action<string>? Output;
    event Action<int>? Exited;
    void Write(string text);
    void Resize(int cols, int rows);
}

/// <summary>
/// Klien Telnet (RFC 854) minimal untuk perangkat jaringan: negosiasi ECHO/SGA/NAWS/TTYPE, opsi lain ditolak.
/// Telnet TIDAK terenkripsi — hanya untuk jaringan tepercaya / perangkat lama.
/// </summary>
internal sealed class TelnetBackend : ITerminalBackend
{
    private const byte IAC = 255, DONT = 254, DO = 253, WONT = 252, WILL = 251, SB = 250, SE = 240;
    private const byte ECHO = 1, SGA = 3, TTYPE = 24, NAWS = 31;

    public event Action<string>? Output;
    public event Action<int>? Exited;

    private readonly TcpClient _tcp = new() { NoDelay = true };
    private NetworkStream? _stream;
    private readonly CancellationTokenSource _cts = new();
    private readonly Decoder _utf8 = new UTF8Encoding(false).GetDecoder();
    private readonly object _writeLock = new();
    private int _cols = 80, _rows = 24;
    private bool _naws, _closed;

    public string Host { get; }
    public int Port { get; }

    public TelnetBackend(string host, int port, int cols, int rows)
    {
        Host = host; Port = port; _cols = cols; _rows = rows;
        _ = RunAsync();
    }

    private async Task RunAsync()
    {
        var code = 0;
        try
        {
            Output?.Invoke($"Menghubungkan ke {Host}:{Port} (Telnet, tanpa enkripsi)…\r\n");
            using (var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15)))
            using (var link = CancellationTokenSource.CreateLinkedTokenSource(timeout.Token, _cts.Token))
                await _tcp.ConnectAsync(Host, Port, link.Token);
            _stream = _tcp.GetStream();
            var buf = new byte[8192];
            var data = new List<byte>(8192);
            var state = 0; // 0 data, 1 IAC, 2 perintah opsi, 3 SB, 4 SB+IAC
            byte cmd = 0;
            var sb = new List<byte>();
            while (!_cts.IsCancellationRequested)
            {
                var n = await _stream.ReadAsync(buf, _cts.Token);
                if (n == 0) break;
                data.Clear();
                for (var i = 0; i < n; i++)
                {
                    var b = buf[i];
                    switch (state)
                    {
                        case 0:
                            if (b == IAC) state = 1; else data.Add(b);
                            break;
                        case 1:
                            if (b == IAC) { data.Add(IAC); state = 0; }
                            else if (b is DO or DONT or WILL or WONT) { cmd = b; state = 2; }
                            else if (b == SB) { sb.Clear(); state = 3; }
                            else state = 0; // NOP, GA, dll.
                            break;
                        case 2:
                            Negotiate(cmd, b);
                            state = 0;
                            break;
                        case 3:
                            if (b == IAC) state = 4; else sb.Add(b);
                            break;
                        case 4:
                            if (b == SE) { Subnegotiation(sb); state = 0; }
                            else { sb.Add(b); state = 3; }
                            break;
                    }
                }
                if (data.Count > 0) Emit(data.ToArray());
            }
            Output?.Invoke("\r\nKoneksi Telnet ditutup oleh server.\r\n");
        }
        catch (OperationCanceledException) when (_cts.IsCancellationRequested) { }
        catch (Exception e)
        {
            code = 1;
            Output?.Invoke($"\r\n\x1b[31mTelnet gagal: {e.Message}\x1b[0m\r\n");
        }
        if (!_closed) Exited?.Invoke(code);
    }

    private void Emit(byte[] bytes)
    {
        var chars = new char[_utf8.GetCharCount(bytes, 0, bytes.Length)];
        _utf8.GetChars(bytes, 0, bytes.Length, chars, 0);
        Output?.Invoke(new string(chars));
    }

    private void Negotiate(byte cmd, byte opt)
    {
        switch (cmd)
        {
            case WILL: // server menawarkan: terima ECHO & SGA (mode karakter), tolak lainnya
                Send(IAC, opt is ECHO or SGA ? DO : DONT, opt);
                break;
            case DO: // server meminta kita: ukuran jendela & tipe terminal didukung
                if (opt == NAWS) { Send(IAC, WILL, NAWS); _naws = true; SendSize(); }
                else if (opt == TTYPE) Send(IAC, WILL, TTYPE);
                else if (opt == SGA) Send(IAC, WILL, SGA);
                else Send(IAC, WONT, opt);
                break;
            case DONT: Send(IAC, WONT, opt); break;
            case WONT: Send(IAC, DONT, opt); break;
        }
    }

    private void Subnegotiation(List<byte> sb)
    {
        // TTYPE SEND → kirim tipe terminal
        if (sb.Count >= 2 && sb[0] == TTYPE && sb[1] == 1)
        {
            var t = new List<byte> { IAC, SB, TTYPE, 0 };
            t.AddRange(Encoding.ASCII.GetBytes("XTERM-256COLOR"));
            t.AddRange([IAC, SE]);
            Send([.. t]);
        }
    }

    private void SendSize()
    {
        if (!_naws) return;
        static IEnumerable<byte> Esc(int v) { foreach (var b in new[] { (byte)(v >> 8), (byte)(v & 0xFF) }) { if (b == IAC) yield return IAC; yield return b; } }
        var m = new List<byte> { IAC, SB, NAWS };
        m.AddRange(Esc(_cols)); m.AddRange(Esc(_rows));
        m.AddRange([IAC, SE]);
        Send([.. m]);
    }

    private void Send(params byte[] bytes)
    {
        lock (_writeLock)
        {
            try { _stream?.Write(bytes, 0, bytes.Length); } catch { }
        }
    }

    public void Write(string text)
    {
        // Enter → CR LF (seperti PuTTY "Telnet New Line"); 0xFF digandakan sesuai protokol
        var raw = Encoding.UTF8.GetBytes(text.Replace("\r", "\r\n"));
        var outb = new List<byte>(raw.Length);
        foreach (var b in raw) { outb.Add(b); if (b == IAC) outb.Add(IAC); }
        Send([.. outb]);
    }

    public void Resize(int cols, int rows) { _cols = cols; _rows = rows; SendSize(); }

    public void Dispose()
    {
        _closed = true;
        _cts.Cancel();
        try { _tcp.Dispose(); } catch { }
    }
}

/// <summary>Terminal serial (COM) — mis. konsol router/switch, mikrokontroler.</summary>
internal sealed class SerialBackend : ITerminalBackend
{
    public event Action<string>? Output;
    public event Action<int>? Exited;

    private readonly SerialPort _port;
    private readonly Decoder _utf8 = new UTF8Encoding(false).GetDecoder();
    private bool _closed;

    public SerialBackend(string portName, int baud, Parity parity, int dataBits, StopBits stopBits, Handshake handshake)
    {
        _port = new SerialPort(portName, baud, parity, dataBits, stopBits) { Handshake = handshake, Encoding = Encoding.UTF8, DtrEnable = true, RtsEnable = handshake == Handshake.None };
        _port.DataReceived += (_, _) =>
        {
            try
            {
                var n = _port.BytesToRead;
                if (n <= 0) return;
                var b = new byte[n];
                n = _port.Read(b, 0, n);
                var chars = new char[_utf8.GetCharCount(b, 0, n)];
                _utf8.GetChars(b, 0, n, chars, 0);
                Output?.Invoke(new string(chars));
            }
            catch { }
        };
        _port.ErrorReceived += (_, e) => Output?.Invoke($"\r\n\x1b[33m[serial: {e.EventType}]\x1b[0m\r\n");
        _ = Task.Run(() =>
        {
            try
            {
                _port.Open();
                Output?.Invoke($"Terhubung ke {portName} ({baud} {dataBits}{parity.ToString()[0]}{(stopBits == StopBits.Two ? 2 : 1)}, flow {handshake}).\r\n");
            }
            catch (Exception e)
            {
                Output?.Invoke($"\x1b[31mGagal membuka {portName}: {e.Message}\x1b[0m\r\n");
                if (!_closed) Exited?.Invoke(1);
            }
        });
    }

    public void Write(string text)
    {
        if (!_port.IsOpen) return;
        try { var b = Encoding.UTF8.GetBytes(text); _port.Write(b, 0, b.Length); } catch { }
    }

    public void Resize(int cols, int rows) { }

    public void Dispose()
    {
        _closed = true;
        try { if (_port.IsOpen) _port.Close(); } catch { }
        _port.Dispose();
    }
}
