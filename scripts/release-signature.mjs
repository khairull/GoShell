import { spawnSync } from 'node:child_process';

export function signReleaseManifest(sshKeygen, key, manifest) {
  const result = spawnSync(sshKeygen, ['-Y', 'sign', '-f', key, '-n', 'goshell-release', '-'], {
    input: manifest,
    encoding: 'utf8',
    stdio: ['pipe', 'pipe', 'inherit'],
    windowsHide: true,
  });
  if (result.error) throw result.error;
  if (result.status !== 0 || !result.stdout.startsWith('-----BEGIN SSH SIGNATURE-----')) {
    throw Error('Tanda tangan manifest gagal');
  }
  return result.stdout;
}
