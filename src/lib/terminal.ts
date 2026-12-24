// Balasan otomatis xterm.js, dipisahkan dari ketikan pengguna. Pola harus sama dengan src-tauri/src/terminal_reply.rs.
export const autoReply = /^(?:\x1b\[(?:0n|\??\d+;\d+R|[?>=]?[\d;]*c|[IO]|\??[\d;]+\$y|\d+(?:;\d+)*t)|\x1b\](?:4;\d+|1[0-2]);rgb:[\da-fA-F/]+(?:\x07|\x1b\\)|\x1bP[01]\$r[\d;]*[ "]?[A-Za-z]?\x1b\\)+$/;
export function needsPasteConfirmation(text: string): boolean {
  return /[\x00-\x1f\x7f]/.test(text);
}
export function safeLink(value: string): boolean {
  try { const url = new URL(value); return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password; } catch { return false; }
}
