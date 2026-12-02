<script lang="ts">
 import{onMount}from'svelte';import{invoke}from'@tauri-apps/api/core';let{onavailable}:{onavailable:(v:string)=>void}=$props();let busy=false,stopped=false;async function check(){if(busy||stopped)return;busy=true;try{const r=await invoke<any>('update_check',{automatic:true});if(!stopped&&r.available)onavailable(r.version);}catch{/* Manual checks show actionable errors; background checks never open dialogs. */}finally{busy=false;}}onMount(()=>{void check();const timer=setInterval(check,600000);return()=>{stopped=true;clearInterval(timer);};});
</script>
