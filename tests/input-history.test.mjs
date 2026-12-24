import { test } from 'node:test';
import assert from 'node:assert/strict';
import { isSecretPrompt, lineBeforeCursor } from '../src/lib/inputHistory.ts';

test('password, passphrase and OTP prompts are recognised', () => {
  for (const line of [
    '[sudo] password for budi: ', '[sudo: authenticate] Password: ', '[sudo] kata sandi untuk budi: ', 'Password:',
    "budi@192.0.2.1's password: ", "Password for 'https://budi@github.com': ", 'Retype new password: ', '(current) UNIX password: ',
    "Enter passphrase for key '/home/budi/.ssh/id_ed25519': ", 'Enter passphrase (empty for no passphrase): ',
    'Verification code: ', 'Enter OTP: ', 'One-time password (OATH) for `budi\': ', 'Passcode or option (1-3): ',
    'Enter PIN for authenticator: ', 'Kode verifikasi: ', 'Token: ', 'Enter password',
    '🔐 Password: (press TAB for no echo) ', '? Master password: [input is hidden] ', '? Password › ****', '? Password ****',
    'First Factor: ', 'Second Factor (optional): ', "YubiKey for `budi': ", '[sudo] senha para budi: ', '[sudo] пароль для budi: ',
    '[sudo] budi 的密码：', '[sudo] lozinka za budi: ', 'Senha: ', 'Enter 6-digit code: ', 'Enter the code from your authenticator app: ',
    'Recovery code: ', 'Unseal Key (will be hidden): ', 'API key: ', 'new password> ', 'repeat new password> ****', 'Enter password (hidden) ',
  ]) assert.equal(isSecretPrompt(line), true, line);
});
test('shell prompts, ordinary questions and command output are not secret prompts', () => {
  for (const line of [
    '', 'budi@host:~$ ', '[root@token-server ~]# ', 'budi@host:~/password$ ', '~/secret ❯ ', 'mysql> ', 'PS C:\\token> ',
    'login: ', 'Do you want to continue? [Y/n] ', 'Enter file in which to save the key (/root/.ssh/id_rsa): ', 'Shipping: ', ':',
    '➜  secret ', '➜  password ', '➜  secret git:(main) ', '~/password> ', 'budi@host ~/token ❯ ',
  ]) assert.equal(isSecretPrompt(line), false, line);
});
test('echoed input is ignored when judging the prompt', () => {
  assert.equal(isSecretPrompt('budi@host:~$ grep -r otp:', 'grep -r otp:'), false);
  assert.equal(isSecretPrompt('budi@host:~$ echo pin: ', 'echo pin: '), false);
  assert.equal(isSecretPrompt('Verification code: 123456', '123456'), true);
  assert.equal(isSecretPrompt('Verification code: 123', '123456'), true, 'echo lags behind typing');
  assert.equal(isSecretPrompt('[sudo] password for budi: ******', 'abc123'), true, 'pwfeedback mask');
  assert.equal(isSecretPrompt('[sudo] password for budi: ', 'abc123'), true);
});
test('wrapped rows are joined and text after the cursor is ignored', () => {
  const rows = [['old output', false], ["Enter passphrase for key '/home/bu", false], ["di/.ssh/id': ", true], ['', false]];
  const buffer = (cursorY, cursorX, data = rows) => ({
    baseY: 0, cursorY, cursorX,
    getLine: y => data[y] && { isWrapped: data[y][1], translateToString: (_t, a = 0, b) => data[y][0].slice(a, b) },
  });
  assert.equal(lineBeforeCursor(buffer(2, 13)), "Enter passphrase for key '/home/budi/.ssh/id': ");
  assert.equal(isSecretPrompt(lineBeforeCursor(buffer(2, 13))), true);
  assert.equal(lineBeforeCursor(buffer(0, 2, [['$      token:', false]])), '$ ');
  assert.equal(lineBeforeCursor(buffer(9, 0)), '');
});
test('a huge unterminated line stays cheap to judge', () => {
  const rows = Array.from({ length: 9000 }, (_, i) => [`{"token":"abc","name":"x"},`.repeat(4), i > 0]);
  rows.push(['$ ', true]);
  let read = 0;
  const line = lineBeforeCursor({
    baseY: 0, cursorY: 9000, cursorX: 2,
    getLine: y => (read++, { isWrapped: rows[y][1], translateToString: (_t, a = 0, b) => rows[y][0].slice(a, b) }),
  });
  assert.ok(read < 50 && line.length < 2048);
  const start = performance.now();
  assert.equal(isSecretPrompt('{"token":"abc"},'.repeat(20000) + '$ '), false);
  assert.ok(performance.now() - start < 1000);
});
