// Sinkron Team: otomatis menurut periode, atau "tanya dulu" (bawaan). Saat tanya dulu, perubahan aset dari Ketua/Admin
// hanya dicek; data baru berubah setelah pengguna memilih Sinkronkan. Pengiriman perubahan sendiri, usulan, dan
// pencabutan akses tetap berjalan di setiap pengecekan (dikerjakan core `team_sync_run`). Padanan
// Core/AppModel.Team.cs Windows. Pengaturan per perangkat (localStorage), berlaku untuk semua team.
import { get, writable } from 'svelte/store';
import { due, formatSnoozed, normalize, parseSnoozed, canRetrySoon, syncErrors, type TeamAssetChanges, type TeamSyncResult } from './teamSyncPlan.ts';

const KEY = 'goshell-linux-team-sync';

interface Saved {
  minutes: number;
  snoozed: string | null;
}

function load(): Saved {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    return { minutes: normalize(s?.minutes), snoozed: typeof s?.snoozed === 'string' ? s.snoozed : null };
  } catch {
    return { minutes: 0, snoozed: null };
  }
}

function save(s: Saved) {
  try {
    localStorage.setItem(KEY, JSON.stringify(s));
  } catch {
    /* penyimpanan lokal nonaktif: pengaturan berlaku sampai aplikasi ditutup */
  }
}

export interface TeamSyncState {
  /** Menit; 0 = Mati (tanya dulu). */
  minutes: number;
  /** "Nanti" per team: id → sidik jari pembaruan yang dilewati. */
  snoozed: Record<string, string>;
  /** Pembaruan aset yang menunggu persetujuan. */
  pending: TeamAssetChanges[];
  /** Pembaruan yang terakhir masuk (untuk rincian). */
  recent: { at: number; changes: TeamAssetChanges[] } | null;
  /** Ada pembaruan baru masuk yang belum dilihat di halaman Team. */
  unseen: boolean;
  applying: boolean;
  /** Waktu cek terakhir (ms) di sesi vault ini. */
  checked: number | null;
}

const saved = load();
export const teamSync = writable<TeamSyncState>({
  minutes: saved.minutes,
  snoozed: parseSnoozed(saved.snoozed),
  pending: [],
  recent: null,
  unseen: false,
  applying: false,
  checked: null,
});

function persist(s: TeamSyncState) {
  save({ minutes: s.minutes, snoozed: formatSnoozed(s.snoozed) });
}

export function setTeamSyncMinutes(minutes: number) {
  teamSync.update(s => {
    const next = { ...s, minutes: normalize(minutes) };
    persist(next);
    return next;
  });
}

/** "Nanti": sembunyikan bilah sampai ada pembaruan yang lebih baru; tanda di menu Team tetap ada. */
export function teamLater() {
  teamSync.update(s => {
    const next = { ...s, snoozed: Object.fromEntries(s.pending.map(c => [c.teamId, c.fingerprint])) };
    persist(next);
    return next;
  });
}

/** Halaman Team dibuka: tanda "baru masuk" selesai. */
export function teamSeen() {
  teamSync.update(s => (s.unseen ? { ...s, unseen: false } : s));
}

/** Tombol sync ditekan pengguna: team ikut dicek sekarang, dan bilah yang dipilih "Nanti" muncul lagi. */
export function teamManualReset() {
  teamSync.update(s => {
    const next = { ...s, checked: null, snoozed: {} };
    persist(next);
    return next;
  });
}

/** Team dibubarkan / ditinggalkan: pembaruannya tidak perlu ditanyakan lagi. */
export function forgetTeam(teamId: string) {
  teamSync.update(s => ({ ...s, pending: s.pending.filter(c => c.teamId !== teamId) }));
}

/** Naik setiap vault dikunci, supaya hasil sinkron yang terlambat datang tidak masuk ke vault berikutnya. */
let generation = 0;

/** Ada perubahan sendiri yang belum terkirim ke team (tidak menunggu periode). */
let dirty = false;
let dirtyTimer: ReturnType<typeof setTimeout> | undefined;
/** Putaran terakhir gagal: sebagian team mungkin sudah masuk ke vault, jadi tampilan perlu dimuat ulang. */
let failed = false;

