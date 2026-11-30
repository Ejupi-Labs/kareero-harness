import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { isAbsolute } from 'node:path';
import { compareArt, compareStatic, crc32, decodePng, deriveArtwork, paintedFocus } from './pixels.mjs';
import { buildReference, matchIntermediate } from './reference.mjs';
import { verifyAlignment } from './alignment.mjs';

const LIMIT = 4500;
const MOTION_SOURCES=['os','gtk','gtk-setting','gtk-xsettings','webview-emulation'];
class A6Issue extends Error { constructor(kind, message, diagnostic) { super(message); this.kind=kind; this.diagnostic=diagnostic; } }
const fail = (reason) => { throw new A6Issue('fail',reason); };
const blocked = (reason,diagnostic) => { throw new A6Issue('blocked',reason,diagnostic); };
const check = (condition, reason) => { if (!condition) fail(reason); };
const finite = (...values) => values.every(Number.isFinite);
function x11Diagnostic(error) {
  try {
    const x=error?.x11Diagnostic;
    if(!x || !['foreground-before','geometry','proof-before','capture','proof-after','proof-changed','foreground-after'].includes(x.stage) || !['UNAVAILABLE','OWNERSHIP','GEOMETRY','STACKING','CONTENT_CHILD'].includes(x.phase)) return;
    if(x.topology===null) return {stage:x.stage,phase:x.phase,topology:null};
    const t=x.topology,keys=['inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown'];
    if(!t || keys.some(k=>!Number.isSafeInteger(t[k]) || t[k]<0 || t[k]>256) || typeof t.complete!=='boolean' || t.intersecting>t.inspected || t.full+t.partial!==t.intersecting || t.sameClient+t.otherClient+t.ownershipUnknown>t.full) return;
    return {stage:x.stage,phase:x.phase,topology:{...Object.fromEntries(keys.map(k=>[k,t[k]])),complete:t.complete}};
  } catch { return; }
}
function ownerTiming(value) {
  try {
    const mandatory=['bindTotalMs','bindMaxMs','captureMs','inputMs'],optional=['startSessionMs','sessionRequestMs','initialAuditMs'];
    if(!value || !Number.isSafeInteger(value.bindCount) || value.bindCount<0 || value.bindCount>1000 || mandatory.some(k=>!Number.isFinite(value[k]) || value[k]<0 || value[k]>120000) || value.bindMaxMs>value.bindTotalMs) return;
    const result={bindCount:value.bindCount,...Object.fromEntries(mandatory.map(k=>[k,value[k]]))};
    for(const k of optional) if(Number.isFinite(value[k]) && value[k]>=0 && value[k]<=120000) result[k]=value[k];
    return result;
  } catch { return; }
}
function keepPartial(result) {
  const {timing,checkpoints,ownerTiming}=result.evidence??{};
  const safe={...(timing?{timing}:{}),...(checkpoints?{checkpoints}:{}),...(ownerTiming?{ownerTiming}:{})};
  if(Object.keys(safe).length)result.evidence=safe;else delete result.evidence;
}
const sameIdentity = (a,b) => a.appSha256.toLowerCase()===b.appSha256.toLowerCase() && ['sessionId','appPid','windowId','displayId','targetId','profileId','origin','documentUrl'].every(k => a[k]===b[k]);
async function shared(stage,fn) {
  try { return await fn(); }
  catch(e) { if(e instanceof A6Issue) throw e; let code;try {code=e?.code;}catch{} blocked(`${stage}: ${typeof code==='string' && /^[A-Z0-9_]{1,64}$/.test(code)?code:'UNAVAILABLE'}`,x11Diagnostic(e)); }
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
const timedOptions=Object.freeze({guard:'timed'});
async function boundCall(base,stage,fn) {
  const timed=base.useTimed===true;if(timed)base.timedAttempted=true;
  try {const result=await shared(stage,fn);pair(base,result?.bindingBefore,result?.bindingAfter);return result;}
  catch(e) {if(timed)base.timedInvalid=true;throw e;}
}
async function auditTimed(session,base) {
  if(!base?.timedAttempted || base.auditAttempted)return;
  base.auditAttempted=true;base.useTimed=false;
  const actual=await shared('post-timed audit',()=>session.bind());pair(base,actual,actual);
  if(base.timedInvalid)blocked('timed evidence invalid');
}
async function read(session,base,script,args=[]) {
  if(typeof session.observeRendererBound!=='function') blocked('bound renderer observation unavailable');
  const result=await boundCall(base,'renderer observation',()=>base.useTimed?session.observeRendererBound(script,args,timedOptions):session.observeRendererBound(script,args));
  return result.value;
}
async function capture(session,base,s) {
  const result=await boundCall(base,'composited capture',()=>base.useTimed?session.capture(timedOptions):session.capture());
  if (!Buffer.isBuffer(result.png)) blocked('composited PNG capture unavailable');
  const g=result.geometry;
  if(!['owned-content-child','owned-client-composited'].includes(g?.surfaceKind)) blocked('capture surface kind unavailable');
  if(!g || !finite(g.cssWidth,g.cssHeight,g.pixelWidth,g.pixelHeight) || g.cssWidth!==s.width || g.cssHeight!==s.height || (g.cssX??0)!==0 || (g.cssY??0)!==0) blocked('full viewport capture-to-CSS mapping unavailable');
  const p=result.png;
  if(p.length<33 || p.subarray(0,8).toString('hex')!=='89504e470d0a1a0a' || p.readUInt32BE(8)!==13 || p.toString('ascii',12,16)!=='IHDR' || crc32(p.subarray(12,29))!==p.readUInt32BE(29)) blocked('composited PNG format unavailable');
  if(p.readUInt32BE(16)!==g.pixelWidth || p.readUInt32BE(20)!==g.pixelHeight || !finite(s.dpr) || s.dpr<=0 || Math.abs(g.pixelWidth-s.width*s.dpr)>1 || Math.abs(g.pixelHeight-s.height*s.dpr)>1) blocked('capture pixel geometry mismatch');
  return {png:result.png,surfaceKind:g.surfaceKind};
}
async function input(session,base,actions) {
  await boundCall(base,'trusted input',()=>base.useTimed?session.input(actions,timedOptions):session.input(actions));
}
function qualifyCapture(shot,before,after) {
  try { verifyAlignment(shot,before,after); }
  catch { blocked('client composition alignment unavailable'); }
}

// Inserted into existing observations; reads only, and never publishes these values.
const LANDMARKS = `
const rgba=s=>{const m=/^rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?\\s*\\)$/.exec(s);return m&&(!m[4]||Number(m[4])===1)?m.slice(1,4).map(Number):null};
const safe=e=>{for(let n=e;n;n=n.parentElement){const s=getComputedStyle(n);if(s.display==='none'||s.visibility!=='visible'||Number(s.opacity)!==1||s.filter!=='none'||s.transform!=='none'||s.mixBlendMode!=='normal'||s.backgroundImage!=='none')return false}return true};
const background=e=>{for(let n=e;n;n=n.parentElement){if(!safe(n))return null;const c=getComputedStyle(n).backgroundColor;if(c==='rgba(0, 0, 0, 0)'||c==='transparent')continue;return rgba(c)}return null};
const landmark=(role,selector)=>{const e=document.querySelector(selector);if(!e||!safe(e))return null;const r=e.getBoundingClientRect(),style=getComputedStyle(e),box={x:r.x,y:r.y,width:r.width,height:r.height},fill=rgba(style.backgroundColor);
 const outset=style.outlineStyle==='none'?0:Math.max(0,parseFloat(style.outlineWidth)+parseFloat(style.outlineOffset));
 if(!fill||style.boxShadow!=='none'||!Number.isFinite(outset)||outset>64||!Number.isFinite(devicePixelRatio)||devicePixelRatio<=0||r.width<24||r.height<24||r.x<11||r.y<11||r.right+11>innerWidth||r.bottom+11>innerHeight)return null;
 const distance=Math.max(8,outset+2+2/devicePixelRatio),sides=[false,false,false,false];let canvas=null;
 for(let side=0;side<4;side++){let sideColor=null,ok=true;for(const t of [.3,.7]){
  const points=[[r.x+4,r.y+r.height*t,r.x-distance,r.y+r.height*t],[r.right-4,r.y+r.height*t,r.right+distance,r.y+r.height*t],[r.x+r.width*t,r.y+4,r.x+r.width*t,r.y-distance],[r.x+r.width*t,r.bottom-4,r.x+r.width*t,r.bottom+distance]][side],inside=document.elementFromPoint(points[0],points[1]),outside=document.elementFromPoint(points[2],points[3]);
  if(!inside||!(inside===e||e.contains(inside))||!outside||outside===e||e.contains(outside)){ok=false;break}const c=background(outside);if(!c||sideColor&&c.some((v,i)=>v!==sideColor[i])){ok=false;break}sideColor=c;
 }if(ok&&sideColor&&(!canvas||sideColor.every((v,i)=>v===canvas[i]))){canvas=sideColor;sides[side]=true}}
 if(!canvas||!(sides[0]||sides[1])||!(sides[2]||sides[3]))return null;
 return {role,box,fill,canvas,visible:true,outset,sides}};
const route=document.querySelector('.app-shell')?.dataset.route;
const separated=(a,b)=>{if(!a||!b)return false;const x=a.box,y=b.box;return x.x+x.width+6<=y.x||y.x+y.width+6<=x.x||x.y+x.height+6<=y.y||y.y+y.height+6<=x.y};
const editorAnchors=()=>{const save=landmark('save','[data-focus="save"]'),aim=landmark('aim','#goal-aim');if(separated(save,aim))return [save,aim];const back=landmark('back-editor','[data-focus="back-editor"]');return [save,separated(save,back)?back:null]};
const anchors=route==='today'?[landmark('create','[data-action="create"]'),landmark('nav-today','[data-action="today"]')]:route==='editor'?editorAnchors():null;
`;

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
${LANDMARKS}
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),navStart:nav?.startTime??null,resourceStart:resources.at(-1)?.startTime??null,
 width:innerWidth,height:innerHeight,dpr:devicePixelRatio,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 reduced:matchMedia('(prefers-reduced-motion: reduce)').matches,constrained:matchMedia('(max-width: 900px), (max-height: 600px)').matches,
 route,anchors,focus:document.activeElement?.dataset.focus??null,
 animated:!!img,animationVisible:visible(img),animationSrc:img?.currentSrc??null,animationRect:ir,staticVisible:visible(stat),staticSrc:stat?.currentSrc??null,staticRect:sr,
 point,actionHit:!!hit&&(hit===action||action.contains(hit)),editor:!!document.querySelector('#goal-form'),witness:window.__kareeroA6Witness??[]};`;

const WITNESS = `/* A6_WITNESS */
window.__kareeroA6Witness=[];
for(const type of ['pointerdown','click','keydown']) window.addEventListener(type,e=>window.__kareeroA6Witness.push({type,trusted:e.isTrusted,eventTime:e.timeStamp,listenerTime:performance.now(),timeOrigin:performance.timeOrigin,action:e.target?.closest?.('[data-action]')?.dataset.action??null}),{capture:true,once:true});
return {timeOrigin:performance.timeOrigin,now:performance.now()};`;

const REFLOW = `/* A6_REFLOW */
const area=document.querySelector('#goal-aim'), button=document.querySelector('[data-focus="save"]'), focus=document.activeElement;
const rect=e=>{if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height}};
const cs=area&&getComputedStyle(area), bs=button&&getComputedStyle(button),canvas=document.createElement('canvas'),ctx=canvas.getContext('2d');
if(ctx&&cs)ctx.font=cs.font;
${LANDMARKS}
const rgb=rgba(bs?.outlineColor??'');
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),route,anchors,width:innerWidth,height:innerHeight,dpr:devicePixelRatio,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 clientWidth:document.documentElement.clientWidth,scrollWidth:document.documentElement.scrollWidth,scrollY,focus:focus?.dataset.focus??null,
 saveFocused:!!button&&focus===button,focusVisible:!!button&&focus===button&&button.matches(':focus-visible'),outlineStyle:bs?.outlineStyle??null,outlineWidth:parseFloat(bs?.outlineWidth??'0'),outlineOffset:parseFloat(bs?.outlineOffset??'0'),outlineColor:rgb,focusRect:rect(button),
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
  check(a.width===b.width && a.height===b.height && a.dpr===b.dpr && a.animationSrc===b.animationSrc && b.animated && b.animationVisible,'viewport or animation changed or became invisible');
  for(const k of ['x','y','width','height']) check(finite(a.animationRect?.[k],b.animationRect?.[k]) && Math.abs(a.animationRect[k]-b.animationRect[k])<.05,'artwork geometry changed');
}
function pointer(x,y) { return [{type:'pointer',id:'a6-pointer',parameters:{pointerType:'mouse'},actions:[{type:'pointerMove',duration:0,origin:'viewport',x,y},{type:'pointerDown',button:0},{type:'pointerUp',button:0}]}]; }
function keys(text) { return [{type:'key',id:'a6-keyboard',actions:Array.from(text).flatMap(value=>[{type:'keyDown',value},{type:'keyUp',value}])}]; }
async function typeText(session,base,text) {
  const characters=Array.from(text);
  for(let i=0;i<characters.length;i+=32) await input(session,base,keys(characters.slice(i,i+32).join('')));
}

