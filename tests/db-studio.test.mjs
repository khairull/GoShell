import test from 'node:test';
import assert from 'node:assert/strict';
import {
  quoteIdent,
  sqlLiteral,
  buildFilterSelectSql,
  buildUpdateSql,
  buildInsertSql,
  buildDeleteSql,
  formatSql,
  tryPrettyJson,
  buildCreateTableDdl,
  buildSqlDump,
  parseStructureMeta,
  findPrimaryKeyColumns,
  isBinaryCell,
  buildTableDbml,
  buildAddColumnSql,
  buildCreateIndexSql,
  parseCsvOrJsonImport,
  detectFullTableScan,
} from '../src/lib/dbStudio.ts';
import { keepEol } from '../src/lib/eol.ts';
import { parseExternalDbConnections } from '../src/lib/dbImporters.ts';

test('quoteIdent uses engine-specific quoting', () => {
  assert.equal(quoteIdent('mysql', 'user`name'), '`user``name`');
  assert.equal(quoteIdent('postgres', 'order'), '"order"');
  assert.equal(quoteIdent('sqlserver', 'col]1'), '[col]]1]');
});

test('buildFilterSelectSql handles LIKE, IS NULL, and SQL Server pagination', () => {
  assert.equal(
    buildFilterSelectSql('mysql', 'app', 'users', { column: 'name', op: 'LIKE', value: 'budi' }, 100, 0),
    "SELECT * FROM `users` WHERE `name` LIKE '%budi%' LIMIT 100 OFFSET 0;"
  );
  assert.equal(
    buildFilterSelectSql('postgres', 'public', 'orders', { column: 'deleted_at', op: 'IS NULL', value: '' }, 50, 50),
    'SELECT * FROM "public"."orders" WHERE "deleted_at" IS NULL LIMIT 50 OFFSET 50;'
  );
  assert.equal(
    buildFilterSelectSql('sqlserver', 'dbo', 'items', null, 50, 10),
    'SELECT * FROM [dbo].[items] ORDER BY (SELECT NULL) OFFSET 10 ROWS FETCH NEXT 50 ROWS ONLY;'
  );
});

test('buildUpdateSql, buildInsertSql, and buildDeleteSql generate safe statements', () => {
  const upd = buildUpdateSql('mysql', '', 'users', ['id', 'name'], ['5', 'Old'], { 1: "O'Neil" }, ['id']);
  assert.equal(upd, "UPDATE `users` SET `name` = 'O''Neil' WHERE `id` = '5';");

  const ins = buildInsertSql('postgres', 'public', 'users', { name: 'Ani', age: '28', bio: 'NULL' });
  assert.equal(ins, `INSERT INTO "public"."users" ("name", "age", "bio") VALUES ('Ani', '28', NULL);`);

  const del = buildDeleteSql('mysql', '', 'users', ['id', 'name'], ['5', 'Old'], []);
  assert.equal(del, "DELETE FROM `users` WHERE `id` = '5' AND `name` = 'Old' LIMIT 1;");
});

// Nama kolom persis seperti `DbSession::columns` di core
const structure = rows => parseStructureMeta({ columns: ['Kolom', 'Tipe', 'Null', 'Kunci', 'Default', 'Ekstra', 'Komentar'], rows });

test('the structure reported by the core yields the primary key', () => {
  const meta = structure([['id', 'int', 'NO', 'PRI', null, 'auto_increment', ''], ['nama', 'text', 'YES', '', "'x'", '', 'kunci']]);
  assert.deepEqual(findPrimaryKeyColumns(meta), ['id']);
  assert.deepEqual(meta[1], { name: 'nama', data_type: 'text', nullable: true, key: '', default_val: "'x'", extra: '' });
});

