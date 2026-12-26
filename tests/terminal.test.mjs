import { test } from 'node:test';
import assert from 'node:assert/strict';
import { canReconnect, needsPasteConfirmation, prepareReconnect, safeLink, autoReply } from '../src/lib/terminal.ts';

test('pasting commands with newlines, tabs or terminal controls requires review', () => {
  for (const value of ['ls\nwhoami', 'echo ok\r', 'a\tb', '\u001b[31mtext', 'delete\u007f']) {
    assert.equal(needsPasteConfirmation(value), true, JSON.stringify(value));
  }
  assert.equal(needsPasteConfirmation('printf "halo dunia 🌏"'), false);
});
test('terminal hyperlinks cannot launch executable, file or credential-bearing URLs', () => {
  for (const value of ['javascript:alert(1)', 'file:///C:/Windows/notepad.exe', 'ms-settings:', 'https://u:secret@example.com/', '//example.com', 'ssh://example.com']) {
    assert.equal(safeLink(value), false, value);
  }
  assert.equal(safeLink('https://example.com/docs?q=one'), true);
});
test('automatic terminal replies are distinguishable from ordinary commands', () => {
  for (const value of ['\u001b[12;34R', '\u001b[?1;2c', '\u001b[I', '\u001b[?25;1$y', '\u001b[0n', '\u001b[?12;34R', '\u001b[O', '\u001b[8;24;80t', '\u001b]11;rgb:0000/0000/0000\u001b\\', '\u001bP1$r2 q\u001b\\']) assert.equal(autoReply.test(value), true, JSON.stringify(value));
  for (const value of ['ls -lah\r', 'echo \u001b[12;34R', '\u0003', 'halo 🌏', '\u001b[A', '\u001b[0n\r', '\u001b[0n\n', '\u001b[I\u0003', '\u001b[200~ls\u001b[201~', '\u001b]0;rm -rf /\u0007', '\u001bP1$rls\r\u001b\\']) assert.equal(autoReply.test(value), false, JSON.stringify(value));
});
test('only connection failures reconnect by themselves', () => {
  for (const code of ['core', 'io', 'timeout']) assert.equal(canReconnect(code), true, code);
  for (const code of ['authentication', 'interactive_auth', 'host_key_changed', 'unknown_host', 'locked', 'cancelled', 'missing_key', undefined])
    assert.equal(canReconnect(code), false, String(code));
});
test('a new session never overwrites what the dropped one left on screen', async () => {
  const screen = lines => {
    const out = [];
    return { out, rows: 5, write(d, done) { out.push(d); done?.(); }, buffer: { active: { baseY: 10, getLine: y => ({ translateToString: () => lines[y - 10] ?? '' }) } } };
  };
  const used = screen(['$ vim a', 'isi', 'penting', '', '']);
  await prepareReconnect(used);
  assert.ok(used.out[0].includes('\u001b[?1049l'));
  assert.equal(used.out[1], '\u001b[3;1H\r\n');
  const empty = screen([]);
  await prepareReconnect(empty);
  assert.equal(empty.out[1], '\u001b[H');
});
