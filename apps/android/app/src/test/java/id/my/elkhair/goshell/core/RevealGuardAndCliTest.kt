package id.my.elkhair.goshell.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RevealGuardAndCliTest {
    @Test fun `RevealGuard izin aktif lalu kedaluwarsa`() {
        var now = 1_000_000L
        val g = RevealGuardState { now }
        assertFalse(g.isActive)
        g.grant(60)
        assertTrue(g.isActive)
        assertEquals(60, g.remainingSeconds())
        now += 61_000L
        assertFalse(g.isActive)
        assertEquals(0, g.remainingSeconds())
    }

    @Test fun `RevealGuard 5x gagal terkunci 30 detik dan revoke mencabut izin`() {
        var now = 1_000_000L
        val g = RevealGuardState { now }
        repeat(4) { assertFalse(g.recordFailure()) }
        assertTrue(g.recordFailure())
        assertEquals(30, g.blockedRemainingSeconds())
        now += 31_000L
        assertEquals(0, g.blockedRemainingSeconds())
        g.grant(300)
        assertTrue(g.isActive)
        g.revoke()
        assertFalse(g.isActive)
    }

    @Test fun `KeySequence parse kombinasi shortcut terminal`() {
        assertEquals("\u0003", KeySequence.tryParse("Ctrl+C").first)
        assertEquals("\u000f", KeySequence.tryParse("Ctrl+O").first)
        assertEquals("\u001b6", KeySequence.tryParse("Alt+6").first)
        assertEquals("\u001b[Z", KeySequence.tryParse("Shift+Tab").first)
        assertEquals("\u001b[1;5A", KeySequence.tryParse("Ctrl+Up").first)
        assertEquals("\u0018", KeySequence.tryParse("^X").first)
        assertEquals("\u001b:wq\r", KeySequence.tryParse("Esc :wq Enter").first)
        val (bad, err) = KeySequence.tryParse("Ctrl+F99")
        assertNull(bad)
        assertNotNull(err)
    }
}
