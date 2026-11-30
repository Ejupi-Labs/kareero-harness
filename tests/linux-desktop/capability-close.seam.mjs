import test from 'node:test';
import assert from 'node:assert/strict';
import {CapabilityUnavailable} from './binding.mjs';
import {runCases,createOrdinaryCapability,ordinaryLifecycleReason} from './cases.mjs';
import {settleOwnedDriver,armStartupSampler,matchesStartupSample} from './owner.mjs';
import {createDriver} from './driver.mjs';
import http from 'node:http';
import {validatePairedFocusBindings,validateNarrowFocusFrame,createRecorder} from './recorder.mjs';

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
  process.env.KAR13_WORK=process.cwd();let editor=false;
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
  const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-early',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t});
  const tracker=createOrdinaryCapability(async()=>{starts++;return {bind:async()=>binding(),close:async()=>receipt}},sha);
  const session=await tracker.startSession({scenario:'a6-early'});await session.bind();assert.equal(tracker.result.evidence.capabilityStartup,'VERIFIED');await session.close();
  assert.equal(starts,1);assert.equal(tracker.result.status,'PASS');assert.equal(tracker.result.evidence.capability.liveBinding,true);assert.equal(tracker.result.evidence.ordinaryCloseTraces['a6-early'].normalClose,'PROVED');
  const wrong=createOrdinaryCapability(async()=>({bind:async()=>binding(),close:async()=>receipt}),'b'.repeat(64));const invalid=await wrong.startSession({scenario:'a6-early'});await assert.rejects(()=>invalid.bind());assert.equal(wrong.result.status,'BLOCKED');
});

