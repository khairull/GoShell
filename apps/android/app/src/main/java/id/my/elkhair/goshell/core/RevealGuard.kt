package id.my.elkhair.goshell.core

import android.content.Context
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.goshell_core.Vault

/**
 * Logika murni pengaman "tampilkan kata sandi" (tanpa ketergantungan UI, dapat diuji unit).
 * - Setelah verifikasi berhasil, izin berlaku selama [durationSecs] detik.
 * - 5× gagal verifikasi master password → terkunci 30 detik.
 * - [revoke] mencabut izin seketika (dipanggil saat vault dikunci).
 */
class RevealGuardState(private val nowMs: () -> Long = { System.currentTimeMillis() }) {
    private var untilMs = Long.MIN_VALUE
    private var failures = 0
    private var blockedUntilMs = Long.MIN_VALUE

    val isActive: Boolean get() = untilMs != Long.MIN_VALUE && nowMs() < untilMs

    fun remainingSeconds(): Int {
        val rem = untilMs - nowMs()
        return if (untilMs == Long.MIN_VALUE || rem <= 0L) 0 else ((rem + 999L) / 1000L).toInt()
    }

    fun blockedRemainingSeconds(): Int {
        val rem = blockedUntilMs - nowMs()
        return if (blockedUntilMs == Long.MIN_VALUE || rem <= 0L) 0 else ((rem + 999L) / 1000L).toInt()
    }

    fun grant(durationSecs: Int) {
        untilMs = nowMs() + durationSecs.coerceIn(15, 900) * 1000L
        failures = 0
        blockedUntilMs = Long.MIN_VALUE
    }

    /** Catat kegagalan verifikasi password. Mengembalikan `true` jika batas 5× tercapai (masuk jeda 30 dtk). */
    fun recordFailure(): Boolean {
        failures++
        if (failures >= MAX_FAILURES) {
            blockedUntilMs = nowMs() + LOCKOUT_MS
            failures = 0
            return true
        }
        return false
    }

    fun revoke() {
        untilMs = Long.MIN_VALUE
    }

    companion object {
        const val MAX_FAILURES = 5
        const val LOCKOUT_MS = 30_000L
        val CHOICES: List<Pair<Int, String>> = listOf(
            15 to "15 detik",
            30 to "30 detik",
            60 to "1 menit",
            120 to "2 menit",
            300 to "5 menit",
            900 to "15 menit",
        )

        fun label(secs: Int): String = CHOICES.firstOrNull { it.first == secs }?.second ?: "$secs detik"
    }
}

/** Singleton runtime RevealGuard untuk aplikasi Android. */
object RevealGuard {
    private val state = RevealGuardState()
    private val _revision = MutableStateFlow(0)
    val revision: StateFlow<Int> = _revision

    val isActive: Boolean get() = state.isActive
    fun blockedRemainingSeconds(): Int = state.blockedRemainingSeconds()

    fun grant(context: Context, vault: Vault, method: String, what: String) {
        val secs = Prefs.revealSeconds(context)
        state.grant(secs)
        vault.audit("secret.reveal", what, "diverifikasi dengan $method; terlihat $secs detik", true)
        _revision.value++
    }

    fun recordFailure(vault: Vault, what: String): Boolean {
        vault.audit("secret.reveal", what, "master password salah", false)
        return state.recordFailure()
    }

    /** Cabut izin seketika (dipanggil saat vault dikunci). */
    fun revoke() {
        state.revoke()
        _revision.value++
    }
}

/**
 * Kolom kata sandi dengan ikon mata dan proteksi [RevealGuard].
 * - Kata sandi yang baru diketik (awal kosong) boleh langsung dilihat tanpa verifikasi.
 * - Kata sandi yang sudah tersimpan di vault butuh verifikasi biometrik/PIN perangkat atau master password.
 */
