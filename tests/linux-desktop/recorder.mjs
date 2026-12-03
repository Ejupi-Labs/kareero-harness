import { createHash } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import { lstat, readdir, writeFile, readFile, mkdir, mkdtemp, link, unlink, rmdir } from 'node:fs/promises';
import { join, dirname, isAbsolute } from 'node:path';
import {validateBinding,sameBinding} from './binding.mjs';

const hex=/^[a-f0-9]{64}$/;
const scenarios=new Set(['create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout']);
const fields=new Set(['clock','source','start','witnessInstalled','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput','timeOrigin','elapsedMs','composite','motionComposite','staticComposite','frames','before','after','sha256','geometry','viewport','width','height','x','y','crop','left','right','top','bottom','changed','orangeA','orangeB','paleA','paleB','preferenceSource','preferenceObservedAt','preferenceTimeOrigin','kind','method','nativeClient','baseline','visualWidth','visualHeight','clientWidth','scrollWidth','scrollBefore','scrollAfter','focusPixels','captureSha256','foreground','foregroundMatch','background','backgroundMatch','devicePixelRatio','timing','phase','initialElapsedMs','witnessElapsedMs','sampleIndex','capturesCompleted','sampleBeforeElapsedMs','sampleAfterElapsedMs','beforeInputElapsedMs','afterInputElapsedMs','ownerTiming','bindCount','bindTotalMs','bindMaxMs','captureMs','inputMs','startSessionMs','sessionRequestMs','initialAuditMs','reference','assetSha256','staticSha256','referenceFirst','referenceLast','matchDistance','exclusionDistance','foregroundSupport','backgroundSupport','x11Diagnostic','stage','topology','inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete','checkpoints','trustedCreateWithinLimit','editorTitleFocus','effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus']);
for(const key of ['visualFailures','effectiveReducedMotion','observedElapsedMs','animatedElementAbsent','staticElementVisible','startupMotionSetup','readbackBeforeLaunch','startupRendererReduced','staticPaint','restoredNoRestart','rootCaptureBound','textScale','setting','requested','observed','units','dpr','rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx','qualification','preCloseObservation'])fields.add(key);
for(const key of ['createInitial','createPointerAfterScroll','createKeyboardFocus','createKeyboardScroll','createFocusPainted','createTrustedEnter','saveFocusPair','restoreObservation','preference','motion'])fields.add(key);
for(const key of ['startupVisibleSample','armedBeforeLaunch','sampleCount','elapsedFromSessionRequestMs','samplePhase','staticPainted'])fields.add(key);
for(const key of ['focusObservations','create','save','asTabbed','afterScroll','registration','paint'])fields.add(key);
for(const key of ['startupLogoCoverage','attempts','counts','earlier','selected','selectedIndex','elapsedStartMs','elapsedEndMs','APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'])fields.add(key);
function digest(data){return createHash('sha256').update(data).digest('hex');}
function clean(value,depth=0){
  if(depth>8)throw Error('EVIDENCE_DEPTH');
  if(value===null||typeof value==='boolean')return value;
  if(typeof value==='number'){if(!Number.isFinite(value))throw Error('EVIDENCE_NUMBER');return value;}
  if(typeof value==='string'){if(value.length>128||(value!=='Xft/DPI'&&!(/^[A-Za-z0-9 _.,:-]+$/.test(value))))throw Error('EVIDENCE_STRING');return value;}
  if(Array.isArray(value)){if(value.length>8)throw Error('EVIDENCE_ARRAY');return value.map(v=>clean(v,depth+1));}
  if(!value||typeof value!=='object'||Buffer.isBuffer(value))throw Error('EVIDENCE_TYPE');
  const result={};for(const [key,v] of Object.entries(value)){if(fields.has(key))result[key]=clean(v,depth+1);}return result;
}
const phases=new Set(['initial','witness','sample-before','sample-capture','sample-after','pre-input','trusted-input','post-input','compare']);
const timingKeys=new Set(['source','phase','initialElapsedMs','witnessElapsedMs','sampleIndex','capturesCompleted','sampleBeforeElapsedMs','sampleAfterElapsedMs','beforeInputElapsedMs','afterInputElapsedMs']);
function validateTiming(t){
  if(!t||typeof t!=='object'||Array.isArray(t)||Object.keys(t).some(k=>!timingKeys.has(k)))throw Error('TIMING_INVALID');
  if(t.source!==undefined&&!['resource-start','navigation-start'].includes(t.source))throw Error('TIMING_INVALID');
  if(t.phase!==undefined&&!phases.has(t.phase))throw Error('TIMING_INVALID');
  for(const [k,v] of Object.entries(t)){
    if(k==='source'||k==='phase')continue;
    if(!Number.isFinite(v)||v<0||v>120000)throw Error('TIMING_INVALID');
    if(k==='sampleIndex'&&(!Number.isSafeInteger(v)||v>8))throw Error('TIMING_INVALID');
    if(k==='capturesCompleted'&&(!Number.isSafeInteger(v)||v>9))throw Error('TIMING_INVALID');
  }
  if(t.sampleBeforeElapsedMs!==undefined&&t.sampleAfterElapsedMs!==undefined&&t.sampleBeforeElapsedMs>t.sampleAfterElapsedMs)throw Error('TIMING_INVALID');
}
function validateOwnerTiming(t){
  const keys=['bindCount','bindTotalMs','bindMaxMs','captureMs','inputMs'];
  const optional=['startSessionMs','sessionRequestMs','initialAuditMs'];
  if(!t||typeof t!=='object'||Array.isArray(t)||Object.keys(t).some(k=>!keys.includes(k)&&!optional.includes(k))||keys.some(k=>!Object.hasOwn(t,k))||!Number.isSafeInteger(t.bindCount)||t.bindCount<0||t.bindCount>1000||[...keys.slice(1),...optional.filter(k=>Object.hasOwn(t,k))].some(k=>!Number.isFinite(t[k])||t[k]<0||t[k]>120000)||t.bindMaxMs>t.bindTotalMs)throw Error('OWNER_TIMING_INVALID');
}
function validateReference(r){
  const keys=['assetSha256','staticSha256','referenceFirst','referenceLast','matchDistance','exclusionDistance','foregroundSupport','backgroundSupport'];
  if(!r||typeof r!=='object'||Array.isArray(r)||Object.keys(r).sort().join()!==[...keys].sort().join()||
     r.assetSha256!=='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d'||r.staticSha256!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20'||
     !Number.isSafeInteger(r.referenceFirst)||!Number.isSafeInteger(r.referenceLast)||r.referenceFirst<1||r.referenceFirst>r.referenceLast||r.referenceLast>169||
     !Number.isFinite(r.matchDistance)||!Number.isFinite(r.exclusionDistance)||r.matchDistance<0||r.matchDistance>0.10||r.exclusionDistance<0.25||r.exclusionDistance>1||r.matchDistance>=r.exclusionDistance||
     !Number.isSafeInteger(r.foregroundSupport)||r.foregroundSupport<32||r.foregroundSupport>16384||!Number.isSafeInteger(r.backgroundSupport)||r.backgroundSupport<1024||r.backgroundSupport>16384||r.foregroundSupport+r.backgroundSupport<14746||r.foregroundSupport+r.backgroundSupport>16384)throw Error('ARTWORK_REFERENCE_INVALID');
}
function validateX11Diagnostic(x){
  const stages=['foreground-before','geometry','proof-before','capture','proof-after','proof-changed','foreground-after'];
  const phases=['UNAVAILABLE','OWNERSHIP','GEOMETRY','STACKING','CONTENT_CHILD'];
  if(!x||typeof x!=='object'||Array.isArray(x)||Object.keys(x).sort().join()!=='phase,stage,topology'||!stages.includes(x.stage)||!phases.includes(x.phase))throw Error('X11_DIAGNOSTIC_INVALID');
  if(x.topology===null)return;
  const t=x.topology,keys=['inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete'];
  if(!t||typeof t!=='object'||Array.isArray(t)||Object.keys(t).sort().join()!==[...keys].sort().join()||
     keys.slice(0,-1).some(k=>!Number.isSafeInteger(t[k])||t[k]<0||t[k]>256)||typeof t.complete!=='boolean'||
     t.intersecting>t.inspected||t.full+t.partial!==t.intersecting||t.sameClient+t.otherClient+t.ownershipUnknown>t.full)throw Error('X11_DIAGNOSTIC_INVALID');
}
function validateCheckpoints(c,scenario,timing){
  const motion=['trustedCreateWithinLimit'],layout=['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','createInitial','createPointerAfterScroll','createKeyboardFocus','createKeyboardScroll','createFocusPainted','createTrustedEnter','saveFocusPair','focusObservations'],extra=['effectiveReducedMotion','startupMotionSetup','startupRendererReduced','staticPaint','restoredNoRestart','rootCaptureBound','textScale','editorTitleFocus','restoreObservation','startupVisibleSample','startupLogoCoverage'];
  if(!c||typeof c!=='object'||Array.isArray(c)||Object.keys(c).some(k=>!motion.includes(k)&&!layout.includes(k)&&!extra.includes(k)))throw Error('CHECKPOINT_INVALID');
  for(const [k,v] of Object.entries(c)){
    if(motion.includes(k)&&scenario!=='create-during-entrance')throw Error('CHECKPOINT_INVALID');
    if(layout.includes(k)&&!['minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario)&&!(k==='trustedKeyboard'&&scenario==='reduced-startup'))throw Error('CHECKPOINT_INVALID');
    if(k==='effectiveReducedMotion'){
      if(scenario!=='reduce-during-entrance'||!v||Object.keys(v).sort().join()!=='animatedElementAbsent,observedElapsedMs,source,staticElementVisible'||v.source!=='gtk-xsettings'||v.animatedElementAbsent!==true||v.staticElementVisible!==true||!Number.isFinite(v.observedElapsedMs)||v.observedElapsedMs<0||v.observedElapsedMs>=4500||v.observedElapsedMs!==timing?.afterInputElapsedMs||!Number.isFinite(timing?.sampleAfterElapsedMs)||timing.sampleAfterElapsedMs>v.observedElapsedMs)throw Error('CHECKPOINT_INVALID');
      continue;
    }
    if(k==='startupMotionSetup'){if(scenario!=='reduced-startup'||!v||Object.keys(v).sort().join()!=='readbackBeforeLaunch,source'||v.source!=='gtk-xsettings'||v.readbackBeforeLaunch!==true)throw Error('CHECKPOINT_INVALID');continue}
    if(k==='textScale'){validateScale(v,scenario);continue}
    if(k==='startupVisibleSample'){
      if(scenario!=='reduced-startup'||!v||Object.keys(v).sort().join()!=='armedBeforeLaunch,elapsedFromSessionRequestMs,sampleCount,samplePhase,source,staticPainted'||v.source!=='x11-root-prelaunch-sampled'||v.armedBeforeLaunch!==true||v.staticPainted!==true||!Number.isSafeInteger(v.sampleCount)||v.sampleCount<1||v.sampleCount>8||!Number.isFinite(v.elapsedFromSessionRequestMs)||v.elapsedFromSessionRequestMs<0||v.elapsedFromSessionRequestMs>30000||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(v.samplePhase))throw Error('CHECKPOINT_INVALID');
      continue;
    }
    if(k==='startupLogoCoverage'){
      const countKeys=['APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'];
      if(scenario!=='reduced-startup'||!v||typeof v!=='object'||Array.isArray(v)||Object.keys(v).some(key=>!['source','armedBeforeLaunch','attempts','counts','earlier','selected'].includes(key))||!['source','armedBeforeLaunch','attempts','counts','earlier'].every(key=>Object.hasOwn(v,key))||v.source!=='x11-root-prelaunch-sampled'||v.armedBeforeLaunch!==true||!Number.isSafeInteger(v.attempts)||v.attempts<1||v.attempts>120||!v.counts||typeof v.counts!=='object'||Array.isArray(v.counts)||Object.keys(v.counts).sort().join()!==[...countKeys].sort().join()||countKeys.some(key=>!Number.isSafeInteger(v.counts[key])||v.counts[key]<0)||countKeys.reduce((n,key)=>n+v.counts[key],0)!==v.attempts||v.counts.ELIGIBLE>3||!Array.isArray(v.earlier)||v.earlier.length>v.counts.ELIGIBLE||v.earlier.some(x=>!['BLANK','UNKNOWN'].includes(x)))throw Error('CHECKPOINT_INVALID');
      if(Object.hasOwn(v,'selected')){const s=v.selected;if(!s||typeof s!=='object'||Array.isArray(s)||Object.keys(s).sort().join()!=='elapsedEndMs,elapsedStartMs,samplePhase,selectedIndex'||!Number.isSafeInteger(s.selectedIndex)||s.selectedIndex!==v.earlier.length||s.selectedIndex>2||s.selectedIndex>=v.counts.ELIGIBLE||![s.elapsedStartMs,s.elapsedEndMs].every(Number.isFinite)||s.elapsedStartMs<0||s.elapsedEndMs<s.elapsedStartMs||s.elapsedEndMs>30000||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(s.samplePhase))throw Error('CHECKPOINT_INVALID')}
      continue;
    }
    if(k==='focusObservations'){
      if(scenario!=='narrow-keyboard-layout'||!v||typeof v!=='object'||Array.isArray(v)||Object.keys(v).some(role=>!['create','save'].includes(role)))throw Error('CHECKPOINT_INVALID');
      for(const role of Object.values(v)){
        if(!role||typeof role!=='object'||Array.isArray(role)||!Object.hasOwn(role,'asTabbed')||Object.keys(role).some(key=>!['asTabbed','afterScroll'].includes(key)))throw Error('CHECKPOINT_INVALID');
        for(const state of Object.values(role))if(!state||Object.keys(state).sort().join()!=='geometry,paint,registration'||!['FULLY_VISIBLE','CLIPPED','OUTSIDE','UNKNOWN'].includes(state.geometry)||!['VERIFIED','UNAVAILABLE'].includes(state.registration)||!['VISIBLE','EXPECTED_OUTLINE_NOT_CONFIRMED','UNAVAILABLE'].includes(state.paint)||(state.registration==='VERIFIED'&&state.geometry!=='FULLY_VISIBLE')||(state.paint!=='UNAVAILABLE'&&(state.registration!=='VERIFIED'||state.geometry!=='FULLY_VISIBLE')))throw Error('CHECKPOINT_INVALID');
      }continue;
    }
    if(k==='editorTitleFocus'&&!['create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario))throw Error('CHECKPOINT_INVALID');
    if(k==='createInitial'||k==='createPointerAfterScroll'){if(!['BELOW_FOLD','ABOVE_FOLD','CLIPPED','VISIBLE_HIT','VISIBLE_OBSTRUCTED','UNKNOWN'].includes(v))throw Error('CHECKPOINT_INVALID');continue}
    if(k==='restoreObservation'){
      if(scenario!=='reduce-during-entrance'||!v||Object.keys(v).sort().join()!=='elapsedMs,motion,preference,source'||v.source!=='gtk-xsettings'||!Number.isFinite(v.elapsedMs)||v.elapsedMs<0||v.elapsedMs>120000||!['NO_PREFERENCE','NOT_OBSERVED'].includes(v.preference)||!['STATIC_NO_RESTART','RESTARTED','NOT_OBSERVED'].includes(v.motion)||(v.preference==='NO_PREFERENCE'&&v.elapsedMs>1500)||(v.motion!=='NOT_OBSERVED'&&v.preference!=='NO_PREFERENCE'))throw Error('CHECKPOINT_INVALID');
      continue;
    }
    if(k==='startupRendererReduced'&&scenario!=='reduced-startup'||k==='staticPaint'&&!['reduced-startup','reduce-during-entrance'].includes(scenario)||k==='restoredNoRestart'&&scenario!=='reduce-during-entrance'||k==='rootCaptureBound'&&!['minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario))throw Error('CHECKPOINT_INVALID');
    if(k==='effectiveViewport'){
      if(!v||typeof v!=='object'||Array.isArray(v)||Object.keys(v).sort().join()!=='height,width'||!Number.isSafeInteger(v.width)||!Number.isSafeInteger(v.height)||v.width<1||v.height<1||v.width>4096||v.height>4096)throw Error('CHECKPOINT_INVALID');
    }else if(v!==true)throw Error('CHECKPOINT_INVALID');
  }
}
function validateScale(s,scenario){
  const keys=['source','setting','requested','observed','units','nativeClient','before','after','qualification'],metrics=['width','height','dpr','rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx'];
  if(scenario!=='narrow-keyboard-layout'||!s||Object.keys(s).sort().join()!==keys.sort().join()||s.source!=='gtk-xsettings'||s.setting!=='Xft/DPI'||s.requested!==196608||s.observed!==196608||s.units!=='dpi-times-1024'||s.nativeClient?.width!==600||s.nativeClient?.height!==480||Object.keys(s.nativeClient||{}).sort().join()!=='height,width'||!['TEXT_200','NARROWER_CSS','NOT_EFFECTIVE'].includes(s.qualification))throw Error('TEXT_SCALE_INVALID');
  for(const p of [s.before,s.after])if(!p||Object.keys(p).sort().join()!==[...metrics].sort().join()||metrics.some(k=>!Number.isFinite(p[k])||p[k]<=0||p[k]>10000))throw Error('TEXT_SCALE_INVALID');
  if(s.qualification==='TEXT_200'&&!['rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx'].every(k=>s.after[k]>=2*s.before[k]))throw Error('TEXT_SCALE_INVALID');
  if(s.qualification==='NARROWER_CSS'&&!(s.after.width<600&&s.after.width<s.before.width))throw Error('TEXT_SCALE_INVALID');
}
export function validateMotionEvidence(result,frames){
  const e=result.evidence,composite=result.scenario==='create-during-entrance'?e?.composite:e?.motionComposite;
  const kind=composite?.kind,count=kind==='asset-matched-intermediate'?1:kind==='distinct-pair'?2:0;
  if(!count||!Array.isArray(frames)||frames.length!==count||!Array.isArray(composite.frames)||composite.frames.length!==count||!Number.isFinite(composite.start)||composite.start<0)throw Error('ARTWORK_METADATA_INVALID');
  if(count===1)validateReference(composite.reference);else if(composite.reference!==undefined)throw Error('ARTWORK_REFERENCE_INVALID');
  for(const parent of composite.frames){
    if(!parent||!Number.isFinite(parent.before)||!Number.isFinite(parent.after)||!Number.isFinite(parent.timeOrigin)||parent.timeOrigin<0||parent.before<composite.start||parent.before>parent.after||parent.after-composite.start>=4500||!hex.test(parent.sha256))throw Error('ARTWORK_DEADLINE_INVALID');
    const g=parent.geometry,v=parent.viewport;
    if(parent.source!=='approved-animated-artwork'||!g||!v||['x','y','width','height'].some(k=>!Number.isFinite(g[k]))||['width','height'].some(k=>!Number.isFinite(v[k]))||g.x<0||g.y<0||g.width<=0||g.height<=0||v.width<=0||v.height<=0||v.width>10000||v.height>10000||g.x+g.width>v.width||g.y+g.height>v.height)throw Error('ARTWORK_METADATA_INVALID');
  }
  if(count===2&&(composite.frames[0].timeOrigin!==composite.frames[1].timeOrigin||composite.frames[0].after>composite.frames[1].before))throw Error('ARTWORK_METADATA_INVALID');
  if(result.scenario==='create-during-entrance'){
    const c=e.clock,last=composite.frames.at(-1);
    if(!c||c.start!==composite.start||c.timeOrigin!==last.timeOrigin||!Number.isFinite(c.beforeInput)||last.after>c.beforeInput||
       !Number.isFinite(c.pointerEvent)||!Number.isFinite(c.pointerListener)||!Number.isFinite(c.clickEvent)||!Number.isFinite(c.clickListener)||!Number.isFinite(c.afterInput)||
       c.beforeInput>c.pointerEvent||c.pointerEvent>c.clickEvent||c.pointerEvent>c.pointerListener||c.clickEvent>c.clickListener||c.pointerListener>c.clickListener||c.clickListener>c.afterInput||c.clickListener-composite.start>=4500)throw Error('ARTWORK_DEADLINE_INVALID');
  }else if(result.scenario==='reduce-during-entrance'){
    if(!Number.isFinite(e.elapsedMs)||e.elapsedMs<0||e.elapsedMs>=4500||!Number.isFinite(composite.preferenceObservedAt)||composite.preferenceTimeOrigin!==composite.frames.at(-1).timeOrigin||composite.frames.at(-1).after>composite.preferenceObservedAt||Math.abs(composite.preferenceObservedAt-composite.start-e.elapsedMs)>0.000001)throw Error('ARTWORK_DEADLINE_INVALID');
  }else throw Error('ARTWORK_SCOPE_INVALID');
  return {kind,count,composite};
}
function crc32(bytes){let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1));}return (c^0xffffffff)>>>0;}
function validatePng(png,diagnosticKind=null){
  if(!Buffer.isBuffer(png)||png.length>16384||png.length<45||png.subarray(0,8).toString('hex')!=='89504e470d0a1a0a')throw Error('ARTWORK_PNG_INVALID');
  let at=8,phase=0,raw;const data=[];
  while(at+12<=png.length){
    const n=png.readUInt32BE(at),end=at+12+n;if(end>png.length)throw Error('ARTWORK_PNG_INVALID');
    const name=png.toString('ascii',at+4,at+8),part=png.subarray(at+8,at+8+n);
    if(crc32(png.subarray(at+4,at+8+n))!==png.readUInt32BE(at+8+n))throw Error('ARTWORK_PNG_INVALID');
    if(name==='IHDR'&&phase===0){if(n!==13||part.readUInt32BE(0)!==128||part.readUInt32BE(4)!==128||part[8]!==8||part[9]!==2||part[10]||part[11]||part[12])throw Error('ARTWORK_PNG_INVALID');phase=1;}
    else if(name==='IDAT'&&phase===1){data.push(part);}
    else if(name==='IEND'&&phase===1&&n===0&&data.length&&end===png.length){phase=2;at=end;break;}
    else throw Error('ARTWORK_PNG_INVALID');
    at=end;
  }
  if(phase!==2||at!==png.length)throw Error('ARTWORK_PNG_INVALID');
  const row=128*3+1;raw=inflateSync(Buffer.concat(data),{maxOutputLength:row*128});if(raw.length!==row*128)throw Error('ARTWORK_PNG_INVALID');
  let cream=0,orange=0;const focusTiles=[[28,12],[56,12],[84,12],[28,100],[56,100],[84,100],[12,28],[12,56],[12,84],[100,28],[100,56],[100,84]],tileColors=new Map();
  for(let y=0;y<128;y++){if(raw[y*row]!==0)throw Error('ARTWORK_PNG_INVALID');for(let x=0;x<128;x++){
    const i=y*row+1+x*3,r=raw[i],g=raw[i+1],b=raw[i+2];
    const color=`${r},${g},${b}`;
    if(diagnosticKind==='FOCUS_BANDS'){
      if(!['21,78,117','96,96,96'].includes(color))throw Error('ARTWORK_COLOR_INVALID');
      const tile=focusTiles.findIndex(([tx,ty])=>x>=tx&&x<tx+16&&y>=ty&&y<ty+16);
      if(tile<0&&color!=='96,96,96'||tile>=0&&tileColors.has(tile)&&tileColors.get(tile)!==color)throw Error('ARTWORK_MASK_INVALID');
      if(tile>=0)tileColors.set(tile,color);
    }else if(r===255&&g===225&&b===203)cream++;else if(r===212&&g===92&&b===47)orange++;else if(diagnosticKind&&color==='96,96,96'){}else throw Error('ARTWORK_COLOR_INVALID');
  }}
  if(!diagnosticKind&&(!cream||!orange))throw Error('ARTWORK_COLOR_INVALID');
}
export function validateDiagnosticPng(png,kind){if(kind!=='FOCUS_BANDS')throw Error('DIAGNOSTIC_KIND_INVALID');validatePng(png,kind)}
const logoNames={MOTION_BEFORE_1:'motion-before-1.png',MOTION_BEFORE_2:'motion-before-2.png',STATIC_AFTER_REDUCE:'static-after-reduce.png',PRESET_VISIBLE_SAMPLE:'preset-visible-sample.png'};
export function validateLogoPng(png,width,height){
  if(!Buffer.isBuffer(png)||png.length<45||png.length>262144||png.subarray(0,8).toString('hex')!=='89504e470d0a1a0a'||!Number.isSafeInteger(width)||width<1||width>256||width!==height)throw Error('LOGO_PNG_INVALID');
  let at=8,phase=0;const data=[];
  while(at+12<=png.length){const n=png.readUInt32BE(at),end=at+12+n;if(end>png.length)throw Error('LOGO_PNG_INVALID');const name=png.toString('ascii',at+4,at+8),p=png.subarray(at+8,at+8+n);if(crc32(png.subarray(at+4,at+8+n))!==png.readUInt32BE(at+8+n))throw Error('LOGO_PNG_INVALID');
    if(name==='IHDR'&&phase===0&&n===13&&p.readUInt32BE(0)===width&&p.readUInt32BE(4)===height&&p[8]===8&&p[9]===2&&!p[10]&&!p[11]&&!p[12])phase=1;
    else if(name==='IDAT'&&phase===1)data.push(p);
    else if(name==='IEND'&&phase===1&&n===0&&data.length&&end===png.length){phase=2;at=end;break}else throw Error('LOGO_PNG_INVALID');at=end;
  }
  if(phase!==2||at!==png.length)throw Error('LOGO_PNG_INVALID');const row=width*3+1,raw=inflateSync(Buffer.concat(data),{maxOutputLength:row*height});if(raw.length!==row*height)throw Error('LOGO_PNG_INVALID');for(let y=0;y<height;y++)if(raw[y*row]!==0)throw Error('LOGO_PNG_INVALID');
}
export function validateCreatePng(png,width,height){
  if(!Buffer.isBuffer(png)||png.length<45||png.length>410000||png.subarray(0,8).toString('hex')!=='89504e470d0a1a0a'||!Number.isSafeInteger(width)||width<1||width>512||!Number.isSafeInteger(height)||height<1||height>256)throw Error('CREATE_PNG_INVALID');
  let at=8,phase=0;const data=[];
  while(at+12<=png.length){const n=png.readUInt32BE(at),end=at+12+n;if(end>png.length)throw Error('CREATE_PNG_INVALID');const name=png.toString('ascii',at+4,at+8),p=png.subarray(at+8,at+8+n);if(crc32(png.subarray(at+4,at+8+n))!==png.readUInt32BE(at+8+n))throw Error('CREATE_PNG_INVALID');
    if(name==='IHDR'&&phase===0&&n===13&&p.readUInt32BE(0)===width&&p.readUInt32BE(4)===height&&p[8]===8&&p[9]===2&&!p[10]&&!p[11]&&!p[12])phase=1;
    else if(name==='IDAT'&&phase===1&&n>0&&data.length<64)data.push(p);
    else if(name==='IEND'&&phase===1&&n===0&&data.length&&end===png.length){phase=2;at=end;break}else throw Error('CREATE_PNG_INVALID');at=end;
  }
  if(phase!==2||at!==png.length)throw Error('CREATE_PNG_INVALID');const row=width*3+1,compressed=Buffer.concat(data),inflated=inflateSync(compressed,{maxOutputLength:row*height,info:true}),raw=inflated.buffer;if(inflated.engine.bytesWritten!==compressed.length||raw.length!==row*height)throw Error('CREATE_PNG_INVALID');for(let y=0;y<height;y++)if(raw[y*row]!==0)throw Error('CREATE_PNG_INVALID');
}
export function validateCreateReview(result,frame,artifactSha256){
  if(!result||result.scenario!=='narrow-keyboard-layout'||result.status!=='blocked'||result.cleanup!=='closed'||result.nativeBindingVerified!==true||!frame||Object.keys(frame).sort().join()!=='bindingAfter,bindingBefore,bracket,geometry,naturalScroll,parentSha256,png,role,sha256'||frame.role!=='CREATE_AS_TABBED'||typeof frame.naturalScroll!=='boolean'||!hex.test(frame.sha256)||!hex.test(frame.parentSha256)||digest(frame.png)!==frame.sha256)throw Error('CREATE_REVIEW_INVALID');
  const c=result.evidence?.checkpoints,s=c?.textScale;if(c?.createKeyboardFocus!==true||c?.effectiveViewport?.width!==300||c?.effectiveViewport?.height!==240||s?.nativeClient?.width!==600||s?.nativeClient?.height!==480||s?.after?.width!==300||s?.after?.height!==240||s?.after?.dpr!==2||!['NARROWER_CSS','TEXT_200'].includes(s?.qualification)||frame.naturalScroll!==(c?.createKeyboardScroll===true))throw Error('CREATE_REVIEW_INVALID');
  const g=frame.geometry,edges=['TOP','RIGHT','BOTTOM','LEFT'];if(!g||Object.keys(g).sort().join()!=='clippedEdges,cropHeight,cropWidth,dpr,viewportHeight,viewportWidth'||g.viewportWidth!==300||g.viewportHeight!==240||g.dpr!==2||!Array.isArray(g.clippedEdges)||g.clippedEdges.some((v,i)=>!edges.includes(v)||(i>0&&edges.indexOf(v)<=edges.indexOf(g.clippedEdges[i-1]))))throw Error('CREATE_REVIEW_INVALID');
  validateCreatePng(frame.png,g.cropWidth,g.cropHeight);
  const b=frame.bracket;if(!b||Object.keys(b).sort().join()!=='after,before,tabAt,timeOrigin'||![b.tabAt,b.before,b.after,b.timeOrigin].every(n=>Number.isFinite(n)&&n>=0)||b.tabAt>b.before||b.before>b.after||b.after>120000)throw Error('CREATE_REVIEW_INVALID');
  const before=validateBinding(frame.bindingBefore,artifactSha256),after=validateBinding(frame.bindingAfter,artifactSha256);if(before.profileId!=='narrow-keyboard-layout'||!sameBinding(before,after))throw Error('CREATE_REVIEW_INVALID');
  return {role:frame.role,sha256:frame.sha256,parentSha256:frame.parentSha256,geometry:g,timing:{tabAtMs:b.tabAt,beforeMs:b.before,afterMs:b.after},naturalScroll:frame.naturalScroll};
}
export function validateLogoReview(result,review,artifactSha256){
  if(!result||!['reduce-during-entrance','reduced-startup'].includes(result.scenario)||!(result.scenario==='reduce-during-entrance'?['blocked','fail']:['blocked']).includes(result.status)||result.cleanup!=='closed'||result.nativeBindingVerified!==true||!review||typeof review!=='object'||!Array.isArray(review.frames)||review.frames.length<1||review.frames.length>(result.scenario==='reduce-during-entrance'?3:1))throw Error('LOGO_REVIEW_INVALID');
  const live=result.scenario==='reduce-during-entrance',expected=live?'frames,transition':'frames,startup';if(Object.keys(review).sort().join()!==expected)throw Error('LOGO_REVIEW_INVALID');
  const roles=live?['MOTION_BEFORE_1','MOTION_BEFORE_2','STATIC_AFTER_REDUCE']:['PRESET_VISIBLE_SAMPLE'];let priorRole=-1,priorNative=null,priorRenderer=-1,origin=null,priorGeometry=null;const metadata=[];
  const checkPair=(a,b)=>{const before=validateBinding(a,artifactSha256),after=validateBinding(b,artifactSha256);if(before.profileId!==result.scenario||!sameBinding(before,after))throw Error('LOGO_BINDING_INVALID');return {before,after}};
  let transition;
  if(live){const t=review.transition;if(!t||Object.keys(t).sort().join()!=='appliedMonotonicMs,bindingAfter,bindingBefore'||!Number.isFinite(t.appliedMonotonicMs))throw Error('LOGO_REVIEW_INVALID');transition=checkPair(t.bindingBefore,t.bindingAfter);if(t.appliedMonotonicMs<transition.before.monotonicMs||t.appliedMonotonicMs>transition.after.monotonicMs||result.evidence?.checkpoints?.effectiveReducedMotion?.animatedElementAbsent!==true)throw Error('LOGO_REVIEW_INVALID')}
  for(const f of review.frames){
    const keys=live?'bindingAfter,bindingBefore,bracket,geometry,parentSha256,png,role,sha256':'bindingAfter,bindingBefore,geometry,parentSha256,png,role,sample,sha256';
    if(!f||Object.keys(f).sort().join()!==keys||!roles.includes(f.role)||roles.indexOf(f.role)<=priorRole||!hex.test(f.sha256)||!hex.test(f.parentSha256)||digest(f.png)!==f.sha256)throw Error('LOGO_REVIEW_INVALID');priorRole=roles.indexOf(f.role);
    const g=f.geometry;if(!g||Object.keys(g).sort().join()!=='cropHeight,cropWidth,dpr,viewportHeight,viewportWidth'||![g.viewportWidth,g.viewportHeight,g.dpr].every(n=>Number.isFinite(n)&&n>0&&n<=4096)||!Number.isSafeInteger(g.cropWidth)||g.cropWidth!==g.cropHeight||g.cropWidth>256)throw Error('LOGO_REVIEW_INVALID');validateLogoPng(f.png,g.cropWidth,g.cropHeight);
    if(live&&priorGeometry&&Object.keys(g).some(k=>g[k]!==priorGeometry[k]))throw Error('LOGO_REVIEW_INVALID');priorGeometry=g;
    const pair=checkPair(f.bindingBefore,f.bindingAfter);if(priorNative&&!sameBinding(priorNative,pair.before))throw Error('LOGO_BINDING_INVALID');priorNative=pair.after;
    if(live){const b=f.bracket;if(!b||Object.keys(b).sort().join()!=='after,before,timeOrigin'||![b.before,b.after,b.timeOrigin].every(n=>Number.isFinite(n)&&n>=0)||b.before>b.after||b.after>120000||b.before<priorRenderer||(origin!==null&&origin!==b.timeOrigin))throw Error('LOGO_REVIEW_INVALID');origin=b.timeOrigin;priorRenderer=b.after;if(f.role.startsWith('MOTION')&&!sameBinding(pair.after,transition.before)||f.role==='STATIC_AFTER_REDUCE'&&(!sameBinding(transition.after,pair.before)||result.evidence?.checkpoints?.staticPaint!==true))throw Error('LOGO_REVIEW_INVALID')}
    else {const s=f.sample;if(!s||Object.keys(s).sort().join()!=='elapsedEndMs,elapsedStartMs,samplePhase'||![s.elapsedStartMs,s.elapsedEndMs].every(Number.isFinite)||s.elapsedStartMs<0||s.elapsedEndMs<s.elapsedStartMs||s.elapsedEndMs>30000||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(s.samplePhase))throw Error('LOGO_REVIEW_INVALID')}
    metadata.push({role:f.role,sha256:f.sha256,parentSha256:f.parentSha256,geometry:g,...(!live?{sample:f.sample}:{})});
  }
  if(!live){const s=review.startup,c=result.evidence?.checkpoints?.startupLogoCoverage,f=review.frames[0];if(!s||Object.keys(s).sort().join()!=='armedBeforeLaunch,attempts,counts,earlier,lateStatic,selectedIndex,source'||!c||s.source!==c.source||s.armedBeforeLaunch!==true||s.attempts!==c.attempts||JSON.stringify(s.counts)!==JSON.stringify(c.counts)||JSON.stringify(s.earlier)!==JSON.stringify(c.earlier)||s.selectedIndex!==c.selected?.selectedIndex||JSON.stringify(f.sample)!==JSON.stringify({elapsedStartMs:c.selected?.elapsedStartMs,elapsedEndMs:c.selected?.elapsedEndMs,samplePhase:c.selected?.samplePhase}))throw Error('LOGO_REVIEW_INVALID');const late=s.lateStatic;if(!late||Object.keys(late).sort().join()!=='bindingAfter,bindingBefore,cropSha256,parentSha256'||!hex.test(late.parentSha256)||late.cropSha256!==f.sha256)throw Error('LOGO_REVIEW_INVALID');const p=checkPair(late.bindingBefore,late.bindingAfter);if(!sameBinding(priorNative,p.before))throw Error('LOGO_BINDING_INVALID')}
  return metadata;
}
export function validatePairedFocusBindings(frames,artifactSha256,scenario,{allowSameSchematic=false}={}){
  if(!Array.isArray(frames)||frames.length!==2)throw Error('DIAGNOSTIC_BINDING_INVALID');
  let previous;
  for(const f of frames){const before=validateBinding(f?.bindingBefore,artifactSha256),after=validateBinding(f?.bindingAfter,artifactSha256);if(before.profileId!==scenario||!sameBinding(before,after)||(previous&&!sameBinding(previous,before)))throw Error('DIAGNOSTIC_BINDING_INVALID');previous=after}
  if(frames[0].bracket.timeOrigin!==frames[1].bracket.timeOrigin||frames[0].bracket.after>=frames[1].bracket.before||['viewportWidth','viewportHeight','maskWidth','maskHeight'].some(k=>frames[0].geometry[k]!==frames[1].geometry[k])||frames[0].parentSha256===frames[1].parentSha256||(!allowSameSchematic&&frames[0].sha256===frames[1].sha256))throw Error('DIAGNOSTIC_METADATA_INVALID');
}
export function validateNarrowFocusFrame(frame,result,artifactSha256){
  if(result?.scenario!=='narrow-keyboard-layout'||!['CREATE','SAVE'].includes(frame?.role)||!['AS_TABBED','AFTER_SCROLL'].includes(frame?.phase))throw Error('DIAGNOSTIC_METADATA_INVALID');
  const observation=result.evidence?.checkpoints?.focusObservations?.[frame.role.toLowerCase()]?.[frame.phase==='AS_TABBED'?'asTabbed':'afterScroll'];
  if(observation?.geometry!=='FULLY_VISIBLE'||observation?.registration!=='VERIFIED'||!['VISIBLE','EXPECTED_OUTLINE_NOT_CONFIRMED'].includes(observation?.paint))throw Error('DIAGNOSTIC_METADATA_INVALID');
  const before=validateBinding(frame.bindingBefore,artifactSha256),after=validateBinding(frame.bindingAfter,artifactSha256);
  if(before.profileId!==result.scenario||!sameBinding(before,after))throw Error('DIAGNOSTIC_BINDING_INVALID');
}

// Link only verified staged files into an exclusively created leaf. If a
// promotion fails, remove only links still matching this owned leaf and stage.
// Unaccounted membership or changed identity leaves custody unknown.
export async function promoteArtwork(stage,leaf,names){
  await mkdir(leaf,{mode:0o700});
  const identity=await lstat(leaf),linked=[];
  try{
    for(const name of names){
      const src=join(stage,name),dst=join(leaf,name),original=await lstat(src);
      if(!original.isFile()||original.isSymbolicLink())throw Error('ARTWORK_FILE_INVALID');
      await link(src,dst);linked.push({name,dev:original.dev,ino:original.ino});
      const current=await lstat(dst);
      if(!current.isFile()||current.isSymbolicLink()||current.dev!==original.dev||current.ino!==original.ino)throw Error('ARTWORK_CUSTODY_UNKNOWN');
    }
  }catch(error){
    try{
      const current=await lstat(leaf),actual=await readdir(leaf);
      if(!current.isDirectory()||current.isSymbolicLink()||current.dev!==identity.dev||current.ino!==identity.ino||actual.length!==linked.length||actual.some(name=>!linked.some(x=>x.name===name)))throw Error();
      for(const item of linked){const p=join(leaf,item.name),st=await lstat(p);if(!st.isFile()||st.isSymbolicLink()||st.dev!==item.dev||st.ino!==item.ino)throw Error();await unlink(p)}
      await rmdir(leaf);
    }catch{throw Error('ARTWORK_CUSTODY_UNKNOWN')}
    throw error;
  }
}

// Visual output directory is a fresh private leaf chosen by the supervisor.
// Parent image digests are source-correlated by the reviewed displayChecks producer; this
// sink does not claim to reconstruct the source screenshot from a derivative.
export function createRecorder({artifactSha256,visualDirectory,diagnosticDirectory,logoDirectory,createDirectory,emit=console.log}){
  if(!hex.test(artifactSha256)||typeof emit!=='function')throw Error('RECORDER_CONFIG');
  const retained=new Set(),diagnosticRetained=new Set(),outcomes=new Map();
  return async function record(result,options={}){
    if(!result||!scenarios.has(result.scenario)||!['pass','fail','blocked'].includes(result.status))throw Error('RESULT_INVALID');
    if(outcomes.has(result.scenario))throw Error('RESULT_ALREADY_COMMITTED_OR_UNKNOWN');
    if(result.artifactSha256!==undefined&&result.artifactSha256!==artifactSha256)throw Error('ARTIFACT_CHANGED');
    const out={scenario:result.scenario,status:result.status,cleanup:['closed','not-opened','closed-during-start','unconfirmed','withheld'].includes(result.cleanup)?result.cleanup:'unknown',artifactSha256};
    if(result.nativeBindingVerified===true)out.nativeBindingVerified=true;
    if(result.reason!==undefined)out.reason=typeof result.reason==='string'&&/^[A-Za-z][A-Za-z0-9 _.,:'-]{0,159}$/.test(result.reason)?result.reason:'CASE_NOT_QUALIFIED';
    if(result.evidence!==undefined){
      if(result.evidence?.checkpoints&&Object.keys(result.evidence.checkpoints).length&&(result.cleanup!=='closed'||result.nativeBindingVerified!==true))throw Error('CHECKPOINT_LIFECYCLE_INVALID');
      if(result.evidence?.timing!==undefined)validateTiming(result.evidence.timing);
      if(result.evidence?.ownerTiming!==undefined)validateOwnerTiming(result.evidence.ownerTiming);
      if(result.evidence?.x11Diagnostic!==undefined)validateX11Diagnostic(result.evidence.x11Diagnostic);
      if(result.evidence?.checkpoints!==undefined)validateCheckpoints(result.evidence.checkpoints,result.scenario,result.evidence.timing);
      if(result.evidence?.preCloseObservation!==undefined){
        const p=result.evidence.preCloseObservation,keys=Object.keys(p||{});
        if(result.status!=='blocked'||result.cleanup!=='unconfirmed'||result.nativeBindingVerified===true||!p||keys.some(k=>!['qualification','checkpoints','focusPixels'].includes(k))||p.qualification!=='LIVE_BOUND_CLOSE_UNCONFIRMED'||!p.checkpoints||typeof p.checkpoints!=='object'||Array.isArray(p.checkpoints)||(!Object.keys(p.checkpoints).length&&p.focusPixels===undefined)||result.evidence.checkpoints!==undefined||result.evidence.focusPixels!==undefined||options.artworkFrames!==undefined||options.diagnosticFrames!==undefined)throw Error('PRECLOSE_OBSERVATION_INVALID');
        validateCheckpoints(p.checkpoints,result.scenario,result.evidence.timing);
        const allowedPre={ 'create-during-entrance':['trustedCreateWithinLimit','editorTitleFocus'],'reduced-startup':['startupMotionSetup','startupRendererReduced','staticPaint','trustedKeyboard'],'reduce-during-entrance':['effectiveReducedMotion','staticPaint','restoredNoRestart'],'minimum-keyboard-layout':['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound'],'narrow-keyboard-layout':['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound','textScale']}[result.scenario]||[];
        if(Object.keys(p.checkpoints).some(k=>!allowedPre.includes(k)))throw Error('PRECLOSE_OBSERVATION_INVALID');
        if(p.focusPixels!==undefined&&(!['minimum-keyboard-layout','narrow-keyboard-layout'].includes(result.scenario)||!Number.isSafeInteger(p.focusPixels)||p.focusPixels<1||p.focusPixels>16777216))throw Error('PRECLOSE_OBSERVATION_INVALID');
      }
      if(result.evidence?.visualFailures!==undefined){const v=result.evidence.visualFailures;if(!Array.isArray(v)||v.length>8||new Set(v).size!==v.length||v.some(x=>!['OWNER_WINDOW','NATIVE_VISIBILITY','CLIENT_ALIGNMENT','INTERMEDIATE_MATCH','MOTION_PAIR','ARTWORK_DERIVATIVE','STATIC_MATCH','PAINTED_FOCUS'].includes(x)))throw Error('VISUAL_FAILURE_INVALID')}
      out.evidence=clean(result.evidence);
    }
    if(result.status==='pass'&&['create-during-entrance','reduce-during-entrance'].includes(result.scenario)&&!Array.isArray(options.artworkFrames))throw Error('ARTWORK_SCOPE_INVALID');
    if(options.artworkFrames!==undefined){
      if(retained.has(result.scenario)||result.status!=='pass'||!['create-during-entrance','reduce-during-entrance'].includes(result.scenario)||!isAbsolute(visualDirectory||''))throw Error('ARTWORK_SCOPE_INVALID');
      const d=await lstat(visualDirectory);const prior=await readdir(visualDirectory);if(!d.isDirectory()||d.isSymbolicLink()||(d.mode&0o077)!==0||d.uid!==process.getuid()||prior.some(n=>!retained.has(n)))throw Error('ARTWORK_DIRECTORY_INVALID');
      const frames=options.artworkFrames,{kind,count,composite}=validateMotionEvidence(result,frames),parents=composite.frames;
      const metadata=[];
      for(let i=0;i<count;i++){
        const frame=frames[i],parent=parents[i];
        if(frame?.frameIndex!==i||!hex.test(frame.sha256)||!hex.test(frame.parentSha256)||frame.parentSha256!==parent?.sha256||
           frame.sha256!==digest(frame.png)||!Number.isFinite(parent.before)||!Number.isFinite(parent.after)||!Number.isFinite(parent.timeOrigin)||parent.before>parent.after)throw Error('ARTWORK_METADATA_INVALID');
        validatePng(frame.png);metadata.push({frameIndex:i,sha256:frame.sha256,parentSha256:frame.parentSha256,before:parent.before,after:parent.after,timeOrigin:parent.timeOrigin});
      }
      const names=[...frames.map((_,i)=>`entrance-artwork-${i}.png`),'entrance-artwork.json'];
      const parent=dirname(visualDirectory),parentStat=await lstat(parent);
      if(!parentStat.isDirectory()||parentStat.isSymbolicLink()||(parentStat.mode&0o077)!==0||parentStat.uid!==process.getuid())throw Error('ARTWORK_DIRECTORY_INVALID');
      const stage=await mkdtemp(join(parent,'.kareero-desktop-artwork-stage-'));
      for(let i=0;i<count;i++)await writeFile(join(stage,names[i]),frames[i].png,{flag:'wx',mode:0o600});
      const receipt=JSON.stringify({schema:'desktop-artwork-proof-v2',scenario:result.scenario,kind,frames:metadata,...(count===1?{reference:composite.reference}:{})});
      await writeFile(join(stage,'entrance-artwork.json'),receipt,{flag:'wx',mode:0o600});
      const actual=(await readdir(stage)).sort();if(JSON.stringify(actual)!==JSON.stringify([...names].sort()))throw Error('ARTWORK_MEMBERSHIP_INVALID');
      const leafStat=await lstat(stage);if(!leafStat.isDirectory()||leafStat.isSymbolicLink()||(leafStat.mode&0o077)!==0||leafStat.uid!==process.getuid())throw Error('ARTWORK_DIRECTORY_INVALID');
      for(const name of names){const st=await lstat(join(stage,name));if(!st.isFile()||st.isSymbolicLink()||(st.mode&0o077)!==0||st.uid!==process.getuid())throw Error('ARTWORK_FILE_INVALID')}
      for(let i=0;i<count;i++)if(digest(await readFile(join(stage,names[i])))!==metadata[i].sha256)throw Error('ARTWORK_READBACK_INVALID');
      if(await readFile(join(stage,'entrance-artwork.json'),'utf8')!==receipt)throw Error('ARTWORK_READBACK_INVALID');
      const leaf=join(visualDirectory,result.scenario);await promoteArtwork(stage,leaf,names);
      retained.add(result.scenario);out.artworkFramesRetained=true;out.artwork=metadata;
    }
    if(options.diagnosticFrames!==undefined)try{
      const failures=result.evidence?.visualFailures,frames=options.diagnosticFrames;
      const paired=Array.isArray(frames)&&frames.length===2;
      const narrowFocus=Array.isArray(frames)&&frames.length>0&&frames.every(f=>f?.stage==='NARROW_FOCUS');
      if(result.cleanup!=='closed'||result.nativeBindingVerified!==true||!['minimum-keyboard-layout','narrow-keyboard-layout'].includes(result.scenario)||!Array.isArray(frames)||!([1,2].includes(frames.length))||diagnosticRetained.has(result.scenario)||!isAbsolute(diagnosticDirectory||'')||(failures!==undefined&&!Array.isArray(failures))||failures?.includes('OWNER_WINDOW')||(!narrowFocus&&failures?.includes('NATIVE_VISIBILITY')))throw Error('DIAGNOSTIC_SCOPE_INVALID');
      if(narrowFocus){if(result.scenario!=='narrow-keyboard-layout'||!result.evidence?.checkpoints?.focusObservations||new Set(frames.map(f=>f.role)).size!==frames.length)throw Error('DIAGNOSTIC_SCOPE_INVALID')}
      else if(paired){if(result.evidence?.checkpoints?.saveFocusPair!==true||!Number.isSafeInteger(result.evidence?.focusPixels)||result.evidence.focusPixels<1||result.evidence.focusPixels>16777216)throw Error('DIAGNOSTIC_SCOPE_INVALID')}
      else if(result.status==='pass'||!Array.isArray(failures))throw Error('DIAGNOSTIC_SCOPE_INVALID');
      const allowed={FOCUS_BANDS:{cases:narrowFocus?['narrow-keyboard-layout']:['minimum-keyboard-layout','narrow-keyboard-layout'],stages:narrowFocus?['NARROW_FOCUS']:paired?['PAIRED_FOCUS']:['CLIENT_ALIGNMENT','PAINTED_FOCUS']}};
      const metadata=[];
      for(let i=0;i<frames.length;i++){
        const f=frames[i],g=f?.geometry,b=f?.bracket,rule=allowed[f?.kind];
        const expectedKeys=narrowFocus?'bindingAfter,bindingBefore,bracket,frameIndex,geometry,kind,parentSha256,phase,png,role,sha256,stage':paired?'bindingAfter,bindingBefore,bracket,frameIndex,geometry,kind,parentSha256,png,sha256,stage':'bracket,frameIndex,geometry,kind,parentSha256,png,sha256,stage';
        if(!f||Object.keys(f).sort().join()!==expectedKeys||!rule||!rule.cases.includes(result.scenario)||!rule.stages.includes(f.stage)||(!narrowFocus&&!paired&&!failures.includes(f.stage))||f.frameIndex!==i||!hex.test(f.sha256)||!hex.test(f.parentSha256)||f.sha256!==digest(f.png)||!g||Object.keys(g).sort().join()!=='maskHeight,maskWidth,viewportHeight,viewportWidth'||Object.values(g).some(n=>!Number.isFinite(n)||n<=0||n>4096)||g.maskWidth>g.viewportWidth||g.maskHeight>g.viewportHeight||!b||Object.keys(b).sort().join()!=='after,before,timeOrigin'||![b.before,b.after,b.timeOrigin].every(n=>Number.isFinite(n)&&n>=0)||b.before>b.after||b.after>120000)throw Error('DIAGNOSTIC_METADATA_INVALID');
        if(narrowFocus){
          validateNarrowFocusFrame(f,result,artifactSha256);
        }
        validateDiagnosticPng(f.png,f.kind);metadata.push({kind:f.kind,stage:f.stage,frameIndex:i,sha256:f.sha256,parentSha256:f.parentSha256,geometry:g,before:b.before,after:b.after,...(narrowFocus?{role:f.role,phase:f.phase}:{})});
      }
      if(paired)validatePairedFocusBindings(frames,artifactSha256,result.scenario,{allowSameSchematic:narrowFocus});
      const d=await lstat(diagnosticDirectory),prior=await readdir(diagnosticDirectory);if(!d.isDirectory()||d.isSymbolicLink()||(d.mode&0o077)!==0||d.uid!==process.getuid()||prior.some(n=>!diagnosticRetained.has(n)))throw Error('DIAGNOSTIC_DIRECTORY_INVALID');
      const stage=await mkdtemp(join(dirname(diagnosticDirectory),'.kareero-desktop-diagnostic-stage-'));
      const names=[...frames.map((_,i)=>`diagnostic-${i}.png`),'diagnostic.json'];
      for(let i=0;i<frames.length;i++)await writeFile(join(stage,names[i]),frames[i].png,{flag:'wx',mode:0o600});
      const receipt=JSON.stringify({schema:'desktop-focus-diagnostic-v1',scenario:result.scenario,frames:metadata,...(paired?{sameDocument:true}:{})});await writeFile(join(stage,'diagnostic.json'),receipt,{flag:'wx',mode:0o600});
      if(JSON.stringify((await readdir(stage)).sort())!==JSON.stringify([...names].sort()))throw Error('DIAGNOSTIC_CUSTODY_UNKNOWN');
      for(let i=0;i<frames.length;i++)if(digest(await readFile(join(stage,names[i])))!==metadata[i].sha256)throw Error('DIAGNOSTIC_CUSTODY_UNKNOWN');
      if(await readFile(join(stage,'diagnostic.json'),'utf8')!==receipt)throw Error('DIAGNOSTIC_CUSTODY_UNKNOWN');
      await promoteArtwork(stage,join(diagnosticDirectory,result.scenario),names);diagnosticRetained.add(result.scenario);out.diagnosticFramesRetained=true;out.diagnostic=metadata;if(paired)out.diagnosticSameDocument=true;
    }catch{out.diagnosticUnavailable=true}
    if(options.logoReview!==undefined)try{
      if(!isAbsolute(logoDirectory||''))throw Error('LOGO_DIRECTORY_INVALID');
      const metadata=validateLogoReview(result,options.logoReview,artifactSha256),dir=await lstat(logoDirectory),prior=await readdir(logoDirectory);
      if(!dir.isDirectory()||dir.isSymbolicLink()||(dir.mode&0o077)!==0||dir.uid!==process.getuid()||prior.some(n=>!['reduce-during-entrance','reduced-startup'].includes(n)))throw Error('LOGO_DIRECTORY_INVALID');
      const stage=await mkdtemp(join(dirname(logoDirectory),'.kareero-desktop-logo-stage-')),names=metadata.map(f=>logoNames[f.role]);names.push('manifest.json');
      for(let i=0;i<metadata.length;i++)await writeFile(join(stage,names[i]),options.logoReview.frames[i].png,{flag:'wx',mode:0o600});
      const privateFrames=metadata.map((frame,i)=>{if(result.scenario!=='reduce-during-entrance')return frame;const actual=options.logoReview.frames[i],applied=options.logoReview.transition.appliedMonotonicMs;return {...frame,rendererBeforeMs:actual.bracket.before,rendererAfterMs:actual.bracket.after,nativeBeforeFromApplyMs:actual.bindingBefore.monotonicMs-applied,nativeAfterFromApplyMs:actual.bindingAfter.monotonicMs-applied}});
      const manifest=JSON.stringify({schema:'desktop-entrance-logo-review-v1',scenario:result.scenario,frames:privateFrames});await writeFile(join(stage,'manifest.json'),manifest,{flag:'wx',mode:0o600});
      if(JSON.stringify((await readdir(stage)).sort())!==JSON.stringify([...names].sort()))throw Error('LOGO_CUSTODY_UNKNOWN');
      for(let i=0;i<metadata.length;i++)if(digest(await readFile(join(stage,names[i])))!==metadata[i].sha256)throw Error('LOGO_CUSTODY_UNKNOWN');
      if(await readFile(join(stage,'manifest.json'),'utf8')!==manifest)throw Error('LOGO_CUSTODY_UNKNOWN');
      await promoteArtwork(stage,join(logoDirectory,result.scenario),names);
      for(const name of names)await unlink(join(stage,name));await rmdir(stage);
      out.logoReviewRetained=true;out.logoReview=metadata;
    }catch{out.logoReviewUnavailable=true}
    if(options.createReview!==undefined)try{
      if(!isAbsolute(createDirectory||'')||options.logoReview!==undefined||options.artworkFrames!==undefined||options.diagnosticFrames!==undefined)throw Error('CREATE_REVIEW_INVALID');
      const metadata=validateCreateReview(result,options.createReview,artifactSha256),dir=await lstat(createDirectory),prior=await readdir(createDirectory);
      if(!dir.isDirectory()||dir.isSymbolicLink()||(dir.mode&0o077)!==0||dir.uid!==process.getuid()||prior.length)throw Error('CREATE_DIRECTORY_INVALID');
      const stage=await mkdtemp(join(dirname(createDirectory),'.kareero-desktop-create-stage-')),names=['create-as-tabbed.png','manifest.json'];
      await writeFile(join(stage,names[0]),options.createReview.png,{flag:'wx',mode:0o600});
      const manifest=JSON.stringify({schema:'desktop-create-focus-review-v1',scenario:'narrow-keyboard-layout',frames:[metadata]});await writeFile(join(stage,names[1]),manifest,{flag:'wx',mode:0o600});
      if(JSON.stringify((await readdir(stage)).sort())!==JSON.stringify([...names].sort())||digest(await readFile(join(stage,names[0])))!==metadata.sha256||await readFile(join(stage,names[1]),'utf8')!==manifest)throw Error('CREATE_CUSTODY_UNKNOWN');
      await promoteArtwork(stage,join(createDirectory,'narrow-keyboard-layout'),names);for(const name of names)await unlink(join(stage,name));await rmdir(stage);
      out.createReviewRetained=true;out.createReview=[metadata];
    }catch{out.createReviewUnavailable=true}
    if(out.evidence?.checkpoints?.startupLogoCoverage?.selected!==undefined&&!out.logoReviewRetained)delete out.evidence.checkpoints.startupLogoCoverage.selected;
    // Once emission is attempted, an exception makes delivery unknown; a
    // caller's fallback must not emit a contradictory second row.
    outcomes.set(result.scenario,'unknown');
    emit(JSON.stringify(out));
    outcomes.set(result.scenario,'committed');
    return {artworkFramesRetained:out.artworkFramesRetained===true,diagnosticFramesRetained:out.diagnosticFramesRetained===true,...(options.createReview!==undefined?{createReviewRetained:out.createReviewRetained===true}:{})};
  };
}
