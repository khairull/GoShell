using System;
using System.Collections.Generic;
using System.Linq;
using GoShell;

/// <summary>Uji samarkan & potong skrinsut (Core/ImageEdit.cs).</summary>
internal static class ImageEditTests
{
    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    /// <summary>Gambar uji w×h: piksel (x,y) = B=x, G=y, R=7, A=255.</summary>
    private static byte[] Img(int w, int h)
    {
        var px = new byte[w * h * 4];
        for (var y = 0; y < h; y++)
            for (var x = 0; x < w; x++)
            {
                var i = (y * w + x) * 4;
                px[i] = (byte)x; px[i + 1] = (byte)y; px[i + 2] = 7; px[i + 3] = 255;
            }
        return px;
    }

    private static (byte B, byte G, byte R) At(byte[] px, int w, int x, int y)
    {
        var i = (y * w + x) * 4;
        return (px[i], px[i + 1], px[i + 2]);
    }

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("sunting: samarkan menutup area dengan warna padat, sisanya utuh, area di luar dibatasi", () =>
        {
            var px = Img(10, 8);
            ImageEdit.Redact(px, 10, 8, [new PixelRect(2, 1, 3, 2), new PixelRect(8, 6, 50, 50), new PixelRect(-5, -5, 2, 2)], 1, 2, 3);
            True(At(px, 10, 2, 1) == (1, 2, 3) && At(px, 10, 4, 2) == (1, 2, 3), "dalam area tertutup");
            True(At(px, 10, 5, 1) == (5, 1, 7) && At(px, 10, 2, 3) == (2, 3, 7), "tepi luar utuh");
            True(At(px, 10, 9, 7) == (1, 2, 3) && At(px, 10, 7, 7) == (7, 7, 7), "area melewati tepi dibatasi");
            True(At(px, 10, 0, 0) == (0, 0, 7), "area di luar gambar diabaikan");
        });

        yield return ("sunting: potong mengambil area yang benar; kosong/utuh = gambar asli", () =>
        {
            var px = Img(10, 8);
            var (c, w, h) = ImageEdit.Crop(px, 10, 8, new PixelRect(3, 2, 4, 5));
            True(w == 4 && h == 5 && c.Length == 4 * 5 * 4, "ukuran");
            True(At(c, 4, 0, 0) == (3, 2, 7) && At(c, 4, 3, 4) == (6, 6, 7), "isi");
            True(ImageEdit.Crop(px, 10, 8, new PixelRect(0, 0, 0, 0)).Px == px, "kosong = asli");
            var (_, w2, h2) = ImageEdit.Crop(px, 10, 8, new PixelRect(6, 5, 100, 100));
            True(w2 == 4 && h2 == 3, "dibatasi tepi");
            True(PixelRect.FromPoints(7.6, 5.2, 2.1, 1.9) == new PixelRect(2, 1, 6, 4), "dari titik seret terbalik");
        });

        yield return ("sunting: metadata salinan — asal, penanda, teks dibuang kecuali diminta", () =>
        {
            var src = new ShotMeta { Menu = "Terminal", Source = "terminal", Server = "web-01", Note = "cek", Text = "rahasia?" };
            var now = DateTimeOffset.Now;
            var m = ImageEdit.EditedCopy(src, "20261214-101500", 4, 5, 2, true, false, now);
            True(m.Origin == "20261214-101500" && m.Redacted && m.Text == null && m.Width == 4 && m.Time == now, "salinan disamarkan");
            True(m.Note == "cek (2 area disamarkan + dipotong)", m.Note!);
            var k = ImageEdit.EditedCopy(new ShotMeta { Text = "t" }, "x", 1, 1, 0, true, true, now);
            True(!k.Redacted && k.Text == "t" && k.Note == "(dipotong)", "potong saja, teks dipertahankan");
        });
    }
}
