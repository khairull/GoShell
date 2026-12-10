package id.my.elkhair.goshell.core

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * Satu entri Kamus CLI / shortcut interaktif terminal (port dari `CliDictionary.cs` Windows).
 * - Jika [isShortcut] == true, [keystrokeSequence] adalah urutan byte mentah yang dikirim langsung ke shell/editor.
 * - Jika [isShortcut] == false, [code] adalah perintah shell yang ditempel (tanpa Enter) atau dijalankan.
 */
data class CliEntry(
    val id: String,
    val category: String,
    val code: String,
    val title: String,
    val description: String,
    val isShortcut: Boolean = false,
    val keystrokeSequence: String? = null,
    val isCaution: Boolean = false,
    val isCustom: Boolean = false,
)

/** Konversi notasi shortcut teks (mis. `Ctrl+C`, `Alt+6`, `Shift+Tab`, `^X`, `Esc :wq Enter`) menjadi urutan byte terminal. */
object KeySequence {
    private val NAMED = mapOf(
        "esc" to "\u001b", "escape" to "\u001b",
        "enter" to "\r", "return" to "\r", "cr" to "\r",
        "tab" to "\t",
        "space" to " ", "spc" to " ",
        "backspace" to "\u007f", "bs" to "\u007f",
        "delete" to "\u001b[3~", "del" to "\u001b[3~",
        "insert" to "\u001b[2~", "ins" to "\u001b[2~",
        "up" to "\u001b[A", "down" to "\u001b[B", "right" to "\u001b[C", "left" to "\u001b[D",
        "home" to "\u001b[H", "end" to "\u001b[F",
        "pgup" to "\u001b[5~", "pageup" to "\u001b[5~",
        "pgdn" to "\u001b[6~", "pagedown" to "\u001b[6~",
        "f1" to "\u001bOP", "f2" to "\u001bOQ", "f3" to "\u001bOR", "f4" to "\u001bOS",
        "f5" to "\u001b[15~", "f6" to "\u001b[17~", "f7" to "\u001b[18~", "f8" to "\u001b[19~",
        "f9" to "\u001b[20~", "f10" to "\u001b[21~", "f11" to "\u001b[23~", "f12" to "\u001b[24~",
    )

    private val CURSOR = mapOf(
        "up" to 'A', "down" to 'B', "right" to 'C', "left" to 'D', "home" to 'H', "end" to 'F',
    )

    /** Kembalikan Pair(sequence, null) bila valid, atau Pair(null, errorMessage) bila tidak valid. */
    fun tryParse(text: String?): Pair<String?, String?> {
        val parts = (text ?: "").split(' ', ',').filter { it.isNotEmpty() }
        if (parts.isEmpty()) return null to "Shortcut masih kosong"
        val sb = StringBuilder()
        for (part in parts) {
            val (one, err) = tryParseOne(part)
            if (one == null) return null to err
            sb.append(one)
        }
        return sb.toString() to null
    }

    private fun tryParseOne(part: String): Pair<String?, String?> {
        val tokens = mutableListOf<String>()
        var rest = part
        while (true) {
            val i = rest.indexOfAny(charArrayOf('+', '-'), startIndex = 1)
            if (i <= 0 || i == rest.length - 1) {
                tokens += rest
                break
            }
            tokens += rest.substring(0, i)
            rest = rest.substring(i + 1)
        }
        var ctrl = false
        var alt = false
        var shift = false
        for (m in tokens.dropLast(1)) {
            when (m.lowercase()) {
                "ctrl", "control", "ctl" -> ctrl = true
                "alt", "meta", "option", "opt" -> alt = true
                "shift" -> shift = true
                else -> return part to null
            }
        }
        var key = tokens.last()
        if (tokens.size == 1 && key.length == 2 && key[0] == '^') {
            ctrl = true
            key = key.substring(1)
        }
        val keyLow = key.lowercase()
        if (!ctrl && !alt && !shift) {
            return (NAMED[keyLow] ?: key) to null
        }

        CURSOR[keyLow]?.let { fin ->
            val mod = 1 + (if (shift) 1 else 0) + (if (alt) 2 else 0) + (if (ctrl) 4 else 0)
            return "\u001b[1;${mod}$fin" to null
        }
        if (keyLow == "tab" && shift && !ctrl) {
            return ((if (alt) "\u001b" else "") + "\u001b[Z") to null
        }

        val core: String = when {
            key.length > 1 && NAMED.containsKey(keyLow) -> when {
                ctrl && keyLow == "space" -> "\u0000"
                ctrl || shift -> return null to "Kombinasi $part tidak didukung terminal"
                else -> NAMED[keyLow]!!
            }
            key.length == 1 -> {
                val c = key[0]
                if (ctrl) {
                    val u = c.uppercaseChar()
                    when {
                        u in 'A'..'Z' -> ((u.code - 'A'.code + 1).toChar()).toString()
                        c == '@' || c == '2' || c == ' ' -> "\u0000"
                        c == '[' || c == '3' -> "\u001b"
                        c == '\\' || c == '4' -> "\u001c"
                        c == ']' || c == '5' -> "\u001d"
                        c == '^' || c == '6' -> "\u001e"
                        c == '_' || c == '-' || c == '7' || c == '/' -> "\u001f"
                        c == '?' || c == '8' -> "\u007f"
                        else -> return null to "Ctrl+$c tidak punya kode terminal"
                    }
                } else {
                    if (shift) c.uppercaseChar().toString() else c.toString()
                }
            }
            else -> return null to "Tombol \"$key\" tidak dikenal"
        }
        return ((if (alt) "\u001b" else "") + core) to null
    }
}

