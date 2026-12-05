using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GoShell;

// Collection Runner: berkas data (CSV/JSON) untuk iterasi, konteks iterasi yang dibawa ke pengiriman & script,
// dan laporan hasil run. Murni (tanpa UI/jaringan) agar bisa diuji di GoShell.Tests.

/// <summary>Konteks satu iterasi runner. <see cref="Data"/> = baris berkas data (kolom → nilai).</summary>
internal sealed record ApiRunContext(int Iteration, int IterationCount, IReadOnlyDictionary<string, string> Data)
{
    public static readonly ApiRunContext Single = new(0, 1, new Dictionary<string, string>());
}

/// <summary>Satu baris hasil runner.</summary>
internal sealed record ApiRunEntry(int Iteration, string RequestName, string Method, string Url, int Status, long ElapsedMs,
    bool Passed, string? Error, List<ApiAssertionResult> Tests, bool Skipped = false);

internal static class ApiRunData
{
    public const int MaxRows = 10_000;
    public const int MaxIterations = 10_000;

    /// <summary>Baca berkas data runner: <c>.json</c> (array objek) atau CSV (pemisah koma/titik koma/tab, baris pertama = nama kolom).</summary>
    public static List<Dictionary<string, string>> Parse(string text, string fileName)
    {
        text = text.TrimStart('﻿');
        var t = text.TrimStart();
        if (fileName.EndsWith(".json", StringComparison.OrdinalIgnoreCase) || t.StartsWith('[') || t.StartsWith('{'))
            return ParseJson(text);
        return ParseCsv(text);
    }

