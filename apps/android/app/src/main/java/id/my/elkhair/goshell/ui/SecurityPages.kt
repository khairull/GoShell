package id.my.elkhair.goshell.ui

import android.content.Intent
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import uniffi.goshell_core.KnownHost
import uniffi.goshell_core.Vault
import java.io.File
import java.util.Date

/** Halaman Known Hosts: kunci server tepercaya (tersinkron), termasuk konflik antarperangkat. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun KnownHostsScreen(vault: Vault, onChanged: () -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    var list by remember { mutableStateOf(vault.knownHosts()) }
    var conflicts by remember { mutableStateOf(vault.knownHostConflicts().toSet()) }
    var confirm by remember { mutableStateOf<KnownHost?>(null) }

    Scaffold(topBar = {
        TopAppBar(title = { Text("Known Hosts") }, navigationIcon = { BackButton(onBack) }, actions = { id.my.elkhair.goshell.shots.ShotButton("Known Hosts") })
    }) { pad ->
        LazyColumn(Modifier.padding(pad).fillMaxSize()) {
            if (conflicts.isNotEmpty()) item {
                Card(Modifier.padding(16.dp), colors = CardDefaults.cardColors(containerColor = Color(0xFF7F1D1D))) {
                    Text(
                        "Konflik: ${conflicts.joinToString()} punya lebih dari satu kunci (dipercaya di perangkat berbeda). " +
                            "Koneksi ke host ini ditolak. Verifikasi fingerprint lewat jalur lain, lalu hapus kunci yang salah.",
                        Modifier.padding(12.dp),
                    )
                }
            }
            if (list.isEmpty()) item { Text("Belum ada host tepercaya.", Modifier.padding(16.dp)) }
            items(list, key = { it.id }) { k ->
                val conflict = "${k.host}:${k.port}" in conflicts
                ListItem(
                    headlineContent = { Text("${k.host}:${k.port}", color = if (conflict) Color(0xFFF87171) else Color.Unspecified) },
                    supportingContent = {
                        Text("${k.algorithm}\n${k.fingerprint}\n${k.device} · ${DateFormat.format("yyyy-MM-dd", Date(k.addedAt))}", fontFamily = FontFamily.Monospace)
                    },
                    trailingContent = { TextButton(onClick = { confirm = k }) { Text("Hapus") } },
                )
                HorizontalDivider()
            }
        }
    }

    confirm?.let { k ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text("Hapus kunci ${k.host}:${k.port}?") },
            text = { Text("Sambungan berikutnya akan meminta verifikasi fingerprint lagi. Penghapusan ikut tersinkron ke perangkat lain.") },
            confirmButton = {
                Button(onClick = {
                    runCatching { vault.deleteKnownHost(k.id) }
                    list = vault.knownHosts(); conflicts = vault.knownHostConflicts().toSet(); confirm = null
                    onChanged()
                }) { Text("Hapus") }
            },
            dismissButton = { TextButton(onClick = { confirm = null }) { Text("Batal") } },
        )
    }
}

/** Halaman Audit: 30 hari terakhir, status integritas rantai, ekspor CSV lewat share sheet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AuditScreen(vault: Vault, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val now = remember { System.currentTimeMillis() }
    val from = now - 30L * 24 * 3600 * 1000
    val report = remember { runCatching { vault.auditEntries(from, Long.MAX_VALUE) } }

    Scaffold(topBar = {
        TopAppBar(
            title = { Text("Audit log") },
            navigationIcon = { BackButton(onBack) },
            actions = {
                id.my.elkhair.goshell.shots.ShotButton("Audit")
                TextButton(onClick = {
                    // File sementara di cache privat, dibagikan lewat FileProvider atas tindakan pengguna
                    val dir = File(context.cacheDir, "export").apply { mkdirs() }
                    dir.listFiles()?.forEach { it.delete() }
                    val f = File(dir, "goshell-audit-${DateFormat.format("yyyyMMdd-HHmm", Date())}.csv")
                    runCatching { vault.auditExportCsv(f.absolutePath, from, Long.MAX_VALUE) }.onSuccess {
                        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", f)
                        (context.applicationContext as id.my.elkhair.goshell.GoShellApp).vaults.launchingExternal()
                        context.startActivity(
                            Intent.createChooser(
                                Intent(Intent.ACTION_SEND).setType("text/csv").putExtra(Intent.EXTRA_STREAM, uri)
                                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                                "Ekspor audit log",
                            )
                        )
                    }
                }) { Text("Ekspor CSV") }
            },
        )
    }) { pad ->
        val r = report.getOrNull()
        LazyColumn(Modifier.padding(pad).fillMaxSize()) {
            item {
                val (txt, color) = when {
                    r == null -> "Audit log tidak bisa dibaca: ${report.exceptionOrNull()?.message}" to Color(0xFFF87171)
                    r.verified -> "Integritas rantai OK · ${r.entries.size} kejadian (30 hari)" to Color(0xFF22C55E)
                    else -> "INTEGRITAS BERMASALAH: ${r.problems.joinToString("; ")}" to Color(0xFFF87171)
                }
                Text(txt, color = color, modifier = Modifier.padding(16.dp))
            }
            items(r?.entries?.reversed() ?: emptyList()) { e ->
                ListItem(
                    headlineContent = { Text("${e.kind}  ${if (e.ok) "" else "✗"}") },
                    supportingContent = {
                        Text("${DateFormat.format("yyyy-MM-dd HH:mm:ss", Date(e.ts))} · ${e.device}\n${e.target}\n${e.detail}".trim(), fontFamily = FontFamily.Monospace)
                    },
                )
            }
        }
    }
}
