// One forced direct diagnostic launch. No WebDriver or acceptance assertions.
import {readFile,readlink,readdir,mkdir,open} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {spawn,execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {join,basename} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {progress} from './progress.mjs';

const exec=promisify(execFile),work=process.env.KAR13_WORK,artifact=process.env.KAR13_ARTIFACT;
const expected='8aa3091ae3e8c3678480163ae186d43481a59e97a5968d5bd440a4755ddb550b';
const sha=async p=>createHash('sha256').update(await readFile(p)).digest('hex');
function stop(code){throw Object.assign(new Error(code),{code})}
export function verifyRuntimePackage(value){
  if(value!=='2.52.6-0ubuntu0.24.04.2|amd64|installed\n')stop('WEBKIT_PACKAGE_IDENTITY_MISMATCH');
}
// These classify observed fixed text only, not the origin or root cause.
// WebKitGTK 2.52.6 ProcessLauncherGLib.cpp; Bubblewrap v0.9.0 bubblewrap.c.
export function classifyStderr(bytes,truncated){
  if(truncated)return ['TRUNCATED'];
  if(!bytes.length)return ['EMPTY'];
  let text;try{text=new TextDecoder('utf-8',{fatal:true}).decode(bytes)}catch{return ['INVALID_UTF8']}
  const classes=new Set();
  for(const line of text.split(/\r?\n/).filter(x=>x.length)){
    if(/^bwrap: Creating new namespace failed: Operation not permitted$/.test(line))classes.add('BWRAP_NAMESPACE_EPERM_TEXT');
    else if(/^bwrap: Creating new namespace failed: nesting depth or \/proc\/sys\/user\/max_\*_namespaces exceeded \(ENOSPC\)$/.test(line))classes.add('BWRAP_NAMESPACE_ENOSPC_TEXT');
    else if(/^bwrap: No permissions to creating new namespace, likely because the kernel does not allow non-privileged user namespaces\..*$/.test(line))classes.add('BWRAP_NAMESPACE_PERMISSION_TEXT');
    else if(/^.{0,256}Failed to read pid from child process$/.test(line))classes.add('WEBKIT_CHILD_PID_READ_TEXT');
    else if(/^.{0,256}Unable to spawn a new child process: .{1,512}$/.test(line))classes.add('WEBKIT_CHILD_SPAWN_TEXT');
    else if(/^.{0,256}Failed to create pid socket wrapper: .{1,512}$/.test(line))classes.add('WEBKIT_PID_SOCKET_TEXT');
    else if(/^.{0,256}Spawned process died immediately\. This should not happen\.$/.test(line))classes.add('WEBKIT_CHILD_DIED_TEXT');
    else classes.add('UNCLASSIFIED');
  }
  return classes.size?[...classes].sort():['UNCLASSIFIED'];
}
async function info(pid){
  const [stat,status,exe,mnt]=await Promise.all([readFile(`/proc/${pid}/stat`,'utf8'),readFile(`/proc/${pid}/status`,'utf8'),readlink(`/proc/${pid}/exe`),readlink(`/proc/${pid}/ns/mnt`)]);
  const fields=stat.slice(stat.lastIndexOf(')')+2).trim().split(/\s+/),field=k=>status.match(new RegExp(`^${k}:\\s*(.+)$`,'m'))?.[1]?.trim();
  if(!/^\d+$/.test(fields[19]||''))stop('PROCESS_IDENTITY_UNKNOWN');
  return {pid,ppid:Number(fields[1]),start:fields[19],exe,mnt,uid:Number(field('Uid')?.split(/\s+/)[0]),seccomp:Number(field('Seccomp')),nnp:field('NoNewPrivs'),caps:field('CapEff')};
}
async function inventory(){
  const result=new Map();
  for(const n of await readdir('/proc'))if(/^\d+$/.test(n)){
    try{const stat=await readFile(`/proc/${n}/stat`,'utf8'),f=stat.slice(stat.lastIndexOf(')')+2).trim().split(/\s+/);if(!/^\d+$/.test(f[19]||''))stop('PROCESS_IDENTITY_UNKNOWN');result.set(Number(n),f[19])}
    catch(e){if(e.code!=='ENOENT')throw e}
  }return result;
}
function same(a,b){return a.size===b.size&&[...a].every(([p,s])=>b.get(p)===s)}
async function family(root){
  const found=new Map(),queue=[root];
  while(queue.length){const pid=queue.shift();if(found.has(pid))continue;
    const p=await info(pid);found.set(pid,p);
    const list=await readFile(`/proc/${pid}/task/${pid}/children`,'utf8');
    for(const n of list.trim().split(/\s+/).filter(Boolean))queue.push(Number(n));
  }return found;
}
async function until(fn,ms){const deadline=Date.now()+ms;let last;while(Date.now()<deadline){try{const x=await fn();if(x)return x}catch(e){last=e}await delay(100)}if(last)throw last;stop('OBSERVATION_TIMEOUT')}
async function xdo(args){return (await exec('/usr/bin/xdotool',args,{timeout:3000,maxBuffer:4096})).stdout.trim()}
async function getWindow(pid){const text=await xdo(['search','--onlyvisible','--pid',String(pid)]),ids=text.split(/\s+/).filter(Boolean);if(ids.length!==1||!/^\d+$/.test(ids[0]))stop('WINDOW_UNAVAILABLE');return ids[0]}
async function observe(root,startToken,baseline,env){
  const members=await family(root),app=members.get(root),current=await inventory();
  if(!app||app.start!==startToken||app.exe!==artifact||app.uid!==process.getuid()||app.nnp!=='1'||!/^0+$/.test(app.caps||'')||await sha(`/proc/${root}/exe`)!==expected)stop('APP_IDENTITY_UNAVAILABLE');
  for(const [pid,start] of current)if(baseline.get(pid)!==start&&members.get(pid)?.start!==start)stop('OWNED_FAMILY_UNKNOWN');
  const vars=(await readFile(`/proc/${root}/environ`,'utf8')).split('\0').filter(Boolean),actual=new Map(vars.map(x=>{const i=x.indexOf('=');return [x.slice(0,i),x.slice(i+1)]}));
  if(vars.length!==actual.size||actual.size!==Object.keys(env).length||[...Object.entries(env)].some(([k,v])=>actual.get(k)!==v)||actual.has('TAURI_WEBVIEW_AUTOMATION')||actual.has('WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS')||actual.has('WEBKIT_FORCE_SANDBOX')!==('WEBKIT_FORCE_SANDBOX' in env))stop('EFFECTIVE_ENV_UNAVAILABLE');
  const renderers=[...members.values()].filter(p=>basename(p.exe)==='WebKitWebProcess');
  if(!renderers.length||renderers.length>32)stop('RENDERER_UNAVAILABLE');
  const runtime=[];
  for(const p of renderers){
    if(!p.exe.startsWith('/usr/lib/')||p.uid!==app.uid||![0,1,2].includes(p.seccomp))stop('RENDERER_IDENTITY_UNAVAILABLE');
    const {stdout}=await exec('/usr/bin/dpkg-query',['-S',p.exe],{timeout:5000,maxBuffer:4096});
    if(!/^libwebkit2gtk-4\.1-0(?::amd64)?: /m.test(stdout))stop('RENDERER_PACKAGE_UNAVAILABLE');
    const digest=await sha(`/proc/${p.pid}/exe`),again=await info(p.pid);
    if(again.start!==p.start||again.exe!==p.exe||again.mnt!==p.mnt||again.seccomp!==p.seccomp)stop('RENDERER_CHANGED');
    runtime.push({seccomp:p.seccomp,mountDifferent:p.mnt!==app.mnt,sha256:digest});
  }
  const appAgain=await info(root);if(appAgain.start!==app.start||appAgain.exe!==app.exe||appAgain.mnt!==app.mnt)stop('APP_CHANGED');
  return runtime;
}
async function run(mode){
  const row={mode,forceSandbox:true,automationAbsent:false,appIdentity:false,windowObserved:false,rendererCount:0,seccompModes:[],mountDifferent:[],rendererSha256:[],runtimePackageBound:false,effectiveEnvBound:false,exitObserved:false,rootExit:null,rootSignal:null,closeObserved:false,stdoutEOF:false,stderrEOF:false,stderrClasses:[],familyZero:false,disposition:'UNKNOWN',reason:'INITIAL'};
  const root=join(work,'direct-'+mode);await mkdir(root,{mode:0o700});
  for(const n of ['home','data','config','cache','runtime'])await mkdir(join(root,n),{mode:0o700});
  const env={PATH:'/usr/local/bin:/usr/bin:/bin',LC_ALL:'C',HOME:join(root,'home'),XDG_DATA_HOME:join(root,'data'),XDG_CONFIG_HOME:join(root,'config'),XDG_CACHE_HOME:join(root,'cache'),XDG_RUNTIME_DIR:join(root,'runtime'),DISPLAY:process.env.DISPLAY,XAUTHORITY:process.env.XAUTHORITY,DBUS_SESSION_BUS_ADDRESS:process.env.DBUS_SESSION_BUS_ADDRESS};
  if(Object.values(env).some(v=>typeof v!=='string'||!v))stop('DISPLAY_ENV_UNAVAILABLE');
  env.WEBKIT_FORCE_SANDBOX='1';
  const baseline=await inventory();await progress('direct-'+mode+'-start');
  const child=spawn(artifact,[],{cwd:root,env,stdio:['ignore','pipe','pipe']});
  let exited=false,closed=false,closeCode=null,closeSignal=null,outEnd=false,errEnd=false,spawnError=false,truncated=false,retained=0;
  const stderr=[];
  child.on('error',()=>{spawnError=true});child.on('exit',(code,sig)=>{exited=true;row.exitObserved=true;row.rootExit=code;row.rootSignal=sig});
  child.on('close',(code,sig)=>{closed=true;closeCode=code;closeSignal=sig;row.closeObserved=true});
  child.stdout.on('data',()=>{});child.stdout.on('end',()=>{outEnd=true;row.stdoutEOF=true});
  child.stderr.on('data',b=>{const keep=Math.min(b.length,16384-retained);if(keep>0){stderr.push(Buffer.from(b.subarray(0,keep)));retained+=keep}if(keep<b.length)truncated=true});
  child.stderr.on('end',()=>{errEnd=true;row.stderrEOF=true});
  let windowId=null,startToken=null;
  try{
    if(!Number.isSafeInteger(child.pid)||child.pid<1)stop('APP_START_UNAVAILABLE');
    startToken=await until(async()=>{if(exited)stop('APP_EARLY_EXIT');const p=await info(child.pid);return p.exe===artifact?p.start:null},5000);
    const values=await until(()=>{if(exited)stop('APP_EARLY_EXIT');return observe(child.pid,startToken,baseline,env)},15000);
    row.appIdentity=true;row.automationAbsent=true;row.effectiveEnvBound=true;row.runtimePackageBound=true;
    row.rendererCount=values.length;row.seccompModes=values.map(x=>x.seccomp);row.mountDifferent=values.map(x=>x.mountDifferent);row.rendererSha256=values.map(x=>x.sha256);
  }catch(e){row.reason=typeof e?.code==='string'&&/^[A-Z0-9_]{1,64}$/.test(e.code)?e.code:'OBSERVATION_UNAVAILABLE'}
  try{if(!exited){windowId=await until(()=>getWindow(child.pid),5000);row.windowObserved=true;if(row.reason==='INITIAL')row.reason='NONE'}}
  catch{if(row.reason==='INITIAL')row.reason='WINDOW_UNAVAILABLE'}
  if(row.reason==='INITIAL')row.reason='APP_EXITED_BEFORE_WINDOW';
  try{
    if(!exited&&windowId){
      const app=await info(child.pid);if(!startToken||app.start!==startToken||app.exe!==artifact||await sha(`/proc/${child.pid}/exe`)!==expected)stop('APP_CLOSE_IDENTITY_UNKNOWN');
      await xdo(['windowactivate','--sync',windowId]);if(await xdo(['getactivewindow'])!==windowId||await xdo(['getwindowfocus'])!==windowId)stop('WINDOW_FOCUS_UNAVAILABLE');
      await xdo(['key','Alt+F4']);
    }
    if(!exited&&!windowId)stop('NORMAL_CLOSE_UNAVAILABLE');
    await until(()=>exited&&closed&&outEnd&&errEnd,10000);
    const exitValid=(Number.isInteger(row.rootExit)&&row.rootExit>=0&&row.rootExit<=255&&row.rootSignal===null)||(row.rootExit===null&&typeof row.rootSignal==='string'&&/^SIG[A-Z0-9]+$/.test(row.rootSignal));
    if(spawnError||!exitValid||closeCode!==row.rootExit||closeSignal!==row.rootSignal)stop('APP_TERMINAL_UNKNOWN');
    row.stderrClasses=classifyStderr(Buffer.concat(stderr),truncated);
    await until(async()=>same(baseline,await inventory()),5000);row.familyZero=true;row.disposition='CLOSED';
    await progress('direct-'+mode+'-closed');
  }catch{row.disposition='UNKNOWN';if(row.reason==='NONE')row.reason='CLOSE_UNKNOWN'}
  return row;
}
const result={schema:'kar13-linux-forced-diagnostic-v1',mode:'forced-sandbox-diagnostic',outcome:'INCOMPLETE',rows:[]};
try{
  await progress('node-start');
  if(process.env.KAR13_MODE!=='forced-diagnostic'||process.env.KAR13_ARTIFACT_SHA!==expected||await sha(artifact)!==expected)stop('INPUT_IDENTITY_UNAVAILABLE');
  const status=await readFile('/proc/self/status','utf8');if(process.getuid()===0||!/^NoNewPrivs:\s*1$/m.test(status)||!/^CapEff:\s*0+$/m.test(status)||await readlink('/proc/self/ns/net')!==process.env.KAR13_NET)stop('SCOPE_CREDENTIALS_UNAVAILABLE');
  let runtimePackage;
  try{runtimePackage=(await exec('/usr/bin/dpkg-query',['-W','-f=${Version}|${Architecture}|${db:Status-Status}\n','libwebkit2gtk-4.1-0'],{timeout:5000,maxBuffer:1024})).stdout}
  catch{stop('WEBKIT_PACKAGE_READBACK_UNAVAILABLE')}
  verifyRuntimePackage(runtimePackage);
  await progress('scope-verified');
  const forced=await run('forced');result.rows.push(forced);
  if(forced.disposition==='CLOSED')result.outcome='COMPLETE';
}catch(e){result.reason=typeof e?.code==='string'&&/^[A-Z0-9_]{1,64}$/.test(e.code)?e.code:'COMPARISON_UNAVAILABLE'}
const receipt=await open(join(work,'result.json'),'wx',0o600);
try{await receipt.writeFile(JSON.stringify(result));await receipt.sync()}finally{await receipt.close()}
await progress('result-ready');process.exitCode=result.outcome==='COMPLETE'?0:1;
