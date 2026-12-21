import test from 'node:test';
import assert from 'node:assert/strict';
import { buildPlan, unsupportedOs, updateBadge, SKIP_NON_POSIX } from '../src/lib/hostUpdatePlan.ts';

const G = (primaryId, label, os, ...copies) => ({ primaryId, label, os, copyIds: copies.length ? copies : [primaryId] });

test('cek update: salinan identik di beberapa team dicek sekali', () => {
  const plan = buildPlan(
    [G('a', 'prod-api', 'Ubuntu 24.04', 'a', 'a-team1', 'a-team2'), G('b', 'db', 'Debian 12')],
    ['a', 'a-team1', 'a-team2', 'b']
  );
  assert.equal(plan.length, 2);
  assert.deepEqual(plan[0].ids, ['a', 'a-team1', 'a-team2'], 'hasil berlaku untuk semua salinan');
});

test('cek update: urutan tetap & hanya host yang diminta', () => {
  const plan = buildPlan([G('a', 'satu'), G('b', 'dua'), G('c', 'tiga')], ['c', 'a']);
  assert.deepEqual(plan.map(p => p.primaryId), ['a', 'c']);
  // Diminta lewat id salinan saja tetap masuk, dipetakan ke kartu utama
  const viaCopy = buildPlan([G('x', 'web', null, 'x', 'x-t')], ['x-t']);
  assert.equal(viaCopy.length, 1);
  assert.equal(viaCopy[0].primaryId, 'x');
});

test('cek update: server bukan Linux/Unix dilewati tanpa login', () => {
  const plan = buildPlan(
    [
      G('w', 'ad-server', 'Windows Server 2022 Datacenter'),
      G('m', 'router', 'MikroTik RouterOS 7.14'),
      G('u', 'web', 'Ubuntu 24.04'),
      G('n', 'baru', ''),
    ],
    ['w', 'm', 'u', 'n']
  );
  const by = id => plan.find(p => p.primaryId === id);
  assert.equal(by('w').skip, SKIP_NON_POSIX);
  assert.equal(by('m').skip, SKIP_NON_POSIX);
  assert.equal(by('u').skip, null, 'Linux tetap dicek');
  assert.equal(by('n').skip, null, 'OS belum diketahui tetap dicek');
  assert.equal(buildPlan([G('e', '  ')], ['e'])[0].label, '(tanpa label)');
  assert.ok(unsupportedOs('Cisco IOS XE 17') && unsupportedOs('FortiOS 7.2') && unsupportedOs('JunOS 22'));
  assert.ok(!unsupportedOs('Rocky Linux 9') && !unsupportedOs(null));
});

test('cek update: badge kartu per status', () => {
  const now = 1_000_000_000;
  assert.equal(updateBadge(undefined), null);
  assert.equal(updateBadge({ state: 'queued', at: now }).text, 'Menunggu');
  const c = updateBadge({ state: 'checking', at: now });
  assert.ok(c.spinner && c.text === 'Sedang dicek…' && c.tone === 'accent');
  assert.equal(updateBadge({ state: 'skipped', error: 'Dilewati: x', at: now }).tip, 'Dilewati: x');
  const info = (o = {}) => ({
    manager: 'apt',
    total: 0,
    security: 0,
    packages: [],
    reboot_required: false,
    cache_age_secs: 0,
    stale: false,
    error: '',
    ...o,
  });
  assert.equal(updateBadge({ state: 'done', info: info(), at: now }, now).text, '✓ Terbaru');
  const up = updateBadge({ state: 'done', info: info({ total: 5, security: 2, packages: ['a', 'b'] }), at: now }, now);
  assert.equal(up.text, '↑ 5 (2 sec)');
  assert.equal(up.tone, 'danger');
  assert.equal(updateBadge({ state: 'done', info: info({ total: 3 }), at: now }, now).tone, 'warning');
  assert.equal(updateBadge({ state: 'done', info: info({ manager: '' }), at: now }, now).text, 'Tidak didukung');
  assert.equal(updateBadge({ state: 'failed', error: 'timeout', at: now }, now).text, 'Cek gagal');
});

test('cek update: antrean satu per satu, salinan ikut, hentikan mengembalikan hasil lama', async () => {
  const { runUpdateQueue, stopUpdateCheck, updateResults, updateProgress, recordResult } = await import(
    '../src/lib/hostUpdates.ts'
  );
  const { get } = await import('svelte/store');
  const info = { manager: 'apt', total: 0, security: 0, packages: [], reboot_required: false, cache_age_secs: 0, stale: false, error: '' };
  const old = { state: 'done', info: { ...info, total: 7 }, at: 1 };
  recordResult(['c'], old);
  const plan = buildPlan(
    [G('a', 'satu', 'Ubuntu', 'a', 'a2'), G('w', 'win', 'Windows Server'), G('b', 'dua'), G('c', 'tiga')],
    ['a', 'w', 'b', 'c']
  );
  let active = 0;
  let maxActive = 0;
  const calls = [];
  const check = async id => {
    active++;
    maxActive = Math.max(maxActive, active);
    calls.push(id);
    assert.equal(get(updateResults)[id].state, 'checking');
    if (id === 'b') stopUpdateCheck(); // dihentikan saat server kedua sedang dicek
    await new Promise(r => setTimeout(r, 5));
    active--;
    if (id === 'b') throw new Error('timeout');
    return info;
  };
  const p = runUpdateQueue(plan, check, e => e.message, 1);
  assert.equal(get(updateResults).c.state, 'queued');
  assert.equal(await runUpdateQueue(plan, check, e => e.message, 1), false, 'antrean kedua ditolak');
  assert.equal(await p, true);
  assert.equal(maxActive, 1, 'tidak paralel');
  assert.deepEqual(calls, ['a', 'b'], 'Windows dilewati tanpa dicek; c dibatalkan');
  const r = get(updateResults);
  assert.equal(r.a.state, 'done');
  assert.equal(r.a2.state, 'done', 'salinan memakai hasil yang sama');
  assert.equal(r.w.state, 'skipped');
  assert.equal(r.b.state, 'failed', 'server yang sedang dicek dibiarkan selesai');
  assert.deepEqual(r.c, old, 'yang belum dicek kembali ke hasil lama');
  assert.equal(get(updateProgress), null);
});
