package id.my.elkhair.goshell

import android.app.Application
import android.os.Build
import android.system.Os
import id.my.elkhair.goshell.core.GoogleDrive
import id.my.elkhair.goshell.core.SyncManager
import id.my.elkhair.goshell.terminal.ForwardManager
import id.my.elkhair.goshell.core.VaultManager
import id.my.elkhair.goshell.terminal.SessionManager
import java.io.File

/** Titik awal proses: menyiapkan lingkungan core Rust dan objek bersama (vault, sesi terminal). */
class GoShellApp : Application() {
    lateinit var vaults: VaultManager
        private set
    lateinit var sessions: SessionManager
        private set

    override fun onCreate() {
        super.onCreate()
        // Nama perangkat untuk audit log & known_hosts (core membaca HOSTNAME)
        Os.setenv("HOSTNAME", "${Build.MANUFACTURER} ${Build.MODEL}".trim(), true)
        // File known_hosts OpenSSH hanya cadangan; sumber utama adalah vault (enable_known_hosts)
        Os.setenv("GOSHELL_KNOWN_HOSTS", File(filesDir, "known_hosts").absolutePath, true)
        vaults = VaultManager(this)
        sessions = SessionManager(this)
        google = GoogleDrive(this)
        sync = SyncManager(this, vaults, google)
        sync.startAuto()
        forwards = ForwardManager(this, sessions)
        screenshots = id.my.elkhair.goshell.shots.Screenshots(this)
        sessions.forwardCount = { forwards.count() }
    }

    lateinit var google: GoogleDrive
        private set
    lateinit var forwards: ForwardManager
        private set

    lateinit var sync: SyncManager
        private set
    lateinit var screenshots: id.my.elkhair.goshell.shots.Screenshots
        private set
}
