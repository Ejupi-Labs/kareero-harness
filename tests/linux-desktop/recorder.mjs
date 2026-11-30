import { createHash } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import { lstat, readdir, writeFile, readFile, mkdir } from 'node:fs/promises';
import { join, isAbsolute } from 'node:path';

const hex=/^[a-f0-9]{64}$/;
const scenarios=new Set(['a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow']);
const fields=new Set(['clock','source','start','witnessInstalled','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput','timeOrigin','elapsedMs','composite','motionComposite','staticComposite','frames','before','after','sha256','geometry','viewport','width','height','x','y','crop','left','right','top','bottom','changed','orangeA','orangeB','paleA','paleB','preferenceSource','kind','method','nativeClient','baseline','visualWidth','visualHeight','clientWidth','scrollWidth','scrollBefore','scrollAfter','focusPixels','captureSha256','foreground','foregroundMatch','background','backgroundMatch','devicePixelRatio']);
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
    if(result.evidence!==undefined)out.evidence=clean(result.evidence);
    if(options.artworkFrames!==undefined){
      if(retained.has(result.scenario)||result.status!=='pass'||!['a6-early','a6-inflight'].includes(result.scenario)||!isAbsolute(visualDirectory||''))throw Error('ARTWORK_SCOPE_INVALID');
      const d=await lstat(visualDirectory);const prior=await readdir(visualDirectory);if(!d.isDirectory()||d.isSymbolicLink()||(d.mode&0o077)!==0||d.uid!==process.getuid()||prior.some(n=>!retained.has(n)))throw Error('ARTWORK_DIRECTORY_INVALID');
      const frames=options.artworkFrames,parents=result.evidence?.composite?.frames??result.evidence?.motionComposite?.frames;
      if(!Array.isArray(frames)||frames.length!==2||!Array.isArray(parents)||parents.length!==2)throw Error('ARTWORK_METADATA_INVALID');
      const metadata=[];
      for(let i=0;i<2;i++){
        const frame=frames[i],parent=parents[i];
        if(frame?.frameIndex!==i||!hex.test(frame.sha256)||!hex.test(frame.parentSha256)||frame.parentSha256!==parent?.sha256||
           frame.sha256!==digest(frame.png)||!Number.isFinite(parent.before)||!Number.isFinite(parent.after)||!Number.isFinite(parent.timeOrigin)||parent.before>parent.after)throw Error('ARTWORK_METADATA_INVALID');
        validatePng(frame.png);metadata.push({frameIndex:i,sha256:frame.sha256,parentSha256:frame.parentSha256,before:parent.before,after:parent.after,timeOrigin:parent.timeOrigin});
      }
      if(metadata[0].timeOrigin!==metadata[1].timeOrigin||metadata[0].after>metadata[1].before)throw Error('ARTWORK_METADATA_INVALID');
      const names=['a6-artwork-0.png','a6-artwork-1.png','a6-artwork.json'];
      const leaf=join(visualDirectory,result.scenario);await mkdir(leaf,{mode:0o700});
      await writeFile(join(leaf,names[0]),frames[0].png,{flag:'wx',mode:0o600});
      await writeFile(join(leaf,names[1]),frames[1].png,{flag:'wx',mode:0o600});
      const receipt=JSON.stringify({schema:'kar13-artwork-v1',scenario:result.scenario,frames:metadata});
      await writeFile(join(leaf,names[2]),receipt,{flag:'wx',mode:0o600});
      const actual=(await readdir(leaf)).sort();if(JSON.stringify(actual)!==JSON.stringify([...names].sort()))throw Error('ARTWORK_MEMBERSHIP_INVALID');
      const leafStat=await lstat(leaf);if(!leafStat.isDirectory()||leafStat.isSymbolicLink()||(leafStat.mode&0o077)!==0||leafStat.uid!==process.getuid())throw Error('ARTWORK_DIRECTORY_INVALID');
      for(const name of names){const st=await lstat(join(leaf,name));if(!st.isFile()||st.isSymbolicLink()||(st.mode&0o077)!==0||st.uid!==process.getuid())throw Error('ARTWORK_FILE_INVALID')}
      for(let i=0;i<2;i++)if(digest(await readFile(join(leaf,names[i])))!==metadata[i].sha256)throw Error('ARTWORK_READBACK_INVALID');
      if(await readFile(join(leaf,names[2]),'utf8')!==receipt)throw Error('ARTWORK_READBACK_INVALID');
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
