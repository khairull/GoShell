import test from 'node:test';
import assert from 'node:assert/strict';
import {
  barItems,
  due,
  formatSnoozed,
  label,
  named,
  normalize,
  notice,
  parseSnoozed,
  sentText,
  summary,
  teamFailure,
  teamSummaryText,
} from '../src/lib/teamSyncPlan.ts';

const MIN = 60_000;
const now = Date.UTC(2026, 11, 24, 8, 0, 0);

test('sinkron team: jadwal — Mati dicek tiap 30 menit, selain itu sesuai pilihan', () => {
  assert.equal(due(0, null, now), true);
  assert.equal(due(0, now - 20 * MIN, now), false);
  assert.equal(due(0, now - 30 * MIN, now), true);
  assert.equal(due(5, now - 5 * MIN, now), true);
  assert.equal(due(60, now - 30 * MIN, now), false);
  assert.equal(due(60, now + 120 * MIN, now), true, 'jam PC dimundurkan');
});

test('sinkron team: bawaan Mati, nilai asing dianggap Mati', () => {
  assert.equal(normalize(0), 0);
  assert.equal(normalize(15), 15);
  assert.equal(normalize('15'), 15);
  assert.equal(normalize(7), 0);
  assert.equal(normalize(undefined), 0);
  assert.equal(label(0), 'Mati (tanya dulu)');
  assert.equal(label(30), 'Setiap 30 menit');
});

test("sinkron team: 'Nanti' diingat per team, teks rusak diabaikan", () => {
  const d = parseSnoozed('b=2;rusak;a=1');
  assert.equal(Object.keys(d).length, 2);
  assert.equal(formatSnoozed(d), 'a=1;b=2');
  assert.equal(formatSnoozed({}), null);
  assert.deepEqual(parseSnoozed(null), {});
  const pending = [
    { teamId: 'a', teamName: 'A', fromAdmin: false, items: [], apiChanged: true, fingerprint: '1' },
    { teamId: 'b', teamName: 'B', fromAdmin: false, items: [], apiChanged: true, fingerprint: '3' },
  ];
  assert.deepEqual(
    barItems(pending, d).map(c => c.teamId),
    ['b'],
    'pembaruan yang lebih baru (sidik jari lain) muncul lagi'
  );
});

test('sinkron team: ringkasan perubahan', () => {
  const items = [
    ...Array(3).fill({ kind: 'host', change: 'berubah' }),
    { kind: 'host', change: 'baru' },
    { kind: 'snippet', change: 'dihapus' },
  ];
  assert.equal(summary(items, true), '3 host berubah, 1 host baru, 1 snippet dihapus, koleksi API berubah');
  assert.equal(summary([], true), 'koleksi API berubah');
  const c = {
    teamId: 't',
    teamName: 'Infra',
    fromAdmin: false,
    apiChanged: false,
    fingerprint: 'x',
    items: [
      { kind: 'host', recordId: '1', label: 'a', change: 'updated' },
      { kind: 'sshkey', recordId: '2', label: 'k', change: 'added' },
    ],
  };
  assert.equal(teamSummaryText(c), '1 host berubah, 1 SSH key baru');
  assert.equal(named('Infra'), 'Team Infra');
  assert.equal(named('Tim Infra'), 'Tim Infra');
});

test('sinkron team: hanya pencabutan, usulan, dan anggota baru yang diberitahukan', () => {
  const r = { localChanged: true, newProposals: 0, membersActivated: 0, warnings: [], revokedTeams: [] };
  assert.equal(notice(r), null, 'pembaruan aset tidak memunculkan notifikasi');
  assert.match(notice({ ...r, newProposals: 2 }), /2 usulan baru/);
  assert.match(notice({ ...r, revokedTeams: ['Tim A'] }), /Tim A/);
});

