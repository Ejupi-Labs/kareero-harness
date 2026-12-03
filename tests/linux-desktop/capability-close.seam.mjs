import test from 'node:test';
import assert from 'node:assert/strict';
import {CapabilityUnavailable} from './binding.mjs';
import {runCases,createOrdinaryCapability,ordinaryLifecycleReason} from './cases.mjs';
import {settleOwnedDriver,armStartupSampler,armMotionStartupSampler,matchesStartupSample,filterMotionStartupCandidates} from './owner.mjs';
import {createDriver} from './driver.mjs';
import http from 'node:http';
import {validatePairedFocusBindings,validateNarrowFocusFrame,validateLogoReview,validateCreatePng,validateCreateReview,createRecorder} from './recorder.mjs';
import {deflateSync} from 'node:zlib';
import {createHash} from 'node:crypto';
import {createEdgeCrop} from './display-checks/create-review.mjs';

const sha='a'.repeat(64);
test('scope ownership remains primary over a separately failed settings close',()=>{assert.equal(ordinaryLifecycleReason(true,false),'OWNED_LIFECYCLE_UNKNOWN');assert.equal(ordinaryLifecycleReason(true,true),'OWNED_LIFECYCLE_UNKNOWN');assert.equal(ordinaryLifecycleReason(false,true),'XSETTINGS_LIFECYCLE_UNKNOWN');assert.equal(ordinaryLifecycleReason(false,false),null)});
function ops(overrides={}){
  return {ordinaryCapability:true,
    closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED'},
    observeApp:async()=> 'ABSENT',recoverApp:async()=>{throw Error('unexpected app signal')},waitApp:async()=> 'ABSENT',
    deleteSession:async()=>{},signalDriver:async()=>true,waitDriver:async()=>{},nativeState:async()=> 'ABSENT',
    recoverNative:async()=>{throw Error('unexpected native signal')},waitNative:async()=> 'ABSENT',
    state:()=>({exitObserved:true,exitCode:0,exitSignal:null,closeObserved:true,closeCode:0,closeSignal:null,stdoutEof:true,stderrEof:true}),
    waitZero:async()=>true,finalize:async()=>{},...overrides};
}
async function rejectedTrace(options){try{await settleOwnedDriver(ops(options));assert.fail('expected an unconfirmed close')}catch(e){assert.ok(e.ordinaryCloseTrace);return e.ordinaryCloseTrace}}

test('legacy ordinary capability entry retains the actual close error trace',async()=>{
  process.env.KAREERO_DESKTOP_WORK=process.cwd();let editor=false;
  const trace={appAbsent:false,settlement:'UNKNOWN'};
  const session={observeRenderer:async()=>editor?{route:'editor',focus:'title'}:{route:'today',focus:'create'},input:async()=>{editor=true},close:async()=>{const error=new CapabilityUnavailable('DRIVER_CLOSE_UNKNOWN');error.closeTrace=trace;throw error}};
  const result=await runCases({startSession:async()=>session,record:()=>{},capabilityOnly:true});
  assert.equal(result.status.capability,'BLOCKED');assert.equal(result.ownership,'unknown');assert.deepEqual(result.evidence.closeTrace,trace);
});

test('app timeout recovery settles fixture without claiming normal closure',async()=>{
  let recovery=0;const trace=await rejectedTrace({closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED';throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN')},observeApp:async()=> 'RUNNING',recoverApp:async()=>{recovery++;return 'SIGNALED_EXITED'}});
  assert.equal(recovery,1);assert.equal(trace.stage,'APP_WAIT');assert.equal(trace.normalClose,'UNKNOWN');assert.equal(trace.normalAppState,'RUNNING');assert.equal(trace.finalAppState,'ABSENT');assert.equal(trace.fixtureSettlement,'CLOSED');
});

test('zombie permits driver-only retirement, but unknown identity permits no signal',async()=>{
  let appSignals=0,driverSignals=0,exited=false;
  const zombie=await rejectedTrace({closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED';throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN')},observeApp:async()=> 'ZOMBIE',recoverApp:async()=>{appSignals++;return 'SIGNALED_EXITED'},signalDriver:async()=>{driverSignals++;exited=true;return true},state:()=>({exitObserved:exited,exitCode:exited?0:null,exitSignal:null,closeObserved:exited,closeCode:exited?0:null,closeSignal:null,stdoutEof:exited,stderrEof:exited})});
  assert.equal(appSignals,0);assert.equal(driverSignals,1);assert.equal(zombie.normalAppState,'ZOMBIE');assert.equal(zombie.normalClose,'UNKNOWN');assert.equal(zombie.fixtureSettlement,'CLOSED');
  let signaled=false;const unknown=await rejectedTrace({closeApp:async()=>{throw new CapabilityUnavailable('FOREGROUND_LOST')},observeApp:async()=> 'UNKNOWN',recoverApp:async()=>{signaled=true},signalDriver:async()=>{signaled=true}});
  assert.equal(signaled,false);assert.equal(unknown.identity,'UNKNOWN');assert.equal(unknown.fixtureSettlement,'UNKNOWN');
});

test('app wait, baseline and custody failures retain distinct primary stages',async()=>{
  const wait=await rejectedTrace({closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED';throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN')},observeApp:async()=> 'UNKNOWN'});
  const baseline=await rejectedTrace({waitZero:async()=>false});
  const custody=await rejectedTrace({finalize:async()=>{throw Error('private diagnostic')}});
  assert.equal(wait.stage,'APP_WAIT');assert.equal(baseline.stage,'FAMILY_BASELINE');assert.equal(custody.stage,'CUSTODY_POSTFLIGHT');
  assert.equal(wait.normalClose,'UNKNOWN');assert.equal(baseline.normalClose,'PROVED');assert.equal(custody.normalClose,'PROVED');
});

