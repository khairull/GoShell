package id.go.gorontaloprov.goshell

import android.os.Bundle
import android.system.Os
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.goshell_core.*
import java.io.File

/**
 * Bukti konsep Fase 0 (docs/RANCANGAN-ANDROID.md §9):
 * core Rust termuat, vault (termasuk salinan dari Windows) bisa dibuka, dan koneksi SSH/SFTP
 * lewat russh berjalan dengan alur verifikasi fingerprint host.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Blokir screenshot / rekam layar / pratinjau recents
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        // Fase 0: known_hosts di folder privat app (Fase 1 pindah ke vault, K6)
        Os.setenv("GOSHELL_KNOWN_HOSTS", File(filesDir, "known_hosts").absolutePath, true)
        setContent { MaterialTheme(colorScheme = darkColorScheme()) { Surface { PocScreen(filesDir) } } }
    }
}

private data class PendingTrust(val err: CoreException.UnknownHostKey)

/** Pesan error yang bisa dibaca; varian tanpa field (mis. WrongPassword) tidak punya `message`. */
private fun CoreException.describe(): String = when (this) {
    is CoreException.WrongPassword -> "Master password salah"
    is CoreException.WeakPassword -> "Master password minimal 10 karakter"
    is CoreException.AuthFailed -> "Login ditolak server — periksa username, password, atau key"
    is CoreException.HostKeyChanged -> "Kunci server $host:$port BERUBAH ($fingerprint). Koneksi ditolak."
    else -> message?.takeIf { it.isNotBlank() } ?: javaClass.simpleName
}

