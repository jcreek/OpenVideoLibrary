import {test,expect,type Route,type Page,type Cookie,type BrowserContext} from '@playwright/test';
import {spawn,execFileSync,type ChildProcess} from 'node:child_process';
import {mkdtempSync,mkdirSync,rmSync,writeFileSync,copyFileSync,renameSync,readdirSync,readFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
let server:ChildProcess,root:string,media:string,music:string,photos:string,videos:string,serverLog='';
test.afterEach(async({},testInfo)=>{if(testInfo.status!==testInfo.expectedStatus)await testInfo.attach('server-log',{body:serverLog,contentType:'text/plain'});});
test.beforeEach(async({browser},testInfo)=>{testInfo.annotations.push({type:'browser-version',description:browser.version()});});
const username='browser-admin',password='browser-test-password-123';
// The server allows 20 sign-ins a minute from one address, so tests reuse a session that is still valid.
let sessionCookie:Cookie|undefined;
async function signIn(page:Page){
 const headers={'X-OVL-Request':'1'};
 if(sessionCookie){await page.context().addCookies([sessionCookie]);if((await page.request.get('/api/v1/me',{headers})).ok()){await resetPreferences(page);return;}await page.context().clearCookies();}
 expect((await page.request.post('/api/v1/login',{headers,data:{Name:username,Password:password}})).status()).toBe(200);
 sessionCookie=(await page.context().cookies()).find(c=>c.name==='ovl_session');
 await resetPreferences(page);
}
// The player saves its mode to the shared account; each test starts from the defaults.
async function resetPreferences(page:Page){
 expect((await page.request.put('/api/v1/me/preferences',{headers:{'X-OVL-Request':'1'},data:{}})).status()).toBe(200);
}
test.beforeAll(async()=>{
 root=mkdtempSync(join(process.env.OVL_TEST_TMP||tmpdir(),'ovl-browser-'));media=join(root,'media');mkdirSync(media);mkdirSync(join(root,'recordings'));
 writeFileSync(join(media,'Example.S01E01.srt'),'1\n00:00:00,000 --> 00:00:04,000\nA local subtitle\n');
 execFileSync('ffmpeg',['-nostdin','-v','error','-f','lavfi','-i','testsrc2=size=640x360:rate=24','-f','lavfi','-i','sine=frequency=440','-i',join(media,'Example.S01E01.srt'),'-t','12','-c:v','libx264','-preset','ultrafast','-g','48','-sc_threshold','0','-c:a','aac','-c:s','mov_text',join(media,'Example.S01E01.mp4')]);
 copyFileSync(join(media,'Example.S01E01.mp4'),join(media,'Example.S01E02.mp4'));
 // A year and a genre, with no title, so the episode keeps its name.
 writeFileSync(join(media,'Example.S01E02.nfo'),'<episodedetails><year>1999</year><genre>Fixture Mystery</genre><studio>Fixture Studio</studio><actor><name>Fixture Actor</name><role>Detective</role></actor></episodedetails>');

 music=join(root,'music');mkdirSync(music);
 execFileSync('ffmpeg',['-nostdin','-v','error','-f','lavfi','-i','sine=frequency=440','-t','4',
  '-c:a','libmp3lame','-metadata','artist=Fixture Artist','-metadata','album=Fixture Album',join(music,'First track.mp3')]);
 execFileSync('ffmpeg',['-nostdin','-v','error','-f','lavfi','-i','color=red:size=32x32','-frames:v','1','-threads','1',join(music,'cover.png')]);
 // A local image for the episode's actor, as Kodi keeps it.
 mkdirSync(join(media,'.actors'));copyFileSync(join(music,'cover.png'),join(media,'.actors','Fixture_Actor.png'));
 const embedded=join(music,'embedded');mkdirSync(embedded);
 execFileSync('ffmpeg',['-nostdin','-v','error','-i',join(music,'First track.mp3'),'-i',join(music,'cover.png'),
  '-map','0:a:0','-map','1:v:0','-c','copy','-disposition:v','attached_pic',join(embedded,'Second track.mp3')]);
 videos=join(root,'videos');mkdirSync(videos);copyFileSync(join(media,'Example.S01E01.mp4'),join(videos,'Fixture Song.mp4'));
 writeFileSync(join(videos,'Fixture Song.nfo'),'<musicvideo><title>Fixture Song</title><artist>Fixture Band</artist></musicvideo>');
 photos=join(root,'photos');mkdirSync(join(photos,'Holiday'),{recursive:true});
 execFileSync('ffmpeg',['-nostdin','-v','error','-f','lavfi','-i','color=blue:size=64x48','-frames:v','1','-threads','1',join(photos,'Holiday','Fixture beach.png')]);
 writeFileSync(join(music,'First track.lrc'),'[00:00.10]Opening line\n[00:01.50]Jump here\n[00:01.50]<00:01.40>Word <00:02.40>by word\n[offset:+500]\n');

 server=spawn(resolve('../bin/ovl'),[],{env:{...process.env,OVL_DATA:join(root,'data'),OVL_WEB:resolve('dist'),OVL_MIN_FREE_BYTES:'1048576',OVL_TRANSCODE_BYTES:'16777216',OVL_LISTEN:'127.0.0.1:18096',OVL_RECORDINGS:join(root,'recordings'),OVL_ACCELERATOR:'cpu',OVL_SECURE_COOKIES:'false'},stdio:'pipe'});
 serverLog='';for(const stream of [server.stdout,server.stderr])stream?.on('data',chunk=>{serverLog=(serverLog+chunk.toString()).slice(-65536);});
 let ready=false;for(let i=0;i<100;i++){try{if((await fetch('http://127.0.0.1:18096/api/v1/status')).ok){ready=true;break;}}catch{}await new Promise(r=>setTimeout(r,50));}if(!ready)throw Error('test server did not start');
});
test.afterAll(async()=>{
 try{
  // A server that already exited never emits another exit event.
  if(server&&server.exitCode===null&&server.signalCode===null){const exit=new Promise<void>(r=>server.once('exit',()=>r()));server.kill('SIGTERM');await exit;}
 }finally{rmSync(root,{recursive:true,force:true});}
});
test('household workflow and viewer authorization',async({page,browserName})=>{
 await page.goto('/');await page.getByLabel('Username',{exact:true}).fill(username);await page.getByLabel('Password',{exact:true}).fill(password);
 // A login failure after setup succeeded must retry the login, not setup.
 await page.route('**/api/v1/login',route=>route.fulfill({status:503,contentType:'application/json',body:JSON.stringify({error:'login unavailable'})}),{times:1});
 await page.getByRole('button',{name:'Create library',exact:true}).click();await expect(page.getByRole('alert')).toHaveText('login unavailable');
 await page.getByLabel('Password',{exact:true}).fill(password);
 await page.evaluate(()=>{
  const original=window.fetch;
  document.body.dataset.loginCalls='0';
  window.fetch=(input,init)=>{
   if(typeof input==='string'&&input.endsWith('/login')){
    document.body.dataset.loginCalls=String(Number(document.body.dataset.loginCalls)+1);
   }
   return original(input,init);
  };
 });
 let releaseLogin!:()=>void;
 const loginGate=new Promise<void>(resolve=>releaseLogin=resolve);
 await page.route('**/api/v1/login',async route=>{
  await loginGate;
  await route.continue();
 });
 const signInButton=page.getByRole('button',{name:'Sign in',exact:true});
 try{
  await signInButton.click();
  await expect(signInButton).toBeDisabled();
  // Submit directly to exercise the handler even with a disabled button.
  expect(await signInButton.evaluate(button=>
   button.closest('form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}))
  )).toBe(false);
  await expect(page.locator('body')).toHaveAttribute('data-login-calls','1');
 }finally{releaseLogin();}
 await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.unroute('**/api/v1/login');
 await page.getByText('Manage libraries',{exact:true}).click();await page.getByLabel('Name',{exact:true}).fill('Test TV');await page.getByLabel('Server folder').fill(media);await page.getByLabel('Media type').selectOption('tv');await page.getByRole('button',{name:'Add library',exact:true}).click();
 const scanStarted=page.waitForResponse(r=>r.url().endsWith('/api/v1/scan')&&r.request().method()==='POST');
 await page.getByRole('button',{name:'Scan libraries',exact:true}).click();expect((await scanStarted).status()).toBe(202);
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 await page.getByRole('button',{name:'Refresh library',exact:true}).click();await expect(page.getByRole('heading',{name:'Example S01E01',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'TV series',exact:true}).click();await page.getByRole('button',{name:/TV SERIES Example/}).click();await expect(page.getByRole('heading',{name:'Example',exact:true})).toBeVisible();
 await page.getByRole('button',{name:/TV ▶ Example S01E01/}).click();await expect(page.getByLabel('Audio',{exact:true}).locator('option')).toHaveCount(1);
 // Engine codec support differs; run transcoding and validate media readiness where H.264 is supported.
 await page.getByLabel('Playback',{exact:true}).selectOption('transcode');await page.getByRole('button',{name:'Apply playback settings'}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await expect(page.getByLabel('Subtitles',{exact:true}).locator('option[value="burn:0"]')).toContainText('burn in');
 await page.getByLabel('Playback',{exact:true}).selectOption('direct');
 await page.getByLabel('Subtitles',{exact:true}).selectOption('burn:0');
 const burned=page.waitForRequest(r=>r.url().endsWith('/playback')&&r.method()==='POST'&&r.postDataJSON().Subtitle===0);
 await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 const burnRequest=(await burned).postDataJSON();
 expect(burnRequest.Mode).toBe('transcode');
 expect(burnRequest.Capabilities.max_audio_channels).toBe(2);
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 // A progress save still in flight must not undo a later Mark watched.
 let releaseSave=()=>{};const saveGate=new Promise<void>(r=>{releaseSave=r;});let saveSeen=()=>{};const saveHeld=new Promise<void>(r=>{saveSeen=r;});let saveSent=()=>{};const saveDone=new Promise<void>(r=>{saveSent=r;});
 // The held save reaches the server only after release, so an unserialized mark would land first.
 await page.route('**/api/v1/items/*/progress',async route=>{saveSeen();await saveGate;const response=await route.fetch();await route.fulfill({response});saveSent();},{times:1});
 const marked=page.waitForResponse(r=>r.url().endsWith('/progress')&&r.request().method()==='PUT'&&r.request().postDataJSON().Watched===true);
 const applied=page.waitForRequest(r=>r.url().endsWith('/playback')&&r.method()==='POST');
 await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();await saveHeld;
 await page.getByRole('button',{name:'Mark watched',exact:true}).click();await page.evaluate(()=>new Promise(r=>setTimeout(r,250)));releaseSave();await saveDone;await marked;await applied;await page.evaluate(()=>new Promise(r=>setTimeout(r,250)));
 // Check once, without retrying: the 12-second fixture ending later would also mark it watched.
 expect(await page.getByRole('button',{name:'Mark unwatched',exact:true}).count()).toBe(1);
 expect((await (await page.request.get('/api/v1/items')).json()).find((i:{title:string})=>i.title==='Example S01E01')?.watched).toBeTruthy();
 await page.getByRole('button',{name:'Mark unwatched',exact:true}).click();await expect(page.getByRole('button',{name:'Mark watched',exact:true})).toBeVisible();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await page.getByText('Edit title and metadata',{exact:true}).click();await page.getByLabel('Title',{exact:true}).fill('Edited episode');await page.getByLabel('Overview',{exact:true}).fill('Local metadata survives a refresh.');await page.getByRole('button',{name:'Save metadata',exact:true}).click();await expect(page.getByRole('heading',{name:'Edited episode',exact:true}).first()).toBeVisible();
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await page.getByText('Manage accounts',{exact:true}).click();await page.getByLabel('Username',{exact:true}).fill('viewer');await page.getByLabel('Initial password').fill('viewer-test-password-123');await page.getByRole('button',{name:'Create viewer',exact:true}).click();await expect(page.getByRole('button',{name:'viewer',exact:true})).toBeVisible();
 const accounts=await page.request.get('/api/v1/users');const viewer=(await accounts.json()).find((u:{name:string})=>u.name==='viewer');expect(viewer.libraries).toEqual([]);
 await page.getByRole('button',{name:'Sign out',exact:true}).click();await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();await page.getByLabel('Username',{exact:true}).fill('viewer');await page.getByLabel('Password',{exact:true}).fill('viewer-test-password-123');await page.getByRole('button',{name:'Sign in',exact:true}).click();await expect(page.getByRole('heading',{name:'Bring your collection.'})).toBeVisible();expect((await page.request.get('/api/v1/items/1/file')).status()).toBe(404);await expect(page.getByText('Manage accounts',{exact:true})).toHaveCount(0);
 expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth)).toBeTruthy();
});

test('browse filters reset and account switches drop the previous account state',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length){
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Filter TV',Path:media,Kind:'tv'}})).status()).toBe(201);await page.request.post('/api/v1/scan',{headers});
  await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 }
 const libraryID=(await (await page.request.get('/api/v1/libraries')).json())[0].id;
 const item=(await (await page.request.get('/api/v1/items')).json())[0];
 const created=await page.request.post('/api/v1/lists',{headers,data:{Kind:'playlist',Name:'Private admin playlist',ItemIDs:[item.id]}});expect(created.status()).toBe(201);const listID=(await created.json()).id;
 const viewer='switch-viewer',viewerPassword='switch-viewer-password-123';
 if(!(await (await page.request.get('/api/v1/users')).json()).some((u:{name:string})=>u.name===viewer))expect((await page.request.post('/api/v1/users',{headers,data:{Name:viewer,Password:viewerPassword,Libraries:[]}})).status()).toBe(201);
 const second=await page.request.post('/api/v1/lists',{headers,data:{Kind:'collection',Name:'Second admin collection',ItemIDs:[]}});expect(second.status()).toBe(201);
 // A failed status check must not leave the page stuck while opening.
 await page.route('**/api/v1/status',route=>route.fulfill({status:500,contentType:'application/json',body:JSON.stringify({error:'status unavailable'})}),{times:1});
 await page.goto('/');await expect(page.getByRole('alert')).toContainText('status unavailable');await expect(page.getByText('Opening your library…')).toBeVisible();
 await page.getByRole('button',{name:'Retry',exact:true}).click();await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();await expect(page.getByRole('alert')).toHaveCount(0);
 // Fail status once, then fail library loading after the status retry.
 await page.route('**/api/v1/status',route=>route.fulfill({status:500,json:{error:'status unavailable'}}),{times:1});
 await page.route('**/api/v1/lists',route=>route.fulfill({status:500,json:{error:'lists unavailable'}}),{times:1});
 await page.goto('/');
 await expect(page.getByRole('alert')).toContainText('status unavailable');
 await page.getByRole('button',{name:'Retry',exact:true}).click();
 await expect(page.getByRole('alert')).toContainText('lists unavailable');
 await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
 const reloaded=page.waitForResponse(r=>r.url().endsWith('/api/v1/lists')&&r.request().method()==='GET');
 await page.getByRole('button',{name:'Retry',exact:true}).click();expect((await reloaded).status()).toBe(200);
 await expect(page.getByRole('alert')).toHaveCount(0);await expect(page.getByRole('button',{name:'Retry',exact:true})).toHaveCount(0);
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();await expect(page.getByRole('button',{name:'Private admin playlist · playlist',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();
 await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 // Each filter control must load with its new value.
 const continued=page.waitForRequest(r=>r.url().includes('/api/v1/items?')&&new URL(r.url()).searchParams.get('continue')==='true');
 await page.getByLabel('Continue playing',{exact:true}).check();await continued;
 const uncontinued=page.waitForRequest(r=>r.url().includes('/api/v1/items?')&&new URL(r.url()).searchParams.get('continue')==='false');
 await page.getByLabel('Continue playing',{exact:true}).uncheck();await uncontinued;
 const chosen=page.waitForRequest(r=>r.url().includes('/api/v1/items?')&&new URL(r.url()).searchParams.get('library')===String(libraryID));
 // A library chosen from the selector must still match its series.
 await page.getByLabel('Library',{exact:true}).selectOption(String(libraryID));await chosen;
 await page.getByRole('button',{name:'TV series',exact:true}).click();await page.getByRole('button',{name:/TV SERIES Example/}).click();
 await expect(page.getByRole('heading',{name:'Example',exact:true})).toBeVisible();
 const season=page.getByLabel('Season',{exact:true});await season.fill('1');await season.press('Tab');
 const cleared=page.waitForRequest(r=>r.url().includes('/api/v1/items?')&&new URL(r.url()).searchParams.get('series')==='Example'&&new URL(r.url()).searchParams.get('season')!=='1');
 await season.fill('');await season.press('Tab');expect(new URL((await cleared).url()).searchParams.get('season')).toBe('');
 const unfiltered=page.waitForRequest(r=>r.url().includes('/api/v1/items?')&&new URL(r.url()).searchParams.get('series')==='');
 await page.getByRole('button',{name:'All media',exact:true}).click();await unfiltered;
 await expect(page.getByRole('heading',{name:'Your library',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
 // Only the most recently chosen list may be shown.
 let releaseFirst=()=>{};const firstGate=new Promise<void>(r=>{releaseFirst=r;});let firstSeen=()=>{};const firstHeld=new Promise<void>(r=>{firstSeen=r;});let firstSent=()=>{};const firstDone=new Promise<void>(r=>{firstSent=r;});
 await page.route('**/api/v1/lists/'+listID,async route=>{const response=await route.fetch();firstSeen();await firstGate;await route.fulfill({response});firstSent();},{times:1});
 await page.getByRole('button',{name:'Private admin playlist · playlist',exact:true}).click();await firstHeld;
 await page.getByRole('button',{name:'Second admin collection · collection',exact:true}).click();await expect(page.getByRole('heading',{name:'Second admin collection',exact:true})).toBeVisible();
 releaseFirst();await firstDone;await page.evaluate(()=>new Promise(r=>setTimeout(r,250)));
 await expect(page.getByRole('heading',{name:'Second admin collection',exact:true})).toBeVisible();await expect(page.getByRole('heading',{name:'Private admin playlist',exact:true})).toHaveCount(0);
 await page.getByRole('button',{name:'Private admin playlist · playlist',exact:true}).click();
 await expect(page.getByRole('heading',{name:'Private admin playlist',exact:true})).toBeVisible();await expect(page.getByText(item.title,{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'Sign out',exact:true}).click();await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
 // A failed load straight after signing in keeps the session and offers a retry.
 await page.route('**/api/v1/libraries',route=>route.fulfill({status:500,contentType:'application/json',body:JSON.stringify({error:'libraries unavailable'})}),{times:1});
 await page.getByLabel('Username',{exact:true}).fill(viewer);await page.getByLabel('Password',{exact:true}).fill(viewerPassword);await page.getByRole('button',{name:'Sign in',exact:true}).click();
 await expect(page.getByRole('alert')).toContainText('libraries unavailable');await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
 const librariesReloaded=page.waitForResponse(r=>r.url().endsWith('/api/v1/libraries')&&r.request().method()==='GET');
 await page.getByRole('button',{name:'Retry',exact:true}).click();expect((await librariesReloaded).status()).toBe(200);
 await expect(page.getByRole('heading',{name:'Bring your collection.'})).toBeVisible();await expect(page.getByRole('alert')).toHaveCount(0);
 await expect(page.getByText('Private admin playlist')).toHaveCount(0);await expect(page.getByText(item.title,{exact:true})).toHaveCount(0);
 // A response requested by the previous account must not restore its list after the switch.
 await page.getByRole('button',{name:'Sign out',exact:true}).click();await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
 await page.getByLabel('Username',{exact:true}).fill(username);await page.getByLabel('Password',{exact:true}).fill(password);await page.getByRole('button',{name:'Sign in',exact:true}).click();
 let releaseOld401!:()=>void,old401Started!:()=>void;
 const old401Gate=new Promise<void>(resolve=>releaseOld401=resolve);
 const old401Seen=new Promise<void>(resolve=>old401Started=resolve);
 const oldArtistsURL=(u:URL)=>u.pathname==='/api/v1/music/artists';
 await page.route(oldArtistsURL,async route=>{
  old401Started();
  await old401Gate;
  await route.fulfill({status:401,json:{error:'authentication required'}});
 });
 try{
  await page.getByRole('button',{name:'Music artists',exact:true}).click();
  await old401Seen;
  await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
  let release=()=>{};const gate=new Promise<void>(r=>{release=r;});let fetched=()=>{};const held=new Promise<void>(r=>{fetched=r;});let sent=()=>{};const delivered=new Promise<void>(r=>{sent=r;});
  await page.route('**/api/v1/lists/'+listID,async route=>{const response=await route.fetch();fetched();await gate;await route.fulfill({response});sent();},{times:1});
  await page.getByRole('button',{name:'Private admin playlist · playlist',exact:true}).click();await held;
  await page.getByRole('button',{name:'Sign out',exact:true}).click();await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await page.getByLabel('Username',{exact:true}).fill(viewer);await page.getByLabel('Password',{exact:true}).fill(viewerPassword);await page.getByRole('button',{name:'Sign in',exact:true}).click();
  await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
  release();await delivered;await page.evaluate(()=>new Promise(r=>setTimeout(r,250)));
  await expect(page.getByText('Private admin playlist')).toHaveCount(0);await expect(page.getByText(item.title,{exact:true})).toHaveCount(0);await expect(page.getByRole('alert')).toHaveCount(0);
  const obsolete401=page.waitForResponse(r=>oldArtistsURL(new URL(r.url()))&&r.status()===401);
  releaseOld401();
  await obsolete401;
  await page.evaluate(()=>new Promise<void>(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  const me=await page.request.get('/api/v1/me');
  expect(me.status()).toBe(200);
  expect((await me.json()).Admin).toBe(false);
  await expect(page.getByText('Manage accounts',{exact:true})).toHaveCount(0);
 }finally{releaseOld401();}
});

test('persistent queue ordering and automatic next episode',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length){
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Queue TV',Path:media,Kind:'tv'}})).status()).toBe(201);await page.request.post('/api/v1/scan',{headers});
  await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 }
 const titles=(await (await page.request.get('/api/v1/items')).json()).sort((a:{id:number},b:{id:number})=>a.id-b.id).slice(0,2).map((i:{title:string})=>i.title);expect(titles).toHaveLength(2);
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();await page.getByLabel('List name',{exact:true}).fill('Evening queue');await page.getByLabel('List type',{exact:true}).selectOption('queue');await page.getByRole('button',{name:'Create list',exact:true}).click();
 await expect(page.getByRole('heading',{name:'Evening queue',exact:true})).toBeVisible();
 const lists=await (await page.request.get('/api/v1/lists')).json();const queue=lists.find((l:{name:string})=>l.name==='Evening queue');expect(queue).toBeTruthy();
 for(const [index,title] of titles.entries()){
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.getByRole('button',{name:new RegExp('TV ▶ '+title)}).click();
  await expect(page.locator('.player h2')).toHaveText(title);
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
  await page.getByLabel('Add to list',{exact:true}).selectOption(String(queue.id));
  const add=page.getByRole('button',{name:'Add title',exact:true});
  if(index===0){
   let release!:()=>void,started!:()=>void,gatedMethod='';
   const gate=new Promise<void>(resolve=>{release=resolve;});
   const waiting=new Promise<void>(resolve=>{started=resolve;});
   await page.route('**/api/v1/lists/'+queue.id,async route=>{
    gatedMethod=route.request().method();
    started();
    await gate;
    await route.continue();
   },{times:1});
   try{
    await add.click();
    await waiting;
    expect(gatedMethod).toBe('GET');
    await page.getByRole('button',{name:new RegExp('TV ▶ '+titles[1])}).click();
    await expect(page.locator('.player h2')).toHaveText(titles[1]);
   }finally{release();}
  }else await add.click();
  await expect(page.getByRole('status').filter({hasText:'Added to Evening queue.'})).toBeVisible();
  await expect.poll(async()=>{
   const saved=await (await page.request.get('/api/v1/lists/'+queue.id)).json();
   return saved.entries.map((entry:{item:{title:string}})=>entry.item.title);
  }).toEqual(titles.slice(0,index+1));
  if(index===1){
   // A rejected write must replace the previous success notice with the error.
   await page.route('**/api/v1/lists/'+queue.id,route=>route.request().method()==='PUT'?route.fulfill({status:409,contentType:'application/json',body:JSON.stringify({error:'list changed; reload before saving'})}):route.continue(),{times:2});
   await add.click();
   await expect(page.getByRole('alert')).toHaveText('list changed; reload before saving');
   await expect(page.getByRole('status').filter({hasText:'Added to Evening queue.'})).toHaveCount(0);
   await page.unrouteAll();
   const saved=await (await page.request.get('/api/v1/lists/'+queue.id)).json();
   expect(saved.entries.map((entry:{item:{title:string}})=>entry.item.title)).toEqual(titles);
  }
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();await page.getByRole('button',{name:'Evening queue · queue',exact:true}).click();await expect(page.locator('ol li')).toHaveCount(2);
 await page.getByRole('button',{name:'Move '+titles[1]+' up',exact:true}).click();await expect(page.locator('ol li span').first()).toHaveText(titles[1]);
 await page.getByRole('button',{name:'Move '+titles[1]+' down',exact:true}).click();await expect(page.locator('ol li span').first()).toHaveText(titles[0]);
 await page.getByRole('button',{name:'Play queue from here',exact:true}).first().click();await expect(page.locator('.player h2')).toHaveText(titles[0]);await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await page.locator('video').evaluate((v:HTMLVideoElement)=>{v.currentTime=v.duration-.2;v.play();});await expect(page.locator('.player h2')).toHaveText(titles[1]);
 const saved=await (await page.request.get('/api/v1/lists/'+queue.id)).json();expect(saved.cursor).toBe(1);expect(saved.entries).toHaveLength(2);
 await page.reload();await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();await page.getByRole('button',{name:'Evening queue · queue',exact:true}).click();await expect(page.locator('ol li')).toHaveCount(2);await expect(page.getByRole('button',{name:'Resume queue',exact:true})).toBeVisible();
});


test('queue preserves offline entries and saved positions',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length){
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Queue TV',Path:media,Kind:'tv'}})).status()).toBe(201);await page.request.post('/api/v1/scan',{headers});
  await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 }
 const titles=(await (await page.request.get('/api/v1/items')).json()).sort((a:{episode:number},b:{episode:number})=>a.episode-b.episode);
 const created=await page.request.post('/api/v1/lists',{headers,data:{Kind:'queue',Name:'Offline queue',ItemIDs:titles.map((i:{id:number})=>i.id)}});expect(created.status()).toBe(201);const {id}=await created.json();
 const original=join(media,'Example.S01E01.mp4'),offline=original+'.offline';renameSync(original,offline);
 try{
  await page.goto('/');await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();await page.getByRole('button',{name:'Offline queue · queue',exact:true}).click();
  await expect(page.locator('ol li')).toHaveCount(1);
  await page.getByRole('button',{name:'Remove',exact:true}).click();await expect(page.getByRole('alert')).toContainText('Some saved titles are unavailable');
  await page.getByRole('button',{name:'Play queue from here',exact:true}).click();await expect(page.locator('.player h2')).toHaveText(titles[1].title);
  const saved=await (await page.request.get('/api/v1/lists/'+id)).json();expect(saved.cursor).toBe(1);expect(saved.entry_count).toBe(2);expect(saved.entries[0].position).toBe(1);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{renameSync(offline,original);}
 const recovered=await (await page.request.get('/api/v1/lists/'+id)).json();expect(recovered.entries).toHaveLength(2);expect(recovered.cursor).toBe(1);
});

test('HLS timeline follows the server-reported stream start',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Timeline TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 // Earlier scenarios can leave titles offline until the next scan.
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();
 await page.getByLabel('Playback',{exact:true}).selectOption('remux');await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 // Remux streams can begin on an earlier keyframe than requested. Report the
 // stream as beginning 2 s before the requested position.
 let actual=-1;
 await page.route('**/api/v1/items/'+item.id+'/playback',async route=>{
  // Only the seek to 6 s is altered; settings-driven restarts pass through.
  if(route.request().method()!=='POST'||route.request().postDataJSON().Start!==6)return route.fallback();
  const response=await route.fetch();const body=await response.json();
  actual=body.start;body.start=Math.max(0,body.start-2);await route.fulfill({response,json:body});
 });
 const created=page.waitForResponse(r=>r.url().endsWith('/items/'+item.id+'/playback')&&r.request().method()==='POST'&&r.request().postDataJSON().Start===6);
 await page.getByLabel(/Jump to/).fill('6');
 const response=await created;
 const reported=(await response.json()).start;
 // The real remux start is the measured stream start, at most one GOP early.
 expect(actual).toBeLessThanOrEqual(6);expect(actual).toBeGreaterThan(4.9);expect(reported).toBeCloseTo(actual-2,6);
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 // The client skips the 2 s lead-in to land on the requested position.
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.currentTime)).toBeGreaterThanOrEqual(1.9);
 const saved=page.waitForRequest(r=>r.url().endsWith('/items/'+item.id+'/progress')&&r.method()==='PUT');
 const current=await page.locator('video').evaluate((v:HTMLVideoElement)=>{v.pause();return v.currentTime;});
 const position=(await saved).postDataJSON().Position;
 expect(Math.abs(position-(reported+current))).toBeLessThan(0.25);
 expect(position).toBeGreaterThanOrEqual(5.9);
 await page.getByRole('button',{name:'Close player',exact:true}).click();
});
for(const mode of ['transcode','remux'] as const)test(`fragmented MP4 video decodes before and after a seek (${mode})`,async({page,browserName})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Fragmented MP4 TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).find((item:{series:string,season:number,episode:number})=>item.series==='Example'&&item.season===1&&item.episode===2);
 expect(item).toBeDefined();
 expect((await page.request.put('/api/v1/items/'+item.id+'/progress',{
  headers,data:{Position:0,Watched:false},
 })).status()).toBe(200);
 const endpoint='/api/v1/items/'+item.id+'/playback';
 let fmp4Requested=false;
 await page.route('**'+endpoint,route=>{
  const request=route.request();
  if(!fmp4Requested||request.method()!=='POST'||request.postDataJSON().Mode!==mode)return route.fallback();
  const body=request.postDataJSON();
  body.Capabilities.hls_transports=['fmp4'];
  return route.continue({postData:JSON.stringify(body)});
 });
 const assets=new Map<string,string>();
 page.on('response',response=>{
  const pathname=new URL(response.url()).pathname;
  const mime=response.headers()['content-type'];
  if(response.ok()&&mime&&pathname.startsWith('/api/v1/playback/'))assets.set(pathname,mime);
 });
 const creation=(start:number|undefined)=>page.waitForResponse(response=>{
  const request=response.request();
  return new URL(response.url()).pathname===endpoint&&request.method()==='POST'
   &&request.postDataJSON().Mode===mode&&(start===undefined||request.postDataJSON().Start===start);
 });
 const video=page.locator('video');
 async function verifyPlayback(response:Awaited<ReturnType<typeof creation>>,previousSrc?:string){
  expect(response.status()).toBe(201);
  const session=await response.json();
  expect(session.mode).toBe(mode);
  const base='/api/v1/playback/'+session.id;
  for(const file of ['v0-init.mp4','v0-0.m4s']){
   await expect.poll(()=>assets.get(base+'/'+file)).toBe('video/mp4');
  }
  await video.evaluate(async(element:HTMLVideoElement)=>{await element.play();});
  await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>({
   width:element.videoWidth,ready:element.readyState>=2,decoded:element.getVideoPlaybackQuality().totalVideoFrames>0,
  }))).toEqual({width:640,ready:true,decoded:true});
  const source=await video.evaluate((element:HTMLVideoElement)=>element.currentSrc);
  expect(source).toBeTruthy();
  if(mode==='remux'&&browserName==='webkit'&&await video.evaluate((v:HTMLVideoElement)=>!!v.canPlayType('application/vnd.apple.mpegurl'))){
   expect(new URL(source).pathname).toBe(base+'/index.m3u8');
  }
  if(previousSrc)expect(source).not.toBe(previousSrc);
  const currentTime=await video.evaluate((element:HTMLVideoElement)=>element.currentTime);
  try{
   await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>element.currentTime)).toBeGreaterThan(currentTime+0.1);
  }catch(error){
   const state=await video.evaluate((element:HTMLVideoElement)=>({
    time:element.currentTime,paused:element.paused,seeking:element.seeking,ready:element.readyState,
    buffered:Array.from({length:element.buffered.length},(_,i)=>[element.buffered.start(i),element.buffered.end(i)]),
    seekable:Array.from({length:element.seekable.length},(_,i)=>[element.seekable.start(i),element.seekable.end(i)]),
   }));
   throw Error(JSON.stringify(state),{cause:error});
  }
  return {session,source};
 }
 await page.goto('/');
 await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();
 await page.getByRole('button').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
 await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>element.readyState)).toBeGreaterThanOrEqual(2);
 await page.getByLabel('Playback',{exact:true}).selectOption(mode);
 fmp4Requested=true;
 const first=creation(undefined);
 await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 const initial=await verifyPlayback(await first);
 if(mode==='remux'){
  await page.evaluate(()=>{
   const positions:{src:string,time:number}[]=[];
   Reflect.set(window,'ovlRemuxSeeks',positions);
   document.addEventListener('seeking',event=>{
    const element=event.target;
    if(element instanceof HTMLVideoElement)positions.push({src:element.currentSrc,time:element.currentTime});
   },true);
  });
 }
 const seeked=creation(5);
 await page.getByLabel(/Jump to/).fill('5');
 const replacement=await verifyPlayback(await seeked,initial.source);
 expect(replacement.session.id).not.toBe(initial.session.id);
 if(mode==='transcode'){
  expect(replacement.session.start).toBe(5);
 }else{
  // The 2 s GOP puts the previous keyframe at 4 s. The player must
  // use the reported source start to skip the lead-in after reattachment.
  expect(replacement.session.start).toBeCloseTo(4,1);
  const lead=5-replacement.session.start;
  await expect.poll(()=>page.evaluate(({source,lead})=>
   Reflect.get(window,'ovlRemuxSeeks').some((seek:{src:string,time:number})=>
    seek.src===source&&Math.abs(seek.time-lead)<.08),{source:replacement.source,lead})).toBe(true);
  const saved=page.waitForRequest(r=>r.method()==='PUT'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/progress');
  const playerTime=await video.evaluate((v:HTMLVideoElement)=>{v.pause();return v.currentTime;});
  const position=(await saved).postDataJSON().Position;
  expect(position).toBeGreaterThanOrEqual(4.92);
  expect(position).toBeCloseTo(replacement.session.start+playerTime,1);
 }
 await page.getByRole('button',{name:'Close player',exact:true}).click();
});

