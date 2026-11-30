// Uji Sorot Otomatis (Assets/terminal/highlight.js). Jalankan: node apps/windows/GoShell.Tests/highlight.test.js
const path = require('path');
global.window = {};
require(path.join(__dirname, '..', 'GoShell', 'Assets', 'terminal', 'highlight.js'));
const H = window.GoShellHighlight;

let fail = 0, total = 0;
function test(name, fn) {
  total++;
  try { fn(); console.log('  ok    ' + name); }
  catch (e) { fail++; console.log('  GAGAL ' + name + ': ' + e.message); }
}
function eq(a, b, what) { if (a !== b) throw new Error(`${what || ''}\n   diharapkan ${JSON.stringify(b)}\n   didapat    ${JSON.stringify(a)}`); }
function has(s, sub, what) { if (!s.includes(sub)) throw new Error(`${what || ''}: ${JSON.stringify(sub)} tidak ada di ${JSON.stringify(s)}`); }
const strip = (s) => s.replace(/\x1b\[[0-9;]*m/g, '');
const mk = (level) => { const h = H.create(); h.setLevel(level); return h; };

test('mati: data tidak berubah', () => {
  const h = mk('off');
  const s = 'ERROR 10.0.0.1 failed\r\n';
  eq(h.process(s), s);
});

test('teks yang terlihat tidak pernah berubah (hanya warna)', () => {
  const h = mk('full');
  const s = '2026-11-30 14:50:19 [error] 1234#0: *5 connect() failed (111: Connection refused) while connecting to upstream, client: 10.32.254.253, server: wiki.go.id, request: "GET /api/v1 HTTP/1.1", upstream: "http://127.0.0.1:8080/api/v1"\r\n';
  eq(strip(h.process(s)), s);
});

test('ringan: hanya error/warn/ok', () => {
  const h = mk('light');
  const out = h.process('nginx: configuration file test is successful, 1 warning, 0 errors at 10.0.0.1\r\n');
  has(out, '\x1b[92msuccessful\x1b[39m'); has(out, '\x1b[93mwarning\x1b[39m'); has(out, '\x1b[1;91merrors\x1b[22;39m');
  if (out.includes('\x1b[95m')) throw new Error('IP tidak boleh diwarnai di mode ringan');
});

test('lengkap: IP, tanggal, URL, method & kode HTTP', () => {
  const h = mk('full');
  const out = h.process('10.32.254.253 - - [30/Nov/2026:14:50:19 +0800] "GET /index.html HTTP/1.1" 404 512 "https://contoh.go.id/x"\r\n');
  has(out, '\x1b[95m10.32.254.253\x1b[39m', 'IP');
  has(out, '\x1b[94m30/Nov/2026:14:50:19 +0800\x1b[39m', 'tanggal nginx');
  has(out, '\x1b[1;96mGET\x1b[22;39m', 'method');
  has(out, '\x1b[93m404\x1b[39m', 'HTTP 404');
  has(out, '\x1b[4;96mhttps://contoh.go.id/x\x1b[24;39m', 'URL');
});

test('warna dari server dibiarkan', () => {
  const h = mk('full');
  const s = '\x1b[01;32mrepers@reverse-proxy\x1b[00m:\x1b[01;34m~\x1b[00m$ ';
  eq(h.process(s), s);
  const s2 = '\x1b[32mok\x1b[0m';
  eq(h.process(s2), s2);
});

test('teks setelah reset kembali diwarnai', () => {
  const h = mk('full');
  const out = h.process('\x1b[32mhijau\x1b[0m lalu failed');
  has(out, '\x1b[1;91mfailed\x1b[22;39m');
});

test('layar alternatif (vim/htop) tidak diwarnai', () => {
  const h = mk('full');
  const s = '\x1b[?1049h\x1b[H~ ERROR 10.0.0.1 /etc/passwd\r\n';
  eq(h.process(s), s);
  const out = h.process('\x1b[?1049lselesai failed');
  has(out, '\x1b[1;91mfailed');
});

test('escape sequence terpotong antar-potongan tetap utuh', () => {
  const h = mk('full');
  const a = h.process('teks \x1b]0;ERROR judul 10.0.0.1');
  const b = h.process(' masih judul\x07 lalu error');
  eq(a, 'teks \x1b]0;ERROR judul 10.0.0.1', 'isi OSC tidak boleh diwarnai');
  has(b, ' masih judul\x07 lalu \x1b[1;91merror\x1b[22;39m');
  const c = h.process('\x1b[3');
  const d = h.process('1mmerah ERROR\x1b[0m');
  eq(c + d, '\x1b[31mmerah ERROR\x1b[0m', 'CSI terpotong');
});

test('ketikan satu huruf tidak diubah', () => {
  const h = mk('full');
  for (const ch of 'sudo nginx -t 5') eq(h.process(ch), ch);
});

test('path, ukuran & hash', () => {
  const h = mk('full');
  const out = h.process('Usage of /: 24.9% of 95.11GB file /etc/nginx/nginx.conf sha 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\r\n');
  has(out, '\x1b[33m24.9%\x1b[39m'); has(out, '\x1b[33m95.11GB\x1b[39m');
  has(out, '\x1b[36m/etc/nginx/nginx.conf\x1b[39m');
  has(out, '\x1b[2;37m9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\x1b[22;39m');
});

test('kata di tengah kata lain tidak diwarnai', () => {
  const h = mk('full');
  const out = h.process('errorless okay terror token\r\n');
  eq(out, 'errorless okay terror token\r\n');
});

test('teks tebal dari server dibiarkan', () => {
  const h = mk('full');
  const s = '\x1b[1mERROR penting\x1b[22m';
  eq(h.process(s), s);
});

console.log(`${total - fail}/${total} lolos`);
process.exit(fail ? 1 : 0);
