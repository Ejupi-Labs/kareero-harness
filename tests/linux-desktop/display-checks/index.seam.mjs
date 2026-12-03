import { test } from 'node:test';
import assert from 'node:assert/strict';
import { deflateSync } from 'node:zlib';
import { readFileSync, mkdtempSync, writeFileSync, unlinkSync, rmdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { runInNewContext } from 'node:vm';
import { runDisplayChecks as runAssertions } from './index.mjs';
import { buildReference, matchIntermediate } from './reference.mjs';
import { verifyAlignment, verifyCreateAlignment } from './alignment.mjs';
import { diagnosticFocus, diagnosticNarrow } from './diagnostic.mjs';
import { LOGO_OBSERVE, extractLogoFrame, compareStartupCandidate } from './logo-review.mjs';
import { ARM_TAB, EDGE_STATE, createEdgeCrop } from './create-review.mjs';
import { compareArt, compareStatic, crc32, decodePng, paintedFocus, outlineSurround } from './pixels.mjs';
import { createDriver } from '../driver.mjs';
import { createRecorder, validateDiagnosticPng, validatePairedFocusBindings, validateNarrowFocusFrame, validateCreateReview } from '../recorder.mjs';
import { CapabilityUnavailable } from '../binding.mjs';

// Adapt the synthetic sessions to the common bound-observation ABI.
const adaptedStart=startSession=>async options=>{
  const session=await startSession(options);
  if(session && !session.observeRendererBound && session.observeRenderer) session.observeRendererBound=async(script,args=[])=>{
    const bindingBefore=await session.bind(),value=await session.observeRenderer(script,args),bindingAfter=await session.bind();
    if(value && typeof value==='object' && value.dpr===undefined)value.dpr=1;
    return {value,bindingBefore,bindingAfter};
  };
  if(session?.capture) {
    const capture=session.capture;
    session.capture=async(...args)=>{const value=await capture.apply(session,args);if(value?.geometry && !Object.hasOwn(value.geometry,'surfaceKind'))value.geometry.surfaceKind='owned-content-child';return value;};
  }
  if(session?.setMedia && !session.setMediaBound) session.setMediaBound=async(feature,value,_options)=>{
    const bindingBefore=await session.bind(),result=await session.setMedia(feature,value),bindingAfter=await session.bind();
    return {value:result,bindingBefore,bindingAfter};
  };
  return session;
};
const runDisplayChecks=({startSession,record,selection})=>runAssertions({record,startSession:adaptedStart(startSession),selection});

// Synthetic PNGs exercise the gate only; they are not app or compositor evidence.
function png(shift=0, master=null, blueOverlay=false, creamPatch=false, mask=null) {
  const width=960,height=700,rows=Buffer.alloc((width*3+1)*height,255);
  for(let y=0;y<height;y++) {
    const start=y*(width*3+1); rows[start]=0;
    for(let x=500;x<700;x++) if(y>=100&&y<300) {
      const i=start+1+x*3, pale=x>=550+shift&&x<590+shift&&y>=150&&y<220;
      if(mask) {
        const mx=Math.floor((x-500)/200*128),my=Math.floor((y-100)/200*128),v=mask[my*128+mx];
        rows[i]=v===1?255:v===2?0:212;rows[i+1]=v===1?225:v===2?100:92;rows[i+2]=v===1?203:v===2?255:47;
      } else if(master) {
        const mx=Math.floor((x-500)/200*master.width),my=Math.floor((y-100)/200*master.height),j=(my*master.width+mx)*master.channels;
        rows[i]=master.pixels[j];rows[i+1]=master.pixels[j+1];rows[i+2]=master.pixels[j+2];
      } else {rows[i]=pale?255:212;rows[i+1]=pale?225:92;rows[i+2]=pale?203:47;}
      if(blueOverlay && x>=620&&x<627&&y>=200&&y<206) {rows[i]=0;rows[i+1]=100;rows[i+2]=255;}
      if(creamPatch && x>=620&&x<628&&y>=200&&y<205) {rows[i]=255;rows[i+1]=225;rows[i+2]=203;}
    }
  }
  if(mask) for(let y=0;y<128;y++)for(let x=0;x<128;x++) {
    const px=Math.floor(500+(x+.5)*200/128),py=Math.floor(100+(y+.5)*200/128),i=py*(width*3+1)+1+px*3,v=mask[y*128+x];
    rows[i]=v===1?255:v===2?0:212;rows[i+1]=v===1?225:v===2?100:92;rows[i+2]=v===1?203:v===2?255:47;
  }
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const ihdr=Buffer.alloc(13);ihdr.writeUInt32BE(width);ihdr.writeUInt32BE(height,4);ihdr[8]=8;ihdr[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',ihdr),chunk('IDAT',deflateSync(rows)),chunk('IEND',Buffer.alloc(0))]);
}
const frames=[png(0),png(12)];
const closed = () => ({rootExited:true,ownedProcessesZero:true,timedEvidence:'VALID'});
const recorder = records => async (result,attachments) => { records.push({...result}); if(attachments) return {artworkFramesRetained:true}; };
const unsupported = () => Object.assign(new Error('synthetic unsupported'),{code:'UNSUPPORTED',ownedLaunchState:'not-launched'});
test('remainder selects only the four requested rows in fixed order',async()=>{
  const started=[],rows=[];
  await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{started.push(scenario);throw unsupported();},record:recorder(rows)});
  assert.deepEqual(started,['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout']);assert.deepEqual(rows.map(r=>r.scenario),started);
  await assert.rejects(()=>runDisplayChecks({selection:'other',startSession:async()=>{},record:async()=>{}}),/unknown displayChecks selection/);
});
test('motion review selects only in-flight and reduced startup',async()=>{
  const started=[],rows=[];
  await runDisplayChecks({selection:'motion-review',startSession:async({scenario})=>{started.push(scenario);throw unsupported();},record:recorder(rows)});
  assert.deepEqual(started,['reduce-during-entrance','reduced-startup']);assert.deepEqual(rows.map(r=>r.scenario),started);
});
const masterBytes=readFileSync(new URL('../../../src/assets/vortex-static.png',import.meta.url));
const staticFrame=png(0,decodePng(masterBytes));
const art={x:500,y:100,width:200,height:200};
function edgeFrame(rect={x:30,y:220,width:130,height:40},ring=true,poison=[]) {
  const width=600,height=480,row=width*3+1,rows=Buffer.alloc(row*height),fill=[150,61,34],canvas=[246,240,234],blue=[21,78,117],r={left:rect.x*2,top:rect.y*2,right:(rect.x+rect.width)*2,bottom:(rect.y+rect.height)*2};
  for(let y=0;y<height;y++)for(let x=0;x<width;x++){const inner=x>=r.left&&x<r.right&&y>=r.top&&y<r.bottom,outer=x>=r.left-12&&x<r.right+12&&y>=r.top-12&&y<r.bottom+12,gap=x>=r.left-6&&x<r.right+6&&y>=r.top-6&&y<r.bottom+6,c=inner?fill:ring&&outer&&!gap?blue:canvas,i=y*row+1+x*3;rows[i]=c[0];rows[i+1]=c[1];rows[i+2]=c[2];}
  for(const [x,y] of poison){const i=y*row+1+x*3;rows[i]=1;rows[i+1]=2;rows[i+2]=3;}
  const chunk=(type,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(type,4);data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;},h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(rows)),chunk('IEND',Buffer.alloc(0))]);
}
test('Create review crop preserves clipped viewport pixels and permits a missing outline',()=>{
  const bind={sessionId:'s',appSha256:'c'.repeat(64),appPid:3,windowId:'123',displayId:':99',targetId:'t',profileId:'p',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:100};
  const before={safe:true,mutationEpoch:0,origin:'null',documentUrl:bind.documentUrl,timeOrigin:5000,now:200,width:300,height:240,dpr:2,scrollY:10,route:'today',targetId:1,activeId:1,focusVisible:true,rect:{x:30,y:220,width:130,height:40},outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],fill:[150,61,34],canvas:[246,240,234]};
  const shot={png:edgeFrame(),surfaceKind:'owned-client-composited',bindingBefore:bind,bindingAfter:{...bind,monotonicMs:101}},args={shot,before,after:{...before,now:210},tabAt:190,naturalScroll:true},crop=createEdgeCrop(args);
  assert.deepEqual(crop.geometry.clippedEdges,['BOTTOM']);assert.equal(crop.geometry.dpr,2);assert.equal(crop.geometry.cropWidth,292);assert.equal(crop.geometry.cropHeight,56);assert.equal(crop.naturalScroll,true);
  const src=decodePng(shot.png),dst=decodePng(crop.png);for(let y=0;y<dst.height;y++)for(let x=0;x<dst.width;x++){const a=(y*dst.width+x)*3,b=((y+424)*600+x+44)*3;assert.deepEqual(dst.pixels.subarray(a,a+3),src.pixels.subarray(b,b+3));}
  const none={...before,outlineStyle:'none',outlineWidth:0,outlineOffset:0,outlineColor:null},noRing=createEdgeCrop({...args,shot:{...shot,png:edgeFrame(before.rect,false)},before:none,after:{...none,now:210}});assert.deepEqual(noRing.geometry.clippedEdges,['BOTTOM']);
  for(const changed of [{dpr:1},{safe:false},{targetId:2},{mutationEpoch:1},{rect:{...before.rect,x:31}},{outlineOffset:4}])assert.throws(()=>createEdgeCrop({...args,after:{...before,...changed,now:210}}));
  assert.throws(()=>createEdgeCrop({...args,shot:{...shot,bindingAfter:{...bind,monotonicMs:101,foreground:false}}}));
  assert.throws(()=>createEdgeCrop({...args,shot:{...shot,png:Buffer.from('wrong')}}));
  const fractional={x:30.3,y:70.3,width:130.1,height:40.1},fp={...before,rect:fractional},left=Math.ceil((fractional.x-8)*2),top=Math.ceil((fractional.y-8)*2),right=Math.floor((fractional.x+fractional.width+8)*2),bottom=Math.floor((fractional.y+fractional.height+8)*2),mx=Math.floor((left+right)/2),my=Math.floor((top+bottom)/2),poison=[[left-1,my],[right,my],[mx,top-1],[mx,bottom]];
  const fraction=createEdgeCrop({...args,shot:{...shot,png:edgeFrame(fractional,true,poison)},before:fp,after:{...fp,now:210}}),decoded=decodePng(fraction.png);assert.deepEqual(fraction.geometry.clippedEdges,[]);assert.equal(decoded.width,right-left);assert.equal(decoded.height,bottom-top);for(let i=0;i<decoded.pixels.length;i+=3)assert.ok(!(decoded.pixels[i]===1&&decoded.pixels[i+1]===2&&decoded.pixels[i+2]===3));
  const fractionalClip={...fractional,y:220.3},fc={...before,rect:fractionalClip},clipped=createEdgeCrop({...args,shot:{...shot,png:edgeFrame(fractionalClip)},before:fc,after:{...fc,now:210}});assert.deepEqual(clipped.geometry.clippedEdges,['BOTTOM']);assert.equal(clipped.geometry.cropHeight,480-Math.ceil((fractionalClip.y-8)*2));
  const twoEdges={x:290,y:-10,width:30,height:30},te={...before,rect:twoEdges},topRight=createEdgeCrop({...args,shot:{...shot,png:edgeFrame(twoEdges)},before:te,after:{...te,now:210}});assert.deepEqual(topRight.geometry.clippedEdges,['TOP','RIGHT']);assert.equal(topRight.geometry.cropWidth,600-Math.ceil((twoEdges.x-8)*2));
});
test('Create review renderer exclusion rejects overlapping paint, text and generated content',()=>{
  const run=({overlay=false,pseudo=false,text=false,hover=false,letterEffect=false,selection=false}={})=>{
    const r=(x,y,w,h)=>({x,y,width:w,height:h,left:x,top:y,right:x+w,bottom:y+h});
    const style=(background='rgba(0, 0, 0, 0)')=>({display:'block',visibility:'visible',opacity:'1',boxShadow:'none',filter:'none',transform:'none',perspective:'none',clipPath:'none',mixBlendMode:'normal',textShadow:'none',backgroundImage:'none',backgroundColor:background,outlineStyle:'none',outlineWidth:'0px',outlineOffset:'0px',outlineColor:'rgb(21, 78, 117)',contain:'none',overflowX:'visible',overflowY:'visible',fontSize:'16px',animationName:'none',transitionDuration:'0s',getPropertyValue:k=>k.startsWith('border-')&&k.endsWith('-width')||k==='-webkit-text-stroke-width'?'0px':'none'});
    const element=(parent,geometry,ownStyle)=>({parentElement:parent,ownStyle,getBoundingClientRect:()=>geometry,getClientRects:()=>[geometry],contains(other){for(let n=other;n;n=n.parentElement)if(n===this)return true;return false;},matches:q=>q===':focus-visible'});
    const html=element(null,r(0,0,300,240),style('rgb(246, 240, 234)')),body=element(html,r(0,0,300,240),style()),target=element(body,r(30,220,130,40),{...style('rgb(150, 61, 34)'),outlineStyle:'solid',outlineWidth:'3px',outlineOffset:'3px',filter:hover?'brightness(.92)':'none'});
    const label={nodeType:3,nodeValue:'Create a goal',parentElement:target};Object.assign(target,{isConnected:true,disabled:false,getAttribute:()=>null,tagName:'BUTTON',type:'button',dataset:{focus:'create'},childNodes:[label],firstChild:label,textContent:'Create a goal'});
    const nodes=[html,body,target];if(overlay){const n=element(body,r(60,225,12,10),style());n.ownStyle.pointerEvents='none';nodes.push(n);}
    const foreign={nodeValue:'private',parentElement:body};let visited=false;const doc={documentElement:html,activeElement:target,elementFromPoint:()=>target,querySelector:q=>q==='[data-action="create"]'?target:q==='.app-shell'?{dataset:{route:'today'}}:q==='.saved-section'?{textContent:'No saved goals yet.'}:null,querySelectorAll:q=>q==='[data-action="create"]'?[target]:nodes,createTreeWalker:()=>({nextNode:()=>text&&!visited?(visited=true,foreign):null}),createRange:()=>({selectNodeContents(){},getClientRects:()=>[r(65,226,8,8)],detach(){}})};
    const context={window:{getSelection:()=>({isCollapsed:!selection})},document:doc,MutationObserver:class{observe(){}takeRecords(){return []}},NodeFilter:{SHOW_TEXT:4},performance:{timeOrigin:5000,now:()=>100},location:{origin:'null',href:'tauri://localhost/index.html'},innerWidth:300,innerHeight:240,devicePixelRatio:2,scrollY:0,getComputedStyle:(e,p)=>p?{...style(),textShadow:letterEffect&&e===target&&p==='::first-letter'?'1px 1px red':'none',content:pseudo&&e===body?'"X"':'none'}:e.ownStyle};
    return runInNewContext(`(function(){${EDGE_STATE}})`,context)().safe;
  };
  assert.equal(run(),true);assert.equal(run({overlay:true}),false);assert.equal(run({text:true}),false);assert.equal(run({pseudo:true}),false);assert.equal(run({hover:true}),false);assert.equal(run({letterEffect:true}),false);assert.equal(run({selection:true}),false);
});
test('Create review arms a passive witness for the actual pre-Tab node',()=>{
  const active={},target={tagName:'BUTTON',type:'button',dataset:{focus:'create'},childNodes:[{nodeType:3}],firstChild:{nodeType:3},textContent:'Create a goal'},handlers=[];
  const doc={activeElement:active,querySelector:q=>q==='[data-action="create"]'?target:q==='.app-shell'?{dataset:{route:'today'}}:q==='.saved-section'?{textContent:'No saved goals yet.'}:null,querySelectorAll:()=>[target]};
  const win={addEventListener:(type,fn,options)=>handlers.push({type,fn,options})},context={window:win,document:doc,AbortController,performance:{timeOrigin:5000,now:()=>105},location:{origin:'null',href:'tauri://localhost/index.html'},innerWidth:300,innerHeight:240,devicePixelRatio:2,scrollY:7};
  const armed=runInNewContext(`(function(){${ARM_TAB}})`,context)();assert.equal(armed.emptyReady,true);assert.notEqual(armed.from,armed.targetId);assert.equal(handlers.length,1);assert.equal(handlers[0].options.capture,true);
  handlers[0].fn({key:'Tab',isTrusted:true,shiftKey:false,ctrlKey:false,altKey:false,metaKey:false,target:active,timeStamp:103});assert.equal(win.__kareeroDisplayEdgeEvent.from,armed.from);assert.equal(win.__kareeroDisplayEdgeEvent.active,armed.from);assert.equal(win.__kareeroDisplayEdgeEvent.targetId,armed.targetId);assert.equal(win.__kareeroDisplayEdgeEvent.eventTime,103);
});
test('Create review stops on the specifically witnessed trusted Tab and withholds unsafe captures',async()=>{
  for(const mode of ['valid','no-ring','two-tabs','untrusted','stale','replacement','already','not-empty','unsafe','blank','dpr1','bad-native','post-replacement','unconfirmed']) {
    let tick=0,renderer=100,overridden=false,scaled=false,active=mode==='already'?1:2,scroll=0,event=null,edgeReads=0;const rows=[],inputs=[];
    const bind=()=>({sessionId:'edge',appSha256:'d'.repeat(64),appPid:103,displayId:':99',windowId:'126',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
    const metric=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:scaled?300:overridden?600:960,height:scaled?240:overridden?480:700,dpr:scaled&&mode!=='dpr1'?2:1,visualWidth:scaled?300:overridden?600:960,visualHeight:scaled?240:overridden?480:700});
    const session={bind:async()=>bind(),setViewport:async()=>{overridden=true;return {source:'x11',method:'xdotool-windowsize',clientWidth:600,clientHeight:480};},setTextScale:async()=>{scaled=true;return {source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024',clientWidth:600,clientHeight:480,devicePixelRatio:mode==='dpr1'?1:2};},observeRenderer:async script=>{
      const m=metric();if(script.includes('DISPLAY_SCALE'))return {...m,rootFontPx:16,controlFontPx:16,glyphWidthPx:200,glyphHeightPx:12};
      if(script.includes('DISPLAY_EDGE_ARM'))return {...m,route:'today',scrollY:scroll,from:active,targetId:1,emptyReady:mode!=='not-empty'};
      if(script.includes('DISPLAY_EDGE_STATE')){edgeReads++;return {...m,route:'today',scrollY:scroll,targetId:mode==='replacement'||mode==='post-replacement'&&edgeReads>1?3:1,activeId:active,focusVisible:active===1,rect:{x:30,y:220,width:130,height:40},outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],fill:[150,61,34],canvas:[246,240,234],safe:mode!=='unsafe',mutationEpoch:0,event};}
      return {...m,route:'today',actionHit:false};
    },input:async actions=>{inputs.push(actions);const b=bind(),from=active;event={key:'Tab',trusted:mode!=='untrusted',shift:false,ctrl:false,alt:false,meta:false,from,active:from,targetId:1,timeOrigin:5000,eventTime:renderer+(mode==='stale'?-1:1),listenerTime:renderer+2};active=mode==='two-tabs'&&inputs.length===1?3:1;scroll=12;return {bindingBefore:b,bindingAfter:bind()};},capture:async()=>{const b=bind(),a=bind();if(mode==='bad-native')a.windowId='999';return {png:edgeFrame(mode==='blank'?{x:1000,y:1000,width:130,height:40}:undefined,mode!=='no-ring'),geometry:{cssWidth:300,cssHeight:240,pixelWidth:600,pixelHeight:480,surfaceKind:'owned-client-composited'},bindingBefore:b,bindingAfter:a};},close:async()=>{if(mode==='unconfirmed')throw Error('synthetic');return closed();}};
    await runDisplayChecks({selection:'create-review',startSession:async({scenario})=>{assert.equal(scenario,'narrow-keyboard-layout');return session;},record:async(result,extra)=>rows.push({result,extra})});
    const {result,extra}=rows[0];assert.equal(result.status,mode==='bad-native'?'fail':'blocked',`${mode}: ${result.reason}`);assert.ok(inputs.length<=(mode==='two-tabs'?2:1));for(const action of inputs){assert.equal(action[0].type,'key');assert.deepEqual(action[0].actions.map(x=>x.value),['\uE004','\uE004']);}
    if(['valid','no-ring'].includes(mode)){assert.equal(result.reason,'private Create edge review pending');assert.equal(result.evidence.checkpoints.createKeyboardScroll,true);assert.equal(result.evidence.checkpoints.focusObservations.create.asTabbed.geometry,'CLIPPED');assert.equal(result.evidence.checkpoints.createFocusPainted,undefined);assert.deepEqual(extra.createReview.geometry.clippedEdges,['BOTTOM']);assert.equal(extra.createReview.naturalScroll,true);const projected=validateCreateReview(result,extra.createReview,'d'.repeat(64));assert.equal(projected.role,'CREATE_AS_TABBED');assert.throws(()=>validateCreateReview(result,{...extra.createReview,naturalScroll:false},'d'.repeat(64)));const emitted=[],sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>emitted.push(JSON.parse(line))}),receipt=await sink(result,extra);assert.equal(receipt.createReviewRetained,false);assert.equal(emitted.length,1);assert.equal(emitted[0].createReviewUnavailable,true);assert.equal(emitted[0].evidence.checkpoints.createKeyboardFocus,true);}
    else if(mode==='two-tabs'){assert.equal(inputs.length,2);assert.equal(extra.createReview.naturalScroll,false);assert.equal(result.evidence.checkpoints.createKeyboardScroll,undefined);assert.equal(validateCreateReview(result,extra.createReview,'d'.repeat(64)).naturalScroll,false);}
    else {assert.equal(extra,undefined);if(['unsafe','blank','post-replacement'].includes(mode)){assert.equal(result.reason,'Create crop unavailable');assert.equal(result.evidence.checkpoints.focusObservations.create.asTabbed.geometry,'CLIPPED');}if(['already','dpr1','not-empty'].includes(mode))assert.equal(inputs.length,0);}
  }
});
function staticAt(r) {
  const master=decodePng(masterBytes),width=960,height=700,rows=Buffer.alloc((width*3+1)*height,255);
  for(let y=0;y<height;y++){const start=y*(width*3+1);rows[start]=0;for(let x=r.x;x<r.x+r.width;x++)if(y>=r.y&&y<r.y+r.height){const mx=Math.floor((x-r.x)/r.width*master.width),my=Math.floor((y-r.y)/r.height*master.height),src=(my*master.width+mx)*master.channels,dst=start+1+x*3;rows[dst]=master.pixels[src];rows[dst+1]=master.pixels[src+1];rows[dst+2]=master.pixels[src+2];}}
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(rows)),chunk('IEND',Buffer.alloc(0))]);
}
test('private logo crop keeps actual pixels only after exact bounds, asset and native proof',()=>{
  const ref=buildReference(readFileSync(new URL('../../../src/assets/vortex.png',import.meta.url)),masterBytes);
  const native={sessionId:'s',appSha256:'c'.repeat(64),appPid:3,windowId:'123',displayId:':99',targetId:'t',profileId:'p',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:100};
  const proof={eligible:true,mutationEpoch:0,mode:'motion',route:'today',origin:'null',documentUrl:native.documentUrl,now:200,timeOrigin:5000,width:960,height:700,dpr:1,scrollY:0,rect:art,hostId:1,imageId:2,staticId:3,imageSrc:'tauri://localhost/assets/vortex-test.png',staticSrc:'tauri://localhost/assets/vortex-static-test.png',canvas:[255,255,255]};
  const shot={png:frames[0],surfaceKind:'owned-client-composited',bindingBefore:native,bindingAfter:{...native,monotonicMs:101}};
  const make=(changes={})=>extractLogoFrame({shot,before:proof,after:{...proof,now:210},role:'MOTION_BEFORE_1',reference:ref,...changes});
  const out=make(),decoded=decodePng(out.png);assert.equal(decoded.width,150);assert.equal(decoded.height,150);assert.equal(decoded.channels,3);assert.equal(out.parentSha256,createHash('sha256').update(shot.png).digest('hex'));
  const parent=decodePng(shot.png);for(let y=0;y<150;y++)for(let x=0;x<150;x++){const a=(y*150+x)*3,b=((y+125)*960+x+525)*3;assert.deepEqual(decoded.pixels.subarray(a,a+3),parent.pixels.subarray(b,b+3));}
  for(const after of [{...proof,eligible:false,now:210},{...proof,now:210,mutationEpoch:1},{...proof,now:210,scrollY:1},{...proof,now:210,rect:{...art,x:501}},{...proof,now:210,imageId:4}])assert.throws(()=>make({after}));
  assert.throws(()=>make({reference:{...ref,assetSha256:'0'.repeat(64)}}));
  assert.throws(()=>make({shot:{...shot,bindingAfter:{...native,monotonicMs:101,foreground:false}}}));
  assert.throws(()=>make({shot:{...shot,png:Buffer.from('not a PNG')}}));
});
test('logo observer excludes unrelated paint, hidden target and generated content',()=>{
  const run=({overlay=false,pseudo=false,hidden=false,text=false}={})=>{
    const r=(x,y,w,h)=>({x,y,width:w,height:h,left:x,top:y,right:x+w,bottom:y+h});
    const style=(color='rgba(0, 0, 0, 0)')=>({display:'block',visibility:'visible',opacity:'1',boxShadow:'none',filter:'none',transform:'none',perspective:'none',clipPath:'none',mixBlendMode:'normal',textShadow:'none',backgroundImage:'none',backgroundColor:color,outlineStyle:'none',contain:'none',overflowX:'visible',overflowY:'visible',fontSize:'16px',zIndex:'auto',objectFit:'contain',position:'absolute',animationName:'none',transitionDuration:'0s',getPropertyValue:k=>k.startsWith('border-')&&k.endsWith('-width')||k.startsWith('padding-')||k==='-webkit-text-stroke-width'?'0px':'none'});
    const element=(parent,box,s)=>({parentElement:parent,ownStyle:s,getBoundingClientRect:()=>box,getClientRects:()=>[box],contains(other){for(let n=other;n;n=n.parentElement)if(n===this)return true;return false;}});
    const html=element(null,r(0,0,960,700),style('rgb(255, 255, 255)')),body=element(html,r(0,0,960,700),style()),host=element(body,r(500,100,200,200),style('rgb(212, 92, 47)'));
    const stat=element(host,r(500,100,200,200),style()),anim=element(host,r(500,100,200,200),{...style(),zIndex:'1'});Object.assign(stat,{complete:true,naturalWidth:640,naturalHeight:640,currentSrc:'tauri://localhost/assets/vortex-static-x.png'});Object.assign(anim,{complete:true,naturalWidth:640,naturalHeight:640,currentSrc:'tauri://localhost/assets/vortex-x.png'});host.children=[stat,anim];host.querySelector=q=>q==='.entrance-static'?stat:q==='.entrance-animated'?anim:null;
    if(hidden)host.ownStyle.display='none';const nodes=[html,body,host,stat,anim];if(overlay){const n=element(body,r(550,150,20,20),style());n.ownStyle.pointerEvents='none';nodes.push(n);}
    const textNode={nodeValue:'synthetic',parentElement:body};let visited=false;
    const document={documentElement:html,querySelector:q=>q==='.entrance'?host:q==='.app-shell'?{dataset:{route:'today'}}:null,querySelectorAll:()=>nodes,createTreeWalker:()=>({nextNode:()=>text&&!visited?(visited=true,textNode):null}),createRange:()=>({selectNodeContents(){},getClientRects:()=>[r(550,150,20,20)],detach(){}})};
    const context={window:{},document,URL,MutationObserver:class {observe(){}takeRecords(){return []}},NodeFilter:{SHOW_TEXT:4},performance:{timeOrigin:5000,now:()=>100},location:{origin:'null',href:'tauri://localhost/index.html'},innerWidth:960,innerHeight:700,devicePixelRatio:1,scrollY:0,getComputedStyle:(e,p)=>p?{content:pseudo&&e===body?'"X"':'none'}:e.ownStyle};
    return runInNewContext(`(function(){${LOGO_OBSERVE}})`,context)('motion').eligible;
  };
  assert.equal(run(),true);assert.equal(run({overlay:true}),false);assert.equal(run({text:true}),false);assert.equal(run({pseudo:true}),false);assert.equal(run({hidden:true}),false);
});
test('startup comparison releases only candidate RGB identical to later scoped static',()=>{
  const ref=buildReference(readFileSync(new URL('../../../src/assets/vortex.png',import.meta.url)),masterBytes);
  const native={sessionId:'s',appSha256:'c'.repeat(64),appPid:3,windowId:'123',displayId:':99',targetId:'t',profileId:'p',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:100};
  const proof={eligible:true,mutationEpoch:0,mode:'static',route:'today',origin:'null',documentUrl:native.documentUrl,now:200,timeOrigin:5000,width:960,height:700,dpr:1,scrollY:0,rect:art,hostId:1,imageId:3,staticId:3,imageSrc:'tauri://localhost/assets/vortex-static-test.png',staticSrc:'tauri://localhost/assets/vortex-static-test.png',canvas:[255,255,255]};
  const lateShot={png:staticFrame,surfaceKind:'owned-client-composited',bindingBefore:native,bindingAfter:{...native,monotonicMs:101}},geometry={cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700,dpr:1,surfaceKind:'owned-client-composited'};
  const args={candidate:{png:staticFrame,geometry},lateShot,before:proof,after:{...proof,now:210},reference:ref,staticMaster:masterBytes};const out=compareStartupCandidate(args);
  assert.equal(out.parentSha256,createHash('sha256').update(staticFrame).digest('hex'));assert.equal(decodePng(out.png).width,150);
  assert.throws(()=>compareStartupCandidate({...args,candidate:{png:frames[0],geometry}}));
  assert.throws(()=>compareStartupCandidate({...args,candidate:{png:staticFrame,geometry:{...geometry,dpr:2}}}));
  assert.throws(()=>compareStartupCandidate({...args,staticMaster:Buffer.from('wrong')}));
  const chunk=(type,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(type,4);data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const header=Buffer.alloc(13);header.writeUInt32BE(959);header.writeUInt32BE(700,4);header[8]=8;header[9]=2;
  const wrongDimensions=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',header),chunk('IDAT',deflateSync(Buffer.alloc((959*3+1)*700))),chunk('IEND',Buffer.alloc(0))]);
  assert.throws(()=>compareStartupCandidate({...args,candidate:{png:wrongDimensions,geometry}}),/capture dimensions/);
  assert.throws(()=>compareStartupCandidate({...args,after:{...proof,now:210,eligible:false}}));
});
test('motion review releases only bounded physical frames after a valid full close',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    for(const closeState of ['VALID','INVALID','LATE_STATIC','UNCLOSED','MOVED_STATIC','SCALED_STATIC','SCROLLED_STATIC','NO_EARLY_ROI']) {
      let renderer=100,shots=0,reduced=false,stopped=false,staticReads=0;const records=[];
      const postArt=closeState==='MOVED_STATIC'?{...art,x:art.x+6,y:art.y+6}:closeState==='SCALED_STATIC'?{...art,width:210,height:210}:art,postFrame=postArt===art?staticFrame:staticAt(postArt);
      const bind=()=>({sessionId:'motion-review',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'t',profileId:'p',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});
      const session={bind:async()=>bind(),observeRenderer:async(script,args=[])=>{
        if(stopped&&script.includes('DISPLAY_LOGO_OBSERVE'))staticReads++;if(closeState==='LATE_STATIC'&&staticReads===2)renderer=4600;const now=renderer+=10, mode=args[0],value={origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now,resourceStart:50,navStart:0,width:960,height:700,dpr:1,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:stopped?postArt:art,actionHit:true};
        if(script.includes('DISPLAY_LOGO_OBSERVE'))value.logoProof={...value,now:now+1,eligible:!(mode==='motion'&&closeState==='NO_EARLY_ROI'),mutationEpoch:0,mode,scrollY:mode==='static'&&closeState==='SCROLLED_STATIC'?10:0,rect:mode==='motion'?art:postArt,hostId:1,imageId:mode==='motion'?2:3,staticId:3,imageSrc:mode==='motion'?'tauri://localhost/assets/vortex-test.png':'tauri://localhost/assets/vortex-static-test.png',canvas:[255,255,255]};return value;
      },capture:async()=>({png:stopped?postFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>{if(closeState==='UNCLOSED')throw Error('synthetic');return {...closed(),timedEvidence:closeState==='INVALID'?'INVALID':'VALID'};}};
      await runDisplayChecks({selection:'motion-review',startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record:async(result,extra)=>{records.push({result,extra});}});
      assert.equal(records[0].result.status,'blocked');assert.equal(records[0].result.cleanup,closeState==='UNCLOSED'?'unconfirmed':'closed');
      if(closeState==='VALID'){const packet=records[0].extra?.logoReview;assert.deepEqual(packet?.frames.map(f=>f.role),['MOTION_BEFORE_1','MOTION_BEFORE_2','STATIC_AFTER_REDUCE']);assert.ok(packet.frames.every(f=>decodePng(f.png).width===150));}
      else if(['LATE_STATIC','MOVED_STATIC','SCALED_STATIC','SCROLLED_STATIC'].includes(closeState)){assert.deepEqual(records[0].extra?.logoReview.frames.map(f=>f.role),['MOTION_BEFORE_1','MOTION_BEFORE_2']);if(closeState!=='LATE_STATIC'){assert.equal(records[0].result.evidence.checkpoints.staticPaint,true);assert.equal(records[0].result.evidence.checkpoints.restoredNoRestart,true);}}else assert.equal(records[0].extra,undefined);
      if(closeState==='NO_EARLY_ROI'){assert.equal(records[0].result.evidence.checkpoints.staticPaint,true);assert.equal(records[0].result.evidence.checkpoints.restoredNoRestart,true);}
      if(closeState==='UNCLOSED')assert.equal(records[1].result.cleanup,'withheld');
    }
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
const assetPath=fileURLToPath(new URL('../../../src/assets/vortex.png',import.meta.url));
const cleaned=mask=>Uint8Array.from(mask,v=>v===1?1:0);
const alignmentAnchors=(route='today')=>[
  {role:route==='today'?'create':'save',box:{x:40,y:40,width:100,height:40},fill:[150,61,34],canvas:[246,240,234],visible:true,outset:0,sides:[true,true,true,true]},
  {role:route==='today'?'nav-today':'back-editor',box:{x:220,y:160,width:110,height:50},fill:[243,229,219],canvas:[246,240,234],visible:true,outset:0,sides:[true,true,true,true]}
];
function alignmentPng(anchors,{sx=1,sy=1,blank=false,shift=0,foreign=false,singleAxis=false,obscured=false,focusRing=false,cssWidth=400,cssHeight=300}={}) {
  const width=cssWidth*sx,height=cssHeight*sy,row=width*3+1,raw=Buffer.alloc(row*height);
  for(let y=0;y<height;y++)for(let x=0;x<width;x++) {
    let c=[246,240,234];const cx=x/sx,cy=y/sy;
    if(focusRing){const r=anchors[0].box,outer=cx>=r.x-6&&cx<r.x+r.width+6&&cy>=r.y-6&&cy<r.y+r.height+6,inner=cx>=r.x-3&&cx<r.x+r.width+3&&cy>=r.y-3&&cy<r.y+r.height+3;if(outer&&!inner)c=[21,78,117];}
    for(const [i,a] of anchors.entries()) {const r=a.box,dx=i===0?shift:0;if(!blank&&cx>=r.x+dx&&cx<r.x+r.width+dx&&((i===0&&singleAxis)||(cy>=r.y&&cy<r.y+r.height)))c=i===0&&foreign?[0,100,255]:a.fill;}
    if(obscured&&cx>=anchors[0].box.x&&cx<anchors[0].box.x+anchors[0].box.width&&cy>=anchors[0].box.y&&cy<anchors[0].box.y+anchors[0].box.height)c=[0,0,0];
    const p=y*row+1+x*3;raw[p]=c[0];raw[p+1]=c[1];raw[p+2]=c[2];
  }
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}
function alignmentState(anchors,dpr=1,route='today') {return {route,timeOrigin:5000,documentUrl:'tauri://localhost/index.html',width:400,height:300,dpr,anchors};}
test('client root alignment needs stable two-axis painted landmarks and scale',()=>{
  const anchors=alignmentAnchors(),state=alignmentState(anchors),capture=png=>({surfaceKind:'owned-client-composited',png});
  assert.doesNotThrow(()=>verifyAlignment(capture(alignmentPng(anchors)),state,structuredClone(state)));
  const scaled=alignmentState(anchors,2);assert.doesNotThrow(()=>verifyAlignment(capture(alignmentPng(anchors,{sx:2,sy:2})),scaled,structuredClone(scaled)));
  for(const options of [{blank:true},{shift:12},{foreign:true},{singleAxis:true},{obscured:true},{sx:2,sy:1}]) assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors,options)),state,structuredClone(state)));
  const translated=structuredClone(anchors);for(const anchor of translated){anchor.box.x+=6;anchor.box.y+=6;}
  assert.throws(()=>verifyAlignment(capture(alignmentPng(translated)),state,structuredClone(state)));
  const hidden=structuredClone(state);hidden.anchors[1].visible=false;assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors)),state,hidden));
  const stale=structuredClone(state);stale.anchors[0].box.x++;assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors)),state,stale));
  const ambiguous=structuredClone(state);ambiguous.anchors[1].canvas=[243,229,219];assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors)),ambiguous,ambiguous));
  const overlap=structuredClone(state);overlap.anchors[1].box={...overlap.anchors[0].box};assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors)),overlap,overlap));
  assert.throws(()=>verifyAlignment({png:alignmentPng(anchors)},state,state));
  assert.doesNotThrow(()=>verifyAlignment({surfaceKind:'owned-content-child'},null,null));
});
test('300x240 Create alignment tolerates offscreen nav but rejects wrong registration and pixels',()=>{
  const create=alignmentAnchors()[0];create.box={x:40,y:50,width:100,height:40};create.outset=6;
  const state={route:'today',timeOrigin:5000,documentUrl:'tauri://localhost/index.html',width:300,height:240,dpr:1,anchors:[create,null]};
  const screenshot=opts=>({surfaceKind:'owned-client-composited',png:alignmentPng([create],{cssWidth:300,cssHeight:240,focusRing:true,...opts})});
  const normal=screenshot({});assert.doesNotThrow(()=>verifyCreateAlignment(normal,state,structuredClone(state),create.box));
  assert.ok(paintedFocus(normal.png,{width:300,height:240},create.box,{style:'solid',width:3,offset:3,color:[21,78,117]}).count>0);
  const staleNav=structuredClone(state);staleNav.anchors[1]={role:'nav-today',box:{x:1,y:-200,width:40,height:40}};assert.doesNotThrow(()=>verifyCreateAlignment(normal,state,staleNav,create.box));
  assert.throws(()=>verifyAlignment(normal,state,structuredClone(state)));
  for(const options of [{blank:true},{shift:6},{foreign:true},{singleAxis:true},{obscured:true},{sx:2,sy:1}])assert.throws(()=>verifyCreateAlignment(screenshot(options),state,structuredClone(state),create.box));
  const stale=structuredClone(state);stale.anchors[0].box.x++;assert.throws(()=>verifyCreateAlignment(normal,state,stale,create.box));
  const wrong=structuredClone(state);wrong.anchors[0].role='other';assert.throws(()=>verifyCreateAlignment(normal,wrong,wrong,create.box));
  const clipped=structuredClone(state);clipped.anchors[0].box.x=2;assert.throws(()=>verifyCreateAlignment(normal,clipped,clipped,clipped.anchors[0].box));
  assert.throws(()=>verifyCreateAlignment({...normal,surfaceKind:'unknown'},state,state,create.box));
  assert.throws(()=>verifyCreateAlignment(normal,state,state,{...create.box,x:46}));
});
test('editor alignment accepts only a visible, separate aim or Back landmark',()=>{
  const back=alignmentAnchors('editor'),state=alignmentState(back,1,'editor'),capture={surfaceKind:'owned-client-composited',png:alignmentPng(back)};
  assert.doesNotThrow(()=>verifyAlignment(capture,state,structuredClone(state)));
  const aim=structuredClone(state);aim.anchors[1].role='aim';assert.doesNotThrow(()=>verifyAlignment(capture,aim,structuredClone(aim)));
  aim.anchors[1].visible=false;assert.throws(()=>verifyAlignment(capture,aim,aim));
  aim.anchors[1].visible=true;aim.anchors[1].role='other';assert.throws(()=>verifyAlignment(capture,aim,aim));
});
test('tight Save and Back gap with painted focus selects safe two-axis neighborhoods',()=>{
  const anchors=alignmentAnchors('editor');anchors[0].box={x:40,y:80,width:100,height:48};anchors[0].outset=6;anchors[1].box={x:154.4,y:80,width:110,height:48};
  const state=alignmentState(anchors,1,'editor'),capture=png=>({surfaceKind:'owned-client-composited',png});
  assert.doesNotThrow(()=>verifyAlignment(capture(alignmentPng(anchors,{focusRing:true})),state,structuredClone(state)));
  assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors,{focusRing:true,foreign:true})),state,structuredClone(state)));
  const unsafe=structuredClone(state);unsafe.anchors[1].sides=[true,false,true,true];assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors,{focusRing:true})),unsafe,unsafe));
  const crowded=structuredClone(state);crowded.anchors[1].box.x=145;assert.throws(()=>verifyAlignment(capture(alignmentPng(anchors,{focusRing:true})),crowded,crowded));
});
test('approved APNG supplies distinguishable intermediate masks',()=>{
  const ref=buildReference(readFileSync(new URL('../../../src/assets/vortex.png',import.meta.url)),masterBytes);
  const matches=[],errors=[];
  for(const index of [20,40,60,80,100,120,140,160]) {
    try { const result=matchIntermediate(png(0,null,false,false,cleaned(ref.frames[index])),{width:960,height:700},art,ref);matches.push([index,result]); } catch(e) {errors.push([index,e.message]);}
  }
  assert.ok(matches.length>0,JSON.stringify(errors));
});
test('single-frame matching rejects endpoints, blank, unrelated and obscured silhouette',()=>{
  const bytes=readFileSync(assetPath),ref=buildReference(bytes,masterBytes),view={width:960,height:700};
  const image=mask=>png(0,null,false,false,mask);
  const candidate=cleaned(ref.frames[80]);
  assert.ok(matchIntermediate(image(candidate),view,art,ref).exclusionDistance>=.25);
  for(const mask of [cleaned(ref.frames[0]),cleaned(ref.frames[170]),cleaned(ref.staticMask),new Uint8Array(128*128)]) assert.throws(()=>matchIntermediate(image(mask),view,art,ref));
  assert.throws(()=>matchIntermediate(frames[0],view,art,ref));
  assert.throws(()=>matchIntermediate(image(candidate),view,{...art,width:199},ref));
  const hidden=Uint8Array.from(candidate);let marked=0,total=candidate.reduce((n,v)=>n+(v===1),0);
  for(let i=0;i<hidden.length && marked<Math.ceil(total*.1);i++)if(hidden[i]===1){hidden[i]=2;marked++;}
  assert.throws(()=>matchIntermediate(image(hidden),view,art,ref));
  const corrupt=Buffer.from(bytes);corrupt[100]^=1;assert.throws(()=>buildReference(corrupt,masterBytes),/hash/);
  assert.throws(()=>buildReference(bytes,Buffer.from('wrong')),/hash/);
});
function focusPng(width=400,height=300,{mode='valid',dx=0,dy=0,scale=1}={}) {
  const pixelWidth=width*scale,pixelHeight=height*scale,row=pixelWidth*3+1,raw=Buffer.alloc(row*pixelHeight,255);
  for(let y=0;y<pixelHeight;y++){raw[y*row]=0;for(let x=0;x<pixelWidth;x++) {
    const px=x/scale-dx,py=y/scale-dy,outer=px>=24&&px<166&&py>=224&&py<276,inner=px>=27&&px<163&&py>=227&&py<273;
    const horizontal=py<227||py>=273,vertical=px<27||px>=163;
    let paint=outer&&!inner;
    if(mode==='blank')paint=false;
    if(mode==='horizontal')paint&&=horizontal;if(mode==='vertical')paint&&=vertical;
    if(mode==='fragments')paint&&=(px+py)%7===0;
    if(mode==='islands')paint&&=(horizontal&&[62,95,127].some(c=>Math.abs(px-c)<=3))||(vertical&&[240,250,260].some(c=>Math.abs(py-c)<=3));
    if(mode==='neighbor')paint=px>=20&&px<24&&py>=230&&py<270;
    if(paint){const i=y*row+1+x*3;raw[i]=21;raw[i+1]=78;raw[i+2]=117;}
  }}
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(pixelWidth);h.writeUInt32BE(pixelHeight,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}

test('pixel gate requires actual changing bounded branded pixels',()=>{
  assert.equal(decodePng(frames[0]).width,960);
  assert.ok(compareArt(frames[0],frames[1],{width:960,height:700},art).changed>=32);
  assert.throws(()=>compareArt(frames[0],frames[0],{width:960,height:700},art),/No independently changing/);
  assert.throws(()=>decodePng(Buffer.from('broken')),/Unsupported PNG/);
  const damaged=Buffer.from(frames[0]);damaged[damaged.length-1]^=1;assert.throws(()=>decodePng(damaged),/CRC/);
  assert.equal(crc32(Buffer.from('123456789')),0xcbf43926);
  assert.throws(()=>paintedFocus(frames[0],{width:960,height:700},{x:0,y:0,width:130,height:40},{style:'solid',width:3,offset:3,color:[21,78,117]}),/clipped/);
  assert.ok(compareStatic(staticFrame,masterBytes,{width:960,height:700},art).foregroundMatch>0);
  assert.throws(()=>compareStatic(frames[0],masterBytes,{width:960,height:700},art),/does not match/);
});
test('paired focus requires new outline support on both axes at fixed geometry',()=>{
  const view={width:400,height:300},box={x:30,y:230,width:130,height:40},outline={style:'solid',width:3,offset:3,color:[21,78,117]};
  const before=focusPng(400,300,{mode:'blank'}),after=focusPng();
  assert.ok(paintedFocus(after,view,box,outline,before).count>0);
  assert.throws(()=>paintedFocus(after,view,box,outline,after));
  assert.throws(()=>paintedFocus(focusPng(400,300,{mode:'horizontal'}),view,box,outline,before));
  assert.throws(()=>paintedFocus(focusPng(400,300,{mode:'vertical'}),view,box,outline,before));
  assert.throws(()=>paintedFocus(focusPng(400,300,{dx:6,dy:6}),view,box,outline,before));
});
test('narrow focus requires separately contrasting actual surrounding canvas on both axes',()=>{
  const anchor=alignmentAnchors()[0];anchor.box={x:30,y:70,width:130,height:40};anchor.outset=6;
  const png=alignmentPng([anchor],{cssWidth:300,cssHeight:240,focusRing:true}),view={width:300,height:240},outline={width:3,offset:3,color:[21,78,117]};
  assert.doesNotThrow(()=>outlineSurround(png,view,anchor.box,outline,anchor.canvas));
  assert.throws(()=>outlineSurround(png,view,anchor.box,{...outline,color:anchor.canvas},anchor.canvas));
  assert.throws(()=>outlineSurround(png,view,anchor.box,outline,[0,0,0]));
  assert.throws(()=>outlineSurround(png,view,{...anchor.box,x:0},outline,anchor.canvas));
});
test('focus proof requires the measured solid outline on separated horizontal and vertical runs',()=>{
  const view={width:400,height:300},box={x:30,y:230,width:130,height:40},outline={style:'solid',width:3,offset:3,color:[21,78,117]};
  assert.ok(paintedFocus(focusPng(),view,box,outline).count>=36);
  assert.ok(paintedFocus(focusPng(400,300,{scale:2}),view,box,outline).count>=36);
  for(const mode of ['horizontal','vertical','fragments','islands','neighbor'])assert.throws(()=>paintedFocus(focusPng(400,300,{mode}),view,box,outline),/Focus color not visible/);
  assert.throws(()=>paintedFocus(focusPng(400,300,{dx:7,dy:7}),view,box,outline),/Focus color not visible/);
  assert.throws(()=>paintedFocus(focusPng(),view,box,{...outline,offset:12}),/Focus color not visible/);
  assert.throws(()=>paintedFocus(focusPng(),view,box,{...outline,offset:0}),/mapping unavailable/);
  assert.throws(()=>paintedFocus(focusPng(),view,box,{...outline,style:'dotted'}),/mapping unavailable/);
});
function diagnosticFocusState(now=100) {
  const a=alignmentAnchors('editor');a[0].box={x:30,y:230,width:130,height:40};a[0].outset=6;a[1].box={x:174.4,y:230,width:110,height:40};
  return {route:'editor',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now,width:400,height:300,dpr:1,saveFocused:true,outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],focusRect:{...a[0].box},anchors:a};
}
test('focus review image is only the exact fixed 12-tile schematic, not source pixels',()=>{
  const before=diagnosticFocusState(),after=diagnosticFocusState(110),shot={png:focusPng()},out=decodePng(diagnosticFocus(shot,before,after));let blue=0;
  const rectangles=[];for(const x of [28,56,84])for(const y of [12,100])rectangles.push([x,y]);for(const x of [12,100])for(const y of [28,56,84])rectangles.push([x,y]);
  for(let y=0;y<128;y++)for(let x=0;x<128;x++){const i=(y*128+x)*3,inside=rectangles.some(([u,v])=>x>=u&&x<u+16&&y>=v&&y<v+16),rgb=[out.pixels[i],out.pixels[i+1],out.pixels[i+2]];
    if(inside){assert.deepEqual(rgb,[21,78,117]);blue++;}else assert.deepEqual(rgb,[96,96,96]);}
  assert.equal(blue,12*16*16);
  assert.doesNotThrow(()=>validateDiagnosticPng(diagnosticFocus(shot,before,after),'FOCUS_BANDS'));
  assert.throws(()=>validateDiagnosticPng(diagnosticFocus(shot,before,after),'MOTION_ART'));
  for(const [x,y] of [[50,240],[180,240]])assert.deepEqual(diagnosticFocus({png:overlayGlyph(shot.png,x,y,[21,78,117])},before,after),diagnosticFocus(shot,before,after));
  const overlap=structuredClone(before);overlap.anchors[1].box.x=161;assert.throws(()=>diagnosticFocus(shot,overlap,overlap));
});
test('narrow focus schematic is fixed tiles and rejects wrong role or clipped geometry',()=>{
  const anchors=alignmentAnchors('editor');anchors[0].box={x:30,y:70,width:130,height:40};anchors[0].outset=6;
  const before={route:'editor',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:100,width:300,height:240,dpr:1,focus:'save',focusVisible:true,scrollY:50,focusRect:anchors[0].box,outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117]},after={...before,now:110};
  const png=alignmentPng([anchors[0]],{cssWidth:300,cssHeight:240,focusRing:true}),shot={png};
  const schematic=diagnosticNarrow(shot,before,after,'save');validateDiagnosticPng(schematic,'FOCUS_BANDS');
  assert.deepEqual(diagnosticNarrow({png:overlayGlyph(png,60,80,[0,0,0])},before,after,'save'),schematic);
  assert.throws(()=>diagnosticNarrow(shot,before,after,'create'));
  assert.throws(()=>diagnosticNarrow(shot,{...before,focusRect:{...before.focusRect,y:0}},{...after,focusRect:{...after.focusRect,y:0}},'save'));
});
test('an unrelated moving blue overlay over static artwork is not branded motion',()=>{
  assert.throws(()=>compareArt(frames[0],png(0,null,true),{width:960,height:700},art),/No independently changing/);
});

