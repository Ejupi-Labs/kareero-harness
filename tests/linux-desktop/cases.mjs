import {spawn,execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {join} from 'node:path';
import {CapabilityUnavailable,fail,validateBinding} from './binding.mjs';
import {progress} from './progress.mjs';

const exec=promisify(execFile), sleep=ms=>new Promise(r=>setTimeout(r,ms));
const TAB='\uE004',ENTER='\uE007';
const stateScript=`return {route:document.querySelector('.app-shell')?.dataset.route,focus:document.activeElement?.dataset.focus,
 title:document.querySelector('#goal-title')?.value,aim:document.querySelector('#goal-aim')?.value,
 error:!!document.querySelector('#title-error'),feedback:document.querySelector('.feedback')?.textContent,
 saved:!!document.querySelector('.feedback-success'),recent:document.querySelector('.saved-goal h3')?.textContent,
 detailTitle:document.querySelector('.detail h1')?.textContent,detailAim:document.querySelector('.goal-aim')?.textContent};`;
async function state(s){return s.observeRenderer(stateScript)}
async function wait(s,predicate,code){for(let i=0;i<60;i++){const v=await state(s);if(predicate(v))return v;await sleep(100)}fail(code)}
async function keys(s,text){const actions=[];for(const value of text){actions.push({type:'keyDown',value},{type:'keyUp',value})}await s.input([{type:'key',id:'keyboard',actions}])}
async function focus(s,name,trace){for(let n=0;n<24;n++){if(trace)trace.phase='FOCUS_OBSERVE';if((await state(s)).focus===name){if(trace){trace.phase='FOCUS_READY';trace.focusReady=true}return}if(trace)trace.phase='FOCUS_TAB';await keys(s,TAB)}fail('KEYBOARD_TARGET_UNAVAILABLE')}
export async function activate(s,name,trace){await focus(s,name,trace);if(trace)trace.phase='SUBMIT_ACTION';await keys(s,ENTER);if(trace){trace.phase='SUBMIT_RETURNED';trace.actionReturned=true}}
async function db(path){const {stdout}=await exec('/usr/bin/python3',[join(process.env.KAREERO_DESKTOP_WORK,'fixture','db.py'),'read',path],{timeout:5000,maxBuffer:16384});return JSON.parse(stdout)}
function assert(value,code){if(!value)fail(code)}
function sameStore(a,b){return a.dev===b.dev&&a.ino===b.ino}
function validRow(row,title,aim){return Array.isArray(row)&&/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(row[0])&&row[1]===title&&row[2]===aim}
async function normalClose(session){const r=await session.close();assert(r?.rootExited===true&&r?.ownedProcessesZero===true,'APP_CLOSE_UNKNOWN');return r}
export function ordinaryLifecycleReason(scopeUnknown,settingsCloseFailed){return scopeUnknown?'OWNED_LIFECYCLE_UNKNOWN':settingsCloseFailed?'XSETTINGS_LIFECYCLE_UNKNOWN':null}

// Ordinary capability is measured on the same fresh early displayChecks session, and
// remains independent of that scenario's visual or interaction verdict.
export function createOrdinaryCapability(startSession,expectedArtifact,firstScenario='create-during-entrance',selection='default'){
  if(typeof startSession!=='function'||typeof expectedArtifact!=='string'||!/^[a-f0-9]{64}$/.test(expectedArtifact)||!['create-during-entrance','reduce-during-entrance','narrow-keyboard-layout'].includes(firstScenario)||!['default','motion-review'].includes(selection)||(selection==='motion-review'&&firstScenario!=='reduce-during-entrance'))fail('CAPABILITY_CONFIGURATION_INVALID','not-launched');
  const result={status:'NOT_RUN',evidence:{},scopeUnknown:false};let started=false,nextRemainder=0,selectionInvalid=false;
  const remainder=selection==='motion-review'?['reduce-during-entrance','reduced-startup']:['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout'];
  const fixtureClosed=t=>{const d=t?.driver,terminal=d?.driverExitObserved===true&&((Number.isInteger(d.driverExitCode)&&d.driverExitCode>=0&&d.driverExitCode<=255&&d.driverExitSignal===null)||(d.driverExitCode===null&&['SIGTERM','SIGKILL','SIGINT','SIGQUIT','SIGABRT','SIGSEGV','SIGPIPE','SIGHUP','OTHER'].includes(d.driverExitSignal)));return t?.fixtureSettlement==='CLOSED'&&['NOT_REQUIRED','RESTORED'].includes(t?.settingsRestore)&&t?.finalAppState==='ABSENT'&&d?.appAbsent===true&&terminal&&d?.driverClose===true&&d?.stdoutEof===true&&d?.stderrEof===true&&d?.native==='ABSENT'&&['SENT','ALREADY_EXITED','NOT_SENT'].includes(d?.signal)&&['NOT_NEEDED','ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING'].includes(d?.recovery)&&d?.familyZero===true&&d?.postflight==='PASS'&&['NORMAL','DRIVER_RECOVERY'].includes(d?.settlement)};
  const retain=(scenario,trace)=>{if(trace&&['create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario)){result.evidence.ordinaryCloseTraces??={};if(Object.hasOwn(result.evidence.ordinaryCloseTraces,scenario))fail('CAPABILITY_CLOSE_REUSED');result.evidence.ordinaryCloseTraces[scenario]=trace}};
  function closeFailure(error,session){if(!fixtureClosed(error?.ordinaryCloseTrace)){result.scopeUnknown=true;result.unsettledSession=session}}
  function startFailure(error){if(!['not-launched','closed'].includes(error?.ownedLaunchState))result.scopeUnknown=true}
  async function start(args){
    if(firstScenario==='reduce-during-entrance'){if(selectionInvalid||args?.scenario!==remainder[nextRemainder]){selectionInvalid=true;fail('DISPLAY_SELECTION_INVALID','not-launched')}nextRemainder++}
    if(firstScenario==='narrow-keyboard-layout'&&(selectionInvalid||args?.scenario!=='narrow-keyboard-layout'||started)){selectionInvalid=true;fail('DISPLAY_SELECTION_INVALID','not-launched')}
    if(args?.scenario!==firstScenario){
      let session;try{session=await startSession(args)}catch(error){startFailure(error);throw error}
      return Object.freeze({...session,async close(){try{const receipt=await session.close();retain(args.scenario,receipt?.ordinaryCloseTrace);if(!fixtureClosed(receipt?.ordinaryCloseTrace))fail('ORDINARY_CLOSE_RECEIPT_UNAVAILABLE');return receipt}catch(error){if(!result.evidence.ordinaryCloseTraces?.[args.scenario])retain(args.scenario,error?.ordinaryCloseTrace);closeFailure(error,session);throw error}}});
    }
    if(started)fail('CAPABILITY_SESSION_REUSED','not-launched');started=true;result.status='BLOCKED';
    let session;try{session=await startSession(args)}catch(error){startFailure(error);retain(firstScenario,error?.ordinaryCloseTrace);throw error}
    let firstBind=false,bound=false;
    return Object.freeze({...session,
      async bind(){
        if(firstBind)return session.bind();firstBind=true;
        const binding=await session.bind();validateBinding(binding,expectedArtifact);
        if(binding.profileId!==firstScenario)fail('CAPABILITY_BINDING_UNAVAILABLE');
        bound=true;result.evidence.capabilityStartup='VERIFIED';result.evidence.capability={liveBinding:true,loopbackListenersOwned:true,rendererSandboxObserved:true};return binding;
      },
      async close(){
        try{
          const receipt=await session.close(),trace=receipt?.ordinaryCloseTrace;
          retain(firstScenario,trace);
          if(!fixtureClosed(trace))fail('ORDINARY_CLOSE_RECEIPT_UNAVAILABLE');
          if(bound&&receipt?.rootExited===true&&receipt?.ownedProcessesZero===true&&trace?.identity==='VERIFIED'&&trace?.gesture==='RETURNED'&&trace?.normalAppState==='ABSENT'&&trace?.normalClose==='PROVED'&&trace?.appRecovery==='NOT_ATTEMPTED'&&fixtureClosed(trace)){
            result.status='PASS';result.evidence.capability={liveBinding:true,loopbackListenersOwned:true,rendererSandboxObserved:true,normalCloseAndFamilyZero:true};
          }
          return receipt;
        }catch(error){if(!result.evidence.ordinaryCloseTraces?.[firstScenario])retain(firstScenario,error?.ordinaryCloseTrace);closeFailure(error,session);throw error}
      }
    });
  }
  return {startSession:start,result};
}

export async function settleFailedLock(child,terminal,state,wait=sleep){
  try{child.stdin.end('release\n')}catch{}
  await Promise.race([terminal,wait(5000)]);
  const value=state();
  return value.closeSeen&&value.stdoutEof&&value.stderrEof&&value.stderrBytes<=8192&&
    ((Number.isInteger(value.exit)&&child.exitCode===value.exit&&child.signalCode===null)||(value.exit===null&&typeof child.signalCode==='string'));
}

// The only write outside the normal application is the intentionally held,
// rolled-back SQLite lock. IDs/paths stay in memory and never enter receipts.
async function lock(path){
  const child=spawn('/usr/bin/python3',[join(process.env.KAREERO_DESKTOP_WORK,'fixture','db.py'),'lock',path],{stdio:['pipe','pipe','pipe'],env:process.env});
  let stdout='',stderrBytes=0,closed=false,closeSeen=false,exit=null,stdoutEof=false,stderrEof=false;
  child.stdout.setEncoding('utf8');child.stdout.on('data',s=>{stdout+=s;if(stdout.length>8192)child.stdout.destroy()});
  child.stderr.on('data',s=>{stderrBytes+=s.length});
  child.stdin.on('error',()=>{});
  child.stdout.once('end',()=>stdoutEof=true);child.stderr.once('end',()=>stderrEof=true);
  child.once('error',()=>{closed=true});
  const terminal=new Promise(resolve=>child.on('close',code=>{closed=true;closeSeen=true;exit=code;resolve()}));
  for(let i=0;i<50&&!stdout.includes('\n')&&!closed;i++)await sleep(100);
  let first;try{
    first=JSON.parse(stdout.split('\n')[0]);
    if(first.state!=='locked'||closed)throw Error('LOCK_READY_UNAVAILABLE');
  }catch{
    const settled=await settleFailedLock(child,terminal,()=>({closeSeen,exit,stdoutEof,stderrEof,stderrBytes}));
    fail(settled?'LOCK_START_CLOSED':'LOCK_START_UNKNOWN');
  }
  return {child,first,isAlive:()=>!closed&&child.exitCode===null,async release(){if(closed)fail('LOCK_CLOSE_UNKNOWN');child.stdin.end('release\n');await Promise.race([terminal,sleep(5000)]);assert(closed&&stdoutEof&&stderrEof&&stderrBytes<=8192&&exit===0&&stdout.split('\n').filter(Boolean).some(x=>{try{return JSON.parse(x).state==='released'}catch{return false}}),'LOCK_CLOSE_UNKNOWN')}};
}

export async function runCases({startSession,record,capabilityOnly=false,offlineAcceptance=false}){
  const status={capability:'NOT_RUN',inputValidation:'NOT_RUN',goalSaving:'NOT_RUN',coldReopen:'NOT_RUN',lockedSaveRetry:'NOT_RUN'};
  const evidence={};if(offlineAcceptance)evidence.offlineChecks={};
  let session=null,held=null,auxRegistered=false,ownership='known',stage='capability',reason=null,socketDiagnostic=null,closeAttempted=false;const validationTrace={phase:'NOT_REACHED',focusReady:false,actionReturned:false,validationObserved:false};
  const path=join(process.env.KAREERO_DESKTOP_WORK,'profiles','core','data','com.ejupilabs.kareero','goals.sqlite3');
  const emit=(name,value)=>{status[name]=value;record({scenario:name,status:value})};
  const closeSession=async()=>{
    if(!session||closeAttempted){ownership='unknown';fail('APP_CLOSE_UNKNOWN')}
    const current=session;closeAttempted=true;
    try{const receipt=await normalClose(current);if(offlineAcceptance&&receipt.closeTrace)(evidence.closeTraces??=[]).push({case:stage,...receipt.closeTrace});if(capabilityOnly&&receipt.closeTrace)evidence.closeTrace=receipt.closeTrace;if(capabilityOnly&&receipt.ordinaryCloseTrace)evidence.ordinaryCloseTrace=receipt.ordinaryCloseTrace;session=null;closeAttempted=false}
    catch(e){if(offlineAcceptance&&e?.closeTrace)(evidence.closeTraces??=[]).push({case:stage,...e.closeTrace});if(capabilityOnly&&e?.closeTrace)evidence.closeTrace=e.closeTrace;if(capabilityOnly&&e?.ordinaryCloseTrace){evidence.ordinaryCloseTrace=e.ordinaryCloseTrace;if(e.ordinaryCloseTrace.fixtureSettlement==='CLOSED'){session=null;closeAttempted=false}else ownership='unknown'}else ownership='unknown';throw e}
  };
  const releaseLock=async()=>{const current=held;held=null;try{await current.release();if(auxRegistered){await session.releaseLockHelper(current.child);auxRegistered=false}}catch(e){ownership='unknown';throw e}};
  const checkpoint=async name=>{
    if(!offlineAcceptance)return;
    const value=await session.offlineCheckpoint();
    if(!value||value.inside!=='NO_ROUTE'||value.routes!=='LOOPBACK_IPV4_IPV6'||value.proxy!=='NONE_OBSERVED'||value.inet!=='NO_NONLOOPBACK_OBSERVED'||value.localIpc!=='UNKNOWN'||value.hostIpcRelay!=='NOT_MEASURED')fail('OFFLINE_CHECK_UNAVAILABLE');
    evidence.offlineChecks[name]=value;
  };
  try {
    session=await startSession({scenario:'capability',startupMotion:'system'});
    await checkpoint('capabilityLaunch');
    await wait(session,v=>v.route==='today','TODAY_UNAVAILABLE');await activate(session,'create');
    await wait(session,v=>v.route==='editor'&&v.focus==='title','CAPABILITY_CREATE_UNAVAILABLE');
    await closeSession();emit('capability','PASS');await progress('case-capability-pass');
    if(capabilityOnly){evidence.capability={loopbackListenersOwned:true,rendererSandboxObserved:true,normalCloseAndFamilyZero:true};return {status,evidence,ownership,reason,socketDiagnostic}}

    stage='inputValidation';await progress('case-input-validation-start');session=await startSession({scenario:'core',startupMotion:'system'});
    await checkpoint('initialLaunch');
    await wait(session,v=>v.route==='today','TODAY_UNAVAILABLE');await activate(session,'create');
    await wait(session,v=>v.route==='editor'&&v.focus==='title','EDITOR_UNAVAILABLE');
    await keys(session,TAB);await keys(session,'Synthetic aim');await checkpoint('validationSaveBefore');await activate(session,'save',validationTrace);
    validationTrace.phase='VALIDATION_OBSERVE';
    await wait(session,v=>v.error&&v.focus==='title'&&v.aim==='Synthetic aim','VALIDATION_UNAVAILABLE');
    validationTrace.phase='VALIDATION_CONFIRMED';validationTrace.validationObserved=true;
    validationTrace.phase='POST_SAVE_CONTROL';
    await checkpoint('validationSaveAfter');
    validationTrace.phase='STORE_READ';
    let initial=await db(path);assert(initial.rows.length===0,'VALIDATION_WROTE_ROW');emit('inputValidation','PASS');await progress('case-input-validation-pass');

    stage='goalSaving';await progress('case-goal-saving-start');await keys(session,'Title only');await focus(session,'aim');
    await session.input([{type:'key',id:'keyboard',actions:[{type:'keyDown',value:'\uE009'},{type:'keyDown',value:'a'},{type:'keyUp',value:'a'},{type:'keyUp',value:'\uE009'},{type:'keyDown',value:'\uE003'},{type:'keyUp',value:'\uE003'}]}]);
    await checkpoint('titleSaveBefore');await activate(session,'save');await wait(session,v=>v.saved,'SAVE_CONFIRMATION_UNAVAILABLE');await checkpoint('titleSaveAfter');
    let first=await db(path);assert(sameStore(initial,first)&&first.rows.length===1&&validRow(first.rows[0],'Title only',null),'TITLE_ONLY_STORE_MISMATCH');
    stage='coldReopen';await progress('case-cold-reopen-first-close');await closeSession();
    session=await startSession({scenario:'core',startupMotion:'system'});
    await checkpoint('titleReopenLaunch');
    await wait(session,v=>v.route==='today'&&v.recent==='Title only','FIRST_REOPEN_UNAVAILABLE');
    let reopened=await db(path);assert(sameStore(first,reopened)&&JSON.stringify(first.rows)===JSON.stringify(reopened.rows),'FIRST_REOPEN_STORE_MISMATCH');
    await activate(session,'open-recent');await wait(session,v=>v.detailTitle==='Title only'&&v.detailAim==='No aim added.','FIRST_REOPEN_DETAIL_MISMATCH');
    await checkpoint('titleReopenConfirmed');
    await progress('case-cold-reopen-first-reopen');
    stage='goalSaving';await activate(session,'back-detail');await wait(session,v=>v.route==='today','TODAY_UNAVAILABLE');
    await activate(session,'create');await wait(session,v=>v.focus==='title','EDITOR_UNAVAILABLE');
    await keys(session,'Multiline goal');await keys(session,TAB);await keys(session,'First line'+ENTER+'Second line');
    await checkpoint('multilineSaveBefore');await activate(session,'save');await wait(session,v=>v.saved,'SAVE_CONFIRMATION_UNAVAILABLE');await checkpoint('multilineSaveAfter');
    let second=await db(path);assert(sameStore(first,second)&&second.rows.length===2&&validRow(second.rows[1],'Multiline goal','First line\nSecond line')&&JSON.stringify(first.rows[0])===JSON.stringify(second.rows[0]),'MULTILINE_STORE_MISMATCH');emit('goalSaving','PASS');await progress('case-goal-saving-pass');
    stage='coldReopen';await progress('case-cold-reopen-second-close');await closeSession();
    session=await startSession({scenario:'core',startupMotion:'system'});
    await checkpoint('multilineReopenLaunch');
    await wait(session,v=>v.route==='today'&&v.recent==='Multiline goal','SECOND_REOPEN_UNAVAILABLE');
    let cold=await db(path);assert(sameStore(second,cold)&&JSON.stringify(second.rows)===JSON.stringify(cold.rows),'SECOND_REOPEN_STORE_MISMATCH');
    await activate(session,'open-recent');await wait(session,v=>v.detailTitle==='Multiline goal'&&v.detailAim==='First line\nSecond line','SECOND_REOPEN_DETAIL_MISMATCH');
    await checkpoint('multilineReopenConfirmed');
    await closeSession();emit('coldReopen','PASS');await progress('case-cold-reopen-pass');
    evidence.coldReopen={sameStore:true,stableIdsAndFields:true,coldExits:2,rowCounts:[0,1,2],titleOnlyMostRecent:true,multilineMostRecent:true};

    stage='lockedSaveRetry';await progress('case-locked-save-retry-start');session=await startSession({scenario:'core',startupMotion:'system'});
    await checkpoint('retryLaunch');
    await wait(session,v=>v.route==='today','TODAY_UNAVAILABLE');
    let beforeLockedSave=await db(path);assert(sameStore(cold,beforeLockedSave),'LOCKED_STORE_IDENTITY_CHANGED');assert(JSON.stringify(cold.rows)===JSON.stringify(beforeLockedSave.rows),'LOCKED_STORE_ROWS_MISMATCH');
    await activate(session,'create');await wait(session,v=>v.focus==='title','EDITOR_UNAVAILABLE');
    await keys(session,'Retry goal');await keys(session,TAB);await keys(session,'Retry aim');
    held=await lock(path);assert(held.first.dev===cold.dev&&held.first.ino===cold.ino,'LOCK_STORE_MISMATCH');
    await session.registerLockHelper(held.child);auxRegistered=true;
    await progress('case-locked-save-retry-lock-held');
    await focus(session,'save');await checkpoint('lockedSaveBefore');await keys(session,ENTER);const inputReturnedAt=performance.now();
    await progress('case-locked-save-retry-save-attempt');
    await wait(session,v=>v.focus==='save'&&v.title==='Retry goal'&&v.aim==='Retry aim'&&v.feedback?.includes('Couldn’t save'),'RETRY_FEEDBACK_UNAVAILABLE');
    let holdMs=performance.now()-inputReturnedAt;if(holdMs<500)await sleep(500-holdMs);holdMs=performance.now()-inputReturnedAt;assert(holdMs>=500&&held.isAlive(),'LOCK_DURATION_UNAVAILABLE');
    await checkpoint('lockedSaveAfter');assert(held.isAlive(),'LOCK_LIVENESS_UNKNOWN');
    await progress('case-locked-save-retry-failure-observed');
    let whileHeld=await db(path);assert(sameStore(cold,whileHeld),'LOCKED_STORE_IDENTITY_CHANGED');assert(JSON.stringify(cold.rows)===JSON.stringify(whileHeld.rows),'LOCKED_SAVE_ROWS_MISMATCH');
    assert(held.isAlive(),'LOCK_LIVENESS_UNKNOWN');
    await releaseLock();await progress('case-locked-save-retry-lock-released');await checkpoint('retryBefore');await keys(session,ENTER);await progress('case-locked-save-retry-retry');await wait(session,v=>v.saved,'RETRY_CONFIRMATION_UNAVAILABLE');await checkpoint('retryAfter');
    let retry=await db(path);assert(sameStore(cold,retry),'LOCKED_STORE_IDENTITY_CHANGED');assert(retry.rows.length===3&&validRow(retry.rows[2],'Retry goal','Retry aim')&&JSON.stringify(retry.rows.slice(0,2))===JSON.stringify(cold.rows),'RETRY_ROWS_MISMATCH');
    await closeSession();evidence.lockedSaveRetry={holdMs,lockLiveThroughReadback:true,unchangedWhileLocked:true,oneRetryRow:true,existingRowsPreserved:true,unchangedFormRetry:true,beforeRows:2,afterRows:3};emit('lockedSaveRetry','PASS');await progress('case-locked-save-retry-pass');
  } catch(error){
    reason=error instanceof CapabilityUnavailable&&/^[A-Z0-9_]{1,64}$/.test(error.code||'')?error.code:'CASE_UNAVAILABLE';
    if(reason==='SOCKET_IDENTITY_UNAVAILABLE')socketDiagnostic=error?.socketDiagnostic??null;
    if(stage==='inputValidation'&&validationTrace.phase!=='NOT_REACHED'){
      const trace={...validationTrace};
      if(['BEFORE_BIND','REQUEST','AFTER_BIND'].includes(error?.guardStage))trace.guardStage=error.guardStage;
      if(error?.protocol)trace.protocol=error.protocol;
      if(error?.primaryProtocol)trace.primaryProtocol=error.primaryProtocol;
      if(typeof error?.primaryCode==='string'&&/^DRIVER_(?:RESPONSE_(?:INVALID|INCOMPLETE|TIMEOUT)|TRANSPORT_FAILED)$/.test(error.primaryCode))trace.primaryCode=error.primaryCode;
      if(error?.operationReturned===true)trace.operationReturned=true;
      evidence.validationTrace=trace;
    }
    const hadSession=!!session;
    if(held){try{await releaseLock()}catch{ownership='unknown'}}
    if(session&&!closeAttempted){try{await closeSession()}catch{ownership='unknown'}}
    if(['LOCK_START_UNKNOWN','LOCK_CLOSE_UNKNOWN'].includes(reason))ownership='unknown';
    if(!hadSession&&!(capabilityOnly&&error?.ordinaryCloseTrace?.fixtureSettlement==='CLOSED')&&error?.ownedLaunchState!=='not-launched'&&error?.ownedLaunchState!=='closed')ownership='unknown';
    status[stage]=/MISMATCH|WROTE_ROW|CHANGED_STORE/.test(reason)?'FAIL':'BLOCKED';
    record({scenario:'case-limit',status:'INCOMPLETE',reason,ownership});
  }
  return {status,evidence,ownership,reason,socketDiagnostic,...(ownership==='unknown'&&session?{unsettledSession:session}:{})};
}
