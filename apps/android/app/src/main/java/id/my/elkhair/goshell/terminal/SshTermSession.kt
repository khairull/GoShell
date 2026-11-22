package id.my.elkhair.goshell.terminal

import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalSession
import com.termux.terminal.TerminalSessionClient
import id.my.elkhair.goshell.termview.TermSession
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.EnvVar
import uniffi.goshell_core.ShellListener
import uniffi.goshell_core.ShellOptions
import uniffi.goshell_core.ShellSession
import uniffi.goshell_core.SshTarget

/**
 * Satu tab terminal: [TerminalEmulator] Termux di sisi tampilan, [ShellSession] core Rust di sisi jaringan.
 *
 * Alur: tampilan memanggil [updateSize] saat pertama di-layout → emulator dibuat → [connect] membuka shell
 * dengan ukuran itu. Keluaran server masuk dari thread latar, dipindah ke thread utama, lalu ke emulator.
 */
class SshTermSession(
    private val context: Context,
    val id: String,
    val label: String,
    private val target: SshTarget,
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

    /** Dipanggil saat layar perlu digambar ulang (dipasang oleh TerminalView yang sedang menampilkan sesi ini). */
    var onScreenUpdated: (() -> Unit)? = null

    private val main = Handler(Looper.getMainLooper())
    private var emulator: TerminalEmulator? = null
    private var shell: ShellSession? = null
    private var cols = 80
    private var rows = 24

    override fun getEmulator(): TerminalEmulator? = emulator

    override fun updateSize(columns: Int, rows: Int) {
        cols = columns
        this.rows = rows
        val e = emulator
        if (e == null) {
            emulator = TerminalEmulator(this, columns, rows, SCROLLBACK, emulatorClient)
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
        shell?.disconnect()
    }

    /** Tempel teks ke shell (bracketed paste bila aktif di server, sehingga tidak langsung dieksekusi). */
    fun pasteText(text: String) {
        emulator?.paste(text)
    }

    private val listener = object : ShellListener {
        override fun onData(data: ByteArray) {
            main.post {
                emulator?.append(data, data.size)
                onScreenUpdated?.invoke()
            }
        }

        override fun onClosed(exitCode: UInt?, error: String?) {
            main.post {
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
        val s = shell ?: return
        runCatching { s.write(data.copyOfRange(offset, offset + count)) }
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
    is CoreException.VaultTooNew -> "Vault dibuat versi GoShell yang lebih baru. Perbarui aplikasi."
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
