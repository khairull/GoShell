package id.my.elkhair.goshell.terminal

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import id.my.elkhair.goshell.MainActivity

/**
 * Foreground service selama ada sesi SSH terbuka, agar koneksi tidak diputus sistem saat app di latar
 * (RANCANGAN-ANDROID §12, risiko Doze). Notifikasi tidak memuat nama host/alamat (bisa terlihat di layar kunci).
 */
class SessionService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val count = intent?.getIntExtra(EXTRA_COUNT, 0) ?: 0
        if (count <= 0) {
            stopSelf()
            return START_NOT_STICKY
        }
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Sesi SSH aktif", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val n = Notification.Builder(this, CHANNEL)
            .setSmallIcon(id.my.elkhair.goshell.R.drawable.ic_stat_goshell)
            .setContentTitle("GoShell")
            .setContentText("$count koneksi SSH aktif (terminal/forwarding)")
            .setContentIntent(open)
            .setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(ID, n)
        }
        return START_NOT_STICKY
    }

    companion object {
        const val EXTRA_COUNT = "count"
        private const val CHANNEL = "sessions"
        private const val ID = 1

        fun update(context: Context, count: Int) = startService(context, count)
    }
}
