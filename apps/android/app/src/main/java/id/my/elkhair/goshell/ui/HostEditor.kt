package id.my.elkhair.goshell.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.terminal.describe
import uniffi.goshell_core.AuthMethod
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.Host
import uniffi.goshell_core.HostProxy
import uniffi.goshell_core.ProxyKind
import uniffi.goshell_core.Vault

private val COLORS = listOf("#8B5CF6", "#D946EF", "#FB923C", "#34D399", "#38BDF8", "#FBBF24", "#F87171", "#94A3B8")

/**
 * Tambah/ubah host. SSH key hanya bisa DIPILIH dari Keychain yang tersinkron (K5) — Android tidak membuat/mengimpor key.
 * Validasi nama host & data berbahaya dilakukan core (`validate_host`).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HostEditor(vault: Vault, original: Host, onSaved: () -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val keys = remember { vault.keys() }
    val others = remember { vault.hosts().filter { it.id != original.id } }
    var label by remember { mutableStateOf(original.label) }
    var hostname by remember { mutableStateOf(original.hostname) }
    var port by remember { mutableStateOf(original.port.toString()) }
    var user by remember { mutableStateOf(original.username) }
    var auth by remember { mutableStateOf(if (original.auth == AuthMethod.AGENT) AuthMethod.PASSWORD else original.auth) }
    var password by remember { mutableStateOf(original.password ?: "") }
    var keyId by remember { mutableStateOf(original.keyId) }
    var group by remember { mutableStateOf(original.group ?: "") }
    var tags by remember { mutableStateOf(original.tags.joinToString(" ")) }
    var color by remember { mutableStateOf(original.color) }
    var termTheme by remember { mutableStateOf(original.terminalTheme ?: "goshell") }
    var jumpId by remember { mutableStateOf(original.jumpHostId) }
    var proxyKind by remember { mutableStateOf(original.proxy?.kind) }
    var proxyHost by remember { mutableStateOf(original.proxy?.host ?: "") }
    var proxyPort by remember { mutableStateOf(original.proxy?.port?.toString() ?: "1080") }
    var proxyUser by remember { mutableStateOf(original.proxy?.username ?: "") }
    var proxyPass by remember { mutableStateOf(original.proxy?.password ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }

    Scaffold(topBar = {
        TopAppBar(
            title = { Text(if (original.id.isEmpty()) "Host baru" else "Ubah host") },
            navigationIcon = { BackButton(onBack) },
            actions = {
                if (original.id.isNotEmpty()) TextButton(onClick = { confirmDelete = true }) { Text("Hapus") }
                TextButton(onClick = {
                    error = null
                    val p = port.toIntOrNull()
                    if (p == null || p !in 1..65535) { error = "Port tidak valid"; return@TextButton }
                    val proxy = proxyKind?.let { k ->
                        val pp = proxyPort.toIntOrNull()
                        if (pp == null || pp !in 1..65535) { error = "Port proxy tidak valid"; return@TextButton }
                        HostProxy(k, proxyHost.trim(), pp.toUShort(), proxyUser.ifBlank { null }, proxyPass.ifEmpty { null })
                    }
                    val h = original.copy(
                        label = label.trim(), hostname = hostname.trim(), port = p.toUShort(), username = user.trim(), auth = auth,
                        password = if (auth == AuthMethod.PASSWORD) password.ifEmpty { null } else null,
                        keyId = if (auth == AuthMethod.KEY) keyId else null,
                        group = group.trim().ifEmpty { null },
                        tags = tags.split(' ', ',').map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
                        color = color, terminalTheme = termTheme.takeIf { it != "goshell" }, jumpHostId = jumpId, proxy = proxy,
                    )
                    try {
                        vault.upsertHost(h)
                        onSaved()
                    } catch (e: CoreException) {
                        error = describe(e)
                    }
                }) { Text("Simpan") }
            },
        )
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Field(label, { label = it }, "Nama")
            Field(hostname, { hostname = it }, "Alamat (hostname / IP)")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(port, { port = it.filter(Char::isDigit) }, "Port", Modifier.width(110.dp), number = true)
                Field(user, { user = it }, "Username", Modifier.weight(1f))
            }
            Picker("Autentikasi", listOf(AuthMethod.PASSWORD, AuthMethod.KEY), auth, { if (it == AuthMethod.KEY) "SSH key" else "Password" }) { auth = it }
            if (auth == AuthMethod.PASSWORD) id.my.elkhair.goshell.core.SecretField(password, { password = it }, "Password (tersimpan di vault)", vault, "password host ${label.ifBlank { hostname }}")
            else if (keys.isEmpty()) Text("Belum ada SSH key. Buat/impor key di GoShell Windows lalu sync.", style = MaterialTheme.typography.bodySmall)
            else Picker("SSH key", keys.map { it.id }, keyId ?: keys.first().id.also { keyId = it }, { id -> keys.first { it.id == id }.let { "${it.label} (${it.keyType})" } }) { keyId = it }

            Section("Pengelompokan")
            Field(group, { group = it }, "Grup")
            Field(tags, { tags = it }, "Tag (pisahkan dengan spasi)")
            Picker(
                "Tema terminal",
                id.my.elkhair.goshell.terminal.TerminalThemes.ALL,
                id.my.elkhair.goshell.terminal.TerminalThemes.resolve(termTheme),
                { it.label },
            ) { termTheme = it.id }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                COLORS.forEach { c ->
                    FilterChip(selected = color.equals(c, true), onClick = { color = c }, label = { Text("●", color = androidx.compose.ui.graphics.Color(android.graphics.Color.parseColor(c))) })
                }
            }

            Section("Lanjutan")
            Picker("Jump host", listOf<String?>(null) + others.map { it.id }, jumpId, { id -> id?.let { i -> others.firstOrNull { it.id == i }?.label ?: "?" } ?: "Tidak ada" }) { jumpId = it }
            Picker("Proxy", listOf(null, ProxyKind.SOCKS5, ProxyKind.HTTP), proxyKind, { it?.name ?: "Tidak ada" }) { proxyKind = it }
            if (proxyKind != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Field(proxyHost, { proxyHost = it }, "Host proxy", Modifier.weight(1f))
                    Field(proxyPort, { proxyPort = it.filter(Char::isDigit) }, "Port", Modifier.width(100.dp), number = true)
                }
                Field(proxyUser, { proxyUser = it }, "User proxy (opsional)")
                Field(proxyPass, { proxyPass = it }, "Password proxy (opsional)", secret = true)
            }
        }
    }

    if (confirmDelete) ConfirmDialog(
        "Hapus host ${original.label}?", "Penghapusan ikut tersinkron ke perangkat lain.",
        onConfirm = { runCatching { vault.deleteHost(original.id) }; onSaved() }, onDismiss = { confirmDelete = false },
    )
}
