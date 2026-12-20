<script lang="ts">
import type {SignIns} from './api.generated';
type Api=(url:string,method?:string,body?:unknown)=>Promise<any>;
let {api,guard}:{api:Api,guard:(f:()=>Promise<void>)=>Promise<void>}=$props();
let signIns=$state<SignIns|null>(null),status=$state('');
const when=(t:number)=>new Date(t*1000).toLocaleString([],{dateStyle:'medium',timeStyle:'short'});
const named=(device:string)=>device||'Unknown device';
async function load(){signIns=await api('me/sessions');}
async function signOut(id:string,device:string){await api('me/sessions/'+id,'DELETE');status=`Signed out ${named(device)}.`;await load();}
async function signOutOthers(){const done=await api('me/sessions/sign-out-others','POST');status=done.signed_out===1?'Signed out 1 other session.':`Signed out ${done.signed_out} other sessions.`;await load();}
</script>

<details ontoggle={(e)=>{if(e.currentTarget.open)guard(load);}}><summary>Signed-in devices</summary>
<p role="status">{status}</p>
{#if signIns}
 <ul class="sessions">{#each signIns.sessions as s (s.id)}<li><b>{named(s.device)}</b>{s.current?' (this device)':''} · signed in {when(s.created)} · until {when(s.expires)}
  {#if !s.current} <button onclick={()=>guard(()=>signOut(s.id,s.device))} aria-label="Sign out {named(s.device)}, signed in {when(s.created)}">Sign out</button>{/if}</li>{/each}</ul>
 {#if signIns.unlisted}<p class="note">{signIns.unlisted} more not listed.</p>{/if}
 {#if signIns.earlier}<p class="note">{signIns.earlier===1?'1 earlier session':`${signIns.earlier} earlier sessions`} from before devices were recorded.</p>{/if}
 {#if signIns.sessions.length>1||signIns.earlier}<button onclick={()=>guard(signOutOthers)}>Sign out all other sessions</button>{/if}
 <p class="note">The device name is what the browser reports. Each sign-in lasts a day.</p>
{/if}
</details>

<style>.sessions{padding-left:20px}.sessions li{margin:6px 0}.note{color:#91a6b4;font-size:13px}</style>