@Composable
private fun PocScreen(dir: File) {
    val scope = rememberCoroutineScope()
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val vaultFile = File(dir, "vault.goshell")

    var vault by remember { mutableStateOf<Vault?>(null) }
    var exists by remember { mutableStateOf(vaultExists(vaultFile.absolutePath)) }
    var master by remember { mutableStateOf("") }
    var status by remember { mutableStateOf("") }

    var host by remember { mutableStateOf("10.0.2.2") }
    var port by remember { mutableStateOf("2222") }
    var user by remember { mutableStateOf("uji") }
    var pass by remember { mutableStateOf("") }
    var keyPem by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf("") }
    var pending by remember { mutableStateOf<PendingTrust?>(null) }
    var busy by remember { mutableStateOf(false) }

    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        runCatching {
            ctx.contentResolver.openInputStream(uri)!!.use { input ->
                val tmp = File(dir, "vault.goshell.tmp")
                tmp.outputStream().use { input.copyTo(it) }
                tmp.renameTo(vaultFile)
            }
        }.onSuccess {
            vault = null; exists = vaultExists(vaultFile.absolutePath)
            status = "Vault diimpor. Masukkan master password."
        }.onFailure { status = "Impor gagal: ${it.message}" }
    }

    fun target() = SshTarget(
        hostname = host.trim(), port = (port.toIntOrNull() ?: 22).toUShort(), username = user.trim(),
        password = pass.ifEmpty { null }, privateKey = keyPem, passphrase = null,
        useAgent = false, proxy = null, jump = null,
    )

    fun testSftp() {
        busy = true; result = "Menyambung…"
        scope.launch {
            result = try {
                val c = SftpClient.connect(target())
                val home = c.home()
                val items = c.list(home)
                c.disconnect()
                c.close() // lepas handle Rust
                vault?.audit("ssh.connect", "${user}@${host}:${port}", "PoC Android SFTP", true)
                "✓ Login berhasil. $home (${items.size} entri)\n" +
                    items.take(20).joinToString("\n") { (if (it.isDir) "d " else "- ") + it.name }
            } catch (e: CoreException.UnknownHostKey) {
                pending = PendingTrust(e); "Server belum dikenal — verifikasi fingerprint."
            } catch (e: CoreException) {
                "✗ ${e.describe()}"
            } finally { busy = false }
        }
    }

    Column(Modifier.fillMaxSize().padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("GoShell Android — PoC Fase 0", style = MaterialTheme.typography.titleLarge)
        Text("goshell-core ${coreVersion()}", style = MaterialTheme.typography.bodySmall)

        HorizontalDivider()
        Text("Vault", style = MaterialTheme.typography.titleMedium)
        if (vault == null) {
            Text(if (exists) "Vault ditemukan di perangkat." else "Belum ada vault. Buat baru atau impor vault.goshell dari Windows.")
            OutlinedTextField(master, { master = it }, label = { Text("Master password") }, singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth())
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(enabled = master.isNotEmpty(), onClick = {
                    scope.launch {
                        status = try {
                            val v = withContext(Dispatchers.Default) {
                                if (exists) Vault.unlock(vaultFile.absolutePath, master) else Vault.create(vaultFile.absolutePath, master)
                            }
                            v.enableAudit(File(dir, "audit").absolutePath, 12u)
                            v.audit("vault.unlock", "android", "PoC", true)
                            vault = v; exists = true; master = ""
                            "✓ Vault terbuka: ${v.hosts().size} host, ${v.keys().size} key"
                        } catch (e: CoreException) { "✗ ${e.describe()}" }
                    }
                }) { Text(if (exists) "Buka" else "Buat") }
                OutlinedButton(onClick = { importer.launch(arrayOf("*/*")) }) { Text("Impor dari file") }
            }
        } else {
            val v = vault!!
            Text("Host di vault (ketuk untuk memakai):")
            v.hosts().forEach { h ->
                TextButton(onClick = {
                    host = h.hostname; port = h.port.toString(); user = h.username; pass = h.password ?: ""
                    keyPem = h.keyId?.let { id -> v.keys().firstOrNull { it.id == id }?.privateKey }
                }) { Text("${h.label}  ·  ${h.username}@${h.hostname}:${h.port}") }
            }
            OutlinedButton(onClick = { vault = null; keyPem = null; pass = "" }) { Text("Kunci vault") }
        }
        if (status.isNotEmpty()) Text(status)

        HorizontalDivider()
        Text("Tes SSH / SFTP (russh)", style = MaterialTheme.typography.titleMedium)
        OutlinedTextField(host, { host = it }, label = { Text("Host") }, singleLine = true, modifier = Modifier.fillMaxWidth())
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(port, { port = it }, label = { Text("Port") }, singleLine = true, modifier = Modifier.width(100.dp))
            OutlinedTextField(user, { user = it }, label = { Text("User") }, singleLine = true, modifier = Modifier.weight(1f))
        }
        OutlinedTextField(pass, { pass = it }, label = { Text("Password") }, singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
            modifier = Modifier.fillMaxWidth())
        if (keyPem != null) Text("Memakai SSH key dari vault", style = MaterialTheme.typography.bodySmall)
        Button(enabled = !busy, onClick = { testSftp() }) { Text("Sambung & daftar folder home") }
        if (result.isNotEmpty()) Text(result, fontFamily = FontFamily.Monospace)
    }

    pending?.let { p ->
        AlertDialog(
            onDismissRequest = { pending = null },
            title = { Text("Server belum dikenal") },
            text = {
                Text("${p.err.host}:${p.err.port}\n${p.err.algorithm}\n\nSHA256 fingerprint:\n${p.err.fingerprint}\n\n" +
                    "Cocokkan dengan fingerprint dari admin server sebelum melanjutkan.", fontFamily = FontFamily.Monospace)
            },
            confirmButton = {
                Button(onClick = {
                    knownHostsTrust(p.err.host, p.err.port, p.err.pubkey)
                    vault?.audit("hostkey.trusted", "${p.err.host}:${p.err.port}", p.err.fingerprint, true)
                    pending = null; testSftp()
                }) { Text("Percayai & lanjutkan") }
            },
            dismissButton = {
                TextButton(onClick = {
                    vault?.audit("hostkey.rejected", "${p.err.host}:${p.err.port}", p.err.fingerprint, true)
                    pending = null; result = "Dibatalkan."
                }) { Text("Batal") }
            },
        )
    }
}
