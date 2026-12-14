package id.my.elkhair.goshell.terminal

/** Keputusan pengaman auto-isi sudo setelah menerima output server. */
enum class SudoVerdict {
    /** Tidak ada yang perlu dilakukan. */
    NONE,
    /** Prompt sudo asli server ini: isi password tanpa bertanya. */
    FILL,
    /** Prompt sudo, tetapi asalnya tidak bisa dipastikan: tanya pengguna dulu. */
    CONFIRM,
    /** Prompt sudo untuk user lain: jangan isi (beri tahu pengguna). */
    OTHER_USER,
}

/**
 * Logika pengaman auto-isi password sudo tanpa ketergantungan UI (port dari `SudoGuard.cs` Windows).
 *
 * Aturan utama:
 * 1. Siaga (15 detik) hanya karena perintah yang DIEKSEKUSI pengguna berisi `sudo` (ketikan/riwayat/tempel/snippet/broadcast),
 *    bukan karena teks "sudo" di output server.
 * 2. Prompt harus berupa prompt sudo yang menjadi teks TERAKHIR di layar (belum diikuti baris baru),
 *    dan hanya boleh didahului gema perintah itu sendiri — teks prompt dari `cat`/log tidak diisi.
 * 3. Diisi diam-diam hanya bila perintah dijalankan dari prompt ASLI server ini (`user@host` yang dipelajari saat Enter pertama),
 *    prompt menyebut username host ini, dan sesi ini belum pernah menjalankan `ssh`/`telnet`/`mosh` bersarang.
 * 4. Tepat sebelum password dikirim (otomatis maupun lewat konfirmasi), [promptStillWaiting] harus masih true.
 */
