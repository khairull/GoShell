package id.my.elkhair.goshell.core

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.fragment.app.FragmentActivity
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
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
 * - Kegagalan dilaporkan dengan kode status Google (mis. 10 DEVELOPER_ERROR = package/SHA-1 tidak cocok) dan
 *   ditulis ke logcat dengan tag [TAG], supaya penyebabnya bisa dilacak.
 */
class GoogleDrive(private val context: Context) {
    private val scope = Scope("https://www.googleapis.com/auth/drive.appdata")
    private var launcher: ActivityResultLauncher<IntentSenderRequest>? = null
    private var pending: CompletableDeferred<Result<AuthorizationResult>>? = null

    val enabled: Boolean get() = context.getSharedPreferences("ui", Context.MODE_PRIVATE).getBoolean("google", false)

    fun setEnabled(on: Boolean) = context.getSharedPreferences("ui", Context.MODE_PRIVATE).edit().putBoolean("google", on).apply()

    /** Daftarkan peluncur dialog persetujuan (dipanggil di onCreate Activity). */
    fun attach(activity: FragmentActivity) {
        launcher = activity.registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { r ->
            pending?.complete(parseResult(activity, r.resultCode, r.data))
            pending = null
        }
    }

    /**
     * Hasil dialog persetujuan. Google Play services menaruh status di Intent juga saat resultCode bukan OK
     * (mis. DEVELOPER_ERROR), jadi Intent selalu dibaca dulu sebelum menyimpulkan "dibatalkan pengguna".
     */
    private fun parseResult(activity: Activity, resultCode: Int, data: Intent?): Result<AuthorizationResult> {
        val parsed = if (data != null) {
            runCatching { Identity.getAuthorizationClient(activity).getAuthorizationResultFromIntent(data) }
        } else null
        parsed?.getOrNull()?.let { if (resultCode == Activity.RESULT_OK || it.accessToken != null) return Result.success(it) }
        val cause = parsed?.exceptionOrNull()
        val msg = when {
            cause != null -> describe(cause)
            resultCode == Activity.RESULT_CANCELED -> "Otorisasi Google dibatalkan (resultCode=0, tanpa status dari Google)"
            else -> "Otorisasi Google gagal (resultCode=$resultCode)"
        }
        Log.w(TAG, "consent: resultCode=$resultCode data=${data != null} -> $msg", cause)
        return Result.failure(IllegalStateException(msg, cause))
    }

    private fun request() = AuthorizationRequest.builder().setRequestedScopes(listOf(scope)).build()

    /** Access token tanpa interaksi (sync latar). `null` = perlu persetujuan pengguna ([authorizeInteractive]). */
    suspend fun silentToken(): String? {
        val r = try {
            Identity.getAuthorizationClient(context).authorize(request()).await()
        } catch (e: Exception) {
            Log.w(TAG, "silent: ${describe(e)}", e)
            throw e
        }
        return if (r.hasResolution()) null else r.accessToken
    }

    /** Minta persetujuan pengguna (pilih akun Google + izinkan akses folder data app). */
    suspend fun authorizeInteractive(activity: FragmentActivity): String {
        val r = try {
            Identity.getAuthorizationClient(activity).authorize(request()).await()
        } catch (e: Exception) {
            Log.w(TAG, "authorize: ${describe(e)}", e)
            throw IllegalStateException(describe(e), e)
        }
        if (!r.hasResolution()) return r.accessToken ?: throw IllegalStateException("Google tidak memberi token")
        val l = launcher ?: throw IllegalStateException("peluncur otorisasi belum siap")
        val sender = r.pendingIntent?.intentSender ?: throw IllegalStateException("Google tidak memberi dialog persetujuan")
        val d = CompletableDeferred<Result<AuthorizationResult>>()
        pending = d
        l.launch(IntentSenderRequest.Builder(sender).build())
        val res = d.await().getOrThrow()
        return res.accessToken ?: throw IllegalStateException("Google tidak memberi token")
    }

    companion object {
        const val TAG = "GoShellGoogle"

        /** Pesan yang bisa ditindaklanjuti untuk kode status Google yang umum. */
        fun describe(e: Throwable): String {
            val api = e as? ApiException ?: e.cause as? ApiException ?: return e.message ?: e.javaClass.simpleName
            val code = api.statusCode
            val name = CommonStatusCodes.getStatusCodeString(code)
            val hint = when (code) {
                CommonStatusCodes.DEVELOPER_ERROR ->
                    "package/SHA-1 aplikasi ini tidak cocok dengan OAuth Client ID Android di Google Cloud"
                CommonStatusCodes.CANCELED, 12501 -> "dibatalkan (layar persetujuan ditutup atau ditolak)"
                CommonStatusCodes.NETWORK_ERROR -> "tidak ada koneksi ke Google"
                CommonStatusCodes.SIGN_IN_REQUIRED -> "belum ada akun Google di perangkat"
                CommonStatusCodes.INTERNAL_ERROR -> "galat internal Google Play services, coba perbarui Play services"
                else -> api.status.statusMessage ?: ""
            }
            return "Otorisasi Google gagal: $code $name" + if (hint.isNotEmpty()) " — $hint" else ""
        }
    }
}
