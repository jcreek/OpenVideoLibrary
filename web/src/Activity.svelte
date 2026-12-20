<script lang="ts">
import {onDestroy,onMount} from 'svelte';
import type {Activity,ScheduledTask} from './api.generated';
type Api=(url:string,method?:string,body?:unknown)=>Promise<any>;
let {api,guard}:{api:Api,guard:(f:()=>Promise<void>)=>Promise<void>}=$props();
let activity=$state<Activity|null>(null),status=$state(''),stopping=$state<string[]>([]),stale=$state(false);
const when=(t:number|null|undefined)=>t?new Date(t*1000).toLocaleString([],{dateStyle:'medium',timeStyle:'short'}):'never';
const every=(seconds:number)=>seconds%3600===0?`every ${seconds/3600} h`:seconds%60===0?`every ${seconds/60} min`:`every ${seconds} s`;
const labels:Record<string,string>={'library-scan':'Library scan','live-tv-refresh':'Live TV guide refresh','maintenance':'Expiry and cleanup'};
// A newer load supersedes an older one still in flight.
let generation=0;
async function load(){
 const mine=++generation;
 try{const next=await api('admin/activity');if(mine===generation){activity=next;stale=false;}}
 catch(error){
  // Without administrator rights the view has nothing to show; stop asking.
  if((error as {status?:number}).status===403){clearInterval(timer);activity=null;}
  throw error;
 }
}
// The timer keeps its failures in this view, so it never clears or raises
// the page's own error message.
async function poll(){
 try{await load();}
 catch(error){if((error as {status?:number}).status!==403)stale=true;}
}
// One stop per session at a time.
async function stopSession(id:string,title:string){
 if(stopping.includes(id))return;stopping=[...stopping,id];
 try{await api('admin/sessions/'+id,'DELETE');status=`Stopped ${title}.`;await load();}
 finally{stopping=stopping.filter(s=>s!==id);}
}
const named=(title:string)=>title||'an unknown title';
// Interval edits in minutes, per task, until saved.
let minutes=$state<Record<string,string>>({});
// Exact, so an interval in seconds (such as a 90 s default) is saved as is.
const shown=(t:ScheduledTask)=>minutes[t.name]??String(Number((t.interval_seconds/60).toFixed(4)));
// Fetched rather than linked, so an error is shown instead of being saved
// as the file.
async function download(){
 const response=await fetch('/api/v1/admin/activity/history.csv');
 if(!response.ok){
  const reason=await response.json().then((body:{error?:string})=>body.error,()=>undefined);
  if(response.status===403){clearInterval(timer);activity=null;}
  throw Object.assign(new Error(reason??`The play history could not be downloaded (${response.status}).`),{status:response.status});
 }
 const url=URL.createObjectURL(await response.blob());
 const link=document.createElement('a');link.href=url;link.download='play-history.csv';document.body.append(link);link.click();link.remove();
 setTimeout(()=>URL.revokeObjectURL(url),60000);
}
// Daily time edits, per task, until saved.
let times=$state<Record<string,string>>({});
// The server's zone, as the times are in it, not the browser's.
const zone=(offset:number)=>{const sign=offset<0?'−':'+',a=Math.abs(offset);return `UTC${sign}${String(Math.floor(a/3600)).padStart(2,'0')}:${String(Math.floor(a%3600/60)).padStart(2,'0')}`;};
async function setDaily(t:ScheduledTask,at:string|null){
 const next=await api('admin/schedules/'+t.name,'PUT',{daily_at:at});
 delete times[t.name];
 status=next.daily_at?`${labels[t.name]??t.name} now runs daily at ${next.daily_at} server time.`:`${labels[t.name]??t.name} now runs ${every(next.interval_seconds)}.`;
 await load();
}
async function setInterval_(t:ScheduledTask,seconds:number|null){
 const next=await api('admin/schedules/'+t.name,'PUT',{interval_seconds:seconds});
 delete minutes[t.name];
 status=next.daily_at?`${labels[t.name]??t.name} runs daily at ${next.daily_at} server time; its interval is now ${every(next.interval_seconds)}.`:`${labels[t.name]??t.name} now runs ${every(next.interval_seconds)}.`;
 await load();
}
let timer:ReturnType<typeof setInterval>|undefined;
onMount(()=>{guard(load);timer=setInterval(()=>{void poll();},15000);});
onDestroy(()=>{clearInterval(timer);generation++;});
</script>