object CliDictionary {
    val CATEGORIES: List<Pair<String, String>> = listOf(
        "all" to "Semua",
        "Nano" to "Nano",
        "Vim" to "Vim",
        "Bash" to "Terminal",
        "Ubuntu" to "Ubuntu/Root",
        "Service" to "Service/Log",
        "Jaringan" to "Jaringan",
        "Docker" to "Docker",
        "Keamanan" to "CSIRT",
        "Kustom" to "Kustom",
    )

    private fun s(id: String, cat: String, code: String, title: String, desc: String, seq: String, caution: Boolean = false) =
        CliEntry(id, cat, code, title, desc, isShortcut = true, keystrokeSequence = seq, isCaution = caution)

    private fun c(id: String, cat: String, code: String, title: String, desc: String, caution: Boolean = false) =
        CliEntry(id, cat, code, title, desc, isShortcut = false, isCaution = caution)

    val BUILT_IN: List<CliEntry> = listOf(
        // Nano
        s("nano-save", "Nano", "Ctrl+O", "Simpan file (Write Out)", "Simpan perubahan tanpa keluar dari Nano.", "\u000f"),
        s("nano-exit", "Nano", "Ctrl+X", "Keluar dari Nano", "Tutup Nano (tanya Y/N bila ada perubahan).", "\u0018"),
        s("nano-cut", "Nano", "Ctrl+K", "Cut 1 baris", "Potong baris saat ini ke buffer.", "\u000b"),
        s("nano-paste", "Nano", "Ctrl+U", "Paste baris", "Tempel baris hasil Ctrl+K atau Alt+6.", "\u0015"),
        s("nano-copy", "Nano", "Alt+6", "Copy 1 baris", "Salin baris saat ini tanpa menghapus.", "\u001b6"),
        s("nano-search", "Nano", "Ctrl+W", "Cari teks", "Cari kata di dalam file.", "\u0017"),
        s("nano-replace", "Nano", "Ctrl+\\", "Cari & Ganti", "Cari lalu ganti teks di Nano.", "\u001c"),
        s("nano-undo", "Nano", "Alt+U", "Undo", "Batalkan perubahan terakhir di Nano.", "\u001bu"),
        // Vim
        s("vim-normal", "Vim", "Esc", "Normal Mode", "Keluar dari mode ketik/visual.", "\u001b"),
        s("vim-save", "Vim", ":w", "Simpan file", "Simpan tanpa keluar dari Vim.", "\u001b:w\r"),
        s("vim-wq", "Vim", ":wq", "Simpan & keluar", "Simpan perubahan lalu tutup Vim.", "\u001b:wq\r"),
        s("vim-qbang", "Vim", ":q!", "Keluar tanpa simpan", "Buang perubahan dan keluar paksa.", "\u001b:q!\r", caution = true),
        s("vim-sudow", "Vim", ":w !sudo tee %", "Simpan pakai sudo", "Simpan file readonly saat lupa buka pakai sudo.", "\u001b:w !sudo tee %\r"),
        s("vim-dd", "Vim", "dd", "Cut 1 baris", "Hapus & salin 1 baris penuh.", "\u001bdd"),
        s("vim-paste", "Vim", ":set paste", "Mode tempel rapi", "Matikan auto-indent sebelum paste kode.", "\u001b:set paste\r"),
        // Bash / Terminal
        s("bash-ctrlc", "Bash", "Ctrl+C", "Batalkan proses (SIGINT)", "Hentikan proses berjalan atau batalkan baris.", "\u0003"),
        s("bash-ctrll", "Bash", "Ctrl+L", "Bersihkan layar", "Bersihkan tampilan tanpa menghapus baris ketikan.", "\u000c"),
        s("bash-ctrlr", "Bash", "Ctrl+R", "Cari riwayat mundur", "Cari perintah sebelumnya dari history.", "\u0012"),
        s("bash-ctrla", "Bash", "Ctrl+A", "Kursor ke awal baris", "Lompat cepat ke awal baris (mis. tambah sudo).", "\u0001"),
        s("bash-ctrle", "Bash", "Ctrl+E", "Kursor ke akhir baris", "Lompat cepat ke ujung kanan baris.", "\u0005"),
        s("bash-ctrlu", "Bash", "Ctrl+U", "Hapus kiri kursor", "Potong teks dari kursor ke awal baris.", "\u0015"),
        // Ubuntu & Root
        c("ub-su", "Ubuntu", "sudo -i", "Masuk shell root", "Buka sesi shell root penuh."),
        c("ub-apt", "Ubuntu", "sudo apt update && sudo apt upgrade -y", "Update & upgrade APT", "Perbarui indeks dan paket Ubuntu/Debian."),
        c("ub-df", "Ubuntu", "df -hT", "Cek pemakaian disk", "Tampilkan kapasitas partisi lengkap dengan tipe FS."),
        c("ub-free", "Ubuntu", "free -h", "Cek memori & swap", "Tampilkan penggunaan RAM dan swap."),
        // Service & Log
        c("svc-st", "Service", "systemctl status ", "Status service", "Cek status service systemd (lengkapi nama service)."),
        c("svc-log", "Service", "journalctl -xeu ", "Log service terbaru", "Lihat log terbaru sebuah unit systemd."),
        c("svc-fail", "Service", "systemctl --failed", "Daftar service gagal", "Tampilkan semua unit systemd yang gagal."),
        // Jaringan
        c("net-ss", "Jaringan", "ss -tulpn", "Port & proses aktif", "Daftar semua port TCP/UDP yang sedang listen beserta PID."),
        c("net-ip", "Jaringan", "ip -br a", "Daftar IP ringkas", "Tampilkan seluruh interface dan alamat IP secara ringkas."),
        c("net-ufw", "Jaringan", "sudo ufw status verbose", "Status firewall UFW", "Lihat aturan firewall UFW aktif."),
        // Docker
        c("dk-ps", "Docker", "docker ps --format 'table {{.Names}}\\t{{.Status}}\\t{{.Ports}}'", "Daftar container ringkas", "Tampilkan container aktif secara rapi."),
        c("dk-logs", "Docker", "docker logs -f --tail 100 ", "Ikuti log container", "Tampilkan 100 baris log terakhir secara live."),
        // Keamanan / CSIRT
        c("sec-last", "Keamanan", "last -n 20", "Riwayat login terakhir", "Cek 20 login SSH/lokal terakhir."),
        c("sec-auth", "Keamanan", "sudo tail -n 50 /var/log/auth.log", "Log autentikasi SSH", "Periksa upaya login berhasil/gagal terbaru."),
        c("sec-cron", "Keamanan", "crontab -l; ls -la /etc/cron*", "Audit cron job", "Periksa seluruh jadwal cron user & sistem."),
        c("sec-ps", "Keamanan", "ps aux --sort=-%cpu | head -n 20", "Top 20 proses CPU", "Deteksi proses mencurigakan pemakan CPU tinggi."),
    )