test('verified early binding survives failed normal close without capability pass',async()=>{
  let failed;try{await settleOwnedDriver(ops({closeApp:async d=>{d.identity='VERIFIED';d.stage='APP_WAIT';d.gesture='RETURNED';throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN')},observeApp:async()=> 'RUNNING',recoverApp:async()=> 'SIGNALED_EXITED'}))}catch(e){failed=e}
  const binding={sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-early',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:1};
  const tracker=createOrdinaryCapability(async()=>({bind:async()=>binding,close:async()=>{throw failed}}),sha);const session=await tracker.startSession({scenario:'a6-early'});await session.bind();await assert.rejects(()=>session.close());
  assert.equal(tracker.result.status,'BLOCKED');assert.equal(tracker.result.evidence.capabilityStartup,'VERIFIED');assert.equal(tracker.result.evidence.ordinaryCloseTraces['a6-early'].normalClose,'UNKNOWN');assert.equal(tracker.result.scopeUnknown,false);
});

test('a missing ordinary close trace withholds scope handback',async()=>{
  const binding={sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-early',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:1};
  const tracker=createOrdinaryCapability(async()=>({bind:async()=>binding,close:async()=>({rootExited:true,ownedProcessesZero:true})}),sha);const session=await tracker.startSession({scenario:'a6-early'});await session.bind();
  await assert.rejects(()=>session.close(),e=>e.code==='ORDINARY_CLOSE_RECEIPT_UNAVAILABLE');assert.equal(tracker.result.status,'BLOCKED');assert.equal(tracker.result.scopeUnknown,true);
});

test('remainder starts only its four ordered scenarios and binds capability to in-flight',async()=>{
  const receipt=await settleOwnedDriver(ops());let t=0;const starts=[];
  const tracker=createOrdinaryCapability(async({scenario})=>{starts.push(scenario);return {bind:async()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:scenario,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t}),close:async()=>receipt}},sha,'a6-inflight');
  for(const scenario of ['a6-inflight','a6-reduced-startup','a6-600x480','a6-narrow']){const s=await tracker.startSession({scenario});if(scenario==='a6-inflight')await s.bind();await s.close()}
  assert.deepEqual(starts,['a6-inflight','a6-reduced-startup','a6-600x480','a6-narrow']);assert.equal(tracker.result.status,'PASS');assert.equal(tracker.result.evidence.ordinaryCloseTraces['a6-inflight'].normalClose,'PROVED');assert.equal(tracker.result.evidence.ordinaryCloseTraces['a6-early'],undefined);
  const bad=createOrdinaryCapability(async()=>{throw Error('must not launch')},sha,'a6-inflight');await assert.rejects(()=>bad.startSession({scenario:'a6-early'}),e=>e.code==='A6_SELECTION_INVALID');await assert.rejects(()=>bad.startSession({scenario:'a6-inflight'}),e=>e.code==='A6_SELECTION_INVALID');
});

test('narrow-focus rejects wrong scenario before spawn and binds capability to narrow',async()=>{
  const receipt=await settleOwnedDriver(ops());let starts=0,t=0;
  const start=async({scenario})=>{starts++;return {bind:async()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:scenario,origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:++t}),close:async()=>receipt}};
  const wrong=createOrdinaryCapability(start,sha,'a6-narrow');await assert.rejects(()=>wrong.startSession({scenario:'a6-early'}),e=>e.code==='A6_SELECTION_INVALID'&&e.ownedLaunchState==='not-launched');assert.equal(starts,0);await assert.rejects(()=>wrong.startSession({scenario:'a6-narrow'}));assert.equal(starts,0);
  const tracker=createOrdinaryCapability(start,sha,'a6-narrow'),session=await tracker.startSession({scenario:'a6-narrow'});await session.bind();await session.close();assert.equal(starts,1);assert.equal(tracker.result.status,'PASS');assert.ok(tracker.result.evidence.ordinaryCloseTraces['a6-narrow']);await assert.rejects(()=>tracker.startSession({scenario:'a6-narrow'}));assert.equal(starts,1);
});

test('media readback uses the native monotonic bracket and rejects an out-of-bracket receipt',async()=>{
  const factory=bad=>async()=>{const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-inflight',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});return {sessionId:'s',appSha256:sha,port:1,bind:async()=>binding(),bindTimed:async()=>binding(),setMedia:async()=>({source:'gtk-xsettings',appliedMonotonicMs:performance.now()+(bad?10000:0)}),close:async()=>({rootExited:true,ownedProcessesZero:true})}};
  const good=await createDriver({openOwner:factory(false)})({scenario:'a6-inflight'});await good.bind();const r=await good.setMediaBound('prefers-reduced-motion','reduce',{guard:'timed'});assert.ok(r.bindingBefore.monotonicMs<=r.value.appliedMonotonicMs&&r.value.appliedMonotonicMs<=r.bindingAfter.monotonicMs);await good.bind();assert.equal((await good.close()).timedEvidence,'VALID');
  const bad=await createDriver({openOwner:factory(true)})({scenario:'a6-inflight'});await bad.bind();await assert.rejects(()=>bad.setMediaBound('prefers-reduced-motion','reduce',{guard:'timed'}),e=>e.code==='MEDIA_RECEIPT_INVALID');await assert.rejects(()=>bad.bind(),e=>e.code==='TIMED_EVIDENCE_INVALID');assert.equal((await bad.close()).timedEvidence,'INVALID');
});

test('layout wheel is exact, viewport-bounded and guarded',async()=>{
  let actions=0,unsupported=false;const server=http.createServer((req,res)=>{req.resume();req.once('end',()=>{if(req.url.endsWith('/actions'))actions++;res.writeHead(unsupported&&req.url.endsWith('/actions')?500:200,{'content-type':'application/json'});res.end(JSON.stringify({value:req.url.endsWith('/execute/sync')?{width:600,height:480}:unsupported?{error:'unsupported operation'}:null}))})});
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  try{
    const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-600x480',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});
    const owner={sessionId:'s',appSha256:sha,port:server.address().port,bind:async()=>binding(),close:async()=>({rootExited:true,ownedProcessesZero:true})};
    const session=await createDriver({openOwner:async()=>owner})({scenario:'a6-600x480'});await session.bind();
    const wheel=(x,deltaY)=>[{type:'wheel',id:'a6-scroll',actions:[{type:'scroll',origin:'viewport',x,y:10,deltaX:0,deltaY,duration:0}]}];
    const r=await session.input(wheel(10,240));assert.ok(r.bindingBefore.monotonicMs<=r.bindingAfter.monotonicMs);assert.equal(actions,1);
    await assert.rejects(()=>session.input(wheel(600,240)));await assert.rejects(()=>session.input(wheel(10,481)));await assert.rejects(()=>session.input(wheel(10,240),{guard:'timed'}));assert.equal(actions,1);
    unsupported=true;await assert.rejects(()=>session.input(wheel(10,240)),e=>e.code==='UNSUPPORTED_OPERATION'&&e.guardStage==='REQUEST'&&!!e.bindingBefore&&!!e.bindingAfter);assert.equal(actions,2);await session.close();
  }finally{await new Promise(resolve=>server.close(resolve))}
});

test('paired focus diagnostics require one target, one document and ordered distinct frames',()=>{
  const b=t=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-600x480',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:t});
  const geometry={viewportWidth:600,viewportHeight:480,maskWidth:128,maskHeight:128};
  const frames=[{bindingBefore:b(1),bindingAfter:b(2),bracket:{before:10,after:20,timeOrigin:100},geometry,parentSha256:'b'.repeat(64),sha256:'c'.repeat(64)},{bindingBefore:b(3),bindingAfter:b(4),bracket:{before:21,after:30,timeOrigin:100},geometry:{...geometry},parentSha256:'d'.repeat(64),sha256:'e'.repeat(64)}];
  validatePairedFocusBindings(frames,sha,'a6-600x480');
  const same=structuredClone(frames);same[1].sha256=same[0].sha256;assert.throws(()=>validatePairedFocusBindings(same,sha,'a6-600x480'));validatePairedFocusBindings(same,sha,'a6-600x480',{allowSameSchematic:true});
  for(const mutate of [f=>{f[1].bindingBefore.targetId='other'},f=>{f[1].bracket.timeOrigin=101},f=>{f[1].bracket.before=20},f=>{f[1].geometry.viewportWidth=599},f=>{f[1].parentSha256=f[0].parentSha256}]){const bad=structuredClone(frames);mutate(bad);assert.throws(()=>validatePairedFocusBindings(bad,sha,'a6-600x480'))}
});

test('narrow diagnostic is tied to a qualified role, phase and private target',()=>{
  const b=t=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-narrow',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:t});
  const frame={role:'CREATE',phase:'AS_TABBED',bindingBefore:b(1),bindingAfter:b(2)},result={scenario:'a6-narrow',evidence:{checkpoints:{focusObservations:{create:{asTabbed:{geometry:'FULLY_VISIBLE',registration:'VERIFIED',paint:'VISIBLE'}}}}}};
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

test('prelaunch sample must retrospectively match exact app, XID and bounded request time',()=>{
  const sample={pid:12,start:'123',inode:'456',windowId:'789',sampleStarted:110,sampleEnded:330,sampleCount:1},scope={appPid:12,appStart:'123',inode:'456',windowId:'789',requestAt:100,returnedAt:230};
  assert.equal(matchesStartupSample(sample,scope),true);
  for(const bad of [{...scope,appPid:13},{...scope,appStart:'124'},{...scope,inode:'457'},{...scope,windowId:'790'},{...scope,requestAt:111},{...scope,returnedAt:99}])assert.equal(matchesStartupSample(sample,bad),false);
  assert.equal(matchesStartupSample({...sample,sampleEnded:30101},scope),false);
});

test('unavailable startup sample preserves good bindings but not a failed owner guard',async()=>{
  const factory=bad=>async()=>{let count=0;const binding=()=>({sessionId:'s',appSha256:sha,appPid:12,windowId:'123',displayId:':1',targetId:'t',profileId:'a6-reduced-startup',origin:'null',documentUrl:'tauri://localhost/index.html',foreground:true,monotonicMs:performance.now()});return {sessionId:'s',appSha256:sha,port:1,bind:async()=>{if(bad&&++count===3)throw new CapabilityUnavailable(bad==='same-code'?'STARTUP_SAMPLE_UNAVAILABLE':'BINDING_UNAVAILABLE');return binding()},startupPaintSample:async()=>{throw new CapabilityUnavailable('STARTUP_SAMPLE_UNAVAILABLE')},close:async()=>({rootExited:true,ownedProcessesZero:true})}};
  const good=await createDriver({openOwner:factory(false)})({scenario:'a6-reduced-startup'});await good.bind();await assert.rejects(()=>good.startupPaintSample(),e=>e.code==='STARTUP_SAMPLE_UNAVAILABLE'&&e.guardStage==='REQUEST'&&!!e.bindingBefore&&!!e.bindingAfter);await good.bind();await good.close();
  const bad=await createDriver({openOwner:factory(true)})({scenario:'a6-reduced-startup'});await bad.bind();await assert.rejects(()=>bad.startupPaintSample(),e=>e.code==='BINDING_UNAVAILABLE'&&e.guardStage==='AFTER_BIND'&&!e.bindingBefore&&!e.bindingAfter);await bad.close();
  const same=await createDriver({openOwner:factory('same-code')})({scenario:'a6-reduced-startup'});await same.bind();await assert.rejects(()=>same.startupPaintSample(),e=>e.code==='STARTUP_SAMPLE_GUARD_FAILED'&&e.guardStage==='AFTER_BIND');await same.close();
});

test('public startup and restoration checkpoints require bounded typed evidence',async()=>{
  const rows=[],record=createRecorder({artifactSha256:sha,emit:text=>rows.push(JSON.parse(text))});
  const sample={source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,sampleCount:1,samplePhase:'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND',elapsedFromSessionRequestMs:400,staticPainted:true};
  await record({scenario:'a6-reduced-startup',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{startupVisibleSample:sample}}});
  assert.deepEqual(rows[0].evidence.checkpoints.startupVisibleSample,sample);
  const restore={source:'gtk-xsettings',elapsedMs:500,preference:'NO_PREFERENCE',motion:'STATIC_NO_RESTART'};
  await record({scenario:'a6-inflight',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{restoreObservation:restore}}});assert.deepEqual(rows[1].evidence.checkpoints.restoreObservation,restore);
  const invalid=createRecorder({artifactSha256:sha,emit:()=>{throw Error('must not emit')}});
  await assert.rejects(()=>invalid({scenario:'a6-inflight',status:'blocked',cleanup:'closed',nativeBindingVerified:true,evidence:{checkpoints:{restoreObservation:{...restore,elapsedMs:1501}}}}),/CHECKPOINT_INVALID/);
});
