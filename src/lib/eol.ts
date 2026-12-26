/**
 * Kotak teks mengubah semua akhir baris menjadi LF. Kembalikan akhir baris `original` pada hasil suntingannya:
 * baris yang tidak disentuh seperti semula, baris baru mengikuti baris asal di tempatnya.
 */
export function keepEol(original: string, edited: string): string {
  if (!original.includes('\r')) return edited;
  const eol = /\r\n|\r|\n/;
  const ends = original.match(/\r\n|\r|\n/g)!;
  const b = edited.split(eol);
  if (ends.every(e => e === ends[0])) return b.join(ends[0]);

  const a = original.split(eol);
  const max = Math.min(a.length, b.length);
  let head = 0;
  while (head < max && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < max - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  let next = head; // baris asal berikutnya yang belum dipasangkan
  let end = ends[0];
  let out = '';
  for (let i = 0; i < b.length - 1; i++) {
    let from: number;
    if (i < head || a.length === b.length) from = i;
    else if (i >= b.length - tail) from = i + a.length - b.length;
    else {
      // Di antara dua suntingan: cari baris yang sama, tidak terlalu jauh supaya tetap cepat
      from = a.slice(next, Math.min(next + 200, a.length - tail)).indexOf(b[i]);
      if (from >= 0) next = (from += next) + 1;
      else if (next < a.length - tail) from = next;
    }
    end = ends[from] ?? end;
    out += b[i] + end;
  }
  return out + b[b.length - 1];
}
