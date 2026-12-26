export type FilterOp = '=' | '!=' | 'LIKE' | 'NOT LIKE' | '>' | '>=' | '<' | '<=' | 'IS NULL' | 'IS NOT NULL';

export interface FilterClause {
  column: string;
  op: FilterOp;
  value: string;
}

export interface ColumnMeta {
  name: string;
  data_type: string;
  nullable: boolean;
  key: string;
  default_val: string | null;
  extra: string;
}

export function quoteIdent(engine: string, ident: string): string {
  const e = (engine || '').toLowerCase();
  if (e === 'mysql' || e === 'mariadb' || e === 'clickhouse') {
    return '`' + ident.replace(/`/g, '``') + '`';
  }
  if (e === 'sqlserver') {
    return '[' + ident.replace(/\]/g, ']]') + ']';
  }
  return '"' + ident.replace(/"/g, '""') + '"';
}

export function qualifyTable(engine: string, schema: string | null | undefined, table: string): string {
  const e = (engine || '').toLowerCase();
  // Sama dengan `qualified` di core: schema selalu ditulis, supaya tidak mengenai tabel senama di schema lain
  if (schema && e !== 'sqlite' && e !== 'mysql' && e !== 'mariadb') {
    return `${quoteIdent(e, schema)}.${quoteIdent(e, table)}`;
  }
  return quoteIdent(e, table);
}

/**
 * Nilai sel sebagai literal SQL. Angka pun dikutip: server mengubahnya ke tipe kolom, sedangkan angka polos ditolak
 * PostgreSQL untuk kolom teks dan di MySQL mencocokkan '123abc' dengan 123. Aturan kutip sama dengan `lit` di core.
 */
export function sqlLiteral(engine: string, val: string | null | undefined): string {
  if (val === null || val === undefined) return 'NULL';
  const e = (engine || '').toLowerCase();
  if (e === 'mysql' || e === 'mariadb' || e === 'clickhouse') val = val.replace(/\\/g, '\\\\');
  return `${e === 'sqlserver' ? 'N' : ''}'${val.replace(/'/g, "''")}'`;
}

/** Angka yang bentuk teksnya tidak berubah bila dibaca sebagai angka ('007' dan '1.50' bukan). */
const isPlainNumber = (v: string) => /^(0|-?[1-9]\d{0,17})$/.test(v) || (/^-?\d+\.\d+$/.test(v) && String(Number(v)) === v);

/**
 * Perbandingan `col op val`. Kolom SQLite tanpa tipe tidak menyamakan '2' dengan 2, jadi keduanya dicocokkan; kolom
 * bertipe tetap mengubah keduanya ke tipenya sendiri.
 */
function compare(engine: string, col: string, op: string, val: string): string {
  const lit = sqlLiteral(engine, val);
  if (!/^sqlite$/i.test(engine) || !isPlainNumber(val)) return `${col} ${op} ${lit}`;
  if (op === '=') return `${col} IN (${lit}, ${val})`;
  if (op === '!=' || op === '<>') return `${col} NOT IN (${lit}, ${val})`;
  return `${col} ${op} ${val}`;
}

/** Nilai baru untuk kolom bertipe `type`. MySQL menyimpan '1' di kolom BIT sebagai byte 0x31, jadi angkanya tanpa kutip. */
function newValue(engine: string, val: string | null, type?: string): string {
  if (val !== null && /^(mysql|mariadb)$/i.test(engine) && /^bit\b/i.test(type ?? '') && /^\d+$/.test(val)) return val;
  // Kolom SQLite tanpa tipe (atau BLOB) menyimpan apa adanya: '6' menjadi teks, bukan angka 6
  if (val !== null && /^sqlite$/i.test(engine) && type !== undefined && (!type || /blob/i.test(type)) && !/int|char|clob|text/i.test(type) && isPlainNumber(val)) return val;
  return sqlLiteral(engine, val);
}

/** Nilai biner ditampilkan tidak utuh, jadi tidak boleh ditulis balik. */
export const isBinaryCell = (v: string | null) => v !== null && (v.includes('\uFFFD') || /^<blob \d+ byte>$/.test(v));

/** Hasil `db_columns`: core memakai nama kolom Indonesia, urutan dan kelengkapannya beda per engine. */
export function parseStructureMeta(st: { columns: string[]; rows: (string | null)[][] } | null): ColumnMeta[] {
  if (!st || !st.rows.length) return [];
  const idx = (names: string[]) => st.columns.findIndex(c => names.some(n => c.toLowerCase().includes(n)));
  const nameI = Math.max(0, idx(['field', 'column_name', 'name', 'kolom']));
  const typeI = idx(['type', 'data_type', 'tipe']);
  const nullI = idx(['null', 'nullable']);
  const keyI = idx(['kunci', 'key', 'pk', 'primary']);
  const defI = idx(['default']);
  const extI = idx(['ekstra', 'extra']);
  return st.rows.map(r => ({
    name: r[nameI] ?? '',
    data_type: typeI >= 0 ? (r[typeI] ?? '') : '',
    nullable: nullI >= 0 ? !/^(no|0|false)$/i.test(r[nullI] ?? '') : true,
    key: keyI >= 0 ? (r[keyI] ?? '') : '',
    default_val: defI >= 0 ? r[defI] : null,
    extra: extI >= 0 ? (r[extI] ?? '') : '',
  }));
}

/** Kolom yang diisi server dan tidak boleh ikut INSERT. */
const isComputed = (c: ColumnMeta) =>
  /^(computed|rowversion)$/i.test(c.extra) || (/generated/i.test(c.extra) && !/default_generated/i.test(c.extra));

export function buildFilterSelectSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  filter: FilterClause | null,
  limit: number,
  offset: number
): string {
  const tbl = qualifyTable(engine, schema, table);
  let where = '';
  if (filter && filter.column) {
    const col = quoteIdent(engine, filter.column);
    if (filter.op === 'IS NULL' || filter.op === 'IS NOT NULL') {
      where = ` WHERE ${col} ${filter.op}`;
    } else if (filter.op === 'LIKE' || filter.op === 'NOT LIKE') {
      const pattern = filter.value.includes('%') ? filter.value : `%${filter.value}%`;
      where = ` WHERE ${col} ${filter.op} ${sqlLiteral(engine, pattern)}`;
    } else {
      where = ` WHERE ${compare(engine, col, filter.op, filter.value)}`;
    }
  }
  const e = (engine || '').toLowerCase();
  if (e === 'sqlserver') {
    return `SELECT * FROM ${tbl}${where} ORDER BY (SELECT NULL) OFFSET ${offset} ROWS FETCH NEXT ${limit} ROWS ONLY;`;
  }
  return `SELECT * FROM ${tbl}${where} LIMIT ${limit} OFFSET ${offset};`;
}

