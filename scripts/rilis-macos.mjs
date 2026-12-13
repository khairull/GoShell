#!/usr/bin/env node
// Tanda tangani rilis GoShell macOS (padanan scripts/rilis-linux.mjs; docs/RENCANA-MACOS.md Fase 3).
//
// Masukan (dibuat di Mac oleh scripts/mac-build.sh, lalu disalin ke folder rilis):
//   GoShell_<x.y.z>_universal.dmg         installer untuk pemasangan pertama
//   GoShell_<x.y.z>_universal.app.tar.gz  GoShell.app terkompresi, paket yang dipasang updater
// Keluaran, di folder yang sama:
//   SHA256SUMS-macos.txt(.sig)  checksum kedua berkas + tanda tangan SSH (pemeriksaan manual)
//   latest-macos.json           envelope {"manifest","signature"} untuk updater (platform `macos-universal`)
//   index.html, .htaccess       halaman unduhan dari scripts/landing-macos.html
// Kunci dan namespace sama dengan rilis Linux (`goshell-release`), sehingga `release-public-key.pub` yang tertanam di
// aplikasi memverifikasi keduanya.
//
// Pakai:
//   node scripts/rilis-macos.mjs --key /path/kunci-rilis --base-url https://host/mac/ --dmg dist-mac/GoShell_0.9.0_universal.dmg [--notes catatan.txt]
//   node scripts/rilis-macos.mjs --config release-config.json --dmg …
//   tambahkan --verify-only atau --landing-only (cukup --public-key) seperti rilis Linux.

import { createHash } from 'node:crypto';
import { existsSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { assertNewSigningKey, validateReleaseConfig } from './release-config.mjs';
import { signReleaseManifest } from './release-signature.mjs';
import { HTACCESS, PRODUCT, defaultSshKeygen, formatSize, keyFingerprint, renderLanding, verifySignature } from './rilis-linux.mjs';

const MIN_SIZE = 1024;
const MAX_SIZE = 256 * 1024 * 1024;
const MAX_NOTES = 16384;
const PROJECT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const TARGET = 'macos-universal';
export const LANDING_TEMPLATE = join(PROJECT, 'scripts', 'landing-macos.html');

/** Versi dari `GoShell_<versi>_universal.dmg`. Hanya rilis stabil. */
export function parseDmgName(name) {
  const m = /^GoShell_(\d+\.\d+\.\d+)_universal\.dmg$/.exec(name);
  if (!m) throw Error(`Nama installer tidak dikenal: ${name} (harus GoShell_<x.y.z>_universal.dmg)`);
  return { version: m[1] };
}

/** Nama paket pembaruan pasangan installer. */
export function appArchiveName(version) {
  return `GoShell_${version}_universal.app.tar.gz`;
}

function checkSize(bytes, what) {
  if (bytes.length < MIN_SIZE || bytes.length > MAX_SIZE) throw Error(`Ukuran ${what} di luar batas updater`);
}

/** Image disk UDIF diakhiri blok `koly` 512 byte. */
export function checkDmg(bytes) {
  checkSize(bytes, 'installer');
  if (bytes.subarray(bytes.length - 512, bytes.length - 508).toString('latin1') !== 'koly') {
    throw Error('Berkas bukan image disk .dmg (UDIF) yang valid');
  }
}

/** Paket pembaruan = arsip gzip (sama dengan pemeriksaan `native_installer` di updater.rs). */
export function checkAppArchive(bytes) {
  checkSize(bytes, 'paket pembaruan');
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) throw Error('Paket pembaruan bukan arsip .tar.gz');
}

