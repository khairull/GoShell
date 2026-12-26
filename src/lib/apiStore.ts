// Konversi data API Client antara model UI Linux dan format kanonik lintas platform.
//
// Format kanonik = format GoShell Windows (`ApiStoreData`, nama properti PascalCase) yang juga dibaca GoShell Android:
//   { Requests: [...], Environments: [...], ActiveEnvId, History: [...] }
// Data ini tersimpan di satu field vault (`api_store_json`) yang disinkron last-writer-wins, jadi SEMUA platform wajib
// menulis format yang sama. Validasi, normalisasi, dan migrasi format lama Linux ≤ 0.8.2 (`collections[].requests[]`)
// dilakukan core Rust (`crates/goshell-core/src/api_store.rs`) setiap kali vault membaca/menyimpan — berkas ini hanya
// memetakan format kanonik ↔ model UI. Field yang tidak dikenal Linux (Assertions, FormFields, OAuth, Extractors, dll.)
// disimpan di `_raw` lalu ditulis ulang apa adanya agar data dari Windows tidak hilang saat disimpan di Linux.

import { mergeItems } from './mergeEdit.ts';

export type Raw = Record<string, unknown>;

export type KvRow = { key: string; value: string; enabled: boolean; _raw?: Raw };

export type ApiReq = {
  id: string;
  name: string;
  method: string;
  url: string;
  params: KvRow[];
  headers: KvRow[];
  /** none | json | text | graphql (diedit di Linux); form | multipart dipertahankan dari Windows. */
  bodyMode: string;
  body: string;
  graphqlVars: string;
  /** none | bearer | basic | apikey | oauth2 */
  authType: string;
  authToken: string;
  authUser: string;
  authPass: string;
  apiKeyName: string;
  apiKeyIn: string;
  _raw?: Raw;
};

export type ApiCollection = { id: string; name: string; requests: ApiReq[] };
export type EnvVar = { key: string; value: string; secret?: boolean; enabled?: boolean; _raw?: Raw };
export type ApiEnv = { id: string; name: string; vars: EnvVar[]; _raw?: Raw };
export type HistoryItem = {
  id: string;
  method: string;
  url: string;
  status: number;
  elapsedMs: number;
  at: number;
  _raw?: Raw;
};

export type UiApiStore = {
  collections: ApiCollection[];
  environments: ApiEnv[];
  history: HistoryItem[];
  activeEnvId: string;
  /** Properti akar yang tidak dikenal Linux, ditulis ulang apa adanya. */
  rootRaw: Raw;
};

export const DEFAULT_COLLECTION = 'Umum';
export const MAX_HISTORY = 50;
const KNOWN_ROOT_KEYS = ['Requests', 'Environments', 'ActiveEnvId', 'History'];

const newId = (): string =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `${Date.now().toString(16)}-${Math.random().toString(16).slice(2)}`;

const isObj = (v: unknown): v is Raw => typeof v === 'object' && v !== null && !Array.isArray(v);
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

/** Ambil properti PascalCase dengan cadangan camelCase (sama seperti pembaca Android). */
function pick(o: Raw, pascal: string): unknown {
  if (pascal in o) return o[pascal];
  const camel = pascal.charAt(0).toLowerCase() + pascal.slice(1);
  return o[camel];
}
const str = (o: Raw, k: string, d = ''): string => {
  const v = pick(o, k);
  return typeof v === 'string' ? v : v == null ? d : String(v);
};
const num = (o: Raw, k: string, d = 0): number => {
  const v = Number(pick(o, k));
  return Number.isFinite(v) ? v : d;
};
const bool = (o: Raw, k: string, d: boolean): boolean => {
  const v = pick(o, k);
  return typeof v === 'boolean' ? v : d;
};

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

export function blankRequest(): ApiReq {
  return {
    id: newId(),
    name: 'Request Baru',
    method: 'GET',
    url: '',
    params: [],
    headers: [{ key: 'Accept', value: 'application/json', enabled: true }],
    bodyMode: 'none',
    body: '',
    graphqlVars: '',
    authType: 'none',
    authToken: '',
    authUser: '',
    authPass: '',
    apiKeyName: 'X-API-Key',
    apiKeyIn: 'header',
  };
}

