package id.my.elkhair.goshell.shots

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.goshell_core.ShotMeta
import java.time.LocalDate
import java.time.OffsetDateTime

/** Logika skrinsut tanpa Android: laporan (port ReportBuilderTests Windows), samarkan/potong, penyaring, pembersihan. */
class ShotsLogicTest {
    private fun meta(time: String, menu: String, source: String, server: String? = null, note: String? = null, text: String? = null) = ShotMeta(
        v = 1u, time = time, menu = menu, source = source, server = server, tab = null, note = note,
        width = 10u, height = 10u, text = text, origin = null, redacted = false, agent = null,
    )

    private val t = OffsetDateTime.parse("2026-12-14T10:15:00+08:00")
    private fun items() = listOf(
        ReportItem("20261214-101500", ReportBuilder.imageFile(0, "20261214-101500"),
            meta("2026-12-14T10:15:00.000+08:00", "Terminal", "terminal", "web-01", "sebelum <restart>", "\$ systemctl status nginx\n```active```")),
        ReportItem("20261214-102000", ReportBuilder.imageFile(1, "20261214-102000"),
            meta("2026-12-14T10:20:00.1234567+08:00", "Database", "tampilan")),
    )

    @Test fun `laporan nama folder dan berkas gambar aman`() {
        assertEquals("insiden-nginx-web-01-502", ReportBuilder.slug("Insiden Nginx web-01: 502!"))
        assertEquals("laporan", ReportBuilder.slug("  ??? "))
        assertEquals(50, ReportBuilder.slug("a".repeat(80)).length)
        assertEquals("2026-12-14-ganti-ssl", ReportBuilder.folderName(LocalDate.of(2026, 12, 14), "Ganti SSL"))
        assertEquals("gambar/01-x.png", ReportBuilder.imageFile(0, "x"))
        assertEquals("gambar/12-y.png", ReportBuilder.imageFile(11, "y"))
    }

    @Test fun `laporan bahan memuat metadata dan pagar aman`() {
        val bahan = ReportBuilder.materials("Insiden web", ReportKind.INSIDEN, "tiket #12", items())
        assertTrue(bahan.contains("gambar/01-20261214-101500.png") && bahan.contains("Server: web-01") && bahan.contains("tiket #12"))
        assertTrue("teks berisi ``` memakai pagar ~~~~", bahan.contains("~~~~\n\$ systemctl status nginx"))
    }

    @Test fun `laporan sederhana html di-escape dan gambar relatif`() {
        val html = ReportBuilder.simpleHtml("Uji <b>", ReportKind.PEKERJAAN, "catatan & lain", t, items())
        assertTrue(html.contains("<title>Uji &lt;b&gt;</title>") && html.contains("catatan &amp; lain") && html.contains("sebelum &lt;restart&gt;"))
        assertTrue(html.contains("src=\"gambar/01-20261214-101500.png\"") && html.contains("<pre>\$ systemctl status nginx"))
        val md = ReportBuilder.simpleMarkdown("Uji", ReportKind.PERUBAHAN, null, t, items())
        assertTrue(md, md.contains("![Gambar 2 — Database · 2026-12-14 10:20:00](gambar/02-20261214-102000.png)"))
    }

    @Test fun `samarkan mengisi warna padat dan potong menyalin area`() {
        val w = 4
        val h = 3
        val px = IntArray(w * h) { it }
        ShotEdit.redact(px, w, h, listOf(PixelRect(1, 1, 2, 5), PixelRect(10, 10, 2, 2)))
        val c = ShotEdit.REDACT_COLOR
        assertEquals(listOf(0, 1, 2, 3, 4, c, c, 7, 8, c, c, 11), px.toList())
        val (out, ow, oh) = ShotEdit.crop(px, w, h, PixelRect(1, 0, 2, 2))
        assertEquals(2, ow); assertEquals(2, oh)
        assertEquals(listOf(1, 2, c, c), out.toList())
        val (same, sw, _) = ShotEdit.crop(px, w, h, PixelRect(0, 0, 0, 0))
        assertTrue(same === px && sw == w)
        assertEquals(PixelRect(1, 2, 4, 3), PixelRect.fromPoints(5f, 5f, 1.2f, 2.5f))
        val copy = ShotEdit.editedCopy(items()[0].meta, "asal-1", 2, 2, 2, true, keepText = false, now = "2026-12-14T11:00:00.000+08:00")
        assertEquals("sebelum <restart> (2 area disamarkan + dipotong)", copy.note)
        assertTrue(copy.redacted); assertEquals(null, copy.text); assertEquals("asal-1", copy.origin)
    }

    @Test fun `penyaring rahasia teks terminal`() {
        val s = SecretRedact.apply(
            "export DB_PASSWORD=hunter2\nmysql -u root -pRahasia123 app\ncurl -H 'Authorization: Bearer abcdef123456' https://u:p@x.id/?token=zzz\n" +
                "ghp_abcdefghijklmnopqrstuvwxyz0123456789\nroot:\$6\$salt\$hash:19000\n--password s3cret\n" +
                "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaA\n-----END OPENSSH PRIVATE KEY-----\nls -la",
        )
        listOf("hunter2", "Rahasia123", "abcdef123456", "u:p@", "zzz", "ghp_abc", "\$6\$salt", "s3cret", "b3BlbnNzaA").forEach {
            assertFalse("$it harus disamarkan:\n$s", s.contains(it))
        }
        assertTrue(s.contains("DB_PASSWORD=***") && s.contains("ls -la") && s.contains("[disamarkan GoShell]"))
    }

    @Test fun `pembersihan umur lalu batas ukuran`() {
        val day = 86_400_000L
        val now = 100 * day
        val files = listOf(Triple("tua", 10L, now - 95 * day), Triple("a", 40L, now - 3 * day), Triple("b", 40L, now - 2 * day), Triple("c", 40L, now - day))
        assertEquals(listOf("tua", "a"), Screenshots.expired(files, 90, 80, now))
        assertEquals(emptyList<String>(), Screenshots.expired(files, 0, 0, now))
        assertEquals("20261214-101500_Terminal_web-01", Screenshots.exportName("20261214-101500", items()[0].meta))
    }
}
