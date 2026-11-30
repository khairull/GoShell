using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;

namespace GoShell;

// Logika murni skema database (tanpa WinUI / core) — dipakai diagram, ekspor Kamus Data/DBML,
// snapshot, dan Schema Diff. Di-link juga ke GoShell.Tests.

internal enum SqlDialect { Postgres, MySql, SqlServer, Sqlite, ClickHouse, Other }

internal sealed class SnapColumn
{
    public string Name { get; set; } = "";
    public string Type { get; set; } = "";
    public bool Nullable { get; set; } = true;
    public string? Default { get; set; }
    public bool IsPk { get; set; }
    public string? Comment { get; set; }
}

internal sealed class SnapIndex
{
    public string Name { get; set; } = "";
    public List<string> Columns { get; set; } = [];
    public bool Unique { get; set; }
    public bool Primary { get; set; }
}

internal sealed class SnapForeignKey
{
    public string Name { get; set; } = "";
    public string Column { get; set; } = "";
    public string RefTable { get; set; } = "";
    public string RefColumn { get; set; } = "";
}

internal sealed class SnapTable
{
    public string Schema { get; set; } = "";
    public string Name { get; set; } = "";
    public bool IsView { get; set; }
    public string? Comment { get; set; }
    public List<SnapColumn> Columns { get; set; } = [];
    public List<SnapIndex> Indexes { get; set; } = [];
    public List<SnapForeignKey> ForeignKeys { get; set; } = [];
}

/// <summary>Potret skema satu database pada satu waktu (tanpa data & tanpa kredensial).</summary>
internal sealed class SchemaSnapshot
{
    public int Version { get; set; } = 1;
    public SqlDialect Dialect { get; set; }
    public string Engine { get; set; } = "";
    public string Source { get; set; } = "";
    public string Database { get; set; } = "";
    public string Label { get; set; } = "";
    public DateTime TakenAt { get; set; } = DateTime.Now;
    public bool HasIndexes { get; set; }
    public List<string> Warnings { get; set; } = [];
    public List<SnapTable> Tables { get; set; } = [];

    /// <summary>Kunci tabel lintas server: skema bawaan (public/dbo/nama database) diabaikan.</summary>
    public string KeyOf(SnapTable t)
    {
        var s = t.Schema ?? "";
        bool defaultSchema = s.Length == 0 || Dialect == SqlDialect.MySql || Dialect == SqlDialect.ClickHouse
            || s.Equals("public", StringComparison.OrdinalIgnoreCase) || s.Equals("dbo", StringComparison.OrdinalIgnoreCase)
            || s.Equals("main", StringComparison.OrdinalIgnoreCase) || s.Equals(Database, StringComparison.OrdinalIgnoreCase);
        return (defaultSchema ? t.Name : s + "." + t.Name).ToLowerInvariant();
    }

    public string DisplayName(SnapTable t) =>
        KeyOf(t).Contains('.') ? $"{t.Schema}.{t.Name}" : t.Name;
}

internal sealed record SchemaDiffItem(string Kind, string Table, string Detail, string Sql);

