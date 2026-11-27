package id.my.elkhair.goshell.core

import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import org.json.JSONObject
import uniffi.goshell_core.CloudProvider
import uniffi.goshell_core.CoreException
import uniffi.goshell_core.NextcloudAccount
import uniffi.goshell_core.NextcloudLoginStart
import uniffi.goshell_core.Vault
import uniffi.goshell_core.cloudFetchVault
import uniffi.goshell_core.nextcloudLoginPoll
import uniffi.goshell_core.nextcloudLoginStart
import uniffi.goshell_core.nextcloudRevoke
import uniffi.goshell_core.nextcloudUserProfile

/**
 * Sync vault terenkripsi ke GoCloud (Nextcloud) memakai core (RANCANGAN-ANDROID §8).
 * Kredensial (app password) disimpan di [SecureStore]; core hanya menerima per panggilan.
 * Google Drive menyusul (butuh OAuth Client ID tipe Android milik GoShell).
 */
class SyncManager(private val context: Context, private val vaults: VaultManager, private val google: GoogleDrive) {
    sealed interface Status {
        data object Off : Status
        data object Idle : Status
        data object Syncing : Status
        data class Done(val atMs: Long, val changed: Boolean) : Status
        /** Login GoCloud habis/dicabut — perlu masuk lagi. */
        data object NeedsLogin : Status
        /** Master password diganti di perangkat lain. */
        data object NeedsPassword : Status
        data class Failed(val message: String) : Status
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val _status = MutableStateFlow<Status>(if (account() != null || google.enabled) Status.Idle else Status.Off)

    /** Google Drive aktif tetapi butuh persetujuan ulang pengguna (token tidak bisa diambil diam-diam). */
    private val _googleNeedsConsent = MutableStateFlow(false)
    val googleNeedsConsent: StateFlow<Boolean> = _googleNeedsConsent
    val status: StateFlow<Status> = _status

    /** Naik setiap kali sync membawa data baru (UI memuat ulang daftar host). */
    private val _revision = MutableStateFlow(0)
    val revision: StateFlow<Int> = _revision

    private var running: Job? = null

    // ---- Akun ----

    fun account(): NextcloudAccount? = SecureStore.get(context, KEY)?.let {
        runCatching {
            val j = JSONObject(it)
            NextcloudAccount(j.getString("server"), j.getString("loginName"), j.getString("appPassword"))
        }.getOrNull()
    }

    /** Nama tampil akun Nextcloud: nama lengkap (displayname), jika kosong gunakan email, fallback loginName. */
    fun accountLabel(): String? = SecureStore.get(context, KEY)?.let { raw ->
        runCatching {
            val j = JSONObject(raw)
            val display = j.optString("displayName", "").trim()
            val email = j.optString("email", "").trim()
            val login = j.optString("loginName", "").trim()
            val server = j.optString("server", "").substringAfter("://")
            val primary = display.ifEmpty { email.ifEmpty { login } }
            if (server.isNotEmpty()) "$primary @ $server" else primary
        }.getOrNull()
    }

    private fun saveAccount(a: NextcloudAccount, displayName: String = "", email: String = "") {
        SecureStore.put(
            context, KEY,
            JSONObject()
                .put("server", a.server)
                .put("loginName", a.loginName)
                .put("appPassword", a.appPassword)
                .put("displayName", displayName)
                .put("email", email)
                .toString(),
        )
    }

    /** Ambil nama lengkap & email terbaru dari Nextcloud OCS API lalu simpan ke profil lokal. */
    suspend fun refreshProfile(): String? {
        val a = account() ?: return null
        val p = runCatching { nextcloudUserProfile(a) }.getOrNull() ?: return accountLabel()
        saveAccount(a, p.displayName, p.email)
        return accountLabel()
    }

    private suspend fun providers(): List<CloudProvider> {
        val list = mutableListOf<CloudProvider>()
        account()?.let { list += CloudProvider.Nextcloud(it) }
        if (google.enabled) {
            val token = runCatching { google.silentToken() }.getOrNull()
            _googleNeedsConsent.value = token == null
            token?.let { list += CloudProvider.GoogleDrive(it) }
        }
        return list
    }

    /** Perangkat baru: unduh dari Google Drive dengan token hasil persetujuan. */
    suspend fun fetchVaultGoogle(token: String): ByteArray? = cloudFetchVault(CloudProvider.GoogleDrive(token))