/** Data yang mungkin milik team baru disimpan/dihapus: kirim sebentar lagi (beberapa simpanan beruntun digabung). */
export function markTeamDirty(delay = 2500) {
  dirty = true;
  clearTimeout(dirtyTimer);
  dirtyTimer = setTimeout(() => {
    if (dirty) void syncTeamsNow().catch(() => {}); // gagal: dicoba lagi pada detak berikutnya
  }, delay);
}

/** Perlu putaran otomatis sekarang: sudah waktunya, atau ada perubahan sendiri yang belum terkirim. */
export function teamSyncWanted(now = Date.now()): boolean {
  const s = get(teamSync);
  return dirty || due(s.minutes, s.checked, now);
}

const dataListeners = new Set<() => void>();

/** Dipanggil setelah data team di vault berubah oleh sinkron; halaman yang menyimpan daftarnya sendiri memuat ulang. */
export function onTeamData(cb: () => void): () => void {
  dataListeners.add(cb);
  return () => void dataListeners.delete(cb);
}

/** Vault dikunci: lupakan semua yang terkait vault ini (pengaturan tetap). */
export function resetTeamSync() {
  generation++;
  dirty = false;
  failed = false;
  clearTimeout(dirtyTimer);
  teamSync.update(s => ({ ...s, pending: [], recent: null, unseen: false, applying: false, checked: null }));
}

/** Team yang pembaruannya mengubah host/aset ini. */
export function pendingTeams(recordId: string): string[] {
  return get(teamSync)
    .pending.filter(c => c.items.some(i => i.recordId === recordId))
    .map(c => c.teamId);
}

/** Host/aset ini punya pembaruan team yang belum diterapkan (mengeditnya sekarang bisa menimpa pembaruan itu). */
export function hasPendingUpdate(recordId: string): boolean {
  return pendingTeams(recordId).length > 0;
}

/**
 * `only`: team yang diterapkan bila hanya sebagian; team lain tetap menunggu dan "Nanti"-nya tetap berlaku. Team yang
 * gagal sebelum datanya terbaca tidak punya laporan baru: yang tadinya menunggu tetap menunggu.
 */
export function applyTeamResult(r: TeamSyncResult, at = Date.now(), only: string[] = []) {
  teamSync.update(s => {
    const applied = r.applied ? r.changes : r.changes.filter(c => only.includes(c.teamId));
    const kept = s.pending.filter(
      c => r.failedTeams.includes(c.teamId) && !r.changes.some(x => x.teamId === c.teamId)
    );
    const pending = [...r.changes.filter(c => !applied.includes(c)), ...kept];
    const next: TeamSyncState = { ...s, pending, checked: at };
    if (applied.length) {
      next.recent = { at, changes: applied };
      next.unseen = true;
    }
    if (!r.applied && !only.length) return next;
    next.snoozed = Object.fromEntries(
      Object.entries(s.snoozed).filter(([id]) => pending.some(c => c.teamId === id))
    );
    persist(next);
    return next;
  });
}

export type TeamRunner = (apply: boolean, only?: string[]) => Promise<TeamSyncResult>;

let chain: Promise<unknown> = Promise.resolve();

/**
 * Satu putaran sinkron team, satu per satu supaya hasil cek lama tidak menimpa hasil sinkron yang lebih baru.
 * `apply` undefined = ikuti pengaturan (otomatis bila periode dipilih, selain itu tanya dulu). `only` = terapkan hanya
 * team ini; diabaikan bila otomatis, karena semua team memang diterapkan.
 */
export function runTeamSync(runner: TeamRunner, apply?: boolean, only?: string[]): Promise<TeamSyncResult> {
  const mine = generation;
  const job = chain.then(async () => {
    if (mine !== generation) throw new Error('Vault terkunci');
    const unsent = dirty;
    dirty = false; // simpanan yang terjadi selagi berjalan menandainya lagi
    let r: TeamSyncResult;
    try {
      const auto = get(teamSync).minutes > 0;
      if (auto || !apply) only = undefined;
      r = await runner(apply ?? auto, only);
    } catch (e) {
      if (mine === generation) dirty ||= unsent;
      throw e;
    }
    // Vault dikunci selagi sinkron berjalan: hasilnya milik vault lama, jangan ditampilkan lagi
    // Belum semua terkirim: coba lagi pada detak berikutnya, kecuali ada share team yang belum ditemukan. Tiap putaran
    // memproses semua team, jadi mengulang cepat akan mempercepat hitungan menuju pencabutan akses team itu.
    if (mine === generation && canRetrySoon(r)) dirty ||= unsent;
    if (mine === generation) applyTeamResult(r, Date.now(), only);
    return r;
  });
  chain = job.catch(() => {});
  return job;
}

