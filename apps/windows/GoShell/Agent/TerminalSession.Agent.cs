namespace GoShell;

// AGEN-AI — bagian TerminalSession yang dipakai agen AI (lihat Agent/AgentHub.cs).
internal sealed partial class TerminalSession
{
    /// <summary>Status bila tab ini dikendalikan agen AI (null = tab biasa).</summary>
    internal AgentHub.TabState? Agent { get; set; }

    /// <summary>Terminal sudah siap menerima ketikan (xterm siap & data pertama diterima).</summary>
    internal bool AgentReady => _ready && _gotData && _pty != null;

    /// <summary>PID proses lokal tab ini (tab Agen AI: CLI agen atau cmd.exe pembungkusnya), null bila bukan PTY lokal.</summary>
    internal int? AgentProcessId => _pty is PtyProcess { ProcessId: > 0 } p ? p.ProcessId : null;

    /// <summary>
    /// Beri tahu term.js nonce penanda selesai yang sedang ditunggu. term.js menyembunyikan gema baris pembungkus
    /// (printf penanda OSC 133) dan menggantinya dengan <paramref name="show"/> (perintah yang disetujui) plus
    /// catatan redup <paramref name="note"/> (mis. nama agen).
    /// </summary>
    internal void AgentExpect(string nonce, string show = "", string note = "") => Post(new { t = "agentExpect", nonce, show, note });

    /// <summary>Ketik teks perintah agen ke proses (terlihat di layar seperti ketikan); ikut dilacak pengaman sudo.</summary>
    internal void AgentType(string text)
    {
        TrackSudoCommandInput(text);
        _pty?.Write(text);
    }

    internal void AgentInterrupt() => _pty?.Write("\u0003");

    internal void AgentRead(string requestId, int lines) => Post(new { t = "agentRead", id = requestId, lines });
}