@Composable
fun SecretField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    vault: Vault,
    what: String = "kata sandi tersimpan",
    modifier: Modifier = Modifier.fillMaxWidth(),
) {
    val context = LocalContext.current
    val rev by RevealGuard.revision.collectAsState()
    val fromVault = remember { value.isNotEmpty() }
    var visible by remember { mutableStateOf(false) }
    var askVerify by remember { mutableStateOf(false) }

    // Otomatis sembunyikan lagi bila izin RevealGuard habis atau vault dikunci
    LaunchedEffect(visible, rev) {
        if (visible && fromVault) {
            while (RevealGuard.isActive) {
                delay(1000)
            }
            visible = false
        }
    }

    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        singleLine = true,
        modifier = modifier,
        visualTransformation = if (visible) VisualTransformation.None else PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
        trailingIcon = {
            IconButton(onClick = {
                if (visible) {
                    visible = false
                } else if (!fromVault || RevealGuard.isActive) {
                    visible = true
                } else {
                    askVerify = true
                }
            }) {
                Icon(
                    if (visible) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                    contentDescription = if (visible) "Sembunyikan kata sandi" else "Tampilkan kata sandi",
                )
            }
        },
    )

    if (askVerify) {
        RevealAuthDialog(
            vault = vault,
            what = what,
            onGranted = { askVerify = false; visible = true },
            onDismiss = { askVerify = false },
        )
    }
}

@Composable
private fun RevealAuthDialog(
    vault: Vault,
    what: String,
    onGranted: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val activity = context as? FragmentActivity
    val scope = rememberCoroutineScope()
    var pw by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val secs = remember { Prefs.revealSeconds(context) }

    val authTypes = BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL
    val bioAvailable = remember {
        activity != null && BiometricManager.from(context).canAuthenticate(authTypes) == BiometricManager.BIOMETRIC_SUCCESS
    }

    fun verifyPassword() {
        val blocked = RevealGuard.blockedRemainingSeconds()
        if (blocked > 0) {
            error = "Terlalu banyak percobaan salah. Coba lagi dalam $blocked detik."
            return
        }
        if (pw.isEmpty()) {
            error = "Isi master password dulu."
            return
        }
        busy = true; error = null
        scope.launch {
            val ok = withContext(Dispatchers.Default) { vault.verifyPassword(pw) }
            busy = false
            if (ok) {
                pw = ""
                RevealGuard.grant(context, vault, "master password", what)
                onGranted()
            } else {
                pw = ""
                val locked = RevealGuard.recordFailure(vault, what)
                error = if (locked) "Terlalu banyak percobaan salah. Coba lagi dalam 30 detik." else "Master password salah."
            }
        }
    }

    fun verifyBiometric() {
        val act = activity ?: return
        (act.applicationContext as? id.my.elkhair.goshell.GoShellApp)?.vaults?.launchingExternal()
        val prompt = BiometricPrompt(
            act,
            ContextCompat.getMainExecutor(act),
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    RevealGuard.grant(context, vault, "biometrik/kunci perangkat", what)
                    onGranted()
                }
                override fun onAuthenticationError(code: Int, errString: CharSequence) {
                    if (code != BiometricPrompt.ERROR_USER_CANCELED && code != BiometricPrompt.ERROR_NEGATIVE_BUTTON) {
                        error = errString.toString()
                    }
                }
            },
        )
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle("Tampilkan kata sandi")
            .setSubtitle("Verifikasi untuk melihat $what (${RevealGuardState.label(secs)})")
            .setAllowedAuthenticators(authTypes)
            .build()
        prompt.authenticate(info)
    }

    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text("Tampilkan kata sandi") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    "Untuk melihat $what, verifikasi dengan master password" +
                        (if (bioAvailable) " atau biometrik/PIN perangkat." else ".") +
                        " Kata sandi akan terlihat selama ${RevealGuardState.label(secs)} lalu disembunyikan lagi.",
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = pw,
                    onValueChange = { pw = it },
                    label = { Text("Master password") },
                    singleLine = true,
                    enabled = !busy,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                    modifier = Modifier.fillMaxWidth(),
                )
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                if (bioAvailable) {
                    FilledTonalButton(enabled = !busy, onClick = { verifyBiometric() }, modifier = Modifier.fillMaxWidth()) {
                        Icon(Icons.Rounded.Fingerprint, null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Verifikasi biometrik / PIN")
                    }
                }
            }
        },
        confirmButton = {
            Button(enabled = !busy, onClick = { verifyPassword() }) {
                if (busy) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                else Text("Verifikasi")
            }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = onDismiss) { Text("Batal") } },
    )
}