/** Tombol Sinkronkan di bilah / rincian. `only` = terapkan hanya team ini (undefined = semua). null = sedang berjalan. */
export async function teamApplyPending(only?: string[], runner: TeamRunner = appRunner): Promise<TeamSyncResult | null> {
  if (get(teamSync).applying) return null;
  teamSync.update(s => ({ ...s, applying: true }));
  try {
    return await runTeamSync(runner, true, only);
  } finally {
    teamSync.update(s => ({ ...s, applying: false }));
  }
}

const notConnected: TeamRunner = () => Promise.reject(new Error('Sinkron team belum siap'));
let appRunner: TeamRunner = notConnected;
/** `r` null = putaran gagal; `changed` = data di vault (mungkin) berubah. */
type AfterRun = (r: TeamSyncResult | null, changed: boolean) => void | Promise<void>;
let afterRun: AfterRun = () => {};

async function finish(r: TeamSyncResult | null, changed: boolean) {
  await afterRun(r, changed);
  if (changed) for (const cb of [...dataListeners]) cb();
}

/**
 * Dipasang App: pemanggil `team_sync_run`, dan tindak lanjut (muat ulang data, pemberitahuan) setelah tiap putaran.
 * Core melaporkan pencabutan akses hanya sekali, jadi `after` harus menampilkannya dari pemanggil mana pun.
 */
export function setTeamRunner(runner: TeamRunner | null, after?: AfterRun) {
  appRunner = runner
    ? async (apply, only) => {
        const mine = generation;
        let r: TeamSyncResult;
        try {
          r = await runner(apply, only);
        } catch (e) {
          // Muat ulang untuk berjaga-jaga, cukup sekali per rangkaian kegagalan
          if (mine === generation && !failed) {
            failed = true;
            await finish(null, true);
          }
          throw e;
        }
        if (mine !== generation) return r;
        const changed = failed || r.report.localChanged || r.report.revokedTeams.length > 0;
        failed = false;
        await finish(r, changed);
        return r;
      }
    : notConnected;
  afterRun = after ?? (() => {});
}

/**
 * Kirim perubahan sendiri / usulan ke team sekarang (mis. sesudah membagikan host). Pembaruan aset dari Ketua/Admin
 * mengikuti pengaturan: diterapkan bila otomatis, ditanyakan bila Mati.
 */
export function syncTeamsNow(apply?: boolean, only?: string[]): Promise<TeamSyncResult> {
  return runTeamSync(appRunner, apply, only);
}

/**
 * Kirim perubahan sendiri yang baru dibuat di sini (berbagi, menarik kembali, peran, keputusan usulan) ke team ini.
 * false = belum terkirim; galat sungguhan diulang pada detak berikutnya tanpa menunggu periode.
 */
export async function sendTeamChanges(teamId: string): Promise<boolean> {
  dirty = true;
  try {
    return !(await syncTeamsNow()).failedTeams.includes(teamId);
  } catch {
    return false;
  }
}

/**
 * Tombol sync ditekan pengguna: team dicek sekarang juga. Mengembalikan galatnya (null = berhasil), supaya sinkron vault
 * pribadi yang sudah berhasil tidak dilaporkan gagal. Galat pada sebagian team juga dikembalikan. Akun Nextcloud yang belum terhubung bukan galat.
 */
export async function syncTeamsManual(): Promise<unknown> {
  teamManualReset();
  try {
    const errors = syncErrors(await syncTeamsNow());
    return errors.length ? new Error(errors.join('; ')) : null;
  } catch (e) {
    return (e as { code?: string } | null)?.code === 'not_connected' ? null : e;
  }
}