test('session failure and incomplete driver EOF retain their own stages',async()=>{
  const session=await settleOwnedDriver(ops({deleteSession:async()=>{const e=new CapabilityUnavailable('DRIVER_RESPONSE_INVALID');e.protocol={classification:'HTTP_ERROR',status:500};throw e}}));
  assert.equal(session.ordinaryCloseTrace.stage,'SESSION_DELETE');assert.equal(session.closeTrace.sessionDelete,'REJECTED');assert.equal(session.ordinaryCloseTrace.normalClose,'PROVED');assert.equal(session.closeTrace.settlement,'DRIVER_RECOVERY');
  const eof=await rejectedTrace({state:()=>({exitObserved:true,exitCode:0,exitSignal:null,closeObserved:true,closeCode:0,closeSignal:null,stdoutEof:true,stderrEof:false})});
  assert.equal(eof.stage,'DRIVER_TERMINAL');assert.equal(eof.driver.stderrEof,false);assert.equal(eof.fixtureSettlement,'UNKNOWN');
});

test('early close failure retains direct driver state without issuing cleanup signals',async()=>{
  let signals=0;
  const trace=await rejectedTrace({closeApp:async()=>{throw new CapabilityUnavailable('FOREGROUND_LOST')},observeApp:async()=> 'UNKNOWN',signalDriver:async()=>{signals++;return true}});
  assert.equal(signals,0);assert.equal(trace.driver.sessionDelete,'NOT_ATTEMPTED');assert.equal(trace.driver.driverExitObserved,true);assert.equal(trace.driver.stdoutEof,true);assert.equal(trace.driver.stderrEof,true);
});

test('first exact early binding and normal close provide independent capability',async()=>{
  const receipt=await settleOwnedDriver(ops());let starts=0,t=0;
  const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'create-during-entrance',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t});
  const tracker=createOrdinaryCapability(async()=>{starts++;return {bind:async()=>binding(),close:async()=>receipt}},sha);
  const session=await tracker.startSession({scenario:'create-during-entrance'});await session.bind();assert.equal(tracker.result.evidence.capabilityStartup,'VERIFIED');await session.close();
  assert.equal(starts,1);assert.equal(tracker.result.status,'PASS');assert.equal(tracker.result.evidence.capability.liveBinding,true);assert.equal(tracker.result.evidence.ordinaryCloseTraces['create-during-entrance'].normalClose,'PROVED');
  const wrong=createOrdinaryCapability(async()=>({bind:async()=>binding(),close:async()=>receipt}),'b'.repeat(64));const invalid=await wrong.startSession({scenario:'create-during-entrance'});await assert.rejects(()=>invalid.bind());assert.equal(wrong.result.status,'BLOCKED');
});

test('verified early binding survives failed normal close without capability pass',async()=>{
  let failed;try{await settleOwnedDriver(ops({closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED';throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN')},observeApp:async()=> 'RUNNING',recoverApp:async()=> 'SIGNALED_EXITED'}))}catch(e){failed=e}
  const binding={sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'create-during-entrance',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:1};
  const tracker=createOrdinaryCapability(async()=>({bind:async()=>binding,close:async()=>{throw failed}}),sha);const session=await tracker.startSession({scenario:'create-during-entrance'});await session.bind();await assert.rejects(()=>session.close());
  assert.equal(tracker.result.status,'BLOCKED');assert.equal(tracker.result.evidence.capabilityStartup,'VERIFIED');assert.equal(tracker.result.evidence.ordinaryCloseTraces['create-during-entrance'].normalClose,'UNKNOWN');assert.equal(tracker.result.scopeUnknown,false);
});

test('a missing ordinary close trace withholds scope handback',async()=>{
  const binding={sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'create-during-entrance',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:1};
  const tracker=createOrdinaryCapability(async()=>({bind:async()=>binding,close:async()=>({rootExited:true,ownedProcessesZero:true})}),sha);const session=await tracker.startSession({scenario:'create-during-entrance'});await session.bind();
  await assert.rejects(()=>session.close(),e=>e.code==='ORDINARY_CLOSE_RECEIPT_UNAVAILABLE');assert.equal(tracker.result.status,'BLOCKED');assert.equal(tracker.result.scopeUnknown,true);
});

test('remainder starts only its four ordered scenarios and binds capability to in-flight',async()=>{
  const receipt=await settleOwnedDriver(ops());let t=0;const starts=[];
  const tracker=createOrdinaryCapability(async({scenario})=>{starts.push(scenario);return {bind:async()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:scenario,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t}),close:async()=>receipt}},sha,'reduce-during-entrance');
  for(const scenario of ['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout']){const s=await tracker.startSession({scenario});if(scenario==='reduce-during-entrance')await s.bind();await s.close()}
  assert.deepEqual(starts,['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout']);assert.equal(tracker.result.status,'PASS');assert.equal(tracker.result.evidence.ordinaryCloseTraces['reduce-during-entrance'].normalClose,'PROVED');assert.equal(tracker.result.evidence.ordinaryCloseTraces['create-during-entrance'],undefined);
  const bad=createOrdinaryCapability(async()=>{throw Error('must not launch')},sha,'reduce-during-entrance');await assert.rejects(()=>bad.startSession({scenario:'create-during-entrance'}),e=>e.code==='DISPLAY_SELECTION_INVALID');await assert.rejects(()=>bad.startSession({scenario:'reduce-during-entrance'}),e=>e.code==='DISPLAY_SELECTION_INVALID');
});