/// <summary>Bandingkan dua snapshot (sumber = acuan, target = yang disesuaikan) dan susun skrip migrasi.</summary>
internal static class SchemaDiff
{
    public static (List<SchemaDiffItem> Items, string Sql) Compare(SchemaSnapshot src, SchemaSnapshot dst)
    {
        var d = dst.Dialect;
        var items = new List<SchemaDiffItem>();
        var sb = new StringBuilder();
        sb.AppendLine($"-- Schema Diff: {src.Source} ({src.Database}, {Stamp(src)})  →  {dst.Source} ({dst.Database}, {Stamp(dst)})");
        sb.AppendLine($"-- Dibuat GoShell {DateTime.Now:yyyy-MM-dd HH:mm:ss}. Periksa dulu sebelum dijalankan; perintah DROP sengaja dikomentari.");
        if (src.Dialect != dst.Dialect)
            sb.AppendLine($"-- Perhatian: mesin berbeda ({src.Engine} → {dst.Engine}); tipe kolom mungkin perlu disesuaikan.");
        sb.AppendLine();

        void Add(string kind, string table, string detail, string sql)
        {
            items.Add(new SchemaDiffItem(kind, table, detail, sql));
            sb.AppendLine(sql);
        }

        var srcMap = src.Tables.Where(t => !t.IsView).GroupBy(src.KeyOf).ToDictionary(g => g.Key, g => g.First());
        var dstMap = dst.Tables.Where(t => !t.IsView).GroupBy(dst.KeyOf).ToDictionary(g => g.Key, g => g.First());

        foreach (var (key, s) in srcMap.OrderBy(k => k.Key, StringComparer.Ordinal))
        {
            var label = src.DisplayName(s);
            if (!dstMap.TryGetValue(key, out var t))
            {
                Add("+", label, "Tabel ada di sumber, belum ada di target", CreateTableSql(s, d, label) + "\n");
                continue;
            }
            var qt = QualifiedName(t, d);

            // Kolom
            var sCols = s.Columns.GroupBy(c => c.Name.ToLowerInvariant()).ToDictionary(g => g.Key, g => g.First());
            var tCols = t.Columns.GroupBy(c => c.Name.ToLowerInvariant()).ToDictionary(g => g.Key, g => g.First());
            foreach (var sc in s.Columns)
            {
                if (!tCols.TryGetValue(sc.Name.ToLowerInvariant(), out var tc))
                {
                    Add("+", label, $"Kolom baru `{sc.Name}` ({sc.Type}) belum ada di target",
                        $"ALTER TABLE {qt} ADD {(d == SqlDialect.SqlServer ? "" : "COLUMN ")}{ColumnDef(sc, d)};");
                    continue;
                }
                bool typeDiff = !SameType(sc.Type, tc.Type);
                bool nullDiff = sc.Nullable != tc.Nullable;
                bool defDiff = !SameDefault(sc.Default, tc.Default);
                if (!typeDiff && !nullDiff && !defDiff) continue;
                var what = new List<string>();
                if (typeDiff) what.Add($"tipe `{tc.Type}` → `{sc.Type}`");
                if (nullDiff) what.Add(sc.Nullable ? "jadi boleh NULL" : "jadi NOT NULL");
                if (defDiff) what.Add($"default `{tc.Default ?? "-"}` → `{sc.Default ?? "-"}`");
                Add("~", label, $"Kolom `{sc.Name}` berubah: {string.Join(", ", what)}", AlterColumnSql(qt, sc, d, typeDiff, nullDiff, defDiff));
            }
            foreach (var tc in t.Columns.Where(c => !sCols.ContainsKey(c.Name.ToLowerInvariant())))
                Add("-", label, $"Kolom `{tc.Name}` ({tc.Type}) hanya ada di target",
                    $"-- ALTER TABLE {qt} DROP COLUMN {Q(tc.Name, d)};");

            // Indeks (hanya bila kedua snapshot membaca indeks)
            if (src.HasIndexes && dst.HasIndexes)
            {
                static string Sig(SnapIndex i) => (i.Unique ? "U:" : "I:") + string.Join(",", i.Columns.Select(c => c.ToLowerInvariant()));
                var sIdx = s.Indexes.Where(i => !i.Primary).ToList();
                var tIdx = t.Indexes.Where(i => !i.Primary).ToList();
                var tSigs = tIdx.Select(Sig).ToHashSet();
                var sSigs = sIdx.Select(Sig).ToHashSet();
                foreach (var i in sIdx.Where(i => !tSigs.Contains(Sig(i))))
                    Add("+", label, $"Indeks {(i.Unique ? "UNIQUE " : "")}`{i.Name}` ({string.Join(", ", i.Columns)}) belum ada di target",
                        $"CREATE {(i.Unique ? "UNIQUE " : "")}INDEX {Q(i.Name, d)} ON {qt} ({string.Join(", ", i.Columns.Select(c => Q(c, d)))});");
                foreach (var i in tIdx.Where(i => !sSigs.Contains(Sig(i))))
                    Add("-", label, $"Indeks `{i.Name}` ({string.Join(", ", i.Columns)}) hanya ada di target", "-- " + DropIndexSql(i, t, d));
                var sPk = string.Join(",", s.Columns.Where(c => c.IsPk).Select(c => c.Name.ToLowerInvariant()));
                var tPk = string.Join(",", t.Columns.Where(c => c.IsPk).Select(c => c.Name.ToLowerInvariant()));
                if (sPk != tPk)
                    Add("~", label, $"Primary key berbeda: target ({tPk}) → sumber ({sPk})",
                        $"-- Primary key {qt} perlu disesuaikan manual: ({sPk})");
            }

            // Foreign key
            static string FkSig(SnapForeignKey f) => $"{f.Column}>{f.RefTable}.{f.RefColumn}".ToLowerInvariant();
            var tFks = t.ForeignKeys.Select(FkSig).ToHashSet();
            var sFks = s.ForeignKeys.Select(FkSig).ToHashSet();
            foreach (var f in s.ForeignKeys.Where(f => !tFks.Contains(FkSig(f))))
                Add("+", label, $"Relasi `{f.Column}` → {f.RefTable}.{f.RefColumn} belum ada di target",
                    $"ALTER TABLE {qt} ADD CONSTRAINT {Q(f.Name.Length > 0 ? f.Name : $"fk_{t.Name}_{f.Column}", d)} FOREIGN KEY ({Q(f.Column, d)}) REFERENCES {Q(f.RefTable, d)} ({Q(f.RefColumn, d)});");
            foreach (var f in t.ForeignKeys.Where(f => !sFks.Contains(FkSig(f))))
                Add("-", label, $"Relasi `{f.Column}` → {f.RefTable}.{f.RefColumn} hanya ada di target",
                    $"-- ALTER TABLE {qt} {(d == SqlDialect.MySql ? "DROP FOREIGN KEY" : "DROP CONSTRAINT")} {Q(f.Name, d)};");
        }

        foreach (var (key, t) in dstMap.OrderBy(k => k.Key, StringComparer.Ordinal))
            if (!srcMap.ContainsKey(key))
                Add("-", dst.DisplayName(t), "Tabel hanya ada di target", $"-- DROP TABLE {QualifiedName(t, d)};");

        if (!(src.HasIndexes && dst.HasIndexes))
            sb.AppendLine().AppendLine("-- Catatan: indeks tidak dibandingkan (salah satu sisi tidak membaca indeks).");
        return (items, sb.ToString());
    }

