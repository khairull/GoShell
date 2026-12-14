package id.my.elkhair.goshell.terminal

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Typeface
import android.util.TypedValue
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.inputmethod.InputMethodManager
import androidx.core.content.FileProvider
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material.icons.automirrored.rounded.*
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import id.my.elkhair.goshell.core.Prefs
import id.my.elkhair.goshell.termview.TermSession
import id.my.elkhair.goshell.termview.TerminalView
import id.my.elkhair.goshell.termview.TerminalViewClient
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.goshell_core.knownHostsTrust

/** Status modifier dari baris tombol ekstra: sekali tekan = untuk satu tombol berikutnya, tekan lama = terkunci. */
class Modifiers {
    var ctrl by mutableStateOf(false)
    var ctrlLocked by mutableStateOf(false)
    var alt by mutableStateOf(false)
    var altLocked by mutableStateOf(false)

    fun readCtrl(): Boolean = (ctrl || ctrlLocked).also { if (ctrl && !ctrlLocked) ctrl = false }
    fun readAlt(): Boolean = (alt || altLocked).also { if (alt && !altLocked) alt = false }
}

private class Client(
    private val context: Context,
    private val mods: Modifiers,
    private val view: () -> TerminalView?,
    private val fontSp: MutableState<Float>,
    private val onNextTab: () -> Unit,
    private val onToggleSidebar: (() -> Unit)?,
    private val onTap: () -> Unit,
) : TerminalViewClient {
    override fun onScale(scale: Float): Float {
        if (scale < 0.9f || scale > 1.1f) {
            fontSp.value = (fontSp.value * (if (scale > 1f) 1.1f else 0.9f)).coerceIn(8f, 32f)
            return 1.0f
        }
        return scale
    }

    override fun onSingleTapUp(e: MotionEvent) {
        view()?.requestFocus()
        onTap()
    }

    override fun shouldBackButtonBeMappedToEscape() = false
    // Input berbasis karakter: tanpa saran/koreksi keyboard (juga lebih aman untuk password di terminal)
    override fun shouldEnforceCharBasedInput() = true
    override fun shouldUseCtrlSpaceWorkaround() = false
    override fun isTerminalViewSelected() = true
    override fun copyModeChanged(copyMode: Boolean) {}

    override fun onKeyDown(keyCode: Int, e: KeyEvent, session: TermSession): Boolean {
        // Keyboard fisik: Ctrl+Shift+V = tempel, Ctrl+Tab = pindah tab sesi, Ctrl+B = ringkas/lebarkan panel tablet
        if (e.isCtrlPressed && e.isShiftPressed && keyCode == KeyEvent.KEYCODE_V) {
            session.onPasteTextFromClipboard()
            return true
        }
        if (e.isCtrlPressed && keyCode == KeyEvent.KEYCODE_TAB) {
            onNextTab()
            return true
        }
        if (e.isCtrlPressed && !e.isShiftPressed && keyCode == KeyEvent.KEYCODE_B && onToggleSidebar != null) {
            onToggleSidebar.invoke()
            return true
        }
        return false
    }

    override fun onKeyUp(keyCode: Int, e: KeyEvent) = false
    override fun onLongPress(event: MotionEvent) = false
    override fun readControlKey() = mods.readCtrl()
    override fun readAltKey() = mods.readAlt()
    override fun readShiftKey() = false
    override fun readFnKey() = false
    override fun onCodePoint(codePoint: Int, ctrlDown: Boolean, session: TermSession) = false
    override fun onEmulatorSet() {
        view()?.setTerminalCursorBlinkerRate(500)
        view()?.setTerminalCursorBlinkerState(true, true)
    }

    override fun logError(tag: String?, message: String?) {}
    override fun logWarn(tag: String?, message: String?) {}
    override fun logInfo(tag: String?, message: String?) {}
    override fun logDebug(tag: String?, message: String?) {}
    override fun logVerbose(tag: String?, message: String?) {}
    override fun logStackTraceWithMessage(tag: String?, message: String?, e: Exception?) {}
    override fun logStackTrace(tag: String?, e: Exception?) {}
}

/** Tombol bar tab tidak boleh mengambil fokus keyboard dari terminal. */
private val noFocus = Modifier.focusProperties { canFocus = false }

private fun spToPx(context: Context, sp: Float) =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp, context.resources.displayMetrics).toInt()

