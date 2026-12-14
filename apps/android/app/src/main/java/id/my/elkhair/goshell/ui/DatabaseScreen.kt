package id.my.elkhair.goshell.ui

import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import id.my.elkhair.goshell.core.HostTargets
import id.my.elkhair.goshell.terminal.HostKeyDialog
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.launch
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.DbConnection
import uniffi.goshell_core.DbEngine
import uniffi.goshell_core.DbSession
import uniffi.goshell_core.DbTable
import uniffi.goshell_core.QueryResult
import uniffi.goshell_core.Vault
import uniffi.goshell_core.knownHostsTrust

/** Daftar koneksi database dari vault (dibuat di desktop atau di sini). */
@Composable
fun DatabasesPane(vault: Vault, revision: Int, onOpen: (DbConnection) -> Unit, onEdit: (DbConnection) -> Unit) {
    val list = remember(revision) { vault.databases() }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(16.dp)) {
            Text("Database", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            FilledTonalButton(onClick = { onEdit(newDb()) }) { Icon(Icons.Rounded.Add, null); Spacer(Modifier.width(6.dp)); Text("Koneksi") }
        }
        if (list.isEmpty()) EmptyState(Icons.Rounded.Storage, "Belum ada koneksi database", "PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse — langsung atau lewat tunnel SSH.")
        LazyColumn {
            items(list, key = { it.id }) { c ->
                ListItem(
                    headlineContent = { Text(c.label.ifBlank { c.host }) },
                    leadingContent = { IconBadge(Icons.Rounded.Storage, parseColor(c.color), 38.dp) },
                    supportingContent = {
                        Text("${c.engine.name.lowercase()} · " + if (c.engine == DbEngine.SQLITE) c.filePath else "${c.username}@${c.host}:${c.port}/${c.database}" +
                            (if (c.sshHostId != null) " · lewat SSH" else "") + (if (c.tls) " · TLS" else ""))
                    },
                    trailingContent = { IconButton(onClick = { onEdit(c) }) { Icon(Icons.Rounded.Edit, "Ubah") } },
                    modifier = Modifier.clickable { onOpen(c) },
                )
                HorizontalDivider()
            }
        }
    }
}

fun newDb() = DbConnection(
    id = "", label = "", engine = DbEngine.POSTGRES, host = "", port = 5432u, username = "", password = null, database = "",
    filePath = "", tls = false, tlsVerify = true, tlsCaPem = null, sshHostId = null, color = "#3B82F6",
    teamId = null, proposedTeamId = null, origin = null, stripSecrets = false, updatedAt = 0, deleted = false,
)

private fun defaultPort(e: DbEngine): UShort = when (e) {
    DbEngine.POSTGRES -> 5432u; DbEngine.MYSQL, DbEngine.MARIADB -> 3306u; DbEngine.SQLSERVER -> 1433u
    DbEngine.REDIS -> 6379u; DbEngine.MONGODB -> 27017u; DbEngine.CLICKHOUSE -> 8123u; DbEngine.SQLITE -> 0u
}

