using System;
using System.Collections.Generic;
using GoShell;

/// <summary>Uji literal/identifier SQL per dialek (inline edit, Tambah Baris, ekspor INSERT, SQL Dump).</summary>
internal static class SqlTextTests
{
    private static void Eq(string expected, string actual, string what)
    {
        if (expected != actual) throw new Exception($"{what}: diharapkan «{expected}», didapat «{actual}»");
    }

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("sql: literal NULL & kutip tunggal", () =>
        {
            Eq("NULL", SqlText.Literal(null, SqlDialect.Postgres), "null");
            Eq("'O''Brien'", SqlText.Literal("O'Brien", SqlDialect.Postgres), "pg");
            Eq("'O''Brien'", SqlText.Literal("O'Brien", SqlDialect.Sqlite), "sqlite");
        });

        yield return ("sql: MySQL meng-escape backslash (injeksi lewat isi sel ditolak)", () =>
        {
            // Sebelumnya: '\'' OR 1=1 -- ' → string berakhir lebih awal dan OR 1=1 ikut dieksekusi.
            Eq(@"'\\'' OR 1=1 -- '", SqlText.Literal(@"\' OR 1=1 -- ", SqlDialect.MySql), "payload");
            Eq(@"'C:\\data\\x'", SqlText.Literal(@"C:\data\x", SqlDialect.MySql), "path");
            Eq(@"'a\\'", SqlText.Literal(@"a\", SqlDialect.MySql), "backslash di akhir");
            Eq(@"'a\0b'", SqlText.Literal("a\0b", SqlDialect.MySql), "NUL");
            Eq(@"'x\\y'", SqlText.Literal(@"x\y", SqlDialect.ClickHouse), "clickhouse");
        });

        yield return ("sql: backslash dibiarkan di dialek tanpa escape", () =>
        {
            Eq(@"'C:\data'", SqlText.Literal(@"C:\data", SqlDialect.Postgres), "pg");
            Eq(@"N'C:\data'", SqlText.Literal(@"C:\data", SqlDialect.SqlServer), "mssql");
        });

        yield return ("sql: SQL Server memakai N'…' untuk teks Unicode", () =>
        {
            Eq("N'Gorontalo – ñ'", SqlText.Literal("Gorontalo – ñ", SqlDialect.SqlServer), "unicode");
        });

        yield return ("sql: identifier & nama tabel per dialek", () =>
        {
            Eq("`a``b`", SqlText.Ident("a`b", SqlDialect.MySql), "mysql");
            Eq("[a]]b]", SqlText.Ident("a]b", SqlDialect.SqlServer), "mssql");
            Eq("\"a\"\"b\"", SqlText.Ident("a\"b", SqlDialect.Postgres), "pg");
            Eq("`pegawai`", SqlText.Table("hr", "pegawai", SqlDialect.MySql), "mysql tanpa skema");
            Eq("\"hr\".\"pegawai\"", SqlText.Table("hr", "pegawai", SqlDialect.Postgres), "pg dengan skema");
            Eq("\"pegawai\"", SqlText.Table("main", "pegawai", SqlDialect.Sqlite), "sqlite main");
        });

        yield return ("sql: INSERT MySQL memakai backtick (bisa di-restore)", () =>
        {
            var sql = SqlText.Inserts(["id", "nama"], [["1", @"a\b"], ["2", null]], "`t`", SqlDialect.MySql);
            Eq("INSERT INTO `t` (`id`, `nama`) VALUES ('1', 'a\\\\b');\nINSERT INTO `t` (`id`, `nama`) VALUES ('2', NULL);\n", sql, "insert");
        });

        yield return ("sql: halaman dump berurutan primary key", () =>
        {
            Eq("SELECT * FROM `t` ORDER BY `id` LIMIT 1000 OFFSET 2000;", SqlText.PageSql("`t`", ["id"], SqlDialect.MySql, 1000, 2000), "mysql");
            Eq("SELECT * FROM [t] ORDER BY [a], [b] OFFSET 0 ROWS FETCH NEXT 1000 ROWS ONLY;", SqlText.PageSql("[t]", ["a", "b"], SqlDialect.SqlServer, 1000, 0), "mssql");
            Eq("SELECT * FROM [t] ORDER BY (SELECT NULL) OFFSET 0 ROWS FETCH NEXT 5000 ROWS ONLY;", SqlText.PageSql("[t]", [], SqlDialect.SqlServer, 5000, 0), "mssql tanpa pk");
            Eq("SELECT * FROM \"t\" LIMIT 5000 OFFSET 0;", SqlText.PageSql("\"t\"", [], SqlDialect.Postgres, 5000, 0), "pg tanpa pk");
        });
    }
}
