#!/usr/bin/env node
// Tanda tangani rilis GoShell Linux (tindakan L9, docs/SARAN-PRIORITAS-RANCANGAN.md §3.4).
//
// Dari paket .deb yang sudah dibangun (scripts/wsl-build-deb.sh) dibuat, di folder yang sama:
//   SHA256SUMS-linux.txt       checksum paket (format sha256sum)
//   SHA256SUMS-linux.txt.sig   tanda tangan SSH atas berkas di atas (untuk pemeriksaan manual)
//   latest-linux.json          envelope {"manifest","signature"} yang dibaca updater aplikasi (src-tauri/src/updater.rs)
//   index.html                 halaman unduhan folder rilis, dari templat scripts/landing-linux.html (nama paket, ukuran,
//                              tanggal, kunci publik dan sidik jarinya diisi otomatis)
//                              (AppImage ikut ditampilkan bila paket itu dan .sig-nya ada di folder yang sama)
//   .htaccess                  `Options -Indexes` agar Apache tidak menampilkan daftar isi folder
// Keduanya ditandatangani dengan kunci rilis Ed25519 yang sama dan namespace `goshell-release`, yaitu pemeriksaan
// yang sama dengan core (`verify_release_signature`). Setelah ditulis, kedua tanda tangan diverifikasi ulang
// dengan `ssh-keygen -Y verify` memakai `<kunci>.pub`.
//
// Pakai (kunci privat TIDAK pernah disalin ke repo; berkas .pub harus ada di sebelahnya):
//   node scripts/rilis-linux.mjs --key /path/kunci-rilis --base-url https://host/rilis/linux/ [--deb dist-deb/GoShell_0.8.3_amd64.deb] [--notes catatan.txt]
//   node scripts/rilis-linux.mjs --config release-config.json   # hasil "Ekspor konfigurasi rilis" di aplikasi
//   tambahkan --verify-only untuk hanya memeriksa berkas rilis yang sudah ada, atau --landing-only untuk memeriksa lalu
//   menulis ulang index.html dan .htaccess tanpa menandatangani ulang (tidak butuh passphrase; cukup --public-key).
// AppImage (opsional) ditandatangani langsung, terpisah dari berkas .deb di atas, lalu halamannya ditulis ulang:
//   ssh-keygen -Y sign -f /path/kunci-rilis -n goshell-release dist-deb/GoShell_<versi>_amd64.AppImage
//   node scripts/rilis-linux.mjs --landing-only --public-key /path/kunci-rilis.pub
// Pemeriksaan manual oleh pengguna:
//   echo "goshell-release $(cat kunci-rilis.pub)" > allowed_signers
//   ssh-keygen -Y verify -f allowed_signers -I goshell-release -n goshell-release -s SHA256SUMS-linux.txt.sig < SHA256SUMS-linux.txt

import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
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

export const LANDING_TEMPLATE = join(PROJECT, 'scripts', 'landing-linux.html');
export const HTACCESS = '# Jangan tampilkan daftar isi folder; halaman unduhan ada di index.html\nOptions -Indexes\nDirectoryIndex index.html\n';

const escapeHtml = (s) =>
  String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);

