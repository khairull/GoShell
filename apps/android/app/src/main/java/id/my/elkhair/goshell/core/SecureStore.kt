package id.my.elkhair.goshell.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Penyimpanan rahasia kecil (app password GoCloud, refresh token Google) — setara Credential Manager/DPAPI
 * di Windows (RANCANGAN-ANDROID §7). Isi dienkripsi AES-256-GCM dengan kunci Android Keystore yang tidak bisa
 * diekspor (tanpa syarat biometrik, agar sync latar tetap jalan). File: `secure/<nama>.bin` = IV(12) | ct+tag.
 */
object SecureStore {
    private const val ALIAS = "goshell-secrets-v1"

    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun key(): SecretKey {
        (keyStore().getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    private fun file(ctx: Context, name: String): File {
        require(name.matches(Regex("[a-z0-9-]+"))) { "nama tidak valid" }
        return File(ctx.filesDir, "secure/$name.bin")
    }

    fun put(ctx: Context, name: String, value: String) {
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        val ct = c.doFinal(value.toByteArray(Charsets.UTF_8))
        val f = file(ctx, name)
        f.parentFile?.mkdirs()
        val tmp = File(f.parentFile, f.name + ".tmp")
        tmp.writeBytes(c.iv + ct)
        tmp.renameTo(f)
    }

    fun get(ctx: Context, name: String): String? {
        val f = file(ctx, name)
        if (!f.exists()) return null
        return runCatching {
            val raw = f.readBytes()
            val c = Cipher.getInstance("AES/GCM/NoPadding").apply {
                init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw.copyOfRange(0, 12)))
            }
            String(c.doFinal(raw.copyOfRange(12, raw.size)), Charsets.UTF_8)
        }.getOrNull()
    }

    fun delete(ctx: Context, name: String) {
        file(ctx, name).delete()
    }
}
