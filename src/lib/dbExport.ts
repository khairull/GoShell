import { quoteIdent, sqlLiteral } from './dbStudio.ts';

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

export function toSqlInsert(engine: string, tableName: string, columns: string[], rows: DbRowCell[][]): string {
  const safeTable = tableName.trim() || 'table_name';
  const colList = columns.map(c => quoteIdent(engine, c)).join(', ');
  return rows
    .map(r => `INSERT INTO ${safeTable} (${colList}) VALUES (${r.map(v => sqlLiteral(engine, v)).join(', ')});`)
    .join('\n');
}