test('an expired session stops playback and every timer for the previous account',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Expiry TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 // Earlier scenarios rename the first title; the last one keeps its TV label.
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 // The client cannot delete its playback session once signed out, so the test removes it afterwards.
 const sessions=new Set<string>();
 page.on('request',r=>{const m=new URL(r.url()).pathname.match(/^\/api\/v1\/playback\/([A-Za-z0-9_-]+)\//);if(m)sessions.add(m[1]);});
 try {
 await page.clock.install();
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();
 await page.getByLabel('Playback',{exact:true}).selectOption('remux');await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 // The server session ends; the next request from the page receives 401.
 expect((await page.request.post('/api/v1/logout',{headers})).status()).toBeLessThan(300);
 // Any request can receive the 401 first; the click only makes sure one is sent.
 await page.getByRole('button',{name:'All media',exact:true}).click({timeout:2000}).catch(()=>{});
 await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
 await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
 // Nothing from the previous account keeps running: no progress saves, playlist or segment loads.
 const after:string[]=[];
 page.on('request',r=>{const u=new URL(r.url());if(u.pathname.startsWith('/api/v1/'))after.push(r.method()+' '+u.pathname);});
 await page.clock.runFor(31000);
 await page.waitForTimeout(1000);
 expect(after).toEqual([]);
 expect(sessions.size).toBeGreaterThan(0);
 } finally {
  // Cleanup must not replace the test's own failure, so it never throws.
  try{await page.request.post('/api/v1/login',{headers,data:{Name:username,Password:password}});
   for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers});}catch{}
 }
});

