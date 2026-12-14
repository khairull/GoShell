package id.my.elkhair.goshell.ui

import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.*
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import id.my.elkhair.goshell.terminal.HostKeyDialog
import id.my.elkhair.goshell.terminal.describe
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.RemoteEntry
import uniffi.goshell_core.SftpClient
import uniffi.goshell_core.SshTarget
import uniffi.goshell_core.TransferProgress
import uniffi.goshell_core.knownHostsTrust
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

private const val MAX_EDIT_BYTES = 1024L * 1024L // 1 MB untuk editor teks cepat

/**
 * SFTP + Editor Teks Auto-Upload.
 * - HP: 1 panel (ketuk file → pilih Edit teks / Unduh / Ganti nama / Hapus).
 * - Tablet Landscape (>= 840dp): 2 panel (daftar file kiri, editor teks langsung di kanan).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SftpScreen(title: String, target: SshTarget, onTrusted: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val wide = LocalConfiguration.current.screenWidthDp >= 840
    val scope = rememberCoroutineScope()
    var client by remember { mutableStateOf<SftpClient?>(null) }
    var path by remember { mutableStateOf("") }
    var entries by remember { mutableStateOf<List<RemoteEntry>>(emptyList()) }
    var status by remember { mutableStateOf<String?>("Menyambung…") }
    var busy by remember { mutableStateOf(false) }
    var hostKey by remember { mutableStateOf<CoreException.UnknownHostKey?>(null) }
    var selected by remember { mutableStateOf<RemoteEntry?>(null) }
    var pendingDownload by remember { mutableStateOf<RemoteEntry?>(null) }
    var mkdir by remember { mutableStateOf(false) }
    val cancel = remember { AtomicBoolean(false) }
    var progress by remember { mutableStateOf<Pair<Long, Long>?>(null) }
    val tmp = remember { File(context.cacheDir, "sftp").apply { deleteRecursively(); mkdirs() } }

    // State Editor Teks SFTP
    var editEntry by remember { mutableStateOf<RemoteEntry?>(null) }
    var editContent by remember { mutableStateOf("") }
    var editOriginal by remember { mutableStateOf("") }
    var editSaving by remember { mutableStateOf(false) }
    var editMessage by remember { mutableStateOf<String?>(null) }

    val listener = remember {
        object : TransferProgress {
            override fun onProgress(done: ULong, total: ULong, currentFile: String) {
                progress = done.toLong() to total.toLong()
            }
            override fun isCancelled() = cancel.get()
        }
    }

    suspend fun reload(p: String) {
        val c = client ?: return
        try {
            entries = c.list(p).sortedWith(compareBy({ !it.isDir }, { it.name.lowercase() }))
            path = p; status = null
        } catch (e: CoreException) { status = describe(e) }
    }

    fun connect() {
        scope.launch {
            status = "Menyambung…"
            try {
                val c = SftpClient.connect(target)
                client = c
                reload(c.home())
            } catch (e: CoreException.UnknownHostKey) {
                hostKey = e
            } catch (e: CoreException) {
                status = describe(e)
            }
        }
    }

    suspend fun reconnect(): SftpClient {
        client?.let { old -> runCatching { old.disconnect() }; old.close() }
        val c = SftpClient.connect(target)
        client = c
        return c
    }

    fun isClosed(e: CoreException) = e is CoreException.Ssh && (e.msg.contains("closed", true) || e.msg.contains("disconnect", true))

    fun run(what: String, onFail: () -> Unit = {}, block: suspend (SftpClient) -> Unit) {
        val c = client ?: return
        busy = true; cancel.set(false); progress = null; status = what
        scope.launch {
            status = try {
                try { block(c) } catch (e: CoreException) { if (isClosed(e)) block(reconnect()) else throw e }
                reload(path); null
            } catch (e: CoreException) {
                onFail(); describe(e)
            } catch (e: Exception) {
                onFail(); e.message ?: "gagal"
            } finally { busy = false; progress = null }
        }
    }

    fun openEditor(e: RemoteEntry) {
        if (e.size.toLong() > MAX_EDIT_BYTES) {
            status = "File terlalu besar untuk editor teks (${humanBytes(e.size)}, maks. 1 MB)."
            return
        }
        val c = client ?: return
        busy = true; status = "Membuka ${e.name}…"; editMessage = null
        scope.launch {
            try {
                val dir = File(tmp, "edit").apply { deleteRecursively(); mkdirs() }
                try { c.download(e.path, dir.absolutePath, listener) } catch (ex: CoreException) {
                    if (isClosed(ex)) reconnect().download(e.path, dir.absolutePath, listener) else throw ex
                }
                val text = withContext(Dispatchers.IO) {
                    val f = dir.listFiles()?.firstOrNull() ?: throw IllegalStateException("file kosong")
                    val bytes = f.readBytes()
                    if (bytes.take(2048).any { it == 0.toByte() }) throw IllegalStateException("File biner tidak dapat dibuka di editor teks")
                    String(bytes, Charsets.UTF_8)
                }
                editEntry = e
                editContent = text
                editOriginal = text
                status = null
            } catch (ex: CoreException) {
                status = describe(ex)
            } catch (ex: Exception) {
                status = ex.message ?: "gagal membuka file"
            } finally { busy = false; progress = null }
        }
    }

    fun saveEditor() {
        val e = editEntry ?: return
        val c = client ?: return
        editSaving = true; editMessage = "Menyimpan & mengunggah…"
        scope.launch {
            try {
                val dir = File(tmp, "edit-save").apply { deleteRecursively(); mkdirs() }
                val safeName = e.name.replace(Regex("[/\\\\:]"), "_")
                val f = withContext(Dispatchers.IO) {
                    File(dir, safeName).apply { writeText(editContent, Charsets.UTF_8) }
                }
                val parentDir = e.path.substringBeforeLast('/').ifEmpty { "/" }
                try { c.upload(f.absolutePath, parentDir, listener) } catch (ex: CoreException) {
                    if (isClosed(ex)) reconnect().upload(f.absolutePath, parentDir, listener) else throw ex
                }
                editOriginal = editContent
                editMessage = "Tersimpan & terunggah ke server"
                reload(path)
            } catch (ex: CoreException) {
                editMessage = "Gagal: ${describe(ex)}"
            } catch (ex: Exception) {
                editMessage = "Gagal: ${ex.message}"
            } finally { editSaving = false; progress = null }
        }
    }

    LaunchedEffect(Unit) { connect() }
    val app = context.applicationContext as id.my.elkhair.goshell.GoShellApp
    val sessions = app.sessions
    DisposableEffect(Unit) {
        sessions.hold()
        onDispose {
            sessions.unhold()
            client?.let { c -> kotlinx.coroutines.GlobalScope.launch { runCatching { c.disconnect() }; c.close() } }
            tmp.deleteRecursively()
        }
    }
    BackHandler {
        if (!wide && editEntry != null) { editEntry = null; editMessage = null }
        else if (path != "/" && path.isNotEmpty() && path.contains('/')) scope.launch { reload(path.substringBeforeLast('/').ifEmpty { "/" }) }
        else onBack()
    }

    val saveFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri: Uri? ->
        val e = pendingDownload ?: return@rememberLauncherForActivityResult
        pendingDownload = null
        if (uri == null) return@rememberLauncherForActivityResult
        run("Mengunduh ${e.name}…", onFail = { runCatching { android.provider.DocumentsContract.deleteDocument(context.contentResolver, uri) } }) { c ->
            val dir = File(tmp, "dl").apply { deleteRecursively(); mkdirs() }
            c.download(e.path, dir.absolutePath, listener)
            withContext(Dispatchers.IO) {
                val f = dir.listFiles()?.firstOrNull() ?: throw IllegalStateException("unduhan kosong")
                context.contentResolver.openOutputStream(uri)!!.use { out -> f.inputStream().use { it.copyTo(out) } }
                dir.deleteRecursively()
            }
        }
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris: List<Uri> ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        run("Mengunggah ${uris.size} file…") { c ->
            val dir = File(tmp, "ul").apply { deleteRecursively(); mkdirs() }
            for (u in uris) {
                val name = withContext(Dispatchers.IO) {
                    val n = context.contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cur ->
                        if (cur.moveToFirst()) cur.getString(0) else null
                    } ?: "file"
                    val safe = n.replace(Regex("[/\\\\:]"), "_").let { if (it == "." || it == "..") "file" else it }
                    val f = File(dir, safe)
                    context.contentResolver.openInputStream(u)!!.use { inp -> f.outputStream().use { inp.copyTo(it) } }
                    f
                }
                c.upload(name.absolutePath, path, listener)
                name.delete()
            }
            dir.deleteRecursively()
        }
    }

    val listPane: @Composable (Modifier) -> Unit = { mod ->
        Column(mod) {
            if (busy) {
                val p = progress
                if (p != null && p.second > 0) LinearProgressIndicator({ p.first.toFloat() / p.second }, Modifier.fillMaxWidth())
                else LinearProgressIndicator(Modifier.fillMaxWidth())
                TextButton(onClick = { cancel.set(true) }) { Text("Batalkan transfer") }
            }
            status?.let { Text(it, Modifier.padding(16.dp)) }
            LazyColumn(Modifier.fillMaxSize()) {
                if (path != "/" && path.isNotEmpty()) item {
                    ListItem(headlineContent = { Text("..") }, leadingContent = { IconBadge(Icons.Rounded.DriveFolderUpload, Brand.VioletLight, 38.dp) }, modifier = Modifier.clickable {
                        scope.launch { reload(path.substringBeforeLast('/').ifEmpty { "/" }) }
                    })
                }
                items(entries, key = { it.path }) { e ->
                    ListItem(
                        headlineContent = { Text(e.name) },
                        leadingContent = { IconBadge(if (e.isDir) Icons.Rounded.Folder else if (e.isSymlink) Icons.Rounded.Link else Icons.AutoMirrored.Rounded.InsertDriveFile, if (e.isDir) Brand.Orange else Brand.VioletLight, 38.dp) },
                        supportingContent = {
                            Text("${"%o".format(e.permissions.toInt() and 0x1FF)} · ${if (e.isDir) "folder" else humanBytes(e.size)}", fontFamily = FontFamily.Monospace)
                        },
                        modifier = Modifier.clickable(enabled = !busy) {
                            if (e.isDir) scope.launch { reload(e.path) }
                            else if (wide && e.size.toLong() <= MAX_EDIT_BYTES) openEditor(e)
                            else selected = e
                        },
                        trailingContent = { IconButton(enabled = !busy, onClick = { selected = e }) { Icon(Icons.Rounded.MoreVert, "Aksi") } },
                    )
                }
            }
        }
    }

    val editorPane: @Composable (Modifier) -> Unit = { mod ->
        val e = editEntry
        if (e == null) {
            Box(mod, contentAlignment = Alignment.Center) {
                EmptyState(Icons.Rounded.EditNote, "Editor Teks SFTP", "Pilih file teks di sebelah kiri untuk melihat atau mengedit langsung (auto-upload saat disimpan).")
            }
        } else {
            val dirty = editContent != editOriginal
            Column(mod.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Column(Modifier.weight(1f)) {
                        Text(e.name + if (dirty) " •" else "", style = MaterialTheme.typography.titleMedium)
                        Text(e.path, style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Button(enabled = !editSaving && dirty, onClick = { saveEditor() }) {
                        if (editSaving) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                        else Icon(Icons.Rounded.CloudUpload, null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Simpan")
                    }
                    IconButton(onClick = { editEntry = null; editMessage = null }) { Icon(Icons.Rounded.Close, "Tutup editor") }
                }
                editMessage?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = if (it.startsWith("Gagal")) MaterialTheme.colorScheme.error else Brand.Success)
                }
                OutlinedTextField(
                    value = editContent,
                    onValueChange = { editContent = it },
                    modifier = Modifier.fillMaxSize().weight(1f),
                    textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace, fontSize = 13.sp),
                )
            }
        }
    }

    Scaffold(topBar = {
        TopAppBar(
            title = { Column { Text("SFTP · $title"); Text(path, style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace) } },
            navigationIcon = {
                BackButton {
                    if (!wide && editEntry != null) { editEntry = null; editMessage = null } else onBack()
                }
            },
            actions = {
                id.my.elkhair.goshell.shots.ShotButton("SFTP", title)
                IconButton(enabled = client != null && !busy, onClick = { app.vaults.launchingExternal(); pickFiles.launch(arrayOf("*/*")) }) { Icon(Icons.Rounded.Upload, "Unggah") }
                IconButton(enabled = client != null && !busy, onClick = { mkdir = true }) { Icon(Icons.Rounded.CreateNewFolder, "Folder baru") }
            },
        )
    }) { pad ->
        if (wide) {
            Row(Modifier.padding(pad).fillMaxSize()) {
                listPane(Modifier.weight(0.42f).fillMaxHeight())
                VerticalDivider()
                editorPane(Modifier.weight(0.58f).fillMaxHeight())
            }
        } else if (editEntry != null) {
            editorPane(Modifier.padding(pad).fillMaxSize())
        } else {
            listPane(Modifier.padding(pad).fillMaxSize())
        }
    }

    selected?.let { e ->
        var confirmDelete by remember { mutableStateOf(false) }
        var rename by remember { mutableStateOf(false) }
        var name by remember { mutableStateOf(e.name) }
        AlertDialog(
            onDismissRequest = { selected = null },
            title = { Text(e.name) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (!e.isDir && e.size.toLong() <= MAX_EDIT_BYTES) {
                        Button(onClick = { selected = null; openEditor(e) }, modifier = Modifier.fillMaxWidth()) {
                            Icon(Icons.Rounded.EditNote, null); Spacer(Modifier.width(8.dp)); Text("Edit teks (auto-upload)")
                        }
                    }
                    if (!e.isDir) {
                        OutlinedButton(onClick = { pendingDownload = e; selected = null; app.vaults.launchingExternal(); saveFile.launch(e.name) }, modifier = Modifier.fillMaxWidth()) {
                            Icon(Icons.Rounded.Download, null); Spacer(Modifier.width(8.dp)); Text("Unduh ke perangkat")
                        }
                    }
                    if (rename) {
                        Field(name, { name = it }, "Nama baru")
                        Button(onClick = {
                            selected = null
                            run("Mengganti nama…") { c -> c.rename(e.path, path.trimEnd('/') + "/" + name.trim()) }
                        }) { Text("Simpan nama") }
                    } else OutlinedButton(onClick = { rename = true }, modifier = Modifier.fillMaxWidth()) { Text("Ganti nama") }
                    OutlinedButton(onClick = { confirmDelete = true }, modifier = Modifier.fillMaxWidth()) { Text("Hapus") }
                }
            },
            confirmButton = { TextButton(onClick = { selected = null }) { Text("Tutup") } },
        )
        if (confirmDelete) ConfirmDialog("Hapus ${e.name}?", if (e.isDir) "Folder beserta seluruh isinya dihapus dari server." else "File dihapus dari server.",
            onConfirm = { selected = null; run("Menghapus…") { c -> c.remove(e.path) } }, onDismiss = { confirmDelete = false })
    }
    if (mkdir) {
        var name by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { mkdir = false },
            title = { Text("Folder baru") },
            text = { Field(name, { name = it }, "Nama folder") },
            confirmButton = { Button(enabled = name.isNotBlank(), onClick = { mkdir = false; run("Membuat folder…") { c -> c.mkdir(path.trimEnd('/') + "/" + name.trim()) } }) { Text("Buat") } },
            dismissButton = { TextButton(onClick = { mkdir = false }) { Text("Batal") } },
        )
    }
    hostKey?.let { e ->
        HostKeyDialog(e.host, e.port.toInt(), e.algorithm, e.fingerprint, onTrust = {
            runCatching { knownHostsTrust(e.host, e.port, e.pubkey) }
            hostKey = null; onTrusted(); connect()
        }, onCancel = { hostKey = null; onBack() })
    }
}
