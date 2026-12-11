package id.my.elkhair.goshell.terminal

import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalSession
import com.termux.terminal.TerminalSessionClient
import id.my.elkhair.goshell.core.Prefs
import id.my.elkhair.goshell.termview.TermSession
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.EnvVar
import uniffi.goshell_core.ShellListener
import uniffi.goshell_core.ShellOptions
import uniffi.goshell_core.ShellSession
import uniffi.goshell_core.SshTarget
import java.io.BufferedWriter
import java.io.File
import java.io.FileWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Satu tab terminal: [TerminalEmulator] Termux di sisi tampilan, [ShellSession] core Rust di sisi jaringan.
 *
 * Fitur v1.1.1:
 * - Tema warna terminal ([TerminalThemes])
 * - Pengaman auto-isi password `sudo` ([SudoGuard]: hanya siaga dari perintah user, anti prompt palsu/nested SSH,
 *   cek ulang 150 ms sebelum kirim, batas waktu konfirmasi 60 detik, audit `sudo.autofill` tanpa password)
 * - Rekaman sesi terminal dalam format asciicast v2 (`.cast`)
 * - Broadcast input ke semua tab terbuka (lewat callback [onBroadcastWrite])
 */
class SshTermSession(
    private val context: Context,
    val id: String,
    val label: String,
    private val target: SshTarget,
    initialTheme: String? = null,
    private val onSudoAudit: ((mode: String) -> Unit)? = null,
    private val env: List<EnvVar> = emptyList(),
) : TermSession() {

    sealed interface State {
        data object Waiting : State
        data object Connecting : State
        data object Open : State
        data class HostKeyUnknown(val err: CoreException.UnknownHostKey) : State
        data class Closed(val message: String) : State
    }

    private val _state = MutableStateFlow<State>(State.Waiting)
    val state: StateFlow<State> = _state

    /** `true` setelah tampilan memberi ukuran pertama (emulator siap) — saat itu shell boleh dibuka. */
    private val _ready = MutableStateFlow(false)
    val ready: StateFlow<Boolean> = _ready

    private val _theme = MutableStateFlow(TerminalThemes.resolve(initialTheme))
    val theme: StateFlow<TermTheme> = _theme

    /** Non-null saat prompt password `sudo` butuh konfirmasi pengguna (menyimpan alasan konfirmasi). */
    private val _sudoConfirmReason = MutableStateFlow<String?>(null)
    val sudoConfirmReason: StateFlow<String?> = _sudoConfirmReason

    /** Pesan singkat saat password sudo otomatis dikirim atau ditolak (mis. user lain). */
    private val _sudoNotice = MutableStateFlow<String?>(null)
    val sudoNotice: StateFlow<String?> = _sudoNotice

    private val _recording = MutableStateFlow(false)
    val recording: StateFlow<Boolean> = _recording

    /** Dipanggil saat layar perlu digambar ulang (dipasang oleh TerminalView yang sedang menampilkan sesi ini). */
    var onScreenUpdated: (() -> Unit)? = null

    /** Jika mode broadcast aktif di SessionManager, input pengguna diteruskan ke semua sesi terbuka. */
    var onBroadcastWrite: ((ByteArray) -> Unit)? = null

    private val main = Handler(Looper.getMainLooper())
    private var emulator: TerminalEmulator? = null
    private var shell: ShellSession? = null
    private var cols = 80
    private var rows = 24

    // Pengaman auto-isi sudo (logika murni, diuji 22 skenario di SudoGuardTest)
    private val sudoGuard = SudoGuard(target.username)

    // Perekam sesi (asciicast v2)
    private var recWriter: BufferedWriter? = null
    private var recFile: File? = null
    private var recStartMs = 0L

    val hasPassword: Boolean get() = !target.password.isNullOrEmpty()

    override fun getEmulator(): TerminalEmulator? = emulator

    fun setTheme(theme: TermTheme) {
        _theme.value = theme
        emulator?.let {
            theme.applyTo(it)
            onScreenUpdated?.invoke()
        }
    }

    override fun updateSize(columns: Int, rows: Int) {
        cols = columns
        this.rows = rows
        val e = emulator
        if (e == null) {
            emulator = TerminalEmulator(this, columns, rows, SCROLLBACK, emulatorClient).also {
                _theme.value.applyTo(it)
            }
            _ready.value = true
        } else {
            e.resize(columns, rows)
        }
        shell?.resize(columns.toUInt(), rows.toUInt())
    }

    /** Buka shell. Dipanggil ulang setelah pengguna mempercayai fingerprint. */
    suspend fun connect() {
        if (_state.value == State.Connecting || _state.value == State.Open) return
        _state.value = State.Connecting
        _state.value = try {
            shell = ShellSession.open(target, ShellOptions("xterm-256color", cols.toUInt(), rows.toUInt(), env), listener)
            State.Open
        } catch (e: CoreException.UnknownHostKey) {
            State.HostKeyUnknown(e)
        } catch (e: CoreException) {
            State.Closed(describe(e))
        }
    }

    fun disconnect() {
        stopRecording()
        shell?.disconnect()
    }

    /** Kirim byte langsung ke sesi ini saja (dipakai juga oleh mode broadcast). */
    fun writeDirect(bytes: ByteArray, trackSudoInput: Boolean = false) {
        if (trackSudoInput && hasPassword) {
            sudoGuard.onInput(String(bytes, Charsets.UTF_8), currentScreenLine())
            if (!sudoGuard.awaitingConfirm && _sudoConfirmReason.value != null) {
                _sudoConfirmReason.value = null
            }
        }
        val s = shell ?: return
        runCatching { s.write(bytes) }
    }

    /** Tempel teks ke shell (bracketed paste bila aktif di server, sehingga tidak langsung dieksekusi). */
    fun pasteText(text: String) {
        emulator?.paste(text)
    }

    /** Kirim password host setelah pengguna mengonfirmasi prompt `sudo` (dengan cek kedaluwarsa & prompt masih menunggu). */
    fun confirmSudoPassword() {
        val pw = target.password ?: return
        val wasWaiting = _sudoConfirmReason.value != null
        _sudoConfirmReason.value = null
        if (!wasWaiting) return
        // Untuk konfirmasi dari SudoGuard (atau saat auto-sudo dimatikan), pastikan prompt masih menunggu & belum kedaluwarsa
        if (!sudoGuard.promptStillWaiting()) {
            showSudoNotice("Prompt sudo sudah tidak aktif — password tidak dikirim")
            return
        }
        sudoGuard.markFilled()
        writeDirect((pw + "\r").toByteArray(Charsets.UTF_8), trackSudoInput = false)
        onSudoAudit?.invoke("konfirmasi")
        showSudoNotice("Password sudo dikirim")
    }

    fun dismissSudoPrompt() {
        sudoGuard.disarm()
        _sudoConfirmReason.value = null
    }

    private fun showSudoNotice(msg: String) {
        _sudoNotice.value = msg
        main.postDelayed({ if (_sudoNotice.value == msg) _sudoNotice.value = null }, 3500L)
    }

    private fun currentScreenLine(): String? {
        val em = emulator ?: return null
        return runCatching {
            em.screen.getSelectedText(0, em.cursorRow, (em.mColumns - 1).coerceAtLeast(0), em.cursorRow)
        }.getOrNull()
    }

    /** Mulai merekam output sesi ke file asciicast v2 (`.cast`) di cache privat aplikasi. */
    fun startRecording(): Boolean {
        if (_recording.value) return true
        return runCatching {
            val dir = File(context.cacheDir, "recordings").apply { mkdirs() }
            val ts = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
            val safe = label.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "session" }
            val f = File(dir, "goshell-$safe-$ts.cast")
            val w = BufferedWriter(FileWriter(f))
            val header = JSONObject()
                .put("version", 2)
                .put("width", cols)
                .put("height", rows)
                .put("timestamp", System.currentTimeMillis() / 1000)
                .put("title", "GoShell · $label")
            w.write(header.toString())
            w.newLine()
            w.flush()
            recWriter = w
            recFile = f
            recStartMs = System.currentTimeMillis()
            _recording.value = true
            true
        }.getOrDefault(false)
    }

    /** Hentikan rekaman sesi dan kembalikan file `.cast` hasil rekaman (atau null). */
    fun stopRecording(): File? {
        val w = recWriter ?: return null
        val f = recFile
        recWriter = null
        recFile = null
        _recording.value = false
        runCatching { w.flush(); w.close() }
        return f?.takeIf { it.exists() && it.length() > 0 }
    }

    private fun recordChunk(data: ByteArray) {
        val w = recWriter ?: return
        val elapsed = (System.currentTimeMillis() - recStartMs) / 1000.0
        val text = String(data, Charsets.UTF_8)
        val line = JSONArray().put(elapsed).put("o").put(text).toString()
        runCatching { w.write(line); w.newLine() }
    }

    private fun inspectForSudo(data: ByteArray) {
        if (!hasPassword) return
        val verdict = sudoGuard.onOutput(String(data, Charsets.UTF_8))
        when (verdict) {
            SudoVerdict.NONE -> {
                if (_sudoConfirmReason.value != null && (!sudoGuard.awaitingConfirm || !sudoGuard.promptStillWaiting())) {
                    _sudoConfirmReason.value = null
                }
            }
            SudoVerdict.OTHER_USER -> {
                _sudoConfirmReason.value = null
                showSudoNotice("Prompt sudo untuk user lain (${sudoGuard.promptUser}) — tidak diisi")
            }
            SudoVerdict.CONFIRM -> {
                _sudoConfirmReason.value = sudoGuard.reason
                // Batalkan dialog konfirmasi otomatis setelah batas waktu 60 detik
                main.postDelayed({
                    if (!sudoGuard.awaitingConfirm) _sudoConfirmReason.value = null
                }, SudoGuard.CONFIRM_TIMEOUT_MS + 500L)
            }
            SudoVerdict.FILL -> {
                if (!Prefs.autoSudo(context)) {
                    _sudoConfirmReason.value = "Isi otomatis dimatikan — ketuk untuk mengirim password sudo"
                    return
                }
                // Jeda ±150 ms lalu pastikan prompt sudo masih menunggu sebelum mengirim password
                main.postDelayed({
                    val pw = target.password ?: return@postDelayed
                    if (sudoGuard.promptStillWaiting()) {
                        sudoGuard.markFilled()
                        writeDirect((pw + "\r").toByteArray(Charsets.UTF_8), trackSudoInput = false)
                        onSudoAudit?.invoke("otomatis")
                        showSudoNotice("Password sudo dikirim otomatis")
                    }
                }, 150L)
            }
        }
    }

    private val listener = object : ShellListener {
        override fun onData(data: ByteArray) {
            recordChunk(data)
            main.post {
                emulator?.append(data, data.size)
                inspectForSudo(data)
                onScreenUpdated?.invoke()
            }
        }

        override fun onClosed(exitCode: UInt?, error: String?) {
            main.post {
                stopRecording()
                sudoGuard.disarm()
                _sudoConfirmReason.value = null
                _state.value = State.Closed(
                    error?.let { "Koneksi terputus: $it" } ?: "Sesi selesai" + (exitCode?.let { " (exit $it)" } ?: "")
                )
                shell?.close()
                shell = null
                onScreenUpdated?.invoke()
            }
        }
    }

    // ---- TerminalOutput: input pengguna & kejadian dari emulator ----

    override fun write(data: ByteArray, offset: Int, count: Int) {
        val bytes = data.copyOfRange(offset, offset + count)
        val b = onBroadcastWrite
        if (b != null) b(bytes) else writeDirect(bytes, trackSudoInput = true)
    }

    override fun titleChanged(oldTitle: String?, newTitle: String?) {}

    /**
     * OSC 52 (server menulis ke clipboard perangkat) sengaja diabaikan: server tidak boleh mengisi clipboard
     * tanpa sepengetahuan pengguna (bisa disalahgunakan untuk menyisipkan perintah saat ditempel).
     */
    override fun onCopyTextToClipboard(text: String?) {
        Log.i(TAG, "permintaan clipboard dari server diabaikan")
    }

    override fun onPasteTextFromClipboard() {
        val cm = context.getSystemService(ClipboardManager::class.java)
        val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString() ?: return
        // paste() memakai bracketed paste bila diaktifkan server, sehingga baris baru tidak langsung dieksekusi
        emulator?.paste(text)
    }

    override fun onBell() {}
    override fun onColorsChanged() {}

    private val emulatorClient = object : TerminalSessionClient {
        override fun onTextChanged(changedSession: TerminalSession) {}
        override fun onTitleChanged(changedSession: TerminalSession) {}
        override fun onSessionFinished(finishedSession: TerminalSession) {}
        override fun onCopyTextToClipboard(session: TerminalSession, text: String?) {}
        override fun onPasteTextFromClipboard(session: TerminalSession?) {}
        override fun onBell(session: TerminalSession) {}
        override fun onColorsChanged(session: TerminalSession) {}
        override fun onTerminalCursorStateChange(state: Boolean) {}
        override fun getTerminalCursorStyle(): Int = TerminalEmulator.DEFAULT_TERMINAL_CURSOR_STYLE
        override fun logError(tag: String?, message: String?) { Log.e(TAG, message ?: "") }
        override fun logWarn(tag: String?, message: String?) { Log.w(TAG, message ?: "") }
        override fun logInfo(tag: String?, message: String?) {}
        override fun logDebug(tag: String?, message: String?) {}
        override fun logVerbose(tag: String?, message: String?) {}
        override fun logStackTraceWithMessage(tag: String?, message: String?, e: Exception?) { Log.e(TAG, message, e) }
        override fun logStackTrace(tag: String?, e: Exception?) { Log.e(TAG, "emulator", e) }
    }

    companion object {
        private const val TAG = "GoShellTerm"
        const val SCROLLBACK = 5000
    }
}

