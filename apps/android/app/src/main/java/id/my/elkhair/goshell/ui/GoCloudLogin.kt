package id.my.elkhair.goshell.ui

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.core.SyncManager
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.NextcloudAccount

/**
 * Masuk GoCloud dengan Nextcloud Login Flow v2: login (termasuk 2FA) terjadi di browser, GoShell hanya menerima
 * app password khusus yang bisa dicabut dari Nextcloud → Settings → Security. Password akun tidak pernah masuk app.
 */
@Composable
fun GoCloudLoginDialog(sync: SyncManager, onDone: (NextcloudAccount) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var server by remember { mutableStateOf(id.my.elkhair.goshell.core.Prefs.debugServer(context) ?: SyncManager.DEFAULT_SERVER) }
    var status by remember { mutableStateOf<String?>(null) }
    var waiting by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = { if (!waiting) onDismiss() },
        title = { Text("Masuk Nextcloud / GoCloud") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    server,
                    { server = it },
                    label = { Text("Server") },
                    placeholder = { Text("https://cloud.contoh.id") },
                    singleLine = true,
                    enabled = !waiting,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    "Halaman login akan dibuka di browser. Setelah Anda memberi akses, kembali ke GoShell. " +
                        "Yang diunggah hanya vault terenkripsi.",
                    style = MaterialTheme.typography.bodySmall,
                )
                if (waiting) LinearProgressIndicator(Modifier.fillMaxWidth())
                status?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            Button(enabled = !waiting, onClick = {
                waiting = true; status = null
                scope.launch {
                    try {
                        val start = sync.startLogin(server)
                        (context.applicationContext as id.my.elkhair.goshell.GoShellApp).vaults.launchingExternal()
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(start.loginUrl)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        // Foreground service selama menunggu login di browser: app di latar tetap boleh memakai jaringan
                        val sessions = (context.applicationContext as id.my.elkhair.goshell.GoShellApp).sessions
                        sessions.hold()
                        try { onDone(sync.finishLogin(start)) } finally { sessions.unhold() }
                    } catch (e: CoreException) {
                        status = describe(e); android.util.Log.w("GoShellSync", "login GoCloud gagal: $status")
                    } catch (e: Exception) {
                        status = e.message ?: "login gagal"; android.util.Log.w("GoShellSync", "login GoCloud gagal: ${e.javaClass.simpleName}: $status")
                    } finally {
                        waiting = false
                    }
                }
            }) { Text("Buka halaman login") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}
