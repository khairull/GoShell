package id.my.elkhair.goshell.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.core.HostTargets
import id.my.elkhair.goshell.terminal.HostKeyDialog
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.ForwardKind
import uniffi.goshell_core.PortForward
import uniffi.goshell_core.Vault
import uniffi.goshell_core.knownHostsTrust

private fun isLoopback(a: String) = a.isBlank() || a == "localhost" || a.startsWith("127.") || a == "::1"

/** Port forwarding L/R/D (RANCANGAN-ANDROID Fase 3). Berjalan di foreground service selama aktif. */
@Composable
fun ForwardsPane(app: GoShellApp, vault: Vault, revision: Int, onChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    var list by remember(revision) { mutableStateOf(vault.forwards()) }
    val hosts = remember(revision) { vault.hosts() }
    val running by app.forwards.running.collectAsState()
    var editing by remember { mutableStateOf<PortForward?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var hostKey by remember { mutableStateOf<Pair<PortForward, CoreException.UnknownHostKey>?>(null) }

    fun start(f: PortForward) {
        val h = hosts.firstOrNull { it.id == f.hostId } ?: run { error = "Host forwarding tidak ditemukan"; return }
        error = null
        scope.launch {
            try {
                // Bind non-loopback sudah diperingatkan saat disimpan → izin eksplisit dari pengguna
                app.forwards.start(f, HostTargets.target(vault, h), allowNonLoopback = !isLoopback(f.bindAddress))
            } catch (e: CoreException.UnknownHostKey) {
                hostKey = f to e
            } catch (e: CoreException) {
                error = describe(e)
            }
        }
    }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(16.dp)) {
            Text("Port forwarding", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            FilledTonalButton(enabled = hosts.isNotEmpty(), onClick = {
                editing = PortForward("", "", hosts.first().id, ForwardKind.LOCAL, "127.0.0.1", 8080u, "127.0.0.1", 80u, null, null, null, false, 0, false)
            }) { Icon(Icons.Rounded.Add, null); Spacer(Modifier.width(6.dp)); Text("Forward") }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(horizontal = 16.dp)) }
        if (list.isEmpty()) EmptyState(Icons.Rounded.SwapHoriz, "Belum ada port forwarding", "Teruskan port lokal (-L), port server (-R), atau proxy SOCKS (-D) lewat SSH.")
        LazyColumn {
            items(list, key = { it.id }) { f ->
                val fw = running[f.id]
                val host = hosts.firstOrNull { it.id == f.hostId }
                val flag = when (f.kind) { ForwardKind.LOCAL -> "-L"; ForwardKind.REMOTE -> "-R"; ForwardKind.DYNAMIC -> "-D" }
                ListItem(
                    headlineContent = { Text(f.label.ifBlank { flag }) },
                    leadingContent = { IconBadge(when (f.kind) { ForwardKind.LOCAL -> Icons.Rounded.CallReceived; ForwardKind.REMOTE -> Icons.Rounded.CallMade; ForwardKind.DYNAMIC -> Icons.Rounded.Hub }, if (fw != null) Brand.Success else Brand.VioletLight, 38.dp) },
                    supportingContent = {
                        val dest = if (f.kind == ForwardKind.DYNAMIC) "SOCKS5" else "${f.destHost}:${f.destPort}"
                        Text("$flag ${f.bindAddress}:${fw?.boundPort() ?: f.bindPort} → $dest\nlewat ${host?.label ?: "?"}" +
                            (fw?.let { "\n● aktif · ${it.activeConnections()} koneksi" } ?: ""), fontFamily = FontFamily.Monospace)
                    },
                    trailingContent = {
                        if (fw != null) OutlinedButton(onClick = { app.forwards.stop(f.id) }) { Icon(Icons.Rounded.Stop, null); Spacer(Modifier.width(4.dp)); Text("Stop") }
                        else Button(onClick = { start(f) }) { Icon(Icons.Rounded.PlayArrow, null); Spacer(Modifier.width(4.dp)); Text("Start") }
                    },
                    modifier = Modifier.clickable { if (fw == null) editing = f },
                )
                HorizontalDivider()
            }
        }
    }

    editing?.let { f ->
        ForwardDialog(f, hosts.map { it.id to it.label.ifBlank { it.hostname } }, onSave = { nf ->
            try { vault.upsertForward(nf); list = vault.forwards(); editing = null; onChanged(); null } catch (e: CoreException) { describe(e) }
        }, onDelete = if (f.id.isEmpty()) null else ({
            runCatching { vault.deleteForward(f.id) }; list = vault.forwards(); editing = null; onChanged()
        }), onDismiss = { editing = null })
    }
    hostKey?.let { (f, e) ->
        HostKeyDialog(e.host, e.port.toInt(), e.algorithm, e.fingerprint, onTrust = {
            runCatching { knownHostsTrust(e.host, e.port, e.pubkey) }
            hostKey = null; app.sync.syncNow(); start(f)
        }, onCancel = { hostKey = null })
    }
}

