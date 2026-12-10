package id.my.elkhair.goshell.core

import android.app.Application
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import uniffi.goshell_core.Vault
import uniffi.goshell_core.vaultExists
import java.io.File

/**
 * Siklus hidup vault: buka (master password / biometrik), kunci manual, dan kunci otomatis
 * saat app di latar > [backgroundLockMs] atau tidak disentuh > [idleLockMs] (RANCANGAN-ANDROID §6.2, T3).
 *
 * Sesi SSH yang sedang berjalan tidak diputus saat vault terkunci — hanya UI yang dikunci.
 */
class VaultManager(private val app: Application) {
    val file = File(app.filesDir, "vault.goshell")
    private val auditDir = File(app.filesDir, "audit")

    private val _vault = MutableStateFlow<Vault?>(null)
    val vault: StateFlow<Vault?> = _vault

    var backgroundLockMs = 60_000L
    var idleLockMs = 5 * 60_000L

    private val handler = Handler(Looper.getMainLooper())
    private var lastInteraction = SystemClock.elapsedRealtime()
    private val idleCheck = object : Runnable {
        override fun run() {
            if (_vault.value == null) return
            if (SystemClock.elapsedRealtime() - lastInteraction >= idleLockMs) lock("idle") else handler.postDelayed(this, 15_000)
        }
    }
    private val backgroundLock = Runnable { lock("latar") }

    /**
     * App sendiri membuka activity lain (pemilih file, biometrik, login Google/GoCloud): batas latar memakai
     * [idleLockMs], bukan [backgroundLockMs], agar hasilnya tidak hilang karena vault terkunci. Dihapus saat kembali.
     */
    @Volatile private var externalActivity = false

    fun launchingExternal() { externalActivity = true }

    init {
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStop(owner: LifecycleOwner) {
                if (_vault.value != null) handler.postDelayed(backgroundLock, if (externalActivity) idleLockMs else backgroundLockMs)
            }

            override fun onStart(owner: LifecycleOwner) {
                handler.removeCallbacks(backgroundLock)
                externalActivity = false
            }
        })
    }

    val exists: Boolean get() = vaultExists(file.absolutePath)

    /** Buka (atau buat bila belum ada) dengan master password. Argon2id berjalan di thread latar. */
    suspend fun unlockWithPassword(password: String): Vault = withContext(Dispatchers.Default) {
        if (exists) Vault.unlock(file.absolutePath, password) else Vault.create(file.absolutePath, password)
    }.also { opened(it, "password") }

    /** Buka dengan kunci mentah dari Keystore (setelah biometrik berhasil). */
    suspend fun unlockWithKey(key: ByteArray): Vault = try {
        withContext(Dispatchers.Default) { Vault.unlockWithKey(file.absolutePath, key) }.also { opened(it, "biometrik") }
    } finally {
        key.fill(0)
    }

    /** Pasang salinan vault dari cloud (perangkat baru) lalu buka dengan master password. */
    suspend fun restore(blob: ByteArray, password: String): Vault {
        withContext(Dispatchers.IO) {
            val tmp = File(file.parentFile, "vault.goshell.tmp")
            tmp.writeBytes(blob)
            if (!tmp.renameTo(file)) throw IllegalStateException("gagal menyimpan vault")
        }
        return unlockWithPassword(password)
    }

    private fun opened(v: Vault, how: String) {
        v.enableAudit(auditDir.absolutePath, 12u)
        v.enableKnownHosts()
        v.audit("vault.unlock.android", "", how, true)
        _vault.value = v
        touch()
    }

    /** Dipanggil dari Activity.onUserInteraction. */
    fun touch() {
        lastInteraction = SystemClock.elapsedRealtime()
        handler.removeCallbacks(idleCheck)
        if (_vault.value != null) handler.postDelayed(idleCheck, 15_000)
    }

    fun lock(reason: String = "manual") {
        RevealGuard.revoke()
        val v = _vault.value ?: return
        v.audit("vault.lock", "", reason, true)
        _vault.value = null
        handler.removeCallbacks(idleCheck)
        handler.removeCallbacks(backgroundLock)
        v.close() // lepas kunci di memori Rust (zeroize)
    }
}
