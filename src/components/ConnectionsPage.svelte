<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Plug, Plus, Trash2, Pencil, ArrowUpRight, RefreshCw } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';

  // macOS hanya menerima perangkat call-out /dev/cu.* (sama dengan validasi di serial.rs)
  const serialExample = isMac ? '/dev/cu.usbserial-0001' : '/dev/ttyUSB0';
  const serialGlob = isMac ? '/dev/cu.*' : '/dev/tty*';
  const serialPattern = isMac
    ? '/dev/cu\\.[A-Za-z0-9_\\-][A-Za-z0-9._\\-]{0,63}'
    : '/dev/(ttyUSB|ttyACM|ttyS|ttyAMA|rfcomm)(0|[1-9][0-9]{0,3})';

  export type Profile = {
    id: string;
    label: string;
    kind: 'telnet' | 'serial';
    address: string | null;
    port: number | null;
    echo: boolean;
    serial: {
      port: string;
      baud: number;
      dataBits: number;
      stopBits: number;
      parity: string;
      flow: string;
      echo: boolean;
    } | null;
  };

  let {
    onconnect,
    onerror,
    confirm,
  }: {
    onconnect: (p: Profile) => void;
    onerror: (s: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let profiles = $state<Profile[]>([]);
  let ports = $state<string[]>([]);
  let editor = $state(false);
  let busy = $state(false);
  let id = $state('');
  let label = $state('');
  let kind = $state<'telnet' | 'serial'>('telnet');
  let address = $state('');
  let port = $state(23);
  let echo = $state(false);
  let device = $state(serialExample);
  let baud = $state(115200);
  let dataBits = $state(8);
  let stopBits = $state(1);
  let parity = $state('none');
  let flow = $state('none');

  async function refresh() {
    try {
      profiles = await invoke('connections_list');
      ports = await invoke('serial_ports');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function edit(p?: Profile) {
    id = p?.id ?? '';
    label = p?.label ?? '';
    kind = p?.kind ?? 'telnet';
    address = p?.address ?? '';
    port = p?.port ?? 23;
    echo = p?.echo ?? false;
    device = p?.serial?.port ?? ports[0] ?? serialExample;
    baud = p?.serial?.baud ?? 115200;
    dataBits = p?.serial?.dataBits ?? 8;
    stopBits = p?.serial?.stopBits ?? 1;
    parity = p?.serial?.parity ?? 'none';
    flow = p?.serial?.flow ?? 'none';
    editor = true;
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      await invoke('connection_save', {
        profile: {
          id,
          label,
          kind,
          address: kind === 'telnet' ? address.trim() : null,
          port: kind === 'telnet' ? Number(port) : null,
          echo,
          serial:
            kind === 'serial'
              ? {
                  port: device.trim(),
                  baud: Number(baud),
                  dataBits: Number(dataBits),
                  stopBits: Number(stopBits),
                  parity,
                  flow,
                  echo,
                }
              : null,
        },
      });
      editor = false;
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function connect(p: Profile) {
    if (
      p.kind === 'telnet' &&
      !(await confirm(
        'Hubungkan Telnet tanpa enkripsi?',
        `${p.address}:${p.port} · seluruh data, termasuk login, dikirim tanpa enkripsi. Gunakan hanya pada jaringan yang Anda percayai.`
      ))
    )
      return;
    onconnect(p);
  }

  async function remove(p: Profile) {
    if (!(await confirm('Hapus profil lokal?', p.label))) return;
    try {
      await invoke('connection_delete', { id: p.id });
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => void refresh());
</script>

<div class="page-heading">
  <div>
    <h1>Telnet & Serial</h1>
    <p>Terminal perangkat jaringan, router, dan konsol serial {isMac ? 'macOS (`/dev/cu.*`)' : 'Linux (`/dev/ttyUSB*`, `/dev/ttyACM*`)'}. Profil disimpan terenkripsi pada perangkat ini.</p>
  </div>
  <button class="button primary" onclick={() => edit()}><Plus size={16} />Profil baru</button>
</div>

<div class="panel table-panel">
  <table>
    <thead>
      <tr><th>Profil</th><th>Jenis</th><th>Tujuan</th><th></th></tr>
    </thead>
    <tbody>
      {#each profiles as p}
        <tr>
          <td>{p.label}</td>
          <td>{p.kind === 'telnet' ? 'Telnet' : 'Serial'}</td>
          <td><code>{p.kind === 'telnet' ? `${p.address}:${p.port}` : `${p.serial?.port} · ${p.serial?.baud} baud`}</code></td>
          <td>
            <div class="row-actions">
              <button class="button secondary small" onclick={() => connect(p)}><ArrowUpRight size={14} />Hubungkan</button>
              <button class="icon-button" aria-label={`Edit ${p.label}`} onclick={() => edit(p)}><Pencil size={14} /></button>
              <button class="icon-button danger-text" aria-label={`Hapus ${p.label}`} onclick={() => remove(p)}><Trash2 size={14} /></button>
            </div>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if !profiles.length}
    <div class="compact-empty">
      <Plug size={28} />
      <p>Tambahkan profil Telnet atau port serial `{serialExample}` untuk memulai.</p>
    </div>
  {/if}
</div>

{#if editor}
  <Modal title={id ? 'Edit profil konsol' : 'Profil konsol baru'} onclose={() => (editor = false)}>
    <form onsubmit={save}>
      <div class="form-body">
        <label>Nama profil<input bind:value={label} required maxlength="128" data-initial-focus /></label>
        <label>
          Jenis koneksi
          <select aria-label="Jenis koneksi" bind:value={kind}>
            <option value="telnet">Telnet</option>
            <option value="serial">Serial ({serialGlob})</option>
          </select>
        </label>
        {#if kind === 'telnet'}
          <div class="form-row">
            <label>Alamat Telnet<input bind:value={address} required maxlength="253" /></label>
            <label>Port<input type="number" bind:value={port} min="1" max="65535" required /></label>
          </div>
          <p class="field-hint">Telnet tidak mengenkripsi koneksi. Konfirmasi diminta setiap kali menghubungkan.</p>
        {:else}
          <label>
            Perangkat serial {isMac ? 'macOS' : 'Linux'}
            <input
              aria-label={isMac ? 'Perangkat serial macOS' : 'Perangkat serial Linux'}
              bind:value={device}
              list="serial-devices"
              placeholder={serialExample}
              pattern={serialPattern}
              required
            />
            <datalist id="serial-devices">
              {#each ports as p}<option value={p}></option>{/each}
            </datalist>
          </label>
          {#if isMac}
            <p class="field-hint">Pakai perangkat <code>/dev/cu.*</code>, bukan <code>/dev/tty.*</code>. Adaptor USB-serial CH340/CP210x/FTDI lama mungkin perlu driver dari pembuatnya.</p>
          {:else}
            <p class="field-hint">Jika akses ditolak pada Debian/Ubuntu, tambahkan akun Anda ke grup <code>dialout</code>: <code>sudo usermod -aG dialout $USER</code>.</p>
          {/if}
          <button type="button" class="text-button" onclick={refresh}><RefreshCw size={14} />Deteksi ulang port {serialGlob}</button>
          <div class="form-row">
            <label>Baud rate<input type="number" bind:value={baud} min="50" max="4000000" required /></label>
            <label>
              Data bits
              <select aria-label="Data bits" bind:value={dataBits}>
                {#each [5, 6, 7, 8] as n}<option value={n}>{n}</option>{/each}
              </select>
            </label>
          </div>
          <div class="form-row">
            <label>
              Parity
              <select aria-label="Parity" bind:value={parity}>
                {#each ['none', 'even', 'odd'] as p}<option value={p}>{p}</option>{/each}
              </select>
            </label>
            <label>
              Stop bits
              <select aria-label="Stop bits" bind:value={stopBits}>
                <option value={1}>1</option>
                <option value={2}>2</option>
              </select>
            </label>
          </div>
          <label>
            Flow control
            <select aria-label="Flow control" bind:value={flow}>
              <option value="none">Tidak ada</option>
              <option value="hardware">RTS/CTS</option>
              <option value="software">XON/XOFF</option>
            </select>
          </label>
        {/if}
        <label class="check-label"><input type="checkbox" bind:checked={echo} />Echo lokal</label>
      </div>
      <div class="modal-footer">
        <button class="button secondary" type="button" onclick={() => (editor = false)}>Batal</button>
        <button class="button primary" disabled={busy}>Simpan profil</button>
      </div>
    </form>
  </Modal>
{/if}