test('a 401 to an HLS playlist or a subtitle request also ends the session',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Expiry TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 const sessions=new Set<string>();
 page.on('response',async r=>{if(r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback'&&r.ok())sessions.add((await r.json()).id);});
 // Destroying hls.js from inside its own error handler must not throw.
 const pageErrors:string[]=[];page.on('pageerror',e=>pageErrors.push(e.message));
 const unauthorized={status:401,contentType:'application/json',body:JSON.stringify({error:'authentication required'})};
 const open=async()=>{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();
 };
 try {
  // Only the HLS loader sees this 401; no api() request does.
  await page.route('**/api/v1/playback/*/**',route=>route.request().method()==='GET'?route.fulfill(unauthorized):route.fallback());
  await open();
  // If automatic playback already uses HLS, the 401 can end the session before these steps.
  await page.getByLabel('Playback',{exact:true}).selectOption('remux',{timeout:2000}).catch(()=>{});
  // The click only makes sure playback starts.
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click({timeout:2000}).catch(()=>{});
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
  await page.unroute('**/api/v1/playback/*/**');
  // The subtitle request uses its own fetch.
  await page.route('**/api/v1/items/*/subtitles',route=>route.fulfill(unauthorized));
  await open();
  await page.getByLabel('Subtitles',{exact:true}).selectOption('external');
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click({timeout:2000}).catch(()=>{});
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
  expect(pageErrors).toEqual([]);
 } finally {
  await page.unrouteAll({behavior:'ignoreErrors'});
  try{for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers});}catch{}
 }
});

test('a request that fails after the session ends keeps the session-ended message',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const unauthorized={status:401,contentType:'application/json',body:JSON.stringify({error:'authentication required'})};
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // A library load is still in flight when another request finds the session has ended.
  const held:Route[]=[];
  await page.route(u=>u.pathname==='/api/v1/items',route=>{held.push(route);});
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await expect.poll(()=>held.length).toBeGreaterThan(0);
  await page.route(u=>u.pathname==='/api/v1/music/albums',route=>route.fulfill(unauthorized));
  await page.getByRole('button',{name:'Music albums',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  // The earlier request then fails with a network error.
  for(const route of held)await route.abort('failed');
  await page.waitForTimeout(1000);
  await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
 } finally {
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

test('a signed-in 401 ends the session even when its body cannot be read',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const albumsURL=(u:URL)=>u.pathname==='/api/v1/music/albums';
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // A proxy or truncated transfer can leave a 401 without a JSON body.
  await page.route(albumsURL,route=>route.fulfill({status:401,contentType:'application/json',body:'<html>'}));
  await page.getByRole('button',{name:'Music albums',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
 } finally {
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

// Signing out can be held up by player cleanup or by the logout request itself. If the
// session ends meanwhile and the user signs in again, the old sign-out must not touch them.
for(const held of ['cleanup','logout'] as const)test('an interrupted sign-out does not sign out the next account ('+held+' held)',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Sign-out TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 const unauthorized={status:401,contentType:'application/json',body:JSON.stringify({error:'authentication required'})};
 const routes:Route[]=[];let holding=true;const responses=new Map<Route,ReturnType<Route['fetch']>>();
 // A delayed logout is answered with the server's real response; a held DELETE is sent on.
 const release=async(route:Route)=>{const response=responses.get(route);if(response)await route.fulfill({response:await response});else await route.continue();};
 const deleteURL=(u:URL)=>/^\/api\/v1\/playback\/[^/]+$/.test(u.pathname),logoutURL=(u:URL)=>u.pathname==='/api/v1/logout',albumsURL=(u:URL)=>u.pathname==='/api/v1/music/albums';
 const logouts:string[]=[];page.on('request',r=>{if(logoutURL(new URL(r.url())))logouts.push(r.method());});
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  if(held==='cleanup'){
   // A remux session makes closing the player send a DELETE, which is held.
   const automatic=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback');
   await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();await automatic;
   await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
   await page.getByLabel('Playback',{exact:true}).selectOption('remux');
   const created=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback'&&r.ok());
   await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();await created;
   await page.route(deleteURL,route=>{if(!holding||route.request().method()!=='DELETE')return route.fallback();routes.push(route);});
  }else{
   // The server handles the logout at once; only its response is delayed.
   await page.route(logoutURL,route=>{if(!holding)return route.fallback();responses.set(route,route.fetch());routes.push(route);});
  }
  await page.getByRole('button',{name:'Sign out',exact:true}).click();
  await expect.poll(()=>routes.length).toBe(1);
  // Another request finds the session has ended, and the user signs in again.
  await page.route(albumsURL,route=>route.fulfill(unauthorized));
  await page.getByRole('button',{name:'Music albums',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await page.unroute(albumsURL);
  // The old sign-out finishes after the new sign-in has returned.
  const signedIn=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/login');
  await page.getByLabel('Username').fill(username);await page.getByLabel('Password').fill(password);await page.getByRole('button',{name:'Sign in',exact:true}).click();
  await signedIn;
  holding=false;for(const route of routes)await release(route).catch(()=>{});
  await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.waitForTimeout(1000);
  // The new account is still signed in, and its cookie still works.
  const items=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/items');
  await page.getByRole('button',{name:'All media',exact:true}).click();
  expect((await items).status()).toBe(200);
  await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  expect(logouts.length).toBe(held==='logout'?1:0);
 } finally {
  holding=false;for(const route of routes)await release(route).catch(()=>{});
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

test('a late logout response does not sign out the next account',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const logoutURL=(u:URL)=>u.pathname==='/api/v1/logout';
 const routes:Route[]=[];let holding=true;const responses=new Map<Route,ReturnType<Route['fetch']>>();
 const release=async(route:Route)=>{await route.fulfill({response:await responses.get(route)!});};
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // Two clicks send two logout requests. The server handles both at once, and the second
  // response arrives first.
  await page.route(logoutURL,route=>{if(!holding)return route.fallback();responses.set(route,route.fetch());routes.push(route);});
  await page.getByRole('button',{name:'Sign out',exact:true}).click();
  await expect.poll(()=>routes.length).toBe(1);
  await page.getByRole('button',{name:'Sign out',exact:true}).click();
  await expect.poll(()=>routes.length).toBe(2);
  await release(routes[1]);
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  // The first logout response is still pending when the user signs in again.
  const signedIn=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/login');
  await page.getByLabel('Username').fill(username);await page.getByLabel('Password').fill(password);await page.getByRole('button',{name:'Sign in',exact:true}).click();
  await signedIn;
  holding=false;await release(routes[0]);
  await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // The new account's cookie survived the late logout response.
  const items=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/items');
  await page.getByRole('button',{name:'All media',exact:true}).click();
  expect((await items).status()).toBe(200);
  await expect(page.getByRole('alert')).toHaveCount(0);
 } finally {
  holding=false;for(const route of routes)await release(route).catch(()=>{});
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

test('a progress save that never answers does not hold up later saves',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Progress TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 const progressURL=(u:URL)=>u.pathname==='/api/v1/items/'+item.id+'/progress';
 const held:Route[]=[];const bodies:{Client:string;Sequence:number;Watched:boolean;Position:number}[]=[];
 page.on('request',r=>{if(r.method()==='PUT'&&progressURL(new URL(r.url())))bodies.push(r.postDataJSON());});
 await page.clock.install();
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  const automatic=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback');
  await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();await automatic;
  // The first save never gets an answer.
  await page.route(progressURL,route=>{if(held.length===0){held.push(route);return;}return route.fallback();});
  const mark=page.getByRole('button',{name:/^Mark (un)?watched$/});
  await mark.click();
  await expect.poll(()=>held.length).toBe(1);
  await page.clock.runFor(10000);
  await expect(page.getByRole('alert')).toHaveText('Progress may not have been saved: the server did not answer in time.');
  // The next save is sent and stored even though the first never answered.
  const saved=page.waitForResponse(r=>r.request().method()==='PUT'&&progressURL(new URL(r.url())));
  await mark.click();
  const response=await saved;expect(response.status()).toBe(200);expect((await response.json()).applied).toBe(true);
  const first=bodies[0],last=bodies.at(-1)!;
  expect(last.Client).toBe(first.Client);expect(last.Sequence).toBeGreaterThan(first.Sequence);
  // If the abandoned save reaches the server late, it is ignored.
  const late=await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:first});
  expect(late.status()).toBe(200);expect((await late.json()).applied).toBe(false);
 } finally {
  for(const route of held)await route.abort().catch(()=>{});
  await page.unrouteAll({behavior:'ignoreErrors'});
  // Later tests find this title by its card label, which changes once it is watched.
  try{await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:item.position,Watched:item.watched}});}catch{}
 }
});

test('a failed progress save does not stop the next title from opening',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Progress TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const items=(await (await page.request.get('/api/v1/items')).json()).sort((a:{id:number},b:{id:number})=>a.id-b.id).slice(0,2);
 const card=(title:string)=>page.locator('.card').filter({has:page.getByRole('heading',{name:title,exact:true})});
 const progressURL=(u:URL)=>/^\/api\/v1\/items\/\d+\/progress$/.test(u.pathname);
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await card(items[0].title).click();
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  // Saving the first title's progress fails, but the second title still opens.
  await page.route(progressURL,route=>route.fulfill({status:500,contentType:'application/json',body:JSON.stringify({error:'progress store unavailable'})}));
  await card(items[1].title).click();
  await expect(page.getByRole('alert')).toHaveText('progress store unavailable');
  await expect(page.locator('.player h2')).toHaveText(items[1].title);
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  await page.unroute(progressURL);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 } finally {
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

test('applying playback settings after a failed save restarts from the playhead',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Progress TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).sort((a:{id:number},b:{id:number})=>a.id-b.id)[0];
 const progressURL=(u:URL)=>u.pathname==='/api/v1/items/'+item.id+'/progress';
 const creation=(r:{url():string;method():string})=>r.method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback';
 // The saved position is the start, so a restart from it would be easy to tell apart.
 expect((await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:0,Watched:false}})).status()).toBe(200);
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  const automatic=page.waitForResponse(r=>creation(r.request()));
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();await automatic;
  await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  // Saves fail from now on; the viewer then seeks forward and applies new settings.
  await page.route(progressURL,route=>route.fulfill({status:500,contentType:'application/json',body:JSON.stringify({error:'progress store unavailable'})}));
  await page.locator('video').evaluate((v:HTMLVideoElement)=>{v.currentTime=6;});
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.currentTime)).toBeGreaterThanOrEqual(5.9);
  const restarted=page.waitForRequest(creation);
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  expect((await restarted).postDataJSON().Start).toBeGreaterThanOrEqual(5.9);
  await expect(page.getByRole('alert')).toHaveText('progress store unavailable');
  await page.unroute(progressURL);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 } finally {
  await page.unrouteAll({behavior:'ignoreErrors'});
  // Later tests find titles by their card labels, which depend on this progress.
  try{await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:item.position,Watched:item.watched}});}catch{}
 }
});

test('player cleanup that never answers does not block the next title or signing out',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Cleanup TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const items=(await (await page.request.get('/api/v1/items')).json()).sort((a:{id:number},b:{id:number})=>a.id-b.id).slice(0,2);
 const card=(title:string)=>page.locator('.card').filter({has:page.getByRole('heading',{name:title,exact:true})});
 const deleteURL=(u:URL)=>/^\/api\/v1\/playback\/[^/]+$/.test(u.pathname);
 const held:Route[]=[];const sessions:string[]=[];
 const remux=async(id:number)=>{
  await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
  await page.getByLabel('Playback',{exact:true}).selectOption('remux');
  const created=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+id+'/playback'&&r.ok());
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  sessions.push((await (await created).json()).id);
 };
 const opened=(id:number)=>page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+id+'/playback');
 // Progress saves are real and share the 10 s client timeout the fake clock
 // runs through, so each run waits for saves still in flight to answer.
 let saving=0;
 const isProgress=(r:{url():string,method():string})=>r.method()==='PUT'&&/\/progress$/.test(new URL(r.url()).pathname);
 page.on('request',r=>{if(isProgress(r))saving++;});
 const settled=(r:{url():string,method():string})=>{if(isProgress(r))saving--;};
 page.on('requestfinished',settled);page.on('requestfailed',settled);
 const runFor=async(ms:number)=>{await expect.poll(()=>saving).toBe(0);await page.clock.runFor(ms);};
 await page.clock.install();
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  let automatic=opened(items[0].id);await card(items[0].title).click();await automatic;
  await remux(items[0].id);
  await page.route(deleteURL,route=>{if(route.request().method()!=='DELETE')return route.fallback();held.push(route);});
  // Opening another title sends a DELETE that never answers; the new title starts anyway,
  // in remux mode like the first, so it also has a session for sign-out to delete.
  automatic=opened(items[1].id);await card(items[1].title).click();
  await expect.poll(()=>held.length).toBe(1);
  await runFor(10000);
  const second=await automatic;expect(second.status()).toBe(201);sessions.push((await second.json()).id);
  await expect(page.locator('.player h2')).toHaveText(items[1].title);
  // Signing out also sends a DELETE that never answers; the sign-out finishes anyway.
  await page.getByRole('button',{name:'Sign out',exact:true}).click();
  await expect.poll(()=>held.length).toBe(2);
  await runFor(10000);
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
 } finally {
  for(const route of held)await route.abort().catch(()=>{});
  await page.unrouteAll({behavior:'ignoreErrors'});
  // The held DELETEs never reached the server, so remove their sessions to free the stream slots.
  try{await signIn(page);for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers});}catch{}
 }
});

