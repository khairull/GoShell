package id.my.elkhair.goshell.ui

import android.content.Intent
import android.text.format.DateFormat
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material.icons.automirrored.rounded.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.netDnsLookup
import uniffi.goshell_core.netTcpProbe
import uniffi.goshell_core.netTlsInspect
import java.util.Date

/**
 * Alat jaringan bawaan (K9) — pengganti shell lokal: "ping" TCP, DNS, sertifikat TLS. Semua tercatat di audit log.
 * Bila Termux terpasang, tersedia tombol untuk membukanya (tanpa berbagi data apa pun dengan Termux).
 */
@Composable
fun ToolsPane() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var host by remember { mutableStateOf("") }
    var port by remember { mutableStateOf("443") }
    var out by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val termux = remember { context.packageManager.getLaunchIntentForPackage("com.termux") }

    fun go(block: suspend () -> String) {
        busy = true; out = ""
        scope.launch {
            out = try { block() } catch (e: CoreException) { "✗ ${describe(e)}" } finally { busy = false }
        }
    }

    Column(Modifier.fillMaxSize().padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Alat jaringan", style = MaterialTheme.typography.titleLarge)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Field(host, { host = it.trim() }, "Host / IP", Modifier.weight(1f))
            Field(port, { port = it.filter(Char::isDigit) }, "Port", Modifier.width(100.dp), number = true)
        }
        Row(Modifier.horizontalScroll(androidx.compose.foundation.rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(enabled = !busy && host.isNotBlank(), onClick = {
                go {
                    val p = port.toIntOrNull()?.toUShort() ?: 443u
                    buildString {
                        for (n in 1..4) {
                            val r = netTcpProbe(host, p, 3000u)
                            appendLine(if (r.ok) "#$n  ${r.address}  ${r.millis} ms" else "#$n  gagal: ${r.error}")
                        }
                    }.trim()
                }
            }) { Icon(Icons.Rounded.NetworkPing, null); Spacer(Modifier.width(6.dp)); Text("Ping TCP") }
            Button(enabled = !busy && host.isNotBlank(), onClick = { go { netDnsLookup(host).joinToString("\n").ifEmpty { "(tidak ada alamat)" } } }) { Icon(Icons.Rounded.Dns, null); Spacer(Modifier.width(6.dp)); Text("DNS") }
            Button(enabled = !busy && host.isNotBlank(), onClick = {
                go {
                    val i = netTlsInspect(host, port.toIntOrNull()?.toUShort() ?: 443u, null)
                    val fmt = { s: Long -> DateFormat.format("yyyy-MM-dd", Date(s * 1000)).toString() }
                    buildString {
                        appendLine(if (i.trusted) "✓ Tepercaya" else "✗ TIDAK tepercaya: ${i.trustError}")
                        appendLine("Subjek : ${i.subject}")
                        appendLine("Penerbit: ${i.issuer}")
                        appendLine("Berlaku: ${fmt(i.notBefore)} s/d ${fmt(i.notAfter)}" + if (i.notAfter * 1000 < System.currentTimeMillis()) "  (KEDALUWARSA)" else "")
                        appendLine("SAN    : ${i.sans.joinToString()}")
                        appendLine("${i.protocol} · rantai ${i.chainLen}")
                        append(i.sha256)
                    }
                }
            }) { Icon(Icons.Rounded.Https, null); Spacer(Modifier.width(6.dp)); Text("Cek TLS") }
        }
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (out.isNotEmpty()) Card { Text(out, Modifier.padding(12.dp), fontFamily = FontFamily.Monospace) }
        Text("ICMP ping & traceroute butuh hak root di Android; \"Ping TCP\" mengukur waktu sambung ke port.", style = MaterialTheme.typography.bodySmall, color = Color.Gray)

        HorizontalDivider()
        Text("Shell lokal", style = MaterialTheme.typography.titleMedium)
        if (termux != null) {
            OutlinedButton(onClick = { context.startActivity(termux.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }) { Icon(Icons.AutoMirrored.Rounded.OpenInNew, null); Spacer(Modifier.width(6.dp)); Text("Buka Termux") }
            Text("GoShell tidak berbagi data (vault, key, password) dengan Termux.", style = MaterialTheme.typography.bodySmall)
        } else {
            Text("Butuh lingkungan Linux lokal? Pasang Termux (F-Droid/GitHub). GoShell sengaja tidak menyertakan shell lokal.", style = MaterialTheme.typography.bodySmall)
        }
    }
}