export function findPrimaryKeyColumns(structure: ColumnMeta[] | null | undefined): string[] {
  if (!structure?.length) return [];
  return structure
    .filter(c => /\b(pri|pk|primary)\b/i.test(c.key || ''))
    .map(c => c.name);
}

/** Kunci hanya dipakai bila semua kolomnya ada di hasil (kolom kunci MySQL bisa tersembunyi dari SELECT *). */
const usableKey = (pkCols: string[], columns: string[]) => (pkCols.every(k => columns.includes(k)) ? pkCols : []);

function buildRowWhere(
  engine: string,
  columns: string[],
  originalRow: (string | null)[],
  pkCols: string[]
): string {
  const keyCols = pkCols.length ? pkCols : columns;
  const parts = keyCols.map(colName => {
    const idx = columns.indexOf(colName);
    const val = idx >= 0 ? originalRow[idx] : null;
    const qCol = quoteIdent(engine, colName);
    return val === null || val === undefined ? `${qCol} IS NULL` : compare(engine, qCol, '=', val);
  });
  return parts.join(' AND ');
}

export function buildUpdateSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  columns: string[],
  originalRow: (string | null)[],
  changes: Record<number, string | null>,
  pkCols: string[],
  structure: ColumnMeta[] = []
): string | null {
  const entries = Object.entries(changes);
  if (!entries.length) return null;
  pkCols = usableKey(pkCols, columns);
  const tbl = qualifyTable(engine, schema, table);
  const sets = entries
    .map(([colIdxStr, newVal]) => {
      const colName = columns[Number(colIdxStr)];
      return `${quoteIdent(engine, colName)} = ${newValue(engine, newVal, structure.find(c => c.name === colName)?.data_type)}`;
    })
    .join(', ');
  const where = buildRowWhere(engine, columns, originalRow, pkCols);
  const e = (engine || '').toLowerCase();
  const limitSuffix = !pkCols.length && (e === 'mysql' || e === 'mariadb') ? ' LIMIT 1' : '';
  return `UPDATE ${tbl} SET ${sets} WHERE ${where}${limitSuffix};`;
}

export function buildInsertSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  values: Record<string, string | null>,
  structure: ColumnMeta[] = []
): string | null {
  const entries = Object.entries(values).filter(([, v]) => v !== undefined && v !== '');
  if (!entries.length) return null;
  const tbl = qualifyTable(engine, schema, table);
  const cols = entries.map(([k]) => quoteIdent(engine, k)).join(', ');
  const vals = entries.map(([k, v]) => (v === 'NULL' ? 'NULL' : newValue(engine, v, structure.find(c => c.name === k)?.data_type))).join(', ');
  return `INSERT INTO ${tbl} (${cols}) VALUES (${vals});`;
}