    private static string Stamp(SchemaSnapshot s) => s.Label.Length > 0 ? s.Label : s.TakenAt.ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture);

    public static string Q(string ident, SqlDialect d) => d switch
    {
        SqlDialect.MySql or SqlDialect.ClickHouse => "`" + ident.Replace("`", "``") + "`",
        SqlDialect.SqlServer => "[" + ident.Replace("]", "]]") + "]",
        _ => "\"" + ident.Replace("\"", "\"\"") + "\"",
    };

    public static string QualifiedName(SnapTable t, SqlDialect d)
    {
        bool withSchema = (d is SqlDialect.Postgres or SqlDialect.SqlServer) && t.Schema.Length > 0
            && !t.Schema.Equals("public", StringComparison.OrdinalIgnoreCase) && !t.Schema.Equals("dbo", StringComparison.OrdinalIgnoreCase);
        return withSchema ? Q(t.Schema, d) + "." + Q(t.Name, d) : Q(t.Name, d);
    }

    private static string NormType(string t) => System.Text.RegularExpressions.Regex.Replace(t.Trim().ToLowerInvariant(), @"\s+", " ")
        .Replace("character varying", "varchar").Replace("integer", "int").Replace("int4", "int").Replace("int8", "bigint")
        .Replace("timestamp without time zone", "timestamp").Replace("boolean", "bool");

    private static bool SameType(string a, string b) => NormType(a) == NormType(b);

    private static string? NormDefault(string? v)
    {
        if (v == null) return null;
        var s = v.Trim();
        if (s.Length == 0 || s.Equals("NULL", StringComparison.OrdinalIgnoreCase)) return null;
        // MariaDB menyimpan default string dengan kutip; Postgres menambah ::tipe
        var cast = s.IndexOf("::", StringComparison.Ordinal);
        if (cast > 0) s = s[..cast];
        if (s.Length >= 2 && s[0] == '\'' && s[^1] == '\'') s = s[1..^1];
        if (s.StartsWith("(") && s.EndsWith(")")) s = s.Trim('(', ')');
        return s.ToLowerInvariant();
    }

    private static bool SameDefault(string? a, string? b) => NormDefault(a) == NormDefault(b);

    /// <summary>Nilai default siap pakai di DDL. Literal teks diberi kutip, fungsi/angka dibiarkan.</summary>
    public static string? DefaultSql(string? v)
    {
        if (v == null) return null;
        var s = v.Trim();
        if (s.Length == 0 || s.Equals("NULL", StringComparison.OrdinalIgnoreCase)) return null;
        if (s.StartsWith('\'') || s.StartsWith('(') || s.Contains("::") || s.Contains('('))
            return s;
        if (double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out _)) return s;
        var up = s.ToUpperInvariant();
        if (up is "CURRENT_TIMESTAMP" or "CURRENT_DATE" or "CURRENT_TIME" or "TRUE" or "FALSE" or "NOW()" || up.StartsWith("CURRENT_TIMESTAMP"))
            return s;
        return "'" + s.Replace("'", "''") + "'";
    }

    public static string ColumnDef(SnapColumn c, SqlDialect d)
    {
        var sb = new StringBuilder(Q(c.Name, d)).Append(' ').Append(c.Type);
        if (!c.Nullable) sb.Append(" NOT NULL");
        if (DefaultSql(c.Default) is { } def) sb.Append(" DEFAULT ").Append(def);
        return sb.ToString();
    }

    private static string AlterColumnSql(string qt, SnapColumn c, SqlDialect d, bool typeDiff, bool nullDiff, bool defDiff)
    {
        switch (d)
        {
            case SqlDialect.MySql:
                return $"ALTER TABLE {qt} MODIFY COLUMN {ColumnDef(c, d)};";
            case SqlDialect.Postgres:
            {
                var parts = new List<string>();
                if (typeDiff) parts.Add($"ALTER COLUMN {Q(c.Name, d)} TYPE {c.Type}");
                if (nullDiff) parts.Add($"ALTER COLUMN {Q(c.Name, d)} {(c.Nullable ? "DROP NOT NULL" : "SET NOT NULL")}");
                if (defDiff) parts.Add(DefaultSql(c.Default) is { } def ? $"ALTER COLUMN {Q(c.Name, d)} SET DEFAULT {def}" : $"ALTER COLUMN {Q(c.Name, d)} DROP DEFAULT");
                return $"ALTER TABLE {qt} {string.Join(", ", parts)};";
            }
            case SqlDialect.SqlServer:
            {
                var sql = typeDiff || nullDiff ? $"ALTER TABLE {qt} ALTER COLUMN {Q(c.Name, d)} {c.Type} {(c.Nullable ? "NULL" : "NOT NULL")};" : "";
                if (defDiff) sql += (sql.Length > 0 ? "\n" : "") + $"-- Default kolom {c.Name} di SQL Server memakai constraint: sesuaikan manual ({c.Default ?? "tanpa default"})";
                return sql;
            }
            default:
                return $"-- Kolom {c.Name} perlu disesuaikan manual: {ColumnDef(c, d)}";
        }
    }

    private static string DropIndexSql(SnapIndex i, SnapTable t, SqlDialect d) => d switch
    {
        SqlDialect.Postgres => $"DROP INDEX {(t.Schema.Length > 0 && t.Schema != "public" ? Q(t.Schema, d) + "." : "")}{Q(i.Name, d)};",
        SqlDialect.MySql or SqlDialect.SqlServer => $"DROP INDEX {Q(i.Name, d)} ON {QualifiedName(t, d)};",
        _ => $"DROP INDEX {Q(i.Name, d)};",
    };

    public static string CreateTableSql(SnapTable t, SqlDialect d, string? label = null)
    {
        var sb = new StringBuilder();
        if (t.Comment is { Length: > 0 } cm) sb.AppendLine($"-- {label ?? t.Name}: {cm.Replace("\n", " ")}");
        sb.AppendLine($"CREATE TABLE {QualifiedName(t, d)} (");
        var lines = t.Columns.Select(c => "  " + ColumnDef(c, d)).ToList();
        var pk = t.Columns.Where(c => c.IsPk).Select(c => Q(c.Name, d)).ToList();
        if (pk.Count > 0) lines.Add($"  PRIMARY KEY ({string.Join(", ", pk)})");
        sb.AppendLine(string.Join(",\n", lines));
        sb.Append(");");
        foreach (var i in t.Indexes.Where(i => !i.Primary))
            sb.Append($"\nCREATE {(i.Unique ? "UNIQUE " : "")}INDEX {Q(i.Name, d)} ON {QualifiedName(t, d)} ({string.Join(", ", i.Columns.Select(c => Q(c, d)))});");
        return sb.ToString();
    }
}

