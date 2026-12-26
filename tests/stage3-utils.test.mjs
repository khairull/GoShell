import test from 'node:test';
import assert from 'node:assert/strict';
import { extractSnippetParams, renderSnippetCommand } from '../src/lib/snippets.ts';
import { toMarkdownTable, toTsv, toJsonRows, toSqlInsert } from '../src/lib/dbExport.ts';
import { dedupeHostsByIdentity, dedupeDbConnsByIdentity } from '../src/lib/multiTeam.ts';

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

test('toSqlInsert escapes quotes, quotes numbers, and handles NULL', () => {
  const sql = toSqlInsert('postgres', 'users', ['id', 'name', 'zip', 'bio'], [
    ['42', "O'Reilly", '00123', null],
  ]);
  assert.equal(
    sql,
    `INSERT INTO users ("id", "name", "zip", "bio") VALUES ('42', 'O''Reilly', '00123', NULL);`
  );
});

test('dedupeHostsByIdentity merges duplicate multi-team hosts into one card with team list', () => {
  const teams = [
    { id: 't1', name: 'APTIKA', role: 'master', server: '', masterLogin: '', masterDisplay: '', epoch: 1, memberCount: 1, pendingProposals: 0 },
    { id: 't2', name: 'Sysadmin', role: 'master', server: '', masterLogin: '', masterDisplay: '', epoch: 1, memberCount: 1, pendingProposals: 0 },
  ];
  const base = {
    hostname: '172.16.0.67',
    label: 'DB_MOOLOHU',
    port: 2992,
    username: 'root',
    tags: ['CentOS 7'],
    color: '#3FD0B4',
    auth: 'password',
    hasPassword: true,
    group: 'ASUSTeK',
    keyId: null,
    jumpHostId: null,
  };
  const grouped = dedupeHostsByIdentity(
    [
      { ...base, id: 'h1', teamId: 't1' },
      { ...base, id: 'h2', teamId: 't2' },
    ],
    teams
  );
  assert.equal(grouped.length, 1);
  assert.deepEqual(grouped[0].teamIds, ['t1', 't2']);
  assert.deepEqual(grouped[0].teamNames, ['APTIKA', 'Sysadmin']);
});

test('dedupeDbConnsByIdentity merges duplicate multi-team DB connections', () => {
  const teams = [
    { id: 't1', name: 'APTIKA', role: 'master', server: '', masterLogin: '', masterDisplay: '', epoch: 1, memberCount: 1, pendingProposals: 0 },
    { id: 't2', name: 'Sysadmin', role: 'master', server: '', masterLogin: '', masterDisplay: '', epoch: 1, memberCount: 1, pendingProposals: 0 },
  ];
  const grouped = dedupeDbConnsByIdentity(
    [
      { id: 'd1', label: 'All', engine: 'mysql', host: '172.16.0.178', port: 3306, username: 'root', database: '', file_path: '', team_id: 't1' },
      { id: 'd2', label: 'All', engine: 'mysql', host: '172.16.0.178', port: 3306, username: 'root', database: '', file_path: '', team_id: 't2' },
    ],
    teams
  );
  assert.equal(grouped.length, 1);
  assert.deepEqual(grouped[0].teamNames, ['APTIKA', 'Sysadmin']);
});
