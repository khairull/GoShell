package id.my.elkhair.goshell.shots

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import uniffi.goshell_core.ShotMeta
import uniffi.goshell_core.Vault
import java.io.ByteArrayOutputStream
import java.io.File
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/** Satu skrinsut di galeri. */
data class ShotEntry(val file: File, val meta: ShotMeta) {
    val id: String get() = Screenshots.id(file)
}

/**
 * Penyimpanan skrinsut terenkripsi (docs/RENCANA-SKRINSUT.md §3.3, format `.gsshot` di core `shot.rs`):
 * `<filesDir>/screenshots/yyyy-MM/yyyyMMdd-HHmmss[-n].gsshot`. Kunci = `recording_key` vault. Ekspor PNG dan laporan
 * ditulis ke `cache/export` (tidak terenkripsi, hanya atas tindakan pengguna) lalu dibagikan lewat share sheet.
 */
class Screenshots(private val context: Context) {
    val dir = File(context.filesDir, "screenshots")
    private val exportDir get() = File(context.cacheDir, "export")

    /** Pemilih menu galeri butuh daftar baru setelah ada perubahan. */
    val revision = kotlinx.coroutines.flow.MutableStateFlow(0)

    fun newPath(time: OffsetDateTime): File {
        val sub = File(dir, time.format(MONTH))
        val stamp = time.format(STAMP)
        var f = File(sub, "$stamp$EXT")
        var i = 2
        while (f.exists()) f = File(sub, "$stamp-${i++}$EXT")
        return f
    }

