package id.my.elkhair.goshell.core

import android.content.Context

/** Preferensi UI (bukan rahasia) — SharedPreferences privat, dikecualikan dari backup. */
object Prefs {
    enum class KeyboardMode(val label: String) {
        /** Keyboard terminal di dalam app (K4): ketikan tidak melewati keyboard pihak ketiga. */
        GOSHELL("Keyboard GoShell (bawaan, paling aman)"),
        SYSTEM("Keyboard sistem + baris ekstra (swipe/dikte)"),
    }

    enum class ExtraKeysMode(val label: String) {
        AUTO("Otomatis (sembunyi bila ada keyboard fisik)"),
        ALWAYS("Selalu tampil"),
        HIDDEN("Sembunyikan"),
    }

    private fun sp(ctx: Context) = ctx.getSharedPreferences("ui", Context.MODE_PRIVATE)

    fun keyboardMode(ctx: Context) =
        runCatching { KeyboardMode.valueOf(sp(ctx).getString("keyboard", null) ?: "") }.getOrDefault(KeyboardMode.GOSHELL)

    fun setKeyboardMode(ctx: Context, m: KeyboardMode) = sp(ctx).edit().putString("keyboard", m.name).apply()

    fun extraKeysMode(ctx: Context) =
        runCatching { ExtraKeysMode.valueOf(sp(ctx).getString("extraKeys", null) ?: "") }.getOrDefault(ExtraKeysMode.AUTO)

    fun setExtraKeysMode(ctx: Context, m: ExtraKeysMode) = sp(ctx).edit().putString("extraKeys", m.name).apply()

    /** Isi otomatis password host saat terminal mendeteksi prompt password `sudo`. */
    fun autoSudo(ctx: Context): Boolean = sp(ctx).getBoolean("autoSudo", true)

    fun setAutoSudo(ctx: Context, on: Boolean) = sp(ctx).edit().putBoolean("autoSudo", on).apply()

    /** Lama kata sandi terlihat setelah verifikasi RevealGuard (detik; 15..900, bawaan 60). */
    fun revealSeconds(ctx: Context): Int = sp(ctx).getInt("revealSeconds", 60).coerceIn(15, 900)

    fun setRevealSeconds(ctx: Context, secs: Int) = sp(ctx).edit().putInt("revealSeconds", secs.coerceIn(15, 900)).apply()

    /** Masa simpan skrinsut (hari; 0 = selamanya, bawaan 90) dan batas total folder (MB; 0 = tanpa batas, bawaan 1024). */
    fun shotRetentionDays(ctx: Context): Int = sp(ctx).getInt("shotRetentionDays", 90).coerceAtLeast(0)

    fun setShotRetentionDays(ctx: Context, days: Int) = sp(ctx).edit().putInt("shotRetentionDays", days.coerceAtLeast(0)).apply()

    fun shotMaxMb(ctx: Context): Int = sp(ctx).getInt("shotMaxMb", 1024).coerceAtLeast(0)

    fun setShotMaxMb(ctx: Context, mb: Int) = sp(ctx).edit().putInt("shotMaxMb", mb.coerceAtLeast(0)).apply()

    private fun debuggable(ctx: Context) = (ctx.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0

    /** Hanya build debug: server GoCloud bawaan untuk uji (diisi lewat `am start --es goshell.server <url>`). */
    fun debugServer(ctx: Context): String? = if (debuggable(ctx)) sp(ctx).getString("debugServer", null) else null

    fun setDebugServer(ctx: Context, url: String?) {
        if (debuggable(ctx)) sp(ctx).edit().putString("debugServer", url).apply()
    }
}
