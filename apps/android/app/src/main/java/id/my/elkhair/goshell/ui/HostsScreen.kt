package id.my.elkhair.goshell.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.core.SyncManager
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.launch
import uniffi.goshell_core.DbConnection
import uniffi.goshell_core.Host
import uniffi.goshell_core.Vault
import uniffi.goshell_core.netTcpProbe

fun parseColor(hex: String): Color =
    runCatching { Color(android.graphics.Color.parseColor(hex)) }.getOrDefault(Color(0xFF8B5CF6))

enum class MainTab(val label: String, val icon: ImageVector) {
    HOSTS("Host", Icons.Rounded.Dns),
    SNIPPETS("Snippet", Icons.Rounded.Bolt),
    FORWARDS("Forward", Icons.Rounded.SwapHoriz),
    DATABASES("Database", Icons.Rounded.Storage),
    TOOLS("Alat", Icons.Rounded.NetworkCheck),
}

/** Aksi pada host dari daftar. */
sealed interface HostAction {
    data class Terminal(val host: Host) : HostAction
    data class Sftp(val host: Host) : HostAction
    data class Info(val host: Host) : HostAction
    data class Edit(val host: Host) : HostAction
}

/** Ikon sesuai OS server yang terdeteksi (atau ikon server umum). */
fun osIcon(os: String?): ImageVector {
    val o = os?.lowercase() ?: return Icons.Rounded.Terminal
    return when {
        "windows" in o -> Icons.Rounded.Window
        "mac" in o || "darwin" in o -> Icons.Rounded.LaptopMac
        "android" in o -> Icons.Rounded.Android
        "router" in o || "mikrotik" in o || "openwrt" in o -> Icons.Rounded.Router
        else -> Icons.Rounded.Terminal
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(
    app: GoShellApp,
    vault: Vault,
    tab: MainTab,
    onTab: (MainTab) -> Unit,
    onHost: (HostAction) -> Unit,
    onDb: (DbConnection, edit: Boolean) -> Unit,
    onOpenTerminal: (() -> Unit)?,
    onSettings: () -> Unit,
    onTeam: () -> Unit = {},
    onApiClient: () -> Unit = {},
) {
    val revision by app.sync.revision.collectAsState()
    var localRev by remember { mutableIntStateOf(0) }
    val rev = revision + localRev
    val syncStatus by app.sync.status.collectAsState()
    val open by app.sessions.sessions.collectAsState()
    var menu by remember { mutableStateOf(false) }
    val changed = { localRev++; app.sync.syncNow() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { BrandTitle() },
                actions = {
                    id.my.elkhair.goshell.shots.ShotButton(tab.label)
                    if (open.isNotEmpty() && onOpenTerminal != null) {
                        BadgedBox(badge = { Badge(containerColor = Brand.Orange) { Text("${open.size}") } }, modifier = Modifier.padding(end = 8.dp)) {
                            IconButton(onClick = onOpenTerminal) { Icon(Icons.Rounded.Terminal, "Terminal terbuka") }
                        }
                    }
                    SyncIcon(syncStatus) { app.sync.syncNow() }
                    IconButton(onClick = onTeam) { Icon(Icons.Rounded.Groups, "Team", tint = Brand.VioletLight) }
                    IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "Menu") }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("Team") }, leadingIcon = { Icon(Icons.Rounded.Groups, null) }, onClick = { menu = false; onTeam() })
                        DropdownMenuItem(text = { Text("API Client") }, leadingIcon = { Icon(Icons.Rounded.Api, null) }, onClick = { menu = false; onApiClient() })
                        HorizontalDivider()
                        DropdownMenuItem(text = { Text("Sync sekarang") }, leadingIcon = { Icon(Icons.Rounded.Sync, null) }, onClick = { menu = false; app.sync.syncNow() })
                        DropdownMenuItem(text = { Text("Pengaturan") }, leadingIcon = { Icon(Icons.Rounded.Settings, null) }, onClick = { menu = false; onSettings() })
                        HorizontalDivider()
                        DropdownMenuItem(text = { Text("Kunci vault") }, leadingIcon = { Icon(Icons.Rounded.Lock, null) }, onClick = { menu = false; app.vaults.lock() })
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        bottomBar = {
            NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
                MainTab.entries.forEach { t ->
                    NavigationBarItem(
                        selected = t == tab, onClick = { onTab(t) },
                        icon = { Icon(t.icon, contentDescription = t.label) }, label = { Text(t.label) },
                        colors = NavigationBarItemDefaults.colors(indicatorColor = MaterialTheme.colorScheme.primaryContainer),
                    )
                }
            }
        },
        floatingActionButton = {
            if (tab == MainTab.HOSTS) ExtendedFloatingActionButton(
                onClick = { onHost(HostAction.Edit(newHost())) },
                icon = { Icon(Icons.Rounded.Add, null) }, text = { Text("Host") },
                containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        },
    ) { pad ->
        Column(Modifier.padding(pad).fillMaxSize()) {
            SyncBanner(syncStatus, onSettings)
            when (tab) {
                MainTab.HOSTS -> HostsPane(vault, rev, onHost)
                MainTab.SNIPPETS -> SnippetsPane(vault, rev, changed)
                MainTab.FORWARDS -> ForwardsPane(app, vault, rev, changed)
                MainTab.DATABASES -> DatabasesPane(vault, rev, onOpen = { onDb(it, false) }, onEdit = { onDb(it, true) })
                MainTab.TOOLS -> ToolsPane()
            }
        }
    }
}

