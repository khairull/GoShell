<script lang="ts">
  import { mod } from '../lib/platform';

  import { Server, KeyRound, LockKeyhole, Fingerprint, X, ArrowUpRight, Eye, EyeOff, Copy, Check } from '@lucide/svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { untrack, onDestroy } from 'svelte';
  import type { Auth, Host, HostDraft, Key } from '../lib/types';
  import { errorText, getRevealDurationMs } from '../lib/types';
  import { mergeEdit } from '../lib/mergeEdit';
  import { drafts } from '../lib/drafts';

  let { host, hosts, keys, onsave, onclose, onconnect }: { host: Host | null; hosts: Host[]; keys: Key[]; onsave: (draft: HostDraft) => Promise<Host>; onclose: () => void; onconnect:(host:Host)=>void } = $props();

  // Suntingan yang terpotong penguncian vault dilanjutkan; `base` = data host saat editor pertama dibuka
  const held = untrack(() => (drafts.host && drafts.host.base?.id === host?.id ? drafts.host : null));
  const base = untrack(() => (held ? held.base : host));
  const kept = held?.draft ?? null;
  drafts.host = null;
  const initial = kept ? ({ ...base, ...kept, ...kept.advanced } as unknown as Host) : base;
  /** Kosong = bukan penutupan biasa: halaman dibuang karena vault dikunci. */
  let finished = false;
  function close() {
    finished = true;
    onclose();
  }

  let label = $state(initial?.label ?? '');

  let hostname = $state(initial?.hostname ?? '');

  let port = $state(initial?.port ?? 22);

  let username = $state(initial?.username ?? 'root');

  let group = $state(initial?.group ?? '');

  let tags = $state(initial?.tags.join(', ') ?? '');

  let color = $state(initial?.color ?? '#67d7b0');

  let auth = $state<Auth>(initial?.auth ?? 'password');

  let password = $state('');
  let passwordChanged = $state(false);
  let showPassword = $state(false);
  let revealPrompt = $state(false);
  let revealMaster = $state('');
  let revealBusy = $state(false);
  let revealError = $state('');
  let revealCopied = $state(false);
  let revealTimer: ReturnType<typeof setTimeout> | undefined;

  async function copyRevealedPassword() {
    if (!password) return;
    try {
      await invoke('clipboard_write', { text: password });
    } catch {
      await navigator.clipboard.writeText(password).catch(() => {});
    }
    revealCopied = true;
    setTimeout(() => (revealCopied = false), 2000);
  }

  async function revealSavedPassword() {
    if (!host?.id || revealBusy) return;
    revealBusy = true;
    revealError = '';
    try {
      const plain = await invoke<string>('vault_reveal_host_password', {
        hostId: host.id,
        masterPassword: revealMaster,
      });
      password = plain;
      passwordChanged = false;
      showPassword = true;
      revealPrompt = false;
      revealMaster = '';
      clearTimeout(revealTimer);
      revealTimer = setTimeout(() => {
        showPassword = false;
        if (!passwordChanged) password = '';
      }, getRevealDurationMs());
    } catch (e) {
      revealError = errorText(e);
    } finally {
      revealBusy = false;
    }
  }

  onDestroy(() => {
    if (!finished) {
      const { password: _, ...draft } = collect();
      if (draft.advanced?.proxy) delete draft.advanced.proxy.password;
      if (held || JSON.stringify(draft) !== opened) drafts.host = { base, draft };
    }
    clearTimeout(revealTimer);
    revealMaster = '';
  });

  let keyId = $state(initial?.keyId ?? '');

  let jumpHostId = $state(initial?.jumpHostId ?? '');

  let saving = $state(false);

  let error = $state('');

  let form:HTMLFormElement;

  let agentForwarding=$state(initial?.agentForwarding??false),x11Forwarding=$state(initial?.x11Forwarding??false);
  let env=$state(initial?.env?.map(e=>`${e.name}=${e.value}`).join('\n')??'');

  let startupSnippet=$state(initial?.startupSnippet??'');let terminalTheme=$state(initial?.terminalTheme??'');let os=$state(initial?.os??'');

  let proxyKind=$state(initial?.proxy?.kind??'none');let proxyHost=$state(initial?.proxy?.host??'');let proxyPort=$state(initial?.proxy?.port??1080);let proxyUser=$state(initial?.proxy?.username??'');let proxyPassword=$state('');let proxyChanged=$state(false);

  const colors = ['#3FD0B4','#5B9CF5','#9D7CF2','#F2A65A','#F0616D','#8BD450','#E879C6','#94A3B8'];

  function collect(): HostDraft {
    return { id: base?.id, label, hostname, port: Number(port), username, group: group || null,

        tags: tags.split(',').map(t => t.trim()).filter(Boolean), color, auth,

        ...(passwordChanged || !host ? { password } : {}), keyId: keyId || null, jumpHostId: jumpHostId || null,

        advanced:{agentForwarding,x11Forwarding,env:env.split('\n').filter(s=>s.trim()).map(s=>{const i=s.indexOf('=');return {name:i<0?s:s.slice(0,i),value:i<0?'':s.slice(i+1)};}),startupSnippet:startupSnippet||null,terminalTheme:terminalTheme||null,os:os||null,proxy:proxyKind==='none'?null:{kind:proxyKind as 'socks5'|'http',host:proxyHost,port:Number(proxyPort),username:proxyUser||null,...(proxyChanged?{password:proxyPassword}:{})}} };
  }

  /** Isian yang sama seperti `collect`, dari data host di vault. */
  function fromHost(h: Host): HostDraft {
    return { id: h.id, label: h.label, hostname: h.hostname, port: h.port, username: h.username, group: h.group || null,
      tags: h.tags, color: h.color, auth: h.auth, keyId: h.keyId || null, jumpHostId: h.jumpHostId || null,
      advanced: { agentForwarding: h.agentForwarding ?? false, x11Forwarding: h.x11Forwarding ?? false,
        env: (h.env ?? []).map(({ name, value }) => ({ name, value })), startupSnippet: h.startupSnippet || null,
        terminalTheme: h.terminalTheme || null, os: h.os || null,
        proxy: h.proxy ? { kind: h.proxy.kind, host: h.proxy.host, port: h.proxy.port, username: h.proxy.username || null } : null } };
  }
  const opened = untrack(() => JSON.stringify((({ password: _, ...d }) => d)(collect())));

  /** Host bisa berubah lewat sinkron selagi editor terbuka: hanya field yang diubah di sini yang ditimpa. */
  async function merged(): Promise<HostDraft> {
    const mine = collect();
    if (!base) return mine;
    const latest = (await invoke<Host[]>('hosts_list')).find(h => h.id === base.id);
    if (!latest) throw new Error('Host ini sudah dihapus dari perangkat lain.');
    const [a, c] = [fromHost(base), fromHost(latest)];
    return { ...mergeEdit(a, mine, c), advanced: mergeEdit(a.advanced!, mine.advanced!, c.advanced!) };
  }

  async function save(e: SubmitEvent) {

    e.preventDefault(); saving = true; error = '';

    try {

      const saved = await onsave(await merged());

      password = ''; close(); if((e.submitter as HTMLButtonElement)?.value==='connect')onconnect(saved);

    } catch(e) { error = typeof e === 'object' && e && 'message' in e ? String(e.message) : String(e); }

    finally { saving = false; }

  }

