import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { defaultSshKeygen, parseDebName, signRelease, verifyRelease } from '../scripts/rilis-linux.mjs';

function fakeDeb(size = 4096) {
  const b = Buffer.alloc(size, 0x20);
  b.write('!<arch>\n', 0, 'latin1');
  b.write('debian-binary', 8, 'latin1');
  return b;
}

test('nama paket rilis: hanya GoShell_<x.y.z>_<arch>.deb stabil', () => {
  assert.deepEqual(parseDebName('GoShell_0.8.3_amd64.deb'), { version: '0.8.3', target: 'linux-amd64' });
  assert.deepEqual(parseDebName('GoShell_1.0.0_arm64.deb'), { version: '1.0.0', target: 'linux-arm64' });
  for (const n of ['GoShell_0.8.3-rc1_amd64.deb', 'goshell_0.8.3_amd64.deb', 'GoShell_0.8_amd64.deb', 'GoShell_0.8.3_amd64.deb.exe']) {
    assert.throws(() => parseDebName(n), n);
  }
});

test('rilis Linux: SHA256SUMS + manifest updater ditandatangani dan perubahan apa pun ditolak', () => {
  const ssh = defaultSshKeygen();
  const dir = mkdtempSync(join(tmpdir(), 'goshell-rilis-'));
  try {
    const key = join(dir, 'kunci-rilis-uji');
    const g = spawnSync(ssh, ['-q', '-t', 'ed25519', '-N', '', '-C', 'uji', '-f', key], { encoding: 'utf8', windowsHide: true });
    assert.equal(g.status, 0, g.stderr);
    const deb = join(dir, 'GoShell_0.8.3_amd64.deb');
    const bytes = fakeDeb();
    writeFileSync(deb, bytes);
    const project = resolve('/kerja/shell/goshell-linux');

    // Alamat tidak aman / tanpa garis miring akhir / kunci proyek lain ditolak
    assert.throws(() => signRelease({ deb, key, baseUrl: 'http://contoh.test/rilis/', project }));
    assert.throws(() => signRelease({ deb, key, baseUrl: 'https://contoh.test/rilis', project }));
    assert.throws(() =>
      signRelease({ deb, key: resolve('/kerja/shell/goshell/kunci'), baseUrl: 'https://contoh.test/rilis/', project })
    );

    const r = signRelease({ deb, key, baseUrl: 'https://contoh.test/rilis/linux/', notes: 'Catatan uji', project });
    const sha = createHash('sha256').update(bytes).digest('hex');
    assert.equal(r.sha256, sha);
    assert.equal(readFileSync(join(dir, 'SHA256SUMS-linux.txt'), 'utf8'), `${sha}  GoShell_0.8.3_amd64.deb\n`);

    // Format envelope sama dengan yang dibaca updater (src-tauri/src/updater.rs: verify_manifest)
    const env = JSON.parse(readFileSync(join(dir, 'latest-linux.json'), 'utf8'));
    const m = JSON.parse(env.manifest);
    assert.equal(m.product, 'id.my.elkhair.goshell');
    assert.equal(m.version, '0.8.3');
    assert.equal(m.notes, 'Catatan uji');
    assert.deepEqual(m.platforms['linux-amd64'], {
      url: 'https://contoh.test/rilis/linux/GoShell_0.8.3_amd64.deb',
      sha256: sha,
      size: bytes.length,
    });
    assert.match(env.signature, /^-----BEGIN SSH SIGNATURE-----/);

    const publicKey = readFileSync(key + '.pub', 'utf8');
    assert.equal(verifyRelease({ deb, publicKey }).version, '0.8.3');

    // Kunci lain → ditolak
    const other = join(dir, 'kunci-lain');
    spawnSync(ssh, ['-q', '-t', 'ed25519', '-N', '', '-f', other], { windowsHide: true });
    assert.throws(() => verifyRelease({ deb, publicKey: readFileSync(other + '.pub', 'utf8') }));

    // Manifest diubah (versi dinaikkan) → tanda tangan tidak cocok
    const tampered = { ...env, manifest: env.manifest.replace('"0.8.3"', '"9.9.9"') };
    writeFileSync(join(dir, 'latest-linux.json'), JSON.stringify(tampered));
    assert.throws(() => verifyRelease({ deb, publicKey }), /Tanda tangan tidak valid/);
    writeFileSync(join(dir, 'latest-linux.json'), JSON.stringify(env));

    // Paket diubah setelah ditandatangani → checksum tidak cocok
    bytes[2000] ^= 1;
    writeFileSync(deb, bytes);
    assert.throws(() => verifyRelease({ deb, publicKey }), /SHA256SUMS/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