@Composable
fun TerminalScreen(
    manager: SessionManager,
    vault: uniffi.goshell_core.Vault,
    onBack: () -> Unit,
    onTrusted: () -> Unit = {},
    onToggleSidebar: (() -> Unit)? = null,
) {
    val sessions by manager.sessions.collectAsState()
    val activeId by manager.active.collectAsState()
    val broadcast by manager.broadcast.collectAsState()
    val session = sessions.firstOrNull { it.id == activeId } ?: run {
        LaunchedEffect(Unit) { onBack() }
        return
    }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val mods = remember { Modifiers() }
    val fontSp = remember { mutableStateOf(14f) }
    var termView by remember { mutableStateOf<TerminalView?>(null) }
    val state by session.state.collectAsState()
    val termTheme by session.theme.collectAsState()
    val sudoConfirmReason by session.sudoConfirmReason.collectAsState()
    val sudoNotice by session.sudoNotice.collectAsState()
    val recording by session.recording.collectAsState()

    val cfg = LocalConfiguration.current
    val wide = cfg.screenWidthDp >= 840
    val hardwareKeyboard = cfg.keyboard == Configuration.KEYBOARD_QWERTY && cfg.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO
    val keyboardMode = remember { Prefs.keyboardMode(context) }
    val extraMode = remember { Prefs.extraKeysMode(context) }
    // Keyboard GoShell dipakai bila dipilih dan tidak ada keyboard fisik (RANCANGAN-ANDROID §5.2)
    val useGoKeyboard = keyboardMode == Prefs.KeyboardMode.GOSHELL && !hardwareKeyboard
    var goKeyboardVisible by remember { mutableStateOf(true) }
    var snippets by remember { mutableStateOf(false) }
    var cliDict by remember { mutableStateOf(false) }
    var themePicker by remember { mutableStateOf(false) }
    val showExtra = when (extraMode) {
        Prefs.ExtraKeysMode.ALWAYS -> true
        Prefs.ExtraKeysMode.HIDDEN -> false
        Prefs.ExtraKeysMode.AUTO -> !hardwareKeyboard
    }
    fun showSystemKeyboard(v: TerminalView) {
        if (!useGoKeyboard && !hardwareKeyboard) context.getSystemService(InputMethodManager::class.java).showSoftInput(v, 0)
    }

    // Sambungkan setelah tampilan memberi ukuran pertama
    LaunchedEffect(session) {
        session.ready.first { it }
        if (session.state.value == SshTermSession.State.Waiting) session.connect()
    }

    // Edge-to-edge (Android 15+): jangan tertutup status bar / navigasi
    Column(Modifier.fillMaxSize().background(termTheme.bgColor).systemBarsPadding().imePadding()) {
        // Tab sesi + alat cepat (Snippet, Tema, Broadcast multi-tab, Rekam sesi)
        Row(
            Modifier.fillMaxWidth().background(Color(0xFF151024)).horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (!wide) IconButton(onClick = onBack, modifier = noFocus) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Kembali ke host", tint = Color(0xFFB7ADCF)) }
            val shots = id.my.elkhair.goshell.shots.LocalShots.current
            id.my.elkhair.goshell.shots.ShotButton("Terminal", session.label, tint = Color(0xFFB7ADCF), modifier = noFocus) {
                termView?.let { shots?.takeTerminal(it, termTheme.bg, session.label) }
            }
            IconButton(onClick = { snippets = true }, modifier = noFocus) { Icon(Icons.Rounded.Bolt, "Snippet", tint = Color(0xFFFBBF24)) }
            IconButton(onClick = { cliDict = true }, modifier = noFocus) { Icon(Icons.Rounded.MenuBook, "Kamus CLI", tint = Color(0xFF34D399)) }
            IconButton(onClick = { themePicker = true }, modifier = noFocus) { Icon(Icons.Rounded.Palette, "Tema terminal", tint = Color(0xFFC4B5FD)) }
            if (sessions.size > 1) {
                IconButton(onClick = { manager.toggleBroadcast() }, modifier = noFocus) {
                    Icon(
                        Icons.Rounded.CellTower,
                        contentDescription = if (broadcast) "Matikan broadcast" else "Broadcast ke semua tab",
                        tint = if (broadcast) Color(0xFFFB923C) else Color(0xFF6B6385),
                    )
                }
            }
            if (wide || recording) {
                IconButton(
                    onClick = {
                        if (recording) {
                            val file = session.stopRecording()
                            if (file != null) {
                                val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
                                (context.applicationContext as id.my.elkhair.goshell.GoShellApp).vaults.launchingExternal()
                                context.startActivity(
                                    Intent.createChooser(
                                        Intent(Intent.ACTION_SEND)
                                            .setType("application/octet-stream")
                                            .putExtra(Intent.EXTRA_STREAM, uri)
                                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                                        "Bagikan rekaman sesi (${file.name})",
                                    )
                                )
                            }
                        } else {
                            session.startRecording()
                        }
                    },
                    modifier = noFocus,
                ) {
                    Icon(
                        if (recording) Icons.Rounded.StopCircle else Icons.Rounded.RadioButtonChecked,
                        contentDescription = if (recording) "Hentikan & ekspor rekaman" else "Rekam sesi",
                        tint = if (recording) Color(0xFFF87171) else Color(0xFFB7ADCF),
                    )
                }
            }
            if (useGoKeyboard) IconButton(onClick = { goKeyboardVisible = !goKeyboardVisible }, modifier = noFocus) {
                Icon(if (goKeyboardVisible) Icons.Rounded.KeyboardHide else Icons.Rounded.Keyboard, "Keyboard", tint = if (goKeyboardVisible) Color(0xFFC4B5FD) else Color(0xFFB7ADCF))
            }
            sessions.forEach { s ->
                val selected = s.id == session.id
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = { manager.select(s.id) }, modifier = noFocus) {
                        Icon(Icons.Rounded.Terminal, null, tint = if (selected) Color(0xFFD946EF) else Color(0xFF6B6385), modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(s.label, color = if (selected) Color(0xFFF5F3FF) else Color(0xFFB7ADCF), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (selected) IconButton(onClick = { manager.close(s.id) }, modifier = noFocus) { Icon(Icons.Rounded.Close, "Tutup tab", tint = Color(0xFFB7ADCF)) }
                }
            }
        }
        if (broadcast && sessions.size > 1) {
            Row(
                Modifier.fillMaxWidth().background(Color(0xFF4A2A12)).padding(horizontal = 12.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.CellTower, null, tint = Color(0xFFFB923C), modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(8.dp))
                Text("Mode Broadcast aktif — input dikirim ke ${sessions.size} tab terbuka", color = Color(0xFFFFD7B5), fontSize = 12.sp, modifier = Modifier.weight(1f))
                TextButton(onClick = { manager.toggleBroadcast() }, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)) { Text("Matikan", color = Color(0xFFFB923C), fontSize = 12.sp) }
            }
        }
        if (sudoConfirmReason != null && session.hasPassword) {
            Row(
                Modifier.fillMaxWidth().background(Color(0xFF2A1748)).padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Key, null, tint = Color(0xFFC4B5FD), modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(8.dp))
                Column(Modifier.weight(1f)) {
                    Text("Konfirmasi password sudo", color = Color(0xFFECE7F6), fontSize = 12.sp)
                    Text(sudoConfirmReason ?: "", color = Color(0xFFB7ADCF), fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                Button(onClick = { session.confirmSudoPassword() }, contentPadding = PaddingValues(horizontal = 12.dp, vertical = 2.dp)) { Text("Kirim", fontSize = 12.sp) }
                IconButton(onClick = { session.dismissSudoPrompt() }, modifier = Modifier.size(28.dp)) { Icon(Icons.Rounded.Close, "Tutup", tint = Color(0xFFB7ADCF), modifier = Modifier.size(16.dp)) }
            }
        } else if (sudoNotice != null) {
            Row(
                Modifier.fillMaxWidth().background(Color(0xFF14352B)).padding(horizontal = 12.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.CheckCircle, null, tint = Color(0xFF34D399), modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(8.dp))
                Text(sudoNotice ?: "", color = Color(0xFFA7F3D0), fontSize = 12.sp)
            }
        }

        Box(Modifier.weight(1f).fillMaxWidth()) {
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { ctx ->
                    TerminalView(ctx, null).apply {
                        isFocusable = true
                        isFocusableInTouchMode = true
                        // setTextSize membuat renderer; setTypeface baru boleh dipanggil sesudahnya
                        setTextSize(spToPx(ctx, fontSp.value))
                        setTypeface(Typeface.MONOSPACE)
                        setTerminalViewClient(
                            Client(
                                ctx, mods, { termView }, fontSp,
                                onNextTab = { manager.selectNext() },
                                onToggleSidebar = onToggleSidebar,
                            ) {
                                if (useGoKeyboard) goKeyboardVisible = true else termView?.let { showSystemKeyboard(it) }
                            },
                        )
                        termView = this
                    }
                },
                update = { v ->
                    v.setSystemImeEnabled(!useGoKeyboard)
                    val px = spToPx(context, fontSp.value)
                    if (v.textSizePx != px) v.setTextSize(px)
                    if (v.currentSession !== session) {
                        sessions.forEach { it.onScreenUpdated = null }
                        session.onScreenUpdated = { v.onScreenUpdated() }
                        v.attachSession(session)
                        // Fokus input harus di terminal (bukan tombol tab), agar Enter/keyboard fisik masuk ke shell
                        v.post {
                            v.requestFocus()
                            showSystemKeyboard(v)
                        }
                    }
                },
            )
            when (val st = state) {
                SshTermSession.State.Waiting, SshTermSession.State.Connecting ->
                    Text("Menyambung ke ${session.label}…", color = Color(0xFF9CA3AF), modifier = Modifier.align(Alignment.Center))
                is SshTermSession.State.Closed -> Card(Modifier.align(Alignment.Center).padding(24.dp)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(st.message)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = { scope.launch { session.connect() } }) { Text("Sambung ulang") }
                            OutlinedButton(onClick = { manager.close(session.id) }) { Text("Tutup tab") }
                        }
                    }
                }
                else -> {}
            }
        }

        val send: (XKey) -> Unit = { key -> termView?.let { sendKey(it, key) } }
        if (showExtra && (!useGoKeyboard || goKeyboardVisible)) ExtraKeys(mods, send)
        if (useGoKeyboard && goKeyboardVisible) GoKeyboard(mods, send)
    }

    if (snippets) {
        val list = remember { vault.snippets() }
        AlertDialog(
            onDismissRequest = { snippets = false },
            title = { Text("Snippet") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (list.isEmpty()) Text("Belum ada snippet (tab Snippet).")
                    list.forEach { sn ->
                        OutlinedButton(onClick = {
                            // Ditempel (bracketed paste bila didukung server) — pengguna menekan Enter sendiri
                            session.pasteText(sn.command)
                            vault.audit("snippet.paste", session.label, sn.label, true)
                            snippets = false
                        }, modifier = Modifier.fillMaxWidth()) { Text(sn.label, maxLines = 1) }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { snippets = false }) { Text("Tutup") } },
        )
    }

    if (cliDict) {
        CliDictionaryDialog(
            onSendShortcut = { seq ->
                val bytes = seq.toByteArray(Charsets.UTF_8)
                if (broadcast && sessions.size > 1) manager.broadcastBytes(bytes)
                else session.writeDirect(bytes, trackSudoInput = true)
                cliDict = false
            },
            onPasteCommand = { cmd ->
                session.pasteText(cmd)
                cliDict = false
            },
            onDismiss = { cliDict = false },
        )
    }

    if (themePicker) {
        AlertDialog(
            onDismissRequest = { themePicker = false },
            title = { Text("Tema terminal") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    TerminalThemes.ALL.forEach { t ->
                        val active = t.id == termTheme.id
                        OutlinedButton(
                            onClick = { session.setTheme(t); themePicker = false },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Box(Modifier.size(16.dp).background(t.bgColor))
                            Spacer(Modifier.width(10.dp))
                            Text(if (active) "${t.label} ✓" else t.label, modifier = Modifier.weight(1f))
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { themePicker = false }) { Text("Tutup") } },
        )
    }

    (state as? SshTermSession.State.HostKeyUnknown)?.let { st ->
        HostKeyDialog(
            host = st.err.host, port = st.err.port.toInt(), algorithm = st.err.algorithm, fingerprint = st.err.fingerprint,
            onTrust = {
                runCatching { knownHostsTrust(st.err.host, st.err.port, st.err.pubkey) }
                onTrusted()
                scope.launch { session.connect() }
            },
            onCancel = { manager.close(session.id) },
        )
    }
}

