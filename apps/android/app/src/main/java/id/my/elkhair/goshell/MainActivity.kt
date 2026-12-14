package id.my.elkhair.goshell

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material.icons.rounded.Lan
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import id.my.elkhair.goshell.core.HostTargets
import id.my.elkhair.goshell.core.Prefs
import id.my.elkhair.goshell.terminal.TerminalScreen
import id.my.elkhair.goshell.ui.*
import uniffi.goshell_core.DbConnection
import uniffi.goshell_core.Host

/** FragmentActivity: dibutuhkan BiometricPrompt & Google Authorization. */
class MainActivity : FragmentActivity() {
    private val app get() = application as GoShellApp

    private val notifPermission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}
    private val localNetPermission = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        localNetworkGranted.value = id.my.elkhair.goshell.core.LocalNetwork.granted(this)
    }
    val localNetworkGranted = mutableStateOf(true)

    /** Android 16+: minta izin akses jaringan lokal (server/GoCloud di IP privat kantor). */
    fun requestLocalNetwork() {
        val p = id.my.elkhair.goshell.core.LocalNetwork.permissions()
        if (p.isNotEmpty()) { app.vaults.launchingExternal(); localNetPermission.launch(p) }
    }

    override fun onResume() {
        super.onResume()
        localNetworkGranted.value = id.my.elkhair.goshell.core.LocalNetwork.granted(this)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Blokir screenshot / rekam layar / pratinjau recents (RANCANGAN-ANDROID §6.2)
        // (Build debug saja: `--ez goshell.screenshots true` untuk meninjau desain; rilis selalu FLAG_SECURE)
        val debuggable = (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
        if (!(debuggable && intent.getBooleanExtra("goshell.screenshots", false))) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        // Uji (build debug saja): server GoCloud tiruan
        intent.getStringExtra("goshell.server")?.let { Prefs.setDebugServer(this, it) }
        app.google.attach(this)
        setContent {
            GoShellTheme {
                Surface(color = MaterialTheme.colorScheme.background) { Root(app, requestNotifications = ::requestNotifications) }
            }
        }
    }

    /** Android 13+: notifikasi foreground service (sesi tetap hidup di latar). Diminta saat sesi pertama dibuka. */
    private fun requestNotifications() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) notifPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    override fun onUserInteraction() {
        super.onUserInteraction()
        app.vaults.touch()
    }
}

private sealed interface Page {
    data object Main : Page
    data object Terminal : Page
    data object Settings : Page
    data object Team : Page
    data object ApiClient : Page
    data object KnownHosts : Page
    data object Audit : Page
    data object Shots : Page
    data class EditHost(val host: Host) : Page
    data class Sftp(val host: Host) : Page
    data class Info(val host: Host) : Page
    data class EditDb(val conn: DbConnection) : Page
    data class Db(val conn: DbConnection) : Page
}

