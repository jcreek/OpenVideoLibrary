<script lang="ts">
import {onMount,tick} from 'svelte';
import type HlsType from 'hls.js';
import LiveTV from './LiveTV.svelte';
import ActivityView from './Activity.svelte';
import SessionsView from './Sessions.svelte';
import type {Item,Library,Account,Series,MediaInfo,Lyrics,MusicAlbum,MusicArtist,MediaList,MediaListSummary,MediaListEntry,ClientCapabilities,Related,Genre,Studio,Person,PersonPage,Group} from './api.generated';
let ready=false,setup=false,logged=false,admin=false,name='',password='',error='',notice='',query='',library='',offset=0,continuing=false,favoritesOnly=false,favorite=false,stars='',section='library',seriesFilter='',season='',watchedFilter='',starsFilter='',sortOrder='',genreFilter='',studioFilter='',personFilter='',yearFrom='',yearTo='';
let people:Person[]|null=null;
// Positions in the open title's cast and crew with no image.
let noPersonImage=new Set<number>();
// Libraries whose scheduled-scan setting is being saved.
let scheduleSaving=new Set<number>();
let genres:Genre[]=[],studios:Studio[]=[];
// A year box's value as a query value: empty when cleared.
// The server compares genres ignoring ASCII case only.
const asciiLower=(s:string)=>s.replace(/[A-Z]/g,c=>c.toLowerCase());
// The genres and studios of the chosen library (or all), for the Genre and
// Studio choices.
// Each list loads on its own: one failing leaves the other, and the rest of
// the page, working. A list that failed keeps what was shown, and its
// filter, and the failure is reported.
async function loadGenres(){const chosen=library;const scope=chosen?'?library='+encodeURIComponent(chosen):'';
 const [genreResult,studioResult]=await Promise.allSettled([api('genres'+scope) as Promise<Genre[]>,api('studios'+scope) as Promise<Studio[]>]);if(chosen!==library)return;
 for(const r of [genreResult,studioResult])if(r.status==='rejected'&&!(r.reason instanceof StaleAccount))error=r.reason instanceof Error?r.reason.message:String(r.reason);
 // A name a loaded list lacks would filter out everything unseen; drop it.
 let dropped=false;
 if(genreResult.status==='fulfilled'){genres=genreResult.value;if(genreFilter&&!genres.some(g=>asciiLower(g.genre)===asciiLower(genreFilter))){genreFilter='';dropped=true;}}
 if(studioResult.status==='fulfilled'){studios=studioResult.value;if(studioFilter&&!studios.some(g=>asciiLower(g.studio)===asciiLower(studioFilter))){studioFilter='';dropped=true;}}
 if(dropped){offset=0;await load();}}
const yearValue=(v:string|number|null|undefined)=>v==null||v===''?'':String(v);
// How a range of years reads in a smart collection's name.
const yearsLabel=(from:string,to:string)=>from&&to?(from===to?from:from+'–'+to):from?from+' on':to?'Up to '+to:'';
let items:Item[]=[],libraries:Library[]=[],shows:Series[]=[],users:Account[]=[],selected:Item|null=null,related:Related|null=null,extraOf:Item|null=null,info:MediaInfo|null=null;
let video:HTMLMediaElement,hls:HlsType|undefined,session='',mode='auto',actualMode='',startOffset=0,audio=0,subtitle='off',adaptive=false,busy=false,transition=false,captionURL='',duration=0,seekTo=0;
let libraryName='',path='',kind='movie',newName='',newPassword='',grants:number[]=[],editUser:Account|null=null,resetPassword='';
let playerGeneration=0;
let playerCleanup:Promise<void>=Promise.resolve();
let pendingPlayback:Promise<void>=Promise.resolve();
let mediaAuthCheck:AbortController|undefined;
// The pending start-at-canplay listeners of the current playback start.
let startPlayback:AbortController|undefined;
let mediaProbe:AbortController|undefined;
let captionRequest:AbortController|undefined;
let retryPlaybackPosition:number|undefined;
let frameRequestedAt=0,waitingAt=0,seekRequestedAt=0;
let savedLists:MediaListSummary[]=[],activeList:MediaList|null=null,playingQueue:MediaList|null=null,newListName='',newListKind:'collection'|'playlist'|'queue'='playlist',newListShared=false,appliedQuery='',targetListID='',playbackReason='';
let liveTV=false,liveAllowed=false,editRating='',savedRating='',nfoRating='',parentalAge='',parentalBlock=false;
const parentalChoices:[number,string][]=[[0,'All ages only (G, TV-Y, U)'],[7,'Up to TV-Y7'],[10,'Up to PG and TV-PG'],[12,'Up to 12 and 12A'],[13,'Up to PG-13'],[14,'Up to TV-14'],[15,'Up to 15'],[17,'Up to R and TV-MA'],[18,'Up to NC-17 and 18']];
let editTitle='',editOverview='',tmdbID='',tmdbKind='movie',scanning=false;
let musicSelected=false;
// Account groups: every group for an administrator, else the reader's own.
let groups:Group[]=[],newGroupName='',newGroupMembers='';
const names=(text:string)=>[...new Set(text.split(',').map(n=>n.trim()).filter(Boolean))];
// The person page shown above the library while it is narrowed to a person;
// null when there is none or it could not be read.
let personPage:PersonPage|null=null,noPersonPageImage=false;
// The person's part in each title, as shown on its card.
let credits=new Map<number,string>();
$: credits=(()=>{const m=new Map<number,string>();for(const c of personPage?.credits??[]){const text=c.kind==='actor'?(c.role?'as '+c.role:'Cast'):c.kind==='director'?'Director':c.kind==='artist'?'Artist':'Writer';m.set(c.item.id,m.has(c.item.id)?m.get(c.item.id)+' · '+text:text);}return m;})();
// A picture in a photo library: shown, never played.
let photoSelected=false;
const isPhoto=(item:Item)=>libraries.some(l=>l.id===item.library_id&&l.kind==='photo');
let albums:MusicAlbum[]=[],activeAlbum:MusicAlbum|null=null;
let noArtistImage=new Set<string>(),artists:MusicArtist[]=[],activeArtist:MusicArtist|null=null,allArtistTracks=false;
function browseMusic(view:'music'|'artists'){
 section=view;activeAlbum=null;activeArtist=null;allArtistTracks=false;seriesFilter='';offset=0;
 guard(load);
}
let lyrics:Lyrics|null=null,lyricPosition=0;
$: musicSelected=!!selected&&libraries.some(l=>l.id===selected?.library_id&&l.kind==='music');
$: photoSelected=!!selected&&isPhoto(selected);
// Bumped whenever the signed-in account changes so earlier responses cannot restore its data.
let account=0;
class StaleAccount extends Error {}
class ApiError extends Error {status:number;constructor(message:string,status:number){super(message);this.status=status;}}
// A network or parse failure after the account changed is stale too: it must not replace the expiry message.
function staleFailure(owner:number){return (e:unknown)=>{throw owner!==account?new StaleAccount():e;};}
async function api(url:string,method='GET',body?:unknown,signal?:AbortSignal){const owner=account;const r=await fetch('/api/v1/'+url,{method,headers:{'Content-Type':'application/json','X-OVL-Request':'1'},body:body===undefined?undefined:JSON.stringify(body),signal}).catch(staleFailure(owner));if(owner!==account)throw new StaleAccount();
 // A signed-in 401 ends the session before its body is read, which can fail; a failed login still reads its message.
 if(r.status===401&&logged){expire();throw new ApiError(sessionEnded,401);}
 // No content: nothing to read (cancelling or deleting a recording).
 if(r.status===204)return null;
 const data=await r.json().catch(staleFailure(owner));if(owner!==account)throw new StaleAccount();if(!r.ok){if(r.status===401&&expire())throw new ApiError(sessionEnded,401);throw new ApiError(data.error||'Request failed',r.status);}return data;}
