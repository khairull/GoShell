using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using GoShell;

/// <summary>Uji Schema Diff, ekspor DBML/Kamus Data, dan penulis .docx.</summary>
internal static class SchemaTests
{
    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    private static SchemaSnapshot Snap(SqlDialect d, string db, params SnapTable[] tables) =>
        new() { Dialect = d, Engine = d.ToString(), Source = "uji", Database = db, HasIndexes = true, Tables = [.. tables] };

    private static SnapTable Pegawai(string schema = "public") => new()
    {
        Schema = schema, Name = "pegawai", Comment = "Data pegawai",
        Columns =
        [
            new() { Name = "id", Type = "integer", Nullable = false, IsPk = true },
            new() { Name = "nip", Type = "varchar(18)", Nullable = false, Comment = "NIP 18 digit" },
            new() { Name = "nama", Type = "varchar(100)", Nullable = false },
            new() { Name = "unit_id", Type = "integer", Nullable = true },
        ],
        Indexes =
        [
            new() { Name = "pegawai_pkey", Columns = ["id"], Unique = true, Primary = true },
            new() { Name = "ux_pegawai_nip", Columns = ["nip"], Unique = true },
        ],
        ForeignKeys = [new() { Name = "fk_pegawai_unit", Column = "unit_id", RefTable = "unit", RefColumn = "id" }],
    };

    private static SnapTable Unit(string schema = "public") => new()
    {
        Schema = schema, Name = "unit",
        Columns = [new() { Name = "id", Type = "integer", Nullable = false, IsPk = true }, new() { Name = "nama", Type = "text", Nullable = false }],
        Indexes = [new() { Name = "unit_pkey", Columns = ["id"], Unique = true, Primary = true }],
    };

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("schema: identik → tanpa perbedaan", () =>
        {
            var (items, _) = SchemaDiff.Compare(Snap(SqlDialect.Postgres, "a", Pegawai(), Unit()), Snap(SqlDialect.Postgres, "b", Pegawai(), Unit()));
            True(items.Count == 0, $"harus 0, dapat {items.Count}: {string.Join("; ", items.Select(i => i.Detail))}");
        });

        yield return ("schema: tabel, kolom, indeks & relasi baru (Postgres)", () =>
        {
            var target = Pegawai();
            target.Columns.RemoveAt(2);                // nama hilang
            target.Indexes.RemoveAt(1);                // indeks unik hilang
            target.ForeignKeys.Clear();                // FK hilang
            var (items, sql) = SchemaDiff.Compare(Snap(SqlDialect.Postgres, "a", Pegawai(), Unit()), Snap(SqlDialect.Postgres, "b", target));
            True(sql.Contains("CREATE TABLE \"unit\""), "CREATE TABLE unit");
            True(sql.Contains("ALTER TABLE \"pegawai\" ADD COLUMN \"nama\" varchar(100) NOT NULL;"), "ADD COLUMN nama");
            True(sql.Contains("CREATE UNIQUE INDEX \"ux_pegawai_nip\" ON \"pegawai\" (\"nip\");"), "CREATE UNIQUE INDEX");
            True(sql.Contains("FOREIGN KEY (\"unit_id\") REFERENCES \"unit\" (\"id\")"), "ADD FK");
            True(items.All(i => i.Kind == "+"), "semua bertanda +");
        });

        yield return ("schema: perubahan tipe/null/default sesuai dialek", () =>
        {
            SnapTable T(string type, bool nullable, string? def) => new()
            {
                Name = "t", Schema = "public",
                Columns = [new() { Name = "id", Type = "int", Nullable = false, IsPk = true }, new() { Name = "status", Type = type, Nullable = nullable, Default = def }],
            };
            var (_, pg) = SchemaDiff.Compare(Snap(SqlDialect.Postgres, "a", T("varchar(20)", false, "'aktif'::character varying")), Snap(SqlDialect.Postgres, "b", T("varchar(10)", true, null)));
            True(pg.Contains("ALTER COLUMN \"status\" TYPE varchar(20)") && pg.Contains("SET NOT NULL") && pg.Contains("SET DEFAULT 'aktif'::character varying"), "postgres: " + pg);
            var (_, my) = SchemaDiff.Compare(Snap(SqlDialect.MySql, "a", T("varchar(20)", false, "aktif")), Snap(SqlDialect.MySql, "b", T("varchar(10)", true, null)));
            True(my.Contains("ALTER TABLE `t` MODIFY COLUMN `status` varchar(20) NOT NULL DEFAULT 'aktif';"), "mysql: " + my);
            var (_, ms) = SchemaDiff.Compare(Snap(SqlDialect.SqlServer, "a", T("nvarchar(20)", false, null)), Snap(SqlDialect.SqlServer, "b", T("nvarchar(10)", false, null)));
            True(ms.Contains("ALTER TABLE [t] ALTER COLUMN [status] nvarchar(20) NOT NULL;"), "sqlserver: " + ms);
        });