// The old DELETE comes either from close() itself or, when the player closes while the
// playback request is in flight, from the late cleanup once that request returns.
for(const whileCreating of [false,true])test('the next account does not wait for the previous account\'s playback cleanup'+(whileCreating?' (closed while starting)':''),async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Cleanup TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series!=='Growing').sort((a:{id:number},b:{id:number})=>a.id-b.id).at(-1);
 const unauthorized={status:401,contentType:'application/json',body:JSON.stringify({error:'authentication required'})};
 // DELETEs are held only until the new account's player is checked, so later cleanup is not leaked.
 const held:Route[]=[];let holding=true;
 const openItem=async()=>{await page.getByRole('button',{name:'All media',exact:true}).click();await page.getByRole('button',{name:new RegExp('TV ▶ '+item.title)}).click();};
 const isCreation=(u:URL,method:string)=>method==='POST'&&u.pathname==='/api/v1/items/'+item.id+'/playback';
 try {
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // Opening a title starts automatic playback first; wait for it so later steps see only the remux request.
  const automatic=page.waitForResponse(r=>isCreation(new URL(r.url()),r.request().method()));
  await openItem();await automatic;
  await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
  await page.getByLabel('Playback',{exact:true}).selectOption('remux');
  await page.route(u=>/^\/api\/v1\/playback\/[^/]+$/.test(u.pathname),route=>{if(!holding||route.request().method()!=='DELETE')return route.fallback();held.push(route);});
  let target='';
  if(whileCreating){
   const creations:Route[]=[];
   // unroute() matches the same predicate object, so keep it.
   const creationURL=(u:URL)=>u.pathname==='/api/v1/items/'+item.id+'/playback';
   await page.route(creationURL,route=>{if(route.request().method()!=='POST')return route.fallback();creations.push(route);});
   await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
   await expect.poll(()=>creations.length).toBe(1);
   await page.getByRole('button',{name:'Close player',exact:true}).click();
   await expect(page.getByRole('button',{name:'Close player',exact:true})).toHaveCount(0);
   // The request returns after the player closed, so the client deletes the new session itself.
   const response=await creations[0].fetch();const body=await response.json();target=body.id;
   await creations[0].fulfill({response,json:body});
   await page.unroute(creationURL);
  }else{
   const created=page.waitForResponse(r=>isCreation(new URL(r.url()),r.request().method())&&r.ok());
   await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
   target=(await (await created).json()).id;
   await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
   await page.getByRole('button',{name:'Close player',exact:true}).click();
  }
  // That DELETE never gets an answer.
  expect(target).toBeTruthy();
  await expect.poll(()=>held.some(r=>r.request().url().endsWith('/playback/'+target))).toBe(true);
  // The session then ends, and the user signs in again.
  const albumsURL=(u:URL)=>u.pathname==='/api/v1/music/albums';
  await page.route(albumsURL,route=>route.fulfill(unauthorized));
  await page.getByRole('button',{name:'Music albums',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await page.unroute(albumsURL);
  await page.getByLabel('Username').fill(username);await page.getByLabel('Password').fill(password);await page.getByRole('button',{name:'Sign in',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // The new account's player starts while the old DELETE is still unanswered.
  await openItem();
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  expect(held.some(r=>r.request().url().endsWith('/playback/'+target))).toBe(true);
  holding=false;
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 } finally {
  holding=false;
  // Let the held DELETEs reach the server so their sessions are removed.
  for(const route of held)await route.continue().catch(()=>{});
  await page.unrouteAll({behavior:'ignoreErrors'});
 }
});

test('player lifecycle ignores delayed opening and closing',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).length){
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Lifecycle TV',Path:media,Kind:'tv'}})).status()).toBe(201);
  await page.request.post('/api/v1/scan',{headers});
  await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 }
 const items=(await (await page.request.get('/api/v1/items')).json()).sort((a:{id:number},b:{id:number})=>a.id-b.id).slice(0,2);
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 const first=page.locator('.card').filter({has:page.getByRole('heading',{name:items[0].title,exact:true})}),second=page.locator('.card').filter({has:page.getByRole('heading',{name:items[1].title,exact:true})});
 let releaseProbe!:()=>void,probeStarted!:()=>void;
 const probeGate=new Promise<void>(r=>releaseProbe=r),probeWaiting=new Promise<void>(r=>probeStarted=r);
 await page.route('**/api/v1/items/'+items[0].id+'/probe',async route=>{probeStarted();await probeGate;await route.continue().catch(()=>{});});
 try {
  await first.click();await probeWaiting;
  await page.getByRole('button',{name:'Close player',exact:true}).click();
  await expect(page.locator('.player')).toHaveCount(0);
  await second.click();await expect(page.locator('.player h2')).toHaveText(items[1].title);
 } finally {releaseProbe();}
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await page.unrouteAll({behavior:'wait'});
 await expect(page.locator('.player h2')).toHaveText(items[1].title);
 await page.clock.install();
 let stalledProbe:Route|undefined;
 await page.route('**/api/v1/items/'+items[0].id+'/probe',route=>{stalledProbe=route;},{times:1});
 await first.click();
 await expect.poll(()=>!!stalledProbe).toBe(true);
 await page.clock.fastForward(30001);
 await expect(page.getByRole('alert')).toHaveText('Media inspection timed out. Try again.');
 await stalledProbe?.abort().catch(()=>{});
 await page.getByRole('button',{name:'Retry playback',exact:true}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 const subtitleURL='**/api/v1/items/'+items[0].id+'/subtitles';
 const caption={status:200,contentType:'text/vtt',body:'WEBVTT\n\n00:00:00.000 --> 00:00:04.000\nOld title\n'};
 const applyCaptions=async()=>{
  await page.getByLabel('Subtitles',{exact:true}).selectOption('external');
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 };
 await page.route(subtitleURL,route=>route.fulfill(caption),{times:1});
 await applyCaptions();
 await expect(page.locator('video track')).toHaveAttribute('src',/^blob:/);
 await second.click();
 await expect(page.locator('.player h2')).toHaveText(items[1].title);
 await expect(page.locator('video track')).not.toHaveAttribute('src',/^blob:/);
 await expect.poll(()=>page.locator('video track').evaluate((track:HTMLTrackElement)=>track.track.mode)).toBe('disabled');
 await first.click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);

 let stalledSubtitle:Route|undefined;
 await page.route(subtitleURL,route=>{stalledSubtitle=route;},{times:1});
 await applyCaptions();
 await expect.poll(()=>!!stalledSubtitle).toBe(true);
 await page.clock.fastForward(30001);
 await expect(page.getByRole('alert')).toHaveText('Subtitle loading timed out. Try applying playback settings again.');
 await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
 await stalledSubtitle?.abort().catch(()=>{});
 // Hold the body reader after headers, including after abort, to exercise
 // cancellation and the stale-response guard independently.
 await page.evaluate(()=>{
  const fetchOriginal=window.fetch;
  window.fetch=async(input,init)=>{
   const response=await fetchOriginal(input,init);
   if(typeof input==='string'&&input.endsWith('/subtitles')){
    const method=response.ok?'text':'json';
    const read=response[method].bind(response);
    Object.defineProperty(response,method,{value:async()=>{
     const value=await read();
     document.body.dataset.subtitleReading=method;
     init?.signal?.addEventListener('abort',()=>{document.body.dataset.subtitleAborted='true';},{once:true});
     await new Promise<void>(resolve=>document.addEventListener('release-subtitle-body',()=>resolve(),{once:true}));
     return value;
    }});
   }
   return response;
  };
 });
 for(const success of [true,false]){
  await page.evaluate(()=>{delete document.body.dataset.subtitleReading;delete document.body.dataset.subtitleAborted;});
  await page.route(subtitleURL,route=>success
   ?route.fulfill(caption)
   :route.fulfill({status:502,json:{error:'Old subtitle error'}}),{times:1});
  await applyCaptions();
  await expect(page.locator('body')).toHaveAttribute('data-subtitle-reading',success?'text':'json');
  await second.click();
  await expect(page.locator('.player h2')).toHaveText(items[1].title);
  await expect(page.locator('body')).toHaveAttribute('data-subtitle-aborted','true');
  await page.evaluate(async()=>{
   document.dispatchEvent(new Event('release-subtitle-body'));
   await new Promise<void>(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve())));
  });
  await expect(page.locator('video track')).not.toHaveAttribute('src',/^blob:/);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await first.click();
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 }
 let releaseSave!:()=>void,saveStarted!:()=>void;
 const saveGate=new Promise<void>(r=>releaseSave=r),saveWaiting=new Promise<void>(r=>saveStarted=r);
 await page.route('**/api/v1/items/'+items[0].id+'/progress',async route=>{if(route.request().method()==='PUT'){saveStarted();await saveGate;}await route.continue();});
 try {
  await page.getByRole('button',{name:'Close player',exact:true}).click();await saveWaiting;
  await expect(page.locator('.player')).toHaveCount(0);
  await second.click();await expect(page.locator('.player h2')).toHaveText(items[1].title);
 } finally {releaseSave();}
 await expect(page.locator('.player h2')).toHaveText(items[1].title);
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await expect(page.getByRole('alert')).toHaveCount(0);
 await page.unrouteAll({behavior:'wait'});
 let firstCreations=0;page.on('request',request=>{if(request.method()==='POST'&&request.url().endsWith('/items/'+items[0].id+'/playback'))firstCreations++;});
 // A delayed Apply save must not restart a newer title.
 let releaseApply!:()=>void,applyStarted!:()=>void;
 const applyGate=new Promise<void>(r=>releaseApply=r),applyWaiting=new Promise<void>(r=>applyStarted=r);
 await page.route('**/api/v1/items/'+items[1].id+'/progress',async route=>{applyStarted();await applyGate;await route.continue();});
 try{
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();await applyWaiting;
  await first.click();await expect(page.locator('.player h2')).toHaveText(items[0].title);
 }finally{releaseApply();}
 await page.unrouteAll({behavior:'wait'});
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 expect(firstCreations).toBe(1);
 // A cursor update begun before Close must not reopen its queue afterwards.
 const created=await page.request.post('/api/v1/lists',{headers,data:{Kind:'queue',Name:'Delayed lifecycle queue',ItemIDs:[items[1].id]}});
 expect(created.status()).toBe(201);const queueID=(await created.json()).id;
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
 await page.getByRole('button',{name:'Delayed lifecycle queue · queue',exact:true}).click();
 // A rejected or stalled queue selection must leave an in-flight start usable.
 for(const stalled of [false,true]){
  let startSeen=false,pendingCursor:Route|undefined,releaseStart!:()=>void;
  const startGate=new Promise<void>(resolve=>releaseStart=resolve);
  const startURL='**/api/v1/items/'+items[0].id+'/playback';
  await page.route(startURL,async route=>{
   startSeen=true;
   await startGate;
   await route.continue();
  });
  await page.route('**/api/v1/lists/'+queueID+'/cursor',route=>{
   if(stalled){pendingCursor=route;return;}
   return route.fulfill({status:409,json:{error:'Queue update rejected'}});
  },{times:1});
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  await expect.poll(()=>startSeen).toBe(true);
  await page.getByRole('button',{name:'Resume queue',exact:true}).click();
  if(stalled){
   await expect.poll(()=>!!pendingCursor).toBe(true);
   await page.clock.fastForward(10001);
  }
  await expect(page.getByRole('alert')).toHaveText(stalled?'Queue update timed out. Refresh the queue before retrying.':'Queue update rejected');
  await pendingCursor?.abort().catch(()=>{});
  releaseStart();
  await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
  await expect(page.locator('.player h2')).toHaveText(items[0].title);
  await page.unroute(startURL);
 }
 let releaseCursor!:()=>void,cursorStarted!:()=>void;
 const cursorGate=new Promise<void>(r=>releaseCursor=r),cursorWaiting=new Promise<void>(r=>cursorStarted=r);
 await page.route('**/api/v1/lists/'+queueID+'/cursor',async route=>{cursorStarted();await cursorGate;await route.continue();});
 try{
  await page.getByRole('button',{name:'Resume queue',exact:true}).click();await cursorWaiting;
  await page.getByRole('button',{name:'Close player',exact:true}).click();await expect(page.locator('.player')).toHaveCount(0);
  const refreshed=page.waitForResponse(response=>response.url().endsWith('/api/v1/lists')&&response.request().method()==='GET');
  const completed=page.waitForResponse(response=>response.url().endsWith('/lists/'+queueID+'/cursor')&&response.request().method()==='PUT');
  releaseCursor();await completed;await refreshed;
  await page.evaluate(()=>new Promise<void>(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  await expect(page.locator('.player')).toHaveCount(0);
 }finally{releaseCursor();}
 await page.unrouteAll({behavior:'wait'});
 await page.getByRole('button',{name:'All media',exact:true}).click();await second.click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 let releasePlayback!:()=>void,playbackStarted!:()=>void,lateSession='';
 const playbackGate=new Promise<void>(r=>releasePlayback=r),playbackWaiting=new Promise<void>(r=>playbackStarted=r);
 await page.route('**/api/v1/items/'+items[0].id+'/playback',async route=>{
  const response=await route.fetch();lateSession=(await response.json()).id;playbackStarted();
  await playbackGate;await route.fulfill({response});
 });
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await first.click();await page.getByLabel('Playback',{exact:true}).selectOption('transcode');
 // The held initial request may be direct; release it, then hold an explicit HLS request.
 releasePlayback();await playbackWaiting;
 await page.unrouteAll({behavior:'wait'});
 await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeEnabled();
 const held=new Promise<void>(r=>releasePlayback=r),waiting=new Promise<void>(r=>playbackStarted=r);
 await page.route('**/api/v1/items/'+items[0].id+'/playback',async route=>{
  const response=await route.fetch();lateSession=(await response.json()).id;playbackStarted();
  await held;await route.fulfill({response});
 });
 try{
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();await waiting;
  expect(lateSession).toBeTruthy();
  await page.getByRole('button',{name:'Close player',exact:true}).click();await second.click();
 }finally{releasePlayback();}
 await expect.poll(async()=>(await page.request.get('/api/v1/playback/'+lateSession+'/index.m3u8')).status()).toBe(404);
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);

 await expect(page.locator('.player h2')).toHaveText(items[1].title);

 // An unanswered creation must release the current player's controls.
 await page.unrouteAll({behavior:'wait'});
 const unanswered:Route[]=[];
 await page.route('**/api/v1/items/'+items[1].id+'/playback',route=>{unanswered.push(route);},{times:1});
 const apply=page.getByRole('button',{name:'Apply playback settings',exact:true});
 await apply.click();
 await expect.poll(()=>unanswered.length).toBe(1);
 await expect(page.getByRole('button',{name:'Preparing…',exact:true})).toBeDisabled();
 await page.clock.fastForward(120001);
 await expect(page.getByRole('alert')).toHaveText('Playback preparation timed out. Try again.');
 await expect(apply).toBeEnabled();
 await unanswered[0].abort().catch(()=>{});
 await page.getByRole('button',{name:'Retry playback',exact:true}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
});

test('an administrator adds a photo library and views a picture without playing it',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)
  expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const playbacks:string[]=[];
 page.on('request',r=>{if(/\/api\/v1\/items\/\d+\/(playback|probe)$/.test(r.url()))playbacks.push(r.url());});
 await page.goto('/');
 await page.getByText('Manage libraries',{exact:true}).click();
 await page.getByLabel('Name',{exact:true}).fill('Photo fixture');
 await page.getByLabel('Server folder').fill(photos);
 await page.getByLabel('Media type').selectOption('photo');
 await page.getByRole('button',{name:'Add library',exact:true}).click();
 await expect(page.getByLabel('Library',{exact:true}).locator('option').filter({hasText:'Photo fixture'})).toHaveCount(1);
 const library=(await (await page.request.get('/api/v1/libraries')).json()).find((l:{name:string})=>l.name==='Photo fixture');
 expect(library.kind).toBe('photo');
 expect((await page.request.post('/api/v1/scan',{headers})).status()).toBe(202);
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 await page.getByLabel('Library',{exact:true}).selectOption(String(library.id));
 const card=page.locator('.card').filter({has:page.getByRole('heading',{name:'Fixture beach',exact:true})});
 await expect(card).toHaveCount(1);
 await expect(card.getByText('PHOTO',{exact:true})).toBeVisible();
 await card.click();
 const picture=page.getByRole('img',{name:'Fixture beach',exact:true});
 await expect(picture).toBeVisible();
 await expect.poll(()=>picture.evaluate((i:HTMLImageElement)=>i.complete&&i.naturalWidth)).toBe(64);
 await expect(page.locator('video,audio')).toHaveCount(0);
 expect(playbacks).toEqual([]);
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await expect(picture).toHaveCount(0);
});

test('a music video names its artist, who narrows the library, and plays',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)
  expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 await page.goto('/');
 await page.getByText('Manage libraries',{exact:true}).click();
 await page.getByLabel('Name',{exact:true}).fill('Video fixture');
 await page.getByLabel('Server folder').fill(videos);
 await page.getByLabel('Media type').selectOption('musicvideo');
 await page.getByRole('button',{name:'Add library',exact:true}).click();
 await expect(page.getByLabel('Library',{exact:true}).locator('option').filter({hasText:'Video fixture'})).toHaveCount(1);
 const library=(await (await page.request.get('/api/v1/libraries')).json()).find((l:{name:string})=>l.name==='Video fixture');
 expect(library.kind).toBe('musicvideo');
 expect((await page.request.post('/api/v1/scan',{headers})).status()).toBe(202);
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 await page.getByLabel('Library',{exact:true}).selectOption(String(library.id));
 const card=page.locator('.card').filter({has:page.getByRole('heading',{name:'Fixture Song',exact:true})});
 await expect(card.getByText('MUSIC VIDEO',{exact:true})).toBeVisible();
 const images:string[]=[];
 page.on('request',r=>{if(/\/people\/\d+\/image$/.test(r.url()))images.push(r.url());});
 await card.click();
 await expect(page.locator('video')).toHaveCount(1);
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThan(0);
 await page.getByText('Cast & crew (1)',{exact:true}).click();
 await expect(page.getByText('Artist',{exact:true})).toBeVisible();
 // An artist has no image, so none is asked for.
 await expect(page.locator('details.people img.person')).toHaveCount(0);
 expect(images).toEqual([]);
 await page.getByRole('button',{name:'Titles with Fixture Band',exact:true}).click();
 await expect(page.locator('.card h2')).toHaveText(['Fixture Song']);
 await page.getByRole('button',{name:'Clear person Fixture Band',exact:true}).click();
});

