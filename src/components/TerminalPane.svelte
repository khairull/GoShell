<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { Channel, invoke } from '@tauri-apps/api/core';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import { WebLinksAddon } from '@xterm/addon-web-links';
  import { Zap, Search, RotateCw, X, Circle, Maximize2, Square, ShieldAlert, Check } from '@lucide/svelte';
  import '@xterm/xterm/css/xterm.css';
  import '../lib/highlight.js';
  import type { ApiError, GoShellHighlighter, Preferences, Tab, TerminalEvent } from '../lib/types';
  import { errorText } from '../lib/types';
  import { canReconnect, needsPasteConfirmation, prepareReconnect, safeLink, autoReply } from '../lib/terminal';
  import { isMac } from '../lib/platform';
  import { isSecretPrompt, lineBeforeCursor } from '../lib/inputHistory';
  import { registerScreen } from '../lib/shots';

  let {
    tab,
    preferences,
    active,
    visible,
    showHeader = false,
    broadcastTargets = [],
    confirmRecording,
    onfocus,
    onstate,
    oncommand,
    onfontsizechange,
    requestTrust,
    confirmPaste,
    onerror,
    onscreenshot,
  }: {
    tab: Tab;
    preferences: Preferences;
    active: boolean;
    visible: boolean;
    showHeader?: boolean;
    broadcastTargets?: string[];
    confirmRecording: () => Promise<boolean>;
    onfocus: () => void;
    onstate: (state: Tab['state']) => void;
    oncommand?: (cmd: string) => void;
    onfontsizechange?: (next: number) => void;
    requestTrust: (error: ApiError) => Promise<boolean>;
    confirmPaste: (text: string) => Promise<boolean>;
    onerror: (text: string) => void;
    /** Skrinsut tab ini (menu klik kanan). */
    onscreenshot?: () => void;
  } = $props();

  let element: HTMLDivElement;
  let paneElement = $state<HTMLElement>();
  /** Teks layar yang terlihat (bukan scrollback) untuk skrinsut terminal. */
  function visibleText(): string {
    if (!term) return '';
    const buf = term.buffer.active;
    const lines: string[] = [];
    for (let i = 0; i < term.rows; i++) lines.push(buf.getLine(buf.viewportY + i)?.translateToString(true) ?? '');
    while (lines.length && !lines[lines.length - 1].trim()) lines.pop();
    return lines.join('\n');
  }
  const unregisterScreen = registerScreen({
    tabId: untrack(() => tab.id),
    sessionId: () => sessionId,
    element: () => paneElement,
    visibleText,
  });
  let term: Terminal | undefined;
  let fit: FitAddon | undefined;
  let highlighter: GoShellHighlighter | undefined;
  let utf8Decoder = new TextDecoder('utf-8', { fatal: false });

  let sessionId = $state('');
  let pendingId = '';
  let fixedUsed = false;
  let currentAttempt = '';
  let destroyed = false;
  let opening = false;
  let lastAck = 0;
  let lastSize = '';
  let context = $state<{ x: number; y: number } | null>(null);
  let selection = '';
  let inputChain = Promise.resolve();
  let recording = $state(false);
  let recordBusy = $state(false);

  // SudoGuard UI states
  let sudoPromptReason = $state<string | null>(null);
  let sudoNotice = $state('');
  let sudoBusy = $state(false);
  let sudoNoticeTimer: ReturnType<typeof setTimeout> | undefined;

  function showSudoNotice(msg: string) {
    sudoNotice = msg;
    clearTimeout(sudoNoticeTimer);
    sudoNoticeTimer = setTimeout(() => {
      sudoNotice = '';
    }, 4500);
  }

  async function respondSudo(approve: boolean) {
    if (!sessionId || sudoBusy) return;
    sudoBusy = true;
    try {
      await invoke('terminal_sudo_respond', { sessionId, approve });
      sudoPromptReason = null;
      if (approve) showSudoNotice('Password sudo dikirim setelah konfirmasi.');
    } catch (e) {
      sudoPromptReason = null;
      onerror(errorText(e));
    } finally {
      sudoBusy = false;
      term?.focus();
    }
  }

  async function toggleRecording() {
    if (!sessionId || recordBusy) return;
    if (!recording && !(await confirmRecording())) return;
    recordBusy = true;
    try {
      await invoke(recording ? 'recording_stop' : 'recording_start', { sessionId });
      recording = !recording;
    } catch (e) {
      onerror(errorText(e));
    } finally {
      recordBusy = false;
    }
  }

  let connectionMessage = $state('');
  const terminalTheme = $derived(
    (tab.terminalTheme || preferences.terminalTheme || preferences.theme) as
      | 'dark'
      | 'light'
      | 'neon'
      | 'high-contrast'
      | 'hacker'
  );

  function colors(theme: 'dark' | 'light' | 'neon' | 'high-contrast' | 'hacker') {
    if (theme === 'light') {
      return { background: '#F4F6F9', foreground: '#1B1F24', cursor: '#139c83', selectionBackground: '#c7dfef' };
    }
    if (theme === 'neon') {
      return {
        background: '#090714',
        foreground: '#F1F5FF',
        cursor: '#FF4FD8',
        selectionBackground: '#3B1F5C',
        black: '#19142B',
        red: '#FF5C8A',
        green: '#4BFFB5',
        yellow: '#FFD166',
        blue: '#62A8FF',
        magenta: '#D96BFF',
        cyan: '#3FF5FF',
        white: '#F8FAFF',
      };
    }
    if (theme === 'high-contrast') {
      return {
        background: '#000000',
        foreground: '#FFFFFF',
        cursor: '#00FFCC',
        selectionBackground: '#264F78',
        black: '#000000',
        red: '#FF5555',
        green: '#50FA7B',
        yellow: '#F1FA8C',
        blue: '#66B2FF',
        magenta: '#FF79C6',
        cyan: '#8BE9FD',
        white: '#FFFFFF',
      };
    }
    if (theme === 'hacker') {
      return {
        background: '#030B05',
        foreground: '#44FF77',
        cursor: '#6BFF95',
        selectionBackground: '#134022',
        black: '#081C0E',
        red: '#FF6B6B',
        green: '#33FF66',
        yellow: '#C8FF4D',
        blue: '#2ED8A3',
        magenta: '#7DFF9B',
        cyan: '#4BFFCC',
        white: '#C8FFE0',
      };
    }
    return {
      background: '#0B0E13',
      foreground: '#E6EDF3',
      cursor: '#3FD0B4',
      selectionBackground: '#354a62',
      black: '#1c222d',
      red: '#ed8492',
      green: '#77deb8',
      yellow: '#eac285',
      blue: '#81aff9',
      magenta: '#cba4f4',
      cyan: '#80d5df',
      white: '#e3e8ef',
    };
  }

  let searchOpen = $state(false);
  let searchQuery = $state('');
  let searchRow = -1;
  let searchFound = $state(true);

  function find(previous = false) {
    if (!term || !searchQuery) return;
    const buffer = term.buffer.active,
      length = buffer.length,
      needle = searchQuery.toLowerCase();
    for (let i = 1; i <= length; i++) {
      const row = (searchRow + (previous ? -i : i) + length * 2) % length;
      const line = buffer.getLine(row)?.translateToString(true) ?? '';
      const column = line.toLowerCase().indexOf(needle);
      if (column >= 0) {
        searchRow = row;
        searchFound = true;
        const cells = buffer.getLine(row);
        let units = 0,
          start = 0,
          end = 0;
        if (cells) {
          for (let c = 0; c < cells.length; c++) {
            const cell = cells.getCell(c);
            if (!cell || cell.getWidth() === 0) continue;
            const text = cell.getChars() || ' ';
            if (units <= column) start = c;
            units += text.length;
            if (units >= column + searchQuery.length) {
              end = c + cell.getWidth();
              break;
            }
          }
        }
        term.select(start, row, Math.max(1, end - start));
        term.scrollToLine(row);
        return;
      }
    }
    searchFound = false;
  }

  function send(text: string, broadcast = true) {
    if (!sessionId || destroyed || tab.state !== 'connected') return;
    // Setelah riwayat dicatat (ia memeriksa peringatan ini); berlaku juga untuk broadcast dan panel CLI
    if (!autoReply.test(text)) sudoPromptReason = null;
    const encoder = new TextEncoder();
    const id = sessionId;
    inputChain = inputChain
      .then(async () => {
        const data = encoder.encode(text);
        for (let i = 0; i < data.length; i += 16384) {
          if (destroyed || sessionId !== id) return;
          await invoke('terminal_input', { sessionId: id, data: Array.from(data.subarray(i, i + 16384)) });
        }
      })
      .catch(e => onerror(errorText(e)));
    if (broadcast && broadcastTargets.includes(tab.id) && !autoReply.test(text))
      window.dispatchEvent(
        new CustomEvent('goshell:broadcast', { detail: { source: tab.id, targets: broadcastTargets, text } })
      );
  }

  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  async function copyClipboard(text: string) {
    if (!text) return;
    try {
      await invoke('clipboard_write', { text });
    } catch {
      await navigator.clipboard.writeText(text).catch(() => {});
    }
  }

  async function readClipboard(): Promise<string> {
    try {
      return await invoke<string>('clipboard_read');
    } catch {
      return await navigator.clipboard.readText();
    }
  }

  // Perintah panel CLI/snippet sudah dikirim App ke setiap tab tujuan; jangan disiarkan lagi oleh tab penerimanya
  let fromPanel = false;

  async function paste(text?: string, panel = false) {
    try {
      const data = text ?? (await readClipboard());
      if (data.length > 1024 * 1024) {
        onerror('Tempelan maksimal 1 MiB. Gunakan SFTP untuk berkas.');
        return;
      }
      if (preferences.confirmPaste && needsPasteConfirmation(data) && !(await confirmPaste(data))) return;
      fromPanel = panel;
      try {
        term?.paste(data); // onData terpanggil langsung di sini
      } finally {
        fromPanel = false;
      }
      term?.focus();
    } catch {
      onerror(isMac ? 'Clipboard tidak dapat dibaca. Coba ⌘V lagi.' : 'Clipboard tidak dapat dibaca. Gunakan Ctrl+Shift+V.');
    }
    context = null;
  }

  // Auto-Reconnect SSH (3x cepat: 3s, 6s, 10s + 3x tiap 60s)
  const RECONNECT_SCHEDULE = [3, 6, 10, 60, 60, 60];
  let reconnectAttempt = $state(0);
  let reconnectCountdown = $state(0);
  let reconnectTimer: ReturnType<typeof setInterval> | undefined;

  function stopAutoReconnect() {
    clearInterval(reconnectTimer);
    reconnectTimer = undefined;
    reconnectCountdown = 0;
  }

  function scheduleAutoReconnect() {
    if (destroyed || tab.kind !== 'ssh' || reconnectAttempt >= RECONNECT_SCHEDULE.length) return;
    stopAutoReconnect();
    const delaySec = RECONNECT_SCHEDULE[reconnectAttempt];
    reconnectAttempt += 1;
    reconnectCountdown = delaySec;
    reconnectTimer = setInterval(() => {
      if (destroyed) {
        stopAutoReconnect();
        return;
      }
      reconnectCountdown -= 1;
      if (reconnectCountdown <= 0) {
        stopAutoReconnect();
        void connect();
      }
    }, 1000);
  }

  /** Lama tersambung sebelum penghitung percobaan sambung ulang dimulai lagi dari nol. */
  const STABLE_MS = 30_000;
  let connectedAt = 0;
  /** Layar sudah pernah dipakai sesi lain: rapikan sebelum sambungan baru menulis. */
  let used = false;

  async function connect() {
    stopAutoReconnect();
    if (opening || destroyed || !term) return;
    opening = true;
    if (used) await prepareReconnect(term);
    used = true;
    if (destroyed) {
      opening = false;
      return;
    }
    connectionMessage = 'Menghubungkan sesi…';
    sudoPromptReason = null;
    highlighter?.reset();
    utf8Decoder = new TextDecoder('utf-8', { fatal: false });
    onstate('connecting');
    // AGEN-AI: tab agen selalu memakai ID sesi tetap (= ID tab, untuk kill switch); tab server yang dibuka agen
    // memakai ID sesi dari hub hanya pada pembukaan pertama.
    const fixedId = tab.sessionId && (tab.kind.startsWith('agent:') || !fixedUsed) ? tab.sessionId : '';
    fixedUsed = true;
    const attemptId = fixedId || crypto.randomUUID();
    pendingId = currentAttempt = attemptId;
    lastAck = 0;
    lastSize = '';
    let ended = false;
    const output = new Channel<TerminalEvent>();
    output.onmessage = event => {
      if (destroyed || !term || currentAttempt !== attemptId) return;
      if (event.type === 'recording') {
        recording = event.active;
        if (event.error) onerror(event.error);
        return;
      }
      if (event.type === 'sudoPrompt') {
        sudoPromptReason = event.reason;
        return;
      }
      if (event.type === 'sudoNotice') {
        sudoPromptReason = null;
        showSudoNotice(event.message);
        return;
      }
      if (event.type === 'data') {
        connectionMessage = '';
        const rawBytes = new Uint8Array(event.data);
        const onWritten = () => {
          if (destroyed || currentAttempt !== attemptId) return;
          lastAck = event.seq;
          if (sessionId) void invoke('terminal_ack', { sessionId, seq: event.seq }).catch(() => {});
        };
        if (preferences.highlightMode !== 'off' && highlighter) {
          const decoded = utf8Decoder.decode(rawBytes, { stream: true });
          term.write(highlighter.process(decoded), onWritten);
        } else {
          term.write(rawBytes, onWritten);
        }
      } else {
        ended = true;
        recording = false;
        sudoPromptReason = null;
        onstate(event.error ? 'error' : 'closed');
        connectionMessage = event.error
          ? 'Sesi berakhir: ' + event.error.replace(/[\x00-\x1f\x7f]/g, '')
          : 'Sesi ditutup' + (event.exit_code !== null ? ` · exit ${event.exit_code}` : '');
        sessionId = '';
        if (connectedAt && Date.now() - connectedAt >= STABLE_MS) reconnectAttempt = 0;
        connectedAt = 0;
        if (event.error && tab.kind === 'ssh') {
          scheduleAutoReconnect();
        }
      }
    };
    try {
      const id = await invoke<string>('terminal_open', {
        request: {
          kind: tab.kind,
          hostId: tab.hostId ?? null,
          cols: term.cols,
          rows: term.rows,
          requestId: attemptId,
          autoSudo: preferences.autoSudo,
          ...tab.options,
        },
        output,
      });
      if (destroyed || ended) {
        void invoke('terminal_close', { sessionId: id }).catch(() => {});
        return;
      }
      sessionId = id;
      connectedAt = Date.now();
      stopAutoReconnect();
      if (lastAck) void invoke('terminal_ack', { sessionId, seq: lastAck }).catch(() => {});
      connectionMessage = '';
      onstate('connected');
      refit();
      // Tab yang dibuka di latar (mis. tab server yang dibuka Agen AI) tidak boleh merebut fokus keyboard
      if (active) term.focus();
    } catch (e) {
      const error = e as ApiError;
      if (!destroyed && error.code === 'unknown_host' && (await requestTrust(error))) {
        // Sesi belum pernah terbuka: percobaan ulang setelah fingerprint dipercaya tetap memakai ID sesi tetap
        if (fixedId) fixedUsed = false;
        queueMicrotask(() => void connect());
        return;
      }
      if (!destroyed) {
        onstate('error');
        connectionMessage = errorText(e).replace(/[\x00-\x1f\x7f]/g, '');
        if (tab.kind === 'ssh' && canReconnect(error.code)) {
          scheduleAutoReconnect();
        }
      }
    } finally {
      opening = false;
      if (pendingId === attemptId) pendingId = '';
    }
  }

  function refit() {
    if (!fit || !term || !element?.clientWidth || !element.clientHeight) return;
    fit.fit();
    const size = `${term.cols}:${term.rows}`;
    if (sessionId && size !== lastSize) {
      lastSize = size;
      void invoke('terminal_resize', { sessionId, cols: term.cols, rows: term.rows }).catch(() => {});
    }
  }

  $effect(() => {
    const fontSize = preferences.fontSize;
    const palette = colors(terminalTheme);
    const hlMode = preferences.highlightMode;
    if (highlighter) {
      highlighter.setLevel(hlMode);
    }
    if (term) {
      term.options.fontSize = fontSize;
      term.options.theme = palette;
      requestAnimationFrame(refit);
    }
    if (active && visible)
      requestAnimationFrame(() => {
        refit();
        term?.focus();
      });
  });

  onMount(() => {
    highlighter = window.GoShellHighlight?.create();
    highlighter?.setLevel(preferences.highlightMode);
    term = new Terminal({
      fontFamily: '"JetBrains Mono", "JetBrains Mono NL Nerd Font Mono", "DejaVu Sans Mono", monospace',
      fontSize: preferences.fontSize,
      lineHeight: 1.12,
      fontWeight: 'normal',
      fontWeightBold: 'bold',
      cursorBlink: true,
      scrollback: 10000,
      allowProposedApi: false,
      convertEol: false,
      // macOS: Option bertindak sebagai Alt/Meta (Esc+) agar pintasan Alt di Nano/Bash/Emacs berfungsi;
      // Option+klik memaksa seleksi teks walau aplikasi (htop, mc) memakai mode mouse.
      macOptionIsMeta: isMac,
      macOptionClickForcesSelection: isMac,
      theme: colors(terminalTheme),
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(
      new WebLinksAddon((event, uri) => {
        event.preventDefault();
        if (safeLink(uri)) void invoke('open_external', { url: uri }).catch(e => onerror(errorText(e)));
      })
    );
    term.open(element);
    refit();
    let cmdBuf = '';
    let secretInput = false;
    const atSecretPrompt = (typed = '') =>
      !!sudoPromptReason || (!!term && isSecretPrompt(lineBeforeCursor(term.buffer.active), typed));
    const recordInputHistory = (text: string) => {
      if (text.startsWith('\x1b')) {
        secretInput ||= atSecretPrompt(cmdBuf);
        cmdBuf = '';
        return;
      }
      for (const ch of text) {
        // Dinilai di awal ketikan dan saat Enter: prompt bisa muncul belakangan atau tergeser output lain
        if (!cmdBuf) secretInput ||= atSecretPrompt();
        if (ch === '\r' || ch === '\n') {
          const line = cmdBuf.trim();
          const secret = secretInput || atSecretPrompt(cmdBuf);
          cmdBuf = '';
          secretInput = false;
          if (
            line.length >= 2 &&
            line.length <= 512 &&
            !secret &&
            !/(password|passwd|secret|token|passphrase)/i.test(line)
          ) {
            oncommand?.(line);
          }
        } else if (ch === '\x03' || ch === '\x15') {
          cmdBuf = '';
          if (ch === '\x03') secretInput = false;
        } else if (ch === '\x7f' || ch === '\x08') {
          cmdBuf = cmdBuf.slice(0, -1);
        } else if (ch >= ' ' && cmdBuf.length < 512) {
          cmdBuf += ch;
        }
      }
    };
    const input = term.onData(text => {
      // Balasan otomatis (mis. laporan fokus) bukan ketikan: jangan menutup peringatan atau menyentuh riwayat
      if (!autoReply.test(text)) {
        recordInputHistory(text);
      }
      send(text, !fromPanel);
    });
    const select = term.onSelectionChange(() => {
      selection = term?.getSelection() ?? '';
      clearTimeout(copyTimer);
      if (preferences.copyOnSelect && selection) {
        const snapshot = selection;
        copyTimer = setTimeout(() => {
          if (!destroyed) void copyClipboard(snapshot);
        }, 75);
      }
    });
    term.attachCustomKeyEventHandler(event => {
      if (event.type !== 'keydown') return true;
      // macOS: pintasan aplikasi memakai ⌘ (salin/tempel/cari/zoom); Ctrl selalu diteruskan ke terminal.
      if (isMac && event.metaKey) {
        const k = event.key.toLowerCase();
        if (!event.shiftKey && !event.altKey && (k === '+' || k === '=')) {
          event.preventDefault();
          onfontsizechange?.(Math.min(22, Number((preferences.fontSize + 1).toFixed(1))));
        } else if (!event.shiftKey && !event.altKey && k === '-') {
          event.preventDefault();
          onfontsizechange?.(Math.max(11, Number((preferences.fontSize - 1).toFixed(1))));
        } else if (!event.shiftKey && !event.altKey && k === '0') {
          event.preventDefault();
          onfontsizechange?.(13.5);
        } else if (k === 'f') {
          event.preventDefault();
          searchOpen = !searchOpen;
        } else if (!event.shiftKey && k === 'c') {
          event.preventDefault();
          if (term?.hasSelection()) void copyClipboard(term.getSelection());
        } else if (!event.shiftKey && k === 'v') {
          // Biarkan menu Edit › Paste bawaan memicu event `paste` (ditangani onPaste di bawah); menanganinya di sini
          // juga berisiko tempelan ganda.
          return false;
        } else if (!event.shiftKey && k === 'a') {
          event.preventDefault();
          term?.selectAll();
        }
        // ⌘ lain (⌘K, ⌘T, ⌘W, ⌘Q, …) milik aplikasi/menu, tidak dikirim ke shell
        return false;
      }
      if (event.ctrlKey && !event.shiftKey && !event.altKey && (event.key === '+' || event.key === '=')) {
        event.preventDefault();
        onfontsizechange?.(Math.min(22, Number((preferences.fontSize + 1).toFixed(1))));
        return false;
      }
      if (event.ctrlKey && !event.shiftKey && !event.altKey && event.key === '-') {
        event.preventDefault();
        onfontsizechange?.(Math.max(11, Number((preferences.fontSize - 1).toFixed(1))));
        return false;
      }
      if (event.ctrlKey && !event.shiftKey && !event.altKey && event.key === '0') {
        event.preventDefault();
        onfontsizechange?.(13.5);
        return false;
      }
      if (event.ctrlKey && event.shiftKey && event.key === 'Enter') return false;
      // Ctrl+Shift+S (+Alt) = skrinsut (ditangani App); tanpa ini xterm mengirim Ctrl+S (XOFF) ke shell
      if (!isMac && event.ctrlKey && event.shiftKey && ['k', 's', 'h', 'p'].includes(event.key.toLowerCase())) return false;
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        searchOpen = !searchOpen;
        return false;
      }
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'c') {
        if (term?.hasSelection()) void copyClipboard(term.getSelection());
        return false;
      }
      if ((event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'v') || (event.shiftKey && event.key === 'Insert')) {
        event.preventDefault();
        void paste();
        return false;
      }
      if (event.ctrlKey && event.key === 'Insert') {
        if (selection) void copyClipboard(selection);
        return false;
      }
      return true;
    });
    const onPaste = (event: ClipboardEvent) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      void paste(event.clipboardData?.getData('text/plain') ?? '');
    };
    element.addEventListener('paste', onPaste, true);
    const resize = new ResizeObserver(refit);
    resize.observe(element);

    const customInput = (event: Event) => {
      const { id, text } = (event as CustomEvent<{ id: string; text: string }>).detail;
      if (id === tab.id) void paste(text);
    };
    const customRaw = (event: Event) => {
      const { id, sequence } = (event as CustomEvent<{ id: string; sequence: string }>).detail;
      if (id === tab.id) {
        send(sequence, false);
        term?.focus();
      }
    };
    const customCommand = (event: Event) => {
      const { id, text, execute } = (event as CustomEvent<{ id: string; text: string; execute: boolean }>).detail;
      if (id === tab.id) {
        if (execute) {
          const line = text.trim();
          if (line.length >= 2 && line.length <= 512 && !atSecretPrompt()) oncommand?.(line);
          send(text + '\r', false);
          term?.focus();
        } else {
          void paste(text, true);
        }
      }
    };
    const receiveBroadcast = (event: Event) => {
      const d = (event as CustomEvent<{ source: string; targets: string[]; text: string }>).detail;
      if (d.source !== tab.id && d.targets.includes(tab.id)) send(d.text, false);
    };

    window.addEventListener('goshell:broadcast', receiveBroadcast);
    window.addEventListener('goshell:terminal-input', customInput);
    window.addEventListener('goshell:terminal-raw', customRaw);
    window.addEventListener('goshell:terminal-command', customCommand);
    void connect();

    return () => {
      input.dispose();
      select.dispose();
      resize.disconnect();
      element.removeEventListener('paste', onPaste, true);
      window.removeEventListener('goshell:terminal-input', customInput);
      window.removeEventListener('goshell:terminal-raw', customRaw);
      window.removeEventListener('goshell:terminal-command', customCommand);
      window.removeEventListener('goshell:broadcast', receiveBroadcast);
    };
  });

  onDestroy(() => {
    unregisterScreen();
    destroyed = true;
    stopAutoReconnect();
    clearTimeout(copyTimer);
    clearTimeout(sudoNoticeTimer);
    if (sessionId || pendingId) void invoke('terminal_close', { sessionId: sessionId || pendingId }).catch(() => {});
    sessionId = '';
    term?.dispose();
  });
