package id.my.elkhair.goshell.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import id.my.elkhair.goshell.terminal.describe
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.Snippet
import uniffi.goshell_core.Vault

/** Daftar snippet (perintah tersimpan, tersinkron). Ketuk = ubah; di terminal dipakai lewat tombol ⚡. */
@Composable
fun SnippetsPane(vault: Vault, revision: Int, onChanged: () -> Unit) {
    var list by remember(revision) { mutableStateOf(vault.snippets()) }
    var editing by remember { mutableStateOf<Snippet?>(null) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(16.dp)) {
            Text("Snippet", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            FilledTonalButton(onClick = { editing = Snippet("", "", "", null, null, null, false, 0, false) }) { Icon(Icons.Rounded.Add, null); Spacer(Modifier.width(6.dp)); Text("Snippet") }
        }
        if (list.isEmpty()) EmptyState(Icons.Rounded.Bolt, "Belum ada snippet", "Simpan perintah yang sering dipakai, lalu tempel di terminal lewat tombol petir.")
        LazyColumn {
            items(list, key = { it.id }) { s ->
                ListItem(
                    headlineContent = { Text(s.label) },
                    supportingContent = { Text(s.command, fontFamily = FontFamily.Monospace, maxLines = 2) },
                    leadingContent = { IconBadge(Icons.Rounded.Bolt, Brand.Warning, 38.dp) },
                    modifier = Modifier.clickable { editing = s },
                )
                HorizontalDivider()
            }
        }
    }
    editing?.let { s ->
        SnippetDialog(s, onSave = { label, cmd ->
            try {
                vault.upsertSnippet(s.copy(label = label, command = cmd)); list = vault.snippets(); editing = null; onChanged(); null
            } catch (e: CoreException) { describe(e) }
        }, onDelete = if (s.id.isEmpty()) null else ({
            runCatching { vault.deleteSnippet(s.id) }; list = vault.snippets(); editing = null; onChanged()
        }), onDismiss = { editing = null })
    }
}

@Composable
private fun SnippetDialog(s: Snippet, onSave: (String, String) -> String?, onDelete: (() -> Unit)?, onDismiss: () -> Unit) {
    var label by remember { mutableStateOf(s.label) }
    var cmd by remember { mutableStateOf(s.command) }
    var err by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (s.id.isEmpty()) "Snippet baru" else "Ubah snippet") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(label, { label = it }, "Nama")
                Field(cmd, { cmd = it }, "Perintah", singleLine = false)
                Text("Jangan simpan password/token di snippet.", style = MaterialTheme.typography.bodySmall)
                err?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = { Button(enabled = label.isNotBlank() && cmd.isNotBlank(), onClick = { err = onSave(label.trim(), cmd) }) { Text("Simpan") } },
        dismissButton = {
            Row {
                if (onDelete != null) TextButton(onClick = onDelete) { Text("Hapus") }
                TextButton(onClick = onDismiss) { Text("Batal") }
            }
        },
    )
}
