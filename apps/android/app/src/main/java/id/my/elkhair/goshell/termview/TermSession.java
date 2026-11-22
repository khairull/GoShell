// Bagian writeCodePoint() diadaptasi dari Termux TerminalSession 0.118.0
// (https://github.com/termux/termux-app, Apache License 2.0).
package id.my.elkhair.goshell.termview;

import com.termux.terminal.TerminalEmulator;
import com.termux.terminal.TerminalOutput;

/**
 * Sesi yang ditampilkan {@link TerminalView}. Pengganti {@code com.termux.terminal.TerminalSession}
 * (yang selalu menjalankan proses lokal): implementasi GoShell meneruskan input ke sesi SSH di core Rust
 * dan memasukkan keluaran server ke {@link TerminalEmulator}.
 */
public abstract class TermSession extends TerminalOutput {

    /** Emulator untuk layar ini; {@code null} sampai {@link #updateSize} pertama. */
    public abstract TerminalEmulator getEmulator();

    /** Ukuran layar berubah: buat emulator bila belum ada, lalu beri tahu server. */
    public abstract void updateSize(int columns, int rows);

    private final byte[] mUtf8InputBuffer = new byte[5];

    /** Kirim satu code point sebagai UTF-8, opsional didahului ESC (Alt+huruf untuk readline). */
    public void writeCodePoint(boolean prependEscape, int codePoint) {
        if (codePoint > 1114111 || (codePoint >= 0xD800 && codePoint <= 0xDFFF)) {
            // Di luar rentang Unicode atau surrogate: abaikan, jangan kirim byte tidak valid
            return;
        }
        int pos = 0;
        if (prependEscape) mUtf8InputBuffer[pos++] = 27;
        if (codePoint <= 0b1111111) {
            mUtf8InputBuffer[pos++] = (byte) codePoint;
        } else if (codePoint <= 0b11111111111) {
            mUtf8InputBuffer[pos++] = (byte) (0b11000000 | (codePoint >> 6));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | (codePoint & 0b111111));
        } else if (codePoint <= 0b1111111111111111) {
            mUtf8InputBuffer[pos++] = (byte) (0b11100000 | (codePoint >> 12));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | ((codePoint >> 6) & 0b111111));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | (codePoint & 0b111111));
        } else {
            mUtf8InputBuffer[pos++] = (byte) (0b11110000 | (codePoint >> 18));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | ((codePoint >> 12) & 0b111111));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | ((codePoint >> 6) & 0b111111));
            mUtf8InputBuffer[pos++] = (byte) (0b10000000 | (codePoint & 0b111111));
        }
        write(mUtf8InputBuffer, 0, pos);
    }
}