function fake({changing=true,foreground=true,late=false,staleEvent=false,coarseTimer=false,sequence=null,initialTime=100,advanceShot=0}={}) {
  let clock=0,renderer=initialTime,shots=0,route='today',used=0,witness=[];
  const bind=()=>({sessionId:'synthetic-session',appSha256:'a'.repeat(64),appPid:100,displayId:':99',windowId:'123',targetId:'synthetic-target',profileId:'synthetic-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground,monotonicMs:++clock});
  const state=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=20,navStart:0,resourceStart:50,width:960,height:700,visualWidth:960,visualHeight:700,reduced:false,constrained:false,
    route,focus:route==='editor'?'title':null,animated:route==='today',animationVisible:route==='today',animationSrc:'tauri://localhost/assets/vortex-test.png',animationRect:art,staticVisible:true,
    unobscured:true,point:{x:100,y:150},actionHit:true,editor:route==='editor',witness});
  const session={
    bind:async()=>bind(),
    observeRenderer:async script=>script.includes('DISPLAY_WITNESS')?{timeOrigin:5000,now:renderer+=20}:state(),
    capture:async()=>{const bindingBefore=bind(),image=sequence?sequence[Math.min(shots++,sequence.length-1)]:frames[changing?Math.min(shots++,1):0];renderer+=advanceShot;return {png:image,geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore,bindingAfter:bind()};},
    input:async actions=>{used++;assert.equal(actions[0].type,'pointer');const before=bind();route='editor';renderer=late?4600:renderer+20;witness=[{type:'pointerdown',trusted:true,eventTime:staleEvent==='down'?1:renderer-2,listenerTime:coarseTimer?renderer+1:renderer-1,timeOrigin:5000,action:'create'},{type:'click',trusted:true,eventTime:staleEvent==='click'?1:coarseTimer?renderer-2:renderer-1,listenerTime:coarseTimer?renderer+2:renderer,timeOrigin:5000,action:'create'}];return {bindingBefore:before,bindingAfter:bind()};},
    close:async()=>closed()
  };
  return {session,used:()=>used,shots:()=>shots};
}
function addLandmarks(bytes,anchors) {
  const p=decodePng(bytes),row=p.width*3+1,raw=Buffer.alloc(row*p.height);
  for(let y=0;y<p.height;y++)for(let x=0;x<p.width;x++) {
    const i=(y*p.width+x)*p.channels,j=y*row+1+x*3;let c=[p.pixels[i],p.pixels[i+1],p.pixels[i+2]];
    for(const a of anchors) {const r=a.box;if(x>=r.x&&x<r.x+r.width&&y>=r.y&&y<r.y+r.height)c=a.fill;}
    raw[j]=c[0];raw[j+1]=c[1];raw[j+2]=c[2];
  }
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(p.width);h.writeUInt32BE(p.height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}
function overlayGlyph(bytes,gx,gy,color) {
  const p=decodePng(bytes),row=p.width*3+1,raw=Buffer.alloc(row*p.height),glyph=['11111','10000','10000','11110','10000','10000','11111'];
  for(let y=0;y<p.height;y++)for(let x=0;x<p.width;x++) {const i=(y*p.width+x)*p.channels,j=y*row+1+x*3,dx=x-gx,dy=y-gy,c=dy>=0&&dy<7&&dx>=0&&dx<5&&glyph[dy][dx]==='1'?color:[p.pixels[i],p.pixels[i+1],p.pixels[i+2]];raw[j]=c[0];raw[j+1]=c[1];raw[j+2]=c[2];}
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(p.width);h.writeUInt32BE(p.height,4);h[8]=8;h[9]=2;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}
async function execute(first) {
  const records=[];
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return first.session;throw unsupported();},record:recorder(records)});
  return records;
}
test('client-composited motion is aligned privately before acceptance; owned-child remains independent',async()=>{
  const anchors=alignmentAnchors().map(a=>({...a,canvas:[255,255,255]}));
  const f=fake({sequence:frames.map(p=>addLandmarks(p,anchors))}),observe=f.session.observeRenderer,capture=f.session.capture;
  f.session.observeRenderer=async(...args)=>{const v=await observe(...args);if(args[0].includes('DISPLAY_STATE'))v.anchors=structuredClone(anchors);return v;};
  f.session.capture=async(...args)=>{const v=await capture(...args);v.geometry.surfaceKind='owned-client-composited';return v;};
  const rows=await execute(f);assert.equal(rows[0].status,'pass');assert.equal(f.used(),1);assert.doesNotMatch(JSON.stringify(rows),/"anchors"|"canvas"|"fill"/);
  const child=await execute(fake());assert.equal(child[0].status,'pass');
  const invalid=fake(),original=invalid.session.capture;invalid.session.capture=async(...args)=>{const v=await original(...args);v.geometry.surfaceKind='unknown';return v;};
  const rejected=await execute(invalid);assert.equal(rejected[0].status,'blocked');assert.equal(invalid.used(),0);
});
test('single-frame composited alignment is evaluated after the trusted Create',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH,ref=buildReference(readFileSync(assetPath),masterBytes),anchors=alignmentAnchors().map(a=>({...a,canvas:[255,255,255]}));
  try {
    process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    for(const aligned of [true,false]) {
      const image=png(0,null,false,false,cleaned(ref.frames[80])),f=fake({sequence:[aligned?addLandmarks(image,anchors):image]}),observe=f.session.observeRenderer,capture=f.session.capture;
      f.session.observeRenderer=async(...args)=>{const v=await observe(...args);if(args[0].includes('DISPLAY_STATE'))v.anchors=structuredClone(anchors);return v;};
      f.session.capture=async(...args)=>{const v=await capture(...args);v.geometry.surfaceKind='owned-client-composited';return v;};
      const row=(await execute(f))[0];assert.equal(f.used(),1);assert.equal(row.status,aligned?'pass':'blocked');
      if(aligned)assert.equal(row.evidence.composite.kind,'asset-matched-intermediate');
      else assert.equal(row.evidence.checkpoints.trustedCreateWithinLimit,true);
      assert.doesNotMatch(JSON.stringify(row),/"anchors"|"canvas"|"fill"/);
    }
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('timed early operations use exact guards and full post-audit before close',async()=>{
  const f=fake(),s=f.session,stamp=s.bind,observe=s.observeRenderer,capture=s.capture,input=s.input,close=s.close,events=[];
  s.bind=async()=>{events.push('full-bind');return stamp();};
  s.observeRendererBound=async(script,args,options)=>{assert.deepEqual(options,{guard:'timed'});events.push('timed-read');const bindingBefore=await stamp(),value=await observe(script,args),bindingAfter=await stamp();if(value.dpr===undefined)value.dpr=1;return {value,bindingBefore,bindingAfter};};
  s.capture=async options=>{assert.deepEqual(options,{guard:'timed'});events.push('timed-capture');return capture();};
  s.input=async(actions,options)=>{assert.deepEqual(options,{guard:'timed'});events.push('timed-input');return input(actions);};
  s.close=async()=>{events.push('close');return close();};
  const row=(await execute(f))[0];assert.equal(row.status,'pass');assert.equal(events[0],'full-bind');assert.equal(events.at(-2),'full-bind');assert.equal(events.at(-1),'close');assert.ok(events.indexOf('timed-input')<events.lastIndexOf('full-bind'));
});
test('timed binding rejection and failed post-audit never produce a pass and still close',async()=>{
  for(const mode of ['missing','target','foreground','post-audit','post-missing','abort']) {
    const f=fake(),s=f.session,stamp=s.bind,observe=s.observeRenderer,capture=s.capture,close=s.close,events=[];let full=0,reads=0;
    s.bind=async()=>{events.push('full-bind');if(++full===2&&mode==='post-audit')throw Error('audit unavailable');if(full===2&&mode==='post-missing')return null;return stamp();};
    s.observeRendererBound=async(script,args,options)=>{assert.deepEqual(options,{guard:'timed'});const bindingBefore=await stamp(),value=await observe(script,args),bindingAfter=await stamp();if(value.dpr===undefined)value.dpr=1;
      if(++reads===1&&mode==='missing')return {value,bindingBefore};if(reads===1&&mode==='target')bindingAfter.targetId='different';if(reads===1&&mode==='foreground')bindingAfter.foreground=false;return {value,bindingBefore,bindingAfter};};
    s.capture=async options=>{assert.deepEqual(options,{guard:'timed'});if(mode==='abort')throw Object.assign(Error('private'),{code:'SYNTHETIC_CAPTURE'});return capture();};
    s.close=async()=>{events.push('close');return close();};
    const row=(await execute(f))[0];assert.notEqual(row.status,'pass');assert.equal(row.cleanup,'closed');assert.equal(events[0],'full-bind');assert.equal(events.at(-2),'full-bind');assert.equal(events.at(-1),'close');
    if(mode==='post-audit'||mode==='post-missing'){assert.equal(f.used(),1);assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.ok(row.evidence?.timing);}
    if(mode==='abort')assert.match(row.reason,/SYNTHETIC_CAPTURE/);
  }
});
test('timed close requires VALID without discarding closed ownership or later rows',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
    for(const mode of ['VALID','INVALID','ABSENT','UNKNOWN']) {
      const f=fake(),six=fakeLayout('600x480',{sha:'a'}),rows=[],attachments=[];
      f.session.close=async()=>mode==='ABSENT'?{rootExited:true,ownedProcessesZero:true}:{rootExited:true,ownedProcessesZero:true,timedEvidence:mode};
      f.session.timing=()=>({bindCount:4,bindTotalMs:20,bindMaxMs:9,captureMs:10,inputMs:2});
      await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;if(scenario==='minimum-keyboard-layout')return six;throw unsupported();},record:async(result,artwork)=>{rows.push(structuredClone(result));if(artwork){attachments.push(artwork);return {artworkFramesRetained:true};}}});
      assert.equal(rows[0].cleanup,'closed');assert.equal(rows[3].status,'pass');
      if(mode==='VALID'){assert.equal(rows[0].status,'pass');assert.equal(rows[0].nativeBindingVerified,true);assert.equal(attachments.length,1);}
      else {assert.equal(rows[0].status,'blocked');assert.equal(Object.hasOwn(rows[0],'nativeBindingVerified'),false);assert.match(rows[0].reason,/timed close/);assert.equal(attachments.length,0);assert.deepEqual(Object.keys(rows[0].evidence).sort(),['ownerTiming','timing']);}
    }
    const failed=fake({late:true});failed.session.close=async()=>({rootExited:true,ownedProcessesZero:true,timedEvidence:'INVALID'});
    const row=(await execute(failed))[0];assert.equal(row.status,'fail');assert.equal(row.cleanup,'closed');assert.match(row.reason,/trusted input timing/);
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('early post-audit failure with valid close publishes no scene checkpoints',async()=>{
  const f=fake(),s=f.session,stamp=s.bind,observe=s.observeRenderer;let full=0;const rows=[];
  s.bind=async()=>{if(++full===2)throw Error('audit unavailable');return stamp();};
  s.observeRendererBound=async(script,args)=>{const bindingBefore=await stamp(),value=await observe(script,args),bindingAfter=await stamp();if(value.dpr===undefined)value.dpr=1;return {value,bindingBefore,bindingAfter};};
  const sink=createRecorder({artifactSha256:'a'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return s;throw unsupported();},record:sink});
  const row=rows[0];assert.equal(f.used(),1);assert.equal(row.status,'blocked');assert.equal(row.cleanup,'closed');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.ok(row.evidence?.timing);assert.match(row.reason,/post-timed audit/);
});
test('missing timed in-flight media bracket is withheld and full audit precedes close',async()=>{
  const f=fake(),s=f.session,stamp=s.bind,close=s.close,events=[],records=[];
  s.bind=async()=>{events.push('full-bind');return stamp();};
  s.setMediaBound=async(feature,value,options)=>{assert.equal(feature,'prefers-reduced-motion');assert.equal(value,'reduce');assert.deepEqual(options,{guard:'timed'});events.push('media');return {value:{source:'gtk-xsettings'},bindingBefore:await stamp()};};
  s.close=async()=>{events.push('close');return close();};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return s;throw unsupported();},record:recorder(records)});
  assert.notEqual(records[2].status,'pass');assert.equal(records[2].cleanup,'closed');assert.ok(events.includes('media'));assert.deepEqual(events.slice(-2),['full-bind','close']);
});
test('one matched physical sample is verified after timely trusted Create and withheld on late input or bad provenance',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  const ref=buildReference(readFileSync(assetPath),masterBytes),sample=png(0,null,false,false,cleaned(ref.frames[80]));
  try {
    process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    const f=fake({sequence:[sample]}),records=await execute(f);
    assert.equal(records[0].status,'pass');assert.equal(f.used(),1);
    assert.equal(records[0].evidence.composite.kind,'asset-matched-intermediate');
    assert.equal(records[0].evidence.composite.frames.length,1);
    assert.equal(records[0].evidence.timing.capturesCompleted,2);
    assert.equal(records[0].evidence.checkpoints.trustedCreateWithinLimit,true);
    assert.equal(records[0].evidence.checkpoints.editorTitleFocus,true);
    const late=fake({sequence:[sample],late:true}),lateRecords=await execute(late);
    assert.notEqual(lateRecords[0].status,'pass');assert.equal(late.used(),1);
    assert.notEqual(lateRecords[0].evidence?.checkpoints?.trustedCreateWithinLimit,true);
    process.env.KAREERO_ENTRANCE_ANIMATION_PATH='relative-unapproved.png';
    const invalid=fake({sequence:[sample]}),invalidRecords=await execute(invalid);
    assert.notEqual(invalidRecords[0].status,'pass');assert.equal(invalid.used(),1);
  } finally { if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old; }
});
test('optional second capture respects the measured budget and never gates the single frame on a qualified request failure',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH,ref=buildReference(readFileSync(assetPath),masterBytes),sample=png(0,null,false,false,cleaned(ref.frames[80]));
  try {process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    const near=fake({sequence:[sample],initialTime:3250}),rows=await execute(near);assert.equal(near.shots(),1);assert.equal(near.used(),1);assert.equal(rows[0].status,'pass');
    for(const mode of ['qualified','corrupt','local-format']) {
      const f=fake({sequence:[sample]}),capture=f.session.capture,stamp=f.session.bind;let calls=0;
      f.session.capture=async(...args)=>{if(++calls===2){if(mode==='local-format')return {...await capture(...args),png:Buffer.from('invalid')};const bindingBefore=await stamp(),bindingAfter=await stamp();if(mode==='corrupt')bindingAfter.targetId='other';throw Object.assign(Error('private'),{code:'CAPTURE_INVALID',guardStage:'REQUEST',bindingBefore,bindingAfter});}return capture(...args);};
      const r=await execute(f);assert.equal(f.used(),mode==='corrupt'?0:1);assert.equal(r[0].status,mode==='corrupt'?'fail':'pass');
      if(mode!=='corrupt'){assert.equal(r[0].evidence.timing.capturesCompleted,1);assert.equal(r[0].evidence.timing.sampleIndex,0);assert.ok(r[0].evidence.timing.sampleAfterElapsedMs<=r[0].evidence.timing.beforeInputElapsedMs);}
    }
  }finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('failed optional pair followed by a valid reference pass submits only accepted artwork',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH,ref=buildReference(readFileSync(assetPath),masterBytes),sample=png(0,null,false,false,cleaned(ref.frames[80])),f=fake({sequence:[sample]}),seen=[];
  try {process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;throw unsupported();},record:async(result,extra)=>{seen.push({result,extra});return extra?.artworkFrames?{artworkFramesRetained:true}:undefined;}});
    assert.equal(seen[0].result.status,'pass');assert.equal(seen[0].result.evidence.composite.kind,'asset-matched-intermediate');assert.ok(seen[0].result.evidence.visualFailures.includes('MOTION_PAIR'));assert.equal(seen[0].extra.artworkFrames.length,1);assert.equal(seen[0].extra.diagnosticFrames,undefined);
  }finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('deadline before first capture retains zero and the actual sample index',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {
    delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
    const first=await execute(fake({initialTime:4550}));
    assert.notEqual(first[0].status,'pass');assert.equal(first[0].evidence.timing.sampleIndex,0);assert.equal(first[0].evidence.timing.capturesCompleted,0);
    const later=await execute(fake({advanceShot:4360}));
    assert.notEqual(later[0].status,'pass');assert.equal(later[0].evidence.timing.sampleIndex,0);assert.equal(later[0].evidence.timing.capturesCompleted,1);
    assert.ok(later[0].evidence.timing.sampleBeforeElapsedMs<=later[0].evidence.timing.sampleAfterElapsedMs);
    const output=[];await createRecorder({artifactSha256:'a'.repeat(64),emit:r=>output.push(r)})(later[0]);assert.equal(output.length,1);
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('second capture failure keeps only current timing and bounded owner and X11 diagnostics',async()=>{
  const f=fake(),capture=f.session.capture;let calls=0;
  const topology={inspected:4,intersecting:2,full:1,partial:1,sameClient:1,otherClient:0,ownershipUnknown:0,complete:true,privateValue:'discard'};
  f.session.capture=async()=>{if(++calls===2)throw Object.assign(new Error('private error'),{code:'X11_VISIBILITY_UNAVAILABLE',x11Diagnostic:{stage:'capture',phase:'STACKING',topology,privateValue:'discard'}});return capture();};
  f.session.timing=()=>({bindCount:7,bindTotalMs:55,bindMaxMs:20,captureMs:31,inputMs:0,startSessionMs:100,sessionRequestMs:-1,initialAuditMs:20,privateValue:'discard'});
  const records=await execute(f),row=records[0];
  assert.equal(row.status,'blocked');assert.equal(row.cleanup,'closed');assert.equal(row.evidence.timing.sampleIndex,1);assert.equal(row.evidence.timing.capturesCompleted,1);
  assert.equal(Object.hasOwn(row.evidence.timing,'sampleAfterElapsedMs'),false);assert.equal(row.evidence.timing.phase,'sample-capture');
  assert.deepEqual(row.evidence.x11Diagnostic,{stage:'capture',phase:'STACKING',topology:{inspected:4,intersecting:2,full:1,partial:1,sameClient:1,otherClient:0,ownershipUnknown:0,complete:true}});
  assert.deepEqual(row.evidence.ownerTiming,{bindCount:7,bindTotalMs:55,bindMaxMs:20,captureMs:31,inputMs:0,startSessionMs:100,initialAuditMs:20});
  assert.doesNotMatch(JSON.stringify(row),/private/);
  const output=[];await createRecorder({artifactSha256:'a'.repeat(64),emit:r=>output.push(r)})(row);assert.equal(output.length,1);
});
test('malformed optional diagnostics do not alter failure, cleanup or later rows',async()=>{
  const f=fake();f.session.capture=async()=>{throw Object.assign(new Error('hidden'),{code:'X11_VISIBILITY_UNAVAILABLE',x11Diagnostic:{stage:'capture',phase:'STACKING',topology:{inspected:1}}});};
  f.session.timing=()=>({bindCount:1,bindTotalMs:1,bindMaxMs:2,captureMs:0,inputMs:0});
  const row=(await execute(f))[0];assert.equal(row.status,'blocked');assert.equal(row.cleanup,'closed');assert.match(row.reason,/X11_VISIBILITY_UNAVAILABLE/);
  assert.equal(row.evidence?.x11Diagnostic,undefined);assert.equal(row.evidence?.ownerTiming,undefined);
  const throws=fake();throws.session.capture=async()=>{const error=Object.assign(new Error('hidden'),{code:'X11_VISIBILITY_UNAVAILABLE'});Object.defineProperty(error,'x11Diagnostic',{get(){throw Error('hidden')}});throw error;};
  throws.session.timing=()=>{throw Error('hidden')};const second=(await execute(throws))[0];
  assert.equal(second.status,'blocked');assert.equal(second.cleanup,'closed');assert.match(second.reason,/X11_VISIBILITY_UNAVAILABLE/);
  assert.equal(second.evidence?.x11Diagnostic,undefined);assert.equal(second.evidence?.ownerTiming,undefined);
});
test('qualified failed start retains only valid X11 data without changing launch disposition',async()=>{
  const rows=[];await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')throw Object.assign(unsupported(),{x11Diagnostic:{stage:'foreground-before',phase:'OWNERSHIP',topology:null,privateValue:'discard'}});throw unsupported();},record:recorder(rows)});
  assert.equal(rows[0].cleanup,'not-opened');assert.equal(rows[0].status,'blocked');assert.deepEqual(rows[0].evidence.x11Diagnostic,{stage:'foreground-before',phase:'OWNERSHIP',topology:null});assert.doesNotMatch(JSON.stringify(rows),/privateValue/);
});
test('single-frame endpoints and missing custody withhold acceptance without losing valid input checkpoints',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH,ref=buildReference(readFileSync(assetPath),masterBytes);
  try {
    process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    const endpoint=fake({sequence:[png(0,null,false,false,cleaned(ref.frames[170]))]}),endRecords=await execute(endpoint);
    assert.notEqual(endRecords[0].status,'pass');assert.equal(endpoint.used(),1);assert.equal(endRecords[0].evidence.checkpoints.editorTitleFocus,true);
    const owned=fake({sequence:[png(0,null,false,false,cleaned(ref.frames[80]))]}),records=[];
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return owned.session;throw unsupported();},record:async result=>{records.push({...result});}});
    assert.ok(records.some(r=>r.scenario==='create-during-entrance'&&r.status==='blocked'&&/custody/.test(r.reason)));
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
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
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;throw unsupported();},record:async(result,attachments)=>{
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
test('unacknowledged artwork custody downgrades once before result emission',async()=>{
  for(const mode of ['absent','false','throw']) {
    const f=fake(),published=[];
    f.session.timing=()=>({bindCount:4,bindTotalMs:20,bindMaxMs:9,captureMs:10,inputMs:2});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;throw unsupported();},record:async(result,attachments)=>{
      if(attachments){if(mode==='throw')throw Error('private');return mode==='false'?{artworkFramesRetained:false}:undefined;}published.push({...result});
    }});
    assert.equal(published.length,5);assert.equal(published[0].status,'blocked');assert.match(published[0].reason,/custody/);
    assert.deepEqual(Object.keys(published[0].evidence).sort(),['checkpoints','ownerTiming','timing']);
  }
});
test('opaque origin cannot make an unbundled document or asset acceptable',async()=>{
  const badDoc=fake(),originalBind=badDoc.session.bind;
  badDoc.session.bind=async()=>({...await originalBind(),documentUrl:'evil://localhost/index.html'});
  const a=await execute(badDoc);assert.equal(a[0].status,'blocked');assert.equal(badDoc.used(),0);
  const badAsset=fake(),observe=badAsset.session.observeRenderer;
  badAsset.session.observeRenderer=async script=>{const s=await observe(script);if(script.includes('DISPLAY_STATE'))s.animationSrc='evil://localhost/assets/vortex-test.png';return s;};
  const b=await execute(badAsset);assert.equal(b[0].status,'fail');assert.match(b[0].reason,/URI/);assert.equal(badAsset.used(),0);
});
test('capture pixel geometry must match the declared viewport before input',async()=>{
  const f=fake(),original=f.session.capture;
  f.session.capture=async()=>{const c=await original();c.geometry.pixelWidth=1;return c;};
  const r=await execute(f);assert.equal(r[0].status,'blocked');assert.match(r[0].reason,/geometry/);assert.equal(f.used(),0);
});
test('unchanging frames withhold visual acceptance while foreground remains required for input',async()=>{
  const still=fake({changing:false}),a=await execute(still);assert.equal(a[0].status,'fail');assert.equal(still.used(),1);assert.equal(a[0].evidence.checkpoints.editorTitleFocus,true);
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
test('weak optional pair is not retained or replaced by a third capture',async()=>{
  const weak=png(0,null,false,true);
  assert.ok(compareArt(frames[0],weak,{width:960,height:700},art).changed>=32);
  const f=fake({sequence:[frames[0],weak,frames[1]]}),r=await execute(f);
  assert.equal(r[0].status,'blocked');assert.equal(f.used(),1);assert.equal(f.shots(),2);assert.ok(r[0].evidence.visualFailures.includes('ARTWORK_DERIVATIVE'));
});
test('an unqualified motion derivative emits no spatial diagnostic after the trusted action',async()=>{
  const weak=png(0,null,false,true),f=fake({sequence:[frames[0],weak]}),records=[];let artwork=0,diagnostics=0;
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;throw unsupported();},record:async(result,extra)=>{if(extra?.artworkFrames)artwork++;if(extra?.diagnosticFrames)diagnostics+=extra.diagnosticFrames.length;records.push({...result});return {diagnosticFramesRetained:true};}});
  assert.equal(records[0].status,'blocked');assert.ok(records[0].evidence.visualFailures.includes('ARTWORK_DERIVATIVE'));assert.equal(f.used(),1);assert.equal(artwork,0);assert.equal(diagnostics,0);
});
test('synthetic colored glyphs inside or outside the artwork never become failed-art diagnostics',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
    for(const [x,y,color] of [[550,150,[255,225,203]],[90,80,[21,78,117]]]) {
      const image=overlayGlyph(frames[0],x,y,color),f=fake({sequence:[image,image]}),rows=[];
      await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;throw unsupported();},record:async(result,extra)=>{rows.push({result,extra});return {artworkFramesRetained:true,diagnosticFramesRetained:true};}});
      assert.equal(rows[0].result.status,'fail');assert.equal(f.used(),1);assert.equal(rows[0].extra?.diagnosticFrames,undefined);
      const s=startupSession(),capture=s.capture,staticRows=[];s.capture=async()=>({...await capture(),png:image});
      await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return s;throw unsupported();},record:async(result,extra)=>{staticRows.push({result,extra});return {diagnosticFramesRetained:true};}});
      assert.notEqual(staticRows[1].result.status,'pass');assert.equal(staticRows[1].extra?.diagnosticFrames,undefined);assert.equal(staticRows[1].result.evidence.checkpoints.trustedKeyboard,true);
    }
  }finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('trusted events sharing a coarse native tick do not require click event time after the first listener',async()=>{
  const f=fake({coarseTimer:true}),r=await execute(f);assert.equal(r[0].status,'pass');assert.equal(f.used(),1);
  assert.ok(r[0].evidence.clock.clickEvent<r[0].evidence.clock.pointerListener);
});
test('withholds every later launch when close throws or lacks a positive owned teardown',async()=>{
  for(const value of ['throw','missing','partial']) {
    const f=fake(),records=[],started=[];
    f.session.close=async()=>{if(value==='throw')throw Error('close failed');return value==='partial'?{rootExited:true,ownedProcessesZero:false}:undefined;};
    await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);return f.session;},record:recorder(records)});
    assert.deepEqual(started,['create-during-entrance']);assert.equal(records.length,5);
    assert.equal(records[0].status,'blocked');assert.equal(records[0].cleanup,'unconfirmed');
    assert.ok(records[0].evidence?.timing);assert.equal(records[0].evidence?.checkpoints,undefined);
    assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
  }
});
test('only a verified close-entry trace retains live timed observations on unconfirmed close',async()=>{
  for(const identity of ['VERIFIED','UNVERIFIED','MISMATCH',undefined,null,42]) {
    const f=fake(),rows=[],started=[],extras=[];
    f.session.close=async()=>{throw Object.assign(Error('private wait failure'),identity===undefined?{}:{ordinaryCloseTrace:{identity}});};
    await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);return f.session;},record:async(row,extra)=>{rows.push(structuredClone(row));extras.push(extra);return {artworkFramesRetained:true};}});
    const row=rows[0];assert.equal(f.used(),1);assert.deepEqual(started,['create-during-entrance']);assert.equal(rows.length,5);assert.equal(row.status,'blocked');assert.equal(row.cleanup,'unconfirmed');
    assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.equal(row.evidence?.focusPixels,undefined);assert.ok(extras.every(x=>x===undefined));
    assert.ok(rows.slice(1).every(r=>r.status==='blocked'&&r.cleanup==='withheld'));
    if(identity==='VERIFIED')assert.deepEqual(row.evidence.preCloseObservation,{qualification:'LIVE_BOUND_CLOSE_UNCONFIRMED',checkpoints:{trustedCreateWithinLimit:true,editorTitleFocus:true}});
    else assert.equal(row.evidence?.preCloseObservation,undefined);
    assert.doesNotMatch(JSON.stringify(rows),/private wait failure|ordinaryCloseTrace|synthetic-session/);
  }
});
test('verified close-entry cannot rescue a failed timed audit',async()=>{
  const f=fake(),s=f.session,stamp=s.bind,observe=s.observeRenderer,rows=[];let full=0;
  s.bind=async()=>{if(++full===2)throw Error('audit unavailable');return stamp();};
  s.observeRendererBound=async(script,args)=>{const bindingBefore=await stamp(),value=await observe(script,args),bindingAfter=await stamp();if(value.dpr===undefined)value.dpr=1;return {value,bindingBefore,bindingAfter};};
  s.close=async()=>{throw Object.assign(Error('private'),{ordinaryCloseTrace:{identity:'VERIFIED'}});};
  await runDisplayChecks({startSession:async()=>s,record:recorder(rows)});
  assert.equal(f.used(),1);assert.equal(rows[0].status,'blocked');assert.equal(rows[0].cleanup,'unconfirmed');assert.equal(rows[0].evidence?.preCloseObservation,undefined);assert.equal(rows[0].evidence?.checkpoints,undefined);assert.match(rows[0].reason,/post-timed audit/);
  assert.ok(rows.slice(1).every(r=>r.cleanup==='withheld'));
});
test('successful close retains normal checkpoints without a pre-close observation',async()=>{
  const row=(await execute(fake()))[0];assert.equal(row.status,'pass');assert.equal(row.cleanup,'closed');assert.equal(row.nativeBindingVerified,true);assert.equal(row.evidence.checkpoints.editorTitleFocus,true);assert.equal(row.evidence.preCloseObservation,undefined);
});
test('preserves an assertion failure and still withholds later launches on unknown close',async()=>{
  const f=fake({changing:false}),records=[],started=[];f.session.close=async()=>undefined;
  await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);return f.session;},record:recorder(records)});
  assert.deepEqual(started,['create-during-entrance']);assert.equal(records[0].status,'fail');assert.equal(records[0].cleanup,'unconfirmed');
  assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
});
test('withholds later launches after unresolved start, including an empty return',async()=>{
  for(const value of ['throw','empty','unknown','invalid']) {
    const records=[],started=[];
    await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);if(value==='throw')throw Error('unknown');if(value==='unknown'||value==='invalid')throw Object.assign(Error('synthetic'),{ownedLaunchState:value});return null;},record:recorder(records)});
    assert.deepEqual(started,['create-during-entrance']);assert.equal(records.length,5);
    assert.equal(records[0].status,'blocked');assert.equal(records[0].cleanup,'unconfirmed');
    assert.ok(records.slice(1).every(r=>r.status==='blocked'&&/withheld/i.test(r.reason)));
  }
});
test('a qualified unsupported start with proven no launch or closed ownership permits later rows',async()=>{
  for(const ownedLaunchState of ['not-launched','closed']) {
    const records=[],started=[];
    await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);throw Object.assign(unsupported(),{ownedLaunchState});},record:recorder(records)});
    assert.equal(started.length,5);assert.equal(records.length,5);assert.ok(records.every(r=>r.status==='blocked'&&r.cleanup!=='unconfirmed'));
    assert.doesNotMatch(JSON.stringify(records),/ownedLaunchState/);
  }
});
test('the shared Linux driver conveys an explicitly qualified no-launch failure',async()=>{
  let calls=0;const records=[];
  const startSession=createDriver({openOwner:async()=>{calls++;throw new CapabilityUnavailable('OWNER_UNAVAILABLE','not-launched');}});
  await runDisplayChecks({startSession,record:recorder(records)});
  assert.equal(calls,5);assert.equal(records.length,5);assert.ok(records.every(r=>r.status==='blocked'&&r.cleanup==='not-opened'&&/OWNER_UNAVAILABLE/.test(r.reason)));
});
test('qualified no-launch allows a subsequent owned session to run and close',async()=>{
  const records=[],started=[],f=fake();
  await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);if(scenario==='reduced-startup')return f.session;throw unsupported();},record:recorder(records)});
  assert.equal(started.length,5);assert.equal(records[0].cleanup,'not-opened');assert.equal(records[1].cleanup,'closed');
  assert.match(records[1].reason,/before-mount/);
});
test('reduced startup lacks evidence rather than passing from a late read',async()=>{
  const records=[],s=fake();
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return s.session;throw unsupported();},record:recorder(records)});
  assert.equal(records[1].status,'blocked');assert.match(records[1].reason,/before-mount/);assert.equal(s.used(),0);
});
test('different bound binaries cannot form one displayChecks result',async()=>{
  const first=fake(),second=fake(),records=[],original=second.session.bind;
  second.session.bind=async()=>({...await original(),sessionId:'another-session',profileId:'another-profile',appSha256:'b'.repeat(64)});
  await runDisplayChecks({startSession:async({scenario})=>scenario==='create-during-entrance'?first.session:scenario==='reduced-startup'?second.session:Promise.reject(unsupported()),record:recorder(records)});
  assert.equal(records[0].status,'pass');assert.equal(records[1].status,'fail');assert.match(records[1].reason,/artifact changed/);
});
function startupSession(sha='b') {
  let tick=0,renderer=100,focused=false,witness=[];
  const bind=()=>({sessionId:'startup-session',appSha256:sha.repeat(64),appPid:101,displayId:':99',windowId:'124',targetId:'startup-target',profileId:'startup-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  return {startupMotionSetup:{source:'gtk-xsettings',readbackBeforeLaunch:true},startupMotionEvidence:{source:'webview-emulation',effectiveBeforeMount:true,observedFromBeforeMount:true,animationInserted:false,animationRequested:false,rendererTimeOrigin:5000},
    bind:async()=>bind(),observeRenderer:async script=>script.includes('DISPLAY_WITNESS')?{timeOrigin:5000,now:renderer+=10}:{origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:960,height:700,reduced:true,constrained:false,route:'today',animated:false,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,unobscured:true,actionHit:true,focus:focused?'create':null,witness},
    capture:async()=>({png:staticFrame,geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    input:async a=>{assert.equal(a[0].type,'key');focused=true;witness=[{type:'keydown',trusted:true,timeOrigin:5000}];return {bindingBefore:bind(),bindingAfter:bind()};},close:async()=>closed()};
}
test('motion review selects the first equal retained startup candidate with honest unknowns and closed custody',async()=>{
  const original=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    for(const mode of ['none','equal','earlier-unknown','altered','unordered','unclosed','foreign']) {
      const session=startupSession('b'),observe=session.observeRenderer,records=[];
      session.observeRenderer=async(script,args=[])=>{const value=await observe(script,args);if(script.includes('DISPLAY_LOGO_OBSERVE'))value.logoProof={...value,now:value.now+1,eligible:true,mutationEpoch:0,mode:'static',dpr:1,scrollY:0,rect:art,hostId:1,imageId:3,staticId:3,imageSrc:value.staticSrc,canvas:[255,255,255]};return value;};
      const geometry={cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700,dpr:1,surfaceKind:'owned-content-child'};
      const candidate=(png,start,end)=>({png,geometry,elapsedStartMs:start,elapsedEndMs:end,samplePhase:'BEFORE_SESSION_RETURN'});
      const candidates=mode==='none'?[]:mode==='earlier-unknown'?[candidate(frames[0],1,2),candidate(staticFrame,3,4)]:mode==='altered'?[candidate(frames[0],1,2)]:mode==='unordered'?[candidate(frames[0],3,4),candidate(staticFrame,1,2)]:[candidate(staticFrame,1,2)];
      session.startupPaintCandidates=async()=>{const before=await session.bind(),after=await session.bind();if(mode==='foreign')after.targetId='other';return {bindingBefore:before,bindingAfter:after,coverage:{source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,attempts:Math.max(1,candidates.length),counts:{APP_UNAVAILABLE:mode==='none'?1:0,WINDOW_UNAVAILABLE:0,VISIBILITY_UNAVAILABLE:0,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:candidates.length,POST_IDENTITY_MISMATCH:0,POST_GEOMETRY_MISMATCH:0}},candidates};};
      if(mode==='unclosed')session.close=async()=>{throw Error('synthetic');};
      await runDisplayChecks({selection:'motion-review',startSession:async({scenario})=>{if(scenario==='reduced-startup')return session;throw unsupported();},record:async(result,extra)=>records.push({result,extra})});
      const row=records[1],coverage=row.result.evidence?.checkpoints?.startupLogoCoverage;
      if(mode==='unclosed'||mode==='foreign'){assert.equal(coverage,undefined);assert.equal(row.extra,undefined);continue;}
      if(mode==='unordered'){assert.equal(coverage,undefined);assert.equal(row.extra,undefined);continue;}
      assert.equal(row.result.status,'blocked');assert.equal(row.result.cleanup,'closed');assert.equal(row.result.evidence.checkpoints.trustedKeyboard,true);
      if(mode==='equal'||mode==='earlier-unknown') {
        const index=mode==='equal'?0:1,packet=row.extra.logoReview;assert.equal(coverage.selected.selectedIndex,index);assert.deepEqual(coverage.earlier,Array(index).fill('UNKNOWN'));assert.equal(packet.frames[0].role,'PRESET_VISIBLE_SAMPLE');assert.equal(packet.frames[0].parentSha256,createHash('sha256').update(staticFrame).digest('hex'));assert.equal(packet.frames[0].sha256,packet.startup.lateStatic.cropSha256);assert.deepEqual(packet.startup.earlier,coverage.earlier);
      } else {assert.equal(coverage.selected,undefined);assert.deepEqual(coverage.earlier,Array(candidates.length).fill('UNKNOWN'));assert.equal(row.extra,undefined);const emitted=[],sink=createRecorder({artifactSha256:'b'.repeat(64),emit:line=>emitted.push(JSON.parse(line))});await sink(row.result);assert.deepEqual(emitted[0].evidence.checkpoints.startupLogoCoverage.earlier,coverage.earlier);}
    }
  }finally{if(original===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=original;}
});
test('startup sample is a separate partial and cannot supply missing initial-document proof',async()=>{
  for(const kind of ['valid','multiple','unavailable','mismatch']) {
    const s=startupSession(),rows=[];delete s.startupMotionEvidence;
    s.startupPaintSample=async()=>{
      if(kind==='unavailable')throw Object.assign(Error('unsupported'),{code:'STARTUP_SAMPLE_UNAVAILABLE'});
      return {png:kind==='mismatch'?frames[0]:staticFrame,bindingBefore:await s.bind(),bindingAfter:await s.bind(),geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700,surfaceKind:'owned-content-child'},coverage:{source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,sampleCount:kind==='multiple'?3:1,samplePhase:'BEFORE_SESSION_RETURN',elapsedFromSessionRequestMs:5}};
    };
    const sink=createRecorder({artifactSha256:'b'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return s;throw unsupported();},record:sink});
    const row=rows[1];assert.equal(row.status,'blocked');assert.match(row.reason,/before-mount/);assert.equal(row.evidence.checkpoints.startupRendererReduced,true);
    if(kind==='valid'||kind==='multiple')assert.deepEqual(row.evidence.checkpoints.startupVisibleSample,{source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,sampleCount:kind==='multiple'?3:1,samplePhase:'BEFORE_SESSION_RETURN',elapsedFromSessionRequestMs:5,staticPainted:true});
    else assert.equal(row.evidence.checkpoints.startupVisibleSample,undefined);
  }
});
test('reduced startup requires pre-mount receipt, painted static master and trusted keyboard reachability',async()=>{
  const records=[],session=startupSession();
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[1].status,'pass');assert.equal(records[1].evidence.preferenceSource,'webview-emulation');
});
test('startup setup preserves first-bound static and keyboard partials without claiming pre-mount absence',async()=>{
  const old=process.env.KAREERO_ENTRANCE_STATIC_PATH;
  try {for(const badStatic of [false,true]) {
    const records=[],session=startupSession();delete session.startupMotionEvidence;if(badStatic)process.env.KAREERO_ENTRANCE_STATIC_PATH='relative-private.png';else delete process.env.KAREERO_ENTRANCE_STATIC_PATH;
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return session;throw unsupported();},record:recorder(records)});
    const row=records[1];assert.equal(row.status,'blocked');assert.equal(row.nativeBindingVerified,true);assert.equal(row.evidence.checkpoints.startupMotionSetup.readbackBeforeLaunch,true);assert.equal(row.evidence.checkpoints.startupRendererReduced,true);assert.equal(row.evidence.checkpoints.trustedKeyboard,true);
    if(badStatic){assert.equal(row.evidence.checkpoints.staticPaint,undefined);assert.ok(row.evidence.visualFailures.includes('STATIC_MATCH'));}else assert.equal(row.evidence.checkpoints.staticPaint,true);
  }}finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_STATIC_PATH;else process.env.KAREERO_ENTRANCE_STATIC_PATH=old;}
});
test('unknown startup and layout close remove all scene checkpoints and focus counts',async()=>{
  for(const scenario of ['reduced-startup','narrow-keyboard-layout']) {
    const rows=[],session=scenario==='reduced-startup'?startupSession():fakeLayout('narrow',{sha:'b',scaleEffect:'none'});
    if(scenario==='reduced-startup')delete session.startupMotionEvidence;
    session.close=async()=>undefined;
    const sink=createRecorder({artifactSha256:'b'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
    await runDisplayChecks({startSession:async({scenario:name})=>{if(name===scenario)return session;throw unsupported();},record:sink});
    const row=rows[scenario==='reduced-startup'?1:4];assert.equal(row.status,'blocked');assert.equal(row.cleanup,'unconfirmed');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.equal(row.evidence?.focusPixels,undefined);
    assert.match(row.reason,scenario==='reduced-startup'?/before-mount/:/not effective/);
  }
});
test('verified unconfirmed startup close retains only observed setup, static and keyboard partials',async()=>{
  const rows=[],s=startupSession();delete s.startupMotionEvidence;
  s.close=async()=>{throw Object.assign(Error('private'),{ordinaryCloseTrace:{identity:'VERIFIED'}});};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return s;throw unsupported();},record:recorder(rows)});
  const row=rows[1];assert.equal(row.status,'blocked');assert.equal(row.cleanup,'unconfirmed');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence.checkpoints,undefined);
  assert.deepEqual(row.evidence.preCloseObservation,{qualification:'LIVE_BOUND_CLOSE_UNCONFIRMED',checkpoints:{startupMotionSetup:{source:'gtk-xsettings',readbackBeforeLaunch:true},startupRendererReduced:true,staticPaint:true,trustedKeyboard:true}});
  assert.match(row.reason,/before-mount/);assert.ok(rows.slice(2).every(r=>r.cleanup==='withheld'));
});
test('complete startup witness alone without owned prelaunch setup cannot pass',async()=>{
  const records=[],session=startupSession();delete session.startupMotionSetup;
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[1].status,'blocked');assert.equal(records[1].evidence.checkpoints.startupRendererReduced,true);assert.equal(records[1].evidence.checkpoints.trustedKeyboard,true);
});
test('staged static art accepts only absolute hash-pinned bytes and leaves later layout independent',async()=>{
  const directory=mkdtempSync(join(tmpdir(),'entrance-static-fixture-')),valid=join(directory,'approved.png'),wrong=join(directory,'wrong.png'),stagedIndex=join(directory,'index.mjs'),stagedPixels=join(directory,'pixels.mjs'),stagedReference=join(directory,'reference.mjs'),stagedAlignment=join(directory,'alignment.mjs'),stagedDiagnostic=join(directory,'diagnostic.mjs'),stagedLogo=join(directory,'logo-review.mjs'),stagedCreate=join(directory,'create-review.mjs');
  const original=process.env.KAREERO_ENTRANCE_STATIC_PATH;
  try {
    writeFileSync(valid,masterBytes,{flag:'wx'});writeFileSync(wrong,Buffer.from('synthetic wrong artwork'),{flag:'wx'});
    writeFileSync(stagedIndex,readFileSync(new URL('./index.mjs',import.meta.url)),{flag:'wx'});writeFileSync(stagedPixels,readFileSync(new URL('./pixels.mjs',import.meta.url)),{flag:'wx'});writeFileSync(stagedReference,readFileSync(new URL('./reference.mjs',import.meta.url)),{flag:'wx'});writeFileSync(stagedAlignment,readFileSync(new URL('./alignment.mjs',import.meta.url)),{flag:'wx'});writeFileSync(stagedDiagnostic,readFileSync(new URL('./diagnostic.mjs',import.meta.url)),{flag:'wx'});
    writeFileSync(stagedLogo,readFileSync(new URL('./logo-review.mjs',import.meta.url)),{flag:'wx'});
    writeFileSync(stagedCreate,readFileSync(new URL('./create-review.mjs',import.meta.url)),{flag:'wx'});
    const {runDisplayChecks:packagedDisplayChecks}=await import(pathToFileURL(stagedIndex).href);
    for(const [path,expected,reason] of [[valid,'pass',null],['relative-art.png','blocked',/not absolute/],['','blocked',/not absolute/],[wrong,'blocked',/hash mismatch/]]) {
      process.env.KAREERO_ENTRANCE_STATIC_PATH=path;
      const records=[],session=startupSession('d'),six=fakeLayout('600x480');
      await packagedDisplayChecks({startSession:adaptedStart(async({scenario})=>{if(scenario==='reduced-startup')return session;if(scenario==='minimum-keyboard-layout')return six;throw unsupported();}),record:recorder(records)});
      assert.equal(records[1].status,expected);assert.equal(records[3].status,'pass');
      if(expected==='blocked'){assert.match(records[1].reason,reason);assert.doesNotMatch(JSON.stringify(records),/relative-art\.png|synthetic wrong artwork|entrance-static-fixture-/);}
    }
    delete process.env.KAREERO_ENTRANCE_STATIC_PATH;
    const fallback=[],session=startupSession();
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduced-startup')return session;throw unsupported();},record:recorder(fallback)});
    assert.equal(fallback[1].status,'pass');
  } finally {
    if(original===undefined) delete process.env.KAREERO_ENTRANCE_STATIC_PATH; else process.env.KAREERO_ENTRANCE_STATIC_PATH=original;
    unlinkSync(stagedIndex);unlinkSync(stagedPixels);unlinkSync(stagedReference);unlinkSync(stagedAlignment);unlinkSync(stagedDiagnostic);unlinkSync(stagedLogo);unlinkSync(stagedCreate);unlinkSync(valid);unlinkSync(wrong);rmdirSync(directory);
  }
});
test('in-flight media change requires two frames then matched static art and no restart',async()=>{
  let tick=0,renderer=100,shots=0,reduced=false,stopped=false;const records=[],mediaGuards=[];
  const bind=()=>({sessionId:'motion-session',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'motion-target',profileId:'motion-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),
    capture:async options=>{if(stopped)assert.equal(options,undefined);else assert.deepEqual(options,{guard:'timed'});return {png:stopped?staticFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()};},
    setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closed()};
  session.setMediaBound=async(feature,value,options)=>{mediaGuards.push(options);const bindingBefore=bind(),result=await session.setMedia(feature,value),bindingAfter=bind();return {value:result,bindingBefore,bindingAfter};};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'pass');assert.equal(records[2].evidence.preferenceSource,'gtk-xsettings');
  assert.deepEqual(mediaGuards,[{guard:'timed'}]);
});
test('qualified optional in-flight capture failure preserves live-schema reduction, static and restore checkpoints',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  try {process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;for(const closeMode of ['VALID','INVALID','UNKNOWN']) {
    let tick=0,renderer=100,shots=0,reduced=false,stopped=false;const rows=[];
    const bind=()=>({sessionId:'diagnostic-motion',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'motion-target',profileId:'motion-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
    const session={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),
      capture:async()=>{if(!stopped&&++shots===2)throw Object.assign(Error('private'),{code:'CAPTURE_INVALID',guardStage:'REQUEST',bindingBefore:bind(),bindingAfter:bind()});return {png:staticFrame,geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()};},
      setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closeMode==='UNKNOWN'?undefined:{rootExited:true,ownedProcessesZero:true,timedEvidence:closeMode}};
    const record=createRecorder({artifactSha256:'c'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record});
    const row=rows[2];assert.equal(row.status,'blocked');assert.ok(row.evidence.visualFailures.includes('INTERMEDIATE_MATCH'));
    if(closeMode==='VALID'){assert.equal(row.nativeBindingVerified,true);assert.equal(row.evidence.checkpoints.effectiveReducedMotion.source,'gtk-xsettings');assert.equal(row.evidence.checkpoints.staticPaint,true);assert.equal(row.evidence.checkpoints.restoredNoRestart,true);assert.equal(row.evidence.timing.sampleIndex,0);}
    else {assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence.checkpoints,undefined);}
  }}finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('local static-master failure still attempts the independently safe preference restore',async()=>{
  const old=process.env.KAREERO_ENTRANCE_STATIC_PATH;let tick=0,renderer=100,shots=0,reduced=false,stopped=false;const rows=[],settings=[];
  const bind=()=>({sessionId:'static-failure',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'motion-target',profileId:'motion-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),capture:async()=>({png:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),setMedia:async(_feature,value)=>{settings.push(value);reduced=value==='reduce';if(reduced)stopped=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closed()};
  try {process.env.KAREERO_ENTRANCE_STATIC_PATH='relative-invalid.png';await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record:recorder(rows)});
    assert.equal(rows[2].status,'blocked');assert.ok(rows[2].evidence.visualFailures.includes('STATIC_MATCH'));assert.equal(rows[2].evidence.checkpoints.restoredNoRestart,true);assert.equal(rows[2].evidence.checkpoints.effectiveReducedMotion.source,'gtk-xsettings');assert.deepEqual(settings,['reduce','no-preference']);
  }finally{if(old===undefined)delete process.env.KAREERO_ENTRANCE_STATIC_PATH;else process.env.KAREERO_ENTRANCE_STATIC_PATH=old;}
});
test('in-flight single-frame proof requires retained matching art and preserves reduced timing',async()=>{
  const old=process.env.KAREERO_ENTRANCE_ANIMATION_PATH;
  const ref=buildReference(readFileSync(assetPath),masterBytes),sample=png(0,null,false,false,cleaned(ref.frames[80]));
  try {
    process.env.KAREERO_ENTRANCE_ANIMATION_PATH=assetPath;
    for(const mode of ['retained','unavailable','endpoint']) {
      let tick=0,renderer=100,reduced=false,stopped=false;const records=[];
      const bind=()=>({sessionId:'synthetic-motion',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'motion-target',profileId:'motion-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
      const session={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),
        capture:async()=>({png:stopped||mode==='endpoint'?staticFrame:sample,geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
        setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closed()};
      await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record:async(result,attachment)=>{records.push({...result});return attachment?{artworkFramesRetained:mode==='retained'}:undefined;}});
      const result=records.at(-3);
      if(mode==='retained'){assert.equal(result.status,'pass');assert.equal(result.evidence.motionComposite.kind,'asset-matched-intermediate');assert.equal(result.evidence.timing.capturesCompleted,2);assert.equal(result.evidence.motionComposite.preferenceTimeOrigin,5000);}
      else if(mode==='endpoint')assert.ok(records.some(r=>r.scenario==='reduce-during-entrance'&&r.status!=='pass'&&r.evidence.visualFailures.includes('INTERMEDIATE_MATCH')));
      else assert.ok(records.some(r=>r.scenario==='reduce-during-entrance'&&r.status==='blocked'&&/custody/.test(r.reason)));
    }
  } finally {if(old===undefined)delete process.env.KAREERO_ENTRANCE_ANIMATION_PATH;else process.env.KAREERO_ENTRANCE_ANIMATION_PATH=old;}
});
test('media propagation is observed in bounded reads without repeating the setting action',async()=>{
  let tick=0,renderer=100,shots=0,reduced=false,stopped=false,pending=null,reads=0;const records=[],settings=[];
  const bind=()=>({sessionId:'propagation-session',appSha256:'f'.repeat(64),appPid:105,displayId:':99',windowId:'128',targetId:'propagation-target',profileId:'propagation-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const session={bind:async()=>bind(),observeRenderer:async()=>{if(pending && ++reads>=3){reduced=pending==='reduce';if(reduced)stopped=true;pending=null;}return {origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:true,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true};},
    capture:async()=>({png:stopped?staticFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    setMedia:async(_feature,value)=>{settings.push(value);pending=value;reads=0;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closed()};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'pass');assert.deepEqual(settings,['reduce','no-preference']);
});
test('media that never propagates blocks within bounded reads without a repeated setting action',async()=>{
  const f=fake(),records=[],settings=[];let reads=0;const observe=f.session.observeRenderer;
  f.session.observeRenderer=async(...args)=>{reads++;return observe(...args);};
  f.session.setMedia=async(_feature,value)=>{settings.push(value);return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return f.session;throw unsupported();},record:recorder(records)});
  assert.equal(records[2].status,'blocked');assert.match(records[2].reason,/bounded reads/);assert.deepEqual(settings,['reduce']);assert.ok(reads<32);
});
test('restore latches measured preference even when later static presentation is unavailable',async()=>{
  let tick=0,renderer=100,shots=0,reduced=false,stopped=false,restoring=false;const rows=[];
  const bind=()=>({sessionId:'restore-latch',appSha256:'c'.repeat(64),appPid:102,displayId:':99',windowId:'125',targetId:'restore-target',profileId:'restore-profile',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const s={bind:async()=>bind(),observeRenderer:async()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,resourceStart:50,navStart:0,width:960,height:700,reduced,constrained:false,route:'today',animated:!stopped,animationVisible:!stopped,animationSrc:!stopped?'tauri://localhost/assets/vortex-test.png':null,animationRect:art,staticVisible:!restoring,staticSrc:'tauri://localhost/assets/vortex-static-test.png',staticRect:art,actionHit:true}),
    capture:async()=>({png:stopped?staticFrame:frames[Math.min(shots++,1)],geometry:{cssWidth:960,cssHeight:700,pixelWidth:960,pixelHeight:700},bindingBefore:bind(),bindingAfter:bind()}),
    setMedia:async(_feature,value)=>{reduced=value==='reduce';if(reduced)stopped=true;else restoring=true;return {source:'gtk-xsettings',appliedMonotonicMs:performance.now()};},close:async()=>closed()};
  const sink=createRecorder({artifactSha256:'c'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='reduce-during-entrance')return s;throw unsupported();},record:sink});
  const row=rows[2],r=row.evidence.checkpoints.restoreObservation;assert.equal(row.status,'blocked');assert.equal(r.preference,'NO_PREFERENCE');assert.equal(r.motion,'NOT_OBSERVED');assert.ok(r.elapsedMs>=0&&r.elapsedMs<1500);assert.equal(row.evidence.checkpoints.restoredNoRestart,undefined);
});
function fakeLayout(mode,{native=true,sha='d',devicePixelRatio,scaleEffect='narrow',targeted=false,shiftAfterFocus=false,initialGeometry='BELOW_FOLD',clipRole,absentRole,blankRole,loseFocusOnWheelRole,replaceOnWheelRole,saveTab='trusted',bandSafe=true,wrapFailure=false,horizontalFailure=false}={}) {
  let tick=0,renderer=100,route='today',focus=null,tabs=0,keyboard=false,overridden=false,scaled=false,scroll=0,createWitness=[],saveTabWitness=null,saveTabArmed=false;
  let createY=['create','both'].includes(clipRole)?210:70,saveY=['save','both'].includes(clipRole)?210:70,createId=1,saveId=2;
  const width=()=>overridden?(mode==='narrow'&&scaled&&scaleEffect==='narrow'?(targeted?300:400):600):960,height=()=>overridden?(mode==='narrow'&&scaled&&scaleEffect==='narrow'?(targeted?240:300):480):700;
  const createAnchor=()=>({...alignmentAnchors()[0],box:{x:30,y:createY,width:130,height:40},outset:6});
  const saveAnchor=()=>({...alignmentAnchors('editor')[0],box:{x:30,y:saveY,width:130,height:40},outset:6});
  const layoutScenario = { narrow: 'narrow-keyboard-layout', '600x480': 'minimum-keyboard-layout' }[mode];
  const bind=()=>({sessionId:`${mode}-session`,appSha256:sha.repeat(64),appPid:103,displayId:':99',windowId:'126',targetId:`${mode}-target`,profileId:targeted?layoutScenario:`${mode}-profile`,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
  const common=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:width(),height:height(),visualWidth:width(),visualHeight:height(),dpr:1});
  return {bind:async()=>bind(),setViewport:async(w,h)=>{assert.equal(w,600);assert.equal(h,480);overridden=true;return native?{source:'os',method:'webkit-zoom',clientWidth:600,clientHeight:480,...(devicePixelRatio===undefined?{}:{devicePixelRatio})}:{source:'os',method:'webkit-zoom'};},setTextScale:async value=>{assert.equal(value,'gtk-xft-192');scaled=true;return {source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024',clientWidth:600,clientHeight:480,devicePixelRatio:1};},observeRenderer:async(script,args=[])=>{
    if(script.includes('DISPLAY_CREATE_WITNESS')){createWitness=[];return {timeOrigin:5000,now:renderer+=10};}
    if(script.includes('DISPLAY_CREATE_STATE'))return {...common(),route,geometry:focus==='create'?'VISIBLE_HIT':initialGeometry,scrollY:scroll,focus,focusIdentity:createId,focusVisible:focus==='create',focusRect:{x:30,y:createY,width:130,height:40},outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],wheelPoint:{x:100,y:4},witness:createWitness};
    if(script.includes('DISPLAY_SAVE_TAB_WITNESS')){saveTabArmed=true;saveTabWitness=null;return {...common(),aimIdentity:3,aimFocused:focus==='aim'};}
    if(script.includes('DISPLAY_BAND_PROOF')){const role=args[0],isCreate=role==='create';return {...common(),route,scrollY:scroll,focus,focusIdentity:isCreate?createId:saveId,focusVisible:focus===role,focusRect:{x:30,y:isCreate?createY:saveY,width:130,height:40},outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],bandSafe:typeof bandSafe==='function'?bandSafe(role):bandSafe};}
    if(script.includes('DISPLAY_WITNESS'))return {timeOrigin:5000,now:renderer+=10};
    if(script.includes('DISPLAY_SCALE')){const factor=scaled&&scaleEffect==='text200'?2:1;return {...common(),rootFontPx:16*factor,controlFontPx:16*factor,glyphWidthPx:200*factor,glyphHeightPx:12*factor};}
    if(script.includes('DISPLAY_REFLOW')){const y=targeted&&mode==='narrow'?saveY:230,anchors=diagnosticFocusState().anchors;anchors[0].box.y=y;anchors[1].box.y=y;return {...common(),route,focus,focusIdentity:saveId,aimIdentity:3,aimFocused:focus==='aim',saveTabWitness,saveFocused:focus==='save',focusVisible:true,outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],focusRect:{x:30,y,width:130,height:40},...(targeted?{anchors}:{}),clientWidth:width(),scrollWidth:width()+(horizontalFailure?1:0),scrollY:targeted?scroll:focus==='save'?220:0,wheelPoint:{x:100,y:4},textareaWidth:350,textareaScrollHeight:400,textareaClientHeight:112,textWidth:wrapFailure?100:1000,aimLength:'Synthetic project evidence '.repeat(12).length,titleLength:'Research operations'.length};}
    return {...common(),route,editor:route==='editor',focus,point:{x:100,y:100},actionHit:true,...(targeted&&mode==='narrow'&&route==='today'?{anchors:[createAnchor(),null]}:{}),createWitness,witness:keyboard?[{type:'keydown',trusted:true,timeOrigin:5000}]:[]};},
    input:async a=>{assert.ok(a[0].actions.length<=64);const before=bind();if(a[0].type==='wheel'){const d=a[0].actions[0].deltaY;scroll+=d;if(focus==='create')createY-=d;if(focus==='save')saveY-=d;if(focus===replaceOnWheelRole){if(focus==='create')createId++;else saveId++;}if(focus===loseFocusOnWheelRole)focus='other';}else if(a[0].type==='pointer'){route='editor';focus='title';}else {keyboard=true;const key=a[0].actions[0].value;if(targeted&&mode==='narrow'&&route==='today'&&key==='\uE004'){focus='create';scroll=100;createWitness.push({type:'keydown',key:'Tab',trusted:true,timeOrigin:5000});}else if(targeted&&mode==='narrow'&&route==='today'&&key==='\uE007'){createWitness.push({type:'keydown',key:'Enter',trusted:true,action:'create',timeOrigin:5000},{type:'click',trusted:true,action:'create',timeOrigin:5000});route='editor';focus='title';tabs=0;}else if(key==='\uE004'){if(saveTabArmed&&focus==='aim'&&saveTab!=='missing'){saveTabWitness={key:'Tab',trusted:saveTab!=='untrusted',aimTarget:saveTab!=='wrong-target',aimIdentity:3,timeOrigin:5000,eventTime:++renderer,listenerTime:++renderer};}tabs++;focus=tabs===1?'aim':'save';if(targeted&&focus==='save'&&shiftAfterFocus)scroll++;}}return {bindingBefore:before,bindingAfter:bind()};},
    capture:async()=>{let png=targeted&&mode==='narrow'&&['create','save'].includes(focus)?alignmentPng([focus==='create'?createAnchor():saveAnchor()],{cssWidth:width(),cssHeight:height(),focusRing:absentRole!==focus,blank:blankRole===focus}):focusPng(width(),height(),{mode:targeted&&focus!=='save'?'blank':'valid',dy:targeted&&mode==='narrow'?-160:0});if(targeted&&mode==='narrow'&&focus==='save')png=overlayGlyph(png,70,80,[0,0,0]);return {png,geometry:{cssWidth:width(),cssHeight:height(),pixelWidth:width(),pixelHeight:height()},bindingBefore:bind(),bindingAfter:bind()};},close:async()=>closed()};
}
test('targeted compact journey keeps initial Create classification and uses real-shaped keyboard and wheel actions',async()=>{
  for(const initialGeometry of ['BELOW_FOLD','VISIBLE_OBSTRUCTED']) {
    const rows=[],s=fakeLayout('narrow',{targeted:true,initialGeometry});
    const sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
    await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return s;throw unsupported();},record:sink});
    const row=rows[3],c=row.evidence.checkpoints;assert.equal(row.status,'pass');assert.equal(c.createInitial,initialGeometry);assert.equal(c.createPointerAfterScroll,'VISIBLE_HIT');
    for(const k of ['createKeyboardFocus','createKeyboardScroll','createFocusPainted','createTrustedEnter','editorTitleFocus','verticalScroll','saveFocusPair'])assert.equal(c[k],true);
  }
});
test('narrow-focus keeps as-tabbed Create and Save observations and one owned frame per role',async()=>{
  const rows=[],started=[],s=fakeLayout('narrow',{targeted:true}),actions=[],original=s.input;
  s.input=async value=>{actions.push(value);return original(value);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async({scenario})=>{started.push(scenario);return s;},record:async(result,extra)=>{rows.push({result:structuredClone(result),extra});return {diagnosticFramesRetained:true};}});
  assert.deepEqual(started,['narrow-keyboard-layout']);assert.equal(rows.length,1);const {result,extra}=rows[0];assert.equal(result.status,'pass');assert.equal(result.cleanup,'closed');
  for(const role of ['create','save'])assert.deepEqual(result.evidence.checkpoints.focusObservations[role].asTabbed,{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'VISIBLE'});
  assert.ok(!actions.some(a=>a[0].type==='wheel'));assert.deepEqual(extra.diagnosticFrames.map(f=>[f.role,f.phase,f.stage]),[['CREATE','AS_TABBED','NARROW_FOCUS'],['SAVE','AS_TABBED','NARROW_FOCUS']]);
  for(const f of extra.diagnosticFrames){validateDiagnosticPng(f.png,f.kind);validateNarrowFocusFrame(f,result,'d'.repeat(64));assert.ok(f.bindingBefore&&f.bindingAfter);}
  validatePairedFocusBindings(extra.diagnosticFrames,'d'.repeat(64),'narrow-keyboard-layout',{allowSameSchematic:true});
  assert.doesNotMatch(JSON.stringify(result),/synthetic-session|focusRect|outlineColor/);
  const output=[];await createRecorder({artifactSha256:'d'.repeat(64),emit:line=>output.push(JSON.parse(line))})(result);assert.equal(output.length,1);
});
test('narrow-focus reports clipped as-tabbed separately from one natural normalization',async()=>{
  for(const clipRole of ['create','save','both']){
    const rows=[],s=fakeLayout('narrow',{targeted:true,clipRole}),actions=[],original=s.input;s.input=async a=>{actions.push(a);return original(a);};
    await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>{rows.push({result,extra});}});
    const {result,extra}=rows[0],roles=clipRole==='both'?['create','save']:[clipRole];assert.equal(result.status,'blocked');
    for(const role of roles){const v=result.evidence.checkpoints.focusObservations[role];assert.equal(v.asTabbed.geometry,'CLIPPED');assert.equal(v.asTabbed.registration,'UNAVAILABLE');assert.deepEqual(v.afterScroll,{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'VISIBLE'});assert.ok(extra.diagnosticFrames.some(f=>f.role===role.toUpperCase()&&f.phase==='AFTER_SCROLL'));}
    for(const frame of extra.diagnosticFrames)validateNarrowFocusFrame(frame,result,'d'.repeat(64));
    if(extra.diagnosticFrames.length===2)validatePairedFocusBindings(extra.diagnosticFrames,'d'.repeat(64),'narrow-keyboard-layout',{allowSameSchematic:true});
    assert.equal(actions.filter(a=>a[0].type==='wheel').length,roles.length);
  }
});
test('narrow-focus never infers paint from missing registration or a visually absent outline',async()=>{
  for(const key of ['blankRole','absentRole']){
    const rows=[],s=fakeLayout('narrow',{targeted:true,[key]:'create'});
    await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>{rows.push({result,extra});}});
    const {result}=rows[0],c=result.evidence.checkpoints;assert.equal(result.status,'blocked');assert.equal(c.createTrustedEnter,true);assert.equal(c.editorTitleFocus,true);assert.equal(c.focusObservations.save.asTabbed.paint,'VISIBLE');
    assert.deepEqual(c.focusObservations.create.asTabbed,key==='blankRole'?{geometry:'FULLY_VISIBLE',registration:'UNAVAILABLE',paint:'UNAVAILABLE'}:{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'EXPECTED_OUTLINE_NOT_CONFIRMED'});
  }
});
test('Save physical observation requires a fresh trusted Tab from the exact Aim',async()=>{
  for(const saveTab of ['missing','untrusted','wrong-target']){
    const rows=[],s=fakeLayout('narrow',{targeted:true,saveTab});
    await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
    const {result,extra}=rows[0],c=result.evidence.checkpoints;assert.equal(result.status,'fail');assert.match(result.reason,/trusted Aim-to-Save Tab/);assert.equal(c.trustedKeyboard,true);assert.equal(c.focusObservations.create.asTabbed.paint,'VISIBLE');assert.equal(c.focusObservations.save,undefined);assert.ok(!extra?.diagnosticFrames?.some(f=>f.role==='SAVE'));
  }
});
test('Save visual observation remains independent of wrapping and horizontal overflow',async()=>{
  for(const option of [{wrapFailure:true},{horizontalFailure:true}]){
    const rows=[],s=fakeLayout('narrow',{targeted:true,...option});
    await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
    const {result,extra}=rows[0],c=result.evidence.checkpoints;assert.equal(result.status,'fail');assert.equal(c.focusObservations.save.asTabbed.paint,'VISIBLE');assert.ok(extra.diagnosticFrames.some(f=>f.role==='SAVE'));if(option.wrapFailure)assert.equal(c.wrapping,undefined);else assert.equal(c.noHorizontalScroll,undefined);
  }
});
test('actual private band observer rejects pointer-transparent same-band paint and pseudos',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true}),observe=s.observeRenderer;let script,createScript;
  s.observeRenderer=async(source,args)=>{if(source.includes('DISPLAY_BAND_PROOF'))script=source;if(source.includes('DISPLAY_CREATE_STATE'))createScript=source;return observe(source,args);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  assert.ok(script);assert.equal(rows[0].result.status,'pass');
  const run=({overlay=null,pseudo=false,create=false}={})=>{
    const rect=(x,y,width,height)=>({x,y,width,height,left:x,top:y,right:x+width,bottom:y+height});
    const style=(background='rgba(0, 0, 0, 0)')=>({display:'block',visibility:'visible',opacity:'1',boxShadow:'none',filter:'none',transform:'none',perspective:'none',clipPath:'none',mixBlendMode:'normal',textShadow:'none',backgroundImage:'none',outlineStyle:'none',outlineWidth:'0px',outlineOffset:'0px',outlineColor:'rgb(21, 78, 117)',backgroundColor:background,contain:'none',overflowX:'visible',overflowY:'visible',getPropertyValue:k=>k.startsWith('border-')&&k.endsWith('-width')||k==='-webkit-text-stroke-width'?'0px':'none'});
    const element=(parent,geometry,ownStyle)=>({parentElement:parent,ownStyle,dataset:{},getBoundingClientRect:()=>geometry,getClientRects:()=>[geometry],contains(other){for(let n=other;n;n=n.parentElement)if(n===this)return true;return false;},matches:q=>q===':focus-visible'});
    const html=element(null,rect(0,0,300,240),style('rgb(246, 240, 234)')),body=element(html,rect(0,0,300,240),style()),main=element(body,rect(0,0,300,240),style()),target=element(main,rect(30,70,130,40),{...style('rgb(150, 61, 34)'),outlineStyle:'solid',outlineWidth:'3px',outlineOffset:'3px'});target.dataset.focus='create';
    const nodes=[html,body,main,target];if(overlay){const intruder=element(body,overlay,style());intruder.ownStyle.pointerEvents='none';nodes.push(intruder);}
    const ids=new WeakMap([[target,1]]),win={__kareeroDisplayControlIds:{items:ids}},shell={dataset:{route:'today'}};
    const doc={activeElement:target,documentElement:html,body,querySelector:q=>q==='.app-shell'?shell:q==='[data-action="create"]'?target:null,querySelectorAll:()=>nodes,elementFromPoint:()=>body,createTreeWalker:()=>({nextNode:()=>null})};
    const getStyle=(e,p)=>p?{content:pseudo&&e===target?'"overlay"':'none'}:e.ownStyle;
    const context={document:doc,window:win,getComputedStyle:getStyle,NodeFilter:{SHOW_TEXT:4},performance:{timeOrigin:5000,now:()=>100},location:{origin:'null',href:'tauri://localhost/index.html'},innerWidth:300,innerHeight:240,visualViewport:{width:300,height:240},devicePixelRatio:1,scrollY:0};
    const fn=runInNewContext(`(function(){${create?createScript:script}})`,context);return create?Array.from(fn().outlineColor):fn('create',[246,240,234]).bandSafe;
  };
  assert.deepEqual(run({create:true}),[21,78,117]);assert.equal(run(),true);assert.equal(run({overlay:{left:40,right:150,top:64,bottom:67}}),false);assert.equal(run({overlay:{left:220,right:240,top:10,bottom:30}}),true);assert.equal(run({pseudo:true}),false);
  const results=[],blocked=fakeLayout('narrow',{targeted:true,bandSafe:role=>role!=='create'});
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>blocked,record:async(result,extra)=>results.push({result,extra})});
  assert.equal(results[0].result.evidence.checkpoints.focusObservations.create.asTabbed.registration,'UNAVAILABLE');assert.equal(results[0].result.evidence.checkpoints.focusObservations.save.asTabbed.paint,'VISIBLE');
});
test('narrow-focus withholds low-contrast outline despite independently verified registration',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true}),observe=s.observeRenderer;
  s.observeRenderer=async(...args)=>{const v=await observe(...args);if(args[0].includes('DISPLAY_CREATE_STATE')||args[0].includes('DISPLAY_BAND_PROOF')&&args[1]?.[0]==='create')v.outlineColor=[246,240,234];return v;};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  const {result,extra}=rows[0],c=result.evidence.checkpoints;assert.equal(result.status,'blocked');assert.deepEqual(c.focusObservations.create.asTabbed,{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'UNAVAILABLE'});assert.equal(c.createTrustedEnter,true);assert.equal(c.focusObservations.save.asTabbed.paint,'VISIBLE');assert.ok(!extra.diagnosticFrames.some(f=>f.role==='CREATE'));
});
test('narrow-focus renderer replacement invalidates scene evidence and prevents Enter',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true}),observe=s.observeRenderer,input=s.input,keysSeen=[];let createReads=0;
  s.observeRenderer=async(...args)=>{const v=await observe(...args);if(args[0].includes('DISPLAY_CREATE_STATE')&&++createReads===3)v.timeOrigin=6000;return v;};
  s.input=async actions=>{keysSeen.push(...actions.flatMap(source=>source.actions.map(action=>action.value)));return input(actions);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  const {result,extra}=rows[0];assert.notEqual(result.status,'pass');assert.equal(result.nativeBindingVerified,undefined);assert.equal(result.evidence?.checkpoints,undefined);assert.equal(extra,undefined);assert.ok(!keysSeen.includes('\uE007'));
});
test('narrow-focus identity mismatch stops before Enter and withholds scene output',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true}),capture=s.capture,input=s.input,keysSeen=[];
  s.capture=async()=>{const shot=await capture();shot.bindingAfter.targetId='foreign';return shot;};
  s.input=async actions=>{keysSeen.push(...actions.flatMap(source=>source.actions.map(action=>action.value)));return input(actions);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  assert.equal(rows.length,1);assert.notEqual(rows[0].result.status,'pass');assert.equal(rows[0].result.nativeBindingVerified,undefined);assert.equal(rows[0].result.evidence?.checkpoints,undefined);assert.equal(rows[0].extra,undefined);assert.ok(!keysSeen.includes('\uE007'));
});
test('normalization focus loss preserves as-tabbed evidence without a misdirected Enter',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true,clipRole:'create',loseFocusOnWheelRole:'create'}),input=s.input,keysSeen=[];
  s.input=async actions=>{keysSeen.push(...actions.flatMap(source=>source.actions.map(action=>action.value)));return input(actions);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  const row=rows[0].result;assert.equal(row.status,'blocked');assert.match(row.reason,/focus lost/);assert.equal(row.evidence.checkpoints.focusObservations.create.asTabbed.geometry,'CLIPPED');assert.equal(row.evidence.checkpoints.focusObservations.create.afterScroll,undefined);assert.ok(!keysSeen.includes('\uE007'));
});
test('replacement of a same-labeled Create during wheel cannot qualify a later frame or Enter',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true,clipRole:'create',replaceOnWheelRole:'create'}),input=s.input,keysSeen=[];
  s.input=async actions=>{keysSeen.push(...actions.flatMap(source=>source.actions.map(action=>action.value)));return input(actions);};
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  const row=rows[0].result;assert.equal(row.status,'blocked');assert.match(row.reason,/focus lost/);assert.equal(row.evidence.checkpoints.focusObservations.create.asTabbed.geometry,'CLIPPED');assert.equal(row.evidence.checkpoints.focusObservations.create.afterScroll,undefined);assert.ok(!keysSeen.includes('\uE007'));
});
test('narrow-focus unconfirmed teardown withholds observations and all images',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true});s.close=async()=>undefined;
  await runDisplayChecks({selection:'narrow-focus',startSession:async()=>s,record:async(result,extra)=>rows.push({result,extra})});
  const {result,extra}=rows[0];assert.equal(result.status,'blocked');assert.equal(result.cleanup,'unconfirmed');assert.equal(result.nativeBindingVerified,undefined);assert.equal(result.evidence?.checkpoints,undefined);assert.equal(extra,undefined);
});
test('compact Create root binding mismatch cannot qualify paint or continue to Enter',async()=>{
  const rows=[],s=fakeLayout('narrow',{targeted:true}),capture=s.capture,input=s.input,keysSeen=[];
  s.capture=async()=>{const shot=await capture();shot.bindingAfter.targetId='foreign';return shot;};
  s.input=async actions=>{keysSeen.push(...actions.flatMap(source=>source.actions.map(action=>action.value)));return input(actions);};
  await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return s;throw unsupported();},record:recorder(rows)});
  const row=rows[3];assert.notEqual(row.status,'pass');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.ok(!keysSeen.includes('\uE007'));
});
test('targeted focus pair rejects scroll or registration change',async()=>{
  const rows=[],s=fakeLayout('600x480',{targeted:true,shiftAfterFocus:true});
  await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:recorder(rows)});
  const row=rows[2];assert.equal(row.status,'blocked');assert.match(row.reason,/paired focus capture unavailable/);assert.equal(row.evidence.checkpoints.verticalScroll,true);assert.equal(row.evidence.checkpoints.saveFocusPair,undefined);
});
test('paired review frames satisfy common private binding validator and reject tampering',async()=>{
  const rows=[],s=fakeLayout('600x480',{targeted:true});
  await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:async(result,extra)=>{rows.push({result,extra});return {diagnosticFramesRetained:true};}});
  const {result,extra}=rows[2],frames=extra.diagnosticFrames;assert.equal(result.status,'pass');assert.equal(result.evidence.checkpoints.saveFocusPair,true);assert.equal(frames.length,2);
  for(const frame of frames){assert.equal(frame.stage,'PAIRED_FOCUS');validateDiagnosticPng(frame.png,frame.kind);}
  assert.doesNotThrow(()=>validatePairedFocusBindings(frames,'d'.repeat(64),'minimum-keyboard-layout'));
  const changed=structuredClone(frames);changed[1].bindingAfter.targetId='foreign';assert.throws(()=>validatePairedFocusBindings(changed,'d'.repeat(64),'minimum-keyboard-layout'));
  const unordered=structuredClone(frames);unordered[1].bracket.before=unordered[0].bracket.after;assert.throws(()=>validatePairedFocusBindings(unordered,'d'.repeat(64),'minimum-keyboard-layout'));
});
test('qualified unsupported wheel blocks without a fake scroll or poisoned owner',async()=>{
  const rows=[],s=fakeLayout('600x480',{targeted:true}),input=s.input;
  s.input=async actions=>{if(actions[0].type==='wheel')throw Object.assign(Error('unsupported'),{code:'UNSUPPORTED_OPERATION',guardStage:'REQUEST',bindingBefore:await s.bind(),bindingAfter:await s.bind()});return input(actions);};
  await runDisplayChecks({selection:'remainder',startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:recorder(rows)});
  const row=rows[2];assert.equal(row.status,'blocked');assert.match(row.reason,/wheel input/);assert.equal(row.cleanup,'closed');assert.equal(row.nativeBindingVerified,true);assert.equal(row.evidence.checkpoints.verticalScroll,undefined);assert.equal(row.evidence.checkpoints.saveFocusPair,undefined);
});
test('ordinary layout path never requests the timed guard',async()=>{
  const s=fakeLayout('600x480'),stamp=s.bind,observe=s.observeRenderer,capture=s.capture,input=s.input,records=[];
  s.observeRendererBound=async(script,args,options)=>{assert.equal(options,undefined);const bindingBefore=await stamp(),value=await observe(script,args),bindingAfter=await stamp();if(value.dpr===undefined)value.dpr=1;return {value,bindingBefore,bindingAfter};};
  s.capture=async options=>{assert.equal(options,undefined);return capture();};s.input=async(actions,options)=>{assert.equal(options,undefined);return input(actions);};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:recorder(records)});assert.equal(records[3].status,'pass');
});
test('verified unconfirmed layout close retains only bound pre-close focus and checkpoints',async()=>{
  const s=fakeLayout('600x480'),rows=[],started=[],extras=[];
  s.close=async()=>{throw Object.assign(Error('private'),{ordinaryCloseTrace:{identity:'VERIFIED'}});};
  await runDisplayChecks({startSession:async({scenario})=>{started.push(scenario);if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:async(row,extra)=>{rows.push(structuredClone(row));extras.push(extra);}});
  const row=rows[3],observation=row.evidence.preCloseObservation;
  assert.equal(row.status,'blocked');assert.equal(row.cleanup,'unconfirmed');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence.checkpoints,undefined);assert.equal(row.evidence.focusPixels,undefined);
  assert.equal(observation.qualification,'LIVE_BOUND_CLOSE_UNCONFIRMED');assert.ok(observation.focusPixels>0);assert.equal(observation.checkpoints.rootCaptureBound,true);assert.equal(observation.checkpoints.domFocus,true);
  assert.equal(rows[4].cleanup,'withheld');assert.ok(!started.includes('narrow-keyboard-layout'));assert.ok(extras.every(x=>x===undefined));
});
test('focus outline observations must remain identical across the root capture',async()=>{
  for(const field of ['outlineStyle','outlineWidth','outlineOffset','outlineColor','saveFocused','dpr']) {
    const s=fakeLayout('600x480'),observe=s.observeRenderer,records=[];let saveReads=0;
    s.observeRenderer=async(...args)=>{const value=await observe(...args);if(args[0].includes('DISPLAY_REFLOW')&&value.focus==='save'&&++saveReads===2){
      if(field==='outlineStyle')value.outlineStyle='dotted';if(field==='outlineWidth')value.outlineWidth=4;if(field==='outlineOffset')value.outlineOffset=4;
      if(field==='outlineColor')value.outlineColor=[0,0,0];if(field==='saveFocused')value.saveFocused=false;if(field==='dpr')value.dpr=2;
    }return value;};
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:recorder(records)});
    assert.equal(records[3].status,'fail');assert.match(records[3].reason,/focus or scroll changed/);
  }
});
test('600x480 retains real pre-capture checkpoints and sanitized X11 failure',async()=>{
  const s=fakeLayout('600x480'),records=[];
  const topology={inspected:1,intersecting:0,full:0,partial:0,sameClient:0,otherClient:0,ownershipUnknown:0,complete:true};
  s.capture=async()=>{throw Object.assign(new Error('hidden'),{code:'X11_VISIBILITY_UNAVAILABLE',guardStage:'REQUEST',bindingBefore:await s.bind(),bindingAfter:await s.bind(),x11Diagnostic:{stage:'proof-before',phase:'CONTENT_CHILD',topology}});};
  s.timing=()=>({bindCount:12,bindTotalMs:30,bindMaxMs:5,captureMs:7,inputMs:4});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:recorder(records)});
  const row=records[3];assert.equal(row.status,'blocked');assert.equal(row.cleanup,'closed');
  assert.deepEqual(row.evidence.x11Diagnostic,{stage:'proof-before',phase:'CONTENT_CHILD',topology});assert.equal(row.nativeBindingVerified,true);
  assert.deepEqual(row.evidence.checkpoints,{effectiveViewport:{width:600,height:480},trustedKeyboard:true,wrapping:true,verticalScroll:true,noHorizontalScroll:true,domFocus:true});
  assert.equal(row.evidence.ownerTiming.captureMs,7);
  const output=[];await createRecorder({artifactSha256:'d'.repeat(64),emit:r=>output.push(r)})(row);assert.equal(output.length,1);
});
test('bare capture failure cannot publish unqualified layout checkpoints',async()=>{
  const s=fakeLayout('600x480'),rows=[];
  s.capture=async()=>{throw Object.assign(Error('hidden'),{code:'X11_VISIBILITY_UNAVAILABLE',x11Diagnostic:{stage:'proof-before',phase:'CONTENT_CHILD',topology:null}});};
  const sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return s;throw unsupported();},record:sink});
  const row=rows[3];assert.equal(row.status,'blocked');assert.equal(row.cleanup,'closed');assert.equal(row.nativeBindingVerified,undefined);assert.equal(row.evidence?.checkpoints,undefined);assert.equal(row.evidence.x11Diagnostic.phase,'CONTENT_CHILD');
});
test('failed focused capture retains only an owned canonical focus schematic',async()=>{
  const session=fakeLayout('600x480'),observe=session.observeRenderer,capture=session.capture,rows=[];
  session.observeRenderer=async(...args)=>{const value=await observe(...args);if(args[0].includes('DISPLAY_REFLOW')&&value.focus==='save')value.anchors=diagnosticFocusState().anchors;return value;};
  session.capture=async(...args)=>({...await capture(...args),png:focusPng(600,480,{mode:'fragments'})});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return session;throw unsupported();},record:async(result,extra)=>{rows.push({result,extra});return {diagnosticFramesRetained:true};}});
  const {result,extra}=rows[3];assert.equal(result.status,'fail');assert.equal(result.nativeBindingVerified,true);assert.ok(result.evidence.visualFailures.includes('PAINTED_FOCUS'));assert.equal(extra.diagnosticFrames.length,1);
  const frame=extra.diagnosticFrames[0];assert.equal(frame.kind,'FOCUS_BANDS');assert.equal(frame.stage,'PAINTED_FOCUS');assert.equal(frame.geometry.maskWidth,128);assert.equal(frame.geometry.maskHeight,128);assert.ok(frame.bracket.before<=frame.bracket.after);
  assert.doesNotMatch(JSON.stringify(result),/"anchors"|"focusRect"|"png"/);
  const emitted=[],sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>emitted.push(JSON.parse(line))});
  await sink(result,extra);assert.equal(emitted.length,1);assert.equal(emitted[0].status,'fail');assert.equal(emitted[0].diagnosticUnavailable,true);await assert.rejects(sink(result));
});
test('600x480 and narrower equivalent independently require trusted keyboard, wrapping, scroll and painted focus',async()=>{
  const records=[],six=fakeLayout('600x480'),narrow=fakeLayout('narrow');
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return six;if(scenario==='narrow-keyboard-layout')return narrow;throw unsupported();},record:recorder(records)});
  assert.equal(records[3].status,'pass');assert.equal(records[3].evidence.kind,'effective-600x480');assert.equal(records[3].evidence.width,600);assert.equal(records[3].evidence.height,480);
  assert.equal(records[4].status,'pass');assert.equal(records[4].evidence.kind,'css-viewport-equivalent');assert.equal(records[4].evidence.baseline.width,960);assert.ok(records[4].evidence.focusPixels>0);
});
test('one unavailable viewport row does not suppress the other',async()=>{
  for(const blockedMode of ['600x480','narrow']) {
    const records=[],six=fakeLayout('600x480',{native:blockedMode!=='600x480'}),narrow=fakeLayout('narrow',{native:blockedMode!=='narrow'});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return six;if(scenario==='narrow-keyboard-layout')return narrow;throw unsupported();},record:recorder(records)});
    assert.equal(records[3].status,blockedMode==='600x480'?'blocked':'pass');assert.equal(records[4].status,blockedMode==='narrow'?'blocked':'pass');
  }
});
test('native DPR is recorded separately when finite and positive, and invalid values block only that row',async()=>{
  for(const dpr of [2,0,Number.NaN,Number.POSITIVE_INFINITY]) {
    const records=[],six=fakeLayout('600x480',{devicePixelRatio:dpr}),narrow=fakeLayout('narrow');
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='minimum-keyboard-layout')return six;if(scenario==='narrow-keyboard-layout')return narrow;throw unsupported();},record:recorder(records)});
    if(dpr===2) {assert.equal(records[3].status,'pass');assert.equal(records[3].evidence.devicePixelRatio,2);assert.equal(records[3].evidence.kind,'effective-600x480');}
    else {assert.equal(records[3].status,'blocked');assert.match(records[3].reason,/DPR/);}
    assert.equal(records[4].status,'pass');assert.equal(records[4].evidence.kind,'css-viewport-equivalent');
  }
});
test('missing visual-custody receipt blocks the motion row without suppressing a later layout pass',async()=>{
  const f=fake(),six=fakeLayout('600x480',{sha:'a'}),published=[];
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='create-during-entrance')return f.session;if(scenario==='minimum-keyboard-layout')return six;throw unsupported();},record:async(result,attachments)=>{if(attachments)return undefined;published.push({...result});}});
  assert.equal(published[0].status,'blocked');assert.match(published[0].reason,/custody/);assert.equal(published[3].status,'pass');
});
test('a subminimum native client cannot qualify as a narrow equivalent',async()=>{
  const records=[],s=fakeLayout('narrow'),set=s.setViewport;s.setViewport=async(...args)=>({...await set(...args),clientWidth:599});
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return s;throw unsupported();},record:recorder(records)});
  assert.equal(records[4].status,'blocked');assert.match(records[4].reason,/minimum/);
});
test('requested DPI alone is not a scale pass, and actual doubled text is separately identified',async()=>{
  for(const effect of ['none','text200']) {
    const records=[],session=fakeLayout('narrow',{scaleEffect:effect});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return session;throw unsupported();},record:recorder(records)});
    assert.equal(records[4].status,effect==='none'?'blocked':'pass');
    assert.equal(records[4].evidence.checkpoints.textScale.qualification,effect==='none'?'NOT_EFFECTIVE':'TEXT_200');
    if(effect==='none'){assert.match(records[4].reason,/not effective/);assert.ok(records[4].evidence.focusPixels>0);}else assert.equal(records[4].evidence.kind,'gtk-text-scale');
  }
});
test('scaled metrics are observed with bounded reads without repeating the setting',async()=>{
  const session=fakeLayout('narrow'),set=session.setTextScale,observe=session.observeRenderer,records=[];let applied=false,settings=0,reads=0;
  session.setTextScale=async(...args)=>{settings++;const receipt=await set(...args);applied=true;return receipt;};
  session.observeRenderer=async(...args)=>{const value=await observe(...args);if(applied&&args[0].includes('DISPLAY_SCALE')&&++reads<3){value.width=600;value.height=480;}return value;};
  await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return session;throw unsupported();},record:recorder(records)});
  assert.equal(settings,1);assert.equal(reads,3);assert.equal(records[4].status,'pass');assert.equal(records[4].evidence.checkpoints.textScale.qualification,'NARROWER_CSS');
});
test('measured scale qualifications pass the actual common checkpoint schema',async()=>{
  for(const scaleEffect of ['narrow','text200','none']) {
    const rows=[],session=fakeLayout('narrow',{sha:'d',scaleEffect});
    const sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>rows.push(JSON.parse(line))});
    await runDisplayChecks({startSession:async({scenario})=>{if(scenario==='narrow-keyboard-layout')return session;throw unsupported();},record:sink});
    assert.equal(rows[4].evidence.checkpoints.textScale.qualification,scaleEffect==='narrow'?'NARROWER_CSS':scaleEffect==='text200'?'TEXT_200':'NOT_EFFECTIVE');
    assert.equal(rows[4].status,scaleEffect==='none'?'blocked':'pass');
  }
});

