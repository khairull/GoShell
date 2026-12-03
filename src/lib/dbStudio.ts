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
  if (schema && schema !== 'main' && schema !== 'default' && e !== 'sqlite' && e !== 'mysql' && e !== 'mariadb') {
    return `${quoteIdent(e, schema)}.${quoteIdent(e, table)}`;
  }
  return quoteIdent(e, table);
}

export function sqlLiteral(val: string | null | undefined): string {
  if (val === null || val === undefined) return 'NULL';
  if (/^-?\d+(\.\d+)?$/.test(val) && !/^0\d/.test(val)) return val;
  return `'${val.replace(/'/g, "''")}'`;
}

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
      where = ` WHERE ${col} ${filter.op} '${pattern.replace(/'/g, "''")}'`;
    } else {
      where = ` WHERE ${col} ${filter.op} ${sqlLiteral(filter.value)}`;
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

function buildRowWhere(
  engine: string,
  columns: string[],
  originalRow: (string | null)[],
  pkCols: string[]
): string {
  const keyCols = pkCols.length ? pkCols.filter(k => columns.includes(k)) : columns;
  const parts = keyCols.map(colName => {
    const idx = columns.indexOf(colName);
    const val = idx >= 0 ? originalRow[idx] : null;
    const qCol = quoteIdent(engine, colName);
    return val === null || val === undefined ? `${qCol} IS NULL` : `${qCol} = ${sqlLiteral(val)}`;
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
  pkCols: string[]
): string | null {
  const entries = Object.entries(changes);
  if (!entries.length) return null;
  const tbl = qualifyTable(engine, schema, table);
  const sets = entries
    .map(([colIdxStr, newVal]) => {
      const colName = columns[Number(colIdxStr)];
      return `${quoteIdent(engine, colName)} = ${sqlLiteral(newVal)}`;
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
  values: Record<string, string | null>
): string | null {
  const entries = Object.entries(values).filter(([, v]) => v !== undefined && v !== '');
  if (!entries.length) return null;
  const tbl = qualifyTable(engine, schema, table);
  const cols = entries.map(([k]) => quoteIdent(engine, k)).join(', ');
  const vals = entries.map(([, v]) => (v === 'NULL' ? 'NULL' : sqlLiteral(v))).join(', ');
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
    if (c.extra) parts.push(c.extra);
    return parts.join(' ');
  });
  const pks = findPrimaryKeyColumns(structure);
  if (pks.length) {
    lines.push(`  PRIMARY KEY (${pks.map(k => quoteIdent(engine, k)).join(', ')})`);
  }
  return `CREATE TABLE ${tbl} (\n${lines.join(',\n')}\n);`;
}