test('sinkron team: tanya dulu menahan pembaruan, Nanti, lalu Sinkronkan menerapkan', async () => {
  const s = await import('../src/lib/teamSync.ts');
  const { get } = await import('svelte/store');
  const perubahan = [
    {
      teamId: 't1',
      teamName: 'Infra',
      fromAdmin: false,
      apiChanged: false,
      fingerprint: 'f1',
      items: [{ kind: 'host', recordId: 'h1', label: 'web', change: 'updated' }],
    },
  ];
  const report = { localChanged: false, newProposals: 0, membersActivated: 0, warnings: [], revokedTeams: [] };
  const calls = [];
  const runner = async apply => {
    calls.push(apply);
    return { report: { ...report, localChanged: apply }, applied: apply, changes: perubahan, failedTeams: [] };
  };
  assert.equal(get(s.teamSync).minutes, 0, 'bawaan Mati (tanya dulu)');
  await s.runTeamSync(runner);
  assert.deepEqual(calls, [false], 'Mati: hanya dicek');
  assert.equal(get(s.teamSync).pending.length, 1);
  assert.equal(s.hasPendingUpdate('h1'), true);
  assert.equal(barItems(get(s.teamSync).pending, get(s.teamSync).snoozed).length, 1);
  s.teamLater();
  assert.equal(barItems(get(s.teamSync).pending, get(s.teamSync).snoozed).length, 0, 'Nanti menyembunyikan bilah');
  await s.runTeamSync(runner);
  assert.equal(barItems(get(s.teamSync).pending, get(s.teamSync).snoozed).length, 0, 'pembaruan sama tetap disembunyikan');
  await s.teamApplyPending(undefined, runner);
  const st = get(s.teamSync);
  assert.deepEqual(calls, [false, false, true]);
  assert.equal(st.pending.length, 0);
  assert.equal(st.unseen, true, 'tanda di menu Team');
  assert.equal(st.recent.changes.length, 1);
  s.teamSeen();
  assert.equal(get(s.teamSync).unseen, false);
  s.setTeamSyncMinutes(15);
  await s.runTeamSync(runner);
  assert.equal(calls.at(-1), true, 'otomatis: langsung diterapkan');
  s.setTeamSyncMinutes(0);
  let lepas;
  const terlambat = s.runTeamSync(async apply => {
    await new Promise(r => (lepas = r));
    return runner(apply);
  });
  await new Promise(r => setTimeout(r, 5));
  s.resetTeamSync();
  lepas();
  await terlambat;
  assert.equal(get(s.teamSync).pending.length, 0, 'hasil yang datang setelah vault dikunci diabaikan');
  s.setTeamSyncMinutes(15);
  assert.equal(get(s.teamSync).recent, null);
  assert.equal(get(s.teamSync).minutes, 15, 'pengaturan tetap setelah vault dikunci');
});

test('sinkron team: perubahan sendiri dikirim tanpa menunggu periode, dan diulang bila gagal', async () => {
  const s = await import('../src/lib/teamSync.ts');
  s.resetTeamSync();
  s.setTeamSyncMinutes(0);
  const report = { localChanged: false, newProposals: 0, membersActivated: 0, warnings: [], revokedTeams: [] };
  let gagal = false;
  let localChanged = false;
  const calls = [];
  const after = [];
  s.setTeamRunner(
    async apply => {
      calls.push(apply);
      if (gagal) throw { code: 'network' };
      return { report: { ...report, localChanged }, applied: apply, changes: [], failedTeams: [] };
    },
    (r, changed) => void after.push([r !== null, changed])
  );
  let muat = 0;
  const lepas = s.onTeamData(() => muat++);
  await s.syncTeamsNow();
  assert.equal(s.teamSyncWanted(), false, 'baru saja dicek');
  s.markTeamDirty(5);
  s.markTeamDirty(5);
  assert.equal(s.teamSyncWanted(), true);
  await new Promise(r => setTimeout(r, 40));
  assert.deepEqual(calls, [false, false], 'simpanan beruntun digabung, dan mode Mati tidak menerapkan pembaruan');
  assert.equal(s.teamSyncWanted(), false);
  assert.equal(muat, 0, 'data tidak berubah: halaman tidak dimuat ulang');
  gagal = true;
  s.markTeamDirty(60_000);
  await assert.rejects(s.syncTeamsNow());
  await assert.rejects(s.syncTeamsNow());
  assert.equal(s.teamSyncWanted(), true, 'belum terkirim: dicoba lagi');
  assert.equal(muat, 1, 'gagal: dimuat ulang sekali per rangkaian kegagalan');
  gagal = false;
  await s.syncTeamsNow();
  assert.equal(s.teamSyncWanted(), false);
  assert.equal(muat, 2, 'berhasil setelah gagal: sebagian team mungkin sudah masuk sebelumnya');
  localChanged = true;
  await s.syncTeamsNow();
  assert.equal(muat, 3);
  assert.deepEqual(after.at(-1), [true, true]);
  lepas();
  s.markTeamDirty(60_000);
  s.resetTeamSync();
  s.setTeamRunner(null);
});

test('sinkron team: tombol sync melaporkan galat, kecuali akun belum terhubung', async () => {
  const s = await import('../src/lib/teamSync.ts');
  s.resetTeamSync();
  let galat = { code: 'not_connected' };
  s.setTeamRunner(async () => Promise.reject(galat));
  assert.equal(await s.syncTeamsManual(), null);
  galat = { code: 'network' };
  assert.equal(await s.syncTeamsManual(), galat);
  s.setTeamRunner(null);
  s.resetTeamSync();
});