/// <summary>Keterangan GoShell untuk tabel/kolom (prioritas di atas komentar bawaan database).</summary>
internal interface ISchemaNotes
{
    string? TableNote(string table);
    string? ColumnNote(string table, string column);
}

/// <summary>Ekspor skema ke DBML (dbdiagram.io / dbdocs) dan Kamus Data (Markdown).</summary>
internal static class SchemaExport
{
    private static string? Note(ISchemaNotes? n, SnapTable t) => n?.TableNote(t.Name) is { Length: > 0 } x ? x : t.Comment is { Length: > 0 } c ? c : null;
    private static string? Note(ISchemaNotes? n, SnapTable t, SnapColumn c) => n?.ColumnNote(t.Name, c.Name) is { Length: > 0 } x ? x : c.Comment is { Length: > 0 } cm ? cm : null;

    private static string DbmlStr(string s) => "'" + s.Replace("\\", "\\\\").Replace("'", "\\'").Replace("\r", "").Replace("\n", "\\n") + "'";
    private static string DbmlId(string s) => System.Text.RegularExpressions.Regex.IsMatch(s, "^[A-Za-z_][A-Za-z0-9_]*$") ? s : "\"" + s.Replace("\"", "\\\"") + "\"";
    private static string DbmlType(string s) => System.Text.RegularExpressions.Regex.IsMatch(s, @"^[A-Za-z_][A-Za-z0-9_]*(\(\d+(,\s*\d+)?\))?$") ? s : "\"" + s.Replace("\"", "'") + "\"";

