// Menentukan apakah terminal sedang meminta rahasia, agar jawabannya tidak masuk riwayat perintah.
const PASSWORD = String.raw`pass\s?(?:word|phrase|code|wd)|pwd|sandi|passwort|kennwort|mot\s+de\s+passe|contraseña|senha|palavra-passe|hasło|wachtwoord|пароль|パスワード|密码|密碼|암호|비밀번호`;
const CODE = String.raw`\b(?:otp|totp|2fa|mfa|pin|token|secret)\b|\bone[- ]time\b|\b(?:first|second)\s+factor\b|\byubikey\s+for\b|\b(?:verification|security|authentication|authenticator|auth|login|recovery|backup|access|\d+-digit|enter(?:\s+(?:the|your))?)\s+code\b|\b(?:auth|authentication|security|login|recovery|unseal|api|access)\s+key\b|\bkode\s+(?:verifikasi|otp|keamanan|autentikasi|akses)\b`;
const SECRET_PROMPTS = [
  /^\W*\[sudo[^\]]*\].*[:：]$/i, // sudo, bahasa apa pun
  new RegExp(`(?:${PASSWORD}|${CODE}).*[:：?›]$`, 'i'),
  // Tanpa titik dua ("Enter password", "new password>"): seluruh baris harus berupa kalimat prompt, supaya prompt
  // shell di folder bernama "password" atau "secret" tidak ikut dianggap rahasia
  new RegExp(`^[\\s?]*(?:[a-z]+\\s+){0,3}(?:${PASSWORD})\\s*>?$`, 'i'),
];
// Cukup untuk prompt mana pun; membatasi kerja pada baris raksasa (mis. JSON tanpa baris baru)
const MAX_PROMPT = 400;
const MAX_LINE = 1024;

interface ScreenRow {
  isWrapped: boolean;
  translateToString(trimRight?: boolean, start?: number, end?: number): string;
}
export interface ScreenBuffer {
  baseY: number;
  cursorX: number;
  cursorY: number;
  getLine(y: number): ScreenRow | undefined;
}

/** Teks dari awal baris logis (termasuk baris yang terlipat) sampai posisi kursor. */
export function lineBeforeCursor(buffer: ScreenBuffer): string {
  let y = buffer.baseY + buffer.cursorY;
  let row = buffer.getLine(y);
  let text = row?.translateToString(false, 0, buffer.cursorX) ?? '';
  while (row?.isWrapped && y > 0 && text.length < MAX_LINE) {
    row = buffer.getLine(--y);
    text = (row?.translateToString(false) ?? '') + text;
  }
  return text;
}

/**
 * Baris layar adalah prompt kata sandi/passphrase/OTP. `typed` adalah ketikan sejauh ini: bila server menggemakannya
 * (perintah biasa, atau OTP yang terlihat), bagian itu dibuang dulu supaya yang dinilai hanya prompt-nya.
 */
export function isSecretPrompt(screenLine: string, typed = ''): boolean {
  let line = screenLine.trimEnd();
  const echo = typed.trimEnd();
  // Gema bisa tertinggal dari ketikan, jadi cari awalan ketikan terpanjang yang sudah tampil
  for (let n = Math.min(echo.length, line.length); n > 0; n--) {
    if (line.endsWith(echo.slice(0, n))) {
      line = line.slice(0, -n);
      break;
    }
  }
  line = line
    .trimEnd()
    .slice(-MAX_PROMPT)
    // Samaran ketikan. Tanpa lookbehind: WebKit sebelum Safari 16.4 (bawaan macOS 12) menolaknya saat modul dimuat
    .replace(/([:：?›>\s])[*•●]+$/, '$1')
    .trimEnd()
    .replace(/\s[([][^()[\]]*[)\]]$/, '') // petunjuk: "(press TAB for no echo)", "[input is hidden]"
    .trimEnd();
  return SECRET_PROMPTS.some(prompt => prompt.test(line));
}