@Composable
private fun Root(app: GoShellApp, requestNotifications: () -> Unit) {
    val vault by app.vaults.vault.collectAsState()
    var page by remember { mutableStateOf<Page>(Page.Main) }
    var tab by remember { mutableStateOf(MainTab.HOSTS) }
    val sessions by app.sessions.sessions.collectAsState()
    val v = vault
    if (v == null) {
        // Halaman berisi data vault tidak dipulihkan setelah terkunci (terminal yang berjalan tetap)
        if (page != Page.Terminal) page = Page.Main
        UnlockScreen(app)
        return
    }
    val wide = LocalConfiguration.current.screenWidthDp >= 840
    LocalNetworkPrompt()
    val back = { page = Page.Main }
    val trusted = { app.sync.syncNow() }
    val context = androidx.compose.ui.platform.LocalContext.current
    // Pemeliharaan skrinsut (masa simpan & batas ukuran) sekali per buka vault
    LaunchedEffect(v) {
        val n = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            app.screenshots.cleanup(Prefs.shotRetentionDays(context), Prefs.shotMaxMb(context))
        }
        if (n > 0) v.audit("screenshot.cleanup", "", "$n berkas", true)
    }

    fun openHost(a: HostAction) {
        when (a) {
            is HostAction.Terminal -> {
                app.sessions.open(
                    a.host.label.ifBlank { a.host.hostname },
                    HostTargets.target(v, a.host),
                    themeName = a.host.terminalTheme,
                    onSudoAudit = { mode -> v.audit("sudo.autofill", "${a.host.username}@${a.host.hostname}", mode, true) },
                )
                v.audit("ssh.open.android", "${a.host.username}@${a.host.hostname}:${a.host.port}", a.host.label, true)
                requestNotifications()
                if (!wide) page = Page.Terminal
            }
            is HostAction.Sftp -> page = Page.Sftp(a.host)
            is HostAction.Info -> page = Page.Info(a.host)
            is HostAction.Edit -> page = Page.EditHost(a.host)
        }
    }

    id.my.elkhair.goshell.shots.ShotRoot(app.screenshots, v, openGallery = { page = Page.Shots }) {
    when (val p = page) {
        Page.Shots -> id.my.elkhair.goshell.ui.ShotsScreen(app, v, onBack = back)
        Page.Terminal -> {
            BackHandler(onBack = back)
            TerminalScreen(app.sessions, v, onBack = back, onTrusted = trusted)
        }
        Page.Settings -> SettingsScreen(app, v, onOpen = { page = when (it) { "audit" -> Page.Audit; "shots" -> Page.Shots; else -> Page.KnownHosts } }, onBack = back)
        Page.Team -> TeamScreen(app, v, onChanged = trusted, onBack = back)
        Page.ApiClient -> ApiClientScreen(v, onChanged = trusted, onBack = back)
        Page.KnownHosts -> KnownHostsScreen(v, onChanged = trusted, onBack = { page = Page.Settings })
        Page.Audit -> AuditScreen(v, onBack = { page = Page.Settings })
        is Page.EditHost -> HostEditor(v, p.host, onSaved = { trusted(); back() }, onBack = back)
        is Page.Sftp -> SftpScreen(p.host.label.ifBlank { p.host.hostname }, HostTargets.target(v, p.host), onTrusted = trusted, onBack = back)
        is Page.Info -> ServerInfoScreen(p.host.label.ifBlank { p.host.hostname }, HostTargets.target(v, p.host), onTrusted = trusted, onBack = back)
        is Page.EditDb -> DbEditor(v, p.conn, onDone = { trusted(); back() })
        is Page.Db -> DbClientScreen(v, p.conn, onTrusted = trusted, onBack = back)
        Page.Main -> {
            val main = @Composable { mod: Modifier ->
                androidx.compose.foundation.layout.Box(mod) {
                    MainScreen(
                        app, v, tab, onTab = { tab = it }, onHost = ::openHost,
                        onDb = { c, edit -> page = if (edit) Page.EditDb(c) else Page.Db(c) },
                        onOpenTerminal = if (wide) null else ({ page = Page.Terminal }),
                        onSettings = { page = Page.Settings },
                        onTeam = { page = Page.Team },
                        onApiClient = { page = Page.ApiClient },
                    )
                }
            }
            // Tablet / layar lebar: daftar di kiri (bisa digeser perbesar/perkecil), terminal di kanan.
            // Jika digeser mendekati ujung kiri (< 160dp), menyusut jadi bilah ikon host saja.
            if (wide && sessions.isNotEmpty()) {
                var leftWidthDp by rememberSaveable { mutableFloatStateOf(340f) }
                var dragging by remember { mutableStateOf(false) }
                val density = LocalDensity.current
                BoxWithConstraints(Modifier.fillMaxSize()) {
                    val minRail = 72f
                    val compactThreshold = 160f
                    val minFull = 270f
                    val maxLeft = (maxWidth.value * 0.62f).coerceAtLeast(minFull)
                    val curWidth = leftWidthDp.coerceIn(minRail, maxLeft)
                    val isCompact = curWidth < compactThreshold
                    Row(Modifier.fillMaxSize()) {
                        if (isCompact) {
                            Box(Modifier.width(curWidth.dp).fillMaxHeight()) {
                                CompactHostsRail(
                                    app = app,
                                    vault = v,
                                    onHost = ::openHost,
                                    onExpand = { leftWidthDp = 340f.coerceAtMost(maxLeft) },
                                    onSettings = { page = Page.Settings },
                                )
                            }
                        } else {
                            main(Modifier.width(curWidth.dp).fillMaxHeight())
                        }
                        // Pegangan geser split layar (seret kiri/kanan, ketuk 2x untuk ringkas/perlebar)
                        Box(
                            modifier = Modifier
                                .width(16.dp)
                                .fillMaxHeight()
                                .background(MaterialTheme.colorScheme.surfaceContainerLowest)
                                .pointerInput(maxLeft) {
                                    detectTapGestures(onDoubleTap = {
                                        leftWidthDp = if (leftWidthDp < compactThreshold) 340f.coerceAtMost(maxLeft) else minRail
                                    })
                                }
                                .pointerInput(maxLeft) {
                                    detectHorizontalDragGestures(
                                        onDragStart = { dragging = true },
                                        onDragCancel = { dragging = false },
                                        onDragEnd = {
                                            dragging = false
                                            leftWidthDp = when {
                                                leftWidthDp < compactThreshold -> minRail
                                                leftWidthDp < minFull -> minFull
                                                else -> leftWidthDp.coerceIn(minFull, maxLeft)
                                            }
                                        },
                                        onHorizontalDrag = { change, dragAmount ->
                                            change.consume()
                                            val deltaDp = with(density) { dragAmount.toDp().value }
                                            leftWidthDp = (leftWidthDp + deltaDp).coerceIn(minRail, maxLeft)
                                        },
                                    )
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            VerticalDivider(color = if (dragging) Brand.VioletLight else Brand.Outline.copy(alpha = 0.6f))
                            Box(
                                Modifier
                                    .width(4.dp)
                                    .height(44.dp)
                                    .background(
                                        if (dragging) Brand.VioletLight else Brand.Outline,
                                        RoundedCornerShape(2.dp),
                                    ),
                            )
                        }
                        Box(Modifier.weight(1f).fillMaxHeight()) {
                            TerminalScreen(
                                app.sessions, v, onBack = {}, onTrusted = trusted,
                                onToggleSidebar = { leftWidthDp = if (leftWidthDp < compactThreshold) 340f.coerceAtMost(maxLeft) else minRail },
                            )
                        }
                    }
                }
            } else main(Modifier.fillMaxSize())
        }
    }
    }
}

