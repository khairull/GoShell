using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

internal static class DbSchemaExt
{
    public static SqlDialect Dialect(this DbEngine e) => e switch
    {
        DbEngine.Postgres => SqlDialect.Postgres,
        DbEngine.Mysql or DbEngine.Mariadb => SqlDialect.MySql,
        DbEngine.Sqlserver => SqlDialect.SqlServer,
        DbEngine.Sqlite => SqlDialect.Sqlite,
        DbEngine.Clickhouse => SqlDialect.ClickHouse,
        _ => SqlDialect.Other,
    };
}

/// <summary>
/// Membaca skema lengkap satu database (tabel, kolom, komentar, indeks, foreign key) menjadi <see cref="SchemaSnapshot"/>.
/// PostgreSQL, MySQL/MariaDB, dan SQL Server dibaca massal per kelompok tabel; mesin lain per tabel.
/// </summary>
internal static class DbSchemaCapture
{
    private const int Batch = 40;

    private static string Lit(string s, SqlDialect d) =>
        "'" + (d == SqlDialect.MySql ? s.Replace("\\", "\\\\") : s).Replace("'", "''") + "'";

    private static int Col(QueryResult r, params string[] names)
    {
        for (int i = 0; i < r.Columns.Length; i++)
            if (names.Any(n => n.Equals(r.Columns[i], StringComparison.OrdinalIgnoreCase))) return i;
        return -1;
    }

    private static string? Cell(string?[] row, int i) => i >= 0 && i < row.Length ? row[i] : null;
    private static bool Yes(string? v) => v != null && (v.Equals("YES", StringComparison.OrdinalIgnoreCase) || v == "1" || v.Equals("true", StringComparison.OrdinalIgnoreCase) || v.Equals("t", StringComparison.OrdinalIgnoreCase));

