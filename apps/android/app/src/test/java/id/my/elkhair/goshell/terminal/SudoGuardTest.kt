package id.my.elkhair.goshell.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** 26 skenario uji pengaman auto-isi sudo (port dari `SudoGuardTests.cs` GoShell Windows). */
class SudoGuardTest {
    private val home = "admin@web01:~$ "
    private val sudoPrompt = "\r\n[sudo] password for admin: "
    private var clock = 1_700_000_000_000L

    private fun newGuard(): SudoGuard {
        clock = 1_700_000_000_000L
        val g = SudoGuard("admin") { clock }
        g.onOutput("Welcome\r\n$home")
        g.onInput("ls\r", "${home}ls")
        g.onOutput("ls\r\nfile.txt\r\n$home")
        return g
    }

    @Test fun `01 sudo biasa dari prompt asli isi otomatis`() {
        val g = newGuard()
        assertEquals("web01", g.homeHost)
        g.onInput("sudo apt update\r", "${home}sudo apt update")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
        assertTrue(g.promptStillWaiting())
    }

    @Test fun `02 sudo dari riwayat panah atas isi otomatis`() {
        val g = newGuard()
        g.onInput("\u001b[A", home)
        g.onInput("\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
    }

    @Test fun `03 kode panah tidak ikut jadi ketikan`() {
        val g = newGuard()
        g.onInput("\u001b[A\u001b[B\u001bOH", home)
        g.onInput("\r", "${home}sudo systemctl restart nginx")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
    }

    @Test fun `04 teks prompt dari file didahului baris lain tidak diisi`() {
        val g = newGuard()
        g.onInput("sudo cat catatan.txt\r", "${home}sudo cat catatan.txt")
        assertEquals(SudoVerdict.NONE, g.onOutput("\r\nhalo\r\n[sudo] password for admin: "))
    }

    @Test fun `05 teks prompt yang sudah diikuti baris baru tidak diisi`() {
        val g = newGuard()
        g.onInput("sudo cat catatan.txt\r", "${home}sudo cat catatan.txt")
        assertEquals(SudoVerdict.NONE, g.onOutput("\r\n[sudo] password for admin:\r\n"))
        assertEquals(SudoVerdict.NONE, g.onOutput(home))
    }

    @Test fun `06 prompt hilang sebelum password dikirim PromptStillWaiting false`() {
        val g = newGuard()
        g.onInput("sudo ls\r", "${home}sudo ls")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
        g.markFilled()
        g.onOutput("\r\n$home")
        assertFalse(g.promptStillWaiting())
    }

    @Test fun `07 perintah tanpa sudo tidak siaga`() {
        val g = newGuard()
        g.onInput("cat catatan.txt\r", "${home}cat catatan.txt")
        assertEquals(SudoVerdict.NONE, g.onOutput(sudoPrompt))
    }

    @Test fun `08 kata sudo di output server tidak memicu`() {
        val g = newGuard()
        g.onInput("echo halo\r", "${home}echo halo")
        assertEquals(SudoVerdict.NONE, g.onOutput("\r\nrun sudo now\r\n[sudo] password for admin: "))
    }

    @Test fun `09 setelah ssh ke server lain minta konfirmasi walau prompt dipalsukan`() {
        val g = newGuard()
        g.onInput("ssh admin@lain\r", "${home}ssh admin@lain")
        assertTrue(g.nested)
        g.onOutput("\r\n$home")
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput(sudoPrompt))
        assertTrue(g.awaitingConfirm)
    }

    @Test fun `10 ssh dari riwayat juga terdeteksi`() {
        val g = newGuard()
        g.onInput("\u001b[A", home)
        g.onInput("\r", "${home}ssh db02")
        assertTrue(g.nested)
    }