/** Ukuran berkas untuk halaman unduhan: `90 B`, `1,2 KB`, `20,5 MB` (desimal koma, basis 1024). */
export function formatSize(n) {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(1).replace('.', ',')} ${units[i]}`;
}

/** Sidik jari kunci publik OpenSSH (`SHA256:<base64 tanpa padding>`), sama dengan keluaran `ssh-keygen -l`. */
export function keyFingerprint(publicKey) {
  const blob = Buffer.from(publicKey.trim().split(/\s+/)[1] || '', 'base64');
  if (blob.length === 0) throw Error('Kunci publik tidak valid');
  return 'SHA256:' + createHash('sha256').update(blob).digest('base64').replace(/=+$/, '');
}

/** Isi templat halaman unduhan. Setiap `{{NAMA}}` harus punya nilai, dan semua nilai di-escape. */
export function renderLanding(template, values) {
  const out = template.replace(/\{\{([A-Z_]+)\}\}/g, (_, k) => {
    if (!(k in values)) throw Error(`Templat halaman unduhan: nilai {{${k}}} tidak ada`);
    return escapeHtml(values[k]);
  });
  if (out.includes('{{')) throw Error('Templat halaman unduhan berisi penanda yang tidak dikenal');
  return out;
}

/** Buang bagian `<!--APPIMAGE-->…<!--/APPIMAGE-->` dari templat, atau hanya penandanya bila AppImage ikut dirilis. */
export function selectAppImage(template, include) {
  return include
    ? template.replace(/<!--\/?APPIMAGE-->\n?/g, '')
    : template.replace(/<!--APPIMAGE-->[\s\S]*?<!--\/APPIMAGE-->\n?/g, '');
}

/** AppImage versi yang sama di `outDir`, bila ada beserta tanda tangannya. Tanda tangan yang salah menggagalkan rilis. */
export function findAppImage({ deb, publicKey, outDir = dirname(deb), sshKeygen = defaultSshKeygen() }) {
  const name = basename(deb).replace(/\.deb$/, '.AppImage');
  const path = join(outDir, name);
  if (!existsSync(path) || !existsSync(`${path}.sig`)) return null;
  const bytes = readFileSync(path);
  if (bytes.length < MIN_SIZE || bytes.subarray(0, 4).toString('latin1') !== '\x7fELF' || bytes.subarray(8, 11).toString('latin1') !== 'AI\x02') {
    throw Error(`${name} bukan AppImage yang valid`);
  }
  verifySignature(sshKeygen, publicKey, bytes, readFileSync(`${path}.sig`, 'utf8'));
  return { name, size: bytes.length, sigSize: statSync(`${path}.sig`).size };
}

/** Tulis `index.html` dan `.htaccess` untuk folder rilis, dari berkas rilis yang sudah ada di `outDir`. */
export function writeLanding({ deb, publicKey, outDir = dirname(deb), date = new Date(), template = LANDING_TEMPLATE }) {
  const name = basename(deb);
  const { version, target } = parseDebName(name);
  const size = (f) => formatSize(statSync(join(outDir, f)).size);
  const d = date instanceof Date ? date : new Date(date);
  const pad = (n) => String(n).padStart(2, '0');
  const app = findAppImage({ deb, publicKey, outDir });
  const html = renderLanding(selectAppImage(readFileSync(template, 'utf8').replace(/\r\n/g, '\n'), !!app), {
    FILES: app ? 6 : 4,
    APPIMAGE: app?.name ?? '',
    APPIMAGE_SIZE: formatSize(app?.size ?? 0),
    APPIMAGE_SIG_SIZE: formatSize(app?.sigSize ?? 0),
    VERSION: version,
    ARCH: target.slice('linux-'.length),
    DEB: name,
    DEB_SIZE: formatSize(statSync(deb).size),
    SUMS_SIZE: size('SHA256SUMS-linux.txt'),
    SIG_SIZE: size('SHA256SUMS-linux.txt.sig'),
    JSON_SIZE: size('latest-linux.json'),
    DATE: `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`,
    PUBKEY: publicKey.trim().split(/\s+/).slice(0, 2).join(' '),
    FINGERPRINT: keyFingerprint(publicKey),
  });
  writeFileSync(join(outDir, 'index.html'), html);
  writeFileSync(join(outDir, '.htaccess'), HTACCESS);
  return html;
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
  writeLanding({ deb, publicKey, outDir });
  return { version, target, sha256, size: bytes.length, publicKey };
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--verify-only') out.verifyOnly = true;
    else if (a === '--landing-only') out.landingOnly = true;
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
  if (a.landingOnly) {
    const publicKey = readFileSync(a['public-key'] || (a.key && a.key + '.pub'), 'utf8');
    verifyRelease({ deb, publicKey });
    writeLanding({ deb, publicKey });
    console.log(`OK: index.html dan .htaccess ditulis ulang di ${dirname(deb)}.`);
    return;
  }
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
  console.log(`  berkas ${dirname(deb)}: SHA256SUMS-linux.txt(.sig), latest-linux.json, index.html, .htaccess`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (e) {
    console.error(`GAGAL: ${e.message}`);
    process.exit(1);
  }
}
