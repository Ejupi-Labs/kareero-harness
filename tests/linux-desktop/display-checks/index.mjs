import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { isAbsolute } from 'node:path';
import { compareArt, compareStatic, crc32, decodePng, deriveArtwork, paintedFocus, outlineSurround } from './pixels.mjs';
import { buildReference, matchIntermediate } from './reference.mjs';
import { verifyAlignment, verifyCreateAlignment, verifyControlAlignment } from './alignment.mjs';
import { diagnosticFocus, diagnosticNarrow } from './diagnostic.mjs';
import { LOGO_OBSERVE, extractLogoFrame, compareStartupCandidate } from './logo-review.mjs';
import { ARM_TAB, EDGE_STATE, createEdgeCrop } from './create-review.mjs';

const LIMIT = 4500;
const MOTION_SOURCES=['os','gtk','gtk-setting','gtk-xsettings','webview-emulation'];
class DisplayCheckError extends Error { constructor(kind, message, diagnostic, recoverable=false) { super(message); this.kind=kind; this.diagnostic=diagnostic; this.recoverable=recoverable; } }
const fail = (reason) => { throw new DisplayCheckError('fail',reason); };
const blocked = (reason,diagnostic) => { throw new DisplayCheckError('blocked',reason,diagnostic); };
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
  const {timing,checkpoints,ownerTiming,visualFailures}=result.evidence??{};
  const safe={...(timing?{timing}:{}),...(checkpoints?{checkpoints}:{}),...(ownerTiming?{ownerTiming}:{}),...(visualFailures?{visualFailures}:{})};
  if(Object.keys(safe).length)result.evidence=safe;else delete result.evidence;
}
function withholdScene(result) {
  if(!result.evidence)return;
  delete result.evidence.checkpoints;delete result.evidence.focusPixels;
  if(!Object.keys(result.evidence).length)delete result.evidence;
}
function preCloseObservation(scenario,base,checkpoints) {
  if(!base || base.scopeInvalid || base.timedInvalid || (base.timedAttempted ? base.auditValid!==true : base.ordinaryBound!==true))return;
  const allowed={
    'create-during-entrance':['trustedCreateWithinLimit','editorTitleFocus'],
    'reduced-startup':['startupMotionSetup','startupRendererReduced','staticPaint','trustedKeyboard'],
    'reduce-during-entrance':['effectiveReducedMotion','staticPaint','restoredNoRestart'],
    'minimum-keyboard-layout':['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound'],
    'narrow-keyboard-layout':['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound','textScale']
  }[scenario]??[];
  const typedObjects=['startupMotionSetup','effectiveReducedMotion','effectiveViewport','textScale'];
  const selected={};
  for(const k of allowed)if(checkpoints[k]===true || typedObjects.includes(k) && checkpoints[k] && typeof checkpoints[k]==='object')selected[k]=structuredClone(checkpoints[k]);
  const focusPixels=['minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario) && Number.isSafeInteger(base.partialFocus) && base.partialFocus>0 && base.partialFocus<=16777216 ? base.partialFocus : undefined;
  if(!Object.keys(selected).length && focusPixels===undefined)return;
  return {qualification:'LIVE_BOUND_CLOSE_UNCONFIRMED',checkpoints:selected,...(focusPixels===undefined?{}:{focusPixels})};
}
function visualIssue(stage,kind='blocked',message='visual check unavailable') {const e=new DisplayCheckError(kind,message);e.visualFailure=stage;return e;}
function recordVisual(base,error) {if(error?.visualFailure){base.visualFailures.add(error.visualFailure);return true;}return error?.recoverable===true;}
function queueFocusDiagnostic(base,stage,shot,before,after) {
  if(base.diagnosticCandidates.length<2 && shot?.png && before && after)base.diagnosticCandidates.push({kind:'FOCUS_BANDS',stage,shot,before,after});
}
const sameIdentity = (a,b) => a.appSha256.toLowerCase()===b.appSha256.toLowerCase() && ['sessionId','appPid','windowId','displayId','targetId','profileId','origin','documentUrl'].every(k => a[k]===b[k]);
async function shared(stage,fn) {
  try { return await fn(); }
  catch(e) { if(e instanceof DisplayCheckError) throw e; let code;try {code=e?.code;}catch{} blocked(`${stage}: ${typeof code==='string' && /^[A-Z0-9_]{1,64}$/.test(code)?code:'UNAVAILABLE'}`,x11Diagnostic(e)); }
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
  try {const result=await fn();pair(base,result?.bindingBefore,result?.bindingAfter);return result;}
  catch(e) {
    const x11=x11Diagnostic(e),visibility=e?.code==='X11_VISIBILITY_UNAVAILABLE'&&x11?.stage==='proof-before'&&x11.phase==='CONTENT_CHILD'&&x11.topology?.complete===true;
    const allowed=e?.guardStage==='REQUEST' && (stage==='composited capture' && (['CAPTURE_INVALID','CAPTURE_GEOMETRY_UNAVAILABLE','CAPTURE_SURFACE_UNAVAILABLE'].includes(e?.code)||visibility) || stage==='wheel input' && ['UNSUPPORTED_OPERATION','UNKNOWN_COMMAND'].includes(e?.code));
    if(allowed) {
      try {pair(base,e.bindingBefore,e.bindingAfter);}catch(error){base.scopeInvalid=true;if(timed)base.timedInvalid=true;throw error;}
      const issue=new DisplayCheckError('blocked',`${stage}: ${e.code}`,x11,true);if(visibility)issue.visualFailure='NATIVE_VISIBILITY';throw issue;
    }
    base.scopeInvalid=true;if(timed)base.timedInvalid=true;
    if(e instanceof DisplayCheckError){if(/native foreground binding|native binding changed/.test(e.message))e.visualFailure='OWNER_WINDOW';throw e;}
    const code=typeof e?.code==='string'&&/^[A-Z0-9_]{1,64}$/.test(e.code)?e.code:'UNAVAILABLE';
    const diagnostic=x11Diagnostic(e),issue=new DisplayCheckError('blocked',`${stage}: ${code}`,diagnostic);
    if(stage==='composited capture'&&diagnostic)issue.visualFailure=diagnostic.phase==='OWNERSHIP'?'OWNER_WINDOW':'NATIVE_VISIBILITY';
    throw issue;
  }
}
async function auditTimed(session,base) {
  if(!base?.timedAttempted || base.auditAttempted)return;
  base.auditAttempted=true;base.useTimed=false;
  let actual;try {actual=await shared('post-timed audit',()=>session.bind());pair(base,actual,actual);}catch(e){base.scopeInvalid=true;throw e;}
  if(base.timedInvalid)blocked('timed evidence invalid');
  base.auditValid=true;
}
async function read(session,base,script,args=[]) {
  if(typeof session.observeRendererBound!=='function') blocked('bound renderer observation unavailable');
  const result=await boundCall(base,'renderer observation',()=>base.useTimed?session.observeRendererBound(script,args,timedOptions):session.observeRendererBound(script,args));
  if(!base.useTimed)base.ordinaryBound=true;
  return result.value;
}
async function capture(session,base,s) {
  const result=await boundCall(base,'composited capture',()=>base.useTimed?session.capture(timedOptions):session.capture());
  return validateCapture(result,s);
}
function validateCapture(result,s) {
  const g=result.geometry;
  if(!['owned-content-child','owned-client-composited'].includes(g?.surfaceKind)) blocked('capture surface kind unavailable');
  if(!g || !finite(g.cssWidth,g.cssHeight,g.pixelWidth,g.pixelHeight) || g.cssWidth!==s.width || g.cssHeight!==s.height || (g.cssX??0)!==0 || (g.cssY??0)!==0) blocked('full viewport capture-to-CSS mapping unavailable');
  if(!finite(s.dpr) || s.dpr<=0 || Math.abs(g.pixelWidth-s.width*s.dpr)>1 || Math.abs(g.pixelHeight-s.height*s.dpr)>1) blocked('capture pixel geometry mismatch');
  if (!Buffer.isBuffer(result.png)) throw new DisplayCheckError('blocked','composited PNG capture unavailable',undefined,true);
  const p=result.png;
  if(p.length<33 || p.subarray(0,8).toString('hex')!=='89504e470d0a1a0a' || p.readUInt32BE(8)!==13 || p.toString('ascii',12,16)!=='IHDR' || crc32(p.subarray(12,29))!==p.readUInt32BE(29)) throw new DisplayCheckError('blocked','composited PNG format unavailable',undefined,true);
  if(p.readUInt32BE(16)!==g.pixelWidth || p.readUInt32BE(20)!==g.pixelHeight) blocked('capture pixel geometry mismatch');
  return {png:result.png,surfaceKind:g.surfaceKind,bindingBefore:result.bindingBefore,bindingAfter:result.bindingAfter};
}
async function input(session,base,actions) {
  await boundCall(base,actions?.[0]?.type==='wheel'?'wheel input':'trusted input',()=>base.useTimed?session.input(actions,timedOptions):session.input(actions));
}
function qualifyCapture(shot,before,after) {
  try { verifyAlignment(shot,before,after); }
  catch { throw visualIssue('CLIENT_ALIGNMENT'); }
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
const STATE = `/* DISPLAY_STATE */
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
 point,actionHit:!!hit&&(hit===action||action.contains(hit)),editor:!!document.querySelector('#goal-form'),witness:window.__kareeroDisplayWitness??[],createWitness:window.__kareeroDisplayCreateWitness??[]};`;
const LOGO_STATE = `const state=(()=>{${STATE}})(); let logo=null; try { logo=(function(){${LOGO_OBSERVE}}).call(null,arguments[0]); } catch {} return {...state,logoProof:logo};`;

const WITNESS = `/* DISPLAY_WITNESS */
window.__kareeroDisplayWitness=[];
for(const type of ['pointerdown','click','keydown']) window.addEventListener(type,e=>window.__kareeroDisplayWitness.push({type,trusted:e.isTrusted,eventTime:e.timeStamp,listenerTime:performance.now(),timeOrigin:performance.timeOrigin,action:e.target?.closest?.('[data-action]')?.dataset.action??null}),{capture:true,once:true});
return {timeOrigin:performance.timeOrigin,now:performance.now()};`;

const CREATE_WITNESS = `/* DISPLAY_CREATE_WITNESS */
window.__kareeroDisplayCreateWitness=[];
for(const type of ['keydown','click']) window.addEventListener(type,e=>{const w=window.__kareeroDisplayCreateWitness;if(w.length<32)w.push({type,key:type==='keydown'&&(e.key==='Tab'||e.key==='Enter')?e.key:null,trusted:e.isTrusted,timeOrigin:performance.timeOrigin,action:e.target?.closest?.('[data-action]')?.dataset.action??null})},{capture:true});
return {timeOrigin:performance.timeOrigin,now:performance.now()};`;

const SAVE_TAB_WITNESS = `/* DISPLAY_SAVE_TAB_WITNESS */
const aim=document.querySelector('#goal-aim'),box=window.__kareeroDisplayControlIds??=( {next:1,items:new WeakMap()} );
if(aim&&!box.items.has(aim))box.items.set(aim,box.next++);
const aimIdentity=aim?box.items.get(aim):null,aimFocused=!!aim&&document.activeElement===aim;
window.__kareeroDisplaySaveTabWitness=null;
window.addEventListener('keydown',e=>{if(e.key==='Tab')window.__kareeroDisplaySaveTabWitness={key:'Tab',trusted:e.isTrusted,aimTarget:e.target===aim&&document.activeElement===aim,aimIdentity,timeOrigin:performance.timeOrigin,eventTime:e.timeStamp,listenerTime:performance.now()}},{capture:true,once:true});
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,aimIdentity,aimFocused};`;

const CREATE_STATE = `/* DISPLAY_CREATE_STATE */
const e=document.querySelector('[data-action="create"]'),r=e?.getBoundingClientRect(),s=e&&getComputedStyle(e),active=document.activeElement;
const controlId=element=>{if(!element)return null;const box=window.__kareeroDisplayControlIds??=( {next:1,items:new WeakMap()} );if(!box.items.has(element))box.items.set(element,box.next++);return box.items.get(element)};
let geometry='UNKNOWN';
let shown=!!e;for(let n=e;n;n=n.parentElement){const p=getComputedStyle(n);if(p.display==='none'||p.visibility!=='visible'||Number(p.opacity)<=0){shown=false;break}}
if(r&&s&&shown&&r.width>0&&r.height>0){
 if(r.top>=innerHeight)geometry='BELOW_FOLD';else if(r.bottom<=0)geometry='ABOVE_FOLD';
 else if(r.left<0||r.top<0||r.right>innerWidth||r.bottom>innerHeight)geometry='CLIPPED';
 else {const x=Math.floor((r.left+r.right)/2),y=Math.floor((r.top+r.bottom)/2),target=document.elementFromPoint(x,y);geometry=target&&(target===e||e.contains(target))?'VISIBLE_HIT':target?'VISIBLE_OBSTRUCTED':'UNKNOWN';}
}
const color=s?.outlineColor?.match(/^rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?\\s*\\)$/);
const wheelPoint=(()=>{for(const [x,y] of [[Math.floor(innerWidth/2),4],[4,Math.floor(innerHeight/2)],[innerWidth-24,Math.floor(innerHeight/2)]]){if(x<0||y<0||x>=innerWidth||y>=innerHeight)continue;let t=document.elementFromPoint(x,y),ok=!!t;for(let n=t;n&&n!==document.body&&n!==document.documentElement;n=n.parentElement){const p=getComputedStyle(n);if(n===e||n.matches('textarea,input,[contenteditable]')||/^(auto|scroll)$/.test(p.overflowY)&&n.scrollHeight>n.clientHeight){ok=false;break}}if(ok)return {x,y}}return null})();
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 route:document.querySelector('.app-shell')?.dataset.route,geometry,scrollY,focus:active?.dataset.focus??null,focusIdentity:controlId(e),focusVisible:!!e&&active===e&&e.matches(':focus-visible'),focusRect:r?{x:r.x,y:r.y,width:r.width,height:r.height}:null,
 outlineStyle:s?.outlineStyle??null,outlineWidth:parseFloat(s?.outlineWidth??'0'),outlineOffset:parseFloat(s?.outlineOffset??'0'),outlineColor:color&&(!color[4]||Number(color[4])===1)?color.slice(1,4).map(Number):null,wheelPoint,witness:window.__kareeroDisplayCreateWitness??[]};`;

const SCALE = `/* DISPLAY_SCALE */
const action=document.querySelector('[data-action="create"]'),style=action&&getComputedStyle(action),ctx=document.createElement('canvas').getContext('2d');
if(ctx&&style)ctx.font=style.font;const m=ctx?.measureText('Kareero synthetic measurement');
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,
 rootFontPx:parseFloat(getComputedStyle(document.documentElement).fontSize),controlFontPx:style?parseFloat(style.fontSize):null,glyphWidthPx:m?.width??null,glyphHeightPx:m?m.actualBoundingBoxAscent+m.actualBoundingBoxDescent:null};`;

const REFLOW = `/* DISPLAY_REFLOW */
const area=document.querySelector('#goal-aim'), button=document.querySelector('[data-focus="save"]'), focus=document.activeElement;
const controlId=element=>{if(!element)return null;const box=window.__kareeroDisplayControlIds??=( {next:1,items:new WeakMap()} );if(!box.items.has(element))box.items.set(element,box.next++);return box.items.get(element)};
const rect=e=>{if(!e)return null;const r=e.getBoundingClientRect();return {x:r.x,y:r.y,width:r.width,height:r.height}};
const cs=area&&getComputedStyle(area), bs=button&&getComputedStyle(button),canvas=document.createElement('canvas'),ctx=canvas.getContext('2d');
if(ctx&&cs)ctx.font=cs.font;
${LANDMARKS}
const rgb=rgba(bs?.outlineColor??'');
const wheelPoint=(()=>{for(const [x,y] of [[Math.floor(innerWidth/2),4],[4,Math.floor(innerHeight/2)],[innerWidth-24,Math.floor(innerHeight/2)]]){if(x<0||y<0||x>=innerWidth||y>=innerHeight)continue;let t=document.elementFromPoint(x,y),ok=!!t;for(let n=t;n&&n!==document.body&&n!==document.documentElement;n=n.parentElement){const s=getComputedStyle(n);if(n===area||n===button||n.matches('textarea,input,[contenteditable]')||/^(auto|scroll)$/.test(s.overflowY)&&n.scrollHeight>n.clientHeight){ok=false;break}}if(ok)return {x,y}}return null})();
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),route,anchors,width:innerWidth,height:innerHeight,dpr:devicePixelRatio,visualWidth:visualViewport?.width??null,visualHeight:visualViewport?.height??null,
 clientWidth:document.documentElement.clientWidth,scrollWidth:document.documentElement.scrollWidth,scrollY,focus:focus?.dataset.focus??null,focusIdentity:controlId(button),aimIdentity:controlId(area),aimFocused:!!area&&focus===area,saveTabWitness:window.__kareeroDisplaySaveTabWitness??null,
 saveFocused:!!button&&focus===button,focusVisible:!!button&&focus===button&&button.matches(':focus-visible'),outlineStyle:bs?.outlineStyle??null,outlineWidth:parseFloat(bs?.outlineWidth??'0'),outlineOffset:parseFloat(bs?.outlineOffset??'0'),outlineColor:rgb,focusRect:rect(button),
 textareaWidth:area?.clientWidth??0,textareaScrollHeight:area?.scrollHeight??0,textareaClientHeight:area?.clientHeight??0,
 textWidth:ctx&&area?ctx.measureText(area.value).width:0,aimLength:area?.value.length??0,titleLength:document.querySelector('#goal-title')?.value.length??0,saveRect:rect(button),wheelPoint};`;

// Private conservative exclusion of other DOM paint from the expected outline bands.
const BAND_PROOF = `/* DISPLAY_BAND_PROOF */
const role=arguments[0],expectedCanvas=arguments[1],target=document.querySelector(role==='create'?'[data-action="create"]':role==='save'?'[data-focus="save"]':'[data-unrecognized-control]');
const box=window.__kareeroDisplayControlIds,focusIdentity=target&&box?.items?.get(target),r=target?.getBoundingClientRect(),s=target&&getComputedStyle(target);
const outlineMatch=s?.outlineColor?.match(/^rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?\\s*\\)$/),outlineColor=outlineMatch&&(!outlineMatch[4]||Number(outlineMatch[4])===1)?outlineMatch.slice(1,4).map(Number):null;
let bandSafe=false;
try {
 if(!target||!r||!s||document.activeElement!==target||!target.matches(':focus-visible')||!Number.isSafeInteger(focusIdentity)||!Array.isArray(expectedCanvas)||expectedCanvas.length!==3)throw Error();
 const o=parseFloat(s.outlineOffset),w=parseFloat(s.outlineWidth),extent=o+w;
 if(s.outlineStyle!=='solid'||!Number.isFinite(o)||o<=0||!Number.isFinite(w)||w<2||r.left-extent<0||r.top-extent<0||r.right+extent>innerWidth||r.bottom+extent>innerHeight)throw Error();
 const bands=[{left:r.left-extent,right:r.right+extent,top:r.top-extent,bottom:r.top-o},{left:r.left-extent,right:r.right+extent,top:r.bottom+o,bottom:r.bottom+extent},{left:r.left-extent,right:r.left-o,top:r.top-extent,bottom:r.bottom+extent},{left:r.right+o,right:r.right+extent,top:r.top-extent,bottom:r.bottom+extent}];
 const intersects=q=>bands.some(b=>q.left<b.right&&q.right>b.left&&q.top<b.bottom&&q.bottom>b.top);
 const visible=e=>{for(let n=e;n;n=n.parentElement){const t=getComputedStyle(n);if(t.display==='none'||t.visibility!=='visible'||Number(t.opacity)===0)return false}return true};
 const rgba=v=>{const m=/^rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?\\s*\\)$/.exec(v);return m&&(!m[4]||Number(m[4])===1)?m.slice(1,4).map(Number):null};
 const nodes=document.querySelectorAll('*');if(nodes.length>2048)throw Error();
 for(const e of nodes){if(!visible(e))continue;const t=getComputedStyle(e),rects=[...e.getClientRects()];if(rects.length>32)throw Error();
  for(const p of ['::before','::after']){const v=getComputedStyle(e,p)?.content;if(v!=='none'&&v!=='normal')throw Error()}
  if(Number(t.opacity)!==1||t.boxShadow!=='none'||t.filter!=='none'||t.transform!=='none'||t.perspective!=='none'||t.clipPath!=='none'||t.mixBlendMode!=='normal'||t.textShadow!=='none'||t.backgroundImage!=='none'||(t.getPropertyValue('backdrop-filter')||t.getPropertyValue('-webkit-backdrop-filter')||'none')!=='none'||(t.getPropertyValue('mask-image')||t.getPropertyValue('-webkit-mask-image')||'none')!=='none'||(t.getPropertyValue('border-image-source')||'none')!=='none'||(t.getPropertyValue('text-decoration-line')||'none')!=='none'||(t.getPropertyValue('text-emphasis-style')||'none')!=='none'||parseFloat(t.getPropertyValue('-webkit-text-stroke-width')||'0')!==0)throw Error();
  if(e===target)continue;
  if(t.outlineStyle!=='none'){const n=parseFloat(t.outlineWidth),p=parseFloat(t.outlineOffset);if(!Number.isFinite(n)||!Number.isFinite(p))throw Error();const d=Math.max(0,n+p);if(rects.some(q=>intersects({left:q.left-d,right:q.right+d,top:q.top-d,bottom:q.bottom+d})))throw Error()}
  if(e.contains(target)){
   const color=t.backgroundColor;if(color!=='transparent'&&color!=='rgba(0, 0, 0, 0)'){const c=rgba(color);if(!c||c.some((v,i)=>v!==expectedCanvas[i]))throw Error()}
   if(/(?:^|\\s)(?:paint|strict|content)(?:\\s|$)/.test(t.contain))throw Error();
   for(const q of rects){if(/^(hidden|clip|scroll|auto)$/.test(t.overflowX)||/^(hidden|clip|scroll|auto)$/.test(t.overflowY)){if(bands.some(b=>b.left<q.left||b.right>q.right||b.top<q.top||b.bottom>q.bottom))throw Error()}
    for(const side of ['top','right','bottom','left']){const n=parseFloat(t.getPropertyValue('border-'+side+'-width'));if(!Number.isFinite(n))throw Error();if(n>0){const edge=side==='top'?{left:q.left,right:q.right,top:q.top,bottom:q.top+n}:side==='bottom'?{left:q.left,right:q.right,top:q.bottom-n,bottom:q.bottom}:side==='left'?{left:q.left,right:q.left+n,top:q.top,bottom:q.bottom}:{left:q.right-n,right:q.right,top:q.top,bottom:q.bottom};if(intersects(edge))throw Error()}}}
  } else if(rects.some(intersects))throw Error();
 }
 const walker=document.createTreeWalker(document.documentElement,NodeFilter.SHOW_TEXT);let count=0,node;
 while((node=walker.nextNode())){if(++count>4096)throw Error();if(!node.nodeValue?.trim()||!node.parentElement||!visible(node.parentElement))continue;const range=document.createRange();range.selectNodeContents(node);const rects=[...range.getClientRects()];range.detach();if(rects.length>128||rects.some(q=>intersects({left:q.left-2,right:q.right+2,top:q.top-2,bottom:q.bottom+2})))throw Error()}
 bandSafe=true;
} catch {/* Unknown paint or scope is never evidence. */}
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,scrollY,route:document.querySelector('.app-shell')?.dataset.route,focus:document.activeElement?.dataset.focus??null,focusIdentity,focusVisible:!!target&&document.activeElement===target&&target.matches(':focus-visible'),focusRect:r?{x:r.x,y:r.y,width:r.width,height:r.height}:null,outlineStyle:s?.outlineStyle??null,outlineWidth:parseFloat(s?.outlineWidth??'0'),outlineOffset:parseFloat(s?.outlineOffset??'0'),outlineColor,bandSafe};`;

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
function pointer(x,y) { return [{type:'pointer',id:'desktop-pointer',parameters:{pointerType:'mouse'},actions:[{type:'pointerMove',duration:0,origin:'viewport',x,y},{type:'pointerDown',button:0},{type:'pointerUp',button:0}]}]; }
function keys(text) { return [{type:'key',id:'desktop-keyboard',actions:Array.from(text).flatMap(value=>[{type:'keyDown',value},{type:'keyUp',value}])}]; }
function wheel(x,y,deltaY) { return [{type:'wheel',id:'desktop-wheel',actions:[{type:'scroll',origin:'viewport',x,y,deltaX:0,deltaY,duration:0}]}]; }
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
async function capturedFrame(session,base,previous,start,timing,index,review=false) {
  timing.sampleIndex=index;delete timing.sampleBeforeElapsedMs;delete timing.sampleAfterElapsedMs;timing.phase='sample-before';
  const before=state(await read(session,base,review?LOGO_STATE:STATE,review?['motion']:[]),base);artStable(previous,before);
  noteTime(timing,'sample-before','sampleBeforeElapsedMs',before.now,start);
  check(before.now-start<LIMIT,'entrance ended before a frame');
  timing.phase='sample-capture';
  const shot=await capture(session,base,before);
  timing.sampleIndex=index;timing.capturesCompleted=index+1;
  const after=state(await read(session,base,review?LOGO_STATE:STATE,review?['motion']:[]),base);artStable(before,after);
  noteTime(timing,'sample-after','sampleAfterElapsedMs',after.now,start);
  check(after.now-start<LIMIT,'entrance ended during capture');
  return {...shot,before,after,frame:{before:before.now,after:after.now,timeOrigin:before.timeOrigin,source:'approved-animated-artwork',geometry:{...before.animationRect},viewport:{width:before.width,height:before.height}}};
}
function referenceProof(base,sample,initial,ref) {
  qualifyCapture(sample,sample.before,sample.after);
  let reference;try {reference=matchIntermediate(sample.png,{width:initial.width,height:initial.height},initial.animationRect,ref);}
  catch {throw visualIssue('INTERMEDIATE_MATCH');}
  try {
    const proof=deriveArtwork(sample.png,{width:initial.width,height:initial.height},initial.animationRect);
    const parentSha256=createHash('sha256').update(sample.png).digest('hex');
    const artworkFrames=[{png:proof.png,sha256:createHash('sha256').update(proof.png).digest('hex'),parentSha256,frameIndex:0}];
    return {kind:'asset-matched-intermediate',frames:[{...sample.frame,sha256:parentSha256}],reference,artworkFrames};
  } catch {throw visualIssue('ARTWORK_DERIVATIVE');}
}

async function collectMotion(session,base,initial,timing,start,review=false) {
  const first=await capturedFrame(session,base,initial,start,timing,0,review);let second=null,after=first.after;
  const remaining=LIMIT-(first.after.now-start),duration=first.after.now-first.frame.before;
  if(remaining>Math.max(250,duration)+1000) {
    try {second=await capturedFrame(session,base,first.after,start,timing,1,review);after=second.after;}
    catch(e) {if(!e?.recoverable)throw e;if(e.visualFailure)base.visualFailures.add(e.visualFailure);timing.sampleIndex=0;timing.sampleBeforeElapsedMs=first.frame.before-start;timing.sampleAfterElapsedMs=first.frame.after-start;after=state(await read(session,base,STATE),base);artStable(first.after,after);check(after.now-start<LIMIT,'entrance ended after optional capture');}
  }
  return {first,second,after,start};
}
function pairProof(base,motion,initial) {
  const parents=[motion.first,motion.second];
  for(const sample of parents)qualifyCapture(sample,sample.before,sample.after);
  let pixels;try {pixels=compareArt(parents[0].png,parents[1].png,{width:initial.width,height:initial.height},initial.animationRect);}
  catch(e) {throw visualIssue('MOTION_PAIR',e.message==='No independently changing branded artwork pixels'?'fail':'blocked');}
  try {
    const frames=parents.map(sample=>({...sample.frame,sha256:createHash('sha256').update(sample.png).digest('hex')}));
    const artworkFrames=parents.map((sample,frameIndex)=>{const proof=deriveArtwork(sample.png,{width:initial.width,height:initial.height},initial.animationRect);return {png:proof.png,sha256:createHash('sha256').update(proof.png).digest('hex'),parentSha256:frames[frameIndex].sha256,frameIndex};});
    const a=decodePng(artworkFrames[0].png),b=decodePng(artworkFrames[1].png);let changed=0;for(let i=0;i<a.pixels.length;i+=3)if(a.pixels[i]!==b.pixels[i]||a.pixels[i+1]!==b.pixels[i+1]||a.pixels[i+2]!==b.pixels[i+2])changed++;
    if(changed<32)throw Error('weak derivative');
    return {kind:'distinct-pair',...pixels,frames,artworkFrames};
  } catch {throw visualIssue('ARTWORK_DERIVATIVE');}
}
function motionProof(base,motion,initial,ref) {
  let firstError;
  if(motion.second)try{return pairProof(base,motion,initial);}catch(e){if(!recordVisual(base,e))throw e;firstError=e;}
  if(ref)for(const sample of [motion.first,motion.second].filter(Boolean))try{return referenceProof(base,sample,initial,ref);}catch(e){if(!recordVisual(base,e))throw e;firstError??=e;}
  if(firstError)throw firstError;
  throw visualIssue('MOTION_PAIR');
}

async function early(session,base,ref,timing,checkpoints) {
  const initial=state(await read(session,base,STATE),base); wide(initial);
  const start=startTiming(timing,initial);
  const installed=await read(session,base,WITNESS);
  if(!installed || !finite(installed.now,installed.timeOrigin)) blocked('trusted-event witness unavailable');
  check(installed.timeOrigin===initial.timeOrigin && installed.now>=initial.now,'witness not on initial navigation');
  noteTime(timing,'witness','witnessElapsedMs',installed.now,start);
  const motion=await collectMotion(session,base,initial,timing,start);
  const before=motion.after;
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
  const proof=motionProof(base,motion,initial,ref);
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
  const master=await staticMaster();
  const shot=await capture(session,base,s);
  const after=state(await read(session,base,STATE),base); sameRenderer(s,after);base.ordinaryBound=true;
  try {staticState(after);}catch(e){e.recoverable=true;throw e;}
  qualifyCapture(shot,s,after);
  return staticComparison(shot,s,after,master);
}
async function staticMaster() {
  const staged=process.env.KAREERO_ENTRANCE_STATIC_PATH;
  if(staged!==undefined && !isAbsolute(staged)) throw visualIssue('STATIC_MATCH','blocked','staged static master path is not absolute');
  const source=staged===undefined?new URL('../../../src/assets/vortex-static.png',import.meta.url):staged;
  let master; try { master=await readFile(source); } catch { throw visualIssue('STATIC_MATCH','blocked','approved static master unavailable'); }
  if(createHash('sha256').update(master).digest('hex')!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20') throw visualIssue('STATIC_MATCH','blocked','approved static master hash mismatch');
  return master;
}
async function staticComparison(shot,s,after,master) {
  master??=await staticMaster();
  const png=shot.png;
  for(const k of ['x','y','width','height']) check(finite(s.staticRect?.[k],after.staticRect?.[k]) && Math.abs(s.staticRect[k]-after.staticRect[k])<.05,'static artwork geometry changed during capture');
  try { return {...compareStatic(png,master,{width:s.width,height:s.height},s.staticRect),captureSha256:createHash('sha256').update(png).digest('hex')}; }
  catch(e) {throw visualIssue('STATIC_MATCH',e.message==='Composited static artwork does not match master'?'fail':'blocked');}
}
function qualifyReviewStatic(shot,before,after,reference) {
  try {extractLogoFrame({shot,before:before.logoProof,after:after.logoProof,role:'STATIC_AFTER_REDUCE',reference});}
  catch {qualifyCapture(shot,before,after);}
}
async function startupVisibleSample(session,base,observed,checkpoints) {
  if(typeof session.startupPaintSample!=='function')return;
  let sample;
  try {sample=await session.startupPaintSample();}
  catch(e) {
    if(e?.code==='STARTUP_SAMPLE_UNAVAILABLE' && e?.guardStage==='REQUEST') {try{pair(base,e.bindingBefore,e.bindingAfter);}catch(error){base.scopeInvalid=true;throw error;}return;}
    if(e?.code==='STARTUP_SAMPLE_UNAVAILABLE' && e?.guardStage===undefined)return;
    base.scopeInvalid=true;throw e;
  }
  try {pair(base,sample?.bindingBefore,sample?.bindingAfter);}catch(e){base.scopeInvalid=true;throw e;}
  const c=sample?.coverage;
  if(c?.source!=='x11-root-prelaunch-sampled'||c.armedBeforeLaunch!==true||!Number.isSafeInteger(c.sampleCount)||c.sampleCount<1||c.sampleCount>8||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(c.samplePhase)||!finite(c.elapsedFromSessionRequestMs)||c.elapsedFromSessionRequestMs<0||c.elapsedFromSessionRequestMs>30000)return;
  try {
    const shot=validateCapture(sample,observed);
    await staticComparison(shot,observed,observed);
    checkpoints.startupVisibleSample={source:c.source,armedBeforeLaunch:true,sampleCount:c.sampleCount,samplePhase:c.samplePhase,elapsedFromSessionRequestMs:c.elapsedFromSessionRequestMs,staticPainted:true};
  } catch {/* An unavailable or unmatched sample remains unqualified; live startup checks are independent. */}
}
async function startup(session,base,_ref,_timing,checkpoints,review=false) {
  const proof=session.startupMotionEvidence,setup=session.startupMotionSetup;
  const setupValid=setup?.source==='gtk-xsettings'&&setup.readbackBeforeLaunch===true;
  const proofValid=!!proof&&MOTION_SOURCES.includes(proof.source)&&proof.observedFromBeforeMount===true&&proof.effectiveBeforeMount===true&&typeof proof.animationInserted==='boolean'&&typeof proof.animationRequested==='boolean'&&finite(proof.rendererTimeOrigin);
  if(!proofValid&&!setupValid)blocked('before-mount preference setup unavailable');
  if(setupValid)checkpoints.startupMotionSetup={source:'gtk-xsettings',readbackBeforeLaunch:true};
  const observed=state(await read(session,base,STATE),base);
  check(observed.width>900 && observed.height>600 && !observed.constrained,'startup viewport constrained');
  check(observed.reduced===true,'startup reduced preference not observed');checkpoints.startupRendererReduced=true;
  let deferred,staticProof,staticReady=true;
  try{staticState(observed);}catch(e){staticReady=false;deferred=e;}
  if(review && staticReady && typeof session.startupPaintCandidates==='function') {
    try {
      const sample=await session.startupPaintCandidates();pair(base,sample?.bindingBefore,sample?.bindingAfter);
      const c=sample?.coverage,keys=['APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'];
      if(c?.source==='x11-root-prelaunch-sampled'&&c.armedBeforeLaunch===true&&Number.isSafeInteger(c.attempts)&&c.attempts>=1&&c.attempts<=120&&c.counts&&Object.keys(c.counts).sort().join()===keys.slice().sort().join()&&keys.every(k=>Number.isSafeInteger(c.counts[k])&&c.counts[k]>=0)&&keys.reduce((n,k)=>n+c.counts[k],0)===c.attempts&&Array.isArray(sample.candidates)&&sample.candidates.length<=3&&sample.candidates.length===c.counts.ELIGIBLE) {
        let last=-1,phase='BEFORE_SESSION_RETURN';const valid=sample.candidates.every(x=>{const ok=Buffer.isBuffer(x?.png)&&finite(x.elapsedStartMs,x.elapsedEndMs)&&x.elapsedStartMs>=last&&x.elapsedEndMs>=x.elapsedStartMs&&x.elapsedEndMs<=30000&&['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(x.samplePhase)&&!(phase==='AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'&&x.samplePhase==='BEFORE_SESSION_RETURN');last=x.elapsedEndMs;phase=x.samplePhase;return ok;});
        if(valid)base.startupReview={sample,coverage:{source:c.source,armedBeforeLaunch:true,attempts:c.attempts,counts:Object.fromEntries(keys.map(k=>[k,c.counts[k]]))}};
      }
    } catch(e) {
      if(e?.code==='STARTUP_SAMPLE_UNAVAILABLE'&&e?.guardStage==='REQUEST'){try{pair(base,e.bindingBefore,e.bindingAfter);}catch(error){base.scopeInvalid=true;throw error;}}
      else if(e?.code!=='STARTUP_SAMPLE_UNAVAILABLE'||e?.guardStage!==undefined){base.scopeInvalid=true;throw e;}
    }
  }
  if(staticReady&&!review)await startupVisibleSample(session,base,observed,checkpoints);
  if(staticReady)try{
    if(review) {
      const beforeStatic=state(await read(session,base,LOGO_STATE,['static']),base);sameRenderer(observed,beforeStatic);staticState(beforeStatic);
      const shot=await capture(session,base,beforeStatic);
      const afterStatic=state(await read(session,base,LOGO_STATE,['static']),base);sameRenderer(beforeStatic,afterStatic);staticState(afterStatic);
      qualifyReviewStatic(shot,beforeStatic,afterStatic,_ref);
      staticProof=await staticComparison(shot,beforeStatic,afterStatic);
      if(base.startupReview)base.startupReview.late={shot,before:beforeStatic,after:afterStatic};
    } else staticProof=await staticCapture(session,base,observed);
    checkpoints.staticPaint=true;
  }catch(e){if(!recordVisual(base,e))throw e;deferred??=e;}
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
  if(keyboard)checkpoints.trustedKeyboard=true;
  check(keyboard && reached,'keyboard could not reach Create on reduced startup');
  if(deferred)throw deferred;
  if(review)blocked('private startup review pending');
  if(!setupValid||!proofValid)blocked('before-mount complete startup observation unavailable');
  check(observed.timeOrigin===proof.rendererTimeOrigin,'startup receipt is for a different navigation');
  check(!proof.animationInserted && !proof.animationRequested,'animation inserted or requested during reduced startup');
  return {preferenceSource:proof.source,viewport:{width:observed.width,height:observed.height},composite:staticProof};
}
async function dynamic(session,base,ref,timing,checkpoints,review=false) {
  const initial=state(await read(session,base,STATE),base);
  wide(initial); const start=startTiming(timing,initial);
  const motion=await collectMotion(session,base,initial,timing,start,review);
  const before=motion.after;
  noteTime(timing,'pre-input','beforeInputElapsedMs',before.now,start);
  check(before.now-start<LIMIT,'media change unavailable before entrance ended'); timing.phase='trusted-input';
  if(typeof session.setMediaBound!=='function') blocked('bound media emulation unavailable');
  const reduceStarted=performance.now();
  const media=await boundCall(base,'reduce media',()=>session.setMediaBound('prefers-reduced-motion','reduce',timedOptions));
  const result=media?.value;
  if(!result || result.source!=='gtk-xsettings' || !finite(result.appliedMonotonicMs) || result.appliedMonotonicMs<reduceStarted || result.appliedMonotonicMs>performance.now()) blocked('media change provenance unavailable');
  const reduced=await observePreference(session,base,before,true,start+LIMIT,review);
  noteTime(timing,'post-input','afterInputElapsedMs',reduced.now,start);
  if(review)base.logoReview={motion,transition:{bindingBefore:media.bindingBefore,bindingAfter:media.bindingAfter,appliedMonotonicMs:result.appliedMonotonicMs},start,reduced};
  if(review)try {
    staticState(reduced);
    const shot=await capture(session,base,reduced);
    const afterStatic=state(await read(session,base,LOGO_STATE,['static']),base);sameRenderer(reduced,afterStatic);staticState(afterStatic);
    if(afterStatic.now-start<LIMIT)base.logoReview.staticFrame={...shot,before:reduced,after:afterStatic};
  } catch(e) {if(!recordVisual(base,e))throw e;}
  await auditTimed(session,base);timing.phase='compare';
  if(result.source==='gtk-xsettings')checkpoints.effectiveReducedMotion={source:'gtk-xsettings',observedElapsedMs:reduced.now-start,animatedElementAbsent:true,staticElementVisible:true};
  let proof,visualError,staticProof;
  if(!review)try {proof=motionProof(base,motion,initial,ref);}catch(e){if(!recordVisual(base,e))throw e;visualError=e;}
  let staticReady=true;try {staticState(reduced);check(reduced.actionHit,'Create unavailable after reducing motion');}catch(e){staticReady=false;visualError??=e;}
  if(staticReady)try {
    if(review) {
      const sample=base.logoReview.staticFrame;
      if(!sample)throw visualIssue('STATIC_MATCH');
      qualifyReviewStatic(sample,sample.before,sample.after,ref);
      staticProof=await staticComparison(sample,sample.before,sample.after);
      base.logoReview.staticVerified=true;
    } else staticProof=await staticCapture(session,base,reduced);
    checkpoints.staticPaint=true;
  }
  catch(e){if(!recordVisual(base,e))throw e;visualError??=e;}
  const beforeRestore=state(await read(session,base,STATE),base);sameRenderer(reduced,beforeRestore);
  let restore,restoreStarted;try {
    const restoreBefore=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreBefore);
    restoreStarted=performance.now();
    restore=await shared('restore media',()=>session.setMedia('prefers-reduced-motion','no-preference'));
    const restoreAfter=await shared('media binding',()=>session.bind());pair(base,restoreBefore,restoreAfter);
  }catch(e){base.scopeInvalid=true;throw e;}
  if(!restore || restore.source!=='gtk-xsettings' || !finite(restore.appliedMonotonicMs) || restore.appliedMonotonicMs<restoreStarted || restore.appliedMonotonicMs>performance.now()) blocked('media restoration provenance unavailable');
  const restored=await observeRestore(session,base,beforeRestore,restore.appliedMonotonicMs,checkpoints);
  check(!restored.animated && restored.staticVisible && restored.actionHit,'animation restarted or action became unavailable');
  checkpoints.restoredNoRestart=true;
  if(visualError)throw visualError;
  if(review)blocked('private motion review pending');
  const {artworkFrames,...motionComposite}=proof;
  Object.assign(motionComposite,{start,preferenceObservedAt:reduced.now,preferenceTimeOrigin:reduced.timeOrigin});
  return {preferenceSource:result.source,elapsedMs:reduced.now-start,motionComposite,staticComposite:staticProof,artworkFrames};
}

async function observeRestore(session,base,previous,applied,checkpoints) {
  let last=previous,preferenceElapsed;
  const update=(motion='NOT_OBSERVED')=>{
    const elapsedMs=preferenceElapsed??(performance.now()-applied);
    if(finite(elapsedMs) && elapsedMs>=0 && elapsedMs<=120000)checkpoints.restoreObservation={source:'gtk-xsettings',elapsedMs,preference:preferenceElapsed===undefined?'NOT_OBSERVED':'NO_PREFERENCE',motion:preferenceElapsed===undefined?'NOT_OBSERVED':motion};
  };
  update();
  for(let i=0;i<16;i++) {
    if(performance.now()-applied>=1500){update();blocked('restore preference or static artwork not observed within its deadline');}
    const next=state(await read(session,base,STATE),base);sameRenderer(last,next);
    const elapsed=performance.now()-applied;
    if(elapsed>=1500){update();blocked('restore preference or static artwork not observed within its deadline');}
    if(next.reduced===false) {
      if(preferenceElapsed===undefined)preferenceElapsed=elapsed;
      update(next.animated?'RESTARTED':next.staticVisible?'STATIC_NO_RESTART':'NOT_OBSERVED');
      if(next.animated)fail('animation restarted after preference restoration');
      if(next.staticVisible)return next;
    }
    last=next;
  }
  blocked('restore preference or static artwork not observed within bounded reads');
}

async function observePreference(session,base,previous,expected,deadline,review=false) {
  let last=previous;
  for(let i=0;i<16;i++) {
    const next=state(await read(session,base,review?LOGO_STATE:STATE,review?['static']:[]),base);sameRenderer(last,next);
    if(next.now>=deadline) blocked('effective media change not observed within its deadline');
    if(!expected && next.reduced===false && next.animated) fail('animation restarted after preference restoration');
    if(next.reduced===expected && !next.animated && next.staticVisible) return next;
    last=next;
  }
  blocked('effective media change not observed within bounded reads');
}

function controlGeometry(s,role) {
  const r=s?.focusRect,o=s?.outlineOffset,w=s?.outlineWidth,c=s?.outlineColor;
  if(s?.width!==300||s?.height!==240||!finite(s.dpr,s.scrollY)||s.dpr<=0||s.focus!==role||s.focusVisible!==true||s.outlineStyle!=='solid'||!finite(o,w)||o<=0||w<2||!Array.isArray(c)||c.length!==3||c.some(v=>!Number.isInteger(v)||v<0||v>255)||!r||!['x','y','width','height'].every(k=>finite(r[k]))||r.width<=0||r.height<=0)return {geometry:'UNKNOWN'};
  const extent=o+w,box={left:r.x-extent,top:r.y-extent,right:r.x+r.width+extent,bottom:r.y+r.height+extent};
  const outside=box.right<=0||box.bottom<=0||box.left>=s.width||box.top>=s.height;
  const clipped=box.left<0||box.top<0||box.right>s.width||box.bottom>s.height;
  return {geometry:outside?'OUTSIDE':clipped?'CLIPPED':'FULLY_VISIBLE',box};
}
function sameControl(a,b,role) {
  return a.focus===role&&b.focus===role&&Number.isSafeInteger(a.focusIdentity)&&a.focusIdentity>0&&a.focusIdentity===b.focusIdentity&&a.focusVisible===true&&b.focusVisible===true&&a.route===b.route&&a.width===b.width&&a.height===b.height&&a.dpr===b.dpr&&a.scrollY===b.scrollY&&a.outlineStyle===b.outlineStyle&&a.outlineWidth===b.outlineWidth&&a.outlineOffset===b.outlineOffset&&JSON.stringify(a.outlineColor)===JSON.stringify(b.outlineColor)&&['x','y','width','height'].every(k=>finite(a.focusRect?.[k],b.focusRect?.[k])&&a.focusRect[k]===b.focusRect[k]);
}
async function narrowControl(session,base,role,asTabbed,onAsTabbed) {
  const script=role==='create'?CREATE_STATE:REFLOW;
  const readControl=async()=>state(await read(session,base,script),base);
  async function sample(initial,phase) {
    const classified=controlGeometry(initial,role),out={geometry:classified.geometry,registration:'UNAVAILABLE',paint:'UNAVAILABLE'};
    if(classified.geometry==='UNKNOWN')return {out,initial};
    try {
      const pre=role==='create'?state(await read(session,base,STATE),base):initial;sameRenderer(initial,pre);
      let bandBefore;
      const canvas=pre.anchors?.[0]?.canvas;
      if(classified.geometry==='FULLY_VISIBLE'&&Array.isArray(canvas)&&canvas.length===3) {bandBefore=state(await read(session,base,BAND_PROOF,[role,canvas]),base);sameRenderer(pre,bandBefore);}
      const shot=await capture(session,base,initial);
      const final=await readControl();sameRenderer(bandBefore??pre,final);
      const post=role==='create'?state(await read(session,base,STATE),base):final;sameRenderer(final,post);
      if(!sameControl(initial,final,role))return {out,initial};
      if(classified.geometry!=='FULLY_VISIBLE')return {out,initial};
      if(!bandBefore||bandBefore.bandSafe!==true||!sameControl(initial,bandBefore,role))return {out,initial};
      const bandAfter=state(await read(session,base,BAND_PROOF,[role,canvas]),base);sameRenderer(post,bandAfter);
      if(bandAfter.bandSafe!==true||!sameControl(final,bandAfter,role))return {out,initial};
      try {verifyControlAlignment(shot,pre,post,initial.focusRect,role);}catch{return {out,initial};}
      out.registration='VERIFIED';
      try {outlineSurround(shot.png,{width:initial.width,height:initial.height},initial.focusRect,{width:initial.outlineWidth,offset:initial.outlineOffset,color:initial.outlineColor},pre.anchors[0].canvas);}catch{return {out,initial};}
      try {paintedFocus(shot.png,{width:initial.width,height:initial.height},initial.focusRect,{style:initial.outlineStyle,width:initial.outlineWidth,offset:initial.outlineOffset,color:initial.outlineColor});out.paint='VISIBLE';}
      catch(e){if(e?.message==='Focus color not visible in capture')out.paint='EXPECTED_OUTLINE_NOT_CONFIRMED';}
      if(out.paint!=='UNAVAILABLE')(base.narrowCandidates??=[]).push({role,phase,shot,before:initial,after:final});
    } catch(e) {if(e instanceof DisplayCheckError && e.message==='renderer/navigation changed or clock unordered')base.scopeInvalid=true;if(base.scopeInvalid||base.timedInvalid)throw e;}
    return {out,initial};
  }
  const first=await sample(asTabbed,'AS_TABBED'),result={asTabbed:first.out},box=controlGeometry(asTabbed,role).box;
  onAsTabbed(first.out);
  if(!box || !['CLIPPED','OUTSIDE'].includes(first.out.geometry) || box.left<0||box.right>asTabbed.width || box.top<0&&box.bottom>asTabbed.height)return result;
  const delta=box.bottom>asTabbed.height?Math.min(480,Math.ceil(box.bottom-asTabbed.height)+12):box.top<0?-Math.min(480,Math.ceil(-box.top)+12):0;
  const p=asTabbed.wheelPoint;if(!delta||!p||!Number.isSafeInteger(p.x)||!Number.isSafeInteger(p.y)||p.x<0||p.y<0||p.x>=asTabbed.width||p.y>=asTabbed.height)return result;
  try {await input(session,base,wheel(p.x,p.y,delta));}catch(e){if(base.scopeInvalid||base.timedInvalid)throw e;return result;}
  const normalized=await readControl();sameRenderer(asTabbed,normalized);
  if(normalized.focus!==role||normalized.focusIdentity!==asTabbed.focusIdentity||normalized.focusVisible!==true||normalized.route!==asTabbed.route||normalized.width!==asTabbed.width||normalized.height!==asTabbed.height||normalized.dpr!==asTabbed.dpr)return result;
  if(!finite(normalized.scrollY)||Math.sign(normalized.scrollY-asTabbed.scrollY)!==Math.sign(delta))return result;
  result.afterScroll=(await sample(normalized,'AFTER_SCROLL')).out;
  return result;
}

async function openNarrow(session,base,first,checkpoints,focusOnly=false) {
  const installed=await read(session,base,CREATE_WITNESS);
  if(!installed || installed.timeOrigin!==first.timeOrigin || !finite(installed.now) || installed.now<first.now)blocked('Create keyboard witness unavailable');
  const initial=state(await read(session,base,CREATE_STATE),base);sameRenderer(first,initial);
  const classes=['BELOW_FOLD','ABOVE_FOLD','CLIPPED','VISIBLE_HIT','VISIBLE_OBSTRUCTED','UNKNOWN'];
  if(!classes.includes(initial.geometry) || !finite(initial.scrollY))blocked('initial Create geometry unavailable');
  checkpoints.createInitial=initial.geometry;
  let current=initial;
  for(let i=0;i<6 && current.focus!=='create';i++) {
    await input(session,base,keys('\uE004'));
    const next=state(await read(session,base,CREATE_STATE),base);sameRenderer(current,next);current=next;
  }
  check(current.focus==='create' && current.focusVisible===true && current.witness.some(e=>e.type==='keydown'&&e.key==='Tab'&&e.trusted===true&&e.timeOrigin===first.timeOrigin),'trusted keyboard could not focus Create');
  checkpoints.createKeyboardFocus=true;
  if(current.scrollY!==initial.scrollY) {checkpoints.createKeyboardScroll=true;if(classes.includes(current.geometry))checkpoints.createPointerAfterScroll=current.geometry;}
  let visualError;
  if(focusOnly) {
    const create=await narrowControl(session,base,'create',current,asTabbed=>{(checkpoints.focusObservations??={}).create={asTabbed};});
    (checkpoints.focusObservations??={}).create=create;
    if(create.asTabbed.paint==='VISIBLE')checkpoints.createFocusPainted=true;
  } else try {
    const before=state(await read(session,base,STATE),base);sameRenderer(current,before);
    const shot=await capture(session,base,current);
    const after=state(await read(session,base,CREATE_STATE),base);sameRenderer(current,after);
    const afterState=state(await read(session,base,STATE),base);sameRenderer(after,afterState);
    check(after.focus==='create'&&after.focusVisible===true&&after.scrollY===current.scrollY&&after.width===current.width&&after.height===current.height&&after.dpr===current.dpr&&after.outlineStyle===current.outlineStyle&&after.outlineWidth===current.outlineWidth&&after.outlineOffset===current.outlineOffset&&JSON.stringify(after.outlineColor)===JSON.stringify(current.outlineColor)&&['x','y','width','height'].every(k=>finite(after.focusRect?.[k],current.focusRect?.[k])&&Math.abs(after.focusRect[k]-current.focusRect[k])<.05),'Create focus changed during capture');
    try {verifyCreateAlignment(shot,before,afterState,current.focusRect);}catch {throw visualIssue('CLIENT_ALIGNMENT');}
    paintedFocus(shot.png,{width:current.width,height:current.height},current.focusRect,{style:current.outlineStyle,width:current.outlineWidth,offset:current.outlineOffset,color:current.outlineColor});
    checkpoints.createFocusPainted=true;
  } catch(e) {
    if(base.scopeInvalid || base.timedInvalid)throw e;
    visualError=e?.visualFailure?e:visualIssue('PAINTED_FOCUS','blocked');
    recordVisual(base,visualError);
  }
  const ready=focusOnly?state(await read(session,base,CREATE_STATE),base):current;
  if(focusOnly){sameRenderer(current,ready);if(ready.route!=='today'||ready.focus!=='create'||ready.focusIdentity!==current.focusIdentity||ready.focusVisible!==true)blocked('Create focus lost before Enter');}
  await input(session,base,keys('\uE007'));
  const opened=state(await read(session,base,STATE),base);sameRenderer(ready,opened);
  const witness=opened.createWitness;
  check(Array.isArray(witness)&&witness.some(e=>e.type==='keydown'&&e.key==='Enter'&&e.trusted===true&&e.action==='create'&&e.timeOrigin===first.timeOrigin)&&witness.some(e=>e.type==='click'&&e.trusted===true&&e.action==='create'&&e.timeOrigin===first.timeOrigin),'trusted Enter on Create unavailable');
  checkpoints.createTrustedEnter=true;
  check(opened.editor&&opened.focus==='title','keyboard starting focus unavailable');checkpoints.editorTitleFocus=true;
  return {opened,visualError};
}

async function createEdge(session,base,first,checkpoints,observeOnly=false) {
  if(first.width!==300||first.height!==240||first.dpr!==2)blocked('Create review viewport unavailable');
  let prior=first;
  for(let i=0;i<6;i++) {
    const armed=state(await read(session,base,ARM_TAB),base);sameRenderer(prior,armed);
    if(armed.route!=='today'||armed.emptyReady!==true||armed.width!==300||armed.height!==240||armed.dpr!==2||!finite(armed.scrollY)||!Number.isSafeInteger(armed.targetId)||armed.targetId<1||!Number.isSafeInteger(armed.from)||armed.from<1)blocked('Create Tab setup unavailable');
    if(armed.from===armed.targetId)blocked('Create already focused before Tab');
    await input(session,base,keys('\uE004'));
    const current=state(await read(session,base,EDGE_STATE),base);sameRenderer(armed,current);
    const e=current.event;
    if(current.activeId===armed.targetId) {
      if(!(current.targetId===armed.targetId&&current.focusVisible===true&&current.route==='today'&&current.width===300&&current.height===240&&current.dpr===2&&finite(current.scrollY)&&e?.key==='Tab'&&e.trusted===true&&e.shift===false&&e.ctrl===false&&e.alt===false&&e.meta===false&&e.from===armed.from&&e.active===armed.from&&e.targetId===armed.targetId&&e.timeOrigin===armed.timeOrigin&&finite(e.eventTime,e.listenerTime)&&e.eventTime>=armed.now&&e.listenerTime>=e.eventTime&&current.now>=e.listenerTime))blocked('trusted Tab to Create unavailable');
      if(observeOnly&&current.uniqueTarget!==true)blocked('Create target unavailable after Tab');
      checkpoints.createKeyboardFocus=true;const naturalScroll=current.scrollY!==armed.scrollY;if(naturalScroll)checkpoints.createKeyboardScroll=true;
      const r=current.rect,w=current.outlineWidth,o=current.outlineOffset;
      if(r&&['x','y','width','height'].every(k=>finite(r[k]))&&r.width>0&&r.height>0&&finite(w,o)&&o>=0&&(current.outlineStyle==='none'&&w===0||current.outlineStyle==='solid'&&w>0)) {
        const extent=current.outlineStyle==='none'?0:w+o,left=r.x-extent,top=r.y-extent,right=r.x+r.width+extent,bottom=r.y+r.height+extent;
        if(observeOnly&&!finite(left,top,right,bottom))blocked('Create focus geometry unavailable');
        const geometry=right<=0||bottom<=0||left>=300||top>=240?'OUTSIDE':left<0||top<0||right>300||bottom>240?'CLIPPED':'FULLY_VISIBLE';
        checkpoints.focusObservations={create:{asTabbed:{geometry,registration:'UNAVAILABLE',paint:'UNAVAILABLE'}}};
      }
      if(observeOnly) {
        if(!checkpoints.focusObservations)blocked('Create focus geometry unavailable');
        return {}; // Geometry was observed; physical paint remains unmeasured.
      }
      if(current.safe===true) {
        const shot=await capture(session,base,current);
        const after=state(await read(session,base,EDGE_STATE),base);sameRenderer(current,after);
        base.createCandidate={shot,before:current,after,tabAt:e.eventTime,naturalScroll};
      }
      blocked('private Create edge review pending');
    }
    if(current.targetId!==armed.targetId||current.route!=='today'||current.width!==300||current.height!==240||current.dpr!==2)blocked('Create Tab target changed');
    if(!e||e.key!=='Tab'||e.trusted!==true||e.shift!==false||e.ctrl!==false||e.alt!==false||e.meta!==false||e.from!==armed.from||e.active!==armed.from||e.targetId!==armed.targetId||e.timeOrigin!==armed.timeOrigin||!finite(e.eventTime,e.listenerTime)||e.eventTime<armed.now||e.listenerTime<e.eventTime||current.now<e.listenerTime)blocked('trusted Tab witness unavailable');
    prior=current;
  }
  blocked('trusted Tab did not reach Create');
}

async function reflow(session,base,mode,checkpoints,targeted=false,focusOnly=false,edgeReview=false) {
  if(typeof session.setViewport!=='function') blocked('CSS viewport override unavailable');
  const baseline=state(await read(session,base,STATE),base);
  if(!finite(baseline.visualWidth,baseline.visualHeight)) blocked('baseline visual viewport dimensions unavailable');
  const request={width:600,height:480};
  const b=await shared('viewport binding',()=>session.bind()); pair(base,b,b); const viewport=await shared('viewport override',()=>session.setViewport(request.width,request.height)); const a=await shared('viewport binding',()=>session.bind()); pair(base,b,a);
  if(!viewport || typeof viewport.source!=='string' || !/^[a-zA-Z0-9_.-]{1,48}$/.test(viewport.source) || typeof viewport.method!=='string' || !/^[a-zA-Z0-9_.-]{1,48}$/.test(viewport.method) || /cdp/i.test(viewport.method) || !finite(viewport.clientWidth,viewport.clientHeight)) blocked('viewport provenance or native logical client size unavailable');
  if(viewport.devicePixelRatio!==undefined && (!finite(viewport.devicePixelRatio) || viewport.devicePixelRatio<=0)) blocked('native DPR unavailable or invalid');
  if(viewport.clientWidth<600 || viewport.clientHeight<480) blocked('native logical minimum not established');
  let qualification;
  if(mode==='narrow') {
    if(typeof session.setTextScale!=='function')blocked('text scale setting unavailable');
    const before=state(await read(session,base,SCALE),base);sameRenderer(baseline,before);
    const keys=['width','height','dpr','rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx'];
    const valid=x=>keys.every(k=>Number.isFinite(x[k])&&x[k]>0&&x[k]<=4096);
    if(!valid(before)||viewport.clientWidth!==600||viewport.clientHeight!==480)blocked('baseline text metrics unavailable');
    const b0=await shared('text scale binding',()=>session.bind());pair(base,b0,b0);
    const setting=await shared('text scale setting',()=>session.setTextScale('gtk-xft-192'));
    const b1=await shared('text scale binding',()=>session.bind());pair(base,b0,b1);
    if(setting?.source!=='gtk-xsettings'||setting.setting!=='Xft/DPI'||setting.requested!==196608||setting.observed!==196608||setting.units!=='dpi-times-1024'||setting.clientWidth!==600||setting.clientHeight!==480||!Number.isFinite(setting.devicePixelRatio)||setting.devicePixelRatio<=0)blocked('text scale receipt unavailable');
    let scaled,previous=before,text200=false;
    for(let i=0;i<8;i++) {scaled=state(await read(session,base,SCALE),base);sameRenderer(previous,scaled);if(!valid(scaled)||scaled.dpr!==setting.devicePixelRatio)blocked('scaled text metrics unavailable');
      text200=['rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx'].every(k=>scaled[k]>=before[k]*2);if(text200||scaled.width<600&&scaled.width<before.width)break;previous=scaled;}
    qualification=text200?'TEXT_200':scaled.width<600&&scaled.width<before.width?'NARROWER_CSS':'NOT_EFFECTIVE';
    const fields=x=>Object.fromEntries(keys.map(k=>[k,x[k]]));
    checkpoints.textScale={source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024',nativeClient:{width:600,height:480},before:fields(before),after:fields(scaled),qualification};
  }
  const first=state(await read(session,base,STATE),base);
  sameRenderer(baseline,first);
  if(mode==='600x480') { if(first.width!==600 || first.height!==480) blocked('effective 600x480 viewport unavailable'); }
  else if(first.width!==checkpoints.textScale.after.width || first.height!==checkpoints.textScale.after.height || first.dpr!==checkpoints.textScale.after.dpr)blocked('scaled viewport changed');
  else if((targeted||edgeReview) && (first.width!==300 || first.height!==240))blocked('300x240 CSS-equivalent viewport unavailable');
  if(Number.isInteger(first.width)&&Number.isInteger(first.height)&&first.width>0&&first.height>0&&first.width<=4096&&first.height<=4096) checkpoints.effectiveViewport={width:first.width,height:first.height};
  if(edgeReview==='observe'&&!['TEXT_200','NARROWER_CSS'].includes(checkpoints.textScale?.qualification))blocked('Create scale qualification unavailable');
  if(edgeReview)return createEdge(session,base,first,checkpoints,edgeReview==='observe');
  let opened,createVisualError;
  if(mode==='narrow' && targeted) ({opened,visualError:createVisualError}=await openNarrow(session,base,first,checkpoints,focusOnly));
  else {
    check(first.width>0 && first.height>0 && first.actionHit,'viewport or Create unavailable');
    await input(session,base,pointer(first.point.x,first.point.y));
    opened=state(await read(session,base,STATE),base); sameRenderer(first,opened); check(opened.editor&&opened.focus==='title','keyboard starting focus unavailable');
  }
  const installed=await read(session,base,WITNESS); if(!installed || installed.timeOrigin!==opened.timeOrigin) blocked('keyboard witness unavailable');
  await typeText(session,base,'Research operations');
  await input(session,base,keys('\uE004'));
  await typeText(session,base,'Synthetic project evidence '.repeat(12));
  const prior=state(await read(session,base,REFLOW),base); sameRenderer(opened,prior);
  const keyboardState=state(await read(session,base,STATE),base); sameRenderer(prior,keyboardState);
  check(keyboardState.witness.some(e=>e.type==='keydown'&&e.trusted===true&&e.timeOrigin===opened.timeOrigin),'trusted keyboard input not observed');
  checkpoints.trustedKeyboard=true;
  const wrapped=prior.route==='editor' && prior.focus==='aim' && prior.titleLength==='Research operations'.length && prior.aimLength==='Synthetic project evidence '.repeat(12).length && prior.textWidth>prior.textareaWidth && prior.textareaScrollHeight>prior.textareaClientHeight;
  let layoutIssue;
  if(wrapped)checkpoints.wrapping=true;
  else if(focusOnly)layoutIssue=new DisplayCheckError('fail','long synthetic aim wrapping not observed');
  else fail('long synthetic aim wrapping not observed');
  let unfocused;
  let baselineState=prior;
  if(targeted && !focusOnly) {
    const p=prior.wheelPoint;if(!p||!Number.isSafeInteger(p.x)||!Number.isSafeInteger(p.y)||p.x<0||p.y<0||p.x>=prior.width||p.y>=prior.height)blocked('safe document wheel point unavailable');
    await input(session,base,wheel(p.x,p.y,320));
    baselineState=state(await read(session,base,REFLOW),base);sameRenderer(prior,baselineState);
    check(baselineState.focus==='aim'&&baselineState.saveFocused===false&&finite(baselineState.scrollY,prior.scrollY)&&baselineState.scrollY>prior.scrollY,'document wheel scroll with Aim focus unavailable');
    checkpoints.verticalScroll=true;
  }
  if(!focusOnly)try {
    const shot=await capture(session,base,baselineState);
    const observed=state(await read(session,base,REFLOW),base);sameRenderer(baselineState,observed);
    if(observed.focus==='aim' && observed.saveFocused===false && baselineState.saveFocused===false && observed.width===baselineState.width && observed.height===baselineState.height && observed.dpr===baselineState.dpr && observed.scrollY===baselineState.scrollY && ['x','y','width','height'].every(k=>finite(observed.focusRect?.[k],baselineState.focusRect?.[k])&&Math.abs(observed.focusRect[k]-baselineState.focusRect[k])<.05))unfocused={shot,before:baselineState,state:observed};
  } catch(e) {if(base.scopeInvalid || base.timedInvalid)throw e;}
  let saveTabArmed;
  if(focusOnly) {
    saveTabArmed=state(await read(session,base,SAVE_TAB_WITNESS),base);sameRenderer(keyboardState,saveTabArmed);
    if(saveTabArmed.aimFocused!==true||!Number.isSafeInteger(saveTabArmed.aimIdentity)||saveTabArmed.aimIdentity<=0||saveTabArmed.aimIdentity!==prior.aimIdentity||prior.aimFocused!==true)blocked('Aim focus unavailable before Save Tab');
  }
  await input(session,base,keys('\uE004'));
  let after=state(await read(session,base,REFLOW),base); sameRenderer(keyboardState,after);
  if(focusOnly) {
    const w=after.saveTabWitness;
    check(w?.key==='Tab'&&w.trusted===true&&w.aimTarget===true&&w.aimIdentity===saveTabArmed.aimIdentity&&w.timeOrigin===saveTabArmed.timeOrigin&&finite(w.eventTime,w.listenerTime)&&w.eventTime>=saveTabArmed.now&&w.listenerTime>=w.eventTime&&after.now>=w.listenerTime,'trusted Aim-to-Save Tab unavailable');
    check(after.route==='editor'&&after.focus==='save'&&after.saveFocused===true&&Number.isSafeInteger(after.focusIdentity)&&after.focusIdentity>0,'Save focus unavailable after trusted Tab');
  }
  if(!after || !finite(after.width,after.height,after.visualWidth,after.visualHeight,after.clientWidth,after.scrollWidth,after.scrollY,prior.scrollY)) blocked('reflow or scroll dimensions unavailable');
  const validLayout=(mode==='600x480' ? after.width===600 && after.height===480 : after.width===first.width && after.height===first.height) && after.scrollWidth<=after.clientWidth && after.focus==='save' && after.saveFocused===true && after.focusVisible && after.outlineStyle==='solid' && finite(after.outlineWidth,after.outlineOffset) && after.outlineWidth>=2 && after.outlineOffset>0 && Array.isArray(after.outlineColor) && after.outlineColor.length===3 && after.outlineColor.every(v=>Number.isInteger(v)&&v>=0&&v<=255) && (focusOnly?(checkpoints.createKeyboardScroll===true||after.scrollY>prior.scrollY):targeted?checkpoints.verticalScroll===true:after.scrollY>prior.scrollY);
  if(validLayout)Object.assign(checkpoints,{verticalScroll:true,noHorizontalScroll:true,domFocus:true});
  else if(focusOnly)layoutIssue??=new DisplayCheckError('fail','reflow, keyboard focus or vertical scroll not established');
  else fail('reflow, keyboard focus or vertical scroll not established');
  if(focusOnly) {
    const save=await narrowControl(session,base,'save',after,asTabbed=>{(checkpoints.focusObservations??={}).save={asTabbed};});(checkpoints.focusObservations??={}).save=save;
    const create=checkpoints.focusObservations?.create;
    if(layoutIssue)throw layoutIssue;
    if(create?.asTabbed?.paint!=='VISIBLE'||save.asTabbed.paint!=='VISIBLE')blocked('as-tabbed focus paint unavailable');
    return {kind:'css-viewport-equivalent',source:viewport.source,method:viewport.method,nativeClient:{width:viewport.clientWidth,height:viewport.clientHeight},width:after.width,height:after.height,clientWidth:after.clientWidth,scrollWidth:after.scrollWidth};
  }
  const shot=await capture(session,base,after);
  const final=state(await read(session,base,REFLOW),base); sameRenderer(after,final);
  check(final?.focus==='save' && final.saveFocused===true && final.focusVisible && final.scrollY===after.scrollY && final.width===after.width && final.height===after.height && final.dpr===after.dpr && final.outlineStyle===after.outlineStyle && finite(final.outlineWidth,final.outlineOffset) && Math.abs(final.outlineWidth-after.outlineWidth)<.05 && Math.abs(final.outlineOffset-after.outlineOffset)<.05 && Array.isArray(final.outlineColor) && final.outlineColor.length===3 && final.outlineColor.every((v,i)=>v===after.outlineColor[i]) && ['x','y','width','height'].every(k=>finite(final.focusRect?.[k],after.focusRect?.[k]) && Math.abs(final.focusRect[k]-after.focusRect[k])<.05),'focus or scroll changed during capture');
  checkpoints.rootCaptureBound=true;base.ordinaryBound=true;
  const image=shot.png;
  const comparable=unfocused && unfocused.shot.surfaceKind===shot.surfaceKind && unfocused.state.width===after.width && unfocused.state.height===after.height && unfocused.state.dpr===after.dpr && unfocused.state.scrollY===after.scrollY && ['x','y','width','height'].every(k=>finite(unfocused.state.focusRect?.[k],after.focusRect?.[k])&&Math.abs(unfocused.state.focusRect[k]-after.focusRect[k])<.05);
  if(targeted && !comparable)blocked('paired focus capture unavailable');
  if(!comparable)try{qualifyCapture(shot,after,final);}catch(e){queueFocusDiagnostic(base,'CLIENT_ALIGNMENT',shot,after,final);throw e;}
  let focusPixels; try { focusPixels=paintedFocus(image,{width:after.width,height:after.height},after.focusRect,{style:after.outlineStyle,width:after.outlineWidth,offset:after.outlineOffset,color:after.outlineColor},comparable?unfocused.shot.png:undefined); }
  catch(e) {queueFocusDiagnostic(base,'PAINTED_FOCUS',shot,after,final);throw visualIssue('PAINTED_FOCUS',e.message==='Focus outline is clipped'||e.message==='Focus color not visible in capture'?'fail':'blocked');}
  if(comparable) {checkpoints.saveFocusPair=true;base.focusPair={unfocused,focused:{shot,before:after,state:final}};}
  base.partialFocus=focusPixels.count;
  if(createVisualError)throw createVisualError;
  if(mode==='narrow'&&qualification==='NOT_EFFECTIVE')blocked('text scale or narrower viewport not effective');
  return {kind:mode==='600x480'?'effective-600x480':qualification==='TEXT_200'?'gtk-text-scale':'css-viewport-equivalent',source:viewport.source,method:viewport.method,nativeClient:{width:viewport.clientWidth,height:viewport.clientHeight},...(viewport.devicePixelRatio===undefined?{}:{devicePixelRatio:viewport.devicePixelRatio}),baseline:{width:baseline.width,height:baseline.height,visualWidth:baseline.visualWidth,visualHeight:baseline.visualHeight},width:after.width,height:after.height,visualWidth:after.visualWidth,visualHeight:after.visualHeight,clientWidth:after.clientWidth,scrollWidth:after.scrollWidth,scrollBefore:prior.scrollY,scrollAfter:after.scrollY,focusPixels:focusPixels.count,captureSha256:createHash('sha256').update(image).digest('hex')};
}

export async function runDisplayChecks({startSession,record,selection}) {
  if(typeof startSession!=='function' || typeof record!=='function') throw new TypeError('displayChecks requires startSession and record');
  if(selection!==undefined && !['remainder','narrow-focus','motion-review','create-review','create-observe'].includes(selection)) throw new TypeError('unknown displayChecks selection');
  let reference=null;
  const animatedPath=process.env.KAREERO_ENTRANCE_ANIMATION_PATH, staticPath=process.env.KAREERO_ENTRANCE_STATIC_PATH;
  if(animatedPath!==undefined && isAbsolute(animatedPath) && (staticPath===undefined || isAbsolute(staticPath))) {
    try { reference=buildReference(await readFile(animatedPath),await readFile(staticPath===undefined?new URL('../../../src/assets/vortex-static.png',import.meta.url):staticPath)); } catch { /* The independent two-frame route remains available. */ }
  }
  const seenSessions=new Set(); let expectedArtifact, ownershipUnconfirmed=false;
  const all=[
    ['create-during-entrance','system',early], ['reduced-startup','reduce',startup], ['reduce-during-entrance','system',dynamic], ['minimum-keyboard-layout','system',(s,b,_r,_t,c)=>reflow(s,b,'600x480',c,selection==='remainder')], ['narrow-keyboard-layout','system',(s,b,_r,_t,c)=>reflow(s,b,'narrow',c,selection==='remainder')]
  ];
  const selected=selection==='motion-review'?[['reduce-during-entrance','system',(s,b,r,t,c)=>dynamic(s,b,r,t,c,true)],['reduced-startup','reduce',(s,b,r,t,c)=>startup(s,b,r,t,c,true)]]:selection==='create-observe'?[['narrow-keyboard-layout','system',(s,b,_r,_t,c)=>reflow(s,b,'narrow',c,false,false,'observe')]]:selection==='create-review'?[['narrow-keyboard-layout','system',(s,b,_r,_t,c)=>reflow(s,b,'narrow',c,false,false,true)]]:selection==='narrow-focus'?[['narrow-keyboard-layout','system',(s,b,_r,_t,c)=>reflow(s,b,'narrow',c,true,true)]]:selection==='remainder'?[all[2],all[1],all[3],all[4]]:all;
  for(const [scenario,startupMotion,run] of selected) {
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
      base.useTimed=scenario==='create-during-entrance'||scenario==='reduce-during-entrance';base.visualFailures=new Set();base.diagnosticCandidates=[];
      artifactSha256=base.appSha256.toLowerCase();
      if(expectedArtifact && artifactSha256!==expectedArtifact) fail('artifact changed between displayChecks rows');
      expectedArtifact=artifactSha256;
      if(seenSessions.has(base.sessionId)) fail('session reused between displayChecks rows');
      seenSessions.add(base.sessionId);
      const {artworkFrames,...evidence}=await run(session,base,reference,timing,checkpoints);
      if(Object.keys(timing).length) evidence.timing={...timing};
      if(Object.keys(checkpoints).length) evidence.checkpoints={...checkpoints};
      if(base.visualFailures.size)evidence.visualFailures=[...base.visualFailures];
      if(artworkFrames) attachments={artworkFrames};
      result={scenario,status:'pass',artifactSha256:base.appSha256.toLowerCase(),evidence};
    } catch(e) {
      if(base && e instanceof DisplayCheckError && ['renderer observation or bundled document unavailable','renderer/navigation changed or clock unordered','native foreground binding unavailable','native binding changed or time went backwards'].includes(e.message))base.scopeInvalid=true;
      if(base?.visualFailures && e?.visualFailure)base.visualFailures.add(e.visualFailure);
      const diagnostic=e instanceof DisplayCheckError?e.diagnostic:x11Diagnostic(e);
      const partial={...(Object.keys(timing).length?{timing:{...timing}}:{}),...(Object.keys(checkpoints).length?{checkpoints:{...checkpoints}}:{}),...(Number.isSafeInteger(base?.partialFocus)&&base.partialFocus>0?{focusPixels:base.partialFocus}:{}),...(base?.visualFailures?.size?{visualFailures:[...base.visualFailures]}:{}),...(diagnostic?{x11Diagnostic:diagnostic}:{})};
      result={scenario,status:e instanceof DisplayCheckError?e.kind:'blocked',reason:e instanceof DisplayCheckError?e.message:'shared capability or observation unavailable',...(artifactSha256?{artifactSha256}:{}),...(Object.keys(partial).length?{evidence:partial}:{})};
    } finally {
      if(session) {
        if(base?.timedAttempted&&!base.auditAttempted) {try{await auditTimed(session,base);}catch{/* Preserve the original outcome; closure still runs. */}}
        const liveObservation=preCloseObservation(scenario,base,checkpoints);
        try {
          const receipt=await session.close();
          if(!receipt || receipt.rootExited!==true || receipt.ownedProcessesZero!==true) throw Error('unconfirmed');
          result.cleanup='closed';
          let timedEvidence;try {timedEvidence=receipt.timedEvidence;}catch{/* A missing receipt is not valid timed evidence. */}
          if(base)base.timedCloseValid=!base.timedAttempted || timedEvidence==='VALID'&&base.auditValid===true;
          if(base && !base.scopeInvalid && base.timedCloseValid && (base.timedAttempted?base.auditValid:base.ordinaryBound))result.nativeBindingVerified=true;
          if(base?.timedAttempted&&(!base.timedCloseValid||base.scopeInvalid)&&result.evidence?.checkpoints) {delete result.evidence.checkpoints.effectiveReducedMotion;delete result.evidence.checkpoints.staticPaint;delete result.evidence.checkpoints.restoredNoRestart;}
          if(result.status==='pass' && base?.timedAttempted && timedEvidence!=='VALID') {
            result.status='blocked';result.reason='timed close evidence unavailable';delete result.nativeBindingVerified;attachments=undefined;keepPartial(result);
          }
        } catch(e) { ownershipUnconfirmed=true; result.cleanup='unconfirmed';delete result.nativeBindingVerified;if(result.evidence)delete result.evidence.focusPixels;if(result.evidence?.checkpoints){delete result.evidence.checkpoints.effectiveReducedMotion;delete result.evidence.checkpoints.staticPaint;delete result.evidence.checkpoints.restoredNoRestart;} if(result.status==='pass') { result.status='blocked'; result.reason='owned teardown unconfirmed'; keepPartial(result); attachments=undefined; } let verified=false;try{verified=e?.ordinaryCloseTrace?.identity==='VERIFIED';}catch{/* An unreadable trace is not positive proof. */} if(result.status==='blocked' && verified && liveObservation)(result.evidence??={}).preCloseObservation=liveObservation; const diagnostic=x11Diagnostic(e);if(diagnostic && !result.evidence?.x11Diagnostic) (result.evidence??={}).x11Diagnostic=diagnostic; }
        try { if(typeof session.timing==='function') {const observed=ownerTiming(await session.timing());if(observed)(result.evidence??={}).ownerTiming=observed;} } catch { /* Optional diagnostics never alter the outcome or teardown. */ }
      } else if(startState==='not-launched') result.cleanup='not-opened';
      else if(startState==='closed') result.cleanup='closed-during-start';
      else { ownershipUnconfirmed=true; result.cleanup='unconfirmed'; }
    }
    if(result.nativeBindingVerified!==true) {
      if(result.status==='pass'){result.status='blocked';result.reason='session binding or closure unconfirmed';attachments=undefined;keepPartial(result);}
      withholdScene(result);
    }
    let logoReview,createReview;
    if(selection==='create-review'&&scenario==='narrow-keyboard-layout'&&result.status==='blocked'&&result.cleanup==='closed'&&result.nativeBindingVerified===true&&!base?.scopeInvalid&&!base?.timedInvalid&&base?.createCandidate) {
      try {createReview=createEdgeCrop(base.createCandidate);}catch{/* Unregistered or unsafe pixels never enter review custody. */}
    }
    if(selection==='create-review'&&scenario==='narrow-keyboard-layout'&&result.reason==='private Create edge review pending'&&!createReview)result.reason='Create crop unavailable';
    if(selection==='motion-review' && scenario==='reduce-during-entrance' && result.status!=='pass' && result.cleanup==='closed' && result.nativeBindingVerified===true && base?.auditValid===true && base.timedCloseValid===true && !base.scopeInvalid && !base.timedInvalid && base.logoReview && reference) {
      try {
        const {motion,transition,staticFrame,start,reduced}=base.logoReview, frames=[];
        const samples=[[motion.first,'MOTION_BEFORE_1'],[motion.second,'MOTION_BEFORE_2'],[base.logoReview.staticVerified?staticFrame:null,'STATIC_AFTER_REDUCE']];
        let lastNative=-1,lastRenderer=-1,earlyRegion;
        for(const [sample,role] of samples) {
          if(!sample)continue;
          try {
            const before=sample.before.logoProof,after=sample.after.logoProof;
            if(!before||!after||before.timeOrigin!==reduced.timeOrigin||after.timeOrigin!==reduced.timeOrigin||before.now<lastRenderer||after.now-start>=LIMIT||role.startsWith('MOTION')&&after.now>=reduced.now||role==='STATIC_AFTER_REDUCE'&&before.now<reduced.now)throw Error('unordered renderer');
            const frame=extractLogoFrame({shot:sample,before,after,role,reference});
            if(frame.bindingBefore.monotonicMs<lastNative)throw Error('unordered capture');
            if(role.startsWith('MOTION')&&frame.bindingAfter.monotonicMs>transition.bindingBefore.monotonicMs||role==='STATIC_AFTER_REDUCE'&&frame.bindingBefore.monotonicMs<transition.bindingAfter.monotonicMs)throw Error('unordered transition');
            if(role==='STATIC_AFTER_REDUCE') {
              if(!earlyRegion || ['width','height','dpr','scrollY'].some(k=>before[k]!==earlyRegion.proof[k]) || ['x','y','width','height'].some(k=>before.rect[k]!==earlyRegion.proof.rect[k]) || ['viewportWidth','viewportHeight','cropWidth','cropHeight','dpr'].some(k=>frame.geometry[k]!==earlyRegion.geometry[k]))throw Error('artwork region changed');
            } else if(!earlyRegion)earlyRegion={proof:before,geometry:frame.geometry};
            lastNative=frame.bindingAfter.monotonicMs;lastRenderer=after.now;frames.push(frame);
          } catch {/* A locally unqualified frame is never exported. */}
        }
        if(frames.length && transition.bindingBefore.monotonicMs<=transition.appliedMonotonicMs && transition.appliedMonotonicMs<=transition.bindingAfter.monotonicMs)logoReview={frames,transition};
      } catch {/* No private packet is emitted without positive scope and chronology. */}
    }
    if(selection==='motion-review' && scenario==='reduced-startup' && result.cleanup==='closed' && result.nativeBindingVerified===true && !base?.scopeInvalid && base?.startupReview) {
      const {sample,coverage,late}=base.startupReview,earlier=[];let selected;
      if(result.status==='blocked' && late && reference && sameIdentity(sample.bindingAfter,late.shot.bindingBefore) && sample.bindingAfter.monotonicMs<=late.shot.bindingBefore.monotonicMs) {
        try {
          const master=await staticMaster();
          for(let index=0;index<sample.candidates.length;index++) {
            const candidate=sample.candidates[index];
            try {
              const crop=compareStartupCandidate({candidate,lateShot:late.shot,before:late.before.logoProof,after:late.after.logoProof,reference,staticMaster:master});
              const lateCrop=extractLogoFrame({shot:late.shot,before:late.before.logoProof,after:late.after.logoProof,role:'STATIC_AFTER_REDUCE',reference});
              if(crop.sha256!==lateCrop.sha256)throw Error('crop digest differs');
              selected={selectedIndex:index,elapsedStartMs:candidate.elapsedStartMs,elapsedEndMs:candidate.elapsedEndMs,samplePhase:candidate.samplePhase};
              if(result.status==='blocked') {
                const frame={role:'PRESET_VISIBLE_SAMPLE',...crop,bindingBefore:sample.bindingBefore,bindingAfter:sample.bindingAfter,sample:{elapsedStartMs:candidate.elapsedStartMs,elapsedEndMs:candidate.elapsedEndMs,samplePhase:candidate.samplePhase}};
                logoReview={frames:[frame],startup:{...coverage,selectedIndex:index,earlier:[...earlier],lateStatic:{bindingBefore:late.shot.bindingBefore,bindingAfter:late.shot.bindingAfter,parentSha256:lateCrop.parentSha256,cropSha256:lateCrop.sha256}}};
              }
              break;
            } catch {/* A nonmatching or unqualified earlier image remains unknown. */}
            earlier.push('UNKNOWN');
          }
        } catch {/* No selection is inferred without the approved late static. */}
      }
      if(!selected)while(earlier.length<sample.candidates.length)earlier.push('UNKNOWN');
      ((result.evidence??={}).checkpoints??={}).startupLogoCoverage={...coverage,earlier,...(selected?{selected}:{})};
    }
    const diagnosticFrames=[];
    if(selection==='narrow-focus' && session && result.cleanup==='closed' && result.nativeBindingVerified===true && base?.timedCloseValid && !base.scopeInvalid && !base.timedInvalid && base.narrowCandidates?.length) {
      for(const role of ['create','save'])try {
        const candidates=base.narrowCandidates.filter(c=>c.role===role),candidate=candidates.find(c=>c.phase==='AS_TABBED')??candidates.find(c=>c.phase==='AFTER_SCROLL');
        if(!candidate)continue;
        const {shot,before,after,phase}=candidate,png=diagnosticNarrow(shot,before,after,role);
        diagnosticFrames.push({kind:'FOCUS_BANDS',stage:'NARROW_FOCUS',role:role.toUpperCase(),phase,png,sha256:createHash('sha256').update(png).digest('hex'),parentSha256:createHash('sha256').update(shot.png).digest('hex'),frameIndex:diagnosticFrames.length,bindingBefore:shot.bindingBefore,bindingAfter:shot.bindingAfter,geometry:{viewportWidth:before.width,viewportHeight:before.height,maskWidth:128,maskHeight:128},bracket:{before:before.now,after:after.now,timeOrigin:before.timeOrigin}});
      } catch {/* Optional diagnostics cannot change acceptance or expose raw pixels. */}
    }
    if(!['narrow-focus','create-observe'].includes(selection) && session && result.cleanup==='closed' && result.nativeBindingVerified===true && base?.timedCloseValid && !base.scopeInvalid && !base.timedInvalid && result.evidence?.checkpoints?.saveFocusPair===true && base.focusPair) {
      try {
        const {unfocused,focused}=base.focusPair;
        const make=(candidate,frameIndex,reference)=>{
          const {shot,before,state:after}=candidate,png=diagnosticFocus(shot,before,after,reference);
          return {kind:'FOCUS_BANDS',stage:'PAIRED_FOCUS',png,sha256:createHash('sha256').update(png).digest('hex'),parentSha256:createHash('sha256').update(shot.png).digest('hex'),frameIndex,bindingBefore:shot.bindingBefore,bindingAfter:shot.bindingAfter,geometry:{viewportWidth:before.width,viewportHeight:before.height,maskWidth:128,maskHeight:128},bracket:{before:before.now,after:after.now,timeOrigin:before.timeOrigin}};
        };
        const first=make(unfocused,0,{before:focused.before,after:focused.state}),second=make(focused,1);
        if(first.bracket.after>=second.bracket.before)throw Error('focus pair brackets unordered');
        diagnosticFrames.push(first,second);
      } catch {/* Optional review custody is withheld if either safe schematic cannot be formed. */}
    }
    if(!['narrow-focus','create-observe'].includes(selection) && !diagnosticFrames.length && result.status!=='pass' && session && result.cleanup==='closed' && result.nativeBindingVerified===true && base?.timedCloseValid && !base.scopeInvalid && !base.timedInvalid && !base.visualFailures?.has('OWNER_WINDOW') && !base.visualFailures?.has('NATIVE_VISIBILITY') && base.diagnosticCandidates?.length) {
      for(const candidate of base.diagnosticCandidates)try {
        const {kind,stage,shot,before,after}=candidate;
        if(kind!=='FOCUS_BANDS')continue;const png=diagnosticFocus(shot,before,after);
        diagnosticFrames.push({kind,stage,png,sha256:createHash('sha256').update(png).digest('hex'),parentSha256:createHash('sha256').update(shot.png).digest('hex'),frameIndex:diagnosticFrames.length,geometry:{viewportWidth:before.width,viewportHeight:before.height,maskWidth:128,maskHeight:128},bracket:{before:before.now,after:after.now,timeOrigin:before.timeOrigin}});
      } catch {/* No derivative is retained without a closed, bounded mask. */}
    }
    if(createReview) {
      // The common recorder owns validation, encryption, and one-outcome custody.
      await record(result,{createReview});
    } else if(logoReview) {
      // The common recorder owns validation, encryption, and one-outcome custody.
      await record(result,{logoReview});
    } else if(result.status==='pass'&&attachments?.artworkFrames) {
      let receipt;try{receipt=await record(result,attachments);}catch{/* The common one-outcome guard rejects any ambiguous second emission. */}
      if(receipt?.artworkFramesRetained!==true){keepPartial(result);result.status='blocked';result.reason='derived artwork evidence custody unavailable';await record(result);}
    } else await record(result,diagnosticFrames.length?{diagnosticFrames}:undefined);
  }
}
