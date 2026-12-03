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
} from '../src/lib/dbStudio.ts';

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
