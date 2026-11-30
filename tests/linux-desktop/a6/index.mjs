import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { isAbsolute } from 'node:path';
import { compareArt, compareStatic, decodePng, deriveArtwork, paintedFocus } from './pixels.mjs';

const LIMIT = 4500;
const MOTION_SOURCES=['os','gtk','gtk-setting','gtk-xsettings','webview-emulation'];
class A6Issue extends Error { constructor(kind, message) { super(message); this.kind=kind; } }
const fail = (reason) => { throw new A6Issue('fail',reason); };
const blocked = (reason) => { throw new A6Issue('blocked',reason); };
const check = (condition, reason) => { if (!condition) fail(reason); };
const finite = (...values) => values.every(Number.isFinite);
const sameIdentity = (a,b) => a.appSha256.toLowerCase()===b.appSha256.toLowerCase() && ['sessionId','appPid','windowId','displayId','targetId','profileId','origin','documentUrl'].every(k => a[k]===b[k]);
async function shared(stage,fn) {
  try { return await fn(); }
  catch(e) { if(e instanceof A6Issue) throw e; const code=typeof e?.code==='string' && /^[A-Z0-9_]{1,64}$/.test(e.code)?e.code:'UNAVAILABLE'; blocked(`${stage}: ${code}`); }
}

function bundledDocument(value) {
  try {
    const u=new URL(value);
    const allowed=(u.protocol==='tauri:' && u.hostname==='localhost') || (['http:','https:'].includes(u.protocol) && u.hostname==='tauri.localhost');
    return allowed && !u.username && !u.password && !u.port && !u.search && !u.hash && ['', '/', '/index.html'].includes(u.pathname);
  } catch { return false; }
}
function validBinding(b) {
  return b && typeof b.sessionId==='string' && b.sessionId.length>0 && /^[a-f0-9]{64}$/i.test(b.appSha256) &&
    Number.isSafeInteger(b.appPid) && b.appPid>0 && (typeof b.windowId==='string' || Number.isSafeInteger(b.windowId)) && /^(?:[1-9][0-9]*|0x[0-9a-f]*[1-9a-f][0-9a-f]*)$/i.test(String(b.windowId)) &&
    typeof b.displayId==='string' && !!b.displayId && typeof b.targetId==='string' && !!b.targetId && typeof b.profileId==='string' && !!b.profileId &&
    typeof b.origin==='string' && b.origin.length>0 && bundledDocument(b.documentUrl) && b.foreground===true && finite(b.monotonicMs) && b.monotonicMs>=0;
}
function pair(base,before,after) {
  if (!validBinding(before) || !validBinding(after)) blocked('native foreground binding unavailable');
  if (!sameIdentity(base,before) || !sameIdentity(before,after) || before.monotonicMs<(base.lastMonotonicMs??base.monotonicMs) || after.monotonicMs<before.monotonicMs) fail('native binding changed or time went backwards');
  base.lastMonotonicMs=after.monotonicMs;
}
async function read(session,base,script,args=[]) {
  const before=await shared('observation binding',()=>session.bind()); pair(base,before,before);
  const result=await shared('renderer observation',()=>session.observeRenderer(script,args));
  const after=await shared('observation binding',()=>session.bind()); pair(base,before,after);
  return result;
}
async function capture(session,base,s) {
  const result=await shared('composited capture',()=>session.capture()); pair(base,result?.bindingBefore,result?.bindingAfter);
  if (!Buffer.isBuffer(result.png)) blocked('composited PNG capture unavailable');
  const g=result.geometry;
  if(!g || !finite(g.cssWidth,g.cssHeight,g.pixelWidth,g.pixelHeight) || g.cssWidth!==s.width || g.cssHeight!==s.height || (g.cssX??0)!==0 || (g.cssY??0)!==0) blocked('full viewport capture-to-CSS mapping unavailable');
  let p;try {p=decodePng(result.png);} catch {blocked('composited PNG format unavailable');}
  if(p.width!==g.pixelWidth || p.height!==g.pixelHeight) blocked('capture pixel geometry mismatch');
  return result.png;
}
async function input(session,base,actions) {
  const result=await shared('trusted input',()=>session.input(actions)); pair(base,result?.bindingBefore,result?.bindingAfter);
}