test('non-image Create observation preserves trusted geometry and never captures',async()=>{
  for(const mode of ['clipped','visible','outside','invalid','missing','overflow','duplicate','stale','unclosed']) {
    let tick=0,renderer=100,overridden=false,scaled=false,active=2,scroll=0,event=null,captures=0;const rows=[],emitted=[];
    const sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>emitted.push(JSON.parse(line))});
    const bind=()=>({sessionId:'observe',appSha256:'d'.repeat(64),appPid:103,displayId:':99',windowId:'126',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:mode!=='stale'||tick<7,monotonicMs:++tick});
    const metric=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:renderer+=10,width:scaled?300:overridden?600:960,height:scaled?240:overridden?480:700,dpr:scaled?2:1,visualWidth:scaled?300:overridden?600:960,visualHeight:scaled?240:overridden?480:700});
    const session={bind:async()=>bind(),setViewport:async()=>{overridden=true;return {source:'x11',method:'xdotool-windowsize',clientWidth:600,clientHeight:480};},setTextScale:async()=>{scaled=true;return {source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024',clientWidth:600,clientHeight:480,devicePixelRatio:2};},observeRenderer:async script=>{
      const m=metric();if(script.includes('DISPLAY_SCALE'))return {...m,rootFontPx:16,controlFontPx:16,glyphWidthPx:200,glyphHeightPx:12};
      if(script.includes('DISPLAY_EDGE_ARM'))return {...m,route:'today',scrollY:scroll,from:active,targetId:1,emptyReady:true};
      if(script.includes('DISPLAY_EDGE_STATE')){const rect=mode==='missing'?null:{x:mode==='outside'?400:30,y:mode==='visible'?50:220,width:mode==='invalid'?0:mode==='overflow'?Number.MAX_VALUE:130,height:40};return {...m,route:'today',scrollY:scroll,targetId:1,activeId:active,focusVisible:active===1,uniqueTarget:mode!=='duplicate',rect,outlineStyle:'solid',outlineWidth:mode==='overflow'?Number.MAX_VALUE:3,outlineOffset:3,safe:true,event};}
      return {...m,route:'today',actionHit:false};
    },input:async()=>{const before=bind(),from=active;event={key:'Tab',trusted:true,shift:false,ctrl:false,alt:false,meta:false,from,active:from,targetId:1,timeOrigin:5000,eventTime:renderer+1,listenerTime:renderer+2};active=1;scroll=12;return {bindingBefore:before,bindingAfter:bind()};},capture:async()=>{captures++;throw Error('capture forbidden')},close:async()=>{if(mode==='unclosed')throw Error('close unknown');return closed();}};
    await runDisplayChecks({selection:'create-observe',startSession:async()=>session,record:async(result,extra)=>{rows.push({result,extra});await sink(result,extra)}});
    assert.equal(captures,0,mode);assert.equal(rows.length,1);assert.equal(emitted.length,1);const {result,extra}=rows[0];assert.equal(result.status,['clipped','visible','outside'].includes(mode)?'pass':'blocked');assert.equal(extra,undefined);
    if(['clipped','visible','outside'].includes(mode)){
      assert.equal(result.cleanup,'closed');assert.equal(result.reason,undefined);
      assert.equal(result.evidence.checkpoints.createKeyboardFocus,true);
      assert.deepEqual(result.evidence.checkpoints.focusObservations.create.asTabbed,{geometry:{clipped:'CLIPPED',visible:'FULLY_VISIBLE',outside:'OUTSIDE'}[mode],registration:'UNAVAILABLE',paint:'UNAVAILABLE'});
    }
    if(['invalid','missing','overflow'].includes(mode)){assert.equal(result.reason,'Create focus geometry unavailable');assert.equal(result.evidence.checkpoints.focusObservations,undefined)}
    if(['clipped','visible','outside','invalid','missing','overflow'].includes(mode)){
      const {spawnSync}=await import('node:child_process');
      const code="import json,sys,importlib.util; sys.path.insert(0,'tests/linux-desktop'); import supervisor as s; q=importlib.util.spec_from_file_location('seam','tests/linux-desktop/ordinary-receipt.seam.py'); m=importlib.util.module_from_spec(q); q.loader.exec_module(m); row=json.load(sys.stdin); cases={'capability':'PASS','narrow-keyboard-layout':row['status'].upper(),'create-during-entrance':'NOT_RUN','reduce-during-entrance':'NOT_RUN','reduced-startup':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN'}; trace=m.close_trace(); trace['settingsRestore']='RESTORED'; ev={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'narrow-keyboard-layout':trace}}; rows=s.validate_display_checks([row],cases,'d'*64,{'narrow-keyboard-layout':trace},'create-observe'); s.validate_nonimage_create(rows,cases,ev)";
      const child=spawnSync(process.platform==='win32'?'python':'python3',['-B','-c',code],{input:JSON.stringify(emitted[0]),encoding:'utf8'});
      assert.equal(child.status,0,child.stderr);assert.ok(!JSON.stringify(emitted[0]).includes('createReviewRetained'));
    }
    if(mode==='duplicate'){assert.equal(result.reason,'Create target unavailable after Tab');assert.equal(result.evidence?.checkpoints?.createKeyboardFocus,undefined)}
    if(['stale','unclosed'].includes(mode))assert.equal(result.evidence?.checkpoints?.focusObservations,undefined);
  }
});

