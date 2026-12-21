// Antrean cek update paket (murni, teruji; padanan Core/HostUpdatePlan.cs Windows): satu entri per server fisik —
// salinan identik di beberapa team dicek sekali dan hasilnya dipakai semua salinan — dan server bukan Linux/Unix
// dilewati tanpa login.
import type { ServerUpdateInfo } from './types';

/** Kelompok salinan: `primaryId` = kartu yang tampil, `copyIds` = semua salinan (termasuk kartu utama). */
export interface PlanGroup {
  primaryId: string;
  label: string;
  os?: string | null;
  copyIds: string[];
}

/** Satu langkah antrean. `skip` berisi alasan bila server tidak perlu dihubungi. */
export interface PlanItem {
  primaryId: string;
  label: string;
  ids: string[];
  skip: string | null;
}

/** Sama dengan `NON_POSIX_OS` di core (`ai/policy.rs`): OS yang tidak memakai shell POSIX. */
const NON_POSIX_OS =
  /\b(windows|mikrotik|routeros|cisco|ios[ -]?x[er]|nx-?os|junos|fortios|fortigate|pan-?os|vrp|comware|arubaos)\b/i;

/** True bila OS host jelas bukan Linux/Unix. OS kosong/tidak diketahui = tetap dicek. */
export function unsupportedOs(os?: string | null): boolean {
  const o = (os ?? '').trim();
  return o.length > 0 && NON_POSIX_OS.test(o);
}

export const SKIP_NON_POSIX = 'Dilewati: server bukan Linux/Unix, cek update paket tidak didukung';

/** Susun antrean dari kelompok (urutan kartu yang tampil) dan id yang diminta (id kartu atau id salinan mana pun). */
export function buildPlan(groups: PlanGroup[], wanted: Iterable<string>): PlanItem[] {
  const want = new Set(wanted);
  const seen = new Set<string>();
  const list: PlanItem[] = [];
  for (const g of groups) {
    const ids = g.copyIds.length > 0 ? g.copyIds : [g.primaryId];
    if (!ids.some(id => want.has(id)) || seen.has(g.primaryId)) continue;
    seen.add(g.primaryId);
    list.push({
      primaryId: g.primaryId,
      label: g.label.trim() || '(tanpa label)',
      ids,
      skip: unsupportedOs(g.os) ? SKIP_NON_POSIX : null,
    });
  }
  return list;
}

// ---------------------------------------------------------------- badge kartu

export type UpdateState = 'queued' | 'checking' | 'done' | 'failed' | 'skipped';

export interface UpdateResult {
  state: UpdateState;
  info?: ServerUpdateInfo;
  error?: string;
  /** Waktu (ms epoch). */
  at: number;
}

export type BadgeTone = 'neutral' | 'accent' | 'success' | 'warning' | 'danger';

export interface UpdateBadge {
  text: string;
  tone: BadgeTone;
  tip: string;
  spinner?: boolean;
}

function ago(ms: number, now: number): string {
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 60) return 'baru saja';
  if (s < 3600) return `${Math.floor(s / 60)} menit lalu`;
  if (s < 86400) return `${Math.floor(s / 3600)} jam lalu`;
  return `${Math.floor(s / 86400)} hari lalu`;
}

function ageText(secs: number): string {
  if (secs < 3600) return `${Math.max(1, Math.floor(secs / 60))} menit`;
  if (secs < 86400) return `${Math.floor(secs / 3600)} jam`;
  return `${Math.floor(secs / 86400)} hari`;
}

function refreshHint(manager: string): string {
  switch (manager) {
    case 'apt':
      return 'sudo apt update';
    case 'dnf':
    case 'yum':
      return `sudo ${manager} makecache`;
    case 'zypper':
      return 'sudo zypper refresh';
    case 'pacman':
      return 'sudo pacman -Sy';
    case 'apk':
      return 'sudo apk update';
    default:
      return `perintah segarkan repo ${manager}`;
  }
}

/** Badge kartu host untuk hasil cek update (padanan `UpdateBadge` di HostsPage.cs Windows). */
export function updateBadge(r: UpdateResult | undefined, now = Date.now()): UpdateBadge | null {
  if (!r) return null;
  if (r.state === 'queued')
    return { text: 'Menunggu', tone: 'neutral', tip: 'Antre cek update paket — server dicek satu per satu' };
  if (r.state === 'checking')
    return {
      text: 'Sedang dicek…',
      tone: 'accent',
      spinner: true,
      tip: 'GoShell sedang login ke server ini untuk membaca daftar paket (tanpa sudo)',
    };
  if (r.state === 'skipped') return { text: 'Dilewati', tone: 'neutral', tip: r.error || 'Dilewati' };
  if (r.state === 'failed')
    return {
      text: 'Cek gagal',
      tone: 'neutral',
      tip: `${r.error || 'Gagal memeriksa pembaruan'}\n\nDicek ${ago(r.at, now)}`,
    };
  const info = r.info;
  if (!info) return null;
  const footer =
    `\n\nDicek ${ago(r.at, now)}` +
    (info.cache_age_secs != null
      ? info.cache_age_secs === 0
        ? ' · daftar paket baru diambil dari repo'
        : ` · data paket dari ${ageText(info.cache_age_secs)} lalu`
      : '');
  if (!info.manager)
    return {
      text: 'Tidak didukung',
      tone: 'neutral',
      tip:
        'Manajer paket server ini belum didukung untuk cek update.\nDidukung: apt, dnf, yum, zypper, pacman, apk, xbps, pkg (FreeBSD).' +
        footer,
    };
  if (info.error && info.total === 0)
    return { text: 'Cek gagal', tone: 'neutral', tip: `${info.manager} gagal membaca daftar pembaruan:\n${info.error}${footer}` };
  const staleNote = info.stale
    ? `\n⚠ Data paket di server sudah lama atau tidak ada; perbarui dulu dengan sudo (${refreshHint(info.manager)}) agar hasil akurat.`
    : '';
  if (info.total === 0 && !info.reboot_required) {
    if (info.stale)
      return {
        text: '? Data lama',
        tone: 'warning',
        tip: `Tidak ada update di data paket (${info.manager}), tetapi data itu belum tentu terbaru.${staleNote}${footer}`,
      };
    return { text: '✓ Terbaru', tone: 'success', tip: `Semua paket (${info.manager}) sudah terbaru${footer}` };
  }
  const tone: BadgeTone = info.security > 0 || info.reboot_required ? 'danger' : 'warning';
  let text =
    info.total > 0
      ? info.security > 0
        ? `↑ ${info.total} (${info.security} sec)`
        : `↑ ${info.total} update`
      : '↻ Perlu reboot';
  if (info.total > 0 && info.reboot_required) text += ' · ↻';
  if (info.stale) text += ' ?';
  const pkgs = info.packages.slice(0, 20);
  const tip =
    `${info.total} paket perlu diperbarui (${info.manager})` +
    (info.security > 0 ? ` — ${info.security} keamanan` : '') +
    (info.reboot_required ? '\n⚠ Server perlu reboot (kernel/pustaka inti sudah diperbarui)' : '') +
    staleNote +
    (pkgs.length > 0 ? `\n\n${pkgs.join('\n')}${info.total > 20 ? `\n… dan ${info.total - 20} lainnya` : ''}` : '') +
    footer;
  return { text, tone, tip };
}