function noteTime(timing,phase,key,now,start) {
  const value=now-start;
  if(!finite(value) || value<0 || value>120000) blocked('renderer elapsed timing unavailable');
  timing.phase=phase;if(key)timing[key]=value;
}
function startTiming(timing,initial) {
  const start=clockStart(initial);timing.source=Number.isFinite(initial.resourceStart)?'resource-start':'navigation-start';
  timing.capturesCompleted=0;noteTime(timing,'initial','initialElapsedMs',initial.now,start);return start;
}
async function capturedFrame(session,base,previous,start,timing,index) {
  timing.sampleIndex=index;delete timing.sampleBeforeElapsedMs;delete timing.sampleAfterElapsedMs;timing.phase='sample-before';
  const before=state(await read(session,base,STATE),base);artStable(previous,before);
  noteTime(timing,'sample-before','sampleBeforeElapsedMs',before.now,start);
  check(before.now-start<LIMIT,'entrance ended before a frame');
  timing.phase='sample-capture';
  const shot=await capture(session,base,before);
  timing.sampleIndex=index;timing.capturesCompleted=index+1;
  const after=state(await read(session,base,STATE),base);artStable(before,after);
  noteTime(timing,'sample-after','sampleAfterElapsedMs',after.now,start);
  check(after.now-start<LIMIT,'entrance ended during capture');
  return {...shot,before,after,frame:{before:before.now,after:after.now,timeOrigin:before.timeOrigin,source:'approved-animated-artwork',geometry:{...before.animationRect},viewport:{width:before.width,height:before.height}}};
}
function referenceProof(sample,initial,ref) {
  try {
    qualifyCapture(sample,sample.before,sample.after);
    const reference=matchIntermediate(sample.png,{width:initial.width,height:initial.height},initial.animationRect,ref);
    const proof=deriveArtwork(sample.png,{width:initial.width,height:initial.height},initial.animationRect);
    const parentSha256=createHash('sha256').update(sample.png).digest('hex');
    const artworkFrames=[{png:proof.png,sha256:createHash('sha256').update(proof.png).digest('hex'),parentSha256,frameIndex:0}];
    return {kind:'asset-matched-intermediate',frames:[{...sample.frame,sha256:parentSha256}],reference,artworkFrames};
  } catch(e) { if(e instanceof A6Issue) throw e; blocked('asset-matched intermediate unavailable or ambiguous'); }
}

