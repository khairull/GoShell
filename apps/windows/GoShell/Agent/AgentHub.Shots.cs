using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using System.Threading.Tasks;

namespace GoShell;

// AGEN-AI — alat MCP skrinsut (docs/RENCANA-SKRINSUT.md §4.1). Agen hanya bisa membaca skrinsut yang diambil pengguna;
// metadata tanpa persetujuan, gambar + teks terminal dengan persetujuan per panggilan. Agen tidak bisa memotret sendiri.
internal static partial class AgentHub
{
    private const int MaxShotList = 50, MaxShotGet = 20;

    private static JsonObject[] ShotTools() =>
    [
        Tool("daftar_skrinsut", "Daftar skrinsut yang diambil pengguna di GoShell (terbaru dulu): id, waktu, menu, sumber, label server, catatan, ada teks terminal. Hanya metadata, tanpa gambar.",
            new JsonObject
            {
                ["sejak"] = Prop("string", "Tanggal awal yyyy-MM-dd (opsional)"),
                ["menu"] = Prop("string", "Saring menu, mis. Terminal, Database, SFTP (opsional)"),
                ["server"] = Prop("string", "Saring label server (opsional)"),
                ["maks"] = Prop("integer", $"Jumlah maksimum (bawaan 20, maks {MaxShotList})"),
            }),
        Tool("ambil_skrinsut", $"Ambil skrinsut (maks {MaxShotGet} id) setelah pengguna menyetujui: GoShell menyimpan PNG di folder kerjamu dan mengembalikan path-nya, catatan, dan teks layar terminal (tersaring). Baca PNG dengan alat baca berkas/gambar milikmu.",
            new JsonObject
            {
                ["id"] = new JsonObject { ["type"] = "array", ["items"] = new JsonObject { ["type"] = "string" }, ["description"] = "Id dari daftar_skrinsut" },
                ["alasan"] = Prop("string", "Untuk apa gambar ini (ditampilkan ke pengguna), mis. 'laporan insiden web-01'"),
            }, "id", "alasan"),
        Tool("skrinsut_terminal", "Potret layar tab server yang sedang kamu pakai (hanya tab milikmu, setelah pengguna menyetujui). Skrinsut tersimpan di galeri GoShell pengguna; kamu mendapat path PNG dan teks layar tersaring. Pakai untuk bukti di laporan, bukan untuk membaca output (pakai baca_layar).",
            new JsonObject
            {
                ["tab_id"] = Prop("string", "Tab server yang kamu pakai"),
                ["alasan"] = Prop("string", "Kenapa layar ini perlu dipotret (ditampilkan ke pengguna)"),
                ["catatan"] = Prop("string", "Keterangan gambar untuk galeri/laporan (opsional)"),
            }, "tab_id", "alasan"),
    ];

    private sealed record ShotRow(string Id, string Path, ShotMeta Meta);

    private static List<ShotRow> LoadShots(byte[] key) =>
        ShotFile.List(Screenshots.Dir).Select(f =>
        {
            try { using var fs = File.OpenRead(f); return new ShotRow(ShotFile.Id(f), f, ShotFile.ReadMeta(fs, key)); }
            catch { return null; }
        }).OfType<ShotRow>().OrderByDescending(r => r.Meta.Time).ToList();

