package id.my.elkhair.goshell

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.*
import androidx.compose.material.icons.rounded.Lan
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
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
    data object KnownHosts : Page
    data object Audit : Page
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

    fun openHost(a: HostAction) {
        when (a) {
            is HostAction.Terminal -> {
                app.sessions.open(a.host.label.ifBlank { a.host.hostname }, HostTargets.target(v, a.host))
                v.audit("ssh.open.android", "${a.host.username}@${a.host.hostname}:${a.host.port}", a.host.label, true)
                requestNotifications()
                if (!wide) page = Page.Terminal
            }
            is HostAction.Sftp -> page = Page.Sftp(a.host)
            is HostAction.Info -> page = Page.Info(a.host)
            is HostAction.Edit -> page = Page.EditHost(a.host)
        }
    }

    when (val p = page) {
        Page.Terminal -> {
            BackHandler(onBack = back)
            TerminalScreen(app.sessions, v, onBack = back, onTrusted = trusted)
        }
        Page.Settings -> SettingsScreen(app, v, onOpen = { page = if (it == "audit") Page.Audit else Page.KnownHosts }, onBack = back)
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
                    )
                }
            }
            // Tablet / layar lebar: daftar di kiri, terminal di kanan
            if (wide && sessions.isNotEmpty()) Row(Modifier.fillMaxSize()) {
                main(Modifier.weight(0.38f))
                VerticalDivider()
                androidx.compose.foundation.layout.Box(Modifier.weight(0.62f)) {
                    TerminalScreen(app.sessions, v, onBack = {}, onTrusted = trusted)
                }
            } else main(Modifier.fillMaxSize())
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
                    "tanpa izin. GoShell membutuhkannya untuk server SSH di LAN dan GoCloud yang diakses lewat jaringan internal. " +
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
