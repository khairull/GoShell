<script lang="ts">
  import { mod, shortcut } from '../lib/platform';
  import { markTeamDirty, onTeamData, sendTeamChanges } from '../lib/teamSync';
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
    Filter,
    RotateCcw,
    Save,
    History,
    Sparkles,
    PanelRight,
    FileCode2,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import SqliteReader from './SqliteReader.svelte';
  import { errorText, getRevealDurationMs } from '../lib/types';
  import type { Host, ApiError, TeamSummary } from '../lib/types';
  import { toJsonRows, toMarkdownTable, toSqlInsert, toTsv } from '../lib/dbExport';
  import { dedupeDbConnsByIdentity } from '../lib/multiTeam';
  import { drafts } from '../lib/drafts';
  import { keepEol } from '../lib/eol';
  import { mergeEdit, mergeEntries } from '../lib/mergeEdit';
  import {
    buildAddColumnSql,
    buildCreateIndexSql,
    buildCreateTableDdl,
    buildDeleteSql,
    buildFilterSelectSql,
    buildInsertSql,
    buildSqlDump,
    buildTableDbml,
    buildUpdateSql,
    detectFullTableScan,
    findPrimaryKeyColumns,
    isBinaryCell,
    parseStructureMeta,
    formatSql,
    parseCsvOrJsonImport,
    tryPrettyJson,
    type ColumnMeta,
    type FilterOp,
    type FilterClause,
  } from '../lib/dbStudio';
  import { parseExternalDbConnections, type ImportedDbConn } from '../lib/dbImporters';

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
  type Relation = { from_table: string; from_column: string; to_table: string; to_column: string; constraint_name: string };
  /** DDL asli & relasi FK dari core untuk tabel `key` (`db\u0000schema\u0000tabel`), dimuat saat tab Struktur dibuka. */
  type StructureExtra = { key: string; ddl: string | null; relations: Relation[] };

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
    openTables: { db: string; table: Table }[];
    viewMode: 'overview' | 'browse' | 'structure' | 'sql';
    sql: string;
    result: Result | null;
    /** Tabel asal `result` (lihat `structureKey`); kosong = hasil kueri, tidak bisa disunting. */
    resultOf: string;
    structure: Result | null;
    structureExtra: StructureExtra | null;
    offset: number;
    pageSize: number;
    treeFilter: string;
    resultFilter: string;
    filterCol: string;
    filterOp: FilterOp;
    filterVal: string;
    filterApplied: boolean;
    /** Filter yang dipakai memuat baris di layar (isian filter bisa sudah diubah tetapi belum diterapkan). */
    loadedFilter: FilterClause | null;
    sortCol: number;
    sortAsc: boolean;
    selectedRowIdx: number;
    inspectorOpen: boolean;
    editingCell: { rowIdx: number; colIdx: number; value: string } | null;
    pendingEdits: Record<number, Record<number, string | null>>;
    pendingDeletes: number[];
    queryHistory: { sql: string; ms: number; rows: number; at: string }[];
    showHistory: boolean;
    showSaved: boolean;
    explainWarning: boolean;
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
  let editingOriginal: Conn | null = null;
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
    editingOriginal = null;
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
      let connection = $state.snapshot(editing) as Conn;
      if (connection.id && editingOriginal) {
        // Koneksi bisa berubah lewat sinkron selagi formulir terbuka: hanya yang diubah di sini yang ditimpa
        const latest = (await invoke<Conn[]>('db_connections')).find(c => c.id === connection.id);
        if (!latest) throw new Error('Koneksi ini sudah dihapus dari perangkat lain.');
        connection = mergeEdit(editingOriginal, connection, { ...latest, password: undefined });
      }
      await invoke('db_save', { connection });
      markTeamDirty();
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
      markTeamDirty();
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
      openTables: [],
      viewMode: 'overview',
      sql: drafts.sql.get(c.id) ?? (c.engine === 'mongodb' ? '{"ping":1}' : c.engine === 'redis' ? 'PING' : 'SELECT 1;'),
      result: null,
      resultOf: '',
      structure: null,
      structureExtra: null,
      offset: 0,
      pageSize: 200,
      treeFilter: '',
      resultFilter: '',
      filterCol: '',
      filterOp: '=',
      filterVal: '',
      filterApplied: false,
      loadedFilter: null,
      sortCol: -1,
      sortAsc: true,
      selectedRowIdx: -1,
      inspectorOpen: false,
      editingCell: null,
      pendingEdits: {},
      pendingDeletes: [],
      queryHistory: (vaultDbMeta.QueryHistory?.[c.id] ?? []).map(sql => ({
        sql,
        ms: 0,
        rows: 0,
        at: 'Vault',
      })),
      showHistory: false,
      showSaved: false,
      explainWarning: false,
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
      if (destroyed || !workspaces.some(x => x.id === wsId)) {
        await invoke('db_disconnect', { sessionId: sid });
        return;
      }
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
      const list = await onDb(ws.sessionId, dbName, switched =>
        switched
          ? invoke<Table[]>('db_tables_in', { sessionId: ws.sessionId, database: dbName })
          : invoke<Table[]>('db_tables', { sessionId: ws.sessionId })
      );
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

  async function showServer(wsId: string) {
    if (!(await discardOk(wsId))) return;
    patchWs(wsId, w => {
      w.selectedTable = null;
      w.viewMode = 'overview';
    });
  }

  async function selectDatabase(wsId: string, dbName: string, expand = true) {
    if (!(await discardOk(wsId))) return;
    patchWs(wsId, w => {
      w.selectedDb = dbName;
      w.selectedTable = null;
      w.viewMode = 'overview';
      if (expand && !w.expanded.includes(dbName)) w.expanded = [...w.expanded, dbName];
    });
    await loadDbTables(wsId, dbName);
  }

  let previewSqlModal = $state<{ wsId: string; statements: string[] } | null>(null);
  let insertRowModal = $state<{
    wsId: string;
    db: string;
    table: Table;
    columns: ColumnMeta[];
    values: Record<string, string>;
  } | null>(null);

  // Saved Queries & Query History terenkripsi di Vault (`db_meta`, kompatibel dengan GoShell Windows)
  const SAVED_Q_KEY = 'goshell-linux-saved-queries';
  interface SavedQuery {
    id: string;
    name: string;
    sql: string;
    engine: string;
  }
  interface VaultDbMeta {
    Version?: number;
    Diagrams?: Record<string, unknown>;
    SavedQueries?: Record<string, string>;
    QueryHistory?: Record<string, string[]>;
    [extra: string]: unknown;
  }
  let vaultDbMeta = $state<VaultDbMeta>({ Version: 1, Diagrams: {}, SavedQueries: {}, QueryHistory: {} });
  let savedQueries = $state<SavedQuery[]>([]);
  let saveQueryModal = $state<{ wsId: string; name: string; sql: string; engine: string } | null>(null);

  function syncSavedListFromMeta(meta: VaultDbMeta) {
    const map = meta.SavedQueries ?? {};
    savedQueries = Object.entries(map).map(([name, sql]) => ({
      id: name,
      name,
      sql: String(sql ?? ''),
      engine: '',
    }));
  }

  function parseMeta(raw: string | null): VaultDbMeta {
    const parsed = raw ? JSON.parse(raw) : {};
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('Metadata database di vault tidak terbaca.');
    return {
      ...parsed,
      Version: parsed.Version ?? 1,
      Diagrams: parsed.Diagrams ?? {},
      SavedQueries: parsed.SavedQueries ?? {},
      QueryHistory: parsed.QueryHistory ?? {},
    };
  }

  let metaChain = Promise.resolve();
  /** Perangkat lain bisa mengubah metadata lewat sinkron: perubahan di sini digabung ke isi vault, bukan menimpanya. */
  function saveVaultDbMeta(next: VaultDbMeta) {
    const base = $state.snapshot(vaultDbMeta) as VaultDbMeta;
    vaultDbMeta = next;
    syncSavedListFromMeta(next);
    metaChain = metaChain.then(async () => {
      try {
        const theirs = parseMeta(await invoke<string | null>('db_meta_load'));
        const merged: VaultDbMeta = {
          ...theirs,
          SavedQueries: mergeEntries(base.SavedQueries ?? {}, next.SavedQueries ?? {}, theirs.SavedQueries!),
          QueryHistory: mergeEntries(base.QueryHistory ?? {}, next.QueryHistory ?? {}, theirs.QueryHistory!, (a, b) =>
            [...new Set([...a, ...b])].slice(0, 30)
          ),
        };
        await invoke('db_meta_save', { json: JSON.stringify(merged) });
        if (vaultDbMeta === next || JSON.stringify(vaultDbMeta) === JSON.stringify(next)) {
          vaultDbMeta = merged;
          syncSavedListFromMeta(merged);
        }
      } catch (e) {
        if (!destroyed) onerror(errorText(e));
      }
    });
  }

  async function loadSavedQueries() {
    let meta: VaultDbMeta = { Version: 1, Diagrams: {}, SavedQueries: {}, QueryHistory: {} };
    try {
      const raw = await invoke<string | null>('db_meta_load');
      meta = parseMeta(raw);
    } catch (e) {
      // Tidak terbaca: jangan lanjut ke migrasi, yang akan menimpanya
      onerror(errorText(e));
      return;
    }
    // Migrasi sekali dari localStorage lama (plaintext) ke Vault terenkripsi
    try {
      const legacyRaw = localStorage.getItem(SAVED_Q_KEY);
      if (legacyRaw) {
        const legacyList = JSON.parse(legacyRaw);
        if (Array.isArray(legacyList) && legacyList.length) {
          const merged = { ...(meta.SavedQueries ?? {}) };
          for (const item of legacyList) {
            if (item?.name && item?.sql && !(item.name in merged)) {
              merged[String(item.name).trim()] = String(item.sql);
            }
          }
          meta = { ...meta, SavedQueries: merged };
          await invoke('db_meta_save', { json: JSON.stringify(meta) }).catch(() => {});
        }
        localStorage.removeItem(SAVED_Q_KEY);
      }
    } catch {}
    vaultDbMeta = meta;
    syncSavedListFromMeta(meta);
  }

  function submitSaveQuery(e: SubmitEvent) {
    e.preventDefault();
    if (!saveQueryModal || !saveQueryModal.name.trim() || !saveQueryModal.sql.trim()) return;
    void saveVaultDbMeta({
      ...vaultDbMeta,
      SavedQueries: { ...vaultDbMeta.SavedQueries, [saveQueryModal.name.trim()]: saveQueryModal.sql.trim() },
    });
    saveQueryModal = null;
  }

  function deleteSavedQuery(name: string) {
    const copy = { ...(vaultDbMeta.SavedQueries ?? {}) };
    delete copy[name];
    void saveVaultDbMeta({ ...vaultDbMeta, SavedQueries: copy });
  }

  function recordConnHistory(connId: string, sql: string) {
    const trimmed = sql.trim();
    if (!trimmed || trimmed.length > 20_000) return;
    const prev = vaultDbMeta.QueryHistory?.[connId] ?? [];
    const nextList = [trimmed, ...prev.filter(x => x !== trimmed)].slice(0, 30);
    void saveVaultDbMeta({
      ...vaultDbMeta,
      QueryHistory: {
        ...(vaultDbMeta.QueryHistory ?? {}),
        [connId]: nextList,
      },
    });
  }

  const dbTurns = new Map<string, Promise<unknown>>();
  /** Naik tiap kali pengguna membatalkan: yang masih menunggu giliran tidak jadi dijalankan. */
  const dbCancels = new Map<string, number>();
  /**
   * Pindah ke `database` lalu jalankan `work`, bergiliran per sesi: menelusuri pohon di tengah pembacaan tidak boleh
   * memindahkan perintah berikutnya ke database lain. Gagal pindah = `work` tidak dijalankan. Jangan disarangkan.
   */
  function onDb<T>(sessionId: string, database: string | null, work: (switched: boolean) => Promise<T>): Promise<T> {
    const cancels = dbCancels.get(sessionId);
    const check = () => {
      if (dbCancels.get(sessionId) !== cancels) throw new Error('Kueri dibatalkan');
    };
    const turn = (dbTurns.get(sessionId) ?? Promise.resolve()).then(async () => {
      check();
      const switched = database ? await invoke<boolean>('db_use_database', { sessionId, database }) : false;
      check();
      return work(switched);
    });
    dbTurns.set(sessionId, turn.catch(() => {}));
    return turn;
  }

  /** Semua pernyataan tersimpan, atau tidak satu pun; tiap pernyataan harus mengenai tepat satu baris. */
  async function runAtomic(sessionId: string, statements: string[], oneRow: boolean) {
    const r = await invoke<{ affected: number[]; in_transaction: boolean }>('db_run_atomic', { sessionId, statements, oneRow });
    if (r.in_transaction) onerror('Perubahan masuk ke transaksi yang sedang Anda buka; jalankan COMMIT agar tersimpan.');
  }

  function structureKey(db: string | null, table: Table | null): string {
    return `${db ?? ''}\u0000${table?.schema ?? ''}\u0000${table?.name ?? ''}`;
  }

  async function cancelActiveQuery(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws?.sessionId) return;
    dbCancels.set(ws.sessionId, (dbCancels.get(ws.sessionId) ?? 0) + 1);
    await invoke('db_cancel', { sessionId: ws.sessionId }).catch(() => {});
  }

  // Impor Koneksi Klien DB (DBeaver / DBX / TablePlus / Navicat)
  let extImportModal = $state(false);
  let extImportText = $state('');
  const extImportParsed = $derived<ImportedDbConn[]>(parseExternalDbConnections(extImportText));

  async function submitExtImport(e: SubmitEvent) {
    e.preventDefault();
    if (!extImportParsed.length || saving) return;
    saving = true;
    try {
      for (const item of extImportParsed) {
        const presetInfo = engines.find(en => en.id === item.engine) ?? engines[0];
        await invoke('db_save', {
          connection: {
            id: '',
            label: item.label,
            engine: item.engine,
            host: item.host,
            port: item.port,
            username: item.username,
            password: item.password || null,
            database: item.database,
            file_path: item.file_path,
            tls: item.tls,
            tls_verify: true,
            tls_ca_pem: null,
            ssh_host_id: null,
            color: presetInfo.color,
            updated_at: 0,
            deleted: false,
          },
        });
      }
      markTeamDirty();
      extImportModal = false;
      extImportText = '';
      await refresh();
    } catch (err) {
      onerror(errorText(err));
    } finally {
      saving = false;
    }
  }

  // Impor Data CSV / JSON ke Tabel
  let importDataModal = $state<{ wsId: string; db: string; table: Table; raw: string; busy: boolean } | null>(null);

  async function submitImportData(e: SubmitEvent) {
    e.preventDefault();
    if (!importDataModal || importDataModal.busy) return;
    const ws = workspaces.find(x => x.id === importDataModal!.wsId);
    if (!ws || !ws.sessionId) return;
    let parsed: { columns: string[]; rows: (string | null)[][] };
    try {
      parsed = parseCsvOrJsonImport(importDataModal.raw);
    } catch (err) {
      onerror(`Format CSV/JSON tidak valid: ${errorText(err)}`);
      return;
    }
    if (!parsed.columns.length || !parsed.rows.length) {
      onerror('Tidak ada baris data yang ditemukan. Pastikan baris pertama CSV adalah nama kolom atau gunakan array JSON.');
      return;
    }
    if (
      !(await confirm(
        `Impor ${parsed.rows.length} baris ke "${importDataModal.table.name}"?`,
        `Kolom: ${parsed.columns.join(', ')}`
      ))
    )
      return;
    importDataModal = { ...importDataModal, busy: true };
    try {
      const schema = importDataModal.table.schema || importDataModal.db;
      const structure = parseStructureMeta(ws.structure);
      const statements: string[] = [];
      for (const r of parsed.rows) {
        const vals: Record<string, string | null> = {};
        parsed.columns.forEach((c, i) => {
          vals[c] = r[i] === null ? 'NULL' : r[i];
        });
        const sql = buildInsertSql(ws.conn.engine, schema, importDataModal.table.name, vals, structure);
        if (sql) statements.push(sql);
      }
      const { db: targetDb, table: targetTable } = importDataModal;
      await onDb(ws.sessionId, targetDb, () => runAtomic(ws.sessionId, statements, true));
      importDataModal = null;
      await openTable(ws.id, targetDb, targetTable, 'browse', 0, false);
    } catch (err) {
      onerror(errorText(err));
      if (importDataModal) importDataModal = { ...importDataModal, busy: false };
    }
  }

  // Visual Table Designer: + Kolom & + Index
  let addColModal = $state<{
    wsId: string;
    db: string;
    table: Table;
    name: string;
    type: string;
    nullable: boolean;
    defaultVal: string;
    busy: boolean;
  } | null>(null);
  let addIdxModal = $state<{
    wsId: string;
    db: string;
    table: Table;
    name: string;
    columns: string;
    unique: boolean;
    busy: boolean;
  } | null>(null);

  async function submitAddColumn(e: SubmitEvent) {
    e.preventDefault();
    if (!addColModal || addColModal.busy) return;
    const ws = workspaces.find(x => x.id === addColModal!.wsId);
    if (!ws || !ws.sessionId) return;
    const sql = buildAddColumnSql(
      ws.conn.engine,
      addColModal.table.schema || addColModal.db,
      addColModal.table.name,
      addColModal.name,
      addColModal.type,
      addColModal.nullable,
      addColModal.defaultVal
    );
    if (!(await confirm('Tambahkan kolom baru?', sql))) return;
    addColModal = { ...addColModal, busy: true };
    try {
      const { db: targetDb, table: targetTable } = addColModal;
      await onDb(ws.sessionId, targetDb, () => invoke<Result>('db_run', { sessionId: ws.sessionId, sql }));
      addColModal = null;
      await openTable(ws.id, targetDb, targetTable, 'structure');
    } catch (err) {
      onerror(errorText(err));
      if (addColModal) addColModal = { ...addColModal, busy: false };
    }
  }

  async function submitAddIndex(e: SubmitEvent) {
    e.preventDefault();
    if (!addIdxModal || addIdxModal.busy) return;
    const ws = workspaces.find(x => x.id === addIdxModal!.wsId);
    if (!ws || !ws.sessionId) return;
    const cols = addIdxModal.columns
      .split(',')
      .map(s => s.trim())
      .filter(Boolean);
    if (!cols.length) {
      onerror('Masukkan minimal satu nama kolom.');
      return;
    }
    const sql = buildCreateIndexSql(
      ws.conn.engine,
      addIdxModal.table.schema || addIdxModal.db,
      addIdxModal.table.name,
      addIdxModal.name,
      cols,
      addIdxModal.unique
    );
    if (!(await confirm('Buat index baru?', sql))) return;
    addIdxModal = { ...addIdxModal, busy: true };
    try {
      await onDb(ws.sessionId, addIdxModal.db, () => invoke<Result>('db_run', { sessionId: ws.sessionId, sql }));
      addIdxModal = null;
    } catch (err) {
      onerror(errorText(err));
      if (addIdxModal) addIdxModal = { ...addIdxModal, busy: false };
    }
  }

  async function runExplainSql(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId || ws.busy) return;
    const raw = ws.sql.trim().replace(/;+\s*$/, '');
    if (!raw) return;
    const explainSql = /^\s*EXPLAIN\b/i.test(raw) ? raw : `EXPLAIN ${raw};`;
    if (!(await discardOk(wsId, false)) || ws.busy) return;
    patchWs(wsId, w => (w.busy = true));
    try {
      const res = await onDb(ws.sessionId, ws.selectedDb, () => invoke<Result>('db_run', { sessionId: ws.sessionId, sql: explainSql }));
      const warn = detectFullTableScan(res.columns, res.rows);
      patchWs(wsId, w => {
        w.result = res;
        w.resultOf = '';
        w.pendingEdits = {};
        w.pendingDeletes = [];
        w.editingCell = null;
        w.explainWarning = warn;
        w.sortCol = -1;
        w.resultFilter = '';
      });
    } catch (err) {
      onerror(errorText(err));
    } finally {
      patchWs(wsId, w => (w.busy = false));
    }
  }

  async function copySqlDump(ws: WorkspaceTab) {
    if (!ws.result || !ws.selectedTable || !ws.selectedDb || ws.busy) return;
    const { engine } = ws.conn;
    const table = ws.selectedTable;
    const schema = table.schema || ws.selectedDb;
    const filter = ws.loadedFilter;
    patchWs(ws.id, w => (w.busy = true));
    try {
      const { ddl, rows, structure } = await onDb(ws.sessionId, ws.selectedDb, async () => {
        const ddl = await invoke<{ create: string; after: string; data: boolean }>('db_dump_ddl', {
          sessionId: ws.sessionId,
          schema,
          table: table.name,
        });
        // Nilai diambil ulang sebagai literal SQL dari server, supaya data biner tidak rusak
        const rows = ddl.data
          ? await invoke<Result>('db_run_literals', {
              sessionId: ws.sessionId,
              sql: buildFilterSelectSql(engine, schema, table.name, filter, ws.pageSize, ws.offset),
            })
          : { columns: [], rows: [] };
        const structure = rows.rows.length
          ? parseStructureMeta(await invoke<Result>('db_columns', { sessionId: ws.sessionId, schema, table: table.name }))
          : [];
        return { ddl, rows, structure };
      });
      await copyCellValue(buildSqlDump(engine, schema, table.name, ddl, rows.columns, rows.rows, structure));
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(ws.id, w => (w.busy = false));
    }
  }


  /** Perubahan sel yang belum disimpan tidak dibuang tanpa bertanya. `drop` = langsung dibuang bila disetujui. */
  async function discardOk(wsId: string, drop = true): Promise<boolean> {
    const ws = workspaces.find(x => x.id === wsId);
    const n = ws ? pendingChangeCount(ws) : 0;
    if (!n) return true;
    if (!(await confirm('Buang perubahan yang belum disimpan?', `${n} perubahan${ws?.selectedTable ? ` di tabel "${ws.selectedTable.name}"` : ''} belum disimpan ke database.`)))
      return false;
    if (drop) discardPendingChanges(wsId);
    return true;
  }

  async function closeOpenTableTab(wsId: string, db: string, table: Table) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws) return;
    const key = structureKey(db, table);
    const active = structureKey(ws.selectedDb, ws.selectedTable) === key;
    if (active && (ws.busy || !(await discardOk(wsId)) || ws.busy)) return;
    patchWs(wsId, w => {
      w.openTables = w.openTables.filter(t => structureKey(t.db, t.table) !== key);
      if (!active) return;
      w.selectedTable = null;
      // Baris tabel yang ditutup tidak boleh tertinggal di bawah nama tabel lain
      if (w.resultOf) {
        w.result = null;
        w.resultOf = '';
      }
      w.structure = null;
    });
    if (!active || ws.viewMode === 'sql' || ws.viewMode === 'overview') return;
    const next = ws.openTables[ws.openTables.length - 1];
    if (next) await openTable(wsId, next.db, next.table);
    else patchWs(wsId, w => (w.viewMode = 'overview'));
  }

  async function openTable(
    wsId: string,
    dbName: string,
    table: Table,
    mode: 'browse' | 'structure' = 'browse',
    nextOffset = 0,
    keepFilter = false
  ) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId || ws.busy || !(await discardOk(wsId)) || ws.busy) return;
    const key = structureKey(dbName, table);
    const switchedTable = structureKey(ws.selectedDb, ws.selectedTable) !== key;
    patchWs(wsId, w => {
      w.busy = true;
      w.selectedDb = dbName;
      w.selectedTable = table;
      w.viewMode = mode;
      w.editingCell = null;
      w.pendingEdits = {};
      w.pendingDeletes = [];
      w.selectedRowIdx = -1;
      // Gagal memuat tidak boleh menyisakan baris tabel lain untuk disunting
      if (w.resultOf !== key) {
        w.result = null;
        w.resultOf = '';
      }
      if (switchedTable) w.structure = null;
      if (!w.openTables.some(t => structureKey(t.db, t.table) === key)) {
        w.openTables = [...w.openTables, { db: dbName, table }];
      }
      if (switchedTable && !keepFilter) {
        w.filterCol = '';
        w.filterOp = '=';
        w.filterVal = '';
        w.filterApplied = false;
      }
    });
    try {
      await onDb(ws.sessionId, dbName, async () => {
        const schema = table.schema || dbName;
        if (mode === 'structure') {
          const st = await invoke<Result>('db_columns', {
            sessionId: ws.sessionId,
            schema,
            table: table.name,
          });
          // DDL dari katalog server & relasi FK; kegagalan tidak menghalangi tampilan struktur
          const ddl = await invoke<string>('db_table_ddl', {
            sessionId: ws.sessionId,
            schema,
            table: table.name,
          }).catch(() => null);
          const rels = await invoke<Relation[]>('db_foreign_keys', {
            sessionId: ws.sessionId,
            database: dbName,
          }).catch(() => [] as Relation[]);
          patchWs(wsId, w => {
            w.structure = st;
            w.structureExtra = {
              key: structureKey(dbName, table),
              ddl,
              relations: rels.filter(r => r.from_table === table.name || r.to_table === table.name),
            };
          });
        } else {
          const latestWs = workspaces.find(x => x.id === wsId) ?? ws;
          const filter =
            keepFilter && latestWs.filterApplied && latestWs.filterCol
              ? { column: latestWs.filterCol, op: latestWs.filterOp, value: latestWs.filterVal }
              : null;
          const isRelational = !['redis', 'mongodb'].includes(latestWs.conn.engine.toLowerCase());
          let sqlUsed = '';
          let res: Result;
          if (isRelational && (filter || latestWs.pageSize !== 200)) {
            sqlUsed = buildFilterSelectSql(
              latestWs.conn.engine,
              schema,
              table.name,
              filter,
              latestWs.pageSize,
              nextOffset
            );
            res = await invoke<Result>('db_run', { sessionId: ws.sessionId, sql: sqlUsed });
          } else {
            const r = await invoke<{ sql: string; result: Result }>('db_preview', {
              sessionId: ws.sessionId,
              schema,
              table: table.name,
              offset: nextOffset,
            });
            sqlUsed = r.sql;
            res = r.result;
          }
          // Muat struktur secara senyap untuk deteksi Primary Key saat inline edit; dimuat ulang bila kolom tabelnya berubah
          const known = new Set(parseStructureMeta(latestWs.structure).map(c => c.name));
          const st =
            switchedTable || !latestWs.structure || !res.columns.every(c => known.has(c))
              ? await invoke<Result>('db_columns', {
                  sessionId: ws.sessionId,
                  schema,
                  table: table.name,
                }).catch(() => null)
              : latestWs.structure;
          patchWs(wsId, w => {
            w.sql = sqlUsed;
            w.result = res;
            w.resultOf = key;
            w.loadedFilter = filter;
            if (st) w.structure = st;
            w.offset = nextOffset;
            if (!w.filterCol && res.columns.length) w.filterCol = res.columns[0];
          });
        }
      });
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(wsId, w => {
        w.busy = false;
      });
    }
  }

  async function applyServerFilter(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.selectedDb || !ws.selectedTable || !(await discardOk(wsId))) return;
    patchWs(wsId, w => {
      w.filterApplied = !!w.filterCol;
    });
    await openTable(wsId, ws.selectedDb, ws.selectedTable, 'browse', 0, true);
  }

  async function resetServerFilter(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.selectedDb || !ws.selectedTable || !(await discardOk(wsId))) return;
    patchWs(wsId, w => {
      w.filterVal = '';
      w.filterApplied = false;
    });
    await openTable(wsId, ws.selectedDb, ws.selectedTable, 'browse', 0, false);
  }

  function startInlineEdit(wsId: string, rowIdx: number, colIdx: number, currentVal: string | null) {
    if (isBinaryCell(currentVal)) {
      onerror('Data biner ditampilkan tidak utuh, jadi tidak bisa disunting di sini.');
      return;
    }
    patchWs(wsId, w => {
      if (w.busy) return; // baris sedang dimuat ulang
      w.editingCell = { rowIdx, colIdx, value: currentVal ?? '' };
      w.selectedRowIdx = rowIdx;
    });
  }

  const typeInCell = (wsId: string, value: string) =>
    patchWs(wsId, w => {
      if (w.editingCell) w.editingCell.value = value;
    });

  function cellKey(wsId: string, e: KeyboardEvent) {
    if (e.key === 'Escape') patchWs(wsId, w => (w.editingCell = null));
    else if (e.key === 'Enter' && !(e.shiftKey && e.currentTarget instanceof HTMLTextAreaElement)) saveInlineEdit(wsId, false);
    else return;
    e.preventDefault();
  }

  function saveInlineEdit(wsId: string, asNull = false) {
    patchWs(wsId, w => {
      if (!w.editingCell || !w.result) return;
      const { rowIdx, colIdx, value } = w.editingCell;
      const orig = w.result.rows[rowIdx]?.[colIdx] ?? null;
      const nextVal = asNull ? null : keepEol(orig ?? '', value);
      const rowEdits = { ...(w.pendingEdits[rowIdx] ?? {}) };
      if (nextVal === orig) {
        delete rowEdits[colIdx];
      } else {
        rowEdits[colIdx] = nextVal;
      }
      if (Object.keys(rowEdits).length) {
        w.pendingEdits = { ...w.pendingEdits, [rowIdx]: rowEdits };
      } else {
        const copy = { ...w.pendingEdits };
        delete copy[rowIdx];
        w.pendingEdits = copy;
      }
      w.editingCell = null;
    });
  }

  function toggleDeleteRow(wsId: string, rowIdx: number) {
    patchWs(wsId, w => {
      if (w.busy) return;
      if (w.pendingDeletes.includes(rowIdx)) {
        w.pendingDeletes = w.pendingDeletes.filter(i => i !== rowIdx);
      } else {
        w.pendingDeletes = [...w.pendingDeletes, rowIdx];
      }
    });
  }

  function discardPendingChanges(wsId: string) {
    patchWs(wsId, w => {
      w.pendingEdits = {};
      w.pendingDeletes = [];
      w.editingCell = null;
    });
  }

  function pendingChangeCount(ws: WorkspaceTab): number {
    return Object.keys(ws.pendingEdits).length + ws.pendingDeletes.length;
  }

  function buildPendingStatements(ws: WorkspaceTab): string[] {
    if (!ws.result || !ws.selectedTable || ws.resultOf !== structureKey(ws.selectedDb, ws.selectedTable)) return [];
    const structure = parseStructureMeta(ws.structure);
    const pkCols = findPrimaryKeyColumns(structure);
    const schema = ws.selectedTable.schema || ws.selectedDb || '';
    const stmts: string[] = [];
    for (const [rIdxStr, changes] of Object.entries(ws.pendingEdits)) {
      const rIdx = Number(rIdxStr);
      if (ws.pendingDeletes.includes(rIdx)) continue;
      const orig = ws.result.rows[rIdx];
      if (!orig) continue;
      const sql = buildUpdateSql(ws.conn.engine, schema, ws.selectedTable.name, ws.result.columns, orig, changes, pkCols, structure);
      if (sql) stmts.push(sql);
    }
    for (const rIdx of ws.pendingDeletes) {
      const orig = ws.result.rows[rIdx];
      if (!orig) continue;
      stmts.push(buildDeleteSql(ws.conn.engine, schema, ws.selectedTable.name, ws.result.columns, orig, pkCols));
    }
    return stmts;
  }

  async function commitPendingChanges(wsId: string) {
    const ws = workspaces.find(x => x.id === wsId);
    if (!ws || !ws.sessionId || !ws.selectedDb || !ws.selectedTable || ws.busy) return;
    const { selectedDb: db, selectedTable: table } = ws;
    const stmts = buildPendingStatements(ws);
    if (!stmts.length) return;
    if (
      !(await confirm(
        `Simpan ${stmts.length} perubahan ke tabel "${ws.selectedTable.name}"?`,
        stmts.slice(0, 5).join('\n') + (stmts.length > 5 ? `\n…dan ${stmts.length - 5} pernyataan lainnya` : '')
      ))
    )
      return;
    if (ws.busy) return;
    patchWs(wsId, w => (w.busy = true));
    try {
      await onDb(ws.sessionId, db, () => runAtomic(ws.sessionId, stmts, true));
      previewSqlModal = null;
      patchWs(wsId, w => {
        w.pendingEdits = {};
        w.pendingDeletes = [];
        w.editingCell = null;
        w.busy = false;
      });
      await openTable(wsId, db, table, 'browse', ws.offset, ws.filterApplied);
    } catch (e) {
      onerror(errorText(e));
      patchWs(wsId, w => (w.busy = false));
    }
  }

  function openInsertRow(ws: WorkspaceTab) {
    if (!ws.selectedDb || !ws.selectedTable) return;
    const cols = parseStructureMeta(ws.structure);
    const fallbackCols: ColumnMeta[] =
      cols.length > 0
        ? cols
        : (ws.result?.columns ?? []).map(name => ({
            name,
            data_type: 'TEXT',
            nullable: true,
            key: '',
            default_val: null,
            extra: '',
          }));
    const values: Record<string, string> = {};
    for (const c of fallbackCols) values[c.name] = '';
    insertRowModal = {
      wsId: ws.id,
      db: ws.selectedDb,
      table: ws.selectedTable,
      columns: fallbackCols,
      values,
    };
  }

  async function submitInsertRow(e: SubmitEvent) {
    e.preventDefault();
    if (!insertRowModal) return;
    const ws = workspaces.find(x => x.id === insertRowModal!.wsId);
    if (!ws || !ws.sessionId || ws.busy) return;
    const schema = insertRowModal.table.schema || insertRowModal.db;
    const sql = buildInsertSql(ws.conn.engine, schema, insertRowModal.table.name, insertRowModal.values, insertRowModal.columns);
    if (!sql) {
      onerror('Isi minimal satu kolom untuk menambahkan baris baru.');
      return;
    }
    patchWs(ws.id, w => (w.busy = true));
    try {
      const { db: targetDb, table: targetTable } = insertRowModal;
      await onDb(ws.sessionId, targetDb, () => runAtomic(ws.sessionId, [sql], true));
      insertRowModal = null;
      patchWs(ws.id, w => (w.busy = false));
      await openTable(ws.id, targetDb, targetTable, 'browse', ws.offset, ws.filterApplied);
    } catch (err) {
      onerror(errorText(err));
      patchWs(ws.id, w => (w.busy = false));
    }
  }

  function applySqlTemplate(ws: WorkspaceTab, tpl: string) {
    const tbl = ws.selectedTable?.name || 'nama_tabel';
    const map: Record<string, string> = {
      select: `SELECT * FROM ${tbl} LIMIT 100;`,
      count: `SELECT COUNT(*) AS total FROM ${tbl};`,
      group: `SELECT kolom, COUNT(*) AS jumlah\nFROM ${tbl}\nGROUP BY kolom\nORDER BY jumlah DESC\nLIMIT 50;`,
      explain: `EXPLAIN SELECT * FROM ${tbl} LIMIT 100;`,
      create: `CREATE TABLE contoh_tabel (\n  id BIGINT PRIMARY KEY,\n  nama VARCHAR(128) NOT NULL,\n  created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP\n);`,
    };
    if (map[tpl]) {
      patchWs(ws.id, w => {
        w.sql = map[tpl];
        w.viewMode = 'sql';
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
      markTeamDirty();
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

  function indexedFilteredSortedRows(ws: WorkspaceTab): { origIdx: number; cells: (string | null)[] }[] {
    if (!ws.result) return [];
    const q = ws.resultFilter.trim().toLowerCase();
    let rows = ws.result.rows.map((cells, origIdx) => ({ origIdx, cells }));
    if (q) {
      rows = rows.filter(item => item.cells.some(c => (c ?? '').toLowerCase().includes(q)));
    }
    if (ws.sortCol >= 0) {
      const col = ws.sortCol;
      const dir = ws.sortAsc ? 1 : -1;
      rows.sort((a, b) => {
        const av = a.cells[col] ?? '';
        const bv = b.cells[col] ?? '';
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

  function filteredSortedRows(ws: WorkspaceTab): (string | null)[][] {
    return indexedFilteredSortedRows(ws).map(item => item.cells);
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
            : toSqlInsert(ws.conn.engine, tableName, cols, rows);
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
    if (!(await discardOk(wsId, false)) || ws.busy) return;
    patchWs(wsId, w => {
      w.busy = true;
    });
    try {
      const res = await onDb(ws.sessionId, ws.selectedDb, () => invoke<Result>('db_run', { sessionId: ws.sessionId, sql: queryToRun }));
      const at = new Date().toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
      patchWs(wsId, w => {
        w.result = res;
        w.resultOf = '';
        w.explainWarning = false;
        w.sortCol = -1;
        w.resultFilter = '';
        w.pendingEdits = {};
        w.pendingDeletes = [];
        w.editingCell = null;
        w.selectedRowIdx = -1;
        w.queryHistory = [
          { sql: queryToRun.trim(), ms: res.elapsed_ms, rows: res.rows.length, at },
          ...w.queryHistory.filter(h => h.sql !== queryToRun.trim()),
        ].slice(0, 30);
      });
      recordConnHistory(ws.conn.id, queryToRun);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      patchWs(wsId, w => {
        w.busy = false;
      });
    }
  }

  async function closeWorkspace(wsId: string) {
    if (!(await discardOk(wsId))) return;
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
    editingOriginal = { ...c, password: undefined };
    editing = { ...editingOriginal };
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
      }, getRevealDurationMs());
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
      await sendTeamChanges(selectedShareTeam.id);
      await refresh();
    } catch (err) {
      onerror(errorText(err));
    } finally {
      shareBusy = false;
    }
  }

  onMount(() => {
    const kept = drafts.database as { editing: Conn; original: Conn | null } | null;
    if (kept) {
      ({ editing, original: editingOriginal } = kept);
      drafts.database = null;
    }
    void loadSavedQueries();
    void refresh();
    void invoke<TeamSummary[]>('teams_list')
      .then(list => (teams = list))
      .catch(() => (teams = []));
    return onTeamData(() => void refresh());
  });
  onDestroy(() => {
    destroyed = true;
    if (editing) drafts.database = { editing: { ...$state.snapshot(editing), password: undefined }, original: editingOriginal };
    for (const w of workspaces) if (w.sql.trim()) drafts.sql.set(w.conn.id, w.sql);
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
        <button class="button secondary" title="Impor dari DBeaver, DBX, TablePlus, atau Navicat (.ncx)" onclick={() => (extImportModal = true)}>
          <Upload size={15} />Impor Klien DB
        </button>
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
              <button class="crumb-btn" onclick={() => void showServer(ws.id)}>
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
                onclick={() => ws.selectedTable && ws.selectedDb && void openTable(ws.id, ws.selectedDb, ws.selectedTable, 'browse', ws.offset, ws.filterApplied)}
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

          <!-- Inner Multi-Tab Bar (ala TablePlus / Navicat) -->
          {#if ws.openTables.length > 0}
            <div class="db-inner-tabs">
              {#each ws.openTables as ot (structureKey(ot.db, ot.table))}
                {@const isCurrent = structureKey(ws.selectedDb, ws.selectedTable) === structureKey(ot.db, ot.table) && ws.viewMode !== 'overview' && ws.viewMode !== 'sql'}
                <div class="db-inner-tab" class:active={isCurrent}>
                  <button
                    class="db-inner-tab-btn"
                    onclick={() => void openTable(ws.id, ot.db, ot.table, 'browse', 0)}
                    title={`${ot.db}.${ot.table.name}`}
                  >
                    {#if ot.table.is_view}<Eye size={12} />{:else}<Table2 size={12} />{/if}
                    <span>{ot.table.name}</span>
                  </button>
                  <button
                    class="icon-button"
                    style="width:18px;height:18px"
                    aria-label={`Tutup tab ${ot.table.name}`}
                    onclick={() => void closeOpenTableTab(ws.id, ot.db, ot.table)}
                  >
                    <X size={11} />
                  </button>
                </div>
              {/each}
              <button
                class="db-inner-tab-add"
                class:active={ws.viewMode === 'sql'}
                onclick={() => patchWs(ws.id, w => (w.viewMode = 'sql'))}
                title="Buka editor SQL"
              >
                <Code2 size={12} />SQL
              </button>
            </div>
          {/if}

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
            {@const structMeta = parseStructureMeta(ws.structure)}
            {@const extra = ws.structureExtra?.key === structureKey(ws.selectedDb, ws.selectedTable) ? ws.structureExtra : null}
            {@const ddlFromServer = !!extra?.ddl}
            {@const ddlText = extra?.ddl ? extra.ddl : ws.selectedTable && structMeta.length ? buildCreateTableDdl(ws.conn.engine, ws.selectedTable.schema || ws.selectedDb, ws.selectedTable.name, structMeta) : ''}
            {@const relations = extra?.relations ?? []}
            {@const dbmlText = ws.selectedTable && structMeta.length ? buildTableDbml(ws.selectedTable.name, structMeta) : ''}
            <section class="panel results-panel">
              <div class="section-heading" style="flex-wrap:wrap;gap:8px">
                <h3>
                  <Columns3 size={16} />Struktur: {ws.selectedTable?.name}
                  {#if ws.structure}<span class="muted">{ws.structure.rows.length} kolom</span>{/if}
                </h3>
                <div class="row-actions" style="flex-wrap:wrap">
                  {#if ws.selectedTable && ws.selectedDb && !ws.selectedTable.is_view && !['redis', 'mongodb'].includes(ws.conn.engine.toLowerCase())}
                    <button
                      class="button primary small"
                      onclick={() =>
                        (addColModal = {
                          wsId: ws.id,
                          db: ws.selectedDb!,
                          table: ws.selectedTable!,
                          name: '',
                          type: 'VARCHAR(255)',
                          nullable: true,
                          defaultVal: '',
                          busy: false,
                        })}
                    >
                      <Plus size={13} />Kolom
                    </button>
                    <button
                      class="button secondary small"
                      onclick={() =>
                        (addIdxModal = {
                          wsId: ws.id,
                          db: ws.selectedDb!,
                          table: ws.selectedTable!,
                          name: `idx_${ws.selectedTable!.name}_`,
                          columns: '',
                          unique: false,
                          busy: false,
                        })}
                    >
                      <Plus size={13} />Index
                    </button>
                  {/if}
                  {#if dbmlText}
                    <button class="button secondary small" title="Salin skema tabel dalam format DBML (dbdiagram.io)" onclick={() => void copyCellValue(dbmlText)}>
                      <Copy size={13} />DBML
                    </button>
                  {/if}
                  {#if ddlText}
                    <button class="button secondary small" onclick={() => void copyCellValue(ddlText)}>
                      <Copy size={13} />Salin DDL
                    </button>
                    <button
                      class="button secondary small"
                      onclick={() =>
                        patchWs(ws.id, w => {
                          w.sql = ddlText;
                          w.viewMode = 'sql';
                        })}
                    >
                      <FileCode2 size={13} />Buka di SQL
                    </button>
                  {/if}
                </div>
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
                {#if relations.length}
                  <div class="db-ddl-box">
                    <div class="db-ddl-head"><span>Relasi (Foreign Key) · {relations.length}</span></div>
                    <div class="result-scroll">
                      <table>
                        <thead><tr><th>Constraint</th><th>Kolom</th><th>Merujuk</th><th>Arah</th></tr></thead>
                        <tbody>
                          {#each relations as r}
                            <tr>
                              <td>{r.constraint_name}</td>
                              <td>{r.from_table}.{r.from_column}</td>
                              <td>{r.to_table}.{r.to_column}</td>
                              <td>{r.from_table === ws.selectedTable?.name ? 'keluar' : 'masuk'}</td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  </div>
                {/if}
                {#if ddlText}
                  <div class="db-ddl-box">
                    <div class="db-ddl-head">
                      <span>Pratinjau DDL (CREATE TABLE){ddlFromServer ? ' · dari server' : ' · disusun dari struktur kolom'}</span>
                    </div>
                    <pre>{ddlText}</pre>
                  </div>
                {/if}
              {/if}
            </section>
          {:else}
            {#if ws.viewMode === 'sql'}
              <section class="panel sql-panel">
                <div class="db-sql-toolbar">
                  <div class="row-actions">
                    <button
                      class="button secondary small"
                      title="Rapikan format SQL"
                      onclick={() => patchWs(ws.id, w => (w.sql = formatSql(w.sql)))}
                    >
                      <Sparkles size={13} />Format SQL
                    </button>
                    <select
                      aria-label="Template SQL cepat"
                      style="width:auto;height:28px;font-size:11px;padding:0 8px"
                      onchange={e => {
                        const v = e.currentTarget.value;
                        if (v) applySqlTemplate(ws, v);
                        e.currentTarget.value = '';
                      }}
                    >
                      <option value="">+ Template SQL…</option>
                      <option value="select">SELECT * LIMIT 100</option>
                      <option value="count">SELECT COUNT(*)</option>
                      <option value="group">GROUP BY & COUNT</option>
                      <option value="explain">EXPLAIN Query</option>
                      <option value="create">CREATE TABLE</option>
                    </select>
                    <button
                      class="button secondary small"
                      class:active={ws.showHistory}
                      onclick={() => patchWs(ws.id, w => { w.showHistory = !w.showHistory; w.showSaved = false; })}
                    >
                      <History size={13} />Riwayat ({ws.queryHistory.length})
                    </button>
                    <button
                      class="button secondary small"
                      class:active={ws.showSaved}
                      onclick={() => patchWs(ws.id, w => { w.showSaved = !w.showSaved; w.showHistory = false; })}
                    >
                      <Save size={13} />Tersimpan ({savedQueries.length})
                    </button>
                    <button
                      class="button secondary small"
                      disabled={!ws.sql.trim()}
                      onclick={() =>
                        (saveQueryModal = { wsId: ws.id, name: '', sql: ws.sql, engine: ws.conn.engine })}
                    >
                      <Plus size={13} />Simpan Query
                    </button>
                    <button
                      class="button secondary small"
                      disabled={ws.busy || !ws.sql.trim()}
                      title="Jalankan EXPLAIN untuk analisis rencana eksekusi & deteksi Full Table Scan"
                      onclick={() => void runExplainSql(ws.id)}
                    >
                      EXPLAIN
                    </button>
                  </div>
                  <span class="muted">Database aktif: <code>{ws.selectedDb || 'default'}</code></span>
                </div>
                {#if ws.showSaved}
                  <div class="db-history-drawer">
                    {#if !savedQueries.length}
                      <span class="muted" style="font-size:11px">Belum ada query tersimpan. Klik "+ Simpan Query" untuk menyimpan query favorit.</span>
                    {:else}
                      {#each savedQueries as sq (sq.id)}
                        <div class="db-history-item" style="cursor:default">
                          <button
                            class="text-button"
                            style="flex:1;justify-content:flex-start;min-width:0;overflow:hidden"
                            onclick={() =>
                              patchWs(ws.id, w => {
                                w.sql = sq.sql;
                                w.showSaved = false;
                              })}
                          >
                            <strong>{sq.name}</strong>
                            <code style="margin-left:8px;opacity:0.75">{sq.sql.slice(0, 90)}</code>
                          </button>
                          <button class="icon-button danger-text" aria-label="Hapus query tersimpan" onclick={() => deleteSavedQuery(sq.id)}>
                            <Trash2 size={12} />
                          </button>
                        </div>
                      {/each}
                    {/if}
                  </div>
                {/if}
                {#if ws.showHistory}
                  <div class="db-history-drawer">
                    {#if !ws.queryHistory.length}
                      <span class="muted" style="font-size:11px">Belum ada riwayat query pada sesi ini.</span>
                    {:else}
                      {#each ws.queryHistory as h}
                        <button
                          class="db-history-item"
                          onclick={() =>
                            patchWs(ws.id, w => {
                              w.sql = h.sql;
                              w.showHistory = false;
                            })}
                        >
                          <code>{h.sql.slice(0, 140)}</code>
                          <small>{h.at} · {h.rows} baris · {h.ms} ms</small>
                        </button>
                      {/each}
                    {/if}
                  </div>
                {/if}
                <textarea
                  bind:this={sqlTextarea}
                  class="sql-input"
                  aria-label="Query SQL"
                  value={ws.sql}
                  oninput={e => patchWs(ws.id, w => (w.sql = e.currentTarget.value))}
                  spellcheck="false"
                  onkeydown={e => {
                    if (mod(e) && e.key === 'Enter') {
                      e.preventDefault();
                      void runSql(ws.id);
                    }
                  }}
                ></textarea>
                <div class="sql-actions">
                  <span class="muted">{shortcut('Ctrl+Enter')} (blok sebagian SQL untuk jalankan seleksi)</span>
                  <div class="row-actions">
                    {#if ws.busy}
                      <button class="button destructive small" onclick={() => void cancelActiveQuery(ws.id)}>
                        <X size={14} />Batal Kueri
                      </button>
                    {/if}
                    <button class="button primary small" disabled={ws.busy} onclick={() => void runSql(ws.id)}>
                      <Play size={14} />{ws.busy ? 'Menjalankan…' : 'Jalankan query'}
                    </button>
                  </div>
                </div>
              </section>
            {/if}

            <!-- TablePlus Visual WHERE Filter Bar -->
            {#if ws.viewMode === 'browse' && ws.selectedTable && ws.result && !['redis', 'mongodb'].includes(ws.conn.engine.toLowerCase())}
              <form
                class="panel db-filter-bar"
                onsubmit={e => {
                  e.preventDefault();
                  void applyServerFilter(ws.id);
                }}
              >
                <Filter size={14} />
                <select
                  aria-label="Kolom filter"
                  value={ws.filterCol}
                  onchange={e => patchWs(ws.id, w => (w.filterCol = e.currentTarget.value))}
                >
                  {#each ws.result.columns as col}
                    <option value={col}>{col}</option>
                  {/each}
                </select>
                <select
                  aria-label="Operator filter"
                  style="width:115px"
                  value={ws.filterOp}
                  onchange={e => patchWs(ws.id, w => (w.filterOp = e.currentTarget.value as FilterOp))}
                >
                  <option value="=">=</option>
                  <option value="!=">!=</option>
                  <option value="LIKE">LIKE</option>
                  <option value="NOT LIKE">NOT LIKE</option>
                  <option value=">">&gt;</option>
                  <option value=">=">&gt;=</option>
                  <option value="<">&lt;</option>
                  <option value="<=">&lt;=</option>
                  <option value="IS NULL">IS NULL</option>
                  <option value="IS NOT NULL">IS NOT NULL</option>
                </select>
                {#if ws.filterOp !== 'IS NULL' && ws.filterOp !== 'IS NOT NULL'}
                  <input
                    style="flex:1;min-width:140px"
                    placeholder="Nilai filter (WHERE)…"
                    value={ws.filterVal}
                    oninput={e => patchWs(ws.id, w => (w.filterVal = e.currentTarget.value))}
                  />
                {/if}
                <button type="submit" class="button primary small" disabled={ws.busy}>Terapkan</button>
                {#if ws.filterApplied}
                  <button type="button" class="button secondary small" onclick={() => void resetServerFilter(ws.id)}>
                    <RotateCcw size={12} />Reset
                  </button>
                {/if}
              </form>
            {/if}

            {#if ws.result}
              {@const shownItems = indexedFilteredSortedRows(ws)}
              {@const shownRows = shownItems.map(i => i.cells)}
              {@const pendingCount = pendingChangeCount(ws)}
              {@const isEditableBrowse = ws.viewMode === 'browse' && !!ws.selectedTable && ws.resultOf === structureKey(ws.selectedDb, ws.selectedTable) && !ws.selectedTable.is_view && !['redis', 'mongodb'].includes(ws.conn.engine.toLowerCase())}
              {@const inspectedRow = ws.selectedRowIdx >= 0 ? ws.result.rows[ws.selectedRowIdx] : null}
              <section class="panel results-panel">
                <div class="section-heading" style="flex-wrap:wrap;gap:8px">
                  <h3>
                    {ws.viewMode === 'browse' && ws.selectedTable ? ws.selectedTable.name : 'Hasil Query'}
                    <span class="muted">
                      {shownItems.length}/{ws.result.rows.length} baris · {ws.result.elapsed_ms} ms{ws.result.truncated ? ' · dibatasi' : ''}{ws.result.affected !== null ? ` · ${ws.result.affected} terpengaruh` : ''}
                    </span>
                  </h3>
                  <div class="row-actions" style="flex-wrap:wrap">
                    <input
                      style="width:140px;padding:4px 8px;font-size:12px"
                      placeholder="Cari di halaman…"
                      aria-label="Filter baris hasil"
                      value={ws.resultFilter}
                      oninput={e => patchWs(ws.id, w => (w.resultFilter = e.currentTarget.value))}
                    />
                    {#if isEditableBrowse}
                      <button class="button small primary" title="Tambah baris baru (INSERT)" onclick={() => openInsertRow(ws)}>
                        <Plus size={13} />Baris
                      </button>
                      <button
                        class="button small secondary"
                        title="Impor baris dari data CSV atau JSON"
                        onclick={() =>
                          (importDataModal = { wsId: ws.id, db: ws.selectedDb!, table: ws.selectedTable!, raw: '', busy: false })}
                      >
                        <Upload size={13} />Impor
                      </button>
                      {#if ws.selectedRowIdx >= 0}
                        <button
                          class="button small secondary danger-text"
                          title="Tandai baris terpilih untuk dihapus"
                          onclick={() => toggleDeleteRow(ws.id, ws.selectedRowIdx)}
                        >
                          <Trash2 size={13} />{ws.pendingDeletes.includes(ws.selectedRowIdx) ? 'Batal Hapus' : 'Hapus'}
                        </button>
                      {/if}
                    {/if}
                    {#if ws.selectedTable}
                      <button class="button small secondary" title="Salin SQL Dump lengkap (CREATE TABLE + INSERT)" onclick={() => void copySqlDump(ws)}>
                        <Copy size={13} />Dump
                      </button>
                    {/if}
                    <button
                      class="button small secondary"
                      class:active={ws.inspectorOpen}
                      title="Buka/tutup Row Inspector (ala TablePlus/Navicat)"
                      onclick={() => patchWs(ws.id, w => (w.inspectorOpen = !w.inspectorOpen))}
                    >
                      <PanelRight size={13} />Inspector
                    </button>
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

                {#if ws.explainWarning}
                  <div class="notice warning" style="margin:8px 14px 0">
                    <div>
                      <strong>Peringatan EXPLAIN: Full Table Scan Terdeteksi</strong>
                      <span>Query memindai seluruh tabel (<code>ALL</code> / <code>Seq Scan</code>). Pertimbangkan menambahkan Index pada kolom <code>WHERE</code> atau <code>JOIN</code>.</span>
                    </div>
                  </div>
                {/if}
                <div class="db-data-split" class:with-inspector={ws.inspectorOpen}>
                  <div class="result-scroll">
                    <table>
                      <thead>
                        <tr>
                          <th style="width:36px;text-align:center;color:var(--muted)">#</th>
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
                        {#each shownItems as item}
                          {@const rIdx = item.origIdx}
                          {@const isDel = ws.pendingDeletes.includes(rIdx)}
                          {@const rowEdits = ws.pendingEdits[rIdx]}
                          <tr
                            class:row-selected={ws.selectedRowIdx === rIdx}
                            class:row-deleted={isDel}
                            onclick={() => patchWs(ws.id, w => (w.selectedRowIdx = rIdx))}
                          >
                            <td style="text-align:center;color:var(--muted);font-size:10px">{ws.offset + rIdx + 1}</td>
                            {#each item.cells as origCell, colIdx}
                              {@const hasEdit = rowEdits && colIdx in rowEdits}
                              {@const shownCell = hasEdit ? rowEdits[colIdx] : origCell}
                              {@const isEditing = ws.editingCell?.rowIdx === rIdx && ws.editingCell?.colIdx === colIdx}
                              <td
                                class:null-value={shownCell === null}
                                class:cell-dirty={hasEdit}
                                title={isEditableBrowse ? 'Klik ganda untuk ubah nilai sel inline' : 'Klik ganda untuk menyalin isi sel'}
                                ondblclick={() =>
                                  isEditableBrowse
                                    ? startInlineEdit(ws.id, rIdx, colIdx, shownCell)
                                    : void copyCellValue(shownCell)}
                              >
                                {#if isEditing && ws.editingCell}
                                  <div class="inline-cell-editor">
                                    {#if /[\r\n]/.test(origCell ?? '') || /[\r\n]/.test(shownCell ?? '')}
                                      <!-- Kotak satu baris membuang ganti baris -->
                                      <textarea
                                        rows="4"
                                        title="Enter = selesai, Shift+Enter = baris baru"
                                        value={ws.editingCell.value}
                                        oninput={e => typeInCell(ws.id, e.currentTarget.value)}
                                        onkeydown={e => cellKey(ws.id, e)}
                                      ></textarea>
                                    {:else}
                                      <input
                                        value={ws.editingCell.value}
                                        oninput={e => typeInCell(ws.id, e.currentTarget.value)}
                                        onkeydown={e => cellKey(ws.id, e)}
                                      />
                                    {/if}
                                    <button type="button" class="button small primary" onclick={() => saveInlineEdit(ws.id, false)}>✓</button>
                                    <button type="button" class="button small secondary" title="Setel NULL" onclick={() => saveInlineEdit(ws.id, true)}>NULL</button>
                                  </div>
                                {:else}
                                  {shownCell ?? 'NULL'}
                                {/if}
                              </td>
                            {/each}
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>

                  <!-- Right-Side Row Inspector Drawer (ala TablePlus / Navicat) -->
                  {#if ws.inspectorOpen}
                    <aside class="db-inspector-drawer">
                      <div class="db-inspector-head">
                        <strong>Row Inspector {ws.selectedRowIdx >= 0 ? `#${ws.offset + ws.selectedRowIdx + 1}` : ''}</strong>
                        <button class="icon-button" onclick={() => patchWs(ws.id, w => (w.inspectorOpen = false))}>
                          <X size={13} />
                        </button>
                      </div>
                      {#if !inspectedRow}
                        <p class="muted" style="padding:12px;font-size:12px">Klik salah satu baris di tabel untuk memeriksa seluruh kolom dan JSON secara vertikal.</p>
                      {:else}
                        <div class="db-inspector-fields">
                          {#each ws.result.columns as col, cIdx}
                            {@const val = (ws.pendingEdits[ws.selectedRowIdx] && cIdx in ws.pendingEdits[ws.selectedRowIdx]) ? ws.pendingEdits[ws.selectedRowIdx][cIdx] : inspectedRow[cIdx]}
                            {@const pretty = tryPrettyJson(val)}
                            <div class="db-inspector-field">
                              <div class="db-inspector-field-head">
                                <strong>{col}</strong>
                                <button class="icon-button" title="Salin nilai" onclick={() => void copyCellValue(val)}>
                                  <Copy size={11} />
                                </button>
                              </div>
                              {#if pretty}
                                <pre class="db-inspector-json">{pretty}</pre>
                              {:else}
                                <div class="db-inspector-val" class:null-value={val === null}>{val ?? 'NULL'}</div>
                              {/if}
                            </div>
                          {/each}
                        </div>
                      {/if}
                    </aside>
                  {/if}
                </div>

                <!-- Pending Changes Staging Bar (ala TablePlus) -->
                {#if pendingCount > 0}
                  <div class="db-pending-bar">
                    <span><strong>{pendingCount} perubahan tertunda</strong> ({Object.keys(ws.pendingEdits).length} ubah, {ws.pendingDeletes.length} hapus)</span>
                    <div class="row-actions">
                      <button
                        class="button small secondary"
                        onclick={() => (previewSqlModal = { wsId: ws.id, statements: buildPendingStatements(ws) })}
                      >
                        <Code2 size={13} />Pratinjau SQL
                      </button>
                      <button class="button small secondary" onclick={() => discardPendingChanges(ws.id)}>
                        <RotateCcw size={13} />Batalkan
                      </button>
                      <button class="button small primary" disabled={ws.busy} onclick={() => void commitPendingChanges(ws.id)}>
                        <Save size={13} />Simpan (Commit)
                      </button>
                    </div>
                  </div>
                {/if}

                {#if ws.viewMode === 'browse' && ws.selectedTable && ws.selectedDb}
                  <div class="sql-actions">
                    <div class="row-actions">
                      <button
                        class="button small secondary"
                        disabled={ws.busy || ws.offset === 0}
                        onclick={() => void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', Math.max(0, ws.offset - ws.pageSize), ws.filterApplied)}
                      >
                        <ChevronLeft size={14} />Sebelumnya
                      </button>
                      <span>{ws.offset + 1}–{ws.offset + ws.result.rows.length}</span>
                      <button
                        class="button small secondary"
                        disabled={ws.busy || ws.result.rows.length < ws.pageSize}
                        onclick={() => void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', ws.offset + ws.pageSize, ws.filterApplied)}
                      >
                        Berikutnya<ChevronRight size={14} />
                      </button>
                    </div>
                    <div class="row-actions">
                      <span class="muted">Baris/halaman:</span>
                      <select
                        aria-label="Baris per halaman"
                        style="width:76px;height:26px;font-size:11px;padding:0 6px"
                        value={ws.pageSize}
                        onchange={async e => {
                          const box = e.currentTarget;
                          const nextSize = Number(box.value) || 200;
                          if (ws.busy || !(await discardOk(ws.id))) {
                            box.value = String(ws.pageSize);
                            return;
                          }
                          patchWs(ws.id, w => (w.pageSize = nextSize));
                          void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', 0, ws.filterApplied);
                        }}
                      >
                        <option value={50}>50</option>
                        <option value={100}>100</option>
                        <option value={200}>200</option>
                        <option value={500}>500</option>
                      </select>
                      <button
                        class="button small secondary"
                        title="Segarkan data tabel"
                        disabled={ws.busy}
                        onclick={() => void openTable(ws.id, ws.selectedDb!, ws.selectedTable!, 'browse', ws.offset, ws.filterApplied)}
                      >
                        <RefreshCw size={12} />Segarkan
                      </button>
                    </div>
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

{#if previewSqlModal}
  <Modal
    title="Pratinjau SQL Perubahan Tertunda"
    subtitle={`${previewSqlModal.statements.length} pernyataan SQL siap dijalankan`}
    onclose={() => (previewSqlModal = null)}
  >
    <div class="form-body">
      <pre class="paste-preview" style="max-height:320px;overflow:auto">{previewSqlModal.statements.join('\n')}</pre>
    </div>
    <div class="modal-footer">
      <button
        type="button"
        class="button secondary"
        onclick={() => void copyCellValue(previewSqlModal!.statements.join('\n'))}
      >
        <Copy size={13} />Salin SQL
      </button>
      <button type="button" class="button secondary" onclick={() => (previewSqlModal = null)}>Tutup</button>
      <button
        type="button"
        class="button primary"
        onclick={() => void commitPendingChanges(previewSqlModal!.wsId)}
      >
        <Save size={13} />Simpan (Commit)
      </button>
    </div>
  </Modal>
{/if}

{#if insertRowModal}
  <Modal
    title={`Tambah Baris Baru — ${insertRowModal.table.name}`}
    subtitle="Kosongkan kolom auto-increment / default. Ketik NULL untuk nilai NULL eksplisit."
    onclose={() => (insertRowModal = null)}
  >
    <form onsubmit={submitInsertRow}>
      <div class="form-body" style="max-height:380px;overflow-y:auto">
        {#each insertRowModal.columns as col (col.name)}
          <label>
            <span style="display:flex;justify-content:space-between;align-items:center">
              <strong>{col.name}</strong>
              <small class="muted">{col.data_type}{col.key ? ` · ${col.key}` : ''}{col.nullable ? '' : ' · NOT NULL'}</small>
            </span>
            <input
              bind:value={insertRowModal.values[col.name]}
              placeholder={col.extra ? col.extra : col.default_val !== null ? `default: ${col.default_val}` : col.nullable ? 'NULL' : 'wajib diisi'}
            />
          </label>
        {/each}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (insertRowModal = null)}>Batal</button>
        <button type="submit" class="button primary"><Plus size={14} />Tambahkan Baris</button>
      </div>
    </form>
  </Modal>
{/if}

{#if extImportModal}
  <Modal
    title="Impor Koneksi Database (DBeaver / DBX / TablePlus / Navicat)"
    subtitle="Tempel isi berkas data-sources.json (DBeaver), JSON (DBX), .ncx (Navicat), atau .plist (TablePlus)."
    onclose={() => (extImportModal = false)}
  >
    <form onsubmit={submitExtImport}>
      <div class="form-body">
        <label>
          Isi berkas konfigurasi koneksi
          <textarea
            rows="8"
            class="code-input"
            bind:value={extImportText}
            placeholder="Tempel isi data-sources.json / .ncx / .plist / DBX JSON di sini…"
            data-initial-focus
          ></textarea>
        </label>
        {#if extImportText.trim()}
          {#if extImportParsed.length}
            <div class="notice">
              <div>
                <strong>{extImportParsed.length} koneksi terdeteksi ({extImportParsed[0].source})</strong>
                <span>{extImportParsed.slice(0, 5).map(c => `${c.label} (${c.engine})`).join(', ')}{extImportParsed.length > 5 ? '…' : ''}</span>
              </div>
            </div>
          {:else}
            <div class="inline-error">Format belum dikenali. Pastikan isi berkas valid (JSON DBeaver/DBX, XML .ncx Navicat, atau XML .plist TablePlus).</div>
          {/if}
        {/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (extImportModal = false)}>Batal</button>
        <button type="submit" class="button primary" disabled={saving || !extImportParsed.length}>
          <Upload size={14} />Impor ({extImportParsed.length})
        </button>
      </div>
    </form>
  </Modal>
{/if}

{#if saveQueryModal}
  <Modal title="Simpan Query Favorit" subtitle="Tersimpan di perangkat ini untuk akses cepat di editor SQL." onclose={() => (saveQueryModal = null)}>
    <form onsubmit={submitSaveQuery}>
      <div class="form-body">
        <label>Nama query<input bind:value={saveQueryModal.name} required maxlength="96" placeholder="Contoh: Laporan transaksi harian" data-initial-focus /></label>
        <label>SQL<textarea rows="5" class="code-input" bind:value={saveQueryModal.sql} required></textarea></label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (saveQueryModal = null)}>Batal</button>
        <button type="submit" class="button primary"><Save size={14} />Simpan</button>
      </div>
    </form>
  </Modal>
{/if}

{#if importDataModal}
  <Modal
    title={`Impor CSV / JSON ke "${importDataModal.table.name}"`}
    subtitle={'Baris pertama CSV harus nama kolom, atau tempel array JSON ([{...}]).'}
    onclose={() => (importDataModal = null)}
  >
    <form onsubmit={submitImportData}>
      <div class="form-body">
        <textarea
          rows="9"
          class="code-input"
          bind:value={importDataModal.raw}
          placeholder={'kolom1,kolom2\nnilai1,nilai2\n\natau JSON:\n[{"kolom1":"nilai1","kolom2":"nilai2"}]'}
          data-initial-focus
        ></textarea>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (importDataModal = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={importDataModal.busy || !importDataModal.raw.trim()}>
          <Upload size={14} />{importDataModal.busy ? 'Mengimpor…' : 'Impor ke Tabel'}
        </button>
      </div>
    </form>
  </Modal>
{/if}

{#if addColModal}
  <Modal title={`Tambah Kolom — ${addColModal.table.name}`} subtitle="Menjalankan ALTER TABLE ADD COLUMN." onclose={() => (addColModal = null)}>
    <form onsubmit={submitAddColumn}>
      <div class="form-body">
        <div class="form-row">
          <label>Nama kolom<input bind:value={addColModal.name} required placeholder="contoh: status" data-initial-focus /></label>
          <label>Tipe data<input bind:value={addColModal.type} required placeholder="VARCHAR(64) / INT / TEXT" /></label>
        </div>
        <label>Nilai default <span class="optional">opsional</span><input bind:value={addColModal.defaultVal} placeholder="Contoh: 'active' atau 0" /></label>
        <label class="check-label"><input type="checkbox" bind:checked={addColModal.nullable} />Boleh NULL</label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (addColModal = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={addColModal.busy}><Plus size={14} />Tambahkan Kolom</button>
      </div>
    </form>
  </Modal>
{/if}

{#if addIdxModal}
  <Modal title={`Buat Index — ${addIdxModal.table.name}`} subtitle="Menjalankan CREATE [UNIQUE] INDEX." onclose={() => (addIdxModal = null)}>
    <form onsubmit={submitAddIndex}>
      <div class="form-body">
        <label>Nama index<input bind:value={addIdxModal.name} required data-initial-focus /></label>
        <label>Kolom <span class="optional">pisahkan koma untuk composite index</span><input bind:value={addIdxModal.columns} required placeholder="email atau tenant_id, created_at" /></label>
        <label class="check-label"><input type="checkbox" bind:checked={addIdxModal.unique} />UNIQUE Index</label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (addIdxModal = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={addIdxModal.busy}><Plus size={14} />Buat Index</button>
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
  .db-inner-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .db-inner-tab {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 6px 3px 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--panel);
    font-size: 12px;
  }
  .db-inner-tab.active {
    border-color: var(--accent);
    background: var(--accent-faint);
  }
  .db-inner-tab-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: none;
    border: 0;
    color: var(--text);
    cursor: pointer;
    font-size: 12px;
    padding: 2px 0;
  }
  .db-inner-tab-add {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 10px;
    border-radius: 7px;
    border: 1px dashed var(--border-strong);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }
  .db-inner-tab-add.active,
  .db-inner-tab-add:hover {
    border-color: var(--accent);
    color: var(--accent);
  }
  .db-filter-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    flex-wrap: wrap;
  }
  .db-filter-bar select,
  .db-filter-bar input {
    height: 30px;
    padding: 0 8px;
    font-size: 12px;
  }
  .db-filter-bar select {
    width: auto;
    min-width: 120px;
  }
  .db-sql-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .db-history-drawer {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 14px;
    max-height: 170px;
    overflow-y: auto;
    border-bottom: 1px solid var(--border);
    background: var(--hover);
  }
  .db-history-item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    text-align: left;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 10px;
    cursor: pointer;
    color: var(--text);
  }
  .db-history-item:hover {
    border-color: var(--accent);
  }
  .db-history-item code {
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .db-history-item small {
    color: var(--muted);
    white-space: nowrap;
    font-size: 10.5px;
  }
  .db-ddl-box {
    border-top: 1px solid var(--border);
    padding: 12px 16px;
  }
  .db-ddl-head {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    margin-bottom: 6px;
  }
  .db-ddl-box pre {
    margin: 0;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--terminal-bg);
    border: 1px solid var(--border);
    font-size: 12px;
    overflow-x: auto;
  }
  .db-data-split {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .db-data-split.with-inspector {
    grid-template-columns: minmax(0, 1fr) 310px;
  }
  .db-inspector-drawer {
    border-left: 1px solid var(--border);
    background: var(--sidebar);
    display: flex;
    flex-direction: column;
    max-height: 410px;
    overflow-y: auto;
  }
  .db-inspector-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    position: sticky;
    top: 0;
    background: var(--sidebar);
  }
  .db-inspector-fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
  }
  .db-inspector-field {
    border: 1px solid var(--border);
    border-radius: 7px;
    padding: 7px 9px;
    background: var(--panel);
  }
  .db-inspector-field-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 11px;
    color: var(--muted);
    margin-bottom: 4px;
  }
  .db-inspector-val {
    font-family: Consolas, monospace;
    font-size: 11.5px;
    word-break: break-word;
  }
  .db-inspector-json {
    margin: 0;
    font-size: 11px;
    max-height: 150px;
    overflow: auto;
    background: var(--terminal-bg);
    padding: 6px;
    border-radius: 5px;
  }
  .db-pending-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 16px;
    background: var(--amber-faint);
    border-top: 1px solid var(--amber-line);
    color: var(--text);
    font-size: 12px;
    flex-wrap: wrap;
  }
  tr.row-selected td {
    background: var(--accent-faint);
  }
  tr.row-deleted td {
    background: var(--red-faint) !important;
    text-decoration: line-through;
    opacity: 0.72;
  }
  td.cell-dirty {
    background: var(--amber-faint) !important;
    box-shadow: inset 0 0 0 1px var(--amber-line);
    font-weight: 600;
  }
  .inline-cell-editor {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 160px;
  }
  .inline-cell-editor input,
  .inline-cell-editor textarea {
    flex: 1;
    height: 24px;
    padding: 0 6px;
    font-size: 11.5px;
    font-family: Consolas, monospace;
  }
  .inline-cell-editor textarea {
    height: auto;
    min-width: 240px;
  }
</style>
