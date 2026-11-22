package id.my.elkhair.goshell.core

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Buka vault dengan biometrik (RANCANGAN-ANDROID §6.1).
 *
 * Kunci vault (32 byte) TIDAK disimpan mentah: dibungkus AES-256-GCM dengan kunci di Android Keystore
 * (StrongBox bila ada) yang hanya bisa dipakai setelah verifikasi biometrik kuat, dan otomatis tidak berlaku
 * bila ada sidik jari/wajah baru didaftarkan. Format file `secure/vault-key.bin`:
 * `"GSA1" | panjang IV (1 byte) | IV | ciphertext+tag`.
 */
object BiometricUnlock {
    private const val ALIAS = "goshell-vault-key-v1"
    private const val MAGIC = "GSA1"

    private fun file(ctx: Context) = File(ctx.filesDir, "secure/vault-key.bin")

    fun isAvailable(ctx: Context) =
        BiometricManager.from(ctx).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    fun isEnabled(ctx: Context) = file(ctx).exists()

    /** Hapus kunci bungkus & file (mis. dimatikan pengguna, atau biometrik berubah). */
    fun disable(ctx: Context) {
        file(ctx).delete()
        runCatching { keyStore().deleteEntry(ALIAS) }
    }

    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun createKey(strongBox: Boolean): SecretKey {
        val b = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            b.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        } else {
            @Suppress("DEPRECATION")
            b.setUserAuthenticationValidityDurationSeconds(-1)
        }
        if (strongBox) b.setIsStrongBoxBacked(true)
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(b.build())
        return gen.generateKey()
    }

    private fun newKey(): SecretKey = try {
        createKey(strongBox = true)
    } catch (_: StrongBoxUnavailableException) {
        createKey(strongBox = false)
    } catch (_: Exception) {
        createKey(strongBox = false)
    }

    private fun prompt(
        activity: FragmentActivity,
        cipher: Cipher,
        title: String,
        onOk: (Cipher) -> Unit,
        onError: (String) -> Unit,
    ) {
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setSubtitle("GoShell")
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .setNegativeButtonText("Pakai master password")
            .build()
        BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                val c = result.cryptoObject?.cipher
                if (c == null) onError("biometrik tidak mengembalikan kunci") else onOk(c)
            }

            override fun onAuthenticationError(code: Int, msg: CharSequence) = onError(msg.toString())
        }).authenticate(info, BiometricPrompt.CryptoObject(cipher))
    }

    /** Aktifkan: verifikasi biometrik lalu simpan `vaultKey` terbungkus. `vaultKey` di-nol-kan setelahnya. */
    fun enable(activity: FragmentActivity, vaultKey: ByteArray, onDone: (Result<Unit>) -> Unit) {
        val cipher = try {
            disable(activity)
            Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, newKey()) }
        } catch (e: Exception) {
            vaultKey.fill(0)
            return onDone(Result.failure(e))
        }
        prompt(activity, cipher, "Aktifkan buka dengan biometrik", onOk = { c ->
            val r = runCatching {
                val ct = c.doFinal(vaultKey)
                val f = file(activity)
                f.parentFile?.mkdirs()
                f.writeBytes(MAGIC.toByteArray() + byteArrayOf(c.iv.size.toByte()) + c.iv + ct)
            }
            vaultKey.fill(0)
            onDone(r)
        }, onError = {
            vaultKey.fill(0)
            disable(activity)
            onDone(Result.failure(IllegalStateException(it)))
        })
    }

    /**
     * Minta biometrik lalu kembalikan kunci vault. Bila biometrik di perangkat berubah, kunci Keystore sudah
     * tidak berlaku: fitur dimatikan dan pengguna harus memakai master password ([onError] dengan pesan jelas).
     */
    fun unlock(activity: FragmentActivity, onKey: (ByteArray) -> Unit, onError: (String) -> Unit) {
        val cipher = try {
            val raw = file(activity).readBytes()
            require(raw.size > 5 && String(raw, 0, 4) == MAGIC) { "format kunci tidak dikenal" }
            val ivLen = raw[4].toInt()
            val iv = raw.copyOfRange(5, 5 + ivLen)
            val key = keyStore().getKey(ALIAS, null) as? SecretKey ?: throw KeyPermanentlyInvalidatedException()
            Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv)) } to
                raw.copyOfRange(5 + ivLen, raw.size)
        } catch (_: KeyPermanentlyInvalidatedException) {
            disable(activity)
            return onError("Biometrik di perangkat ini berubah. Demi keamanan, buka dengan master password lalu aktifkan ulang.")
        } catch (e: Exception) {
            return onError("Buka dengan biometrik gagal: ${e.message}")
        }
        prompt(activity, cipher.first, "Buka vault GoShell", onOk = { c ->
            runCatching { c.doFinal(cipher.second) }
                .onSuccess(onKey)
                .onFailure { onError("Kunci biometrik tidak valid: ${it.message}") }
        }, onError = onError)
    }
}
