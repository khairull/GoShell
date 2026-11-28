package id.my.elkhair.goshell.terminal

import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.goshell_core.SshTarget
import java.util.UUID

/** Daftar tab terminal yang terbuka; hidup selama proses (tidak ikut terkunci bersama vault). */
class SessionManager(private val context: Context) {
    private val _sessions = MutableStateFlow<List<SshTermSession>>(emptyList())
    val sessions: StateFlow<List<SshTermSession>> = _sessions

    private val _active = MutableStateFlow<String?>(null)
    val active: StateFlow<String?> = _active

    /** Mode broadcast: kirim input keyboard/snippet ke semua sesi terbuka sekaligus. */
    private val _broadcast = MutableStateFlow(false)
    val broadcast: StateFlow<Boolean> = _broadcast

    /** Jumlah port forwarding aktif (diisi ForwardManager) — ikut menjaga foreground service. */
    var forwardCount: () -> Int = { 0 }

    /** Koneksi lain yang sedang dipakai layar (SFTP, info server, DB) — ikut menjaga foreground service. */
    private var held = 0

    fun hold() { held++; refreshService() }
    fun unhold() { held = (held - 1).coerceAtLeast(0); refreshService() }

    fun open(label: String, target: SshTarget, themeName: String? = null, onSudoAudit: ((String) -> Unit)? = null): SshTermSession {
        val s = SshTermSession(context, UUID.randomUUID().toString(), label, target, initialTheme = themeName, onSudoAudit = onSudoAudit)
        s.onBroadcastWrite = if (_broadcast.value) ::broadcastBytes else null
        _sessions.value = _sessions.value + s
        _active.value = s.id
        refreshService()
        return s
    }

    fun select(id: String?) {
        _active.value = id
    }

    /** Pindah ke tab sesi berikutnya (pintasan keyboard fisik Ctrl+Tab). */
    fun selectNext() {
        val list = _sessions.value
        if (list.size < 2) return
        val idx = list.indexOfFirst { it.id == _active.value }
        _active.value = list[(idx + 1) % list.size].id
    }

    fun toggleBroadcast() {
        val on = !_broadcast.value
        _broadcast.value = on
        _sessions.value.forEach { it.onBroadcastWrite = if (on) ::broadcastBytes else null }
    }

    fun broadcastBytes(bytes: ByteArray) {
        // Setiap sesi melacak siaga SudoGuard-nya sendiri dari input broadcast yang diterima
        _sessions.value.forEach { it.writeDirect(bytes, trackSudoInput = true) }
    }

    fun close(id: String) {
        val s = _sessions.value.firstOrNull { it.id == id } ?: return
        s.disconnect()
        _sessions.value = _sessions.value - s
        if (_sessions.value.size < 2 && _broadcast.value) toggleBroadcast()
        if (_active.value == id) _active.value = _sessions.value.lastOrNull()?.id
        refreshService()
    }

    fun get(id: String?) = _sessions.value.firstOrNull { it.id == id }

    fun refreshService() = startService(context, _sessions.value.size + forwardCount() + held)
}

/** Mulai/hentikan foreground service sesuai jumlah sesi + forwarding. */
internal fun startService(context: Context, count: Int) {
    val i = Intent(context, SessionService::class.java).putExtra(SessionService.EXTRA_COUNT, count)
    if (count > 0) ContextCompat.startForegroundService(context, i) else context.stopService(i)
}
