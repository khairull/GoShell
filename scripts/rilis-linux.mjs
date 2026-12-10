#!/usr/bin/env node
// Tanda tangani rilis GoShell Linux (tindakan L9, docs/SARAN-PRIORITAS-RANCANGAN.md §3.4).
//
// Dari paket .deb yang sudah dibangun (scripts/wsl-build-deb.sh) dibuat, di folder yang sama:
//   SHA256SUMS-linux.txt       checksum paket (format sha256sum)
//   SHA256SUMS-linux.txt.sig   tanda tangan SSH atas berkas di atas (untuk pemeriksaan manual)
//   latest-linux.json          envelope {"manifest","signature"} yang dibaca updater aplikasi (src-tauri/src/updater.rs)
// Keduanya ditandatangani dengan kunci rilis Ed25519 yang sama dan namespace `goshell-release`, yaitu pemeriksaan
// yang sama dengan core (`verify_release_signature`). Setelah ditulis, kedua tanda tangan diverifikasi ulang
// dengan `ssh-keygen -Y verify` memakai `<kunci>.pub`.
//
// Pakai (kunci privat TIDAK pernah disalin ke repo; berkas .pub harus ada di sebelahnya):
//   node scripts/rilis-linux.mjs --key /path/kunci-rilis --base-url https://host/rilis/linux/ [--deb dist-deb/GoShell_0.8.3_amd64.deb] [--notes catatan.txt]
//   node scripts/rilis-linux.mjs --config release-config.json   # hasil "Ekspor konfigurasi rilis" di aplikasi
//   tambahkan --verify-only untuk hanya memeriksa berkas rilis yang sudah ada.
// Pemeriksaan manual oleh pengguna:
//   echo "goshell-release $(cat kunci-rilis.pub)" > allowed_signers
//   ssh-keygen -Y verify -f allowed_signers -I goshell-release -n goshell-release -s SHA256SUMS-linux.txt.sig < SHA256SUMS-linux.txt

import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { assertNewSigningKey, validateReleaseConfig } from './release-config.mjs';
import { signReleaseManifest } from './release-signature.mjs';

export const PRODUCT = 'id.my.elkhair.goshell';
export const NAMESPACE = 'goshell-release';
const MIN_SIZE = 1024;
const MAX_SIZE = 256 * 1024 * 1024;
const MAX_NOTES = 16384;
const PROJECT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

export function defaultSshKeygen() {
  return process.platform === 'win32'
    ? resolve(process.env.SystemRoot || 'C:/Windows', 'System32/OpenSSH/ssh-keygen.exe')
    : 'ssh-keygen';
}

/** Versi dari nama paket `GoShell_<versi>_<arch>.deb`. Hanya rilis stabil (tanpa prerelease) yang diterima updater. */
export function parseDebName(name) {
  const m = /^GoShell_(\d+\.\d+\.\d+)_(amd64|arm64)\.deb$/.exec(name);
  if (!m) throw Error(`Nama paket tidak dikenal: ${name} (harus GoShell_<x.y.z>_<amd64|arm64>.deb)`);
  return { version: m[1], target: `linux-${m[2]}` };
}

export function checkDeb(bytes) {
  if (bytes.length < MIN_SIZE || bytes.length > MAX_SIZE) throw Error('Ukuran paket di luar batas updater');
  if (bytes.subarray(0, 8).toString('latin1') !== '!<arch>\n' || !bytes.subarray(8, 128).includes('debian-binary')) {
    throw Error('Berkas bukan paket .deb yang valid');
  }
}