test('music library tags and decoded audio queue playback',async({page,browserName})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)
  expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 await page.goto('/');
 await page.getByText('Manage libraries',{exact:true}).click();
 await page.getByLabel('Name',{exact:true}).fill('Music fixture');
 await page.getByLabel('Server folder').fill(music);
 await page.getByLabel('Media type').selectOption('music');
 await page.getByRole('button',{name:'Add library',exact:true}).click();
 await expect(page.getByLabel('Library',{exact:true}).locator('option').filter({hasText:'Music fixture'})).toHaveCount(1);
 expect((await page.request.post('/api/v1/scan',{headers})).status()).toBe(202);
 await expect.poll(async()=> (await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const libraries=await (await page.request.get('/api/v1/libraries')).json();
 const library=libraries.find((l:{name:string})=>l.name==='Music fixture');
 const tracks=await (await page.request.get('/api/v1/items?library='+library.id)).json();
 expect(tracks.map((t:{title:string})=>t.title)).toEqual(['First track','Second track']);
 await page.getByRole('button',{name:'Music albums',exact:true}).click();
 await page.getByRole('button',{name:/ALBUM Fixture Album Fixture Artist · 2 tracks/}).click();
 await expect(page.locator('h1')).toHaveText('Fixture Album');
 await expect(page.getByRole('button',{name:/MUSIC ▶ First track/})).toBeVisible();
 await page.getByRole('button',{name:'Back to albums',exact:true}).click();
 await page.getByRole('button',{name:'Music artists',exact:true}).click();
 // The fixture's tracks sit in the library's own folder, so the artist has no
 // folder and no image: the card drops the image rather than show it broken.
 await expect(page.getByRole('button',{name:/ARTIST Fixture Artist 1 albums · 2 tracks/}).locator('img')).toHaveCount(0);
 await page.getByRole('button',{name:/ARTIST Fixture Artist 1 albums · 2 tracks/}).click();
 await expect(page.locator('h1')).toHaveText('Fixture Artist');
 await expect(page.getByRole('button',{name:/ALBUM Fixture Album Fixture Artist · 2 tracks/})).toBeVisible();
 await page.getByRole('button',{name:'All artist tracks',exact:true}).click();
 await expect(page.getByRole('button',{name:/MUSIC ▶ Second track/})).toBeVisible();
 await page.getByRole('button',{name:'Back to artists',exact:true}).click();
 await expect(page.getByRole('button',{name:/ARTIST Fixture Artist/})).toBeVisible();
 const cover=await page.evaluate(async id=>{
  const image=new Image();image.src='/api/v1/items/'+id+'/artwork';await image.decode();
  return [image.naturalWidth,image.naturalHeight];
 },tracks[0].id);
 expect(cover).toEqual([32,32]);
 expect((await page.request.post('/api/v1/lists',{headers,data:{Name:'Music queue',Kind:'queue',ItemIDs:tracks.map((t:{id:number})=>t.id)}})).status()).toBe(201);
 await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
 await page.getByRole('button',{name:'Music queue · queue',exact:true}).click();
 await page.getByRole('button',{name:'Resume queue',exact:true}).click();
 const player=page.getByLabel('Music player',{exact:true});
 await expect(page.locator('.player h2')).toHaveText('First track');
 await expect(page.getByText('Fixture Artist · Fixture Album',{exact:true})).toBeVisible();
 await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeGreaterThan(.25);
 await page.getByRole('button',{name:'Show lyrics',exact:true}).click();
 await player.evaluate((a:HTMLAudioElement)=>a.pause());
 await page.getByRole('button',{name:'Jump here',exact:true}).click();
 // [00:01.50] with [offset:+500]: a positive offset shows the line 0.5 s sooner.
 await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeCloseTo(1, 2);
 // Enhanced LRC: word stamps are not shown, and words sung by now are marked
 // (the first at 0.9 s after the offset, the second at 1.9 s).
 const wordLine=page.getByRole('button',{name:'Word by word',exact:true});
 await expect(wordLine.locator('span.sung')).toHaveText(['Word']);
 await expect(page.getByRole('list',{name:'Lyrics',exact:true})).not.toContainText('<00:');
 await player.evaluate(async(a:HTMLAudioElement)=>{a.currentTime=a.duration-.15;await a.play();});
 await expect(page.locator('.player h2')).toHaveText('Second track');
 await expect.poll(()=>page.locator('.player img').evaluate((image:HTMLImageElement)=>image.naturalWidth)).toBe(32);
 await expect(page.getByRole('list',{name:'Lyrics',exact:true})).toHaveCount(0);
 await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeGreaterThan(.25);
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await expect(player).toHaveCount(0);
 const endpoint='/api/v1/items/'+tracks[0].id+'/playback';
 const assets=new Set<string>();
 const onAsset=(response:import('@playwright/test').Response)=>{
  const path=new URL(response.url()).pathname;
  if(response.ok()&&response.headers()['content-type']==='audio/mp4')assets.add(path);
 };
 page.on('response',onAsset);
 await page.route('**'+endpoint,route=>{
  if(route.request().method()!=='POST')return route.fallback();
  const body=route.request().postDataJSON();
  body.Capabilities.containers=[];
  body.Capabilities.hls_transports=['fmp4'];
  return route.continue({postData:JSON.stringify(body)});
 });
 const creation=(start?:number)=>page.waitForResponse(response=>{
  const request=response.request();
  return new URL(response.url()).pathname===endpoint&&request.method()==='POST'
   &&(start===undefined||request.postDataJSON().Start===start);
 });
 async function verifyAudio(response:Awaited<ReturnType<typeof creation>>){
  expect(response.status()).toBe(201);
  const session=await response.json();
  expect(session.mode).toBe('transcode');
  const base='/api/v1/playback/'+session.id;
  for(const file of ['v0-init.mp4','v0-0.m4s']){
   await expect.poll(()=>assets.has(base+'/'+file)).toBe(true);
  }
  await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.readyState)).toBeGreaterThanOrEqual(2);
  const time=await player.evaluate((a:HTMLAudioElement)=>a.currentTime);
  await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeGreaterThan(time+.1);
  return session;
 }
 const initialCreation=creation();
 await page.getByRole('button',{name:'Play queue from here',exact:true}).first().click();
 const initial=await verifyAudio(await initialCreation);
 const initialSrc=await player.evaluate((a:HTMLAudioElement)=>a.currentSrc);
 await page.getByRole('button',{name:'Show lyrics',exact:true}).click();
 await player.evaluate((a:HTMLAudioElement)=>a.pause());
 const lyricCreation=creation(1);
 await page.getByRole('button',{name:'Jump here',exact:true}).click();
 const restarted=await verifyAudio(await lyricCreation);
 expect(restarted.start).toBe(1);
 expect(restarted.id).not.toBe(initial.id);
 expect(await player.evaluate((a:HTMLAudioElement)=>a.currentSrc)).not.toBe(initialSrc);
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await expect.poll(async()=> (await page.request.get(restarted.url)).status()).toBe(404);
 await page.unroute('**'+endpoint);
 page.off('response',onAsset);

 if(browserName==='chromium'){
  const playback='**/api/v1/items/'+tracks[0].id+'/playback';
  await page.route(playback,async route=>{
   const body=route.request().postDataJSON();
   expect(body.Capabilities.containers).toContain('hls');
   body.Capabilities.containers=['hls'];
   await route.continue({postData:JSON.stringify(body)});
  },{times:1});
  const created=page.waitForResponse(response=>response.url().endsWith('/items/'+tracks[0].id+'/playback')&&response.request().method()==='POST');
  await page.getByRole('button',{name:'Play queue from here',exact:true}).first().click();
  const response=await created;
  expect(response.status()).toBe(201);
  const session=await response.json();
  await expect(page.getByText('AAC HLS music conversion',{exact:true})).toBeVisible();
  await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeGreaterThan(.25);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
  await expect.poll(async()=> (await page.request.get(session.url)).status()).toBe(404);
 }

 await page.clock.install();
 let stalledStart:Route|undefined;
 await page.route('**/api/v1/items/'+tracks[0].id+'/playback',route=>{stalledStart=route;},{times:1});
 await page.getByRole('button',{name:'Play queue from here',exact:true}).first().click();
 await expect.poll(()=>!!stalledStart).toBe(true);
 await page.clock.fastForward(120001);
 await expect(page.getByRole('alert')).toHaveText('Playback preparation timed out. Try again.');
 await stalledStart?.abort().catch(()=>{});
 const retried=page.waitForRequest(r=>r.method()==='POST'&&r.url().endsWith('/items/'+tracks[0].id+'/playback'));
 await page.getByRole('button',{name:'Retry playback',exact:true}).click();
 await retried;
 await expect(page.locator('.player h2')).toHaveText('First track');
 await expect.poll(()=>player.evaluate((a:HTMLAudioElement)=>a.currentTime)).toBeGreaterThan(.25);

 await player.evaluate(async(a:HTMLAudioElement)=>{a.currentTime=a.duration-.15;await a.play();});
 await expect(page.locator('.player h2')).toHaveText('Second track');
});

// Keep new media-library scenarios after the original TV-only fixture workflows.
for(const kind of ['video','music','native HLS'] as const){
 test('initial '+kind+' media failure detects an expired session',async({page})=>{
  const headers={'X-OVL-Request':'1'};
  if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
  await signIn(page);
  const folder=kind==='music'?music:media,libraryKind=kind==='music'?'music':'tv';
  let libraries=await (await page.request.get('/api/v1/libraries')).json();
  if(!libraries.some((l:{kind:string})=>l.kind===libraryKind)){
   expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Initial failure '+kind,Path:folder,Kind:libraryKind}})).status()).toBe(201);
   libraries=await (await page.request.get('/api/v1/libraries')).json();
  }
  await page.request.post('/api/v1/scan',{headers});
  await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
  const libraryID=libraries.find((l:{kind:string})=>l.kind===libraryKind).id;
  const item=(await (await page.request.get('/api/v1/items?library='+libraryID)).json())[0];
  // Force the native fallback, including on engines where HLS normally uses MSE.
  if(kind==='native HLS')await page.addInitScript(()=>{
   Object.defineProperty(window,'MediaSource',{value:undefined,configurable:true});
   Object.defineProperty(window,'ManagedMediaSource',{value:undefined,configurable:true});
   Object.defineProperty(window,'WebKitMediaSource',{value:undefined,configurable:true});
  });
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // Direct mode allocates no server session. The synthetic native playlist response
  // exercises the native element's error path without leaving a transcoder behind.
  await page.route('**/api/v1/items/'+item.id+'/playback',async route=>{
   const request=route.request().postDataJSON();
   const response=await route.fetch({postData:{...request,Mode:'direct'}});
   expect(response.status()).toBe(200);
   const playback=await response.json();
   if(kind==='native HLS'){playback.mode='remux';playback.url='/api/v1/playback/native-expiry/master.m3u8';}
   await route.fulfill({response,json:playback});
  });
  const mediaURL=kind==='native HLS'?'**/api/v1/playback/native-expiry/master.m3u8':'**/api/v1/items/'+item.id+'/file';
  let rejected=0,checks=0,progress=0;
  page.on('request',r=>{const u=new URL(r.url());if(u.pathname==='/api/v1/me')checks++;if(u.pathname.endsWith('/progress'))progress++;});
  await page.route(mediaURL,async route=>{
   if(kind==='native HLS')await expect(page.locator('video')).toHaveAttribute('src','/api/v1/playback/native-expiry/master.m3u8');
   if(!rejected++)expect((await page.request.post('/api/v1/logout',{headers})).status()).toBe(200);
   await route.fulfill({status:401,contentType:'text/plain',body:'authentication required'});
  });
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
  await expect(page.getByRole('heading',{name:'Welcome back.'})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Your session has ended. Sign in again.');
  expect(rejected).toBeGreaterThan(0);expect(checks).toBe(1);expect(progress).toBe(0);
  await expect(page.locator('video,audio')).toHaveCount(0);
 });
}

test('media errors coalesce bounded session checks and retain valid accounts',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 if(!(await (await page.request.get('/api/v1/libraries')).json()).some((l:{kind:string})=>l.kind==='tv'))expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Media errors TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const libraries=await (await page.request.get('/api/v1/libraries')).json();
 const library=libraries.find((l:{kind:string})=>l.kind==='tv');
 const item=(await (await page.request.get('/api/v1/items?library='+library.id)).json())[0];
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();
 await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
 await expect.poll(()=>page.locator('video').evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(2);
 await page.clock.install();
 const checks:Route[]=[];await page.route('**/api/v1/me',route=>{checks.push(route);});
 const fail=()=>page.locator('video').evaluate(v=>{v.dispatchEvent(new Event('error'));});
 try{
  await fail();await expect.poll(()=>checks.length).toBe(1);
  await fail();await fail();expect(checks.length).toBe(1);
  // A stuck status check releases its admission slot after ten seconds.
  await page.clock.runFor(10001);
  await fail();await expect.poll(()=>checks.length).toBe(2);
  await checks[1].fulfill({status:503,contentType:'application/json',body:JSON.stringify({error:'busy'})});
  await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('This media could not be played. Try transcoding.');
  // Closing aborts a pending check; its later 401 must not expire the account.
  // The previous response may still be settling. Repeated errors coalesce once
  // this third check starts, so wait for that observable request boundary.
  await expect.poll(async()=>{await fail();return checks.length;}).toBe(3);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
  await checks[2].fulfill({status:401,contentType:'application/json',body:'{}'}).catch(()=>{});
  await expect(page.getByRole('button',{name:'Sign out',exact:true})).toBeVisible();
 }finally{await page.unrouteAll({behavior:'ignoreErrors'});}
});

test('fragmented MP4 switches decoded video renditions in one session',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const folder=join(root,'adaptive');mkdirSync(folder);
 execFileSync('ffmpeg',['-nostdin','-v','error','-f','lavfi','-i','testsrc2=size=1280x720:rate=24',
  '-t','24','-c:v','libx264','-preset','ultrafast','-threads','2',join(folder,'Adaptive fixture.mp4')]);
 expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Adaptive fixture',Path:folder,Kind:'movie'}})).status()).toBe(201);
 expect((await page.request.post('/api/v1/scan',{headers})).status()).toBe(202);
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=(await (await page.request.get('/api/v1/items')).json()).find((item:{title:string})=>item.title==='Adaptive fixture');
 expect(item).toBeDefined();
 const endpoint='/api/v1/items/'+item.id+'/playback';
 let adaptiveRequested=false;
 await page.route('**'+endpoint,route=>{
  if(!adaptiveRequested||route.request().method()!=='POST')return route.fallback();
  const body=route.request().postDataJSON();
  body.Capabilities.hls_transports=['fmp4'];
  return route.continue({postData:JSON.stringify(body)});
 });
 const assets=new Set<string>();
 let starts=0;
 page.on('response',response=>{
  const path=new URL(response.url()).pathname;
  if(path===endpoint&&response.request().method()==='POST'&&adaptiveRequested)starts++;
  if(response.ok()&&response.headers()['content-type']==='video/mp4')assets.add(path);
 });
 await page.goto('/');
 await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 const chunks=readdirSync(resolve('dist/assets')).filter(file=>/^hls-.*\.js$/.test(file));
 expect(chunks).toHaveLength(1);
 // Steer the real hls.js instance without simulating bandwidth or replacing segments.
 await page.evaluate(async path=>{
  const {default:Hls}=await import(path);
  const load=Hls.prototype.loadSource;
  Hls.prototype.loadSource=function(url:string){
   if(document.body.dataset.testAdaptive==='enabled'){
    this.config.autoStartLoad=false;
    this.once(Hls.Events.MANIFEST_PARSED,()=>{
     this.startLevel=this.levels.findIndex((entry:{height:number})=>entry.height===720);
     this.startLoad(0);
    });
    Reflect.set(window,'ovlTestSelectHeight',(height:number)=>{
     const level=this.levels.findIndex((entry:{height:number})=>entry.height===height);
     if(level<0)throw Error('Missing HLS rendition at '+height);
     this.currentLevel=level;
    });
   }
   return load.call(this,url);
  };
 },'/assets/'+chunks[0]);
 await page.getByRole('button',{name:'All media',exact:true}).click();
 await page.getByRole('button').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
 const video=page.locator('video');
 await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>element.readyState)).toBeGreaterThanOrEqual(2);
 await page.getByLabel('Playback',{exact:true}).selectOption('transcode');
 await page.getByLabel('Adaptive renditions (transcoding)',{exact:true}).check();
 await page.evaluate(()=>{document.body.dataset.testAdaptive='enabled';});
 adaptiveRequested=true;
 const creation=page.waitForResponse(response=>new URL(response.url()).pathname===endpoint&&response.request().method()==='POST');
 await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
 const response=await creation;
 expect(response.status()).toBe(201);
 expect(response.request().postDataJSON().Adaptive).toBe(true);
 const session=await response.json();
 const base='/api/v1/playback/'+session.id;
 const checkLevel=async(index:number,height:number)=>{
  await expect.poll(()=>assets.has(base+'/v'+index+'-init.mp4')).toBe(true);
  await expect.poll(()=>[...assets].some(path=>path.startsWith(base+'/v'+index+'-')&&path.endsWith('.m4s'))).toBe(true);
  await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>element.videoHeight)).toBe(height);
  const frames=await video.evaluate((element:HTMLVideoElement)=>element.getVideoPlaybackQuality().totalVideoFrames);
  await expect.poll(()=>video.evaluate((element:HTMLVideoElement)=>element.getVideoPlaybackQuality().totalVideoFrames)).toBeGreaterThan(frames);
 };
 await checkLevel(0,720);
 const source=await video.evaluate((element:HTMLVideoElement)=>element.currentSrc);
 expect(source).toBeTruthy();
 for(const [index,height] of [[1,480],[0,720]]){
  await page.evaluate(height=>Reflect.get(window,'ovlTestSelectHeight')(height),height);
  await checkLevel(index,height);
  expect(await video.evaluate((element:HTMLVideoElement)=>element.currentSrc)).toBe(source);
 }
 expect(starts).toBe(1);
 await page.getByRole('button',{name:'Close player',exact:true}).click();
 await expect.poll(async()=> (await page.request.get(session.url)).status()).toBe(404);
});

// Native HLS may start an unfinished (EVENT, no ENDLIST) playlist near its live
// edge. A remux that is still being written must still begin at its first frame.
test('remux of a still-growing playlist starts at the beginning',async({page,browserName})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const live=join(root,'live');
 let libraries=await (await page.request.get('/api/v1/libraries')).json();
 if(!libraries.some((l:{name:string})=>l.name==='Live edge')){
  // This library persists; earlier tests that take the newest item skip its 'Growing' series.
  mkdirSync(live,{recursive:true});
  execFileSync('ffmpeg',['-nostdin','-v','error','-y','-f','lavfi','-i','testsrc2=size=640x360:rate=24','-f','lavfi','-i','sine=frequency=440','-t','40','-c:v','libx264','-preset','ultrafast','-g','48','-sc_threshold','0','-c:a','aac',join(live,'Growing.S01E01.mp4')]);
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Live edge',Path:live,Kind:'tv'}})).status()).toBe(201);
  libraries=await (await page.request.get('/api/v1/libraries')).json();
 }
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const libraryID=libraries.find((l:{name:string})=>l.name==='Live edge').id;
 const item=(await (await page.request.get('/api/v1/items?library='+libraryID)).json())[0];
 expect((await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:0,Watched:false}})).status()).toBe(200);
 // Present every variant playlist as unfinished, as during a long remux.
 let unfinished=0;
 await page.route('**/api/v1/playback/*/v0.m3u8',async route=>{
  const response=await route.fetch(),text=await response.text();
  unfinished++;
  await route.fulfill({response,body:text.replace('#EXT-X-ENDLIST\n','')});
 });
 const sessions:string[]=[];
 page.on('response',async r=>{if(r.request().method()==='POST'&&new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback'&&r.status()===201)sessions.push((await r.json()).id);});
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
  const video=page.locator('video');
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  await video.evaluate((v:HTMLVideoElement)=>{v.pause();v.currentTime=0;});
  await page.getByLabel('Playback',{exact:true}).selectOption('remux');
  const created=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/items/'+item.id+'/playback'&&r.request().method()==='POST');
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  const session=await (await created).json();
  expect(session.mode).toBe('remux');
  expect(session.start).toBe(0);
  // Autoplay may still replace the source; a superseded play() is aborted.
  await video.evaluate((v:HTMLVideoElement)=>{void v.play().catch(()=>{});});
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.currentTime)).toBeGreaterThan(0.2);
  // About 40 s published at 4 s per segment: a live-edge start would be near 28 s.
  expect(await video.evaluate((v:HTMLVideoElement)=>v.currentTime)).toBeLessThan(3);
  expect(unfinished).toBeGreaterThan(0);
  if(browserName==='webkit'&&await video.evaluate((v:HTMLVideoElement)=>!!v.canPlayType('application/vnd.apple.mpegurl'))){
   expect(new URL(await video.evaluate((v:HTMLVideoElement)=>v.currentSrc)).pathname).toBe('/api/v1/playback/'+session.id+'/index.m3u8');
  }
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{
  await page.unrouteAll({behavior:'ignoreErrors'});
  for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers}).catch(()=>{});
 }
});

