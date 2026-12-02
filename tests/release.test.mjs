import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, writeFile, unlink, rmdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { validateReleaseConfig, assertNewSigningKey } from '../scripts/release-config.mjs';
import { signReleaseManifest } from '../scripts/release-signature.mjs';

test('release settings reject insecure endpoints and accidental secret locations in sibling projects', () => {
  assert.throws(() => validateReleaseConfig({ artifactBaseUrl: 'http://example.org' }));
  assert.throws(() => validateReleaseConfig({ artifactBaseUrl: 'https://user:pw@example.org' }));
  assert.throws(() => validateReleaseConfig({ releasePrivateKeyPath: 'relative/key' }));
  const projectDir = resolve('/work/shell/goshell-linux');
  const siblingKey = resolve('/work/shell/goshell/private-key');
  const freshKey = resolve('/home/publisher/goshell-linux-release-key');
  assert.throws(() => assertNewSigningKey(siblingKey, projectDir));
  assert.doesNotThrow(() => assertNewSigningKey(freshKey, projectDir));
  assert.equal(
    validateReleaseConfig({ artifactBaseUrl: 'https://example.org/releases/' }).artifactBaseUrl,
    'https://example.org/releases/'
  );
});

test('release signatures can be regenerated without prompts and verify the exact manifest', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'goshell-release-sig-'));
  const key = join(dir, 'key');
  const allowed = join(dir, 'allowed');
  const sig = join(dir, 'manifest.sig');
  const ssh =
    process.platform === 'win32'
      ? resolve(process.env.SystemRoot || 'C:/Windows', 'System32/OpenSSH/ssh-keygen.exe')
      : 'ssh-keygen';
  try {
    const generated = spawnSync(ssh, ['-q', '-t', 'ed25519', '-N', '', '-f', key], {
      encoding: 'utf8',
      windowsHide: true,
    });
    assert.equal(generated.status, 0, generated.stderr);
    const manifest = '{"product":"id.my.elkhair.goshell","version":"0.8.2"}\n';
    const one = signReleaseManifest(ssh, key, manifest);
    const two = signReleaseManifest(ssh, key, manifest);
    assert.equal(one, two);
    await writeFile(allowed, 'goshell-test ' + (await readFile(key + '.pub', 'utf8')).trim() + '\n');
    await writeFile(sig, two);
    const args = ['-Y', 'verify', '-f', allowed, '-I', 'goshell-test', '-n', 'goshell-release', '-s', sig];
    const valid = spawnSync(ssh, args, { input: manifest, encoding: 'utf8', windowsHide: true });
    assert.equal(valid.status, 0, valid.stderr);
    const changed = spawnSync(ssh, args, { input: manifest + ' ', encoding: 'utf8', windowsHide: true });
    assert.notEqual(changed.status, 0);
  } finally {
    for (const file of [key, key + '.pub', allowed, sig]) await unlink(file).catch(() => {});
    await rmdir(dir);
  }
});