test('motion permits only in-flight then reduced startup and rejects extra starts',async()=>{
  const receipt=await settleOwnedDriver(ops());let t=0;const starts=[];
  const start=async({scenario})=>{starts.push(scenario);return {bind:async()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:scenario,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t}),close:async()=>receipt}};
  const tracker=createOrdinaryCapability(start,sha,'reduce-during-entrance','motion-review');
  for(const scenario of ['reduce-during-entrance','reduced-startup']){const session=await tracker.startSession({scenario});if(scenario==='reduce-during-entrance')await session.bind();await session.close()}
  assert.equal(tracker.result.status,'PASS');assert.deepEqual(starts,['reduce-during-entrance','reduced-startup']);
  await assert.rejects(()=>tracker.startSession({scenario:'minimum-keyboard-layout'}),e=>e.code==='DISPLAY_SELECTION_INVALID'&&e.ownedLaunchState==='not-launched');assert.equal(starts.length,2);
  const wrong=createOrdinaryCapability(start,sha,'reduce-during-entrance','motion-review');await assert.rejects(()=>wrong.startSession({scenario:'reduced-startup'}),e=>e.code==='DISPLAY_SELECTION_INVALID'&&e.ownedLaunchState==='not-launched');assert.equal(starts.length,2);
});

test('narrow-focus rejects wrong scenario before spawn and binds capability to narrow',async()=>{
  const receipt=await settleOwnedDriver(ops());let starts=0,t=0;
  const start=async({scenario})=>{starts++;return {bind:async()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:scenario,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t}),close:async()=>receipt}};
  const wrong=createOrdinaryCapability(start,sha,'narrow-keyboard-layout');await assert.rejects(()=>wrong.startSession({scenario:'create-during-entrance'}),e=>e.code==='DISPLAY_SELECTION_INVALID'&&e.ownedLaunchState==='not-launched');assert.equal(starts,0);await assert.rejects(()=>wrong.startSession({scenario:'narrow-keyboard-layout'}));assert.equal(starts,0);
  const tracker=createOrdinaryCapability(start,sha,'narrow-keyboard-layout'),session=await tracker.startSession({scenario:'narrow-keyboard-layout'});await session.bind();await session.close();assert.equal(starts,1);assert.equal(tracker.result.status,'PASS');assert.ok(tracker.result.evidence.ordinaryCloseTraces['narrow-keyboard-layout']);await assert.rejects(()=>tracker.startSession({scenario:'narrow-keyboard-layout'}));assert.equal(starts,1);
});

test('media readback uses the native monotonic bracket and rejects an out-of-bracket receipt',async()=>{
  const factory=bad=>async()=>{const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'reduce-during-entrance',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});return {sessionId:'s',appSha256:sha,port:1,bind:async()=>binding(),bindTimed:async()=>binding(),setMedia:async()=>({source:'gtk-xsettings',appliedMonotonicMs:performance.now()+(bad?10000:0)}),close:async()=>({rootExited:true,ownedProcessesZero:true})}};
  const good=await createDriver({openOwner:factory(false)})({scenario:'reduce-during-entrance'});await good.bind();const r=await good.setMediaBound('prefers-reduced-motion','reduce',{guard:'timed'});assert.ok(r.bindingBefore.monotonicMs<=r.value.appliedMonotonicMs&&r.value.appliedMonotonicMs<=r.bindingAfter.monotonicMs);await good.bind();assert.equal((await good.close()).timedEvidence,'VALID');
  const bad=await createDriver({openOwner:factory(true)})({scenario:'reduce-during-entrance'});await bad.bind();await assert.rejects(()=>bad.setMediaBound('prefers-reduced-motion','reduce',{guard:'timed'}),e=>e.code==='MEDIA_RECEIPT_INVALID');await assert.rejects(()=>bad.bind(),e=>e.code==='TIMED_EVIDENCE_INVALID');assert.equal((await bad.close()).timedEvidence,'INVALID');
});

test('layout wheel is exact, viewport-bounded and guarded',async()=>{
  let actions=0,unsupported=false;const server=http.createServer((req,res)=>{req.resume();req.once('end',()=>{if(req.url.endsWith('/actions'))actions++;res.writeHead(unsupported&&req.url.endsWith('/actions')?500:200,{'content-type':'application/json'});res.end(JSON.stringify({value:req.url.endsWith('/execute/sync')?{width:600,height:480}:unsupported?{error:'unsupported operation'}:null}))})});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
    const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'minimum-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});
    const owner={sessionId:'s',appSha256:sha,port:server.address().port,bind:async()=>binding(),close:async()=>({rootExited:true,ownedProcessesZero:true})};
    const session=await createDriver({openOwner:async()=>owner})({scenario:'minimum-keyboard-layout'});await session.bind();
    const wheel=(x,deltaY)=>[{type:'wheel',id:'desktop-wheel',actions:[{type:'scroll',origin:'viewport',x,y:10,deltaX:0,deltaY,duration:0}]}];
    const r=await session.input(wheel(10,240));assert.ok(r.bindingBefore.monotonicMs<=r.bindingAfter.monotonicMs);assert.equal(actions,1);
    await assert.rejects(()=>session.input(wheel(600,240)));await assert.rejects(()=>session.input(wheel(10,481)));await assert.rejects(()=>session.input(wheel(10,240),{guard:'timed'}));assert.equal(actions,1);
    unsupported=true;await assert.rejects(()=>session.input(wheel(10,240)),e=>e.code==='UNSUPPORTED_OPERATION'&&e.guardStage==='REQUEST'&&!!e.bindingBefore&&!!e.bindingAfter);assert.equal(actions,2);await session.close();
  }finally{await new Promise(resolve=>server.close(resolve))}
});