</script>

<section
  bind:this={paneElement}
  class="terminal-pane"
  class:focused={active}
  class:hidden={!visible}
  class:single={!showHeader}
  style={`--terminal-bg:${colors(terminalTheme).background}`}
  aria-label={`Terminal ${tab.title}`}
>
  {#if showHeader}
    <div class="terminal-pane-header">
      <button class="terminal-focus" onclick={onfocus}>
        <Circle size={7} fill={tab.state === 'connected' ? 'var(--accent)' : 'var(--muted)'} stroke="none" />
        {tab.title}
        <span>{tab.kind === 'ssh' ? 'SSH' : tab.kind.startsWith('agent:') ? 'AGEN AI' : tab.kind.toUpperCase()}</span>
      </button>
      <div class="terminal-actions">
        {@render recordButton()}
        <button class="icon-button" aria-label="Cari di terminal" onclick={() => (searchOpen = !searchOpen)}>
          <Search size={14} />
        </button>
        <button
          class="icon-button"
          aria-label="Fokus terminal"
          onclick={() => {
            onfocus();
            term?.focus();
          }}
        >
          <Maximize2 size={14} />
        </button>
        {#if tab.state === 'closed' || tab.state === 'error'}
          <button class="icon-button" aria-label="Hubungkan ulang" onclick={connect}><RotateCw size={14} /></button>
        {/if}
      </div>
    </div>
  {:else}
    <div class="terminal-floating-tools" class:recording aria-label="Kontrol terminal">
      {@render recordButton()}
      <button class="icon-button" aria-label="Cari di terminal" title={isMac ? 'Cari · ⌘F' : 'Cari · Ctrl+Shift+F'} onclick={() => (searchOpen = !searchOpen)}>
        <Search size={14} />
      </button>
      {#if tab.state === 'closed' || tab.state === 'error'}
        <button class="icon-button" aria-label="Hubungkan ulang" title="Hubungkan ulang" onclick={connect}>
          <RotateCw size={14} />
        </button>
      {/if}
    </div>
  {/if}

  {#if searchOpen}
    <form
      class="terminal-search"
      onsubmit={e => {
        e.preventDefault();
        find();
      }}
    >
      <Search size={15} />
      <input
        aria-label="Teks pencarian terminal"
        bind:value={searchQuery}
        oninput={() => {
          searchRow = -1;
          searchFound = true;
        }}
        placeholder="Cari di scrollback…"
        onkeydown={e => {
          if (e.key === 'Escape') {
            searchOpen = false;
            term?.focus();
          }
        }}
      />
      {#if !searchFound}<span>Tidak ditemukan</span>{/if}
      <button type="button" onclick={() => find(true)}>Sebelumnya</button>
      <button type="submit">Berikutnya</button>
      <button type="button" aria-label="Tutup pencarian terminal" onclick={() => (searchOpen = false)}><X size={14} /></button>
    </form>
  {/if}

  {#if sudoPromptReason}
    <div class="sudo-bar" role="alert">
      <ShieldAlert size={15} />
      <span><strong>SudoGuard:</strong> Konfirmasi pengisian password sudo karena {sudoPromptReason}.</span>
      <div class="row-actions">
        <button class="button primary small" disabled={sudoBusy} onclick={() => void respondSudo(true)}>
          <Check size={13} />Isi Password Sudo
        </button>
        <button class="button secondary small" disabled={sudoBusy} onclick={() => void respondSudo(false)}>
          Tolak
        </button>
      </div>
    </div>
  {/if}

  <div class="terminal-watermark" aria-hidden="true"># GoShell</div>

  <div
    bind:this={element!}
    class="terminal-surface"
    role="application"
    aria-label="Terminal interaktif"
    tabindex="-1"
    onfocusin={onfocus}
    oncontextmenu={event => {
      event.preventDefault();
      onfocus();
      if (preferences.rightClickPaste && !event.shiftKey) void paste();
      else context = { x: Math.min(event.clientX, window.innerWidth - 210), y: Math.min(event.clientY, window.innerHeight - 160) };
    }}
  ></div>

  {#if sudoNotice}
    <div class="terminal-notice" role="status">{sudoNotice}</div>
  {:else if reconnectCountdown > 0}
    <div class="terminal-notice error" style="display:flex;align-items:center;gap:10px;justify-content:space-between" role="status">
      <span>{connectionMessage} · Menyambung ulang ({reconnectAttempt}/{RECONNECT_SCHEDULE.length}) dalam {reconnectCountdown} dtk…</span>
      <span class="row-actions">
        <button class="button primary small" onclick={() => { stopAutoReconnect(); void connect(); }}>Sambung Sekarang</button>
        <button class="button secondary small" onclick={stopAutoReconnect}>Hentikan</button>
      </span>
    </div>
  {:else if connectionMessage}
    <div class="terminal-notice" class:error={tab.state === 'error'} role="status">{connectionMessage}</div>
  {/if}

  {#if context}
    <div class="context-menu" style={`left:${context.x}px;top:${context.y}px`} role="menu">
      <button
        role="menuitem"
        onclick={() => {
          if (selection) void copyClipboard(selection);
          context = null;
        }}
      >
        Salin seleksi <kbd>Ctrl⇧C</kbd>
      </button>
      <button role="menuitem" onclick={() => paste()}>Tempel <kbd>Ctrl⇧V</kbd></button>
      <button
        role="menuitem"
        onclick={() => {
          term?.clear();
          context = null;
        }}
      >
        Bersihkan tampilan
      </button>
      {#if onscreenshot}
        <button
          role="menuitem"
          onclick={() => {
            context = null;
            onscreenshot?.();
          }}
        >
          Skrinsut terminal <kbd>Ctrl⇧S</kbd>
        </button>
      {/if}
      <button role="menuitem" onclick={() => (context = null)}>Tutup menu</button>
    </div>
  {/if}
</section>

{#snippet recordButton()}
  {#if tab.kind === 'serial'}
    <button
      class="icon-button"
      aria-label="Kirim break serial"
      title="Kirim break serial 250 ms"
      onclick={() => invoke('terminal_break', { sessionId }).catch(e => onerror(errorText(e)))}
      disabled={tab.state !== 'connected'}
    >
      <Zap size={14} />
    </button>
  {/if}
  <button
    class="icon-button"
    class:recording
    aria-label={recording ? 'Hentikan rekaman' : 'Mulai rekaman'}
    title={recording ? 'Hentikan rekaman' : 'Rekam output terenkripsi'}
    disabled={tab.state !== 'connected' || recordBusy}
    onclick={toggleRecording}
  >
    {#if recording}<Square size={13} fill="currentColor" />{:else}<Circle size={13} />{/if}
  </button>
{/snippet}
