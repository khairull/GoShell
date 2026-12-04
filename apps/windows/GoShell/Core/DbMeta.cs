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
    /// <summary>Kueri favorit: nama → SQL (berlaku untuk semua koneksi).</summary>
    public Dictionary<string, string> SavedQueries { get; set; } = [];
    /// <summary>Riwayat kueri per koneksi (kunci: id koneksi), terbaru di depan.</summary>
    public Dictionary<string, List<string>> QueryHistory { get; set; } = [];
}

/// <summary>
/// Penyimpanan metadata diagram, kueri favorit, dan riwayat kueri di vault terenkripsi (ikut sync GoCloud/Nextcloud &amp;
/// Google Drive). Tidak berisi data tabel maupun kredensial.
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
                    d.SavedQueries ??= [];
                    d.QueryHistory ??= [];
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

    public const int HistoryLimit = 30;
    /// <summary>Kueri yang lebih panjang (mis. skrip .sql impor) tidak dicatat di riwayat agar vault tetap ramping.</summary>
    public const int HistoryMaxChars = 20_000;
    private static bool _migrated;

    /// <summary>
    /// Kueri favorit. Versi lama menyimpannya di saved-queries.json (teks biasa, tidak tersinkron):
    /// dipindahkan sekali ke vault lalu berkas lama dihapus.
    /// </summary>
    public static Dictionary<string, string> SavedQueries()
    {
        if (!_migrated)
        {
            _migrated = true;
            var legacy = System.IO.Path.Combine(Config.DataDir, "saved-queries.json");
            try
            {
                if (System.IO.File.Exists(legacy))
                {
                    var old = JsonSerializer.Deserialize<Dictionary<string, string>>(System.IO.File.ReadAllText(legacy)) ?? [];
                    foreach (var (k, v) in old) Data.SavedQueries.TryAdd(k, v);
                    Flush();
                    System.IO.File.Delete(legacy);
                }
            }
            catch { }
        }
        return Data.SavedQueries;
    }

    public static void SaveQuery(string name, string sql)
    {
        SavedQueries()[name.Trim()] = sql;
        Flush();
    }

    public static void DeleteQuery(string name)
    {
        if (SavedQueries().Remove(name)) Flush();
    }

    public static IReadOnlyList<string> History(string connId) =>
        Data.QueryHistory.TryGetValue(connId, out var h) ? h : [];

    /// <summary>Catat kueri di riwayat koneksi (duplikat dipindah ke depan), disimpan ke vault sedikit tertunda.</summary>
    public static void AddHistory(string connId, string sql)
    {
        sql = sql.Trim();
        if (sql.Length == 0 || sql.Length > HistoryMaxChars) return;
        if (!Data.QueryHistory.TryGetValue(connId, out var h)) Data.QueryHistory[connId] = h = [];
        if (h.Count > 0 && h[0] == sql) return;
        h.Remove(sql);
        h.Insert(0, sql);
        if (h.Count > HistoryLimit) h.RemoveRange(HistoryLimit, h.Count - HistoryLimit);
        ScheduleFlush();
    }

    public static void ClearHistory(string connId)
    {
        if (Data.QueryHistory.Remove(connId)) Flush();
    }

    /// <summary>Hapus riwayat koneksi yang sudah dihapus.</summary>
    public static void ForgetConnection(string connId) => ClearHistory(connId);

    private static void ScheduleFlush()
    {
        _saveCts?.Cancel();
        var cts = _saveCts = new CancellationTokenSource();
        var dq = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        if (dq == null) { Flush(); return; }
        _ = Task.Delay(1500, cts.Token).ContinueWith(t => { if (!t.IsCanceled) dq.TryEnqueue(Flush); });
    }

    private static void Flush()
    {
        try { App.Model.SaveDbMeta(JsonSerializer.Serialize(Data)); } catch { }
    }
}