/** Sekali setelah vault dibuka (Android 16+): jelaskan lalu minta izin akses jaringan lokal. */
@Composable
private fun LocalNetworkPrompt() {
    val activity = androidx.compose.ui.platform.LocalContext.current as MainActivity
    val granted by activity.localNetworkGranted
    val sp = remember { activity.getSharedPreferences("ui", android.content.Context.MODE_PRIVATE) }
    var show by remember { mutableStateOf(id.my.elkhair.goshell.core.LocalNetwork.needed() && !sp.getBoolean("localNetAsked", false)) }
    if (!show || granted && id.my.elkhair.goshell.core.LocalNetwork.granted(activity)) return
    androidx.compose.material3.AlertDialog(
        onDismissRequest = { show = false; sp.edit().putBoolean("localNetAsked", true).apply() },
        icon = { androidx.compose.material3.Icon(androidx.compose.material.icons.Icons.Rounded.Lan, null) },
        title = { androidx.compose.material3.Text("Akses jaringan lokal") },
        text = {
            androidx.compose.material3.Text(
                "Android 16+ memblokir aplikasi menjangkau alamat jaringan lokal/kantor (10.x, 172.16.x, 192.168.x) " +
                    "tanpa izin. GoShell membutuhkannya untuk server SSH di LAN dan GoCloud/Nextcloud yang diakses lewat jaringan internal. " +
                    "Izin ini tidak dipakai untuk lokasi."
            )
        },
        confirmButton = {
            androidx.compose.material3.Button(onClick = {
                show = false; sp.edit().putBoolean("localNetAsked", true).apply(); activity.requestLocalNetwork()
            }) { androidx.compose.material3.Text("Izinkan") }
        },
        dismissButton = {
            androidx.compose.material3.TextButton(onClick = { show = false; sp.edit().putBoolean("localNetAsked", true).apply() }) {
                androidx.compose.material3.Text("Nanti")
            }
        },
    )
}