test('create-review permits only bounded Tab input and one subsequent capture',async()=>{
  let actions=0,rejectNext=false;const server=http.createServer((request,response)=>{request.resume();request.on('end',()=>{if(request.url.endsWith('/actions')){actions++;if(rejectNext){rejectNext=false;response.writeHead(500,{'content-type':'application/json'});response.end(JSON.stringify({value:{error:'unknown error'}}));return}}response.writeHead(200,{'content-type':'application/json'});response.end(JSON.stringify({value:request.url.endsWith('/execute/sync')?{width:300,height:240,dpr:2}:null}))})});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
    let t=0;const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t});
    const png=Buffer.alloc(24);Buffer.from('89504e470d0a1a0a','hex').copy(png);png.writeUInt32BE(600,16);png.writeUInt32BE(480,20);
    const owner={sessionId:'s',appSha256:sha,port:server.address().port,bind:async()=>binding(),capturePhysical:async()=>({png,geometry:{width:600,height:480},compositor:'owned-client-composited'}),close:async()=>({rootExited:true,ownedProcessesZero:true})};
    const factory=createDriver({inputPolicy:'create-review',openOwner:async()=>owner});await assert.rejects(()=>factory({scenario:'create-during-entrance'}),e=>e.code==='SCENARIO_INVALID');
    const session=await factory({scenario:'narrow-keyboard-layout'});await session.bind();await assert.rejects(()=>session.capture(),e=>e.code==='INPUT_POLICY_INVALID');
    const tab=[{type:'key',id:'desktop-keyboard',actions:[{type:'keyDown',value:'\uE004'},{type:'keyUp',value:'\uE004'}]}];
    await assert.rejects(()=>session.input([{type:'key',id:'desktop-keyboard',actions:[{type:'keyDown',value:'\uE007'},{type:'keyUp',value:'\uE007'}]}]),e=>e.code==='INPUT_POLICY_INVALID');
    await assert.rejects(()=>session.input([{type:'wheel',id:'desktop-wheel',actions:[]}]),e=>e.code==='INPUT_POLICY_INVALID');
    await session.input(tab);assert.equal(actions,1);await session.capture();await assert.rejects(()=>session.input(tab),e=>e.code==='INPUT_POLICY_INVALID');await assert.rejects(()=>session.capture(),e=>e.code==='INPUT_POLICY_INVALID');await session.close();
    const failed=await factory({scenario:'narrow-keyboard-layout'});await failed.bind();await failed.input(tab);rejectNext=true;await assert.rejects(()=>failed.input(tab));await assert.rejects(()=>failed.capture(),e=>e.code==='INPUT_POLICY_INVALID');await failed.close();
    const capped=await factory({scenario:'narrow-keyboard-layout'});await capped.bind();for(let i=0;i<6;i++)await capped.input(tab);await assert.rejects(()=>capped.input(tab),e=>e.code==='INPUT_POLICY_INVALID');assert.equal(actions,9);await capped.close();
  }finally{await new Promise(resolve=>server.close(resolve))}
});

test('paired focus diagnostics require one target, one document and ordered distinct frames',()=>{
  const b=t=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'minimum-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:t});
  const geometry={viewportWidth:600,viewportHeight:480,maskWidth:128,maskHeight:128};
  const frames=[{bindingBefore:b(1),bindingAfter:b(2),bracket:{before:10,after:20,timeOrigin:100},geometry,parentSha256:'b'.repeat(64),sha256:'c'.repeat(64)},{bindingBefore:b(3),bindingAfter:b(4),bracket:{before:21,after:30,timeOrigin:100},geometry:{...geometry},parentSha256:'d'.repeat(64),sha256:'e'.repeat(64)}];
  validatePairedFocusBindings(frames,sha,'minimum-keyboard-layout');
  const same=structuredClone(frames);same[1].sha256=same[0].sha256;assert.throws(()=>validatePairedFocusBindings(same,sha,'minimum-keyboard-layout'));validatePairedFocusBindings(same,sha,'minimum-keyboard-layout',{allowSameSchematic:true});
  for(const mutate of [f=>{f[1].bindingBefore.targetId='other'},f=>{f[1].bracket.timeOrigin=101},f=>{f[1].bracket.before=20},f=>{f[1].geometry.viewportWidth=599},f=>{f[1].parentSha256=f[0].parentSha256}]){const bad=structuredClone(frames);mutate(bad);assert.throws(()=>validatePairedFocusBindings(bad,sha,'minimum-keyboard-layout'))}
});

test('narrow diagnostic is tied to a qualified role, phase and private target',()=>{
  const b=t=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:t});
  const frame={role:'CREATE',phase:'AS_TABBED',bindingBefore:b(1),bindingAfter:b(2)},result={scenario:'narrow-keyboard-layout',evidence:{checkpoints:{focusObservations:{create:{asTabbed:{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'VISIBLE'}}}}}};
  validateNarrowFocusFrame(frame,result,sha);
  const bad=structuredClone(frame);bad.bindingAfter.targetId='other';assert.throws(()=>validateNarrowFocusFrame(bad,result,sha));
  const unqualified=structuredClone(result);unqualified.evidence.checkpoints.focusObservations.create.asTabbed.paint='UNAVAILABLE';assert.throws(()=>validateNarrowFocusFrame(frame,unqualified,sha));
  assert.throws(()=>validateNarrowFocusFrame({...frame,phase:'AFTER_SCROLL'},result,sha));
});

