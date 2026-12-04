import test from 'node:test';
import assert from 'node:assert/strict';
import {
  quoteIdent,
  buildFilterSelectSql,
  buildUpdateSql,
  buildInsertSql,
  buildDeleteSql,
  formatSql,
  tryPrettyJson,
  buildCreateTableDdl,
  buildSqlDump,
  buildTableDbml,
  buildAddColumnSql,
  buildCreateIndexSql,
  parseCsvOrJsonImport,
  detectFullTableScan,
} from '../src/lib/dbStudio.ts';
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
  assert.equal(upd, "UPDATE `users` SET `name` = 'O''Neil' WHERE `id` = 5;");

  const ins = buildInsertSql('postgres', 'public', 'users', { name: 'Ani', age: '28', bio: 'NULL' });
  assert.equal(ins, `INSERT INTO "public"."users" ("name", "age", "bio") VALUES ('Ani', 28, NULL);`);

  const del = buildDeleteSql('mysql', '', 'users', ['id', 'name'], ['5', 'Old'], []);
  assert.equal(del, "DELETE FROM `users` WHERE `id` = 5 AND `name` = 'Old' LIMIT 1;");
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
  const dump = buildSqlDump('mysql', '', 'users', meta, ['id', 'name'], [['1', "O'Brien"]]);
  assert.match(dump, /CREATE TABLE `users`/);
  assert.match(dump, /INSERT INTO `users` \(`id`, `name`\) VALUES \(1, 'O''Brien'\);/);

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