    private static string TableRef(SchemaSnapshot snap, SnapTable t) =>
        snap.KeyOf(t).Contains('.') ? DbmlId(t.Schema) + "." + DbmlId(t.Name) : DbmlId(t.Name);

    public static string ToDbml(SchemaSnapshot snap, ISchemaNotes? notes = null)
    {
        var sb = new StringBuilder();
        var dbType = snap.Dialect switch
        {
            SqlDialect.Postgres => "PostgreSQL", SqlDialect.MySql => "MySQL", SqlDialect.SqlServer => "SQL Server",
            SqlDialect.Sqlite => "SQLite", SqlDialect.ClickHouse => "ClickHouse", _ => snap.Engine,
        };
        sb.AppendLine($"// Diekspor GoShell dari {snap.Source} ({snap.Database}) — {snap.TakenAt:yyyy-MM-dd HH:mm}");
        sb.AppendLine($"Project {DbmlId(snap.Database.Length > 0 ? snap.Database : "database")} {{");
        sb.AppendLine($"  database_type: {DbmlStr(dbType)}");
        sb.AppendLine("}");
        var byName = snap.Tables.GroupBy(t => t.Name.ToLowerInvariant()).ToDictionary(g => g.Key, g => g.First());
        foreach (var t in snap.Tables.Where(t => !t.IsView))
        {
            sb.AppendLine();
            var tn = Note(notes, t);
            sb.AppendLine($"Table {TableRef(snap, t)} {{");
            foreach (var c in t.Columns)
            {
                var attrs = new List<string>();
                if (c.IsPk) attrs.Add("pk");
                if (!c.Nullable && !c.IsPk) attrs.Add("not null");
                if (c.Default is { Length: > 0 } dv && !dv.Equals("NULL", StringComparison.OrdinalIgnoreCase))
                    attrs.Add("default: `" + dv.Replace("`", "'") + "`");
                if (Note(notes, t, c) is { } cn) attrs.Add("note: " + DbmlStr(cn));
                sb.AppendLine($"  {DbmlId(c.Name)} {DbmlType(c.Type)}{(attrs.Count > 0 ? " [" + string.Join(", ", attrs) + "]" : "")}");
            }
            var idx = t.Indexes.Where(i => !i.Primary && i.Columns.Count > 0).ToList();
            if (idx.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("  indexes {");
                foreach (var i in idx)
                {
                    var cols = i.Columns.Count == 1 ? DbmlId(i.Columns[0]) : "(" + string.Join(", ", i.Columns.Select(DbmlId)) + ")";
                    var at = new List<string>();
                    if (i.Unique) at.Add("unique");
                    if (i.Name.Length > 0) at.Add("name: " + DbmlStr(i.Name));
                    sb.AppendLine($"    {cols}{(at.Count > 0 ? " [" + string.Join(", ", at) + "]" : "")}");
                }
                sb.AppendLine("  }");
            }
            if (tn != null) { sb.AppendLine(); sb.AppendLine($"  Note: {DbmlStr(tn)}"); }
            sb.AppendLine("}");
        }
        var refs = snap.Tables.Where(t => !t.IsView).SelectMany(t => t.ForeignKeys.Select(f => (t, f))).ToList();
        if (refs.Count > 0) sb.AppendLine();
        foreach (var (t, f) in refs)
        {
            var target = byName.TryGetValue(f.RefTable.ToLowerInvariant(), out var rt) ? TableRef(snap, rt) : DbmlId(f.RefTable);
            var name = f.Name.Length > 0 ? DbmlId(f.Name) + ": " : "";
            sb.AppendLine($"Ref {name}{TableRef(snap, t)}.{DbmlId(f.Column)} > {target}.{DbmlId(f.RefColumn)}");
        }
        return sb.ToString();
    }