<section>
<div class="heading"><h2>Activity</h2><span><button onclick={()=>guard(download)}>Download play history (CSV)</button> <button onclick={()=>guard(load)}>Refresh activity</button></span></div>
{#if status}<p role="status">{status}</p>{/if}{#if stale}<p role="status" class="note">Activity could not be refreshed; showing the last answer.</p>{/if}
{#if activity}
 <h3>Server sessions</h3>
 <p class="note">Sessions the server is converting or copying, and Live TV. Direct play sends the file as it is, without a session, so it is not listed here; it is counted in plays below.</p>
 {#if activity.sessions.length}<table><thead><tr><th scope="col">Account</th><th scope="col">Title</th><th scope="col">Mode</th><th scope="col">Started</th><th scope="col">Last request</th><th scope="col">State</th><th scope="col"><span class="hidden">Actions</span></th></tr></thead><tbody>
  {#each activity.sessions as s (s.id)}<tr><td>{s.user}</td><td>{named(s.title)}{s.live?' (Live TV)':''}</td><td>{s.mode}{s.accelerator?' · '+s.accelerator:''}</td><td>{when(s.started)}</td><td>{when(s.last_request)}</td><td>{s.error?'Failed: '+s.error:s.finished?'Encoded':'Encoding'}</td><td><button disabled={stopping.includes(s.id)} onclick={()=>guard(()=>stopSession(s.id,named(s.title)))}>Stop {named(s.title)} for {s.user}</button></td></tr>{/each}
 </tbody></table>{:else}<p>No server sessions.</p>{/if}
 <h3>Plays per account, last {activity.totals_days} days</h3>
 <p class="note">A play is a title started by an account; starting it again within 10 minutes of its latest restart, such as after a seek, is the same play. Updated at most once a minute.</p>
 {#if activity.totals.length}<ul>{#each activity.totals as t}<li>{t.user}: {t.plays} {t.plays===1?'play':'plays'}, last {when(t.last)}</li>{/each}</ul>{:else}<p>No plays yet.</p>{/if}
 <h3>Recent plays</h3>
 {#if activity.history.length}<ol class="history">{#each activity.history as h}<li><b>{named(h.title)}</b>{h.live?' (Live TV)':''} · {h.user} · {h.mode} · {when(h.started)}</li>{/each}</ol>{:else}<p>No plays yet.</p>{/if}
 <p class="note">History is kept for {activity.retention_days} days, up to 100,000 plays.</p>
 <h3>Scheduled work</h3>
 <ul>{#each activity.tasks as t}<li><b>{labels[t.name]??t.name}</b>, {#if t.daily_at}daily at {t.daily_at} server time ({zone(activity.utc_offset_seconds)}), next {when(t.next_run??null)}{:else}{every(t.interval_seconds)}{/if}{#if t.running} · running now{/if}{#if t.name==='library-scan'} · last full scan finished {when(t.last_finished)}{/if}
  {#if t.default_seconds!==undefined}
   <form class="schedule" onsubmit={(e)=>{e.preventDefault();const value=Number(shown(t));guard(()=>setInterval_(t,Math.round(value*60)));}}>
    <label>Interval for {labels[t.name]??t.name}, in minutes <input type="number" required min={(t.min_seconds??60)/60} max={(t.max_seconds??2592000)/60} step="any" value={shown(t)} oninput={(e)=>minutes[t.name]=e.currentTarget.value}></label>
    <button aria-label="Save interval for {labels[t.name]??t.name}">Save</button>
    {#if t.overridden}<button type="button" onclick={()=>guard(()=>setInterval_(t,null))}>Use default ({every(t.default_seconds)})</button>{/if}
   </form>
   <form class="schedule" onsubmit={(e)=>{e.preventDefault();const at=times[t.name]??t.daily_at??'';if(at)guard(()=>setDaily(t,at));}}>
    <label>Daily time for {labels[t.name]??t.name}, server time ({zone(activity.utc_offset_seconds)}) <input type="time" required value={times[t.name]??t.daily_at??''} oninput={(e)=>times[t.name]=e.currentTarget.value}></label>
    <button aria-label="Run {labels[t.name]??t.name} daily at this time">Save</button>
    {#if t.daily_at}<button type="button" onclick={()=>guard(()=>setDaily(t,null))}>Use the interval instead</button>{/if}
   </form>
  {/if}
  {#if t.tuners?.length}<ul>{#each t.tuners as tuner}<li>{tuner.name}: refreshed {when(tuner.refreshed)}{#if tuner.error} ({tuner.error}){/if}</li>{/each}</ul>{/if}</li>{/each}</ul>
{/if}
</section>

<style>
.heading{display:flex;justify-content:space-between;align-items:center;gap:20px}table{width:100%;border-collapse:collapse;margin-bottom:12px}th,td{text-align:left;padding:8px;border-bottom:1px solid #293741;vertical-align:top}.history{padding-left:20px}.history li{margin:4px 0}.note{color:#91a6b4;font-size:13px}.schedule{display:flex;gap:8px;align-items:end;flex-wrap:wrap;margin:6px 0}.schedule input{width:8em}.hidden{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}
</style>
