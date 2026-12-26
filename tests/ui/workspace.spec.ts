import { test, expect } from '@playwright/test';
import { installFixture } from './fixture.mjs';

async function unlock(page: import('@playwright/test').Page) {
  await page.addInitScript(installFixture);
  await page.goto('/');
  await page.getByLabel('Master password', { exact:true }).fill('ui-fixture-password');
  await page.getByLabel('Konfirmasi password', { exact:true }).fill('ui-fixture-password');
  await page.getByRole('button', { name:'Buat vault', exact:true }).click();
  await expect(page.getByRole('heading', {name:'Hosts',exact:false})).toBeVisible();
}

test('browser preview cannot open a native vault', async ({page}) => {
  await page.goto('/');
  await expect(page.getByRole('button',{name:'Buat vault',exact:true})).toBeDisabled();
  await expect(page.getByText('Halaman browser ini tidak mengakses perangkat Anda.',{exact:false})).toBeVisible();
});

test('host management, filtering and responsive workspace layout', async ({page}) => {
  await unlock(page);
  await expect(page.locator('.host-card')).toHaveCount(5);
  await page.screenshot({path:'test-results/workspace-hosts.png',fullPage:true});
  await page.getByLabel('Cari host', {exact:true}).fill('staging');
  await expect(page.locator('.host-card')).toHaveCount(1);
  await page.getByLabel('Hapus pencarian').click();
  await page.getByRole('button',{name:'Tambahkan host',exact:true}).first().click();
  const modal=page.getByRole('dialog');
  await modal.getByLabel('Nama host',{exact:true}).fill('Lab baru');
  await modal.getByLabel('Alamat server',{exact:true}).fill('203.0.113.25');
  await modal.getByLabel('Password',{exact:true}).fill('dummy-ssh-password');
  await modal.getByRole('button',{name:'Simpan host',exact:true}).click();
  await expect(page.locator('.host-card')).toHaveCount(6);
  await expect(page.getByText('dummy-ssh-password',{exact:true})).toHaveCount(0);
  await page.setViewportSize({width:1000,height:780});
  expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth)).toBe(true);
  await page.getByRole('button',{name:'Tampilan daftar',exact:true}).click();
  await expect(page.locator('.host-grid').first()).toHaveClass(/list-view/);
});

