<script lang="ts">
  import type { Snippet } from 'svelte';
  import { X } from '@lucide/svelte';
  let { title, subtitle = '', onclose, children, wide = false, dismissible = true }: {
    title: string; subtitle?: string; onclose: () => void; children: Snippet; wide?: boolean; dismissible?: boolean;
  } = $props();
  let dialog: HTMLDialogElement;
  $effect(() => {
    dialog?.showModal();
    dialog?.querySelector<HTMLElement>('[data-initial-focus]')?.focus();
  });
</script>

<dialog bind:this={dialog!} class:wide oncancel={(e) => { e.preventDefault(); if (dismissible) onclose(); }}
  onclick={(e) => { if (e.target === dialog && dismissible) onclose(); }}>
  <div class="modal-header">
    <div><h2>{title}</h2>{#if subtitle}<p>{subtitle}</p>{/if}</div>
    {#if dismissible}<button class="icon-button" aria-label="Tutup dialog" onclick={onclose}><X size={18}/></button>{/if}
  </div>
  {@render children()}
</dialog>