function files(dmg) {
  const dir = dirname(dmg);
  const dmgName = basename(dmg);
  const { version } = parseDmgName(dmgName);
  const appName = appArchiveName(version);
  const app = join(dir, appName);
  if (!existsSync(app)) throw Error(`Paket pembaruan ${appName} tidak ditemukan di samping installer`);
  const dmgBytes = readFileSync(dmg);
  const appBytes = readFileSync(app);
  checkDmg(dmgBytes);
  checkAppArchive(appBytes);
  const sha = (b) => createHash('sha256').update(b).digest('hex');
  return { dir, version, dmgName, appName, dmgBytes, appBytes, dmgSha: sha(dmgBytes), appSha: sha(appBytes) };
}

function sumsText(f) {
  return `${f.dmgSha}  ${f.dmgName}\n${f.appSha}  ${f.appName}\n`;
}

/** Periksa berkas rilis di samping installer terhadap kunci publik. Mengembalikan manifest. */
export function verifyRelease({ dmg, publicKey, sshKeygen = defaultSshKeygen() }) {
  const f = files(dmg);
  const sums = readFileSync(join(f.dir, 'SHA256SUMS-macos.txt'), 'utf8');
  if (sums !== sumsText(f)) throw Error('SHA256SUMS-macos.txt tidak cocok dengan paket');
  verifySignature(sshKeygen, publicKey, sums, readFileSync(join(f.dir, 'SHA256SUMS-macos.txt.sig'), 'utf8'));
  const envelope = JSON.parse(readFileSync(join(f.dir, 'latest-macos.json'), 'utf8'));
  if (typeof envelope.manifest !== 'string' || typeof envelope.signature !== 'string') {
    throw Error('latest-macos.json bukan envelope {manifest, signature}');
  }
  verifySignature(sshKeygen, publicKey, envelope.manifest, envelope.signature);
  const m = JSON.parse(envelope.manifest);
  const p = m.platforms?.[TARGET];
  if (m.product !== PRODUCT || m.version !== f.version || !p || p.sha256 !== f.appSha || p.size !== f.appBytes.length) {
    throw Error('Isi manifest tidak cocok dengan paket');
  }
  const u = new URL(p.url);
  if (u.protocol !== 'https:' || basename(u.pathname) !== f.appName) throw Error('URL paket di manifest tidak valid');
  return m;
}

/** Tulis `index.html` dan `.htaccess` folder rilis macOS. */
export function writeLanding({ dmg, publicKey, date = new Date(), template = LANDING_TEMPLATE }) {
  const f = files(dmg);
  const size = (n) => formatSize(statSync(join(f.dir, n)).size);
  const d = date instanceof Date ? date : new Date(date);
  const pad = (n) => String(n).padStart(2, '0');
  const html = renderLanding(readFileSync(template, 'utf8'), {
    VERSION: f.version,
    DMG: f.dmgName,
    DMG_SIZE: formatSize(f.dmgBytes.length),
    APP: f.appName,
    APP_SIZE: formatSize(f.appBytes.length),
    SUMS_SIZE: size('SHA256SUMS-macos.txt'),
    SIG_SIZE: size('SHA256SUMS-macos.txt.sig'),
    JSON_SIZE: size('latest-macos.json'),
    DATE: `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`,
    PUBKEY: publicKey.trim().split(/\s+/).slice(0, 2).join(' '),
    FINGERPRINT: keyFingerprint(publicKey),
  });
  writeFileSync(join(f.dir, 'index.html'), html);
  writeFileSync(join(f.dir, '.htaccess'), HTACCESS);
  return html;
}

