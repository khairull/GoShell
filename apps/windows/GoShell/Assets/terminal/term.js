// Terminal GoShell (Windows): xterm.js + jembatan WebView2 ke ConPTY di C#.
// Autocomplete diporting dari Autocomplete.swift (versi macOS).
(() => {
  const host = window.chrome.webview;
  const post = (o) => host.postMessage(o);
  const el = document.getElementById('term');
  const acEl = document.getElementById('ac');

  const term = new Terminal({
    fontFamily: '"Cascadia Mono", "Cascadia Code", Consolas, monospace',
    fontSize: 13.5, lineHeight: 1.12, cursorBlink: true, scrollback: 10000,
    allowProposedApi: true, allowTransparency: true, macOptionIsMeta: false, rightClickSelectsWord: false,
    windowsMode: true,
  });
  // Sorot Otomatis (highlight.js): hanya mengubah warna tampilan, data asli tidak berubah
  const hl = window.GoShellHighlight ? window.GoShellHighlight.create() : { process: (d) => d, setLevel() {}, reset() {} };
  const fit = new FitAddon.FitAddon();
  term.loadAddon(fit);
  // Tautan di output: Ctrl+klik membuka di browser (C# hanya mengizinkan http/https)
  if (window.WebLinksAddon) {
    term.loadAddon(new WebLinksAddon.WebLinksAddon((e, uri) => { if (e.ctrlKey) post({ t: 'link', u: uri }); }));
  }
  const search = window.SearchAddon ? new SearchAddon.SearchAddon() : null;
  if (search) term.loadAddon(search);
  term.open(el);

  let lastSize = '';
  const refit = () => {
    try { fit.fit(); } catch (_) {}
    const s = term.cols + 'x' + term.rows;
    if (s !== lastSize) { lastSize = s; post({ t: 'resize', cols: term.cols, rows: term.rows }); }
  };
  new ResizeObserver(refit).observe(el);

  // ---- Autocomplete ----
  const ac = {
    enabled: true, hostId: '', history: [], snippets: [], common: [],
    buffer: '', tracking: true, dismissed: false, items: [], index: 0, timer: 0,
  };

  const isAlt = () => term.buffer.active.type === 'alternate';

  // Ketikan benar-benar tampil di layar? Prompt password tidak meng-echo → tidak ada saran & tidak disimpan.
  function isEchoed(typed) {
    if (!typed) return false;
    const b = term.buffer.active;
    const line = b.getLine(b.baseY + b.cursorY);
    if (!line) return false;
    const before = line.translateToString(false, 0, b.cursorX);
    const n = Math.max(1, Math.min(typed.length, b.cursorX));
    return before.endsWith(typed.slice(-n));
  }

  function consume(data) {
    let text = data;
    // Balasan otomatis terminal (laporan posisi kursor, atribut perangkat, fokus) bukan ketikan
    if (/^(\x1b\[\??[\d;]*[Rcn]|\x1b\[[IO]|\x1b\][^\x07]*\x07)+$/.test(text)) return;
    if (text.includes('\x1b[200~') || text.includes('\x1b[201~')) {
      text = text.replaceAll('\x1b[200~', '').replaceAll('\x1b[201~', '');
    } else if (text.startsWith('\x1b')) {
      // Panah, Home/End, dsb.: isi baris tidak bisa dipastikan lagi sampai Enter
      ac.tracking = false; hide(); return;
    }
    for (const ch of text) {
      const c = ch.codePointAt(0);
      if (c === 0x0d || c === 0x0a) commit();
      else if (c === 0x7f || c === 0x08) ac.buffer = Array.from(ac.buffer).slice(0, -1).join('');
      else if (c === 0x03 || c === 0x15 || c === 0x04) reset();
      else if (c === 0x17) { ac.buffer = ac.buffer.replace(/\s+$/, '').replace(/\S+$/, ''); }
      else if (c === 0x09) ac.tracking = false;
      else if (c < 0x20) ac.tracking = false;
      else ac.buffer += ch;
    }
    ac.dismissed = false;
    clearTimeout(ac.timer);
    ac.timer = setTimeout(refresh, 70);
  }

  // Perintah yang tampak memuat rahasia tidak disimpan ke riwayat (padanan CommandHistory.LooksSecret di C#)
  const SECRET = new RegExp([
    String.raw`(^|\s)-p\S`,
    String.raw`--?(password|passwd|pass|token|secret|api[-_]?key)(=|\s)`,
    String.raw`\b(password|passwd|pwd|token|secret|api[-_]?key|access[-_]?key|private[-_]?key)\s*[=:]`,
    String.raw`\b[A-Z0-9_]*(PASSWORD|PASSWD|TOKEN|SECRET|API_KEY|ACCESS_KEY)[A-Z0-9_]*=`,
    String.raw`:\/\/[^/\s:@]+:[^@\s]+@`,
    String.raw`\b(AKIA|ASIA)[A-Z0-9]{16}\b`,
    String.raw`\bgh[pousr]_[A-Za-z0-9]{20,}`,
    String.raw`\bBearer\s+\S{12,}`,
  ].join('|'), 'i');
  const looksSecret = (cmd) => SECRET.test(cmd);

  function reset() { ac.buffer = ''; ac.tracking = true; ac.dismissed = false; hide(); }

  function commit() {
    if (ac.tracking && isEchoed(ac.buffer) && !isAlt()) {
      const cmd = ac.buffer.trim();
      if (cmd.length >= 2 && !ac.buffer.startsWith(' ') && !looksSecret(cmd)) {
        ac.history = [cmd, ...ac.history.filter((h) => h !== cmd)].slice(0, 500);
        post({ t: 'hist', cmd: ac.buffer });
      }
    }
    reset();
  }

  function suggestions(typed) {
    const pool = [
      ...ac.history.map((t) => ({ text: t, kind: 'history' })),
      ...ac.snippets.map((s) => ({ text: s.command, kind: 'snippet', label: s.label })),
      ...ac.common.map((t) => ({ text: t, kind: 'command' })),
    ];
    const seen = new Set(), out = [];
    const take = (s) => { if (out.length < 6 && s.text !== typed && !seen.has(s.text)) { seen.add(s.text); out.push(s); } };
    const low = typed.toLowerCase();
    pool.filter((s) => s.text.startsWith(typed)).forEach(take);
    pool.filter((s) => s.text.toLowerCase().startsWith(low)).forEach(take);
    if (typed.length >= 3) {
      pool.filter((s) => s.text.toLowerCase().includes(low)).forEach(take);
      pool.filter((s) => s.kind === 'snippet' && (s.label || '').toLowerCase().includes(low)).forEach(take);
    }
    return out;
  }

  function refresh() {
    if (!ac.enabled || !ac.tracking || ac.dismissed || !ac.buffer.trim() || isAlt() || !isEchoed(ac.buffer)) { hide(); return; }
    const next = suggestions(ac.buffer);
    if (next.map((s) => s.kind + s.text).join('\n') !== ac.items.map((s) => s.kind + s.text).join('\n')) ac.index = 0;
    ac.items = next;
    render();
  }

  function hide() {
    clearTimeout(ac.timer);
    if (ac.items.length) { ac.items = []; render(); }
  }

  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const kindIcon = { history: '', snippet: '', command: '' };
  const kindColor = { history: '#5B9CF5', snippet: '#9D7CF2', command: '#3FD0B4' };

  function render() {
    if (!ac.items.length) { acEl.style.display = 'none'; return; }
    const typed = ac.buffer;
    acEl.innerHTML = ac.items.map((s, i) => {
      const match = s.text.startsWith(typed) ? `<b>${esc(typed)}</b>${esc(s.text.slice(typed.length))}` : esc(s.text);
      const label = s.kind === 'snippet' ? (s.label || 'Snippet') : s.kind === 'history' ? 'Riwayat' : '';
      return `<div class="row${i === ac.index ? ' sel' : ''}" data-i="${i}">
        <span class="ico" style="color:${kindColor[s.kind]};background:${kindColor[s.kind]}26">${kindIcon[s.kind]}</span>
        <span class="txt">${match}</span><span class="lbl">${esc(label)}</span></div>`;
    }).join('') + `<div class="foot"><span><kbd>Tab</kbd>terima</span><span><kbd>↑↓</kbd>pilih</span><span><kbd>Esc</kbd>tutup</span></div>`;
    acEl.style.display = 'block';
    // Posisi di bawah kursor; naik ke atas jika mepet bawah
    const screen = el.querySelector('.xterm-screen');
    const cw = screen.clientWidth / term.cols, ch = screen.clientHeight / term.rows;
    const b = term.buffer.active;
    const pane = document.body.getBoundingClientRect();
    const h = acEl.offsetHeight, w = 440;
    const x = Math.min(Math.max(10, 10 + b.cursorX * cw - 14), Math.max(10, pane.width - w - 12));
    const below = 6 + (b.cursorY + 1) * ch + 4;
    const y = below + h > pane.height - 8 ? Math.max(4, 6 + b.cursorY * ch - h - 4) : below;
    acEl.style.left = x + 'px';
    acEl.style.top = y + 'px';
  }

  acEl.addEventListener('mousedown', (e) => {
    const row = e.target.closest('.row');
    if (row) { e.preventDefault(); accept(+row.dataset.i); }
  });
  acEl.addEventListener('mousemove', (e) => {
    const row = e.target.closest('.row');
    if (row && +row.dataset.i !== ac.index) { ac.index = +row.dataset.i; render(); }
  });

  function accept(i) {
    const s = ac.items[i];
    if (!s) return;
    const typed = ac.buffer;
    hide();
    // Ctrl-U kosongkan baris, lalu ketik saran lengkap (jika bukan lanjutan ketikan)
    term.input(s.text.startsWith(typed) ? s.text.slice(typed.length) : '\x15' + s.text, true);
    term.focus();
  }

  // Mode terminal: linux = perilaku PuTTY/Termius (bawaan), false = gaya Windows Terminal
  const mode = { linux: true, lastCopy: '', lastCopyAt: 0 };

  // Ambil teks terseleksi yang bersih (hilangkan spasi padding kanan dari ConPTY, pertahankan indentasi kiri)
  function getCleanSelection() {
    if (!term.hasSelection()) return '';
    const raw = term.getSelection();
    if (!raw) return '';
    return raw.replace(/\r\n/g, '\n').replace(/[ \t]+$/gm, '');
  }

  function copySelection(force = false) {
    const s = getCleanSelection();
    if (!s) return;
    const now = Date.now();
    // Cegah duplikasi dari event beruntun (mouseup + onSelectionChange) dalam 250ms,
    // tetapi tetap izinkan menyalin ulang teks yang sama di lain waktu.
    if (!force && s === mode.lastCopy && (now - mode.lastCopyAt) < 250) return;
    mode.lastCopy = s;
    mode.lastCopyAt = now;
    post({ t: 'copy', s });
  }

  // ---- Cari di terminal (Ctrl+Shift+F) ----
  const find = {
    box: document.getElementById('find'), q: document.getElementById('find-q'), count: document.getElementById('find-count'),
    caseBtn: document.getElementById('find-case'), reBtn: document.getElementById('find-re'),
    caseSensitive: false, regex: false,
  };
  const findOpts = () => ({
    caseSensitive: find.caseSensitive, regex: find.regex, incremental: false,
    decorations: { matchBackground: '#7c5cff55', matchOverviewRuler: '#7c5cff', activeMatchBackground: '#ff9f1c', activeMatchColorOverviewRuler: '#ff9f1c' },
  });
  function doFind(back) {
    if (!search) return;
    const q = find.q.value;
    if (!q) { search.clearDecorations(); find.count.textContent = ''; return; }
    let ok = false;
    try { ok = back ? search.findPrevious(q, findOpts()) : search.findNext(q, findOpts()); } catch (_) { ok = false; }
    if (!ok) find.count.textContent = 'Tidak ada';
  }
  if (search && search.onDidChangeResults) {
    search.onDidChangeResults((r) => {
      if (!find.q.value) { find.count.textContent = ''; return; }
      find.count.textContent = r.resultCount === 0 ? 'Tidak ada' : (r.resultIndex >= 0 ? (r.resultIndex + 1) + ' / ' : '') + r.resultCount + (r.resultCount >= 1000 ? '+' : '');
    });
  }
  function openFind() {
    if (!search) return;
    find.box.classList.add('show');
    const sel = term.hasSelection() ? term.getSelection() : '';
    if (sel && !sel.includes('\n')) find.q.value = sel;
    find.q.focus(); find.q.select();
    if (find.q.value) doFind(false);
  }
  function closeFind() {
    find.box.classList.remove('show');
    if (search) search.clearDecorations();
    term.clearSelection();
    term.focus();
  }
  find.q.addEventListener('input', () => { term.clearSelection(); doFind(false); });
  find.q.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); doFind(e.shiftKey); }
    else if (e.key === 'Escape') { e.preventDefault(); closeFind(); }
    else if (e.key === 'F3') { e.preventDefault(); doFind(e.shiftKey); }
  });
  find.caseBtn.addEventListener('click', () => { find.caseSensitive = !find.caseSensitive; find.caseBtn.classList.toggle('on', find.caseSensitive); doFind(false); });
  find.reBtn.addEventListener('click', () => { find.regex = !find.regex; find.reBtn.classList.toggle('on', find.regex); doFind(false); });
  document.getElementById('find-prev').addEventListener('click', () => doFind(true));
  document.getElementById('find-next').addEventListener('click', () => doFind(false));
  document.getElementById('find-close').addEventListener('click', closeFind);

  // ---- Keyboard ----
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== 'keydown') return true;
    const mod = e.ctrlKey || e.altKey || e.metaKey;
    if (ac.items.length && !mod && !e.shiftKey) {
      if (e.key === 'Tab' || e.key === 'ArrowRight') { e.preventDefault(); accept(ac.index); return false; }
      if (e.key === 'ArrowDown') { e.preventDefault(); ac.index = (ac.index + 1) % ac.items.length; render(); return false; }
      if (e.key === 'ArrowUp') { e.preventDefault(); ac.index = (ac.index - 1 + ac.items.length) % ac.items.length; render(); return false; }
      if (e.key === 'Escape') { e.preventDefault(); ac.dismissed = true; hide(); return false; }
    }
    // Salin / tempel. Mode Linux (PuTTY/Termius): Ctrl+C & Ctrl+V selalu ke shell, salin/tempel lewat
    // Ctrl+Shift+C/V atau Ctrl/Shift+Insert. Mode Windows: Ctrl+C menyalin bila ada blok, Ctrl+V menempel.
    const isC = e.key === 'c' || e.key === 'C', isV = e.key === 'v' || e.key === 'V';
    if (e.ctrlKey && e.shiftKey && !e.altKey && isC) { if (term.hasSelection()) copySelection(true); e.preventDefault(); return false; }
    if (e.ctrlKey && e.shiftKey && !e.altKey && isV) { e.preventDefault(); post({ t: 'paste' }); return false; }
    if (!mode.linux) {
      if (e.ctrlKey && !e.altKey && isC && term.hasSelection()) { copySelection(true); term.clearSelection(); e.preventDefault(); return false; }
      if (e.ctrlKey && !e.altKey && isV) { e.preventDefault(); post({ t: 'paste' }); return false; }
    }
    if (e.ctrlKey && e.key === 'Insert') { if (term.hasSelection()) copySelection(true); return false; }
    if (e.shiftKey && e.key === 'Insert') { post({ t: 'paste' }); return false; }
    // Pintasan app (diteruskan ke C#)
    if (e.ctrlKey && e.key === 'Tab') { e.preventDefault(); post({ t: 'key', k: e.shiftKey ? 'prevTab' : 'nextTab' }); return false; }
    if (e.ctrlKey && e.shiftKey && /^Digit[0-9]$/.test(e.code)) { e.preventDefault(); post({ t: 'key', k: 'tab' + e.code.slice(5) }); return false; }
    // Skrinsut (Ctrl+Shift+S terminal, +Alt seluruh jendela). Tanpa ini xterm mengirim Ctrl+S (XOFF) ke shell.
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyS') { e.preventDefault(); post({ t: 'key', k: e.altKey ? 'shotWindow' : 'shot' }); return false; }
    if (e.ctrlKey && e.shiftKey && (e.key === 'W' || e.key === 'w')) { e.preventDefault(); post({ t: 'key', k: 'close' }); return false; }
    if (e.ctrlKey && e.shiftKey && (e.key === 'L' || e.key === 'l')) { e.preventDefault(); post({ t: 'key', k: 'lock' }); return false; }
    if (e.ctrlKey && e.shiftKey && (e.key === 'B' || e.key === 'b')) { e.preventDefault(); post({ t: 'key', k: 'sidebar' }); return false; }
    if (e.ctrlKey && e.shiftKey && (e.key === 'K' || e.key === 'k')) { e.preventDefault(); post({ t: 'key', k: 'dictionary' }); return false; }
    if (e.ctrlKey && e.shiftKey && (e.key === 'F' || e.key === 'f')) { e.preventDefault(); openFind(); return false; }
    if (e.ctrlKey && (e.key === '=' || e.key === '+')) { e.preventDefault(); zoom(1); return false; }
    if (e.ctrlKey && e.key === '-') { e.preventDefault(); zoom(-1); return false; }
    if (e.ctrlKey && e.key === '0') { e.preventDefault(); zoom(0); return false; }
    return true;
  });

  function zoom(d) {
    term.options.fontSize = d === 0 ? 13.5 : Math.min(32, Math.max(8, term.options.fontSize + d));
    refit();
    post({ t: 'zoom', size: term.options.fontSize }); // disimpan & diterapkan ke tab lain
  }

  function applyLook(m) {
    const o = term.options;
    if (m.fontFamily && o.fontFamily !== m.fontFamily) o.fontFamily = m.fontFamily;
    if (m.fontSize && o.fontSize !== m.fontSize) o.fontSize = m.fontSize;
    if (m.lineHeight && o.lineHeight !== m.lineHeight) o.lineHeight = m.lineHeight;
    if (m.fontWeight && o.fontWeight !== m.fontWeight) o.fontWeight = m.fontWeight;
    if (m.fontWeightBold && o.fontWeightBold !== m.fontWeightBold) o.fontWeightBold = m.fontWeightBold;
    o.drawBoldTextInBrightColors = m.boldBright !== false;
    hl.setLevel(m.highlight);
    document.body.classList.toggle('glow', !!m.glow);
    // Font baru bisa belum termuat: ukur ulang setelah siap agar lebar kolom tepat
    (document.fonts && document.fonts.ready ? document.fonts.ready : Promise.resolve()).then(() => refit());
    refit();
  }

  // Balasan otomatis terminal ke server (bukan ketikan pengguna): laporan posisi kursor (CPR/DECXCPR),
  // atribut perangkat (DA1/DA2/DA3), laporan mode (DECRPM), fokus masuk/keluar, warna OSC, DCS/XTVERSION/DECRQSS,
  // APC, query Kitty keyboard, laporan ukuran jendela, serta laporan mouse SGR. Tetap dikirim ke server panel ini,
  // tetapi TIDAK ikut broadcast ke panel lain. Khusus Shift/Ctrl/Alt+F3 (yang juga mengirim ESC[1;xR), tetap dianggap
  // ketikan pengguna bila tombol F3 baru saja ditekan.
  let lastF3 = 0;
  el.addEventListener('keydown', (e) => { if (e.key === 'F3') lastF3 = Date.now(); }, true);
  const AUTO_REPLY = /^(?:\x1b\[\??\d+;\d+R|\x1b\[\??\d+n|\x1b\[[?>=]?[\d;]*c|\x1b\[[IO]|\x1b\[\??[\d;]*\$y|\x1b\[\d+(?:;\d+)*t|\x1b\[\?\d+u|\x1b\[<\d+;\d+;\d+[Mm]|\x1b\][\d;]*[^\x07\x1b]*(?:\x07|\x1b\\)|\x1bP[^\x1b]*\x1b\\|\x1b_[^\x1b]*\x1b\\)+$/;
  // Teks baris kursor saat ini (termasuk baris yang terbungkus), tanpa spasi kanan
  function currentLine() {
    try {
      const b = term.buffer.active;
      let y = b.baseY + b.cursorY;
      let line = b.getLine(y);
      while (line && line.isWrapped && y > 0) { y--; line = b.getLine(y); }
      let s = '';
      for (let i = y; i <= b.baseY + b.cursorY; i++) { const l = b.getLine(i); if (l) s += l.translateToString(true); }
      return s.slice(-1000);
    } catch (_) { return ''; }
  }
  term.onData((d) => {
    const isF3Combo = (Date.now() - lastF3) < 80 && /^\x1b\[1;[2-8]R$/.test(d);
    const auto = !isF3Combo && AUTO_REPLY.test(d);
    // Saat Enter: kirim baris layar (prompt + perintah) — dipakai pengaman auto-isi sudo
    if (!auto) agentHideFlush(); // AGEN-AI: pengguna mengetik → tampilkan gema asli yang sedang disembunyikan
    post({ t: 'in', d, auto, line: (!auto && d.indexOf('\r') >= 0) ? currentLine() : undefined });
    if (!auto) consume(d);
  });
  // Seret-lepas file dari Explorer: host (C#) mendapat path aslinya lewat postMessageWithAdditionalObjects
  const stopDrag = (e) => { e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'; };
  document.addEventListener('dragover', stopDrag);
  document.addEventListener('drop', (e) => {
    e.preventDefault();
    const files = e.dataTransfer && e.dataTransfer.files;
    if (files && files.length && host.postMessageWithAdditionalObjects) host.postMessageWithAdditionalObjects({ t: 'drop' }, files);
  });

  // OSC 7 (file://host/folder): folder kerja shell, dipakai SFTP "ikut terminal"
  term.parser.registerOscHandler(7, (data) => {
    try {
      const u = new URL(data);
      if (u.protocol === 'file:') post({ t: 'cwd', path: decodeURIComponent(u.pathname) || '/' });
    } catch (_) {}
    return true;
  });

  // AGEN-AI: penanda selesai perintah agen AI (OSC 133 C/D + nonce acak per perintah).
  // Output = isi layar antara penanda C dan D (dibaca dari buffer xterm, bukan aliran mentah ConPTY).
  const agent = { nonce: '', start: null, hide: null };
  // Gema baris pembungkus (printf penanda + { perintah }) disembunyikan: semua output sejak GoShell mengetik sampai
  // penanda C diterima adalah gema baris itu. Diganti satu baris rapi: perintah yang disetujui + catatan redup.
  // Pengaman: bila penanda tidak datang (shell bukan POSIX, Ctrl+C) atau pengguna mengetik, output asli ditampilkan.
  function agentHideFlush() {
    const h = agent.hide;
    if (!h) return;
    agent.hide = null;
    clearTimeout(h.timer);
    if (h.buf) term.write(hl.process(h.buf));
  }
  function agentOut(d) {
    const h = agent.hide;
    if (!h) return false;
    h.buf += d;
    const i = h.buf.indexOf('\x1b]133;C;' + agent.nonce);
    if (i < 0) { if (h.buf.length > 65536) agentHideFlush(); return true; }
    agent.hide = null;
    clearTimeout(h.timer);
    const echo = h.buf.slice(0, i);
    // Mode terminal yang diubah shell di sela gema (mis. bracketed paste ?2004l) tetap diteruskan
    const modes = (echo.match(/\x1b\[\?[0-9;]*[hl]/g) || []).join('');
    let line = h.show ? h.show.split('\n').join('\r\n> ') : '';
    if (h.note) line += (line ? '  ' : '') + '\x1b[2m# ' + h.note + '\x1b[22m';
    term.write(modes + line + '\r\n');
    term.write(hl.process(h.buf.slice(i)));
    return true;
  }
  function agentLines(from, to) {
    const b = term.buffer.active;
    const out = [];
    for (let y = from; y <= to; y++) {
      const l = b.getLine(y);
      if (!l) continue;
      let s = l.translateToString(true);
      if (y === to && b.baseY + b.cursorY === to) s = s.slice(0, b.cursorX).replace(/\s+$/, '');
      if (l.isWrapped && out.length) out[out.length - 1] += s; else out.push(s);
    }
    while (out.length && out[out.length - 1] === '') out.pop();
    return out.join('\n');
  }
  term.parser.registerOscHandler(133, (data) => {
    const p = data.split(';');
    if (!agent.nonce) return false;
    if (p[0] === 'C' && p[1] === agent.nonce) {
      if (agent.start) agent.start.dispose();
      agent.start = term.registerMarker(0);
      return true;
    }
    if (p[0] === 'D' && p[2] === agent.nonce) {
      const b = term.buffer.active;
      const end = b.baseY + b.cursorY;
      let from = agent.start && !agent.start.isDisposed ? agent.start.line : 0;
      let truncated = !agent.start || agent.start.isDisposed;
      if (end - from > 3000) { from = end - 3000; truncated = true; }
      post({ t: 'agentDone', nonce: agent.nonce, code: p[1] || '', text: agentLines(from, end), truncated });
      if (agent.start) agent.start.dispose();
      agent.nonce = ''; agent.start = null;
      return true;
    }
    return false;
  });

  // Fokus panel (split pane): beri tahu app agar panel ini menjadi sesi aktif
  if (term.textarea) term.textarea.addEventListener('focus', () => post({ t: 'focused' }));
  term.onTitleChange((s) => post({ t: 'title', s }));
  term.onScroll(() => { if (ac.items.length) render(); });

  // Mouse mode Linux (PuTTY/Termius): blok = salin otomatis, klik kanan / klik tengah = tempel,
  // Shift + klik kanan = menu. Mode Windows: klik kanan = menu.
  let dragging = false;
  let selCopyTimer = 0;
  el.addEventListener('mousedown', (e) => {
    if (e.button === 0) dragging = true;
    // Klik tengah: cegah autoscroll browser, tempel seperti di X11/PuTTY
    if (e.button === 1 && mode.linux) { e.preventDefault(); post({ t: 'paste' }); }
  });
  // Dengarkan mouseup pada window agar drag yang berakhir di luar area #term tetap tersalin utuh,
  // dan tunggu 30ms agar SelectionService xterm.js menyelesaikan seleksi akhir (termasuk double/triple-click).
  window.addEventListener('mouseup', (e) => {
    if (e.button !== 0 || !dragging) return;
    dragging = false;
    if (!mode.linux) return;
    clearTimeout(selCopyTimer);
    selCopyTimer = setTimeout(() => copySelection(false), 30);
  });
  term.onSelectionChange(() => {
    if (!term.hasSelection()) { mode.lastCopy = ''; return; }
    if (!mode.linux || dragging) return;
    clearTimeout(selCopyTimer);
    selCopyTimer = setTimeout(() => copySelection(false), 80);
  });
  el.addEventListener('auxclick', (e) => { if (e.button === 1) e.preventDefault(); });
  el.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    if (mode.linux && !e.shiftKey) { post({ t: 'paste' }); return; }
    post({ t: 'menu', x: e.clientX, y: e.clientY, sel: term.hasSelection() });
  });

  function applyTheme(m) {
    // Gunakan latar transparan di xterm agar watermark # GoShell di belakang teks terlihat halus sesuai tema
    term.options.theme = Object.assign({}, m.theme, { background: 'rgba(0,0,0,0)' });
    const r = document.documentElement.style;
    r.setProperty('--bg', m.theme.background);
    r.setProperty('--fg', m.theme.foreground);
    r.setProperty('--accent', m.theme.cursor);
    r.setProperty('--wm-op', m.light ? '0.11' : '0.09');
    r.setProperty('--wm-filter', m.light ? 'saturate(0.85) contrast(1.05)' : 'saturate(0.95) brightness(1.05)');
    r.setProperty('--panel', m.light ? 'rgba(255,255,255,.96)' : 'rgba(22,26,34,.96)');
    r.setProperty('--stroke', m.light ? 'rgba(0,0,0,.09)' : 'rgba(255,255,255,.09)');
    r.setProperty('--sel', m.light ? 'rgba(0,0,0,.07)' : 'rgba(255,255,255,.08)');
  }

  host.addEventListener('message', (e) => {
    const m = e.data;
    switch (m.t) {
      case 'out': if (!agentOut(m.d)) term.write(hl.process(m.d)); if (ac.items.length) setTimeout(render, 0); break;
      case 'theme': applyTheme(m); break;
      case 'look': applyLook(m); break;
      case 'cfg':
        ac.enabled = m.enabled; ac.hostId = m.hostId; ac.history = m.history || []; ac.snippets = m.snippets || [];
        mode.linux = m.linuxMode !== false;
        if (m.common) ac.common = m.common;
        if (!ac.enabled) hide();
        break;
      case 'input': term.input(m.d, true); break;
      case 'paste': if (m.d) term.paste(m.d); term.focus(); break;
      case 'selectAll': term.selectAll(); break;
      case 'find': openFind(); break;
      case 'copySel': if (term.hasSelection()) copySelection(true); break;
      case 'reset': if (agent.hide) clearTimeout(agent.hide.timer); agent.hide = null; term.reset(); hl.reset(); reset(); break;
      case 'focus': term.focus(); refit(); break;
      case 'fit': refit(); break;
      case 'acceptAc': if (ac.items.length) accept(ac.index); break;
      // AGEN-AI
      case 'agentExpect':
        agentHideFlush();
        agent.nonce = m.nonce || ''; if (agent.start) agent.start.dispose(); agent.start = null;
        if (agent.nonce && (m.show || m.note))
          agent.hide = { buf: '', show: m.show || '', note: m.note || '', timer: setTimeout(agentHideFlush, 5000) };
        break;
      case 'shotText': { // skrinsut terminal: baris yang terlihat di viewport
        const vb = term.buffer.active;
        post({ t: 'shotText', id: m.id, text: agentLines(vb.viewportY, vb.viewportY + term.rows - 1) });
        break;
      }
      case 'agentRead': {
        const bb = term.buffer.active;
        const end = bb.baseY + bb.cursorY;
        post({ t: 'agentScreen', id: m.id, text: agentLines(Math.max(0, end - (m.lines || 100) + 1), end) });
        break;
      }
    }
  });

  requestAnimationFrame(() => {
    refit();
    post({ t: 'ready', cols: term.cols, rows: term.rows });
    term.focus();
  });
})();
