package id.my.elkhair.goshell.terminal

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.goshell_core.Forwarder
import uniffi.goshell_core.PortForward
import uniffi.goshell_core.SshTarget

/** Port forwarding yang sedang berjalan (per id `PortForward` di vault); ikut menjaga foreground service. */
class ForwardManager(private val context: Context, private val sessions: SessionManager) {
    private val _running = MutableStateFlow<Map<String, Forwarder>>(emptyMap())
    val running: StateFlow<Map<String, Forwarder>> = _running

    suspend fun start(f: PortForward, target: SshTarget, allowNonLoopback: Boolean): Forwarder {
        stop(f.id)
        val fw = Forwarder.start(target, f.kind, f.bindAddress, f.bindPort, f.destHost, f.destPort, allowNonLoopback)
        _running.value = _running.value + (f.id to fw)
        sessions.refreshService()
        return fw
    }

    fun stop(id: String) {
        val fw = _running.value[id] ?: return
        fw.stop()
        fw.close()
        _running.value = _running.value - id
        sessions.refreshService()
    }

    fun count() = _running.value.size
}