test('MySQL BIT columns receive numbers, not their characters', () => {
  const meta = structure([['id', 'int', 'NO', 'PRI', null, '', ''], ['aktif', 'bit(1)', 'YES', '', null, '', '']]);
  assert.equal(buildInsertSql('mysql', '', 't', { id: '7', aktif: '1' }, meta), "INSERT INTO `t` (`id`, `aktif`) VALUES ('7', 1);");
  assert.equal(buildUpdateSql('mariadb', '', 't', ['id', 'aktif'], ['7', '\x01'], { 1: '0' }, ['id'], meta), "UPDATE `t` SET `aktif` = 0 WHERE `id` = '7';");
  assert.equal(buildInsertSql('postgres', 'public', 't', { aktif: '1' }, meta), `INSERT INTO "public"."t" ("aktif") VALUES ('1');`);
});

test('dumps skip computed columns and keep identity values', () => {
  const dump = (engine, extra) => {
    const meta = structure([['id', 'int', 'NO', 'PRI', null, extra[0], ''], ['n', 'int', 'YES', '', null, '', ''], ['dua', 'int', 'YES', '', null, extra[1], '']]);
    return buildSqlDump(engine, 's', 't', { create: 'C', after: '' }, ['id', 'n', 'dua'], [["'1'", "'2'", "'4'"]], meta);
  };
  assert.match(dump('postgres', ['identity always', 'generated']), /INSERT INTO "s"\."t" \("id", "n"\) OVERRIDING SYSTEM VALUE VALUES \('1', '2'\);/);
  assert.match(dump('sqlserver', ['identity', 'computed']), /SET IDENTITY_INSERT \[s\]\.\[t\] ON;\nINSERT INTO \[s\]\.\[t\] \(\[id\], \[n\]\) VALUES .*\nSET IDENTITY_INSERT \[s\]\.\[t\] OFF;/);
  assert.match(dump('mysql', ['auto_increment', 'STORED GENERATED']), /\(`id`, `n`\) VALUES/);
  assert.match(dump('mysql', ['', 'DEFAULT_GENERATED']), /\(`id`, `n`, `dua`\) VALUES/);
});

test('a schema named main or default is kept, so another table is never hit', () => {
  assert.equal(buildUpdateSql('postgres', 'main', 't', ['id', 'n'], ['1', 'a'], { 1: 'b' }, ['id']), `UPDATE "main"."t" SET "n" = 'b' WHERE "id" = '1';`);
  assert.equal(buildDeleteSql('sqlserver', 'default', 't', ['id'], ['1'], ['id']), "DELETE FROM [default].[t] WHERE [id] = N'1';");
  assert.equal(buildDeleteSql('sqlite', 'main', 't', ['id'], ['1'], ['id']), `DELETE FROM "t" WHERE "id" IN ('1', 1);`);
});

test('a key that is not fully in the result is not used', () => {
  assert.equal(buildUpdateSql('mysql', '', 't', ['n'], ['a'], { 0: 'b' }, ['my_row_id']), "UPDATE `t` SET `n` = 'b' WHERE `n` = 'a' LIMIT 1;");
  assert.equal(buildDeleteSql('postgres', 's', 't', ['a', 'n'], ['1', 'x'], ['a', 'b']), `DELETE FROM "s"."t" WHERE "a" = '1' AND "n" = 'x';`);
});

test('SQL Server adds a column without the COLUMN keyword', () => {
  assert.equal(buildAddColumnSql('sqlserver', 'dbo', 't', 'x', 'int', true, ''), 'ALTER TABLE [dbo].[t] ADD [x] int;');
});

