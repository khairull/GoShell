using System;
using System.Collections.Generic;
using System.Text.Json;
using System.Threading.Tasks;

namespace GoShell;

/// <summary>Skrinsut terminal: baca teks layar yang terlihat dari xterm (docs/RENCANA-SKRINSUT.md §3.2).</summary>
internal sealed partial class TerminalSession
{
    private readonly Dictionary<string, TaskCompletionSource<string>> _shotText = [];

    /// <summary>Teks viewport xterm yang sedang terlihat (belum disaring), atau null bila tab belum siap / tidak menjawab.</summary>
    internal async Task<string?> ReadViewportAsync()
    {
        if (!_ready || View.CoreWebView2 == null) return null;
        var id = Guid.NewGuid().ToString("N")[..12];
        var tcs = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        _shotText[id] = tcs;
        Post(new { t = "shotText", id });
        try { return await tcs.Task.WaitAsync(TimeSpan.FromSeconds(2)); }
        catch (TimeoutException) { return null; }
        finally { _shotText.Remove(id); }
    }

    private void ShotTextReceived(JsonElement m)
    {
        if (m.TryGetProperty("id", out var id) && _shotText.TryGetValue(id.GetString() ?? "", out var tcs))
            tcs.TrySetResult(m.TryGetProperty("text", out var t) ? t.GetString() ?? "" : "");
    }
}