// ------------------------------------------------------------------ kanonik → UI

function kvFromCanonical(v: unknown): KvRow | null {
  if (!isObj(v)) return null;
  return { key: str(v, 'Key'), value: str(v, 'Value'), enabled: bool(v, 'Enabled', true), _raw: clone(v) };
}

export function requestFromCanonical(o: Raw): ApiReq {
  const bodyKind = str(o, 'BodyKind', 'none') || 'none';
  return {
    id: str(o, 'Id') || newId(),
    name: str(o, 'Name', 'Request'),
    method: (str(o, 'Method', 'GET') || 'GET').toUpperCase(),
    url: str(o, 'Url'),
    params: arr(pick(o, 'Params')).map(kvFromCanonical).filter((x): x is KvRow => x !== null),
    headers: arr(pick(o, 'Headers')).map(kvFromCanonical).filter((x): x is KvRow => x !== null),
    bodyMode: bodyKind === 'raw' ? 'text' : bodyKind,
    body: str(o, 'BodyText'),
    graphqlVars: str(o, 'GraphqlVars'),
    authType: str(o, 'AuthKind', 'none') || 'none',
    authToken: str(o, 'AuthToken'),
    authUser: str(o, 'AuthUser'),
    authPass: str(o, 'AuthPass'),
    apiKeyName: str(o, 'ApiKeyName', 'X-API-Key') || 'X-API-Key',
    apiKeyIn: str(o, 'ApiKeyIn', 'header') || 'header',
    _raw: clone(o),
  };
}

function envFromCanonical(o: Raw): ApiEnv {
  return {
    id: str(o, 'Id') || newId(),
    name: str(o, 'Name', 'Default'),
    vars: arr(pick(o, 'Variables'))
      .filter(isObj)
      .map(v => ({
        key: str(v, 'Key'),
        value: str(v, 'Value'),
        enabled: bool(v, 'Enabled', true),
        secret: bool(v, 'IsSecret', false),
        _raw: clone(v),
      })),
    _raw: clone(o),
  };
}

function historyFromCanonical(o: Raw): HistoryItem {
  return {
    id: str(o, 'Id') || newId(),
    method: str(o, 'Method', 'GET'),
    url: str(o, 'Url'),
    status: num(o, 'StatusCode'),
    elapsedMs: num(o, 'ElapsedMs'),
    at: num(o, 'TimestampMs'),
    _raw: clone(o),
  };
}

// ------------------------------------------------------------------ hasil impor Postman → UI

/** Lengkapi request hasil `api_import_postman` (bentuk camelCase sederhana) dengan field model UI terbaru. */
export function requestFromLegacy(v: unknown): ApiReq {
  const o = isObj(v) ? v : {};
  const base = blankRequest();
  return {
    ...base,
    id: typeof o.id === 'string' && o.id ? o.id : base.id,
    name: typeof o.name === 'string' ? o.name : base.name,
    method: typeof o.method === 'string' ? o.method.toUpperCase() : 'GET',
    url: typeof o.url === 'string' ? o.url : '',
    headers: arr(o.headers)
      .filter(isObj)
      .map(h => ({
        key: typeof h.key === 'string' ? h.key : '',
        value: typeof h.value === 'string' ? h.value : '',
        enabled: h.enabled !== false,
      })),
    bodyMode: typeof o.bodyMode === 'string' ? o.bodyMode : 'none',
    body: typeof o.body === 'string' ? o.body : '',
    authType: typeof o.authType === 'string' ? o.authType : 'none',
    authToken: typeof o.authToken === 'string' ? o.authToken : '',
    authUser: typeof o.authUser === 'string' ? o.authUser : '',
    authPass: typeof o.authPass === 'string' ? o.authPass : '',
  };
}

export function collectionFromLegacy(v: unknown): ApiCollection {
  const o = isObj(v) ? v : {};
  return {
    id: typeof o.id === 'string' && o.id ? o.id : newId(),
    name: typeof o.name === 'string' && o.name ? o.name : DEFAULT_COLLECTION,
    requests: arr(o.requests).map(requestFromLegacy),
  };
}

// ------------------------------------------------------------------ parse

