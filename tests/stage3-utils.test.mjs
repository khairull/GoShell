import test from 'node:test';
import assert from 'node:assert/strict';
import { extractSnippetParams, renderSnippetCommand } from '../src/lib/snippets.ts';
import { toMarkdownTable, toTsv, toJsonRows, toSqlInsert } from '../src/lib/dbExport.ts';

test('extractSnippetParams parses required, default, and deduplicated parameters', () => {
  const params = extractSnippetParams('systemctl {{aksi=restart}} {{layanan}} && journalctl -u {{layanan}} -n {{baris=50}}');
  assert.deepEqual(params, [
    { name: 'aksi', defaultValue: 'restart' },
    { name: 'layanan', defaultValue: '' },
    { name: 'baris', defaultValue: '50' },
  ]);
});

test('renderSnippetCommand substitutes values and falls back to defaults', () => {
  const rendered = renderSnippetCommand('docker logs -f --tail {{n=100}} {{container}}', {
    container: 'api-prod',
  });
  assert.equal(rendered, 'docker logs -f --tail 100 api-prod');
});

test('toMarkdownTable escapes pipes and renders NULL cleanly', () => {
  const md = toMarkdownTable(['id', 'note'], [
    ['1', 'a | b'],
    ['2', null],
  ]);
  assert.equal(md, '| id | note |\n| --- | --- |\n| 1 | a \\| b |\n| 2 | NULL |');
});

test('toTsv strips tabs and newlines for Excel compatibility', () => {
  const tsv = toTsv(['col1', 'col2'], [['hello\tworld', 'line1\nline2']]);
  assert.equal(tsv, 'col1\tcol2\nhello world\tline1 line2');
});

test('toJsonRows serializes rows as keyed JSON objects', () => {
  const parsed = JSON.parse(toJsonRows(['id', 'name'], [['7', 'GoShell'], ['8', null]]));
  assert.deepEqual(parsed, [
    { id: '7', name: 'GoShell' },
    { id: '8', name: null },
  ]);
});

test('toSqlInsert escapes quotes, preserves numbers, and handles NULL', () => {
  const sql = toSqlInsert('users', ['id', 'name', 'zip', 'bio'], [
    ['42', "O'Reilly", '00123', null],
  ]);
  assert.equal(
    sql,
    `INSERT INTO users ("id", "name", "zip", "bio") VALUES (42, 'O''Reilly', '00123', NULL);`
  );
});