@Composable
private fun SyncIcon(s: SyncManager.Status, onClick: () -> Unit) {
    val (icon, tint) = when (s) {
        SyncManager.Status.Off -> Icons.Rounded.CloudOff to MaterialTheme.colorScheme.onSurfaceVariant
        SyncManager.Status.Syncing -> Icons.Rounded.CloudSync to Brand.VioletLight
        is SyncManager.Status.Done, SyncManager.Status.Idle -> Icons.Rounded.CloudDone to Brand.Success
        else -> Icons.Rounded.CloudOff to Brand.Danger
    }
    IconButton(onClick = onClick) { Icon(icon, "Status sync", tint = tint) }
}

@Composable
private fun SyncBanner(s: SyncManager.Status, onSettings: () -> Unit) {
    when (s) {
        SyncManager.Status.Syncing -> LinearProgressIndicator(Modifier.fillMaxWidth(), color = Brand.Magenta)
        SyncManager.Status.NeedsLogin, SyncManager.Status.NeedsPassword, is SyncManager.Status.Failed -> {
            val msg = when (s) {
                SyncManager.Status.NeedsLogin -> "Login sync berakhir — ketuk untuk masuk lagi"
                SyncManager.Status.NeedsPassword -> "Master password diganti di perangkat lain — ketuk untuk melanjutkan"
                is SyncManager.Status.Failed -> "Sync gagal: ${s.message}"
                else -> ""
            }
            Surface(
                color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.35f),
                shape = MaterialTheme.shapes.medium,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).clickable(onClick = onSettings),
            ) {
                Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.CloudOff, null, tint = Brand.Danger)
                    Spacer(Modifier.width(10.dp))
                    Text(msg, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        else -> {}
    }
}

/**
 * Bilah ringkas (ikon host saja) saat panel kiri split-screen tablet digeser mendekati ujung kiri.
 * Ketuk ikon host untuk membuka terminal, tahan untuk aksi (SFTP / Info / Ubah), atau ketuk panah untuk melebarkan lagi.
 */