test('actual post-Tab Create witness rejects a newly duplicated control without capture',async()=>{
  for(const duplicate of [false,true]){
    let tick=0,now=100,overridden=false,scaled=false,captures=0,listener=null;const emitted=[];
    const original={tagName:'BUTTON',type:'button',dataset:{focus:'create'},isConnected:true,disabled:false,getAttribute:()=>null,childNodes:[{nodeType:3}],firstChild:{nodeType:3},textContent:'Create a goal',matches:()=>true,getBoundingClientRect:()=>({x:30,y:220,width:130,height:40,left:30,top:220,right:160,bottom:260})};
    const initial={};const document={activeElement:initial,documentElement:{},querySelector:q=>q==='[data-action="create"]'?original:q==='.app-shell'?{dataset:{route:'today'}}:q==='.saved-section'?{textContent:'No saved goals yet.'}:null,querySelectorAll:q=>q==='[data-action="create"]'?(duplicate&&document.activeElement===original?[original,{}]:[original]):[]};
    const window={addEventListener:(_type,fn)=>{listener=fn},getSelection:()=>({isCollapsed:true})};
    const context={window,document,AbortController,MutationObserver:class{observe(){}takeRecords(){return []}},performance:{timeOrigin:5000,now:()=>now+=10},location:{origin:'null',href:'tauri://localhost/index.html'},innerWidth:300,innerHeight:240,devicePixelRatio:2,scrollY:0,getComputedStyle:()=>({outlineStyle:'solid',outlineWidth:'3px',outlineOffset:'3px',outlineColor:'rgb(21, 78, 117)',backgroundColor:'rgb(150, 61, 34)'})};
    const bind=()=>({sessionId:'actual-edge',appSha256:'d'.repeat(64),appPid:103,displayId:':99',windowId:'126',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++tick});
    const metric=()=>({origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:now+=10,width:scaled?300:overridden?600:960,height:scaled?240:overridden?480:700,dpr:scaled?2:1,visualWidth:scaled?300:overridden?600:960,visualHeight:scaled?240:overridden?480:700});
    const session={bind:async()=>bind(),setViewport:async()=>{overridden=true;return {source:'x11',method:'xdotool-windowsize',clientWidth:600,clientHeight:480}},setTextScale:async()=>{scaled=true;return {source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024',clientWidth:600,clientHeight:480,devicePixelRatio:2}},observeRenderer:async script=>{
      if(script.includes('DISPLAY_EDGE_ARM')||script.includes('DISPLAY_EDGE_STATE'))return runInNewContext(`(function(){${script}})`,context)();
      const m=metric();if(script.includes('DISPLAY_SCALE'))return {...m,rootFontPx:16,controlFontPx:16,glyphWidthPx:200,glyphHeightPx:12};return {...m,route:'today',actionHit:false};
    },input:async()=>{const before=bind();listener({key:'Tab',isTrusted:true,shiftKey:false,ctrlKey:false,altKey:false,metaKey:false,target:document.activeElement,timeStamp:now+1});document.activeElement=original;context.scrollY=12;return {bindingBefore:before,bindingAfter:bind()}},capture:async()=>{captures++;throw Error('capture forbidden')},close:async()=>closed()};
    const sink=createRecorder({artifactSha256:'d'.repeat(64),emit:line=>emitted.push(JSON.parse(line))});
    await runDisplayChecks({selection:'create-observe',startSession:async()=>session,record:sink});
    assert.equal(captures,0);assert.equal(emitted.length,1);
    if(duplicate){assert.equal(emitted[0].status,'blocked');assert.equal(emitted[0].evidence?.checkpoints?.createKeyboardFocus,undefined)}
    else{assert.equal(emitted[0].status,'pass');assert.equal(emitted[0].evidence.checkpoints.focusObservations.create.asTabbed.geometry,'CLIPPED')}
  }
});