/** Formulir koneksi DB. TLS terverifikasi bawaan; mematikan validasi memunculkan peringatan (RANCANGAN §8.3). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DbEditor(vault: Vault, original: DbConnection, onDone: () -> Unit) {
    BackHandler(onBack = onDone)
    val hosts = remember { vault.hosts() }
    var c by remember { mutableStateOf(original) }
    var port by remember { mutableStateOf(original.port.toString()) }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    Scaffold(topBar = {
        TopAppBar(
            title = { Text(if (original.id.isEmpty()) "Koneksi baru" else "Ubah koneksi") },
            navigationIcon = { BackButton(onDone) },
            actions = {
                if (original.id.isNotEmpty()) TextButton(onClick = { confirmDelete = true }) { Text("Hapus") }
                TextButton(onClick = {
                    try {
                        vault.upsertDatabase(c.copy(port = port.toIntOrNull()?.toUShort() ?: 0u)); onDone()
                    } catch (e: CoreException) { error = describe(e) }
                }) { Text("Simpan") }
            },
        )
    }) { pad ->
        Column(Modifier.padding(pad).padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Field(c.label, { c = c.copy(label = it) }, "Nama")
            Picker("Engine", DbEngine.entries, c.engine, { it.name.lowercase() }) { c = c.copy(engine = it); port = defaultPort(it).toString() }
            if (c.engine == DbEngine.SQLITE) {
                val ctx = androidx.compose.ui.platform.LocalContext.current
                LaunchedEffect(Unit) {
                    if (c.filePath.isBlank()) c = c.copy(filePath = java.io.File(ctx.filesDir, "sqlite/data.db").absolutePath.also { java.io.File(it).parentFile?.mkdirs() })
                }
                Field(c.filePath, { c = c.copy(filePath = it) }, "File SQLite (di dalam folder privat app)")
                Text("SQLite di Android hanya untuk file di dalam app; lebih berguna lewat GoShell desktop.", style = MaterialTheme.typography.bodySmall)
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Field(c.host, { c = c.copy(host = it) }, "Host (dilihat dari server SSH bila lewat tunnel)", Modifier.weight(1f))
                    Field(port, { port = it.filter(Char::isDigit) }, "Port", Modifier.width(100.dp), number = true)
                }
                Field(c.username, { c = c.copy(username = it) }, "Username")
                id.my.elkhair.goshell.core.SecretField(c.password ?: "", { c = c.copy(password = it.ifEmpty { null }) }, "Password (tersimpan di vault)", vault, "password database ${c.label.ifBlank { c.host }}")
                Field(c.database, { c = c.copy(database = it) }, "Database")
                Picker("Lewat tunnel SSH", listOf<String?>(null) + hosts.map { it.id }, c.sshHostId,
                    { id -> id?.let { i -> hosts.firstOrNull { it.id == i }?.label ?: "?" } ?: "Langsung (tanpa tunnel)" }) { c = c.copy(sshHostId = it) }
                Row { Text("TLS", Modifier.weight(1f)); Switch(c.tls, { c = c.copy(tls = it) }) }
                if (c.tls) {
                    Row { Text("Validasi sertifikat", Modifier.weight(1f)); Switch(c.tlsVerify, { c = c.copy(tlsVerify = it) }) }
                    if (!c.tlsVerify) Text("⚠ Sertifikat server tidak divalidasi — rentan man-in-the-middle.", color = Color(0xFFFBBF24))
                    Field(c.tlsCaPem ?: "", { c = c.copy(tlsCaPem = it.ifBlank { null }) }, "CA kustom (PEM, opsional)", singleLine = false)
                }
            }
        }
    }
    if (confirmDelete) ConfirmDialog("Hapus koneksi ${original.label}?", "Penghapusan ikut tersinkron.",
        onConfirm = { runCatching { vault.deleteDatabase(original.id) }; onDone() }, onDismiss = { confirmDelete = false })
}

/** Klien query sederhana: daftar tabel + editor SQL + hasil berbentuk tabel. Query tercatat di audit (core). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DbClientScreen(vault: Vault, conn: DbConnection, onTrusted: () -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val scope = rememberCoroutineScope()
    var session by remember { mutableStateOf<DbSession?>(null) }
    var tables by remember { mutableStateOf<List<DbTable>>(emptyList()) }
    var sql by remember { mutableStateOf("") }
    var result by remember { mutableStateOf<QueryResult?>(null) }
    var status by remember { mutableStateOf<String?>("Menyambung…") }
    var busy by remember { mutableStateOf(false) }
    var hostKey by remember { mutableStateOf<CoreException.UnknownHostKey?>(null) }
    var attempt by remember { mutableIntStateOf(0) }

    LaunchedEffect(attempt) {
        try {
            val ssh = conn.sshHostId?.let { id -> vault.hosts().firstOrNull { it.id == id } }?.let { HostTargets.target(vault, it) }
            val s = DbSession.connect(conn, ssh)
            session = s
            tables = runCatching { s.tables() }.getOrDefault(emptyList())
            status = null
        } catch (e: CoreException.UnknownHostKey) {
            hostKey = e
        } catch (e: CoreException) {
            status = describe(e)
        }
    }
    val context = androidx.compose.ui.platform.LocalContext.current
    val wide = LocalConfiguration.current.screenWidthDp >= 840
    val app = context.applicationContext as id.my.elkhair.goshell.GoShellApp
    val sessions = app.sessions
    DisposableEffect(Unit) { sessions.hold(); onDispose { sessions.unhold(); session?.close() } }

    fun run(q: String) {
        val s = session ?: return
        busy = true; status = null
        scope.launch {
            try { result = s.run(q) } catch (e: CoreException) { status = describe(e) } finally { busy = false }
        }
    }

    fun exportResult(asJson: Boolean) {
        val r = result ?: return
        runCatching {
            val dir = File(context.cacheDir, "exports").apply { mkdirs() }
            val safe = conn.label.ifBlank { conn.host }.replace(Regex("[^A-Za-z0-9._-]"), "_")
            val f = File(dir, "goshell-$safe.${if (asJson) "json" else "csv"}")
            if (asJson) {
                val arr = JSONArray()
                r.rows.forEach { row ->
                    val obj = JSONObject()
                    r.columns.forEachIndexed { idx, col -> obj.put(col, row.getOrNull(idx) ?: JSONObject.NULL) }
                    arr.put(obj)
                }
                f.writeText(arr.toString(2), Charsets.UTF_8)
            } else {
                fun esc(v: String) = "\"" + v.replace("\"", "\"\"") + "\""
                val sb = StringBuilder()
                sb.appendLine(r.columns.joinToString(",") { esc(it) })
                r.rows.forEach { row -> sb.appendLine(row.joinToString(",") { esc(it ?: "") }) }
                f.writeText(sb.toString(), Charsets.UTF_8)
            }
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", f)
            app.vaults.launchingExternal()
            context.startActivity(
                Intent.createChooser(
                    Intent(Intent.ACTION_SEND)
                        .setType(if (asJson) "application/json" else "text/csv")
                        .putExtra(Intent.EXTRA_STREAM, uri)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                    "Ekspor hasil query (${f.name})",
                )
            )
        }
    }

    val queryAndGrid: @Composable (Modifier) -> Unit = { mod ->
        Column(mod.padding(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            status?.let { Text(it, color = if (session == null) MaterialTheme.colorScheme.error else Color.Unspecified) }
            if (!wide && tables.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                tables.take(200).forEach { t ->
                    AssistChip(onClick = {
                        val s = session ?: return@AssistChip
                        sql = s.previewSql(t.schema, t.name, 100u); run(sql)
                    }, label = { Text((if (t.schema.isNotEmpty()) "${t.schema}." else "") + t.name, fontSize = 12.sp) })
                }
            }
            OutlinedTextField(sql, { sql = it }, label = { Text("Query") }, modifier = Modifier.fillMaxWidth().heightIn(min = 90.dp),
                textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(enabled = session != null && !busy && sql.isNotBlank(), onClick = { run(sql) }) { Icon(Icons.Rounded.PlayArrow, null); Spacer(Modifier.width(6.dp)); Text("Jalankan") }
                if (result != null && result!!.columns.isNotEmpty()) {
                    OutlinedButton(onClick = { exportResult(asJson = false) }) { Text("CSV") }
                    OutlinedButton(onClick = { exportResult(asJson = true) }) { Text("JSON") }
                }
                if (busy) CircularProgressIndicator(Modifier.size(24.dp))
            }
            result?.let { r ->
                Text("${r.rows.size} baris" + (r.affected?.let { " · $it terpengaruh" } ?: "") + " · ${r.elapsedMs} ms" + if (r.truncated) " · dipotong" else "",
                    style = MaterialTheme.typography.bodySmall)
                val h = rememberScrollState()
                Column(Modifier.horizontalScroll(h)) {
                    Row { r.columns.forEach { Cell(it, header = true) } }
                    LazyColumn {
                        items(r.rows) { row -> Row { row.forEach { Cell(it ?: "NULL", dim = it == null) } } }
                    }
                }
            }
        }
    }

    Scaffold(topBar = {
        TopAppBar(title = { Text(conn.label.ifBlank { conn.host }) }, navigationIcon = { BackButton(onBack) }, actions = { id.my.elkhair.goshell.shots.ShotButton("Database", conn.label.ifBlank { conn.host }) })
    }) { pad ->
        if (wide) {
            Row(Modifier.padding(pad).fillMaxSize()) {
                Column(Modifier.width(240.dp).fillMaxHeight().padding(8.dp)) {
                    Text("Tabel (${tables.size})", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(8.dp))
                    LazyColumn(Modifier.fillMaxSize()) {
                        items(tables) { t ->
                            val full = (if (t.schema.isNotEmpty()) "${t.schema}." else "") + t.name
                            ListItem(
                                headlineContent = { Text(full, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                leadingContent = { Icon(Icons.Rounded.TableChart, null, tint = Brand.VioletLight, modifier = Modifier.size(18.dp)) },
                                modifier = Modifier.clickable {
                                    val s = session ?: return@clickable
                                    sql = s.previewSql(t.schema, t.name, 100u); run(sql)
                                },
                            )
                        }
                    }
                }
                VerticalDivider()
                queryAndGrid(Modifier.weight(1f).fillMaxHeight())
            }
        } else {
            queryAndGrid(Modifier.padding(pad).fillMaxSize())
        }
    }
    hostKey?.let { e ->
        HostKeyDialog(e.host, e.port.toInt(), e.algorithm, e.fingerprint, onTrust = {
            runCatching { knownHostsTrust(e.host, e.port, e.pubkey) }
            hostKey = null; onTrusted(); attempt++
        }, onCancel = { hostKey = null; onBack() })
    }
}

@Composable
private fun Cell(text: String, header: Boolean = false, dim: Boolean = false) {
    Text(
        text, maxLines = 1, overflow = TextOverflow.Ellipsis, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
        color = if (dim) Color.Gray else Color.Unspecified,
        style = if (header) MaterialTheme.typography.labelLarge else LocalTextStyle.current,
        modifier = Modifier.width(140.dp).border(0.5.dp, Color(0xFF374151)).padding(4.dp),
    )
}