@Composable
private fun ForwardDialog(
    f: PortForward,
    hosts: List<Pair<String, String>>,
    onSave: (PortForward) -> String?,
    onDelete: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    var label by remember { mutableStateOf(f.label) }
    var hostId by remember { mutableStateOf(f.hostId) }
    var kind by remember { mutableStateOf(f.kind) }
    var bind by remember { mutableStateOf(f.bindAddress) }
    var bindPort by remember { mutableStateOf(f.bindPort.toString()) }
    var dest by remember { mutableStateOf(f.destHost) }
    var destPort by remember { mutableStateOf(f.destPort.toString()) }
    var err by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (f.id.isEmpty()) "Forward baru" else "Ubah forward") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Field(label, { label = it }, "Nama")
                Picker("Lewat host", hosts.map { it.first }, hostId, { id -> hosts.firstOrNull { it.first == id }?.second ?: "?" }) { hostId = it }
                Picker("Jenis", listOf(ForwardKind.LOCAL, ForwardKind.REMOTE, ForwardKind.DYNAMIC), kind, {
                    when (it) { ForwardKind.LOCAL -> "Local (-L)"; ForwardKind.REMOTE -> "Remote (-R)"; ForwardKind.DYNAMIC -> "Dynamic / SOCKS5 (-D)" }
                }) { kind = it }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Field(bind, { bind = it }, if (kind == ForwardKind.REMOTE) "Bind (server)" else "Bind (HP)", Modifier.weight(1f))
                    Field(bindPort, { bindPort = it.filter(Char::isDigit) }, "Port", Modifier.width(90.dp), number = true)
                }
                if (!isLoopback(bind)) Text(
                    "⚠ Bind ke $bind membuka port untuk perangkat lain di jaringan. Pastikan memang disengaja.",
                    color = Color(0xFFFBBF24), style = MaterialTheme.typography.bodySmall,
                )
                if (kind != ForwardKind.DYNAMIC) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Field(dest, { dest = it }, if (kind == ForwardKind.REMOTE) "Tujuan (dari HP)" else "Tujuan (dari server)", Modifier.weight(1f))
                    Field(destPort, { destPort = it.filter(Char::isDigit) }, "Port", Modifier.width(90.dp), number = true)
                }
                err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            Button(onClick = {
                val bp = bindPort.toIntOrNull() ?: -1
                val dp = if (kind == ForwardKind.DYNAMIC) 1 else destPort.toIntOrNull() ?: -1
                if (bp !in 0..65535 || dp !in 1..65535) { err = "Port tidak valid"; return@Button }
                err = onSave(f.copy(label = label.trim(), hostId = hostId, kind = kind, bindAddress = bind.trim().ifEmpty { "127.0.0.1" },
                    bindPort = bp.toUShort(), destHost = if (kind == ForwardKind.DYNAMIC) "" else dest.trim(), destPort = if (kind == ForwardKind.DYNAMIC) 0u else dp.toUShort()))
            }) { Text("Simpan") }
        },
        dismissButton = {
            Row {
                if (onDelete != null) TextButton(onClick = onDelete) { Text("Hapus") }
                TextButton(onClick = onDismiss) { Text("Batal") }
            }
        },
    )
}
