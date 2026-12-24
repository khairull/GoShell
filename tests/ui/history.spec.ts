import { test, expect } from '@playwright/test';
import { installFixture } from './fixture.mjs';

test('typed passwords never reach the command history panel', async ({ page }) => {
  await page.addInitScript(installFixture);
  await page.goto('/');
  await page.getByLabel('Master password', { exact: true }).fill('ui-fixture-password');
  await page.getByLabel('Konfirmasi password', { exact: true }).fill('ui-fixture-password');
  await page.getByRole('button', { name: 'Buat vault', exact: true }).click();
  await page.keyboard.press('Alt+0');
  await page.getByRole('button', { name: 'Profil baru', exact: true }).click();
  const modal = page.getByRole('dialog');
  await modal.getByLabel('Nama profil', { exact: true }).fill('Dummy');
  await modal.getByLabel('Alamat Telnet', { exact: true }).fill('192.0.2.40');
  await modal.getByRole('button', { name: 'Simpan profil', exact: true }).click();
  await page.getByRole('button', { name: 'Hubungkan', exact: true }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Lanjutkan', exact: true }).click();
  await expect(page.locator('.statusbar')).toContainText('1 sesi terhubung');

  const rows = page.locator('.terminal-pane:not(.hidden) .xterm-rows');
  const output = async (text: string, visible: string) => {
    await page.evaluate(t => {
      const f = (window as any).goshellFixture;
      const id = f.calls.filter((c: any) => c.command === 'terminal_open').at(-1).args.request.requestId;
      f.emitOutput(id, t);
    }, text);
    await expect(rows).toContainText(visible);
  };
  const type = async (text: string) => {
    await page.locator('.terminal-pane:not(.hidden) .xterm-helper-textarea').focus();
    await page.keyboard.type(text);
    await page.keyboard.press('Enter');
  };

  await output('\r\nuser@host:~$ ', 'user@host');
  await type('sudo whoami');
  await page.evaluate(() => ((window as any).goshellFixture.noEcho = true));
  await output('\r\n[sudo] password for user: ', 'password for user');
  await type('Rahasia-Uji-1');
  await output('\r\nroot\r\nuser@host:~$ ', 'root');
  await page.evaluate(() => ((window as any).goshellFixture.noEcho = false));
  await type('uptime -p');

  // Tombol panah di tengah kode yang digemakan server
  await output('\r\nPasscode or option (1-3): ', 'Passcode or option');
  await page.keyboard.type('123');
  await page.keyboard.press('ArrowLeft');
  await type('456789');
  await output('\r\nselesai\r\nuser@host:~$ ', 'selesai');
  await type('df -h');

  await page.getByRole('button', { name: 'Panel cepat Riwayat Perintah', exact: true }).click();
  await expect(page.getByText('uptime -p', { exact: true })).toBeVisible();
  await expect(page.getByText('sudo whoami', { exact: true })).toBeVisible();
  await expect(page.getByText('df -h', { exact: true })).toBeVisible();
  await expect(page.locator('.side-code')).toHaveCount(3);
  await expect(page.getByText('Rahasia-Uji-1')).toHaveCount(0);
});