@Composable
private fun CliDictionaryDialog(
    onSendShortcut: (String) -> Unit,
    onPasteCommand: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    var query by remember { mutableStateOf("") }
    var category by remember { mutableStateOf("all") }
    var custom by remember { mutableStateOf(id.my.elkhair.goshell.core.CliDictionary.loadCustom(context)) }
    var showAdd by remember { mutableStateOf(false) }

    val all = remember(custom) { custom + id.my.elkhair.goshell.core.CliDictionary.BUILT_IN }
    val filtered = remember(all, query, category) {
        all.filter { e ->
            (category == "all" || e.category.equals(category, ignoreCase = true)) &&
                (query.isBlank() || e.code.contains(query, true) || e.title.contains(query, true) || e.description.contains(query, true))
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Kamus CLI & Shortcut", modifier = Modifier.weight(1f))
                TextButton(onClick = { showAdd = true }) { Text("+ Kustom") }
            }
        },
        text = {
            Column(Modifier.heightIn(max = 420.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = { Text("Cari perintah atau shortcut…") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    id.my.elkhair.goshell.core.CliDictionary.CATEGORIES.forEach { (id, label) ->
                        FilterChip(selected = category == id, onClick = { category = id }, label = { Text(label, fontSize = 12.sp) })
                    }
                }
                androidx.compose.foundation.lazy.LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(filtered.size) { idx ->
                        val e = filtered[idx]
                        OutlinedCard(
                            onClick = {
                                if (e.isShortcut && !e.keystrokeSequence.isNullOrEmpty()) onSendShortcut(e.keystrokeSequence)
                                else onPasteCommand(e.code)
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Row(Modifier.padding(10.dp), verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(e.code, fontFamily = FontFamily.Monospace, fontSize = 13.sp, color = if (e.isShortcut) Color(0xFF34D399) else Color(0xFFC4B5FD))
                                    Text(e.title, style = MaterialTheme.typography.labelMedium)
                                    if (e.description.isNotBlank()) Text(e.description, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                                }
                                if (e.isCustom) {
                                    IconButton(onClick = { custom = id.my.elkhair.goshell.core.CliDictionary.removeCustom(context, e.id) }) {
                                        Icon(Icons.Rounded.DeleteOutline, "Hapus", tint = Color(0xFFF87171))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Tutup") } },
    )

    if (showAdd) {
        var title by remember { mutableStateOf("") }
        var code by remember { mutableStateOf("") }
        var desc by remember { mutableStateOf("") }
        var isShort by remember { mutableStateOf(true) }
        var err by remember { mutableStateOf<String?>(null) }
        AlertDialog(
            onDismissRequest = { showAdd = false },
            title = { Text("Tambah Kamus CLI Kustom") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Kirim sebagai shortcut tombol", Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                        Switch(checked = isShort, onCheckedChange = { isShort = it; err = null })
                    }
                    OutlinedTextField(code, { code = it; err = null }, label = { Text(if (isShort) "Shortcut (mis. Ctrl+O, Alt+6, Esc :wq Enter)" else "Perintah shell") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(title, { title = it }, label = { Text("Judul singkat") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(desc, { desc = it }, label = { Text("Keterangan (opsional)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    err?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                }
            },
            confirmButton = {
                Button(enabled = code.isNotBlank(), onClick = {
                    val (updated, e) = id.my.elkhair.goshell.core.CliDictionary.addCustom(context, title, code, desc, isShort)
                    if (updated != null) { custom = updated; showAdd = false }
                    else err = e
                }) { Text("Simpan") }
            },
            dismissButton = { TextButton(onClick = { showAdd = false }) { Text("Batal") } },
        )
    }
}

/** Tombol di baris ekstra. */
private sealed interface XKey {
    data class Code(val label: String, val keyCode: Int) : XKey
    data class Char(val label: String) : XKey
    data object Ctrl : XKey
    data object Alt : XKey
}

private val EXTRA_KEYS = listOf(
    XKey.Code("ESC", KeyEvent.KEYCODE_ESCAPE), XKey.Ctrl, XKey.Alt, XKey.Code("TAB", KeyEvent.KEYCODE_TAB),
    XKey.Code("←", KeyEvent.KEYCODE_DPAD_LEFT), XKey.Code("↓", KeyEvent.KEYCODE_DPAD_DOWN),
    XKey.Code("↑", KeyEvent.KEYCODE_DPAD_UP), XKey.Code("→", KeyEvent.KEYCODE_DPAD_RIGHT),
    XKey.Char("/"), XKey.Char("-"), XKey.Char("|"), XKey.Char("~"),
    XKey.Code("HOME", KeyEvent.KEYCODE_MOVE_HOME), XKey.Code("END", KeyEvent.KEYCODE_MOVE_END),
    XKey.Code("PGUP", KeyEvent.KEYCODE_PAGE_UP), XKey.Code("PGDN", KeyEvent.KEYCODE_PAGE_DOWN),
)

private fun sendKey(view: TerminalView, key: XKey) {
    when (key) {
        is XKey.Code -> view.onKeyDown(key.keyCode, KeyEvent(KeyEvent.ACTION_DOWN, key.keyCode))
        is XKey.Char -> {
            val cp = key.label.codePointAt(0)
            view.inputCodePoint(cp, false, false)
        }
        else -> {}
    }
    view.requestFocus()
}

@Composable
private fun ExtraKeys(mods: Modifiers, onKey: (XKey) -> Unit) {
    Row(Modifier.fillMaxWidth().background(Color(0xFF1E1733)).horizontalScroll(rememberScrollState())) {
        EXTRA_KEYS.forEach { k ->
            val (label, on) = when (k) {
                XKey.Ctrl -> "CTRL" to (mods.ctrl || mods.ctrlLocked)
                XKey.Alt -> "ALT" to (mods.alt || mods.altLocked)
                is XKey.Code -> k.label to false
                is XKey.Char -> k.label to false
            }
            val locked = (k == XKey.Ctrl && mods.ctrlLocked) || (k == XKey.Alt && mods.altLocked)
            Box(
                Modifier
                    .defaultMinSize(minWidth = 48.dp, minHeight = 44.dp)
                    .background(if (on) Color(0xFF8B5CF6).copy(alpha = if (locked) 0.6f else 0.3f) else Color.Transparent)
                    .combinedClickable(
                        onClick = {
                            when (k) {
                                XKey.Ctrl -> if (mods.ctrlLocked) mods.ctrlLocked = false else mods.ctrl = !mods.ctrl
                                XKey.Alt -> if (mods.altLocked) mods.altLocked = false else mods.alt = !mods.alt
                                else -> onKey(k)
                            }
                        },
                        onLongClick = {
                            when (k) {
                                XKey.Ctrl -> { mods.ctrlLocked = true; mods.ctrl = false }
                                XKey.Alt -> { mods.altLocked = true; mods.alt = false }
                                else -> onKey(k)
                            }
                        },
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(label, color = Color(0xFFE5E7EB), fontFamily = FontFamily.Monospace, fontSize = 13.sp)
            }
        }
    }
}

@Composable
fun HostKeyDialog(host: String, port: Int, algorithm: String, fingerprint: String, onTrust: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text("Server belum dikenal") },
        text = {
            Text(
                "$host:$port\n$algorithm\n\nSHA256 fingerprint:\n$fingerprint\n\n" +
                    "Cocokkan dengan fingerprint dari admin server sebelum melanjutkan. Kunci yang dipercaya ikut tersinkron ke perangkat lain.",
                fontFamily = FontFamily.Monospace,
            )
        },
        confirmButton = { Button(onClick = onTrust) { Text("Percayai & lanjutkan") } },
        dismissButton = { TextButton(onClick = onCancel) { Text("Batal") } },
    )
}

// ---------------------------------------------------------------- Keyboard GoShell (K4)

private enum class Layer { LETTERS, SYMBOLS, SYMBOLS2 }

private val LETTER_ROWS = listOf("qwertyuiop", "asdfghjkl", "zxcvbnm")
private val SYMBOL_ROWS = listOf("1234567890", "@#\$_&-+()/", "*\"':;!?")
private val SYMBOL2_ROWS = listOf("~`|^%=\\<>{}", "[]€£¥•°±×÷", ".,…¿¡§¶")

/**
 * Keyboard terminal di dalam aplikasi: ketikan tidak pernah melewati keyboard sistem/pihak ketiga
 * (tidak ada pembelajaran kata, tidak ada cloud keyboard). CTRL/ALT dari baris ekstra berlaku untuk huruf di sini.
 * Shift sekali-tekan; tekan lama = caps lock. ⌫ dan spasi berulang saat ditahan.
 */
@Composable
private fun GoKeyboard(mods: Modifiers, send: (XKey) -> Unit) {
    var layer by remember { mutableStateOf(Layer.LETTERS) }
    var shift by remember { mutableStateOf(false) }
    var caps by remember { mutableStateOf(false) }
    val rows = when (layer) {
        Layer.LETTERS -> LETTER_ROWS
        Layer.SYMBOLS -> SYMBOL_ROWS
        Layer.SYMBOLS2 -> SYMBOL2_ROWS
    }

    fun type(ch: String) {
        val upper = layer == Layer.LETTERS && (shift || caps)
        send(XKey.Char(if (upper) ch.uppercase() else ch))
        if (shift && !caps) shift = false
    }

    Column(Modifier.fillMaxWidth().background(Color(0xFF110C1E)).padding(vertical = 4.dp)) {
        rows.forEachIndexed { i, row ->
            Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp), horizontalArrangement = Arrangement.Center) {
                if (i == 2) {
                    when (layer) {
                        Layer.LETTERS -> KbKey(
                            if (caps) "⇪" else "⇧", Modifier.weight(1.5f), active = shift || caps,
                            onLong = { caps = !caps; shift = false },
                        ) { if (caps) caps = false else shift = !shift }
                        Layer.SYMBOLS -> KbKey("=\\<", Modifier.weight(1.5f)) { layer = Layer.SYMBOLS2 }
                        Layer.SYMBOLS2 -> KbKey("?123", Modifier.weight(1.5f)) { layer = Layer.SYMBOLS }
                    }
                }
                row.forEach { c ->
                    val label = c.toString()
                    KbKey(if (layer == Layer.LETTERS && (shift || caps)) label.uppercase() else label, Modifier.weight(1f)) { type(label) }
                }
                if (i == 2) KbKey("⌫", Modifier.weight(1.5f), repeat = true) { send(XKey.Code("⌫", KeyEvent.KEYCODE_DEL)) }
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp)) {
            KbKey(if (layer == Layer.LETTERS) "?123" else "ABC", Modifier.weight(1.5f)) {
                layer = if (layer == Layer.LETTERS) Layer.SYMBOLS else Layer.LETTERS
            }
            KbKey("CTRL", Modifier.weight(1.2f), active = mods.ctrl || mods.ctrlLocked, onLong = { mods.ctrlLocked = true; mods.ctrl = false }) {
                if (mods.ctrlLocked) mods.ctrlLocked = false else mods.ctrl = !mods.ctrl
            }
            KbKey(",", Modifier.weight(1f)) { send(XKey.Char(",")) }
            KbKey("spasi", Modifier.weight(4f), repeat = true) { send(XKey.Char(" ")) }
            KbKey(".", Modifier.weight(1f)) { send(XKey.Char(".")) }
            KbKey("⏎", Modifier.weight(1.8f)) { send(XKey.Code("⏎", KeyEvent.KEYCODE_ENTER)) }
        }
    }
}

@Composable
private fun KbKey(
    label: String,
    modifier: Modifier,
    active: Boolean = false,
    repeat: Boolean = false,
    onLong: (() -> Unit)? = null,
    onPress: () -> Unit,
) {
    val haptic = androidx.compose.ui.platform.LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    Box(
        modifier
            .padding(2.dp)
            .height(46.dp)
            .background(if (active) Color(0xFF5B21B6) else Color(0xFF2A2145), androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .pointerInput(label, repeat) {
                detectTapGestures(
                    onPress = {
                        haptic.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.TextHandleMove)
                        if (repeat) {
                            onPress()
                            // Tahan = ulangi (setelah 400 ms, tiap 60 ms)
                            val job = scope.launch {
                                kotlinx.coroutines.delay(400)
                                while (true) { onPress(); kotlinx.coroutines.delay(60) }
                            }
                            tryAwaitRelease()
                            job.cancel()
                        }
                    },
                    onTap = { if (!repeat) onPress() },
                    onLongPress = if (onLong != null) ({ onLong() }) else null,
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = Color(0xFFF9FAFB), fontSize = if (label.length > 2) 13.sp else 18.sp, maxLines = 1)
    }
}