    /** Enkode PNG lalu simpan terenkripsi. Panggil di thread latar. */
    fun save(vault: Vault, meta: ShotMeta, bitmap: Bitmap): File {
        val png = ByteArrayOutputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it); it.toByteArray() }
        val time = runCatching { OffsetDateTime.parse(meta.time) }.getOrDefault(OffsetDateTime.now())
        val f = newPath(time)
        vault.shotWrite(f.absolutePath, meta.copy(width = bitmap.width.toUInt(), height = bitmap.height.toUInt()), png)
        revision.value++
        return f
    }

    fun list(): List<File> =
        dir.walkTopDown().filter { it.isFile && it.name.endsWith(EXT) }.sortedByDescending { it.name }.toList()

    /** Daftar + metadata (berkas yang tidak terbuka dengan vault ini dilewati). */
    fun entries(vault: Vault): List<ShotEntry> =
        list().mapNotNull { f -> runCatching { ShotEntry(f, vault.shotReadMeta(f.absolutePath)) }.getOrNull() }
            .sortedByDescending { it.meta.time }

    fun decode(png: ByteArray, maxSide: Int = 0): Bitmap? {
        if (maxSide <= 0) return BitmapFactory.decodeByteArray(png, 0, png.size)
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(png, 0, png.size, o)
        var s = 1
        while (o.outWidth / (s * 2) >= maxSide || o.outHeight / (s * 2) >= maxSide) s *= 2
        return BitmapFactory.decodeByteArray(png, 0, png.size, BitmapFactory.Options().apply { inSampleSize = s })
    }

    fun delete(f: File): Boolean = f.delete().also { if (it) { revision.value++; f.parentFile?.takeIf { p -> p.list()?.isEmpty() == true }?.delete() } }

    /**
     * Pemeliharaan: hapus yang lebih tua dari [days] hari (0 = tidak pernah), lalu yang terlama sampai total ≤ [maxMb]
     * (0 = tanpa batas). Mengembalikan jumlah berkas terhapus.
     */
    fun cleanup(days: Int, maxMb: Int, nowMs: Long = System.currentTimeMillis()): Int {
        val files = list().map { Triple(it, it.length(), it.lastModified()) }
        val gone = expired(files.map { Triple(it.first.absolutePath, it.second, it.third) }, days, maxMb.toLong() * 1024 * 1024, nowMs)
        var n = 0
        gone.forEach { if (File(it).delete()) n++ }
        if (n > 0) revision.value++
        return n
    }

    /** Ekspor PNG tidak terenkripsi ke cache/export/skrinsut untuk dibagikan. */
    fun exportPng(vault: Vault, entry: ShotEntry): File {
        val d = vault.shotRead(entry.file.absolutePath)
        val out = File(exportDir, "skrinsut").apply { deleteRecursively(); mkdirs() }
        return File(out, exportName(entry.id, d.meta) + ".png").apply { writeBytes(d.png) }
    }

    /** Buat folder laporan sederhana (gambar/, bahan.md, laporan.md, laporan.html) lalu zip untuk dibagikan. */
    fun buildReport(vault: Vault, entries: List<ShotEntry>, title: String, kind: ReportKind, note: String?): File {
        val now = OffsetDateTime.now()
        val name = ReportBuilder.folderName(now.toLocalDate(), title)
        val root = File(exportDir, "laporan").apply { deleteRecursively(); mkdirs() }
        val folder = File(root, name).apply { mkdirs() }
        val items = entries.sortedBy { it.meta.time }.mapIndexed { i, e ->
            val d = vault.shotRead(e.file.absolutePath)
            val rel = ReportBuilder.imageFile(i, e.id)
            File(folder, rel).apply { parentFile?.mkdirs(); writeBytes(d.png) }
            ReportItem(e.id, rel, d.meta)
        }
        File(folder, ReportBuilder.MATERIALS_FILE).writeText(ReportBuilder.materials(title, kind, note, items))
        File(folder, "laporan.md").writeText(ReportBuilder.simpleMarkdown(title, kind, note, now, items))
        File(folder, "laporan.html").writeText(ReportBuilder.simpleHtml(title, kind, note, now, items))
        val zip = File(root, "$name.zip")
        ZipOutputStream(zip.outputStream().buffered()).use { z ->
            folder.walkTopDown().filter { it.isFile }.forEach { f ->
                z.putNextEntry(ZipEntry("$name/" + f.relativeTo(folder).invariantSeparatorsPath))
                f.inputStream().use { it.copyTo(z) }
                z.closeEntry()
            }
        }
        return zip
    }

    companion object {
        const val EXT = ".gsshot"
        private val MONTH = DateTimeFormatter.ofPattern("yyyy-MM")
        private val STAMP = DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss")
        /** ISO-8601 dengan detik & milidetik selalu ada (dibaca .NET `DateTimeOffset`). */
        val ISO: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss.SSSXXX")

        fun nowIso(): String = OffsetDateTime.now().format(ISO)

        /** Id skrinsut = nama berkas tanpa ekstensi. */
        fun id(f: File) = f.name.removeSuffix(EXT)

        /** Berkas yang harus dihapus pemeliharaan (path, ukuran, waktu ubah ms) — sama dengan `ShotFile.Expired` Windows. */
        fun expired(files: List<Triple<String, Long, Long>>, days: Int, maxBytes: Long, nowMs: Long): List<String> {
            val rest = files.sortedBy { it.third }.toMutableList()
            val gone = mutableListOf<String>()
            if (days > 0) {
                val cutoff = nowMs - days * 86_400_000L
                rest.filter { it.third < cutoff }.forEach { gone += it.first; rest.remove(it) }
            }
            if (maxBytes > 0) {
                var total = rest.sumOf { it.second }
                for (f in rest) {
                    if (total <= maxBytes) break
                    total -= f.second
                    gone += f.first
                }
            }
            return gone
        }

        /** Nama aman untuk berkas ekspor, mis. "20261214-101500_Terminal_web-01". */
        fun exportName(id: String, m: ShotMeta): String {
            val s = listOf(id, m.menu, m.server).filter { !it.isNullOrBlank() }.joinToString("_")
            return s.map { if (it.isLetterOrDigit() || it == '-' || it == '_' || it == '.') it else '_' }.joinToString("").trim('_', '.')
        }
    }
}
