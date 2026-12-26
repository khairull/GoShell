<script lang="ts">
  import { isMac, mod, shortcut } from '../lib/platform';
  import { onMount, onDestroy } from 'svelte';
  import { Channel, invoke } from '@tauri-apps/api/core';
  import { keepEol } from '../lib/eol';
  import {
    Play,
    Pause,
    ArrowUp,
    ArrowUpRight,
    Download,
    File,
    FileCode2,
    Folder,
    FolderPlus,
    HardDrive,
    RefreshCw,
    Server,
    Upload,
    Check,
    ArrowDownUp,
    Link,
    Pencil,
    Trash2,
    Shield,
    Save,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import type { ApiError, FileEntry, Host, Transfer, TransferEvent } from '../lib/types';
  import { bytes, errorText } from '../lib/types';
  import { drafts, type SftpDraft } from '../lib/drafts';

  let {
    hosts,
    requestTrust,
    onerror,
    onsuccess = () => {},
    confirm,
  }: {
    hosts: Host[];
    requestTrust: (error: ApiError) => Promise<boolean>;
    onerror: (error: string) => void;
    onsuccess?: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let hostId = $state('');
  let sessionId = $state('');
  /** Host milik `sessionId`; pilihan di daftar (`hostId`) bisa sudah diganti tanpa menyambung ulang. */
  let sessionHost = $state('');
  let path = $state('/');
  let pathInput = $state('/');
  let files = $state<FileEntry[]>([]);
  let selected = $state<FileEntry | null>(null);
  let busy = $state(false);
  let transfers = $state<Transfer[]>([]);
  let folderDialog = $state(false);
  let folderName = $state('');
  let folderError = $state('');

  let localRoot = $state('');
  let localPath = $state('');
  let localBase = $state('');
  let localFiles = $state<FileEntry[]>([]);
  let localSelected = $state<FileEntry | null>(null);

  // SFTP Antar Server (Panel kiri dapat memilih PC Lokal atau Server SSH kedua)
  let leftSource = $state('local'); // 'local' atau host.id
  let leftSessionId = $state('');
  let leftPath = $state('/');
  let leftPathInput = $state('/');
  let leftFiles = $state<FileEntry[]>([]);
  let leftSelected = $state<FileEntry | null>(null);
  let leftBusy = $state(false);
  let relayBusy = $state(false);
  /** Transfer antar server tidak ada di antrean tersimpan, jadi dicatat terpisah. */
  let relays = $state<Transfer[]>([]);

  async function disconnectLeft() {
    if (!leftSessionId) return;
    const sid = leftSessionId;
    leftSessionId = '';
    leftFiles = [];
    leftSelected = null;
    await invoke('sftp_close', { sessionId: sid }).catch(() => {});
  }

  async function connectLeft(targetHostId: string) {
    await disconnectLeft();
    if (!targetHostId || targetHostId === 'local') {
      leftSource = 'local';
      return;
    }
    leftSource = targetHostId;
    leftBusy = true;
    try {
      const opened = await invoke<{ id: string; home: string }>('sftp_open', {
        hostId: targetHostId,
      });
      leftSessionId = opened.id;
      leftPath = opened.home || '/';
      leftPathInput = leftPath;
      await listLeft(leftPath);
    } catch (e) {
      if ((e as ApiError).challenge && (await requestTrust(e as ApiError))) {
        leftBusy = false;
        return connectLeft(targetHostId);
      }
      onerror(errorText(e));
      leftSource = 'local';
    } finally {
      leftBusy = false;
    }
  }

  async function listLeft(target = leftPath) {
    if (!leftSessionId) return;
    leftBusy = true;
    try {
      leftFiles = await invoke<FileEntry[]>('sftp_list', {
        sessionId: leftSessionId,
        path: target,
      });
      leftPath = target;
      leftPathInput = target;
      leftSelected = null;
    } catch (e) {
      onerror(errorText(e));
    } finally {
      leftBusy = false;
    }
  }

  function leftParent() {
    if (leftPath === '/') return;
    const next = leftPath.replace(/\/+$/, '').split('/').slice(0, -1).join('/') || '/';
    void listLeft(next);
  }

  async function relayTransfer(direction: 'left-to-right' | 'right-to-left') {
    if (!leftSessionId || !sessionId || relayBusy) return;
    const item = direction === 'left-to-right' ? leftSelected : selected;
    if (!item || item.isSymlink) return;
    const sourceSessionId = direction === 'left-to-right' ? leftSessionId : sessionId;
    const targetSessionId = direction === 'left-to-right' ? sessionId : leftSessionId;
    const targetDir = direction === 'left-to-right' ? path : leftPath;
    const tid = crypto.randomUUID();
    const label = `${item.name} (${direction === 'left-to-right' ? 'Kiri → Kanan' : 'Kanan → Kiri'})`;

    relayBusy = true;
    relays = [
      {
        id: tid,
        file: label,
        done: 0,
        total: Math.max(1, item.size || 1),
        folder: item.isDir,
        state: 'running',
      },
      ...relays,
    ];

    const channel = new Channel<TransferEvent>();
    channel.onmessage = ev => {
      relays = relays.map(t =>
        t.id === tid ? { ...t, done: ev.done, total: Math.max(1, ev.total || t.total), file: label } : t
      );
    };

    try {
      await invoke('sftp_relay_transfer', {
        sourceSessionId,
        sourcePath: item.path,
        targetSessionId,
        targetDir,
        folder: item.isDir,
        transferId: tid,
        output: channel,
      });
      relays = relays.map(t => (t.id === tid ? { ...t, state: 'done', done: t.total } : t));
      onsuccess(`Transfer antar server selesai: ${item.name}`);
      if (direction === 'left-to-right') await list(path);
      else await listLeft(leftPath);
    } catch (e) {
      const msg = errorText(e);
      const stopped = (e as ApiError).code === 'cancelled';
      relays = relays.map(t => (t.id === tid ? { ...t, state: 'error', error: stopped ? 'Dibatalkan' : msg } : t));
      if (!stopped) onerror(msg);
    } finally {
      relayBusy = false;
    }
  }

  // Built-in SFTP text editor (<= 1 MiB)
  let textEditorPath = $state<string | null>(null);
  let textEditorContent = $state('');
  let textEditorInitial = $state('');
  let textEditorBusy = $state(false);
  let textEditorHost = $state('');
  /** Penyimpanan terakhir gagal, mis. karena sambungan putus. */
  let textEditorFailed = $state(false);
  /** Suntingan yang terpotong penguncian vault. */
  let keptDrafts = $state.raw<SftpDraft[]>(drafts.sftp);
  /** Isi yang ditulis ke server: kotak teks mengubah CRLF menjadi LF. */
  const textEditorResult = $derived(keepEol(textEditorInitial, textEditorContent));
  const textEditorDirty = $derived(textEditorResult !== textEditorInitial);
  const canEditSelected = $derived(
    !!sessionId && !!selected && !selected.isDir && !selected.isSymlink && selected.size <= 1024 * 1024
  );

  async function openTextEditor(file: FileEntry) {
    if (!sessionId || file.isDir || file.isSymlink) return;
    if (file.size > 1024 * 1024) {
      onerror('Editor teks bawaan dibatasi maksimal 1 MiB. Unduh berkas untuk ukuran lebih besar.');
      return;
    }
    const kept = keptDrafts.find(d => d.hostId === sessionHost && d.path === file.path);
    if (kept) return openKeptDraft(kept);
    const host = sessionHost;
    textEditorBusy = true;
    try {
      const content = await invoke<string>('sftp_read_text', { sessionId, path: file.path });
      if (textEditorPath !== null) return;
      textEditorPath = file.path;
      textEditorHost = host;
      textEditorContent = content;
      textEditorInitial = content;
      textEditorFailed = false;
    } catch (e) {
      onerror(errorText(e));
    } finally {
      textEditorBusy = false;
    }
  }

  function openKeptDraft(d: SftpDraft) {
    textEditorPath = d.path;
    textEditorHost = d.hostId;
    textEditorContent = d.content;
    textEditorInitial = d.initial;
    textEditorFailed = false;
    keptDrafts = drafts.sftp = keptDrafts.filter(x => x !== d);
  }

  async function dropKeptDraft(d: SftpDraft) {
    if (!(await confirm('Buang suntingan?', `Suntingan ${d.path} yang belum disimpan akan dibuang.`))) return;
    keptDrafts = drafts.sftp = keptDrafts.filter(x => x !== d);
  }

  async function saveTextEditor() {
    if (!textEditorPath || textEditorBusy) return;
    if (!sessionId || sessionHost !== textEditorHost) {
      onerror(`Hubungkan dulu SFTP ke ${hosts.find(h => h.id === textEditorHost)?.label ?? 'server asal berkas ini'}, lalu simpan lagi.`);
      return;
    }
    textEditorBusy = true;
    try {
      // Berkas bisa diubah orang lain selagi editor terbuka: jangan ditimpa diam-diam
      const now = await invoke<string>('sftp_read_text', { sessionId, path: textEditorPath }).catch(() => null);
      textEditorFailed = now === null;
      if (
        now !== textEditorInitial &&
        now !== textEditorResult &&
        !(await confirm(
          now === null ? 'Berkas di server tidak bisa dibaca' : 'Berkas di server sudah berubah',
          now === null
            ? `${textEditorPath} mungkin sudah dihapus atau diganti, atau sambungannya putus. Tetap coba simpan? Bila batal, suntingan Anda tetap ada walau editor ditutup.`
            : `${textEditorPath} diubah di server sejak Anda membukanya. Menyimpan akan menimpa perubahan itu.`
        ))
      )
        return;
      const content = textEditorResult;
      await invoke('sftp_write_text', { sessionId, path: textEditorPath, content });
      textEditorInitial = content;
      textEditorFailed = false;
      onsuccess(`Berkas disimpan ke server: ${textEditorPath}`);
      await list(path);
    } catch (e) {
      textEditorFailed = true;
      onerror(errorText(e));
    } finally {
      textEditorBusy = false;
    }
  }

  async function closeTextEditor() {
    if (textEditorPath !== null && textEditorDirty && (textEditorFailed || !sessionId || sessionHost !== textEditorHost)) {
      // Belum bisa disimpan ke server asalnya: simpan dulu di sini, jangan dibuang
      keptDrafts = drafts.sftp = [...keptDrafts, { hostId: textEditorHost, path: textEditorPath, content: textEditorContent, initial: textEditorInitial }];
      textEditorPath = null;
      textEditorContent = textEditorInitial = '';
      return;
    }
    if (
      textEditorDirty &&
      !(await confirm(
        'Tutup editor tanpa menyimpan?',
        'Perubahan yang belum disimpan ke server akan dibuang.'
      ))
    ) {
      return;
    }
    textEditorPath = null;
    textEditorContent = '';
    textEditorInitial = '';
  }

  async function chooseLocal() {
    try {
      const r = await invoke<{ id: string; path: string; files: FileEntry[] } | null>('local_choose');
      if (r) {
        localRoot = r.id;
        localPath = localBase = r.path;
        localFiles = r.files;
        localSelected = null;
      }
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function listLocal(next: string) {
    try {
      localFiles = await invoke('local_list', { rootId: localRoot, path: next });
      localPath = next;
      localSelected = null;
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function localParent() {
    const next = '/' + localPath.split('/').filter(Boolean).slice(0, -1).join('/');
    void listLocal(next);
  }

  let operation = $state<'rename' | 'chmod' | null>(null);
  let operationValue = $state('');

  async function removeSelected() {
    if (
      !selected ||
      !(await confirm(
        'Hapus item di server?',
        selected.isDir
          ? 'Folder beserta seluruh isinya akan dihapus: ' + selected.path
          : 'Berkas ini akan dihapus: ' + selected.path
      ))
    )
      return;
    try {
      await invoke('sftp_remove', { sessionId, path: selected.path });
      await list();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function operate(e: SubmitEvent) {
    e.preventDefault();
    if (!selected) return;
    try {
      if (operation === 'rename') {
        if (!operationValue || /[/\\\x00-\x1f]/.test(operationValue) || ['.', '..'].includes(operationValue))
          throw Error('Gunakan satu nama berkas yang valid');
        await invoke('sftp_rename', {
          sessionId,
          from: selected.path,
          to: path.replace(/\/$/, '') + '/' + operationValue,
        });
      } else {
        if (!/^[0-7]{3,4}$/.test(operationValue)) throw Error('Gunakan izin oktal, contoh 644');
        await invoke('sftp_chmod', {
          sessionId,
          path: selected.path,
          mode: parseInt(operationValue, 8),
        });
      }
      operation = null;
      await list();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  let destroyed = false;

  async function connect() {
    if (!hostId || busy) return;
    busy = true;
    try {
      if (sessionId) {
        await invoke('sftp_close', { sessionId });
        sessionId = '';
      }
      const target = hostId;
      const session = await invoke<{ id: string; home: string }>('sftp_open', { hostId: target });
      if (destroyed) {
        await invoke('sftp_close', { sessionId: session.id });
        return;
      }
      sessionId = session.id;
      sessionHost = target;
      await list(session.home);
    } catch (e) {
      if ((e as ApiError).code === 'unknown_host' && (await requestTrust(e as ApiError))) {
        busy = false;
        return connect();
      }
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function list(next = path) {
    if (!sessionId) return;
    busy = true;
    try {
      const entries = await invoke<FileEntry[]>('sftp_list', { sessionId, path: next });
      if (!destroyed) {
        files = entries;
        path = next;
        pathInput = next;
        selected = null;
      }
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  function parent() {
    const parts = path.split('/').filter(Boolean);
    parts.pop();
    void list('/' + parts.join('/'));
  }

  let draining = false;
  let pollingJobs = false;
  let autoDrain = false;
  let jobsTimer: ReturnType<typeof setInterval>;
  let preparing = $state(false);

  async function refreshTransfers() {
    if (pollingJobs || destroyed) return;
    pollingJobs = true;
    try {
      transfers = await invoke('transfer_jobs');
    } catch {
    } finally {
      pollingJobs = false;
    }
    if (
      autoDrain &&
      !draining &&
      transfers.some(t => t.state === 'queued') &&
      !transfers.some(t => t.state === 'running')
    )
      void drain();
  }

  async function execute(id: string) {
    try {
      await invoke('transfer_run', { id });
    } catch (e) {
      if ((e as ApiError).challenge && (await requestTrust(e as ApiError))) {
        await invoke('transfer_run', { id }).catch(e => onerror(errorText(e)));
      } else if (!['cancelled', 'busy', 'locked'].includes((e as ApiError).code)) onerror(errorText(e));
    }
  }

  async function drain(id?: string) {
    if (draining || destroyed) return;
    draining = true;
    try {
      if (id) await execute(id);
      while (autoDrain && !destroyed) {
        transfers = await invoke('transfer_jobs');
        if (transfers.some(t => t.state === 'running')) break;
        const next = transfers.find(t => t.state === 'queued');
        if (!next) break;
        await execute(next.id);
      }
    } catch (e) {
      onerror(errorText(e));
    } finally {
      draining = false;
      void refreshTransfers();
    }
  }

  async function cancelTransfer(id: string) {
    try {
      await invoke('transfer_pause', { id });
      await refreshTransfers();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function pauseAll() {
    autoDrain = false;
    for (const t of transfers.filter(t => ['queued', 'running'].includes(t.state))) await cancelTransfer(t.id);
  }

  async function discard(t: Transfer) {
    if (
      !(await confirm(
        t.state === 'done' ? 'Hapus riwayat transfer?' : 'Batalkan dan hapus parsial?',
        t.state === 'done'
          ? 'Berkas hasil tetap disimpan.'
          : t.file + ' · berkas parsial transfer ini akan dibersihkan.'
      ))
    )
      return;
    try {
      await invoke('transfer_discard', { id: t.id, forgetRemote: false });
    } catch (e) {
      if (
        !t.upload ||
        !(await confirm(
          'Lupakan tanpa menghapus parsial remote?',
          errorText(e) + ' · staging tersembunyi di server dapat tertinggal.'
        ))
      )
        return;
      try {
        await invoke('transfer_discard', { id: t.id, forgetRemote: true });
      } catch (e) {
        onerror(errorText(e));
      }
    }
    await refreshTransfers();
  }

  async function transfer(direction: 'upload' | 'download', file?: FileEntry, localFile?: FileEntry, folder = false) {
    if (!sessionId || preparing) return;
    if (
      direction === 'upload' &&
      localFile &&
      files.some(f => f.name === localFile.name) &&
      !(await confirm(
        'Timpa item di server?',
        `"${localFile.name}" sudah ada di ${path}. Lanjutkan dan timpa?`
      ))
    ) {
      return;
    }
    preparing = true;
    try {
      const id = await invoke<string | null>('transfer_enqueue', {
        sessionId,
        upload: direction === 'upload',
        folder: folder || !!file?.isDir || !!localFile?.isDir,
        source: localFile?.path ?? null,
        rootId: localFile ? localRoot : null,
        remote: direction === 'upload' ? path : file!.path,
      });
      if (id) {
        autoDrain = true;
        await refreshTransfers();
        void drain();
      }
    } catch (e) {
      onerror(errorText(e));
    } finally {
      preparing = false;
    }
  }

  async function disconnect() {
    if (!sessionId) return;
    try {
      await invoke('sftp_close', { sessionId });
      sessionId = '';
      files = [];
      selected = null;
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    void refreshTransfers();
    jobsTimer = setInterval(refreshTransfers, 750);
  });

  async function mkdir(e: SubmitEvent) {
    e.preventDefault();
    folderError = '';
    if (!folderName.trim() || /[/\\\x00-\x1f]/.test(folderName) || ['.', '..'].includes(folderName)) {
      folderError = 'Gunakan satu nama folder tanpa pemisah path.';
      return;
    }
    try {
      await invoke('sftp_mkdir', { sessionId, path: path.replace(/\/$/, '') + '/' + folderName });
      folderDialog = false;
      folderName = '';
      await list();
    } catch (e) {
      folderError = errorText(e);
    }
  }

  onDestroy(() => {
    destroyed = true;
    if (textEditorPath !== null && textEditorDirty)
      drafts.sftp = [...keptDrafts, { hostId: textEditorHost, path: textEditorPath, content: textEditorContent, initial: textEditorInitial }];
    clearInterval(jobsTimer);
    autoDrain = false;
    if (sessionId) void invoke('sftp_close', { sessionId }).catch(() => {});
    if (leftSessionId) void invoke('sftp_close', { sessionId: leftSessionId }).catch(() => {});
  });
</script>

<div class="page-heading">
  <div>
    <div class="eyebrow">TRANSFER & EDIT BERKAS</div>
    <h1>SFTP</h1>
    <p>Berkas lokal {isMac ? 'Mac' : 'Linux'} dan server jarak jauh, dilengkapi editor teks langsung (`&le; 1 MiB`) serta antrean resume.</p>
  </div>
</div>

<div class="sftp-connect panel">
  <Server size={18} />
  <select bind:value={hostId} aria-label="Host SFTP">
    <option value="">Pilih host untuk membuka SFTP</option>
    {#each hosts as host}
      <option value={host.id}>{host.label || host.hostname} · {host.username}@{host.hostname}</option>
    {/each}
  </select>
  <button
    class="button primary"
    disabled={!hostId || busy || relayBusy || transfers.some(t => ['running', 'queued'].includes(t.state))}
    onclick={connect}
  >
    {busy ? 'Menghubungkan…' : sessionId ? 'Ganti koneksi' : 'Hubungkan'}<ArrowUpRight size={15} />
  </button>
  {#if sessionId}
    <button class="button secondary" disabled={relayBusy} onclick={disconnect}>Putuskan SFTP</button>
  {/if}
</div>

{#if textEditorPath === null}
  {#each keptDrafts as d (d)}
    <div class="notice">
      <span style="flex:1">Suntingan belum disimpan: <strong>{d.path}</strong> di {hosts.find(h => h.id === d.hostId)?.label ?? 'host yang sudah dihapus'}</span>
      {#if !sessionId || sessionHost !== d.hostId}<small class="muted">Hubungkan SFTP ke host ini untuk melanjutkan</small>{/if}
      <button class="button small primary" disabled={textEditorBusy || !sessionId || sessionHost !== d.hostId} onclick={() => openKeptDraft(d)}>Lanjutkan</button>
      <button class="button small secondary" onclick={() => void dropKeptDraft(d)}>Buang</button>
    </div>
  {/each}
{/if}
{#if preparing}<div class="notice">Menyiapkan rencana transfer dan memeriksa sumber…</div>{/if}

<div class="sftp-panels">
  <section class="file-panel panel local-panel">
    <div class="file-panel-heading">
      {#if leftSource === 'local'}<HardDrive size={17} />{:else}<Server size={17} />{/if}
      <select
        aria-label="Sumber panel kiri SFTP"
        style="flex:1;min-width:120px;height:28px;font-size:12px;padding:0 8px"
        value={leftSource}
        disabled={leftBusy || relayBusy}
        onchange={e => void connectLeft(e.currentTarget.value)}
      >
        <option value="local">Perangkat ini (Lokal)</option>
        {#each hosts as h}
          <option value={h.id}>Server: {h.label || h.hostname} ({h.username}@{h.hostname})</option>
        {/each}
      </select>
      <span class="badge" class:success={leftSource !== 'local' && !!leftSessionId} class:neutral={leftSource === 'local' || !leftSessionId}>
        {leftSource === 'local' ? 'Lokal' : leftSessionId ? 'Server' : 'Menghubungkan…'}
      </span>
    </div>
    {#if leftSource !== 'local'}
      <div class="file-toolbar">
        <button class="icon-button" aria-label="Folder induk server kiri" disabled={!leftSessionId || leftPath === '/'} onclick={leftParent}>
          <ArrowUp size={17} />
        </button>
        <form onsubmit={e => { e.preventDefault(); void listLeft(leftPathInput); }}>
          <input aria-label="Path server kiri" bind:value={leftPathInput} disabled={!leftSessionId} />
        </form>
        <button class="icon-button" aria-label="Muat ulang server kiri" disabled={!leftSessionId || leftBusy} onclick={() => void listLeft()}>
          <RefreshCw size={16} class={leftBusy ? 'spin' : ''} />
        </button>
      </div>
      {#if leftSessionId}
        <div class="file-list">
          <div class="file-table-heading"><span>Nama</span><span>Ukuran</span></div>
          {#each leftFiles as f}
            <button
              class="file-row"
              class:selected={leftSelected?.path === f.path}
              onclick={() => (leftSelected = f)}
              ondblclick={() => (f.isDir && !f.isSymlink ? listLeft(f.path) : undefined)}
            >
              <span>
                {#if f.isSymlink}<Link size={16} />{:else if f.isDir}<Folder size={17} />{:else}<File size={16} />{/if}
                {f.name}
              </span>
              <span>{f.isDir ? '—' : bytes(f.size)}</span>
            </button>
          {/each}
        </div>
        <div class="file-bottom">
          <span>{leftFiles.length} item</span>
          <button
            class="button primary small"
            disabled={!sessionId || !leftSelected || leftSelected.isSymlink || relayBusy}
            title="Transfer berkas/folder langsung ke server kanan via relay lokal sementara"
            onclick={() => void relayTransfer('left-to-right')}
          >
            <Upload size={14} />{relayBusy ? 'Mengirim…' : 'Kirim ke Kanan →'}
          </button>
        </div>
      {:else}
        <div class="compact-empty sftp-empty">
          <RefreshCw size={26} class="spin" />
          <p>Menghubungkan SFTP server kiri…</p>
        </div>
      {/if}
      <div class="local-note">{@render LockMark()} Transfer antar server lewat relay lokal sementara yang langsung dihapus.</div>
    {:else if localRoot}
      <div class="file-toolbar">
        <button class="icon-button" aria-label="Folder lokal induk" disabled={localPath === localBase} onclick={localParent}>
          <ArrowUp size={17} />
        </button>
        <input value={localPath} readonly aria-label="Folder lokal" />
        <button class="icon-button" aria-label="Pilih folder lokal" onclick={chooseLocal}><Folder size={17} /></button>
      </div>
      <div class="file-list">
        <div class="file-table-heading"><span>Nama</span><span>Ukuran</span></div>
        {#each localFiles as f}
          <button
            class="file-row"
            class:selected={localSelected?.path === f.path}
            onclick={() => (localSelected = f)}
            ondblclick={() => (f.isDir && !f.isSymlink ? listLocal(f.path) : undefined)}
          >
            <span>
              {#if f.isSymlink}<Link size={16} />{:else if f.isDir}<Folder size={17} />{:else}<File size={16} />{/if}
              {f.name}
            </span>
            <span>{f.isDir ? '—' : bytes(f.size)}</span>
          </button>
        {/each}
      </div>
      <div class="file-bottom">
        <span>{localFiles.length} item</span>
        <button
          class="button secondary small"
          disabled={!sessionId || !localSelected || localSelected.isSymlink}
          onclick={() => localSelected && transfer('upload', undefined, localSelected)}
        >
          <Upload size={14} />Unggah
        </button>
      </div>
    {:else}
      <div class="local-picker">
        <div class="large-icon"><HardDrive size={25} /></div>
        <h3>Folder lokal</h3>
        <p>Pilih folder di komputer {isMac ? 'Mac' : 'Linux'} Anda untuk menampilkan berkas.</p>
        <button class="button secondary" onclick={chooseLocal}><Folder size={16} />Pilih folder lokal</button>
        <button class="text-button" disabled={!sessionId} onclick={() => transfer('upload')}>Unggah berkas…</button>
        <button class="text-button" disabled={!sessionId} onclick={() => transfer('upload', undefined, undefined, true)}>Unggah folder…</button>
      </div>
    {/if}
    <div class="local-note">{@render LockMark()} Hanya berkas pada folder yang Anda izinkan yang diakses.</div>
  </section>

  <section class="file-panel panel">
    <div class="file-panel-heading">
      <Server size={17} />
      <strong>{hosts.find(h => h.id === hostId)?.label || 'Server'}</strong>
      <span class="badge" class:success={!!sessionId} class:neutral={!sessionId}>
        {sessionId ? 'Terhubung' : 'Belum terhubung'}
      </span>
    </div>
    <div class="file-toolbar">
      <button class="icon-button" aria-label="Folder induk" disabled={!sessionId || path === '/'} onclick={parent}>
        <ArrowUp size={17} />
      </button>
      <form onsubmit={e => { e.preventDefault(); void list(pathInput); }}>
        <input aria-label="Path server" bind:value={pathInput} disabled={!sessionId} />
      </form>
      <button class="icon-button" aria-label="Muat ulang folder" disabled={!sessionId || busy} onclick={() => list()}>
        <RefreshCw size={16} class={busy ? 'spin' : ''} />
      </button>
      <button class="icon-button" aria-label="Buat folder" disabled={!sessionId} onclick={() => (folderDialog = true)}>
        <FolderPlus size={17} />
      </button>
    </div>
    {#if sessionId}
      <div class="file-list">
        <div class="file-table-heading"><span>Nama</span><span>Ukuran</span></div>
        {#each files as file (file.path)}
          <button
            class="file-row"
            class:selected={selected?.path === file.path}
            onclick={() => (selected = file)}
            ondblclick={() =>
              file.isDir && !file.isSymlink
                ? list(file.path)
                : !file.isDir && !file.isSymlink
                  ? transfer('download', file)
                  : undefined}
          >
            <span>
              {#if file.isSymlink}<Link size={16} />{:else if file.isDir}<Folder size={17} class="folder-icon" />{:else}<File size={16} />{/if}
              {file.name}
            </span>
            <span>{file.isDir ? '—' : bytes(file.size)}</span>
          </button>
        {/each}
        {#if !files.length && !busy}
          <div class="compact-empty"><Folder size={28} /><p>Folder ini kosong.</p></div>
        {/if}
      </div>
      <div class="file-bottom">
        <span>{files.length} item</span>
        <div class="row-actions">
          <button
            class="button secondary small"
            title="Edit berkas teks langsung di server (<= 1 MiB)"
            disabled={!canEditSelected || textEditorBusy}
            onclick={() => selected && openTextEditor(selected)}
          >
            <FileCode2 size={14} />Edit Teks
          </button>
          <button
            class="icon-button"
            aria-label="Ganti nama item"
            disabled={!selected}
            onclick={() => {
              operation = 'rename';
              operationValue = selected?.name ?? '';
            }}
          >
            <Pencil size={14} />
          </button>
          <button
            class="icon-button"
            aria-label="Ubah izin item"
            disabled={!selected || selected.isSymlink}
            onclick={() => {
              operation = 'chmod';
              operationValue = ((selected?.permissions ?? 420) & 0o7777).toString(8);
            }}
          >
            <Shield size={14} />
          </button>
          <button class="icon-button danger-text" aria-label="Hapus item server" disabled={!selected} onclick={removeSelected}>
            <Trash2 size={14} />
          </button>
        </div>
        <div class="row-actions">
          {#if leftSource !== 'local' && leftSessionId}
            <button
              class="button small primary"
              disabled={!selected || selected.isSymlink || relayBusy}
              title="Transfer berkas/folder ke server kiri via relay lokal sementara"
              onclick={() => void relayTransfer('right-to-left')}
            >
              ← Kirim ke Kiri
            </button>
          {/if}
          <button
            class="button small secondary"
            disabled={!selected || selected.isSymlink}
            onclick={() => selected && transfer('download', selected)}
          >
            <Download size={14} />Unduh {selected?.isDir ? 'folder' : 'berkas'}
          </button>
        </div>
      </div>
    {:else}
      <div class="compact-empty sftp-empty">
        <Server size={34} />
        <h3>Server belum terhubung</h3>
        <p>Pilih host di atas untuk menjelajahi berkas.</p>
      </div>
    {/if}
  </section>
</div>

<section class="panel transfers-panel">
  <div class="section-heading">
    <h3><ArrowDownUp size={17} />Antrean transfer tersimpan</h3>
    <div class="row-actions">
      <button
        class="button secondary small"
        disabled={!transfers.some(t => t.state === 'queued')}
        onclick={() => {
          autoDrain = true;
          void drain();
        }}
      >
        <Play size={14} />Jalankan antrean
      </button>
      <button
        class="button secondary small"
        disabled={!transfers.some(t => ['queued', 'running'].includes(t.state))}
        onclick={pauseAll}
      >
        <Pause size={14} />Jeda antrean
      </button>
    </div>
  </div>
  <p class="settings-about">
    Antrean tersimpan pada perangkat ini. Lanjutkan setelah aplikasi dibuka kembali; sumber dan prefix parsial diperiksa sebelum resume. Tujuan yang sudah ada tidak ditimpa.
  </p>
  {#each relays as t (t.id)}
    <div class="transfer-row">
      <ArrowDownUp size={17} />
      <div class="transfer-info">
        <strong>{t.file}</strong>
        <div class="progress-track"><div style={`width:${t.total ? Math.min(100, (t.done / t.total) * 100) : 0}%`}></div></div>
        <span>{bytes(t.done)} / {bytes(t.total)}{t.error ? ` · ${t.error}` : ''}</span>
      </div>
      {#if t.state === 'running'}
        <span class="badge neutral">Berjalan</span>
        <button class="icon-button danger-text" aria-label="Batalkan transfer antar server" onclick={() => void invoke('transfer_cancel', { id: t.id }).catch(e => onerror(errorText(e)))}><Trash2 size={15} /></button>
      {:else}
        <span class={`badge ${t.state === 'done' ? 'success' : 'neutral'}`}>{t.state === 'done' ? 'Selesai' : 'Tidak selesai'}</span>
        <button class="icon-button danger-text" aria-label="Hapus riwayat transfer antar server" onclick={() => (relays = relays.filter(x => x.id !== t.id))}><Trash2 size={15} /></button>
      {/if}
    </div>
  {/each}
  {#if !transfers.length && !relays.length}<div class="transfer-empty">Transfer Anda akan muncul di sini.</div>{/if}
  {#each transfers as t (t.id)}
    <div class="transfer-row">
      <File size={17} />
      <div class="transfer-info">
        <strong>{t.upload ? '↑' : '↓'} {t.file}</strong>
        <div class="progress-track">
          <div style={`width:${t.total ? Math.min(100, (t.done / t.total) * 100) : t.state === 'done' ? 100 : 0}%`}></div>
        </div>
        <span>{bytes(t.done)} / {bytes(t.total)}{t.error ? ` · ${t.error}` : ''}</span>
      </div>
      {#if t.state === 'running' || t.state === 'queued'}
        <span class="badge neutral">{t.state === 'running' ? 'Berjalan' : 'Antre'}</span>
        <button class="icon-button" aria-label="Jeda transfer" onclick={() => cancelTransfer(t.id)}><Pause size={15} /></button>
      {:else if t.state === 'done'}
        <span class="badge success"><Check size={13} />Selesai</span>
      {:else}
        <span class="badge neutral">{t.state === 'paused' ? 'Dijeda' : 'Perlu diperiksa'}</span>
        <button class="button secondary small" disabled={transfers.some(t => t.state === 'running')} onclick={() => drain(t.id)}>
          <Play size={14} />Lanjutkan
        </button>
      {/if}
      <button class="icon-button danger-text" aria-label="Hapus transfer" disabled={t.state === 'running'} onclick={() => discard(t)}>
        <Trash2 size={15} />
      </button>
    </div>
  {/each}
</section>

{#if folderDialog}
  <Modal title="Buat folder" subtitle={path} onclose={() => (folderDialog = false)}>
    <form onsubmit={mkdir}>
      <div class="form-body">
        <label>Nama folder<input bind:value={folderName} required data-initial-focus /></label>
        {#if folderError}<div class="inline-error">{folderError}</div>{/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (folderDialog = false)}>Batal</button>
        <button class="button primary" type="submit">Buat folder</button>
      </div>
    </form>
  </Modal>
{/if}

{#if operation}
  <Modal title={operation === 'rename' ? 'Ganti nama' : 'Ubah izin'} subtitle={selected?.path} onclose={() => (operation = null)}>
    <form onsubmit={operate}>
      <div class="form-body">
        <label>{operation === 'rename' ? 'Nama baru' : 'Izin oktal'}<input bind:value={operationValue} required data-initial-focus /></label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (operation = null)}>Batal</button>
        <button class="button primary">Simpan</button>
      </div>
    </form>
  </Modal>
{/if}

{#if textEditorPath !== null}
  <Modal
    title="Editor Teks SFTP"
    subtitle={`${textEditorPath}${textEditorDirty ? ' · Belum disimpan' : ''}`}
    wide
    dismissible={!textEditorBusy}
    onclose={() => void closeTextEditor()}
  >
    <div class="form-body">
      <textarea
        class="code-input sftp-editor-area"
        rows="18"
        spellcheck="false"
        bind:value={textEditorContent}
        disabled={textEditorBusy}
        data-initial-focus
        onkeydown={e => {
          if (mod(e) && e.key.toLowerCase() === 's') {
            e.preventDefault();
            void saveTextEditor();
          }
        }}
      ></textarea>
      <p class="field-hint">
        {textEditorContent.split('\n').length} baris · {bytes(new TextEncoder().encode(textEditorContent).length)} · Tekan <kbd>{shortcut('Ctrl+S')}</kbd> untuk menyimpan langsung ke server.
      </p>
    </div>
    <div class="modal-footer between">
      <button type="button" class="button secondary" disabled={textEditorBusy} onclick={() => void closeTextEditor()}>
        Tutup
      </button>
      <button
        type="button"
        class="button primary"
        disabled={textEditorBusy || !textEditorDirty}
        onclick={() => void saveTextEditor()}
      >
        <Save size={15} />{textEditorBusy ? 'Menyimpan…' : 'Simpan ke Server'}
      </button>
    </div>
  </Modal>
{/if}

{#snippet LockMark()}<span class="tiny-lock">◇</span>{/snippet}