test('prelaunch sampler requires empty baseline and drains only its in-flight attempt',async()=>{
  let calls=0;const unavailable=await armStartupSampler({baseline:async()=>false,sample:async()=>{calls++;return {}}});assert.equal(await unavailable.stop(),null);assert.equal(calls,0);
  let release,entered;const enteredPromise=new Promise(r=>{entered=r});const pending=new Promise(r=>{release=r});
  const sampler=await armStartupSampler({baseline:async()=>true,sample:async()=>{calls++;entered();return pending}});await enteredPromise;const stopped=sampler.stop();release({value:'synthetic'});assert.deepEqual(await stopped,{value:'synthetic'});assert.equal(calls,1);
  let stopNull,enteredNull;const enterNull=new Promise(r=>{enteredNull=r}),pendingNull=new Promise(r=>{stopNull=r});
  const noSample=await armStartupSampler({baseline:async()=>true,sample:async()=>{calls++;enteredNull();return pendingNull}});await enterNull;const drained=noSample.stop();stopNull(null);assert.equal(await drained,null);assert.equal(calls,2);
});

test('motion sampler requires empty baseline, bounded polling and drains an in-flight candidate',async()=>{
  let calls=0;const unavailable=await armMotionStartupSampler({baseline:async()=>false,sample:async()=>{calls++;return {}}});assert.deepEqual(await unavailable.stop(),{armedBeforeLaunch:false,attempts:0,candidates:[]});assert.equal(calls,0);
  let clock=0;const sampled=await armMotionStartupSampler({baseline:async()=>true,clock:()=>clock,pause:async ms=>{clock+=ms},sample:async()=>{calls++;return calls<=3?{classification:'ELIGIBLE',candidate:{number:calls}}:null}});
  const result=await sampled.stop();assert.equal(result.armedBeforeLaunch,true);assert.equal(result.candidates.length,3);assert.equal(result.attempts,3);
  let entered,release;const ready=new Promise(r=>{entered=r}),pending=new Promise(r=>{release=r});
  const draining=await armMotionStartupSampler({baseline:async()=>true,sample:async()=>{entered();return pending}});await ready;const stopped=draining.stop({graceMs:0});release({classification:'ELIGIBLE',candidate:{number:4}});assert.equal((await stopped).candidates.length,1);
});

test('prelaunch sample must retrospectively match exact app, XID and bounded request time',()=>{
  const sample={pid:12,start:'123',inode:'456',windowId:'789',sampleStarted:110,sampleEnded:330,sampleCount:1},scope={appPid:12,appStart:'123',inode:'456',windowId:'789',requestAt:100,returnedAt:230};
  assert.equal(matchesStartupSample(sample,scope),true);
  for(const bad of [{...scope,appPid:13},{...scope,appStart:'124'},{...scope,inode:'457'},{...scope,windowId:'790'},{...scope,requestAt:111},{...scope,returnedAt:99}])assert.equal(matchesStartupSample(sample,bad),false);
  assert.equal(matchesStartupSample({...sample,sampleEnded:30101},scope),false);
});

test('startup matching keeps only individually verified candidates in capture order',()=>{
  const counts={APP_UNAVAILABLE:1,WINDOW_UNAVAILABLE:0,VISIBILITY_UNAVAILABLE:0,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:3,POST_IDENTITY_MISMATCH:0,POST_GEOMETRY_MISMATCH:0};
  const match={appPid:12,appStart:'123',inode:'456',windowId:'789',requestAt:100,returnedAt:230};
  const sample=(pid,x,at)=>({pid,start:'123',inode:'456',windowId:'789',sampleStarted:at,sampleEnded:at+10,sampleCount:1,physical:{geometry:{x}}});
  const batch={armedBeforeLaunch:true,attempts:4,counts,candidates:[sample(99,0,110),sample(12,1,130),sample(12,2,150)]};
  const identity=filterMotionStartupCandidates(batch,s=>matchesStartupSample(s,match),'POST_IDENTITY_MISMATCH');
  const geometry=filterMotionStartupCandidates(identity,s=>s.physical.geometry.x===2,'POST_GEOMETRY_MISMATCH');
  assert.deepEqual(geometry.candidates,[batch.candidates[2]]);assert.equal(geometry.counts.POST_IDENTITY_MISMATCH,1);assert.equal(geometry.counts.POST_GEOMETRY_MISMATCH,1);assert.equal(geometry.counts.ELIGIBLE,1);
  assert.equal(Object.values(geometry.counts).reduce((a,b)=>a+b,0),geometry.attempts);assert.equal(batch.candidates.length,3);assert.equal(batch.counts.ELIGIBLE,3);
  assert.throws(()=>filterMotionStartupCandidates(batch,()=>true,'UNAVAILABLE'),e=>e.code==='STARTUP_SAMPLE_UNAVAILABLE');
});