// A 401 means the session has ended: drop the account's state and stop its player and timers.
// The playback session cannot be deleted without a session, so no DELETE is sent; a late
// 401 from that request could otherwise reset an account that is signing in again.
// Returns whether a signed-in session ended (a failed login is not an expiry).
const sessionEnded='Your session has ended. Sign in again.';
function expire(){const ended=logged;session='';resetAccount();logged=false;if(ended)error=sessionEnded;return ended;}
async function guard(fn:()=>Promise<void>){error='';try{await fn()}catch(e){if(!(e instanceof StaleAccount))error=e instanceof Error?e.message:String(e)}}
let browseGeneration=0;
// Playback choices follow the account to other browsers. A failed save only
// loses the preference, so it is not reported.
// Preferences are read once per account, and saved as the loaded object with
// this player's keys changed, so other clients' keys survive.
let preferences:Record<string,unknown>|null=null,preferencesLoaded=false,preferenceSave=Promise.resolve();
async function loadPreferences(){
 if(preferencesLoaded)return;preferencesLoaded=true;
 try{preferences=await api('me/preferences');}catch(e){
  // A previous account's answer leaves this account's state alone.
  if(e instanceof StaleAccount)throw e;
  // Any other failure tries again on the next refresh.
  preferencesLoaded=false;if(e instanceof ApiError&&e.status===401)throw e;return;}
 const prefs=preferences as {playbackMode?:unknown,adaptive?:unknown};
 if(typeof prefs.playbackMode==='string'&&['auto','direct','remux','transcode'].includes(prefs.playbackMode))mode=prefs.playbackMode;if(typeof prefs.adaptive==='boolean')adaptive=prefs.adaptive;
}
// Saves run one after another, so the last change is the one stored. A save
// queued by one account is dropped if another has signed in meanwhile.
function savePreferences(){if(!preferences)return;const owner=account;const next=preferences={...preferences,playbackMode:mode,adaptive};preferenceSave=preferenceSave.then(()=>account===owner?api('me/preferences','PUT',next):undefined).catch(()=>{});}
async function load(){
 const generation=++browseGeneration;
 if(section==='artists'){
  artists=[];noArtistImage=new Set();
  const groups=await api('music/artists?'+new URLSearchParams({...(library?{library}:{}),q:query,offset:String(offset)}));
  if(generation===browseGeneration)artists=groups;
  return;
 }
 if(section==='music'){
  const group=activeAlbum||(allArtistTracks?activeArtist:null);
  if(group){
   items=[];
   const tracks=await api('music/tracks?'+new URLSearchParams({library:String(group.library_id),artist:group.artist,...(activeAlbum?{album:activeAlbum.album}:{}),offset:String(offset)}));
   if(generation===browseGeneration)items=tracks;
  }else{
   albums=[];
   const groups=await api('music/albums?'+new URLSearchParams({...(activeArtist?{library:String(activeArtist.library_id),artist:activeArtist.artist}:library?{library}:{}),q:query,offset:String(offset)}));
   if(generation===browseGeneration)albums=groups;
  }
  return;
 }
 const searched=query;
 const rows=await api('items?'+new URLSearchParams({q:query,library,offset:String(offset),continue:String(continuing),...(favoritesOnly?{favorites:'true'}:{}),...(watchedFilter?{watched:watchedFilter}:{}),...(starsFilter?{stars:starsFilter}:{}),...(genreFilter?{genre:genreFilter}:{}),...(studioFilter?{studio:studioFilter}:{}),...(personFilter?{person:personFilter}:{}),...(yearValue(yearFrom)?{year_from:yearValue(yearFrom)}:{}),...(yearValue(yearTo)?{year_to:yearValue(yearTo)}:{}),...(sortOrder&&!seriesFilter?{sort:sortOrder}:{}),series:seriesFilter,season:season==null?'':String(season)}));
 // Only a search whose results are shown counts as applied.
 if(generation===browseGeneration){items=rows;appliedQuery=searched;}
 // The person page, best effort: the library list stands without it.
 // Read again with each list, so it follows scans and access changes.
 const shown=personFilter.trim();
 if(!shown){personPage=null;return;}
 if(personPage?.name!==shown){personPage=null;noPersonPageImage=false;}
 const page=await api('people?'+new URLSearchParams({name:shown})).catch(()=>null);
 if(generation===browseGeneration&&personFilter.trim()===shown)personPage=page;
}
let loadFailed=false,statusFailed=false,signingIn=false;
let userDataReady=false,userDataBusy=false,userDataSeq=0;
// One change at a time; a failure shows the server's values again.
function setUserData(change:{Favorite?:boolean,Stars?:number|null}){
 const item=selected;if(!item||userDataBusy)return;userDataBusy=true;const token=++userDataSeq;
 const show=(d:{favorite:boolean,stars:number|null})=>{if(selected?.id===item.id){favorite=d.favorite;stars=d.stars===null?'':String(d.stars);userDataReady=true;}};
 void guard(async()=>{try{show(await api('items/'+item.id+'/user-data','PUT',change));}catch(e){await api('items/'+item.id+'/user-data').then(show,()=>{});throw e;}finally{if(token===userDataSeq){userDataBusy=false;if(selected?.id===item.id)userDataReady=true;}}});
}
async function retryLoad(){await refresh();loadFailed=false;ready=true;}
async function refresh(){const me=await api('me');admin=me.Admin;logged=true;liveTV=!!me.LiveTV;if((!liveTV&&section==='live')||(!admin&&section==='activity'))section='library';const [,loadedLibraries]=await Promise.all([loadPreferences(),api('libraries')]);libraries=loadedLibraries;shows=await api('series');await loadGenres();savedLists=await api('lists');groups=await api('groups');if(admin){users=await api('users');scanning=(await api('scan')).running;}await load();}
async function startup(){
 // Without the status answer neither the login form nor the library can be shown, so offer a retry.
 try{setup=(await api('status')).setup;}catch(e){statusFailed=true;throw e;}
 statusFailed=false;
 if(!setup){try{await refresh()}catch(e){if(e instanceof ApiError&&e.status===401){
  // A stale cookie just shows the login form; a session that ended mid-load keeps its message.
  if(error!==sessionEnded)error='';logged=false;}else if(!(e instanceof StaleAccount)){loadFailed=true;error=e instanceof Error?e.message:String(e);}}}
 ready=true;
}
onMount(()=>{guard(startup);const interval=setInterval(()=>{if(selected&&!transition&&progressPending===0)save().catch(saveFailed);if(admin&&scanning)guard(async()=>{scanning=(await api('scan')).running;if(!scanning){notice='Scan finished.';await refresh();}});},15000);return()=>{clearInterval(interval);hls?.destroy();if(captionURL)URL.revokeObjectURL(captionURL);};});
function resetAccount(){
 // The previous account's playback cleanup continues on its own; the next account must not wait for it.
 account++;browseGeneration++;playerGeneration++;listGeneration++;stopPlayer();playerCleanup=Promise.resolve();pendingPlayback=Promise.resolve();loadFailed=false;
 admin=false;scanning=false;notice='';groups=[];newGroupName='';newGroupMembers='';personPage=null;noPersonPageImage=false;query='';appliedQuery='';library='';offset=0;continuing=false;favoritesOnly=false;mode='auto';adaptive=false;preferences=null;preferencesLoaded=false;preferenceSave=Promise.resolve();favorite=false;stars='';userDataReady=false;userDataBusy=false;section='library';seriesFilter='';season='';watchedFilter='';starsFilter='';sortOrder='';genreFilter='';studioFilter='';personFilter='';people=null;yearFrom='';yearTo='';genres=[];studios=[];
 items=[];libraries=[];shows=[];users=[];selected=null;related=null;extraOf=null;info=null;lyrics=null;busy=false;transition=false;
 savedLists=[];activeList=null;playingQueue=null;targetListID='';playbackReason='';
 albums=[];activeAlbum=null;artists=[];noArtistImage=new Set();activeArtist=null;allArtistTracks=false;
 editUser=null;resetPassword='';parentalAge='';parentalBlock=false;editRating='';newName='';newPassword='';grants=[];editTitle='';editOverview='';tmdbID='';tmdbKind='movie';
 libraryName='';path='';kind='movie';newListName='';newListKind='playlist';
 frameRequestedAt=0;waitingAt=0;seekRequestedAt=0;duration=0;seekTo=0;lyricPosition=0;
}
async function login(){
 if(signingIn)return;signingIn=true;
 try{await guard(async()=>{if(setup){await api('setup','POST',{Name:name,Password:password});setup=false;}await api('login','POST',{Name:name,Password:password});password='';resetAccount();
  // The session is valid now; a failed load keeps it and offers a retry.
  try{await refresh();}catch(e){if(logged&&!(e instanceof StaleAccount))loadFailed=true;throw e;}
 });}
 finally{signingIn=false;}
}
async function signOut(){
 const owner=account;
 // Player cleanup must not prevent the logout request, and cleanup that never answers must not block it.
 await close(false).catch(()=>{});await within(pendingPlayback,cleanupWait);
 // The session may have ended meanwhile and another account signed in; leave that account alone.
 if(owner!==account)return;
 // The server does not clear the cookie on logout, so a late logout response cannot affect a new sign-in.
 await api('logout','POST');
 resetAccount();logged=false;name='';password='';
}
// Player cleanup (the playback DELETE, or a late playback request) is waited for so the next stream
// can reuse its slot, but only this long; a cleanup that never answers must not block the player.
const cleanupWait=10000;
// Allow slow inspection and remux preparation while bounding an unanswered POST.
const playbackStartTimeout=120000;
function within(p:Promise<unknown>,ms:number):Promise<void>{let timer:ReturnType<typeof setTimeout>|undefined;return Promise.race([p.then(()=>{},()=>{}),new Promise<void>(r=>{timer=setTimeout(r,ms);})]).finally(()=>clearTimeout(timer));}
// A cleanup request that is no longer waited for is aborted too, so it does not hold one of the
// browser's few connections to the server.
function cleanupRequest(url:string):Promise<void>{const controller=new AbortController();return within(api(url,'DELETE',undefined,controller.signal),cleanupWait).finally(()=>controller.abort());}
// Progress writes run one at a time, so a later save cannot undo a newer watched mark.
let progressWrites:Promise<unknown>=Promise.resolve();
let progressPending=0;
// Each tab numbers its writes, and the server ignores an older write from this tab that arrives
// late. So a write that does not answer in time can be abandoned without risking that it later
// undoes a newer one. getRandomValues works on plain HTTP, unlike randomUUID.
const progressClient=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');
let progressSequence=0;
const progressTimeout=10000;
type ProgressOrder={Client:string;Sequence:number};
function progress<T>(write:(order:ProgressOrder,signal:AbortSignal)=>Promise<T>):Promise<T>{
 const owner=account;
 const guarded=async()=>{
  if(owner!==account)throw new StaleAccount();
  const controller=new AbortController(),timer=setTimeout(()=>controller.abort(),progressTimeout);
  try{return await write({Client:progressClient,Sequence:++progressSequence},controller.signal);}
  catch(e){if(controller.signal.aborted&&owner===account)throw Error('Progress may not have been saved: the server did not answer in time.');throw e;}
  finally{clearTimeout(timer);}
 };
 progressPending++;const run=progressWrites.then(guarded,guarded);progressWrites=run.catch(()=>{}).finally(()=>{progressPending--;});return run;
}
// A failed save is reported, but it does not stop the player from moving on.
function saveFailed(e:unknown){if(!(e instanceof StaleAccount)&&logged)error=e instanceof Error?e.message:String(e);}
async function save(){
 const item=selected,element=video;
 if(item&&element&&!transition&&element.readyState>0){
  // Read the player now: close() and open() tear it down straight after calling save().
  const position=element.currentTime+startOffset,ended=element.ended;
  await progress(async(order,signal)=>{const watched=ended||item.watched;const result=await api('items/'+item.id+'/progress','PUT',{Position:position,Watched:watched,...order},signal);if(result.applied===false)return;item.position=position;item.watched=watched;if(selected===item)selected=selected;});
 }
}
function stopPlayer(){
 captionRequest?.abort();captionRequest=undefined;
 mediaProbe?.abort();mediaProbe=undefined;retryPlaybackPosition=undefined;
 mediaAuthCheck?.abort();mediaAuthCheck=undefined;
 startPlayback?.abort();startPlayback=undefined;
 transition=true;hls?.destroy();hls=undefined;
 if(video){
  const track=video.querySelector('track');
  if(track){track.track.mode='disabled';track.removeAttribute('src');}
  video.pause();video.removeAttribute('src');video.load();
 }
 const old=session;session='';
 if(captionURL){URL.revokeObjectURL(captionURL);captionURL='';}
 // Bounded here, so a DELETE that never answers does not stay in the chain and delay every later start.
 const cleanup=old?cleanupRequest('playback/'+old):Promise.resolve();
 playerCleanup=Promise.all([playerCleanup,cleanup]).then(()=>{});return playerCleanup;
}
async function close(reload=true){
 const generation=++playerGeneration,saving=save().catch(saveFailed);
 const cleanup=stopPlayer();selected=null;info=null;lyrics=null;busy=false;
 await Promise.all([within(saving,cleanupWait),cleanup]);
 if(generation===playerGeneration){transition=false;if(reload)await load();}
}
async function open(item:Item,fromQueue=false,parent:Item|null=null){
 const generation=++playerGeneration;if(!fromQueue)playingQueue=null;
 const saving=save().catch(saveFailed),cleanup=stopPlayer();
 selected={...item};extraOf=parent;if(!related?.versions.some(v=>v.id===item.id))related=null;people=null;noPersonImage=new Set();info=null;lyrics=null;lyricPosition=0;busy=true;audio=0;subtitle='off';editTitle=item.title;editOverview=item.overview;savedRating=editRating=item.official_rating_source==='manual'?item.official_rating??'':'';nfoRating=item.official_rating_source==='nfo'?item.official_rating??'':'';tmdbID='';favorite=false;stars='';userDataReady=false;userDataBusy=false;
 // A read only applies if no change has been sent since it was issued: an
 // older read finishing after a save must not undo it.
 {const issued=userDataSeq;const show=(d:{favorite:boolean,stars:number|null})=>{if(selected?.id===item.id&&!userDataBusy&&userDataSeq===issued){favorite=d.favorite;stars=d.stars===null?'':String(d.stars);userDataReady=true;}};
 // Cast and crew from the title's NFO; best effort.
 {const owner=account;api('items/'+item.id+'/people').then((r:Person[])=>{if(generation===playerGeneration&&account===owner&&selected?.id===item.id)people=r;},()=>{});}
 // Other versions and extras of a film, if it has any; best effort.
 {const owner=account;api('items/'+item.id+'/related').then((r:Related)=>{if(generation===playerGeneration&&account===owner&&selected?.id===item.id)related=r;},()=>{if(generation===playerGeneration&&selected?.id===item.id)related=null;});}
 // One retry after a transient failure; a hidden item (404) stays disabled.
 api('items/'+item.id+'/user-data').then(show,(e)=>{if(e instanceof ApiError&&e.status===404)return;setTimeout(()=>{if(selected?.id===item.id)api('items/'+item.id+'/user-data').then(show,()=>{});},1000);});}
 try{
  await Promise.all([within(saving,cleanupWait),cleanup]);if(generation!==playerGeneration)return;
  // A picture has nothing to inspect or play.
  if(isPhoto(item))return;
  const controller=new AbortController();
  mediaProbe=controller;
  const timer=setTimeout(()=>controller.abort(),30000);
  let probed:MediaInfo;
  try{probed=await api('items/'+item.id+'/probe','GET',undefined,controller.signal);}
  catch(error){
   if(generation!==playerGeneration)return;
   if(controller.signal.aborted){
    retryPlaybackPosition=item.watched?0:item.position;
    throw Error('Media inspection timed out. Try again.');
   }
   throw error;
  }finally{
   clearTimeout(timer);
   if(mediaProbe===controller)mediaProbe=undefined;
  }
  if(generation!==playerGeneration)return;
  info=probed;duration=Number(info?.format.duration)||0;
  await start(item.watched?0:item.position,generation);
 }catch(e){if(generation===playerGeneration)error=e instanceof Error?e.message:String(e);}
 finally{if(generation===playerGeneration){busy=false;transition=false;}}
}
async function start(position:number,generation=++playerGeneration){
 const item=selected;if(!item)return;
 if(duration>0&&position>=duration-.25)position=0;
 busy=true;frameRequestedAt=performance.now();waitingAt=0;
 try{
  await stopPlayer();await within(pendingPlayback,cleanupWait);if(generation!==playerGeneration)return;
  await tick();if(generation!==playerGeneration)return;
  const probe=document.createElement('video');
  const request=musicSelected?{Mode:'auto',Start:position,Capabilities:musicCapabilities()}:{Capabilities:clientCapabilities(),Mode:subtitle.startsWith('burn:')?'transcode':mode,Start:position,Audio:audio,Adaptive:adaptive,CanPlayMP4:!!probe.canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"'),...(subtitle.startsWith('burn:')?{Subtitle:Number(subtitle.slice(5))}:{})};
  if(generation!==playerGeneration)return;
  // Observe superseded responses until the deadline so known sessions can be deleted.
  // A response lost after server commit leaves cleanup to the server idle reaper.
  const controller=new AbortController();
  const timer=setTimeout(()=>controller.abort(),playbackStartTimeout);
  const creation=api('items/'+item.id+'/playback','POST',request,controller.signal)
   .catch(error=>{
    if(controller.signal.aborted)throw Error('Playback preparation timed out. Try again.');
    throw error;
   }).finally(()=>clearTimeout(timer));
  // Only the account that created the session can delete it; after a change its 401 would expire the new one.
  const owner=account;
  pendingPlayback=creation.then(async p=>{if(generation!==playerGeneration&&p.id&&owner===account)await cleanupRequest('playback/'+p.id);},()=>{});
  let p;
  try{p=await creation;}catch(error){
   if(generation!==playerGeneration)return;
   if(controller.signal.aborted)retryPlaybackPosition=position;
   throw error;
  }
  await pendingPlayback;if(generation!==playerGeneration)return;
  session=p.id||'';actualMode=p.mode;playbackReason=p.reason||'';startOffset=p.mode==='direct'?0:(typeof p.start==='number'&&Number.isFinite(p.start)?p.start:position);seekTo=position;
  await tick();if(generation!==playerGeneration)return;
  // Autoplay waits for HAVE_ENOUGH_DATA, which one fragment of an unfinished
  // playlist may never reach before the next reload. play() may start at
  // HAVE_FUTURE_DATA. A rejection is the browser's autoplay policy, as before.
  // A pause before canplay cancels it, as pause() cancels autoplay, and the
  // next start or stopPlayer() removes listeners that never fired.
  const element=video,starting=new AbortController();
  startPlayback?.abort();startPlayback=starting;
  element.addEventListener('pause',()=>starting.abort(),{signal:starting.signal});
  element.addEventListener('canplay',()=>{starting.abort();if(generation===playerGeneration&&element===video&&element.paused)void element.play().catch(()=>{});},{signal:starting.signal});
  if(p.mode!=='direct'){
   const {default:Hls}=await import('hls.js');if(generation!==playerGeneration)return;
   // Native HLS can resume copied tracks across a remux lead-in on WebKit.
   const nativeRemux=p.mode==='remux'&&navigator.vendor==='Apple Computer, Inc.'&&video.canPlayType('application/vnd.apple.mpegurl');
   if(Hls.isSupported()&&!nativeRemux){
    const instance=new Hls({startPosition:0});hls=instance;
    instance.on(Hls.Events.ERROR,(_event,data)=>{if(hls!==instance)return;if(data.response?.code===401){expire();return;}if(data.fatal)error='Playback failed: '+data.details;});
    instance.loadSource(p.url);instance.attachMedia(video);
   }else video.src=p.url;
  }else video.src=p.url;
  transition=false;if(subtitle.startsWith('text:')||subtitle==='external')await captions(generation);
 }finally{if(generation===playerGeneration){busy=false;transition=false;}}
}
async function captions(generation:number){
 const item=selected,element=video,offset=startOffset,owner=account;
 if(!item||!element)return;
 const controller=new AbortController();
 captionRequest=controller;
 const current=()=>generation===playerGeneration&&owner===account&&captionRequest===controller;
 const timer=setTimeout(()=>controller.abort(),30000);
 try{
  const external=subtitle==='external';
  const response=await fetch('/api/v1/items/'+item.id+'/subtitles',{
   method:'POST',headers:{'Content-Type':'application/json','X-OVL-Request':'1'},
   body:JSON.stringify({Index:external?0:Number(subtitle.slice(5)),External:external}),
   signal:controller.signal
  });
  if(!current())return;
  if(response.status===401&&expire())return;
  if(!response.ok){
   const failure=await response.json();
   if(current())throw Error(failure.error||'Subtitles could not be loaded.');
   return;
  }
  let vtt=await response.text();
  if(!current())return;
  if(offset)vtt=vtt.replace(/(\d{2,}):(\d{2}):(\d{2})\.(\d{3})/g,(_all,h,m,s,ms)=>{
   const t=Math.max(0,(Number(h)*3600+Number(m)*60+Number(s))*1000+Number(ms)-offset*1000);
   return [Math.floor(t/3600000),Math.floor(t/60000)%60,Math.floor(t/1000)%60]
    .map(part=>String(part).padStart(2,'0')).join(':')+'.'+String(Math.floor(t)%1000).padStart(3,'0');
  });
  await tick();
  if(!current())return;
  const track=element.querySelector('track');
  if(track){
   if(captionURL)URL.revokeObjectURL(captionURL);
   captionURL=URL.createObjectURL(new Blob([vtt],{type:'text/vtt'}));
   track.src=captionURL;
   track.track.mode='showing';
  }
 }catch(error){
  if(!current())return;
  if(controller.signal.aborted)throw Error('Subtitle loading timed out. Try applying playback settings again.');
  throw error;
 }finally{
  clearTimeout(timer);
  if(captionRequest===controller)captionRequest=undefined;
 }
}
// Native HLS may open an unfinished (EVENT) playlist near its live edge, so
// correct any initial position that differs from the session-relative target.
function metadataLoaded(){
 if(!selected)return;
 if(actualMode==='direct'){video.currentTime=seekTo;return;}
 const target=Math.max(0,seekTo-startOffset);
 if(Math.abs(video.currentTime-target)>0.05)video.currentTime=target;
}
// Native media elements do not expose an HTTP status. A failed initial load can
// precede metadata and every progress save, so check the session explicitly.
// /me is small and answers first; only a 401 may end the session. Native HLS
// then re-reads its playlist, as hls.js would, since playback can reject
// credentials that /me still accepts. Both share one bounded check.
function mediaFailed(message:string){
 if(transition||!selected||!logged)return;
 error=message;
 if(mediaAuthCheck)return;
 const controller=new AbortController();mediaAuthCheck=controller;
 const timer=setTimeout(()=>controller.abort(),cleanupWait);
 const playlist=video?.currentSrc&&new URL(video.currentSrc).pathname.endsWith('.m3u8')?video.currentSrc:'',owner=account;
 const probe=async()=>{
  await api('me','GET',undefined,controller.signal);
  if(!playlist||!logged||owner!==account)return;
  const response=await fetch(playlist,{signal:controller.signal,cache:'no-store'});
  void response.body?.cancel();
  if(response.status===401&&owner===account&&controller===mediaAuthCheck)expire();
 };
 void probe().catch(()=>{}).finally(()=>{
  clearTimeout(timer);if(mediaAuthCheck===controller)mediaAuthCheck=undefined;
 });
}
function reportPlayback(event:'first_frame'|'seek'|'stall',duration:number){if(selected)api('items/'+selected.id+'/telemetry','POST',{Event:event,DurationMs:duration,Mode:actualMode}).catch(()=>{});}
function playing(){const now=performance.now();if(frameRequestedAt){if(!musicSelected)reportPlayback('first_frame',now-frameRequestedAt);frameRequestedAt=0;}if(waitingAt){reportPlayback('stall',now-waitingAt);waitingAt=0;}if(seekRequestedAt){reportPlayback('seek',now-seekRequestedAt);seekRequestedAt=0;}}
function clientCapabilities():ClientCapabilities {
 const v=document.createElement('video');const video_codecs:string[]=[],audio_codecs:string[]=[];
 for(const [codec,mime] of [['h264','video/mp4; codecs="avc1.42E01E"'],['hevc','video/mp4; codecs="hvc1.1.6.L93.B0"'],['av1','video/mp4; codecs="av01.0.08M.08"'],['vp9','video/webm; codecs="vp9"']])if(v.canPlayType(mime))video_codecs.push(codec);
 for(const [codec,mime] of [['aac','audio/mp4; codecs="mp4a.40.2"'],['mp3','audio/mpeg'],['opus','audio/webm; codecs="opus"']])if(v.canPlayType(mime))audio_codecs.push(codec);
 // Display HDR alone does not establish browser decoding support. Stay conservative.
 return {containers:['mp4','webm'],video_codecs,audio_codecs,max_audio_channels:2,video_pixel_formats:Object.fromEntries(video_codecs.map(codec=>[codec,['yuv420p','yuvj420p']])),hdr:false};
}
async function loadLyrics(){
 const item=selected,generation=playerGeneration;
 if(!item||!musicSelected)return;
 const result=await api('items/'+item.id+'/lyrics');
 if(generation===playerGeneration)lyrics=result;
}
function musicCapabilities():ClientCapabilities {
 const element=document.createElement('audio'),containers=new Set<string>(),audio_codecs=new Set<string>();
 for(const [container,codec,mime] of [
  ['mp3','mp3','audio/mpeg'],['m4a','aac','audio/mp4; codecs="mp4a.40.2"'],['flac','flac','audio/flac'],
  ['ogg','vorbis','audio/ogg; codecs="vorbis"'],['ogg','opus','audio/ogg; codecs="opus"'],
  ['wav','pcm_s16le','audio/wav; codecs="1"']
 ])if(element.canPlayType(mime)){containers.add(container);audio_codecs.add(codec);}
 if(audio_codecs.has('aac')&&(element.canPlayType('application/vnd.apple.mpegurl')||globalThis.MediaSource?.isTypeSupported('audio/mp4; codecs="mp4a.40.2"')))containers.add('hls');
 return {containers:[...containers],video_codecs:[],audio_codecs:[...audio_codecs],max_audio_channels:2,hdr:false};
}
async function loadLists(){savedLists=await api('lists');}
// After a group changes: the groups, and the open list's sharing, read again.
async function groupsChanged(){
 groups=await api('groups');await loadLists();
 const open=activeList?.id;if(open===undefined)return;
 const list=await api('lists/'+open).catch(()=>null);
 if(activeList?.id===open)activeList=list;
}
let listGeneration=0;
async function selectList(id:number){const generation=++listGeneration,from=section;const list=await api('lists/'+id);if(generation!==listGeneration||section!==from)return;activeList=list;section='lists';}
async function writeList(list:MediaList,entries:MediaListEntry[],cursor=list.cursor){
 if(list.entries.length!==list.entry_count)throw Error('Some saved titles are unavailable. Restore access before editing this list.');
 if(!list.mine||list.smart)throw Error('Only the owner can change this list, and a smart collection has no saved titles.');
 const result=await api('lists/'+list.id,'PUT',{Kind:list.kind,Name:list.name,ItemIDs:entries.map(e=>e.item.id),Revision:list.revision,Cursor:cursor,Shared:list.shared});
 const updated={...list,revision:result.revision,cursor,entry_count:entries.length,entries:entries.map((e,position)=>({...e,position}))};
 if(activeList?.id===list.id)activeList=updated;if(playingQueue?.id===list.id)playingQueue=updated;await loadLists();return updated;
}
async function createList(){const result=await api('lists','POST',{Kind:newListKind,Name:newListName,ItemIDs:[],Shared:newListShared&&newListKind!=='queue'});newListName='';newListShared=false;await loadLists();await selectList(result.id);}
// Saves the library view's current filters as a smart collection.
async function saveSmart(){
 // The search last applied, not text still being typed.
 const rule={Query:appliedQuery.trim(),...(library?{Library:Number(library)}:{}),Series:seriesFilter,...(seriesFilter&&season!=null&&season!==''?{Season:Number(season)}:{}),Favorites:favoritesOnly,Continue:continuing,...(watchedFilter?{Watched:watchedFilter==='true'}:{}),...(starsFilter?{Stars:Number(starsFilter)}:{}),...(genreFilter?{Genre:genreFilter}:{}),...(studioFilter?{Studio:studioFilter}:{}),...(personFilter?{Person:personFilter}:{}),...(yearValue(yearFrom)?{YearFrom:Number(yearFrom)}:{}),...(yearValue(yearTo)?{YearTo:Number(yearTo)}:{}),...(sortOrder?{Sort:sortOrder}:{})};
 const named=[rule.Query&&'“'+rule.Query+'”',libraries.find(l=>String(l.id)===library)?.name,seriesFilter,favoritesOnly&&'Favourites',continuing&&'Continue playing',watchedFilter&&(watchedFilter==='true'?'Watched':'Unwatched'),starsFilter&&starsFilter+'★ and up',genreFilter,studioFilter,personFilter,yearsLabel(yearValue(yearFrom),yearValue(yearTo)),sortOrder==='added'&&'Newest first'].filter(Boolean).join(' · ');
 // Cut by characters, so no surrogate pair is split.
 const result=await api('lists','POST',{Kind:'collection',Name:Array.from('Smart: '+(named||'Everything')).slice(0,200).join(''),ItemIDs:[],Rule:rule});
 await loadLists();await selectList(result.id);
}
// Shares or unshares a list without changing its titles.
async function toggleShare(list:MediaList){
 if(!list.smart&&list.entries.length!==list.entry_count)throw Error('Some saved titles are unavailable. Restore access before changing this list.');
 const result=await api('lists/'+list.id,'PUT',{Kind:list.kind,Name:list.name,ItemIDs:list.smart?[]:list.entries.map(e=>e.item.id),Revision:list.revision,Cursor:list.cursor,Shared:!list.shared,SharedWith:[],SharedWithGroups:[],...(list.rule?{Rule:list.rule}:{})});
 if(activeList?.id===list.id)activeList={...list,revision:result.revision,shared:!list.shared,shared_with:[],shared_with_groups:[]};await loadLists();
}
// Limits a list to the named accounts and groups (comma-separated), or
// with neither shares it with every account if it was shared.
async function shareWith(list:MediaList,text:string,groupText:string){
 if(!list.smart&&list.entries.length!==list.entry_count)throw Error('Some saved titles are unavailable. Restore access before changing this list.');
 const readers=names(text),chosen=names(groupText);
 const shared=readers.length>0||chosen.length>0||list.shared;
 const result=await api('lists/'+list.id,'PUT',{Kind:list.kind,Name:list.name,ItemIDs:list.smart?[]:list.entries.map(e=>e.item.id),Revision:list.revision,Cursor:list.cursor,Shared:shared,SharedWith:readers,SharedWithGroups:chosen,...(list.rule?{Rule:list.rule}:{})});
 if(activeList?.id===list.id)activeList={...list,revision:result.revision,shared,shared_with:[...readers].sort(),shared_with_groups:[...chosen].sort()};await loadLists();
 notice=shared?sharingText(readers,chosen):'Not shared.';
}
// Who a shared list is limited to, in words.
function sharingText(readers:string[],chosen:string[]){
 const parts=[...(readers.length?[[...readers].sort().join(', ')]:[]),...(chosen.length?[(chosen.length===1?'group ':'groups ')+[...chosen].sort().join(', ')]:[])];
 return parts.length?'Shared with '+parts.join(' and ')+' only.':'Shared with every account.';
}
async function addToList(){
 const item=selected,listID=targetListID;
 if(!item||!listID)return;
 notice='';
 const list:MediaList=await api('lists/'+listID);
 if(list.kind==='collection'&&list.entries.some(e=>e.item.id===item.id)){notice='Already in this collection.';return;}
 await writeList(list,[...list.entries,{position:list.entries.length,item}]);
 notice='Added to '+list.name+'.';
}
async function moveEntry(index:number,direction:number){if(!activeList)return;const entries=[...activeList.entries],other=index+direction;if(other<0||other>=entries.length)return;[entries[index],entries[other]]=[entries[other],entries[index]];await writeList(activeList,entries,0);}
async function removeEntry(index:number){if(activeList)await writeList(activeList,activeList.entries.filter((_,i)=>i!==index),0);}
async function moveCursor(list:MediaList,cursor:number){
 const controller=new AbortController();
 const timer=setTimeout(()=>controller.abort(),cleanupWait);
 try{
  const result=await api('lists/'+list.id+'/cursor','PUT',{Revision:list.revision,Cursor:cursor},controller.signal);
  const updated:MediaList=await api('lists/'+list.id,'GET',undefined,controller.signal);
  if(updated.revision!==result.revision)throw Error('Queue changed in another client. Resume the queue to continue.');
  if(activeList?.id===list.id&&activeList.revision<=updated.revision)activeList=updated;
  void refreshCursorSummaries();
  return updated;
 }catch(error){
  if(controller.signal.aborted)throw Error('Queue update timed out. Refresh the queue before retrying.');
  throw error;
 }finally{clearTimeout(timer);}
}
let cursorSummaryRefresh:AbortController|undefined;
async function refreshCursorSummaries(){
 const owner=account;
 cursorSummaryRefresh?.abort();
 const controller=new AbortController();
 cursorSummaryRefresh=controller;
 const timer=setTimeout(()=>controller.abort(),cleanupWait);
 try{
  const summaries=await api('lists','GET',undefined,controller.signal);
  if(owner===account)savedLists=summaries;
 }catch{/* The confirmed cursor is usable even when the summary cannot refresh. */}
 finally{
  clearTimeout(timer);
  if(cursorSummaryRefresh===controller)cursorSummaryRefresh=undefined;
 }
}
// A pending cursor write must not invalidate the player that is still opening.
let entryIntent=0,pendingEntry:number|undefined;
async function playEntry(list:MediaList,entry:MediaListEntry){
 const generation=playerGeneration,intent=++entryIntent;
 pendingEntry=generation;
 const current=()=>generation===playerGeneration&&intent===entryIntent;
 let queue:MediaList|null;
 try{queue=list.kind==='queue'?await moveCursor(list,entry.position):null;}
 catch(error){if(current())throw error;return;}
 finally{if(entryIntent===intent)pendingEntry=undefined;}
 if(!current())return;
 playingQueue=queue;
 await open(entry.item,list.kind==='queue');
}
async function retryPlayback(){
 const item=selected,position=retryPlaybackPosition;
 if(!item||position===undefined||busy)return;
 if(info)await start(position);
 else await open(item,playingQueue!==null);
}
async function applyPlayback(){
 const generation=playerGeneration;await save().catch(saveFailed);if(generation!==playerGeneration)return;
 // Restart from the live playhead: if the save failed, the saved position is out of date.
 await start(video&&video.readyState>0?video.currentTime+startOffset:selected?.position||0);
}
async function ended(){
 if(transition)return;
 const generation=playerGeneration,intent=entryIntent,playing=playingQueue,manualPending=pendingEntry===generation;
 const current=()=>generation===playerGeneration&&intent===entryIntent&&playingQueue===playing;
 await save().catch(saveFailed);
 if(manualPending||!playing||!current())return;
 try{
  const queue:MediaList=await api('lists/'+playing.id);
  if(!current())return;
  if(queue.revision!==playing.revision)throw Error('Queue changed in another client. Resume the queue to continue.');
  const next=queue.entries.find(e=>e.position>queue.cursor);
  const updated=await moveCursor(queue,next?.position??queue.cursor+1);
  if(!current())return;
  playingQueue=updated;
  if(next)await open(next.item,true);else notice='Queue finished.';
 }catch(error){if(current())throw error;}
}
function textSubtitle(codec:string){return ['subrip','ass','ssa','webvtt','mov_text','text'].includes(codec);}
async function browseShow(show:Series){section='library';seriesFilter=show.name;library=String(show.library_id);season='';offset=0;await load();}
async function mark(item:Item){await progress(async(order,signal)=>{const watched=!item.watched;const result=await api('items/'+item.id+'/progress','PUT',{Position:item.position,Watched:watched,...order},signal);if(result.applied===false)return;item.watched=watched;if(selected===item)selected=selected;});await load();}
function formatTime(seconds:number){return Math.floor(seconds/3600)+':'+String(Math.floor(seconds/60)%60).padStart(2,'0')+':'+String(Math.floor(seconds)%60).padStart(2,'0');}
</script>

<svelte:head><meta name="theme-color" content="#101820"/></svelte:head>
<header><a href="/">◈ OpenVideoLibrary</a><span>Your collection. Ready to play.</span>{#if logged}<button onclick={()=>guard(signOut)}>Sign out</button>{/if}</header>
<main>
{#if error}<p role="alert" class="error">{error}{#if statusFailed} <button onclick={()=>guard(startup)}>Retry</button>{:else if loadFailed&&logged} <button onclick={()=>guard(retryLoad)}>Retry</button>{/if}</p>{/if}
{#if notice}<p role="status" class="notice">{notice}</p>{/if}
{#if !ready}<p>Opening your library…</p>{:else if !logged}
<section class="login"><p class="eyebrow">YOUR OWN MEDIA SERVER</p><h1>{setup?'Make yourself at home.':'Welcome back.'}</h1><p>{setup?'Create your administrator account to get started.':'Sign in to your library.'}</p><form onsubmit={(e)=>{e.preventDefault();login();}}><label>Username<input bind:value={name} autocomplete="username" required/></label><label>Password<input bind:value={password} type="password" autocomplete={setup?'new-password':'current-password'} minlength={setup?12:1} required/></label><button class="primary" disabled={signingIn}>{setup?'Create library':'Sign in'}</button></form></section>
{:else}
<div class="heading"><div><p class="eyebrow">AT HOME, ANYWHERE</p><h1>{activeAlbum?.album||activeArtist?.artist||seriesFilter||'Your library'}</h1></div><div class="toolbar"><button class:active={section==='library'} onclick={()=>{items=[];section='library';seriesFilter='';season='';activeAlbum=null;activeArtist=null;allArtistTracks=false;offset=0;guard(load);}}>All media</button><button class:active={section==='music'&&!activeArtist} onclick={()=>browseMusic('music')}>Music albums</button><button class:active={section==='artists'||!!activeArtist} onclick={()=>browseMusic('artists')}>Music artists</button><button class:active={section==='lists'} onclick={()=>{section='lists';activeAlbum=null;activeArtist=null;allArtistTracks=false;guard(loadLists);}}>Collections & playlists</button><button class:active={section==='series'} onclick={()=>{section='series';activeAlbum=null;activeArtist=null;allArtistTracks=false;}}>TV series</button>{#if liveTV}<button class:active={section==='live'} onclick={()=>guard(async()=>{if(selected)await close(false);section='live';activeAlbum=null;activeArtist=null;allArtistTracks=false;})}>Live TV</button>{/if}{#if admin}<button class:active={section==='activity'} onclick={()=>guard(async()=>{if(selected)await close(false);section='activity';activeAlbum=null;activeArtist=null;allArtistTracks=false;})}>Activity</button>{/if}</div></div>
{#if section!=='activity'}<form class="filters" onsubmit={(e)=>{e.preventDefault();offset=0;guard(load);}}><input aria-label="Search" placeholder="Search your library…" bind:value={query}/><select aria-label="Library" bind:value={library} onchange={(e)=>{library=e.currentTarget.value;offset=0;activeAlbum=null;activeArtist=null;allArtistTracks=false;seriesFilter='';season='';guard(load);guard(loadGenres);}}><option value="">All libraries</option>{#each libraries as l}<option value={String(l.id)}>{l.name}{l.offline?' · offline':''}</option>{/each}</select><label class="inline"><input type="checkbox" bind:checked={continuing} onchange={(e)=>{continuing=e.currentTarget.checked;offset=0;guard(load);}}/>Continue playing</label>{#if section==='library'}<label class="inline"><input type="checkbox" bind:checked={favoritesOnly} onchange={(e)=>{favoritesOnly=e.currentTarget.checked;offset=0;guard(load);}}/>Favourites only</label><select aria-label="Watched" bind:value={watchedFilter} onchange={(e)=>{watchedFilter=e.currentTarget.value;offset=0;guard(load);}}><option value="">Watched or not</option><option value="false">Unwatched</option><option value="true">Watched</option></select><select aria-label="Stars" bind:value={starsFilter} onchange={(e)=>{starsFilter=e.currentTarget.value;offset=0;guard(load);}}><option value="">Any stars</option>{#each [5,4,3,2,1] as n}<option value={String(n)}>{n===5?'5★':n+'★ and up'}</option>{/each}</select><select aria-label="Genre" bind:value={genreFilter} onchange={(e)=>{genreFilter=e.currentTarget.value;offset=0;guard(load);}}><option value="">Any genre</option>{#each genres as g}<option value={g.genre}>{g.genre}</option>{/each}</select>{#if personFilter}<button type="button" aria-label={'Clear person '+personFilter} onclick={()=>{personFilter='';offset=0;guard(load);}}>Person: {personFilter} ✕</button>{/if}{#if studios.length||studioFilter}<select aria-label="Studio" bind:value={studioFilter} onchange={(e)=>{studioFilter=e.currentTarget.value;offset=0;guard(load);}}><option value="">Any studio</option>{#each studios as g}<option value={g.studio}>{g.studio}</option>{/each}</select>{/if}<input class="year" type="number" min="1800" max="2200" aria-label="From year" placeholder="From year" bind:value={yearFrom} onchange={()=>{offset=0;guard(load);}}/><input class="year" type="number" min="1800" max="2200" aria-label="To year" placeholder="To year" bind:value={yearTo} onchange={()=>{offset=0;guard(load);}}/><select aria-label="Sort" bind:value={sortOrder} onchange={(e)=>{sortOrder=e.currentTarget.value;offset=0;guard(load);}}><option value="">A to Z</option><option value="added">Newest first</option></select>{/if}{#if section==='library'}<button type="button" onclick={()=>guard(saveSmart)}>Save as smart collection</button>{/if}<button>Search</button></form>{/if}
{#if activeArtist}<div class="toolbar"><button onclick={()=>browseMusic('artists')}>Back to artists</button>
{#if !allArtistTracks}<button onclick={()=>{activeAlbum=null;allArtistTracks=true;offset=0;guard(load);}}>All artist tracks</button>{/if}</div>{/if}
{#if activeAlbum||allArtistTracks}<button onclick={()=>{activeAlbum=null;allArtistTracks=false;offset=0;guard(load);}}>Back to albums</button>{/if}
{#if seriesFilter}<div class="toolbar"><button onclick={()=>guard(async()=>{seriesFilter='';season='';offset=0;await load();})}>All titles</button><label>Season<input type="number" min="0" bind:value={season} onchange={()=>{offset=0;guard(load);}} placeholder="All"/></label></div>{/if}
{#if selected}<section class="player"><div class="heading"><h2>{selected.title}{#if selected.official_rating}<span class="rating"><span class="hidden">Rated </span>{selected.official_rating}</span>{/if}</h2><button onclick={()=>guard(close)}>Close player</button></div>{#if retryPlaybackPosition!==undefined&&!busy}<button onclick={()=>guard(retryPlayback)}>Retry playback</button>{/if}{#if photoSelected}
{#key selected.id}<img class="photo" alt={selected.title} src={'/api/v1/items/'+selected.id+'/file'}/>{/key}
{:else if musicSelected}
{#key selected.id}<img width="160" height="160" alt="" src={'/api/v1/items/'+selected.id+'/artwork?embedded=true'} onerror={e=>{e.currentTarget.setAttribute("hidden","");}}/>{/key}
<audio aria-label="Music player" bind:this={video} ontimeupdate={()=>{lyricPosition=(video.currentTime+startOffset)*1000;}} controls autoplay onplaying={playing} onwaiting={()=>{if(!frameRequestedAt&&!transition&&!video.paused)waitingAt=performance.now();}} onloadedmetadata={metadataLoaded} onpause={()=>{if(!transition&&selected)save().catch(saveFailed);}} onended={()=>guard(ended)} onerror={()=>mediaFailed('This music track could not be played.')}></audio>
{#if info?.format.tags}{@const tags=info.format.tags}<p>{[tags.title,tags.artist,tags.album].filter(Boolean).join(' · ')}</p>
{#if tags.disc||tags.track}<p>{[tags.disc?'Disc '+tags.disc:'',tags.track?'Track '+tags.track:''].filter(Boolean).join(' · ')}</p>{/if}{/if}
{#if lyrics}
{#if lyrics.lines.length===0}<p>No local lyrics.</p>{:else}
<ol aria-label="Lyrics">{#each lyrics.lines as line,i}
<li>{#if line.time_ms!==null}
<button aria-current={lyricPosition>=line.time_ms&&(lyrics.lines[i+1]?.time_ms??Infinity)>lyricPosition?'true':undefined}
 onclick={()=>guard(async()=>{if(!video||line.time_ms===null)return;const position=line.time_ms/1000;if(actualMode==='direct')video.currentTime=Math.min(position,video.duration||Infinity);else await start(position);})}>{#if line.words?.length}{#each line.words as word}<span class:sung={lyricPosition>=word.time_ms}>{word.text}</span>{/each}{:else}{line.text}{/if}</button>
{:else}{line.text}{/if}</li>
{/each}</ol>{/if}
{:else}<button onclick={()=>guard(loadLyrics)}>Show lyrics</button>{/if}
{:else}<video bind:this={video} controls autoplay onplaying={playing} onwaiting={()=>{if(!frameRequestedAt&&!transition&&!video.paused)waitingAt=performance.now();}} onseeked={()=>{if(seekRequestedAt&&actualMode==='direct'){reportPlayback('seek',performance.now()-seekRequestedAt);seekRequestedAt=0;}}} onloadedmetadata={metadataLoaded} onpause={()=>{if(!transition&&selected)save().catch(saveFailed);}} onended={()=>guard(ended)} onerror={()=>mediaFailed('This media could not be played. Try transcoding.')}><track kind="subtitles" label="Selected subtitles" srclang="en"/></video>
<div class="toolbar"><label>Playback<select aria-label="Playback" bind:value={mode} onchange={()=>savePreferences()}><option value="auto">Automatic</option><option value="direct">Direct play</option><option value="remux">Remux</option><option value="transcode">Transcode to SDR</option></select></label><label>Audio<select aria-label="Audio" bind:value={audio}>{#each info?.streams.filter(t=>t.codec_type==='audio')||[] as t,i}<option value={i}>{t.tags?.language||'Track '+(i+1)} · {t.codec_name}</option>{/each}</select></label><label>Subtitles<select aria-label="Subtitles" bind:value={subtitle}><option value="off">Off</option><option value="external">External sibling SRT</option>{#each info?.streams.filter(t=>t.codec_type==='subtitle')||[] as t,i}<option value={(textSubtitle(t.codec_name)?'text:':'burn:')+i}>{t.tags?.language||'Track '+(i+1)} · {t.codec_name}{textSubtitle(t.codec_name)?' (text)':' (burn in)'}</option>{#if textSubtitle(t.codec_name)}<option value={'burn:'+i}>{t.tags?.language||'Track '+(i+1)} · {t.codec_name} (burn in{['ass','ssa'].includes(t.codec_name)?', preserve styling':''})</option>{/if}{/each}</select></label><label class="inline"><input type="checkbox" bind:checked={adaptive} onchange={()=>savePreferences()}/>Adaptive renditions (transcoding)</label><button disabled={busy} onclick={()=>guard(applyPlayback)}>{busy?'Preparing…':'Apply playback settings'}</button><button onclick={()=>guard(async()=>{if(selected)await mark(selected);})}>{selected.watched?'Mark unwatched':'Mark watched'}</button><button aria-pressed={favorite} disabled={!userDataReady||userDataBusy} onclick={()=>setUserData({Favorite:!favorite})}>{favorite?'Remove from favourites':'Add to favourites'}</button><label>My rating<select aria-label="My rating" bind:value={stars} disabled={!userDataReady||userDataBusy} onchange={(e)=>{const value=e.currentTarget.value;setUserData({Stars:value===''?null:Number(value)});}}><option value="">Not rated</option>{#each [1,2,3,4,5] as n}<option value={String(n)}>{'★'.repeat(n)} ({n} of 5)</option>{/each}</select></label></div>{/if}
{#if related?.versions.length}<label>Version<select aria-label="Version" value={String(selected.id)} onchange={(e)=>{const chosen=related?.versions.find(v=>String(v.id)===e.currentTarget.value);if(chosen)guard(()=>open(chosen.item,playingQueue!==null));}}>{#each related.versions as v (v.id)}<option value={String(v.id)}>{v.label||'Standard'}</option>{/each}</select></label>{/if}
{#if extraOf}<p><button onclick={()=>{const film=extraOf;if(film)guard(()=>open(film));}}>Back to {extraOf.title}</button></p>{/if}
{#if related?.extras.length}<details class="extras"><summary>Extras ({related.extras.length})</summary><ul>{#each related.extras as x (x.id)}<li><button onclick={()=>guard(()=>open(x.item,false,selected))}>{x.item.title}</button> <span class="kind">{x.kind}</span></li>{/each}</ul></details>{/if}
{#if duration>0}<label>Jump to {formatTime(Number(seekTo))} / {formatTime(duration)}<input type="range" min="0" max={duration} step="1" bind:value={seekTo} onchange={()=>guard(async()=>{seekRequestedAt=performance.now();if(actualMode==='direct')video.currentTime=Number(seekTo);else await start(Number(seekTo));})}/></label>{/if}<p>{selected.overview}</p>{#if people?.length}<details class="people"><summary>Cast &amp; crew ({people.length})</summary><ul>{#each people as person,i (i)}<li>{#if selected&&person.kind!=='artist'&&!noPersonImage.has(i)}<img class="person" alt="" loading="lazy" width="48" height="48" src={'/api/v1/items/'+selected.id+'/people/'+i+'/image'} onerror={()=>{noPersonImage=new Set(noPersonImage).add(i);}}/>{/if}<button aria-label={'Titles with '+person.name} onclick={()=>{const name=person.name;guard(async()=>{await close(false);const generation=playerGeneration;if(selected)return;
 // All of this person's titles the reader may see: other narrowing goes.
 section='library';query='';appliedQuery='';library='';seriesFilter='';season='';continuing=false;favoritesOnly=false;watchedFilter='';starsFilter='';genreFilter='';studioFilter='';yearFrom='';yearTo='';personFilter=name;offset=0;
 await loadGenres();if(generation===playerGeneration&&!selected)await load();});}}>{person.name}</button> <span class="kind">{person.kind==='actor'?(person.role?'as '+person.role:'Cast'):person.kind==='director'?'Director':person.kind==='artist'?'Artist':'Writer'}</span></li>{/each}</ul></details>{/if}<p role="status">{playbackReason}</p><div class="toolbar"><label>Add to list<select aria-label="Add to list" bind:value={targetListID}><option value="">Choose a collection, playlist or queue</option>{#each savedLists.filter(l=>l.mine&&!l.smart) as l}<option value={l.id}>{l.name} · {l.kind}</option>{/each}</select></label><button disabled={!targetListID} onclick={()=>guard(addToList)}>Add title</button></div>
{#if admin}<details><summary>Edit title and metadata</summary><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{const item=selected;if(!item)return;const title=editTitle,overview=editOverview,rating=editRating.trim();const result=await api('items/'+item.id,'PATCH',rating===savedRating?{Title:title,Overview:overview}:{Title:title,Overview:overview,OfficialRating:rating});if(selected?.id!==item.id)return;selected.title=title;selected.overview=overview;selected.official_rating=result.official_rating??null;selected.official_rating_source=result.official_rating_source??null;savedRating=editRating=result.official_rating_source==='manual'?result.official_rating??'':'';nfoRating=result.official_rating_source==='nfo'?result.official_rating??'':'';await load();notice='Metadata saved.';});}}><label>Title<input bind:value={editTitle} required/></label><label>Overview<textarea bind:value={editOverview}></textarea></label><label>Official rating<input bind:value={editRating} maxlength="32" placeholder={nfoRating?`From the NFO: ${nfoRating}`:'For example PG-13 or TV-MA; empty uses the NFO\'s'}/></label><button>Save metadata</button></form>{#if !musicSelected}<form onsubmit={(e)=>{e.preventDefault();guard(async()=>{const item=selected;if(!item)return;const result=await api('items/'+item.id+'/match','POST',{ID:Number(tmdbID),Kind:tmdbKind});if(selected?.id!==item.id)return;selected.title=editTitle=result.title;selected.overview=editOverview=result.overview;await load();notice='TMDB metadata imported.';});}}><label>TMDB ID<input bind:value={tmdbID} type="number" min="1" required/></label><select bind:value={tmdbKind} aria-label="TMDB media type"><option value="movie">Movie</option><option value="tv">TV series</option></select><button>Match TMDB title</button></form>{/if}</details>{/if}
</section>{/if}
{#if section==='lists'}<section><h2>Collections, playlists & queues</h2><form class="toolbar" onsubmit={(e)=>{e.preventDefault();guard(createList);}}><label>List name<input bind:value={newListName} maxlength="200" required/></label><label>List type<select aria-label="List type" bind:value={newListKind}><option value="collection">Collection</option><option value="playlist">Playlist</option><option value="queue">Playback queue</option></select></label><label class="inline"><input type="checkbox" bind:checked={newListShared} disabled={newListKind==='queue'}/>Share with everyone</label><button>Create list</button></form><p>Shared lists show each account only the titles it may watch. To make a smart collection, set filters in the library and choose “Save as smart collection”.</p><div class="toolbar">{#each savedLists as l}<button onclick={()=>guard(()=>selectList(l.id))}>{l.name} · {l.smart?'smart collection':l.kind}{l.shared?(l.mine?' · shared':' · shared by '+l.owner):''}</button>{/each}</div>
{#if activeList}<h3>{activeList.name}</h3>{#if activeList.kind==='queue'}<button disabled={!activeList.entries.some(e=>e.position>=activeList!.cursor)} onclick={()=>guard(async()=>{if(!activeList)return;const entry=activeList.entries.find(e=>e.position>=activeList!.cursor);if(entry)await playEntry(activeList,entry);})}>Resume queue</button>{/if}<p>Only currently accessible titles are shown.{#if activeList.smart} A smart collection shows up to 200 titles matching its filters for whoever opens it.{/if}{#if !activeList.mine} Shared by {activeList.owner}; only they can change it.{/if}</p>{#if activeList.mine}{#if activeList.kind!=='queue'}<button aria-pressed={activeList.shared} aria-describedby={activeList.shared?undefined:'share-hint'} onclick={()=>guard(async()=>{if(activeList)await toggleShare(activeList);})}>{activeList.shared?'Stop sharing':'Share with everyone'}</button>{#if !activeList.shared}<span id="share-hint" class="hint">Sharing shows your account name to every account.</span>{/if}
<form class="inline" onsubmit={(e)=>{e.preventDefault();const form=new FormData(e.currentTarget);const text=String(form.get('readers')??''),groupText=String(form.get('groups')??'');guard(async()=>{if(activeList)await shareWith(activeList,text,groupText);});}}>{#key activeList.id+':'+activeList.revision}<label>Share only with<input name="readers" placeholder="Account names, separated by commas" value={activeList.shared_with.join(', ')}/></label><label>Groups<input name="groups" list="group-names" placeholder={groups.length?'Group names, separated by commas':'You are in no groups'} value={activeList.shared_with_groups.join(', ')}/></label><datalist id="group-names">{#each groups as g}<option value={g.name}></option>{/each}</datalist>{/key}<button>Save sharing</button></form>{#if activeList.shared}<span class="hint">{sharingText(activeList.shared_with,activeList.shared_with_groups)}</span>{/if}{/if}<button onclick={()=>guard(async()=>{if(!activeList)return;const list=activeList;await api('lists/'+list.id,'DELETE');activeList=null;if(playingQueue?.id===list.id)playingQueue=null;await loadLists();})}>Delete list</button>{/if}{#if activeList.entries.length===0}<p>{activeList.smart?'No titles match these filters.':activeList.mine?'Open a title from your library and use “Add to list”.':'No titles you can watch.'}</p>{/if}<ol>{#each activeList.entries as entry,index}<li class="toolbar"><span>{entry.item.title}</span><button onclick={()=>guard(async()=>{if(activeList)await playEntry(activeList,entry);})}>Play{activeList.kind==='queue'?' queue from here':''}</button>{#if activeList.mine&&!activeList.smart}<button aria-label={'Move '+entry.item.title+' up'} disabled={index===0} onclick={()=>guard(()=>moveEntry(index,-1))}>↑</button><button aria-label={'Move '+entry.item.title+' down'} disabled={index===activeList.entries.length-1} onclick={()=>guard(()=>moveEntry(index,1))}>↓</button><button onclick={()=>guard(()=>removeEntry(index))}>Remove</button>{/if}</li>{/each}</ol>{/if}</section>
{:else if section==='artists'}
<div class="grid">{#each artists as artist (artist.library_id+'\n'+artist.artist)}<button class="show" onclick={()=>{activeArtist=artist;section='music';query='';offset=0;guard(load);}}>
{#if !noArtistImage.has(artist.library_id+'\n'+artist.artist)}<img class="artist" alt="" loading="lazy" src={'/api/v1/music/artists/image?'+new URLSearchParams({library:String(artist.library_id),artist:artist.artist})} onerror={()=>{noArtistImage=new Set(noArtistImage).add(artist.library_id+'\n'+artist.artist);}}/>{/if}<span class="eyebrow">ARTIST</span><h2>{artist.artist}</h2><p>{artist.albums} albums · {artist.tracks} tracks</p></button>{/each}</div>
{#if artists.length===0}<p>No indexed artists found.</p>{/if}
<nav><button disabled={offset===0} onclick={()=>{offset=Math.max(0,offset-100);guard(load);}}>Previous</button><button disabled={artists.length<100} onclick={()=>{offset+=100;guard(load);}}>Next</button></nav>
{:else if section==='music'&&!activeAlbum&&!allArtistTracks}
<div class="grid">{#each albums as album}<button class="show" onclick={()=>{activeAlbum=album;offset=0;guard(load);}}>
<span class="eyebrow">ALBUM</span><h2>{album.album}</h2><p>{album.artist||'Unknown artist'} · {album.tracks} tracks</p></button>{/each}</div>
{#if albums.length===0}<p>No indexed albums found.</p>{/if}
<nav><button disabled={offset===0} onclick={()=>{offset=Math.max(0,offset-100);guard(load);}}>Previous</button><button disabled={albums.length<100} onclick={()=>{offset+=100;guard(load);}}>Next</button></nav>
{:else if section==='live'}<LiveTV {api} {admin} {guard}/>{:else if section==='activity'&&admin}<ActivityView {api} {guard}/>{:else if section==='series'}<div class="grid">{#each shows.filter(s=>!library||String(s.library_id)===String(library)).filter(s=>s.name.toLowerCase().includes(query.toLowerCase())) as show}<button class="show" onclick={()=>guard(()=>browseShow(show))}><span class="eyebrow">TV SERIES</span><h2>{show.name}</h2><p>{show.seasons} seasons · {show.episodes} episodes · {show.watched} watched</p></button>{/each}</div>{:else}{#if personFilter&&personPage?.name===personFilter.trim()}<section class="person-page" aria-label={'About '+personPage.name}>{#if !noPersonPageImage}<img alt="" width="96" height="96" src={'/api/v1/people/image?'+new URLSearchParams({name:personPage.name})} onerror={()=>{noPersonPageImage=true;}}/>{/if}<div><h2>{personPage.name}</h2><p>{credits.size===1?'1 title':credits.size+' titles'} you can see{personPage.credits.length>=500?', and perhaps more':''}</p></div></section>{/if}<div class="grid">{#each items as item}<button class="card" onclick={()=>open(item)}><div class="poster" style:background-image={"linear-gradient(0deg,rgba(0,0,0,.6),transparent),url(/api/v1/items/"+item.id+"/artwork)"}><span>{libraries.some(l=>l.id===item.library_id&&l.kind==='music')?'MUSIC':isPhoto(item)?'PHOTO':libraries.some(l=>l.id===item.library_id&&l.kind==='musicvideo')?'MUSIC VIDEO':item.series?'TV':'FILM'}</span>{#if !isPhoto(item)}<b>▶</b>{/if}{#if item.watched}<span>WATCHED</span>{/if}</div><h2>{item.title}</h2>{#if credits.has(item.id)}<p class="credit">{credits.get(item.id)}</p>{/if}{#if item.series}<p>{item.series} · S{item.season} E{item.episode}</p>{:else if isPhoto(item)}<p>Picture</p>{:else}<p>{item.year?item.year+' · ':''}{item.position>0?'Continue watching':'Ready to play'}</p>{/if}</button>{/each}</div>
{#if items.length===0}<section class="empty"><h2>{libraries.length?'No titles found.':'Bring your collection.'}</h2><p>{libraries.length?'Try another search, or scan your libraries.':'Add a media folder below, then start a scan.'}</p></section>{/if}
<nav><button disabled={offset===0} onclick={()=>{offset=Math.max(0,offset-100);guard(load);}}>Previous</button><button disabled={items.length<100} onclick={()=>{offset+=100;guard(load);}}>Next</button></nav>{/if}
<SessionsView {api} {guard}/>
{#if admin}<details><summary>Manage libraries</summary><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{await api('libraries','POST',{Name:libraryName,Path:path,Kind:kind});libraryName='';path='';await refresh();});}}><label>Name<input bind:value={libraryName} required/></label><label>Server folder<input bind:value={path} placeholder="/media/movies" required/></label><select bind:value={kind} aria-label="Media type"><option value="movie">Movies</option><option value="tv">TV shows</option><option value="music">Music</option><option value="photo">Photos</option><option value="musicvideo">Music videos</option></select><button>Add library</button></form><button disabled={scanning} onclick={()=>guard(async()=>{await api('scan','POST');scanning=true;notice='Scan started.';})}>{scanning?'Scanning…':'Scan libraries'}</button><button onclick={()=>guard(refresh)}>Refresh library</button>
<ul class="libraries" aria-label="Libraries">{#each libraries as l (l.id)}<li>{l.name} <label class="inline"><input type="checkbox" checked={l.scheduled} disabled={scheduleSaving.has(l.id)} onchange={(e)=>{const box=e.currentTarget,want=box.checked;scheduleSaving=new Set(scheduleSaving).add(l.id);guard(async()=>{try{const r=await api('libraries/'+l.id+'/schedule','PUT',{Scheduled:want});l.scheduled=r.scheduled;libraries=libraries;}catch(error){box.checked=l.scheduled;throw error;}finally{const next=new Set(scheduleSaving);next.delete(l.id);scheduleSaving=next;}});}}/>In scheduled scans</label> <button disabled={scanning} aria-label={'Scan '+l.name} onclick={()=>guard(async()=>{await api('libraries/'+l.id+'/scan','POST');scanning=true;notice='Scan of '+l.name+' started.';})}>Scan</button></li>{/each}</ul></details>
<details><summary>Manage accounts</summary><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{await api('users','POST',{Name:newName,Password:newPassword,Libraries:grants});newName='';newPassword='';grants=[];users=await api('users');notice='Viewer created.';});}}><label>Username<input bind:value={newName} autocomplete="off" required/></label><label>Initial password<input type="password" bind:value={newPassword} minlength="12" required autocomplete="new-password"/></label><fieldset><legend>Allowed libraries</legend>{#each libraries as l}<label class="inline"><input type="checkbox" bind:group={grants} value={l.id}/>{l.name}</label>{/each}</fieldset><button>Create viewer</button></form><div class="toolbar">{#each users as u}<button onclick={()=>{editUser={...u,libraries:[...u.libraries]};resetPassword='';parentalAge=u.parental.max_age===null?'':String(u.parental.max_age);parentalBlock=u.parental.block_unrated;liveAllowed=u.live_tv;}}>{u.name}{u.admin?' (administrator)':''}</button>{/each}</div>
{#if editUser}<h3>{editUser.name}</h3><p><button type="button" onclick={()=>guard(async()=>{if(!editUser)return;const account=editUser;const done=await api('users/'+account.id+'/sessions','DELETE');notice=`Signed ${account.name} out of ${done.signed_out} ${done.signed_out===1?'session':'sessions'}.`;
 // Your own account included: this page's session has ended too.
 await api('me').catch(()=>{});})}>Sign {editUser.name} out everywhere</button></p>{#if !editUser.admin}<form onsubmit={(e)=>{e.preventDefault();guard(async()=>{if(!editUser)return;await api('users/'+editUser.id+'/access','PUT',{Libraries:editUser.libraries});users=await api('users');notice='Library access updated.';});}}><fieldset><legend>Allowed libraries</legend>{#each libraries as l}<label class="inline"><input type="checkbox" bind:group={editUser.libraries} value={l.id}/>{l.name}</label>{/each}</fieldset><button>Save access</button></form><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{if(!editUser)return;await api('users/'+editUser.id+'/parental','PUT',{MaxAge:parentalAge===''?null:Number(parentalAge),BlockUnrated:parentalBlock});users=await api('users');notice='Parental limit updated.';});}}><label>Parental limit<select aria-label="Parental limit" bind:value={parentalAge}><option value="">No age limit</option>{#each parentalChoices as [age,label]}<option value={String(age)}>{label}</option>{/each}</select></label><label class="inline"><input type="checkbox" bind:checked={parentalBlock}/>Hide unrated titles</label><button>Save parental limit</button></form><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{if(!editUser)return;await api('users/'+editUser.id+'/livetv','PUT',{Allowed:liveAllowed});users=await api('users');notice='Live TV access updated.';});}}><label class="inline"><input type="checkbox" bind:checked={liveAllowed}/>Allow Live TV</label><button>Save Live TV access</button></form>{/if}<form onsubmit={(e)=>{e.preventDefault();guard(async()=>{if(!editUser)return;await api('users/'+editUser.id+'/password','POST',{Password:resetPassword});resetPassword='';notice='Password changed; existing sessions revoked.';});}}><label>New password<input type="password" bind:value={resetPassword} minlength="12" required autocomplete="new-password"/></label><button>Reset password</button></form>{/if}
</details>
<details><summary>Account groups</summary><p>A list can be shared with a group. Its members read it for as long as they are in the group.</p><form onsubmit={(e)=>{e.preventDefault();guard(async()=>{await api('groups','POST',{Name:newGroupName.trim(),Members:names(newGroupMembers)});newGroupName='';newGroupMembers='';await groupsChanged();notice='Group created.';});}}><label>Group name<input bind:value={newGroupName} maxlength="64" required/></label><label>Members<input bind:value={newGroupMembers} placeholder="Account names, separated by commas"/></label><button>Create group</button></form>
<ul>{#each groups as g (g.id)}<li><form class="inline" onsubmit={(e)=>{e.preventDefault();const members=String(new FormData(e.currentTarget).get('members')??'');guard(async()=>{await api('groups/'+g.id,'PUT',{Name:g.name,Members:names(members)});await groupsChanged();notice='Group '+g.name+' saved.';});}}><label>{g.name} members<input name="members" value={g.members.join(', ')}/></label><button>Save {g.name}</button></form><button onclick={()=>guard(async()=>{await api('groups/'+g.id,'DELETE');await groupsChanged();notice='Group '+g.name+' removed.';})}>Remove {g.name}</button></li>{/each}</ul>{#if groups.length===0}<p>No groups yet.</p>{/if}</details>{/if}
{/if}
</main>
<style>
:global(*){box-sizing:border-box}:global(body){margin:0;background:#101820;color:#eaf0f5;font:15px system-ui,sans-serif}:global(button),:global(input),:global(select),:global(textarea){font:inherit;border:1px solid #364651;border-radius:8px;background:#1c2933;color:inherit;padding:12px}:global(button){cursor:pointer}:global(button:hover){border-color:#6de0bd}:global(button:disabled){opacity:.4;cursor:default}:global(input:focus){outline:2px solid #6de0bd}:global(a){color:inherit;text-decoration:none}header{display:flex;gap:30px;align-items:center;padding:24px 5vw;border-bottom:1px solid #293741}header a{font-weight:750;font-size:22px}header span{flex:1;color:#91a6b4}main{max-width:1500px;margin:auto;padding:40px 5vw}h1{font-size:clamp(32px,5vw,52px);letter-spacing:-2px;margin:8px 0 28px}.eyebrow{font-size:11px;font-weight:700;letter-spacing:3px;color:#6de0bd}.heading{display:flex;justify-content:space-between;align-items:center;gap:20px}.filters{display:flex;gap:12px;flex-wrap:wrap;margin:20px 0 32px}.filters>input{flex:1;min-width:220px}button[aria-current=true] .sung{text-decoration:underline;text-underline-offset:4px}.artist{display:block;width:100%;aspect-ratio:1;object-fit:cover;border-radius:12px;margin-bottom:12px}.filters>input.year{flex:0 0 auto;width:130px;min-width:0}.inline{display:flex;align-items:center;gap:8px}.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:24px}.card{text-align:left;padding:0;background:none;border:none}.poster{aspect-ratio:2/3;background:linear-gradient(140deg,#284b52,#18232f 70%);border-radius:12px;display:flex;flex-direction:column;justify-content:space-between;padding:20px;color:#7fbaa9}.poster{background-size:cover;background-position:center}.poster b{align-self:center;font-size:35px;color:#b1d8cd}.poster span{font-size:11px;letter-spacing:2px}.card h2{font-size:15px;margin-bottom:5px}.card p{font-size:12px;color:#91a6b4;margin-top:0}.login{max-width:440px;margin:8vh auto}label{display:block;margin:12px 0}label input{display:block;width:100%;margin-top:8px}.inline input{width:auto;margin:0}.primary{background:#6de0bd;color:#10251d;width:100%;font-weight:700;margin-top:16px}.error{background:#493031;padding:16px;border-radius:8px}.player{padding:20px;background:#17232c;margin-bottom:30px;border-radius:12px}.person-page{display:flex;gap:16px;align-items:center;margin:0 0 16px}.person-page img{width:96px;height:96px;border-radius:50%;object-fit:cover;background:#223}.person-page h2{margin:0}.credit{color:#9fb3c8;margin:0}.photo{display:block;max-width:100%;max-height:80vh;margin:0 auto;object-fit:contain;background:#000}video{width:100%;max-height:70vh;aspect-ratio:auto 16/9;background:#000}details{border-top:1px solid #364651;padding-top:24px;margin-top:40px}details form{display:flex;flex-wrap:wrap;align-items:end;gap:12px;margin-bottom:20px}nav{display:flex;gap:12px;margin-top:30px}.empty{padding:60px 0;color:#91a6b4}.hidden{position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap}.rating{display:inline-block;margin-left:12px;padding:2px 8px;border:1px solid #91a6b4;border-radius:4px;font-size:13px;font-weight:600;color:#c9d6df;vertical-align:middle}@media(max-width:600px){header span{display:none}header{justify-content:space-between}.heading{align-items:start;flex-direction:column}.grid{grid-template-columns:repeat(2,1fr)}main{padding-top:24px}}
.toolbar{display:flex;flex-wrap:wrap;align-items:center;gap:12px}.toolbar label{font-size:13px}.toolbar select{display:block;margin-top:8px}.notice{padding:12px;border-left:3px solid #6de0bd;background:#19302c}.show{padding:24px;text-align:left}.show h2{font-size:20px}.show p{font-size:13px;color:#91a6b4}.active{border-color:#6de0bd}textarea{display:block;min-height:100px;width:100%;margin-top:8px}fieldset{border:1px solid #364651;border-radius:8px}input[type=range]{width:100%}.player details form label{flex:1;min-width:200px}.extras ul{padding-left:20px}.extras .kind{color:#91a6b4;font-size:13px}.person{width:48px;height:48px;object-fit:cover;border-radius:50%;vertical-align:middle;margin-right:8px}</style>