    @Test fun `11 prompt di server lain bukan prompt asli konfirmasi`() {
        val g = newGuard()
        g.onInput("sudo su\r", "admin@db02:~$ sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput(sudoPrompt))
    }

    @Test fun `12 prompt sudo untuk user lain tidak diisi`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.OTHER_USER, g.onOutput("\r\n[sudo] password for bob: "))
        assertEquals("bob", g.promptUser)
    }

    @Test fun `13 Password polos konfirmasi`() {
        val g = newGuard()
        g.onInput("sudo ssh-keygen\r", "${home}sudo ssh-keygen")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput("\r\nPassword: "))
    }

    @Test fun `14 prompt shell tidak dikenal konfirmasi`() {
        val g = SudoGuard("admin") { clock }
        g.onOutput("$ ")
        g.onInput("sudo su\r", "$ sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput(sudoPrompt))
        assertNull(g.homeHost)
    }

    @Test fun `15 password salah berhenti tidak mengisi ulang`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
        g.markFilled()
        clock += 5_000L
        assertEquals(SudoVerdict.NONE, g.onOutput("\r\nSorry, try again.\r\n[sudo] password for admin: "))
    }

    @Test fun `16 konfirmasi kedaluwarsa setelah batas waktu`() {
        val g = newGuard()
        g.onInput("sudo su\r", "admin@db02:~$ sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput(sudoPrompt))
        clock += SudoGuard.CONFIRM_TIMEOUT_MS + 1_000L
        assertFalse(g.awaitingConfirm)
    }

    @Test fun `17 mengetik sendiri saat menunggu konfirmasi batal`() {
        val g = newGuard()
        g.onInput("sudo su\r", "admin@db02:~$ sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput(sudoPrompt))
        g.onInput("rahasia\r")
        assertFalse(g.awaitingConfirm)
    }

    @Test fun `18 Ctrl+C membatalkan siaga`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        g.onInput("\u0003")
        assertEquals(SudoVerdict.NONE, g.onOutput(sudoPrompt))
    }

    @Test fun `19 panel broadcast tanpa baris xterm baris layar dari gema`() {
        val g = SudoGuard("admin") { clock }
        g.onOutput("Welcome\r\n$home")
        g.onInput("ls\r")
        assertEquals("web01", g.homeHost)
        g.onOutput("ls\r\nfile.txt\r\n$home")
        g.onInput("sudo su")
        g.onOutput("sudo su")
        g.onInput("\r")
        assertEquals(SudoVerdict.FILL, g.onOutput(sudoPrompt))
    }

    @Test fun `20 gema perintah datang terlambat tetap diisi`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo s")
        assertEquals(SudoVerdict.FILL, g.onOutput("u$sudoPrompt"))
    }

    @Test fun `21 prompt sudo bahasa Indonesia`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput("\r\n[sudo] kata sandi untuk admin: "))
    }

    @Test fun `22 prompt dengan warna ANSI`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput("\r\n\u001b[1m[sudo] password for admin:\u001b[0m "))
    }

    @Test fun `23 sudo-rs Ubuntu 26_04 isi otomatis`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput("\r\n[sudo: authenticate] Password: "))
        assertTrue(g.promptStillWaiting())
    }

    @Test fun `24 sudo-rs dengan nama user lain tidak diisi`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.OTHER_USER, g.onOutput("\r\n[sudo: authenticate] Password for bob: "))
    }

    @Test fun `25 sudo-rs dari prompt asing tanya dulu`() {
        val g = newGuard()
        g.onInput("sudo su\r", "admin@db02:~$ sudo su")
        assertEquals(SudoVerdict.CONFIRM, g.onOutput("\r\n[sudo: authenticate] Password: "))
    }

    @Test fun `26 sudo-rs password salah berhenti tidak mengisi ulang`() {
        val g = newGuard()
        g.onInput("sudo su\r", "${home}sudo su")
        assertEquals(SudoVerdict.FILL, g.onOutput("\r\n[sudo: authenticate] Password: "))
        g.markFilled()
        clock += 5_000L
        assertEquals(
            SudoVerdict.NONE,
            g.onOutput("********\r\nsudo: Authentication failed, try again.\r\n[sudo: authenticate] Password: "),
        )
    }
}
