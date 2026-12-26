import { test, expect, type Page } from '@playwright/test';
import { installFixture } from './fixture.mjs';

async function enter(page: Page) {
  await page.getByLabel('Master password', { exact: true }).fill('dummy-ui-password');
  await page.getByRole('button', { name: 'Buka vault', exact: true }).click();
}
async function unlock(page: Page) {
  await page.addInitScript(installFixture);
  await page.goto('/');
  await page.getByLabel('Master password', { exact: true }).fill('dummy-ui-password');
  await page.getByLabel('Konfirmasi password', { exact: true }).fill('dummy-ui-password');
  await page.getByRole('button', { name: 'Buat vault', exact: true }).click();
  await expect(page.locator('.host-card')).toHaveCount(5);
}
const editHomelab = (page: Page) => page.locator('.host-card').filter({ hasText: 'Homelab' }).locator('.host-title-button').click();
const calls = (page: Page, command: string) =>
  page.evaluate(c => window.goshellFixture.calls.filter(x => x.command === c), command);
const set = (page: Page, values: object) => page.evaluate(v => void Object.assign(window.goshellFixture, v), values);
const lock = (page: Page) => page.keyboard.press('Control+Shift+L');

test('an open host editor keeps newer changes from another device', async ({ page }) => {
  await unlock(page);
  await editHomelab(page);
  const editor = page.getByRole('dialog');
  await editor.getByLabel('Nama host', { exact: true }).fill('Homelab baru');
  await page.evaluate(() =>
    (window as any).__TAURI_INTERNALS__.invoke('fixture_change_host', { id: 'fixture-lab', change: { port: 2200, group: 'Rumah' } })
  );
  await editor.getByRole('button', { name: 'Simpan host', exact: true }).click();
  await expect.poll(async () => (await calls(page, 'host_save')).length).toBe(1);
  const { draft } = (await calls(page, 'host_save'))[0].args;
  expect(draft).toMatchObject({ id: 'fixture-lab', label: 'Homelab baru', port: 2200, group: 'Rumah' });
  expect(draft.password ?? null).toBeNull();
});

test('host edits survive a vault lock without the password', async ({ page }) => {
  await unlock(page);
  await editHomelab(page);
  await page.getByRole('dialog').getByLabel('Nama host', { exact: true }).fill('Belum disimpan');
  await lock(page);
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await enter(page);
  await expect(page.getByRole('dialog').getByLabel('Nama host', { exact: true })).toHaveValue('Belum disimpan');
});

test('text file edits survive a vault lock and never overwrite a newer server file silently', async ({ page }) => {
  await unlock(page);
  const open = async () => {
    await page.getByRole('button', { name: 'SFTP', exact: true }).click();
    await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
    await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
    await expect(page.getByText('readme.txt', { exact: true })).toBeVisible();
  };
  await open();
  await page.locator('.file-row').filter({ hasText: 'readme.txt' }).click();
  await page.getByRole('button', { name: 'Edit Teks', exact: true }).click();
  await page.locator('.sftp-editor-area').fill('suntingan saya');
  await lock(page);
  await expect(page.locator('.sftp-editor-area')).toHaveCount(0);
  await set(page, { fileText: 'diubah orang lain' });
  await enter(page);
  // Editor menutupi tombol sambung: hanya boleh dilanjutkan setelah tersambung ke host asalnya
  await expect(page.getByRole('button', { name: 'Lanjutkan', exact: true })).toBeDisabled();
  await open();
  await page.getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect(page.locator('.sftp-editor-area')).toHaveValue('suntingan saya');
  const save = page.getByRole('button', { name: /^Simpan/ }).last();
  await save.click();
  await expect(page.getByText('Berkas di server sudah berubah', { exact: true })).toBeVisible();
  expect(await calls(page, 'sftp_write_text')).toHaveLength(0);
  await page.getByRole('dialog').last().getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect.poll(async () => (await calls(page, 'sftp_write_text')).length).toBe(1);
});

test('a second interrupted file edit does not replace the first one', async ({ page }) => {
  await unlock(page);
  for (const [name, text] of [['readme.txt', 'suntingan satu'], ['catatan.txt', 'suntingan dua']]) {
    await page.getByRole('button', { name: 'SFTP', exact: true }).click();
    await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
    await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
    await page.locator('.file-row').filter({ hasText: name }).click();
    await page.getByRole('button', { name: 'Edit Teks', exact: true }).click();
    await page.locator('.sftp-editor-area').fill(text);
    await lock(page);
    await expect(page.locator('.sftp-editor-area')).toHaveCount(0);
    await enter(page);
  }
  const kept = page.locator('.notice').filter({ hasText: 'Suntingan belum disimpan' });
  await expect(kept).toHaveCount(2);
  await page.getByRole('button', { name: 'SFTP', exact: true }).click();
  await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
  await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
  await kept.filter({ hasText: 'readme.txt' }).getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect(page.locator('.sftp-editor-area')).toHaveValue('suntingan satu');
});

