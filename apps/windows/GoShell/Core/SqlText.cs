using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace GoShell;

/// <summary>
/// Penulisan teks SQL per dialek, tanpa ketergantungan UI/core (bisa diuji unit):
/// literal string, identifier, nama tabel, INSERT, dan kueri halaman untuk SQL Dump.
/// </summary>
internal static class SqlText
{
    /// <summary>
    /// Literal string aman. Tanda kutip tunggal digandakan di semua dialek; di MySQL/MariaDB dan ClickHouse
    /// backslash juga di-escape karena di sana backslash adalah karakter escape (tanpa ini, nilai seperti
    /// <c>\' OR 1=1 -- </c> keluar dari string). SQL Server memakai N'…' agar karakter non-ASCII tidak rusak.
    /// Catatan: server MySQL dengan sql_mode NO_BACKSLASH_ESCAPES akan menyimpan backslash ganda.
    /// </summary>
    public static string Literal(string? v, SqlDialect d)
    {
        if (v == null) return "NULL";
        var s = v;
        if (d is SqlDialect.MySql or SqlDialect.ClickHouse) s = s.Replace("\\", "\\\\").Replace("\0", "\\0");
        s = s.Replace("'", "''");
        return d == SqlDialect.SqlServer ? "N'" + s + "'" : "'" + s + "'";
    }

    /// <summary>Identifier dikutip sesuai dialek (backtick, [kurung], atau "kutip ganda").</summary>
    public static string Ident(string id, SqlDialect d) => SchemaDiff.Q(id, d);

    /// <summary>Nama tabel lengkap. Skema diabaikan untuk SQLite ("main") dan MySQL/MariaDB (skema = database aktif).</summary>
    public static string Table(string? schema, string name, SqlDialect d) =>
        string.IsNullOrEmpty(schema) || schema == "main" || d is SqlDialect.Sqlite or SqlDialect.MySql
            ? Ident(name, d)
            : Ident(schema, d) + "." + Ident(name, d);

    /// <summary>Satu pernyataan INSERT per baris.</summary>
    public static string Inserts(IReadOnlyList<string> columns, IEnumerable<string?[]> rows, string qualifiedTable, SqlDialect d)
    {
        var sb = new StringBuilder();
        var cols = string.Join(", ", columns.Select(c => Ident(c, d)));
        foreach (var row in rows)
        {
            var vals = Enumerable.Range(0, columns.Count).Select(i => Literal(i < row.Length ? row[i] : null, d));
            sb.Append("INSERT INTO ").Append(qualifiedTable).Append(" (").Append(cols).Append(") VALUES (")
              .Append(string.Join(", ", vals)).Append(");\n");
        }
        return sb.ToString();
    }

    /// <summary>
    /// Kueri satu halaman data untuk dump. Dengan <paramref name="orderBy"/> (kolom primary key) urutan halaman stabil,
    /// sehingga tidak ada baris dobel/terlewat antar halaman.
    /// </summary>
    public static string PageSql(string qualifiedTable, IReadOnlyList<string> orderBy, SqlDialect d, int limit, long offset)
    {
        var ord = orderBy.Count > 0 ? " ORDER BY " + string.Join(", ", orderBy.Select(c => Ident(c, d))) : "";
        if (d == SqlDialect.SqlServer)
            return $"SELECT * FROM {qualifiedTable}{(ord.Length > 0 ? ord : " ORDER BY (SELECT NULL)")} OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY;";
        return $"SELECT * FROM {qualifiedTable}{ord} LIMIT {limit} OFFSET {offset};";
    }

    /// <summary>Pembuka berkas dump sesuai dialek (MySQL: matikan cek foreign key agar urutan tabel tidak masalah).</summary>
    public static string DumpPrologue(SqlDialect d) => d switch
    {
        SqlDialect.MySql => "SET NAMES utf8mb4;\nSET FOREIGN_KEY_CHECKS = 0;\n",
        SqlDialect.Sqlite => "PRAGMA foreign_keys = OFF;\nBEGIN TRANSACTION;\n",
        _ => "",
    };

    public static string DumpEpilogue(SqlDialect d) => d switch
    {
        SqlDialect.MySql => "SET FOREIGN_KEY_CHECKS = 1;\n",
        SqlDialect.Sqlite => "COMMIT;\nPRAGMA foreign_keys = ON;\n",
        _ => "",
    };
}
