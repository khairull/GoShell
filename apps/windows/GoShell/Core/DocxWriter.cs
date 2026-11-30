using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security;
using System.Text;

namespace GoShell;

/// <summary>
/// Penulis .docx minimal (WordprocessingML) tanpa paket luar: judul, heading, paragraf, dan tabel bergaris.
/// Cukup untuk lampiran dokumen (mis. Kamus Data untuk SKPL/DPPL) yang lalu dirapikan di Word.
/// </summary>
internal sealed class DocxWriter
{
    private readonly StringBuilder _body = new();

    private static string X(string? s) => SecurityElement.Escape(s ?? "") ?? "";

    private static string Run(string text, bool bold = false, bool mono = false, int? halfPts = null, string? color = null)
    {
        var rpr = new StringBuilder();
        if (bold) rpr.Append("<w:b/>");
        if (mono) rpr.Append("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        if (color != null) rpr.Append($"<w:color w:val=\"{color}\"/>");
        if (halfPts is { } sz) rpr.Append($"<w:sz w:val=\"{sz}\"/><w:szCs w:val=\"{sz}\"/>");
        var parts = (text ?? "").Replace("\r", "").Split('\n');
        var sb = new StringBuilder();
        for (int i = 0; i < parts.Length; i++)
        {
            if (i > 0) sb.Append("<w:br/>");
            sb.Append($"<w:t xml:space=\"preserve\">{X(parts[i])}</w:t>");
        }
        return $"<w:r>{(rpr.Length > 0 ? $"<w:rPr>{rpr}</w:rPr>" : "")}{sb}</w:r>";
    }

    public DocxWriter Title(string text) { _body.Append($"<w:p><w:pPr><w:pStyle w:val=\"Title\"/></w:pPr>{Run(text)}</w:p>"); return this; }
    public DocxWriter Heading(string text, int level = 1) { _body.Append($"<w:p><w:pPr><w:pStyle w:val=\"Heading{Math.Clamp(level, 1, 3)}\"/></w:pPr>{Run(text)}</w:p>"); return this; }
    public DocxWriter Para(string text, bool bold = false, bool italic = false)
    {
        var r = Run(text, bold);
        if (italic) r = r.Replace("<w:r>", "<w:r><w:rPr><w:i/></w:rPr>");
        _body.Append($"<w:p>{r}</w:p>");
        return this;
    }

    /// <summary>Tabel dengan baris judul berwarna. <paramref name="widths"/> dalam persen (total ±100).</summary>
    public DocxWriter Table(string[] header, IEnumerable<string?[]> rows, int[] widths, int monoColumn = -1)
    {
        const int total = 9638; // lebar isi A4 potret dengan margin 2 cm (twips)
        var tw = widths.Select(w => total * w / 100).ToArray();
        var sb = new StringBuilder("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/>")
            .Append("<w:tblBorders>")
            .Append(string.Concat(new[] { "top", "left", "bottom", "right", "insideH", "insideV" }.Select(b => $"<w:{b} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"A6A6A6\"/>")))
            .Append("</w:tblBorders><w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:left w:w=\"70\" w:type=\"dxa\"/><w:right w:w=\"70\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>");
        foreach (var w in tw) sb.Append($"<w:gridCol w:w=\"{w}\"/>");
        sb.Append("</w:tblGrid>");
        string Cell(string? text, int i, bool head) =>
            $"<w:tc><w:tcPr><w:tcW w:w=\"{tw[Math.Min(i, tw.Length - 1)]}\" w:type=\"dxa\"/>{(head ? "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"D9E2F3\"/>" : "")}</w:tcPr>"
            + $"<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\"/></w:pPr>{Run(text ?? "", bold: head, mono: !head && i == monoColumn, halfPts: 18)}</w:p></w:tc>";
        sb.Append("<w:tr><w:trPr><w:tblHeader/></w:trPr>");
        for (int i = 0; i < header.Length; i++) sb.Append(Cell(header[i], i, true));
        sb.Append("</w:tr>");
        foreach (var row in rows)
        {
            sb.Append("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
            for (int i = 0; i < header.Length; i++) sb.Append(Cell(i < row.Length ? row[i] : "", i, false));
            sb.Append("</w:tr>");
        }
        sb.Append("</w:tbl><w:p/>");
        _body.Append(sb);
        return this;
    }

    public byte[] Build()
    {
        using var ms = new MemoryStream();
        using (var zip = new ZipArchive(ms, ZipArchiveMode.Create, leaveOpen: true))
        {
            void Put(string name, string content)
            {
                var e = zip.CreateEntry(name, CompressionLevel.Optimal);
                using var w = new StreamWriter(e.Open(), new UTF8Encoding(false));
                w.Write(content);
            }
            Put("[Content_Types].xml", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>""");
            Put("_rels/.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>""");
            Put("word/_rels/document.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>""");
            Put("word/styles.xml", """
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri"/><w:sz w:val="21"/><w:szCs w:val="21"/><w:lang w:val="id-ID"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="80" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:spacing w:after="160"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/><w:color w:val="1F3864"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="280" w:after="100"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/><w:szCs w:val="30"/><w:color w:val="1F3864"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="220" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="25"/><w:szCs w:val="25"/><w:color w:val="2F5496"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="22"/></w:rPr></w:style>
<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr></w:style>
</w:styles>
""".Trim());
            Put("word/document.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"
                + "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>"
                + _body
                + "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr>"
                + "</w:body></w:document>");
        }
        return ms.ToArray();
    }
}

