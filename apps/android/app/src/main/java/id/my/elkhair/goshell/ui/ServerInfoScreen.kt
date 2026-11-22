package id.my.elkhair.goshell.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.terminal.HostKeyDialog
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.ServerInfo
import uniffi.goshell_core.ServerMonitor
import uniffi.goshell_core.ServerSample
import uniffi.goshell_core.SshTarget
import uniffi.goshell_core.knownHostsTrust

/** Spesifikasi & pemakaian server (CPU, memori, disk, load) — diperbarui tiap 3 detik. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ServerInfoScreen(title: String, target: SshTarget, onTrusted: () -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    var info by remember { mutableStateOf<ServerInfo?>(null) }
    var sample by remember { mutableStateOf<ServerSample?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var hostKey by remember { mutableStateOf<CoreException.UnknownHostKey?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    val context = androidx.compose.ui.platform.LocalContext.current
    val sessions = (context.applicationContext as id.my.elkhair.goshell.GoShellApp).sessions
    DisposableEffect(Unit) { sessions.hold(); onDispose { sessions.unhold() } }
    LaunchedEffect(attempt) {
        var mon: ServerMonitor? = null
        try {
            error = null
            mon = ServerMonitor.connect(target)
            info = mon.info()
            while (isActive) {
                sample = mon.sample()
                delay(3000)
            }
        } catch (e: CoreException.UnknownHostKey) {
            hostKey = e
        } catch (e: CoreException) {
            error = describe(e)
        } finally {
            mon?.let { m -> runCatching { kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) { m.disconnect() } }; m.close() }
        }
    }

    Scaffold(topBar = {
        TopAppBar(title = { Text("Info server · $title") }, navigationIcon = { BackButton(onBack) })
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            val i = info
            if (i == null && error == null) { CircularProgressIndicator(); Text("Mengambil informasi…") }
            if (i != null) {
                Text(i.hostname, style = MaterialTheme.typography.titleLarge)
                Text("${i.os}\n${i.kernel} · ${i.arch}", fontFamily = FontFamily.Monospace)
                Text("CPU: ${i.cpuModel} (${i.cpuCores} inti)")
                i.uptimeSecs?.let { Text("Uptime: ${it.toLong() / 86400} hari ${(it.toLong() % 86400) / 3600} jam") }
                Text("Load: ${i.load}")
                Section("Pemakaian (live)")
                sample?.let { s ->
                    Text("CPU %.1f%%".format(s.cpuPercent)); LinearProgressIndicator({ (s.cpuPercent / 100f).coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                    val m = if (s.memTotalBytes > 0u) s.memUsedBytes.toFloat() / s.memTotalBytes.toFloat() else 0f
                    Text("Memori ${humanBytes(s.memUsedBytes)} / ${humanBytes(s.memTotalBytes)}"); LinearProgressIndicator({ m }, Modifier.fillMaxWidth())
                    Text("Load 1 mnt: %.2f · Jaringan ↓ ${humanBytes(s.netRxBytes)} ↑ ${humanBytes(s.netTxBytes)}".format(s.load1))
                }
                Section("Disk")
                i.disks.forEach { d ->
                    val f = if (d.totalBytes > 0u) d.usedBytes.toFloat() / d.totalBytes.toFloat() else 0f
                    Text("${d.mount}  ${humanBytes(d.usedBytes)} / ${humanBytes(d.totalBytes)}", fontFamily = FontFamily.Monospace)
                    LinearProgressIndicator({ f }, Modifier.fillMaxWidth())
                }
            }
        }
    }
    hostKey?.let { e ->
        HostKeyDialog(e.host, e.port.toInt(), e.algorithm, e.fingerprint, onTrust = {
            runCatching { knownHostsTrust(e.host, e.port, e.pubkey) }
            hostKey = null; onTrusted(); attempt++
        }, onCancel = { hostKey = null; onBack() })
    }
}
