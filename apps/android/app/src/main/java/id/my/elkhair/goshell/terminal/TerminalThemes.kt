package id.my.elkhair.goshell.terminal

import androidx.compose.ui.graphics.Color
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TextStyle

/**
 * Preset tema warna terminal (selaras dengan GoShell Desktop, tersinkron lewat field `Host.terminalTheme`).
 */
data class TermTheme(
    val id: String,
    val label: String,
    val bg: Int,
    val fg: Int,
    val cursor: Int,
    val ansi: IntArray, // 16 warna standar ANSI (0..15)
) {
    val bgColor: Color get() = Color(bg)

    fun applyTo(emulator: TerminalEmulator) {
        val c = emulator.mColors.mCurrentColors
        for (i in 0 until minOf(16, ansi.size)) c[i] = ansi[i]
        c[TextStyle.COLOR_INDEX_FOREGROUND] = fg
        c[TextStyle.COLOR_INDEX_BACKGROUND] = bg
        c[TextStyle.COLOR_INDEX_CURSOR] = cursor
    }
}

object TerminalThemes {
    val ALL: List<TermTheme> = listOf(
        TermTheme(
            id = "goshell",
            label = "GoShell (Default)",
            bg = 0xFF0C0716.toInt(),
            fg = 0xFFECE7F6.toInt(),
            cursor = 0xFFD946EF.toInt(),
            ansi = intArrayOf(
                0xFF1E1733.toInt(), 0xFFF87171.toInt(), 0xFF34D399.toInt(), 0xFFFBBF24.toInt(),
                0xFF60A5FA.toInt(), 0xFFC084FC.toInt(), 0xFF22D3EE.toInt(), 0xFFE2E8F0.toInt(),
                0xFF475569.toInt(), 0xFFFCA5A5.toInt(), 0xFF6EE7B7.toInt(), 0xFFFDE68A.toInt(),
                0xFF93C5FD.toInt(), 0xFFD8B4FE.toInt(), 0xFF67E8F9.toInt(), 0xFFFFFFFF.toInt(),
            ),
        ),
        TermTheme(
            id = "dracula",
            label = "Dracula",
            bg = 0xFF282A36.toInt(),
            fg = 0xFFF8F8F2.toInt(),
            cursor = 0xFFFF79C6.toInt(),
            ansi = intArrayOf(
                0xFF21222C.toInt(), 0xFFFF5555.toInt(), 0xFF50FA7B.toInt(), 0xFFF1FA8C.toInt(),
                0xFFBD93F9.toInt(), 0xFFFF79C6.toInt(), 0xFF8BE9FD.toInt(), 0xFFF8F8F2.toInt(),
                0xFF6272A4.toInt(), 0xFFFF6E6E.toInt(), 0xFF69FF94.toInt(), 0xFFFFFFA5.toInt(),
                0xFFD6ACFF.toInt(), 0xFFFF92DF.toInt(), 0xFFA4FFFF.toInt(), 0xFFFFFFFF.toInt(),
            ),
        ),
        TermTheme(
            id = "tokyo-night",
            label = "Tokyo Night",
            bg = 0xFF1A1B26.toInt(),
            fg = 0xFFC0CAF5.toInt(),
            cursor = 0xFF7AA2F7.toInt(),
            ansi = intArrayOf(
                0xFF15161E.toInt(), 0xFFF7768E.toInt(), 0xFF9ECE6A.toInt(), 0xFFE0AF68.toInt(),
                0xFF7AA2F7.toInt(), 0xFFBB9AF7.toInt(), 0xFF7DCFFF.toInt(), 0xFFA9B1D6.toInt(),
                0xFF414868.toInt(), 0xFFF7768E.toInt(), 0xFF9ECE6A.toInt(), 0xFFE0AF68.toInt(),
                0xFF7AA2F7.toInt(), 0xFFBB9AF7.toInt(), 0xFF7DCFFF.toInt(), 0xFFC0CAF5.toInt(),
            ),
        ),
        TermTheme(
            id = "nord",
            label = "Nord",
            bg = 0xFF2E3440.toInt(),
            fg = 0xFFD8DEE9.toInt(),
            cursor = 0xFF88C0D0.toInt(),
            ansi = intArrayOf(
                0xFF3B4252.toInt(), 0xFFBF616A.toInt(), 0xFFA3BE8C.toInt(), 0xFFEBCB8B.toInt(),
                0xFF81A1C1.toInt(), 0xFFB48EAD.toInt(), 0xFF88C0D0.toInt(), 0xFFE5E9F0.toInt(),
                0xFF4C566A.toInt(), 0xFFBF616A.toInt(), 0xFFA3BE8C.toInt(), 0xFFEBCB8B.toInt(),
                0xFF81A1C1.toInt(), 0xFFB48EAD.toInt(), 0xFF8FBCBB.toInt(), 0xFFECEFF4.toInt(),
            ),
        ),
        TermTheme(
            id = "gruvbox",
            label = "Gruvbox Dark",
            bg = 0xFF282828.toInt(),
            fg = 0xFFEBDBB2.toInt(),
            cursor = 0xFFFABD2F.toInt(),
            ansi = intArrayOf(
                0xFF282828.toInt(), 0xFFCC241D.toInt(), 0xFF98971A.toInt(), 0xFFD79921.toInt(),
                0xFF458588.toInt(), 0xFFB16286.toInt(), 0xFF689D6A.toInt(), 0xFFA89984.toInt(),
                0xFF928374.toInt(), 0xFFFB4934.toInt(), 0xFFB8BB26.toInt(), 0xFFFABD2F.toInt(),
                0xFF83A598.toInt(), 0xFFD3869B.toInt(), 0xFF8EC07C.toInt(), 0xFFEBDBB2.toInt(),
            ),
        ),
        TermTheme(
            id = "solarized",
            label = "Solarized Dark",
            bg = 0xFF002B36.toInt(),
            fg = 0xFF839496.toInt(),
            cursor = 0xFF93A1A1.toInt(),
            ansi = intArrayOf(
                0xFF073642.toInt(), 0xFFDC322F.toInt(), 0xFF859900.toInt(), 0xFFB58900.toInt(),
                0xFF268BD2.toInt(), 0xFFD33682.toInt(), 0xFF2AA198.toInt(), 0xFFEEE8D5.toInt(),
                0xFF002B36.toInt(), 0xFFCB4B16.toInt(), 0xFF586E75.toInt(), 0xFF657B83.toInt(),
                0xFF839496.toInt(), 0xFF6C71C4.toInt(), 0xFF93A1A1.toInt(), 0xFFFDF6E3.toInt(),
            ),
        ),
        TermTheme(
            id = "one-dark",
            label = "One Dark",
            bg = 0xFF282C34.toInt(),
            fg = 0xFFABB2BF.toInt(),
            cursor = 0xFF528BFF.toInt(),
            ansi = intArrayOf(
                0xFF282C34.toInt(), 0xFFE06C75.toInt(), 0xFF98C379.toInt(), 0xFFE5C07B.toInt(),
                0xFF61AFEF.toInt(), 0xFFC678DD.toInt(), 0xFF56B6C2.toInt(), 0xFFABB2BF.toInt(),
                0xFF5C6370.toInt(), 0xFFE06C75.toInt(), 0xFF98C379.toInt(), 0xFFE5C07B.toInt(),
                0xFF61AFEF.toInt(), 0xFFC678DD.toInt(), 0xFF56B6C2.toInt(), 0xFFFFFFFF.toInt(),
            ),
        ),
    )

    fun resolve(name: String?): TermTheme {
        if (name.isNullOrBlank()) return ALL.first()
        val key = name.trim().lowercase().replace(" ", "-")
        return ALL.firstOrNull { it.id == key || it.label.equals(name.trim(), ignoreCase = true) } ?: ALL.first()
    }
}
