// Sorot Otomatis GoShell: mewarnai output polos (log level, IP, tanggal, kode HTTP, URL, path, ukuran)
// seperti ccze, langsung di terminal. Aturan keamanan:
//  - hanya teks yang warnanya masih bawaan (server tidak sedang memberi warna) yang diwarnai;
//  - isi escape sequence (CSI/OSC/DCS/APC) tidak pernah disentuh, walau terpotong antar-potongan data;
//  - mati otomatis di layar alternatif (vim, nano, htop, less, mc) agar tampilan aplikasi tidak rusak.
// Data asli untuk rekaman sesi, auto-sudo, dan salin teks tidak berubah: pewarnaan hanya di tampilan.
(() => {
  const E = '\x1b[';
  // [kode warna awal, kode akhir]
  const RED = ['1;91', '22;39'], YEL = ['93', '39'], GRN = ['92', '39'], CYN = ['96', '39'], DIM_BLUE = ['94', '39'],
        MAG = ['95', '39'], URL = ['4;96', '24;39'], PATH = ['36', '39'], NUM = ['33', '39'], HASH = ['2;37', '22;39'],
        METHOD = ['1;96', '22;39'], INFO = ['36', '39'];

  const WORD_ERR = 'error|errors|err|fatal|failed|failure|fail|denied|refused|critical|crit|emerg|emergency|alert|panic|exception|unreachable|timeout|timed\\s+out|invalid|corrupt(?:ed)?|segfault|killed|inactive|dead|not\\s+found|no\\s+such\\s+file(?:\\s+or\\s+directory)?|permission\\s+denied';
  const WORD_WARN = 'warn|warning|warnings|deprecated|notice|disabled|degraded|retrying|retry';
  const WORD_OK = 'ok|success|successful|successfully|succeeded|done|passed|active|running|enabled|listening|established|accepted|healthy|online|up-to-date';
  const WORD_INFO = 'info|debug|trace';

  // Urutan = prioritas (yang lebih dulu cocok dipakai)
  const RULES_FULL = [
    ['url', /\bhttps?:\/\/[^\s"'<>()]+/, URL],
    ['date', /\b\d{4}-\d{2}-\d{2}(?:[ T]\d{2}:\d{2}(?::\d{2}(?:[.,]\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?\b|\b\d{2}\/[A-Z][a-z]{2}\/\d{4}:\d{2}:\d{2}:\d{2}(?: [+-]\d{4})?|\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec|Mei|Agu|Okt|Des)\s{1,2}\d{1,2}\s\d{2}:\d{2}:\d{2}\b|\b\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\b/, DIM_BLUE],
    ['mac', /\b[0-9a-f]{2}(?::[0-9a-f]{2}){5}\b/i, MAG],
    ['ip', /\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?::\d{1,5}|\/\d{1,2})?\b/, MAG],
    ['method', /\b(?:GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS|CONNECT)\b(?= \/)/, METHOD],
    ['http', /[1-5]\d\d\b/, null], // hanya setelah `" ` atau `HTTP/x.y `, lihat GUARDS
    ['err', new RegExp('\\b(?:' + WORD_ERR + ')\\b', 'i'), RED],
    ['warn', new RegExp('\\b(?:' + WORD_WARN + ')\\b', 'i'), YEL],
    ['ok', new RegExp('\\b(?:' + WORD_OK + ')\\b', 'i'), GRN],
    ['info', new RegExp('\\b(?:' + WORD_INFO + ')\\b', 'i'), INFO],
    ['hash', /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b|\b[0-9a-f]{32,64}\b/i, HASH],
    ['size', /\b\d+(?:[.,]\d+)?\s?(?:%|[KMGTP]i?B\b|[KMGTP]\b(?=\s|$)|ms\b|s\b(?=\s|$))/, NUM],
    ['path', /(?:~|\.{1,2})?\/[\w.@+-]/, PATH], // awal path saja; diperiksa GUARDS lalu diperpanjang RX_PATH
  ];
  // Syarat teks sebelum kecocokan. Bukan lookbehind di regex: WebKit sebelum Safari 16.4 (bawaan macOS 12 dan 13.0–13.2)
  // menolaknya saat modul dimuat, sehingga seluruh antarmuka tidak tampil.
  const GUARDS = {
    http: (text, i) => {
      const before = text.slice(Math.max(0, i - 9), i);
      return (before.endsWith('" ') && text[i + 3] === ' ') || /HTTP\/\d(?:\.\d)? $/i.test(before);
    },
    path: (text, i) => i === 0 || !/[\w.:\/~-]/.test(text[i - 1]),
  };
  const RX_PATH = /(?:~|\.{1,2})?\/(?:[\w.@+-]+\/)*[\w.@+-]+\/?/y;
  const LIGHT_KEYS = new Set(['err', 'warn', 'ok']);

  function build(rules, flags = 'gi') {
    const src = rules.map(([k, re]) => `(?<${k}>${re.source})`).join('|');
    // Semua aturan kata memakai 'i'; aturan lain aman tanpa beda huruf besar/kecil kecuali method (dicek ulang)
    return new RegExp(src, flags);
  }
  const RX_FULL = build(RULES_FULL);
  const RX_LIGHT = build(RULES_FULL.filter(r => LIGHT_KEYS.has(r[0])));
  // Aturan sesudah 'http', dicoba di posisi yang sama bila GUARDS.http menolak (mis. "200 ms")
  const RX_AFTER_HTTP = build(RULES_FULL.slice(RULES_FULL.findIndex(r => r[0] === 'http') + 1), 'iy');
  const COLORS = Object.fromEntries(RULES_FULL.map(([k, , c]) => [k, c]));

  function httpColor(code) {
    const c = code.charCodeAt(0) - 48;
    return c === 2 ? GRN : c === 3 ? CYN : c === 4 ? YEL : c === 5 ? RED : INFO;
  }

  function keyOf(m) {
    for (const k in m.groups) if (m.groups[k] !== undefined) return k;
    return null;
  }

  function colorize(text, rx) {
    if (!text || !/[A-Za-z0-9\/~.]/.test(text)) return text;
    rx.lastIndex = 0;
    let out = '', last = 0, m;
    while ((m = rx.exec(text)) !== null) {
      if (m[0].length === 0) { rx.lastIndex++; continue; }
      const at = m.index;
      let key = keyOf(m);
      if (key === 'http' && !GUARDS.http(text, at)) {
        RX_AFTER_HTTP.lastIndex = at;
        m = RX_AFTER_HTTP.exec(text);
        key = m && keyOf(m);
      }
      if (key === 'path') {
        RX_PATH.lastIndex = at;
        m = GUARDS.path(text, at) ? RX_PATH.exec(text) : null;
      }
      if (!m) { rx.lastIndex = at + 1; continue; }
      rx.lastIndex = at + m[0].length;
      if (key === 'method' && m[0] !== m[0].toUpperCase()) continue; // "get /" bukan method HTTP
      const col = key === 'http' ? httpColor(m[0]) : COLORS[key];
      if (!col) continue;
      out += text.slice(last, m.index) + E + col[0] + 'm' + m[0] + E + col[1] + 'm';
      last = m.index + m[0].length;
    }
    return last === 0 ? text : out + text.slice(last);
  }

  // Apakah parameter SGR ini membuat warna latar depan non-bawaan?
  function applySgr(st, params) {
    const p = params === '' ? ['0'] : params.split(/[;:]/);
    for (let i = 0; i < p.length; i++) {
      const n = parseInt(p[i] || '0', 10);
      if (n === 0) { st.fg = false; st.bold = false; }
      else if (n === 39) st.fg = false;
      else if (n === 1 || n === 2) st.bold = true;
      else if (n === 22) st.bold = false;
      else if ((n >= 30 && n <= 37) || (n >= 90 && n <= 97)) st.fg = true;
      else if (n === 38) { st.fg = true; i += (p[i + 1] === '5' ? 2 : p[i + 1] === '2' ? 4 : 0); }
      else if (n === 48) { i += (p[i + 1] === '5' ? 2 : p[i + 1] === '2' ? 4 : 0); }
      else if (n === 7) st.inv = true;
      else if (n === 27) st.inv = false;
    }
    if (p.length === 1 && (p[0] === '0' || p[0] === '')) st.inv = false;
  }

  window.GoShellHighlight = {
    create() {
      const st = {
        level: 'off',      // off | light | full
        esc: 0,            // 0 teks, 1 setelah ESC, 2 CSI, 3 string (OSC/DCS/APC/PM/SOS), 4 ESC di dalam string, 5 ESC + intermediate
        csi: '',
        fg: false, inv: false, alt: false, bold: false,
      };
      function process(data) {
        if (st.level === 'off' && !st.esc && !data.includes('\x1b')) return data; // jalur cepat
        const rx = st.level === 'full' ? RX_FULL : RX_LIGHT;
        let out = '', text = '';
        const flush = () => {
          if (!text) return;
          // Teks yang sudah diberi warna/tebal/inversi oleh server dibiarkan apa adanya
          out += (st.level !== 'off' && !st.fg && !st.inv && !st.bold && !st.alt) ? colorize(text, rx) : text;
          text = '';
        };
        for (let i = 0; i < data.length; i++) {
          const ch = data[i];
          switch (st.esc) {
            case 0:
              if (ch === '\x1b') { flush(); st.esc = 1; out += ch; }
              else if (ch === '\x9b') { flush(); st.esc = 2; st.csi = ''; out += ch; }
              else text += ch;
              break;
            case 1:
              out += ch;
              if (ch === '[') { st.esc = 2; st.csi = ''; }
              else if (ch === ']' || ch === 'P' || ch === '_' || ch === '^' || ch === 'X') st.esc = 3;
              else if (ch >= ' ' && ch <= '/') st.esc = 5;
              else st.esc = 0;
              break;
            case 2:
              out += ch;
              if (ch >= '@' && ch <= '~') {
                const c = st.csi;
                if (ch === 'm' && !/^[<=>?]/.test(c)) applySgr(st, c);
                else if ((ch === 'h' || ch === 'l') && /^\?(?:1049|1047|47)(?:;|$)/.test(c)) st.alt = ch === 'h';
                st.esc = 0;
              } else st.csi += ch;
              break;
            case 3:
              out += ch;
              if (ch === '\x07') st.esc = 0;
              else if (ch === '\x1b') st.esc = 4;
              break;
            case 4:
              out += ch;
              st.esc = ch === '\\' ? 0 : 3;
              break;
            case 5:
              out += ch;
              if (!(ch >= ' ' && ch <= '/')) st.esc = 0;
              break;
          }
        }
        flush();
        return out;
      }
      return {
        process,
        setLevel(l) { st.level = l === 'full' || l === 'light' ? l : 'off'; },
        get level() { return st.level; },
        reset() { st.esc = 0; st.csi = ''; st.fg = false; st.inv = false; st.alt = false; st.bold = false; },
      };
    },
  };
})();
