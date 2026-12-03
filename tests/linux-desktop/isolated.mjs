import {readFile,readlink,mkdir,open} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {join} from 'node:path';
import {createOwnerFactory} from './owner.mjs';
import {createDriver} from './driver.mjs';
import {runCases,createOrdinaryCapability,ordinaryLifecycleReason} from './cases.mjs';
import {createRecorder} from './recorder.mjs';
import {runDisplayChecks} from './display-checks/index.mjs';
import {createMediaController} from './media.mjs';
import {progress} from './progress.mjs';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';

const work=process.env.KAREERO_DESKTOP_WORK;
const sha=async p=>createHash('sha256').update(await readFile(p)).digest('hex');
const valid=/^[a-f0-9]{64}$/;
const rows=[];let unsettledOwner=null;
const diagnostic=process.env.KAREERO_DESKTOP_SCENARIO==='offline-diagnostic',acceptance=process.env.KAREERO_DESKTOP_SCENARIO==='offline-acceptance',offline=diagnostic||acceptance,remainder=process.env.KAREERO_DESKTOP_SCENARIO==='ordinary-remaining-display-checks',narrowFocus=process.env.KAREERO_DESKTOP_SCENARIO==='ordinary-narrow-focus',motion=process.env.KAREERO_DESKTOP_SCENARIO==='ordinary-entrance-preferences',createReview=process.env.KAREERO_DESKTOP_SCENARIO==='ordinary-create-focus-review',createObserve=process.env.KAREERO_DESKTOP_SCENARIO==='ordinary-create-observe';
const result={schema:'linux-desktop-isolated-v2',mode:offline||remainder||narrowFocus||motion||createReview||createObserve?process.env.KAREERO_DESKTOP_SCENARIO:'ordinary',outcome:'INCOMPLETE',reason:'INITIAL',loopbackOnly:offline?null:false,restrictedControl:'NOT_RUN',caseStatus:offline?{capability:'NOT_RUN',inputValidation:'NOT_RUN',goalSaving:'NOT_RUN',coldReopen:'NOT_RUN',lockedSaveRetry:'NOT_RUN'}:{},...(offline?{ownedLaunchState:'not-launched'}:{})};
function stop(code){throw Object.assign(new Error(code),{code})}
try {
  await progress('node-start');
  if(!['ordinary','ordinary-remaining-display-checks','ordinary-narrow-focus','ordinary-entrance-preferences','ordinary-create-focus-review','ordinary-create-observe','offline-diagnostic','offline-acceptance'].includes(process.env.KAREERO_DESKTOP_SCENARIO)||!work||!valid.test(process.env.KAREERO_DESKTOP_BINARY_SHA256||'')||!valid.test(process.env.KAREERO_DESKTOP_DRIVER_SHA256||'')||!valid.test(process.env.KAREERO_WEBKIT_DRIVER_SHA256||'')||
     await sha(process.env.KAREERO_DESKTOP_BINARY)!==process.env.KAREERO_DESKTOP_BINARY_SHA256||await sha(process.env.KAREERO_DESKTOP_DRIVER)!==process.env.KAREERO_DESKTOP_DRIVER_SHA256||
     await sha(process.env.KAREERO_ENTRANCE_STATIC_PATH)!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20'||
     await sha(process.env.KAREERO_ENTRANCE_ANIMATION_PATH)!=='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d')stop('INPUT_IDENTITY_UNAVAILABLE');
  const status=await readFile('/proc/self/status','utf8');
  if(process.getuid()===0||!/^NoNewPrivs:\s*1$/m.test(status)||!/^CapEff:\s*0+$/m.test(status)||
     await readlink('/proc/self/ns/net')!==process.env.KAREERO_DESKTOP_NETWORK)stop('SCOPE_CREDENTIALS_UNAVAILABLE');
  await progress('scope-verified');
  const media={controller:null};
  const startSession=createDriver({inputPolicy:createObserve?'create-observe':createReview?'create-review':'normal',openOwner:createOwnerFactory({artifact:process.env.KAREERO_DESKTOP_BINARY,driver:process.env.KAREERO_DESKTOP_DRIVER,work,artifactSha256:process.env.KAREERO_DESKTOP_BINARY_SHA256,driverSha256:process.env.KAREERO_DESKTOP_DRIVER_SHA256,nativeDriverSha256:process.env.KAREERO_WEBKIT_DRIVER_SHA256,networkId:process.env.KAREERO_DESKTOP_NETWORK,media,mode:offline?process.env.KAREERO_DESKTOP_SCENARIO:'ordinary',observeStartup:motion?'review':remainder})});
  if(offline){
    const {stdout}=await promisify(execFile)('/usr/bin/python3',[join(work,'fixture','offline-observer.py'),'--control',process.env.KAREERO_DESKTOP_TARGET],{timeout:5000,maxBuffer:1024});
    const control=JSON.parse(stdout);
    if(control?.schema!=='offline-route-control-v1'||control.loopbackOnly!==true||!['NO_ROUTE','REACHABLE','UNKNOWN'].includes(control.result))stop('OFFLINE_CONTROL_UNAVAILABLE');
    result.loopbackOnly=true;result.restrictedControl=control.result;
    if(control.result!=='NO_ROUTE')stop('OFFLINE_CONTROL_UNAVAILABLE');
    if(acceptance){
      await progress('cases-start');
      result.ownedLaunchState='unknown';
      const core=await runCases({startSession,record:row=>rows.push(row),offlineAcceptance:true});
      if(core.unsettledSession){unsettledOwner=core.unsettledSession;process.once('exit',()=>{void unsettledOwner})}
      await progress('cases-complete');
      result.caseStatus=core.status;result.caseEvidence=core.evidence;result.ownership=core.ownership;
      result.ownedLaunchState=core.ownership==='known'?'closed':'unknown';
      if(core.reason)result.caseLimit=core.reason;
      if(core.ownership!=='known')stop('OWNED_LIFECYCLE_UNKNOWN');
      if(Object.values(core.status).some(x=>x!=='PASS'))stop('SCENARIOS_INCOMPLETE');
      result.outcome='PASS';result.reason='NONE';
    }else{
    try{
      result.ownedLaunchState='unknown';
      const session=await startSession({scenario:'capability',startupMotion:'system'});
      await session.close();stop('OFFLINE_DIAGNOSTIC_UNEXPECTED_RETURN');
    }catch(error){
      if(error?.socketObservation)result.socketObservation=error.socketObservation;
      result.ownedLaunchState=['not-launched','closed'].includes(error?.ownedLaunchState)?error.ownedLaunchState:'unknown';
      if(error?.code!=='OFFLINE_DIAGNOSTIC_CAPTURED'||result.ownedLaunchState!=='closed')throw error;
      result.reason='OFFLINE_SOCKET_PROOF_HELD';
    }
    }
  }else{
  const capability=createOrdinaryCapability(startSession,process.env.KAREERO_DESKTOP_BINARY_SHA256,narrowFocus||createReview||createObserve?'narrow-keyboard-layout':remainder||motion?'reduce-during-entrance':'create-during-entrance',motion?'motion-review':'default');
  result.caseStatus={capability:'NOT_RUN',inputValidation:'NOT_RUN',goalSaving:'NOT_RUN',coldReopen:'NOT_RUN',lockedSaveRetry:'NOT_RUN',...(narrowFocus||createReview||createObserve?{'create-during-entrance':'NOT_RUN','reduce-during-entrance':'NOT_RUN','reduced-startup':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN'}:motion?{'create-during-entrance':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'NOT_RUN'}:remainder?{'create-during-entrance':'NOT_RUN'}:{})};
  try{media.controller=await createMediaController(work);result.xsettings='READY'}catch(error){
    if(!['not-launched','closed'].includes(error?.ownedLaunchState))stop('XSETTINGS_LIFECYCLE_UNKNOWN');
    result.xsettings='UNAVAILABLE';
  }
  const visualDirectory=createObserve?undefined:join(work,'artwork');if(visualDirectory)await mkdir(visualDirectory,{mode:0o700});
  const diagnosticDirectory=createObserve?undefined:join(work,'diagnostics');if(diagnosticDirectory)await mkdir(diagnosticDirectory,{mode:0o700});
  const logoDirectory=motion?join(work,'logo-review'):undefined;if(logoDirectory)await mkdir(logoDirectory,{mode:0o700});
  const createDirectory=createReview?join(work,'create-review'):undefined;if(createDirectory)await mkdir(createDirectory,{mode:0o700});
  const record=createRecorder({artifactSha256:process.env.KAREERO_DESKTOP_BINARY_SHA256,visualDirectory,diagnosticDirectory,logoDirectory,createDirectory,emit:text=>rows.push(JSON.parse(text))});
  let displayError=null,mediaCloseError=false;
  await progress('display-checks-start');
  try{await runDisplayChecks({startSession:capability.startSession,record,...(createObserve?{selection:'create-observe'}:createReview?{selection:'create-review'}:narrowFocus?{selection:'narrow-focus'}:motion?{selection:'motion-review'}:remainder?{selection:'remainder'}:{})})}catch(error){displayError=error}
  finally{if(media.controller){if(capability.result.scopeUnknown)result.xsettings='UNKNOWN';else try{await media.controller.close();result.xsettings='CLOSED'}catch{mediaCloseError=true;result.xsettings='UNKNOWN'}}}
  if(capability.result.unsettledSession){unsettledOwner=capability.result.unsettledSession;process.once('exit',()=>{void unsettledOwner})}
  result.caseStatus.capability=capability.result.status;result.caseEvidence=capability.result.evidence;
  await progress('display-checks-complete');
  const displayRows=rows;
  const orderedRemainder=['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout'];
  if((remainder&&JSON.stringify(displayRows.map(r=>r.scenario))!==JSON.stringify(orderedRemainder))||((narrowFocus||createReview||createObserve)&&JSON.stringify(displayRows.map(r=>r.scenario))!==JSON.stringify(['narrow-keyboard-layout']))||(motion&&JSON.stringify(displayRows.map(r=>r.scenario))!==JSON.stringify(['reduce-during-entrance','reduced-startup']))||(createReview&&displayRows.some(r=>r.status==='pass')))stop('DISPLAY_RECEIPT_INCOMPLETE');
  const expected=new Set(narrowFocus||createReview||createObserve?['narrow-keyboard-layout']:motion?['reduce-during-entrance','reduced-startup']:remainder?orderedRemainder:['create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout']);
  if(displayRows.length!==expected.size||displayRows.some(x=>!expected.delete(x.scenario))||expected.size)stop('DISPLAY_RECEIPT_INCOMPLETE');
  result.displayRows=displayRows;
  for(const row of displayRows)result.caseStatus[row.scenario]=row.status.toUpperCase();
  const lifecycleReason=ordinaryLifecycleReason(capability.result.scopeUnknown,mediaCloseError);if(lifecycleReason)stop(lifecycleReason);
  if(displayError)stop('DISPLAY_RECEIPT_INCOMPLETE');
  if(capability.result.status!=='PASS'||rows.some(r=>r.status==='blocked'||r.status==='fail'||r.status==='INCOMPLETE'))stop('SCENARIOS_INCOMPLETE');
  result.outcome='PASS';result.reason='NONE';
  }
} catch(error){result.reason=typeof error?.code==='string'&&/^[A-Z0-9_]{1,64}$/.test(error.code)?error.code:'ISOLATED_CAPABILITY_UNAVAILABLE'}
const receipt=await open(join(work,'result.json'),'wx',0o600);
try{await receipt.writeFile(JSON.stringify(result));await receipt.sync()}finally{await receipt.close()}
await progress('result-ready');
process.exitCode=result.outcome==='PASS'?0:1;