test('table edits are saved in one batch and never into another database', async ({ page }) => {
  await unlock(page);
  await page.getByRole('button', { name: 'Database', exact: true }).click();
  await page.getByRole('button', { name: 'Koneksi Baru', exact: true }).first().click();
  await page.getByRole('dialog').getByLabel('Nama koneksi', { exact: true }).fill('Dummy database');
  await page.getByRole('button', { name: 'Simpan koneksi', exact: true }).click();
  await page.getByRole('button', { name: 'Buka Workspace', exact: true }).click();
  await page.getByRole('row').filter({ hasText: 'hosts' }).getByRole('button', { name: 'Jelajah', exact: true }).click();
  await page.getByRole('cell', { name: 'fixture', exact: true }).dblclick();
  await page.locator('.inline-cell-editor input').fill("O'Neil");
  await page.keyboard.press('Enter');
  const save = page.getByRole('button', { name: 'Simpan (Commit)', exact: true });
  const confirm = () => page.getByRole('dialog').getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await set(page, { useDatabaseFails: true });
  await save.click();
  await confirm();
  await expect(page.getByText('database tidak ditemukan')).toBeVisible();
  expect(await calls(page, 'db_run_atomic')).toHaveLength(0);
  await set(page, { useDatabaseFails: false });
  await save.click();
  await confirm();
  await expect.poll(async () => (await calls(page, 'db_run_atomic')).length).toBe(1);
  const { args } = (await calls(page, 'db_run_atomic'))[0];
  expect(args.oneRow).toBe(true);
  expect(args.statements).toHaveLength(1);
  expect(args.statements[0]).toMatch(/SET `name` = 'O''Neil' WHERE `id` = '1';$/);
});

test('line breaks in a cell survive editing and a dump uses the filter of the rows on screen', async ({ page }) => {
  await unlock(page);
  await set(page, { cellText: 'satu\r\ndua\ntiga' });
  await page.getByRole('button', { name: 'Database', exact: true }).click();
  await page.getByRole('button', { name: 'Koneksi Baru', exact: true }).first().click();
  await page.getByRole('dialog').getByLabel('Nama koneksi', { exact: true }).fill('Dummy database');
  await page.getByRole('button', { name: 'Simpan koneksi', exact: true }).click();
  await page.getByRole('button', { name: 'Buka Workspace', exact: true }).click();
  await page.getByRole('row').filter({ hasText: 'hosts' }).getByRole('button', { name: 'Jelajah', exact: true }).click();
  await page.getByRole('cell', { name: /satu/ }).dblclick();
  const box = page.locator('.inline-cell-editor textarea');
  await box.fill('satu\ndua!\ntiga');
  await page.keyboard.press('End');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.type('empat');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Simpan (Commit)', exact: true }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect.poll(async () => (await calls(page, 'db_run_atomic')).length).toBe(1);
  expect((await calls(page, 'db_run_atomic'))[0].args.statements[0]).toContain("'satu\r\ndua!\ntiga\nempat'");

  // Isian filter yang belum diterapkan tidak ikut menyaring dump
  await page.getByPlaceholder(/nilai/i).first().fill('belum');
  await page.getByRole('button', { name: /Dump/ }).first().click();
  await expect.poll(async () => (await calls(page, 'db_run_literals')).length).toBe(1);
  expect((await calls(page, 'db_run_literals'))[0].args.sql).not.toContain('WHERE');
});

test('saving a CRLF file keeps its line endings', async ({ page }) => {
  await unlock(page);
  await set(page, { fileText: 'satu\r\ndua\r\n' });
  await page.getByRole('button', { name: 'SFTP', exact: true }).click();
  await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
  await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
  await page.locator('.file-row').filter({ hasText: 'readme.txt' }).click();
  await page.getByRole('button', { name: 'Edit Teks', exact: true }).click();
  await page.locator('.sftp-editor-area').fill('satu\ndua!\n');
  await page.keyboard.press('Control+s');
  await expect.poll(() => page.evaluate(() => (window.goshellFixture as any).fileText)).toBe('satu\r\ndua!\r\n');
  await expect(page.getByRole('dialog')).not.toContainText('Belum disimpan');
});

