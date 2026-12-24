import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';

globalThis.window ??= globalThis;
await import('../src/lib/highlight.js');
const paint = text => {
  const h = globalThis.window.GoShellHighlight.create();
  h.setLevel('full');
  return h.process(text);
};
const wrap = (text, on, off = '39') => `\x1b[${on}m${text}\x1b[${off}m`;

test('HTTP status codes are coloured only after a quoted request or protocol version', () => {
  assert.equal(paint('x" 404 9'), `x" ${wrap('404', '93')} 9`);
  assert.equal(paint('HTTP/1.1 200 K'), `HTTP/1.1 ${wrap('200', '92')} K`);
  assert.equal(paint('http/2 503'), `http/2 ${wrap('503', '1;91', '22;39')}`);
  assert.equal(paint('port 200 x" 404'), 'port 200 x" 404');
  assert.equal(paint('200 ms'), wrap('200 ms', '33'), 'later rules still apply when the HTTP rule declines');
});
test('paths are coloured from their start only', () => {
  assert.equal(paint('cat /etc/hosts'), `cat ${wrap('/etc/hosts', '36')}`);
  assert.equal(paint('~/a/b/ ../c'), `${wrap('~/a/b/', '36')} ${wrap('../c', '36')}`);
  assert.equal(paint('a/b/c x:/y'), 'a/b/c x:/y');
  assert.equal(paint('v@/srv/x'), `v@${wrap('/srv/x', '36')}`);
});
test('long slash-separated output stays cheap', () => {
  const start = performance.now();
  paint('a/'.repeat(30_000));
  paint('200 '.repeat(15_000));
  assert.ok(performance.now() - start < 10_000); // versi kuadratik butuh > 20 detik; longgar karena mesin bisa sibuk
});
test('no source file uses regex lookbehind (rejected by WebKit before Safari 16.4)', () => {
  const src = new URL('../src/', import.meta.url);
  for (const name of readdirSync(src, { recursive: true }))
    if (/\.(?:js|ts|svelte)$/.test(name))
      assert.doesNotMatch(readFileSync(new URL(name.replaceAll('\\', '/'), src), 'utf8'), /\(\?<[=!]/, name);
});