test('sinkron team: Sinkronkan untuk satu team tidak menerapkan team lain', async () => {
  const s = await import('../src/lib/teamSync.ts');
  const { get } = await import('svelte/store');
  s.resetTeamSync();
  s.setTeamSyncMinutes(0);
  const isi = id => ({
    teamId: id,
    teamName: id,
    fromAdmin: false,
    apiChanged: false,
    fingerprint: `f-${id}`,
    items: [{ kind: 'host', recordId: `h-${id}`, label: id, change: 'updated' }],
  });
  const report = { localChanged: false, newProposals: 0, membersActivated: 0, warnings: [], revokedTeams: [] };
  const calls = [];
  let isiAda = ['a', 'b'];
  let gagal = [];
  s.setTeamRunner(async (apply, only) => {
    calls.push([apply, only]);
    return { report, applied: apply && !only, changes: isiAda.map(isi), failedTeams: gagal };
  });
  await s.syncTeamsNow();
  assert.deepEqual(s.pendingTeams('h-a'), ['a']);
  s.teamLater();
  await s.teamApplyPending(['a']);
  assert.deepEqual(calls.at(-1), [true, ['a']]);
  const st = get(s.teamSync);
  assert.deepEqual(st.pending.map(c => c.teamId), ['b']);
  assert.deepEqual(st.recent.changes.map(c => c.teamId), ['a']);
  assert.deepEqual(st.snoozed, { b: 'f-b' }, "'Nanti' team lain tetap berlaku");
  // Team b gagal sebelum datanya terbaca: yang tadinya menunggu tetap menunggu, termasuk "Nanti"-nya
  isiAda = ['a'];
  gagal = ['b'];
  await s.teamApplyPending(['a']);
  assert.deepEqual(get(s.teamSync).pending.map(c => c.teamId), ['b']);
  assert.deepEqual(get(s.teamSync).snoozed, { b: 'f-b' });
  // Sudah digabung, hanya unggahannya yang gagal: tidak lagi menunggu
  isiAda = ['a', 'b'];
  await s.teamApplyPending(['b']);
  assert.deepEqual(get(s.teamSync).pending.map(c => c.teamId), ['a']);
  gagal = [];
  s.setTeamSyncMinutes(15);
  await s.teamApplyPending(['a']);
  assert.deepEqual(calls.at(-1), [true, undefined], 'otomatis: semua team diterapkan');
  assert.equal(get(s.teamSync).pending.length, 0);
  s.setTeamSyncMinutes(0);
  s.setTeamRunner(null);
  s.resetTeamSync();
});

test('sinkron team: perubahan sendiri yang gagal terkirim diulang, dan pesannya jujur', async () => {
  const s = await import('../src/lib/teamSync.ts');
  s.resetTeamSync();
  s.setTeamSyncMinutes(0);
  let gagal = false;
  let warnings = [];
  let failedTeams = [];
  const report = { localChanged: false, newProposals: 0, membersActivated: 0, revokedTeams: [] };
  s.setTeamRunner(async apply => {
    if (gagal) throw { code: 'network' };
    return { report: { ...report, warnings }, applied: apply, changes: [], failedTeams };
  });
  assert.equal(await s.sendTeamChanges('a'), true);
  assert.equal(s.teamSyncWanted(), false);
  gagal = true;
  assert.equal(await s.sendTeamChanges('a'), false);
  assert.equal(s.teamSyncWanted(), true, 'dicoba lagi pada detak berikutnya');
  gagal = false;
  await s.syncTeamsNow();
  assert.equal(s.teamSyncWanted(), false);
  // Sebagian team gagal: galat sungguhan diulang segera, share yang belum ditemukan menunggu jadwal biasa
  failedTeams = ['a'];
  warnings = ['Team Infra: jaringan putus'];
  assert.equal(await s.sendTeamChanges('b'), true, 'team tujuannya berhasil');
  assert.equal(await s.sendTeamChanges('a'), false);
  assert.equal(s.teamSyncWanted(), true);
  assert.match(String((await s.syncTeamsManual())?.message), /jaringan putus/);
  const nama = [{ id: 'a', name: 'Infra' }];
  const hasil = await s.syncTeamsNow();
  assert.equal(teamFailure(hasil, nama), 'Sinkron gagal: Team Infra: jaringan putus');
  assert.equal(teamFailure(hasil, nama, ['b']), null);
  warnings = [];
  failedTeams = [];
  await s.syncTeamsNow();
  failedTeams = ['a'];
  warnings = ["Folder team 'Infra' tidak ditemukan di share masuk"];
  assert.equal(await s.sendTeamChanges('a'), false);
  assert.equal(s.teamSyncWanted(), false, 'hitungan menuju pencabutan tidak dipercepat');
  failedTeams = ['a', 'b'];
  warnings = ['Team Lain: jaringan putus', "Folder team 'Infra' tidak ditemukan di share masuk"];
  assert.equal(await s.sendTeamChanges('b'), false);
  assert.equal(s.teamSyncWanted(), false, 'juga bila team lain gagal pada putaran yang sama');
  warnings = ["Folder team 'Infra' tidak ditemukan di share masuk"];
  assert.equal(await s.syncTeamsManual(), null);
  assert.equal(sentText('1 host ditambahkan dan disinkronkan.', true), '1 host ditambahkan dan disinkronkan.');
  assert.equal(
    sentText('1 host ditambahkan dan disinkronkan.', false),
    '1 host ditambahkan. Belum terkirim ke team; dicoba lagi otomatis.'
  );
  s.setTeamRunner(null);
  s.resetTeamSync();
});
