import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = path => readFileSync(new URL(`../src-tauri/${path}`, import.meta.url), 'utf8');

// Perintah tanpa izin ditolak Tauri hanya di aplikasi asli; tes UI memakai invoke tiruan dan tidak melihatnya.
test('every desktop command is allowed for the main window', () => {
  const handlers = read('src/main.rs').match(/generate_handler!\[([\s\S]*?)\]\)/)[1].replace(/\/\/.*|#\[[^\]]*\]/g, '');
  const commands = handlers.split(',').map(x => x.trim().split('::').pop()).filter(Boolean);
  const allowed = new Set(read('permissions/desktop-api.toml').match(/commands\.allow\s*=\s*\[([\s\S]*?)\]/)[1].match(/[a-z0-9_]+/g));
  assert.ok(commands.length > 100, `${commands.length} commands`);
  assert.deepEqual(commands.filter(c => !allowed.has(c)), []);
});
