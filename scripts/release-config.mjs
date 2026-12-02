import { resolve, dirname, sep, isAbsolute } from 'node:path';

export function validateReleaseConfig(input = {}) {
  const result = {
    releasePrivateKeyPath: String(input.releasePrivateKeyPath || ''),
    artifactBaseUrl: String(input.artifactBaseUrl || ''),
  };
  if (result.artifactBaseUrl) {
    const u = new URL(result.artifactBaseUrl);
    if (u.protocol !== 'https:' || u.username || u.password || u.hash) {
      throw Error('artifactBaseUrl harus HTTPS tanpa kredensial atau fragment');
    }
  }
  if (result.releasePrivateKeyPath && !isAbsolute(result.releasePrivateKeyPath)) {
    throw Error('Lokasi kunci privat rilis harus absolut');
  }
  return result;
}

export function assertNewSigningKey(path, project) {
  const selected = resolve(path).toLowerCase();
  for (const name of ['goshell', 'goshell-android', 'goshell-windows-chatgpt', 'djie-shell']) {
    const old = resolve(dirname(project), name).toLowerCase();
    if (selected === old || selected.startsWith(old + sep)) {
      throw Error('Kunci penandatanganan proyek lain tidak boleh digunakan');
    }
  }
}
