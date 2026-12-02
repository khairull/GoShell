export type DbRowCell = string | null;

export function toMarkdownTable(columns: string[], rows: DbRowCell[][]): string {
  const esc = (v: DbRowCell) => (v ?? 'NULL').replace(/\|/g, '\\|').replace(/\r?\n/g, ' ');
  const header = `| ${columns.map(esc).join(' | ')} |`;
  const sep = `| ${columns.map(() => '---').join(' | ')} |`;
  const body = rows.map(r => `| ${r.map(esc).join(' | ')} |`).join('\n');
  return [header, sep, body].filter(Boolean).join('\n');
}

export function toTsv(columns: string[], rows: DbRowCell[][]): string {
  const esc = (v: DbRowCell) => (v ?? '').replace(/\t/g, ' ').replace(/\r?\n/g, ' ');
  return [columns.map(esc).join('\t'), ...rows.map(r => r.map(esc).join('\t'))].join('\n');
}

export function toJsonRows(columns: string[], rows: DbRowCell[][]): string {
  const objects = rows.map(r => {
    const obj: Record<string, DbRowCell> = {};
    for (let i = 0; i < columns.length; i++) {
      obj[columns[i]] = r[i] ?? null;
    }
    return obj;
  });
  return JSON.stringify(objects, null, 2);
}

export function toSqlInsert(tableName: string, columns: string[], rows: DbRowCell[][]): string {
  const safeTable = tableName.trim() || 'table_name';
  const colList = columns.map(c => `"${c.replace(/"/g, '""')}"`).join(', ');
  const valSql = (v: DbRowCell) => {
    if (v === null || v === undefined) return 'NULL';
    if (/^-?\d+(\.\d+)?$/.test(v) && !/^0\d/.test(v)) return v;
    return `'${v.replace(/'/g, "''")}'`;
  };
  return rows
    .map(r => `INSERT INTO ${safeTable} (${colList}) VALUES (${r.map(valSql).join(', ')});`)
    .join('\n');
}
