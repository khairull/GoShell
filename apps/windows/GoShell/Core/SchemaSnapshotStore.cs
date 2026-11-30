using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;

namespace GoShell;

/// <summary>Info ringkas satu berkas snapshot skema (untuk daftar pilihan Schema Diff).</summary>
internal sealed record SnapshotInfo(string Path, string ConnId, string Source, string Database, string Engine, string Label, DateTime TakenAt, int Tables)
{
    public string Title => $"{Source} · {Database} · {(Label.Length > 0 ? Label + " · " : "")}{TakenAt:dd MMM yyyy HH:mm}";
}

/// <summary>
/// Snapshot skema disimpan sebagai JSON di folder data GoShell PC ini (<c>schema-snapshots</c>). Isinya struktur saja:
/// tanpa data tabel & tanpa kredensial, sehingga aman diekspor/dibagikan untuk perbandingan.
/// </summary>
internal static class SchemaSnapshotStore
{
    private static readonly JsonSerializerOptions Opts = new() { WriteIndented = true };

    public static string Dir
    {
        get
        {
            var d = Path.Combine(Config.DataDir, "schema-snapshots");
            Directory.CreateDirectory(d);
            return d;
        }
    }

    private sealed class FileShape
    {
        public string ConnId { get; set; } = "";
        public SchemaSnapshot Snapshot { get; set; } = new();
    }

    private static string Safe(string s)
    {
        var bad = Path.GetInvalidFileNameChars();
        var t = new string(s.Select(c => bad.Contains(c) || c == ' ' ? '_' : c).ToArray());
        return t.Length > 40 ? t[..40] : t;
    }

    public static string Save(SchemaSnapshot snap, string connId)
    {
        var name = $"{Safe(snap.Source)}_{Safe(snap.Database)}_{snap.TakenAt:yyyyMMdd-HHmmss}.json";
        var path = Path.Combine(Dir, name);
        File.WriteAllText(path, JsonSerializer.Serialize(new FileShape { ConnId = connId, Snapshot = snap }, Opts), new UTF8Encoding(false));
        return path;
    }

    public static SchemaSnapshot Load(string path)
    {
        var raw = File.ReadAllText(path);
        using var doc = JsonDocument.Parse(raw);
        // Terima berkas GoShell (dengan pembungkus) maupun snapshot polos hasil ekspor
        if (doc.RootElement.TryGetProperty("Snapshot", out _))
            return JsonSerializer.Deserialize<FileShape>(raw)?.Snapshot ?? throw new InvalidDataException("Snapshot kosong");
        return JsonSerializer.Deserialize<SchemaSnapshot>(raw) ?? throw new InvalidDataException("Snapshot kosong");
    }

    public static List<SnapshotInfo> List()
    {
        var list = new List<SnapshotInfo>();
        foreach (var f in Directory.EnumerateFiles(Dir, "*.json"))
        {
            try
            {
                var shape = JsonSerializer.Deserialize<FileShape>(File.ReadAllText(f));
                if (shape?.Snapshot is not { } s || s.Tables == null) continue;
                list.Add(new SnapshotInfo(f, shape.ConnId, s.Source, s.Database, s.Engine, s.Label, s.TakenAt, s.Tables.Count));
            }
            catch { }
        }
        return list.OrderByDescending(x => x.TakenAt).ToList();
    }

    public static void Delete(string path)
    {
        if (Path.GetDirectoryName(Path.GetFullPath(path))?.Equals(Path.GetFullPath(Dir).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase) == true)
            File.Delete(path);
    }

    /// <summary>Salin snapshot dari berkas luar ke folder snapshot (divalidasi dulu).</summary>
    public static string Import(string sourcePath)
    {
        var snap = Load(sourcePath);
        if (snap.Tables == null) throw new InvalidDataException("Berkas bukan snapshot skema GoShell");
        return Save(snap, "");
    }

    public static void Export(SchemaSnapshot snap, string path) =>
        File.WriteAllText(path, JsonSerializer.Serialize(snap, Opts), new UTF8Encoding(false));
}
