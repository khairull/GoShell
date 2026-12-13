import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { defaultSshKeygen } from '../scripts/rilis-linux.mjs';
import { appArchiveName, parseDmgName, signRelease, verifyRelease } from '../scripts/rilis-macos.mjs';

function fakeDmg(size = 8192) {
  const b = Buffer.alloc(size, 0x20);
  b.write('koly', size - 512, 'latin1');
  return b;
}

function fakeAppArchive(size = 4096) {
  const b = Buffer.alloc(size, 0x20);
  b[0] = 0x1f;
  b[1] = 0x8b;
  return b;
}

test('nama installer macOS: hanya GoShell_<x.y.z>_universal.dmg stabil', () => {
  assert.deepEqual(parseDmgName('GoShell_0.9.0_universal.dmg'), { version: '0.9.0' });
  assert.equal(appArchiveName('0.9.0'), 'GoShell_0.9.0_universal.app.tar.gz');
  for (const n of ['GoShell_0.9.0-rc1_universal.dmg', 'GoShell_0.9.0_aarch64.dmg', 'goshell_0.9.0_universal.dmg', 'GoShell_0.9_universal.dmg']) {
    assert.throws(() => parseDmgName(n), n);
  }
});

test('rilis macOS: manifest macos-universal menunjuk paket .app.tar.gz dan perubahan ditolak', () => {
  const ssh = defaultSshKeygen();
  const dir = mkdtempSync(join(tmpdir(), 'goshell-rilis-mac-'));
  try {
    const key = join(dir, 'kunci-rilis-uji');
    const g = spawnSync(ssh, ['-q', '-t', 'ed25519', '-N', '', '-C', 'uji', '-f', key], { encoding: 'utf8', windowsHide: true });
    assert.equal(g.status, 0, g.stderr);
    const dmg = join(dir, 'GoShell_0.9.0_universal.dmg');
    const app = join(dir, 'GoShell_0.9.0_universal.app.tar.gz');
    const dmgBytes = fakeDmg();
    const appBytes = fakeAppArchive();
    writeFileSync(dmg, dmgBytes);
    writeFileSync(app, appBytes);
    const project = resolve('/kerja/shell/goshell-macos');

    assert.throws(() => signRelease({ dmg, key, baseUrl: 'http://contoh.test/mac/', project }));
    const r = signRelease({ dmg, key, baseUrl: 'https://contoh.test/mac/', notes: 'Catatan uji', project });
    const sha = (b) => createHash('sha256').update(b).digest('hex');
    assert.equal(r.sha256, sha(appBytes));
    assert.equal(
      readFileSync(join(dir, 'SHA256SUMS-macos.txt'), 'utf8'),
      `${sha(dmgBytes)}  GoShell_0.9.0_universal.dmg\n${sha(appBytes)}  GoShell_0.9.0_universal.app.tar.gz\n`
    );
    const env = JSON.parse(readFileSync(join(dir, 'latest-macos.json'), 'utf8'));
    const m = JSON.parse(env.manifest);
    assert.equal(m.product, 'id.my.elkhair.goshell');
    assert.deepEqual(m.platforms['macos-universal'], {
      url: 'https://contoh.test/mac/GoShell_0.9.0_universal.app.tar.gz',
      sha256: sha(appBytes),
      size: appBytes.length,
    });
    const publicKey = readFileSync(key + '.pub', 'utf8');
    assert.equal(verifyRelease({ dmg, publicKey }).version, '0.9.0');
    const html = readFileSync(join(dir, 'index.html'), 'utf8');
    assert.match(html, /GoShell_0\.9\.0_universal\.dmg/);
    assert.ok(!html.includes('{{'));

    // Paket pembaruan diganti sesudah ditandatangani → ditolak
    const tampered = Buffer.from(appBytes);
    tampered[100] ^= 1;
    writeFileSync(app, tampered);
    assert.throws(() => verifyRelease({ dmg, publicKey }));
    // Bukan gzip / bukan dmg → ditolak sebelum ditandatangani
    writeFileSync(app, Buffer.alloc(4096, 0x20));
    assert.throws(() => signRelease({ dmg, key, baseUrl: 'https://contoh.test/mac/', project }));
    writeFileSync(app, appBytes);
    writeFileSync(dmg, Buffer.alloc(8192, 0x20));
    assert.throws(() => signRelease({ dmg, key, baseUrl: 'https://contoh.test/mac/', project }));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
