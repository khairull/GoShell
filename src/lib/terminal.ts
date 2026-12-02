// Parse application-generated terminal replies separately from user input.
export const autoReply = /^(?:\x1b\[\d+;\d+R|\x1b\[[?>=]?[\d;]*c|\x1b\[[IO]|\x1b\[\??[\d;]*\$y|\x1b\[\d+(?:;\d+)*t|\x1b\][^\x07]*(?:\x07|\x1b\\)|\x1bP[^\x1b]*\x1b\\)+$/;
export function needsPasteConfirmation(text: string): boolean {
  return /[\x00-\x1f\x7f]/.test(text);
}
export function safeLink(value: string): boolean {
  try { const url = new URL(value); return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password; } catch { return false; }
}