/** Buat dan tandatangani berkas rilis macOS. */
export function signRelease({ dmg, key, baseUrl, notes = '', sshKeygen = defaultSshKeygen(), project = PROJECT }) {
  const cfg = validateReleaseConfig({ releasePrivateKeyPath: resolve(key), artifactBaseUrl: baseUrl });
  if (!cfg.releasePrivateKeyPath || !cfg.artifactBaseUrl) throw Error('Kunci rilis dan --base-url wajib diisi');
  if (!cfg.artifactBaseUrl.endsWith('/')) throw Error('--base-url harus diakhiri "/"');
  assertNewSigningKey(cfg.releasePrivateKeyPath, project);
  const pubPath = cfg.releasePrivateKeyPath + '.pub';
  if (!existsSync(pubPath)) throw Error(`Kunci publik ${pubPath} tidak ditemukan`);
  const publicKey = readFileSync(pubPath, 'utf8').trim();
  if (!publicKey.startsWith('ssh-ed25519 ')) throw Error('Kunci rilis harus Ed25519');
  if (notes.length > MAX_NOTES) throw Error('Catatan rilis terlalu panjang');

  const f = files(dmg);
  const sums = sumsText(f);
  const manifest = JSON.stringify({
    product: PRODUCT,
    version: f.version,
    notes,
    platforms: {
      [TARGET]: { url: new URL(f.appName, cfg.artifactBaseUrl).href, sha256: f.appSha, size: f.appBytes.length },
    },
  });
  writeFileSync(join(f.dir, 'SHA256SUMS-macos.txt'), sums);
  writeFileSync(join(f.dir, 'SHA256SUMS-macos.txt.sig'), signReleaseManifest(sshKeygen, cfg.releasePrivateKeyPath, sums));
  const signature = signReleaseManifest(sshKeygen, cfg.releasePrivateKeyPath, manifest);
  writeFileSync(join(f.dir, 'latest-macos.json'), JSON.stringify({ manifest, signature }, null, 2) + '\n');
  verifyRelease({ dmg, publicKey, sshKeygen });
  writeLanding({ dmg, publicKey });
  return { version: f.version, sha256: f.appSha, size: f.appBytes.length, publicKey };
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--verify-only') out.verifyOnly = true;
    else if (a === '--landing-only') out.landingOnly = true;
    else if (['--key', '--base-url', '--dmg', '--notes', '--config', '--public-key'].includes(a)) out[a.slice(2)] = argv[++i];
    else throw Error(`Argumen tidak dikenal: ${a}`);
  }
  return out;
}

function defaultDmg() {
  const version = JSON.parse(readFileSync(join(PROJECT, 'src-tauri', 'tauri.conf.json'), 'utf8')).version;
  return join(PROJECT, 'dist-mac', `GoShell_${version}_universal.dmg`);
}

function main() {
  const a = parseArgs(process.argv.slice(2));
  if (a.config) {
    const c = JSON.parse(readFileSync(a.config, 'utf8'));
    a.key ??= c.releasePrivateKeyPath;
    a['base-url'] ??= c.artifactBaseUrl;
  }
  const dmg = resolve(a.dmg || defaultDmg());
  if (a.landingOnly || a.verifyOnly) {
    const publicKey = readFileSync(a['public-key'] || (a.key && a.key + '.pub'), 'utf8');
    const m = verifyRelease({ dmg, publicKey });
    if (a.landingOnly) {
      writeLanding({ dmg, publicKey });
      console.log(`OK: index.html dan .htaccess ditulis ulang di ${dirname(dmg)}.`);
    } else {
      console.log(`OK: rilis macOS ${m.version} bertanda tangan valid.`);
    }
    return;
  }
  const notes = a.notes ? readFileSync(a.notes, 'utf8') : '';
  const r = signRelease({ dmg, key: a.key || '', baseUrl: a['base-url'] || '', notes });
  console.log(`Rilis macOS ${r.version} (${TARGET}) ditandatangani dan diverifikasi.`);
  console.log(`  paket pembaruan sha256 ${r.sha256}  ukuran ${r.size} byte`);
  console.log(`  kunci  ${r.publicKey.split(' ').slice(0, 2).join(' ')}`);
  console.log(`  berkas ${dirname(dmg)}: SHA256SUMS-macos.txt(.sig), latest-macos.json, index.html, .htaccess`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (e) {
    console.error(`GAGAL: ${e.message}`);
    process.exit(1);
  }
}