test('motion startup candidates carry private retrieval bindings and bounded native capture intervals',async()=>{
  const server=http.createServer((request,response)=>{request.resume();request.on('end',()=>{response.writeHead(200,{'content-type':'application/json'});response.end(JSON.stringify({value:{width:1280,height:800,dpr:1}}))})});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
    let t=0;const b=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'reduced-startup',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t});
    const png=Buffer.alloc(24);Buffer.from('89504e470d0a1a0a','hex').copy(png);png.writeUInt32BE(1280,16);png.writeUInt32BE(800,20);
    const owner={sessionId:'s',appSha256:sha,port:server.address().port,bind:async()=>b(),startupPaintCandidates:async()=>({armedBeforeLaunch:true,attempts:5,counts:{APP_UNAVAILABLE:2,WINDOW_UNAVAILABLE:1,VISIBILITY_UNAVAILABLE:1,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:1,POST_IDENTITY_MISMATCH:0,POST_GEOMETRY_MISMATCH:0},candidates:[{png,geometry:{width:1280,height:800},compositor:'owned-client-composited',elapsedStartMs:50,elapsedEndMs:100,samplePhase:'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'}]}),close:async()=>({rootExited:true,ownedProcessesZero:true})};
    const session=await createDriver({openOwner:async()=>owner})({scenario:'reduced-startup'});await session.bind();const result=await session.startupPaintCandidates();
    assert.equal(result.coverage.attempts,5);assert.equal(result.candidates[0].elapsedStartMs,50);assert.equal(result.candidates[0].geometry.pixelWidth,1280);assert.ok(result.bindingBefore.monotonicMs<result.bindingAfter.monotonicMs);await session.close();
  }finally{await new Promise(resolve=>server.close(resolve))}
});

test('unavailable startup sample preserves good bindings but not a failed owner guard',async()=>{
  const factory=bad=>async()=>{let count=0;const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'reduced-startup',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});return {sessionId:'s',appSha256:sha,port:1,bind:async()=>{if(bad&&++count===3)throw new CapabilityUnavailable(bad==='same-code'?'STARTUP_SAMPLE_UNAVAILABLE':'BINDING_UNAVAILABLE');return binding()},startupPaintSample:async()=>{throw new CapabilityUnavailable('STARTUP_SAMPLE_UNAVAILABLE')},close:async()=>({rootExited:true,ownedProcessesZero:true})}};
  const good=await createDriver({openOwner:factory(false)})({scenario:'reduced-startup'});await good.bind();await assert.rejects(()=>good.startupPaintSample(),e=>e.code==='STARTUP_SAMPLE_UNAVAILABLE'&&e.guardStage==='REQUEST'&&!!e.bindingBefore&&!!e.bindingAfter);await good.bind();await good.close();
  const bad=await createDriver({openOwner:factory(true)})({scenario:'reduced-startup'});await bad.bind();await assert.rejects(()=>bad.startupPaintSample(),e=>e.code==='BINDING_UNAVAILABLE'&&e.guardStage==='AFTER_BIND'&&!e.bindingBefore&&!e.bindingAfter);await bad.close();
  const same=await createDriver({openOwner:factory('same-code')})({scenario:'reduced-startup'});await same.bind();await assert.rejects(()=>same.startupPaintSample(),e=>e.code==='STARTUP_SAMPLE_GUARD_FAILED'&&e.guardStage==='AFTER_BIND');await same.close();
});

test('public startup and restoration checkpoints require bounded typed evidence',async()=>{
  const rows=[],record=createRecorder({artifactSha256:sha,emit:text=>rows.push(JSON.parse(text))});
  const sample={source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,sampleCount:1,samplePhase:'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND',elapsedFromSessionRequestMs:400,staticPainted:true};
  await record({scenario:'reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupVisibleSample:sample}}});
  assert.deepEqual(rows[0].evidence.checkpoints.startupVisibleSample,sample);
  const restore={source:'gtk-xsettings',elapsedMs:500,preference:'NO_PREFERENCE',motion:'STATIC_NO_RESTART'};
  await record({scenario:'reduce-during-entrance',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{restoreObservation:restore}}});assert.deepEqual(rows[1].evidence.checkpoints.restoreObservation,restore);
  const invalid=createRecorder({artifactSha256:sha,emit:()=>{throw Error('must not emit')}});
  await assert.rejects(()=>invalid({scenario:'reduce-during-entrance',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{restoreObservation:{...restore,elapsedMs:1501}}}}),/CHECKPOINT_INVALID/);
});