test('rows of a closed or unreadable table are never edited under another table name', async ({ page }) => {
  await unlock(page);
  await set(page, { tables: ['hosts', 'users'].map(name => ({ schema: 'public', name, is_view: false })) });
  await page.getByRole('button', { name: 'Database', exact: true }).click();
  await page.getByRole('button', { name: 'Koneksi Baru', exact: true }).first().click();
  await page.getByRole('dialog').getByLabel('Nama koneksi', { exact: true }).fill('Dummy database');
  await page.getByRole('button', { name: 'Simpan koneksi', exact: true }).click();
  await page.getByRole('button', { name: 'Buka Workspace', exact: true }).click();
  const tree = (name: string) => page.locator('.db-table-item').filter({ hasText: name });
  const cell = (name: string) => page.getByRole('cell', { name, exact: true });
  await tree('hosts').click();
  await expect(cell('isi hosts')).toBeVisible();
  await tree('users').click();
  await cell('isi users').dblclick();
  await page.locator('.inline-cell-editor input').fill('baru');
  await page.keyboard.press('Enter');
  const answer = (name: string) => page.getByRole('dialog').getByRole('button', { name, exact: true }).click();
  const close = page.getByRole('button', { name: 'Tutup tab users', exact: true });
  await close.click();
  await answer('Batal');
  await expect(page.getByRole('button', { name: 'Simpan (Commit)', exact: true })).toBeVisible();
  await close.click();
  await answer('Lanjutkan');
  await expect(cell('isi hosts')).toBeVisible();
  await expect(cell('isi users')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Simpan (Commit)', exact: true })).toHaveCount(0);
  await set(page, { previewFails: true });
  await tree('users').click();
  await expect(page.getByText('tabel tidak terbaca')).toBeVisible();
  await expect(cell('isi hosts')).toHaveCount(0);
  expect(await calls(page, 'db_run_atomic')).toHaveLength(0);
});

test('a restored API request is really saved to its collection', async ({ page }) => {
  await unlock(page);
  const request = (Id: string, Collection: string) => ({ Id, Name: `Request ${Id}`, Collection, Method: 'GET', Url: `https://${Id}.example.test` });
  await set(page, { apiStore: JSON.stringify({ Requests: [request('satu', 'Pertama'), request('dua', 'Kedua')], Environments: [], ActiveEnvId: null, History: [] }) });
  const open = () => page.getByRole('button', { name: 'API Client', exact: true }).click();
  await open();
  await page.getByText('Request dua', { exact: true }).click();
  const field = page.getByPlaceholder(/https?:\/\//).first();
  await expect(field).toHaveValue('https://dua.example.test');
  await field.fill('https://baru.example.test');
  await page.getByRole('button', { name: 'Snippets', exact: true }).click();
  await open();
  await expect(field).toHaveValue('https://baru.example.test');
  await page.getByRole('button', { name: /^Simpan/ }).first().click();
  await expect(page.getByText('disimpan ke Vault', { exact: false })).toBeVisible();
  const saved = JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests;
  expect(saved.map((r: any) => [r.Id, r.Collection, r.Url])).toEqual([
    ['satu', 'Pertama', 'https://satu.example.test'],
    ['dua', 'Kedua', 'https://baru.example.test'],
  ]);
});

test('saving an API request keeps newer changes from another device', async ({ page }) => {
  await unlock(page);
  const store = (extra: object) => ({ apiStore: JSON.stringify({ Requests: [{ Id: 'satu', Name: 'Request satu', Collection: 'Umum', Method: 'GET', Url: 'https://satu.example.test', ...extra }], Environments: [], ActiveEnvId: null, History: [] }) });
  await set(page, store({}));
  await page.getByRole('button', { name: 'API Client', exact: true }).click();
  await page.getByText('Request satu', { exact: true }).click();
  await page.getByLabel('Nama request', { exact: true }).fill('Nama dari sini');
  await set(page, store({ Url: 'https://sana.example.test', Assertions: [{ Kind: 'status' }] }));
  await page.getByRole('button', { name: /^Simpan/ }).first().click();
  await expect(page.getByText('disimpan ke Vault', { exact: false })).toBeVisible();
  const [saved] = JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests;
  expect(saved).toMatchObject({ Name: 'Nama dari sini', Url: 'https://sana.example.test', Assertions: [{ Kind: 'status' }] });
  await expect(page.getByPlaceholder(/https?:\/\//).first()).toHaveValue('https://sana.example.test');
});

test('API Client data that could not be saved is kept and saved later', async ({ page }) => {
  await unlock(page);
  const req = (Id: string) => ({ Id, Name: `Request ${Id}`, Collection: 'Umum', Method: 'GET', Url: `https://${Id}.example.test` });
  const store = (...ids: string[]) => ({ apiStore: JSON.stringify({ Requests: ids.map(req), Environments: [], ActiveEnvId: null, History: [] }) });
  const names = () => page.evaluate(() => { const s = JSON.parse((window.goshellFixture as any).apiStore); return [s.Requests.map((r: any) => r.Id), s.Environments.length]; });
  await set(page, { ...store('satu'), apiSaveFails: true });
  await page.getByRole('button', { name: 'API Client', exact: true }).click();
  await page.getByRole('button', { name: /^Env/ }).first().click();
  await page.getByRole('button', { name: 'Environment Baru', exact: true }).click();
  await expect(page.getByText('penyimpanan penuh')).toBeVisible();
  await page.getByRole('button', { name: 'Snippets', exact: true }).click();
  await set(page, { ...store('satu', 'dua'), apiSaveFails: false });
  await page.getByRole('button', { name: 'API Client', exact: true }).click();
  await expect.poll(names).toEqual([['satu', 'dua'], 1]);
});

test('saving an API request follows it to a renamed collection', async ({ page }) => {
  await unlock(page);
  const store = (Collection: string) => ({ apiStore: JSON.stringify({ Requests: [{ Id: 'satu', Name: 'Request satu', Collection, Method: 'GET', Url: 'https://satu.example.test' }], Environments: [], ActiveEnvId: null, History: [] }) });
  await set(page, store('Lama'));
  await page.getByRole('button', { name: 'API Client', exact: true }).click();
  await page.getByText('Request satu', { exact: true }).click();
  await page.getByLabel('Nama request', { exact: true }).fill('Nama dari sini');
  await set(page, store('Baru'));
  const save = page.getByRole('button', { name: /^Simpan/ }).first();
  await save.click();
  await expect(page.getByText('disimpan ke Vault', { exact: false })).toBeVisible();
  const saved = JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests;
  expect(saved.map((r: any) => [r.Id, r.Collection, r.Name])).toEqual([['satu', 'Baru', 'Nama dari sini']]);
  // Disimpan ke koleksi baru: salinan ber-id lain, yang asli tidak berubah
  await page.getByRole('button', { name: 'Koleksi Baru', exact: true }).click();
  await page.getByLabel('Nama request', { exact: true }).fill('Salinan');
  await save.click();
  await expect.poll(async () => JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests.length).toBe(2);
  const both = JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests;
  expect(both.map((r: any) => r.Name).sort()).toEqual(['Nama dari sini', 'Salinan']);
  expect(new Set(both.map((r: any) => r.Id)).size).toBe(2);
});

test('an edit survives closing the editor after the connection died', async ({ page }) => {
  await unlock(page);
  await page.getByRole('button', { name: 'SFTP', exact: true }).click();
  await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
  await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
  await page.locator('.file-row').filter({ hasText: 'readme.txt' }).click();
  await page.getByRole('button', { name: 'Edit Teks', exact: true }).click();
  const area = page.locator('.sftp-editor-area');
  await area.fill('sepuluh menit kerja');
  await set(page, { sftpDead: true });
  await page.keyboard.press('Control+s');
  await page.getByRole('dialog').filter({ hasText: 'tidak bisa dibaca' }).getByRole('button', { name: 'Batal', exact: true }).click();
  await page.getByRole('button', { name: 'Tutup', exact: true }).last().click();
  await expect(page.locator('.notice').filter({ hasText: 'Suntingan belum disimpan' })).toBeVisible();
  await set(page, { sftpDead: false });
  await page.getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect(area).toHaveValue('sepuluh menit kerja');
});

test('a server to server transfer stays visible and can be cancelled', async ({ page }) => {
  await unlock(page);
  await page.getByRole('button', { name: 'SFTP', exact: true }).click();
  await page.getByLabel('Host SFTP', { exact: true }).selectOption('fixture-api');
  await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
  await page.getByLabel('Sumber panel kiri SFTP', { exact: true }).selectOption({ index: 1 });
  await page.locator('.local-panel').getByText('readme.txt', { exact: true }).click();
  await page.getByRole('button', { name: /Kirim ke Kanan/ }).click();
  await page.waitForTimeout(1700); // lebih dari dua kali penyegaran antrean
  await expect(page.locator('.transfer-row').filter({ hasText: 'Kiri → Kanan' })).toContainText('Berjalan');
  await expect(page.getByRole('button', { name: 'Ganti koneksi', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'Batalkan transfer antar server', exact: true }).click();
  await expect(page.locator('.transfer-row').filter({ hasText: 'Kiri → Kanan' })).toContainText('Dibatalkan');
  await expect(page.getByRole('button', { name: 'Ganti koneksi', exact: true })).toBeEnabled();
});

test('saving a request whose id exists twice changes the opened copy', async ({ page }) => {
  await unlock(page);
  const req = (Collection: string) => ({ Id: 'kembar', Name: `Di ${Collection}`, Collection, Method: 'GET', Url: 'https://a.example.test' });
  await set(page, { apiStore: JSON.stringify({ Requests: [req('A'), req('B')], Environments: [], ActiveEnvId: null, History: [] }) });
  await page.getByRole('button', { name: 'API Client', exact: true }).click();
  await page.getByText('Di B', { exact: true }).click();
  await page.getByLabel('Nama request', { exact: true }).fill('B baru');
  await page.getByRole('button', { name: /^Simpan/ }).first().click();
  await expect.poll(async () => JSON.parse(await page.evaluate(() => (window.goshellFixture as any).apiStore)).Requests.map((r: any) => r.Name)).toEqual(['Di A', 'B baru']);
});

test('a query cancelled while waiting for its turn never runs', async ({ page }) => {
  await unlock(page);
  await set(page, { databases: ['app', 'lain'], slowDatabase: 'lain' });
  await page.getByRole('button', { name: 'Database', exact: true }).click();
  await page.getByRole('button', { name: 'Koneksi Baru', exact: true }).first().click();
  await page.getByRole('dialog').getByLabel('Nama koneksi', { exact: true }).fill('Dummy database');
  await page.getByRole('button', { name: 'Simpan koneksi', exact: true }).click();
  await page.getByRole('button', { name: 'Buka Workspace', exact: true }).click();
  await page.locator('.db-table-item').first().click();
  await expect(page.getByRole('cell', { name: 'fixture', exact: true })).toBeVisible();
  await page.getByTitle('Buka editor SQL', { exact: true }).click();
  await page.getByRole('button', { name: 'Buka/tutup lain', exact: true }).click();
  await page.locator('textarea').first().fill('SELECT 9');
  await page.getByRole('button', { name: 'Jalankan query', exact: true }).click();
  await page.getByRole('button', { name: 'Batal Kueri', exact: true }).click();
  await page.evaluate(() => (window.goshellFixture as any).releaseTables());
  await expect(page.getByText('Kueri dibatalkan')).toBeVisible();
  expect(await calls(page, 'db_run')).toHaveLength(0);
});

test('a cloud copy left on the old master password stays visible until it is synced', async ({ page }) => {
  await unlock(page);
  await set(page, { cloudConnected: true, cloudFailure: true, passwordResult: { localChanged: false, notPushed: ['Google Drive'], helloFailed: false } });
  await page.getByRole('button', { name: 'Pengaturan', exact: true }).click();
  await page.getByRole('button', { name: 'Ganti password', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.locator('input').nth(0).fill('dummy-ui-password');
  await dialog.locator('input').nth(1).fill('password-baru-uji');
  await dialog.locator('input').nth(2).fill('password-baru-uji');
  await dialog.getByRole('button', { name: 'Ganti password', exact: true }).click();
  const notice = page.getByRole('alert').filter({ hasText: 'masih memakai password lama' });
  await expect(notice).toContainText('Google Drive');
  await expect.poll(async () => (await calls(page, 'cloud_sync')).length).toBeGreaterThan(0);
  await expect(notice).toBeVisible();
  await set(page, { cloudFailure: false });
  await notice.getByRole('button', { name: 'Coba sekarang', exact: true }).click();
  await expect(notice).toHaveCount(0);
});

test('only the team owner can invite members', async ({ page }) => {
  await unlock(page);
  const team = { id: 't1', name: 'Tim Uji', server: 'https://cloud.example.test', masterLogin: 'ketua', masterDisplay: 'Ketua', epoch: 1, memberCount: 2, pendingProposals: 0 };
  for (const [role, count] of [['admin', 0], ['master', 1]] as const) {
    await set(page, { cloudConnected: true, teams: [{ ...team, role }] });
    await page.getByRole('button', { name: 'Hosts', exact: false }).first().click();
    await page.getByRole('button', { name: 'Team', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Tambah Aset', exact: true })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Undang', exact: true })).toHaveCount(count);
  }
});