// WebDriver function bodies: observation and passive event witnessing only.
const STATE = `/* A6_STATE */
const img=document.querySelector('.entrance-animated'), stat=document.querySelector('.entrance-static');
const rect=e=>{if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height}};
const visible=e=>{if(!e)return false;const s=getComputedStyle(e),p=getComputedStyle(e.parentElement);return e.complete&&e.naturalWidth>0&&s.display!=='none'&&s.visibility==='visible'&&Number(s.opacity)>0&&p.display!=='none'&&p.visibility==='visible'&&Number(p.opacity)>0};
const action=document.querySelector('[data-action="create"]'), ar=rect(action), ir=rect(img), sr=rect(stat);
const point=ar&&{x:Math.floor(ar.x+ar.width/2),y:Math.floor(ar.y+ar.height/2)};
const hit=point&&document.elementFromPoint(point.x,point.y);
const resources=img?performance.getEntriesByName(img.currentSrc).filter(e=>e.entryType==='resource'):[];
const nav=performance.getEntriesByType('navigation')[0];
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),navStart:nav?.startTime??null,resourceStart:resources.at(-1)?.startTime??null,
 width:innerWidth,height:innerHeight,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 reduced:matchMedia('(prefers-reduced-motion: reduce)').matches,constrained:matchMedia('(max-width: 900px), (max-height: 600px)').matches,
 route:document.querySelector('.app-shell')?.dataset.route,focus:document.activeElement?.dataset.focus??null,
 animated:!!img,animationVisible:visible(img),animationSrc:img?.currentSrc??null,animationRect:ir,staticVisible:visible(stat),staticSrc:stat?.currentSrc??null,staticRect:sr,
 point,actionHit:!!hit&&(hit===action||action.contains(hit)),editor:!!document.querySelector('#goal-form'),witness:window.__kareeroA6Witness??[]};`;

const WITNESS = `/* A6_WITNESS */
window.__kareeroA6Witness=[];
for(const type of ['pointerdown','click','keydown']) window.addEventListener(type,e=>window.__kareeroA6Witness.push({type,trusted:e.isTrusted,eventTime:e.timeStamp,listenerTime:performance.now(),timeOrigin:performance.timeOrigin,action:e.target?.closest?.('[data-action]')?.dataset.action??null}),{capture:true,once:true});
return {timeOrigin:performance.timeOrigin,now:performance.now()};`;

const REFLOW = `/* A6_REFLOW */
const area=document.querySelector('#goal-aim'), button=document.querySelector('[data-focus="save"]'), focus=document.activeElement;
const rect=e=>{if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height}};
const cs=area&&getComputedStyle(area), fs=focus&&getComputedStyle(focus),canvas=document.createElement('canvas'),ctx=canvas.getContext('2d');
if(ctx&&cs)ctx.font=cs.font;
const rgb=fs?.outlineColor?.match(/^rgb\\((\\d+),\\s*(\\d+),\\s*(\\d+)\\)$/)?.slice(1).map(Number)??null;
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),route:document.querySelector('.app-shell')?.dataset.route,width:innerWidth,height:innerHeight,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 clientWidth:document.documentElement.clientWidth,scrollWidth:document.documentElement.scrollWidth,scrollY,focus:focus?.dataset.focus??null,
 focusVisible:!!focus?.matches(':focus-visible'),outlineStyle:fs?.outlineStyle??null,outlineWidth:parseFloat(fs?.outlineWidth??'0'),outlineColor:rgb,focusRect:rect(focus),
 textareaWidth:area?.clientWidth??0,textareaScrollHeight:area?.scrollHeight??0,textareaClientHeight:area?.clientHeight??0,
 textWidth:ctx&&area?ctx.measureText(area.value).width:0,aimLength:area?.value.length??0,titleLength:document.querySelector('#goal-title')?.value.length??0,saveRect:rect(button)};`;

