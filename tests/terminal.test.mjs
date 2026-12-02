import { test } from 'node:test';
import assert from 'node:assert/strict';
import { needsPasteConfirmation, safeLink, autoReply } from '../src/lib/terminal.ts';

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
  for (const value of ['\u001b[12;34R', '\u001b[?1;2c', '\u001b[I', '\u001b[?25;1$y']) assert.equal(autoReply.test(value), true);
  for (const value of ['ls -lah\r', 'echo \u001b[12;34R', '\u0003', 'halo 🌏']) assert.equal(autoReply.test(value), false);
});