test('startup coverage retains bounded unknowns but selected sample requires custody',async()=>{
  const rows=[],record=createRecorder({artifactSha256:sha,emit:text=>rows.push(JSON.parse(text))});
  const coverage={source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,attempts:3,counts:{APP_UNAVAILABLE:1,WINDOW_UNAVAILABLE:0,VISIBILITY_UNAVAILABLE:0,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:1,POST_IDENTITY_MISMATCH:1,POST_GEOMETRY_MISMATCH:0},earlier:['UNKNOWN']};
  await record({scenario:'reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupLogoCoverage:coverage}}});assert.deepEqual(rows[0].evidence.checkpoints.startupLogoCoverage,coverage);
  const selected={...coverage,earlier:[],selected:{selectedIndex:0,elapsedStartMs:50,elapsedEndMs:100,samplePhase:'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'}};
  const emitted=[],next=createRecorder({artifactSha256:sha,emit:line=>emitted.push(JSON.parse(line))});
  await next({scenario:'reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupLogoCoverage:selected}}});assert.equal(emitted[0].evidence.checkpoints.startupLogoCoverage.selected,undefined);
  const invalid=createRecorder({artifactSha256:sha,emit:()=>{throw Error('must not emit')}});
  await assert.rejects(()=>invalid({scenario:'reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupLogoCoverage:{...coverage,attempts:4}}}}),/CHECKPOINT_INVALID/);
});

test('logo review validates role, same target, native ordering and same geometry',()=>{
  const crc=bytes=>{let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1))}return (c^0xffffffff)>>>0};
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc(b.subarray(4,8+data.length)),8+data.length);return b};
  const h=Buffer.alloc(13);h.writeUInt32BE(128);h.writeUInt32BE(128,4);h[8]=8;h[9]=2;const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(Buffer.alloc(128*(128*3+1)))),chunk('IEND',Buffer.alloc(0))]);
  const digest=createHash('sha256').update(png).digest('hex'),b=n=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'reduce-during-entrance',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:n});
  const geometry={viewportWidth:1280,viewportHeight:800,cropWidth:128,cropHeight:128,dpr:1},frame=(role,a,z)=>({role,png,sha256:digest,parentSha256:'c'.repeat(64),bindingBefore:b(a),bindingAfter:b(z),geometry:{...geometry},bracket:{before:a,after:z,timeOrigin:1}});
  const result={scenario:'reduce-during-entrance',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{effectiveReducedMotion:{animatedElementAbsent:true},staticPaint:true}}};
  const review={frames:[frame('MOTION_BEFORE_1',10,20),frame('STATIC_AFTER_REDUCE',40,50)],transition:{bindingBefore:b(25),bindingAfter:b(35),appliedMonotonicMs:30}};
  assert.equal(validateLogoReview(result,review,sha).length,2);
  const wrong={...review,frames:[review.frames[0],{...review.frames[1],geometry:{...geometry,dpr:2}}]};assert.throws(()=>validateLogoReview(result,wrong,sha));
  const reordered={...review,frames:[{...review.frames[0],bindingAfter:b(31)},review.frames[1]]};assert.throws(()=>validateLogoReview(result,reordered,sha));
  const foreign={...review,frames:[{...review.frames[0],bindingAfter:{...b(20),targetId:'other'}},review.frames[1]]};assert.throws(()=>validateLogoReview(result,foreign,sha));
  const sb=n=>({...b(n),profileId:'reduced-startup'}),counts={APP_UNAVAILABLE:1,WINDOW_UNAVAILABLE:0,VISIBILITY_UNAVAILABLE:0,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:1,POST_IDENTITY_MISMATCH:0,POST_GEOMETRY_MISMATCH:0},sample={elapsedStartMs:50,elapsedEndMs:100,samplePhase:'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'};
  const coverage={source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,attempts:2,counts,earlier:[],selected:{selectedIndex:0,...sample}},startupResult={scenario:'reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupLogoCoverage:coverage}}};
  const startup={frames:[{role:'PRESET_VISIBLE_SAMPLE',png,sha256:digest,parentSha256:'c'.repeat(64),bindingBefore:sb(10),bindingAfter:sb(20),geometry,sample}],startup:{source:coverage.source,armedBeforeLaunch:true,attempts:2,counts,selectedIndex:0,earlier:[],lateStatic:{bindingBefore:sb(30),bindingAfter:sb(40),parentSha256:'d'.repeat(64),cropSha256:digest}}};
  assert.equal(validateLogoReview(startupResult,startup,sha).length,1);const invalid={...startup,startup:{...startup.startup,lateStatic:{...startup.startup.lateStatic,cropSha256:'f'.repeat(64)}}};assert.throws(()=>validateLogoReview(startupResult,invalid,sha));
});

test('create-review crop requires exact bound viewport, ordered Tab and clipped-edge metadata',()=>{
  const crc=bytes=>{let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1))}return (c^0xffffffff)>>>0};
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc(b.subarray(4,8+data.length)),8+data.length);return b};
  const h=Buffer.alloc(13);h.writeUInt32BE(512);h.writeUInt32BE(200,4);h[8]=8;h[9]=2;const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(Buffer.alloc(200*(512*3+1)))),chunk('IEND',Buffer.alloc(0))]);
  const b=n=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:n});
  const result={scenario:'narrow-keyboard-layout',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{createKeyboardFocus:true,createKeyboardScroll:true,effectiveViewport:{width:300,height:240},textScale:{nativeClient:{width:600,height:480},after:{width:300,height:240,dpr:2},qualification:'NARROWER_CSS'}}}};
  const frame={role:'CREATE_AS_TABBED',png,sha256:createHash('sha256').update(png).digest('hex'),parentSha256:'c'.repeat(64),bindingBefore:b(10),bindingAfter:b(20),geometry:{viewportWidth:300,viewportHeight:240,dpr:2,cropWidth:512,cropHeight:200,clippedEdges:['TOP','LEFT']},bracket:{tabAt:1,before:2,after:3,timeOrigin:4},naturalScroll:true};
  const metadata=validateCreateReview(result,frame,sha);assert.deepEqual(metadata.geometry.clippedEdges,['TOP','LEFT']);assert.equal(metadata.timing.tabAtMs,1);
  for(const bad of [{...frame,bracket:{...frame.bracket,tabAt:4}},{...frame,geometry:{...frame.geometry,clippedEdges:['LEFT','TOP']}},{...frame,geometry:{...frame.geometry,cropWidth:513}},{...frame,bindingAfter:{...b(20),targetId:'foreign'}},{...frame,naturalScroll:false},{...frame,naturalScroll:'unknown'}])assert.throws(()=>validateCreateReview(result,bad,sha));
  assert.throws(()=>validateCreateReview({...result,status:'pass'},frame,sha));
});

