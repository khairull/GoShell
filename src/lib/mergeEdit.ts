// Penggabungan tiga arah: sinkron bisa menaruh isi yang lebih baru di vault selagi layar masih memegang salinan
// lamanya. Yang diubah di sini menang; selebihnya mengikuti isi vault. Sama dengan ThreeWay.cs/MergeEdit di Windows.

const same = (a: unknown, b: unknown): boolean => stable(a) === stable(b);

/** JSON dengan urutan kunci tetap; `undefined` disamakan dengan tidak ada. */
function stable(v: unknown): string {
  return JSON.stringify(v, (_k, x) =>
    x && typeof x === 'object' && !Array.isArray(x)
      ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : x
  ) ?? 'null';
}

/** Isian editor digabung ke data terkini: hanya field yang diubah pengguna yang menimpa. */
export function mergeEdit<T extends object>(original: T, edited: T, latest: T): T {
  const out = { ...latest } as Record<string, unknown>;
  const from = original as Record<string, unknown>;
  for (const [key, mine] of Object.entries(edited)) {
    if (key === 'updated_at' || key === 'deleted') continue;
    if (!same(from[key], mine)) out[key] = mine;
  }
  return out as T;
}

/**
 * Daftar ber-id. `mine` dipertahankan bila isinya dipakai. `view` = bagian yang bisa diubah di sini; hanya itu yang
 * menentukan "diubah di sini" (salinan di layar bisa memegang data mentah yang lebih lama dari isi vault).
 */
export function mergeItems<T>(base: T[], mine: T[], theirs: T[], id: (x: T) => string, view: (x: T) => unknown = x => x): T[] {
  const map = (list: T[]) => new Map(list.map(x => [id(x), x]));
  const b = map(base);
  const m = map(mine);
  const out: T[] = [];
  for (const t of theirs) {
    const key = id(t);
    const old = b.get(key);
    const own = m.get(key);
    if (own !== undefined) out.push(old === undefined || !same(view(own), view(old)) || same(own, t) ? own : t);
    else if (old === undefined || !same(t, old)) out.push(t); // baru atau diubah di sana; selain itu dihapus di sini
  }
  const have = new Set(out.map(id));
  let prev: string | null = null;
  for (const x of mine) {
    const key = id(x);
    const old = b.get(key);
    // Tidak ada di sana: dihapus di perangkat lain, kecuali baru dibuat atau diubah di sini
    if (!have.has(key) && (old === undefined || !same(view(old), view(x)))) {
      have.add(key);
      out.splice(prev === null ? 0 : out.findIndex(r => id(r) === prev) + 1, 0, x);
    }
    if (have.has(key)) prev = key;
  }
  return out;
}

/** Peta nama → nilai. `both` = diubah di kedua sisi; bawaannya yang di sini. */
export function mergeEntries<T>(
  base: Record<string, T>,
  mine: Record<string, T>,
  theirs: Record<string, T>,
  both: (here: T, there: T) => T = here => here
): Record<string, T> {
  const out: Record<string, T> = {};
  for (const key of new Set([...Object.keys(theirs), ...Object.keys(mine)])) {
    const known = Object.hasOwn(base, key);
    const here = Object.hasOwn(mine, key);
    const there = Object.hasOwn(theirs, key);
    const changedHere = here ? !known || !same(mine[key], base[key]) : known;
    const changedThere = there ? !known || !same(theirs[key], base[key]) : known;
    if (here && there) out[key] = !changedHere ? theirs[key] : changedThere ? both(mine[key], theirs[key]) : mine[key];
    else if (here && changedHere) out[key] = mine[key];
    else if (there && changedThere) out[key] = theirs[key];
  }
  return out;
}
