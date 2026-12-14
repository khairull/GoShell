package id.my.elkhair.goshell.shots

import uniffi.goshell_core.ShotMeta
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter

enum class ReportKind(val label: String) {
    PEKERJAAN("Laporan pekerjaan"),
    INSIDEN("Laporan insiden"),
    PERUBAHAN("Laporan perubahan"),
    BEBAS("Laporan"),
}

/** Satu skrinsut di laporan: [file] relatif terhadap folder laporan (mis. "gambar/01-….png"). */
data class ReportItem(val id: String, val file: String, val meta: ShotMeta)

/**
 * Isi berkas "Laporan sederhana" dari skrinsut (port `ReportBuilder.cs` Windows, docs/RENCANA-SKRINSUT.md §4.3):
 * `bahan.md`, `laporan.md`, `laporan.html`. Android tidak punya Agen AI lokal, jadi hanya laporan tanpa AI.
 * Logika murni agar bisa diuji.
 */
object ReportBuilder {
    const val MATERIALS_FILE = "bahan.md"

    private val whenFmt = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss")
    private val createdFmt = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm")

    /** Potongan nama folder dari judul: huruf kecil, angka, tanda hubung; maks 50 karakter. */
    fun slug(title: String): String {
        val sb = StringBuilder()
        for (c in title.trim().lowercase()) {
            if (c in 'a'..'z' || c in '0'..'9') sb.append(c)
            else if (sb.isNotEmpty() && sb.last() != '-') sb.append('-')
        }
        var s = sb.toString().trim('-')
        if (s.length > 50) s = s.substring(0, 50).trimEnd('-')
        return s.ifEmpty { "laporan" }
    }

    fun folderName(date: java.time.LocalDate, title: String) = "$date-${slug(title)}"

    fun imageFile(index: Int, id: String) = "gambar/%02d-%s.png".format(index + 1, id)

    fun whenText(m: ShotMeta): String = runCatching { OffsetDateTime.parse(m.time).format(whenFmt) }.getOrDefault(m.time)

    private fun caption(i: Int, m: ShotMeta) =
        "Gambar ${i + 1} — " + listOf(m.menu, m.server, whenText(m)).filter { !it.isNullOrEmpty() }.joinToString(" · ")

    private fun fence(text: String) = if ("```" in text) "~~~~\n$text\n~~~~" else "```\n$text\n```"

    /** bahan.md: metadata, catatan, dan teks terminal setiap gambar (arsip). */
    fun materials(title: String, kind: ReportKind, note: String?, items: List<ReportItem>): String {
        val sb = StringBuilder("# Bahan laporan: $title\n\nJenis: ${kind.label}\nJumlah gambar: ${items.size}\n")
        if (!note.isNullOrBlank()) sb.append("\nCatatan pengguna:\n\n${note.trim()}\n")
        items.forEachIndexed { i, it ->
            val m = it.meta
            sb.append("\n## ${caption(i, m)}\n\n- Berkas: ${it.file}\n- Id skrinsut: ${it.id}\n- Waktu: ${whenText(m)}\n- Menu: ${m.menu}\n")
            sb.append("- Sumber: ${m.source}\n")
            if (!m.server.isNullOrEmpty()) sb.append("- Server: ${m.server}\n")
            if (!m.tab.isNullOrEmpty()) sb.append("- Tab: ${m.tab}\n")
            if (!m.note.isNullOrEmpty()) sb.append("- Catatan: ${m.note}\n")
            val t = m.text
            if (!t.isNullOrEmpty()) sb.append("\nTeks layar terminal (rahasia yang dikenali sudah disamarkan):\n\n").append(fence(t)).append('\n')
        }
        return sb.toString()
    }

    fun simpleMarkdown(title: String, kind: ReportKind, note: String?, created: OffsetDateTime, items: List<ReportItem>): String {
        val sb = StringBuilder("# $title\n\n${kind.label} · dibuat ${created.format(createdFmt)} dengan GoShell · ${items.size} gambar\n")
        if (!note.isNullOrBlank()) sb.append("\n${note.trim()}\n")
        items.forEachIndexed { i, it ->
            val m = it.meta
            sb.append("\n## ${caption(i, m)}\n\n")
            if (!m.note.isNullOrEmpty()) sb.append("${m.note}\n\n")
            sb.append("![${caption(i, m)}](${it.file})\n")
            val t = m.text
            if (!t.isNullOrEmpty()) sb.append('\n').append(fence(t)).append('\n')
        }
        return sb.toString()
    }

    fun html(s: String): String = buildString(s.length) {
        for (c in s) when (c) {
            '&' -> append("&amp;")
            '<' -> append("&lt;")
            '>' -> append("&gt;")
            '"' -> append("&quot;")
            '\'' -> append("&#39;")
            else -> append(c)
        }
    }

    fun simpleHtml(title: String, kind: ReportKind, note: String?, created: OffsetDateTime, items: List<ReportItem>): String {
        val sb = StringBuilder()
        sb.append("<!DOCTYPE html>\n<html lang=\"id\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n")
        sb.append("<title>${html(title)}</title>\n<style>\n")
        sb.append("body{font-family:Segoe UI,system-ui,sans-serif;max-width:1000px;margin:32px auto;padding:0 20px;color:#1f2933;line-height:1.55}\n")
        sb.append("h1{margin-bottom:4px}.meta{color:#52606d;font-size:14px}figure{margin:28px 0;border:1px solid #e4e7eb;border-radius:10px;padding:14px}\n")
        sb.append("figcaption{font-weight:600;margin-bottom:8px}img{max-width:100%;border-radius:6px;border:1px solid #e4e7eb}\n")
        sb.append("pre{background:#0d1117;color:#e6edf3;padding:12px;border-radius:6px;overflow:auto;font-size:12.5px}.note{color:#323f4b}\n")
        sb.append("</style></head><body>\n")
        sb.append("<h1>${html(title)}</h1>\n<p class=\"meta\">${html(kind.label)} · dibuat ${created.format(createdFmt)} dengan GoShell · ${items.size} gambar</p>\n")
        if (!note.isNullOrBlank()) sb.append("<p>${html(note.trim()).replace("\n", "<br>")}</p>\n")
        items.forEachIndexed { i, it ->
            val m = it.meta
            sb.append("<figure>\n<figcaption>${html(caption(i, m))}</figcaption>\n")
            if (!m.note.isNullOrEmpty()) sb.append("<p class=\"note\">${html(m.note!!)}</p>\n")
            sb.append("<img src=\"${html(it.file)}\" alt=\"${html(caption(i, m))}\">\n")
            val t = m.text
            if (!t.isNullOrEmpty()) sb.append("<pre>${html(t)}</pre>\n")
            sb.append("</figure>\n")
        }
        sb.append("</body></html>\n")
        return sb.toString()
    }
}