@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3Api::class)
@Composable
fun CompactHostsRail(
    app: GoShellApp,
    vault: Vault,
    onHost: (HostAction) -> Unit,
    onExpand: () -> Unit,
    onSettings: () -> Unit,
) {
    val revision by app.sync.revision.collectAsState()
    val hosts = remember(revision) { vault.hosts() }
    var actions by remember { mutableStateOf<Host?>(null) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .systemBarsPadding()
            .padding(vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        IconButton(onClick = onExpand) {
            Icon(Icons.Rounded.ChevronRight, contentDescription = "Perlebar daftar host", tint = Brand.VioletLight)
        }
        HorizontalDivider(Modifier.padding(horizontal = 12.dp, vertical = 4.dp), color = Brand.Outline.copy(alpha = 0.5f))
        LazyColumn(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            items(hosts, key = { it.id }) { h ->
                Box(
                    modifier = Modifier.combinedClickable(
                        onClick = { onHost(HostAction.Terminal(h)) },
                        onLongClick = { actions = h },
                    ),
                    contentAlignment = Alignment.Center,
                ) {
                    IconBadge(osIcon(h.os), parseColor(h.color), 44.dp)
                }
            }
        }
        HorizontalDivider(Modifier.padding(horizontal = 12.dp, vertical = 4.dp), color = Brand.Outline.copy(alpha = 0.5f))
        IconButton(onClick = { onHost(HostAction.Edit(newHost())) }) {
            Icon(Icons.Rounded.Add, contentDescription = "Tambah host", tint = Brand.VioletLight)
        }
        IconButton(onClick = onSettings) {
            Icon(Icons.Rounded.Settings, contentDescription = "Pengaturan", tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    actions?.let { h ->
        ModalBottomSheet(onDismissRequest = { actions = null }, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
            Row(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconBadge(osIcon(h.os), parseColor(h.color), 44.dp)
                Spacer(Modifier.width(14.dp))
                Column {
                    Text(h.label.ifBlank { h.hostname }, style = MaterialTheme.typography.titleMedium)
                    Text("${h.username}@${h.hostname}:${h.port}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            listOf(
                Triple("Buka terminal", Icons.Rounded.Terminal, HostAction.Terminal(h)),
                Triple("SFTP — kelola file", Icons.Rounded.FolderOpen, HostAction.Sftp(h)),
                Triple("Info server", Icons.Rounded.Monitor, HostAction.Info(h)),
                Triple("Ubah / hapus", Icons.Rounded.Edit, HostAction.Edit(h)),
            ).forEach { (label, icon, a) ->
                ListItem(
                    headlineContent = { Text(label) },
                    leadingContent = { Icon(icon, null, tint = Brand.VioletLight) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { actions = null; onHost(a) },
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun HostsPane(vault: Vault, revision: Int, onHost: (HostAction) -> Unit) {
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    val hosts = remember(revision) { vault.hosts() }
    var actions by remember { mutableStateOf<Host?>(null) }
    // Status online host (id -> latencyMs; -1 = gagal/offline)
    var pings by remember { mutableStateOf<Map<String, Long>>(emptyMap()) }
    var pinging by remember { mutableStateOf(false) }

    fun checkOnline() {
        if (pinging || hosts.isEmpty()) return
        pinging = true
        scope.launch {
            val res = hosts.map { h ->
                async {
                    val p = runCatching { netTcpProbe(h.hostname, h.port, 2500u) }.getOrNull()
                    h.id to if (p != null && p.ok) p.millis.toLong() else -1L
                }
            }.awaitAll().toMap()
            pings = res
            pinging = false
        }
    }

    val shown = hosts.filter {
        query.isBlank() || listOf(it.label, it.hostname, it.username, it.group ?: "").plus(it.tags)
            .any { f -> f.contains(query.trim(), ignoreCase = true) }
    }
    val grouped = shown.groupBy { it.group?.takeIf { g -> g.isNotBlank() } ?: "" }.toSortedMap()

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                query, { query = it }, placeholder = { Text("Cari host, alamat, tag…") }, singleLine = true,
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, "Hapus") } },
                shape = MaterialTheme.shapes.extraLarge,
                modifier = Modifier.weight(1f),
            )
            IconButton(enabled = !pinging && hosts.isNotEmpty(), onClick = { checkOnline() }) {
                if (pinging) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                else Icon(Icons.Rounded.NetworkPing, "Cek status online host", tint = Brand.VioletLight)
            }
        }
        if (hosts.isEmpty()) EmptyState(
            Icons.Rounded.Dns, "Belum ada host",
            "Tambahkan host dengan tombol + Host, atau sync dari GoShell Windows lewat GoCloud/Nextcloud di Pengaturan.",
        )
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 96.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            grouped.forEach { (group, list) ->
                if (group.isNotEmpty()) item(key = "g-$group") {
                    Row(Modifier.padding(top = 12.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.Folder, null, tint = Brand.Orange, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(group.uppercase(), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                items(list, key = { it.id }) { h -> HostCard(h, pingMs = pings[h.id], onClick = { onHost(HostAction.Terminal(h)) }, onMore = { actions = h }) }
            }
        }
    }
    actions?.let { h ->
        ModalBottomSheet(onDismissRequest = { actions = null }, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
            Row(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconBadge(osIcon(h.os), parseColor(h.color), 44.dp)
                Spacer(Modifier.width(14.dp))
                Column {
                    Text(h.label.ifBlank { h.hostname }, style = MaterialTheme.typography.titleMedium)
                    Text("${h.username}@${h.hostname}:${h.port}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            listOf(
                Triple("Buka terminal", Icons.Rounded.Terminal, HostAction.Terminal(h)),
                Triple("SFTP — kelola file", Icons.Rounded.FolderOpen, HostAction.Sftp(h)),
                Triple("Info server", Icons.Rounded.Monitor, HostAction.Info(h)),
                Triple("Ubah / hapus", Icons.Rounded.Edit, HostAction.Edit(h)),
            ).forEach { (label, icon, a) ->
                ListItem(
                    headlineContent = { Text(label) },
                    leadingContent = { Icon(icon, null, tint = Brand.VioletLight) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { actions = null; onHost(a) },
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun HostCard(h: Host, pingMs: Long? = null, onClick: () -> Unit, onMore: () -> Unit) {
    val color = parseColor(h.color)
    ElevatedCard(
        Modifier.fillMaxWidth().combinedClickable(onClick = onClick, onLongClick = onMore),
        colors = CardDefaults.elevatedCardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Row(Modifier.padding(horizontal = 14.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            IconBadge(osIcon(h.os), color, 44.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(h.label.ifBlank { h.hostname }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    if (h.teamId != null) {
                        Badge(containerColor = MaterialTheme.colorScheme.primaryContainer) { Text("TEAM", color = Brand.VioletLight) }
                    }
                    if (pingMs != null) {
                        Text(
                            if (pingMs >= 0) "● ${pingMs}ms" else "● offline",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (pingMs >= 0) Brand.Success else Brand.Danger,
                        )
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (h.keyId != null) Icons.Rounded.Key else Icons.Rounded.Password, null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(14.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("${h.username}@${h.hostname}" + if (h.port.toInt() != 22) ":${h.port}" else "",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (h.jumpHostId != null) {
                        Spacer(Modifier.width(6.dp)); Icon(Icons.Rounded.AltRoute, "lewat jump host", tint = Brand.Orange, modifier = Modifier.size(14.dp))
                    }
                }
                if (h.tags.isNotEmpty()) Row(Modifier.padding(top = 6.dp).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    h.tags.take(4).forEach { t ->
                        Surface(shape = MaterialTheme.shapes.small, color = color.copy(alpha = 0.15f)) {
                            Text(t, style = MaterialTheme.typography.labelSmall, color = color, modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp))
                        }
                    }
                }
            }
            IconButton(onClick = onMore) { Icon(Icons.Rounded.MoreVert, "Aksi") }
        }
    }
}
