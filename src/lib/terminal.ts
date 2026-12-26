// Balasan otomatis xterm.js, dipisahkan dari ketikan pengguna. Pola harus sama dengan src-tauri/src/terminal_reply.rs.
export const autoReply = /^(?:\x1b\[(?:0n|\??\d+;\d+R|[?>=]?[\d;]*c|[IO]|\??[\d;]+\$y|\d+(?:;\d+)*t)|\x1b\](?:4;\d+|1[0-2]);rgb:[\da-fA-F/]+(?:\x07|\x1b\\)|\x1bP[01]\$r[\d;]*[ "]?[A-Za-z]?\x1b\\)+$/;
export function needsPasteConfirmation(text: string): boolean {
  return /[\x00-\x1f\x7f]/.test(text);
}
export function safeLink(value: string): boolean {
  try { const url = new URL(value); return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password; } catch { return false; }
}

/** Hanya gangguan sambungan yang dicoba lagi otomatis: login ditolak atau host key yang berubah tidak diulang. */
export function canReconnect(code: string | undefined): boolean {
  return code === 'core' || code === 'io' || code === 'timeout';
}

interface Screen {
  rows: number;
  write(data: string, done?: () => void): void;
  readonly buffer: {
    readonly active: {
      readonly baseY: number;
      getLine(y: number): { translateToString(trimRight?: boolean): string } | undefined;
    };
  };
}

/**
 * Rapikan layar yang ditinggal sesi terputus: keluar dari layar penuh (vim/htop), matikan mode mouse/tempel/kursor
 * milik program itu, lalu turun ke bawah isi terakhir supaya sambungan baru tidak menimpanya.
 */
export function prepareReconnect(term: Screen): Promise<void> {
  // DECSTR (!p): wilayah gulir, warna, dan mode sisip kembali ke bawaan
  const reset = '\x1b[?1049l\x1b[?9;1000;1002;1003;1004;1005;1006;1015;2004;2026;1l\x1b[!p\x1b>\x1b[?25h\x1b[?7h\x1b[0m';
  return new Promise(resolve => {
    term.write('\x18' + reset, () => {
      const buf = term.buffer.active;
      let last = term.rows;
      while (last > 0 && !buf.getLine(buf.baseY + last - 1)?.translateToString(true).trim()) last--;
      term.write(last ? `\x1b[${last};1H\r\n` : '\x1b[H', resolve);
    });
  });
}
