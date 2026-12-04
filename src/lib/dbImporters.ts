export interface ImportedDbConn {
  label: string;
  engine: 'postgres' | 'mysql' | 'mariadb' | 'sqlserver' | 'sqlite' | 'redis' | 'mongodb' | 'clickhouse';
  host: string;
  port: number;
  username: string;
  password: string;
  database: string;
  file_path: string;
  tls: boolean;
  source: string;
}

const DEFAULT_PORT: Record<ImportedDbConn['engine'], number> = {
  postgres: 5432,
  mysql: 3306,
  mariadb: 3306,
  sqlserver: 1433,
  sqlite: 0,
  redis: 6379,
  mongodb: 27017,
  clickhouse: 8123,
};

function normalizeEngine(raw: string): ImportedDbConn['engine'] | null {
  const s = (raw || '').toLowerCase();
  if (s.includes('postgres') || s === 'pg' || s === 'postgresql') return 'postgres';
  if (s.includes('mariadb')) return 'mariadb';
  if (s.includes('mysql')) return 'mysql';
  if (s.includes('mssql') || s.includes('sqlserver') || s.includes('sql_server') || s.includes('tds')) return 'sqlserver';
  if (s.includes('sqlite')) return 'sqlite';
  if (s.includes('redis')) return 'redis';
  if (s.includes('mongo')) return 'mongodb';
  if (s.includes('clickhouse')) return 'clickhouse';
  return null;
}

/** Parse DBeaver `data-sources.json` */
export function parseDbeaverJson(text: string): ImportedDbConn[] {
  let obj: any;
  try {
    obj = JSON.parse(text);
  } catch {
    return [];
  }
  const conns = obj?.connections;
  if (!conns || typeof conns !== 'object') return [];
  const out: ImportedDbConn[] = [];
  for (const [id, entry] of Object.entries<any>(conns)) {
    const driver = String(entry?.driver || entry?.provider || '');
    const engine = normalizeEngine(driver);
    if (!engine) continue;
    const cfg = entry?.configuration ?? {};
    const host = String(cfg.host || (engine === 'sqlite' ? '' : '127.0.0.1'));
    const port = Number(cfg.port) || DEFAULT_PORT[engine];
    const database = String(cfg.database || '');
    out.push({
      label: String(entry?.name || id),
      engine,
      host: engine === 'sqlite' ? '' : host,
      port,
      username: String(cfg.user || ''),
      password: '',
      database: engine === 'sqlite' ? '' : database,
      file_path: engine === 'sqlite' ? database : '',
      tls: Boolean(cfg['handlers']?.ssl?.enabled),
      source: 'DBeaver',
    });
  }
  return out;
}

/** Parse DBX (`t8y2/dbx`) or generic JSON array of DB connections */
export function parseDbxJson(text: string): ImportedDbConn[] {
  let parsed: any;
  try {
    parsed = JSON.parse(text);
  } catch {
    return [];
  }
  const list = Array.isArray(parsed)
    ? parsed
    : Array.isArray(parsed?.connections)
      ? parsed.connections
      : [];
  const out: ImportedDbConn[] = [];
  for (const item of list) {
    if (!item || typeof item !== 'object') continue;
    const engine = normalizeEngine(String(item.engine || item.type || item.driver || item.dialect || ''));
    if (!engine) continue;
    const host = String(item.host || item.hostname || '');
    if (engine !== 'sqlite' && !host) continue;
    out.push({
      label: String(item.label || item.name || `${engine} · ${host}`),
      engine,
      host: engine === 'sqlite' ? '' : host,
      port: Number(item.port) || DEFAULT_PORT[engine],
      username: String(item.username || item.user || ''),
      password: String(item.password || ''),
      database: String(item.database || item.db || ''),
      file_path: String(item.file_path || item.filePath || (engine === 'sqlite' ? item.database || '' : '')),
      tls: Boolean(item.tls || item.ssl),
      source: 'DBX / JSON',
    });
  }
  return out;
}

/** Parse Navicat `.ncx` XML (metadata koneksi; password terenkripsi dikosongkan agar diisi aman) */
export function parseNavicatNcx(text: string): ImportedDbConn[] {
  if (!/<Connection\b/i.test(text)) return [];
  const out: ImportedDbConn[] = [];
  const connRe = /<Connection\b([^>]*?)\/?>/gi;
  let m: RegExpExecArray | null;
  while ((m = connRe.exec(text)) !== null) {
    const attrs = m[1];
    const getAttr = (name: string) => {
      const r = new RegExp(`\\b${name}\\s*=\\s*"([^"]*)"`, 'i').exec(attrs);
      return r ? r[1] : '';
    };
    const engine = normalizeEngine(getAttr('ConnType') || 'mysql');
    if (!engine) continue;
    const host = getAttr('Host');
    const file = getAttr('DatabaseFileName');
    if (engine !== 'sqlite' && !host) continue;
    out.push({
      label: getAttr('ConnectionName') || host || file || 'Navicat',
      engine,
      host: engine === 'sqlite' ? '' : host,
      port: Number(getAttr('Port')) || DEFAULT_PORT[engine],
      username: getAttr('UserName'),
      password: '',
      database: getAttr('Database'),
      file_path: engine === 'sqlite' ? file : '',
      tls: /^(true|1)$/i.test(getAttr('SSL')),
      source: 'Navicat (.ncx)',
    });
  }
  return out;
}

/** Parse TablePlus XML `.plist` / `.tableplusconnection` */
export function parseTablePlusPlist(text: string): ImportedDbConn[] {
  if (!/<dict>/i.test(text) || !/<key>Driver<\/key>/i.test(text)) return [];
  const out: ImportedDbConn[] = [];
  const dictRe = /<dict>([\s\S]*?)<\/dict>/gi;
  let m: RegExpExecArray | null;
  while ((m = dictRe.exec(text)) !== null) {
    const body = m[1];
    const getKey = (k: string) => {
      const r = new RegExp(`<key>${k}<\\/key>\\s*<(?:string|integer)>([^<]*)<\\/(?:string|integer)>`, 'i').exec(body);
      return r ? r[1].trim() : '';
    };
    const engine = normalizeEngine(getKey('Driver'));
    if (!engine) continue;
    const host = getKey('ServerAddress') || getKey('Host');
    const db = getKey('DatabaseName');
    if (engine !== 'sqlite' && !host) continue;
    out.push({
      label: getKey('ConnectionName') || host || db || 'TablePlus',
      engine,
      host: engine === 'sqlite' ? '' : host,
      port: Number(getKey('ServerPort') || getKey('Port')) || DEFAULT_PORT[engine],
      username: getKey('DatabaseUser'),
      password: '',
      database: engine === 'sqlite' ? '' : db,
      file_path: engine === 'sqlite' ? getKey('DatabasePath') || db : '',
      tls: /require|verify/i.test(getKey('TlsKeyName') || getKey('SSLMode')),
      source: 'TablePlus',
    });
  }
  return out;
}

/** Deteksi otomatis format impor (DBeaver, DBX/JSON, Navicat .ncx, TablePlus .plist) */
export function parseExternalDbConnections(text: string): ImportedDbConn[] {
  const trimmed = text.trim();
  if (!trimmed) return [];
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    const dbeaver = parseDbeaverJson(trimmed);
    if (dbeaver.length) return dbeaver;
    return parseDbxJson(trimmed);
  }
  const ncx = parseNavicatNcx(trimmed);
  if (ncx.length) return ncx;
  return parseTablePlusPlist(trimmed);
}