// Autoplay waits for HAVE_ENOUGH_DATA. After an fMP4 remux seek, hls.js holds
// one fragment of an unfinished playlist until its reload a target duration
// later; Firefox stayed at HAVE_FUTURE_DATA, where play() may already start.
test('HLS playback starts once it can play, without waiting for more data',async({page,browserName})=>{
 // WebKit remux uses native HLS. Forced onto hls.js here, WebKit intermittently
 // plays without advancing after a seek (the known hls.js stall in VALIDATION).
 test.skip(browserName==='webkit','known intermittent WebKit hls.js seek stall; remux uses native HLS there');
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 // A 12 s title can reach HAVE_ENOUGH_DATA from one fragment; use the 40 s one.
 const live=join(root,'live');
 let libraries=await (await page.request.get('/api/v1/libraries')).json();
 if(!libraries.some((l:{name:string})=>l.name==='Live edge')){
  mkdirSync(live,{recursive:true});
  execFileSync('ffmpeg',['-nostdin','-v','error','-y','-f','lavfi','-i','testsrc2=size=640x360:rate=24','-f','lavfi','-i','sine=frequency=440','-t','40','-c:v','libx264','-preset','ultrafast','-g','48','-sc_threshold','0','-c:a','aac',join(live,'Growing.S01E01.mp4')]);
  expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Live edge',Path:live,Kind:'tv'}})).status()).toBe(201);
  libraries=await (await page.request.get('/api/v1/libraries')).json();
 }
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const libraryID=libraries.find((l:{name:string})=>l.name==='Live edge').id;
 const item=(await (await page.request.get('/api/v1/items?library='+libraryID)).json())[0];
 expect((await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:0,Watched:false}})).status()).toBe(200);
 const endpoint='/api/v1/items/'+item.id+'/playback';
 await page.route('**'+endpoint,route=>{
  const r=route.request();if(r.method()!=='POST'||r.postDataJSON().Mode!=='remux')return route.fallback();
  const body=r.postDataJSON();body.Capabilities.hls_transports=['fmp4'];return route.continue({postData:JSON.stringify(body)});
 });
 // The server hold now lists two fragments up front. Recreate the state
 // that stalled: the first playlist after the seek names one fragment and
 // is unfinished. Later reloads pass through.
 // Only the new session's playlist is trimmed: a late reload of the
 // pre-seek session must not use up the one trim.
 let trimNext=false,trimmed=0,before='';
 await page.route('**/api/v1/playback/*/v0.m3u8',async route=>{
  const response=await route.fetch(),text=await response.text();
  if(!trimNext||!before||route.request().url().includes(before))return route.fulfill({response,body:text});
  trimNext=false;trimmed++;
  const lines=text.split('\n'),first=lines.findIndex(l=>l.startsWith('#EXTINF'));
  await route.fulfill({response,body:lines.slice(0,first+2).join('\n')+'\n'});
 });
 const sessions:string[]=[];
 page.on('response',async r=>{if(r.request().method()==='POST'&&new URL(r.url()).pathname===endpoint&&r.status()===201)sessions.push((await r.json()).id);});
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
  const video=page.locator('video');
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  await video.evaluate((v:HTMLVideoElement)=>{v.pause();v.currentTime=0;});
  await page.getByLabel('Playback',{exact:true}).selectOption('remux');
  const created=page.waitForResponse(r=>new URL(r.url()).pathname===endpoint&&r.request().method()==='POST');
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  const first=await (await created).json();
  expect(first.mode).toBe('remux');
  before=first.id;
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.currentSrc.startsWith('blob:'))).toBe(true);
  // Seeking to 31 s copies video from the 30 s keyframe.
  const seeked=page.waitForResponse(r=>new URL(r.url()).pathname===endpoint&&r.request().method()==='POST'&&r.request().postDataJSON().Start===31);
  trimNext=true;
  await page.getByLabel(/Jump to/).fill('31');
  const session=await (await seeked).json();
  expect(session.start).toBeCloseTo(30,0);
  const lead=31-session.start;
  // No test-side play(): the player must start on its own, before hls.js
  // reloads the playlist one 4 s target duration later.
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement,lead:number)=>({playing:!v.paused,advanced:v.currentTime>lead+0.5}),lead),{timeout:3500}).toEqual({playing:true,advanced:true});
  expect(trimmed).toBe(1);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{
  await page.unrouteAll({behavior:'ignoreErrors'});
  for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers}).catch(()=>{});
 }
});

// play() at canplay must not undo a pause made while the stream was loading.
test('a pause before playback can start is kept',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 // Other cases add libraries elsewhere; make sure the shared fixture folder is one.
 const items=async()=>(await (await page.request.get('/api/v1/items')).json()).find((i:{series:string,season:number,episode:number})=>i.series==='Example'&&i.season===1&&i.episode===2);
 if(!await items())expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Pause TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=await items();
 expect(item).toBeDefined();
 expect((await page.request.put('/api/v1/items/'+item.id+'/progress',{headers,data:{Position:0,Watched:false}})).status()).toBe(200);
 const endpoint='/api/v1/items/'+item.id+'/playback';
 // The first fragment is slow, so the pause lands before canplay.
 let released=false;
 await page.route(/\/api\/v1\/playback\/[^/]+\/v0-0\.(ts|m4s)$/,async route=>{await new Promise(r=>setTimeout(r,1500));released=true;await route.continue().catch(()=>{});});
 const sessions:string[]=[];
 page.on('response',async r=>{if(r.request().method()==='POST'&&new URL(r.url()).pathname===endpoint&&r.status()===201)sessions.push((await r.json()).id);});
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).click();
  const video=page.locator('video');
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(1);
  await video.evaluate((v:HTMLVideoElement)=>{v.pause();v.currentTime=0;});
  await page.getByLabel('Playback',{exact:true}).selectOption('remux');
  const created=page.waitForResponse(r=>new URL(r.url()).pathname===endpoint&&r.request().method()==='POST');
  await page.getByRole('button',{name:'Apply playback settings',exact:true}).click();
  const session=await (await created).json();
  expect(session.mode).toBe('remux');
  // hls.js attaches a blob: source; native WebKit HLS loads the playlist URL.
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement,id:string)=>v.currentSrc.startsWith('blob:')||v.currentSrc.includes(id),session.id)).toBe(true);
  expect(await video.evaluate((v:HTMLVideoElement)=>v.readyState)).toBeLessThan(3);
  // As a user would: start, then pause, before any media data has arrived.
  await video.evaluate((v:HTMLVideoElement)=>{void v.play().catch(()=>{});v.pause();});
  await expect.poll(()=>released).toBe(true);
  await expect.poll(()=>video.evaluate((v:HTMLVideoElement)=>v.readyState)).toBeGreaterThanOrEqual(3);
  await page.waitForTimeout(1000);
  expect(await video.evaluate((v:HTMLVideoElement)=>({paused:v.paused,time:v.currentTime<0.2}))).toEqual({paused:true,time:true});
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{
  await page.unrouteAll({behavior:'ignoreErrors'});
  for(const id of sessions)await page.request.delete('/api/v1/playback/'+id,{headers}).catch(()=>{});
 }
});
// Reused across engines, like the administrator's, to stay under the sign-in limit.
let parentalViewerCookie:Cookie|undefined;
// Signs a second account into its own browser context, reusing its session
// across tests because sign-ins are rate limited.
async function signInViewer(context:BrowserContext,name:string,secret:string){
 const headers={'X-OVL-Request':'1'};
 const viewer=await context.newPage();
 if(parentalViewerCookie)await context.addCookies([parentalViewerCookie]);
 if(!parentalViewerCookie||!(await viewer.request.get('/api/v1/me',{headers})).ok()){
  await context.clearCookies();
  // Earlier cases in this engine's run may have used the minute's sign-ins.
  let status=0;
  for(const until=Date.now()+65000;Date.now()<until;await new Promise(r=>setTimeout(r,2000))){
   status=(await viewer.request.post('/api/v1/login',{headers,data:{Name:name,Password:secret}})).status();
   if(status!==429)break;
  }
  expect(status).toBe(200);
  parentalViewerCookie=(await context.cookies()).find(c=>c.name==='ovl_session');
 }
 return viewer;
}

test('a parental limit set in the UI hides a title rated above it',async({page,browser})=>{
 test.setTimeout(150000);
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const find=async(episode:number)=>(await (await page.request.get('/api/v1/items')).json()).find((i:{series:string,season:number,episode:number})=>i.series==='Example'&&i.season===1&&i.episode===episode);
 if(!await find(2))expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Parental TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const mature=await find(2),other=await find(1);
 expect(mature).toBeDefined();expect(other).toBeDefined();
 const viewerName='parental-viewer',viewerPassword='parental-test-password-123';
 const existing=(await (await page.request.get('/api/v1/users')).json()).find((u:{name:string})=>u.name===viewerName);
 if(!existing)expect((await page.request.post('/api/v1/users',{headers,data:{Name:viewerName,Password:viewerPassword,Libraries:[...new Set([mature.library_id,other.library_id])]}})).status()).toBe(201);
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  // Rate the title through the metadata form.
  await page.locator('.card').filter({has:page.getByRole('heading',{name:mature.title,exact:true})}).first().click();
  await page.getByText('Edit title and metadata',{exact:true}).click();
  await page.getByLabel('Official rating',{exact:true}).fill('TV-MA');
  await page.getByRole('button',{name:'Save metadata',exact:true}).click();
  await expect(page.getByText('Metadata saved.')).toBeVisible();
  await expect(page.getByRole('heading',{name:`${mature.title} Rated TV-MA`,exact:true})).toBeVisible();
  await expect(page.getByLabel('Official rating',{exact:true})).toHaveValue('TV-MA');
  await page.getByRole('button',{name:'Close player',exact:true}).click();
  // Limit the viewer through the account form.
  await page.getByText('Manage accounts',{exact:true}).click();
  await page.getByRole('button',{name:viewerName,exact:true}).click();
  await page.getByLabel('Parental limit',{exact:true}).selectOption({label:'Up to PG-13'});
  await page.getByRole('button',{name:'Save parental limit',exact:true}).click();
  await expect(page.getByText('Parental limit updated.')).toBeVisible();
  const account=(await (await page.request.get('/api/v1/users')).json()).find((u:{name:string})=>u.name===viewerName);
  expect(account.parental).toEqual({max_age:13,block_unrated:false});
  // The viewer, in its own browser context, sees the other title only.
  const context=await browser.newContext({baseURL:'http://127.0.0.1:18096'});
  try{
   const viewer=await signInViewer(context,viewerName,viewerPassword);
   await viewer.goto('/');await expect(viewer.getByRole('heading',{name:'Your library'})).toBeVisible();
   await viewer.getByRole('button',{name:'All media',exact:true}).click();
   await expect(viewer.locator('.card').filter({has:viewer.getByRole('heading',{name:other.title,exact:true})}).first()).toBeVisible();
   await expect(viewer.locator('.card').filter({has:viewer.getByRole('heading',{name:mature.title,exact:true})})).toHaveCount(0);
   expect((await viewer.request.get('/api/v1/items/'+mature.id+'/file')).status()).toBe(404);
  }finally{await context.close();}
 }finally{
  // Leave the shared fixture unrated and the viewer unlimited.
  await page.request.patch('/api/v1/items/'+mature.id,{headers,data:{Title:mature.title,Overview:mature.overview,OfficialRating:''}});
  const account=(await (await page.request.get('/api/v1/users')).json()).find((u:{name:string})=>u.name===viewerName);
  if(account)await page.request.put('/api/v1/users/'+account.id+'/parental',{headers,data:{MaxAge:null,BlockUnrated:false}});
 }
});

test('an administrator adds a tuner and watches a live channel with its guide',async({page})=>{
 test.setTimeout(120000);
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 // A local HTTP source standing in for an IPTV stream.
 const tv=join(root,'tv');mkdirSync(tv,{recursive:true});
 const stream=join(tv,'news.ts');
 execFileSync('ffmpeg',['-nostdin','-v','error','-y','-f','lavfi','-i','testsrc2=size=640x360:rate=25','-f','lavfi','-i','sine=frequency=440','-t','16','-c:v','libx264','-preset','ultrafast','-g','25','-c:a','aac','-f','mpegts',stream]);
 const {createServer}=await import('node:http');const {readFileSync}=await import('node:fs');
 const body=readFileSync(stream);
 // A 1×1 PNG channel logo, which the server fetches for the browser.
 const logo=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==','base64');
 const source=createServer((req,res)=>{if(req.url==='/logo.png'){res.writeHead(200,{'Content-Type':'image/png','Content-Length':logo.length});res.end(logo);return;}res.writeHead(200,{'Content-Type':'video/mp2t','Content-Length':body.length});res.end(body);});
 await new Promise<void>(r=>source.listen(0,'127.0.0.1',()=>r()));
 const port=(source.address() as {port:number}).port;
 const name=`Browser news ${test.info().project.name}`;
 writeFileSync(join(tv,'tv.m3u'),`#EXTM3U\n#EXTINF:-1 tvg-id="news" tvg-chno="7" tvg-logo="http://127.0.0.1:${port}/logo.png",${name}\nhttp://127.0.0.1:${port}/news.ts\n`);
 const stamp=(t:number)=>new Date(t*1000).toISOString().replace(/[-:T]/g,'').slice(0,14)+' +0000';
 const now=Math.floor(Date.now()/1000);
 writeFileSync(join(tv,'guide.xml'),`<tv><programme start="${stamp(now-600)}" stop="${stamp(now+600)}" channel="news"><title>Evening bulletin</title><desc>Today's stories</desc></programme></tv>`);
 const tunerName=`Antenna ${test.info().project.name}`;
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  // Live TV shows for administrators even before any tuner exists.
  await page.getByRole('button',{name:'Live TV',exact:true}).click();
  await page.getByText('Manage Live TV',{exact:true}).click();
  await page.getByLabel('Tuner name',{exact:true}).fill(tunerName);
  await page.getByLabel('M3U playlist',{exact:true}).fill(join(tv,'tv.m3u'));
  await page.getByLabel('XMLTV guide',{exact:true}).fill(join(tv,'guide.xml'));
  await page.getByRole('button',{name:'Add tuner',exact:true}).click();
  await expect(page.getByText(`${tunerName}`,{exact:true})).toBeVisible();
  const card=page.locator('.card').filter({has:page.getByRole('heading',{name,exact:true})});
  await expect(card).toContainText('Now: Evening bulletin');
  const shown=card.locator('img.logo');
  await expect(shown).toBeVisible();
  await expect.poll(()=>shown.evaluate((img:HTMLImageElement)=>img.complete&&img.naturalWidth)).toBe(1);
  // The logo and number stay inside the card's artwork, even at the
  // narrowest card width.
  const viewport=page.viewportSize();
  await page.setViewportSize({width:420,height:800});
  const poster=await card.locator('.poster').boundingBox(),mark=await card.locator('.mark').boundingBox();
  expect(poster&&mark&&mark.y>=poster.y&&mark.y+mark.height<=poster.y+poster.height&&mark.x+mark.width<=poster.x+poster.width).toBe(true);
  if(viewport)await page.setViewportSize(viewport);
  await card.click();
  await expect(page.getByRole('heading',{name:`7 ${name}`,exact:true})).toBeVisible();
  await expect(page.getByText("Today's stories")).toBeVisible();
  await page.locator('.livetv video').evaluate((v:HTMLVideoElement)=>{v.muted=true;void v.play().catch(()=>{});});
  await expect.poll(()=>page.locator('.livetv video').evaluate((v:HTMLVideoElement)=>v.currentTime),{timeout:45000}).toBeGreaterThan(0.5);
  await page.getByRole('button',{name:'Stop live TV',exact:true}).click();
  await expect(page.locator('.livetv video')).toHaveCount(0);
 }finally{
  source.close();
  const tuners=await (await page.request.get('/api/v1/livetv/tuners')).json();
  for(const t of tuners.filter((t:{name:string})=>t.name===tunerName))await page.request.delete('/api/v1/livetv/tuners/'+t.id,{headers});
 }
});

