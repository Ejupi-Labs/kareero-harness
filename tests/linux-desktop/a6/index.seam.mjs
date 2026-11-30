import { test } from 'node:test';
import assert from 'node:assert/strict';
import { deflateSync } from 'node:zlib';
import { readFileSync, mkdtempSync, writeFileSync, unlinkSync, rmdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
import { runA6 } from './index.mjs';
import { compareArt, compareStatic, crc32, decodePng, paintedFocus } from './pixels.mjs';
import { createDriver } from '../driver.mjs';
import { CapabilityUnavailable } from '../binding.mjs';

// Synthetic PNGs exercise the gate only; they are not app or compositor evidence.
function png(shift=0, master=null, blueOverlay=false, creamPatch=false) {
  const width=960,height=700,rows=Buffer.alloc((width*3+1)*height,255);
  for(let y=0;y<height;y++) {
    const start=y*(width*3+1); rows[start]=0;
    for(let x=500;x<700;x++) if(y>=100&&y<300) {
      const i=start+1+x*3, pale=x>=550+shift&&x<590+shift&&y>=150&&y<220;
      if(master) {
        const mx=Math.floor((x-500)/200*master.width),my=Math.floor((y-100)/200*master.height),j=(my*master.width+mx)*master.channels;
        rows[i]=master.pixels[j];rows[i+1]=master.pixels[j+1];rows[i+2]=master.pixels[j+2];
      } else {rows[i]=pale?255:212;rows[i+1]=pale?225:92;rows[i+2]=pale?203:47;}
      if(blueOverlay && x>=620&&x<627&&y>=200&&y<206) {rows[i]=0;rows[i+1]=100;rows[i+2]=255;}
      if(creamPatch && x>=620&&x<628&&y>=200&&y<205) {rows[i]=255;rows[i+1]=225;rows[i+2]=203;}
    }
  }
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const ihdr=Buffer.alloc(13);ihdr.writeUInt32BE(width);ihdr.writeUInt32BE(height,4);ihdr[8]=8;ihdr[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',ihdr),chunk('IDAT',deflateSync(rows)),chunk('IEND',Buffer.alloc(0))]);
}
const frames=[png(0),png(12)];
const closed = () => ({rootExited:true,ownedProcessesZero:true});
const recorder = records => async (result,attachments) => { records.push({...result}); if(attachments) return {artworkFramesRetained:true}; };
const unsupported = () => Object.assign(new Error('synthetic unsupported'),{code:'UNSUPPORTED',ownedLaunchState:'not-launched'});
const masterBytes=readFileSync(new URL('../../../src/assets/vortex-static.png',import.meta.url));
const staticFrame=png(0,decodePng(masterBytes));
const art={x:500,y:100,width:200,height:200};
function focusPng(width=400,height=300) {
  const row=width*3+1,raw=Buffer.alloc(row*height,255);
  for(let y=0;y<height;y++){raw[y*row]=0;for(let x=0;x<width;x++) if(((x>=25&&x<=165)&&(y>=225&&y<=275))&&!(x>28&&x<162&&y>228&&y<272)) {const i=y*row+1+x*3;raw[i]=21;raw[i+1]=78;raw[i+2]=117;}}
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}

test('pixel gate requires actual changing bounded branded pixels',()=>{
  assert.equal(decodePng(frames[0]).width,960);
  assert.ok(compareArt(frames[0],frames[1],{width:960,height:700},art).changed>=32);
  assert.throws(()=>compareArt(frames[0],frames[0],{width:960,height:700},art),/No independently changing/);
  assert.throws(()=>decodePng(Buffer.from('broken')),/Unsupported PNG/);
  const damaged=Buffer.from(frames[0]);damaged[damaged.length-1]^=1;assert.throws(()=>decodePng(damaged),/CRC/);
  assert.equal(crc32(Buffer.from('123456789')),0xcbf43926);
  assert.throws(()=>paintedFocus(frames[0],{width:960,height:700},{x:0,y:0,width:10,height:10},[21,78,117]),/clipped/);
  assert.ok(compareStatic(staticFrame,masterBytes,{width:960,height:700},art).foregroundMatch>0);
  assert.throws(()=>compareStatic(frames[0],masterBytes,{width:960,height:700},art),/does not match/);
});
test('an unrelated moving blue overlay over static artwork is not branded motion',()=>{
  assert.throws(()=>compareArt(frames[0],png(0,null,true),{width:960,height:700},art),/No independently changing/);
});

function fake({changing=true,foreground=true,late=false,staleEvent=false,coarseTimer=false,sequence=null}={}) {
  let clock=0,renderer=100,shots=0,route='today',used=0,witness=[];
  const bind=()=>({sessionId:'synthetic-session',appSha256:'a'.repeat(64),appPid:100,displayId:':99',windowId:'123',targetId:'synthetic-target',profileId:'synthetic-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground,monotonicMs:++clock});
  const state=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=20,navStart:0,resourceStart:50,width:960,height:700,visualWidth:960,visualHeight:700,reduced:false,constrained:false,
    route,focus:route==='editor'?'title':null,animated:route==='today',animationVisible:route==='today',animationSrc:'tauri://localhost/assets/vortex-test.png',animationRect:art,staticVisible:true,
    unobscured:true,point:{x:100,y:150},actionHit:true,editor:route==='editor',witness});
  const session={
    bind:async()=>bind(),
    observeRenderer:async script=>script.includes('A6_WITNESS')?{timeOrigin:5000,now:renderer+=20}:state(),
    capture:async()=>({png:sequence?sequence[Math.min(shots++,sequence.length-1)]:frames[changing?Math.min(shots++,1):0],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    input:async actions=>{used++;assert.equal(actions[0].type,'pointer');const before=bind();route='editor';renderer=late?4600:renderer+20;witness=[{type:'pointerdown',trusted:true,eventTime:staleEvent==='down'?1:renderer-2,listenerTime:coarseTimer?renderer+1:renderer-1,timeOrigin:5000,action:'create'},{type:'click',trusted:true,eventTime:staleEvent==='click'?1:coarseTimer?renderer-2:renderer-1,listenerTime:coarseTimer?renderer+2:renderer,timeOrigin:5000,action:'create'}];return {bindingBefore:before,bindingAfter:bind()};},
    close:async()=>closed()
  };
  return {session,used:()=>used};
}
async function execute(first) {
  const records=[];
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-early')return first.session;throw unsupported();},record:recorder(records)});
  return records;
}
test('early action occurs only after changing frames and records sanitized result',async()=>{
  const f=fake(),r=await execute(f);assert.equal(r.length,5);assert.equal(r[0].status,'pass');assert.equal(f.used(),1);
  const [first,second]=r[0].evidence.composite.frames;assert.equal(first.timeOrigin,5000);assert.equal(second.timeOrigin,5000);
  assert.ok(first.before<=first.after && first.after<=second.before && second.before<=second.after && second.after<=r[0].evidence.clock.beforeInput);
  assert.match(first.sha256,/^[a-f0-9]{64}$/);assert.match(second.sha256,/^[a-f0-9]{64}$/);assert.notEqual(first.sha256,second.sha256);
  assert.equal(first.source,'approved-animated-artwork');assert.deepEqual(first.geometry,art);assert.deepEqual(second.geometry,art);
  assert.deepEqual(r.slice(1).map(x=>x.status),['blocked','blocked','blocked','blocked']);
  assert.doesNotMatch(JSON.stringify(r),/synthetic-session|synthetic-profile|synthetic-target/);
});
test('artwork sink gets only bounded two-color derivatives tied to frame times and hashes',async()=>{
  const f=fake(),records=[],retained=[];
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-early')return f.session;throw unsupported();},record:async(result,attachments)=>{
    if(attachments) {retained.push({result,attachments});return {artworkFramesRetained:true};} records.push(result);
  }});
  assert.equal(retained.length,1);const {result,attachments}=retained[0];assert.equal(result.status,'pass');assert.equal(attachments.artworkFrames.length,2);
  assert.notEqual(attachments.artworkFrames[0].sha256,attachments.artworkFrames[1].sha256);
  for(const [index,frame] of attachments.artworkFrames.entries()) {
    const metadata=result.evidence.composite.frames[index],pixels=decodePng(frame.png);
    assert.equal(frame.frameIndex,index);assert.equal(frame.parentSha256,metadata.sha256);assert.equal(frame.sha256,createHash('sha256').update(frame.png).digest('hex'));
    assert.ok(metadata.before<=metadata.after);assert.equal(metadata.timeOrigin,5000);assert.deepEqual(metadata.geometry,art);
    assert.equal(pixels.width,128);assert.equal(pixels.height,128);
    for(let i=0;i<pixels.pixels.length;i+=3)assert.ok((pixels.pixels[i]===212&&pixels.pixels[i+1]===92&&pixels.pixels[i+2]===47)||(pixels.pixels[i]===255&&pixels.pixels[i+1]===225&&pixels.pixels[i+2]===203));
  }
  assert.doesNotMatch(JSON.stringify(result),/synthetic-session|synthetic-profile|vortex-test\.png/);
});
test('missing or rejected visual custody withholds the early visual pass',async()=>{
  for(const mode of ['absent','false','throw']) {
    const f=fake(),published=[];
    await runA6({startSession:async({scenario})=>{if(scenario==='a6-early')return f.session;throw unsupported();},record:async(result,attachments)=>{
      if(attachments){if(mode==='throw')throw Error('private');return mode==='false'?{artworkFramesRetained:false}:undefined;}published.push({...result});
    }});
    assert.equal(published.length,5);assert.equal(published[0].status,'blocked');assert.match(published[0].reason,/custody/);
  }
});
test('opaque origin cannot make an unbundled document or asset acceptable',async()=>{
  const badDoc=fake(),originalBind=badDoc.session.bind;
  badDoc.session.bind=async()=>({...await originalBind(),documentUrl:'evil://localhost/index.html'});
  const a=await execute(badDoc);assert.equal(a[0].status,'blocked');assert.equal(badDoc.used(),0);
  const badAsset=fake(),observe=badAsset.session.observeRenderer;
  badAsset.session.observeRenderer=async script=>{const s=await observe(script);if(script.includes('A6_STATE'))s.animationSrc='evil://localhost/assets/vortex-test.png';return s;};
  const b=await execute(badAsset);assert.equal(b[0].status,'fail');assert.match(b[0].reason,/URI/);assert.equal(badAsset.used(),0);
});
test('capture pixel geometry must match the declared viewport before input',async()=>{
  const f=fake(),original=f.session.capture;
  f.session.capture=async()=>{const c=await original();c.geometry.pixelWidth=1;return c;};
  const r=await execute(f);assert.equal(r[0].status,'blocked');assert.match(r[0].reason,/geometry/);assert.equal(f.used(),0);
});
test('unchanging frames and missing foreground cannot trigger input',async()=>{
  const still=fake({changing:false}),a=await execute(still);assert.equal(a[0].status,'fail');assert.equal(still.used(),0);
  const unowned=fake({foreground:false}),b=await execute(unowned);assert.equal(b[0].status,'blocked');assert.equal(unowned.used(),0);
});
test('changed capture custody fails before user-equivalent input',async()=>{
  const f=fake(),original=f.session.capture;
  f.session.capture=async()=>{const c=await original();c.bindingAfter.profileId='other-profile';return c;};
  const r=await execute(f);assert.equal(r[0].status,'fail');assert.match(r[0].reason,/binding changed/);assert.equal(f.used(),0);
});
test('a changed XID or X display invalidates capture custody before input',async()=>{
  for(const [field,value] of [['windowId','0x234'],['displayId',':100']]) {
    const f=fake(),original=f.session.capture;f.session.capture=async()=>{const c=await original();c.bindingAfter[field]=value;return c;};
    const r=await execute(f);assert.equal(r[0].status,'fail');assert.match(r[0].reason,/binding changed/);assert.equal(f.used(),0);
  }
});
test('a trusted event observed outside the bound fails timing',async()=>{
  const late=fake({late:true}),r=await execute(late);assert.equal(r[0].status,'fail');assert.match(r[0].reason,/timing/);
});
test('a stale event timestamp cannot pass through a later capture listener',async()=>{
  for(const staleEvent of ['down','click']) {const stale=fake({staleEvent}),r=await execute(stale);assert.equal(r[0].status,'fail');assert.match(r[0].reason,/timing/);}
});
test('a weak downsample is skipped until later frames produce reviewable motion',async()=>{
  const weak=png(0,null,false,true);
  assert.ok(compareArt(frames[0],weak,{width:960,height:700},art).changed>=32);
  const f=fake({sequence:[frames[0],weak,frames[1]]}),r=await execute(f);
  assert.equal(r[0].status,'pass');assert.equal(f.used(),1);
  assert.equal(r[0].evidence.composite.frames[0].sha256,createHash('sha256').update(weak).digest('hex'));
});
test('an unqualified derivative is not retained or used for input after bounded samples',async()=>{
  const weak=png(0,null,false,true),f=fake({sequence:[frames[0],weak]}),records=[];let attachments=0;
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-early')return f.session;throw unsupported();},record:async(result,extra)=>{if(extra)attachments++;records.push({...result});return extra?{artworkFramesRetained:true}:undefined;}});
  assert.equal(records[0].status,'blocked');assert.match(records[0].reason,/derived artwork proof/);assert.equal(f.used(),0);assert.equal(attachments,0);
});
test('trusted events sharing a coarse native tick do not require click event time after the first listener',async()=>{
  const f=fake({coarseTimer:true}),r=await execute(f);assert.equal(r[0].status,'pass');assert.equal(f.used(),1);
  assert.ok(r[0].evidence.clock.clickEvent<r[0].evidence.clock.pointerListener);
});
test('withholds every later launch when close throws or lacks a positive owned teardown',async()=>{
  for(const value of ['throw','missing','partial']) {
    const f=fake(),records=[],started=[];
    f.session.close=async()=>{if(value==='throw')throw Error('close failed');return value==='partial'?{rootExited:true,ownedProcessesZero:false}:undefined;};
    await runA6({startSession:async({scenario})=>{started.push(scenario);return f.session;},record:recorder(records)});
    assert.deepEqual(started,['a6-early']);assert.equal(records.length,5);
    assert.equal(records[0].status,'blocked');assert.equal(records[0].cleanup,'unconfirmed');
    assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
  }
});
test('preserves an assertion failure and still withholds later launches on unknown close',async()=>{
  const f=fake({changing:false}),records=[],started=[];f.session.close=async()=>undefined;
  await runA6({startSession:async({scenario})=>{started.push(scenario);return f.session;},record:recorder(records)});
  assert.deepEqual(started,['a6-early']);assert.equal(records[0].status,'fail');assert.equal(records[0].cleanup,'unconfirmed');
  assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
});
test('withholds later launches after unresolved start, including an empty return',async()=>{
  for(const value of ['throw','empty','unknown','invalid']) {
    const records=[],started=[];
    await runA6({startSession:async({scenario})=>{started.push(scenario);if(value==='throw')throw Error('unknown');if(value==='unknown'||value==='invalid')throw Object.assign(Error('synthetic'),{ownedLaunchState:value});return null;},record:recorder(records)});
    assert.deepEqual(started,['a6-early']);assert.equal(records.length,5);
    assert.equal(records[0].status,'blocked');assert.equal(records[0].cleanup,'unconfirmed');
    assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
  }
});
test('a qualified unsupported start with proven no launch or closed ownership permits later rows',async()=>{
  for(const ownedLaunchState of ['not-launched','closed']) {
    const records=[],started=[];
    await runA6({startSession:async({scenario})=>{started.push(scenario);throw Object.assign(unsupported(),{ownedLaunchState});},record:recorder(records)});
    assert.equal(started.length,5);assert.equal(records.length,5);assert.ok(records.every(r=>r.status==='blocked'&&r.cleanup!=='unconfirmed'));
    assert.doesNotMatch(JSON.stringify(records),/ownedLaunchState/);
  }
});
test('the shared Linux driver conveys an explicitly qualified no-launch failure',async()=>{
  let calls=0;const records=[];
  const startSession=createDriver({openOwner:async()=>{calls++;throw new CapabilityUnavailable('OWNER_UNAVAILABLE','not-launched');}});
  await runA6({startSession,record:recorder(records)});
  assert.equal(calls,5);assert.equal(records.length,5);assert.ok(records.every(r=>r.status==='blocked'&&r.cleanup==='not-opened'&&/OWNER_UNAVAILABLE/.test(r.reason)));
});
test('qualified no-launch allows a subsequent owned session to run and close',async()=>{
  const records=[],started=[],f=fake();
  await runA6({startSession:async({scenario})=>{started.push(scenario);if(scenario==='a6-reduced-startup')return f.session;throw unsupported();},record:recorder(records)});
  assert.equal(started.length,5);assert.equal(records[0].cleanup,'not-opened');assert.equal(records[1].cleanup,'closed');
  assert.match(records[1].reason,/before-mount/);
});
test('reduced startup lacks evidence rather than passing from a late read',async()=>{
  const records=[],s=fake();
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-reduced-startup')return s.session;throw unsupported();},record:recorder(records)});
  assert.equal(records[1].status,'blocked');assert.match(records[1].reason,/before-mount/);assert.equal(s.used(),0);
});
test('different bound binaries cannot form one A6 result',async()=>{
  const first=fake(),second=fake(),records=[],original=second.session.bind;
  second.session.bind=async()=>({...await original(),sessionId:'another-session',profileId:'another-profile',appSha256:'b'.repeat(64)});
  await runA6({startSession:async({scenario})=>scenario==='a6-early'?first.session:scenario==='a6-reduced-startup'?second.session:Promise.reject(unsupported()),record:recorder(records)});
  assert.equal(records[0].status,'pass');assert.equal(records[1].status,'fail');assert.match(records[1].reason,/artifact changed/);
});
function startupSession(sha='b') {
  let tick=0,renderer=100,focused=false,witness=[];
  const bind=()=>({sessionId:'startup-session',appSha256:sha.repeat(64),appPid:101,displayId:':99',windowId:'124',targetId:'startup-target',profileId:'startup-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  return {startupMotionEvidence:{source:'webview-emulation',effectiveBeforeMount:true,observedFromBeforeMount:true,animationInserted:false,animationRequested:false,rendererTimeOrigin:5000},
    bind:async()=>bind(),observeRenderer:async script=>script.includes('A6_WITNESS')?{timeOrigin:5000,now:renderer+=10}:{origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:960,height:700,reduced:true,constrained:false,route:'today',animated:false,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,unobscured:true,actionHit:true,focus:focused?'create':null,witness},
    capture:async()=>({png:staticFrame,geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    input:async a=>{assert.equal(a[0].type,'key');focused=true;witness=[{type:'keydown',trusted:true,timeOrigin:5000}];return {bindingBefore:bind(),bindingAfter:bind()};},close:async()=>closed()};
}
test('reduced startup requires pre-mount receipt, painted static master and trusted keyboard reachability',async()=>{
  const records=[],session=startupSession();
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-reduced-startup')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[1].status,'pass');assert.equal(records[1].evidence.preferenceSource,'webview-emulation');
});
test('staged static art accepts only absolute hash-pinned bytes and leaves later layout independent',async()=>{
  const directory=mkdtempSync(join(tmpdir(),'kar13-a6-static-')),valid=join(directory,'approved.png'),wrong=join(directory,'wrong.png'),stagedIndex=join(directory,'index.mjs'),stagedPixels=join(directory,'pixels.mjs');
  const original=process.env.KAR13_A6_STATIC_ART;
  try {
    writeFileSync(valid,masterBytes,{flag:'wx'});writeFileSync(wrong,Buffer.from('synthetic wrong artwork'),{flag:'wx'});
    writeFileSync(stagedIndex,readFileSync(new URL('./index.mjs',import.meta.url)),{flag:'wx'});writeFileSync(stagedPixels,readFileSync(new URL('./pixels.mjs',import.meta.url)),{flag:'wx'});
    const {runA6:packagedA6}=await import(pathToFileURL(stagedIndex).href);
    for(const [path,expected,reason] of [[valid,'pass',null],['relative-art.png','blocked',/not absolute/],['','blocked',/not absolute/],[wrong,'blocked',/hash mismatch/]]) {
      process.env.KAR13_A6_STATIC_ART=path;
      const records=[],session=startupSession('d'),six=fakeLayout('600x480');
      await packagedA6({startSession:async({scenario})=>{if(scenario==='a6-reduced-startup')return session;if(scenario==='a6-600x480')return six;throw unsupported();},record:recorder(records)});
      assert.equal(records[1].status,expected);assert.equal(records[3].status,'pass');
      if(expected==='blocked'){assert.match(records[1].reason,reason);assert.doesNotMatch(JSON.stringify(records),/relative-art\.png|synthetic wrong artwork|kar13-a6-static-/);}
    }
    delete process.env.KAR13_A6_STATIC_ART;
    const fallback=[],session=startupSession();
    await runA6({startSession:async({scenario})=>{if(scenario==='a6-reduced-startup')return session;throw unsupported();},record:recorder(fallback)});
    assert.equal(fallback[1].status,'pass');
  } finally {
    if(original===undefined) delete process.env.KAR13_A6_STATIC_ART; else process.env.KAR13_A6_STATIC_ART=original;
    unlinkSync(stagedIndex);unlinkSync(stagedPixels);unlinkSync(valid);unlinkSync(wrong);rmdirSync(directory);
  }
});
test('in-flight media change requires two frames then matched static art and no restart',async()=>{
  let tick=0,renderer=100,shots=0,reduced=false,stopped=false;const records=[];
  const bind=()=>({sessionId:'motion-session',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'motion-target',profileId:'motion-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),
    capture:async()=>({png:stopped?staticFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;return {source:'webview-emulation'};},close:async()=>closed()};
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-inflight')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'pass');assert.equal(records[2].evidence.preferenceSource,'webview-emulation');
});
test('media propagation is observed in bounded reads without repeating the setting action',async()=>{
  let tick=0,renderer=100,shots=0,reduced=false,stopped=false,pending=null,reads=0;const records=[],settings=[];
  const bind=()=>({sessionId:'propagation-session',appSha256:'f'.repeat(64),appPid:105,displayId:':99',windowId:'128',targetId:'propagation-target',profileId:'propagation-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),observeRenderer:async()=>{if(pending && ++reads>=3){reduced=pending==='reduce';if(reduced)stopped=true;pending=null;}return {origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true};},
    capture:async()=>({png:stopped?staticFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    setMedia:async(_feature,value)=>{settings.push(value);pending=value;reads=0;return {source:'gtk-xsettings'};},close:async()=>closed()};
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-inflight')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'pass');assert.deepEqual(settings,['reduce','no-preference']);
});
test('media that never propagates blocks within bounded reads without a repeated setting action',async()=>{
  const f=fake(),records=[],settings=[];let reads=0;const observe=f.session.observeRenderer;
  f.session.observeRenderer=async(...args)=>{reads++;return observe(...args);};
  f.session.setMedia=async(_feature,value)=>{settings.push(value);return {source:'gtk-xsettings'};};
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-inflight')return f.session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'blocked');assert.match(records[2].reason,/bounded reads/);assert.deepEqual(settings,['reduce']);assert.ok(reads<32);
});
function fakeLayout(mode,{native=true,sha='d',devicePixelRatio}={}) {
  let tick=0,renderer=100,route='today',focus=null,tabs=0,keyboard=false,overridden=false;
  const width=mode==='600x480'?600:400,height=mode==='600x480'?480:300;
  const bind=()=>({sessionId:`${mode}-session`,appSha256:sha.repeat(64),appPid:103,displayId:':99',windowId:'126',targetId:`${mode}-target`,profileId:`${mode}-profile`,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const common=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:overridden?width:960,height:overridden?height:700,visualWidth:overridden?width:960,visualHeight:overridden?height:700});
  return {bind:async()=>bind(),setViewport:async(w,h)=>{assert.equal(w,width);assert.equal(h,height);overridden=true;return native?{source:'os',method:'webkit-zoom',clientWidth:600,clientHeight:480,...(devicePixelRatio===undefined?{}:{devicePixelRatio})}:{source:'os',method:'webkit-zoom'};},observeRenderer:async script=>{
    if(script.includes('A6_WITNESS'))return {timeOrigin:5000,now:renderer+=10};
    if(script.includes('A6_REFLOW'))return {...common(),route,focus,focusVisible:true,outlineStyle:'solid',outlineWidth:3,outlineColor:[21,78,117],focusRect:{x:30,y:230,width:130,height:40},clientWidth:width,scrollWidth:width,scrollY:focus==='save'?220:0,textareaWidth:350,textareaScrollHeight:400,textareaClientHeight:112,textWidth:1000,aimLength:'Synthetic project evidence '.repeat(12).length,titleLength:'Research operations'.length};
    return {...common(),route,editor:route==='editor',focus,point:{x:100,y:100},actionHit:true,witness:keyboard?[{type:'keydown',trusted:true,timeOrigin:5000}]:[]};},
    input:async a=>{assert.ok(a[0].actions.length<=64);const before=bind();if(a[0].type==='pointer'){route='editor';focus='title';}else {keyboard=true;if(a[0].actions[0].value==='\uE004'){tabs++;focus=tabs===1?'aim':'save';}}return {bindingBefore:before,bindingAfter:bind()};},
    capture:async()=>({png:focusPng(width,height),geometry:{cssWidth:width,cssHeight:height,pixelWidth:width,pixelHeight:height},bindingBefore:bind(),bindingAfter:bind()}),close:async()=>closed()};
}
test('600x480 and narrower equivalent independently require trusted keyboard, wrapping, scroll and painted focus',async()=>{
  const records=[],six=fakeLayout('600x480'),narrow=fakeLayout('narrow');
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-600x480')return six;if(scenario==='a6-narrow')return narrow;throw unsupported();},record:recorder(records)});
  assert.equal(records[3].status,'pass');assert.equal(records[3].evidence.kind,'effective-600x480');assert.equal(records[3].evidence.width,600);assert.equal(records[3].evidence.height,480);
  assert.equal(records[4].status,'pass');assert.equal(records[4].evidence.kind,'css-viewport-equivalent');assert.equal(records[4].evidence.baseline.width,960);assert.ok(records[4].evidence.focusPixels>0);
});
test('one unavailable viewport row does not suppress the other',async()=>{
  for(const blockedMode of ['600x480','narrow']) {
    const records=[],six=fakeLayout('600x480',{native:blockedMode!=='600x480'}),narrow=fakeLayout('narrow',{native:blockedMode!=='narrow'});
    await runA6({startSession:async({scenario})=>{if(scenario==='a6-600x480')return six;if(scenario==='a6-narrow')return narrow;throw unsupported();},record:recorder(records)});
    assert.equal(records[3].status,blockedMode==='600x480'?'blocked':'pass');assert.equal(records[4].status,blockedMode==='narrow'?'blocked':'pass');
  }
});
test('native DPR is recorded separately when finite and positive, and invalid values block only that row',async()=>{
  for(const dpr of [2,0,Number.NaN,Number.POSITIVE_INFINITY]) {
    const records=[],six=fakeLayout('600x480',{devicePixelRatio:dpr}),narrow=fakeLayout('narrow');
    await runA6({startSession:async({scenario})=>{if(scenario==='a6-600x480')return six;if(scenario==='a6-narrow')return narrow;throw unsupported();},record:recorder(records)});
    if(dpr===2) {assert.equal(records[3].status,'pass');assert.equal(records[3].evidence.devicePixelRatio,2);assert.equal(records[3].evidence.kind,'effective-600x480');}
    else {assert.equal(records[3].status,'blocked');assert.match(records[3].reason,/DPR/);}
    assert.equal(records[4].status,'pass');assert.equal(records[4].evidence.kind,'css-viewport-equivalent');
  }
});
test('missing visual-custody receipt blocks the motion row without suppressing a later layout pass',async()=>{
  const f=fake(),six=fakeLayout('600x480',{sha:'a'}),published=[];
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-early')return f.session;if(scenario==='a6-600x480')return six;throw unsupported();},record:async(result,attachments)=>{if(attachments)return undefined;published.push({...result});}});
  assert.equal(published[0].status,'blocked');assert.match(published[0].reason,/custody/);assert.equal(published[3].status,'pass');
});
test('a subminimum native client cannot qualify as a narrow equivalent',async()=>{
  const records=[],s=fakeLayout('narrow'),set=s.setViewport;s.setViewport=async(...args)=>({...await set(...args),clientWidth:599});
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-narrow')return s;throw unsupported();},record:recorder(records)});
  assert.equal(records[4].status,'blocked');assert.match(records[4].reason,/minimum/);
});
test('a 400-pixel override does not establish reflow if the original viewport was already 400 pixels',async()=>{
  let tick=0,used=0;const records=[];
  const bind=()=>({sessionId:'baseline-session',appSha256:'e'.repeat(64),appPid:104,displayId:':99',windowId:'127',targetId:'baseline-target',profileId:'baseline-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),setViewport:async()=>({source:'os',method:'webkit-zoom',clientWidth:600,clientHeight:480}),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:100+tick,width:400,height:300,visualWidth:400,visualHeight:300,route:'today',point:{x:100,y:100},actionHit:true}),input:async()=>{used++;},close:async()=>closed()};
  await runA6({startSession:async({scenario})=>{if(scenario==='a6-narrow')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[4].status,'blocked');assert.match(records[4].reason,/narrow/);assert.equal(used,0);
});
