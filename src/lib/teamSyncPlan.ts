// Jadwal & teks sinkron Team (murni, teruji; padanan Core/TeamSyncPlan.cs Windows): kapan mengecek, "Nanti" per team,
// dan ringkasan perubahan untuk bilah "tanya dulu".

export type TeamRecordKind = 'host' | 'sshkey' | 'snippet' | 'portforward' | 'database';
export type TeamChangeKind = 'added' | 'updated' | 'removed';

export interface TeamChangeItem {
  kind: TeamRecordKind;
  recordId: string;
  label: string;
  change: TeamChangeKind;
}

export interface TeamAssetChanges {
  teamId: string;
  teamName: string;
  /** true = pembaruan dari Admin (pengguna ini Ketua); false = dari Ketua. */
  fromAdmin: boolean;
  items: TeamChangeItem[];
  apiChanged: boolean;
  /** Sama selama belum ada pembaruan lain. */
  fingerprint: string;
}

export interface TeamSyncReport {
  localChanged: boolean;
  newProposals: number;
  membersActivated: number;
  warnings: string[];
  revokedTeams: string[];
}

export interface TeamSyncResult {
  report: TeamSyncReport;
  applied: boolean;
  changes: TeamAssetChanges[];
}

/** Pilihan "Sinkron Team" (menit); 0 = Mati, tanya dulu (bawaan). */
export const CHOICES = [0, 5, 15, 30, 60] as const;

/** Saat Mati, tetap cek tanpa mengubah data setiap sekian menit supaya bisa memberi tahu. */
export const CHECK_MINUTES = 30;

export function normalize(minutes: unknown): number {
  const n = Number(minutes);
  return (CHOICES as readonly number[]).includes(n) ? n : 0;
}

export function label(minutes: number): string {
  return minutes <= 0 ? 'Mati (tanya dulu)' : `Setiap ${minutes} menit`;
}

/** Sudah waktunya? Pengecek berdetak tiap menit; beri kelonggaran satu menit. `last`/`now` dalam ms. */
export function due(minutes: number, last: number | null, now: number): boolean {
  if (last == null || last > now) return true;
  return now - last >= ((minutes <= 0 ? CHECK_MINUTES : minutes) - 1) * 60_000;
}

/** "Nanti" disimpan per team sebagai sidik jari pembaruan yang dilewati: "id=sidik;id=sidik". */
export function parseSnoozed(s: string | null | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of (s ?? '').split(';')) {
    const i = part.indexOf('=');
    if (i > 0) out[part.slice(0, i)] = part.slice(i + 1);
  }
  return out;
}

export function formatSnoozed(d: Record<string, string>): string | null {
  const keys = Object.keys(d).sort();
  return keys.length ? keys.map(k => `${k}=${d[k]}`).join(';') : null;
}

const ORDER = ['berubah', 'baru', 'dihapus'];

/** Mis. "3 host berubah, 1 host baru, 2 snippet dihapus, koleksi API berubah". */
export function summary(items: Array<{ kind: string; change: string }>, apiChanged: boolean): string {
  const groups = new Map<string, { kind: string; change: string; n: number }>();
  for (const i of items) {
    const k = `${i.kind}\u0000${i.change}`;
    const g = groups.get(k);
    if (g) g.n++;
    else groups.set(k, { ...i, n: 1 });
  }
  const parts = [...groups.values()]
    .sort(
      (a, b) =>
        ORDER.indexOf(a.change) - ORDER.indexOf(b.change) ||
        b.n - a.n ||
        (a.kind < b.kind ? -1 : a.kind > b.kind ? 1 : 0)
    )
    .map(g => `${g.n} ${g.kind} ${g.change}`);
  if (apiChanged) parts.push('koleksi API berubah');
  return parts.join(', ');
}

export function kindLabel(k: TeamRecordKind): string {
  return k === 'host'
    ? 'host'
    : k === 'sshkey'
      ? 'SSH key'
      : k === 'snippet'
        ? 'snippet'
        : k === 'portforward'
          ? 'port forward'
          : 'database';
}

export function changeLabel(c: TeamChangeKind): string {
  return c === 'added' ? 'baru' : c === 'removed' ? 'dihapus' : 'berubah';
}

export function teamSummaryText(c: TeamAssetChanges): string {
  return summary(
    c.items.map(i => ({ kind: kindLabel(i.kind), change: changeLabel(i.change) })),
    c.apiChanged
  );
}

/** "Team X", tanpa mengulang kata bila namanya sudah diawali "Tim"/"Team". */
export function named(name: string): string {
  return /^(tim|team) /i.test(name) ? name : `Team ${name}`;
}

/** Yang ditampilkan di bilah: menunggu dan belum dipilih "Nanti" untuk pembaruan yang sama. */
export function barItems(pending: TeamAssetChanges[], snoozed: Record<string, string>): TeamAssetChanges[] {
  return pending.filter(c => snoozed[c.teamId] !== c.fingerprint);
}

/** Hal yang tetap diberitahukan. Pembaruan aset tidak termasuk: itu urusan bilah / tanda di menu Team. */
export function notice(r: TeamSyncReport): string | null {
  if (r.revokedTeams.length)
    return `Akses ke team ${r.revokedTeams.join(', ')} telah dicabut; data team-nya dihapus dari perangkat ini.`;
  if (r.newProposals > 0) return `Team: ${r.newProposals} usulan baru dari anggota menunggu review`;
  if (r.membersActivated > 0) return `Team: ${r.membersActivated} anggota baru bergabung`;
  return null;
}
