import { test, expect } from '@playwright/test';
import { installFixture } from './fixture.mjs';

// AGEN-AI: halaman Agen AI, tab agen, tab server yang dibuka agen, kartu persetujuan, dan kill switch.
async function unlock(page: import('@playwright/test').Page) {
  await page.addInitScript(installFixture);
  await page.goto('/');
  await page.getByLabel('Master password', { exact: true }).fill('dummy-ui-password');
  await page.getByLabel('Konfirmasi password', { exact: true }).fill('dummy-ui-password');
  await page.getByRole('button', { name: 'Buat vault', exact: true }).click();
  await expect(page.locator('.host-card')).toHaveCount(5);
}
const calls = (page: import('@playwright/test').Page, command: string) =>
  page.evaluate(c => window.goshellFixture.calls.filter(x => x.command === c), command);
const emit = (page: import('@playwright/test').Page, event: string, payload: unknown) =>
  page.evaluate(([e, p]) => (window.goshellFixture as any).emitEvent(e, p), [event, payload] as const);

test('Agen AI: katalog, tab agen, tab server berdampingan, persetujuan, ambil alih, dan hentikan', async ({ page }) => {
  await unlock(page);
  await page.evaluate(() => {
    (window.goshellFixture as any).auditExtra = [
      { seq: 2, ts: Date.now() - 60_000, device: 'fixture', kind: 'ai.exec', target: 'Production API', detail: 'claude · uptime · exit 0 · output 0123456789abcdef', ok: true },
    ];
  });
  await page.getByRole('button', { name: 'Agen AI', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Agen AI', exact: true })).toBeVisible();
  await expect(page.getByText('Belum terpasang', { exact: true })).toHaveCount(2);
  await expect(page.getByText('npm install -g @openai/codex', { exact: false })).toBeVisible();
  await expect(page.getByText('dijalankan', { exact: true })).toBeVisible();
  await expect(page.getByText('claude · uptime · exit 0', { exact: true })).toBeVisible();
  const open = page.getByRole('button', { name: 'Buka tab', exact: true });
  await expect(open).toHaveCount(3);
  await expect(open.nth(1)).toBeDisabled();
  await open.first().click();

  // Tab agen: jenis agent:claude dengan ID sesi tetap = ID tab
  await expect.poll(async () => (await calls(page, 'terminal_open')).length).toBe(1);
  const agentReq = (await calls(page, 'terminal_open'))[0].args.request;
  expect(agentReq.kind).toBe('agent:claude');
  const agentTab = await page.locator('.session-tab.active').getAttribute('data-tab-id');
  expect(agentReq.requestId).toBe(agentTab);
  await page.evaluate(id => {
    (window.goshellFixture as any).agentViews = [{ tokenHint: 'abcd', agent: 'claude', label: 'Claude Code', agentTab: id, tabs: [] }];
  }, agentTab);
  await emit(page, 'agent-changed', null);
  await expect(page.locator(`.session-tab[data-tab-id="${agentTab}"] svg.lucide-bot`)).toHaveCount(1);

  // Agen membuka tab server: ID sesi dari hub, diletakkan di kiri tab agen, split aktif, tab agen tetap aktif
  const sid = '11111111-2222-4333-8444-555555555555';
  const hostId = await page.evaluate(async () => {
    const hosts = await (window as any).__TAURI_INTERNALS__.invoke('hosts_list');
    return hosts.find((h: any) => h.label === 'Production API').id;
  });
  await emit(page, 'agent-open-tab', { hostId, sessionId: sid, beside: agentTab });
  await expect.poll(async () => (await calls(page, 'terminal_open')).length).toBe(2);
  // Fingerprint fixture belum dipercaya: konfirmasi dulu, lalu ID sesi tetap dipakai pada percobaan itu
  await page.getByRole('button', { name: 'Percayai dan hubungkan', exact: true }).click();
  await expect.poll(async () => (await calls(page, 'terminal_open')).length).toBe(3);
  const serverReqs = (await calls(page, 'terminal_open')).filter(c => c.args.request.kind === 'ssh');
  expect(serverReqs.map(c => c.args.request.requestId)).toEqual([sid, sid]);
  const order = await page.locator('.session-tab').evaluateAll(els => els.map(e => e.getAttribute('data-tab-id')));
  expect(order).toEqual([sid, agentTab]);
  await expect(page.locator('.session-tab.active')).toHaveAttribute('data-tab-id', agentTab!);
  await expect(page.getByRole('button', { name: 'Aktifkan split panel', exact: true })).toHaveClass(/active/);

  // Kartu persetujuan: perintah bisa diedit, Jalankan mengirim perintah hasil edit
  await emit(page, 'agent-approval', {
    id: 'ap-1', agent: 'claude', agentLabel: 'Claude Code', server: 'Production API', command: 'rm -rf /var/www/cache',
    reason: 'bersihkan cache', class: 'dangerous', classLabel: 'berbahaya', warning: 'Menghapus berkas secara rekursif',
  });
  const card = page.getByRole('dialog');
  await expect(card.getByText('Claude Code meminta izin menjalankan perintah', { exact: true })).toBeVisible();
  await expect(card.getByText('BERBAHAYA', { exact: true })).toBeVisible();
  await expect(card.getByText('Menghapus berkas secara rekursif', { exact: false })).toBeVisible();
  await expect(card.getByLabel('Tutup dialog')).toHaveCount(0);
  const box = card.getByLabel('Perintah yang akan dijalankan', { exact: true });
  await expect(box).toHaveValue('rm -rf /var/www/cache');
  await box.fill('rm -rf /var/www/cache/tmp\r\n');
  await card.getByRole('button', { name: 'Jalankan', exact: true }).click();
  await expect(card).toHaveCount(0);
  expect((await calls(page, 'agent_approval_answer')).at(-1).args).toEqual({ id: 'ap-1', command: 'rm -rf /var/www/cache/tmp' });

  // Permintaan kedua ditolak; permintaan ketiga ditutup backend (batas waktu)
  await emit(page, 'agent-approval', { id: 'ap-2', agent: 'claude', agentLabel: 'Claude Code', server: 'Production API', command: 'uptime', reason: '', class: 'read_only', classLabel: 'baca-saja', warning: null });
  await expect(card.getByText('baca-saja', { exact: true })).toBeVisible();
  await card.getByRole('button', { name: 'Tolak', exact: true }).click();
  expect((await calls(page, 'agent_approval_answer')).at(-1).args).toEqual({ id: 'ap-2', command: null });
  await emit(page, 'agent-approval', { id: 'ap-3', agent: 'claude', agentLabel: 'Claude Code', server: 'Production API', command: 'df -h', reason: '', class: 'read_only', classLabel: 'baca-saja', warning: null });
  await expect(card).toHaveCount(1);
  await emit(page, 'agent-approval-closed', { id: 'ap-3' });
  await expect(card).toHaveCount(0);
  expect(await calls(page, 'agent_approval_answer')).toHaveLength(2);

  // Tab server diambil alih pengguna → tombol kembalikan; perintah berjalan → tombol batalkan
  await page.evaluate(([a, s]) => {
    (window.goshellFixture as any).agentViews = [{ tokenHint: 'abcd', agent: 'claude', label: 'Claude Code', agentTab: a, tabs: [{ sessionId: s, tabId: 't111111', busy: false, takenOver: true, running: null }] }];
  }, [agentTab, sid] as const);
  await emit(page, 'agent-changed', null);
  await expect(page.locator(`.session-tab[data-tab-id="${sid}"] .agent-tab-mark`)).toHaveAttribute('title', /diambil alih pengguna/);
  await page.getByRole('button', { name: 'Kembalikan tab ini ke agen', exact: true }).click();
  expect((await calls(page, 'agent_give_back')).at(-1).args).toEqual({ sessionId: sid });
  await page.evaluate(([a, s]) => {
    (window.goshellFixture as any).agentViews = [{ tokenHint: 'abcd', agent: 'claude', label: 'Claude Code', agentTab: a, tabs: [{ sessionId: s, tabId: 't111111', busy: true, takenOver: false, running: 'sleep 30' }] }];
  }, [agentTab, sid] as const);
  await emit(page, 'agent-changed', null);
  await page.getByRole('button', { name: 'Batalkan perintah agen', exact: true }).click();
  expect((await calls(page, 'agent_interrupt')).at(-1).args).toEqual({ sessionId: sid });

  // Halaman Agen AI: agen berjalan + kill switch memakai ID sesi tab agen
  await page.getByRole('button', { name: 'Agen AI', exact: true }).click();
  await expect(page.getByText('Terpasang · 1 berjalan', { exact: true })).toBeVisible();
  await expect(page.getByText('sleep 30', { exact: true })).toBeVisible();
  await page.screenshot({ path: 'test-results/agen-ai-linux.png', fullPage: true });
  await page.getByRole('button', { name: 'Hentikan', exact: true }).click();
  expect((await calls(page, 'agent_stop')).at(-1).args).toEqual({ sessionId: agentTab });
});
