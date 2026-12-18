// Skrinsut (docs/RENCANA-SKRINSUT.md di branch windows): bantuan UI bersama — waktu lokal, registri layar terminal
// (gambar + teks yang terlihat), dan tipe data dari backend (`src-tauri/src/screenshots`).

import { writable, type Readable } from 'svelte/store';

export type ShotSource = 'tampilan' | 'jendela' | 'terminal';

/** Metadata `.gsshot` (nama field sama dengan format lintas platform). */
export interface ShotMeta {
  v: number;
  waktu: string;
  menu: string;
  sumber: ShotSource;
  server?: string;
  tab?: string;
  catatan?: string;
  lebar: number;
  tinggi: number;
  teks?: string;
  asal?: string;
  disamarkan?: boolean;
  agen?: string;
}

export interface ShotEntry {
  id: string;
  meta: ShotMeta;
  adaTeks: boolean;
  bytes: number | null;
}

export interface ShotSettings {
  retentionDays: number;
  maxTotalMb: number;
  autoCopy: boolean;
  reportDir: string | null;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

const pad = (n: number, w = 2) => String(n).padStart(w, '0');

/** ISO-8601 waktu lokal dengan offset, mis. `2026-12-14T10:15:00.123+08:00`. */
export function localIso(d = new Date()): string {
  const off = -d.getTimezoneOffset();
  const sign = off >= 0 ? '+' : '-';
  const a = Math.abs(off);
  return (
    `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:` +
    `${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}${sign}${pad(Math.floor(a / 60))}:${pad(a % 60)}`
  );
}

/** Cap waktu lokal `yyyyMMdd-HHmmss` (= id berkas). */
export function localStamp(d = new Date()): string {
  return `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
}

export function localDate(d = new Date()): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** `yyyy-MM-dd HH:mm:ss` dari `waktu`. */
export function shotWhen(meta: Pick<ShotMeta, 'waktu'>): string {
  return meta.waktu.slice(0, 19).replace('T', ' ');
}

export function rectOf(el: Element): Rect {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

/** Layar terminal yang bisa dipotret: elemen pane + teks yang terlihat. */
export interface ScreenSource {
  tabId: string;
  sessionId: () => string;
  element: () => HTMLElement | undefined;
  visibleText: () => string;
}

const screens = new Map<string, ScreenSource>();

export function registerScreen(source: ScreenSource): () => void {
  screens.set(source.tabId, source);
  return () => {
    if (screens.get(source.tabId) === source) screens.delete(source.tabId);
  };
}

/** Cari layar dari id tab atau id sesi backend. */
export function findScreen(id: string): ScreenSource | undefined {
  return screens.get(id) ?? [...screens.values()].find(s => s.sessionId() === id);
}

/** Tunggu dua frame agar perubahan DOM (menu ditutup, tab ditampilkan) sudah dirender sebelum dipotret. */
export function settle(): Promise<void> {
  return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 30))));
}

export const REPORT_KINDS = [
  { id: 'pekerjaan', label: 'Pekerjaan' },
  { id: 'insiden', label: 'Insiden' },
  { id: 'perubahan', label: 'Perubahan' },
  { id: 'bebas', label: 'Bebas' },
] as const;

// Selama skrinsut diambil, kolom password yang sedang ditampilkan (ikon mata) disembunyikan lagi (PasswordField.svelte)
const hidingPasswords = writable(false);

export function shotHiding(): Readable<boolean> {
  return hidingPasswords;
}

export function setShotHiding(on: boolean): void {
  hidingPasswords.set(on);
}
