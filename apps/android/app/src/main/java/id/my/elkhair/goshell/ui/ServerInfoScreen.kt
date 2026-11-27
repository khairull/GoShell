package id.my.elkhair.goshell.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.terminal.HostKeyDialog
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.ServerInfo
import uniffi.goshell_core.ServerMonitor
import uniffi.goshell_core.ServerSample
import uniffi.goshell_core.ServerUpdateInfo
import uniffi.goshell_core.SshTarget
import uniffi.goshell_core.checkServerUpdates
import uniffi.goshell_core.knownHostsTrust

/** Spesifikasi, pemakaian live (CPU/memori/disk/load), serta cek pembaruan paket server Linux. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ServerInfoScreen(title: String, target: SshTarget, onTrusted: () -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val scope = rememberCoroutineScope()
    var info by remember { mutableStateOf<ServerInfo?>(null) }
    var sample by remember { mutableStateOf<ServerSample?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var hostKey by remember { mutableStateOf<CoreException.UnknownHostKey?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    var updates by remember { mutableStateOf<ServerUpdateInfo?>(null) }
    var checkingUpdates by remember { mutableStateOf(false) }
    var updateErr by remember { mutableStateOf<String?>(null) }

    fun checkUpdates() {
        checkingUpdates = true; updateErr = null
        scope.launch {
            try {
                updates = checkServerUpdates(target)
            } catch (e: CoreException) {
                updateErr = describe(e)
            } finally {
                checkingUpdates = false
            }
        }
    }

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
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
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
                Section("Pembaruan paket")
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    FilledTonalButton(enabled = !checkingUpdates, onClick = { checkUpdates() }) {
                        if (checkingUpdates) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                        else Icon(Icons.Rounded.SystemUpdateAlt, null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(if (updates == null) "Cek pembaruan paket" else "Cek ulang")
                    }
                }
                updateErr?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                updates?.let { u ->
                    ElevatedCard(colors = CardDefaults.elevatedCardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                        Column(Modifier.padding(14.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            val mgr = u.manager.ifBlank { "tidak terdeteksi" }
                            Text(
                                if (u.total == 0u) "Semua paket mutakhir ($mgr)"
                                else "${u.total} paket dapat diperbarui ($mgr)" + if (u.security > 0u) " · ${u.security} keamanan" else "",
                                style = MaterialTheme.typography.titleSmall,
                                color = if (u.security > 0u) Brand.Danger else if (u.total > 0u) Brand.Warning else Brand.Success,
                            )
                            if (u.rebootRequired) {
                                Text("⚠ Server memerlukan restart (/var/run/reboot-required)", style = MaterialTheme.typography.bodySmall, color = Brand.Warning)
                            }
                            if (u.packages.isNotEmpty()) {
                                Text(u.packages.joinToString("\n"), fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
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
