import { createHash } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import { lstat, readdir, writeFile, readFile, mkdir, mkdtemp, link, unlink, rmdir } from 'node:fs/promises';
import { join, dirname, isAbsolute } from 'node:path';

const hex=/^[a-f0-9]{64}$/;
const scenarios=new Set(['a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow']);
const fields=new Set(['clock','source','start','witnessInstalled','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput','timeOrigin','elapsedMs','composite','motionComposite','staticComposite','frames','before','after','sha256','geometry','viewport','width','height','x','y','crop','left','right','top','bottom','changed','orangeA','orangeB','paleA','paleB','preferenceSource','preferenceObservedAt','preferenceTimeOrigin','kind','method','nativeClient','baseline','visualWidth','visualHeight','clientWidth','scrollWidth','scrollBefore','scrollAfter','focusPixels','captureSha256','foreground','foregroundMatch','background','backgroundMatch','devicePixelRatio','timing','phase','initialElapsedMs','witnessElapsedMs','sampleIndex','capturesCompleted','sampleBeforeElapsedMs','sampleAfterElapsedMs','beforeInputElapsedMs','afterInputElapsedMs','ownerTiming','bindCount','bindTotalMs','bindMaxMs','captureMs','inputMs','startSessionMs','sessionRequestMs','initialAuditMs','reference','assetSha256','staticSha256','referenceFirst','referenceLast','matchDistance','exclusionDistance','foregroundSupport','backgroundSupport','x11Diagnostic','stage','topology','inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete','checkpoints','trustedCreateWithinLimit','editorTitleFocus','effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus']);
function digest(data){return createHash('sha256').update(data).digest('hex');}
function clean(value,depth=0){
  if(depth>8)throw Error('EVIDENCE_DEPTH');
  if(value===null||typeof value==='boolean')return value;
  if(typeof value==='number'){if(!Number.isFinite(value))throw Error('EVIDENCE_NUMBER');return value;}
  if(typeof value==='string'){if(value.length>128||!(/^[A-Za-z0-9 _.,:-]+$/.test(value)))throw Error('EVIDENCE_STRING');return value;}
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
function validateCheckpoints(c,scenario){
  const motion=['trustedCreateWithinLimit','editorTitleFocus'],layout=['effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus'];
  if(!c||typeof c!=='object'||Array.isArray(c)||Object.keys(c).some(k=>!motion.includes(k)&&!layout.includes(k)))throw Error('CHECKPOINT_INVALID');
  for(const [k,v] of Object.entries(c)){
    if(motion.includes(k)&&scenario!=='a6-early')throw Error('CHECKPOINT_INVALID');
    if(layout.includes(k)&&!['a6-600x480','a6-narrow'].includes(scenario))throw Error('CHECKPOINT_INVALID');
    if(k==='effectiveViewport'){
      if(!v||typeof v!=='object'||Array.isArray(v)||Object.keys(v).sort().join()!=='height,width'||!Number.isSafeInteger(v.width)||!Number.isSafeInteger(v.height)||v.width<1||v.height<1||v.width>4096||v.height>4096)throw Error('CHECKPOINT_INVALID');
    }else if(v!==true)throw Error('CHECKPOINT_INVALID');
  }
}
export function validateMotionEvidence(result,frames){
  const e=result.evidence,composite=result.scenario==='a6-early'?e?.composite:e?.motionComposite;
  const kind=composite?.kind,count=kind==='asset-matched-intermediate'?1:kind==='distinct-pair'?2:0;
  if(!count||!Array.isArray(frames)||frames.length!==count||!Array.isArray(composite.frames)||composite.frames.length!==count||!Number.isFinite(composite.start)||composite.start<0)throw Error('ARTWORK_METADATA_INVALID');
  if(count===1)validateReference(composite.reference);else if(composite.reference!==undefined)throw Error('ARTWORK_REFERENCE_INVALID');
  for(const parent of composite.frames){
    if(!parent||!Number.isFinite(parent.before)||!Number.isFinite(parent.after)||!Number.isFinite(parent.timeOrigin)||parent.timeOrigin<0||parent.before<composite.start||parent.before>parent.after||parent.after-composite.start>=4500||!hex.test(parent.sha256))throw Error('ARTWORK_DEADLINE_INVALID');
    const g=parent.geometry,v=parent.viewport;
    if(parent.source!=='approved-animated-artwork'||!g||!v||['x','y','width','height'].some(k=>!Number.isFinite(g[k]))||['width','height'].some(k=>!Number.isFinite(v[k]))||g.x<0||g.y<0||g.width<=0||g.height<=0||v.width<=0||v.height<=0||v.width>10000||v.height>10000||g.x+g.width>v.width||g.y+g.height>v.height)throw Error('ARTWORK_METADATA_INVALID');
  }
  if(count===2&&(composite.frames[0].timeOrigin!==composite.frames[1].timeOrigin||composite.frames[0].after>composite.frames[1].before))throw Error('ARTWORK_METADATA_INVALID');
  if(result.scenario==='a6-early'){
    const c=e.clock,last=composite.frames.at(-1);
    if(!c||c.start!==composite.start||c.timeOrigin!==last.timeOrigin||!Number.isFinite(c.beforeInput)||last.after>c.beforeInput||
       !Number.isFinite(c.pointerEvent)||!Number.isFinite(c.pointerListener)||!Number.isFinite(c.clickEvent)||!Number.isFinite(c.clickListener)||!Number.isFinite(c.afterInput)||
       c.beforeInput>c.pointerEvent||c.pointerEvent>c.clickEvent||c.pointerEvent>c.pointerListener||c.clickEvent>c.clickListener||c.pointerListener>c.clickListener||c.clickListener>c.afterInput||c.clickListener-composite.start>=4500)throw Error('ARTWORK_DEADLINE_INVALID');
  }else if(result.scenario==='a6-inflight'){
    if(!Number.isFinite(e.elapsedMs)||e.elapsedMs<0||e.elapsedMs>=4500||!Number.isFinite(composite.preferenceObservedAt)||composite.preferenceTimeOrigin!==composite.frames.at(-1).timeOrigin||composite.frames.at(-1).after>composite.preferenceObservedAt||Math.abs(composite.preferenceObservedAt-composite.start-e.elapsedMs)>0.000001)throw Error('ARTWORK_DEADLINE_INVALID');
  }else throw Error('ARTWORK_SCOPE_INVALID');
  return {kind,count,composite};
}
function crc32(bytes){let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1));}return (c^0xffffffff)>>>0;}
function validatePng(png){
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
  let cream=0,orange=0;
  for(let y=0;y<128;y++){if(raw[y*row]!==0)throw Error('ARTWORK_PNG_INVALID');for(let x=0;x<128;x++){
    const i=y*row+1+x*3,r=raw[i],g=raw[i+1],b=raw[i+2];
    if(r===255&&g===225&&b===203)cream++;else if(r===212&&g===92&&b===47)orange++;else throw Error('ARTWORK_COLOR_INVALID');
  }}
  if(!cream||!orange)throw Error('ARTWORK_COLOR_INVALID');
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
// Parent image digests are source-correlated by the reviewed A6 producer; this
// sink does not claim to reconstruct the source screenshot from a derivative.
export function createRecorder({artifactSha256,visualDirectory,emit=console.log}){
  if(!hex.test(artifactSha256)||typeof emit!=='function')throw Error('RECORDER_CONFIG');
  const retained=new Set(), outcomes=new Map();
  return async function record(result,options={}){
    if(!result||!scenarios.has(result.scenario)||!['pass','fail','blocked'].includes(result.status))throw Error('RESULT_INVALID');
    if(outcomes.has(result.scenario))throw Error('RESULT_ALREADY_COMMITTED_OR_UNKNOWN');
    if(result.artifactSha256!==undefined&&result.artifactSha256!==artifactSha256)throw Error('ARTIFACT_CHANGED');
    const out={scenario:result.scenario,status:result.status,cleanup:['closed','not-opened','closed-during-start','unconfirmed','withheld'].includes(result.cleanup)?result.cleanup:'unknown',artifactSha256};
    if(result.nativeBindingVerified===true)out.nativeBindingVerified=true;
    if(result.reason!==undefined)out.reason=typeof result.reason==='string'&&/^[A-Za-z][A-Za-z0-9 _.,:'-]{0,159}$/.test(result.reason)?result.reason:'CASE_NOT_QUALIFIED';
    if(result.evidence!==undefined){
      if(result.evidence?.timing!==undefined)validateTiming(result.evidence.timing);
      if(result.evidence?.ownerTiming!==undefined)validateOwnerTiming(result.evidence.ownerTiming);
      if(result.evidence?.x11Diagnostic!==undefined)validateX11Diagnostic(result.evidence.x11Diagnostic);
      if(result.evidence?.checkpoints!==undefined)validateCheckpoints(result.evidence.checkpoints,result.scenario);
      out.evidence=clean(result.evidence);
    }
    if(result.status==='pass'&&['a6-early','a6-inflight'].includes(result.scenario)&&!Array.isArray(options.artworkFrames))throw Error('ARTWORK_SCOPE_INVALID');
    if(options.artworkFrames!==undefined){
      if(retained.has(result.scenario)||result.status!=='pass'||!['a6-early','a6-inflight'].includes(result.scenario)||!isAbsolute(visualDirectory||''))throw Error('ARTWORK_SCOPE_INVALID');
      const d=await lstat(visualDirectory);const prior=await readdir(visualDirectory);if(!d.isDirectory()||d.isSymbolicLink()||(d.mode&0o077)!==0||d.uid!==process.getuid()||prior.some(n=>!retained.has(n)))throw Error('ARTWORK_DIRECTORY_INVALID');
      const frames=options.artworkFrames,{kind,count,composite}=validateMotionEvidence(result,frames),parents=composite.frames;
      const metadata=[];
      for(let i=0;i<count;i++){
        const frame=frames[i],parent=parents[i];
        if(frame?.frameIndex!==i||!hex.test(frame.sha256)||!hex.test(frame.parentSha256)||frame.parentSha256!==parent?.sha256||
           frame.sha256!==digest(frame.png)||!Number.isFinite(parent.before)||!Number.isFinite(parent.after)||!Number.isFinite(parent.timeOrigin)||parent.before>parent.after)throw Error('ARTWORK_METADATA_INVALID');
        validatePng(frame.png);metadata.push({frameIndex:i,sha256:frame.sha256,parentSha256:frame.parentSha256,before:parent.before,after:parent.after,timeOrigin:parent.timeOrigin});
      }
      const names=[...frames.map((_,i)=>`a6-artwork-${i}.png`),'a6-artwork.json'];
      const parent=dirname(visualDirectory),parentStat=await lstat(parent);
      if(!parentStat.isDirectory()||parentStat.isSymbolicLink()||(parentStat.mode&0o077)!==0||parentStat.uid!==process.getuid())throw Error('ARTWORK_DIRECTORY_INVALID');
      const stage=await mkdtemp(join(parent,'.kar13-artwork-stage-'));
      for(let i=0;i<count;i++)await writeFile(join(stage,names[i]),frames[i].png,{flag:'wx',mode:0o600});
      const receipt=JSON.stringify({schema:'kar13-artwork-v2',scenario:result.scenario,kind,frames:metadata,...(count===1?{reference:composite.reference}:{})});
      await writeFile(join(stage,'a6-artwork.json'),receipt,{flag:'wx',mode:0o600});
      const actual=(await readdir(stage)).sort();if(JSON.stringify(actual)!==JSON.stringify([...names].sort()))throw Error('ARTWORK_MEMBERSHIP_INVALID');
      const leafStat=await lstat(stage);if(!leafStat.isDirectory()||leafStat.isSymbolicLink()||(leafStat.mode&0o077)!==0||leafStat.uid!==process.getuid())throw Error('ARTWORK_DIRECTORY_INVALID');
      for(const name of names){const st=await lstat(join(stage,name));if(!st.isFile()||st.isSymbolicLink()||(st.mode&0o077)!==0||st.uid!==process.getuid())throw Error('ARTWORK_FILE_INVALID')}
      for(let i=0;i<count;i++)if(digest(await readFile(join(stage,names[i])))!==metadata[i].sha256)throw Error('ARTWORK_READBACK_INVALID');
      if(await readFile(join(stage,'a6-artwork.json'),'utf8')!==receipt)throw Error('ARTWORK_READBACK_INVALID');
      const leaf=join(visualDirectory,result.scenario);await promoteArtwork(stage,leaf,names);
      retained.add(result.scenario);out.artworkFramesRetained=true;out.artwork=metadata;
    }
    // Once emission is attempted, an exception makes delivery unknown; a
    // caller's fallback must not emit a contradictory second row.
    outcomes.set(result.scenario,'unknown');
    emit(JSON.stringify(out));
    outcomes.set(result.scenario,'committed');
    return {artworkFramesRetained:out.artworkFramesRetained===true};
  };
}
