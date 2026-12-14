package id.my.elkhair.goshell.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.TeamMemberStatus
import uniffi.goshell_core.TeamReviewDecision
import uniffi.goshell_core.TeamRole
import uniffi.goshell_core.TeamSummary
import uniffi.goshell_core.Vault

/**
 * Manajemen Team (Ketua & Anggota via Nextcloud).
 * - HP: 1 panel (daftar team → ketuk untuk detail).
 * - Tablet Landscape (>= 840dp): 2 panel (daftar team kiri, detail anggota/usulan kanan).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TeamScreen(app: GoShellApp, vault: Vault, onChanged: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val wide = LocalConfiguration.current.screenWidthDp >= 840
    val scope = rememberCoroutineScope()
    val account = remember { app.sync.account() }
    var rev by remember { mutableIntStateOf(0) }
    val teams = remember(rev) { vault.teams() }
    var selectedId by remember { mutableStateOf<String?>(if (wide) teams.firstOrNull()?.id else null) }
    val selected = teams.firstOrNull { it.id == selectedId }
    var busy by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf<String?>(null) }
    var showCreate by remember { mutableStateOf(false) }
    var showJoin by remember { mutableStateOf(false) }
    var showInvite by remember { mutableStateOf<TeamSummary?>(null) }
    var inviteResult by remember { mutableStateOf<String?>(null) }
    var dissolveTarget by remember { mutableStateOf<TeamSummary?>(null) }
    var exposedCreds by remember { mutableStateOf<List<String>?>(null) }
    var confirmAction by remember { mutableStateOf<Pair<String, suspend () -> String>?>(null) }

    BackHandler {
        if (!wide && selected != null) selectedId = null else onBack()
    }

    fun runTeam(what: String, block: suspend () -> String?) {
        busy = true; status = what
        scope.launch {
            status = try {
                val msg = block()
                rev++
                onChanged()
                msg
            } catch (e: CoreException) {
                describe(e)
            } catch (e: Exception) {
                e.message ?: "Gagal"
            } finally { busy = false }
        }
    }

    val listPane: @Composable (Modifier) -> Unit = { mod ->
        Column(mod.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (account == null) {
                ElevatedCard(colors = CardDefaults.elevatedCardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Akun GoCloud/Nextcloud belum terhubung", style = MaterialTheme.typography.titleSmall)
                        Text("Masuk ke GoCloud/Nextcloud di Pengaturan terlebih dahulu untuk membuat, bergabung, atau menyinkronkan Team.", style = MaterialTheme.typography.bodySmall)
                    }
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(enabled = !busy, onClick = { showJoin = true }, modifier = Modifier.weight(1f)) {
                        Icon(Icons.Rounded.GroupAdd, null, modifier = Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Gabung")
                    }
                    Button(enabled = !busy, onClick = { showCreate = true }, modifier = Modifier.weight(1f)) {
                        Icon(Icons.Rounded.Add, null, modifier = Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Buat Team")
                    }
                }
                OutlinedButton(
                    enabled = !busy,
                    onClick = {
                        runTeam("Menyinkronkan semua team…") {
                            val r = vault.teamSyncAll(account)
                            val revMsg = if (r.revokedTeams.isNotEmpty()) " · Akses dicabut: ${r.revokedTeams.joinToString(", ")}" else ""
                            val w = if (r.warnings.isNotEmpty()) " (${r.warnings.first()})" else ""
                            "Sinkronisasi selesai · ${r.membersActivated} anggota aktif, ${r.newProposals} usulan baru$revMsg$w"
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.Sync, null, modifier = Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text("Sinkronkan Team")
                }
            }
            if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Brand.VioletLight) }
            if (teams.isEmpty()) {
                EmptyState(Icons.Rounded.Groups, "Belum ada Team", "Gabung dengan kode undangan dari ketua, atau buat Team baru lewat GoCloud/Nextcloud.")
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(teams, key = { it.id }) { t ->
                        val active = t.id == selectedId
                        ElevatedCard(
                            modifier = Modifier.fillMaxWidth().clickable { selectedId = t.id },
                            colors = CardDefaults.elevatedCardColors(
                                containerColor = if (active) MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.45f) else MaterialTheme.colorScheme.surfaceContainerHigh,
                            ),
                        ) {
                            Row(Modifier.padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
                                IconBadge(Icons.Rounded.Groups, if (t.role == TeamRole.MASTER) Brand.Orange else Brand.VioletLight, 40.dp)
                                Spacer(Modifier.width(12.dp))
                                Column(Modifier.weight(1f)) {
                                    Text(t.name, style = MaterialTheme.typography.titleMedium)
                                    Text(
                                        "${when (t.role) { TeamRole.MASTER -> "Ketua"; TeamRole.ADMIN -> "Admin"; TeamRole.MEMBER -> "Anggota" }} · ${t.memberCount} anggota · epoch ${t.epoch}",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                if (t.pendingProposals > 0u) {
                                    Badge(containerColor = Brand.Orange) { Text("${t.pendingProposals}") }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    val detailPane: @Composable (Modifier) -> Unit = { mod ->
        val t = selected
        if (t == null) {
            Box(mod, contentAlignment = Alignment.Center) {
                EmptyState(Icons.Rounded.Groups, "Pilih Team", "Pilih salah satu Team di sebelah kiri untuk melihat anggota, usulan, atau mengundang anggota baru.")
            }
        } else {
            val members = remember(rev, t.id) { vault.teamMembers(t.id) }
            val proposals = remember(rev, t.id) { vault.teamProposals(t.id) }
            LazyColumn(mod.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(t.name, style = MaterialTheme.typography.headlineSmall)
                            Text(
                                "${when (t.role) { TeamRole.MASTER -> "Anda adalah Ketua Team"; TeamRole.ADMIN -> "Admin · Ketua: ${t.masterDisplay.ifBlank { t.masterLogin }}"; TeamRole.MEMBER -> "Anggota · Ketua: ${t.masterDisplay.ifBlank { t.masterLogin }}" }} · ${t.server.substringAfter("://")}",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                if (t.role == TeamRole.MASTER && account != null) {
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(enabled = !busy, onClick = { showInvite = t }) {
                                Icon(Icons.Rounded.PersonAdd, null, modifier = Modifier.size(18.dp)); Spacer(Modifier.width(6.dp)); Text("Undang anggota")
                            }
                            OutlinedButton(enabled = !busy, onClick = { dissolveTarget = t }) { Text("Bubarkan") }
                        }
                    }
                } else if (t.role != TeamRole.MASTER && account != null) {
                    item {
                        OutlinedButton(enabled = !busy, onClick = {
                            confirmAction = "Keluar dari team ${t.name}?" to {
                                vault.teamLeave(t.id, account)
                                selectedId = null
                                "Berhasil keluar dari team ${t.name}"
                            }
                        }) { Text("Keluar dari Team") }
                    }
                }
                item { Section("Anggota (${members.size})") }
                if (members.isEmpty()) {
                    item { Text("Belum ada anggota lain.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                } else {
                    items(members, key = { it.login }) { m ->
                        val label = m.displayName.takeIf { it.isNotBlank() && !it.equals(m.login, true) }
                            ?: m.email.ifBlank { m.displayName.ifBlank { m.login } }
                        ListItem(
                            headlineContent = { Text(label + if (m.role == TeamRole.ADMIN) " · Admin" else "") },
                            supportingContent = {
                                Text(
                                    when (m.status) {
                                        TeamMemberStatus.ACTIVE -> "Aktif · ${m.fingerprint.take(16)}"
                                        TeamMemberStatus.PENDING -> "Menunggu bergabung"
                                        TeamMemberStatus.REMOVED -> "Dicabut"
                                    },
                                    fontFamily = FontFamily.Monospace,
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            },
                            leadingContent = {
                                IconBadge(
                                    Icons.Rounded.Person,
                                    when (m.status) {
                                        TeamMemberStatus.ACTIVE -> Brand.Success
                                        TeamMemberStatus.PENDING -> Brand.Warning
                                        TeamMemberStatus.REMOVED -> Brand.Danger
                                    },
                                    36.dp,
                                )
                            },
                            trailingContent = {
                                val canRemove = account != null && m.status != TeamMemberStatus.REMOVED &&
                                    (t.role == TeamRole.MASTER || (t.role == TeamRole.ADMIN && m.role == TeamRole.MEMBER))
                                if (canRemove) {
                                    IconButton(enabled = !busy, onClick = {
                                        confirmAction = "Cabut akses ${m.login} dari ${t.name}?" to {
                                            vault.teamRemoveMember(t.id, m.login, account!!)
                                            if (t.role == TeamRole.ADMIN) "${m.login} dikeluarkan — menunggu Ketua merotasi kunci"
                                            else "Akses ${m.login} dicabut & kunci dirotasi"
                                        }
                                    }) { Icon(Icons.Rounded.PersonRemove, "Cabut", tint = Brand.Danger) }
                                }
                            },
                        )
                        HorizontalDivider()
                    }
                }
                if (t.role == TeamRole.MASTER) {
                    item { Section("Usulan Anggota (${proposals.size})") }
                    if (proposals.isEmpty()) {
                        item { Text("Belum ada usulan dari anggota.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                    } else {
                        items(proposals, key = { "${it.memberLogin}-${it.recordId}" }) { p ->
                            ElevatedCard(colors = CardDefaults.elevatedCardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                                Column(Modifier.padding(12.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text("${p.label} (${p.kind.name.lowercase()})", style = MaterialTheme.typography.titleSmall)
                                    Text("Dari ${p.memberLogin} · ${p.summary}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    if (p.decision == TeamReviewDecision.PENDING) {
                                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                            Button(enabled = !busy, onClick = {
                                                runTeam("Menyetujui usulan…") {
                                                    vault.teamDecideProposal(t.id, p.memberLogin, p.kind, p.recordId, true, false)
                                                    "Usulan ${p.label} diintegrasikan ke team"
                                                }
                                            }) { Text("Setujui") }
                                            OutlinedButton(enabled = !busy, onClick = {
                                                runTeam("Menyimpan keputusan…") {
                                                    vault.teamDecideProposal(t.id, p.memberLogin, p.kind, p.recordId, false, false)
                                                    "Usulan ${p.label} dibiarkan pribadi"
                                                }
                                            }) { Text("Tolak") }
                                        }
                                    } else {
                                        Text("Status: ${p.decision.name}", style = MaterialTheme.typography.labelSmall, color = Brand.Success)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Scaffold(topBar = {
        TopAppBar(
            title = { Text(if (!wide && selected != null) selected.name else "Team") },
            navigationIcon = {
                BackButton { if (!wide && selected != null) selectedId = null else onBack() }
            },
            actions = { id.my.elkhair.goshell.shots.ShotButton("Team") },
        )
    }) { pad ->
        if (wide) {
            Row(Modifier.padding(pad).fillMaxSize()) {
                listPane(Modifier.weight(0.4f).fillMaxHeight())
                VerticalDivider()
                detailPane(Modifier.weight(0.6f).fillMaxHeight())
            }
        } else if (selected != null) {
            detailPane(Modifier.padding(pad).fillMaxSize())
        } else {
            listPane(Modifier.padding(pad).fillMaxSize())
        }
    }

    if (showCreate && account != null) {
        var name by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showCreate = false },
            title = { Text("Buat Team baru") },
            text = { Field(name, { name = it }, "Nama Team") },
            confirmButton = {
                Button(enabled = name.isNotBlank(), onClick = {
                    showCreate = false
                    runTeam("Membuat team…") {
                        val t = vault.teamCreate(name.trim(), account)
                        selectedId = t.id
                        "Team ${t.name} berhasil dibuat"
                    }
                }) { Text("Buat") }
            },
            dismissButton = { TextButton(onClick = { showCreate = false }) { Text("Batal") } },
        )
    }

    if (showJoin && account != null) {
        var code by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showJoin = false },
            title = { Text("Gabung Team") },
            text = { Field(code, { code = it }, "Kode undangan dari Ketua", singleLine = false) },
            confirmButton = {
                Button(enabled = code.isNotBlank(), onClick = {
                    showJoin = false
                    runTeam("Bergabung ke team…") {
                        val t = vault.teamJoin(code.trim(), account)
                        selectedId = t.id
                        "Berhasil bergabung ke ${t.name}"
                    }
                }) { Text("Gabung") }
            },
            dismissButton = { TextButton(onClick = { showJoin = false }) { Text("Batal") } },
        )
    }

    showInvite?.let { t ->
        if (account != null) {
            var login by remember { mutableStateOf("") }
            AlertDialog(
                onDismissRequest = { showInvite = null },
                title = { Text("Undang ke ${t.name}") },
                text = { Field(login, { login = it }, "Username / login Nextcloud anggota") },
                confirmButton = {
                    Button(enabled = login.isNotBlank(), onClick = {
                        showInvite = null
                        runTeam("Membuat undangan…") {
                            val res = vault.teamInvite(t.id, login.trim(), account)
                            inviteResult = res.inviteCode
                            "Undangan untuk ${res.memberLogin} siap dikirim"
                        }
                    }) { Text("Undang") }
                },
                dismissButton = { TextButton(onClick = { showInvite = null }) { Text("Batal") } },
            )
        }
    }

    inviteResult?.let { code ->
        AlertDialog(
            onDismissRequest = { inviteResult = null },
            title = { Text("Kode Undangan Team") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Bagikan kode ini ke anggota untuk bergabung:", style = MaterialTheme.typography.bodySmall)
                    OutlinedTextField(code, {}, readOnly = true, textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace))
                }
            },
            confirmButton = {
                Button(onClick = {
                    val cm = context.getSystemService(ClipboardManager::class.java)
                    cm.setPrimaryClip(ClipData.newPlainText("Kode Undangan GoShell", code))
                    inviteResult = null
                }) { Text("Salin & Tutup") }
            },
        )
    }

    dissolveTarget?.let { t ->
        if (account != null) {
            AlertDialog(
                onDismissRequest = { dissolveTarget = null },
                title = { Text("Bubarkan team ${t.name}?") },
                text = { Text("Pilih perlakuan terhadap aset team (host, SSH key, snippet, forward, database) di perangkat Anda:") },
                confirmButton = {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Button(onClick = {
                            dissolveTarget = null
                            runTeam("Membubarkan team…") {
                                val creds = vault.teamDissolve(t.id, account, false)
                                selectedId = null
                                if (creds.isNotEmpty()) exposedCreds = creds
                                "Team ${t.name} dibubarkan; aset dikembalikan ke pribadi"
                            }
                        }, modifier = Modifier.fillMaxWidth()) { Text("Kembalikan aset ke pribadi") }
                        OutlinedButton(onClick = {
                            dissolveTarget = null
                            runTeam("Membubarkan team & menghapus aset…") {
                                val creds = vault.teamDissolve(t.id, account, true)
                                selectedId = null
                                if (creds.isNotEmpty()) exposedCreds = creds
                                "Team ${t.name} dibubarkan & aset team dihapus"
                            }
                        }, modifier = Modifier.fillMaxWidth()) { Text("Hapus aset team") }
                    }
                },
                dismissButton = { TextButton(onClick = { dissolveTarget = null }) { Text("Batal") } },
            )
        }
    }

    exposedCreds?.let { creds ->
        AlertDialog(
            onDismissRequest = { exposedCreds = null },
            title = { Text("Kredensial yang perlu dirotasi") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Kredensial berikut pernah dibagikan ke anggota team dan disarankan untuk diganti:", style = MaterialTheme.typography.bodySmall)
                    Text(creds.joinToString("\n"), fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = { Button(onClick = { exposedCreds = null }) { Text("Mengerti") } },
        )
    }

    confirmAction?.let { (title, action) ->
        ConfirmDialog(
            title = title,
            text = "Tindakan ini akan disinkronkan ke GoCloud/Nextcloud.",
            confirm = "Lanjutkan",
            onConfirm = {
                val fn = action
                confirmAction = null
                runTeam("Memproses…") { fn() }
            },
            onDismiss = { confirmAction = null },
        )
    }
}
