// Suntingan yang terpotong penguncian vault. Hanya di memori: hilang bila aplikasi ditutup, tidak pernah ditulis ke disk.
import type { UiApiStore } from './apiStore';
import type { Host, HostDraft } from './types';

export interface SftpDraft {
  hostId: string;
  path: string;
  content: string;
  /** Isi server saat dibuka; dipakai untuk mengenali perubahan orang lain sebelum menimpa. */
  initial: string;
}

export const drafts = {
  sftp: [] as SftpDraft[],
  /** `base` = data host saat editor dibuka, pembanding untuk penggabungan. */
  host: null as { base: Host | null; draft: HostDraft } | null,
  snippet: null as { id: string; label: string; command: string; hostId: string; original: { label: string; command: string } | null } | null,
  /** Formulir koneksi database / tunnel yang sedang terbuka (tanpa password). */
  database: null as unknown,
  forward: null as unknown,
  /**
   * Request API Client yang belum disimpan ke koleksi. Beda dengan host/database, token yang diketik ikut disimpan:
   * tanpa itu, menyimpan request setelah vault dibuka lagi akan menghapus token di vault.
   * `collection` = nama koleksi, karena id-nya dibuat baru tiap kali data dibaca. `original` = isi saat dibuka.
   */
  api: null as { collection: string; request: unknown; original: unknown } | null,
  /** Seluruh data API Client yang gagal disimpan ke vault; `baseline` = isi vault yang menjadi dasarnya. */
  apiStore: null as { baseline: string; store: UiApiStore } | null,
  /** Teks SQL per koneksi database. */
  sql: new Map<string, string>(),
};