test('SQLite columns without a type keep numbers as numbers', () => {
  const untyped = [{ name: 'n', data_type: '' }];
  assert.equal(buildUpdateSql('sqlite', '', 't', ['n'], ['5'], { 0: '6' }, [], untyped), `UPDATE "t" SET "n" = 6 WHERE "n" IN ('5', 5);`);
  assert.equal(buildUpdateSql('sqlite', '', 't', ['n'], ['007'], { 0: '1.50' }, [], untyped), `UPDATE "t" SET "n" = '1.50' WHERE "n" = '007';`);
  assert.equal(buildUpdateSql('sqlite', '', 't', ['n'], ['5'], { 0: '6' }, [], [{ name: 'n', data_type: 'TEXT' }]), `UPDATE "t" SET "n" = '6' WHERE "n" IN ('5', 5);`);
  assert.match(buildFilterSelectSql('sqlite', '', 't', { column: 'n', op: '>', value: '100' }, 10, 0), /WHERE "n" > 100 /);
  assert.match(buildFilterSelectSql('postgres', '', 't', { column: 'n', op: '=', value: '2' }, 10, 0), /WHERE "n" = '2' /);
});

test('line endings survive a text box', () => {
  const edit = (s, a, b) => keepEol(s, s.replace(/\r\n?/g, '\n').replace(a, b));
  assert.equal(edit('a\r\nb\r\n', 'b', 'x'), 'a\r\nx\r\n');
  assert.equal(edit('a\r\nb\nc\rd', 'c', 'x\ny'), 'a\r\nb\nx\ry\rd');
  assert.equal(edit('a\r\nb\nc', '', ''), 'a\r\nb\nc');
  assert.equal(edit('a\nb', 'b', 'c'), 'a\nc');
  assert.equal(edit('a\r\nb\nc', 'a\n', ''), 'b\nc');
  assert.equal(edit('a\r\nb', '\nb', ''), 'a');
  assert.equal(edit('h\r\na\nb\nc\nd\n', 'a\nb\nc\nd', 'A\nb\nc\nD'), 'h\r\nA\nb\nc\nD\n');
  assert.equal(edit('h\r\na\nb\nc\nd\n', 'a\nb\nc\nd', 'A\nbaru\nb\nc\nD'), 'h\r\nA\nbaru\nb\nc\nD\n');
});

test('truncated binary values are recognised', () => {
  assert.ok(isBinaryCell('<blob 12 byte>') && isBinaryCell('a\uFFFD'));
  assert.ok(!isBinaryCell(null) && !isBinaryCell('\\x00ff') && !isBinaryCell('teks <blob 1 byte>'));
});

test('sqlLiteral follows the quoting rules of each engine', () => {
  assert.equal(sqlLiteral('postgres', '007'), "'007'");
  assert.equal(sqlLiteral('postgres', 'a\\'), "'a\\'");
  assert.equal(sqlLiteral('mysql', "a\\' OR 1=1 -- "), "'a\\\\'' OR 1=1 -- '");
  assert.equal(sqlLiteral('sqlserver', 'Å'), "N'Å'");
  assert.equal(sqlLiteral('mysql', null), 'NULL');
});

test('formatSql breaks clauses cleanly and tryPrettyJson formats JSON payloads', () => {
  const fmt = formatSql('select id, name from users where active = 1 and role = "admin" order by id limit 10');
  assert.match(fmt, /^SELECT id, name\nFROM users\nWHERE active = 1\n  AND role = "admin"\nORDER BY id\nLIMIT 10$/);
  assert.equal(tryPrettyJson('{"a":1}'), '{\n  "a": 1\n}');
  assert.equal(tryPrettyJson('plain text'), null);
});

test('buildCreateTableDdl renders CREATE TABLE with PRIMARY KEY', () => {
  const ddl = buildCreateTableDdl('mysql', '', 'users', [
    { name: 'id', data_type: 'bigint', nullable: false, key: 'PRI', default_val: null, extra: 'auto_increment' },
    { name: 'email', data_type: 'varchar(255)', nullable: false, key: '', default_val: null, extra: '' },
  ]);
  assert.match(ddl, /CREATE TABLE `users`/);
  assert.match(ddl, /PRIMARY KEY \(`id`\)/);
});

