using System;
using System.Collections.Generic;
using System.Linq;

namespace GoShell;

/// <summary>Persegi dalam piksel gambar.</summary>
internal readonly record struct PixelRect(int X, int Y, int W, int H)
{
    public bool IsEmpty => W <= 0 || H <= 0;

    /// <summary>Potong ke batas gambar (w×h); hasil kosong bila di luar.</summary>
    public PixelRect Clamp(int w, int h)
    {
        int x0 = Math.Clamp(X, 0, w), y0 = Math.Clamp(Y, 0, h);
        int x1 = Math.Clamp(X + W, 0, w), y1 = Math.Clamp(Y + H, 0, h);
        return new PixelRect(x0, y0, Math.Max(0, x1 - x0), Math.Max(0, y1 - y0));
    }

    /// <summary>Dari dua titik seret (urutan bebas).</summary>
    public static PixelRect FromPoints(double x1, double y1, double x2, double y2) =>
        new((int)Math.Floor(Math.Min(x1, x2)), (int)Math.Floor(Math.Min(y1, y2)),
            (int)Math.Ceiling(Math.Abs(x2 - x1)), (int)Math.Ceiling(Math.Abs(y2 - y1)));
}

/// <summary>
/// Penyuntingan skrinsut di galeri (docs/RENCANA-SKRINSUT.md tahap 3) atas piksel BGRA 32-bit. Area disamarkan
/// diisi warna padat (bukan blur/pikselasi yang kadang masih bisa ditebak isinya), lalu opsional dipotong.
/// Logika murni tanpa WinUI agar bisa diuji.
/// </summary>
internal static class ImageEdit
{
    /// <summary>Tutup setiap area dengan warna padat (BGRA). Mengubah <paramref name="px"/> di tempat.</summary>
    public static void Redact(byte[] px, int w, int h, IEnumerable<PixelRect> areas, byte b = 0x2A, byte g = 0x2A, byte r = 0x2A)
    {
        if (px.Length < w * h * 4) throw new ArgumentException("ukuran piksel tidak cocok");
        foreach (var raw in areas)
        {
            var a = raw.Clamp(w, h);
            if (a.IsEmpty) continue;
            for (var y = a.Y; y < a.Y + a.H; y++)
                for (int x = a.X, i = (y * w + a.X) * 4; x < a.X + a.W; x++, i += 4)
                {
                    px[i] = b; px[i + 1] = g; px[i + 2] = r; px[i + 3] = 255;
                }
        }
    }

    /// <summary>Potong ke <paramref name="area"/> (dibatasi ke gambar). Area kosong = gambar utuh.</summary>
    public static (byte[] Px, int W, int H) Crop(byte[] px, int w, int h, PixelRect area)
    {
        var a = area.Clamp(w, h);
        if (a.IsEmpty || (a.X == 0 && a.Y == 0 && a.W == w && a.H == h)) return (px, w, h);
        var outPx = new byte[a.W * a.H * 4];
        for (var y = 0; y < a.H; y++)
            Buffer.BlockCopy(px, ((a.Y + y) * w + a.X) * 4, outPx, y * a.W * 4, a.W * 4);
        return (outPx, a.W, a.H);
    }

    /// <summary>Metadata salinan hasil suntingan: catatan diberi penanda, teks terminal hanya dipertahankan bila diminta.</summary>
    public static ShotMeta EditedCopy(ShotMeta src, string sourceId, int w, int h, int redacted, bool cropped, bool keepText, DateTimeOffset now)
    {
        var what = string.Join(" + ", new[] { redacted > 0 ? $"{redacted} area disamarkan" : null, cropped ? "dipotong" : null }.OfType<string>());
        return new ShotMeta
        {
            Time = now, Menu = src.Menu, Source = src.Source, Server = src.Server, Tab = src.Tab,
            Note = string.IsNullOrWhiteSpace(src.Note) ? $"({what})" : $"{src.Note} ({what})",
            Width = w, Height = h, Text = keepText ? src.Text : null,
            Origin = sourceId, Redacted = src.Redacted || redacted > 0,
        };
    }
}
