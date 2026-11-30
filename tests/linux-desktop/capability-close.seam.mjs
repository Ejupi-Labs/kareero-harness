import test from 'node:test';
import assert from 'node:assert/strict';
import {CapabilityUnavailable} from './binding.mjs';
import {runCases,createOrdinaryCapability,ordinaryLifecycleReason} from './cases.mjs';
import {settleOwnedDriver} from './owner.mjs';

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