function state(s,base) {
  if (!s || s.origin!==base.origin || s.documentUrl!==base.documentUrl || !bundledDocument(s.documentUrl) || !finite(s.now,s.timeOrigin,s.width,s.height)) blocked('renderer observation or bundled document unavailable');
  check(s.now>=0 && s.width>0 && s.height>0,'invalid renderer dimensions or time');
  return s;
}
function clockStart(s) {
  const v=Number.isFinite(s.resourceStart) ? s.resourceStart : s.navStart;
  if (!finite(v) || v<0 || v>s.now) blocked('same-document image or navigation start unavailable');
  return v;
}
function wide(s) {
  check(s.width>900 && s.height>600 && s.reduced===false && s.constrained===false,'wide normal-motion viewport not present');
  check(s.route==='today' && s.animated && s.animationVisible && s.animationRect?.width>0 && s.animationRect?.height>0,'visible animated artwork unavailable');
  check(s.animationRect.x>=0 && s.animationRect.y>=0 && s.animationRect.x+s.animationRect.width<=s.width && s.animationRect.y+s.animationRect.height<=s.height,'animated artwork outside viewport');
  if(typeof s.animationSrc!=='string') blocked('animation source unavailable');
  check(/\/vortex-(?!static)[^/]+\.png(?:[?#].*)?$/.test(s.animationSrc),'unexpected animation source');
  let asset,doc; try { asset=new URL(s.animationSrc);doc=new URL(s.documentUrl); } catch { blocked('animation URI unavailable'); }
  check(asset.protocol===doc.protocol && asset.host===doc.host && !asset.username && !asset.password && !asset.search && !asset.hash,'animation URI differs from bundled app');
}
function sameRenderer(a,b) {
  check(a.timeOrigin===b.timeOrigin && a.origin===b.origin && a.documentUrl===b.documentUrl && finite(a.now,b.now) && b.now>=a.now,'renderer/navigation changed or clock unordered');
}
function artStable(a,b) {
  sameRenderer(a,b);
  check(a.width===b.width && a.height===b.height && a.animationSrc===b.animationSrc && b.animated && b.animationVisible,'viewport or animation changed or became invisible');
  for(const k of ['x','y','width','height']) check(finite(a.animationRect?.[k],b.animationRect?.[k]) && Math.abs(a.animationRect[k]-b.animationRect[k])<.05,'artwork geometry changed');
}
function pointer(x,y) { return [{type:'pointer',id:'a6-pointer',parameters:{pointerType:'mouse'},actions:[{type:'pointerMove',duration:0,origin:'viewport',x,y},{type:'pointerDown',button:0},{type:'pointerUp',button:0}]}]; }
function keys(text) { return [{type:'key',id:'a6-keyboard',actions:Array.from(text).flatMap(value=>[{type:'keyDown',value},{type:'keyUp',value}])}]; }
async function typeText(session,base,text) {
  const characters=Array.from(text);
  for(let i=0;i<characters.length;i+=32) await input(session,base,keys(characters.slice(i,i+32).join('')));
}

async function motionEvidence(session,base,initial) {
  wide(initial); const start=clockStart(initial);
  check(initial.now-start<LIMIT,'entrance timing window already missed');
  let weakProof=false;
  function withinWindow(now,reason) {
    if(now-start>=LIMIT) { if(weakProof) blocked('derived artwork proof did not qualify before the deadline'); fail(reason); }
  }
  async function sample(previous) {
    const before=state(await read(session,base,STATE),base); artStable(previous,before);
    withinWindow(before.now,'entrance ended before a frame');
    const png=await capture(session,base,before);
    const after=state(await read(session,base,STATE),base); artStable(before,after);
    withinWindow(after.now,'entrance ended during capture');
    return {png,after,frame:{before:before.now,after:after.now,timeOrigin:before.timeOrigin,sha256:createHash('sha256').update(png).digest('hex'),source:'approved-animated-artwork',geometry:{...before.animationRect},viewport:{width:before.width,height:before.height}}};
  }
  let first=await sample(initial);
  for(let i=0;i<8;i++) {
    const second=await sample(first.after);
    try {
      const pixels=compareArt(first.png,second.png,{width:initial.width,height:initial.height},initial.animationRect);
      const parents=[first,second];
      const artworkFrames=parents.map((frame,frameIndex)=>{
        const proof=deriveArtwork(frame.png,{width:initial.width,height:initial.height},initial.animationRect);
        return {png:proof.png,sha256:createHash('sha256').update(proof.png).digest('hex'),parentSha256:frame.frame.sha256,frameIndex};
      });
      const proofA=decodePng(artworkFrames[0].png),proofB=decodePng(artworkFrames[1].png);
      let proofChanges=0;for(let i=0;i<proofA.pixels.length;i+=3) if(proofA.pixels[i]!==proofB.pixels[i] || proofA.pixels[i+1]!==proofB.pixels[i+1] || proofA.pixels[i+2]!==proofB.pixels[i+2]) proofChanges++;
      if(proofChanges<32) { weakProof=true;first=second;continue; }
      return {start,after:second.after,pixels,source:Number.isFinite(initial.resourceStart)?'resource-start':'navigation-start',frames:[first.frame,second.frame],artworkFrames};
    } catch(e) {
      if(e instanceof A6Issue) throw e;
      if(e.message==='Artwork proof classification unavailable') { weakProof=true;first=second;continue; }
      if (e.message!=='No independently changing branded artwork pixels') blocked('composited image format, scale or crop unavailable');
      first=second;
    }
  }
  if(weakProof) blocked('derived artwork proof did not qualify within bounded samples');
  fail('no changing composited artwork before deadline');
}

async function early(session,base) {
  const initial=state(await read(session,base,STATE),base); wide(initial);
  const installed=await read(session,base,WITNESS);
  if(!installed || !finite(installed.now,installed.timeOrigin)) blocked('trusted-event witness unavailable');
  check(installed.timeOrigin===initial.timeOrigin && installed.now>=initial.now,'witness not on initial navigation');
  const motion=await motionEvidence(session,base,initial);
  const before=state(await read(session,base,STATE),base); artStable(motion.after,before);
  check(before.actionHit && before.point && before.now-motion.start<LIMIT,'Create unavailable before entrance ended');
  await input(session,base,pointer(before.point.x,before.point.y));
  const after=state(await read(session,base,STATE),base); sameRenderer(before,after);
  const down=after.witness.find(e=>e.type==='pointerdown'&&e.action==='create'&&e.trusted===true);
  const click=after.witness.find(e=>e.type==='click'&&e.action==='create'&&e.trusted===true);
  check(!!down && !!click && down.timeOrigin===initial.timeOrigin && click.timeOrigin===initial.timeOrigin,'trusted Create events missing');
  check(finite(down.eventTime,down.listenerTime,click.eventTime,click.listenerTime) && down.eventTime>=before.now && click.eventTime>=down.eventTime && down.listenerTime>=down.eventTime && click.listenerTime>=click.eventTime && click.listenerTime>=down.listenerTime && after.now>=click.listenerTime && down.eventTime-motion.start<LIMIT && click.eventTime-motion.start<LIMIT && click.listenerTime-motion.start<LIMIT,'trusted input timing not proven');
  check(after.route==='editor' && after.editor && after.focus==='title' && !after.animated,'Create, title focus or dismissal not established');
  return {clock:{source:motion.source,start:motion.start,witnessInstalled:installed.now,beforeInput:before.now,pointerEvent:down.eventTime,pointerListener:down.listenerTime,clickEvent:click.eventTime,clickListener:click.listenerTime,afterInput:after.now,timeOrigin:initial.timeOrigin},elapsedMs:click.listenerTime-motion.start,composite:{...motion.pixels,frames:motion.frames},viewport:{width:initial.width,height:initial.height},artworkFrames:motion.artworkFrames};
}

function staticState(s) {
  check(s.route==='today' && s.reduced===true && !s.animated && s.staticVisible,'reduced static artwork not established');
  check(typeof s.staticSrc==='string' && /\/vortex-static-[^/]+\.png(?:[?#].*)?$/.test(s.staticSrc),'unexpected static artwork source');
  let asset,doc; try {asset=new URL(s.staticSrc);doc=new URL(s.documentUrl);} catch {blocked('static URI unavailable');}
  check(asset.protocol===doc.protocol && asset.host===doc.host && !asset.username && !asset.password && !asset.search && !asset.hash,'static URI differs from bundled app');
}
async function staticCapture(session,base,s) {
  const staged=process.env.KAR13_A6_STATIC_ART;
  if(staged!==undefined && !isAbsolute(staged)) blocked('staged static master path is not absolute');
  const source=staged===undefined?new URL('../../../src/assets/vortex-static.png',import.meta.url):staged;
  let master; try { master=await readFile(source); } catch { blocked('approved static master unavailable'); }
  if(createHash('sha256').update(master).digest('hex')!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20') blocked('approved static master hash mismatch');
  const png=await capture(session,base,s);
  const after=state(await read(session,base,STATE),base); sameRenderer(s,after); staticState(after);
  for(const k of ['x','y','width','height']) check(finite(s.staticRect?.[k],after.staticRect?.[k]) && Math.abs(s.staticRect[k]-after.staticRect[k])<.05,'static artwork geometry changed during capture');
  try { return {...compareStatic(png,master,{width:s.width,height:s.height},s.staticRect),captureSha256:createHash('sha256').update(png).digest('hex')}; }
  catch(e) { if(e.message==='Composited static artwork does not match master') fail(e.message); blocked('composited static artwork comparison unavailable'); }
}
async function startup(session,base) {
  const proof=session.startupMotionEvidence;
  if(!proof || !MOTION_SOURCES.includes(proof.source) || proof.observedFromBeforeMount!==true || proof.effectiveBeforeMount!==true || typeof proof.animationInserted!=='boolean' || typeof proof.animationRequested!=='boolean' || !finite(proof.rendererTimeOrigin)) blocked('before-mount preference and complete startup observation unavailable');
  check(!proof.animationInserted && !proof.animationRequested,'animation inserted or requested during reduced startup');
  const observed=state(await read(session,base,STATE),base);
  check(observed.timeOrigin===proof.rendererTimeOrigin,'startup receipt is for a different navigation');
  check(observed.width>900 && observed.height>600 && !observed.constrained,'startup viewport constrained');
  staticState(observed); const staticProof=await staticCapture(session,base,observed);
  check(observed.actionHit,'Create unavailable on reduced startup');
  const installed=await read(session,base,WITNESS);
  if(!installed || installed.timeOrigin!==observed.timeOrigin) blocked('startup keyboard witness unavailable');
  let reached=false, keyboard=false;
  for(let i=0;i<5;i++) {
    await input(session,base,keys('\uE004'));
    const next=state(await read(session,base,STATE),base); sameRenderer(observed,next);
    keyboard ||= next.witness.some(e=>e.type==='keydown'&&e.trusted===true&&e.timeOrigin===observed.timeOrigin);
    if(next.focus==='create') { reached=true; break; }
  }
  check(keyboard && reached,'keyboard could not reach Create on reduced startup');
  return {preferenceSource:proof.source,viewport:{width:observed.width,height:observed.height},composite:staticProof};
}
async function dynamic(session,base) {
  const initial=state(await read(session,base,STATE),base);
  const motion=await motionEvidence(session,base,initial);
  const before=state(await read(session,base,STATE),base); artStable(motion.after,before);
  if(typeof session.setMedia!=='function') blocked('media emulation unavailable');
  const bindingBefore=await shared('media binding',()=>session.bind()); pair(base,bindingBefore,bindingBefore);
  const result=await shared('reduce media',()=>session.setMedia('prefers-reduced-motion','reduce'));
  const bindingAfter=await shared('media binding',()=>session.bind()); pair(base,bindingBefore,bindingAfter);
  if(!result || !MOTION_SOURCES.includes(result.source)) blocked('media change provenance unavailable');
  const reduced=await observePreference(session,base,before,true,motion.start+LIMIT);
  staticState(reduced); check(reduced.actionHit,'Create unavailable after reducing motion'); const staticProof=await staticCapture(session,base,reduced);
  const beforeRestore=state(await read(session,base,STATE),base);sameRenderer(reduced,beforeRestore);staticState(beforeRestore);
  const restoreBefore=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreBefore);
  const restore=await shared('restore media',()=>session.setMedia('prefers-reduced-motion','no-preference'));
  const restoreAfter=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreAfter);
  if(!restore || !MOTION_SOURCES.includes(restore.source)) blocked('media restoration provenance unavailable');
  const restored=await observePreference(session,base,beforeRestore,false,beforeRestore.now+1500);
  check(!restored.reduced && !restored.animated && restored.staticVisible && restored.actionHit,'animation restarted or action became unavailable');
  return {preferenceSource:result.source,elapsedMs:reduced.now-motion.start,motionComposite:{...motion.pixels,frames:motion.frames},staticComposite:staticProof,artworkFrames:motion.artworkFrames};
}

async function observePreference(session,base,previous,expected,deadline) {
  let last=previous;
  for(let i=0;i<16;i++) {
    const next=state(await read(session,base,STATE),base);sameRenderer(last,next);
    if(next.now>=deadline) blocked('effective media change not observed within its deadline');
    if(!expected && next.reduced===false && next.animated) fail('animation restarted after preference restoration');
    if(next.reduced===expected && !next.animated && next.staticVisible) return next;
    last=next;
  }
  blocked('effective media change not observed within bounded reads');
}

async function reflow(session,base,mode) {
  if(typeof session.setViewport!=='function') blocked('CSS viewport override unavailable');
  const baseline=state(await read(session,base,STATE),base);
  if(!finite(baseline.visualWidth,baseline.visualHeight)) blocked('baseline visual viewport dimensions unavailable');
  const request=mode==='600x480'?{width:600,height:480}:{width:400,height:300};
  const b=await shared('viewport binding',()=>session.bind()); pair(base,b,b); const viewport=await shared('viewport override',()=>session.setViewport(request.width,request.height)); const a=await shared('viewport binding',()=>session.bind()); pair(base,b,a);
  if(!viewport || typeof viewport.source!=='string' || !/^[a-zA-Z0-9_.-]{1,48}$/.test(viewport.source) || typeof viewport.method!=='string' || !/^[a-zA-Z0-9_.-]{1,48}$/.test(viewport.method) || /cdp/i.test(viewport.method) || !finite(viewport.clientWidth,viewport.clientHeight)) blocked('viewport provenance or native logical client size unavailable');
  if(viewport.devicePixelRatio!==undefined && (!finite(viewport.devicePixelRatio) || viewport.devicePixelRatio<=0)) blocked('native DPR unavailable or invalid');
  if(viewport.clientWidth<600 || viewport.clientHeight<480) blocked('native logical minimum not established');
  const first=state(await read(session,base,STATE),base);
  sameRenderer(baseline,first);
  if(mode==='600x480') { if(first.width!==600 || first.height!==480) blocked('effective 600x480 viewport unavailable'); }
  else if(!(first.width<600 && first.width<baseline.width)) blocked('genuinely narrower CSS viewport unavailable');
  check(first.width>0 && first.height>0 && first.actionHit,'viewport or Create unavailable');
  await input(session,base,pointer(first.point.x,first.point.y));
  const opened=state(await read(session,base,STATE),base); sameRenderer(first,opened); check(opened.editor&&opened.focus==='title','keyboard starting focus unavailable');
  const installed=await read(session,base,WITNESS); if(!installed || installed.timeOrigin!==opened.timeOrigin) blocked('keyboard witness unavailable');
  await typeText(session,base,'Research operations');
  await input(session,base,keys('\uE004'));
  await typeText(session,base,'Synthetic project evidence '.repeat(12));
  const prior=state(await read(session,base,REFLOW),base); sameRenderer(opened,prior);
  const keyboardState=state(await read(session,base,STATE),base); sameRenderer(prior,keyboardState);
  check(keyboardState.witness.some(e=>e.type==='keydown'&&e.trusted===true&&e.timeOrigin===opened.timeOrigin),'trusted keyboard input not observed');
  check(prior.route==='editor' && prior.focus==='aim' && prior.titleLength==='Research operations'.length && prior.aimLength==='Synthetic project evidence '.repeat(12).length && prior.textWidth>prior.textareaWidth && prior.textareaScrollHeight>prior.textareaClientHeight,'long synthetic aim wrapping not observed');
  await input(session,base,keys('\uE004'));
  const after=state(await read(session,base,REFLOW),base); sameRenderer(keyboardState,after);
  if(!after || !finite(after.width,after.height,after.visualWidth,after.visualHeight,after.clientWidth,after.scrollWidth,after.scrollY,prior.scrollY)) blocked('reflow or scroll dimensions unavailable');
  check((mode==='600x480' ? after.width===600 && after.height===480 : after.width<600 && after.width<baseline.width) && after.scrollWidth<=after.clientWidth && after.focus==='save' && after.focusVisible && after.outlineStyle!=='none' && after.outlineWidth>=2 && after.scrollY>prior.scrollY,'reflow, keyboard focus or vertical scroll not established');
  const image=await capture(session,base,after);
  const final=state(await read(session,base,REFLOW),base); sameRenderer(after,final);
  check(final?.focus==='save' && final.focusVisible && final.scrollY===after.scrollY && ['x','y','width','height'].every(k=>finite(final.focusRect?.[k],after.focusRect?.[k]) && Math.abs(final.focusRect[k]-after.focusRect[k])<.05),'focus or scroll changed during capture');
  let focusPixels; try { focusPixels=paintedFocus(image,{width:after.width,height:after.height},after.focusRect,after.outlineColor); }
  catch(e) { if(e.message==='Focus outline is clipped' || e.message==='Focus color not visible in capture') fail(e.message); blocked('painted focus capture unavailable'); }
  return {kind:mode==='600x480'?'effective-600x480':'css-viewport-equivalent',source:viewport.source,method:viewport.method,nativeClient:{width:viewport.clientWidth,height:viewport.clientHeight},...(viewport.devicePixelRatio===undefined?{}:{devicePixelRatio:viewport.devicePixelRatio}),baseline:{width:baseline.width,height:baseline.height,visualWidth:baseline.visualWidth,visualHeight:baseline.visualHeight},width:after.width,height:after.height,visualWidth:after.visualWidth,visualHeight:after.visualHeight,clientWidth:after.clientWidth,scrollWidth:after.scrollWidth,scrollBefore:prior.scrollY,scrollAfter:after.scrollY,focusPixels:focusPixels.count,captureSha256:createHash('sha256').update(image).digest('hex')};
}

export async function runA6({startSession,record}) {
  if(typeof startSession!=='function' || typeof record!=='function') throw new TypeError('A6 requires startSession and record');
  const seenSessions=new Set(); let expectedArtifact, ownershipUnconfirmed=false;
  for(const [scenario,startupMotion,run] of [
    ['a6-early','system',early], ['a6-reduced-startup','reduce',startup], ['a6-inflight','system',dynamic], ['a6-600x480','system',(s,b)=>reflow(s,b,'600x480')], ['a6-narrow','system',(s,b)=>reflow(s,b,'narrow')]
  ]) {
    if(ownershipUnconfirmed) {
      await record({scenario,status:'blocked',reason:'withheld: previous session ownership unconfirmed',cleanup:'withheld'});
      continue;
    }
    let session, artifactSha256, attachments, startState='unknown', result={scenario,status:'blocked',reason:'session unavailable'};
    try {
      try { session=await startSession({scenario,startupMotion}); }
      catch(e) {
        let receipt; try { receipt=e?.ownedLaunchState; } catch { /* Unknown ownership remains a hold. */ }
        if(receipt==='not-launched' || receipt==='closed') startState=receipt;
        let code; try { code=e?.code; } catch { /* Do not expose arbitrary error content. */ }
        blocked(`session start: ${typeof code==='string' && /^[A-Z0-9_]{1,64}$/.test(code)?code:'UNAVAILABLE'}`);
      }
      if(!session || typeof session.bind!=='function') blocked('shared session unavailable');
      const base={...await shared('initial binding',()=>session.bind())}; if(!validBinding(base)) blocked('initial foreground/session binding unavailable');
      artifactSha256=base.appSha256.toLowerCase();
      if(expectedArtifact && artifactSha256!==expectedArtifact) fail('artifact changed between A6 rows');
      expectedArtifact=artifactSha256;
      if(seenSessions.has(base.sessionId)) fail('session reused between A6 rows');
      seenSessions.add(base.sessionId);
      const {artworkFrames,...evidence}=await run(session,base);
      if(artworkFrames) attachments={artworkFrames};
      result={scenario,status:'pass',artifactSha256:base.appSha256.toLowerCase(),nativeBindingVerified:true,evidence};
    } catch(e) {
      result={scenario,status:e instanceof A6Issue?e.kind:'blocked',reason:e instanceof A6Issue?e.message:'shared capability or observation unavailable',...(artifactSha256?{artifactSha256}:{})};
    } finally {
      if(session) {
        try {
          const receipt=await session.close();
          if(!receipt || receipt.rootExited!==true || receipt.ownedProcessesZero!==true) throw Error('unconfirmed');
          result.cleanup='closed';
        } catch { ownershipUnconfirmed=true; result.cleanup='unconfirmed'; if(result.status==='pass') { result.status='blocked'; result.reason='owned teardown unconfirmed'; delete result.evidence; } }
      } else if(startState==='not-launched') result.cleanup='not-opened';
      else if(startState==='closed') result.cleanup='closed-during-start';
      else { ownershipUnconfirmed=true; result.cleanup='unconfirmed'; }
    }
    if(result.status==='pass' && attachments) {
      let receipt; try { receipt=await record(result,attachments); } catch { /* Missing custody is not a visual pass. */ }
      if(receipt?.artworkFramesRetained!==true) {
        delete result.evidence; result.status='blocked';result.reason='derived artwork evidence custody unavailable';
        await record(result);
      }
    } else await record(result);
  }
}