/** Pesan error core yang bisa dibaca pengguna. */
fun describe(e: CoreException): String = when (e) {
    is CoreException.WrongPassword -> "Master password salah"
    is CoreException.WeakPassword -> "Master password minimal 10 karakter"
    is CoreException.AuthFailed -> "Login ditolak server — periksa username, password, atau key"
    is CoreException.HostKeyChanged ->
        "Kunci server ${e.host}:${e.port} BERUBAH (${e.fingerprint}). Koneksi ditolak — bisa jadi serangan man-in-the-middle."
    is CoreException.HostKeyConflict ->
        "Kunci server ${e.host}:${e.port} bertentangan antarperangkat. Selesaikan di Known Hosts."
    is CoreException.VaultTooNew ->
        "Vault dibuat GoShell versi lebih baru (schema ${e.found}, aplikasi ini hanya mendukung hingga ${e.supported}). " +
            "Perbarui GoShell Android — vault di perangkat ini tidak diubah."
    is CoreException.UnknownHostKey -> "Server ${e.host}:${e.port} belum dikenal (${e.fingerprint})"
    is CoreException.Ssh -> "SSH: ${e.msg}" + localHint(e.msg)
    is CoreException.Cloud -> "Sync: ${e.msg}" + localHint(e.msg)
    is CoreException.CloudAuth -> "Login ${e.provider} berakhir — masuk lagi"
    is CoreException.Db -> "Database: ${e.msg}"
    is CoreException.Invalid -> e.msg
    is CoreException.Io -> "File: ${e.msg}"
    is CoreException.Proxy -> "Proxy: ${e.msg}"
    is CoreException.InvalidKey -> "SSH key tidak valid: ${e.msg}"
    is CoreException.Corrupt -> "Vault rusak: ${e.msg}"
    is CoreException.InteractiveAuth -> "Server meminta verifikasi tambahan: ${e.prompt}"
    is CoreException.UnsafePath -> "Nama file dari server ditolak (${e.reason}): ${e.name}"
    is CoreException.KeyMismatch -> "Vault di cloud memakai master password lain"
    is CoreException.SyncConflict -> "Salinan cloud berubah dari perangkat lain — sync diulang"
    is CoreException.Cancelled -> "Dibatalkan"
    else -> e.message?.takeIf { it.isNotBlank() } ?: e.javaClass.simpleName
}

private fun localHint(msg: String) =
    if (id.my.elkhair.goshell.core.LocalNetwork.looksBlocked(msg)) "\n\n" + id.my.elkhair.goshell.core.LocalNetwork.HINT else ""