</script>



<svelte:window onkeydown={e=>{if(e.key==='Escape'){e.preventDefault();close();}if(mod(e)&&e.key.toLowerCase()==='s'){e.preventDefault();form.requestSubmit();}if(mod(e)&&e.key==='Enter'){e.preventDefault();form.requestSubmit(form.querySelector('[value="connect"]') as HTMLButtonElement);}}}/>

<div class="host-inspector" role="dialog" tabindex="-1" aria-label={host?'Edit host':'Host Baru'} aria-modal="false"><div class="inspector-heading"><div><h2>{host?'Edit host':'Host Baru'}</h2><p>Vault pribadi</p></div><button class="icon-button" aria-label="Tutup editor host" onclick={close}><X size={18}/></button></div>

  <form bind:this={form} onsubmit={save}>

    <div class="form-body">

      <label>Nama host<input bind:value={label} maxlength="128" placeholder="Contoh: Production API" autocomplete="off" required data-initial-focus/></label>

      <div class="form-row address-row"><label>Alamat server<input bind:value={hostname} placeholder="192.168.1.10 atau server.example.com" autocomplete="off" required/></label><label>Port<input type="number" bind:value={port} min="1" max="65535" required/></label></div>

      <label>Username<input bind:value={username} placeholder="root" autocomplete="off" required/></label>

      <div class="field-label">Autentikasi</div>

      <div class="segmented auth-choice">

        <button type="button" class:active={auth === 'password'} onclick={() => auth = 'password'}><LockKeyhole size={15}/> Password</button>

        <button type="button" class:active={auth === 'key'} onclick={() => auth = 'key'}><KeyRound size={15}/> SSH key</button>

        <button type="button" class:active={auth === 'agent'} onclick={() => auth = 'agent'}><Fingerprint size={15}/> Agent</button>

      </div>

      {#if auth === 'password'}
        <label>
          Password
          <div class="row-actions">
            <input
              style="flex:1"
              type={showPassword ? 'text' : 'password'}
              bind:value={password}
              oninput={() => (passwordChanged = true)}
              placeholder={host?.hasPassword ? 'Tersimpan · kosongkan jika ingin menghapus' : 'Password SSH'}
              autocomplete="new-password"
            />
            {#if host?.hasPassword && !passwordChanged}
              <button
                type="button"
                class="icon-button"
                title={showPassword ? 'Sembunyikan kata sandi' : 'Lihat kata sandi (verifikasi master password)'}
                onclick={() => {
                  if (showPassword) {
                    showPassword = false;
                    password = '';
                  } else {
                    revealPrompt = !revealPrompt;
                    revealError = '';
                  }
                }}
              >
                {#if showPassword}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
              </button>
              {#if showPassword && password}
                <button
                  type="button"
                  class="icon-button"
                  title="Salin kata sandi"
                  onclick={() => void copyRevealedPassword()}
                >
                  {#if revealCopied}<Check size={15} />{:else}<Copy size={15} />{/if}
                </button>
              {/if}
            {:else if password}
              <button
                type="button"
                class="icon-button"
                title={showPassword ? 'Sembunyikan' : 'Tampilkan'}
                onclick={() => (showPassword = !showPassword)}
              >
                {#if showPassword}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
              </button>
              {#if showPassword && password}
                <button
                  type="button"
                  class="icon-button"
                  title="Salin kata sandi"
                  onclick={() => void copyRevealedPassword()}
                >
                  {#if revealCopied}<Check size={15} />{:else}<Copy size={15} />{/if}
                </button>
              {/if}
            {/if}
          </div>
        </label>
        {#if revealPrompt}
          <div class="panel" style="padding:10px;display:flex;flex-direction:column;gap:8px">
            <small>Masukkan <strong>Master Password</strong> untuk menampilkan kata sandi selama 60 detik:</small>
            <div class="row-actions">
              <input
                style="flex:1"
                type="password"
                bind:value={revealMaster}
                placeholder="Master password vault"
                onkeydown={e => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void revealSavedPassword();
                  }
                }}
              />
              <button type="button" class="button primary small" disabled={revealBusy || !revealMaster} onclick={() => void revealSavedPassword()}>
                {revealBusy ? 'Memeriksa…' : 'Tampilkan'}
              </button>
            </div>
            {#if revealError}<div class="inline-error">{revealError}</div>{/if}
          </div>
        {/if}
        {#if host?.hasPassword && !passwordChanged}<p class="field-hint">Password tersimpan dipertahankan sampai kolom ini diubah.</p>{/if}

      {:else if auth === 'key'}

        <label>SSH key<select bind:value={keyId} required><option value="">Pilih key dari Keychain</option>{#each keys as key}<option value={key.id}>{key.label} · {key.keyType}</option>{/each}</select></label>

        {#if !keys.length}<p class="field-hint">Buat atau impor key melalui halaman Keychain terlebih dahulu.</p>{/if}

      {:else}<p class="field-hint">Menggunakan SSH agent yang tersedia pada perangkat ini.</p>{/if}

      <div class="form-divider"></div>

      <div class="form-row"><label>Grup<input bind:value={group} placeholder="Contoh: Production" maxlength="64"/></label><label>Tag<input bind:value={tags} placeholder="linux, api"/></label></div>

      <label>Jump host <span class="optional">opsional</span><select bind:value={jumpHostId}><option value="">Koneksi langsung</option>{#each hosts.filter(h => h.id !== host?.id && !h.jumpHostId) as h}<option value={h.id}>{h.label || h.hostname}</option>{/each}</select></label>

      <details class="advanced-host"><summary>Lanjutan · proxy, lingkungan, tema</summary><label>Sistem operasi<input bind:value={os} placeholder="Linux, Windows, macOS…"/></label><label>Proxy<select bind:value={proxyKind}><option value="none">Tanpa proxy</option><option value="socks5">SOCKS5</option><option value="http">HTTP CONNECT</option></select></label>{#if proxyKind!=='none'}<div class="form-row"><label>Alamat proxy<input bind:value={proxyHost} required/></label><label>Port<input type="number" min="1" max="65535" bind:value={proxyPort} required/></label></div><div class="form-row"><label>Username proxy<input bind:value={proxyUser}/></label><label>Password proxy<input type="password" bind:value={proxyPassword} oninput={()=>proxyChanged=true} placeholder={initial?.proxy?'Tersimpan (jika ada)':''} autocomplete="new-password"/></label></div>{/if}<label class="check-label"><input type="checkbox" bind:checked={agentForwarding}/>Teruskan agent OpenSSH ke host ini</label><p class="field-hint">Host dapat meminta tanda tangan melalui agent perangkat selama sesi aktif. Aktifkan hanya untuk host yang Anda percayai.</p><label class="check-label"><input type="checkbox" bind:checked={x11Forwarding}/>X11 forwarding</label><p class="field-hint">Isi display dan cookie X server lokal melalui Pengaturan.</p><label>Variabel lingkungan<textarea rows="3" class="code-input" bind:value={env} placeholder="LANG=id_ID.UTF-8"></textarea></label><label>Perintah awal sesi<textarea rows="2" class="code-input" bind:value={startupSnippet} placeholder="Perintah dikirim setelah sesi tersambung"></textarea></label><label>Tema terminal<select bind:value={terminalTheme}><option value="">Ikuti aplikasi</option><option value="dark">Gelap</option><option value="light">Terang</option><option value="neon">Neon</option><option value="high-contrast">Kontras Tinggi</option><option value="hacker">Hacker (CRT Hijau)</option></select></label></details>

      <div class="field-label">Warna penanda</div><div class="color-options">{#each colors as c}<button type="button" aria-label={`Warna ${c}`} class:selected={color === c} style={`--swatch:${c}`} onclick={() => color = c}></button>{/each}</div>

      {#if error}<div class="inline-error" role="alert">{error}</div>{/if}

    </div>

    <div class="modal-footer"><button type="submit" value="connect" class="button secondary" disabled={saving}><ArrowUpRight size={16}/>Simpan & Connect</button><button type="submit" class="button primary" disabled={saving}><Server size={16}/>{saving ? 'Menyimpan…' : 'Simpan host'}</button></div>

  </form>

</div>