test('fingerprint confirmation, streaming, paste review, split and lock', async ({page}) => {
  await unlock(page);
  await page.getByRole('button',{name:'Hubungkan Production API',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Verifikasi identitas server',exact:true})).toBeVisible();
  await expect(page.getByText('SHA256:ui-fixture-public-fingerprint',{exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Percayai dan hubungkan',exact:true}).click();
  await expect(page.locator('.statusbar')).toContainText('1 sesi terhubung');
  await expect(page.locator('.terminal-pane:not(.hidden) .xterm')).toBeVisible();
  const target = await page.locator('.session-tab').getAttribute('data-tab-id');
  await page.evaluate(id=>window.dispatchEvent(new CustomEvent('goshell:terminal-input',{detail:{id,text:'echo one\necho two'}})),target);
  await expect(page.getByRole('heading',{name:'Tempel ke terminal?',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Batal',exact:true}).click();
  expect(await page.evaluate(()=>window.goshellFixture.input)).toBe('');
  await page.keyboard.press('Control+t');
  await expect(page.locator('.statusbar')).toContainText('2 sesi terhubung');
  await page.getByRole('button',{name:'Aktifkan split panel',exact:true}).click();
  await expect(page.locator('.terminal-pane:not(.hidden)')).toHaveCount(2);
  await expect(page.locator('.terminal-pane-header')).toHaveCount(2);
  await page.screenshot({path:'test-results/workspace-terminal.png',fullPage:true});
  await page.getByRole('button',{name:'Kunci vault',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Selamat datang kembali',exact:true})).toBeVisible();
  await expect(page.locator('.terminal-pane')).toHaveCount(0);
});

test('keychain, snippets, SFTP and SQLite screens use real typed operations', async ({page}) => {
  await unlock(page);
  await page.getByRole('button',{name:'Keychain',exact:true}).click();
  await expect(page.getByRole('heading',{name:/Work laptop/})).toBeVisible();
  await page.getByRole('button',{name:'Tambahkan key',exact:true}).click();
  await page.getByLabel('Nama key',{exact:true}).fill('Test Ed25519');
  await page.getByRole('button',{name:'Buat Ed25519',exact:true}).click();
  await expect(page.getByRole('heading',{name:/Test Ed25519/})).toBeVisible();
  await page.getByRole('button',{name:'Snippets',exact:true}).click();
  await page.getByRole('button',{name:'Buat snippet',exact:true}).click();
  await page.getByLabel('Nama snippet',{exact:true}).fill('Disk usage');
  await page.getByLabel('Perintah',{exact:true}).fill('df -h');
  await page.getByRole('button',{name:'Simpan snippet',exact:true}).click();
  await expect(page.getByText('df -h',{exact:true})).toBeVisible();
  await page.getByRole('button',{name:'SFTP',exact:true}).click();
  await page.getByLabel('Host SFTP',{exact:true}).selectOption('fixture-api');
  await page.getByRole('button',{name:'Hubungkan',exact:true}).click();
  await expect(page.getByText('readme.txt',{exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Database',exact:true}).click();
  await page.getByRole('button',{name:'Buka SQLite',exact:true}).click();
  await expect(page.getByRole('cell',{name:'table',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Pengaturan',exact:true}).click();
  await page.getByRole('button',{name:'Terang',exact:true}).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme','light');
  await page.screenshot({path:'test-results/workspace-settings-light.png',fullPage:true});
});

declare global {
  interface Window { goshellFixture: { calls: any[]; input: string; unlocked: boolean; vaultExists: boolean; emitOutput:(id:string,text:string)=>void } }
}

test('single terminal fills the pane and focus mode resizes the PTY without sending input', async ({page}) => {
  await page.setViewportSize({width:1135,height:728});
  await unlock(page);
  const icon=await page.locator('.sidebar .nav-icon').first().boundingBox();
  expect(Math.round(icon!.width)).toBe(24);
  await page.getByRole('button',{name:'Hubungkan Production API',exact:true}).click();
  await page.getByRole('button',{name:'Percayai dan hubungkan',exact:true}).click();
  const pane=page.locator('.terminal-pane:not(.hidden)');
  await expect(pane.locator('.xterm-rows')).toContainText('Isolated terminal UI fixture');
  await expect(pane.locator('.xterm-rows')).not.toContainText('Menghubungkan sesi');
  await expect(page.locator('.terminal-pane-header')).toHaveCount(0);
  const screen=await pane.locator('.xterm-screen').boundingBox();
  const tabs=await page.locator('.terminal-tabbar').boundingBox();
  expect(screen!.y-tabs!.y-tabs!.height).toBeGreaterThanOrEqual(5);
  expect(screen!.y-tabs!.y-tabs!.height).toBeLessThanOrEqual(10);
  const initialColumns=await page.evaluate(()=>window.goshellFixture.calls.filter(c=>c.command==='terminal_open').at(-1).args.request.cols);
  await page.evaluate(()=>{
    const id=window.goshellFixture.calls.filter(c=>c.command==='terminal_open').at(-1).args.request.requestId;
    window.goshellFixture.emitOutput(id,'\x1b[2J\x1b[HWelcome to Ubuntu (isolated UI fixture)\r\n\r\n * Documentation: https://example.org\r\n\r\n System information (dummy data)\r\n\r\n  System load:  0.49          Processes:          123\r\n  Memory usage: 13%          IPv4:                192.0.2.10\r\n\r\nThis screen tests terminal appearance without a production connection.\r\n\r\n\x1b[1;32muser@fixture\x1b[0m:\x1b[1;34m~\x1b[0m$ ');
  });
  await expect(pane.locator('.xterm-rows')).toContainText('Welcome to Ubuntu');
  await page.screenshot({path:'test-results/terminal-normal-0.4.0.png'});
  await page.getByRole('button',{name:'Mode fokus terminal',exact:true}).click();
  await expect(page.locator('.sidebar')).not.toBeVisible();
  await expect.poll(()=>page.evaluate(()=>window.goshellFixture.calls.filter(c=>c.command==='terminal_resize').at(-1)?.args.cols??0)).toBeGreaterThan(initialColumns);
  const wide=await pane.locator('.xterm-screen').boundingBox();
  expect(wide!.width).toBeGreaterThan(1090);
  await page.screenshot({path:'test-results/terminal-focus-0.4.0.png'});
  await page.keyboard.press('Control+Shift+Enter');
  await expect(page.locator('.sidebar')).toBeVisible();
  expect(await page.evaluate(()=>window.goshellFixture.input)).toBe('');
  await page.getByRole('button',{name:'Pengaturan',exact:true}).click();
  await page.getByRole('button',{name:'Terang',exact:true}).click();
  await page.getByLabel('Tema terminal bawaan',{exact:true}).selectOption('light');
  await page.getByRole('tab',{name:'Production API',exact:true}).click();
  await expect(pane).toHaveCSS('background-color','rgb(244, 246, 249)');
  await expect(pane.locator('.xterm-rows')).toHaveCSS('color','rgb(27, 31, 36)');
});

test('reference navigation preserves sessions and wires forwarding and database actions', async ({page}) => {
  await unlock(page);
  await page.keyboard.press('Control+t');
  await expect(page.locator('.statusbar')).toContainText('1 sesi terhubung');
  await page.getByRole('button',{name:'Port Forwarding',exact:true}).click();
  await expect(page.getByRole('tab',{name:/Shell Sistem/})).toBeVisible();
  await page.getByRole('button',{name:'Aturan Baru',exact:true}).click();
  const rule=page.getByRole('dialog');
  await rule.getByLabel('Nama',{exact:true}).fill('Dummy web tunnel');
  await rule.getByRole('combobox',{name:'Host SSH',exact:true}).selectOption('fixture-api');
  await rule.getByRole('button',{name:'Simpan aturan',exact:true}).click();
  await page.getByRole('button',{name:'Start',exact:true}).click();
  await expect(page.getByRole('button',{name:'Stop',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Stop',exact:true}).click();
  await page.getByRole('button',{name:'Database',exact:true}).click();
  await page.getByRole('button',{name:'Koneksi Baru',exact:true}).first().click();
  const editor=page.getByRole('dialog');
  await editor.getByLabel('Nama koneksi',{exact:true}).fill('Dummy database');
  await editor.getByLabel('Gunakan TLS',{exact:true}).check();
  await expect(editor.getByLabel('Verifikasi sertifikat dan nama server',{exact:true})).toBeChecked();
  await editor.getByRole('button',{name:'Simpan koneksi',exact:true}).click();
  await page.getByRole('button',{name:'Buka Workspace',exact:true}).click();
  await page.getByRole('row').filter({hasText:'hosts'}).getByRole('button',{name:'Jelajah',exact:true}).click();
  await expect(page.getByRole('cell',{name:'fixture',exact:true})).toBeVisible();
  await page.getByRole('tab',{name:/Shell Sistem/}).click();
  await expect(page.locator('.terminal-pane:not(.hidden) .xterm')).toBeVisible();
  await page.locator('.account-link').click();
  await expect(page.getByRole('heading',{name:'Tanpa akun',exact:true})).toBeVisible();
});