        yield return ("schema: default MariaDB berkutip & alias tipe Postgres dianggap sama", () =>
        {
            SnapTable T(string type, string? def) => new() { Name = "t", Columns = [new() { Name = "c", Type = type, Default = def }] };
            var (a, _) = SchemaDiff.Compare(Snap(SqlDialect.MySql, "a", T("int(11)", "0")), Snap(SqlDialect.MySql, "b", T("int(11)", "'0'")));
            True(a.Count == 0, "default '0' vs 0");
            var (b, _) = SchemaDiff.Compare(Snap(SqlDialect.Postgres, "a", T("character varying(50)", null)), Snap(SqlDialect.Postgres, "b", T("varchar(50)", null)));
            True(b.Count == 0, "character varying vs varchar");
        });

        yield return ("schema: hanya di target → DROP dikomentari", () =>
        {
            var (items, sql) = SchemaDiff.Compare(Snap(SqlDialect.MySql, "a", Unit("a")), Snap(SqlDialect.MySql, "b", Unit("b"), Pegawai("b")));
            True(items.Any(i => i.Kind == "-" && i.Table == "pegawai"), "pegawai hanya di target");
            True(sql.Contains("-- DROP TABLE `pegawai`;") && !sql.Contains("\nDROP TABLE"), "DROP harus dikomentari");
        });

        yield return ("schema: nama database MySQL berbeda tetap dicocokkan per tabel", () =>
        {
            var (items, _) = SchemaDiff.Compare(Snap(SqlDialect.MySql, "simpeg_staging", Pegawai("simpeg_staging"), Unit("simpeg_staging")),
                Snap(SqlDialect.MySql, "simpeg", Pegawai("simpeg"), Unit("simpeg")));
            True(items.Count == 0, "harus identik walau nama database berbeda");
        });

        yield return ("ekspor: DBML berisi tabel, indeks, catatan & relasi", () =>
        {
            var dbml = SchemaExport.ToDbml(Snap(SqlDialect.Postgres, "simpeg", Pegawai(), Unit()));
            True(dbml.Contains("Table pegawai {"), "Table pegawai");
            True(dbml.Contains("id integer [pk]"), "pk");
            True(dbml.Contains("nip \"varchar(18)\"") || dbml.Contains("nip varchar(18)"), "tipe nip");
            True(dbml.Contains("note: 'NIP 18 digit'"), "catatan kolom");
            True(dbml.Contains("nip [unique, name: 'ux_pegawai_nip']"), "indeks");
            True(dbml.Contains("Ref fk_pegawai_unit: pegawai.unit_id > unit.id"), "relasi");
            True(dbml.Contains("Note: 'Data pegawai'"), "catatan tabel");
        });

        yield return ("ekspor: Kamus Data Markdown memakai keterangan GoShell lebih dulu", () =>
        {
            var md = SchemaExport.ToMarkdown(Snap(SqlDialect.Postgres, "simpeg", Pegawai(), Unit()), new Notes());
            True(md.Contains("# Kamus Data — simpeg"), "judul");
            True(md.Contains("| 1 | id | `integer` | Tidak | PK |"), "baris id");
            True(md.Contains("Catatan GoShell untuk nama"), "catatan kolom dari GoShell");
            True(md.Contains("Master unit kerja"), "catatan tabel dari GoShell");
            True(md.Contains("| FK |"), "kolom FK");
        });

        yield return ("ekspor: .docx valid (zip berisi document.xml & styles.xml)", () =>
        {
            var bytes = SchemaDocx.KamusData(Snap(SqlDialect.Postgres, "simpeg", Pegawai(), Unit()), new Notes());
            using var zip = new ZipArchive(new MemoryStream(bytes));
            var names = zip.Entries.Select(e => e.FullName).ToHashSet();
            True(names.SetEquals(["[Content_Types].xml", "_rels/.rels", "word/_rels/document.xml.rels", "word/styles.xml", "word/document.xml"]), "isi zip");
            using var r = new StreamReader(zip.GetEntry("word/document.xml")!.Open());
            var xml = r.ReadToEnd();
            System.Xml.Linq.XDocument.Parse(xml); // harus XML yang valid
            True(xml.Contains("Kamus Data — simpeg") && xml.Contains("NIP 18 digit"), "isi dokumen");
        });
    }

    private sealed class Notes : ISchemaNotes
    {
        public string? TableNote(string table) => table == "unit" ? "Master unit kerja" : null;
        public string? ColumnNote(string table, string column) => table == "pegawai" && column == "nama" ? "Catatan GoShell untuk nama" : null;
    }
}
