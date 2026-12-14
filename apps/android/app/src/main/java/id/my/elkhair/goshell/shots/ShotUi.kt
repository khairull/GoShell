package id.my.elkhair.goshell.shots

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CameraAlt
import androidx.compose.material.icons.rounded.Collections
import androidx.compose.material.icons.rounded.PhotoCamera
import androidx.compose.material3.*
import androidx.compose.material3.ripple
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.core.RevealGuard
import id.my.elkhair.goshell.termview.TerminalView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.goshell_core.ShotMeta
import uniffi.goshell_core.Vault

/**
 * Pengambil skrinsut aplikasi sendiri (docs/RENCANA-SKRINSUT.md §9 Android). Tampilan direkam lewat
 * [GraphicsLayer] Compose (dirender ulang di dalam aplikasi), jadi tetap berfungsi dengan `FLAG_SECURE` — flag itu
 * hanya memblokir tangkapan layar sistem/aplikasi lain dan tidak dilepas. Dialog/menu (jendela terpisah) tidak ikut.
 */
class ShotHost(
    private val store: Screenshots,
    private val vault: Vault,
    private val scope: CoroutineScope,
    val layer: GraphicsLayer,
    val openGallery: () -> Unit,
) {
    /** Skrinsut terakhir untuk toast "tersimpan · catatan · galeri". */
    var last by mutableStateOf<ShotEntry?>(null)
    var error by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
        private set

    /** Skrinsut tampilan aplikasi saat ini (sumber "tampilan"). */
    fun takeView(menu: String, server: String? = null) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                // Kata sandi yang sedang diperlihatkan disembunyikan dulu (perlu verifikasi ulang untuk dilihat)
                RevealGuard.revoke()
                last = null
                delay(120) // beri waktu 1–2 frame agar tampilan tanpa kata sandi & toast sudah digambar
                val bmp = layer.toImageBitmap().asAndroidBitmap().copy(Bitmap.Config.ARGB_8888, false)
                save(meta(menu, "tampilan", server, null, null), bmp)
            } catch (e: Throwable) {
                error = "Skrinsut gagal: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                busy = false
            }
        }
    }

    /** Skrinsut terminal aktif (gambar view terminal + teks layar terlihat yang disaring). */
    fun takeTerminal(view: TerminalView, background: Int, server: String) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                last = null
                if (view.width <= 0 || view.height <= 0) throw IllegalStateException("terminal belum tampil")
                val bmp = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                Canvas(bmp).apply { drawColor(background); view.draw(this) }
                save(meta("Terminal", "terminal", server, server, terminalText(view)), bmp)
            } catch (e: Throwable) {
                error = "Skrinsut gagal: ${e.message ?: e.javaClass.simpleName}"
            } finally {
                busy = false
            }
        }
    }

    private fun meta(menu: String, source: String, server: String?, tab: String?, text: String?) = ShotMeta(
        v = 1u, time = Screenshots.nowIso(), menu = menu, source = source, server = server?.takeIf { it.isNotBlank() },
        tab = tab?.takeIf { it.isNotBlank() }, note = null, width = 0u, height = 0u, text = text?.takeIf { it.isNotBlank() },
        origin = null, redacted = false, agent = null,
    )

    private suspend fun save(meta: ShotMeta, bmp: Bitmap) {
        val f = withContext(Dispatchers.IO) { store.save(vault, meta, bmp) }
        runCatching { vault.audit("screenshot.take", meta.menu, meta.source, true) }
        last = ShotEntry(f, vault.shotReadMeta(f.absolutePath))
    }

    /** Ubah catatan skrinsut terakhir (dari toast). */
    fun setNote(entry: ShotEntry, note: String) {
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    vault.shotUpdateMeta(entry.file.absolutePath, entry.meta.copy(note = note.trim().ifEmpty { null }))
                }
                store.revision.value++
            }.onFailure { error = "Catatan tidak tersimpan: ${it.message}" }
        }
    }

    companion object {
        /** Teks layar terminal yang terlihat (bukan scrollback), baris kosong di akhir dibuang, rahasia disaring. */
        fun terminalText(view: TerminalView): String? {
            val em = view.mEmulator ?: return null
            val top = view.topRow
            val raw = runCatching { em.screen.getSelectedText(0, top, em.mColumns - 1, top + em.mRows - 1) }.getOrNull() ?: return null
            return SecretRedact.apply(raw.lines().joinToString("\n") { it.trimEnd() }.trimEnd('\n'))
        }
    }
}