    private const val PREF_KEY = "cli_custom_v1"

    fun loadCustom(context: Context): List<CliEntry> {
        val raw = context.getSharedPreferences("ui", Context.MODE_PRIVATE).getString(PREF_KEY, null) ?: return emptyList()
        return runCatching {
            val arr = JSONArray(raw)
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    val isShort = o.optBoolean("isShortcut", false)
                    val code = o.optString("code", "")
                    var seq = o.optString("seq", "").ifEmpty { null }
                    if (isShort && seq == null) seq = KeySequence.tryParse(code).first
                    add(
                        CliEntry(
                            id = o.optString("id", "cust:${UUID.randomUUID().toString().take(8)}"),
                            category = o.optString("category", "Kustom").ifBlank { "Kustom" },
                            code = code,
                            title = o.optString("title", code),
                            description = o.optString("description", ""),
                            isShortcut = isShort,
                            keystrokeSequence = seq,
                            isCustom = true,
                        )
                    )
                }
            }
        }.getOrDefault(emptyList())
    }

    fun saveCustom(context: Context, list: List<CliEntry>) {
        val arr = JSONArray()
        list.forEach { e ->
            arr.put(
                JSONObject()
                    .put("id", e.id)
                    .put("category", e.category)
                    .put("code", e.code)
                    .put("title", e.title)
                    .put("description", e.description)
                    .put("isShortcut", e.isShortcut)
                    .put("seq", e.keystrokeSequence ?: "")
            )
        }
        context.getSharedPreferences("ui", Context.MODE_PRIVATE).edit().putString(PREF_KEY, arr.toString()).apply()
    }

    fun addCustom(context: Context, title: String, code: String, description: String, isShortcut: Boolean): Pair<List<CliEntry>?, String?> {
        val seq = if (isShortcut) {
            val (parsed, err) = KeySequence.tryParse(code)
            if (parsed == null) return null to (err ?: "Shortcut tidak valid")
            parsed
        } else null
        val entry = CliEntry(
            id = "cust:${UUID.randomUUID().toString().take(8)}",
            category = "Kustom",
            code = code.trim(),
            title = title.trim().ifBlank { code.trim() },
            description = description.trim(),
            isShortcut = isShortcut,
            keystrokeSequence = seq,
            isCustom = true,
        )
        val updated = listOf(entry) + loadCustom(context)
        saveCustom(context, updated)
        return updated to null
    }

    fun removeCustom(context: Context, id: String): List<CliEntry> {
        val updated = loadCustom(context).filterNot { it.id == id }
        saveCustom(context, updated)
        return updated
    }
}
