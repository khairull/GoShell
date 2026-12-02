<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import Modal from './Modal.svelte';
  import { errorText } from '../lib/types';
  type Challenge={id:string;request:{host:string;username:string;name:string;instructions:string;prompts:{prompt:string;echo:boolean}[]}};
  let current=$state<Challenge|null>(null), answers=$state<string[]>([]), busy=$state(false), error=$state('');
  let stopped=false, polling=false;
  async function poll(){if(stopped||polling)return;polling=true;try{
    const requests=await invoke<Challenge[]>('auth_requests');if(stopped)return;
    if(current&&!requests.some(r=>r.id===current?.id)){current=null;answers=[];error='';}
    if(!current&&requests.length){current=requests[0];answers=current.request.prompts.map(()=>'');error='';}
  }catch{/* The vault can be locked between polls. */}finally{polling=false;}}
  async function respond(cancel=false){if(!current||busy)return;busy=true;const id=current.id;
    try{await invoke('auth_respond',{id,answers:cancel?null:answers});current=null;answers=[];error='';}
    catch(e){error=errorText(e);}finally{busy=false;void poll();}}
  onMount(()=>{void poll();const timer=setInterval(poll,400);return()=>{stopped=true;clearInterval(timer);answers=[];if(current)void invoke('auth_respond',{id:current.id,answers:null}).catch(()=>{});};});
</script>
{#if current}<Modal title="Verifikasi login SSH" subtitle={`${current.request.username}@${current.request.host}`} onclose={()=>void respond(true)} dismissible={!busy}>
  <form onsubmit={e=>{e.preventDefault();void respond();}}><div class="form-body">
    {#if current.request.name}<strong>{current.request.name}</strong>{/if}
    {#if current.request.instructions}<p class="auth-instructions">{current.request.instructions}</p>{/if}
    {#each current.request.prompts as question,i}<label>{question.prompt||'Jawaban autentikasi'}<input type={question.echo?'text':'password'} bind:value={answers[i]} maxlength="8192" autocomplete="off" spellcheck="false" data-initial-focus={i===0?true:undefined} disabled={busy}/></label>{/each}
    <p class="muted">Pertanyaan berasal dari server. Jawaban hanya dikirim untuk login ini dan tidak disimpan.</p>
    {#if error}<div class="inline-error" role="alert">{error}</div>{/if}
  </div><div class="modal-footer"><button type="button" class="button secondary" disabled={busy} onclick={()=>respond(true)}>Batalkan login</button><button class="button primary" disabled={busy}>{busy?'Mengirim…':'Kirim jawaban'}</button></div></form>
</Modal>{/if}