val LocalShots = staticCompositionLocalOf<ShotHost?> { null }

/** Bungkus isi aplikasi agar bisa direkam oleh [ShotHost]; toast skrinsut digambar di luar rekaman. */
@Composable
fun ShotRoot(store: Screenshots, vault: Vault, openGallery: () -> Unit, content: @Composable () -> Unit) {
    val layer = rememberGraphicsLayer()
    val scope = rememberCoroutineScope()
    val host = remember(vault) { ShotHost(store, vault, scope, layer, openGallery) }
    CompositionLocalProvider(LocalShots provides host) {
        Box(Modifier.fillMaxSize()) {
            Box(
                Modifier.fillMaxSize().drawWithContent {
                    layer.record { this@drawWithContent.drawContent() }
                    drawLayer(layer)
                },
            ) { content() }
            ShotToast(host, Modifier.align(Alignment.BottomCenter))
        }
    }
}

@Composable
private fun ShotToast(host: ShotHost, modifier: Modifier) {
    val last = host.last
    var noteFor by remember { mutableStateOf<ShotEntry?>(null) }
    LaunchedEffect(last) { if (last != null) { delay(6000); if (host.last === last) host.last = null } }
    LaunchedEffect(host.error) { if (host.error != null) { delay(5000); host.error = null } }
    Column(modifier.padding(16.dp).navigationBarsPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
        AnimatedVisibility(last != null, enter = fadeIn(), exit = fadeOut()) {
            Surface(shape = MaterialTheme.shapes.large, tonalElevation = 6.dp, shadowElevation = 6.dp) {
                Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.CameraAlt, null, tint = Color(0xFF34D399))
                    Spacer(Modifier.width(8.dp))
                    Text("Skrinsut tersimpan", style = MaterialTheme.typography.bodyMedium)
                    TextButton(onClick = { noteFor = host.last; host.last = null }) { Text("Catatan") }
                    TextButton(onClick = { host.last = null; host.openGallery() }) { Text("Galeri") }
                }
            }
        }
        host.error?.let { Surface(shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.errorContainer) { Text(it, Modifier.padding(12.dp)) } }
    }
    noteFor?.let { e ->
        var text by remember(e) { mutableStateOf(e.meta.note ?: "") }
        AlertDialog(
            onDismissRequest = { noteFor = null },
            title = { Text("Catatan skrinsut") },
            text = { OutlinedTextField(text, { text = it }, singleLine = true, label = { Text("Keterangan singkat") }, modifier = Modifier.fillMaxWidth()) },
            confirmButton = { Button(onClick = { host.setNote(e, text); noteFor = null }) { Text("Simpan") } },
            dismissButton = { TextButton(onClick = { noteFor = null }) { Text("Batal") } },
        )
    }
}

/**
 * Tombol kamera di app bar: ketuk = skrinsut tampilan ini; tekan lama = menu (skrinsut / galeri).
 * [onTap] menggantikan skrinsut tampilan (mis. layar Terminal memotret terminal aktif).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ShotButton(menu: String, server: String? = null, tint: Color = Color.Unspecified, modifier: Modifier = Modifier, onTap: (() -> Unit)? = null) {
    val host = LocalShots.current ?: return
    var open by remember { mutableStateOf(false) }
    val take = { onTap?.invoke() ?: host.takeView(menu, server) }
    Box {
        Box(
            modifier.size(48.dp).clip(CircleShape).combinedClickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = ripple(bounded = false, radius = 24.dp),
                enabled = !host.busy,
                onClickLabel = "Skrinsut",
                onLongClickLabel = "Menu skrinsut",
                onClick = take,
                onLongClick = { open = true },
            ),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Rounded.PhotoCamera, "Skrinsut (tekan lama: menu)", tint = if (tint == Color.Unspecified) LocalContentColor.current else tint)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            DropdownMenuItem(
                text = { Text(if (onTap != null) "Skrinsut terminal" else "Skrinsut tampilan ini") },
                leadingIcon = { Icon(Icons.Rounded.PhotoCamera, null) },
                onClick = { open = false; take() },
            )
            DropdownMenuItem(text = { Text("Galeri skrinsut…") }, leadingIcon = { Icon(Icons.Rounded.Collections, null) }, onClick = { open = false; host.openGallery() })
        }
    }
}
