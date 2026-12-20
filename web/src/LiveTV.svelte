<script lang="ts">
import {onDestroy,onMount} from 'svelte';
import type {Channel,Programme,Recording,Recordings,Tuner} from './api.generated';
type Api=(url:string,method?:string,body?:unknown)=>Promise<any>;
let {api,admin,guard}:{api:Api,admin:boolean,guard:(f:()=>Promise<void>)=>Promise<void>}=$props();
let channels=$state<Channel[]>([]),tuners=$state<Tuner[]>([]),guide=$state<Programme[]>([]);
let current=$state<Channel|null>(null),mode=$state('transcode'),session='',status=$state('');
let name=$state(''),playlist=$state(''),guideSource=$state('');
// Logos the server could not supply fall back to the channel number.
let brokenLogos=$state<number[]>([]);
// DVR recordings, when a recording folder is configured.
let recordings=$state<Recording[]>([]),recordingOn=$state(false),maxRecordings=$state(0);
let refresher:ReturnType<typeof setInterval>|undefined;
const day=(t:number)=>new Date(t*1000).toLocaleString([],{weekday:'short',day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
const size=(b:number)=>b>=1<<30?(b/(1<<30)).toFixed(1)+' GB':(b/(1<<20)).toFixed(1)+' MB';
const label:{[k:string]:string}={scheduled:'Scheduled',recording:'Recording now',completed:'Recorded',failed:'Failed',cancelled:'Cancelled',interrupted:'Interrupted'};
// Only the latest list read applies, so a slow poll cannot undo an action.
let listRead=0;
async function loadRecordings(){const mine=++listRead;const r:Recordings=await api('livetv/recordings');if(mine!==listRead)return;recordingOn=r.configured;maxRecordings=r.max_recordings;recordings=r.recordings;}
// Times come from the guide; "the next hour" is a length, so this device's
// clock does not matter.
async function record(channel:Channel,when:{Start:number,Stop:number}|{Seconds:number},title:string){
 const r:Recording=await api('livetv/recordings','POST',{ChannelID:channel.id,...when,Title:title});
 await loadRecordings();status=`Recording scheduled: ${r.title}, ${day(r.start)}.`;
}
let video=$state<HTMLVideoElement>();
let hls:{destroy():void}|undefined;
// Each start supersedes the last; a superseded response's session is stopped.
let generation=0;
const time=(t:number)=>new Date(t*1000).toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'});
// Each reload tries every logo again, so a busy or fixed one can return.
async function load(){channels=await api('livetv/channels');brokenLogos=[];if(admin)tuners=await api('livetv/tuners');await loadRecordings().catch(()=>{});}
async function stop(){
 hls?.destroy();hls=undefined;
 if(video){video.pause();video.removeAttribute('src');video.load();}
 const old=session;session='';
 if(old)await fetch('/api/v1/playback/'+old,{method:'DELETE',headers:{'X-OVL-Request':'1'},keepalive:true}).catch(()=>{});
}
async function watch(channel:Channel){
 const mine=++generation;await stop();
 current=channel;status='Starting…';guide=[];
 // The guide is optional; a failed guide must not lose a started session.
 api('livetv/guide?channel='+channel.id).then((programmes:Programme[])=>{if(mine===generation)guide=programmes;},()=>{});
 let p;
 try{p=await api('livetv/channels/'+channel.id+'/playback','POST',{Mode:mode});}
 catch(error){if(mine===generation){status='';current=null;guide=[];}throw error;}
 if(mine!==generation){await fetch('/api/v1/playback/'+p.id,{method:'DELETE',headers:{'X-OVL-Request':'1'}}).catch(()=>{});return;}
 session=p.id;
 const {default:Hls}=await import('hls.js');
 if(mine!==generation||!video)return;
 if(Hls.isSupported()){
  const instance=new Hls({liveSyncDurationCount:3});hls=instance;
  instance.on(Hls.Events.ERROR,(_e,data)=>{if(data.fatal&&hls===instance){status='Playback failed: '+data.details;void stop();}});
  instance.loadSource(p.url);instance.attachMedia(video);
 }else video.src=p.url;
 status='';void video.play().catch(()=>{});
}
async function close(){generation++;current=null;guide=[];status='';await stop();}
onDestroy(()=>{generation++;clearInterval(refresher);void stop();});
// While something is scheduled or recording, keep its status current.
onMount(()=>{void guard(load);refresher=setInterval(()=>{if(recordings.some(r=>r.status==='scheduled'||r.status==='recording'))void loadRecordings().catch(()=>{});},10000);});
</script>

<section class="livetv">
{#if current}<div class="player"><div class="heading"><h2>{current.number?current.number+' ':''}{current.name}</h2><button onclick={()=>guard(close)}>Stop live TV</button>{#if recordingOn}<button onclick={()=>{const c=current;if(c)void guard(()=>record(c,{Seconds:3600},c.name));}}>Record the next hour</button>{/if}</div>
 <!-- svelte-ignore a11y_media_has_caption -->
 <video bind:this={video} controls playsinline></video>
 <h3>Guide</h3>{#if guide.length}<ol class="guide">{#each guide as p}<li><b>{time(p.start)}–{time(p.stop)}</b> {p.title}{#if recordingOn&&p.stop>Date.now()/1000} <button class="small" aria-label={`Record ${p.title} at ${time(p.start)}`} onclick={()=>{const c=current;if(c)void guard(()=>record(c,{Start:p.start,Stop:p.stop},p.title));}}>Record</button>{/if}{#if p.description}<p>{p.description}</p>{/if}</li>{/each}</ol>{:else}<p class="empty">No guide for this channel.</p>{/if}
</div>{/if}
{#if status}<p role="status">{status}</p>{/if}<div class="filters"><label>Live TV mode<select aria-label="Live TV mode" bind:value={mode}><option value="transcode">Convert (most compatible)</option><option value="remux">Copy video (H.264 channels only, less CPU)</option></select></label></div>
{#if channels.length}<div class="grid">{#each channels as c}<button class="card" onclick={()=>guard(()=>watch(c))}><div class="poster channel">{#if c.logo&&!brokenLogos.includes(c.id)}<div class="mark"><img class="logo" src={'/api/v1/livetv/channels/'+c.id+'/logo'} alt="" loading="lazy" onerror={()=>{brokenLogos=[...brokenLogos,c.id];}}/>{#if c.number}<b class="number">{c.number}</b>{/if}</div>{:else}<b>{c.number||c.name.slice(0,2)}</b>{/if}<span>{c.group}</span></div><h2>{c.name}</h2><p>{c.now?`Now: ${c.now.title} (until ${time(c.now.stop)})`:'No guide information'}</p></button>{/each}</div>
{:else}<p class="empty">No channels yet.{admin?' Add a tuner below.':''}</p>{/if}
{#if recordingOn||recordings.length}<details class="recordings" open><summary>Recordings ({recordings.length})</summary>
 {#if !recordingOn}<p class="empty">No recording folder is configured, so nothing new is recorded.</p>{:else}<p class="note">Up to {maxRecordings} at once. Recordings are saved to the server's recording folder.</p>{/if}
 {#if recordings.length}<ul>{#each recordings as r (r.id)}<li><b>{r.title}</b> <span>{r.channel_name} · {day(r.start)}–{time(r.stop)}</span> <span class="state">{label[r.status]??r.status}{r.bytes?', '+size(r.bytes):''}{r.error?' ('+r.error+')':''}{admin?' · '+r.owner:''}</span>
  {#if r.status==='scheduled'}<button aria-label={`Cancel ${r.title}, ${day(r.start)}`} onclick={()=>guard(async()=>{await api('livetv/recordings/'+r.id+'/stop','POST');await loadRecordings();})}>Cancel</button>
  {:else if r.status==='recording'}<button aria-label={`Stop recording ${r.title}, ${day(r.start)}`} onclick={()=>guard(async()=>{await api('livetv/recordings/'+r.id+'/stop','POST');status=`Stopping ${r.title}…`;await loadRecordings();})}>Stop</button>
  {:else}<button aria-label={`Delete ${r.title}, ${day(r.start)}`} onclick={()=>guard(async()=>{await api('livetv/recordings/'+r.id,'DELETE');await loadRecordings();})}>Delete</button>{/if}</li>{/each}</ul>{:else}<p class="empty">No recordings yet. Use Record in a channel's guide.</p>{/if}
</details>{/if}
{#if admin}<details><summary>Manage Live TV</summary>
 <form onsubmit={(e)=>{e.preventDefault();guard(async()=>{const r=await api('livetv/tuners','POST',{Name:name,Playlist:playlist,Guide:guideSource||null});name='';playlist='';guideSource='';await load();status=`Tuner added: ${r.channels} channels, ${r.programmes} programmes.`;});}}>
  <label>Tuner name<input bind:value={name} required maxlength="200"/></label>
  <label>M3U playlist<input bind:value={playlist} required placeholder="https://… or /srv/tv/channels.m3u"/></label>
  <label>XMLTV guide<input bind:value={guideSource} placeholder="Optional"/></label>
  <button>Add tuner</button>
 </form>
 {#each tuners as t}<div class="tuner"><b>{t.name}</b> {t.channels} channels, {t.programmes} programmes{#if t.error} <span role="alert">({t.error})</span>{/if}
  <button onclick={()=>guard(async()=>{await api('livetv/tuners/'+t.id+'/refresh','POST');await load();})}>Refresh {t.name}</button>
  <button onclick={()=>guard(async()=>{await api('livetv/tuners/'+t.id,'DELETE');await load();})}>Remove {t.name}</button></div>{/each}
</details>{/if}
</section>

<style>.mark{display:flex;align-items:center;gap:10px;min-height:0}.logo{max-width:60%;max-height:36px;object-fit:contain}.number{font-size:18px}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:24px}.card{text-align:left;padding:0;background:none;border:none}.poster{aspect-ratio:16/9;background:linear-gradient(140deg,#284b52,#18232f 70%);border-radius:12px;display:flex;flex-direction:column;padding:20px;color:#7fbaa9}.poster b{font-size:30px;color:#b1d8cd}.poster span{font-size:11px;letter-spacing:2px}.card h2{font-size:15px;margin-bottom:5px}.card p{font-size:12px;color:#91a6b4;margin-top:0}.player{padding:20px;background:#17232c;margin-bottom:30px;border-radius:12px}.heading{display:flex;justify-content:space-between;align-items:center;gap:20px}video{width:100%;max-height:70vh;background:#000}.filters{margin:20px 0}.empty{padding:40px 0;color:#91a6b4}details{border-top:1px solid #364651;padding-top:24px;margin-top:40px}details form{display:flex;flex-wrap:wrap;align-items:end;gap:12px;margin-bottom:20px}label{display:block;margin:12px 0}label input{display:block;margin-top:8px}
.channel{justify-content:space-between}.guide{list-style:none;padding:0}.guide li{padding:8px 0;border-bottom:1px solid #293741}.guide p{margin:4px 0 0;color:#91a6b4;font-size:13px}.tuner{display:flex;gap:12px;align-items:center;flex-wrap:wrap;margin:8px 0}
.recordings ul{list-style:none;padding:0}.recordings li{display:flex;gap:10px;align-items:center;flex-wrap:wrap;padding:8px 0;border-bottom:1px solid #293741}.recordings .state,.recordings .note{color:#91a6b4;font-size:13px}.small{padding:2px 8px;font-size:12px}</style>
