package id.my.elkhair.goshell.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import uniffi.goshell_core.AuthMethod
import uniffi.goshell_core.Host

/** Kolom teks satu baris dengan label. */
@Composable
fun Field(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier.fillMaxWidth(),
    secret: Boolean = false,
    number: Boolean = false,
    singleLine: Boolean = true,
) {
    OutlinedTextField(
        value, onChange, label = { Text(label) }, singleLine = singleLine, modifier = modifier,
        visualTransformation = if (secret) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = when {
                secret -> KeyboardType.Password
                number -> KeyboardType.Number
                else -> KeyboardType.Text
            },
            autoCorrectEnabled = false,
        ),
    )
}

/** Pilihan sederhana dari daftar (dropdown). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Picker(label: String, options: List<T>, selected: T, text: (T) -> String, onSelect: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = open, onExpandedChange = { open = it }) {
        OutlinedTextField(
            text(selected), {}, readOnly = true, label = { Text(label) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(open) },
            modifier = Modifier.fillMaxWidth().menuAnchor(MenuAnchorType.PrimaryNotEditable),
        )
        ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { o -> DropdownMenuItem(text = { Text(text(o)) }, onClick = { onSelect(o); open = false }) }
        }
    }
}

@Composable
fun ConfirmDialog(title: String, text: String, confirm: String = "Hapus", onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = { Button(onClick = { onConfirm(); onDismiss() }) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}

/** Host kosong untuk formulir "tambah host". */
fun newHost() = Host(
    id = "", hostname = "", label = "", group = null, tags = emptyList(), color = "#8B5CF6",
    port = 22u, username = "root", auth = AuthMethod.PASSWORD, password = null, keyId = null,
    agentForwarding = false, x11Forwarding = false, startupSnippet = null, jumpHostId = null, proxy = null,
    env = emptyList(), charset = "UTF-8", terminalTheme = null, icon = null, os = null,
    teamId = null, proposedTeamId = null, origin = null, stripSecrets = false,
    updatedAt = 0, deleted = false,
)

fun humanBytes(b: ULong?): String {
    val v = b?.toDouble() ?: return "–"
    val units = listOf("B", "KB", "MB", "GB", "TB")
    var x = v
    var i = 0
    while (x >= 1024 && i < units.size - 1) { x /= 1024; i++ }
    return if (i == 0) "${x.toLong()} B" else "%.1f %s".format(x, units[i])
}

@Composable
fun Section(title: String) {
    Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp))
}
