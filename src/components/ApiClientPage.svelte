<script lang="ts">
  import { isMac, mod } from '../lib/platform';
  import { onDestroy, onMount, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    Send,
    Plus,
    Trash2,
    Upload,
    Save,
    FolderOpen,
    Clock3,
    Layers,
    LoaderCircle,
    Copy,
    Check,
  } from '@lucide/svelte';
  import { bytes, errorText } from '../lib/types';
  import { drafts } from '../lib/drafts';
  import { mergeEdit } from '../lib/mergeEdit';
  import {
    type ApiReq,
    type ApiCollection,
    type ApiEnv,
    type HistoryItem,
    type KvRow,
    type Raw,
    type UiApiStore,
    blankRequest,
    buildUrl,
    collectionFromLegacy,
    historyEntryFor,
    parseApiStore,
    requestFromHistory,
    mergeApiStores,
    requestView,
    serializeApiStore,
    MAX_HISTORY,
  } from '../lib/apiStore';

  let {
    onerror,
    onsuccess,
    confirm,
  }: {
    onerror: (msg: string) => void;
    onsuccess: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  type ApiResp = {
    status: number;
    statusText: string;
    elapsedMs: number;
    sizeBytes: number;
    truncated: boolean;
    headers: [string, string][];
    body: string;
  };

  let collections = $state<ApiCollection[]>([]);
  let environments = $state<ApiEnv[]>([]);
  let history = $state<HistoryItem[]>([]);
  let activeEnvId = $state('');
  // Properti akar data API Client yang tidak dikenal Linux (mis. dari versi Windows lebih baru) — ditulis ulang apa adanya.
  let rootRaw: Raw = {};
  let sideTab = $state<'collections' | 'env' | 'history'>('collections');
  let reqTab = $state<'params' | 'headers' | 'auth' | 'body'>('headers');
  let respTab = $state<'body' | 'headers'>('body');

  let activeColId = $state('');
  let current = $state<ApiReq>({ ...blankRequest(), url: 'https://httpbin.org/get' });
  const copyOf = (r: ApiReq): ApiReq => JSON.parse(JSON.stringify(r));
  const sameRequest = (a: ApiReq, b: ApiReq) => JSON.stringify(requestView(a)) === JSON.stringify(requestView(b));
  /** Isi `current` saat dibuka: pembanding untuk mengenali yang diubah di sini. */
  let opened: ApiReq = untrack(() => copyOf(current));
  let verifyTls = $state(true);
  let sending = $state(false);
  let response = $state<ApiResp | null>(null);
  let copiedResp = $state(false);

  const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'] as const;

  function methodColor(m: string): string {
    if (m === 'GET') return '#22C55E';
    if (m === 'POST') return '#F59E0B';
    if (m === 'PUT' || m === 'PATCH') return '#3B82F6';
    if (m === 'DELETE') return '#EF4444';
    return '#94A3B8';
  }

  function statusClass(code: number): string {
    if (code >= 200 && code < 300) return 'success';
    if (code >= 400) return 'danger';
    return 'neutral';
  }

  function resolveVars(input: string): string {
    const env = environments.find(e => e.id === activeEnvId);
    return input.replace(/\{\{\s*([^}]+?)\s*\}\}/g, (_m, rawKey: string) => {
      const k = rawKey.trim();
      if (k === '$guid') return crypto.randomUUID();
      if (k === '$timestamp') return String(Math.floor(Date.now() / 1000));
      if (k === '$isoTimestamp') return new Date().toISOString();
      if (k === '$randomInt') return String(Math.floor(Math.random() * 10000));
      const found = env?.vars.find(v => v.enabled !== false && v.key === k);
      return found ? found.value : `{{${k}}}`;
    });
  }

  /** Isi vault saat terakhir dibaca/ditulis di sini: pembanding untuk mengenali perubahan dari perangkat lain. */
  let baseline = '';
  /** Koleksi draf yang dipulihkan, dicari menurut nama setelah data termuat. */
  let draftCollection = '';

  async function loadStore() {
    try {
      const raw = await invoke<string>('api_store_load');
      baseline = raw;
      // Core Rust (Vault::api_store) selalu mengembalikan format kanonik; format lama Linux ≤ 0.8.2 sudah dimigrasi di sana.
      const parsed = parseApiStore(raw);
      collections = parsed.collections;
      environments = parsed.environments;
      history = parsed.history;
      rootRaw = parsed.rootRaw;
      activeEnvId = environments.some(e => e.id === parsed.activeEnvId)
        ? parsed.activeEnvId
        : '';
      const unsaved = drafts.apiStore;
      if (unsaved) {
        // Penyimpanan terakhir gagal: lanjutkan dari isinya, lalu simpan lagi (digabung dengan isi vault sekarang)
        drafts.apiStore = null;
        ({ collections, environments, history, activeEnvId, rootRaw } = unsaved.store);
        baseline = unsaved.baseline;
        void persistStore();
      }
      if (draftCollection && !activeColId) {
        // Koleksi kosong tidak tersimpan di vault, jadi bisa hilang saat dimuat ulang
        const col =
          collections.find(c => c.requests.some(r => r.id === current.id)) ??
          collections.find(c => c.name === draftCollection) ?? { id: crypto.randomUUID(), name: draftCollection, requests: [] };
        if (!collections.some(c => c.id === col.id)) collections = [...collections, col];
        activeColId = col.id;
      }
      draftCollection = '';
    } catch (e) {
      onerror(errorText(e));
    }
  }

  let saving = Promise.resolve(true);
  /** `false` = gagal disimpan (galatnya sudah ditampilkan). */
  function persistStore(change?: () => void): Promise<boolean> {
    return (saving = saving.then(() => writeStore(change)));
  }

  /** `change` dijalankan setelah isi vault terbaru digabung, supaya tidak menimpa perubahan perangkat lain. */
  async function writeStore(change?: () => void) {
    try {
      // Selalu tulis format kanonik lintas platform; menulis format lain akan menghapus data Windows saat sinkron.
      const latest = await invoke<string>('api_store_load');
      if (latest !== baseline) {
        const m = mergeApiStores(
          parseApiStore(baseline),
          $state.snapshot({ collections, environments, history, activeEnvId, rootRaw }) as UiApiStore,
          parseApiStore(latest)
        );
        ({ collections, environments, history, activeEnvId, rootRaw } = m);
        baseline = latest;
        // Request yang terbuka tetapi belum disentuh ikut diperbarui
        const fresh = holding(current.id, activeColId)?.requests.find(r => r.id === current.id);
        if (fresh && sameRequest(current, opened)) {
          current = copyOf(fresh);
          opened = copyOf(fresh);
        }
      }
      change?.();
      const payload = serializeApiStore({ collections, environments, history, activeEnvId, rootRaw });
      await invoke('api_store_save', { jsonText: payload });
      drafts.apiStore = null;
      baseline = await invoke<string>('api_store_load');
      return true;
    } catch (e) {
      // Tetap ada saat pindah halaman atau vault dikunci
      drafts.apiStore = {
        baseline,
        store: $state.snapshot({ collections, environments, history, activeEnvId, rootRaw }) as UiApiStore,
      };
      onerror(errorText(e));
      return false;
    }
  }

  function createCollection() {
    const col: ApiCollection = {
      id: crypto.randomUUID(),
      name: `Koleksi ${collections.length + 1}`,
      requests: [],
    };
    collections = [...collections, col];
    activeColId = col.id;
    void persistStore();
  }

  function createEnvironment() {
    const env: ApiEnv = {
      id: crypto.randomUUID(),
      name: `Env ${environments.length + 1}`,
      vars: [{ key: 'base_url', value: 'https://api.example.com', enabled: true }],
    };
    environments = [...environments, env];
    activeEnvId = env.id;
    void persistStore();
  }

  /** Koleksi yang memuat request `id`. Data lama bisa punya id kembar, jadi koleksi yang sedang dibuka didahulukan. */
  function holding(id: string, cid: string, name = collections.find(c => c.id === cid)?.name) {
    const all = collections.filter(c => c.requests.some(r => r.id === id));
    return all.find(c => c.id === cid) ?? all.find(c => c.name === name) ?? all[0];
  }

  function saveCurrentToCollection() {
    if (!collections.length) createCollection();
    const target =
      collections.find(c => c.id === activeColId) ??
      collections.find(c => c.requests.some(r => r.id === current.id)) ??
      collections[0];
    const { id: cid, name } = target;
    activeColId = cid;
    // Disimpan ke koleksi lain = salinan baru; dua request tidak boleh ber-id sama
    if (!target.requests.some(r => r.id === current.id) && collections.some(c => c.requests.some(r => r.id === current.id))) {
      current.id = crypto.randomUUID();
    }
    const mine = copyOf(current);
    const original = opened;
    let saved = mine;
    void persistStore(() => {
      // Perangkat lain bisa sudah memindahkan request ini atau mengganti nama koleksinya: ikuti tempatnya sekarang
      const col =
        holding(mine.id, cid, name) ??
        collections.find(c => c.id === cid) ??
        collections.find(c => c.name === name);
      if (col && activeColId === cid) activeColId = col.id;
      const there = col?.requests.find(r => r.id === mine.id);
      // Hanya yang diubah di sini yang menimpa isi terbaru
      if (there) saved = mergeEdit(original, mine, copyOf(there));
      if (!col) collections = [...collections, { id: cid, name, requests: [saved] }];
      else
        collections = collections.map(c =>
          c !== col ? c : { ...c, requests: there ? c.requests.map(r => (r === there ? saved : r)) : [...c.requests, saved] }
        );
    }).then(ok => {
      if (!ok) return;
      if (JSON.stringify(current) === JSON.stringify(mine)) current = copyOf(saved);
      if (current.id === saved.id) opened = copyOf(saved);
      onsuccess(`Request "${saved.name}" disimpan ke Vault.`);
    });
  }

  function selectRequest(colId: string, req: ApiReq) {
    activeColId = colId;
    current = copyOf(req);
    opened = copyOf(req);
    response = null;
  }

  function newBlankRequest(colId?: string) {
    if (colId) activeColId = colId;
    current = blankRequest();
    opened = copyOf(current);
    response = null;
  }

  function currentCollectionName(): string {
    return (
      collections.find(c => c.id === activeColId)?.name ??
      collections.find(c => c.requests.some(r => r.id === current.id))?.name ??
      'Umum'
    );
  }

  async function importPostman() {
    try {
      const rawCol = await invoke<unknown>('api_import_postman');
      if (!rawCol) return;
      const col = collectionFromLegacy(rawCol);
      collections = [...collections, col];
      activeColId = col.id;
      if (await persistStore()) onsuccess(`Koleksi "${col.name}" (${col.requests.length} request) berhasil diimpor.`);
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function sendRequest() {
    if (sending || !current.url.trim()) return;
    sending = true;
    response = null;
    try {
      if (current.bodyMode === 'form' || current.bodyMode === 'multipart') {
        onerror(`Body form/multipart dari GoShell Windows belum didukung di ${isMac ? 'macOS' : 'Linux'}. Kirim request ini dari GoShell Windows.`);
        return;
      }
      const url = buildUrl(current, resolveVars);
      const headers: KvRow[] = current.headers
        .filter(h => h.enabled && h.key.trim())
        .map(h => ({ key: resolveVars(h.key), value: resolveVars(h.value), enabled: true }));

      if ((current.authType === 'bearer' || current.authType === 'oauth2') && current.authToken.trim()) {
        headers.push({ key: 'Authorization', value: `Bearer ${resolveVars(current.authToken.trim())}`, enabled: true });
      } else if (current.authType === 'basic' && (current.authUser || current.authPass)) {
        const creds = btoa(`${resolveVars(current.authUser)}:${resolveVars(current.authPass)}`);
        headers.push({ key: 'Authorization', value: `Basic ${creds}`, enabled: true });
      } else if (current.authType === 'apikey' && current.apiKeyIn === 'header' && current.apiKeyName.trim()) {
        headers.push({ key: resolveVars(current.apiKeyName.trim()), value: resolveVars(current.authToken), enabled: true });
      }

      let body: string | null = null;
      if (current.bodyMode === 'json' && current.body.trim()) {
        body = resolveVars(current.body);
        if (!headers.some(h => h.key.toLowerCase() === 'content-type')) {
          headers.push({ key: 'Content-Type', value: 'application/json', enabled: true });
        }
      } else if (current.bodyMode === 'graphql' && current.body.trim()) {
        let variables: unknown = undefined;
        const rawVars = resolveVars(current.graphqlVars.trim());
        if (rawVars) {
          try {
            variables = JSON.parse(rawVars);
          } catch {
            variables = undefined;
          }
        }
        body = JSON.stringify({ query: resolveVars(current.body), variables });
        if (!headers.some(h => h.key.toLowerCase() === 'content-type')) {
          headers.push({ key: 'Content-Type', value: 'application/json', enabled: true });
        }
      } else if (current.bodyMode === 'text' && current.body) {
        body = resolveVars(current.body);
        if (!headers.some(h => h.key.toLowerCase() === 'content-type')) {
          headers.push({ key: 'Content-Type', value: 'text/plain; charset=utf-8', enabled: true });
        }
      }

      const res = await invoke<ApiResp>('api_send_request', {
        request: {
          method: current.method,
          url,
          headers,
          body,
          verifyTls,
          timeoutSecs: 30,
        },
      });
      response = res;
      history = [
        historyEntryFor(current, currentCollectionName(), url, res.status, res.elapsedMs),
        ...history,
      ].slice(0, MAX_HISTORY);
      void persistStore();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      sending = false;
    }
  }

  const formattedBody = $derived(() => {
    if (!response) return '';
    try {
      return JSON.stringify(JSON.parse(response.body), null, 2);
    } catch {
      return response.body;
    }
  });

  async function copyResponse() {
    if (!response) return;
    try {
      await invoke('clipboard_write', { text: formattedBody() });
      copiedResp = true;
      setTimeout(() => (copiedResp = false), 1500);
    } catch {
      await navigator.clipboard.writeText(formattedBody()).catch(() => {});
    }
  }

  onMount(() => {
    void loadStore();
    if (drafts.api) {
      draftCollection = drafts.api.collection;
      current = drafts.api.request as ApiReq;
      opened = drafts.api.original as ApiReq;
      drafts.api = null;
    }
  });
  // Pindah halaman atau vault dikunci: request yang sedang disusun tidak hilang
  onDestroy(() => {
    // Dibandingkan dengan isi vault, bukan daftar di layar: penyimpanan bisa saja gagal
    const inVault = parseApiStore(baseline).collections.flatMap(c => c.requests).find(r => r.id === current.id);
    if (!sameRequest(current, opened) && !(inVault && sameRequest(current, inVault)))
      drafts.api = {
        collection: collections.find(c => c.id === activeColId)?.name ?? '',
        request: copyOf(current),
        original: opened,
      };
  });
</script>

<div class="page-heading">
  <div>
    <div class="eyebrow">HTTP · REST · GRAPHQL</div>
    <h1>API Client</h1>
    <p>Koleksi, environment <code>{'{{var}}'}</code>, dan riwayat tersimpan terenkripsi di Vault v3 (ikut sinkron lintas perangkat).</p>
  </div>
  <div class="row-actions">
    {#if environments.length}
      <select aria-label="Pilih Environment aktif" bind:value={activeEnvId}>
        <option value="">Tanpa Environment</option>
        {#each environments as env}
          <option value={env.id}>Env: {env.name}</option>
        {/each}
      </select>
    {/if}
    <button class="button secondary" onclick={() => void importPostman()}>
      <Upload size={15} />Impor Postman
    </button>
    <button class="button primary" onclick={() => newBlankRequest()}>
      <Plus size={16} />Request Baru
    </button>
  </div>
</div>

<div class="api-layout">
  <aside class="panel api-sidebar">
    <div class="segmented">
      <button class:active={sideTab === 'collections'} onclick={() => (sideTab = 'collections')}>
        <FolderOpen size={13} />Koleksi
      </button>
      <button class:active={sideTab === 'env'} onclick={() => (sideTab = 'env')}>
        <Layers size={13} />Env
      </button>
      <button class:active={sideTab === 'history'} onclick={() => (sideTab = 'history')}>
        <Clock3 size={13} />Riwayat
      </button>
    </div>

    {#if sideTab === 'collections'}
      <button class="button secondary small" onclick={createCollection}><Plus size={13} />Koleksi Baru</button>
      <div class="api-side-scroll">
        {#each collections as col (col.id)}
          <div class="api-col-block">
            <div class="api-col-head">
              <input
                value={col.name}
                aria-label="Nama koleksi"
                oninput={e => {
                  col.name = e.currentTarget.value;
                  void persistStore();
                }}
              />
              <button class="icon-button" title="Tambah request" onclick={() => newBlankRequest(col.id)}>
                <Plus size={13} />
              </button>
              <button
                class="icon-button danger-text"
                title="Hapus koleksi"
                onclick={async () => {
                  if (await confirm('Hapus koleksi API?', col.name)) {
                    collections = collections.filter(x => x.id !== col.id);
                    void persistStore();
                  }
                }}
              >
                <Trash2 size={13} />
              </button>
            </div>
            {#each col.requests as req, n (`${req.id}#${n}`)}
              <button
                class="api-req-item"
                class:active={current.id === req.id}
                onclick={() => selectRequest(col.id, req)}
              >
                <span class="api-method-tag" style={`color:${methodColor(req.method)}`}>{req.method}</span>
                <span>{req.name || req.url}</span>
              </button>
            {/each}
          </div>
        {/each}
        {#if !collections.length}
          <p class="tree-empty">Buat koleksi atau impor berkas Postman v2.1 JSON.</p>
        {/if}
      </div>
    {:else if sideTab === 'env'}
      <button class="button secondary small" onclick={createEnvironment}><Plus size={13} />Environment Baru</button>
      <div class="api-side-scroll">
        {#each environments as env (env.id)}
          <div class="panel" style="padding:8px;display:flex;flex-direction:column;gap:6px">
            <div class="row-actions">
              <input
                style="flex:1"
                value={env.name}
                aria-label="Nama environment"
                oninput={e => {
                  env.name = e.currentTarget.value;
                  void persistStore();
                }}
              />
              <button
                class="icon-button danger-text"
                onclick={() => {
                  environments = environments.filter(x => x.id !== env.id);
                  void persistStore();
                }}
              >
                <Trash2 size={13} />
              </button>
            </div>
            {#each env.vars as v, idx}
              <div class="row-actions">
                <input style="width:42%" placeholder="key" bind:value={v.key} onchange={() => void persistStore()} />
                <input style="flex:1" placeholder="value" bind:value={v.value} onchange={() => void persistStore()} />
                <button
                  class="icon-button danger-text"
                  onclick={() => {
                    env.vars = env.vars.filter((_, i) => i !== idx);
                    void persistStore();
                  }}
                >
                  <Trash2 size={12} />
                </button>
              </div>
            {/each}
            <button
              class="text-button"
              onclick={() => {
                env.vars = [...env.vars, { key: '', value: '', enabled: true }];
              }}
            >
              <Plus size={12} />Tambah variabel
            </button>
          </div>
        {/each}
      </div>
    {:else}
      <div class="api-side-scroll">
        {#each history as h (h.id)}
          <button
            class="api-req-item"
            onclick={() => {
              current = requestFromHistory(h) ?? {
                ...blankRequest(),
                method: h.method,
                url: h.url,
                name: h.url.slice(0, 32),
              };
              response = null;
            }}
          >
            <span class="api-method-tag" style={`color:${methodColor(h.method)}`}>{h.method}</span>
            <span>{h.url}</span>
            <small>{h.status}</small>
          </button>
        {/each}
        {#if !history.length}
          <p class="tree-empty">Riwayat permintaan akan muncul di sini.</p>
        {/if}
      </div>
    {/if}
  </aside>

  <div class="api-main">
    <section class="panel api-req-panel">
      <div class="row-actions">
        <input style="flex:1" bind:value={current.name} placeholder="Nama request…" aria-label="Nama request" />
        <label class="check-label"><input type="checkbox" bind:checked={verifyTls} />Verifikasi TLS</label>
        <button class="button secondary small" onclick={saveCurrentToCollection}>
          <Save size={14} />Simpan
        </button>
      </div>
      <div class="api-url-row">
        <select aria-label="Metode HTTP" bind:value={current.method} style={`color:${methodColor(current.method)};font-weight:700`}>
          {#each METHODS as m}<option value={m}>{m}</option>{/each}
        </select>
        <input
          style="flex:1"
          bind:value={current.url}
          placeholder={'https://api.example.com/v1/status atau {{base_url}}/users'}
          aria-label="URL tujuan"
          onkeydown={e => {
            if (mod(e) && e.key === 'Enter') {
              e.preventDefault();
              void sendRequest();
            }
          }}
        />
        <button class="button primary" disabled={sending || !current.url.trim()} onclick={() => void sendRequest()}>
          {#if sending}<LoaderCircle size={15} class="spin" />{:else}<Send size={15} />{/if}
          {sending ? 'Mengirim…' : 'Kirim'}
        </button>
      </div>

      <div class="segmented">
        <button class:active={reqTab === 'params'} onclick={() => (reqTab = 'params')}>
          Params ({current.params.filter(p => p.enabled && p.key).length})
        </button>
        <button class:active={reqTab === 'headers'} onclick={() => (reqTab = 'headers')}>
          Headers ({current.headers.filter(h => h.enabled && h.key).length})
        </button>
        <button class:active={reqTab === 'auth'} onclick={() => (reqTab = 'auth')}>Auth</button>
        <button class:active={reqTab === 'body'} onclick={() => (reqTab = 'body')}>Body</button>
      </div>

      {#if reqTab === 'params'}
        <div class="api-kv-list">
          {#each current.params as p, idx}
            <div class="row-actions">
              <input type="checkbox" bind:checked={p.enabled} />
              <input style="width:35%" placeholder="Parameter" bind:value={p.key} />
              <input style="flex:1" placeholder={'Nilai (mendukung {{var}})'} bind:value={p.value} />
              <button class="icon-button danger-text" onclick={() => (current.params = current.params.filter((_, i) => i !== idx))}>
                <Trash2 size={13} />
              </button>
            </div>
          {/each}
          <button class="text-button" onclick={() => (current.params = [...current.params, { key: '', value: '', enabled: true }])}>
            <Plus size={13} />Tambah Parameter
          </button>
        </div>
      {:else if reqTab === 'headers'}
        <div class="api-kv-list">
          {#each current.headers as h, idx}
            <div class="row-actions">
              <input type="checkbox" bind:checked={h.enabled} />
              <input style="width:35%" placeholder="Header" bind:value={h.key} />
              <input style="flex:1" placeholder={'Nilai (mendukung {{var}})'} bind:value={h.value} />
              <button class="icon-button danger-text" onclick={() => (current.headers = current.headers.filter((_, i) => i !== idx))}>
                <Trash2 size={13} />
              </button>
            </div>
          {/each}
          <button class="text-button" onclick={() => (current.headers = [...current.headers, { key: '', value: '', enabled: true }])}>
            <Plus size={13} />Tambah Header
          </button>
        </div>
      {:else if reqTab === 'auth'}
        <div class="form-body">
          <label>
            Jenis Autentikasi
            <select bind:value={current.authType}>
              <option value="none">Tanpa Auth</option>
              <option value="bearer">Bearer Token</option>
              <option value="basic">Basic Auth</option>
              <option value="apikey">API Key</option>
              {#if current.authType === 'oauth2'}
                <option value="oauth2">OAuth 2.0 (token dari GoShell Windows)</option>
              {/if}
            </select>
          </label>
          {#if current.authType === 'bearer' || current.authType === 'oauth2'}
            <label>Token<input type="password" bind:value={current.authToken} placeholder={'{{api_token}} atau token langsung'} /></label>
          {:else if current.authType === 'basic'}
            <div class="form-row">
              <label>Username<input bind:value={current.authUser} /></label>
              <label>Password<input type="password" bind:value={current.authPass} /></label>
            </div>
          {:else if current.authType === 'apikey'}
            <div class="form-row">
              <label>Nama Key<input bind:value={current.apiKeyName} placeholder="X-API-Key" /></label>
              <label>
                Kirim lewat
                <select bind:value={current.apiKeyIn}>
                  <option value="header">Header</option>
                  <option value="query">Query Params</option>
                </select>
              </label>
            </div>
            <label>Nilai<input type="password" bind:value={current.authToken} placeholder={'{{api_key}} atau nilai langsung'} /></label>
          {/if}
        </div>
      {:else}
        <div class="form-body">
          <div class="segmented">
            <button class:active={current.bodyMode === 'none'} onclick={() => (current.bodyMode = 'none')}>None</button>
            <button class:active={current.bodyMode === 'json'} onclick={() => (current.bodyMode = 'json')}>JSON</button>
            <button class:active={current.bodyMode === 'graphql'} onclick={() => (current.bodyMode = 'graphql')}>GraphQL</button>
            <button class:active={current.bodyMode === 'text'} onclick={() => (current.bodyMode = 'text')}>Raw Text</button>
          </div>
          {#if current.bodyMode === 'form' || current.bodyMode === 'multipart'}
            <p class="muted">
              Body <code>{current.bodyMode === 'form' ? 'x-www-form-urlencoded' : 'multipart/form-data'}</code> dibuat di GoShell Windows.
              Isinya tetap tersimpan utuh, tetapi belum bisa diedit atau dikirim dari {isMac ? 'macOS' : 'Linux'}.
            </p>
          {:else if current.bodyMode !== 'none'}
            <textarea
              class="code-input"
              rows="8"
              spellcheck="false"
              bind:value={current.body}
              placeholder={current.bodyMode === 'graphql' ? 'query { viewer { login } }' : '{"hello": "goshell"}'}
            ></textarea>
            {#if current.bodyMode === 'graphql'}
              <textarea
                class="code-input"
                rows="4"
                spellcheck="false"
                bind:value={current.graphqlVars}
                placeholder={'Variabel GraphQL (JSON), mis. {"id": 1}'}
              ></textarea>
            {/if}
          {/if}
        </div>
      {/if}
    </section>

    {#if response}
      <section class="panel api-resp-panel">
        <div class="section-heading">
          <div class="row-actions">
            <span class={`badge ${statusClass(response.status)}`}>{response.status} {response.statusText}</span>
            <span class="muted">{response.elapsedMs} ms · {bytes(response.sizeBytes)}{response.truncated ? ' · dipotong 4 MiB' : ''}</span>
          </div>
          <div class="row-actions">
            <div class="segmented">
              <button class:active={respTab === 'body'} onclick={() => (respTab = 'body')}>Body</button>
              <button class:active={respTab === 'headers'} onclick={() => (respTab = 'headers')}>
                Headers ({response.headers.length})
              </button>
            </div>
            <button class="button secondary small" onclick={() => void copyResponse()}>
              {#if copiedResp}<Check size={13} />Tersalin{:else}<Copy size={13} />Salin{/if}
            </button>
          </div>
        </div>
        {#if respTab === 'body'}
          <pre class="api-resp-body">{formattedBody()}</pre>
        {:else}
          <div class="result-scroll">
            <table>
              <thead><tr><th>Header</th><th>Nilai</th></tr></thead>
              <tbody>
                {#each response.headers as [k, v]}
                  <tr><td><code>{k}</code></td><td><code>{v}</code></td></tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    {/if}
  </div>
</div>

<style>
  .api-layout {
    display: grid;
    grid-template-columns: 280px 1fr;
    gap: 12px;
    align-items: start;
  }
  .api-sidebar {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: calc(100vh - 170px);
  }
  .api-side-scroll {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .api-col-block {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .api-col-head {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .api-col-head input {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    font-size: 12.5px;
    padding: 4px 6px;
  }
  .api-req-item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--text);
    cursor: pointer;
    font-size: 12px;
    text-align: left;
  }
  .api-req-item:hover,
  .api-req-item.active {
    background: rgba(63, 208, 180, 0.12);
  }
  .api-req-item span:nth-child(2) {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .api-method-tag {
    font-family: "JetBrains Mono", monospace;
    font-size: 10px;
    font-weight: 700;
    min-width: 36px;
  }
  .api-main {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }
  .api-req-panel,
  .api-resp-panel {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .api-url-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .api-kv-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .api-resp-body {
    margin: 0;
    padding: 12px;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.28);
    font-family: "JetBrains Mono", monospace;
    font-size: 12.5px;
    line-height: 1.45;
    max-height: 440px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
