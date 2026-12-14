package id.my.elkhair.goshell.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import id.my.elkhair.goshell.GoShellApp
import id.my.elkhair.goshell.shots.PixelRect
import id.my.elkhair.goshell.shots.ReportBuilder
import id.my.elkhair.goshell.shots.ReportKind
import id.my.elkhair.goshell.shots.ShotEdit
import id.my.elkhair.goshell.shots.ShotEntry
import id.my.elkhair.goshell.shots.Screenshots
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.goshell_core.Vault
import java.io.File
import kotlin.math.max
import kotlin.math.min

private fun share(context: Context, file: File, mime: String, title: String) {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    (context.applicationContext as GoShellApp).vaults.launchingExternal()
    context.startActivity(
        Intent.createChooser(
            Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
            title,
        ),
    )
}

/** Galeri skrinsut (docs/RENCANA-SKRINSUT.md §2.3): lihat, catatan, salin teks, bagikan PNG, samarkan/potong, hapus, laporan. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun ShotsScreen(app: GoShellApp, vault: Vault, onBack: () -> Unit) {
    val store = app.screenshots
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val rev by store.revision.collectAsState()
    var entries by remember { mutableStateOf<List<ShotEntry>?>(null) }
    var selected by remember { mutableStateOf(setOf<String>()) }
    var viewing by remember { mutableStateOf<ShotEntry?>(null) }
    var editing by remember { mutableStateOf<ShotEntry?>(null) }
    var report by remember { mutableStateOf(false) }
    var info by remember { mutableStateOf<String?>(null) }
    val thumbs = remember { mutableStateMapOf<String, ImageBitmap>() }

    LaunchedEffect(rev) {
        entries = withContext(Dispatchers.IO) { store.entries(vault) }
        val names = entries.orEmpty().map { it.file.absolutePath }.toSet()
        thumbs.keys.retainAll(names)
        selected = selected.filter { id -> entries.orEmpty().any { it.id == id } }.toSet()
    }

    editing?.let { e -> ShotEditor(app, vault, e, onDone = { editing = null; viewing = null }); return }
    viewing?.let { e ->
        val current = entries?.firstOrNull { it.file == e.file } ?: e
        ShotViewer(app, vault, current, onEdit = { editing = current }, onClose = { viewing = null })
        return
    }

    BackHandler(onBack = { if (selected.isNotEmpty()) selected = emptySet() else onBack() })
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(if (selected.isEmpty()) "Galeri skrinsut" else "${selected.size} dipilih") },
                navigationIcon = {
                    IconButton(onClick = { if (selected.isNotEmpty()) selected = emptySet() else onBack() }) {
                        Icon(if (selected.isEmpty()) Icons.AutoMirrored.Rounded.ArrowBack else Icons.Rounded.Close, "Kembali")
                    }
                },
                actions = {
                    if (selected.isNotEmpty()) {
                        TextButton(onClick = { report = true }) { Icon(Icons.Rounded.Description, null); Spacer(Modifier.width(6.dp)); Text("Laporan…") }
                    } else if (!entries.isNullOrEmpty()) {
                        IconButton(onClick = { selected = setOf(entries!!.first().id) }) { Icon(Icons.Rounded.Checklist, "Pilih untuk laporan") }
                    }
                },
            )
        },
    ) { pad ->
        val list = entries
        Column(Modifier.padding(pad).fillMaxSize()) {
            info?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp)) }
            when {
                list == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                list.isEmpty() -> Column(Modifier.fillMaxSize().padding(32.dp), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(Icons.Rounded.PhotoCamera, null, Modifier.size(48.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.height(12.dp))
                    Text("Belum ada skrinsut.", style = MaterialTheme.typography.titleSmall)
                    Text(
                        "Ketuk ikon kamera di bilah atas layar mana pun untuk memotret tampilan, atau di Terminal untuk memotret terminal " +
                            "beserta teksnya. Skrinsut disimpan terenkripsi dengan vault ini.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                else -> {
                    val groups = list.groupBy { it.meta.time.take(10) }
                    if (selected.isNotEmpty()) Text(
                        "Pilih skrinsut untuk laporan sederhana (HTML + Markdown + gambar, dibagikan sebagai .zip).",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp),
                    )
                    LazyVerticalGrid(GridCells.Adaptive(150.dp), contentPadding = PaddingValues(12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        groups.forEach { (day, items) ->
                            item(span = { GridItemSpan(maxLineSpan) }, key = "h-$day") {
                                Text(day, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
                            }
                            items(items, key = { it.file.absolutePath }) { e ->
                                val sel = e.id in selected
                                LaunchedEffect(e.file, e.meta) {
                                    if (thumbs[e.file.absolutePath] == null) withContext(Dispatchers.IO) {
                                        runCatching { store.decode(vault.shotRead(e.file.absolutePath).png, 320)?.asImageBitmap() }.getOrNull()
                                    }?.let { thumbs[e.file.absolutePath] = it }
                                }
                                Card(
                                    Modifier.combinedClickable(
                                        onClick = {
                                            if (selected.isNotEmpty()) selected = if (sel) selected - e.id else selected + e.id else viewing = e
                                        },
                                        onLongClick = { selected = if (sel) selected - e.id else selected + e.id },
                                    ),
                                    border = if (sel) BorderStroke(2.dp, Brand.VioletLight) else null,
                                ) {
                                    Box(Modifier.fillMaxWidth().aspectRatio(1.4f).background(Color.Black)) {
                                        thumbs[e.file.absolutePath]?.let { Image(it, null, Modifier.fillMaxSize(), alignment = Alignment.TopCenter, contentScale = ContentScale.Crop) }
                                        if (selected.isNotEmpty()) Icon(
                                            if (sel) Icons.Rounded.CheckCircle else Icons.Rounded.RadioButtonUnchecked, null,
                                            Modifier.align(Alignment.TopEnd).padding(6.dp), tint = if (sel) Brand.VioletLight else Color.White,
                                        )
                                        if (e.meta.redacted) Icon(Icons.Rounded.Shield, "Ada area disamarkan", Modifier.align(Alignment.BottomEnd).padding(6.dp).size(16.dp), tint = Color(0xFF34D399))
                                    }
                                    Column(Modifier.padding(8.dp)) {
                                        Text(
                                            listOfNotNull(e.meta.menu, e.meta.server).joinToString(" · "),
                                            style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            ReportBuilder.whenText(e.meta).drop(11) + (e.meta.note?.let { " · $it" } ?: ""),
                                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (report) {
        val chosen = entries.orEmpty().filter { it.id in selected }
        ReportDialog(chosen.size, onDismiss = { report = false }) { title, kind, note ->
            report = false
            scope.launch {
                runCatching {
                    val zip = withContext(Dispatchers.IO) { store.buildReport(vault, chosen, title, kind, note) }
                    vault.audit("report.create", kind.label, "${chosen.size} gambar · ${zip.name}", true)
                    selected = emptySet()
                    share(context, zip, "application/zip", "Bagikan laporan (${zip.name})")
                }.onFailure { info = "Laporan gagal dibuat: ${it.message}" }
            }
        }
    }
}

@Composable
private fun ReportDialog(count: Int, onDismiss: () -> Unit, onCreate: (String, ReportKind, String?) -> Unit) {
    var title by remember { mutableStateOf("") }
    var kind by remember { mutableStateOf(ReportKind.PEKERJAAN) }
    var note by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        icon = { Icon(Icons.Rounded.Description, null) },
        title = { Text("Laporan sederhana") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("$count skrinsut dirangkum menjadi laporan.html, laporan.md, bahan.md, dan folder gambar/ dalam satu berkas .zip.", style = MaterialTheme.typography.bodySmall)
                Picker("Jenis laporan", ReportKind.entries, kind, { it.label }) { kind = it }
                OutlinedTextField(title, { title = it }, label = { Text("Judul") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                OutlinedTextField(note, { note = it }, label = { Text("Catatan tambahan (opsional)") }, minLines = 2, modifier = Modifier.fillMaxWidth())
                Text(
                    "Hasil laporan TIDAK terenkripsi dan bisa terbaca oleh aplikasi tujuan berbagi. Periksa gambar — rahasia yang " +
                        "terlihat di gambar tidak disaring otomatis (samarkan dulu di galeri bila perlu).",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error,
                )
            }
        },
        confirmButton = { Button(enabled = title.isNotBlank(), onClick = { onCreate(title.trim(), kind, note.trim().ifEmpty { null }) }) { Text("Buat & bagikan") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ShotViewer(app: GoShellApp, vault: Vault, entry: ShotEntry, onEdit: () -> Unit, onClose: () -> Unit) {
    val store = app.screenshots
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var image by remember(entry.file) { mutableStateOf<ImageBitmap?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var note by remember(entry.file, entry.meta) { mutableStateOf(entry.meta.note ?: "") }
    var confirmShare by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val m = entry.meta
    LaunchedEffect(entry.file) {
        image = withContext(Dispatchers.IO) {
            runCatching { store.decode(vault.shotRead(entry.file.absolutePath).png)?.asImageBitmap() }.onFailure { error = it.message }.getOrNull()
        }
    }
    BackHandler(onBack = onClose)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(listOfNotNull(m.menu, m.server).joinToString(" · "), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = { IconButton(onClick = onClose) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Kembali") } },
                actions = {
                    IconButton(onClick = onEdit, enabled = image != null) { Icon(Icons.Rounded.Crop, "Samarkan / potong") }
                    IconButton(onClick = { confirmShare = true }) { Icon(Icons.Rounded.Share, "Bagikan PNG") }
                    IconButton(onClick = { confirmDelete = true }) { Icon(Icons.Rounded.DeleteOutline, "Hapus") }
                },
            )
        },
    ) { pad ->
        Column(Modifier.padding(pad).fillMaxSize().verticalScroll(rememberScrollState()).padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            image?.let {
                Image(it, null, Modifier.fillMaxWidth().aspectRatio(it.width.toFloat() / max(1, it.height)).clip(RoundedCornerShape(8.dp)).border(1.dp, Brand.Outline, RoundedCornerShape(8.dp)), contentScale = ContentScale.Fit)
            }
            if (image == null && error == null) LinearProgressIndicator(Modifier.fillMaxWidth())
            Text(
                "${ReportBuilder.whenText(m)} · ${m.source} · ${m.width}×${m.height}" + (if (m.redacted) " · ada area disamarkan" else "") +
                    (m.origin?.let { " · salinan dari $it" } ?: "") + (m.agent?.let { " · diambil $it" } ?: ""),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(note, { note = it }, label = { Text("Catatan") }, singleLine = true, modifier = Modifier.weight(1f))
                if (note != (m.note ?: "")) IconButton(onClick = {
                    scope.launch {
                        runCatching {
                            withContext(Dispatchers.IO) { vault.shotUpdateMeta(entry.file.absolutePath, m.copy(note = note.trim().ifEmpty { null })) }
                            store.revision.value++
                        }.onFailure { error = "Catatan tidak tersimpan: ${it.message}" }
                    }
                }) { Icon(Icons.Rounded.Check, "Simpan catatan") }
            }
            m.text?.let { t ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Teks layar terminal (rahasia yang dikenali disamarkan)", style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                    TextButton(onClick = {
                        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Teks terminal", t))
                    }) { Text("Salin") }
                }
                SelectionContainer {
                    Text(
                        t, fontFamily = FontFamily.Monospace, fontSize = 11.sp, lineHeight = 15.sp, color = Color(0xFFE6EDF3),
                        modifier = Modifier.fillMaxWidth().background(Color(0xFF0D1117), RoundedCornerShape(6.dp)).horizontalScroll(rememberScrollState()).padding(10.dp),
                    )
                }
            }
        }
    }
    if (confirmShare) AlertDialog(
        onDismissRequest = { confirmShare = false },
        title = { Text("Bagikan PNG?") },
        text = { Text("Gambar dibagikan TIDAK terenkripsi ke aplikasi yang Anda pilih. Pastikan tidak ada rahasia yang terlihat (samarkan dulu bila perlu).") },
        confirmButton = {
            Button(onClick = {
                confirmShare = false
                scope.launch {
                    runCatching {
                        val f = withContext(Dispatchers.IO) { store.exportPng(vault, entry) }
                        vault.audit("screenshot.export", entry.id, m.menu, true)
                        share(context, f, "image/png", "Bagikan skrinsut")
                    }.onFailure { error = "Ekspor gagal: ${it.message}" }
                }
            }) { Text("Bagikan") }
        },
        dismissButton = { TextButton(onClick = { confirmShare = false }) { Text("Batal") } },
    )
    if (confirmDelete) ConfirmDialog(
        "Hapus skrinsut?", "Skrinsut ${entry.id} dihapus permanen dari perangkat ini.",
        onConfirm = {
            if (store.delete(entry.file)) vault.audit("screenshot.delete", entry.id, m.menu, true)
            onClose()
        },
        onDismiss = { confirmDelete = false },
    )
}

/** Penyunting: seret kotak untuk menyamarkan (warna padat) atau memotong; hasil selalu salinan baru terenkripsi. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ShotEditor(app: GoShellApp, vault: Vault, entry: ShotEntry, onDone: () -> Unit) {
    val store = app.screenshots
    val scope = rememberCoroutineScope()
    var bitmap by remember { mutableStateOf<Bitmap?>(null) }
    var cropMode by remember { mutableStateOf(false) }
    val redactions = remember { mutableStateListOf<PixelRect>() }
    var crop by remember { mutableStateOf<PixelRect?>(null) }
    var drag by remember { mutableStateOf<Pair<Offset, Offset>?>(null) }
    var box by remember { mutableStateOf(IntSize.Zero) }
    var keepText by remember { mutableStateOf(false) }
    var deleteOriginal by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(entry.file) {
        bitmap = withContext(Dispatchers.IO) { runCatching { store.decode(vault.shotRead(entry.file.absolutePath).png) }.onFailure { error = it.message }.getOrNull() }
    }
    BackHandler(onBack = onDone)
    val bmp = bitmap
    // Pemetaan koordinat tampilan ↔ piksel gambar (ContentScale.Fit, rata tengah)
    val scale = if (bmp == null || box.width == 0) 1f else min(box.width.toFloat() / bmp.width, box.height.toFloat() / bmp.height)
    val offX = if (bmp == null) 0f else (box.width - bmp.width * scale) / 2
    val offY = if (bmp == null) 0f else (box.height - bmp.height * scale) / 2
    fun toPx(o: Offset) = Offset((o.x - offX) / scale, (o.y - offY) / scale)

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Sunting") },
                navigationIcon = { IconButton(onClick = onDone) { Icon(Icons.Rounded.Close, "Batal") } },
                actions = {
                    IconButton(enabled = redactions.isNotEmpty() || crop != null, onClick = { if (crop != null && cropMode) crop = null else if (redactions.isNotEmpty()) redactions.removeAt(redactions.lastIndex) else crop = null }) {
                        Icon(Icons.AutoMirrored.Rounded.Undo, "Urungkan")
                    }
                    TextButton(
                        enabled = bmp != null && !saving && (redactions.isNotEmpty() || crop != null),
                        onClick = {
                            val b = bmp ?: return@TextButton
                            saving = true
                            scope.launch {
                                runCatching {
                                    withContext(Dispatchers.IO) {
                                        val w = b.width
                                        val h = b.height
                                        val px = IntArray(w * h).also { b.getPixels(it, 0, w, 0, 0, w, h) }
                                        ShotEdit.redact(px, w, h, redactions.toList())
                                        val (out, ow, oh) = ShotEdit.crop(px, w, h, crop ?: PixelRect(0, 0, 0, 0))
                                        val result = Bitmap.createBitmap(out, ow, oh, Bitmap.Config.ARGB_8888)
                                        val meta = ShotEdit.editedCopy(entry.meta, entry.id, ow, oh, redactions.size, ow != w || oh != h, keepText, Screenshots.nowIso())
                                        store.save(vault, meta, result)
                                        vault.audit("screenshot.redact", entry.id, "${redactions.size} area" + if (ow != w || oh != h) " + potong" else "", true)
                                        if (deleteOriginal && store.delete(entry.file)) vault.audit("screenshot.delete", entry.id, entry.meta.menu, true)
                                    }
                                    onDone()
                                }.onFailure { error = "Gagal menyimpan: ${it.message}"; saving = false }
                            }
                        },
                    ) { Text("Simpan salinan") }
                },
            )
        },
    ) { pad ->
        Column(Modifier.padding(pad).fillMaxSize()) {
            Row(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                FilterChip(!cropMode, { cropMode = false }, label = { Text("Samarkan") }, leadingIcon = { Icon(Icons.Rounded.FormatColorFill, null) })
                FilterChip(cropMode, { cropMode = true }, label = { Text("Potong") }, leadingIcon = { Icon(Icons.Rounded.Crop, null) })
                Text(if (cropMode) "Seret untuk memilih area yang disimpan" else "Seret kotak di atas rahasia", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(12.dp)) }
            Box(
                Modifier.weight(1f).fillMaxWidth().padding(12.dp).background(Color.Black).onSizeChanged { box = it }
                    .pointerInput(bmp, cropMode, scale) {
                        if (bmp == null) return@pointerInput
                        detectDragGestures(
                            onDragStart = { drag = it to it },
                            onDrag = { c, _ -> drag = drag?.first?.let { s -> s to c.position } },
                            onDragEnd = {
                                drag?.let { (a, b) ->
                                    val p = toPx(a)
                                    val q = toPx(b)
                                    val r = PixelRect.fromPoints(p.x, p.y, q.x, q.y).clamp(bmp.width, bmp.height)
                                    if (r.w >= 4 && r.h >= 4) { if (cropMode) crop = r else redactions += r }
                                }
                                drag = null
                            },
                            onDragCancel = { drag = null },
                        )
                    },
            ) {
                bmp?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                if (bmp != null) Canvas(Modifier.fillMaxSize()) {
                    fun rectOf(r: PixelRect) = Offset(offX + r.x * scale, offY + r.y * scale) to Size(r.w * scale, r.h * scale)
                    redactions.forEach { r -> val (o, s) = rectOf(r); drawRect(Color(ShotEdit.REDACT_COLOR), o, s) }
                    crop?.let { r ->
                        val (o, s) = rectOf(r)
                        // Gelapkan area di luar potongan
                        drawRect(Color(0x99000000), Offset(offX, offY), Size(bmp.width * scale, o.y - offY))
                        drawRect(Color(0x99000000), Offset(offX, o.y + s.height), Size(bmp.width * scale, offY + bmp.height * scale - o.y - s.height))
                        drawRect(Color(0x99000000), Offset(offX, o.y), Size(o.x - offX, s.height))
                        drawRect(Color(0x99000000), Offset(o.x + s.width, o.y), Size(offX + bmp.width * scale - o.x - s.width, s.height))
                        drawRect(Brand.VioletLight, o, s, style = Stroke(2.dp.toPx()))
                    }
                    drag?.let { (a, b) ->
                        drawRect(
                            if (cropMode) Brand.VioletLight else Color(0xFFF87171),
                            Offset(min(a.x, b.x), min(a.y, b.y)), Size(kotlin.math.abs(b.x - a.x), kotlin.math.abs(b.y - a.y)), style = Stroke(2.dp.toPx()),
                        )
                    }
                }
            }
            Column(Modifier.padding(horizontal = 12.dp, vertical = 4.dp)) {
                if (entry.meta.text != null) Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(keepText, { keepText = it })
                    Text("Sertakan teks terminal di salinan (teks bisa memuat hal yang disamarkan di gambar)", style = MaterialTheme.typography.bodySmall)
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(deleteOriginal, { deleteOriginal = it })
                    Text("Hapus skrinsut asli setelah salinan tersimpan", style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}