export function buildDeleteSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  columns: string[],
  originalRow: (string | null)[],
  pkCols: string[]
): string {
  pkCols = usableKey(pkCols, columns);
  const tbl = qualifyTable(engine, schema, table);
  const where = buildRowWhere(engine, columns, originalRow, pkCols);
  const e = (engine || '').toLowerCase();
  const limitSuffix = !pkCols.length && (e === 'mysql' || e === 'mariadb') ? ' LIMIT 1' : '';
  return `DELETE FROM ${tbl} WHERE ${where}${limitSuffix};`;
}

export function formatSql(raw: string): string {
  const cleaned = raw.trim().replace(/\s+/g, ' ');
  if (!cleaned) return '';
  const breakBefore = [
    'SELECT',
    'FROM',
    'WHERE',
    'INNER JOIN',
    'LEFT JOIN',
    'RIGHT JOIN',
    'FULL JOIN',
    'JOIN',
    'GROUP BY',
    'HAVING',
    'ORDER BY',
    'LIMIT',
    'OFFSET',
    'UNION ALL',
    'UNION',
    'SET',
    'VALUES',
  ];
  let formatted = cleaned;
  for (const kw of breakBefore) {
    const re = new RegExp(`\\b(${kw.replace(/ /g, '\\s+')})\\b`, 'gi');
    formatted = formatted.replace(re, match => `\n${match.toUpperCase()}`);
  }
  formatted = formatted.replace(/\b(AND|OR)\b/gi, match => `\n  ${match.toUpperCase()}`);
  return formatted.replace(/[ \t]+\n/g, '\n').trim();
}

export function tryPrettyJson(val: string | null): string | null {
  if (!val) return null;
  const t = val.trim();
  if (!(t.startsWith('{') && t.endsWith('}')) && !(t.startsWith('[') && t.endsWith(']'))) {
    return null;
  }
  try {
    return JSON.stringify(JSON.parse(t), null, 2);
  } catch {
    return null;
  }
}

export function buildCreateTableDdl(
  engine: string,
  schema: string | null | undefined,
  table: string,
  structure: ColumnMeta[]
): string {
  const tbl = qualifyTable(engine, schema, table);
  const lines = structure.map(c => {
    const parts = [`  ${quoteIdent(engine, c.name)} ${c.data_type || 'TEXT'}`];
    if (!c.nullable) parts.push('NOT NULL');
    if (c.default_val !== null && c.default_val !== '') parts.push(`DEFAULT ${c.default_val}`);
    if (/^auto_increment$/i.test(c.extra)) parts.push(c.extra);
    return parts.join(' ');
  });
  const pks = findPrimaryKeyColumns(structure);
  if (pks.length) {
    lines.push(`  PRIMARY KEY (${pks.map(k => quoteIdent(engine, k)).join(', ')})`);
  }
  return `CREATE TABLE ${tbl} (\n${lines.join(',\n')}\n);`;
}

/** `rows` sudah berupa literal SQL dari server; indeks, trigger, dan foreign key ditulis setelah datanya. */
export function buildSqlDump(
  engine: string,
  schema: string | null | undefined,
  table: string,
  ddl: { create: string; after: string },
  columns: string[],
  rows: (string | null)[][],
  structure: ColumnMeta[] = []
): string {
  const tbl = qualifyTable(engine, schema, table);
  const use = columns.map((_, i) => i).filter(i => !structure.some(c => c.name === columns[i] && isComputed(c)));
  const colList = use.map(i => quoteIdent(engine, columns[i])).join(', ');
  const e = (engine || '').toLowerCase();
  // Nilai kolom identity ditulis apa adanya
  const identity = !!rows.length && structure.some(c => /^identity/i.test(c.extra));
  const overriding = identity && e === 'postgres' ? ' OVERRIDING SYSTEM VALUE' : '';
  const identityInsert = identity && e === 'sqlserver';
  return [
    `-- GoShell SQL Dump · Table: ${table} · Engine: ${engine}`,
    `-- Generated: ${new Date().toISOString()}`,
    '',
    ddl.create,
    '',
    ...(identityInsert ? [`SET IDENTITY_INSERT ${tbl} ON;`] : []),
    ...(use.length ? rows.map(r => `INSERT INTO ${tbl} (${colList})${overriding} VALUES (${use.map(i => r[i] ?? 'NULL').join(', ')});`) : []),
    ...(identityInsert ? [`SET IDENTITY_INSERT ${tbl} OFF;`] : []),
    ...(ddl.after ? ['', ddl.after] : []),
  ].join('\n');
}

