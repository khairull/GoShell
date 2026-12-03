<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    Database,
    Plus,
    Play,
    Pencil,
    Trash2,
    Table2,
    Download,
    X,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    RefreshCw,
    Server,
    Eye,
    EyeOff,
    Code2,
    Columns3,
    PanelLeftClose,
    ArrowUpRight,
    LoaderCircle,
    Search,
    Upload,
    Copy,
    Check,
    Users,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import SqliteReader from './SqliteReader.svelte';
  import { errorText } from '../lib/types';
  import type { Host, ApiError, TeamSummary } from '../lib/types';
  import { toJsonRows, toMarkdownTable, toSqlInsert, toTsv } from '../lib/dbExport';
  import { dedupeDbConnsByIdentity } from '../lib/multiTeam';

  let {
    hosts,
    onerror,
    requestTrust,
    confirm,
  }: {
    hosts: Host[];
    onerror: (s: string) => void;
    requestTrust: (e: ApiError) => Promise<boolean>;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  type Conn = {
    id: string;
    label: string;
    engine: string;
    host: string;
    port: number;
    username: string;
    password?: string | null;
    has_password?: boolean;
    database: string;
    file_path: string;
    tls: boolean;
    tls_verify: boolean;
    tls_ca_pem: string | null;
    ssh_host_id: string | null;
    color: string;
    team_id?: string | null;
    updated_at: number;
    deleted: boolean;
  };
  type Result = {
    columns: string[];
    rows: (string | null)[][];
    affected: number | null;
    elapsed_ms: number;
    truncated: boolean;
  };
  type Table = { schema: string; name: string; is_view: boolean };

  interface WorkspaceTab {
    id: string;
    conn: Conn;
    sessionId: string;
    status: 'connecting' | 'ready' | 'failed';
    failMessage: string;
    databases: string[];
    expanded: string[];
    loadingDbs: string[];
    dbTables: Record<string, Table[]>;
    showSystem: boolean;
    selectedDb: string | null;
    selectedTable: Table | null;
    viewMode: 'overview' | 'browse' | 'structure' | 'sql';
    sql: string;
    result: Result | null;
    structure: Result | null;
    offset: number;
    treeFilter: string;
    resultFilter: string;
    sortCol: number;
    sortAsc: boolean;
    busy: boolean;
  }

  const engines = [
    { id: 'postgres', name: 'PostgreSQL', abbr: 'PG', port: 5432, color: '#336791' },
    { id: 'mysql', name: 'MySQL', abbr: 'MY', port: 3306, color: '#00758F' },
    { id: 'mariadb', name: 'MariaDB', abbr: 'MA', port: 3306, color: '#003545' },
    { id: 'sqlserver', name: 'SQL Server', abbr: 'MS', port: 1433, color: '#CC2927' },
    { id: 'sqlite', name: 'SQLite', abbr: 'SQ', port: 0, color: '#0F80CC' },
    { id: 'redis', name: 'Redis', abbr: 'RD', port: 6379, color: '#D82C20' },
    { id: 'mongodb', name: 'MongoDB', abbr: 'MG', port: 27017, color: '#47A248' },
    { id: 'clickhouse', name: 'ClickHouse', abbr: 'CH', port: 8123, color: '#F59E0B' },
  ] as const;

  const SYSTEM_DBS = new Set([
    'information_schema',
    'performance_schema',
    'mysql',
    'sys',
    'pg_catalog',
    'master',
    'tempdb',
    'model',
    'msdb',
    'system',
    'admin',
    'local',
    'config',
  ]);

  function preset(engine: string) {
    return engines.find(e => e.id === engine) ?? engines[0];
  }

  let connections = $state<Conn[]>([]);
  let editing = $state<Conn | null>(null);
  let uriModal = $state(false);
  let uriInput = $state('');
  let uriLabel = $state('');
  let sqlTextarea = $state<HTMLTextAreaElement | undefined>(undefined);
  let saving = $state(false);
  let readonly = $state(false);
  let showTree = $state(true);
  let workspaces = $state<WorkspaceTab[]>([]);
  let activeWsId = $state<string | null>(null);
  let destroyed = false;

  const activeWs = $derived(workspaces.find(w => w.id === activeWsId) ?? null);

  function engineChanged() {
    if (editing) {
      const p = preset(editing.engine);
      editing.port = p.port;
      editing.color = p.color;
      editing.tls = !['sqlite', 'redis', 'clickhouse'].includes(editing.engine);
    }
  }

  async function refresh() {
    try {
      connections = await invoke('db_connections');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function add() {
    editing = {
      id: '',
      label: '',
      engine: 'mysql',
      host: 'localhost',
      port: 3306,
      username: '',
      password: '',
      database: '',
      file_path: '',
      tls: false,
      tls_verify: true,
      tls_ca_pem: null,
      ssh_host_id: null,
      color: '#00758F',
      updated_at: 0,
      deleted: false,
    };
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!editing) return;
    saving = true;
    try {
      await invoke('db_save', { connection: editing });
      editing = null;
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      saving = false;
    }
  }

  async function remove(c: Conn) {
    if (!(await confirm('Hapus koneksi database?', c.label))) return;
    try {
      await invoke('db_delete', { id: c.id });
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function openConnection(c: Conn) {
    // Jika sudah ada tab terbuka untuk koneksi ini, aktifkan saja
    const existing = workspaces.find(w => w.conn.id === c.id && w.status !== 'failed');
    if (existing) {
      activeWsId = existing.id;
      return;
    }
    const wsId = crypto.randomUUID();
    const ws: WorkspaceTab = {
      id: wsId,
      conn: c,
      sessionId: '',
      status: 'connecting',
      failMessage: '',
      databases: [],
      expanded: [],
      loadingDbs: [],
      dbTables: {},
      showSystem: false,
      selectedDb: c.database || null,
      selectedTable: null,
      viewMode: 'overview',
      sql: c.engine === 'mongodb' ? '{"ping":1}' : c.engine === 'redis' ? 'PING' : 'SELECT 1;',
      result: null,
      structure: null,
      offset: 0,
      treeFilter: '',
      resultFilter: '',
      sortCol: -1,
      sortAsc: true,
      busy: false,
    };
    workspaces = [...workspaces, ws];
    activeWsId = wsId;
    await connectWorkspace(wsId);
  }

  function patchWs(wsId: string, fn: (w: WorkspaceTab) => void) {
    const w = workspaces.find(x => x.id === wsId);
    if (w) {
      fn(w);
      workspaces = [...workspaces];
    }
  }

  async function connectWorkspace(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws) return;
    patchWs(wsId, w => {
      w.status = 'connecting';
      w.failMessage = '';
    });
    try {
      const sid = await invoke<string>('db_connect', { id: ws.conn.id });
      if (destroyed || !workspaces.some(x => x.id === wsId)) {
        await invoke('db_disconnect', { sessionId: sid });
        return;
      }
      const dbs = await invoke<string[]>('db_databases', { sessionId: sid }).catch(() => [] as string[]);
      const list = dbs.length ? dbs : [ws.conn.database || 'default'];
      const userDbs = list.filter(d => !SYSTEM_DBS.has(d.toLowerCase()));
      const initialDb =
        (ws.conn.database && list.includes(ws.conn.database) ? ws.conn.database : null) ??
        userDbs[0] ??
        list[0] ??
        null;

      patchWs(wsId, w => {
        w.sessionId = sid;
        w.status = 'ready';
        w.databases = list;
        w.selectedDb = initialDb;
      });

      if (initialDb) {
        await selectDatabase(wsId, initialDb, true);
      }
    } catch (e) {
      if ((e as ApiError).challenge && (await requestTrust(e as ApiError))) {
        await connectWorkspace(wsId);
        return;
      }
      patchWs(wsId, w => {
        w.status = 'failed';
        w.failMessage = errorText(e);
      });
    }
  }

  async function loadDbTables(wsId: string, dbName: string, force = false) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId) return;
    if (!force && ws.dbTables[dbName]) return;
    patchWs(wsId, w => {
      if (!w.loadingDbs.includes(dbName)) w.loadingDbs = [...w.loadingDbs, dbName];
    });
    try {
      const switched = await invoke<boolean>('db_use_database', {
        sessionId: ws.sessionId,
        database: dbName,
      }).catch(() => false);
      const list = switched
        ? await invoke<Table[]>('db_tables_in', { sessionId: ws.sessionId, database: dbName })
        : await invoke<Table[]>('db_tables', { sessionId: ws.sessionId });
      patchWs(wsId, w => {
        w.dbTables = { ...w.dbTables, [dbName]: list };
      });
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(wsId, w => {
        w.loadingDbs = w.loadingDbs.filter(x => x !== dbName);
      });
    }
  }

  async function toggleDbNode(wsId: string, dbName: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws) return;
    if (ws.expanded.includes(dbName)) {
      patchWs(wsId, w => {
        w.expanded = w.expanded.filter(x => x !== dbName);
      });
    } else {
      patchWs(wsId, w => {
        w.expanded = [...w.expanded, dbName];
      });
      await loadDbTables(wsId, dbName);
    }
  }

  async function selectDatabase(wsId: string, dbName: string, expand = true) {
    patchWs(wsId, w => {
      w.selectedDb = dbName;
      w.selectedTable = null;
      w.viewMode = 'overview';
      if (expand && !w.expanded.includes(dbName)) w.expanded = [...w.expanded, dbName];
    });
    await loadDbTables(wsId, dbName);
  }

  async function openTable(wsId: string, dbName: string, table: Table, mode: 'browse' | 'structure' = 'browse', nextOffset = 0) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId || ws.busy) return;
    patchWs(wsId, w => {
      w.busy = true;
      w.selectedDb = dbName;
      w.selectedTable = table;
      w.viewMode = mode;
    });
    try {
      await invoke('db_use_database', { sessionId: ws.sessionId, database: dbName }).catch(() => {});
      const schema = table.schema || dbName;
      if (mode === 'structure') {
        const st = await invoke<Result>('db_columns', {
          sessionId: ws.sessionId,
          schema,
          table: table.name,
        });
        patchWs(wsId, w => {
          w.structure = st;
        });
      } else {
        const r = await invoke<{ sql: string; result: Result }>('db_preview', {
          sessionId: ws.sessionId,
          schema,
          table: table.name,
          offset: nextOffset,
        });
        patchWs(wsId, w => {
          w.sql = r.sql;
          w.result = r.result;
          w.offset = nextOffset;
        });
      }
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(wsId, w => {
        w.busy = false;
      });
    }
  }

  function parseConnectionUri(raw: string): Conn | null {
    const cleaned = raw.trim().replace(/^[A-Z0-9_]+\s*=\s*/, '').replace(/^["']|["']$/g, '');
    let u: URL;
    try {
      u = new URL(cleaned);
    } catch {
      return null;
    }
    const proto = u.protocol.replace(/:$/, '').toLowerCase();
    const map: Record<string, { engine: string; port: number; color: string }> = {
      postgres: { engine: 'postgres', port: 5432, color: '#336791' },
      postgresql: { engine: 'postgres', port: 5432, color: '#336791' },
      mysql: { engine: 'mysql', port: 3306, color: '#00758F' },
      mariadb: { engine: 'mariadb', port: 3306, color: '#003545' },
      mssql: { engine: 'sqlserver', port: 1433, color: '#CC2927' },
      sqlserver: { engine: 'sqlserver', port: 1433, color: '#CC2927' },
      redis: { engine: 'redis', port: 6379, color: '#D82C20' },
      rediss: { engine: 'redis', port: 6379, color: '#D82C20' },
      mongodb: { engine: 'mongodb', port: 27017, color: '#47A248' },
      clickhouse: { engine: 'clickhouse', port: 8123, color: '#F59E0B' },
    };
    const info = map[proto];
    if (!info || !u.hostname) return null;
    const db = decodeURIComponent(u.pathname.replace(/^\//, ''));
    return {
      id: '',
      label: uriLabel.trim() || `${info.engine} · ${u.hostname}${db ? '/' + db : ''}`,
      engine: info.engine,
      host: u.hostname,
      port: Number(u.port) || info.port,
      username: decodeURIComponent(u.username || ''),
      password: decodeURIComponent(u.password || ''),
      database: db,
      file_path: '',
      tls: proto === 'rediss' || u.searchParams.get('sslmode') === 'require',
      tls_verify: true,
      tls_ca_pem: null,
      ssh_host_id: null,
      color: info.color,
      updated_at: 0,
      deleted: false,
    };
  }

  async function importUriSubmit(e: SubmitEvent) {
    e.preventDefault();
    const parsed = parseConnectionUri(uriInput);
    if (!parsed) {
      onerror('URI tidak dikenali. Gunakan format mis. postgres://user:pass@host:5432/db atau mysql://user:pass@host:3306/db');
      return;
    }
    saving = true;
    try {
      await invoke('db_save', { connection: parsed });
      uriModal = false;
      uriInput = '';
      uriLabel = '';
      await refresh();
    } catch (err) {
      onerror(errorText(err));
    } finally {
      saving = false;
    }
  }

  function filteredSortedRows(ws: WorkspaceTab): (string | null)[][] {
    if (!ws.result) return [];
    const q = ws.resultFilter.trim().toLowerCase();
    let rows = q
      ? ws.result.rows.filter(r => r.some(c => (c ?? '').toLowerCase().includes(q)))
      : [...ws.result.rows];
    if (ws.sortCol >= 0) {
      const col = ws.sortCol;
      const dir = ws.sortAsc ? 1 : -1;
      rows.sort((a, b) => {
        const av = a[col] ?? '';
        const bv = b[col] ?? '';
        const an = Number(av);
        const bn = Number(bv);
        if (av !== '' && bv !== '' && !Number.isNaN(an) && !Number.isNaN(bn)) {
          return (an - bn) * dir;
        }
        return av.localeCompare(bv) * dir;
      });
    }
    return rows;
  }

  async function copyTableFormat(ws: WorkspaceTab, fmt: 'md' | 'tsv' | 'json' | 'sql') {
    if (!ws.result) return;
    const cols = ws.result.columns;
    const rows = filteredSortedRows(ws);
    const tableName = ws.selectedTable?.name || 'query_result';
    const out =
      fmt === 'md'
        ? toMarkdownTable(cols, rows)
        : fmt === 'tsv'
          ? toTsv(cols, rows)
          : fmt === 'json'
            ? toJsonRows(cols, rows)
            : toSqlInsert(tableName, cols, rows);
    try {
      await invoke('clipboard_write', { text: out });
    } catch {
      await navigator.clipboard.writeText(out).catch(() => {});
    }
  }

  async function copyCellValue(cell: string | null) {
    const text = cell ?? 'NULL';
    try {
      await invoke('clipboard_write', { text });
    } catch {
      await navigator.clipboard.writeText(text).catch(() => {});
    }
  }

  async function runSql(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId || ws.busy) return;
    let queryToRun = ws.sql;
    if (sqlTextarea && sqlTextarea.selectionStart !== sqlTextarea.selectionEnd) {
      const sel = ws.sql.slice(sqlTextarea.selectionStart, sqlTextarea.selectionEnd).trim();
      if (sel) queryToRun = sel;
    }
    const isDestructive =
      /\b(DROP|TRUNCATE)\b/i.test(queryToRun) ||
      (/\b(DELETE\s+FROM|UPDATE\s+\S+\s+SET)\b/i.test(queryToRun) && !/\bWHERE\b/i.test(queryToRun));
    if (isDestructive) {
      if (
        !(await confirm(
          'PERINGATAN: Query Berbahaya (Destructive SQL Guard)',
          `Query ini memuat operasi destruktif (DROP / TRUNCATE / DELETE-UPDATE tanpa WHERE) pada database "${ws.selectedDb || ws.conn.label}":\n\n${queryToRun.slice(0, 400)}`
        ))
      )
        return;
    } else if (
      !/^\s*(SELECT\b|SHOW\b|EXPLAIN\b|DESCRIBE\b|USE\b|PING\s*$)/i.test(queryToRun) &&
      !(await confirm(
        'Jalankan perintah database?',
        'Perintah ini dapat mengubah data atau struktur. Periksa query dan target koneksi sebelum melanjutkan.'
      ))
    )
      return;
    patchWs(wsId, w => {
      w.busy = true;
    });
    try {
      if (ws.selectedDb) {
        await invoke('db_use_database', { sessionId: ws.sessionId, database: ws.selectedDb }).catch(() => {});
      }
      const res = await invoke<Result>('db_run', { sessionId: ws.sessionId, sql: queryToRun });
      patchWs(wsId, w => {
        w.result = res;
        w.sortCol = -1;
        w.resultFilter = '';
      });
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(wsId, w => {
        w.busy = false;
      });
    }
  }

  async function closeWorkspace(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (ws?.sessionId) {
      await invoke('db_disconnect', { sessionId: ws.sessionId }).catch(() => {});
    }
    const idx = workspaces.findIndex(x => x.id === wsId);
    workspaces = workspaces.filter(x => x.id !== wsId);
    if (activeWsId === wsId) {
      activeWsId = workspaces[Math.max(0, idx - 1)]?.id ?? null;
    }
  }

  let teams = $state<TeamSummary[]>([]);

  // Reveal password di modal Edit Database
  let editShowPass = $state(false);
  let editRevealPrompt = $state(false);
  let editRevealMaster = $state('');
  let editRevealBusy = $state(false);
  let editRevealError = $state('');
  let editRevealCopied = $state(false);
  let editRevealTimer: ReturnType<typeof setTimeout> | undefined;

  // Modal Bagikan Database ke Team
  let shareConn = $state<Conn | null>(null);
  let shareTeamId = $state('');
  let shareStripSecrets = $state(false);
  let shareBusy = $state(false);

  const selectedShareTeam = $derived(teams.find(t => t.id === shareTeamId) ?? null);
  const canManageShareTeam = $derived(
    selectedShareTeam ? ['master', 'admin'].includes(selectedShareTeam.role) : false
  );
  const dedupedConns = $derived(dedupeDbConnsByIdentity(connections, teams));

  function openEditConn(c: Conn) {
    clearTimeout(editRevealTimer);
    editShowPass = false;
    editRevealPrompt = false;
    editRevealMaster = '';
    editRevealError = '';
    editRevealCopied = false;
    editing = { ...c, password: undefined };
  }

  async function revealDbPassword() {
    if (!editing?.id || editRevealBusy) return;
    editRevealBusy = true;
    editRevealError = '';
    try {
      const plain = await invoke<string>('vault_reveal_db_password', {
        dbId: editing.id,
        masterPassword: editRevealMaster,
      });
      editing = { ...editing, password: plain };
      editShowPass = true;
      editRevealPrompt = false;
      editRevealMaster = '';
      clearTimeout(editRevealTimer);
      editRevealTimer = setTimeout(() => {
        editShowPass = false;
        if (editing) editing = { ...editing, password: undefined };
      }, 60_000);
    } catch (e) {
      editRevealError = errorText(e);
    } finally {
      editRevealBusy = false;
    }
  }

  async function copyDbPassword() {
    const val = editing?.password;
    if (!val) return;
    try {
      await invoke('clipboard_write', { text: val });
    } catch {
      await navigator.clipboard.writeText(val).catch(() => {});
    }
    editRevealCopied = true;
    setTimeout(() => (editRevealCopied = false), 2000);
  }

  function openShareConn(c: Conn) {
    if (!teams.length) {
      onerror('Belum ada Team aktif. Buat atau gabung Team di menu Team terlebih dahulu.');
      return;
    }
    shareConn = c;
    shareTeamId = teams[0].id;
    shareStripSecrets = false;
  }

  async function submitShareConn(e: SubmitEvent) {
    e.preventDefault();
    if (!shareConn || !selectedShareTeam || shareBusy) return;
    shareBusy = true;
    try {
      await invoke('team_set_record_scope', {
        kind: 'database',
        recordId: shareConn.id,
        teamId: canManageShareTeam ? selectedShareTeam.id : null,
        proposedTeamId: !canManageShareTeam ? selectedShareTeam.id : null,
        stripSecrets: canManageShareTeam && shareStripSecrets,
      });
      shareConn = null;
      await invoke('team_sync_all').catch(() => {});
      await refresh();
    } catch (err) {
      onerror(errorText(err));
    } finally {
      shareBusy = false;
    }
  }

  onMount(() => {
    void refresh();
    void invoke<TeamSummary[]>('teams_list')
      .then(list => (teams = list))
      .catch(() => (teams = []));
  });
  onDestroy(() => {
    destroyed = true;
    clearTimeout(editRevealTimer);
    for (const w of workspaces) {
      if (w.sessionId) void invoke('db_disconnect', { sessionId: w.sessionId }).catch(() => {});
    }
  });
</script>

{#if readonly}
  <button class="button secondary" onclick={() => (readonly = false)}>
    <ChevronLeft size={15} />Koneksi database
  </button>
  <SqliteReader {onerror} autoOpen />
{:else}
  <!-- Lapis 1: Baris Tab Koneksi Database (ala GoShell Windows) -->
  {#if workspaces.length > 0}
    <div class="db-conn-tabbar">
      <div class="db-conn-tabs">
        {#each workspaces as w (w.id)}
          {@const p = preset(w.conn.engine)}
          <div class="db-conn-pill" class:active={activeWsId === w.id}>
            <button class="db-conn-pill-btn" onclick={() => (activeWsId = w.id)}>
              <span
                class="db-status-dot"
                style={`background:${w.status === 'ready' ? '#22C55E' : w.status === 'failed' ? '#EF4444' : '#F59E0B'}`}
              ></span>
              <span class="db-mini-badge" style={`background:${p.color}28;color:${p.color}`}>{p.abbr}</span>
              <span>{w.conn.label || w.conn.host}</span>
            </button>
            <button class="icon-button" aria-label={`Tutup ${w.conn.label}`} onclick={() => void closeWorkspace(w.id)}>
              <X size={12} />
            </button>
          </div>
        {/each}
        <button class="db-add-tab-btn" class:active={activeWsId === null} onclick={() => (activeWsId = null)}>
          <Plus size={13} />Koneksi
        </button>
      </div>
    </div>
  {/if}

  {#if !activeWs}
    <!-- Mode 1: Daftar Koneksi Database (Grid Kartu ala GoShell Windows) -->
    <div class="page-heading">
      <div>
        <h1>Database</h1>
        <p>PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse — multi-tab, langsung atau lewat tunnel SSH.</p>
      </div>
      <div class="row-actions">
        <button class="button secondary" onclick={() => (uriModal = true)}><Upload size={15} />Impor URI</button>
        <button class="button secondary" onclick={() => (readonly = true)}>Buka SQLite</button>
        <button class="button primary" onclick={add}><Plus size={16} />Koneksi Baru</button>
      </div>
    </div>

    {#if !connections.length}
      <div class="empty-state panel">
        <div class="large-icon"><Database size={30} /></div>
        <h2>Belum ada koneksi database</h2>
        <p>Simpan koneksi database (password ikut terenkripsi di vault) untuk mulai menjelajah database, tabel, dan SQL.</p>
        <button class="button primary" onclick={add}><Plus size={16} />Koneksi Baru</button>
      </div>
    {:else}
      <div class="db-card-grid">
        {#each dedupedConns as item (item.key)}
          {@const c = item.conn}
          {@const p = preset(c.engine)}
          <article class="panel db-card">
            <div class="db-card-head">
              <div class="db-engine-icon" style={`background:${p.color}`}>{p.abbr}</div>
              <div class="db-card-title">
                <h3>{c.label || c.host}</h3>
                <span>{p.name}{#if item.teamNames.length} · {item.teamNames.join(', ')}{/if}</span>
              </div>
              <div class="row-actions">
                {#if teams.length > 0 && !c.team_id}
                  <button class="icon-button" title="Bagikan ke Team" aria-label={`Bagikan ${c.label} ke Team`} onclick={() => openShareConn(c)}>
                    <Users size={14} />
                  </button>
                {/if}
                <button class="icon-button" aria-label={`Edit ${c.label}`} onclick={() => openEditConn(c)}>
                  <Pencil size={14} />
                </button>
                <button class="icon-button danger-text" aria-label={`Hapus ${c.label}`} onclick={() => remove(c)}>
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
            <div class="db-card-meta">
              <code>{c.engine === 'sqlite' ? c.file_path : `${c.username ? c.username + '@' : ''}${c.host}:${c.port}`}</code>
              <small>
                Database: <strong>{c.database || 'Semua database'}</strong>
                {c.ssh_host_id ? ' · via Tunnel SSH' : c.tls ? ' · TLS' : ''}
              </small>
            </div>
            <div class="db-card-footer">
              <button class="button primary small" onclick={() => void openConnection(c)}>
                Buka Workspace<ArrowUpRight size={14} />
              </button>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  {:else}
    <!-- Mode 2: Workspace ala phpMyAdmin (Pohon Database Kiri + Ringkasan/Data/Struktur/SQL Kanan) -->
    {@const ws = activeWs}
    {@const p = preset(ws.conn.engine)}
    {#if ws.status === 'connecting'}
      <div class="empty-state panel">
        <LoaderCircle size={28} class="spin" />
        <h3>Menyambung ke {ws.conn.label || ws.conn.host}…</h3>
        <p>{p.name} · {ws.conn.host}:{ws.conn.port}</p>
      </div>
    {:else if ws.status === 'failed'}
      <div class="empty-state panel">
        <h3>Gagal tersambung</h3>
        <p class="inline-error">{ws.failMessage}</p>
        <div class="row-actions">
          <button class="button primary" onclick={() => void connectWorkspace(ws.id)}>
            <RefreshCw size={14} />Coba lagi
          </button>
          <button class="button secondary" onclick={() => void closeWorkspace(ws.id)}>Tutup Tab</button>
        </div>
      </div>
    {:else}
      {@const userDbs = ws.databases.filter(d => !SYSTEM_DBS.has(d.toLowerCase()))}
      {@const sysDbs = ws.databases.filter(d => SYSTEM_DBS.has(d.toLowerCase()))}
      <div class="db-ws-shell" class:no-tree={!showTree}>
        {#if showTree}
          <aside class="panel db-ws-tree">
            <div class="db-tree-head">
              <div class="db-engine-icon small" style={`background:${p.color}`}>{p.abbr}</div>
              <div class="db-tree-title">
                <strong>{ws.conn.label || ws.conn.host}</strong>
                <small>{p.name}</small>
              </div>
              <button
                class="icon-button"
                title="Muat ulang daftar"
                onclick={() => ws.selectedDb && void loadDbTables(ws.id, ws.selectedDb, true)}
              >
                <RefreshCw size={14} />
              </button>
            </div>

            <div class="search-field">
              <Search size={14} />
              <input
                placeholder="Cari database / tabel…"
                aria-label="Cari database atau tabel"
                value={ws.treeFilter}
                oninput={e => patchWs(ws.id, w => (w.treeFilter = e.currentTarget.value))}
              />
            </div>

            <div class="db-tree-scroll">
              <div class="db-tree-label">DATABASE ({userDbs.length})</div>
              {#each userDbs as dbName}
                {@render dbTreeNode(ws, dbName)}
              {/each}

              {#if sysDbs.length > 0}
                <button
                  class="db-sys-toggle"
                  onclick={() => patchWs(ws.id, w => (w.showSystem = !w.showSystem))}
                >
                  {#if ws.showSystem}<ChevronDown size={13} />{:else}<ChevronRight size={13} />{/if}
                  <span>SISTEM</span>
                  <span class="badge neutral">{sysDbs.length}</span>
                </button>
                {#if ws.showSystem}
                  {#each sysDbs as dbName}
                    {@render dbTreeNode(ws, dbName)}
                  {/each}
                {/if}
              {/if}
            </div>
          </aside>
        {/if}

        <div class="db-ws-main">
          <!-- Breadcrumb & Tab Mode (Jelajah / Struktur / SQL) -->
          <div class="panel db-ws-topbar">
            <div class="db-breadcrumbs">
              <button class="icon-button" title={showTree ? 'Sembunyikan pohon database' : 'Tampilkan pohon database'} onclick={() => (showTree = !showTree)}>
                <PanelLeftClose size={16} />
              </button>
              <button class="crumb-btn" onclick={() => patchWs(ws.id, w => { w.selectedTable = null; w.viewMode = 'overview'; })}>
                <Server size={13} />{ws.conn.label || ws.conn.host}
              </button>
              {#if ws.selectedDb}
                <ChevronRight size={13} />
                <button class="crumb-btn" class:active={!ws.selectedTable} onclick={() => void selectDatabase(ws.id, ws.selectedDb!, true)}>
                  <Database size={13} />{ws.selectedDb}
                </button>
              {/if}
              {#if ws.selectedTable}
                <ChevronRight size={13} />
                <span class="crumb-btn active">
                  {#if ws.selectedTable.is_view}<Eye size={13} />{:else}<Table2 size={13} />{/if}
                  {ws.selectedTable.name}
                </span>
              {/if}
            </div>

            <div class="segmented">
              <button
                class:active={ws.viewMode === 'overview'}
                onclick={() => patchWs(ws.id, w => (w.viewMode = 'overview'))}
              >
                <Database size={13} />Ringkasan
              </button>
              <button
                class:active={ws.viewMode === 'browse'}
                disabled={!ws.selectedTable}
                onclick={() => ws.selectedTable && ws.selectedDb && void openTable(ws.id, ws.selectedDb, ws.selectedTable, 'browse', ws.offset)}
              >
                <Table2 size={13} />Jelajah
              </button>
              <button
                class:active={ws.viewMode === 'structure'}
                disabled={!ws.selectedTable}
                onclick={() => ws.selectedTable && ws.selectedDb && void openTable(ws.id, ws.selectedDb, ws.selectedTable, 'structure')}
              >
                <Columns3 size={13} />Struktur
              </button>
              <button
                class:active={ws.viewMode === 'sql'}
                onclick={() => patchWs(ws.id, w => (w.viewMode = 'sql'))}
              >
                <Code2 size={13} />SQL
              </button>
            </div>
          </div>

          <!-- Konten Utama -->
          {#if ws.viewMode === 'overview'}
            {@const curTables = ws.selectedDb ? (ws.dbTables[ws.selectedDb] ?? []) : []}
            <section class="panel db-overview-panel">
              <div class="section-heading">
                <h3>
                  <Database size={16} />
                  {ws.selectedDb ? `Database: ${ws.selectedDb}` : 'Pilih database di panel kiri'}
                  <span class="badge neutral">{curTables.length} tabel</span>
                </h3>
                <div class="row-actions">
                  <button class="button secondary small" onclick={() => patchWs(ws.id, w => (w.viewMode = 'sql'))}>
                    <Code2 size={14} />Buka SQL
                  </button>
                </div>
              </div>
              {#if ws.selectedDb && ws.loadingDbs.includes(ws.selectedDb)}
                <div class="compact-empty"><LoaderCircle size={20} class="spin" /><p>Memuat daftar tabel…</p></div>
              {:else if !curTables.length}
                <div class="compact-empty">
                  <Table2 size={26} />
                  <p>{ws.selectedDb ? `Belum ada tabel pada database ${ws.selectedDb}.` : 'Klik salah satu database di sidebar kiri untuk melihat daftar tabel.'}</p>
                </div>
              {:else}
                <div class="result-scroll">
                  <table>
                    <thead>
                      <tr><th>Tabel / View</th><th>Jenis</th><th>Aksi</th></tr>
                    </thead>
                    <tbody>
                      {#each curTables as t (t.schema + '.' + t.name)}
                        <tr>
                          <td>
                            <button class="text-button" onclick={() => ws.selectedDb && void openTable(ws.id, ws.selectedDb, t, 'browse', 0)}>
                              {#if t.is_view}<Eye size={14} />{:else}<Table2 size={14} />{/if}
                              <strong>{t.name}</strong>
                            </button>
                          </td>
                          <td><span class="badge neutral">{t.is_view ? 'View' : 'Tabel'}</span></td>
                          <td>
                            <div class="row-actions">
                              <button class="button secondary small" onclick={() => ws.selectedDb && void openTable(ws.id, ws.selectedDb, t, 'browse', 0)}>
                                Jelajah
                              </button>
                              <button class="button secondary small" onclick={() => ws.selectedDb && void openTable(ws.id, ws.selectedDb, t, 'structure')}>
                                Struktur
                              </button>
                            </div>
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </section>
          {:else if ws.viewMode === 'structure'}
            <section class="panel results-panel">
              <div class="section-heading">
                <h3>
                  <Columns3 size={16} />Struktur: {ws.selectedTable?.name}
                  {#if ws.structure}<span class="muted">{ws.structure.rows.length} kolom</span>{/if}
                </h3>
              </div>
              {#if ws.busy}
                <div class="compact-empty"><LoaderCircle size={20} class="spin" /><p>Memuat struktur tabel…</p></div>
              {:else if ws.structure}
                <div class="result-scroll">
                  <table>
                    <thead><tr>{#each ws.structure.columns as c}<th>{c}</th>{/each}</tr></thead>
                    <tbody>
                      {#each ws.structure.rows as r}
                        <tr>{#each r as cell}<td class:null-value={cell === null}>{cell ?? 'NULL'}</td>{/each}</tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </section>
          {:else}
            {#if ws.viewMode === 'sql'}
              <section class="panel sql-panel">
                <textarea
                  bind:this={sqlTextarea}
                  class="sql-input"
                  aria-label="Query SQL"
                  value={ws.sql}
                  oninput={e => patchWs(ws.id, w => (w.sql = e.currentTarget.value))}
                  spellcheck="false"
                  onkeydown={e => {
                    if (e.ctrlKey && e.key === 'Enter') {
                      e.preventDefault();
                      void runSql(ws.id);
                    }
                  }}
                ></textarea>
                <div class="sql-actions">
                  <span class="muted">Ctrl+Enter (blok sebagian SQL untuk jalankan seleksi) · Database aktif: <code>{ws.selectedDb || 'default'}</code></span>
                  <button class="button primary small" disabled={ws.busy} onclick={() => void runSql(ws.id)}>
                    <Play size={14} />{ws.busy ? 'Menjalankan…' : 'Jalankan query'}
                  </button>
                </div>
              </section>
            {/if}

            {#if ws.result}
              {@const shownRows = filteredSortedRows(ws)}
              <section class="panel results-panel">
                <div class="section-heading">
                  <h3>
                    {ws.viewMode === 'browse' && ws.selectedTable ? ws.selectedTable.name : 'Hasil Query'}
                    <span class="muted">
                      {shownRows.length}/{ws.result.rows.length} baris · {ws.result.elapsed_ms} ms{ws.result.truncated ? ' · dibatasi' : ''}{ws.result.affected !== null ? ` · ${ws.result.affected} terpengaruh` : ''}
                    </span>
                  </h3>
                  <div class="row-actions">
                    <input
                      style="width:150px;padding:4px 8px;font-size:12px"
                      placeholder="Filter hasil…"
                      aria-label="Filter baris hasil"
                      value={ws.resultFilter}
                      oninput={e => patchWs(ws.id, w => (w.resultFilter = e.currentTarget.value))}
                    />
                    {#if ws.viewMode === 'browse'}
                      <button class="button small secondary" onclick={() => patchWs(ws.id, w => (w.viewMode = 'sql'))}>
                        <Code2 size={13} />Edit SQL
                      </button>
                    {/if}
                    <button class="button small secondary" title="Salin sebagai Markdown Table" onclick={() => void copyTableFormat(ws, 'md')}>
                      <Copy size={13} />MD
                    </button>
                    <button class="button small secondary" title="Salin sebagai TSV (Excel)" onclick={() => void copyTableFormat(ws, 'tsv')}>
                      <Copy size={13} />TSV
                    </button>
                    <button class="button small secondary" title="Salin sebagai JSON" onclick={() => void copyTableFormat(ws, 'json')}>
                      <Copy size={13} />JSON
                    </button>
                    <button class="button small secondary" title="Salin sebagai pernyataan SQL INSERT" onclick={() => void copyTableFormat(ws, 'sql')}>
                      <Copy size={13} />SQL
                    </button>
                    <button
                      class="button small secondary"
                      onclick={() =>
                        invoke('export_csv', { columns: ws.result!.columns, rows: shownRows }).catch(e =>
                          onerror(errorText(e))
                        )}
                    >
                      <Download size={14} />CSV
                    </button>
                  </div>
                </div>
                <div class="result-scroll">
                  <table>
                    <thead>
                      <tr>
                        {#each ws.result.columns as c, colIdx}
                          <th
                            style="cursor:pointer;user-select:none"
                            title="Klik untuk urutkan kolom"
                            onclick={() =>
                              patchWs(ws.id, w => {
                                if (w.sortCol === colIdx) w.sortAsc = !w.sortAsc;
                                else {
                                  w.sortCol = colIdx;
                                  w.sortAsc = true;
                                }
                              })}
                          >
                            {c}{ws.sortCol === colIdx ? (ws.sortAsc ? ' ▲' : ' ▼') : ''}
                          </th>
                        {/each}
                      </tr>
                    </thead>
                    <tbody>
                      {#each shownRows as r}
                        <tr>
                          {#each r as cell}
                            <td
                              class:null-value={cell === null}
                              title="Klik ganda untuk menyalin isi sel"
                              ondblclick={() => void copyCellValue(cell)}
                            >
                              {cell ?? 'NULL'}
                            </td>
                          {/each}
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
                {#if ws.viewMode === 'browse' && ws.selectedTable && ws.selectedDb}
                  <div class="sql-actions">
                    <button
                      class="button small secondary"
                      disabled={ws.busy || ws.offset === 0}
                      onclick={() => void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', Math.max(0, ws.offset - 200))}
                    >
                      <ChevronLeft size={14} />Sebelumnya
                    </button>
                    <span>{ws.offset + 1}–{ws.offset + ws.result.rows.length}</span>
                    <button
                      class="button small secondary"
                      disabled={ws.busy || ws.result.rows.length < 200}
                      onclick={() => void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', ws.offset + 200)}
                    >
                      Berikutnya<ChevronRight size={14} />
                    </button>
                  </div>
                {/if}
              </section>
            {/if}
          {/if}
        </div>
      </div>
    {/if}
  {/if}
{/if}

{#snippet dbTreeNode(ws: WorkspaceTab, dbName: string)}
  {@const expanded = ws.expanded.includes(dbName)}
  {@const loading = ws.loadingDbs.includes(dbName)}
  {@const tbls = ws.dbTables[dbName]}
  {@const filter = ws.treeFilter.trim().toLowerCase()}
  {@const shownTables = tbls?.filter(t => !filter || t.name.toLowerCase().includes(filter)) ?? []}
  {#if !filter || dbName.toLowerCase().includes(filter) || shownTables.length > 0}
    <div class="db-node-row" class:selected={ws.selectedDb === dbName && !ws.selectedTable}>
      <button class="icon-button" aria-label={`Buka/tutup ${dbName}`} onclick={() => void toggleDbNode(ws.id, dbName)}>
        {#if expanded}<ChevronDown size={13} />{:else}<ChevronRight size={13} />{/if}
      </button>
      <button class="db-node-label" onclick={() => void selectDatabase(ws.id, dbName, true)}>
        <Database size={13} color={ws.selectedDb === dbName ? 'var(--accent)' : '#F97316'} />
        <span>{dbName}</span>
        {#if loading}
          <LoaderCircle size={12} class="spin" />
        {:else if tbls}
          <small>{tbls.length}</small>
        {/if}
      </button>
    </div>
    {#if expanded && tbls}
      <div class="db-node-children">
        {#if !shownTables.length}
          <span class="db-node-empty">Tidak ada tabel</span>
        {:else}
          {#each shownTables as t (t.schema + '.' + t.name)}
            <button
              class="db-table-item"
              class:active={ws.selectedDb === dbName && ws.selectedTable?.name === t.name}
              onclick={() => void openTable(ws.id, dbName, t, 'browse', 0)}
            >
              {#if t.is_view}<Eye size={12} />{:else}<Table2 size={12} />{/if}
              <span>{t.name}</span>
            </button>
          {/each}
        {/if}
      </div>
    {/if}
  {/if}
{/snippet}

{#if uriModal}
  <Modal title="Impor Koneksi Database dari URI / .env" subtitle="Mendukung postgres://, mysql://, mariadb://, redis://, mongodb://, sqlserver://, clickhouse://" onclose={() => (uriModal = false)}>
    <form onsubmit={importUriSubmit}>
      <div class="form-body">
        <label>Nama koneksi <span class="optional">opsional</span><input bind:value={uriLabel} placeholder="Contoh: Production DB" /></label>
        <label>
          Connection URI atau baris .env
          <input
            bind:value={uriInput}
            required
            placeholder="mysql://user:password@172.16.0.178:3306/nama_db"
            data-initial-focus
          />
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (uriModal = false)}>Batal</button>
        <button class="button primary" disabled={saving}>Impor & Simpan</button>
      </div>
    </form>
  </Modal>
{/if}

{#if editing}
  <Modal
    title={editing.id ? 'Edit koneksi database' : 'Koneksi Database Baru'}
    subtitle="Kredensial disimpan di vault terenkripsi."
    onclose={() => (editing = null)}
  >
    <form onsubmit={save}>
      <div class="form-body">
        <label>Nama koneksi<input bind:value={editing.label} required maxlength="128" data-initial-focus /></label>
        <label>
          Engine
          <select bind:value={editing.engine} onchange={engineChanged}>
            {#each engines as e}<option value={e.id}>{e.name}</option>{/each}
          </select>
        </label>
        {#if editing.engine === 'sqlite'}
          <label>File SQLite<input bind:value={editing.file_path} required /></label>
          <button
            type="button"
            class="button secondary"
            onclick={async () => {
              const file = await invoke<string | null>('db_pick_sqlite');
              if (file && editing) editing.file_path = file;
            }}
          >
            Pilih file
          </button>
          <p class="field-hint">Koneksi ini mengizinkan penulisan. Gunakan Buka SQLite untuk pemeriksaan baca saja.</p>
        {:else}
          <div class="form-row">
            <label>Host<input bind:value={editing.host} required /></label>
            <label>Port<input type="number" bind:value={editing.port} min="1" max="65535" required /></label>
          </div>
          <div class="form-row">
            <label>Username<input bind:value={editing.username} autocomplete="off" /></label>
            <label>
              Password
              <div class="row-actions">
                <input
                  style="flex:1"
                  type={editShowPass ? 'text' : 'password'}
                  value={editing.password ?? ''}
                  oninput={e => {
                    if (editing) editing.password = e.currentTarget.value;
                  }}
                  placeholder={editing.has_password ? 'Tersimpan · biarkan untuk mempertahankan' : ''}
                  autocomplete="new-password"
                />
                {#if editing.id && editing.has_password && editing.password === undefined}
                  <button
                    type="button"
                    class="icon-button"
                    title="Lihat password (verifikasi master password)"
                    onclick={() => {
                      editRevealPrompt = !editRevealPrompt;
                      editRevealError = '';
                    }}
                  >
                    <Eye size={15} />
                  </button>
                {:else if editing.password}
                  <button
                    type="button"
                    class="icon-button"
                    title={editShowPass ? 'Sembunyikan' : 'Tampilkan'}
                    onclick={() => (editShowPass = !editShowPass)}
                  >
                    {#if editShowPass}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
                  </button>
                  {#if editShowPass}
                    <button type="button" class="icon-button" title="Salin password" onclick={() => void copyDbPassword()}>
                      {#if editRevealCopied}<Check size={14} />{:else}<Copy size={14} />{/if}
                    </button>
                  {/if}
                {/if}
              </div>
            </label>
          </div>
          {#if editRevealPrompt}
            <div class="panel" style="padding:10px;display:flex;flex-direction:column;gap:8px">
              <small>Masukkan <strong>Master Password</strong> untuk menampilkan kata sandi database selama 60 detik:</small>
              <div class="row-actions">
                <input
                  style="flex:1"
                  type="password"
                  bind:value={editRevealMaster}
                  placeholder="Master password vault"
                  onkeydown={e => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      void revealDbPassword();
                    }
                  }}
                />
                <button type="button" class="button primary small" disabled={editRevealBusy || !editRevealMaster} onclick={() => void revealDbPassword()}>
                  {editRevealBusy ? 'Memeriksa…' : 'Tampilkan'}
                </button>
              </div>
              {#if editRevealError}<div class="inline-error">{editRevealError}</div>{/if}
            </div>
          {/if}
          <label>Database <span class="optional">kosongkan untuk jelajahi semua database</span><input bind:value={editing.database} /></label>
          <label>
            Tunnel SSH
            <select bind:value={editing.ssh_host_id}>
              <option value={null}>Langsung</option>
              {#each hosts as h}<option value={h.id}>{h.label || h.hostname}</option>{/each}
            </select>
          </label>
          <label class="check-label"><input type="checkbox" bind:checked={editing.tls} />Gunakan TLS</label>
          {#if editing.tls}
            <label class="check-label"><input type="checkbox" bind:checked={editing.tls_verify} />Verifikasi sertifikat dan nama server</label>
            {#if !editing.tls_verify}
              <div class="inline-error">Identitas server TLS tidak diverifikasi. Aktifkan hanya jika Anda menerima risikonya.</div>
            {/if}
            <label>
              CA internal (PEM, opsional)
              <textarea
                rows="3"
                value={editing.tls_ca_pem ?? ''}
                oninput={e => {
                  if (editing) editing.tls_ca_pem = e.currentTarget.value || null;
                }}
              ></textarea>
            </label>
          {/if}
        {/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (editing = null)}>Batal</button>
        <button class="button primary" disabled={saving}>Simpan koneksi</button>
      </div>
    </form>
  </Modal>
{/if}

{#if shareConn}
  <Modal
    title={`Bagikan "${shareConn.label || shareConn.host}" ke Team`}
    subtitle="Pilih team tujuan. Anggota team akan menerima koneksi database ini setelah Sync Team."
    onclose={() => (shareConn = null)}
  >
    <form onsubmit={submitShareConn}>
      <div class="form-body">
        <label>
          Pilih Team Tujuan
          <select bind:value={shareTeamId} required>
            {#each teams as t (t.id)}
              <option value={t.id}>
                {t.name} ({t.role === 'master' ? 'Ketua' : t.role === 'admin' ? 'Admin' : 'Anggota'})
              </option>
            {/each}
          </select>
        </label>
        {#if canManageShareTeam}
          <label class="check-label">
            <input type="checkbox" bind:checked={shareStripSecrets} />
            Bagikan tanpa rahasia (password database tidak ikut dibagikan)
          </label>
        {:else}
          <p class="field-hint">
            Koneksi ini akan dikirim sebagai <em>Usulan</em> untuk disetujui Ketua/Admin team.
          </p>
        {/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (shareConn = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={shareBusy || !shareTeamId}>
          <Users size={14} /> {shareBusy ? 'Memproses…' : canManageShareTeam ? 'Bagikan ke Team' : 'Usulkan ke Team'}
        </button>
      </div>
    </form>
  </Modal>
{/if}

<style>
  .db-conn-tabbar {
    margin-bottom: 12px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border, rgba(148, 163, 184, 0.16));
  }
  .db-conn-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .db-conn-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 6px 3px 8px;
    border-radius: 8px;
    border: 1px solid var(--border, rgba(148, 163, 184, 0.16));
    background: rgba(148, 163, 184, 0.06);
  }
  .db-conn-pill.active {
    border-color: var(--accent);
    background: rgba(63, 208, 180, 0.1);
  }
  .db-conn-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: none;
    border: 0;
    color: var(--text);
    cursor: pointer;
    font-size: 12.5px;
  }
  .db-status-dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
  }
  .db-mini-badge {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
  }
  .db-add-tab-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px dashed var(--border, rgba(148, 163, 184, 0.3));
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    font-size: 12px;
  }
  .db-add-tab-btn.active,
  .db-add-tab-btn:hover {
    color: var(--text);
    border-color: var(--accent);
  }
  .db-card-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: 14px;
  }
  .db-card {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .db-card-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .db-engine-icon {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    color: #fff;
    font-weight: 700;
    font-size: 13px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }
  .db-engine-icon.small {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    font-size: 11px;
  }
  .db-card-title {
    flex: 1;
    min-width: 0;
  }
  .db-card-title h3 {
    margin: 0;
    font-size: 14.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db-card-title span {
    font-size: 11.5px;
    color: var(--muted);
  }
  .db-card-meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .db-card-meta code {
    font-size: 12px;
    color: var(--text);
    word-break: break-all;
  }
  .db-card-footer {
    display: flex;
    justify-content: flex-end;
  }
  .db-ws-shell {
    display: grid;
    grid-template-columns: 270px 1fr;
    gap: 12px;
    align-items: start;
  }
  .db-ws-shell.no-tree {
    grid-template-columns: 1fr;
  }
  .db-ws-tree {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: calc(100vh - 170px);
  }
  .db-tree-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .db-tree-title {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .db-tree-title strong {
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db-tree-title small {
    font-size: 11px;
    color: var(--muted);
  }
  .db-tree-scroll {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .db-tree-label {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    color: var(--muted);
    padding: 4px 6px;
  }
  .db-node-row {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .db-node-row.selected {
    background: rgba(63, 208, 180, 0.14);
  }
  .db-node-label {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 6px;
    background: none;
    border: 0;
    color: var(--text);
    cursor: pointer;
    font-size: 12.5px;
    text-align: left;
  }
  .db-node-label span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db-node-label small {
    color: var(--muted);
    font-size: 11px;
  }
  .db-node-children {
    display: flex;
    flex-direction: column;
    padding-left: 22px;
    gap: 1px;
    margin-bottom: 4px;
  }
  .db-table-item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 6px;
    background: none;
    border: 0;
    color: var(--muted);
    cursor: pointer;
    font-size: 12px;
    text-align: left;
  }
  .db-table-item:hover,
  .db-table-item.active {
    background: rgba(63, 208, 180, 0.12);
    color: var(--text);
  }
  .db-table-item span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db-node-empty {
    font-size: 11.5px;
    color: var(--muted);
    padding: 2px 8px;
  }
  .db-sys-toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding: 5px 6px;
    background: none;
    border: 0;
    color: var(--muted);
    cursor: pointer;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.05em;
  }
  .db-ws-main {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }
  .db-ws-topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 12px;
    flex-wrap: wrap;
  }
  .db-breadcrumbs {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .crumb-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: none;
    border: 0;
    color: var(--muted);
    cursor: pointer;
    font-size: 12.5px;
    padding: 3px 6px;
    border-radius: 6px;
  }
  .crumb-btn.active,
  .crumb-btn:hover {
    color: var(--text);
    font-weight: 600;
  }
  .db-overview-panel {
    padding: 14px;
  }
</style>
