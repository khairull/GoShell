package id.my.elkhair.goshell.shots

import uniffi.goshell_core.ShotMeta
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/** Persegi dalam piksel gambar. */
data class PixelRect(val x: Int, val y: Int, val w: Int, val h: Int) {
    val isEmpty get() = w <= 0 || h <= 0

    /** Potong ke batas gambar (w×h); hasil kosong bila di luar. */
    fun clamp(width: Int, height: Int): PixelRect {
        val x0 = x.coerceIn(0, width)
        val y0 = y.coerceIn(0, height)
        val x1 = (x + w).coerceIn(0, width)
        val y1 = (y + h).coerceIn(0, height)
        return PixelRect(x0, y0, max(0, x1 - x0), max(0, y1 - y0))
    }

    companion object {
        /** Dari dua titik seret (urutan bebas). */
        fun fromPoints(x1: Float, y1: Float, x2: Float, y2: Float) = PixelRect(
            floor(min(x1, x2)).toInt(), floor(min(y1, y2)).toInt(),
            ceil(abs(x2 - x1)).toInt(), ceil(abs(y2 - y1)).toInt(),
        )
    }
}

/**
 * Penyuntingan skrinsut di galeri (port `ImageEdit.cs` Windows) atas piksel ARGB `IntArray` (format
 * `Bitmap.getPixels`). Area disamarkan diisi warna padat — bukan blur/pikselasi yang kadang masih bisa ditebak.
 * Logika murni agar bisa diuji di JVM.
 */
object ShotEdit {
    const val REDACT_COLOR: Int = 0xFF2A2A2A.toInt()

    /** Tutup setiap area dengan warna padat. Mengubah [px] di tempat. */
    fun redact(px: IntArray, w: Int, h: Int, areas: List<PixelRect>, color: Int = REDACT_COLOR) {
        require(px.size >= w * h) { "ukuran piksel tidak cocok" }
        for (raw in areas) {
            val a = raw.clamp(w, h)
            if (a.isEmpty) continue
            for (y in a.y until a.y + a.h) px.fill(color, y * w + a.x, y * w + a.x + a.w)
        }
    }

    /** Potong ke [area] (dibatasi ke gambar). Area kosong/utuh = gambar asli. */
    fun crop(px: IntArray, w: Int, h: Int, area: PixelRect): Triple<IntArray, Int, Int> {
        val a = area.clamp(w, h)
        if (a.isEmpty || (a.x == 0 && a.y == 0 && a.w == w && a.h == h)) return Triple(px, w, h)
        val out = IntArray(a.w * a.h)
        for (y in 0 until a.h) System.arraycopy(px, (a.y + y) * w + a.x, out, y * a.w, a.w)
        return Triple(out, a.w, a.h)
    }

    /** Metadata salinan hasil suntingan: catatan diberi penanda, teks terminal hanya dipertahankan bila diminta. */
    fun editedCopy(src: ShotMeta, sourceId: String, w: Int, h: Int, redacted: Int, cropped: Boolean, keepText: Boolean, now: String): ShotMeta {
        val what = listOfNotNull(if (redacted > 0) "$redacted area disamarkan" else null, if (cropped) "dipotong" else null).joinToString(" + ")
        return ShotMeta(
            v = 1u, time = now, menu = src.menu, source = src.source, server = src.server, tab = src.tab,
            note = if (src.note.isNullOrBlank()) "($what)" else "${src.note} ($what)",
            width = w.toUInt(), height = h.toUInt(), text = if (keepText) src.text else null,
            origin = sourceId, redacted = src.redacted || redacted > 0, agent = null,
        )
    }
}
