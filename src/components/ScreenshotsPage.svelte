<script lang="ts">
  // Galeri skrinsut terenkripsi (docs/RENCANA-SKRINSUT.md §2.3, §5 di branch windows): kisi gambar mini per hari,
  // lihat, catatan, salin, ekspor PNG, samarkan/potong (salinan baru), hapus, pilih banyak → laporan.
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    Camera,
    RefreshCw,
    Copy,
    Download,
    Trash2,
    EyeOff,
    Crop,
    Undo2,
    FileText,
    Settings2,
    CheckSquare,
    Square,
    FolderOpen,
    Bot,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import { isMac, shortcut } from '../lib/platform';
  import { errorText, bytes } from '../lib/types';
  import type { AgentCatalog } from '../lib/agent';
  import {
    REPORT_KINDS,
    localDate,
    localIso,
    localStamp,
    shotWhen,
    type ShotEntry,
    type ShotMeta,
    type ShotSettings,
  } from '../lib/shots';

  let {
    onerror,
    onsuccess,
    confirm,
    onagent,
    reportMode = false,
  }: {
    onerror: (s: string) => void;
    onsuccess: (s: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
    /** Buka tab agen (laporan dengan Agen AI). */
    onagent: (agent: string, label: string) => void;
    /** Mulai dalam mode pilih (menu kamera → Buat laporan). */
    reportMode?: boolean;
  } = $props();

  let shots = $state<ShotEntry[]>([]);
  let loading = $state(false);
  let filter = $state('');
  let selecting = $state(false);
  let selected = $state<Set<string>>(new Set());
  let thumbs = $state<Record<string, string>>({});
  let destroyed = false;

  // penampil
  let view = $state<{ id: string; meta: ShotMeta; url: string; png: string } | null>(null);
  let note = $state('');
  // penyunting (samarkan / potong)
  type R = { x: number; y: number; w: number; h: number };
  let editor = $state<{ tool: 'samarkan' | 'potong'; boxes: R[]; crop: R | null; keepText: boolean; deleteOriginal: boolean } | null>(null);
  let canvas = $state<HTMLCanvasElement>();
  let image: HTMLImageElement | null = null;
  let drag: { x: number; y: number } | null = null;
  let draft = $state<R | null>(null);
  let saving = $state(false);
  // pengaturan
  let settingsOpen = $state(false);
  let settings = $state<ShotSettings>({ retentionDays: 90, maxTotalMb: 1024, autoCopy: false, reportDir: null });
  let reportRoot = $state('');
  let defaultRoot = $state('');
  // laporan
  let reportOpen = $state(false);
  let report = $state({ kind: 'pekerjaan', title: '', note: '', creator: '' });
  let catalog = $state<AgentCatalog | null>(null);
  let reportBusy = $state(false);
  let reportDone = $state<{ folder: string; agent: string | null } | null>(null);
  let reportCount = $state(0);

  const filtered = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return shots;
    return shots.filter(s =>
      [s.meta.menu, s.meta.server ?? '', s.meta.tab ?? '', s.meta.catatan ?? '', s.id].some(v => v.toLowerCase().includes(q))
    );
  });
  const groups = $derived.by(() => {
    const out: { day: string; items: ShotEntry[] }[] = [];
    for (const s of filtered) {
      const day = s.meta.waktu.slice(0, 10);
      const g = out[out.length - 1];
      if (g?.day === day) g.items.push(s);
      else out.push({ day, items: [s] });
    }
    return out;
  });
  const total = $derived(shots.reduce((n, s) => n + (s.bytes ?? 0), 0));

  function dayLabel(day: string) {
    const d = new Date(day + 'T00:00:00');
    return isNaN(d.getTime()) ? day : d.toLocaleDateString('id-ID', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
  }

  async function refresh() {
    loading = true;
    try {
      shots = await invoke<ShotEntry[]>('shots_list');
      const ids = new Set(shots.map(s => s.id));
      selected = new Set([...selected].filter(id => ids.has(id)));
    } catch (e) {
      onerror(errorText(e));
    } finally {
      loading = false;
    }
  }

  // Gambar mini dimuat bergiliran saat terlihat (berkas didekripsi di backend)
  const queue: string[] = [];
  let pumping = false;
  async function pump() {
    if (pumping) return;
    pumping = true;
    try {
      while (queue.length && !destroyed) {
        const id = queue.shift()!;
        if (thumbs[id]) continue;
        try {
          const r = await invoke<{ png: string }>('shot_open', { id });
          thumbs = { ...thumbs, [id]: 'data:image/png;base64,' + r.png };
        } catch {
          thumbs = { ...thumbs, [id]: '' };
        }
      }
    } finally {
      pumping = false;
    }
  }
  let observer: IntersectionObserver | undefined;
  function lazy(node: HTMLElement, id: string) {
    node.dataset.shot = id;
    observer?.observe(node);
    return { destroy: () => observer?.unobserve(node) };
  }

  async function open(s: ShotEntry) {
    try {
      const r = await invoke<{ id: string; meta: ShotMeta; png: string }>('shot_open', { id: s.id });
      view = { id: r.id, meta: r.meta, png: r.png, url: 'data:image/png;base64,' + r.png };
      note = r.meta.catatan ?? '';
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function saveNote() {
    if (!view) return;
    try {
      await invoke('shot_note', { id: view.id, note: note.trim() || null });
      view.meta.catatan = note.trim() || undefined;
      const row = shots.find(s => s.id === view!.id);
      if (row) row.meta.catatan = note.trim() || undefined;
      onsuccess('Catatan disimpan');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function copy(id: string) {
    try {
      await invoke('shot_copy', { id });
      onsuccess('Skrinsut disalin ke clipboard');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function exportShot(id: string) {
    if (!(await confirm('Ekspor PNG tanpa enkripsi?', 'Gambar bisa memuat informasi sensitif yang terlihat di layar. Samarkan dulu bila perlu, lalu pilih lokasi penyimpanan yang sesuai.')))
      return;
    try {
      if (await invoke<boolean>('shot_export', { id })) onsuccess('Skrinsut diekspor');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function remove(ids: string[]) {
    const msg = ids.length === 1 ? `Skrinsut ${ids[0]} akan dihapus permanen.` : `${ids.length} skrinsut akan dihapus permanen.`;
    if (!(await confirm('Hapus skrinsut?', msg))) return;
    try {
      await invoke('shot_delete', { ids });
      if (view && ids.includes(view.id)) view = null;
      selected = new Set([...selected].filter(id => !ids.includes(id)));
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function toggle(id: string) {
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selected = next;
  }

  // ---------------------------------------------------------------- samarkan / potong

  function startEdit(tool: 'samarkan' | 'potong') {
    if (!view) return;
    editor = { tool, boxes: [], crop: null, keepText: false, deleteOriginal: false };
    image = new Image();
    image.onload = () => draw();
    image.src = view.url;
  }

  function draw() {
    if (!canvas || !image || !editor) return;
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const g = canvas.getContext('2d')!;
    g.drawImage(image, 0, 0);
    g.fillStyle = '#000';
    for (const b of editor.boxes) g.fillRect(b.x, b.y, b.w, b.h);
    const c = editor.tool === 'potong' ? (draft ?? editor.crop) : null;
    if (c) {
      g.fillStyle = 'rgba(0,0,0,.55)';
      g.fillRect(0, 0, canvas.width, c.y);
      g.fillRect(0, c.y + c.h, canvas.width, canvas.height - c.y - c.h);
      g.fillRect(0, c.y, c.x, c.h);
      g.fillRect(c.x + c.w, c.y, canvas.width - c.x - c.w, c.h);
      g.strokeStyle = '#79a9ff';
      g.lineWidth = Math.max(2, canvas.width / 600);
      g.strokeRect(c.x, c.y, c.w, c.h);
    } else if (draft) {
      g.fillStyle = 'rgba(0,0,0,.8)';
      g.fillRect(draft.x, draft.y, draft.w, draft.h);
    }
  }

  function point(e: PointerEvent) {
    const r = canvas!.getBoundingClientRect();
    const x = ((e.clientX - r.left) / r.width) * canvas!.width;
    const y = ((e.clientY - r.top) / r.height) * canvas!.height;
    return { x: Math.max(0, Math.min(canvas!.width, x)), y: Math.max(0, Math.min(canvas!.height, y)) };
  }
  function down(e: PointerEvent) {
    if (!editor) return;
    canvas!.setPointerCapture(e.pointerId);
    drag = point(e);
    draft = null;
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const p = point(e);
    draft = {
      x: Math.round(Math.min(drag.x, p.x)),
      y: Math.round(Math.min(drag.y, p.y)),
      w: Math.round(Math.abs(p.x - drag.x)),
      h: Math.round(Math.abs(p.y - drag.y)),
    };
    draw();
  }
  function up() {
    if (!drag || !editor) return;
    drag = null;
    if (draft && draft.w >= 4 && draft.h >= 4) {
      if (editor.tool === 'potong') editor.crop = draft;
      else editor.boxes = [...editor.boxes, draft];
    }
    draft = null;
    draw();
  }
  function undo() {
    if (!editor) return;
    if (editor.tool === 'potong') editor.crop = null;
    else editor.boxes = editor.boxes.slice(0, -1);
    draw();
  }
  $effect(() => {
    if (canvas && editor) draw();
  });
  const editReady = $derived(!!editor && (editor.boxes.length > 0 || !!editor.crop));

  async function saveEdit() {
    if (!view || !editor || !image || saving) return;
    saving = true;
    try {
      // Kotak samaran selalu dilukis padat (bukan buram) pada gambar penuh, baru dipotong
      const full = document.createElement('canvas');
      full.width = image.naturalWidth;
      full.height = image.naturalHeight;
      const g = full.getContext('2d')!;
      g.drawImage(image, 0, 0);
      g.fillStyle = '#000';
      for (const b of editor.boxes) g.fillRect(b.x, b.y, b.w, b.h);
      let out = full;
      if (editor.crop) {
        const c = editor.crop;
        out = document.createElement('canvas');
        out.width = c.w;
        out.height = c.h;
        out.getContext('2d')!.drawImage(full, c.x, c.y, c.w, c.h, 0, 0, c.w, c.h);
      }
      const png = out.toDataURL('image/png').split(',')[1];
      const r = await invoke<ShotEntry>('shot_save_edit', {
        req: {
          id: view.id,
          png,
          redacted: editor.boxes.length > 0,
          keepText: editor.keepText,
          deleteOriginal: editor.deleteOriginal,
          time: localIso(),
          stamp: localStamp(),
        },
      });
      editor = null;
      view = null;
      onsuccess(`Salinan ${r.id} tersimpan`);
      await refresh();
      const row = shots.find(s => s.id === r.id);
      if (row) await open(row);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      saving = false;
    }
  }

  // ---------------------------------------------------------------- pengaturan & laporan

  async function loadSettings() {
    try {
      const r = await invoke<{ settings: ShotSettings; reportRoot: string; defaultRoot: string }>('shot_settings');
      settings = r.settings;
      reportRoot = r.reportRoot;
      defaultRoot = r.defaultRoot;
    } catch (e) {
      onerror(errorText(e));
    }
  }
  async function saveSettings() {
    try {
      await invoke('shot_settings_save', {
        settings: {
          ...settings,
          retentionDays: Math.max(0, Math.floor(Number(settings.retentionDays) || 0)),
          maxTotalMb: Math.max(0, Math.floor(Number(settings.maxTotalMb) || 0)),
          reportDir: settings.reportDir?.trim() || null,
        },
      });
      settingsOpen = false;
      onsuccess('Pengaturan skrinsut disimpan');
      await loadSettings();
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function openReport() {
    if (!selected.size) return;
    reportDone = null;
    reportCount = selected.size;
    reportOpen = true;
    try {
      catalog = await invoke<AgentCatalog>('agent_catalog');
    } catch {
      catalog = null;
    }
  }
  const agents = $derived((catalog?.enabled && catalog.bridge ? catalog.agents : []).filter(a => a.path));

  async function createReport(e: SubmitEvent) {
    e.preventDefault();
    if (reportBusy || !report.title.trim()) return;
    reportBusy = true;
    try {
      const now = new Date();
      const agent = report.creator || null;
      const r = await invoke<{ folder: string }>('report_create', {
        req: {
          ids: [...selected],
          kind: report.kind,
          title: report.title.trim(),
          note: report.note.trim() || null,
          agent,
          date: localDate(now),
          created: localIso(now).slice(0, 16).replace('T', ' '),
        },
      });
      reportDone = { folder: r.folder, agent };
      if (agent) {
        const label = agents.find(a => a.id === agent)?.label ?? agent;
        onagent(agent, label);
        reportOpen = false;
        onsuccess(`Laporan diserahkan ke ${label}: ${r.folder}`);
      }
      selected = new Set();
      selecting = false;
    } catch (e) {
      onerror(errorText(e));
    } finally {
      reportBusy = false;
    }
  }

  async function openFolder(folder: string) {
    try {
      await invoke('report_open_folder', { folder });
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    observer = new IntersectionObserver(
      entries => {
        for (const en of entries) {
          const id = (en.target as HTMLElement).dataset.shot;
          if (en.isIntersecting && id && !(id in thumbs) && !queue.includes(id)) queue.push(id);
        }
        void pump();
      },
      { rootMargin: '200px' }
    );
    if (reportMode) selecting = true;
    void refresh();
    void loadSettings();
  });
  onDestroy(() => {
    destroyed = true;
    observer?.disconnect();
  });
</script>

<div class="section-heading">
  <h3><Camera size={17} />Skrinsut terenkripsi</h3>
  <div class="shot-tools">
    <input class="shot-filter" placeholder="Saring menu, server, catatan…" bind:value={filter} />
    <button class={`button small ${selecting ? 'primary' : 'secondary'}`} onclick={() => {
      selecting = !selecting;
      if (!selecting) selected = new Set();
    }}>
      <CheckSquare size={14} />{selecting ? 'Batal pilih' : 'Pilih'}
    </button>
    <button class="button small secondary" onclick={() => (settingsOpen = true)}><Settings2 size={14} />Pengaturan</button>
    <button class="button small secondary" disabled={loading} onclick={refresh}><RefreshCw size={14} />Muat ulang</button>
  </div>
</div>
<p class="field-hint">
  Ambil skrinsut dengan ikon kamera di bilah atas atau <kbd>{shortcut('Ctrl+Shift+S')}</kbd> (tampilan/terminal aktif),
  <kbd>{isMac ? '⌘+Shift+⌥+S' : 'Ctrl+Shift+Alt+S'}</kbd> (seluruh jendela). Berkas terenkripsi dengan kunci vault · {shots.length} berkas · {bytes(total)}
  · simpan {settings.retentionDays ? `${settings.retentionDays} hari` : 'selamanya'}{settings.maxTotalMb ? `, maks ${settings.maxTotalMb} MB` : ''}.
</p>

{#if selecting}
  <div class="panel shot-selectbar">
    <span>{selected.size} dipilih</span>
    <button class="button small secondary" onclick={() => (selected = new Set(filtered.map(s => s.id)))}>Pilih semua</button>
    <button class="button small secondary" disabled={!selected.size} onclick={() => remove([...selected])}><Trash2 size={14} />Hapus</button>
    <button class="button small primary" disabled={!selected.size || selected.size > 50} onclick={openReport}><FileText size={14} />Buat laporan…</button>
  </div>
{/if}

{#each groups as g (g.day)}
  <h4 class="shot-day">{dayLabel(g.day)}</h4>
  <div class="shot-grid">
    {#each g.items as s (s.id)}
      <div
        class="shot-card panel"
        class:picked={selected.has(s.id)}
        role="button"
        tabindex="0"
        use:lazy={s.id}
        onclick={() => (selecting ? toggle(s.id) : open(s))}
        onkeydown={e => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            if (selecting) toggle(s.id);
            else void open(s);
          }
        }}
        title={s.meta.catatan ?? s.id}
      >
        <div class="shot-thumb">
          {#if thumbs[s.id]}<img src={thumbs[s.id]} alt={`Skrinsut ${s.id}`} />{:else}<Camera size={22} />{/if}
          {#if selecting}<span class="shot-check">{#if selected.has(s.id)}<CheckSquare size={18} />{:else}<Square size={18} />{/if}</span>{/if}
        </div>
        <div class="shot-meta">
          <strong>{shotWhen(s.meta).slice(11)} · {s.meta.menu}</strong>
          <span>{s.meta.server ?? s.meta.tab ?? s.meta.sumber}{s.adaTeks ? ' · teks' : ''}{s.meta.disamarkan ? ' · disamarkan' : ''}{s.meta.agen ? ` · ${s.meta.agen}` : ''}</span>
          {#if s.meta.catatan}<em>{s.meta.catatan}</em>{/if}
        </div>
      </div>
    {/each}
  </div>
{/each}
{#if !shots.length && !loading}
  <div class="panel compact-empty"><Camera size={25} /><p>Belum ada skrinsut.</p></div>
{/if}

{#if view && !editor}
  <Modal title={`Skrinsut ${view.id}`} subtitle={`${shotWhen(view.meta)} · ${view.meta.menu}${view.meta.server ? ' · ' + view.meta.server : ''} · ${view.meta.lebar}×${view.meta.tinggi}`} onclose={() => (view = null)} wide>
    <div class="form-body">
      <img class="shot-full" src={view.url} alt={`Skrinsut ${view.id}`} />
      {#if view.meta.asal}<p class="field-hint">Salinan dari {view.meta.asal}{view.meta.disamarkan ? ' · ada area yang disamarkan' : ''}</p>{/if}
      {#if view.meta.agen}<p class="field-hint"><Bot size={13} /> Diambil oleh {view.meta.agen}</p>{/if}
      <label>Catatan
        <div class="shot-note"><input bind:value={note} maxlength="1000" placeholder="Keterangan untuk galeri/laporan" /><button class="button small secondary" onclick={saveNote}>Simpan</button></div>
      </label>
      {#if view.meta.teks}
        <details><summary>Teks layar terminal (tersaring)</summary><pre class="shot-text">{view.meta.teks}</pre></details>
      {/if}
    </div>
    <div class="modal-footer shot-footer">
      <button class="icon-button danger-text" aria-label="Hapus skrinsut" title="Hapus" onclick={() => remove([view!.id])}><Trash2 size={16} /></button>
      <span class="spacer"></span>
      <button class="button small secondary" onclick={() => startEdit('samarkan')}><EyeOff size={15} />Samarkan</button>
      <button class="button small secondary" onclick={() => startEdit('potong')}><Crop size={15} />Potong</button>
      <button class="button small secondary" onclick={() => copy(view!.id)}><Copy size={15} />Salin</button>
      <button class="button small secondary" onclick={() => exportShot(view!.id)}><Download size={15} />Ekspor PNG</button>
    </div>
  </Modal>
{/if}

{#if view && editor}
  <Modal title={editor.tool === 'samarkan' ? 'Samarkan area' : 'Potong gambar'} subtitle="Hasil disimpan sebagai salinan baru terenkripsi; aslinya tidak diubah" onclose={() => (editor = null)} wide dismissible={false}>
    <div class="form-body">
      <div class="shot-edit-tools">
        <button class={`button small ${editor.tool === 'samarkan' ? 'primary' : 'secondary'}`} onclick={() => { editor!.tool = 'samarkan'; draw(); }}><EyeOff size={14} />Samarkan</button>
        <button class={`button small ${editor.tool === 'potong' ? 'primary' : 'secondary'}`} onclick={() => { editor!.tool = 'potong'; draw(); }}><Crop size={14} />Potong</button>
        <button class="button small secondary" disabled={!editReady} onclick={undo}><Undo2 size={14} />Urungkan</button>
        <span class="field-hint">{editor.tool === 'samarkan' ? 'Seret kotak di atas area rahasia — ditutup warna hitam padat.' : 'Seret kotak area yang dipertahankan.'}</span>
      </div>
      <canvas
        bind:this={canvas}
        class="shot-canvas"
        onpointerdown={down}
        onpointermove={move}
        onpointerup={up}
        onpointercancel={up}
      ></canvas>
      {#if view.meta.teks}
        <label class="check-label"><input type="checkbox" bind:checked={editor.keepText} />Sertakan teks layar terminal di salinan (teks tidak ikut disamarkan)</label>
      {/if}
      <label class="check-label"><input type="checkbox" bind:checked={editor.deleteOriginal} />Hapus skrinsut asli setelah salinan tersimpan</label>
    </div>
    <div class="modal-footer">
      <button class="button secondary" onclick={() => (editor = null)}>Batal</button>
      <button class="button primary" disabled={!editReady || saving} onclick={saveEdit}>Simpan salinan</button>
    </div>
  </Modal>
{/if}

{#if settingsOpen}
  <Modal title="Pengaturan skrinsut" onclose={() => (settingsOpen = false)}>
    <form onsubmit={e => { e.preventDefault(); void saveSettings(); }}>
      <div class="form-body">
        <label>Masa simpan (hari, 0 = selamanya)<input type="number" min="0" max="3650" bind:value={settings.retentionDays} /></label>
        <label>Batas total folder (MB, 0 = tanpa batas)<input type="number" min="0" bind:value={settings.maxTotalMb} /></label>
        <label class="check-label"><input type="checkbox" bind:checked={settings.autoCopy} />Salin otomatis ke clipboard setiap mengambil skrinsut</label>
        <label>Folder laporan<input placeholder={defaultRoot} value={settings.reportDir ?? ''} oninput={e => (settings.reportDir = (e.target as HTMLInputElement).value)} /></label>
        <p class="field-hint">Kosongkan untuk memakai {defaultRoot}. Skrinsut terlama dihapus otomatis bila melewati masa simpan atau batas total.</p>
      </div>
      <div class="modal-footer">
        <button class="button secondary" type="button" onclick={() => (settingsOpen = false)}>Batal</button>
        <button class="button primary">Simpan</button>
      </div>
    </form>
  </Modal>
{/if}

{#if reportOpen}
  <Modal title="Buat laporan" subtitle={`${reportCount} skrinsut, urut waktu`} onclose={() => (reportOpen = false)}>
    {#if reportDone && !reportDone.agent}
      <div class="form-body">
        <p>Laporan tersimpan di <code>{reportDone.folder}</code> (<code>laporan.md</code>, <code>laporan.html</code>, folder <code>gambar</code>).</p>
      </div>
      <div class="modal-footer">
        <button class="button secondary" onclick={() => (reportOpen = false)}>Tutup</button>
        <button class="button primary" onclick={() => openFolder(reportDone!.folder)}><FolderOpen size={15} />Buka folder</button>
      </div>
    {:else}
      <form onsubmit={createReport}>
        <div class="form-body">
          <label>Jenis
            <select bind:value={report.kind}>
              {#each REPORT_KINDS as k}<option value={k.id}>{k.label}</option>{/each}
            </select>
          </label>
          <label>Judul<input bind:value={report.title} maxlength="200" required data-initial-focus placeholder="mis. Insiden 502 web-01" /></label>
          <label>Catatan untuk laporan<textarea bind:value={report.note} rows="3" maxlength="4000"></textarea></label>
          <label>Dibuat oleh
            <select bind:value={report.creator}>
              <option value="">Laporan sederhana (tanpa AI)</option>
              {#each agents as a}<option value={a.id}>Agen AI · {a.label}</option>{/each}
            </select>
          </label>
          {#if report.creator}
            <p class="approval-warn field-hint">
              ⚠ Gambar disalin tanpa enkripsi ke folder laporan, lalu agen membaca gambar dan teks terminal tersaring
              dan mengirimnya ke layanan AI agen. Samarkan dulu gambar yang memuat rahasia.
            </p>
          {:else}
            <p class="field-hint">Gambar disalin tanpa enkripsi ke folder laporan di {reportRoot}.</p>
          {/if}
        </div>
        <div class="modal-footer">
          <button class="button secondary" type="button" onclick={() => (reportOpen = false)}>Batal</button>
          <button class="button primary" disabled={reportBusy || !report.title.trim()}>{report.creator ? 'Buat & buka agen' : 'Buat laporan'}</button>
        </div>
      </form>
    {/if}
  </Modal>
{/if}

<style>
  .shot-tools {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .shot-filter {
    width: 220px;
  }
  .shot-selectbar {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 8px 12px;
    margin-bottom: 12px;
  }
  .shot-selectbar span {
    margin-right: auto;
    font-size: 13px;
  }
  .shot-day {
    margin: 16px 0 8px;
    font-size: 13px;
    color: var(--text-secondary);
    font-weight: 600;
  }
  .shot-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 12px;
  }
  .shot-card {
    display: flex;
    flex-direction: column;
    justify-content: flex-start;
    align-items: stretch;
    gap: 0;
    white-space: normal;
    font-weight: 400;
    padding: 0;
    overflow: hidden;
    text-align: left;
    cursor: pointer;
    border: 1px solid var(--border);
  }
  .shot-card:focus-visible {
    outline: 2px solid var(--accent);
  }
  .shot-card.picked {
    outline: 2px solid #79a9ff;
  }
  .shot-thumb {
    position: relative;
    height: 120px;
    display: grid;
    place-items: center;
    background: #0b0e13;
    color: var(--muted);
    overflow: hidden;
    flex-shrink: 0;
  }
  .shot-thumb img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top left;
  }
  .shot-check {
    position: absolute;
    top: 6px;
    right: 6px;
    color: #79a9ff;
  }
  .shot-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    font-size: 12px;
    min-width: 0;
  }
  .shot-meta span,
  .shot-meta em {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .shot-full {
    max-width: 100%;
    max-height: 60vh;
    object-fit: contain;
    border: 1px solid var(--border);
    border-radius: 6px;
    align-self: center;
  }
  .shot-note {
    display: flex;
    gap: 8px;
  }
  .shot-note input {
    flex: 1;
  }
  .shot-text {
    max-height: 220px;
    overflow: auto;
    font-size: 12px;
    background: #0b0e13;
    color: #e6edf3;
    padding: 10px;
    border-radius: 6px;
    white-space: pre-wrap;
  }
  .spacer {
    flex: 1;
  }
  .shot-footer {
    flex-wrap: wrap;
    gap: 8px;
  }
  .shot-edit-tools {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .shot-canvas {
    max-width: 100%;
    max-height: 62vh;
    object-fit: contain;
    cursor: crosshair;
    border: 1px solid var(--border);
    border-radius: 6px;
    align-self: center;
    touch-action: none;
  }
  .approval-warn {
    color: #f97316;
    font-weight: 600;
  }
</style>
