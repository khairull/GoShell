using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace GoShell;

/// <summary>Posisi kotak tabel di diagram.</summary>
internal sealed class DiagramPos
{
    public double X { get; set; }
    public double Y { get; set; }
}

/// <summary>Metadata diagram untuk satu database pada satu koneksi: tata letak, warna, grup, keterangan.</summary>
internal sealed class DbDiagramMeta : ISchemaNotes
{
    public Dictionary<string, DiagramPos> Positions { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, string> Colors { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, string> Groups { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, string> TableNotes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Kunci "tabel.kolom".</summary>
    public Dictionary<string, string> ColumnNotes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public long UpdatedAt { get; set; }
    [System.Text.Json.Serialization.JsonIgnore] public string StoreKey { get; set; } = "";

    public string? TableNote(string table) => TableNotes.TryGetValue(table, out var v) && v.Length > 0 ? v : null;
    public string? ColumnNote(string table, string column) => ColumnNotes.TryGetValue(table + "." + column, out var v) && v.Length > 0 ? v : null;

    public void SetOrRemove(Dictionary<string, string> map, string key, string? value)
    {
        if (string.IsNullOrWhiteSpace(value)) map.Remove(key); else map[key] = value.Trim();
    }

    /// <summary>Kamus bawaan System.Text.Json tidak menyimpan comparer: pulihkan pencocokan tanpa beda huruf besar/kecil.</summary>
    public void Normalize()
    {
        Positions = new(Positions ?? [], StringComparer.OrdinalIgnoreCase);
        Colors = new(Colors ?? [], StringComparer.OrdinalIgnoreCase);
        Groups = new(Groups ?? [], StringComparer.OrdinalIgnoreCase);
        TableNotes = new(TableNotes ?? [], StringComparer.OrdinalIgnoreCase);
        ColumnNotes = new(ColumnNotes ?? [], StringComparer.OrdinalIgnoreCase);
    }
}

internal sealed class DbMetaData
{
    public int Version { get; set; } = 1;
    /// <summary>Kunci "&lt;id koneksi&gt;|&lt;database&gt;".</summary>
    public Dictionary<string, DbDiagramMeta> Diagrams { get; set; } = [];
}

/// <summary>
/// Penyimpanan metadata diagram di vault terenkripsi (ikut sync GoCloud/Nextcloud &amp; Google Drive).
/// Tidak berisi data tabel maupun kredensial.
/// </summary>
internal static class DbMetaStore
{
    private static DbMetaData? _cache;
    private static CancellationTokenSource? _saveCts;

    public static string Key(string connId, string database) => connId + "|" + database;

    /// <summary>Lupakan cache (mis. setelah vault berubah karena sync dari perangkat lain).</summary>
    public static void Invalidate() => _cache = null;

    private static DbMetaData Data
    {
        get
        {
            if (_cache != null) return _cache;
            try
            {
                var raw = App.Model.GetDbMeta();
                if (!string.IsNullOrWhiteSpace(raw) && JsonSerializer.Deserialize<DbMetaData>(raw) is { } d)
                {
                    d.Diagrams ??= [];
                    foreach (var m in d.Diagrams.Values) m.Normalize();
                    return _cache = d;
                }
            }
            catch { }
            return _cache = new DbMetaData();
        }
    }

    public static DbDiagramMeta Get(string connId, string database)
    {
        var k = Key(connId, database);
        if (!Data.Diagrams.TryGetValue(k, out var m)) Data.Diagrams[k] = m = new DbDiagramMeta();
        m.StoreKey = k;
        return m;
    }

    /// <summary>Simpan ke vault. <paramref name="debounce"/>: tunda (mis. saat tabel sedang diseret).</summary>
    public static void Save(DbDiagramMeta meta, bool debounce = false)
    {
        meta.UpdatedAt = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
        if (meta.StoreKey.Length > 0) Data.Diagrams[meta.StoreKey] = meta; // tetap tersimpan walau cache dimuat ulang
        // Buang entri kosong agar vault tetap ramping
        foreach (var k in Data.Diagrams.Where(kv => kv.Value.Positions.Count == 0 && kv.Value.Colors.Count == 0 && kv.Value.Groups.Count == 0
                     && kv.Value.TableNotes.Count == 0 && kv.Value.ColumnNotes.Count == 0).Select(kv => kv.Key).ToList())
            Data.Diagrams.Remove(k);
        _saveCts?.Cancel();
        if (!debounce) { Flush(); return; }
        var cts = _saveCts = new CancellationTokenSource();
        var dq = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _ = Task.Delay(1500, cts.Token).ContinueWith(t => { if (!t.IsCanceled) dq?.TryEnqueue(Flush); });
    }

    private static void Flush()
    {
        try { App.Model.SaveDbMeta(JsonSerializer.Serialize(Data)); } catch { }
    }
}