async function motionEvidence(session,base,initial,timing) {
  wide(initial); const start=clockStart(initial);
  timing.sampleIndex=0;
  check(initial.now-start<LIMIT,'entrance timing window already missed');
  let weakProof=false;
  function withinWindow(now,reason) {
    if(now-start>=LIMIT) { if(weakProof) blocked('derived artwork proof did not qualify before the deadline'); fail(reason); }
  }
  async function sample(previous) {
    timing.sampleIndex=timing.capturesCompleted;delete timing.sampleBeforeElapsedMs;delete timing.sampleAfterElapsedMs;timing.phase='sample-before';
    const before=state(await read(session,base,STATE),base); artStable(previous,before);
    noteTime(timing,'sample-before','sampleBeforeElapsedMs',before.now,start);
    withinWindow(before.now,'entrance ended before a frame');
    timing.phase='sample-capture';
    const shot=await capture(session,base,before);
    timing.capturesCompleted++;
    const after=state(await read(session,base,STATE),base); artStable(before,after);
    noteTime(timing,'sample-after','sampleAfterElapsedMs',after.now,start);
    withinWindow(after.now,'entrance ended during capture');
    return {...shot,before,after,frame:{before:before.now,after:after.now,timeOrigin:before.timeOrigin,sha256:createHash('sha256').update(shot.png).digest('hex'),source:'approved-animated-artwork',geometry:{...before.animationRect},viewport:{width:before.width,height:before.height}}};
  }
  let first=await sample(initial);
  for(let i=0;i<8;i++) {
    const second=await sample(first.after);
    try {
      qualifyCapture(first,first.before,first.after);qualifyCapture(second,second.before,second.after);
      const pixels=compareArt(first.png,second.png,{width:initial.width,height:initial.height},initial.animationRect);
      const parents=[first,second];
      const artworkFrames=parents.map((frame,frameIndex)=>{
        const proof=deriveArtwork(frame.png,{width:initial.width,height:initial.height},initial.animationRect);
        return {png:proof.png,sha256:createHash('sha256').update(proof.png).digest('hex'),parentSha256:frame.frame.sha256,frameIndex};
      });
      const proofA=decodePng(artworkFrames[0].png),proofB=decodePng(artworkFrames[1].png);
      let proofChanges=0;for(let i=0;i<proofA.pixels.length;i+=3) if(proofA.pixels[i]!==proofB.pixels[i] || proofA.pixels[i+1]!==proofB.pixels[i+1] || proofA.pixels[i+2]!==proofB.pixels[i+2]) proofChanges++;
      if(proofChanges<32) { weakProof=true;first=second;continue; }
      return {kind:'distinct-pair',start,after:second.after,pixels,source:Number.isFinite(initial.resourceStart)?'resource-start':'navigation-start',frames:[first.frame,second.frame],artworkFrames};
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

async function early(session,base,ref,timing,checkpoints) {
  const initial=state(await read(session,base,STATE),base); wide(initial);
  const start=startTiming(timing,initial);
  const installed=await read(session,base,WITNESS);
  if(!installed || !finite(installed.now,installed.timeOrigin)) blocked('trusted-event witness unavailable');
  check(installed.timeOrigin===initial.timeOrigin && installed.now>=initial.now,'witness not on initial navigation');
  noteTime(timing,'witness','witnessElapsedMs',installed.now,start);
  const motion=ref?await capturedFrame(session,base,initial,start,timing,0):await motionEvidence(session,base,initial,timing);
  const before=ref?motion.after:state(await read(session,base,STATE),base); artStable(motion.after,before);
  noteTime(timing,'pre-input','beforeInputElapsedMs',before.now,start);
  check(before.actionHit && before.point && before.now-start<LIMIT,'Create unavailable before entrance ended');
  timing.phase='trusted-input';
  await input(session,base,pointer(before.point.x,before.point.y));
  const after=state(await read(session,base,STATE),base); sameRenderer(before,after);
  const down=after.witness.find(e=>e.type==='pointerdown'&&e.action==='create'&&e.trusted===true);
  const click=after.witness.find(e=>e.type==='click'&&e.action==='create'&&e.trusted===true);
  check(!!down && !!click && down.timeOrigin===initial.timeOrigin && click.timeOrigin===initial.timeOrigin,'trusted Create events missing');
  noteTime(timing,'post-input','afterInputElapsedMs',after.now,start);
  check(finite(down.eventTime,down.listenerTime,click.eventTime,click.listenerTime) && down.eventTime>=before.now && click.eventTime>=down.eventTime && down.listenerTime>=down.eventTime && click.listenerTime>=click.eventTime && click.listenerTime>=down.listenerTime && after.now>=click.listenerTime && down.eventTime-start<LIMIT && click.eventTime-start<LIMIT && click.listenerTime-start<LIMIT,'trusted input timing not proven');
  checkpoints.trustedCreateWithinLimit=true;
  check(after.route==='editor' && after.editor && after.focus==='title' && !after.animated,'Create, title focus or dismissal not established');
  checkpoints.editorTitleFocus=true;await auditTimed(session,base);timing.phase='compare';
  const proof=ref?referenceProof(motion,initial,ref):{kind:motion.kind,frames:motion.frames,artworkFrames:motion.artworkFrames,...motion.pixels};
  const {artworkFrames,...composite}=proof;
  composite.start=start;
  return {clock:{source:timing.source,start,witnessInstalled:installed.now,beforeInput:before.now,pointerEvent:down.eventTime,pointerListener:down.listenerTime,clickEvent:click.eventTime,clickListener:click.listenerTime,afterInput:after.now,timeOrigin:initial.timeOrigin},elapsedMs:click.listenerTime-start,composite,viewport:{width:initial.width,height:initial.height},artworkFrames};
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
  const shot=await capture(session,base,s);
  const after=state(await read(session,base,STATE),base); sameRenderer(s,after); staticState(after);
  qualifyCapture(shot,s,after);const png=shot.png;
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
async function dynamic(session,base,ref,timing) {
  const initial=state(await read(session,base,STATE),base);
  wide(initial); const start=startTiming(timing,initial);
  const motion=ref?await capturedFrame(session,base,initial,start,timing,0):await motionEvidence(session,base,initial,timing);
  const before=ref?motion.after:state(await read(session,base,STATE),base); artStable(motion.after,before);
  noteTime(timing,'pre-input','beforeInputElapsedMs',before.now,start);
  check(before.now-start<LIMIT,'media change unavailable before entrance ended'); timing.phase='trusted-input';
  if(typeof session.setMediaBound!=='function') blocked('bound media emulation unavailable');
  const media=await boundCall(base,'reduce media',()=>session.setMediaBound('prefers-reduced-motion','reduce',timedOptions));
  const result=media?.value;
  if(!result || !MOTION_SOURCES.includes(result.source)) blocked('media change provenance unavailable');
  const reduced=await observePreference(session,base,before,true,start+LIMIT);
  noteTime(timing,'post-input','afterInputElapsedMs',reduced.now,start);await auditTimed(session,base);timing.phase='compare';
  const proof=ref?referenceProof(motion,initial,ref):{kind:motion.kind,frames:motion.frames,artworkFrames:motion.artworkFrames,...motion.pixels};
  const {artworkFrames,...motionComposite}=proof;
  Object.assign(motionComposite,{start,preferenceObservedAt:reduced.now,preferenceTimeOrigin:reduced.timeOrigin});
  staticState(reduced); check(reduced.actionHit,'Create unavailable after reducing motion'); const staticProof=await staticCapture(session,base,reduced);
  const beforeRestore=state(await read(session,base,STATE),base);sameRenderer(reduced,beforeRestore);staticState(beforeRestore);
  const restoreBefore=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreBefore);
  const restore=await shared('restore media',()=>session.setMedia('prefers-reduced-motion','no-preference'));
  const restoreAfter=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreAfter);
  if(!restore || !MOTION_SOURCES.includes(restore.source)) blocked('media restoration provenance unavailable');
  const restored=await observePreference(session,base,beforeRestore,false,beforeRestore.now+1500);
  check(!restored.reduced && !restored.animated && restored.staticVisible && restored.actionHit,'animation restarted or action became unavailable');
  return {preferenceSource:result.source,elapsedMs:reduced.now-start,motionComposite,staticComposite:staticProof,artworkFrames};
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

async function reflow(session,base,mode,checkpoints) {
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
  if(Number.isInteger(first.width)&&Number.isInteger(first.height)&&first.width>0&&first.height>0&&first.width<=4096&&first.height<=4096) checkpoints.effectiveViewport={width:first.width,height:first.height};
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
  checkpoints.trustedKeyboard=true;
  check(prior.route==='editor' && prior.focus==='aim' && prior.titleLength==='Research operations'.length && prior.aimLength==='Synthetic project evidence '.repeat(12).length && prior.textWidth>prior.textareaWidth && prior.textareaScrollHeight>prior.textareaClientHeight,'long synthetic aim wrapping not observed');
  checkpoints.wrapping=true;
  await input(session,base,keys('\uE004'));
  const after=state(await read(session,base,REFLOW),base); sameRenderer(keyboardState,after);
  if(!after || !finite(after.width,after.height,after.visualWidth,after.visualHeight,after.clientWidth,after.scrollWidth,after.scrollY,prior.scrollY)) blocked('reflow or scroll dimensions unavailable');
  check((mode==='600x480' ? after.width===600 && after.height===480 : after.width<600 && after.width<baseline.width) && after.scrollWidth<=after.clientWidth && after.focus==='save' && after.saveFocused===true && after.focusVisible && after.outlineStyle==='solid' && finite(after.outlineWidth,after.outlineOffset) && after.outlineWidth>=2 && after.outlineOffset>0 && Array.isArray(after.outlineColor) && after.outlineColor.length===3 && after.outlineColor.every(v=>Number.isInteger(v)&&v>=0&&v<=255) && after.scrollY>prior.scrollY,'reflow, keyboard focus or vertical scroll not established');
  Object.assign(checkpoints,{verticalScroll:true,noHorizontalScroll:true,domFocus:true});
  const shot=await capture(session,base,after);
  const final=state(await read(session,base,REFLOW),base); sameRenderer(after,final);
  check(final?.focus==='save' && final.saveFocused===true && final.focusVisible && final.scrollY===after.scrollY && final.width===after.width && final.height===after.height && final.dpr===after.dpr && final.outlineStyle===after.outlineStyle && finite(final.outlineWidth,final.outlineOffset) && Math.abs(final.outlineWidth-after.outlineWidth)<.05 && Math.abs(final.outlineOffset-after.outlineOffset)<.05 && Array.isArray(final.outlineColor) && final.outlineColor.length===3 && final.outlineColor.every((v,i)=>v===after.outlineColor[i]) && ['x','y','width','height'].every(k=>finite(final.focusRect?.[k],after.focusRect?.[k]) && Math.abs(final.focusRect[k]-after.focusRect[k])<.05),'focus or scroll changed during capture');
  qualifyCapture(shot,after,final);const image=shot.png;
  let focusPixels; try { focusPixels=paintedFocus(image,{width:after.width,height:after.height},after.focusRect,{style:after.outlineStyle,width:after.outlineWidth,offset:after.outlineOffset,color:after.outlineColor}); }
  catch(e) { if(e.message==='Focus outline is clipped' || e.message==='Focus color not visible in capture') fail(e.message); blocked('painted focus capture unavailable'); }
  return {kind:mode==='600x480'?'effective-600x480':'css-viewport-equivalent',source:viewport.source,method:viewport.method,nativeClient:{width:viewport.clientWidth,height:viewport.clientHeight},...(viewport.devicePixelRatio===undefined?{}:{devicePixelRatio:viewport.devicePixelRatio}),baseline:{width:baseline.width,height:baseline.height,visualWidth:baseline.visualWidth,visualHeight:baseline.visualHeight},width:after.width,height:after.height,visualWidth:after.visualWidth,visualHeight:after.visualHeight,clientWidth:after.clientWidth,scrollWidth:after.scrollWidth,scrollBefore:prior.scrollY,scrollAfter:after.scrollY,focusPixels:focusPixels.count,captureSha256:createHash('sha256').update(image).digest('hex')};
}

export async function runA6({startSession,record}) {
  if(typeof startSession!=='function' || typeof record!=='function') throw new TypeError('A6 requires startSession and record');
  let reference=null;
  const animatedPath=process.env.KAR13_A6_ANIMATED_ART, staticPath=process.env.KAR13_A6_STATIC_ART;
  if(animatedPath!==undefined && isAbsolute(animatedPath) && (staticPath===undefined || isAbsolute(staticPath))) {
    try { reference=buildReference(await readFile(animatedPath),await readFile(staticPath===undefined?new URL('../../../src/assets/vortex-static.png',import.meta.url):staticPath)); } catch { /* The independent two-frame route remains available. */ }
  }
  const seenSessions=new Set(); let expectedArtifact, ownershipUnconfirmed=false;
  for(const [scenario,startupMotion,run] of [
    ['a6-early','system',early], ['a6-reduced-startup','reduce',startup], ['a6-inflight','system',dynamic], ['a6-600x480','system',(s,b,_r,_t,c)=>reflow(s,b,'600x480',c)], ['a6-narrow','system',(s,b,_r,_t,c)=>reflow(s,b,'narrow',c)]
  ]) {
    if(ownershipUnconfirmed) {
      await record({scenario,status:'blocked',reason:'withheld: previous session ownership unconfirmed',cleanup:'withheld'});
      continue;
    }
    let session,base, artifactSha256, attachments, startState='unknown', result={scenario,status:'blocked',reason:'session unavailable'};
    const timing={},checkpoints={};
    try {
      try { session=await startSession({scenario,startupMotion}); }
      catch(e) {
        let receipt; try { receipt=e?.ownedLaunchState; } catch { /* Unknown ownership remains a hold. */ }
        if(receipt==='not-launched' || receipt==='closed') startState=receipt;
        let code; try { code=e?.code; } catch { /* Do not expose arbitrary error content. */ }
        blocked(`session start: ${typeof code==='string' && /^[A-Z0-9_]{1,64}$/.test(code)?code:'UNAVAILABLE'}`,x11Diagnostic(e));
      }
      if(!session || typeof session.bind!=='function') blocked('shared session unavailable');
      base={...await shared('initial binding',()=>session.bind())}; if(!validBinding(base)) blocked('initial foreground/session binding unavailable');
      base.useTimed=scenario==='a6-early'||scenario==='a6-inflight';
      artifactSha256=base.appSha256.toLowerCase();
      if(expectedArtifact && artifactSha256!==expectedArtifact) fail('artifact changed between A6 rows');
      expectedArtifact=artifactSha256;
      if(seenSessions.has(base.sessionId)) fail('session reused between A6 rows');
      seenSessions.add(base.sessionId);
      const {artworkFrames,...evidence}=await run(session,base,reference,timing,checkpoints);
      if(Object.keys(timing).length) evidence.timing={...timing};
      if(Object.keys(checkpoints).length) evidence.checkpoints={...checkpoints};
      if(artworkFrames) attachments={artworkFrames};
      result={scenario,status:'pass',artifactSha256:base.appSha256.toLowerCase(),nativeBindingVerified:true,evidence};
    } catch(e) {
      const diagnostic=e instanceof A6Issue?e.diagnostic:x11Diagnostic(e);
      const partial={...(Object.keys(timing).length?{timing:{...timing}}:{}),...(Object.keys(checkpoints).length?{checkpoints:{...checkpoints}}:{}),...(diagnostic?{x11Diagnostic:diagnostic}:{})};
      result={scenario,status:e instanceof A6Issue?e.kind:'blocked',reason:e instanceof A6Issue?e.message:'shared capability or observation unavailable',...(artifactSha256?{artifactSha256}:{}),...(Object.keys(partial).length?{evidence:partial}:{})};
    } finally {
      if(session) {
        if(base?.timedAttempted&&!base.auditAttempted) {try{await auditTimed(session,base);}catch{/* Preserve the original outcome; closure still runs. */}}
        try {
          const receipt=await session.close();
          if(!receipt || receipt.rootExited!==true || receipt.ownedProcessesZero!==true) throw Error('unconfirmed');
          result.cleanup='closed';
          let timedEvidence;try {timedEvidence=receipt.timedEvidence;}catch{/* A missing receipt is not valid timed evidence. */}
          if(result.status==='pass' && base?.timedAttempted && timedEvidence!=='VALID') {
            result.status='blocked';result.reason='timed close evidence unavailable';delete result.nativeBindingVerified;attachments=undefined;keepPartial(result);
          }
        } catch(e) { ownershipUnconfirmed=true; result.cleanup='unconfirmed'; if(result.status==='pass') { result.status='blocked'; result.reason='owned teardown unconfirmed'; delete result.evidence; } const diagnostic=x11Diagnostic(e);if(diagnostic && !result.evidence?.x11Diagnostic) (result.evidence??={}).x11Diagnostic=diagnostic; }
        try { if(typeof session.timing==='function') {const observed=ownerTiming(await session.timing());if(observed)(result.evidence??={}).ownerTiming=observed;} } catch { /* Optional diagnostics never alter the outcome or teardown. */ }
      } else if(startState==='not-launched') result.cleanup='not-opened';
      else if(startState==='closed') result.cleanup='closed-during-start';
      else { ownershipUnconfirmed=true; result.cleanup='unconfirmed'; }
    }
    if(result.status==='pass' && attachments) {
      let receipt; try { receipt=await record(result,attachments); } catch { /* Missing custody is not a visual pass. */ }
      if(receipt?.artworkFramesRetained!==true) {
        keepPartial(result);
        result.status='blocked';result.reason='derived artwork evidence custody unavailable';
        await record(result);
      }
    } else await record(result);
  }
}
