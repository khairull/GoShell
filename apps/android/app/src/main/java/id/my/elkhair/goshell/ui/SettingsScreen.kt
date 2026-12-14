package id.my.elkhair.goshell.ui

import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.core.BiometricUnlock
import id.my.elkhair.goshell.core.Prefs
import id.my.elkhair.goshell.core.SyncManager
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.Vault

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(app: GoShellApp, vault: Vault, onOpen: (String) -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val activity = LocalContext.current as FragmentActivity
    val scope = rememberCoroutineScope()
    val status by app.sync.status.collectAsState()
    var login by remember { mutableStateOf(false) }
    var account by remember { mutableStateOf(app.sync.accountLabel()) }
    var bio by remember { mutableStateOf(BiometricUnlock.isEnabled(activity)) }
    var info by remember { mutableStateOf<String?>(null) }
    var keyboard by remember { mutableStateOf(Prefs.keyboardMode(activity)) }
    var extraKeys by remember { mutableStateOf(Prefs.extraKeysMode(activity)) }
    var autoSudo by remember { mutableStateOf(Prefs.autoSudo(activity)) }
    var revealSecs by remember { mutableIntStateOf(Prefs.revealSeconds(activity)) }
    LaunchedEffect(Unit) {
        app.sync.refreshProfile()?.let { account = it }
    }

    Scaffold(topBar = {
        TopAppBar(title = { Text("Pengaturan") }, navigationIcon = { BackButton(onBack) }, actions = { id.my.elkhair.goshell.shots.ShotButton("Pengaturan") })
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            SectionCard("Sinkronisasi", Icons.Rounded.CloudSync, Brand.VioletLight) {
                if (account == null) {
                    Text("Belum terhubung — vault hanya ada di perangkat ini.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Button(onClick = { login = true }) { Icon(Icons.Rounded.Cloud, null); Spacer(Modifier.width(8.dp)); Text("Masuk GoCloud/Nextcloud") }
                } else {
                    SettingRow(Icons.Rounded.Cloud, "GoCloud/Nextcloud", account ?: "")
                    SettingRow(Icons.Rounded.Schedule, "Status", when (val s = status) {
                        SyncManager.Status.Off, SyncManager.Status.Idle -> "Siap"
                        SyncManager.Status.Syncing -> "Menyinkronkan…"
                        is SyncManager.Status.Done -> "Tersinkron " + DateUtils.getRelativeTimeSpanString(s.atMs)
                        SyncManager.Status.NeedsLogin -> "Login GoCloud/Nextcloud berakhir — masuk lagi"
                        SyncManager.Status.NeedsPassword -> "Master password diganti di perangkat lain"
                        is SyncManager.Status.Failed -> "Gagal: ${s.message}"
                    })
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = { app.sync.syncNow() }) { Icon(Icons.Rounded.Sync, null); Spacer(Modifier.width(8.dp)); Text("Sync") }
                        OutlinedButton(onClick = {
                            scope.launch {
                                app.sync.disconnect()
                                vault.audit("sync.disconnect", account ?: "", "GoCloud (Android)", true)
                                account = null
                            }
                        }) { Icon(Icons.Rounded.LinkOff, null); Spacer(Modifier.width(8.dp)); Text("Putuskan") }
                    }
                    if (status == SyncManager.Status.NeedsLogin) Button(onClick = { login = true }) { Text("Masuk lagi") }
                    if (status == SyncManager.Status.NeedsPassword) AdoptPassword(app)
                }
                HorizontalDivider()
                GoogleSection(app, vault)
            }

            SectionCard("Keamanan", Icons.Rounded.Shield, Brand.Success) {
                if (BiometricUnlock.isAvailable(activity)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.Fingerprint, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.width(12.dp))
                        Text("Buka dengan biometrik", Modifier.weight(1f))
                        Switch(checked = bio, onCheckedChange = { on ->
                            if (!on) {
                                BiometricUnlock.disable(activity); bio = false
                                vault.audit("vault.biometric", "", "dimatikan", true)
                            } else {
                                app.vaults.launchingExternal()
                                BiometricUnlock.enable(activity, vault.exportKey()) { r ->
                                    bio = r.isSuccess
                                    info = r.exceptionOrNull()?.let { "Gagal: ${it.message}" }
                                    vault.audit("vault.biometric", "", "diaktifkan", r.isSuccess)
                                }
                            }
                        })
                    }
                } else {
                    SettingRow(Icons.Rounded.Fingerprint, "Biometrik", "Biometrik kuat tidak tersedia di perangkat ini")
                }
                SettingRow(Icons.Rounded.LockClock, "Kunci otomatis", "1 menit di latar · 5 menit tanpa sentuhan")
                Picker(
                    "Lama kata sandi terlihat",
                    id.my.elkhair.goshell.core.RevealGuardState.CHOICES,
                    id.my.elkhair.goshell.core.RevealGuardState.CHOICES.firstOrNull { it.first == revealSecs }
                        ?: (60 to "1 menit"),
                    { it.second },
                ) {
                    revealSecs = it.first
                    Prefs.setRevealSeconds(activity, it.first)
                }
                if (id.my.elkhair.goshell.core.LocalNetwork.needed()) {
                    val main = activity as id.my.elkhair.goshell.MainActivity
                    val lanOk by main.localNetworkGranted
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.Lan, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text("Akses jaringan lokal", style = MaterialTheme.typography.bodyMedium)
                            Text(if (lanOk) "Diizinkan — server & GoCloud/Nextcloud di jaringan kantor bisa dijangkau" else "Ditolak — server di IP lokal/kantor tidak bisa dijangkau",
                                style = MaterialTheme.typography.bodySmall, color = if (lanOk) MaterialTheme.colorScheme.onSurfaceVariant else Brand.Warning)
                        }
                        if (!lanOk) FilledTonalButton(onClick = {
                            main.requestLocalNetwork()
                            // Bila sudah ditolak permanen, Android tidak menampilkan dialog lagi → buka info aplikasi
                            if (!androidx.core.app.ActivityCompat.shouldShowRequestPermissionRationale(main, id.my.elkhair.goshell.core.LocalNetwork.permissions().first()))
                                main.startActivity(android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", main.packageName, null)))
                        }) { Text("Izinkan") }
                    }
                }
                NavRow(Icons.Rounded.VerifiedUser, "Known Hosts", "Kunci server tepercaya (tersinkron)") { onOpen("knownhosts") }
                NavRow(Icons.Rounded.ReceiptLong, "Audit log", "Riwayat kejadian terenkripsi & berantai") { onOpen("audit") }
            }

            SectionCard("Terminal", Icons.Rounded.Keyboard, Brand.Orange) {
                Text("Keyboard layar", style = MaterialTheme.typography.labelLarge)
                Prefs.KeyboardMode.entries.forEach { m ->
                    Row(Modifier.fillMaxWidth().selectable(selected = keyboard == m, onClick = { keyboard = m; Prefs.setKeyboardMode(activity, m) }), verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(selected = keyboard == m, onClick = null)
                        Spacer(Modifier.width(8.dp)); Text(m.label, Modifier.padding(vertical = 10.dp))
                    }
                }
                Text("Baris tombol ekstra", style = MaterialTheme.typography.labelLarge)
                Prefs.ExtraKeysMode.entries.forEach { m ->
                    Row(Modifier.fillMaxWidth().selectable(selected = extraKeys == m, onClick = { extraKeys = m; Prefs.setExtraKeysMode(activity, m) }), verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(selected = extraKeys == m, onClick = null)
                        Spacer(Modifier.width(8.dp)); Text(m.label, Modifier.padding(vertical = 10.dp))
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 4.dp))
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Isi otomatis password sudo", style = MaterialTheme.typography.labelLarge)
                        Text(
                            "Kirim password host otomatis saat terminal menampilkan permintaan password sudo.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(checked = autoSudo, onCheckedChange = { autoSudo = it; Prefs.setAutoSudo(activity, it) })
                }
            }

            SectionCard("Skrinsut", Icons.Rounded.PhotoCamera, Brand.VioletLight) {
                var days by remember { mutableIntStateOf(id.my.elkhair.goshell.core.Prefs.shotRetentionDays(activity)) }
                var maxMb by remember { mutableIntStateOf(id.my.elkhair.goshell.core.Prefs.shotMaxMb(activity)) }
                Text(
                    "Ikon kamera di bilah atas memotret tampilan GoShell (di Terminal: terminal aktif + teks layarnya, rahasia yang dikenali disamarkan). " +
                        "Skrinsut disimpan terenkripsi dengan vault ini di perangkat; perlindungan layar sistem tetap aktif.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Picker("Masa simpan", listOf(30, 90, 180, 365, 0), days, { if (it == 0) "Selamanya" else "$it hari" }) {
                    days = it; id.my.elkhair.goshell.core.Prefs.setShotRetentionDays(activity, it)
                }
                Picker("Batas total", listOf(256, 512, 1024, 2048, 0), maxMb, { if (it == 0) "Tanpa batas" else if (it >= 1024) "${it / 1024} GB" else "$it MB" }) {
                    maxMb = it; id.my.elkhair.goshell.core.Prefs.setShotMaxMb(activity, it)
                }
                OutlinedButton(onClick = { onOpen("shots") }) { Icon(Icons.Rounded.Collections, null); Spacer(Modifier.width(8.dp)); Text("Galeri skrinsut") }
            }

            SectionCard("Tentang", Icons.Rounded.Info, Brand.Magenta) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Logo(40.dp); Spacer(Modifier.width(12.dp))
                    Column {
                        Text("GoShell untuk Android", style = MaterialTheme.typography.titleSmall)
                        val pkg = remember { activity.packageManager.getPackageInfo(activity.packageName, 0) }
                        val core = remember { runCatching { uniffi.goshell_core.coreVersion() }.getOrDefault("?") }
                        Text("Versi ${pkg.versionName} (${androidx.core.content.pm.PackageInfoCompat.getLongVersionCode(pkg)})",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text("Core $core", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Text("Terminal memakai pustaka Termux (Apache 2.0). Lisensi MIT.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            info?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }

    if (login) GoCloudLoginDialog(app.sync, onDone = {
        login = false
        account = app.sync.accountLabel()
        vault.audit("sync.connect", account ?: "", "GoCloud (Android)", true)
        app.sync.syncNow()
    }, onDismiss = { login = false })
}

@Composable
private fun AdoptPassword(app: GoShellApp) {
    val scope = rememberCoroutineScope()
    var pw by remember { mutableStateOf("") }
    var err by remember { mutableStateOf<String?>(null) }
    Text("Masukkan master password yang baru untuk melanjutkan sync.", style = MaterialTheme.typography.bodySmall)
    OutlinedTextField(
        pw, { pw = it }, label = { Text("Master password baru") }, singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
    )
    Button(onClick = {
        scope.launch {
            err = try {
                app.sync.adoptRemotePassword(pw); pw = ""; null
            } catch (e: CoreException) {
                describe(e)
            } catch (e: Exception) {
                e.message
            }
        }
    }) { Text("Lanjutkan") }
    err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
}

@Composable
private fun GoogleSection(app: GoShellApp, vault: Vault) {
    val activity = LocalContext.current as FragmentActivity
    val scope = rememberCoroutineScope()
    var enabled by remember { mutableStateOf(app.google.enabled) }
    val needsConsent by app.sync.googleNeedsConsent.collectAsState()
    var err by remember { mutableStateOf<String?>(null) }
    Text("Google Drive", style = MaterialTheme.typography.labelLarge)
    Text("Salinan vault terenkripsi di folder data app Google Drive (tidak terlihat di Drive biasa).", style = MaterialTheme.typography.bodySmall)
    if (!enabled || needsConsent) {
        Button(onClick = {
            err = null
            scope.launch {
                try {
                    app.vaults.launchingExternal()
                    app.google.authorizeInteractive(activity)
                    app.google.setEnabled(true); enabled = true
                    vault.audit("sync.connect", "Google Drive", "Android", true)
                    app.sync.syncNow()
                } catch (e: Exception) {
                    err = "Google: ${e.message} — pastikan OAuth Client ID Android GoShell sudah terdaftar."
                }
            }
        }) { Text(if (needsConsent && enabled) "Izinkan ulang Google Drive" else "Hubungkan Google Drive") }
    } else {
        Text("Terhubung.", style = MaterialTheme.typography.bodySmall)
        OutlinedButton(onClick = {
            app.google.setEnabled(false); enabled = false
            vault.audit("sync.disconnect", "Google Drive", "Android", true)
        }) { Text("Putuskan Google Drive") }
    }
    err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
}

@Composable
private fun SettingRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, value: String) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(12.dp))
        Column {
            Text(title, style = MaterialTheme.typography.bodyMedium)
            Text(value, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun NavRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, value: String, onClick: () -> Unit) {
    Surface(onClick = onClick, color = MaterialTheme.colorScheme.surfaceContainerHighest, shape = MaterialTheme.shapes.medium) {
        Row(Modifier.fillMaxWidth().padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, tint = Brand.VioletLight)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.bodyMedium)
                Text(value, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Icon(Icons.Rounded.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
