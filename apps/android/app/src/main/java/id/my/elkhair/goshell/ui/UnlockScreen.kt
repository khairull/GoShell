package id.my.elkhair.goshell.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
    /** Salinan vault dari cloud yang menunggu master password (perangkat baru). */
    var restoreBlob by remember { mutableStateOf<ByteArray?>(null) }
    val bioReady = exists && BiometricUnlock.isEnabled(activity) && BiometricUnlock.isAvailable(activity)
    val restoring = restoreBlob != null
    val creating = !exists && !restoring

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
        busy = true; status = "Mengunduh vault dari Nextcloud/GoCloud…"
        scope.launch {
            status = try {
                val blob = app.sync.fetchVault()
                if (blob == null) "Belum ada vault di cloud. Buat vault baru di sini atau sync dulu dari GoShell Windows."
                else { restoreBlob = blob; "Vault ditemukan. Masukkan master password vault tersebut." }
            } catch (e: CoreException) {
                describe(e)
            } finally {
                busy = false
            }
        }
    }

    fun submit() {
        if (creating && password != confirm) {
            status = "Kedua password tidak sama"
            return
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
    }

    fun restoreFromGoogle() {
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
    }

    LaunchedEffect(Unit) { if (bioReady) biometric() }

    val loginCard: @Composable (Modifier) -> Unit = { cardModifier ->
        Surface(
            modifier = cardModifier,
            shape = RoundedCornerShape(24.dp),
            color = Brand.Surface.copy(alpha = 0.92f),
            border = BorderStroke(1.dp, Brand.Outline.copy(alpha = 0.6f)),
            tonalElevation = 2.dp,
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 22.dp, vertical = 22.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        if (exists && !restoring) Icons.Rounded.Lock else Icons.Rounded.Shield,
                        contentDescription = null,
                        tint = Brand.VioletLight,
                        modifier = Modifier.size(20.dp),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        when {
                            restoring -> "Pulihkan vault dari cloud"
                            exists -> "Vault terkunci"
                            else -> "Buat atau pulihkan vault"
                        },
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
                var show by remember { mutableStateOf(false) }
                OutlinedTextField(
                    password, { password = it }, label = { Text("Master password") }, singleLine = true,
                    leadingIcon = { Icon(Icons.Rounded.Key, null) },
                    trailingIcon = {
                        IconButton(onClick = { show = !show }) {
                            Icon(if (show) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility, "Tampilkan")
                        }
                    },
                    shape = MaterialTheme.shapes.large,
                    visualTransformation = if (show) VisualTransformation.None else PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (creating) {
                    OutlinedTextField(
                        confirm, { confirm = it }, label = { Text("Ulangi master password") }, singleLine = true,
                        leadingIcon = { Icon(Icons.Rounded.Key, null) }, shape = MaterialTheme.shapes.large,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Text(
                        "Master password tidak bisa dipulihkan — simpan di tempat aman.",
                        style = MaterialTheme.typography.bodySmall,
                        color = Brand.Warning,
                    )
                }
                Button(
                    enabled = !busy && password.isNotEmpty() && (!creating || confirm.isNotEmpty()),
                    modifier = Modifier.fillMaxWidth().height(50.dp),
                    shape = MaterialTheme.shapes.large,
                    onClick = { submit() },
                ) {
                    if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                    else Icon(if (restoring) Icons.Rounded.CloudDownload else if (exists) Icons.Rounded.LockOpen else Icons.Rounded.AddModerator, null)
                    Spacer(Modifier.width(10.dp))
                    Text(if (restoring) "Pulihkan" else if (exists) "Buka vault" else "Buat vault")
                }
                if (bioReady) {
                    FilledTonalButton(
                        enabled = !busy,
                        onClick = { biometric() },
                        modifier = Modifier.fillMaxWidth().height(48.dp),
                        shape = MaterialTheme.shapes.large,
                    ) {
                        Icon(Icons.Rounded.Fingerprint, null)
                        Spacer(Modifier.width(10.dp))
                        Text("Buka dengan biometrik")
                    }
                }
                if (!exists && !restoring) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 4.dp)) {
                        HorizontalDivider(Modifier.weight(1f), color = Brand.Outline.copy(alpha = 0.6f))
                        Text("  atau  ", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        HorizontalDivider(Modifier.weight(1f), color = Brand.Outline.copy(alpha = 0.6f))
                    }
                    OutlinedButton(
                        enabled = !busy,
                        modifier = Modifier.fillMaxWidth().height(46.dp),
                        shape = MaterialTheme.shapes.large,
                        onClick = { if (app.sync.account() != null) fetchFromCloud() else login = true },
                    ) {
                        Icon(Icons.Rounded.Cloud, null)
                        Spacer(Modifier.width(10.dp))
                        Text("Pulihkan dari Nextcloud/GoCloud")
                    }
                    OutlinedButton(
                        enabled = !busy,
                        modifier = Modifier.fillMaxWidth().height(46.dp),
                        shape = MaterialTheme.shapes.large,
                        onClick = { restoreFromGoogle() },
                    ) {
                        Icon(Icons.Rounded.AddToDrive, null)
                        Spacer(Modifier.width(10.dp))
                        Text("Pulihkan dari Google Drive")
                    }
                }
                status?.let {
                    val ok = (restoring && it.startsWith("Vault ditemukan")) || busy
                    Text(it, color = if (ok) Brand.VioletLight else MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }

    // Latar gradien lembut selaras merek GoShell
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(listOf(Color(0xFF261442), Brand.Bg, Brand.Bg)))
            .systemBarsPadding()
            .imePadding(),
    ) {
        val isWide = maxWidth >= 600.dp || (maxWidth > maxHeight && maxWidth >= 520.dp)
        if (isWide) {
            // Mode tablet / landscape: dua kolom proporsional (kiri brand & info, kanan kartu login)
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(horizontal = 36.dp, vertical = 20.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(32.dp, Alignment.CenterHorizontally),
            ) {
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .widthIn(max = 380.dp)
                        .verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Logo(68.dp)
                        Text(
                            "GoShell",
                            style = TextStyle(brush = Brand.Gradient, fontSize = 36.sp, fontWeight = FontWeight.Bold),
                        )
                    }
                    Text(
                        "Kelola server SSH, transfer berkas SFTP, port forwarding, dan database langsung dari perangkat Anda dengan sinkronisasi terenkripsi end-to-end.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 4.dp)) {
                        FeatureRow(Icons.Rounded.Terminal, Brand.VioletLight, "Terminal SSH & SFTP", "Sesi stabil di latar belakang dengan transfer berkas cepat")
                        FeatureRow(Icons.Rounded.SwapHoriz, Brand.Orange, "Port Forwarding & Database", "Tunnel -L/-R/-D dan akses basis data tanpa konfigurasi rumit")
                        FeatureRow(Icons.Rounded.CloudSync, Brand.Success, "Sinkronisasi Lintas Perangkat", "Tersinkron aman lewat Nextcloud/GoCloud dan Google Drive")
                    }
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .verticalScroll(rememberScrollState()),
                    contentAlignment = Alignment.Center,
                ) {
                    loginCard(Modifier.widthIn(max = 420.dp).fillMaxWidth())
                }
            }
        } else {
            // Mode portrait (HP & tablet vertikal): satu kolom bersih terpusat dengan kartu form
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp, vertical = 24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    modifier = Modifier.widthIn(max = 420.dp).fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Logo(80.dp)
                    Text(
                        "GoShell",
                        style = TextStyle(brush = Brand.Gradient, fontSize = 32.sp, fontWeight = FontWeight.Bold),
                    )
                    Spacer(Modifier.height(2.dp))
                    loginCard(Modifier.fillMaxWidth())
                }
            }
        }
    }

    if (login) GoCloudLoginDialog(app.sync, onDone = { login = false; fetchFromCloud() }, onDismiss = { login = false })
}

@Composable
private fun FeatureRow(icon: ImageVector, tint: Color, title: String, subtitle: String) {
    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        IconBadge(icon, tint, size = 34.dp)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
            Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