test('buildSqlDump, buildTableDbml, buildAddColumnSql, buildCreateIndexSql work cleanly', () => {
  const meta = [
    { name: 'id', data_type: 'bigint', nullable: false, key: 'PRI', default_val: null, extra: 'auto_increment' },
    { name: 'name', data_type: 'varchar(100)', nullable: false, key: '', default_val: null, extra: '' },
  ];
  const dump = buildSqlDump('mysql', '', 'users', { create: 'CREATE TABLE `users` (`id` bigint);', after: 'CREATE INDEX `i` ON `users` (`name`);' }, ['id', 'name'], [['1', "'O''Brien'"], [null, "''"]]);
  assert.match(dump, /CREATE TABLE `users`/);
  assert.match(dump, /INSERT INTO `users` \(`id`, `name`\) VALUES \(1, 'O''Brien'\);/);
  assert.match(dump, /VALUES \(NULL, ''\);/);
  assert.ok(dump.indexOf('CREATE INDEX') > dump.lastIndexOf('INSERT INTO'), 'indeks setelah data');

  const dbml = buildTableDbml('users', meta);
  assert.match(dbml, /Table users \{/);
  assert.match(dbml, /id bigint \[pk, not null, increment\]/);

  assert.equal(
    buildAddColumnSql('postgres', 'public', 'users', 'role', 'varchar(32)', false, "'user'"),
    `ALTER TABLE "public"."users" ADD COLUMN "role" varchar(32) NOT NULL DEFAULT 'user';`
  );
  assert.equal(
    buildCreateIndexSql('mysql', '', 'users', 'idx_users_name', ['name'], true),
    'CREATE UNIQUE INDEX `idx_users_name` ON `users` (`name`);'
  );
});

test('parseCsvOrJsonImport and detectFullTableScan handle CSV, JSON, and EXPLAIN output', () => {
  const csv = parseCsvOrJsonImport('id,name\n1,"Budi, S."\n2,NULL');
  assert.deepEqual(csv.columns, ['id', 'name']);
  assert.deepEqual(csv.rows, [['1', 'Budi, S.'], ['2', null]]);

  const json = parseCsvOrJsonImport('[{"id":1,"name":"Ani"},{"id":2,"name":null}]');
  assert.deepEqual(json.columns, ['id', 'name']);
  assert.deepEqual(json.rows, [['1', 'Ani'], ['2', null]]);

  assert.equal(detectFullTableScan(['id', 'type'], [['1', 'ALL']]), true);
  assert.equal(detectFullTableScan(['QUERY PLAN'], [['Seq Scan on users']]), true);
  assert.equal(detectFullTableScan(['id', 'type'], [['1', 'const']]), false);
});

test('parseExternalDbConnections parses DBeaver, Navicat .ncx, and TablePlus .plist', () => {
  const dbeaver = parseExternalDbConnections(JSON.stringify({
    connections: {
      c1: { name: 'Prod PG', driver: 'postgresql', configuration: { host: '10.0.0.5', port: '5432', database: 'app', user: 'admin' } },
    },
  }));
  assert.equal(dbeaver.length, 1);
  assert.equal(dbeaver[0].engine, 'postgres');
  assert.equal(dbeaver[0].host, '10.0.0.5');

  const ncx = parseExternalDbConnections('<Connections><Connection ConnectionName="MySQL Lab" ConnType="MYSQL" Host="172.16.0.10" Port="3306" UserName="root" /></Connections>');
  assert.equal(ncx.length, 1);
  assert.equal(ncx[0].label, 'MySQL Lab');
  assert.equal(ncx[0].engine, 'mysql');

  const plist = parseExternalDbConnections('<plist><array><dict><key>ConnectionName</key><string>TP Maria</string><key>Driver</key><string>MariaDB</string><key>ServerAddress</key><string>db.local</string><key>ServerPort</key><integer>3306</integer></dict></array></plist>');
  assert.equal(plist.length, 1);
  assert.equal(plist[0].engine, 'mariadb');
  assert.equal(plist[0].host, 'db.local');
});