    /** Login Flow v2 langkah 1 — app membuka `loginUrl` di browser. */
    suspend fun startLogin(server: String): NextcloudLoginStart = nextcloudLoginStart(server)

    /** Polling sampai pengguna selesai login di browser (maks. 20 menit). */
    suspend fun finishLogin(start: NextcloudLoginStart): NextcloudAccount {
        val deadline = System.currentTimeMillis() + 20 * 60_000
        var lastError: CoreException? = null
        while (System.currentTimeMillis() < deadline) {
            try {
                nextcloudLoginPoll(start)?.let { a ->
                    val p = runCatching { nextcloudUserProfile(a) }.getOrNull()
                    saveAccount(a, p?.displayName ?: "", p?.email ?: "")
                    _status.value = Status.Idle
                    return a
                }
                lastError = null
            } catch (e: CoreException.Cloud) {
                // Gangguan jaringan sesaat (mis. app di latar saat pengguna login di browser, Wi-Fi berpindah):
                // ulangi sampai batas waktu, bukan langsung gagal.
                lastError = e
            }
            delay(if (lastError == null) 2000 else 4000)
        }
        throw lastError ?: IllegalStateException("Waktu login habis")
    }

    /** Putuskan: cabut app password di server (sebisanya) dan hapus dari perangkat. */
    suspend fun disconnect() {
        account()?.let { runCatching { nextcloudRevoke(it) } }
        SecureStore.delete(context, KEY)
        _status.value = Status.Off
    }

    /** Perangkat baru: unduh salinan vault (null bila belum ada). */
    suspend fun fetchVault(): ByteArray? {
        val a = account() ?: return null
        return cloudFetchVault(CloudProvider.Nextcloud(a))
    }

    // ---- Sync ----

    /** Sync sekarang (diabaikan bila sedang berjalan / tidak ada akun / vault terkunci). */
    fun syncNow() {
        val v = vaults.vault.value ?: return
        if ((account() == null && !google.enabled) || running?.isActive == true) return
        running = scope.launch { runSync(v) }
    }

    private suspend fun runSync(v: Vault) {
        _status.value = Status.Syncing
        _status.value = try {
            val ps = providers()
            if (ps.isEmpty()) {
                _status.value = if (google.enabled) Status.NeedsLogin else Status.Off
                return
            }
            val r = v.sync(ps)
            if (r.localChanged) _revision.value++
            Status.Done(System.currentTimeMillis(), r.localChanged)
        } catch (e: CoreException.CloudAuth) {
            // GoCloud: app password dicabut → buang; Google: minta persetujuan ulang
            if (e.provider == "GoCloud") SecureStore.delete(context, KEY) else _googleNeedsConsent.value = true
            Status.NeedsLogin
        } catch (e: CoreException.KeyMismatch) {
            Status.NeedsPassword
        } catch (e: CoreException) {
            Status.Failed(id.my.elkhair.goshell.terminal.describe(e).also { android.util.Log.w("GoShellSync", "sync gagal: $it") })
        } catch (e: Exception) {
            Status.Failed((e.message ?: "sync gagal").also { android.util.Log.w("GoShellSync", "sync gagal: ${e.javaClass.simpleName}: $it") })
        }
    }

    /** Master password diganti di perangkat lain: buka salinan cloud dengan password baru lalu lanjutkan sync. */
    suspend fun adoptRemotePassword(newPassword: String) {
        val v = vaults.vault.value ?: return
        val blob = fetchVault() ?: throw IllegalStateException("salinan vault tidak ditemukan")
        v.adoptRemote(blob, newPassword)
        _revision.value++
        runSync(v)
    }

    /** Sync berkala selama vault terbuka (dipanggil saat vault dibuka). */
    fun startAuto() {
        scope.launch {
            vaults.vault.collect { v ->
                if (v != null) syncNow()
            }
        }
        scope.launch {
            while (true) {
                delay(5 * 60_000)
                syncNow()
            }
        }
        // Kembali ke depan: sync lagi (di latar, Android bisa membatasi jaringan app sehingga sync gagal)
        androidx.lifecycle.ProcessLifecycleOwner.get().lifecycle.addObserver(object : androidx.lifecycle.DefaultLifecycleObserver {
            override fun onStart(owner: androidx.lifecycle.LifecycleOwner) {
                if (_status.value is Status.Failed || _status.value is Status.Done) syncNow()
            }
        })
    }

    companion object {
        private const val KEY = "nextcloud"
        const val DEFAULT_SERVER = "https://"
    }
}