test('Create PNG rejects trailing or concatenated zlib streams and invalid IDAT membership',()=>{
  const crc=bytes=>{let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1))}return (c^0xffffffff)>>>0};
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc(b.subarray(4,8+data.length)),8+data.length);return b};
  const h=Buffer.alloc(13);h.writeUInt32BE(1);h.writeUInt32BE(1,4);h[8]=8;h[9]=2;const compressed=deflateSync(Buffer.alloc(4)),png=parts=>Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),...parts.map(part=>chunk('IDAT',part)),chunk('IEND',Buffer.alloc(0))]);
  validateCreatePng(png([compressed]),1,1);
  for(const parts of [[Buffer.concat([compressed,Buffer.from('trailing')])],[Buffer.concat([compressed,compressed])],[Buffer.alloc(0),compressed],Array.from({length:65},()=>compressed)])assert.throws(()=>validateCreatePng(png(parts),1,1));
});

test('actual Create crop producer satisfies the common private frame contract',()=>{
  const crc=bytes=>{let c=0xffffffff;for(const x of bytes){c^=x;for(let i=0;i<8;i++)c=(c>>>1)^(0xedb88320&-(c&1))}return (c^0xffffffff)>>>0};
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc(b.subarray(4,8+data.length)),8+data.length);return b};
  const width=600,height=480,row=width*3+1,raw=Buffer.alloc(row*height),rect={x:30,y:220,width:130,height:40};
  for(let y=0;y<height;y++)for(let x=0;x<width;x++){const inner=x>=60&&x<320&&y>=440,outer=x>=48&&x<332&&y>=428,gap=x>=54&&x<326&&y>=434,color=inner?[150,61,34]:outer&&!gap?[21,78,117]:[246,240,234],i=y*row+1+x*3;raw[i]=color[0];raw[i+1]=color[1];raw[i+2]=color[2]}
  const h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=2;const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
  const b=n=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:n});
  const before={safe:true,mutationEpoch:0,origin:'null',documentUrl:'tauri://localhost/index.html',timeOrigin:5000,now:200,width:300,height:240,dpr:2,scrollY:10,route:'today',targetId:1,activeId:1,focusVisible:true,rect,outlineStyle:'solid',outlineWidth:3,outlineOffset:3,outlineColor:[21,78,117],fill:[150,61,34],canvas:[246,240,234]};
  const frame=createEdgeCrop({shot:{png,surfaceKind:'owned-client-composited',bindingBefore:b(10),bindingAfter:b(20)},before,after:{...before,now:210},tabAt:190,naturalScroll:true});
  const result={scenario:'narrow-keyboard-layout',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{createKeyboardFocus:true,createKeyboardScroll:true,effectiveViewport:{width:300,height:240},textScale:{nativeClient:{width:600,height:480},after:{width:300,height:240,dpr:2},qualification:'NARROWER_CSS'}}}};
  assert.equal(validateCreateReview(result,frame,sha).role,'CREATE_AS_TABBED');assert.deepEqual(frame.geometry.clippedEdges,['BOTTOM']);
});

test('create-observe accepts only bounded Tab and forbids physical capture',async()=>{
  let actions=0,captures=0,t=0;const server=http.createServer((request,response)=>{request.resume();request.on('end',()=>{if(request.url.endsWith('/actions'))actions++;response.writeHead(200,{'content-type':'application/json'});response.end(JSON.stringify({value:null}))})});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
    const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'narrow-keyboard-layout',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t});
    const owner={sessionId:'s',appSha256:sha,port:server.address().port,bind:async()=>binding(),capturePhysical:async()=>{captures++;throw Error('capture forbidden')},close:async()=>({rootExited:true,ownedProcessesZero:true})};
    const factory=createDriver({inputPolicy:'create-observe',openOwner:async()=>owner});await assert.rejects(()=>factory({scenario:'create-during-entrance'}),e=>e.code==='SCENARIO_INVALID');
    const session=await factory({scenario:'narrow-keyboard-layout'});await session.bind();await assert.rejects(()=>session.capture(),e=>e.code==='INPUT_POLICY_INVALID');
    const tab=[{type:'key',id:'desktop-keyboard',actions:[{type:'keyDown',value:'\uE004'},{type:'keyUp',value:'\uE004'}]}];
    await session.input(tab);await assert.rejects(()=>session.capture(),e=>e.code==='INPUT_POLICY_INVALID');
    await assert.rejects(()=>session.input([{type:'key',id:'desktop-keyboard',actions:[{type:'keyDown',value:'\uE007'},{type:'keyUp',value:'\uE007'}]}]),e=>e.code==='INPUT_POLICY_INVALID');
    assert.equal(actions,1);assert.equal(captures,0);await session.close();
  }finally{await new Promise(resolve=>server.close(resolve))}
});

test('isolated routine observation publishes its selected scope mode',async()=>{
  const {readFile}=await import('node:fs/promises'),{runInNewContext}=await import('node:vm');
  const source=await readFile(new URL('./isolated.mjs',import.meta.url),'utf8');
  const declaration=source.match(/^const result=\{schema:.*$/m)?.[0];assert.ok(declaration);
  const sandbox={offline:false,remainder:false,narrowFocus:false,motion:false,createReview:false,createObserve:true,process:{env:{KAREERO_DESKTOP_SCENARIO:'ordinary-create-observe'}}};
  const value=runInNewContext(`${declaration}\nresult`,sandbox);assert.equal(value.mode,'ordinary-create-observe');assert.equal(value.outcome,'INCOMPLETE');
});
