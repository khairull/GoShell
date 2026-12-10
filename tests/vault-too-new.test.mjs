import test from 'node:test';
import assert from 'node:assert/strict';
import { errorText, VAULT_TOO_NEW_MESSAGE } from '../src/lib/types.ts';

// Schema 4 fase A (docs/SARAN-PRIORITAS-RANCANGAN.md §3.1): pesan VaultTooNew seragam di ketiga platform.
test('vault_too_new menampilkan pesan seragam beserta skema', () => {
  const e = {
    code: 'vault_too_new',
    message: 'Vault ini memakai format lebih baru (skema 5, didukung 4). Perbarui GoShell agar data tidak hilang.',
  };
  assert.equal(errorText(e), `${VAULT_TOO_NEW_MESSAGE} (skema 5, didukung 4)`);
  assert.equal(errorText({ code: 'vault_too_new' }), VAULT_TOO_NEW_MESSAGE);
  assert.match(VAULT_TOO_NEW_MESSAGE, /perbarui aplikasi/);
});

test('galat lain tetap memakai pesan aslinya', () => {
  assert.equal(errorText({ code: 'wrong_password', message: 'Password salah' }), 'Password salah');
  assert.equal(errorText('teks'), 'teks');
  assert.equal(errorText(null), 'Operasi tidak dapat diselesaikan.');
});
