package id.my.elkhair.goshell.core

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat

/**
 * Android 16+ Local Network Protection: app perlu izin untuk menjangkau alamat privat/lokal
 * (10.x, 172.16–31.x, 192.168.x, .local) — mis. GoCloud yang di-resolve ke IP internal kantor, atau server SSH di LAN.
 * Android 16 memakai NEARBY_WIFI_DEVICES; Android 17+ memakai ACCESS_LOCAL_NETWORK.
 */
object LocalNetwork {
    const val ACCESS_LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

    /** Izin yang diminta di perangkat ini (kosong bila Android < 16). */
    fun permissions(): Array<String> = when {
        Build.VERSION.SDK_INT >= 37 -> arrayOf(ACCESS_LOCAL_NETWORK, Manifest.permission.NEARBY_WIFI_DEVICES)
        Build.VERSION.SDK_INT >= 36 -> arrayOf(Manifest.permission.NEARBY_WIFI_DEVICES)
        else -> emptyArray()
    }

    fun needed() = permissions().isNotEmpty()

    fun granted(ctx: Context) = permissions().isEmpty() ||
        permissions().any { ContextCompat.checkSelfPermission(ctx, it) == PackageManager.PERMISSION_GRANTED }

    /** Pesan error jaringan yang kemungkinan disebabkan pemblokiran jaringan lokal. */
    fun looksBlocked(msg: String): Boolean {
        val m = msg.lowercase()
        return needed() && ("permission denied" in m || "not permitted" in m || "os error 1)" in m || "os error 13" in m)
    }

    const val HINT = "Android memblokir akses GoShell ke jaringan lokal/kantor. Izinkan \"Akses jaringan lokal\" di Pengaturan GoShell."
}
