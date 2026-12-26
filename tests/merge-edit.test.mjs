import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mergeEdit, mergeEntries, mergeItems } from '../src/lib/mergeEdit.ts';

test('only fields changed in the editor overwrite newer vault data', () => {
  const original = { id: '1', label: 'web', port: 22, tags: ['a'], updated_at: 1 };
  const edited = { ...original, label: 'web baru' };
  const latest = { ...original, port: 2222, tags: ['a', 'b'], updated_at: 9 };
  assert.deepEqual(mergeEdit(original, edited, latest), { id: '1', label: 'web baru', port: 2222, tags: ['a', 'b'], updated_at: 9 });
});
test('key order and missing values are not changes', () => {
  assert.deepEqual(mergeEdit({ p: { a: 1, b: 2 } }, { p: { b: 2, a: 1 }, q: undefined }, { p: { a: 5, b: 2 } }), { p: { a: 5, b: 2 } });
});
test('collections merge per item in both directions', () => {
  const x = (id, v) => ({ id, v });
  const base = [x('1', 0), x('2', 0), x('3', 0), x('4', 0)];
  // di sini: 1 diubah, 2 dihapus, 5 baru; di sana: 3 diubah, 4 dihapus, 6 baru
  const mine = [x('1', 'sini'), x('3', 0), x('4', 0), x('5', 'baru')];
  const theirs = [x('1', 0), x('2', 0), x('3', 'sana'), x('6', 'baru')];
  const r = mergeItems(base, mine, theirs, i => i.id);
  assert.deepEqual(Object.fromEntries(r.map(i => [i.id, i.v])), { 1: 'sini', 3: 'sana', 5: 'baru', 6: 'baru' });
  // dihapus di sini tetapi diubah di sana: tidak dibuang diam-diam, dan sebaliknya
  assert.deepEqual(mergeItems([x('1', 0)], [], [x('1', 1)], i => i.id), [x('1', 1)]);
  assert.deepEqual(mergeItems([x('1', 0)], [x('1', 1)], [], i => i.id), [x('1', 1)]);
});
test('named entries keep both devices changes', () => {
  assert.deepEqual(
    mergeEntries({ a: [1], b: [1], c: [1] }, { a: [2, 1], b: [1] }, { a: [3, 1], b: [4], c: [1], d: [5] }, (m, t) => [...new Set([...m, ...t])]),
    { a: [2, 1, 3], b: [4], d: [5] }
  );
});