/** Baca isi `api_store_json` (format kanonik dari core; kosong/rusak → store kosong) menjadi model UI Linux. */
export function parseApiStore(raw: string | null | undefined): UiApiStore {
  const empty: UiApiStore = { collections: [], environments: [], history: [], activeEnvId: '', rootRaw: {} };
  if (!raw || !raw.trim()) return empty;
  let root: unknown;
  try {
    root = JSON.parse(raw);
  } catch {
    return empty;
  }
  if (!isObj(root)) return empty;

  const rootRaw: Raw = {};
  for (const [k, v] of Object.entries(root)) {
    if (!KNOWN_ROOT_KEYS.includes(k)) rootRaw[k] = v;
  }

  // Format kanonik: request dikelompokkan ke koleksi berdasarkan nama `Collection` (urutan kemunculan pertama).
  const collections: ApiCollection[] = [];
  const byName = new Map<string, ApiCollection>();
  for (const r of arr(root.Requests).filter(isObj)) {
    const name = str(r, 'Collection', DEFAULT_COLLECTION).trim() || DEFAULT_COLLECTION;
    let col = byName.get(name);
    if (!col) {
      col = { id: newId(), name, requests: [] };
      byName.set(name, col);
      collections.push(col);
    }
    col.requests.push(requestFromCanonical(r));
  }
  const active = root.ActiveEnvId;
  return {
    collections,
    environments: arr(root.Environments).filter(isObj).map(envFromCanonical),
    history: arr(root.History).filter(isObj).map(historyFromCanonical).slice(0, MAX_HISTORY),
    activeEnvId: typeof active === 'string' ? active : '',
    rootRaw,
  };
}

// ------------------------------------------------------------------ UI → kanonik

function kvToCanonical(r: KvRow): Raw {
  return { ...(r._raw ?? {}), Key: r.key, Value: r.value, Enabled: r.enabled };
}

export function requestToCanonical(r: ApiReq, collection: string): Raw {
  return {
    ...(r._raw ?? {}),
    Id: r.id,
    Name: r.name,
    Collection: collection.trim() || DEFAULT_COLLECTION,
    Method: r.method,
    Url: r.url,
    Params: r.params.map(kvToCanonical),
    Headers: r.headers.map(kvToCanonical),
    AuthKind: r.authType,
    AuthToken: r.authToken,
    AuthUser: r.authUser,
    AuthPass: r.authPass,
    ApiKeyName: r.apiKeyName,
    ApiKeyIn: r.apiKeyIn,
    BodyKind: r.bodyMode === 'text' ? 'raw' : r.bodyMode,
    BodyText: r.body,
    GraphqlVars: r.graphqlVars,
  };
}

function envToCanonical(e: ApiEnv): Raw {
  return {
    ...(e._raw ?? {}),
    Id: e.id,
    Name: e.name,
    Variables: e.vars.map(v => ({
      ...(v._raw ?? {}),
      Key: v.key,
      Value: v.value,
      Enabled: v.enabled !== false,
      IsSecret: v.secret === true,
    })),
  };
}

function historyToCanonical(h: HistoryItem): Raw {
  return {
    ...(h._raw ?? {}),
    Id: h.id,
    TimestampMs: h.at,
    Method: h.method,
    Url: h.url,
    StatusCode: h.status,
    ElapsedMs: h.elapsedMs,
  };
}

/** Tulis model UI Linux ke format kanonik (format Windows/Android). Hanya format ini yang boleh disimpan ke vault. */
export function serializeApiStore(s: UiApiStore): string {
  const out: Raw = {
    ...s.rootRaw,
    Requests: s.collections.flatMap(c => c.requests.map(r => requestToCanonical(r, c.name))),
    Environments: s.environments.map(envToCanonical),
    ActiveEnvId: s.activeEnvId || null,
    History: s.history.slice(0, MAX_HISTORY).map(historyToCanonical),
  };
  return JSON.stringify(out);
}

/** `_raw` bukan suntingan pengguna: setelah disimpan, salinan di layar masih memegang yang lama. */
const bare = <T>(v: T): T => JSON.parse(JSON.stringify(v, (k, x) => (k === '_raw' ? undefined : x)));