    private static string Md(string? s) => (s ?? "").Replace("|", "\\|").Replace("\r", "").Replace("\n", " ");

    public static string ToMarkdown(SchemaSnapshot snap, ISchemaNotes? notes = null)
    {
        var sb = new StringBuilder();
        var tables = snap.Tables.OrderBy(t => t.IsView).ThenBy(t => snap.DisplayName(t), StringComparer.OrdinalIgnoreCase).ToList();
        sb.AppendLine($"# Kamus Data — {snap.Database}");
        sb.AppendLine();
        sb.AppendLine($"- Sumber: {snap.Source} ({snap.Engine})");
        sb.AppendLine($"- Diambil: {snap.TakenAt:dd-MM-yyyy HH:mm}");
        sb.AppendLine($"- Jumlah: {tables.Count(t => !t.IsView)} tabel, {tables.Count(t => t.IsView)} view, {tables.Sum(t => t.Columns.Count)} kolom");
        sb.AppendLine();
        sb.AppendLine("## Daftar Tabel");
        sb.AppendLine();
        sb.AppendLine("| No | Nama | Jenis | Kolom | Keterangan |");
        sb.AppendLine("|---:|---|---|---:|---|");
        for (int i = 0; i < tables.Count; i++)
        {
            var t = tables[i];
            sb.AppendLine($"| {i + 1} | {Md(snap.DisplayName(t))} | {(t.IsView ? "View" : "Tabel")} | {t.Columns.Count} | {Md(Note(notes, t))} |");
        }
        for (int i = 0; i < tables.Count; i++)
        {
            var t = tables[i];
            sb.AppendLine();
            sb.AppendLine($"## {i + 1}. {Md(snap.DisplayName(t))}{(t.IsView ? " (view)" : "")}");
            if (Note(notes, t) is { } tn) { sb.AppendLine(); sb.AppendLine(tn); }
            sb.AppendLine();
            sb.AppendLine("| No | Kolom | Tipe | Null | Kunci | Default | Keterangan |");
            sb.AppendLine("|---:|---|---|:---:|:---:|---|---|");
            var fkCols = t.ForeignKeys.Select(f => f.Column.ToLowerInvariant()).ToHashSet();
            for (int c = 0; c < t.Columns.Count; c++)
            {
                var col = t.Columns[c];
                var key = col.IsPk ? "PK" : fkCols.Contains(col.Name.ToLowerInvariant()) ? "FK" : "";
                sb.AppendLine($"| {c + 1} | {Md(col.Name)} | `{Md(col.Type)}` | {(col.Nullable ? "Ya" : "Tidak")} | {key} | {Md(col.Default)} | {Md(Note(notes, t, col))} |");
            }
            var idx = t.Indexes.Where(x => !x.Primary).ToList();
            if (idx.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("**Indeks:** " + string.Join("; ", idx.Select(x => $"`{x.Name}` ({string.Join(", ", x.Columns)}){(x.Unique ? " unik" : "")}")));
            }
            if (t.ForeignKeys.Count > 0)
            {
                sb.AppendLine();
                sb.AppendLine("**Relasi:** " + string.Join("; ", t.ForeignKeys.Select(f => $"`{f.Column}` → `{f.RefTable}.{f.RefColumn}`")));
            }
        }
        return sb.ToString();
    }
}
