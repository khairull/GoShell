// Perbedaan platform di antarmuka (Linux vs macOS). Build Tauri macOS memakai WKWebView, jadi agen pengguna memuat
// "Macintosh"; di Linux (WebKitGTK) tidak.

export const isMac: boolean =
  typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform || navigator.userAgent || '');

/**
 * Tombol pengubah utama pintasan aplikasi: Cmd di macOS, Ctrl di Linux.
 * Di macOS Ctrl dibiarkan untuk terminal (Ctrl+C = SIGINT, Ctrl+K, Ctrl+W, …).
 */
export function mod(e: KeyboardEvent | MouseEvent): boolean {
  return isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey;
}

/** Label pengubah utama untuk teks bantuan & tooltip. */
export const modLabel = isMac ? '⌘' : 'Ctrl';

/** Ganti "Ctrl" di teks pintasan menjadi "⌘" di macOS (mis. "Ctrl+Shift+S" → "⌘+Shift+S"). */
export function shortcut(text: string): string {
  return isMac ? text.replace(/\bCtrl\b/g, '⌘') : text;
}