    private static string ShotLine(ShotRow r)
    {
        var m = r.Meta;
        var parts = new List<string> { $"id: {r.Id}", m.Time.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss"), "menu: " + m.Menu, "sumber: " + m.Source };
        if (!string.IsNullOrEmpty(m.Server)) parts.Add("server: " + m.Server);
        if (!string.IsNullOrEmpty(m.Note)) parts.Add("catatan: " + AgentText.Clip(AgentText.Visible(m.Note), 300));
        parts.Add(m.Text is { Length: > 0 } ? "ada teks terminal" : "tanpa teks");
        return "- " + string.Join(" · ", parts);
    }

    private static async Task<(string, bool)> ListShots(Ctx ctx, JsonObject args)
    {
        if (M.RecordingKey is not { } key) return ("Vault GoShell terkunci — skrinsut tidak bisa dibaca.", true);
        List<ShotRow> rows;
        try { rows = await Task.Run(() => LoadShots(key)); }
        finally { CryptographicOperations.ZeroMemory(key); }
        if (Str(args, "sejak") is { } since)
        {
            if (!DateTime.TryParseExact(since, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var d))
                return ("Format 'sejak' harus yyyy-MM-dd.", true);
            rows = rows.Where(r => r.Meta.Time.ToLocalTime().Date >= d.Date).ToList();
        }
        if (Str(args, "menu") is { } menu) rows = rows.Where(r => r.Meta.Menu.Contains(menu, StringComparison.OrdinalIgnoreCase)).ToList();
        if (Str(args, "server") is { } server) rows = rows.Where(r => (r.Meta.Server ?? "").Contains(server, StringComparison.OrdinalIgnoreCase)).ToList();
        var max = Math.Clamp(Int(args, "maks") ?? 20, 1, MaxShotList);
        Audit("ai.screenshot.list", ctx.Label, $"{Math.Min(max, rows.Count)} dari {rows.Count}");
        if (rows.Count == 0) return ("Tidak ada skrinsut yang cocok. Pengguna bisa mengambil skrinsut lewat ikon kamera GoShell (Ctrl+Shift+S).", false);
        var sb = new StringBuilder($"{rows.Count} skrinsut cocok" + (rows.Count > max ? $", ditampilkan {max} terbaru" : "") + ":\n");
        foreach (var r in rows.Take(max)) sb.Append(ShotLine(r)).Append('\n');
        sb.Append("Pakai ambil_skrinsut dengan id di atas untuk mendapatkan gambarnya (butuh persetujuan pengguna).");
        return (sb.ToString(), false);
    }

    /// <summary>Folder PNG hasil ambil_skrinsut milik satu agen (dihapus saat agen dihentikan / tab ditutup).</summary>
    private static string ShotFolder(Ctx ctx) => Path.Combine(Config.LocalDir, "agent", ctx.Agent, "skrinsut", ctx.Token[..8]);

    private static void DeleteShotFolder(Ctx ctx)
    {
        try { if (Directory.Exists(ShotFolder(ctx))) Directory.Delete(ShotFolder(ctx), true); }
        catch (Exception e) { LogError("hapus skrinsut agen", e); }
    }

    /// <summary>Sisa folder skrinsut agen dari sesi lama (aplikasi ditutup paksa) — dipanggil saat tab agen pertama dibuka.</summary>
    internal static void CleanupStaleShotFolders(string agent)
    {
        if (HasActive(agent)) return;
        try
        {
            var dir = Path.Combine(Config.LocalDir, "agent", agent, "skrinsut");
            if (Directory.Exists(dir)) Directory.Delete(dir, true);
        }
        catch (Exception e) { LogError("hapus skrinsut agen", e); }
    }

    private static async Task<(string, bool)> TerminalShot(Ctx ctx, JsonObject args)
    {
        var tid = Str(args, "tab_id") ?? "";
        if (FindTab(ctx, tid) is not { } tab) return ($"Tab {tid} tidak dikenal atau bukan milik agen ini — hanya tab server yang kamu pakai yang bisa dipotret.", true);
        if (tab.Agent is { TakenOver: true }) return ("Tab sedang diambil alih pengguna — tunggu sampai dikembalikan.", true);
        var reason = Str(args, "alasan") ?? "";
        var note = Str(args, "catatan");
        var label = $"Tab {tab.Title} (tab_id {AgentText.TabId(tab.Id)})" + (note != null ? $" · catatan: {AgentText.Clip(AgentText.Visible(note), 200)}" : "");
        if (!await AgentApproval.AskShots(ctx.Label, reason, [label], $"🤖 {ctx.Label} meminta memotret layar {tab.Title}",
                "⚠ Layar tab ini akan dipotret dan disimpan di galeri skrinsut, lalu gambar + teks layar tersaring disalin tanpa enkripsi " +
                "ke folder kerja agen dan dikirim ke layanan AI agen (Anthropic / OpenAI / Google). Pastikan tidak ada rahasia yang terlihat."))
        {
            Audit("ai.screenshot.take", ctx.Label, $"ditolak: {tab.Title}", ok: false);
            return ("Pengguna menolak memotret layar. Jangan meminta ulang tanpa bertanya dulu.", true);
        }
        if (await Screenshots.TakeForAgentAsync(tab, ctx.Label, note) is not { } r) return ("Layar tidak bisa dipotret (tab belum siap atau skrinsut lain sedang berjalan).", true);
        var dir = ShotFolder(ctx);
        Directory.CreateDirectory(dir);
        var id = ShotFile.Id(r.Path);
        var png = Path.Combine(dir, id + ".png");
        await File.WriteAllBytesAsync(png, r.Png);
        Audit("ai.screenshot.take", ctx.Label, $"{id} · {tab.Title}");
        var sb = new StringBuilder($"Skrinsut {id} tersimpan di galeri pengguna.\npath: {png}\nukuran: {r.Meta.Width}×{r.Meta.Height}\n");
        if (r.Meta.Text is { Length: > 0 } t)
            sb.Append("teks layar terminal (tersaring):\n```\n").Append(AgentText.ForAgent(t, 300).Text).Append("\n```");
        return (sb.ToString().TrimEnd(), false);
    }

    private static async Task<(string, bool)> GetShots(Ctx ctx, JsonObject args)
    {
        var ids = (args["id"] switch
        {
            JsonArray a => a.Select(n => n is JsonValue v && v.TryGetValue<string>(out var s) ? s : null),
            JsonValue v when v.TryGetValue<string>(out var s) => s.Split(',', ' '),
            _ => [],
        }).OfType<string>().Select(s => s.Trim()).Where(s => s.Length > 0).Distinct().ToList();
        if (ids.Count == 0) return ("Parameter 'id' kosong — ambil id dari daftar_skrinsut.", true);
        if (ids.Count > MaxShotGet) return ($"Maksimal {MaxShotGet} skrinsut per panggilan.", true);
        var reason = Str(args, "alasan") ?? "";

        if (M.RecordingKey is not { } key) return ("Vault GoShell terkunci — skrinsut tidak bisa dibaca.", true);
        try
        {
            var all = await Task.Run(() => LoadShots(key));
            var rows = ids.Select(id => all.FirstOrDefault(r => r.Id.Equals(id, StringComparison.OrdinalIgnoreCase))).ToList();
            var unknown = ids.Where((id, i) => rows[i] == null).ToList();
            if (unknown.Count > 0) return ("Id tidak dikenal: " + string.Join(", ", unknown) + ". Pakai daftar_skrinsut.", true);
            var found = rows.OfType<ShotRow>().ToList();

            if (!await AgentApproval.AskShots(ctx.Label, reason, found.Select(r => ShotLine(r)[2..]).ToList()))
            {
                Audit("ai.screenshot.read", ctx.Label, $"ditolak: {string.Join(", ", ids)}", ok: false);
                return ("Pengguna menolak memberikan skrinsut. Jangan meminta ulang tanpa bertanya dulu.", true);
            }

            var dir = ShotFolder(ctx);
            Directory.CreateDirectory(dir);
            var sb = new StringBuilder($"{found.Count} skrinsut disimpan di folder kerjamu (PNG, tidak terenkripsi, dihapus saat tab agen ditutup):\n");
            foreach (var r in found)
            {
                var (meta, png) = await Task.Run(() => { using var fs = File.OpenRead(r.Path); return ShotFile.ReadAll(fs, key); });
                var path = Path.Combine(dir, r.Id + ".png");
                await File.WriteAllBytesAsync(path, png);
                sb.Append($"\n## {r.Id}\npath: {path}\n{ShotLine(r)[2..]}\nukuran: {meta.Width}×{meta.Height}\n");
                if (meta.Text is { Length: > 0 } t)
                    sb.Append("teks layar terminal (tersaring):\n```\n").Append(AgentText.ForAgent(SecretRedact.Apply(t), 300).Text).Append("\n```\n");
            }
            Audit("ai.screenshot.read", ctx.Label, string.Join(", ", ids));
            return (sb.ToString().TrimEnd(), false);
        }
        finally { CryptographicOperations.ZeroMemory(key); }
    }
}