internal static class SchemaDocx
{
    /// <summary>Kamus Data dalam format Word (.docx).</summary>
    public static byte[] KamusData(SchemaSnapshot snap, ISchemaNotes? notes = null)
    {
        string? TNote(SnapTable t) => notes?.TableNote(t.Name) is { Length: > 0 } x ? x : t.Comment is { Length: > 0 } c ? c : null;
        string? CNote(SnapTable t, SnapColumn c) => notes?.ColumnNote(t.Name, c.Name) is { Length: > 0 } x ? x : c.Comment is { Length: > 0 } cm ? cm : null;
        var tables = snap.Tables.OrderBy(t => t.IsView).ThenBy(t => snap.DisplayName(t), StringComparer.OrdinalIgnoreCase).ToList();
        var w = new DocxWriter()
            .Title($"Kamus Data — {snap.Database}")
            .Para($"Sumber: {snap.Source} ({snap.Engine})")
            .Para($"Diambil: {snap.TakenAt:dd-MM-yyyy HH:mm}  ·  {tables.Count(t => !t.IsView)} tabel, {tables.Count(t => t.IsView)} view, {tables.Sum(t => t.Columns.Count)} kolom")
            .Heading("Daftar Tabel")
            .Table(["No", "Nama", "Jenis", "Kolom", "Keterangan"],
                tables.Select((t, i) => new string?[] { (i + 1).ToString(), snap.DisplayName(t), t.IsView ? "View" : "Tabel", t.Columns.Count.ToString(), TNote(t) }),
                [6, 30, 10, 9, 45]);
        w.Heading("Rincian Tabel");
        for (int i = 0; i < tables.Count; i++)
        {
            var t = tables[i];
            w.Heading($"{i + 1}. {snap.DisplayName(t)}{(t.IsView ? " (view)" : "")}", 2);
            if (TNote(t) is { } tn) w.Para(tn, italic: true);
            var fkCols = t.ForeignKeys.Select(f => f.Column.ToLowerInvariant()).ToHashSet();
            w.Table(["No", "Kolom", "Tipe", "Null", "Kunci", "Default", "Keterangan"],
                t.Columns.Select((c, n) => new string?[]
                {
                    (n + 1).ToString(), c.Name, c.Type, c.Nullable ? "Ya" : "Tidak",
                    c.IsPk ? "PK" : fkCols.Contains(c.Name.ToLowerInvariant()) ? "FK" : "", c.Default, CNote(t, c),
                }),
                [5, 20, 17, 7, 7, 14, 30], monoColumn: 2);
            var idx = t.Indexes.Where(x => !x.Primary).ToList();
            if (idx.Count > 0) w.Para("Indeks: " + string.Join("; ", idx.Select(x => $"{x.Name} ({string.Join(", ", x.Columns)}){(x.Unique ? " unik" : "")}")));
            if (t.ForeignKeys.Count > 0) w.Para("Relasi: " + string.Join("; ", t.ForeignKeys.Select(f => $"{f.Column} → {f.RefTable}.{f.RefColumn}")));
        }
        return w.Build();
    }
}
