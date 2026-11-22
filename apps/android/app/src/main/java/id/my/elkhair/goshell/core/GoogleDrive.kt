package id.my.elkhair.goshell.core

import android.app.Activity
import android.content.Context
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.fragment.app.FragmentActivity
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.Scope
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.tasks.await

/**
 * Akses Google Drive `appDataFolder` lewat Google Identity Services (Authorization API) — RANCANGAN-ANDROID §8.
 *
 * - Tidak ada client secret / refresh token di app: Google Play services memberi access token berumur pendek
 *   untuk scope `drive.appdata`, dan izin bisa dicabut pengguna di akun Google.
 * - Syarat: OAuth Client ID tipe **Android** di Google Cloud Console (package `id.my.elkhair.goshell` + SHA-1
 *   sertifikat penandatangan). Tanpa itu, otorisasi gagal dan fitur ini tetap nonaktif (GoCloud tidak terpengaruh).
 */
class GoogleDrive(private val context: Context) {
    private val scope = Scope("https://www.googleapis.com/auth/drive.appdata")
    private var launcher: ActivityResultLauncher<IntentSenderRequest>? = null
    private var pending: CompletableDeferred<AuthorizationResult?>? = null

    val enabled: Boolean get() = context.getSharedPreferences("ui", Context.MODE_PRIVATE).getBoolean("google", false)

    fun setEnabled(on: Boolean) = context.getSharedPreferences("ui", Context.MODE_PRIVATE).edit().putBoolean("google", on).apply()

    /** Daftarkan peluncur dialog persetujuan (dipanggil di onCreate Activity). */
    fun attach(activity: FragmentActivity) {
        launcher = activity.registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { r ->
            val result = if (r.resultCode == Activity.RESULT_OK) {
                runCatching { Identity.getAuthorizationClient(activity).getAuthorizationResultFromIntent(r.data) }.getOrNull()
            } else null
            pending?.complete(result)
            pending = null
        }
    }

    private fun request() = AuthorizationRequest.builder().setRequestedScopes(listOf(scope)).build()

    /** Access token tanpa interaksi (sync latar). `null` = perlu persetujuan pengguna ([authorizeInteractive]). */
    suspend fun silentToken(): String? {
        val r = Identity.getAuthorizationClient(context).authorize(request()).await()
        return if (r.hasResolution()) null else r.accessToken
    }

    /** Minta persetujuan pengguna (pilih akun Google + izinkan akses folder data app). */
    suspend fun authorizeInteractive(activity: FragmentActivity): String {
        val r = Identity.getAuthorizationClient(activity).authorize(request()).await()
        if (!r.hasResolution()) return r.accessToken ?: throw IllegalStateException("Google tidak memberi token")
        val l = launcher ?: throw IllegalStateException("peluncur otorisasi belum siap")
        val d = CompletableDeferred<AuthorizationResult?>()
        pending = d
        l.launch(IntentSenderRequest.Builder(r.pendingIntent!!.intentSender).build())
        val res = d.await() ?: throw IllegalStateException("Otorisasi Google dibatalkan")
        return res.accessToken ?: throw IllegalStateException("Google tidak memberi token")
    }
}