/** Isi request yang bisa disunting di sini, setelah bolak-balik lewat format kanonik (nilai bawaan ikut diseragamkan). */
export function requestView(r: ApiReq, collection = ''): Raw {
  return requestToCanonical(bare(requestFromCanonical(requestToCanonical(bare(r), collection))), collection);
}

/**
 * Gabungkan perubahan di layar (`mine`) dengan isi vault yang lebih baru (`theirs`). Koleksi hanyalah nama pada tiap
 * request, jadi yang digabung adalah request per id; koleksi kosong di layar dipertahankan.
 */
export function mergeApiStores(base: UiApiStore, mine: UiApiStore, theirs: UiApiStore): UiApiStore {
  type Row = { req: ApiReq; col: string; key: string };
  // Id yang sama bisa muncul di dua koleksi (data lama): dibedakan menurut urutannya supaya tidak ada yang hilang
  const flat = (s: UiApiStore): Row[] => {
    const seen = new Map<string, number>();
    return s.collections.flatMap(c =>
      c.requests.map(req => {
        const n = seen.get(req.id) ?? 0;
        seen.set(req.id, n + 1);
        return { req, col: c.name, key: `${req.id}#${n}` };
      })
    );
  };
  const collections: ApiCollection[] = mine.collections.map(c => ({ ...c, requests: [] }));
  for (const { req, col } of mergeItems(flat(base), flat(mine), flat(theirs), r => r.key, r => requestView(r.req, r.col))) {
    let c = collections.find(x => x.name === col);
    if (!c) collections.push((c = { id: newId(), name: col, requests: [] }));
    c.requests.push(req);
  }
  const had = new Set(mine.collections.filter(c => c.requests.length).map(c => c.name));
  return {
    collections: collections.filter(c => c.requests.length || !had.has(c.name)),
    environments: mergeItems(base.environments, mine.environments, theirs.environments, e => e.id, e => envToCanonical(bare(e))),
    history: mergeItems(base.history, mine.history, theirs.history, h => h.id, h => historyToCanonical(bare(h)))
      .sort((a, b) => b.at - a.at)
      .slice(0, MAX_HISTORY),
    activeEnvId: mine.activeEnvId === base.activeEnvId ? theirs.activeEnvId : mine.activeEnvId,
    rootRaw: theirs.rootRaw,
  };
}

/** Entri riwayat baru beserta snapshot request (dipakai Windows untuk membuka ulang request dari riwayat). */
export function historyEntryFor(
  req: ApiReq,
  collection: string,
  resolvedUrl: string,
  status: number,
  elapsedMs: number,
): HistoryItem {
  const snapshot = requestToCanonical(req, collection);
  if (typeof snapshot.BodyText === 'string' && snapshot.BodyText.length > 8192) {
    snapshot.BodyText = `${snapshot.BodyText.slice(0, 8192)}\n/* ... dipotong di riwayat (> 8 KB) ... */`;
  }
  return {
    id: newId(),
    method: req.method,
    url: resolvedUrl,
    status,
    elapsedMs,
    at: Date.now(),
    _raw: { Snapshot: snapshot },
  };
}

/** Request dari snapshot riwayat (bila ada), dengan id baru agar tidak menimpa request tersimpan. */
export function requestFromHistory(h: HistoryItem): ApiReq | null {
  const snap = h._raw?.Snapshot;
  if (!isObj(snap)) return null;
  const req = requestFromCanonical(snap);
  req.id = newId();
  delete req._raw?.Id;
  return req;
}

/** Gabungkan URL dengan Params aktif (sama seperti `ApiClientEngine.BuildUrl` di Windows). */
export function buildUrl(req: ApiReq, resolve: (s: string) => string): string {
  const base = resolve(req.url.trim());
  const q = req.params
    .filter(p => p.enabled && p.key.trim())
    .map(p => `${encodeURIComponent(resolve(p.key))}=${encodeURIComponent(resolve(p.value))}`);
  if (req.authType === 'apikey' && req.apiKeyIn === 'query' && req.apiKeyName.trim()) {
    q.push(`${encodeURIComponent(resolve(req.apiKeyName))}=${encodeURIComponent(resolve(req.authToken))}`);
  }
  if (!q.length) return base;
  return base + (base.includes('?') ? '&' : '?') + q.join('&');
}