export function buildTableDbml(table: string, structure: ColumnMeta[]): string {
  const lines = structure.map(c => {
    const attrs: string[] = [];
    if (/\b(pri|pk|primary)\b/i.test(c.key || '')) attrs.push('pk');
    if (!c.nullable) attrs.push('not null');
    if (c.default_val !== null && c.default_val !== '') attrs.push(`default: '${c.default_val.replace(/'/g, "''")}'`);
    if (/auto_increment|serial|identity/i.test(c.extra || '')) attrs.push('increment');
    const suffix = attrs.length ? ` [${attrs.join(', ')}]` : '';
    return `  ${c.name} ${c.data_type || 'text'}${suffix}`;
  });
  return `Table ${table} {\n${lines.join('\n')}\n}`;
}

export function buildAddColumnSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  colName: string,
  colType: string,
  nullable: boolean,
  defaultVal: string
): string {
  const tbl = qualifyTable(engine, schema, table);
  const col = quoteIdent(engine, colName.trim());
  const add = (engine || '').toLowerCase() === 'sqlserver' ? 'ADD' : 'ADD COLUMN';
  const parts = [`ALTER TABLE ${tbl} ${add} ${col} ${colType.trim()}`];
  if (!nullable) parts.push('NOT NULL');
  if (defaultVal.trim()) parts.push(`DEFAULT ${defaultVal.trim()}`);
  return `${parts.join(' ')};`;
}

export function buildCreateIndexSql(
  engine: string,
  schema: string | null | undefined,
  table: string,
  indexName: string,
  columns: string[],
  unique: boolean
): string {
  const tbl = qualifyTable(engine, schema, table);
  const idx = quoteIdent(engine, indexName.trim());
  const cols = columns.map(c => quoteIdent(engine, c.trim())).join(', ');
  return `CREATE ${unique ? 'UNIQUE ' : ''}INDEX ${idx} ON ${tbl} (${cols});`;
}

export function parseCsvOrJsonImport(text: string): { columns: string[]; rows: (string | null)[][] } {
  const trimmed = text.trim();
  if (!trimmed) return { columns: [], rows: [] };
  if (trimmed.startsWith('[')) {
    const arr = JSON.parse(trimmed);
    if (!Array.isArray(arr) || !arr.length) return { columns: [], rows: [] };
    const colSet = new Set<string>();
    for (const item of arr) {
      if (item && typeof item === 'object') {
        for (const k of Object.keys(item)) colSet.add(k);
      }
    }
    const columns = Array.from(colSet);
    const rows = arr.map((item: any) =>
      columns.map(c => {
        const v = item?.[c];
        return v === null || v === undefined ? null : typeof v === 'object' ? JSON.stringify(v) : String(v);
      })
    );
    return { columns, rows };
  }
  // Simple RFC-4180 CSV parser
  const parsedRows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let inQuotes = false;
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i];
    if (inQuotes) {
      if (ch === '"' && trimmed[i + 1] === '"') {
        cell += '"';
        i++;
      } else if (ch === '"') {
        inQuotes = false;
      } else {
        cell += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === ',') {
      row.push(cell);
      cell = '';
    } else if (ch === '\n' || ch === '\r') {
      if (ch === '\r' && trimmed[i + 1] === '\n') i++;
      row.push(cell);
      if (row.some(c => c !== '')) parsedRows.push(row);
      row = [];
      cell = '';
    } else {
      cell += ch;
    }
  }
  row.push(cell);
  if (row.some(c => c !== '')) parsedRows.push(row);
  if (parsedRows.length < 2) return { columns: [], rows: [] };
  const columns = parsedRows[0].map(c => c.trim());
  const rows = parsedRows.slice(1).map(r =>
    columns.map((_, i) => {
      const v = r[i];
      return v === undefined || v === '' || v.toUpperCase() === 'NULL' ? null : v;
    })
  );
  return { columns, rows };
}

export function detectFullTableScan(columns: string[], rows: (string | null)[][]): boolean {
  const typeIdx = columns.findIndex(c => c.toLowerCase() === 'type');
  for (const r of rows) {
    if (typeIdx >= 0 && (r[typeIdx] ?? '').toUpperCase() === 'ALL') return true;
    for (const cell of r) {
      if (cell && /\b(Seq Scan|SCAN TABLE|FULL TABLE SCAN)\b/i.test(cell)) return true;
    }
  }
  return false;
}
