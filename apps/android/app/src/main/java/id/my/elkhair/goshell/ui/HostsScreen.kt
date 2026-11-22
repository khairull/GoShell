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
import uniffi.goshell_core.DbConnection
import uniffi.goshell_core.Host
import uniffi.goshell_core.Vault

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
                    if (open.isNotEmpty() && onOpenTerminal != null) {
                        BadgedBox(badge = { Badge(containerColor = Brand.Orange) { Text("${open.size}") } }, modifier = Modifier.padding(end = 8.dp)) {
                            IconButton(onClick = onOpenTerminal) { Icon(Icons.Rounded.Terminal, "Terminal terbuka") }
                        }
                    }
                    SyncIcon(syncStatus) { app.sync.syncNow() }
                    IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "Menu") }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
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

@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun HostsPane(vault: Vault, revision: Int, onHost: (HostAction) -> Unit) {
    var query by remember { mutableStateOf("") }
    val hosts = remember(revision) { vault.hosts() }
    var actions by remember { mutableStateOf<Host?>(null) }
    val shown = hosts.filter {
        query.isBlank() || listOf(it.label, it.hostname, it.username, it.group ?: "").plus(it.tags)
            .any { f -> f.contains(query.trim(), ignoreCase = true) }
    }
    val grouped = shown.groupBy { it.group?.takeIf { g -> g.isNotBlank() } ?: "" }.toSortedMap()

    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            query, { query = it }, placeholder = { Text("Cari host, alamat, tag…") }, singleLine = true,
            leadingIcon = { Icon(Icons.Rounded.Search, null) },
            trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Close, "Hapus") } },
            shape = MaterialTheme.shapes.extraLarge,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        )
        if (hosts.isEmpty()) EmptyState(
            Icons.Rounded.Dns, "Belum ada host",
            "Tambahkan host dengan tombol + Host, atau sync dari GoShell Windows lewat GoCloud di Pengaturan.",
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
                items(list, key = { it.id }) { h -> HostCard(h, onClick = { onHost(HostAction.Terminal(h)) }, onMore = { actions = h }) }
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
private fun HostCard(h: Host, onClick: () -> Unit, onMore: () -> Unit) {
    val color = parseColor(h.color)
    ElevatedCard(
        Modifier.fillMaxWidth().combinedClickable(onClick = onClick, onLongClick = onMore),
        colors = CardDefaults.elevatedCardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Row(Modifier.padding(horizontal = 14.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            IconBadge(osIcon(h.os), color, 44.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(h.label.ifBlank { h.hostname }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
