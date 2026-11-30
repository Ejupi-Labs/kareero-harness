import {readFile,readlink,mkdir,open} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {networkInterfaces} from 'node:os';
import {connect} from 'node:net';
import {join} from 'node:path';
import {createOwnerFactory} from './owner.mjs';
import {createDriver} from './driver.mjs';
import {runCases} from './cases.mjs';
import {createRecorder} from './recorder.mjs';
import {runA6} from './a6/index.mjs';
import {createMediaController} from './media.mjs';
import {progress} from './progress.mjs';

const work=process.env.KAR13_WORK;
const sha=async p=>createHash('sha256').update(await readFile(p)).digest('hex');
const valid=/^[a-f0-9]{64}$/;
const rows=[];
const result={schema:'kar13-linux-isolated-v1',outcome:'INCOMPLETE',reason:'INITIAL',loopbackOnly:false,restrictedControl:'NOT_RUN',caseStatus:{}};
function stop(code){throw Object.assign(new Error(code),{code})}
async function control(address){return new Promise(resolve=>{
  const socket=connect({host:address,port:443,family:4});socket.setTimeout(3000);
  socket.once('connect',()=>{socket.destroy();resolve('UNEXPECTED_CONNECTION')});
  socket.once('timeout',()=>{socket.destroy();resolve('TIMEOUT')});
  socket.once('error',e=>resolve(e.code==='ENETUNREACH'?'ENETUNREACH':'OTHER_FAILURE'));
})}
try {
  await progress('node-start');
  if(!work||!valid.test(process.env.KAR13_ARTIFACT_SHA||'')||!valid.test(process.env.KAR13_DRIVER_SHA||'')||
     await sha(process.env.KAR13_ARTIFACT)!==process.env.KAR13_ARTIFACT_SHA||await sha(process.env.KAR13_DRIVER)!==process.env.KAR13_DRIVER_SHA||
     await sha(process.env.KAR13_A6_STATIC_ART)!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20')stop('INPUT_IDENTITY_UNAVAILABLE');
  const status=await readFile('/proc/self/status','utf8');
  if(process.getuid()===0||!/^NoNewPrivs:\s*1$/m.test(status)||!/^CapEff:\s*0+$/m.test(status)||
     await readlink('/proc/self/ns/net')!==process.env.KAR13_NET)stop('SCOPE_CREDENTIALS_UNAVAILABLE');
  const interfaces=Object.keys(networkInterfaces());
  if(interfaces.some(x=>x!=='lo'))stop('NETWORK_LINK_UNSAFE');
  const [v4,v6]=await Promise.all(['/proc/net/route','/proc/net/ipv6_route'].map(p=>readFile(p,'utf8')));
  if(v4.trim().split('\n').slice(1).filter(Boolean).some(x=>x.trim().split(/\s+/)[0]!=='lo')||
     v6.trim().split('\n').filter(Boolean).some(x=>x.trim().split(/\s+/).at(-1)!=='lo'))stop('NETWORK_ROUTE_UNSAFE');
  result.loopbackOnly=true;
  await progress('scope-verified');
  result.restrictedControl=await control(process.env.KAR13_TARGET);
  await progress('control-complete');
  if(result.restrictedControl!=='ENETUNREACH')stop('RESTRICTED_CONTROL_INCONCLUSIVE');
  const media={controller:null};
  const startSession=createDriver({openOwner:createOwnerFactory({artifact:process.env.KAR13_ARTIFACT,driver:process.env.KAR13_DRIVER,work,artifactSha256:process.env.KAR13_ARTIFACT_SHA,networkId:process.env.KAR13_NET,media})});
  const scenarioRecord=row=>{if(!row||typeof row.scenario!=='string'||!['PASS','NOT_RUN','INCOMPLETE'].includes(row.status))stop('CASE_RECEIPT_INVALID');rows.push(row)};
  await progress('cases-start');
  const core=await runCases({startSession,record:scenarioRecord});
  await progress('cases-complete');
  result.caseStatus={...core.status};
  result.caseEvidence=core.evidence;
  if(core.reason)result.caseLimit=core.reason;
  if(core.ownership!=='known')stop('OWNED_LIFECYCLE_UNKNOWN');
  try{media.controller=await createMediaController(work);result.xsettings='READY'}catch(error){
    if(!['not-launched','closed'].includes(error?.ownedLaunchState))stop('XSETTINGS_LIFECYCLE_UNKNOWN');
    result.xsettings='UNAVAILABLE';
  }
  const visualDirectory=join(work,'artwork');await mkdir(visualDirectory,{mode:0o700});
  const record=createRecorder({artifactSha256:process.env.KAR13_ARTIFACT_SHA,visualDirectory,emit:text=>rows.push(JSON.parse(text))});
  let a6Error=null,mediaCloseError=false;
  await progress('a6-start');
  try{await runA6({startSession,record})}catch(error){a6Error=error}
  finally{if(media.controller){try{await media.controller.close();result.xsettings='CLOSED'}catch{mediaCloseError=true;result.xsettings='UNKNOWN'}}}
  await progress('a6-complete');
  const a6rows=rows.filter(x=>x.scenario?.startsWith('a6-'));
  const expected=new Set(['a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow']);
  if(a6rows.length!==expected.size||a6rows.some(x=>!expected.delete(x.scenario))||expected.size)stop('A6_RECEIPT_INCOMPLETE');
  result.a6Rows=a6rows;
  for(const row of a6rows)result.caseStatus[row.scenario]=row.status.toUpperCase();
  if(mediaCloseError)stop('XSETTINGS_LIFECYCLE_UNKNOWN');
  if(a6Error)stop('A6_RECEIPT_INCOMPLETE');
  if(Object.values(core.status).some(v=>v!=='PASS')||rows.some(r=>r.status==='blocked'||r.status==='fail'||r.status==='INCOMPLETE'))stop('SCENARIOS_INCOMPLETE');
  result.outcome='PASS';result.reason='NONE';
} catch(error){result.reason=typeof error?.code==='string'&&/^[A-Z0-9_]{1,64}$/.test(error.code)?error.code:'ISOLATED_CAPABILITY_UNAVAILABLE'}
const receipt=await open(join(work,'result.json'),'wx',0o600);
try{await receipt.writeFile(JSON.stringify(result));await receipt.sync()}finally{await receipt.close()}
await progress('result-ready');
process.exitCode=result.outcome==='PASS'?0:1;