test('a 16:9 video does not move the page when its picture arrives',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const find=async()=>(await (await page.request.get('/api/v1/items')).json()).find((i:{series:string,season:number,episode:number})=>i.series==='Example'&&i.season===1&&i.episode===1);
 if(!await find())expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Box TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=await find();expect(item).toBeDefined();
 // Narrow and tall, so the 70vh cap does not hide a change of shape: the
 // browser's 2:1 default box and a 16:9 one differ in height here.
 await page.setViewportSize({width:800,height:1000});
 // Hold playback, so the video is measured before it has a source.
 let release=()=>{};const held=new Promise<void>(r=>{release=r;});
 const playback=/\/api\/v1\/items\/\d+\/playback$/;
 await page.route(playback,async route=>{await held;await route.continue().catch(()=>{});});
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).first().click();
  const box=page.locator('video');
  await expect(box).toBeVisible();
  const measure=()=>box.evaluate((v:HTMLVideoElement)=>{const r=v.getBoundingClientRect();return {width:r.width,height:r.height,source:v.currentSrc,ready:v.readyState,picture:v.videoWidth};});
  const before=await measure();
  expect(before.source).toBe('');
  expect(Math.abs(before.height-before.width*9/16)).toBeLessThan(2);
  release();
  // The 640x360 fixture loads: same box, so nothing below it moves.
  await expect.poll(async()=>(await measure()).picture).toBeGreaterThan(0);
  // Still 16:9 at its width (a scrollbar may change the width), so the
  // box kept its shape and nothing below it moved for the picture.
  const after=await measure();
  expect(Math.abs(after.height-after.width*9/16)).toBeLessThan(2);
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{release();await page.unroute(playback);}
});

test('favourites, my rating and playback preferences follow the account',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const find=async()=>(await (await page.request.get('/api/v1/items')).json()).find((i:{series:string,season:number,episode:number})=>i.series==='Example'&&i.season===1&&i.episode===1);
 if(!await find())expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Favourites TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=await find();expect(item).toBeDefined();
 // Start from a known state: another engine's run shares the account.
 await page.request.put('/api/v1/items/'+item.id+'/user-data',{headers,data:{Favorite:false,Stars:null}});
 await page.request.put('/api/v1/me/preferences',{headers,data:{}});
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).first().click();
  // Wait for the title's media details and for playback to be prepared:
  // the menus filling and the Apply button's label changing can rewrap the
  // toolbar and move the button out from under a click made before them.
  await expect(page.getByLabel('Audio',{exact:true}).locator('option')).not.toHaveCount(0);
  await expect(page.getByRole('button',{name:'Apply playback settings',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Add to favourites',exact:true}).click();
  await expect(page.getByRole('button',{name:'Remove from favourites',exact:true})).toHaveAttribute('aria-pressed','true');
  await page.getByLabel('My rating',{exact:true}).selectOption('4');
  await expect.poll(async()=>(await (await page.request.get('/api/v1/items/'+item.id+'/user-data')).json()).stars).toBe(4);
  await page.getByLabel('Playback',{exact:true}).selectOption('transcode');
  await expect.poll(async()=>(await (await page.request.get('/api/v1/me/preferences')).json()).playbackMode).toBe('transcode');
  await page.getByRole('button',{name:'Close player',exact:true}).click();
  await page.getByLabel('Favourites only',{exact:true}).check();
  const titles=page.locator('.card h2');
  await expect(titles).toHaveText([item.title]);
  // A fresh page restores the saved playback choice and the item's state.
  await page.reload();await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name:item.title,exact:true})}).first().click();
  await expect(page.getByLabel('Playback',{exact:true})).toHaveValue('transcode');
  await expect(page.getByLabel('My rating',{exact:true})).toHaveValue('4');
  await expect(page.getByRole('button',{name:'Remove from favourites',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Close player',exact:true}).click();
 }finally{
  await page.request.put('/api/v1/items/'+item.id+'/user-data',{headers,data:{Favorite:false,Stars:null}});
  await page.request.put('/api/v1/me/preferences',{headers,data:{}});
 }
});

test('library filters find unwatched, starred and newest titles and save them',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const episodes=async()=>(await (await page.request.get('/api/v1/items?limit=200')).json()).filter((i:{series:string})=>i.series==='Example');
 if(!(await episodes()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Discovery TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const [first,second]=await episodes();expect(second).toBeDefined();
 const titlesFor=async(query:string)=>(await (await page.request.get('/api/v1/items?'+query)).json()).map((i:{title:string})=>i.title);
 // Start from no stars on these two: earlier cases share the account.
 for(const e of [first,second])await page.request.put('/api/v1/items/'+e.id+'/user-data',{headers,data:{Stars:null}});
 const before=new Set(((await (await page.request.get('/api/v1/lists')).json()) as {id:number}[]).map(l=>l.id));
 try{
  expect((await page.request.put('/api/v1/items/'+first.id+'/user-data',{headers,data:{Stars:5}})).status()).toBe(200);
  expect((await page.request.put('/api/v1/items/'+second.id+'/user-data',{headers,data:{Stars:3}})).status()).toBe(200);
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  const cards=page.locator('.card h2');
  await page.getByLabel('Stars',{exact:true}).selectOption('5');
  await expect(cards).toHaveText(await titlesFor('stars=5'));
  await expect(cards).toContainText([first.title]);
  await page.getByLabel('Stars',{exact:true}).selectOption('3');
  await expect(cards).toHaveText(await titlesFor('stars=3'));
  await expect(cards).toContainText([second.title]);
  // Watched state narrows the same view, as the server reports it.
  await page.getByLabel('Watched',{exact:true}).selectOption('true');
  await expect.poll(async()=>(await cards.allTextContents()).join('|')).toBe((await titlesFor('stars=3&watched=true')).join('|'));
  await page.getByLabel('Watched',{exact:true}).selectOption('false');
  await expect.poll(async()=>(await cards.allTextContents()).join('|')).toBe((await titlesFor('stars=3&watched=false')).join('|'));
  // Newest first, then saved as a smart collection that keeps the filters.
  await page.getByLabel('Watched',{exact:true}).selectOption('');
  await page.getByLabel('Sort',{exact:true}).selectOption('added');
  await expect.poll(async()=>(await cards.allTextContents()).join('|')).toBe((await titlesFor('stars=3&sort=added')).join('|'));
  // A genre, a studio and a year from the second episode's NFO narrow it to
  // that one.
  const narrowed='stars=3&sort=added&genre=Fixture%20Mystery&studio=Fixture%20Studio&year_from=1999&year_to=1999';
  expect(await titlesFor(narrowed)).toEqual([second.title]);
  await expect(page.getByLabel('Genre',{exact:true}).locator('option',{hasText:'Fixture Mystery'})).toHaveText('Fixture Mystery');
  await page.getByLabel('Genre',{exact:true}).selectOption('Fixture Mystery');
  await page.getByLabel('Studio',{exact:true}).selectOption('Fixture Studio');
  await page.getByLabel('From year',{exact:true}).fill('1999');
  await page.getByLabel('To year',{exact:true}).fill('1999');
  await page.getByLabel('To year',{exact:true}).press('Enter');
  await expect.poll(async()=>(await cards.allTextContents()).join('|')).toBe(second.title);
  await page.getByLabel('From year',{exact:true}).fill('2000');
  await page.getByLabel('From year',{exact:true}).press('Enter');
  await expect(page.getByText('year_from must not be after year_to')).toBeVisible();
  await page.getByLabel('From year',{exact:true}).fill('1999');
  await page.getByLabel('From year',{exact:true}).press('Enter');
  await expect.poll(async()=>(await cards.allTextContents()).join('|')).toBe(second.title);
  await page.getByRole('button',{name:'Save as smart collection',exact:true}).click();
  const heading=page.locator('h3').filter({hasText:/^Smart: /});
  await expect(heading).toContainText('3★ and up');
  await expect(heading).toContainText('Newest first');
  await expect(heading).toContainText('Fixture Mystery · Fixture Studio · 1999 ·');
  const saved=((await (await page.request.get('/api/v1/lists')).json()) as {id:number,smart:boolean}[]).find(l=>l.smart&&!before.has(l.id));
  expect(saved).toBeDefined();
  const list=await (await page.request.get('/api/v1/lists/'+saved!.id)).json();
  expect(list.rule).toEqual({Stars:3,Genre:'Fixture Mystery',Studio:'Fixture Studio',YearFrom:1999,YearTo:1999,Sort:'added'});
  expect(list.entries.map((e:{item:{title:string}})=>e.item.title)).toEqual([second.title]);
 }finally{
  for(const e of [first,second])await page.request.put('/api/v1/items/'+e.id+'/user-data',{headers,data:{Stars:null}});
  for(const l of (await (await page.request.get('/api/v1/lists')).json()) as {id:number}[])if(!before.has(l.id))await page.request.delete('/api/v1/lists/'+l.id,{headers});
 }
});

test('a title lists its cast and filters the library by a person',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const episodes=async()=>(await (await page.request.get('/api/v1/items?limit=200')).json()).filter((i:{series:string})=>i.series==='Example');
 if(!(await episodes()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Cast TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const [,second]=await episodes();expect(second).toBeDefined();
 expect(await (await page.request.get('/api/v1/items/'+second.id+'/people')).json()).toEqual([{kind:'actor',name:'Fixture Actor',role:'Detective'}]);
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByRole('button',{name:'All media',exact:true}).click();
 await page.getByRole('button',{name:new RegExp('▶ '+second.title)}).click();
 await page.getByText('Cast & crew (1)',{exact:true}).click();
 await expect(page.getByText('as Detective',{exact:true})).toBeVisible();
 // The actor's local image loads beside the name.
 const face=page.locator('details.people img.person');
 await expect(face).toHaveCount(1);
 await expect.poll(async()=>face.evaluate((img:HTMLImageElement)=>img.complete&&img.naturalWidth)).toBe(32);
 await page.getByRole('button',{name:'Titles with Fixture Actor',exact:true}).click();
 // The library view, narrowed to that person's titles, with a way back.
 await expect(page.locator('.card h2')).toHaveText([second.title]);
 // A person page above it: their image, how many credits the reader can
 // see, and their part in each title.
 const about=page.getByRole('region',{name:'About Fixture Actor'});
 await expect(about.getByText('1 title you can see',{exact:true})).toBeVisible();
 await expect.poll(async()=>about.locator('img').evaluate((img:HTMLImageElement)=>img.complete&&img.naturalWidth)).toBe(32);
 await expect(page.locator('.card .credit')).toHaveText(['as Detective']);
 await page.getByRole('button',{name:'Clear person Fixture Actor',exact:true}).click();
 await expect.poll(async()=>(await page.locator('.card h2').count())).toBeGreaterThan(1);
 await expect(about).toHaveCount(0);
 await expect(page.locator('.card .credit')).toHaveCount(0);
});

test('an administrator takes a library out of scheduled scans and scans it alone',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const folder=join(root,'schedule');mkdirSync(folder,{recursive:true});
 type Lib={id:number,name:string,scheduled:boolean};
 const find=async()=>((await (await page.request.get('/api/v1/libraries')).json()) as Lib[]).find(l=>l.name==='Schedule fixture');
 if(!await find())expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Schedule fixture',Path:folder,Kind:'movie'}})).status()).toBe(201);
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
 await page.getByText('Manage libraries',{exact:true}).click();
 const row=page.getByRole('list',{name:'Libraries',exact:true}).getByRole('listitem').filter({hasText:'Schedule fixture'});
 const box=row.getByRole('checkbox',{name:'In scheduled scans',exact:true});
 await expect(box).toBeChecked();
 await box.uncheck();
 await expect.poll(async()=>(await find())?.scheduled).toBe(false);
 const started=page.waitForResponse(r=>/\/api\/v1\/libraries\/\d+\/scan$/.test(r.url()));
 await row.getByRole('button',{name:'Scan Schedule fixture',exact:true}).click();
 expect((await started).status()).toBe(202);
 await expect(page.getByText('Scan of Schedule fixture started.',{exact:true})).toBeVisible();
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 // Back in scheduled scans, after a reload too.
 await page.reload();await page.getByText('Manage libraries',{exact:true}).click();
 await expect(box).not.toBeChecked();
 await box.check();
 await expect.poll(async()=>(await find())?.scheduled).toBe(true);
});

test('a smart collection saved from library filters is shared with another account',async({page,browser})=>{
 test.setTimeout(150000);
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const episodes=async()=>(await (await page.request.get('/api/v1/items')).json()).filter((i:{series:string})=>i.series==='Example');
 if(!(await episodes()).length)expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Smart TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const [episode]=await episodes();expect(episode).toBeDefined();
 const viewerName='parental-viewer',viewerPassword='parental-test-password-123';
 const existing=(await (await page.request.get('/api/v1/users')).json()).find((u:{name:string})=>u.name===viewerName);
 if(!existing)expect((await page.request.post('/api/v1/users',{headers,data:{Name:viewerName,Password:viewerPassword,Libraries:[episode.library_id]}})).status()).toBe(201);
 else if(!existing.libraries.includes(episode.library_id))expect((await page.request.put('/api/v1/users/'+existing.id+'/access',{headers,data:{Libraries:[...existing.libraries,episode.library_id]}})).status()).toBe(200);
 let created=0;
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'All media',exact:true}).click();
  await page.getByLabel('Library',{exact:true}).selectOption(String(episode.library_id));
  await expect(page.locator('.card').filter({has:page.getByRole('heading',{name:episode.title,exact:true})}).first()).toBeVisible();
  await page.getByRole('button',{name:'Save as smart collection',exact:true}).click();
  const heading=page.locator('h3').filter({hasText:/^Smart: /});
  await expect(heading).toBeVisible();
  const name=(await heading.textContent())??'';
  created=(await (await page.request.get('/api/v1/lists')).json()).find((l:{name:string,smart:boolean,mine:boolean})=>l.smart&&l.mine&&l.name===name)?.id;
  expect(created).toBeTruthy();
  await expect(page.locator('li').filter({hasText:episode.title}).first()).toBeVisible();
  // Smart collections cannot be reordered or edited by hand.
  await expect(page.getByRole('button',{name:'Move '+episode.title+' up'})).toHaveCount(0);
  await page.getByRole('button',{name:'Share with everyone',exact:true}).click();
  await expect(page.getByRole('button',{name:'Stop sharing',exact:true})).toHaveAttribute('aria-pressed','true');
  // The other account sees it, read-only, with the titles it may watch.
  const context=await browser.newContext({baseURL:'http://127.0.0.1:18096'});
  try{
   const viewer=await signInViewer(context,viewerName,viewerPassword);
   await viewer.goto('/');await expect(viewer.getByRole('heading',{name:'Your library'})).toBeVisible();
   await viewer.getByRole('button',{name:'Collections & playlists',exact:true}).click();
   await viewer.getByRole('button',{name:`${name} · smart collection · shared by ${username}`,exact:true}).click();
   await expect(viewer.getByText(`Shared by ${username}; only they can change it.`)).toBeVisible();
   await expect(viewer.locator('li').filter({hasText:episode.title}).first()).toBeVisible();
   await expect(viewer.getByRole('button',{name:'Delete list',exact:true})).toHaveCount(0);
   await expect(viewer.getByRole('button',{name:'Share with everyone',exact:true})).toHaveCount(0);
  }finally{await context.close();}
 }finally{
  if(created)await page.request.delete('/api/v1/lists/'+created,{headers});
  // Leave the viewer's grants as they were.
  if(existing&&!existing.libraries.includes(episode.library_id))await page.request.put('/api/v1/users/'+existing.id+'/access',{headers,data:{Libraries:existing.libraries}});
 }
});

test('a list shared with one account is hidden from the others',async({page,browser})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const secret='share-test-password-123';
 for(const name of ['share-friend','share-other']){
  const exists=(await (await page.request.get('/api/v1/users')).json()).some((u:{name:string})=>u.name===name);
  if(!exists)expect((await page.request.post('/api/v1/users',{headers,data:{Name:name,Password:secret,Libraries:[]}})).status()).toBe(201);
 }
 const listName='Chosen '+Date.now();
 const created=await page.request.post('/api/v1/lists',{headers,data:{Kind:'playlist',Name:listName,ItemIDs:[]}});
 expect(created.status()).toBe(201);const id=(await created.json()).id;
 const visibleTo=async(name:string)=>{
  const context=await browser.newContext({baseURL:'http://127.0.0.1:18096'});
  try{
   expect((await context.request.post('/api/v1/login',{headers,data:{Name:name,Password:secret}})).status()).toBe(200);
   return ((await (await context.request.get('/api/v1/lists')).json()) as {name:string}[]).some(l=>l.name===listName);
  }finally{await context.close();}
 };
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
  await page.getByRole('button',{name:listName+' · playlist',exact:true}).click();
  await page.getByLabel('Share only with',{exact:true}).fill('share-friend');
  await page.getByRole('button',{name:'Save sharing',exact:true}).click();
  await expect(page.getByText('Shared with share-friend only.',{exact:true}).first()).toBeVisible();
  await expect(page.getByRole('button',{name:'Stop sharing',exact:true})).toHaveAttribute('aria-pressed','true');
  expect(await visibleTo('share-friend')).toBe(true);
  expect(await visibleTo('share-other')).toBe(false);
  // Kept after a reload; cleared, it is shared with every account.
  await page.reload();await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
  await page.getByRole('button',{name:listName+' · playlist · shared',exact:true}).click();
  await expect(page.getByLabel('Share only with',{exact:true})).toHaveValue('share-friend');
  await page.getByLabel('Share only with',{exact:true}).fill('');
  await page.getByRole('button',{name:'Save sharing',exact:true}).click();
  await expect(page.getByText('Shared with every account.',{exact:true}).first()).toBeVisible();
  expect(await visibleTo('share-other')).toBe(true);
  // An unknown account is refused and nothing changes.
  await page.getByLabel('Share only with',{exact:true}).fill('no-such-account');
  await page.getByRole('button',{name:'Save sharing',exact:true}).click();
  await expect(page.getByText('unknown account').first()).toBeVisible();
  expect(await visibleTo('share-other')).toBe(true);
  // Limited, then unshared, then shared with everyone: the page says so.
  await page.getByLabel('Share only with',{exact:true}).fill('share-friend');
  await page.getByRole('button',{name:'Save sharing',exact:true}).click();
  await expect(page.locator('.hint').filter({hasText:'Shared with share-friend only.'})).toBeVisible();
  await page.getByRole('button',{name:'Stop sharing',exact:true}).click();
  await page.getByRole('button',{name:'Share with everyone',exact:true}).click();
  await expect(page.locator('.hint').filter({hasText:'Shared with every account.'})).toBeVisible();
  await expect(page.locator('.hint').filter({hasText:'share-friend only'})).toHaveCount(0);
  await expect(page.getByLabel('Share only with',{exact:true})).toHaveValue('');
  expect(await visibleTo('share-other')).toBe(true);
 }finally{await page.request.delete('/api/v1/lists/'+id,{headers});}
});