    public static List<Dictionary<string, string>> ParseJson(string text)
    {
        JsonNode? root;
        try { root = JsonNode.Parse(text, documentOptions: new JsonDocumentOptions { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip }); }
        catch (JsonException e) { throw new InvalidOperationException("Berkas data JSON tidak valid: " + e.Message); }
        // Satu objek = satu iterasi; selain itu wajib array objek seperti berkas data Postman
        var arr = root switch
        {
            JsonArray a => a,
            JsonObject o => new JsonArray(o.DeepClone()),
            _ => throw new InvalidOperationException("Berkas data JSON harus berupa array objek, mis. [{\"email\":\"a@b.c\"}]"),
        };
        if (arr.Count > MaxRows) throw new InvalidOperationException($"Berkas data terlalu besar (maks {MaxRows:N0} baris)");
        var rows = new List<Dictionary<string, string>>();
        foreach (var n in arr)
        {
            if (n is not JsonObject o) throw new InvalidOperationException("Setiap elemen berkas data JSON harus objek {\"kolom\": nilai}");
            var row = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var (k, v) in o)
                row[k] = v switch
                {
                    null => "",
                    JsonValue jv when jv.TryGetValue<string>(out var s) => s,
                    _ => v.ToJsonString(),
                };
            rows.Add(row);
        }
        return rows;
    }

    /// <summary>CSV RFC 4180: kutip ganda, kutip di-escape "", baris baru di dalam kutip. Pemisah dideteksi dari baris judul.</summary>
    public static List<Dictionary<string, string>> ParseCsv(string text)
    {
        var firstLine = text.Split('\n', 2)[0];
        char sep = new[] { ',', ';', '\t' }.OrderByDescending(c => firstLine.Count(x => x == c)).First();
        var records = new List<List<string>>();
        var field = new StringBuilder();
        var rec = new List<string>();
        bool quoted = false, any = false;
        for (int i = 0; i < text.Length; i++)
        {
            var c = text[i];
            if (quoted)
            {
                if (c == '"')
                {
                    if (i + 1 < text.Length && text[i + 1] == '"') { field.Append('"'); i++; }
                    else quoted = false;
                }
                else field.Append(c);
                continue;
            }
            if (c == '"' && field.Length == 0) { quoted = true; any = true; }
            else if (c == sep) { rec.Add(field.ToString()); field.Clear(); any = true; }
            else if (c == '\r') { }
            else if (c == '\n')
            {
                rec.Add(field.ToString()); field.Clear();
                if (any || rec.Count > 1 || rec[0].Length > 0) records.Add(rec);
                rec = []; any = false;
                if (records.Count > MaxRows + 1) throw new InvalidOperationException($"Berkas data terlalu besar (maks {MaxRows:N0} baris)");
            }
            else { field.Append(c); any = true; }
        }
        if (quoted) throw new InvalidOperationException("Berkas CSV tidak valid: tanda kutip tidak ditutup");
        if (field.Length > 0 || rec.Count > 0) { rec.Add(field.ToString()); records.Add(rec); }
        if (records.Count == 0) return [];

        var head = records[0].Select(h => h.Trim()).ToList();
        if (head.All(h => h.Length == 0)) throw new InvalidOperationException("Baris pertama CSV harus berisi nama kolom");
        var rows = new List<Dictionary<string, string>>();
        foreach (var r in records.Skip(1))
        {
            var row = new Dictionary<string, string>(StringComparer.Ordinal);
            for (int i = 0; i < head.Count; i++)
                if (head[i].Length > 0) row[head[i]] = i < r.Count ? r[i] : "";
            rows.Add(row);
        }
        return rows;
    }

    /// <summary>Jumlah iterasi efektif: pilihan pengguna, atau jumlah baris data bila pengguna tidak mengisi (0).</summary>
    public static int IterationCount(int requested, int dataRows) =>
        Math.Clamp(requested > 0 ? requested : Math.Max(1, dataRows), 1, MaxIterations);

    /// <summary>Baris data untuk iterasi ke-<paramref name="i"/> (0-based); bila iterasi melebihi jumlah baris, baris terakhir dipakai (seperti Postman).</summary>
    public static IReadOnlyDictionary<string, string> RowFor(List<Dictionary<string, string>> rows, int i) =>
        rows.Count == 0 ? new Dictionary<string, string>() : rows[Math.Min(i, rows.Count - 1)];

    /// <summary>Ringkasan satu baris data untuk judul iterasi, mis. <c>email=a@b.c, id=7</c>.</summary>
    public static string Describe(IReadOnlyDictionary<string, string> row, int max = 60)
    {
        var s = string.Join(", ", row.Select(kv => $"{kv.Key}={kv.Value}"));
        return s.Length <= max ? s : s[..(max - 1)] + "…";
    }

    /// <summary>Laporan hasil run dalam JSON (bisa disimpan & dibandingkan antar run).</summary>
    public static string ReportJson(string name, DateTimeOffset startedAt, long totalMs, int iterations, IReadOnlyList<ApiRunEntry> entries)
    {
        var doc = new JsonObject
        {
            ["runner"] = "GoShell Collection Runner",
            ["collection"] = name,
            ["startedAt"] = startedAt.ToString("O"),
            ["totalMs"] = totalMs,
            ["iterations"] = iterations,
            ["summary"] = new JsonObject
            {
                ["requests"] = entries.Count(e => !e.Skipped),
                ["passed"] = entries.Count(e => !e.Skipped && e.Passed),
                ["failed"] = entries.Count(e => !e.Skipped && !e.Passed),
                ["skipped"] = entries.Count(e => e.Skipped),
                ["tests"] = entries.Sum(e => e.Tests.Count),
                ["testsFailed"] = entries.Sum(e => e.Tests.Count(t => !t.Passed)),
                ["avgMs"] = entries.Any(e => !e.Skipped) ? (long)entries.Where(e => !e.Skipped).Average(e => e.ElapsedMs) : 0,
            },
            ["results"] = new JsonArray(entries.Select(e => (JsonNode)new JsonObject
            {
                ["iteration"] = e.Iteration + 1,
                ["name"] = e.RequestName,
                ["method"] = e.Method,
                ["url"] = e.Url,
                ["status"] = e.Status,
                ["ms"] = e.ElapsedMs,
                ["passed"] = e.Passed,
                ["skipped"] = e.Skipped,
                ["error"] = e.Error,
                ["tests"] = new JsonArray(e.Tests.Select(t => (JsonNode)new JsonObject { ["name"] = t.Label, ["passed"] = t.Passed, ["detail"] = t.Detail }).ToArray()),
            }).ToArray()),
        };
        return doc.ToJsonString(new JsonSerializerOptions { WriteIndented = true });
    }
}
