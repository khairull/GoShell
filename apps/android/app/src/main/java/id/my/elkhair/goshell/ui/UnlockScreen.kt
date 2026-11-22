package id.my.elkhair.goshell.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.background
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.core.BiometricUnlock
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException

@Composable
fun UnlockScreen(app: GoShellApp) {
    val vaults = app.vaults
    val activity = LocalContext.current as FragmentActivity
    val scope = rememberCoroutineScope()
    var exists by remember { mutableStateOf(vaults.exists) }
    var password by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf("") }
    var status by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var login by remember { mutableStateOf(false) }
    /** Salinan vault dari GoCloud yang menunggu master password (perangkat baru). */
    var restoreBlob by remember { mutableStateOf<ByteArray?>(null) }
    val bioReady = exists && BiometricUnlock.isEnabled(activity) && BiometricUnlock.isAvailable(activity)
    val restoring = restoreBlob != null

    fun biometric() {
        BiometricUnlock.unlock(activity, onKey = { key ->
            busy = true
            scope.launch {
                status = try {
                    vaults.unlockWithKey(key); null
                } catch (e: CoreException) {
                    describe(e)
                } finally {
                    busy = false
                }
            }
        }, onError = { status = it })
    }

    fun fetchFromCloud() {
        busy = true; status = "Mengunduh vault dari GoCloud…"
        scope.launch {
            status = try {
                val blob = app.sync.fetchVault()
                if (blob == null) "Belum ada vault di GoCloud. Buat vault baru di sini atau sync dulu dari GoShell Windows."
                else { restoreBlob = blob; "Vault ditemukan. Masukkan master password vault tersebut." }
            } catch (e: CoreException) {
                describe(e)
            } finally {
                busy = false
            }
        }
    }

    LaunchedEffect(Unit) { if (bioReady) biometric() }

    // Latar: cahaya ungu lembut dari atas (selaras logo)
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0xFF2A1748), Brand.Bg, Brand.Bg)))) {
    Column(
        Modifier.fillMaxSize().systemBarsPadding().imePadding().padding(24.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.height(40.dp))
        Logo(112.dp)
        Text("GoShell", style = TextStyle(brush = Brand.Gradient, fontSize = 36.sp, fontWeight = FontWeight.Bold))
        Text("Klien SSH aman · vault terenkripsi", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(if (exists && !restoring) Icons.Rounded.Lock else Icons.Rounded.Shield, null, tint = Brand.VioletLight, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                when {
                    restoring -> "Pulihkan vault dari cloud"
                    exists -> "Vault terkunci"
                    else -> "Buat vault baru, atau pulihkan dari cloud"
                },
                style = MaterialTheme.typography.titleMedium,
            )
        }
        var show by remember { mutableStateOf(false) }
        OutlinedTextField(
            password, { password = it }, label = { Text("Master password") }, singleLine = true,
            leadingIcon = { Icon(Icons.Rounded.Key, null) },
            trailingIcon = {
                IconButton(onClick = { show = !show }) { Icon(if (show) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility, "Tampilkan") }
            },
            shape = MaterialTheme.shapes.large,
            visualTransformation = if (show) androidx.compose.ui.text.input.VisualTransformation.None else PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
            modifier = Modifier.fillMaxWidth(),
        )
        val creating = !exists && !restoring
        if (creating) {
            OutlinedTextField(
                confirm, { confirm = it }, label = { Text("Ulangi master password") }, singleLine = true,
                leadingIcon = { Icon(Icons.Rounded.Key, null) }, shape = MaterialTheme.shapes.large,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth(),
            )
            Text("Master password tidak bisa dipulihkan — simpan di tempat aman.", style = MaterialTheme.typography.bodySmall, color = Brand.Warning)
        }
        Button(
            enabled = !busy && password.isNotEmpty() && (!creating || confirm.isNotEmpty()),
            modifier = Modifier.fillMaxWidth().height(52.dp),
            shape = MaterialTheme.shapes.large,
            onClick = {
                if (creating && password != confirm) {
                    status = "Kedua password tidak sama"
                    return@Button
                }
                busy = true
                status = "Membuka vault…"
                scope.launch {
                    status = try {
                        val blob = restoreBlob
                        if (blob != null) {
                            vaults.restore(blob, password)
                            restoreBlob = null
                        } else {
                            vaults.unlockWithPassword(password)
                        }
                        password = ""; confirm = ""
                        null
                    } catch (e: CoreException) {
                        describe(e)
                    } finally {
                        busy = false
                        exists = vaults.exists
                    }
                }
            },
        ) {
            if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
            else Icon(if (restoring) Icons.Rounded.CloudDownload else if (exists) Icons.Rounded.LockOpen else Icons.Rounded.AddModerator, null)
            Spacer(Modifier.width(10.dp))
            Text(if (restoring) "Pulihkan" else if (exists) "Buka vault" else "Buat vault")
        }
        if (bioReady) FilledTonalButton(enabled = !busy, onClick = { biometric() }, modifier = Modifier.fillMaxWidth().height(52.dp), shape = MaterialTheme.shapes.large) {
            Icon(Icons.Rounded.Fingerprint, null); Spacer(Modifier.width(10.dp)); Text("Buka dengan biometrik")
        }
        if (!exists && !restoring) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 8.dp)) {
                HorizontalDivider(Modifier.weight(1f)); Text("  atau  ", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant); HorizontalDivider(Modifier.weight(1f))
            }
            OutlinedButton(enabled = !busy, modifier = Modifier.fillMaxWidth().height(48.dp), shape = MaterialTheme.shapes.large, onClick = {
                if (app.sync.account() != null) fetchFromCloud() else login = true
            }) { Icon(Icons.Rounded.Cloud, null); Spacer(Modifier.width(10.dp)); Text("Pulihkan dari GoCloud") }
            OutlinedButton(enabled = !busy, modifier = Modifier.fillMaxWidth().height(48.dp), shape = MaterialTheme.shapes.large, onClick = {
                busy = true; status = "Menghubungi Google…"
                scope.launch {
                    status = try {
                        val token = app.google.authorizeInteractive(activity)
                        val blob = app.sync.fetchVaultGoogle(token)
                        if (blob == null) "Belum ada vault di Google Drive."
                        else { app.google.setEnabled(true); restoreBlob = blob; "Vault ditemukan. Masukkan master password vault tersebut." }
                    } catch (e: CoreException) {
                        describe(e)
                    } catch (e: Exception) {
                        "Google: ${e.message}"
                    } finally { busy = false }
                }
            }) { Icon(Icons.Rounded.AddToDrive, null); Spacer(Modifier.width(10.dp)); Text("Pulihkan dari Google Drive") }
        }
        status?.let {
            val ok = (restoring && it.startsWith("Vault ditemukan")) || busy
            Text(it, color = if (ok) Brand.VioletLight else MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        }
    }
    }

    if (login) GoCloudLoginDialog(app.sync, onDone = { login = false; fetchFromCloud() }, onDismiss = { login = false })
}
