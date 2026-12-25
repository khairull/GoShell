import { test, expect } from '@playwright/test';
import { installFixture } from './fixture.mjs';

test('panel commands reach every broadcast tab exactly once', async ({ page }) => {
  await page.addInitScript(installFixture);
  await page.goto('/');
  await page.getByLabel('Master password', { exact: true }).fill('ui-fixture-password');
  await page.getByLabel('Konfirmasi password', { exact: true }).fill('ui-fixture-password');
  await page.getByRole('button', { name: 'Buat vault', exact: true }).click();
  await page.keyboard.press('Alt+0');
  for (const n of [1, 2, 3]) {
    await page.getByRole('button', { name: 'Profil baru', exact: true }).click();
    const modal = page.getByRole('dialog');
    await modal.getByLabel('Nama profil', { exact: true }).fill(`Dummy ${n}`);
    await modal.getByLabel('Alamat Telnet', { exact: true }).fill(`192.0.2.4${n}`);
    await modal.getByRole('button', { name: 'Simpan profil', exact: true }).click();
    await page.getByRole('button', { name: 'Hubungkan', exact: true }).last().click();
    await page.getByRole('dialog').getByRole('button', { name: 'Lanjutkan', exact: true }).click();
    await expect(page.locator('.statusbar')).toContainText(`${n} sesi terhubung`);
    if (n < 3) await page.keyboard.press('Alt+0');
  }
  await page.getByRole('button', { name: 'Broadcast terminal', exact: true }).click();
  await page.getByRole('button', { name: 'Aktifkan broadcast', exact: true }).click();

  // Data yang diterima tiap sesi sejak pemanggilan terakhir, diurutkan per sesi
  const received = () =>
    page.evaluate(() => {
      const f = (window as any).goshellFixture;
      const by: Record<string, string> = {};
      for (const c of f.calls.filter((c: any) => c.command === 'terminal_input'))
        by[c.args.sessionId] = (by[c.args.sessionId] ?? '') + new TextDecoder().decode(new Uint8Array(c.args.data));
      return Object.values(by);
    });
  const clear = () =>
    page.evaluate(() => {
      const f = (window as any).goshellFixture;
      f.calls.splice(0, f.calls.length, ...f.calls.filter((c: any) => c.command !== 'terminal_input'));
    });
  const expectOnce = async (text: string) => {
    await expect.poll(async () => (await received()).length).toBe(3);
    await page.waitForTimeout(200); // beri waktu bagi kiriman ganda untuk muncul
    expect(await received()).toEqual([text, text, text]);
    await clear();
  };

  await clear();
  await page.getByPlaceholder('Ketik perintah cepat', { exact: false }).fill('uptime -p');
  await page.getByRole('button', { name: 'Kirim', exact: true }).click();
  await expectOnce('uptime -p\r');

  await page.getByRole('button', { name: 'Panel cepat Riwayat Perintah', exact: true }).click();
  await page.locator('.side-item').getByRole('button', { name: 'Tempel', exact: true }).click();
  await expectOnce('uptime -p');

  await page.getByRole('button', { name: 'Panel cepat Kamus CLI', exact: true }).click();
  await page.getByRole('button', { name: 'Kirim Shortcut', exact: true }).first().click();
  await expectOnce('\x0c');

  // Ketikan langsung tetap disiarkan ke tab lain, sekali
  await page.locator('.terminal-pane:not(.hidden) .xterm-helper-textarea').first().focus();
  await page.keyboard.type('x');
  await expectOnce('x');
});
