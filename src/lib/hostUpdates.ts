// Cek update paket host: hasil per host (badge kartu, cache lokal antar sesi) dan antrean bertahap — satu server sekali
// jalan dengan jeda 2 detik (padanan Core/HostUpdates.cs Windows). Antrean hidup di modul ini, jadi tetap berjalan
// walau halaman Hosts ditinggalkan.
import { get, writable } from 'svelte/store';
import type { ServerUpdateInfo } from './types';
import type { PlanItem, UpdateResult } from './hostUpdatePlan';

const CACHE_KEY = 'goshell.hostUpdates.v1';
/** Jeda antar server agar login SSH tidak beruntun cepat (fail2ban/IDS, notifikasi login). */
export const GAP_MS = 2000;

export interface Progress {
  /** Server ke-berapa yang sedang diproses (1-based; 0 = menyiapkan). */
  index: number;
  total: number;
  current: string;
  stopping: boolean;
}

function loadCache(): Record<string, UpdateResult> {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    const obj = raw ? (JSON.parse(raw) as Record<string, UpdateResult>) : {};
    // Hanya hasil akhir yang disimpan; status antrean dari sesi yang terputus dibuang
    return Object.fromEntries(Object.entries(obj).filter(([, r]) => r && (r.state === 'done' || r.state === 'failed')));
  } catch {
    return {};
  }
}

function saveCache(all: Record<string, UpdateResult>) {
  try {
    const keep = Object.fromEntries(
      Object.entries(all)
        .filter(([, r]) => r.state === 'done' || r.state === 'failed')
        .map(([id, r]) => [id, r.info ? { ...r, info: { ...r.info, packages: r.info.packages.slice(0, 20) } } : r])
    );
    localStorage.setItem(CACHE_KEY, JSON.stringify(keep));
  } catch {
    /* penyimpanan lokal penuh/nonaktif: badge tetap tampil di sesi ini */
  }
}

export const updateResults = writable<Record<string, UpdateResult>>(loadCache());
export const updateProgress = writable<Progress | null>(null);

function setMany(ids: string[], r: UpdateResult | undefined) {
  updateResults.update(all => {
    const next = { ...all };
    for (const id of ids) {
      if (r) next[id] = r;
      else delete next[id];
    }
    return next;
  });
}

/** Simpan hasil cek satu host (juga dipakai dialog cek per host). */
export function recordResult(ids: string[], r: UpdateResult) {
  setMany(ids, r);
  saveCache(get(updateResults));
}

/** Hapus cache badge (mis. vault di-reset). */
export function clearUpdateResults() {
  updateResults.set({});
  try {
    localStorage.removeItem(CACHE_KEY);
  } catch {
    /* abaikan */
  }
}

let stopRequested = false;
let wake: (() => void) | null = null;

/** Hentikan antrean: server yang sedang dicek dibiarkan selesai, sisanya dibatalkan. */
export function stopUpdateCheck() {
  const p = get(updateProgress);
  if (!p || p.stopping) return;
  stopRequested = true;
  updateProgress.set({ ...p, stopping: true });
  wake?.();
}

function pause(ms: number): Promise<void> {
  return new Promise(resolve => {
    const t = setTimeout(() => {
      wake = null;
      resolve();
    }, ms);
    wake = () => {
      clearTimeout(t);
      wake = null;
      resolve();
    };
  });
}

export type CheckFn = (hostId: string) => Promise<ServerUpdateInfo>;

/**
 * Jalankan antrean satu server sekali jalan. Kartu: Menunggu → Sedang dicek → hasil. Saat dihentikan, kartu yang belum
 * dicek kembali ke hasil sebelum antrean. Mengembalikan false bila antrean lain masih berjalan.
 */
export async function runUpdateQueue(
  plan: PlanItem[],
  check: CheckFn,
  errorText: (e: unknown) => string,
  gapMs = GAP_MS
): Promise<boolean> {
  if (get(updateProgress)) return false;
  stopRequested = false;
  const before = new Map<string, UpdateResult | undefined>();
  const all = get(updateResults);
  for (const it of plan) for (const id of it.ids) before.set(id, all[id]);
  const queuedAt = Date.now();
  updateResults.update(cur => {
    const next = { ...cur };
    for (const it of plan) for (const id of it.ids) next[id] = { state: 'queued', at: queuedAt };
    return next;
  });
  updateProgress.set({ index: 0, total: plan.length, current: '', stopping: false });
  let checked = 0;
  let n = 0;
  try {
    for (; n < plan.length; n++) {
      const it = plan[n];
      if (stopRequested) break;
      updateProgress.update(p => (p ? { ...p, index: n + 1, current: it.label } : p));
      if (it.skip) {
        setMany(it.ids, { state: 'skipped', error: it.skip, at: Date.now() });
        continue;
      }
      if (checked > 0) {
        await pause(gapMs);
        if (stopRequested) break;
      }
      setMany(it.ids, { state: 'checking', at: Date.now() });
      checked++;
      let res: UpdateResult;
      try {
        res = { state: 'done', info: await check(it.primaryId), at: Date.now() };
      } catch (e) {
        res = { state: 'failed', error: errorText(e), at: Date.now() };
      }
      recordResult(it.ids, res);
    }
  } finally {
    // Yang belum sempat dicek kembali ke hasil sebelum antrean (bukan "Menunggu" selamanya)
    for (let k = n; k < plan.length; k++) {
      for (const id of plan[k].ids) {
        const cur = get(updateResults)[id];
        if (cur && (cur.state === 'queued' || cur.state === 'checking')) setMany([id], before.get(id));
      }
    }
    updateProgress.set(null);
    stopRequested = false;
  }
  return true;
}