test('a list shared with a group is read by its members only, while they are in it',async({page,browser})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const secret='share-test-password-123';
 for(const name of ['share-friend','share-other']){
  const exists=(await (await page.request.get('/api/v1/users')).json()).some((u:{name:string})=>u.name===name);
  if(!exists)expect((await page.request.post('/api/v1/users',{headers,data:{Name:name,Password:secret,Libraries:[]}})).status()).toBe(201);
 }
 const stamp=Date.now(),group='Friends '+stamp,listName='Grouped '+stamp;
 const created=await page.request.post('/api/v1/lists',{headers,data:{Kind:'playlist',Name:listName,ItemIDs:[]}});
 expect(created.status()).toBe(201);const id=(await created.json()).id;
 const visibleTo=async(name:string)=>{
  const context=await browser.newContext({baseURL:'http://127.0.0.1:18096'});
  try{
   expect((await context.request.post('/api/v1/login',{headers,data:{Name:name,Password:secret}})).status()).toBe(200);
   return ((await (await context.request.get('/api/v1/lists')).json()) as {name:string}[]).some(l=>l.name===listName);
  }finally{await context.close();}
 };
 try{
  // An administrator makes the group from the account settings.
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByText('Account groups',{exact:true}).click();
  await page.getByLabel('Group name',{exact:true}).fill(group);
  await page.getByLabel('Members',{exact:true}).fill('share-friend');
  await page.getByRole('button',{name:'Create group',exact:true}).click();
  await expect(page.getByLabel(group+' members',{exact:true})).toHaveValue('share-friend');
  // The list is shared with it.
  await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
  await page.getByRole('button',{name:listName+' · playlist',exact:true}).click();
  await page.getByLabel('Groups',{exact:true}).fill(group);
  await page.getByRole('button',{name:'Save sharing',exact:true}).click();
  await expect(page.locator('.hint').filter({hasText:'Shared with group '+group+' only.'})).toBeVisible();
  expect(await visibleTo('share-friend')).toBe(true);
  expect(await visibleTo('share-other')).toBe(false);
  await page.reload();await page.getByRole('button',{name:'Collections & playlists',exact:true}).click();
  await page.getByRole('button',{name:listName+' · playlist · shared',exact:true}).click();
  await expect(page.getByLabel('Groups',{exact:true})).toHaveValue(group);
  // Out of the group, out of the list.
  await page.getByText('Account groups',{exact:true}).click();
  await page.getByLabel(group+' members',{exact:true}).fill('share-other');
  await page.getByRole('button',{name:'Save '+group,exact:true}).click();
  await expect(page.getByText('Group '+group+' saved.',{exact:true})).toBeVisible();
  expect(await visibleTo('share-friend')).toBe(false);
  expect(await visibleTo('share-other')).toBe(true);
  // Removed, the group shares nothing, and the list is not opened to all.
  await page.getByRole('button',{name:'Remove '+group,exact:true}).click();
  await expect(page.getByLabel(group+' members',{exact:true})).toHaveCount(0);
  expect(await visibleTo('share-other')).toBe(false);
  expect(await visibleTo('share-friend')).toBe(false);
 }finally{
  await page.request.delete('/api/v1/lists/'+id,{headers});
  for(const g of (await (await page.request.get('/api/v1/groups')).json()) as {id:number,name:string}[])if(g.name===group)await page.request.delete('/api/v1/groups/'+g.id,{headers});
 }
});

test('an administrator sees what is playing and stops it from Activity',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const find=async()=>(await (await page.request.get('/api/v1/items')).json()).find((i:{series:string,season:number,episode:number})=>i.series==='Example'&&i.season===1&&i.episode===1);
 if(!await find())expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Activity TV',Path:media,Kind:'tv'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const item=await find();expect(item).toBeDefined();
 const started=await page.request.post('/api/v1/items/'+item.id+'/playback',{headers,data:{Mode:'remux'}});
 expect(started.status()).toBe(201);
 const session=(await started.json()).id;
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'Activity',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Server sessions'})).toBeVisible();
  const title=`Example S01E01 · ${item.title}`;
  const stop=page.getByRole('button',{name:`Stop ${title} for ${username}`,exact:true});
  await expect(stop).toBeVisible();
  // Plays keep the title they started with, and earlier tests rename this
  // episode, so match on its stable series and episode.
  await expect(page.locator('.history li').filter({hasText:'Example S01E01'}).filter({hasText:` · ${username} · `}).first()).toBeVisible();
  await stop.click();
  await expect(page.getByRole('status')).toHaveText(`Stopped ${title}.`);
  await expect(stop).toHaveCount(0);
  // The stopped session no longer serves its playlist.
  expect((await page.request.get('/api/v1/playback/'+session+'/index.m3u8')).status()).toBe(404);
 }finally{
  await page.request.delete('/api/v1/playback/'+session,{headers});
 }
});

test('an administrator changes a schedule and downloads the play history',async({page})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const schedule='/api/v1/admin/schedules/live-tv-refresh';
 try{
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByRole('button',{name:'Activity',exact:true}).click();
  const interval=page.getByLabel('Interval for Live TV guide refresh, in minutes');
  await expect(interval).toHaveValue('720');
  await interval.fill('90');
  const save=page.getByRole('button',{name:'Save interval for Live TV guide refresh',exact:true});
  await save.click();
  await expect(page.getByRole('status')).toHaveText('Live TV guide refresh now runs every 90 min.');
  await expect(interval).toHaveValue('90');
  // Below the shortest interval the browser refuses to submit.
  await interval.fill('30');
  await save.click();
  expect(await interval.evaluate((input:HTMLInputElement)=>input.validity.rangeUnderflow)).toBe(true);
  await page.getByRole('button',{name:'Use default (every 12 h)'}).click();
  await expect(page.getByRole('status')).toHaveText('Live TV guide refresh now runs every 12 h.');
  await expect(interval).toHaveValue('720');
  // A daily time in the server's zone replaces the interval until cleared.
  const daily=page.getByLabel(/^Daily time for Live TV guide refresh, server time \(UTC[+−]\d\d:\d\d\)/);
  await daily.fill('04:15');
  await page.getByRole('button',{name:'Run Live TV guide refresh daily at this time',exact:true}).click();
  await expect(page.getByRole('status')).toHaveText('Live TV guide refresh now runs daily at 04:15 server time.');
  await expect(page.locator('li').filter({hasText:/^Live TV guide refresh, daily at 04:15 server time \(UTC[+−]\d\d:\d\d\), next /})).toBeVisible();
  const stored=(await (await page.request.get('/api/v1/admin/activity')).json()).tasks.find((t:{name:string})=>t.name==='live-tv-refresh');
  expect(stored.daily_at).toBe('04:15');
  expect(stored.next_run).toBeGreaterThan(Date.now()/1000);
  await page.getByRole('button',{name:'Use the interval instead',exact:true}).click();
  await expect(page.getByRole('status')).toHaveText('Live TV guide refresh now runs every 12 h.');
  expect((await (await page.request.get('/api/v1/admin/activity')).json()).tasks.find((t:{name:string})=>t.name==='live-tv-refresh').daily_at).toBeNull();
  const download=page.waitForEvent('download');
  await page.getByRole('button',{name:'Download play history (CSV)'}).click();
  const file=await download;
  expect(file.suggestedFilename()).toBe('play-history.csv');
  const text=readFileSync(await file.path(),'utf8');
  expect(text.split('\r\n')[0]).toBe('started_utc,account,title,mode,live');
 }finally{
  await page.request.put(schedule,{headers,data:{interval_seconds:null,daily_at:null}});
 }
});

test('an account sees its signed-in devices and signs the others out',async({page,browser})=>{
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const other=await browser.newContext({userAgent:'Second device'});
 try{
  expect((await other.request.post('/api/v1/login',{headers,data:{Name:username,Password:password}})).ok()).toBe(true);
  expect((await other.request.get('/api/v1/me')).status()).toBe(200);
  await page.goto('/');await expect(page.getByRole('heading',{name:'Your library'})).toBeVisible();
  await page.getByText('Signed-in devices',{exact:true}).click();
  const rows=page.locator('.sessions li');
  await expect(rows.filter({hasText:'Second device'})).toBeVisible();
  await expect(rows.filter({hasText:'(this device)'})).toHaveCount(1);
  await expect(rows.filter({hasText:'(this device)'}).getByRole('button')).toHaveCount(0);
  await page.getByRole('button',{name:'Sign out all other sessions'}).click();
  await expect(page.getByRole('status').filter({hasText:/^Signed out \d+ other sessions?\.$/})).toBeVisible();
  await expect(rows).toHaveCount(1);
  expect((await other.request.get('/api/v1/me')).status()).toBe(401);
  // This device stays signed in.
  expect((await page.request.get('/api/v1/me')).status()).toBe(200);
 }finally{await other.close();}
});

test('a film offers its other versions and its extras',async({page})=>{
 test.setTimeout(120000);
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 // A film folder with a director's cut and a trailer, from the shared sample.
 const films=join(root,'films'),film=join(films,'Sample Film (2020)');mkdirSync(join(film,'Trailers'),{recursive:true});
 copyFileSync(join(media,'Example.S01E01.mp4'),join(film,'Sample Film (2020).mp4'));
 copyFileSync(join(media,'Example.S01E01.mp4'),join(film,"Sample Film (2020) - Director's Cut.mp4"));
 copyFileSync(join(media,'Example.S01E01.mp4'),join(film,'Trailers','Teaser.mp4'));
 expect((await page.request.post('/api/v1/libraries',{headers,data:{Name:'Films',Path:films,Kind:'movie'}})).status()).toBe(201);
 await page.request.post('/api/v1/scan',{headers});
 await expect.poll(async()=>(await (await page.request.get('/api/v1/scan')).json()).running).toBe(false);
 const found=await (await page.request.get('/api/v1/items?q=Sample')).json() as {id:number,title:string}[];
 expect(found).toHaveLength(2);
 await page.goto('/');
 await page.getByLabel('Search',{exact:true}).fill('Sample');await page.getByLabel('Search',{exact:true}).press('Enter');
 const related=page.waitForResponse(r=>/\/api\/v1\/items\/\d+\/related$/.test(r.url()));
 await page.getByRole('button',{name:'FILM ▶ Sample Film (2020) 2020 · Ready to play',exact:true}).click();
 expect((await (await related).json()).versions).toHaveLength(2);
 const version=page.getByLabel('Version',{exact:true});
 await expect(version.locator('option')).toHaveText(['Standard',"Director's Cut"]);
 // Choosing the other version opens it.
 const opened=page.waitForResponse(r=>/\/api\/v1\/items\/\d+\/related$/.test(r.url()));
 await version.selectOption({label:"Director's Cut"});
 await opened;
 await expect(version).toHaveValue(String((await (await page.request.get('/api/v1/items?q=Cut')).json())[0].id));
 // The extras list opens the trailer, which has no versions of its own.
 await page.getByText('Extras (1)').click();
 await page.getByRole('button',{name:'Teaser',exact:true}).click();
 await expect(page.getByRole('heading',{name:'Teaser'})).toBeVisible();
 await expect(page.getByLabel('Version',{exact:true})).toHaveCount(0);
 await expect(page.getByText(/^Extras \(/)).toHaveCount(0);
 // And back to the film it came from.
 await page.getByRole('button',{name:"Back to Sample Film (2020) - Director's Cut"}).click();
 await expect(page.getByLabel('Version',{exact:true})).toBeVisible();
});

test('an administrator records a programme from the guide and manages recordings',async({page})=>{
 test.setTimeout(150000);
 const headers={'X-OVL-Request':'1'};
 if((await (await page.request.get('/api/v1/status')).json()).setup)expect((await page.request.post('/api/v1/setup',{headers,data:{Name:username,Password:password}})).status()).toBe(201);
 await signIn(page);
 const tv=join(root,'dvr');mkdirSync(tv,{recursive:true});
 const stream=join(tv,'live.ts');
 execFileSync('ffmpeg',['-nostdin','-v','error','-y','-f','lavfi','-i','testsrc2=size=320x240:rate=25','-f','lavfi','-i','sine=frequency=440','-t','40','-c:v','libx264','-preset','ultrafast','-g','25','-c:a','aac','-f','mpegts',stream]);
 const {createServer}=await import('node:http');const {readFileSync}=await import('node:fs');
 const body=readFileSync(stream);
 // Paced at about real time, as a live channel is.
 const chunk=Math.ceil(body.length/(40*20));
 const source=createServer((_req,res)=>{res.writeHead(200,{'Content-Type':'video/mp2t'});let at=0;const timer=setInterval(()=>{if(at>=body.length||res.destroyed){clearInterval(timer);res.end();return;}res.write(body.subarray(at,at+chunk));at+=chunk;},50);res.on('close',()=>clearInterval(timer));});
 await new Promise<void>(r=>source.listen(0,'127.0.0.1',()=>r()));
 const port=(source.address() as {port:number}).port;
 const name=`Recorder ${test.info().project.name}`;
 writeFileSync(join(tv,'tv.m3u'),`#EXTM3U\n#EXTINF:-1 tvg-id="rec",${name}\nhttp://127.0.0.1:${port}/live.ts\n`);
 const stamp=(t:number)=>new Date(t*1000).toISOString().replace(/[-:T]/g,'').slice(0,14)+' +0000';
 const now=Math.floor(Date.now()/1000);
 writeFileSync(join(tv,'guide.xml'),`<tv><programme start="${stamp(now-60)}" stop="${stamp(now+15)}" channel="rec"><title>Short programme</title></programme></tv>`);
 const added=await page.request.post('/api/v1/livetv/tuners',{headers,data:{Name:`DVR ${test.info().project.name}`,Playlist:join(tv,'tv.m3u'),Guide:join(tv,'guide.xml')}});
 expect(added.status()).toBe(201);
 try{
  await page.goto('/');await page.getByRole('button',{name:'Live TV',exact:true}).click();
  await page.locator('.card').filter({has:page.getByRole('heading',{name,exact:true})}).click();
  await page.getByRole('button',{name:/^Record Short programme at /}).click();
  await expect(page.getByRole('status')).toContainText('Recording scheduled: Short programme');
  const recordings=page.locator('details.recordings');
  const row=recordings.locator('li').filter({hasText:'Short programme'});
  await expect(row).toContainText('Recording now',{timeout:15000});
  await page.getByRole('button',{name:'Stop live TV',exact:true}).click();
  // Finished when the programme ends; the list keeps itself current.
  await expect(row).toContainText('Recorded',{timeout:60000});
  const done=(await (await page.request.get('/api/v1/livetv/recordings')).json()).recordings.find((r:{title:string})=>r.title==='Short programme');
  expect(done.status).toBe('completed');expect(done.bytes).toBeGreaterThan(0);
  await row.getByRole('button',{name:/^Delete Short programme, /}).click();
  await expect(row).toHaveCount(0);
  // The next hour, stopped early while it records: what was recorded stays.
  await page.locator('.card').filter({has:page.getByRole('heading',{name,exact:true})}).click();
  await page.getByRole('button',{name:'Record the next hour',exact:true}).click();
  await page.getByRole('button',{name:'Stop live TV',exact:true}).click();
  const hour=recordings.locator('li').filter({hasText:name});
  await expect(hour).toContainText('Recording now',{timeout:15000});
  await page.waitForTimeout(2000);
  await hour.getByRole('button',{name:new RegExp(`^Stop recording ${name}, `)}).click();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(hour).toContainText('stopped early',{timeout:20000});
  await hour.getByRole('button',{name:new RegExp(`^Delete ${name}, `)}).click();
  await expect(hour).toHaveCount(0);
  // A later recording is cancelled before it starts.
  const later=Math.floor(Date.now()/1000)+3600;
  const channelID=(await (await page.request.get('/api/v1/livetv/channels')).json()).find((c:{name:string})=>c.name===name).id;
  expect((await page.request.post('/api/v1/livetv/recordings',{headers,data:{ChannelID:channelID,Start:later,Stop:later+600,Title:'Later show'}})).status()).toBe(201);
  await page.reload();await page.getByRole('button',{name:'Live TV',exact:true}).click();
  const laterRow=recordings.locator('li').filter({hasText:'Later show'});
  await laterRow.getByRole('button',{name:/^Cancel Later show, /}).click();
  await expect(laterRow).toContainText('Cancelled');
  await laterRow.getByRole('button',{name:/^Delete Later show, /}).click();
  await expect(laterRow).toHaveCount(0);
 }finally{
  source.close();
  const tuners=await (await page.request.get('/api/v1/livetv/tuners')).json();
  for(const t of tuners)if(t.name===`DVR ${test.info().project.name}`)await page.request.delete('/api/v1/livetv/tuners/'+t.id,{headers});
 }
});