    public static async Task<SchemaSnapshot> CaptureAsync(DbSession session, DbConnection conn, string db, DbTable[] tables, Action<string>? progress = null)
    {
        var d = conn.Engine.Dialect();
        var snap = new SchemaSnapshot
        {
            Dialect = d, Engine = conn.Engine.Title(), Source = conn.Title(), Database = db, TakenAt = DateTime.Now,
        };
        var map = new Dictionary<string, SnapTable>(StringComparer.OrdinalIgnoreCase);
        foreach (var t in tables)
        {
            var st = new SnapTable { Schema = t.Schema, Name = t.Name, IsView = t.IsView };
            snap.Tables.Add(st);
            map[t.Schema + "\u0001" + t.Name] = st;
        }
        SnapTable? Find(string? schema, string? name)
        {
            if (name == null) return null;
            if (map.TryGetValue((schema ?? "") + "\u0001" + name, out var t)) return t;
            return snap.Tables.FirstOrDefault(x => x.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        }

        async Task<QueryResult?> Run(string sql)
        {
            var r = await session.Run(sql);
            if (r.Truncated) snap.Warnings.Add("Sebagian hasil pembacaan skema terpotong (batas 5.000 baris per kueri).");
            return r;
        }

        bool bulk = (d is SqlDialect.Postgres or SqlDialect.MySql or SqlDialect.SqlServer) && tables.Length > 0;
        if (bulk)
        {
            var groups = tables.Chunk(Batch).ToList();
            bool indexesOk = true, commentsOk = true;
            int gi = 0;
            foreach (var g in groups)
            {
                progress?.Invoke($"Membaca skema {Math.Min((gi + 1) * Batch, tables.Length)}/{tables.Length} tabel…");
                gi++;
                string inList = d switch
                {
                    SqlDialect.MySql => string.Join(",", g.Select(t => Lit(t.Name, d))),
                    SqlDialect.Postgres => string.Join(",", g.Select(t => $"({Lit(t.Schema, d)},{Lit(t.Name, d)})")),
                    _ => string.Join(",", g.Select(t => Lit(t.Schema + "." + t.Name, d))),
                };
                try { await ReadColumnsBulk(d, db, inList, Run, Find); }
                catch (Exception e)
                {
                    // Server menolak kueri katalog (hak akses / versi lama): kembali ke pembacaan per tabel
                    snap.Warnings.Add("Pembacaan massal tidak tersedia, memakai pembacaan per tabel: " + Errors.Text(e));
                    foreach (var t in snap.Tables) { t.Columns.Clear(); t.Indexes.Clear(); }
                    bulk = false;
                    break;
                }
                if (indexesOk)
                    try { await ReadIndexesBulk(d, db, inList, Run, Find); }
                    catch (Exception e) { indexesOk = false; snap.Warnings.Add("Indeks tidak terbaca: " + Errors.Text(e)); }
                if (commentsOk)
                    try { await ReadTableCommentsBulk(d, db, inList, Run, Find); }
                    catch (Exception e) { commentsOk = false; snap.Warnings.Add("Komentar tabel tidak terbaca: " + Errors.Text(e)); }
            }
            snap.HasIndexes = bulk && indexesOk;
        }
        if (bulk)
        {
            // Tandai PK dari indeks primer (Postgres & SQL Server); MySQL sudah dari COLUMN_KEY
            foreach (var t in snap.Tables)
                foreach (var pk in t.Indexes.Where(i => i.Primary).SelectMany(i => i.Columns))
                    if (t.Columns.FirstOrDefault(c => c.Name.Equals(pk, StringComparison.OrdinalIgnoreCase)) is { } c) c.IsPk = true;
        }
        else
        {
            int n = 0;
            foreach (var t in tables)
            {
                if (++n % 10 == 0) progress?.Invoke($"Membaca skema {n}/{tables.Length} tabel…");
                try
                {
                    var r = await session.Columns(t.Schema, t.Name);
                    int iName = Col(r, "Kolom"), iType = Col(r, "Tipe"), iNull = Col(r, "Null"), iKey = Col(r, "Kunci"), iDef = Col(r, "Default"), iCom = Col(r, "Komentar");
                    var st = Find(t.Schema, t.Name)!;
                    foreach (var row in r.Rows)
                    {
                        var name = Cell(row, iName);
                        if (string.IsNullOrEmpty(name)) continue;
                        st.Columns.Add(new SnapColumn
                        {
                            Name = name, Type = Cell(row, iType) ?? "", Nullable = iNull < 0 || Yes(Cell(row, iNull)),
                            Default = Cell(row, iDef), IsPk = (Cell(row, iKey) ?? "").Contains("PRI", StringComparison.OrdinalIgnoreCase),
                            Comment = Cell(row, iCom) is { Length: > 0 } cm ? cm : null,
                        });
                    }
                }
                catch (Exception e) { snap.Warnings.Add($"{t.Name}: {Errors.Text(e)}"); }
            }
        }

        // Foreign key
        try
        {
            foreach (var r in await session.ForeignKeys(db))
            {
                var st = snap.Tables.FirstOrDefault(x => x.Name.Equals(r.FromTable, StringComparison.OrdinalIgnoreCase));
                st?.ForeignKeys.Add(new SnapForeignKey { Name = r.ConstraintName, Column = r.FromColumn, RefTable = r.ToTable, RefColumn = r.ToColumn });
            }
        }
        catch (Exception e) { snap.Warnings.Add("Relasi: " + Errors.Text(e)); }
        snap.Warnings = snap.Warnings.Distinct().ToList();
        return snap;
    }

    private static async Task ReadColumnsBulk(SqlDialect d, string db, string inList, Func<string, Task<QueryResult?>> run, Func<string?, string?, SnapTable?> find)
    {
        string sql = d switch
        {
            SqlDialect.MySql =>
                "SELECT TABLE_NAME AS t, COLUMN_NAME AS c, COLUMN_TYPE AS ty, IS_NULLABLE AS nl, COLUMN_KEY AS k, COLUMN_DEFAULT AS df, COLUMN_COMMENT AS cm " +
                $"FROM information_schema.columns WHERE TABLE_SCHEMA = {Lit(db, d)} AND TABLE_NAME IN ({inList}) ORDER BY TABLE_NAME, ORDINAL_POSITION",
            SqlDialect.Postgres =>
                "SELECT n.nspname AS s, cl.relname AS t, a.attname AS c, format_type(a.atttypid, a.atttypmod) AS ty, " +
                "CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END AS nl, pg_get_expr(ad.adbin, ad.adrelid) AS df, col_description(cl.oid, a.attnum) AS cm " +
                "FROM pg_attribute a JOIN pg_class cl ON cl.oid = a.attrelid JOIN pg_namespace n ON n.oid = cl.relnamespace " +
                "LEFT JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum " +
                $"WHERE a.attnum > 0 AND NOT a.attisdropped AND (n.nspname, cl.relname) IN ({inList}) ORDER BY n.nspname, cl.relname, a.attnum",
            _ =>
                "SELECT s.name AS s, t.name AS t, c.name AS c, " +
                "ty.name + CASE WHEN ty.name IN ('varchar','char','varbinary','binary') THEN '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length AS varchar) END + ')' " +
                "WHEN ty.name IN ('nvarchar','nchar') THEN '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length / 2 AS varchar) END + ')' " +
                "WHEN ty.name IN ('decimal','numeric') THEN '(' + CAST(c.precision AS varchar) + ',' + CAST(c.scale AS varchar) + ')' ELSE '' END AS ty, " +
                "CASE WHEN c.is_nullable = 1 THEN 'YES' ELSE 'NO' END AS nl, dc.definition AS df, CAST(ep.value AS nvarchar(4000)) AS cm " +
                "FROM sys.columns c JOIN sys.objects t ON t.object_id = c.object_id JOIN sys.schemas s ON s.schema_id = t.schema_id " +
                "JOIN sys.types ty ON ty.user_type_id = c.user_type_id LEFT JOIN sys.default_constraints dc ON dc.object_id = c.default_object_id " +
                "LEFT JOIN sys.extended_properties ep ON ep.major_id = c.object_id AND ep.minor_id = c.column_id AND ep.name = 'MS_Description' AND ep.class = 1 " +
                $"WHERE t.type IN ('U','V') AND (s.name + '.' + t.name) IN ({inList}) ORDER BY s.name, t.name, c.column_id",
        };
        var r = await run(sql);
        if (r == null) return;
        int iS = Col(r, "s"), iT = Col(r, "t"), iC = Col(r, "c"), iTy = Col(r, "ty"), iN = Col(r, "nl"), iK = Col(r, "k"), iD = Col(r, "df"), iCm = Col(r, "cm");
        foreach (var row in r.Rows)
        {
            var t = find(d == SqlDialect.MySql ? db : Cell(row, iS), Cell(row, iT));
            if (t == null || Cell(row, iC) is not { Length: > 0 } name) continue;
            t.Columns.Add(new SnapColumn
            {
                Name = name, Type = Cell(row, iTy) ?? "", Nullable = Yes(Cell(row, iN)), Default = Cell(row, iD),
                IsPk = (Cell(row, iK) ?? "").Equals("PRI", StringComparison.OrdinalIgnoreCase),
                Comment = Cell(row, iCm) is { Length: > 0 } cm ? cm : null,
            });
        }
    }

    private static async Task ReadIndexesBulk(SqlDialect d, string db, string inList, Func<string, Task<QueryResult?>> run, Func<string?, string?, SnapTable?> find)
    {
        string sql = d switch
        {
            SqlDialect.MySql =>
                "SELECT TABLE_NAME AS t, INDEX_NAME AS i, NON_UNIQUE AS nu, COLUMN_NAME AS c FROM information_schema.statistics " +
                $"WHERE TABLE_SCHEMA = {Lit(db, d)} AND TABLE_NAME IN ({inList}) ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
            SqlDialect.Postgres =>
                "SELECT n.nspname AS s, t.relname AS t, i.relname AS i, CASE WHEN ix.indisunique THEN 0 ELSE 1 END AS nu, " +
                "CASE WHEN ix.indisprimary THEN 1 ELSE 0 END AS pr, a.attname AS c " +
                "FROM pg_index ix JOIN pg_class t ON t.oid = ix.indrelid JOIN pg_class i ON i.oid = ix.indexrelid JOIN pg_namespace n ON n.oid = t.relnamespace " +
                "JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord) ON true JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum " +
                $"WHERE (n.nspname, t.relname) IN ({inList}) ORDER BY n.nspname, t.relname, i.relname, k.ord",
            _ =>
                "SELECT s.name AS s, t.name AS t, i.name AS i, CASE WHEN i.is_unique = 1 THEN 0 ELSE 1 END AS nu, CAST(i.is_primary_key AS int) AS pr, c.name AS c " +
                "FROM sys.indexes i JOIN sys.objects t ON t.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = t.schema_id " +
                "JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id " +
                $"WHERE i.name IS NOT NULL AND ic.is_included_column = 0 AND (s.name + '.' + t.name) IN ({inList}) ORDER BY s.name, t.name, i.name, ic.key_ordinal",
        };
        var r = await run(sql);
        if (r == null) return;
        int iS = Col(r, "s"), iT = Col(r, "t"), iI = Col(r, "i"), iNu = Col(r, "nu"), iPr = Col(r, "pr"), iC = Col(r, "c");
        foreach (var row in r.Rows)
        {
            var t = find(d == SqlDialect.MySql ? db : Cell(row, iS), Cell(row, iT));
            if (t == null || Cell(row, iI) is not { Length: > 0 } iname) continue;
            var idx = t.Indexes.FirstOrDefault(x => x.Name == iname);
            if (idx == null)
            {
                idx = new SnapIndex
                {
                    Name = iname, Unique = Cell(row, iNu) == "0",
                    Primary = d == SqlDialect.MySql ? iname == "PRIMARY" : Cell(row, iPr) == "1",
                };
                t.Indexes.Add(idx);
            }
            if (Cell(row, iC) is { Length: > 0 } c) idx.Columns.Add(c);
        }
    }

    private static async Task ReadTableCommentsBulk(SqlDialect d, string db, string inList, Func<string, Task<QueryResult?>> run, Func<string?, string?, SnapTable?> find)
    {
        string sql = d switch
        {
            SqlDialect.MySql =>
                $"SELECT TABLE_NAME AS t, TABLE_COMMENT AS cm FROM information_schema.tables WHERE TABLE_SCHEMA = {Lit(db, d)} AND TABLE_NAME IN ({inList})",
            SqlDialect.Postgres =>
                "SELECT n.nspname AS s, c.relname AS t, obj_description(c.oid, 'pg_class') AS cm FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace " +
                $"WHERE (n.nspname, c.relname) IN ({inList})",
            _ =>
                "SELECT s.name AS s, t.name AS t, CAST(ep.value AS nvarchar(4000)) AS cm FROM sys.extended_properties ep " +
                "JOIN sys.objects t ON t.object_id = ep.major_id JOIN sys.schemas s ON s.schema_id = t.schema_id " +
                $"WHERE ep.name = 'MS_Description' AND ep.class = 1 AND ep.minor_id = 0 AND (s.name + '.' + t.name) IN ({inList})",
        };
        var r = await run(sql);
        if (r == null) return;
        int iS = Col(r, "s"), iT = Col(r, "t"), iCm = Col(r, "cm");
        foreach (var row in r.Rows)
        {
            var t = find(d == SqlDialect.MySql ? db : Cell(row, iS), Cell(row, iT));
            // MySQL mengisi komentar view dengan "VIEW"
            if (t != null && Cell(row, iCm) is { Length: > 0 } cm && !(t.IsView && cm == "VIEW")) t.Comment = cm;
        }
    }
}