class SudoGuard(
    username: String?,
    private val nowMs: () -> Long = { System.currentTimeMillis() },
) {
    private val username: String = username ?: ""
    private val inputLine = StringBuilder()
    private val outTail = StringBuilder()    // output sejak Enter terakhir
    private val screenTail = StringBuilder() // output terakhir (perkiraan isi layar)
    private var esc = 0                      // 0 normal, 1 setelah ESC, 2 di dalam CSI/SS3
    private var edited = false               // baris ini memakai panah/riwayat: ketikan tidak utuh
    private var armedUntilMs = Long.MIN_VALUE
    private var promptAtMs = Long.MIN_VALUE
    private var lastFillMs = Long.MIN_VALUE
    private var done = false
    private var awaiting = false
    private var command = ""
    private var atHome = false

    /** Host prompt asli (bagian "host" dari `user@host`) yang dipelajari dari Enter pertama. */
    var homeHost: String? = null
        private set

    /** Sesi ini pernah menjalankan `ssh`/`telnet`/`mosh`: prompt sesudahnya bisa milik server lain. */
    var nested: Boolean = false
        private set

    /** Alasan konfirmasi terakhir (untuk ditampilkan ke pengguna). */
    var reason: String = ""
        private set

    /** Username di prompt sudo terakhir yang ditolak ([SudoVerdict.OTHER_USER]). */
    var promptUser: String = ""
        private set

    val awaitingConfirm: Boolean
        get() = awaiting && !done && (nowMs() - promptAtMs) <= CONFIRM_TIMEOUT_MS

    /** Catat ketikan pengguna (atau tempel/snippet/broadcast) sebelum dikirim ke server. */
    fun onInput(input: String, screenLine: String? = null) {
        for (ch in input) {
            // Urutan escape (panah, Home/End, dsb.) bukan teks perintah; isi baris diambil dari layar
            if (esc == 1) {
                esc = if (ch == '[' || ch == 'O') 2 else 0
                continue
            }
            if (esc == 2) {
                if (ch in '@'..'~') esc = 0
                continue
            }
            if (ch == '\u001b') {
                esc = 1
                edited = true
                continue
            }
            when {
                ch == '\r' || ch == '\n' -> onEnter(screenLine)
                ch == '\u0003' || ch == '\u0015' -> { // Ctrl+C / Ctrl+U
                    inputLine.setLength(0)
                    edited = false
                    reset()
                }
                ch == '\u007f' || ch == '\b' -> {
                    if (inputLine.isNotEmpty()) inputLine.setLength(inputLine.length - 1)
                }
                !ch.isISOControl() && inputLine.length < 512 -> inputLine.append(ch)
            }
        }
    }

    private fun onEnter(screenLine: String?) {
        val typed = inputLine.toString().trim()
        inputLine.setLength(0)
        val screen = (screenLine ?: lastScreenLine()).trim()
        learnHomePrompt(screen)
        reset()

        val fromScreen = commandFromScreen(screen)
        val typedSudo = SUDO_CMD_REGEX.containsMatchIn(typed)
        val cmd = if (typedSudo && !edited) typed else if (fromScreen.isNotEmpty()) fromScreen else typed
        edited = false

        if (NESTED_CMD_REGEX.containsMatchIn(typed) || NESTED_CMD_REGEX.containsMatchIn(screen)) {
            nested = true
        }
        if (!typedSudo && fromScreen.isEmpty()) return

        armedUntilMs = nowMs() + ARM_WINDOW_MS
        outTail.setLength(0)
        command = cmd
        atHome = isHomePrompt(screen)
    }

    private fun reset() {
        armedUntilMs = Long.MIN_VALUE
        done = false
        awaiting = false
    }

    /** Hentikan siaga untuk perintah ini (tidak akan mengisi lagi sampai Enter berikutnya). */
    fun disarm() {
        done = true
        awaiting = false
        armedUntilMs = Long.MIN_VALUE
    }

    /** Password sudah (akan) dikirim untuk perintah ini. */
    fun markFilled() {
        disarm()
        lastFillMs = nowMs()
    }

    /** Proses potongan output server; kembalikan keputusan pengaman. */
    fun onOutput(chunk: String): SudoVerdict {
        val clean = ANSI_STRIP.replace(chunk, "")
        if (clean.isEmpty()) return SudoVerdict.NONE
        screenTail.append(clean)
        if (screenTail.length > 2000) screenTail.delete(0, screenTail.length - 2000)

        val now = nowMs()
        if (now > armedUntilMs || done || awaiting) return SudoVerdict.NONE
        outTail.append(clean)
        if (outTail.length > 600) outTail.delete(0, outTail.length - 600)
        if (lastFillMs != Long.MIN_VALUE && (now - lastFillMs) < FILL_COOLDOWN_MS) return SudoVerdict.NONE

        val tail = outTail.toString()
        // Sudo menolak password → berhenti (cegah loop & lockout PAM)
        if (FAIL_REGEX.containsMatchIn(tail)) {
            disarm()
            return SudoVerdict.NONE
        }

        val segments = tail.split('\n')
        // Prompt harus teks TERAKHIR di layar: "[sudo] ...:\n" (sudah diikuti baris baru) adalah teks biasa
        val m = matchPrompt(cleanLine(segments.last())) ?: return SudoVerdict.NONE
        // Sebelum prompt hanya boleh ada gema perintah (atau potongan akhirnya bila gema terlambat datang)
        for (i in 0 until segments.size - 1) {
            val o = cleanLine(segments[i])
            if (o.isEmpty()) continue
            if (command.isEmpty() ||
                !(o.endsWith(command, ignoreCase = true) || command.endsWith(o, ignoreCase = true))
            ) {
                disarm()
                return SudoVerdict.NONE
            }
        }

        val user = extractUser(m)
        if (user.isNotEmpty() && !user.equals(username, ignoreCase = true)) {
            disarm()
            promptUser = user
            return SudoVerdict.OTHER_USER
        }

        // sudo-rs (Ubuntu 25.10+) tidak menyebut nama user; penanda "[sudo: authenticate]" sudah memastikan ini prompt sudo
        if (atHome && !nested && (user.isNotEmpty() || isSudoRs(m))) return SudoVerdict.FILL

        awaiting = true
        promptAtMs = now
        reason = when {
            homeHost == null -> "prompt shell tidak dikenali (tidak memuat user@host)"
            nested -> "sesi ini pernah menjalankan ssh/telnet ke server lain, jadi prompt bisa berasal dari server lain"
            !atHome -> "perintah tidak dijalankan dari prompt $username@$homeHost"
            else -> "prompt \"Password:\" tidak menyebut nama user (bisa milik program lain)"
        }
        return SudoVerdict.CONFIRM
    }

    /** Prompt sudo masih menunggu jawaban: teks terakhir di layar masih berupa prompt sudo. */
    fun promptStillWaiting(): Boolean {
        val t = screenTail.toString()
        val i = t.lastIndexOf('\n')
        return matchPrompt(cleanLine(if (i >= 0) t.substring(i + 1) else t)) != null
    }

    private fun lastScreenLine(): String {
        val t = screenTail.toString()
        val i = t.lastIndexOf('\n')
        return cleanLine(if (i >= 0) t.substring(i + 1) else t)
    }

    private fun learnHomePrompt(screen: String) {
        if (homeHost != null || username.isEmpty()) return
        for (m in USER_AT_HOST_REGEX.findAll(screen)) {
            if (m.range.first > 60) break
            if (m.groupValues[1].equals(username, ignoreCase = true)) {
                homeHost = m.groupValues[2]
                return
            }
        }
    }

    private fun isHomePrompt(screen: String): Boolean {
        val hh = homeHost ?: return false
        if (username.isEmpty()) return false
        val token = "$username@$hh"
        val idx = screen.indexOf(token, ignoreCase = true)
        if (idx < 0 || idx > 60) return false
        val end = idx + token.length // harus batas prompt, bukan mis. "admin@web01x"
        if (end < screen.length && (screen[end].isLetterOrDigit() || screen[end] == '.' || screen[end] == '-' || screen[end] == '_')) {
            return false
        }
        val s = SUDO_IN_SCREEN_REGEX.find(screen)
        return s == null || idx < s.range.first
    }

    companion object {
        const val CONFIRM_TIMEOUT_MS = 60_000L
        private const val ARM_WINDOW_MS = 15_000L
        private const val FILL_COOLDOWN_MS = 3_000L

        private val ANSI_STRIP =
            Regex("""\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]""")
        private val SUDO_CMD_REGEX =
            Regex("""(?:^|[;&|]\s*)sudo\b""", RegexOption.IGNORE_CASE)
        private val SUDO_IN_SCREEN_REGEX =
            Regex("""(?:^|[\s;&|$#>\]])sudo\b""", RegexOption.IGNORE_CASE)
        private val NESTED_CMD_REGEX =
            Regex("""(?:^|[\s;&|$#>\]])(?:ssh|telnet|mosh|autossh|sshpass)(?:\s|$)""", RegexOption.IGNORE_CASE)
        private val USER_AT_HOST_REGEX =
            Regex("""([A-Za-z0-9._-]+)@([A-Za-z0-9._-]+)""")
        private val EXPLICIT_PROMPT_REGEX =
            Regex("""^\[sudo(:\s*authenticate)?\]\s*(?:password|kata\s+sandi|passwort|mot\s+de\s+passe)(?:\s+(?:for|untuk|für|de|pour)\s+([^:\s]+))?\s*:$""", RegexOption.IGNORE_CASE)
        private val GENERIC_PROMPT_REGEX =
            Regex("""^(?:password\s+for\s+([^:\s]+)|kata\s+sandi\s+untuk\s+([^:\s]+)|password)\s*:$""", RegexOption.IGNORE_CASE)
        private val FAIL_REGEX =
            Regex("""(Sorry,\s*try\s*again|incorrect\s*password|Maaf,\s*coba\s*lagi|authentication\s*failure|authentication\s*failed|incorrect\s*authentication)""", RegexOption.IGNORE_CASE)

        private fun matchPrompt(line: String): MatchResult? {
            if (line.isEmpty()) return null
            return EXPLICIT_PROMPT_REGEX.matchEntire(line) ?: GENERIC_PROMPT_REGEX.matchEntire(line)
        }

        /** Prompt eksplisit selalu diawali "[sudo"; grup 1-nya penanda sudo-rs, bukan nama user. */
        private fun isExplicit(m: MatchResult): Boolean = m.value.startsWith("[")

        /** "[sudo: authenticate] Password:" — sudo-rs, bawaan Ubuntu 25.10+/26.04. */
        private fun isSudoRs(m: MatchResult): Boolean = isExplicit(m) && m.groupValues[1].isNotEmpty()

        private fun extractUser(m: MatchResult): String {
            for (i in (if (isExplicit(m)) 2 else 1) until m.groupValues.size) {
                if (m.groupValues[i].isNotEmpty()) return m.groupValues[i]
            }
            return ""
        }

        private fun commandFromScreen(screen: String): String {
            val s = SUDO_IN_SCREEN_REGEX.find(screen) ?: return ""
            val start = s.range.first + if (screen[s.range.first] == 's' || screen[s.range.first] == 'S') 0 else 1
            return screen.substring(start).trim()
        }

        private fun cleanLine(l: String): String {
            var s = l
            val r = s.trimEnd(' ', '\t', '\r').lastIndexOf('\r')
            if (r >= 0) s = s.substring(r + 1)
            return s.trim(' ', '\t', '\r')
        }
    }
}