function verifySignature(sshKeygen, publicKey, message, signature) {
  const dir = mkdtempSync(join(tmpdir(), 'goshell-rilis-verify-'));
  try {
    const allowed = join(dir, 'allowed_signers');
    const sig = join(dir, 'pesan.sig');
    writeFileSync(allowed, `${NAMESPACE} ${publicKey.trim()}\n`);
    writeFileSync(sig, signature);
    const r = spawnSync(sshKeygen, ['-Y', 'verify', '-f', allowed, '-I', NAMESPACE, '-n', NAMESPACE, '-s', sig], {
      input: message,
      encoding: 'utf8',
      windowsHide: true,
    });
    if (r.error) throw r.error;
    if (r.status !== 0) throw Error(`Tanda tangan tidak valid: ${(r.stderr || r.stdout).trim()}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Periksa berkas rilis di `outDir` terhadap paket dan kunci publik. Mengembalikan manifest yang sudah diurai. */
export function verifyRelease({ deb, publicKey, outDir = dirname(deb), sshKeygen = defaultSshKeygen() }) {
  const name = basename(deb);
  const { version, target } = parseDebName(name);
  const bytes = readFileSync(deb);
  checkDeb(bytes);
  const sha256 = createHash('sha256').update(bytes).digest('hex');
  const sums = readFileSync(join(outDir, 'SHA256SUMS-linux.txt'), 'utf8');
  if (sums !== `${sha256}  ${name}\n`) throw Error('SHA256SUMS-linux.txt tidak cocok dengan paket');
  verifySignature(sshKeygen, publicKey, sums, readFileSync(join(outDir, 'SHA256SUMS-linux.txt.sig'), 'utf8'));
  const envelope = JSON.parse(readFileSync(join(outDir, 'latest-linux.json'), 'utf8'));
  if (typeof envelope.manifest !== 'string' || typeof envelope.signature !== 'string') {
    throw Error('latest-linux.json bukan envelope {manifest, signature}');
  }
  verifySignature(sshKeygen, publicKey, envelope.manifest, envelope.signature);
  const m = JSON.parse(envelope.manifest);
  const p = m.platforms?.[target];
  if (m.product !== PRODUCT || m.version !== version || !p || p.sha256 !== sha256 || p.size !== bytes.length) {
    throw Error('Isi manifest tidak cocok dengan paket');
  }
  const u = new URL(p.url);
  if (u.protocol !== 'https:' || basename(u.pathname) !== name) throw Error('URL paket di manifest tidak valid');
  return m;
}

/** Buat dan tandatangani berkas rilis untuk satu paket .deb. */
export function signRelease({ deb, key, baseUrl, notes = '', outDir = dirname(deb), sshKeygen = defaultSshKeygen(), project = PROJECT }) {
  const cfg = validateReleaseConfig({ releasePrivateKeyPath: resolve(key), artifactBaseUrl: baseUrl });
  if (!cfg.releasePrivateKeyPath || !cfg.artifactBaseUrl) throw Error('Kunci rilis dan --base-url wajib diisi');
  if (!cfg.artifactBaseUrl.endsWith('/')) throw Error('--base-url harus diakhiri "/"');
  assertNewSigningKey(cfg.releasePrivateKeyPath, project);
  const pubPath = cfg.releasePrivateKeyPath + '.pub';
  if (!existsSync(pubPath)) throw Error(`Kunci publik ${pubPath} tidak ditemukan`);
  const publicKey = readFileSync(pubPath, 'utf8').trim();
  if (!publicKey.startsWith('ssh-ed25519 ')) throw Error('Kunci rilis harus Ed25519');
  if (notes.length > MAX_NOTES) throw Error('Catatan rilis terlalu panjang');

  const name = basename(deb);
  const { version, target } = parseDebName(name);
  const bytes = readFileSync(deb);
  checkDeb(bytes);
  const sha256 = createHash('sha256').update(bytes).digest('hex');

  const sums = `${sha256}  ${name}\n`;
  const manifest = JSON.stringify({
    product: PRODUCT,
    version,
    notes,
    platforms: { [target]: { url: new URL(name, cfg.artifactBaseUrl).href, sha256, size: bytes.length } },
  });
  const sumsSig = signReleaseManifest(sshKeygen, cfg.releasePrivateKeyPath, sums);
  const manifestSig = signReleaseManifest(sshKeygen, cfg.releasePrivateKeyPath, manifest);
  writeFileSync(join(outDir, 'SHA256SUMS-linux.txt'), sums);
  writeFileSync(join(outDir, 'SHA256SUMS-linux.txt.sig'), sumsSig);
  writeFileSync(join(outDir, 'latest-linux.json'), JSON.stringify({ manifest, signature: manifestSig }, null, 2) + '\n');
  verifyRelease({ deb, publicKey, outDir, sshKeygen });
  return { version, target, sha256, size: bytes.length, publicKey };
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--verify-only') out.verifyOnly = true;
    else if (['--key', '--base-url', '--deb', '--notes', '--config', '--public-key'].includes(a)) out[a.slice(2)] = argv[++i];
    else throw Error(`Argumen tidak dikenal: ${a}`);
  }
  return out;
}

function defaultDeb() {
  const version = JSON.parse(readFileSync(join(PROJECT, 'src-tauri', 'tauri.conf.json'), 'utf8')).version;
  return join(PROJECT, 'dist-deb', `GoShell_${version}_amd64.deb`);
}

function main() {
  const a = parseArgs(process.argv.slice(2));
  if (a.config) {
    const c = JSON.parse(readFileSync(a.config, 'utf8'));
    a.key ??= c.releasePrivateKeyPath;
    a['base-url'] ??= c.artifactBaseUrl;
  }
  const deb = resolve(a.deb || defaultDeb());
  if (a.verifyOnly) {
    const publicKey = readFileSync(a['public-key'] || (a.key && a.key + '.pub'), 'utf8');
    const m = verifyRelease({ deb, publicKey });
    console.log(`OK: rilis ${m.version} untuk ${basename(deb)} bertanda tangan valid.`);
    return;
  }
  const notes = a.notes ? readFileSync(a.notes, 'utf8') : '';
  const r = signRelease({ deb, key: a.key || '', baseUrl: a['base-url'] || '', notes });
  console.log(`Rilis ${r.version} (${r.target}) ditandatangani dan diverifikasi.`);
  console.log(`  sha256 ${r.sha256}  ukuran ${r.size} byte`);
  console.log(`  kunci  ${r.publicKey.split(' ').slice(0, 2).join(' ')}`);
  console.log(`  berkas ${dirname(deb)}: SHA256SUMS-linux.txt(.sig), latest-linux.json`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (e) {
    console.error(`GAGAL: ${e.message}`);
    process.exit(1);
  }
}
