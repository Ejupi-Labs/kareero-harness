import {spawn,execFile} from 'node:child_process';
import {readFile,readlink,readdir,mkdir,realpath,open,lstat,stat} from 'node:fs/promises';
import {constants} from 'node:fs';
import {createHash} from 'node:crypto';
import {promisify} from 'node:util';
import http from 'node:http';
import {createServer} from 'node:net';
import {join,basename,dirname} from 'node:path';
import {CapabilityUnavailable,fail,sameBinding,validateBinding,decodeWebDriverEnvelope,protocolError} from './binding.mjs';
import {progress} from './progress.mjs';
const exec=promisify(execFile),delay=ms=>new Promise(r=>setTimeout(r,ms));
const hash=async p=>createHash('sha256').update(await readFile(p)).digest('hex');
const allowedScenario=/^[a-zA-Z0-9_-]{1,64}$/;
export async function request(port,method,path,body,timeout=5000){
  return new Promise((resolve,reject)=>{
    const bytes=body===undefined?null:Buffer.from(JSON.stringify(body)),chunks=[];let size=0;
    const agent=new http.Agent({keepAlive:false,proxyEnv:{}});
    const operation=path==='/status'?'STATUS':path==='/session'?'SESSION_CREATE':path.endsWith('/execute/sync')?'EXECUTE_SYNC':path.endsWith('/window')?'WINDOW':method==='DELETE'?'SESSION_DELETE':'OTHER';
    let settled=false,timer,status=null,requestFinished=false,responseReceived=false,responseComplete=false;
    const finish=(code,value,classification,webdriverError)=>{if(settled)return;settled=true;clearTimeout(timer);agent.destroy();if(code)reject(protocolError(code,{client:'OWNER',operation,classification,status,webdriverError,requestFinished,responseReceived,responseComplete}));else resolve(value)};
    const q=http.request({hostname:'127.0.0.1',port,method,path,agent,headers:bytes?{'content-type':'application/json','content-length':bytes.length}:{}},r=>{
      responseReceived=true;status=r.statusCode;
      r.on('data',b=>{size+=b.length;if(size>12*1024*1024){q.destroy();finish('DRIVER_RESPONSE_INVALID',null,'OVERSIZE')}else chunks.push(b)});
      r.on('error',()=>finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE'));
      r.on('close',()=>{if(!r.complete)finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE')});
      r.on('end',()=>{if(!r.complete){finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE');return}responseComplete=true;try{finish(null,decodeWebDriverEnvelope(status,Buffer.concat(chunks)))}catch(error){finish('DRIVER_RESPONSE_INVALID',null,error?.responseClass||'INVALID_ENVELOPE',error?.webdriverError)}});
    });q.once('finish',()=>requestFinished=true);timer=setTimeout(()=>{q.destroy();finish('DRIVER_RESPONSE_TIMEOUT',null,'TIMEOUT')},timeout);
    q.setTimeout(timeout,()=>{q.destroy();finish('DRIVER_RESPONSE_TIMEOUT',null,'TIMEOUT')});q.on('error',()=>finish('DRIVER_TRANSPORT_FAILED',null,'TRANSPORT'));if(bytes)q.write(bytes);q.end();
  });
}
async function exists(pid){try{await readFile(`/proc/${pid}/stat`);return true}catch(e){if(e.code==='ENOENT')return false;throw e}}
async function processStart(pid){
  try{const stat=await readFile(`/proc/${pid}/stat`,'utf8'),tail=stat.slice(stat.lastIndexOf(')')+2).trim().split(/\s+/),start=tail[19];
    if(!/^\d+$/.test(start||''))fail('PID_INVENTORY_UNAVAILABLE');return start;
  }catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('PID_INVENTORY_UNAVAILABLE')}
}
async function processFile(pid,name,limit){
  if(!['environ','maps'].includes(name))fail('PROCESS_READ_UNAVAILABLE');
  const file=await open(`/proc/${pid}/${name}`,'r'),buffer=Buffer.alloc(limit+1);let size=0;
  try{
    while(size<buffer.length){const {bytesRead}=await file.read(buffer,size,buffer.length-size,null);if(!bytesRead)break;size+=bytesRead}
    if(size>limit)fail('PROCESS_READ_UNAVAILABLE');
    return buffer.subarray(0,size);
  }finally{await file.close()}
}
async function processEnv(pid){return (await processFile(pid,'environ',65536)).toString('utf8').split('\0')}
export function hasMappedLibrary(maps,library){
  return maps.split('\n').some(line=>line.trim().split(/\s+/).slice(5).join(' ')===library);
}
export function parseX11Diagnostic(stderr,stage){
  const fallback={stage,phase:'UNAVAILABLE',topology:null};
  if(typeof stderr!=='string'||stderr.length>1024)return fallback;
  try{
    const data=JSON.parse(stderr),t=data.topology;
    const phases=['UNAVAILABLE','OWNERSHIP','GEOMETRY','STACKING','CONTENT_CHILD'];
    const keys=['inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete'];
    if(Object.keys(data).sort().join()!=='phase,topology'||!phases.includes(data.phase)||!t||Object.keys(t).sort().join()!==[...keys].sort().join()||
       keys.slice(0,-1).some(k=>!Number.isSafeInteger(t[k])||t[k]<0||t[k]>256)||typeof t.complete!=='boolean'||
       t.intersecting>t.inspected||t.full+t.partial!==t.intersecting||t.sameClient+t.otherClient+t.ownershipUnknown>t.full)return fallback;
    return {stage,phase:data.phase,topology:t};
  }catch{return fallback}
}
function x11Failure(stage,phase='UNAVAILABLE',topology=null){
  const error=new CapabilityUnavailable('X11_VISIBILITY_UNAVAILABLE');error.x11Diagnostic={stage,phase,topology};throw error;
}
async function verifyWebkitPackages(){
  const names=['webkitgtk-webdriver','libwebkit2gtk-4.1-0','libwebkit2gtk-4.1-dev'];let text;
  try{({stdout:text}=await exec('/usr/bin/dpkg-query',['-W','-f=${Package}|${Version}|${Architecture}|${db:Status-Status}\n',...names],{timeout:3000,maxBuffer:4096}))}catch{fail('WEBKIT_PACKAGE_UNAVAILABLE')}
  const seen=new Set();for(const line of text.trim().split('\n')){
    const fields=line.split('|');if(fields.length!==4||!names.includes(fields[0])||seen.has(fields[0])||fields[1]!=='2.52.6-0ubuntu0.26.04.2'||fields[2]!=='amd64'||fields[3]!=='installed')fail('WEBKIT_PACKAGE_UNAVAILABLE');
    seen.add(fields[0]);
  }
  if(seen.size!==names.length)fail('WEBKIT_PACKAGE_UNAVAILABLE');
}
function fileIdentity(s){return [s.dev,s.ino,s.mode,s.uid,s.gid,s.size,s.nlink,s.mtimeNs,s.ctimeNs].map(String).join(':')}
async function executableSnapshot(path,rootOwned){
  const s=await lstat(path,{bigint:true});
  if(!s.isFile()||s.isSymbolicLink()||(rootOwned&&(s.uid!==0n||(s.mode&0o022n)!==0n)))fail('EXECUTABLE_CUSTODY_UNAVAILABLE');
  return {path,identity:fileIdentity(s),parents:rootOwned?await protectedParents(path):null};
}
async function verifyExecutablePath(snapshot){
  const named=await lstat(snapshot.path,{bigint:true});
  if(named.isSymbolicLink()||fileIdentity(named)!==snapshot.identity||
     (snapshot.parents&&JSON.stringify(await protectedParents(snapshot.path))!==JSON.stringify(snapshot.parents)))fail('EXECUTABLE_CUSTODY_CHANGED');
}
async function verifyExecutableSnapshot(snapshot,pid){
  await verifyExecutablePath(snapshot);
  if(fileIdentity(await stat(`/proc/${pid}/exe`,{bigint:true}))!==snapshot.identity)fail('EXECUTABLE_CUSTODY_CHANGED');
}
async function protectedParents(path){
  const out=[];let current=dirname(path);
  while(true){
    const st=await lstat(current,{bigint:true});
    if(!st.isDirectory()||st.isSymbolicLink()||st.uid!==0n||(st.mode&0o022n)!==0n)fail('WEBKIT_CUSTODY_UNAVAILABLE');
    out.push([current,fileIdentity(st)]);if(current==='/')return out;current=dirname(current);
  }
}
async function digestHandle(file,size){
  if(size<0n||size>536870912n)fail('WEBKIT_CUSTODY_UNAVAILABLE');
  const h=createHash('sha256'),buffer=Buffer.alloc(65536);let position=0;
  while(position<Number(size)){const {bytesRead}=await file.read(buffer,0,Math.min(buffer.length,Number(size)-position),position);if(!bytesRead)fail('WEBKIT_CUSTODY_UNAVAILABLE');h.update(buffer.subarray(0,bytesRead));position+=bytesRead}
  return h.digest('hex');
}
export function hasMappedLibraryIdentity(maps,library,dev,ino){
  const major=((dev>>8n)&0xfffn)|((dev>>32n)&0xfffff000n),minor=(dev&0xffn)|((dev>>12n)&0xffffff00n);
  return maps.split('\n').some(line=>{
    const fields=line.trim().split(/\s+/),pair=fields[3]?.split(':');
    if(fields.length<6||pair?.length!==2||!pair.every(x=>/^[0-9a-f]+$/i.test(x))||!/^\d+$/.test(fields[4]||''))return false;
    return BigInt('0x'+pair[0])===major&&BigInt('0x'+pair[1])===minor&&BigInt(fields[4])===ino&&fields.slice(5).join(' ')===library;
  });
}
async function prepareLibraryCustody(){
  await verifyWebkitPackages();
  const path=await realpath('/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0'),expected='1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb';
  let owner;try{({stdout:owner}=await exec('/usr/bin/dpkg-query',['-S',path],{timeout:3000,maxBuffer:4096}))}catch{fail('WEBKIT_LIBRARY_UNAVAILABLE')}
  if(![`libwebkit2gtk-4.1-0: ${path}`,`libwebkit2gtk-4.1-0:amd64: ${path}`].includes(owner.trim()))fail('WEBKIT_LIBRARY_UNAVAILABLE');
  const file=await open(path,constants.O_RDONLY|constants.O_NOFOLLOW);let closed=false;
  try{
    const initial=await file.stat({bigint:true}),parents=await protectedParents(path);
    if(!initial.isFile()||initial.uid!==0n||(initial.mode&0o022n)!==0n)fail('WEBKIT_CUSTODY_UNAVAILABLE');
    const identity=fileIdentity(initial);
    async function check(){
      const held=await file.stat({bigint:true}),named=await lstat(path,{bigint:true});
      if(closed||named.isSymbolicLink()||fileIdentity(held)!==identity||fileIdentity(named)!==identity||await realpath(path)!==path||JSON.stringify(await protectedParents(path))!==JSON.stringify(parents))fail('WEBKIT_CUSTODY_CHANGED');
    }
    await check();if(await digestHandle(file,initial.size)!==expected)fail('WEBKIT_LIBRARY_UNAVAILABLE');await check();
    return {path,dev:initial.dev,ino:initial.ino,check,async finish(){
      try{
        await check();if(await digestHandle(file,initial.size)!==expected)fail('WEBKIT_CUSTODY_CHANGED');await check();await verifyWebkitPackages();
        const {stdout:postOwner}=await exec('/usr/bin/dpkg-query',['-S',path],{timeout:3000,maxBuffer:4096});
        if(![`libwebkit2gtk-4.1-0: ${path}`,`libwebkit2gtk-4.1-0:amd64: ${path}`].includes(postOwner.trim()))fail('WEBKIT_CUSTODY_CHANGED');
        await check();
      }
      finally{closed=true;await file.close()}
    }};
  }catch(error){if(!closed){closed=true;await file.close()}throw error}
}
// /proc is mounted after entry into the exclusive, fixture-owned PID namespace.
// Unknown, disappearing or reused identities cannot establish an empty scope.
async function namespaceInventory(){
  let names;try{names=await readdir('/proc')}catch{fail('PID_INVENTORY_UNAVAILABLE')}
  const result=new Map();for(const name of names.filter(n=>/^\d+$/.test(n)))result.set(Number(name),await processStart(name));
  return result;
}
async function requireUnprivilegedInventory(inventory){
  for(const [pid,start] of inventory){
    const p=await processInfo(pid);
    if(p.start!==start||p.uid!==process.getuid()||p.nnp!=='1'||!/^0+$/.test(p.caps||''))fail('SCOPE_CUSTODY_UNAVAILABLE','not-launched');
  }
}
function sameInventory(before,after){
  return before.size===after.size&&[...before].every(([pid,start])=>after.get(pid)===start);
}
export function requireAccountedMembers(current,baseline,members,auxiliary){
  for(const [pid,start] of current){
    if(baseline.get(pid)===start||members.get(pid)===start||auxiliary.get(pid)?.start===start)continue;
    fail('OWNED_FAMILY_LINEAGE_UNKNOWN');
  }
}
// Startup-only recovery; a successful protocol response is never by itself
// treated as proof of driver, stream or full namespace closure.
export async function recoverStartup({sessionId,mark,deleteSession,signalDriver,waitDriver,waitZero}){
  let deleted=false,marksOk=true,driverDone=false,zero=false,signalOk=true;
  const checkpoint=async name=>{try{await mark(name)}catch{marksOk=false}};
  if(typeof sessionId==='string'&&/^[A-Za-z0-9_-]{1,128}$/.test(sessionId)){
    await checkpoint('startup-delete-attempt');
    try{await deleteSession(sessionId);deleted=true;await checkpoint('startup-delete-returned')}catch{}
  }
  try{if(await signalDriver())await checkpoint('startup-driver-signaled')}catch{signalOk=false}
  try{driverDone=await waitDriver()}catch{}
  if(driverDone){
    await checkpoint('startup-driver-closed');
    try{zero=await waitZero();if(zero)await checkpoint('startup-scope-zero')}catch{}
  }
  return deleted&&marksOk&&signalOk&&driverDone&&zero?'closed':'unknown';
}
// This routine owns only the two test drivers. App exit is requested and
// observed first; a failed or ambiguous step cannot qualify a cold reopen.
export async function settleOwnedDriver(ops){
  const trace={appAbsent:false,sessionDelete:'NOT_ATTEMPTED',deleteClass:'NOT_OBSERVED',deleteStatus:null,signal:'NOT_ATTEMPTED',driverExitObserved:false,driverExitCode:null,driverExitSignal:null,driverClose:false,stdoutEof:false,stderrEof:false,native:'UNKNOWN',recovery:'NOT_NEEDED',familyZero:false,postflight:'NOT_RUN',settlement:'UNKNOWN'};
  const ordinary=ops.ordinaryCapability?{stage:'PREVALIDATE',identity:'UNKNOWN',gesture:'NOT_ATTEMPTED',normalAppState:'UNKNOWN',finalAppState:'UNKNOWN',appRecovery:'NOT_ATTEMPTED',normalClose:'UNKNOWN',fixtureSettlement:'UNKNOWN',settingsRestore:'NOT_REQUIRED'}:null;
  const appState=value=>['ABSENT','EXITED','ZOMBIE','RUNNING','UNKNOWN'].includes(value)?value:'UNKNOWN';
  let failureObserved=false;const step=value=>{if(ordinary&&!failureObserved)ordinary.stage=value},failed=()=>{failureObserved=true};
  const safeSignal=value=>value===null?null:['SIGTERM','SIGKILL','SIGINT','SIGQUIT','SIGABRT','SIGSEGV','SIGPIPE','SIGHUP'].includes(value)?value:'OTHER';
  const update=()=>{
    const s=ops.state();trace.driverExitObserved=s.exitObserved===true;
    trace.driverExitCode=Number.isInteger(s.exitCode)&&s.exitCode>=0&&s.exitCode<=255?s.exitCode:null;
    trace.driverExitSignal=s.exitObserved?safeSignal(s.exitSignal):null;
    trace.driverClose=s.closeObserved===true&&s.exitObserved===true&&s.closeCode===s.exitCode&&s.closeSignal===s.exitSignal;
    trace.stdoutEof=s.stdoutEof===true;trace.stderrEof=s.stderrEof===true;
  };
  try{
    let closeFailure=null;
    try{
      await ops.closeApp(ordinary);
      if(ordinary){ordinary.normalAppState=appState(await ops.observeApp());ordinary.finalAppState=ordinary.normalAppState;if(ordinary.normalAppState!=='ABSENT')throw new CapabilityUnavailable('APP_CLOSE_UNKNOWN');ordinary.normalClose='PROVED'}
      trace.appAbsent=true;
    }catch(error){
      if(!ordinary)throw error;
      failed();closeFailure=error;ordinary.normalClose='UNKNOWN';
      try{ordinary.normalAppState=appState(await ops.observeApp())}catch{ordinary.normalAppState='UNKNOWN'}
      ordinary.finalAppState=ordinary.normalAppState;
      if(ordinary.identity==='VERIFIED'&&ordinary.normalAppState==='RUNNING'){
        try{ordinary.appRecovery=await ops.recoverApp()}catch{ordinary.appRecovery='UNKNOWN'}
        if(!['ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING'].includes(ordinary.appRecovery))ordinary.appRecovery='UNKNOWN';
        if(ordinary.appRecovery!=='UNKNOWN')try{ordinary.finalAppState=appState(await ops.waitApp())}catch{ordinary.finalAppState='UNKNOWN'}
      }
      if(ordinary.finalAppState!=='ABSENT'&&!['ZOMBIE','EXITED'].includes(ordinary.finalAppState))throw error;
      trace.appAbsent=ordinary.finalAppState==='ABSENT';
    }
    step('SESSION_DELETE');try{await ops.deleteSession();trace.sessionDelete='RETURNED'}catch(error){
      failed();
      const classification=error?.protocol?.classification,status=error?.protocol?.status;
      trace.sessionDelete=classification==='HTTP_ERROR'?'REJECTED':'UNKNOWN';
      if(['HTTP_ERROR','MALFORMED_JSON','INVALID_ENVELOPE','INVALID_STATUS','OVERSIZE','INCOMPLETE','TIMEOUT','TRANSPORT'].includes(classification))trace.deleteClass=classification;
      if(Number.isInteger(status)&&status>=100&&status<=599)trace.deleteStatus=status;
    }
    update();
    step('DRIVER_SIGNAL');if(trace.driverExitObserved)trace.signal='ALREADY_EXITED';
    else{try{trace.signal=(await ops.signalDriver())?'SENT':'NOT_SENT'}catch{failed();trace.signal='UNKNOWN'}}
    step('DRIVER_TERMINAL');
    await ops.waitDriver();update();trace.native=await ops.nativeState();
    if(trace.native==='PRESENT'&&(trace.signal==='SENT'||trace.driverExitObserved)){
      try{trace.recovery=await ops.recoverNative(trace.driverExitObserved)}catch{trace.recovery='UNKNOWN'}
      if(!['ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING'].includes(trace.recovery))trace.recovery='UNKNOWN';
      await ops.waitDriver();update();
    }
    if(trace.native==='PRESENT')trace.native=await ops.waitNative();
    update();
    if(ordinary&&!trace.appAbsent){try{ordinary.finalAppState=appState(await ops.waitApp())}catch{ordinary.finalAppState='UNKNOWN'}if(ordinary.finalAppState!=='ABSENT')throw closeFailure;trace.appAbsent=true}
    const terminal=trace.driverExitObserved&&((trace.driverExitCode!==null&&trace.driverExitSignal===null)||(trace.driverExitCode===null&&trace.driverExitSignal!==null));
    if(!terminal||!trace.driverClose||!trace.stdoutEof||!trace.stderrEof||trace.native!=='ABSENT'||trace.recovery==='UNKNOWN'||trace.signal==='UNKNOWN')throw new CapabilityUnavailable('DRIVER_CLOSE_UNKNOWN');
    step('FAMILY_BASELINE');trace.familyZero=await ops.waitZero();if(!trace.familyZero)throw new CapabilityUnavailable('DRIVER_CLOSE_UNKNOWN');
    step('CUSTODY_POSTFLIGHT');await ops.finalize();trace.postflight='PASS';
    trace.settlement=trace.recovery==='NOT_NEEDED'&&trace.sessionDelete==='RETURNED'&&trace.driverExitCode===0&&trace.signal!=='NOT_SENT'?'NORMAL':'DRIVER_RECOVERY';
    if(ordinary){ordinary.fixtureSettlement='CLOSED';if(closeFailure)throw closeFailure;step('COMPLETE')}
    return {rootExited:true,ownedProcessesZero:true,closeTrace:trace,...(ordinary?{ordinaryCloseTrace:{...ordinary,driver:trace}}:{})};
  }catch(error){
    try{update()}catch{/* Retain only the direct bounded state already available. */}
    const result=error instanceof CapabilityUnavailable?error:new CapabilityUnavailable('DRIVER_CLOSE_UNKNOWN');result.closeTrace=trace;if(ordinary)result.ordinaryCloseTrace={...ordinary,driver:trace};throw result;
  }
}
async function tree(root){
  const queue=[root],seen=new Set();
  while(queue.length){const pid=queue.shift();if(seen.has(pid))continue;seen.add(pid);
    let text;try{text=await readFile(`/proc/${pid}/task/${pid}/children`,'utf8')}catch(e){if(e.code==='ENOENT')continue;throw e}
    for(const p of text.trim().split(/\s+/).filter(Boolean)){const n=Number(p);if(Number.isSafeInteger(n)&&n>0)queue.push(n)}
  }return [...seen];
}
async function processInfo(pid){
  const exe=await readlink(`/proc/${pid}/exe`),status=await readFile(`/proc/${pid}/status`,'utf8'),stat=await readFile(`/proc/${pid}/stat`,'utf8');
  const field=n=>status.match(new RegExp(`^${n}:\\s*(.+)$`,'m'))?.[1]?.trim();
  const start=stat.slice(stat.lastIndexOf(')')+2).trim().split(/\s+/)[19];if(!/^\d+$/.test(start||''))fail('PROCESS_IDENTITY_UNAVAILABLE');
  return {pid,exe,net:await readlink(`/proc/${pid}/ns/net`),mnt:await readlink(`/proc/${pid}/ns/mnt`),
    uid:Number(field('Uid')?.split(/\s+/)[0]),ppid:Number(field('PPid')),caps:field('CapEff'),nnp:field('NoNewPrivs'),seccomp:field('Seccomp'),start};
}
async function allocateLoopbackPorts(){
  const servers=[createServer(),createServer()];
  try{
    const ports=await Promise.all(servers.map(server=>new Promise((resolve,reject)=>{
      server.once('error',reject);server.listen({host:'127.0.0.1',port:0,exclusive:true},()=>resolve(server.address().port));
    })));
    if(ports[0]===ports[1]||ports.some(p=>!Number.isSafeInteger(p)||p<1||p>65535))fail('LOOPBACK_PORT_UNAVAILABLE');
    return ports;
  }finally{await Promise.all(servers.map(server=>new Promise(resolve=>server.listening?server.close(()=>resolve()):resolve())))}
}
export function loopbackListenerInode(tcp,tcp6,port){
  const hex=port.toString(16).toUpperCase().padStart(4,'0');
  const rows=[...tcp.split('\n').slice(1).map(s=>({line:s,family:4})),...tcp6.split('\n').slice(1).map(s=>({line:s,family:6}))]
    .map(x=>({...x,fields:x.line.trim().split(/\s+/)})).filter(x=>x.fields[1]?.endsWith(':'+hex)&&x.fields[3]==='0A');
  if(rows.length!==1||rows[0].family!==4||rows[0].fields[1]!==`0100007F:${hex}`||!/^\d+$/.test(rows[0].fields[9]||''))fail('LOOPBACK_LISTENER_UNAVAILABLE');
  return rows[0].fields[9];
}
export function sameListenerReceipts(a,b){
  if(a===null&&b===null)return true;
  if(!Array.isArray(a)||!Array.isArray(b)||a.length!==2||b.length!==2)return false;
  return a.every((x,i)=>x&&b[i]&&Number.isSafeInteger(x.pid)&&x.pid>0&&/^\d+$/.test(x.start||'')&&/^\d+$/.test(x.inode||'')&&x.pid===b[i].pid&&x.start===b[i].start&&x.inode===b[i].inode);
}
async function ownedLoopbackListeners(driverPid,driverPort,nativePort,nativeSha,nativeSnapshot=null){
  const processes=[];for(const pid of await tree(driverPid)){try{processes.push(await processInfo(pid))}catch(e){if(e.code!=='ENOENT')throw e}}
  const nativePath=await realpath('/usr/bin/WebKitWebDriver'),native=processes.filter(p=>p.exe===nativePath);
  if(native.length!==1)fail('NATIVE_DRIVER_IDENTITY_UNAVAILABLE');
  if(nativeSnapshot)await verifyExecutableSnapshot(nativeSnapshot,native[0].pid);
  else if(await hash(`/proc/${native[0].pid}/exe`)!==nativeSha)fail('NATIVE_DRIVER_IDENTITY_UNAVAILABLE');
  const driver=processes.find(p=>p.pid===driverPid);if(!driver)fail('DRIVER_IDENTITY_UNAVAILABLE');
  const [tcp,tcp6]=await Promise.all(['tcp','tcp6'].map(n=>readFile(`/proc/${driverPid}/net/${n}`,'utf8')));
  const receipts=[];
  for(const [port,owner] of [[driverPort,driver],[nativePort,native[0]]]){
    const inode=loopbackListenerInode(tcp,tcp6,port),links=await Promise.all((await readdir(`/proc/${owner.pid}/fd`)).map(async n=>{try{return await readlink(`/proc/${owner.pid}/fd/${n}`)}catch(e){if(e.code==='ENOENT')return '';throw e}}));
    if(!links.includes(`socket:[${inode}]`)||await processStart(owner.pid)!==owner.start)fail('LOOPBACK_OWNER_UNAVAILABLE');
    receipts.push({pid:owner.pid,start:owner.start,inode});
  }
  return receipts;
}
async function windowFor(pid){
  const {stdout}=await exec('/usr/bin/xdotool',['search','--onlyvisible','--pid',String(pid)],{timeout:3000,maxBuffer:4096});
  const ids=stdout.trim().split(/\s+/).filter(Boolean);if(ids.length!==1||!/^\d+$/.test(ids[0]))fail('WINDOW_ID_UNAVAILABLE');return ids[0];
}
async function foreground(id){const {stdout}=await exec('/usr/bin/xdotool',['getwindowfocus'],{timeout:3000,maxBuffer:256});return stdout.trim()===id}
async function activeWindow(id){const {stdout}=await exec('/usr/bin/xdotool',['getactivewindow'],{timeout:3000,maxBuffer:256});return stdout.trim()===id}
async function physicalProof(pid,id,work,stage){
  try{const {stdout}=await exec('/usr/bin/python3',[join(work,'fixture','x11-proof.py'),id,String(pid),'--topology-diagnostic','--client-painted'],{timeout:5000,maxBuffer:1024});return JSON.parse(stdout)}
  catch(error){const detail=parseX11Diagnostic(error?.stderr,stage);x11Failure(detail.stage,detail.phase,detail.topology)}
}
async function capturePhysicalX11(pid,id,work,onCaptured=()=>{},{passive=false}={}){
  if(!passive&&(!await foreground(id)||!await activeWindow(id)))x11Failure('foreground-before');
  const before=await physicalProof(pid,id,work,'proof-before');
  if(!['owned-client-composited','owned-content-child'].includes(before?.mode)||!Number.isSafeInteger(before?.x)||!Number.isSafeInteger(before?.y)||!Number.isSafeInteger(before?.width)||!Number.isSafeInteger(before?.height)||before.x<0||before.y<0||before.width<1||before.height<1||before.width>4096||before.height>4096)x11Failure('geometry','GEOMETRY');
  let png;try{({stdout:png}=await exec('/usr/bin/import',['-window','root','-crop',`${before.width}x${before.height}+${before.x}+${before.y}`,'+repage','-depth','8','PNG32:-'],{timeout:5000,maxBuffer:12*1024*1024,encoding:'buffer'}));onCaptured()}catch{x11Failure('capture')}
  const after=await physicalProof(pid,id,work,'proof-after');
  if(JSON.stringify(before)!==JSON.stringify(after))x11Failure('proof-changed');
  if(!passive&&(!await foreground(id)||!await activeWindow(id)))x11Failure('foreground-after');
  return {png,geometry:before,compositor:before.mode};
}
// Review-only sampling never activates the window. Every retained candidate
// still carries the full before/after X11 ownership and visibility proof.
export async function armMotionStartupSampler({baseline,sample,clock=()=>performance.now(),pause=delay}){
  let empty=false;try{empty=await baseline()===true}catch{}
  if(!empty)return {stop:async()=>({armedBeforeLaunch:false,attempts:0,candidates:[]})};
  const armedAt=clock();let deadline=armedAt+15000,attempts=0,stopping=false;const candidates=[];
  const counts={APP_UNAVAILABLE:0,WINDOW_UNAVAILABLE:0,VISIBILITY_UNAVAILABLE:0,IDENTITY_UNAVAILABLE:0,UNAVAILABLE:0,ELIGIBLE:0,POST_IDENTITY_MISMATCH:0,POST_GEOMETRY_MISMATCH:0};
  const task=(async()=>{
    while(attempts<120&&candidates.length<3&&clock()<deadline){
      attempts++;let result;try{result=await sample()}catch{/* A failed observation is not an eligible sample. */}
      const classification=Object.hasOwn(counts,result?.classification)?result.classification:'UNAVAILABLE';
      if(classification==='ELIGIBLE'&&result?.candidate)candidates.push(result.candidate);
      else if(classification==='ELIGIBLE'){counts.UNAVAILABLE++;continue}
      counts[classification]++;
      if(candidates.length<3&&clock()<deadline)await pause(50);
    }
  })();
  return {async stop({graceMs=2000}={}){
    if(stopping)fail('STARTUP_SAMPLE_UNAVAILABLE');stopping=true;
    if(!Number.isFinite(graceMs)||graceMs<0||graceMs>2000)fail('STARTUP_SAMPLE_UNAVAILABLE');
    deadline=Math.min(deadline,clock()+graceMs);await task;
    return {armedBeforeLaunch:true,attempts,counts,candidates};
  }};
}
// The sampler starts before the session request and is always drained before
// the normal process inventory. It never activates a window or injects input.
export async function armStartupSampler({baseline,sample,clock=()=>performance.now(),pause=delay}){
  let empty=false;try{empty=await baseline()===true}catch{}
  if(!empty)return {stop:async()=>null};
  const armedAt=clock();let stopped=false,found=null,attempts=0;
  const task=(async()=>{
    while(!stopped&&attempts<120&&clock()-armedAt<15000){
      attempts++;const started=clock();let value;
      try{value=await sample()}catch{/* An unattributed or obscured sample is unavailable. */}
      const ended=clock();
      if(value&&Number.isFinite(started)&&Number.isFinite(ended)&&started>=armedAt&&ended>=started&&ended-armedAt<=30000){found=value;break}
      if(!stopped)await pause(50);
    }
  })();
  return {async stop(){stopped=true;await task;return found}};
}
export function matchesStartupSample(sample,{appPid,appStart,inode,windowId,requestAt,returnedAt}){
  return !!sample&&sample.pid===appPid&&sample.start===appStart&&sample.inode===inode&&sample.windowId===windowId&&Number.isSafeInteger(sample.sampleCount)&&sample.sampleCount>=1&&sample.sampleCount<=8&&[sample.sampleStarted,sample.sampleEnded,requestAt,returnedAt].every(Number.isFinite)&&returnedAt>=requestAt&&sample.sampleStarted>=requestAt&&sample.sampleEnded>=sample.sampleStarted&&sample.sampleEnded-requestAt<=30000;
}
// Reclassify only the independently rejected candidates; later samples retain
// their original order and never become a claim about the earliest paint.
export function filterMotionStartupCandidates(batch,predicate,reason){
  if(!batch||!Array.isArray(batch.candidates)||!batch.counts||typeof predicate!=='function'||!['POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'].includes(reason)||batch.counts.ELIGIBLE!==batch.candidates.length||!Number.isSafeInteger(batch.counts[reason])||batch.counts[reason]<0)fail('STARTUP_SAMPLE_UNAVAILABLE');
  const counts={...batch.counts},candidates=[];
  for(const sample of batch.candidates){if(predicate(sample))candidates.push(sample);else{counts.ELIGIBLE--;counts[reason]++}}
  return {...batch,counts,candidates};
}
async function waitUntil(fn,ms){const end=performance.now()+ms;let last;while(performance.now()<end){try{last=await fn();if(last)return last}catch(e){if(e?.code==='OFFLINE_DIAGNOSTIC_CAPTURED')throw e;last=e}await delay(100)}if(last instanceof Error)throw last;fail('OWNED_WAIT_TIMEOUT')}
async function restrictedNetwork(pid,requireLoopback=false){
  try {
    const [dev,v4,v6]=await Promise.all(['dev','route','ipv6_route'].map(n=>readFile(`/proc/${pid}/net/${n}`,'utf8')));
    const interfaces=dev.split('\n').slice(2).filter(Boolean).map(s=>s.split(':')[0].trim());
    if(interfaces.some(n=>n!=='lo')||(requireLoopback&&(interfaces.length!==1||interfaces[0]!=='lo')))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
    if(v4.trim().split('\n').slice(1).filter(Boolean).some(line=>line.trim().split(/\s+/)[0]!=='lo'))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
    if(v6.trim().split('\n').filter(Boolean).some(line=>line.trim().split(/\s+/).at(-1)!=='lo'))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
  } catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('RENDERER_NETWORK_READBACK_UNAVAILABLE')}
}
async function socketTables(pid){
  const [table,...rest]=await Promise.all(['unix','tcp','tcp6','udp','udp6','netlink'].map(n=>readFile(`/proc/${pid}/net/${n}`,'utf8')));
  const netlink=rest.pop().trim().split('\n'),header=netlink.shift().trim().split(/\s+/),inodeIndex=header.indexOf('Inode');
  if(inodeIndex<0)fail('SOCKET_TABLE_UNAVAILABLE');
  return {unix:new Map(table.split('\n').slice(1).filter(Boolean).map(line=>{const p=line.trim().split(/\s+/);return [p[6],p[7]||'']})),
    inet:new Set(rest.flatMap(t=>t.split('\n').slice(1).filter(Boolean).map(s=>s.trim().split(/\s+/)[9]))),
    netlink:new Set(netlink.filter(Boolean).map(s=>s.trim().split(/\s+/)[inodeIndex]))};
}
async function checkSocketPaths(pid,outer,role){
  try {
    if(await processStart(outer.pid)!==outer.start||await readlink(`/proc/${outer.pid}/ns/net`)!==outer.net)fail('SOCKET_OUTER_SCOPE_UNAVAILABLE');
    const [current,other]=await Promise.all([socketTables(pid),socketTables(outer.pid)]);
    const names=await readdir(`/proc/${pid}/fd`);if(names.length>4096)fail('SOCKET_DIAGNOSTIC_LIMIT');
    const counts={currentUnix:0,currentInet:0,currentNetlink:0,outerUnix:0,outerInet:0,outerNetlink:0,unmatched:0};
    let rejected=false;
    for(const name of names){
      let link;try{link=await readlink(`/proc/${pid}/fd/${name}`)}catch(e){if(e.code==='ENOENT')continue;throw e}
      const m=/^socket:\[(\d+)\]$/.exec(link);if(!m)continue;
      const inode=m[1];
      if(current.unix.has(inode))counts.currentUnix++;
      else if(current.inet.has(inode))counts.currentInet++;
      else if(current.netlink.has(inode)){counts.currentNetlink++;rejected=true}
      else if(other.unix.has(inode)){counts.outerUnix++;rejected=true}
      else if(other.inet.has(inode)){counts.outerInet++;rejected=true}
      else if(other.netlink.has(inode)){counts.outerNetlink++;rejected=true}
      else{counts.unmatched++;rejected=true}
      const path=current.unix.get(inode);if(path&& !path.startsWith('@')&&!path.startsWith('/tmp/')&&!path.startsWith('/run/'))fail('BROKER_SOCKET_UNAVAILABLE');
    }
    if(await processStart(outer.pid)!==outer.start||await readlink(`/proc/${outer.pid}/ns/net`)!==outer.net)fail('SOCKET_OUTER_SCOPE_UNAVAILABLE');
    if(rejected){const error=new CapabilityUnavailable('SOCKET_IDENTITY_UNAVAILABLE');error.socketDiagnostic={phase:'family-audit',role,counts};throw error}
    // Offline acceptance is held until every socket and broker peer is proven.
    fail('OFFLINE_SOCKET_PROOF_HELD');
  }catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('BROKER_SOCKET_READBACK_UNAVAILABLE')}
}
async function verifyAuxiliary(entry,work,netId,outer,mode){
  const args=['/usr/bin/python3',join(work,'fixture','db.py'),'lock',join(work,'profiles','core','data','com.ejupilabs.kareero','goals.sqlite3')];
  if(entry.child.exitCode!==null||entry.child.signalCode!==null||entry.closed)fail('LOCK_HELPER_LIFECYCLE_UNKNOWN');
  const p=await processInfo(entry.pid),cmd=(await readFile(`/proc/${entry.pid}/cmdline`,'utf8')).split('\0');
  if(cmd.at(-1)==='')cmd.pop();
  if(p.start!==entry.start||p.ppid!==process.pid||p.uid!==process.getuid()||p.exe!==await realpath('/usr/bin/python3')||p.net!==netId||p.nnp!=='1'||!/^0+$/.test(p.caps||'')||JSON.stringify(cmd)!==JSON.stringify(args))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
  if(mode==='offline-acceptance'){
    await restrictedNetwork(entry.pid,true);
    if((await processEnv(entry.pid)).some(x=>/^(?:https?_proxy|all_proxy|no_proxy|gio_use_proxy_resolver)=/i.test(x)))fail('PROXY_CONFIGURED');
  }else await checkSocketPaths(entry.pid,outer,'lock-helper');
  return p;
}
async function verifyProxyMode(env){
  let stdout;try{({stdout}=await exec('/usr/bin/gsettings',['get','org.gnome.system.proxy','mode'],{env,timeout:4000,maxBuffer:128}))}catch{fail('PROXY_SETTINGS_UNAVAILABLE')}
  if(stdout.trim()!=="'none'")fail('PROXY_CONFIGURED');
}
export function validateAcceptanceObservation(observation,entries){
  const roles=['driver','app','network','renderer','other'],keys=['processes','routeRestricted','routeNonloopback','sameNet','differentNet','currentUnix','outerUnix','currentInet','outerInet','currentNetlink','outerNetlink','unmatched','peerOwned','peerUnknown'];
  if(!observation||observation.schema!=='offline-route-observer-v1'||!['AVAILABLE','UNAVAILABLE'].includes(observation.peerDiagnostic)||!['NONLOOPBACK_OBSERVED','NONE_OBSERVED','UNKNOWN'].includes(observation.inetExposure)||!observation.roles||Object.keys(observation.roles).sort().join()!==[...roles].sort().join()||!Array.isArray(entries))fail('OFFLINE_CHECK_UNAVAILABLE');
  for(const role of roles){
    const c=observation.roles[role],expected=entries.filter(e=>e.role===role).length;
    if(!c||Object.keys(c).sort().join()!==[...keys].sort().join()||keys.some(k=>!Number.isSafeInteger(c[k])||c[k]<0||c[k]>4096)||c.processes!==expected||c.processes!==c.routeRestricted+c.routeNonloopback||c.processes!==c.sameNet+c.differentNet||c.peerOwned+c.peerUnknown!==c.currentUnix+c.outerUnix)fail('OFFLINE_CHECK_UNAVAILABLE');
    if(c.routeNonloopback)fail('EXTERNAL_ROUTE_OBSERVED');
  }
  const unmatched=roles.reduce((n,role)=>n+observation.roles[role].unmatched,0);
  if(observation.inetExposure==='NONE_OBSERVED'&&unmatched)fail('OFFLINE_CHECK_UNAVAILABLE');
  return observation.inetExposure;
}
async function audit(driverPid,artifact,expectedSha,netId,baseline,auxiliary,work,mode,ports,nativeSha,custody,driver,driverSha,fastState=null){
  const info=[];for(const pid of await tree(driverPid)){try{info.push(await processInfo(pid))}catch(e){if(e.code!=='ENOENT')throw e}}
  const current=await namespaceInventory(),members=new Map(info.map(p=>[p.pid,p.start]));
  const outer=info.find(p=>p.pid===driverPid);
  if(!outer||outer.net!==netId)fail('SOCKET_OUTER_SCOPE_UNAVAILABLE');
  if(outer.exe!==driver)fail('DRIVER_IDENTITY_UNAVAILABLE');
  if(fastState)await verifyExecutableSnapshot(fastState.driver,driverPid);
  else if(await hash(driver)!==driverSha||await hash(`/proc/${driverPid}/exe`)!==driverSha)fail('DRIVER_IDENTITY_UNAVAILABLE');
  if(await processStart(driverPid)!==outer.start)fail('DRIVER_IDENTITY_UNAVAILABLE');
  const driverEnv=await processEnv(driverPid);
  if(driverEnv.some(x=>x.startsWith('WEBKIT_FORCE_SANDBOX=')||x.startsWith('WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS='))||await processStart(driverPid)!==outer.start)fail('DRIVER_ENV_UNAVAILABLE');
  const auxiliaries=[];
  for(const entry of auxiliary.values()){
    if(current.get(entry.pid)!==entry.start)fail('LOCK_HELPER_LIFECYCLE_UNKNOWN');
    auxiliaries.push(await verifyAuxiliary(entry,work,netId,outer,mode));
  }
  requireAccountedMembers(current,baseline,members,auxiliary);
  const apps=info.filter(x=>x.exe===artifact);if(apps.length!==1)fail('APP_IDENTITY_UNAVAILABLE');
  if(fastState)await verifyExecutableSnapshot(fastState.app,apps[0].pid);
  else if(await hash(artifact)!==expectedSha||await hash(`/proc/${apps[0].pid}/exe`)!==expectedSha)fail('APP_IDENTITY_UNAVAILABLE');
  const appEnv=await processEnv(apps[0].pid);
  const flags=appEnv.filter(x=>x.startsWith('WEBKIT_FORCE_SANDBOX='));
  if(flags.length!==1||flags[0]!=='WEBKIT_FORCE_SANDBOX=1'||appEnv.some(x=>x.startsWith('WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS='))||await processStart(apps[0].pid)!==apps[0].start)fail('APP_ENV_UNAVAILABLE');
  let library,librarySha='1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb';
  if(mode==='ordinary'){
    if(!custody)fail('WEBKIT_CUSTODY_UNAVAILABLE');await custody.check();library=custody.path;
  }else{
    await verifyWebkitPackages();library=await realpath('/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0');
    let libraryOwner;try{({stdout:libraryOwner}=await exec('/usr/bin/dpkg-query',['-S',library],{timeout:3000,maxBuffer:4096}))}catch{fail('WEBKIT_LIBRARY_UNAVAILABLE')}
    if(![`libwebkit2gtk-4.1-0: ${library}`,`libwebkit2gtk-4.1-0:amd64: ${library}`].includes(libraryOwner.trim())||await hash(library)!==librarySha)fail('WEBKIT_LIBRARY_UNAVAILABLE');
  }
  const mappings=(await processFile(apps[0].pid,'maps',2097152)).toString('utf8');
  if(!(mode==='ordinary'?hasMappedLibraryIdentity(mappings,library,custody.dev,custody.ino):hasMappedLibrary(mappings,library))||await processStart(apps[0].pid)!==apps[0].start||await readlink(`/proc/${apps[0].pid}/exe`)!==artifact)fail('WEBKIT_LIBRARY_UNAVAILABLE');
  if(mode==='ordinary')await custody.check();else if(await hash(library)!==librarySha)fail('WEBKIT_LIBRARY_UNAVAILABLE');
  const web=info.filter(x=>['WebKitWebProcess','WebKitNetworkProcess'].includes(basename(x.exe)));
  if(!web.some(x=>basename(x.exe)==='WebKitWebProcess')||!web.some(x=>basename(x.exe)==='WebKitNetworkProcess'))fail('WEBKIT_FAMILY_UNAVAILABLE');
  for(const p of web){
    if(fastState){
      const saved=fastState.web.get(p.pid);if(!saved||saved.start!==p.start||saved.exe!==p.exe)fail('WEBKIT_IDENTITY_CHANGED');
      await verifyExecutableSnapshot(saved.snapshot,p.pid);p.sha256=saved.sha256;
    }else{
      let packageLine;try{({stdout:packageLine}=await exec('/usr/bin/dpkg-query',['-S',p.exe],{timeout:3000,maxBuffer:4096}))}catch{fail('WEBKIT_PACKAGE_UNAVAILABLE')}
      if(!/^libwebkit2gtk-4\.1-0(?::amd64)?: /.test(packageLine))fail('WEBKIT_PACKAGE_UNAVAILABLE');
      p.sha256=await hash(`/proc/${p.pid}/exe`);
    }
    if(basename(p.exe)==='WebKitWebProcess'){
      const values=await processEnv(p.pid),force=values.filter(x=>x.startsWith('WEBKIT_FORCE_SANDBOX='));
      if(force.length!==1||force[0]!=='WEBKIT_FORCE_SANDBOX=1'||values.some(x=>x.startsWith('WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=')))fail('WEBKIT_ENV_UNAVAILABLE');
    }
    if(await processStart(p.pid)!==p.start)fail('WEBKIT_IDENTITY_CHANGED');
  }
  // Audit the entire observed driver descendant tree, not just named WebKit
  // processes. A child may be more restricted than the outer namespace.
  for(const p of info){
    if(p.uid!==process.getuid()||p.nnp!=='1'||!/^0+$/.test(p.caps||''))fail('PROCESS_BOUNDARY_UNAVAILABLE');
    if(mode==='offline-diagnostic'||mode==='offline-acceptance'){
      await restrictedNetwork(p.pid,mode==='offline-acceptance');
      if(mode==='offline-acceptance'&&(await processEnv(p.pid)).some(x=>/^(?:https?_proxy|all_proxy|no_proxy|gio_use_proxy_resolver)=/i.test(x)))fail('PROXY_CONFIGURED');
    }else if(mode==='offline'){
      if((p.pid===apps[0].pid||basename(p.exe)==='WebKitNetworkProcess')&&p.net!==netId)fail('PROCESS_NETWORK_SCOPE_MISMATCH');
      if(p.net!==netId)await restrictedNetwork(p.pid);
      const role=p.pid===driverPid?'driver':p.pid===apps[0].pid?'app':basename(p.exe)==='WebKitNetworkProcess'?'network':basename(p.exe)==='WebKitWebProcess'?'renderer':'other';
      await checkSocketPaths(p.pid,outer,role);
    }
  }
  const listeners=['ordinary','offline-diagnostic','offline-acceptance'].includes(mode)?await ownedLoopbackListeners(driverPid,ports[0],ports[1],nativeSha,fastState?.native):null;
  // seccomp and a separate mount namespace are positive evidence, not a claim
  // that all possible WebKit sandbox policies were independently audited.
  if(web.filter(p=>basename(p.exe)==='WebKitWebProcess').some(p=>p.seccomp!=='2'||p.mnt===apps[0].mnt))fail('WEBKIT_SANDBOX_UNAVAILABLE');
  if(mode==='offline-diagnostic'){
    const entries=info.map(p=>({pid:p.pid,start:p.start,role:p.pid===driverPid?'driver':p.pid===apps[0].pid?'app':basename(p.exe)==='WebKitNetworkProcess'?'network':basename(p.exe)==='WebKitWebProcess'?'renderer':'other'}));
    let observation;try{const {stdout}=await exec('/usr/bin/python3',[join(work,'fixture','offline-observer.py'),JSON.stringify(entries),String(driverPid)],{timeout:5000,maxBuffer:16384});observation=JSON.parse(stdout)}catch{fail('OFFLINE_OBSERVER_UNAVAILABLE')}
    if(observation?.schema!=='offline-route-observer-v1')fail('OFFLINE_OBSERVER_UNAVAILABLE');
    const error=new CapabilityUnavailable('OFFLINE_DIAGNOSTIC_CAPTURED');error.socketObservation=observation;throw error;
  }
  return {app:apps[0],web,driverStart:outer.start,listeners,family:[...info,...auxiliaries]};
}
export function createOwnerFactory({artifact,driver,work,artifactSha256,driverSha256,nativeDriverSha256,networkId,media,mode='offline',observeStartup=false}){
  const profiles=new Map();let active=false,launchCount=0;
  return async function openOwner({scenario,startupMotion}){
    if(!allowedScenario.test(scenario||''))fail('SCENARIO_INVALID','not-launched');
    if(!['system','reduce'].includes(startupMotion))fail('STARTUP_MOTION_UNAVAILABLE','not-launched');
    if(startupMotion==='reduce'&&(mode!=='ordinary'||scenario!=='reduced-startup'||!media?.controller))fail('STARTUP_MOTION_UNAVAILABLE','not-launched');
    if(active)fail('PRIOR_OWNER_ACTIVE','not-launched');
    if(await hash(artifact)!==artifactSha256)fail('ARTIFACT_CHANGED','not-launched');
    if(await hash(driver)!==driverSha256)fail('DRIVER_CHANGED','not-launched');
    if(!['ordinary','offline','offline-diagnostic','offline-acceptance'].includes(mode))fail('MODE_INVALID','not-launched');
    let profile=profiles.get(scenario);
    if(!profile){await mkdir(join(work,'profiles'),{recursive:true,mode:0o700});profile=join(work,'profiles',scenario);await mkdir(profile,{mode:0o700});for(const n of ['home','data','config','cache','runtime'])await mkdir(join(profile,n),{mode:0o700});profiles.set(scenario,profile)}
    const env={PATH:'/usr/bin:/bin',HOME:join(profile,'home'),XDG_DATA_HOME:join(profile,'data'),XDG_CONFIG_HOME:join(profile,'config'),XDG_CACHE_HOME:join(profile,'cache'),XDG_RUNTIME_DIR:join(profile,'runtime'),DISPLAY:process.env.DISPLAY,XAUTHORITY:process.env.XAUTHORITY,DBUS_SESSION_BUS_ADDRESS:process.env.DBUS_SESSION_BUS_ADDRESS};
    if(!env.DISPLAY||!env.XAUTHORITY||!env.DBUS_SESSION_BUS_ADDRESS)fail('DISPLAY_OR_SESSION_UNAVAILABLE','not-launched');
    if(mode==='offline-acceptance')await verifyProxyMode(env);
    if(++launchCount>16)fail('LAUNCH_LIMIT','not-launched');
    const phase=name=>progress(`owner-${String(launchCount).padStart(2,'0')}-${scenario}-${name}`);
    await phase('start');
    const ports=['ordinary','offline-diagnostic','offline-acceptance'].includes(mode)?await allocateLoopbackPorts():[4444,4445];
    const baseline=await namespaceInventory();
    if(mode==='ordinary')await requireUnprivilegedInventory(baseline);
    await phase('baseline-ready');
    const auxiliary=new Map();
    let settingsDirty=false,startupMotionSetup;
    async function restoreSettings(){if(settingsDirty){if(!media?.controller||!(await media.controller.reset())?.restored)fail('XSETTINGS_RESTORE_UNKNOWN');settingsDirty=false}}
    if(startupMotion==='reduce'){
      settingsDirty=true;
      try{await media.controller.set('prefers-reduced-motion','reduce');startupMotionSetup={source:'gtk-xsettings',readbackBeforeLaunch:true}}
      catch{try{await restoreSettings()}catch{active=true;fail('XSETTINGS_RESTORE_UNKNOWN','unknown')}fail('STARTUP_MOTION_UNAVAILABLE','not-launched')}
    }
    active=true;
    const child=spawn(driver,['--port',String(ports[0]),'--native-port',String(ports[1]),'--native-host','127.0.0.1','--native-driver','/usr/bin/WebKitWebDriver'],{env,stdio:['ignore','pipe','pipe']});
    const spawned=new Promise(resolve=>{child.once('spawn',()=>resolve(true));child.once('error',()=>resolve(false))});
    let exited=false,closed=false,stdoutEof=false,stderrEof=false,exitCode=null,exitSignal=null,closeCode=null,closeSignal=null;
    child.on('error',()=>{});child.once('exit',(code,signal)=>{exited=true;exitCode=code;exitSignal=signal});
    const close=new Promise(resolve=>child.once('close',(code,signal)=>{closed=true;closeCode=code;closeSignal=signal;resolve()}));
    let logBytes=0;for(const [stream,mark] of [[child.stdout,()=>stdoutEof=true],[child.stderr,()=>stderrEof=true]]){stream.on('data',b=>{logBytes+=b.length});stream.once('end',mark)}
    let appPid,windowId,sessionId,targetId,custody,wrapperStart=null,wrapperInode=null;const pendingHelpers=new Set();
    async function signalHelper(args){
      const helper=spawn('/usr/bin/python3',[join(work,'fixture','driver-settle.py'),...args],{env,stdio:['ignore','pipe','pipe']});pendingHelpers.add(helper);
      let helperExit=false,helperClose=false,helperCode=null,helperSignal=null,closeCode=null,closeSignal=null,outEof=false,errEof=false,overflow=false,out='',outBytes=0,errBytes=0;
      helper.on('error',()=>{});helper.once('exit',(code,signal)=>{helperExit=true;helperCode=code;helperSignal=signal});
      const done=new Promise(resolve=>helper.once('close',(code,signal)=>{helperClose=true;closeCode=code;closeSignal=signal;resolve()}));
      helper.stdout.on('data',b=>{outBytes+=b.length;if(outBytes>512)overflow=true;else out+=b.toString('utf8')});helper.stdout.once('end',()=>outEof=true);
      helper.stderr.on('data',b=>{errBytes+=b.length;if(errBytes>512)overflow=true});helper.stderr.once('end',()=>errEof=true);
      let timer;try{await Promise.race([done,new Promise(resolve=>{timer=setTimeout(resolve,7000)})])}finally{clearTimeout(timer)}
      if(!helperExit||!helperClose||helperCode!==0||helperSignal!==null||closeCode!==helperCode||closeSignal!==helperSignal||!outEof||!errEof||overflow)fail('DRIVER_SIGNAL_HELPER_UNKNOWN');
      let value;try{value=JSON.parse(out)}catch{fail('DRIVER_SIGNAL_HELPER_UNKNOWN')}
      if(!value||Object.keys(value).join()!=='result'||!['ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING','IDENTITY_UNKNOWN','UNAVAILABLE'].includes(value.result))fail('DRIVER_SIGNAL_HELPER_UNKNOWN');
      pendingHelpers.delete(helper);return value.result;
    }
    async function signalWrapper(){
      if(!wrapperStart||!wrapperInode)fail('DRIVER_IDENTITY_UNAVAILABLE');
      const outcome=await signalHelper(['--wrapper',String(child.pid),wrapperStart,wrapperInode,String(process.pid),driver,driverSha256]);
      if(['SIGNALED_EXITED','SIGNALED_PENDING'].includes(outcome))return true;
      if(['ALREADY_ABSENT','ALREADY_EXITED'].includes(outcome))return false;
      fail('DRIVER_SIGNAL_UNKNOWN');
    }
    try{
      if(!await spawned)fail('DRIVER_SPAWN_FAILED');wrapperStart=await processStart(child.pid);wrapperInode=(await stat(`/proc/${child.pid}`,{bigint:true})).ino.toString();if(wrapperInode==='0'||await processStart(child.pid)!==wrapperStart)fail('DRIVER_IDENTITY_UNAVAILABLE');await phase('driver-spawned');
      await waitUntil(async()=>{if(exited)fail('DRIVER_EXITED');if(['ordinary','offline-diagnostic','offline-acceptance'].includes(mode))await ownedLoopbackListeners(child.pid,ports[0],ports[1],nativeDriverSha256);try{await request(ports[0],'GET','/status');return true}catch{return false}},10000);
      await phase('driver-ready');
      if(mode==='ordinary')custody=await prepareLibraryCustody();
      await phase('session-request');
      let sampler=null,startupSample=null,startupCandidates=null,created,sessionRequestAt,sessionReturnedAt;
      if(observeStartup&&mode==='ordinary'&&scenario==='reduced-startup'&&startupMotion==='reduce'){
        let sampleCount=0;
        const verifyWrapper=async()=>{
          const p=await processInfo(child.pid),inode=(await stat(`/proc/${child.pid}`,{bigint:true})).ino.toString();
          if(p.start!==wrapperStart||inode!==wrapperInode||p.ppid!==process.pid||p.uid!==process.getuid()||p.exe!==driver||p.net!==networkId||await readlink(`/proc/${child.pid}/ns/pid`)!==await readlink('/proc/self/ns/pid')||await hash(`/proc/${child.pid}/exe`)!==driverSha256)fail('DRIVER_IDENTITY_UNAVAILABLE');
        };
        const descendants=async()=>{const ids=await tree(child.pid);if(ids.length>256)fail('PID_INVENTORY_UNAVAILABLE');const result=[];for(const pid of ids){const p=await processInfo(pid);if(await processStart(pid)!==p.start)fail('PID_INVENTORY_UNAVAILABLE');result.push(p)}return result};
        const review=observeStartup==='review';
        sampler=await (review?armMotionStartupSampler:armStartupSampler)({
          baseline:async()=>{await verifyWrapper();const a=await descendants(),b=await descendants();await verifyWrapper();return !a.some(p=>p.exe===artifact)&&!b.some(p=>p.exe===artifact)&&JSON.stringify(a.map(p=>[p.pid,p.start]).sort())===JSON.stringify(b.map(p=>[p.pid,p.start]).sort())},
          sample:async()=>{
            if(sampleCount>=(review?3:8))return null;
            await verifyWrapper();const matches=(await descendants()).filter(p=>p.exe===artifact&&p.uid===process.getuid()&&p.net===networkId);
            if(matches.length!==1)return review?{classification:'APP_UNAVAILABLE'}:null;
            const app=matches[0],inode=(await stat(`/proc/${app.pid}`,{bigint:true})).ino.toString();if(inode==='0'||await hash(`/proc/${app.pid}/exe`)!==artifactSha256||await processStart(app.pid)!==app.start)return review?{classification:'IDENTITY_UNAVAILABLE'}:null;
            let id;try{id=await windowFor(app.pid)}catch{return review?{classification:'WINDOW_UNAVAILABLE'}:null}
            if(!review&&(!await foreground(id)||!await activeWindow(id)))return null;
            const sampleStarted=performance.now();let physical;try{physical=await capturePhysicalX11(app.pid,id,work,()=>{if(!review)sampleCount++},{passive:review})}catch(error){if(review)return {classification:'VISIBILITY_UNAVAILABLE'};throw error}const sampleEnded=performance.now();
            const after=await processInfo(app.pid);await verifyWrapper();
            if(after.start!==app.start||after.exe!==artifact||after.uid!==process.getuid()||after.net!==networkId||(await stat(`/proc/${app.pid}`,{bigint:true})).ino.toString()!==inode||await hash(`/proc/${app.pid}/exe`)!==artifactSha256||!(await tree(child.pid)).includes(app.pid))return review?{classification:'IDENTITY_UNAVAILABLE'}:null;
            if(review)sampleCount++;
            const candidate={pid:app.pid,start:app.start,inode,windowId:id,physical,sampleStarted,sampleEnded,sampleCount};
            return review?{classification:'ELIGIBLE',candidate}:candidate;
          }
        });
      }
      sessionRequestAt=performance.now();
      try{created=await request(ports[0],'POST','/session',{capabilities:{alwaysMatch:{browserName:'wry','tauri:options':{application:artifact,args:[]}}}},30000);sessionReturnedAt=performance.now()}finally{if(sampler){if(observeStartup==='review')startupCandidates=await sampler.stop({graceMs:sessionReturnedAt===undefined?0:2000});else startupSample=await sampler.stop()}}
      const sessionRequestMs=sessionReturnedAt-sessionRequestAt;
      sessionId=created?.sessionId;if(typeof sessionId!=='string'||!/^[A-Za-z0-9_-]{1,128}$/.test(sessionId))fail('DRIVER_SESSION_UNAVAILABLE');
      await phase('session-created');
      const initialAuditAt=performance.now();
      const scope=await waitUntil(()=>audit(child.pid,artifact,artifactSha256,networkId,baseline,auxiliary,work,mode,ports,nativeDriverSha256,custody,driver,driverSha256),15000);
      if(scope.driverStart!==wrapperStart)fail('DRIVER_IDENTITY_UNAVAILABLE');
      const nativeAnchor=scope.listeners?.[1];
      if(!nativeAnchor)fail('NATIVE_DRIVER_IDENTITY_UNAVAILABLE');
      const nativeInode=(await stat(`/proc/${nativeAnchor.pid}`,{bigint:true})).ino.toString();
      if(nativeInode==='0'||await processStart(nativeAnchor.pid)!==nativeAnchor.start)fail('NATIVE_DRIVER_IDENTITY_UNAVAILABLE');
      let capabilityAppAnchor=null;
      if(mode==='ordinary'){
        const inode=(await stat(`/proc/${scope.app.pid}`,{bigint:true})).ino.toString(),parent=scope.app.ppid;
        if(inode==='0'||!Number.isSafeInteger(parent)||parent<=1||await processStart(scope.app.pid)!==scope.app.start)fail('APP_IDENTITY_CHANGED');
        capabilityAppAnchor={inode,parent,parentStart:await processStart(parent)};
      }
      const initialAuditMs=performance.now()-initialAuditAt;
      const webIdentity=scope.web.map(p=>[p.pid,p.start,p.exe,p.sha256,p.seccomp,p.mnt]).sort((a,b)=>a[0]-b[0]);
      let fastState=null;
      if(mode==='ordinary'&&['create-during-entrance','reduce-during-entrance'].includes(scenario)){
        fastState={app:await executableSnapshot(artifact,false),driver:await executableSnapshot(driver,false),native:await executableSnapshot(await realpath('/usr/bin/WebKitWebDriver'),true),web:new Map()};
        await verifyExecutableSnapshot(fastState.app,scope.app.pid);await verifyExecutableSnapshot(fastState.driver,child.pid);
        for(const p of scope.web){const snapshot=await executableSnapshot(p.exe,true);await verifyExecutableSnapshot(snapshot,p.pid);if(await processStart(p.pid)!==p.start)fail('WEBKIT_IDENTITY_CHANGED');fastState.web.set(p.pid,{start:p.start,exe:p.exe,sha256:p.sha256,snapshot})}
      }
      await phase('audit-passed');
      appPid=scope.app.pid;windowId=await waitUntil(async()=>{try{return await windowFor(appPid)}catch{return null}},5000);
      if(startupSample&&!matchesStartupSample(startupSample,{appPid,appStart:scope.app.start,inode:capabilityAppAnchor?.inode,windowId,requestAt:sessionRequestAt,returnedAt:sessionReturnedAt}))startupSample=null;
      if(startupCandidates){
        const match={appPid,appStart:scope.app.start,inode:capabilityAppAnchor?.inode,windowId,requestAt:sessionRequestAt,returnedAt:sessionReturnedAt};
        startupCandidates=startupCandidates.armedBeforeLaunch?filterMotionStartupCandidates(startupCandidates,sample=>matchesStartupSample(sample,match),'POST_IDENTITY_MISMATCH'):null;
      }
      await exec('/usr/bin/xdotool',['windowactivate','--sync',windowId],{timeout:3000,maxBuffer:1024});
      targetId=await request(ports[0],'GET',`/session/${sessionId}/window`);
      if(typeof targetId!=='string'||!targetId)fail('WEBVIEW_TARGET_UNAVAILABLE');
      await phase('window-ready');
      const base=`/session/${sessionId}`;
      let lastAudit;
      async function binding(fast){
        if(fast&&!fastState)fail('TIMED_BINDING_UNAVAILABLE');
        const current=await audit(child.pid,artifact,artifactSha256,networkId,baseline,auxiliary,work,mode,ports,nativeDriverSha256,custody,driver,driverSha256,fast?fastState:null);
        lastAudit=current;
        if(current.app.pid!==appPid||current.app.start!==scope.app.start||await windowFor(appPid)!==windowId)fail('APP_IDENTITY_CHANGED');
        if(current.driverStart!==scope.driverStart||!sameListenerReceipts(current.listeners,scope.listeners))fail('LOOPBACK_OWNER_CHANGED');
        if(JSON.stringify(current.web.map(p=>[p.pid,p.start,p.exe,p.sha256,p.seccomp,p.mnt]).sort((a,b)=>a[0]-b[0]))!==JSON.stringify(webIdentity))fail('WEBKIT_IDENTITY_CHANGED');
        if(fastState&&!fast){
          await verifyExecutableSnapshot(fastState.app,appPid);await verifyExecutableSnapshot(fastState.driver,child.pid);await verifyExecutablePath(fastState.native);
          for(const p of current.web){const saved=fastState.web.get(p.pid);if(!saved)fail('WEBKIT_IDENTITY_CHANGED');await verifyExecutableSnapshot(saved.snapshot,p.pid);if(await processStart(p.pid)!==p.start)fail('WEBKIT_IDENTITY_CHANGED')}
        }
        const currentTarget=await request(ports[0],'GET',base+'/window');
        const doc=await request(ports[0],'POST',base+'/execute/sync',{script:'return {origin:location.origin,documentUrl:location.href};',args:[]});
        if(currentTarget!==targetId)fail('WEBVIEW_TARGET_CHANGED');
        return {sessionId,appSha256:artifactSha256,appPid,windowId,displayId:process.env.DISPLAY,targetId,profileId:scenario,origin:doc?.origin,documentUrl:doc?.documentUrl,foreground:await foreground(windowId)&&await activeWindow(windowId),monotonicMs:performance.now()};
      }
      return {
        port:ports[0],sessionId,appSha256:artifactSha256,profileId:scenario,startupMotionSetup,startupTiming:{sessionRequestMs,initialAuditMs},
        async bind(){return binding(false)},
        async bindTimed(){return binding(true)},
        async capturePhysical(){return capturePhysicalX11(appPid,windowId,work)},
        async startupPaintCandidates(){
          if(!startupCandidates?.armedBeforeLaunch)fail('STARTUP_SAMPLE_UNAVAILABLE');
          let saved=startupCandidates;startupCandidates=null;
          try{if(!await foreground(windowId)||!await activeWindow(windowId))fail('STARTUP_SAMPLE_UNAVAILABLE');const current=await physicalProof(appPid,windowId,work,'proof-before');saved=filterMotionStartupCandidates(saved,sample=>JSON.stringify(current)===JSON.stringify(sample.physical.geometry),'POST_GEOMETRY_MISMATCH')}
          catch{fail('STARTUP_SAMPLE_UNAVAILABLE')}
          return {armedBeforeLaunch:true,attempts:saved.attempts,counts:saved.counts,candidates:saved.candidates.map(sample=>({...sample.physical,elapsedStartMs:sample.sampleStarted-sessionRequestAt,elapsedEndMs:sample.sampleEnded-sessionRequestAt,samplePhase:sample.sampleEnded<=sessionReturnedAt?'BEFORE_SESSION_RETURN':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'}))};
        },
        async startupPaintSample(){
          if(!startupSample)fail('STARTUP_SAMPLE_UNAVAILABLE');
          const saved=startupSample;startupSample=null;
          try{if(!await foreground(windowId)||!await activeWindow(windowId)||JSON.stringify(await physicalProof(appPid,windowId,work,'proof-before'))!==JSON.stringify(saved.physical.geometry))fail('STARTUP_SAMPLE_UNAVAILABLE')}
          catch{fail('STARTUP_SAMPLE_UNAVAILABLE')}
          return {...saved.physical,coverage:{source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,sampleCount:saved.sampleCount,elapsedFromSessionRequestMs:saved.sampleEnded-sessionRequestAt,samplePhase:saved.sampleEnded<=sessionReturnedAt?'BEFORE_SESSION_RETURN':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'}};
        },
        async setViewport(width,height){
          if(width!==600||height!==480)fail('VIEWPORT_UNAVAILABLE');
          await exec('/usr/bin/xdotool',['windowsize','--sync',windowId,String(width),String(height)],{timeout:3000,maxBuffer:1024});
          const {stdout}=await exec('/usr/bin/xdotool',['getwindowgeometry','--shell',windowId],{timeout:3000,maxBuffer:1024});
          const w=Number(stdout.match(/^WIDTH=(\d+)$/m)?.[1]),h=Number(stdout.match(/^HEIGHT=(\d+)$/m)?.[1]);
          if(w!==width||h!==height)fail('VIEWPORT_UNAVAILABLE');
          const metrics=await request(ports[0],'POST',base+'/execute/sync',{script:'return {width:innerWidth,height:innerHeight,dpr:devicePixelRatio};',args:[]});
          if(metrics?.width!==w||metrics?.height!==h||!Number.isFinite(metrics?.dpr)||metrics.dpr<=0)fail('VIEWPORT_SCALE_UNAVAILABLE');
          return {source:'x11',method:'xdotool-windowsize',clientWidth:w,clientHeight:h,devicePixelRatio:metrics.dpr};
        },
        async setMedia(feature,value){
          if(!media?.controller)fail('MEDIA_UNAVAILABLE');
          settingsDirty=true;
          return media.controller.set(feature,value);
        },
        async setTextScale(setting){
          if(mode!=='ordinary'||scenario!=='narrow-keyboard-layout'||setting!=='gtk-xft-192'||!media?.controller)fail('TEXT_SCALE_UNAVAILABLE');
          const geometry=async()=>{const {stdout}=await exec('/usr/bin/xdotool',['getwindowgeometry','--shell',windowId],{timeout:3000,maxBuffer:1024});return {width:Number(stdout.match(/^WIDTH=(\d+)$/m)?.[1]),height:Number(stdout.match(/^HEIGHT=(\d+)$/m)?.[1])}};
          const before=await geometry();if(before.width!==600||before.height!==480)fail('VIEWPORT_UNAVAILABLE');
          settingsDirty=true;const settingReceipt=await media.controller.setTextScale(setting);
          const after=await geometry();if(after.width!==600||after.height!==480)fail('VIEWPORT_UNAVAILABLE');
          const metrics=await request(ports[0],'POST',base+'/execute/sync',{script:'return {width:innerWidth,height:innerHeight,dpr:devicePixelRatio};',args:[]});
          if(!Number.isFinite(metrics?.width)||metrics.width<=0||!Number.isFinite(metrics?.height)||metrics.height<=0||!Number.isFinite(metrics?.dpr)||metrics.dpr<=0)fail('VIEWPORT_SCALE_UNAVAILABLE');
          return {...settingReceipt,clientWidth:after.width,clientHeight:after.height,devicePixelRatio:metrics.dpr};
        },
        async registerLockHelper(helper){
          if(scenario!=='core'||auxiliary.size!==0||!helper||!helper.stdout||!helper.stderr||!Number.isSafeInteger(helper.pid)||helper.pid<=0||helper.exitCode!==null||helper.signalCode!==null||
             helper.spawnfile!=='/usr/bin/python3'||JSON.stringify(helper.spawnargs)!==JSON.stringify(['/usr/bin/python3',join(work,'fixture','db.py'),'lock',join(work,'profiles','core','data','com.ejupilabs.kareero','goals.sqlite3')]))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
          const entry={child:helper,pid:helper.pid,start:null,closed:false,stdoutEof:helper.stdout.readableEnded===true,stderrEof:helper.stderr.readableEnded===true};
          helper.once('close',()=>entry.closed=true);helper.stdout.once('end',()=>entry.stdoutEof=true);helper.stderr.once('end',()=>entry.stderrEof=true);
          entry.start=await processStart(helper.pid);
          if(baseline.has(entry.pid))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
          const outer=await processInfo(child.pid);
          if(outer.net!==networkId)fail('SOCKET_OUTER_SCOPE_UNAVAILABLE');
          await verifyAuxiliary(entry,work,networkId,outer,mode);
          auxiliary.set(entry.pid,entry);
        },
        async releaseLockHelper(helper){
          const entry=auxiliary.get(helper?.pid);
          if(!entry||entry.child!==helper||!entry.closed||!entry.stdoutEof||!entry.stderrEof||helper.exitCode!==0||helper.signalCode!==null||await exists(entry.pid))fail('LOCK_HELPER_CLOSE_UNKNOWN');
          auxiliary.delete(entry.pid);
        },
        async offlineCheckpoint(){
          if(mode!=='offline-acceptance')fail('OFFLINE_CHECK_UNAVAILABLE');
          const before=await binding(false);await verifyProxyMode(env);
          const family=lastAudit.family.map(p=>[p.pid,p.start,p.exe]).sort((a,b)=>a[0]-b[0]);
          const entries=lastAudit.family.map(p=>({pid:p.pid,start:p.start,role:p.pid===child.pid?'driver':p.pid===appPid?'app':basename(p.exe)==='WebKitNetworkProcess'?'network':basename(p.exe)==='WebKitWebProcess'?'renderer':'other'}));
          let observation,control;
          try{
            const first=await exec('/usr/bin/python3',[join(work,'fixture','offline-observer.py'),JSON.stringify(entries),String(child.pid),'--acceptance'],{timeout:7000,maxBuffer:16384});observation=JSON.parse(first.stdout);
            const second=await exec('/usr/bin/python3',[join(work,'fixture','offline-observer.py'),'--control',process.env.KAREERO_DESKTOP_TARGET],{timeout:5000,maxBuffer:1024});control=JSON.parse(second.stdout);
          }catch{fail('OFFLINE_CHECK_UNAVAILABLE')}
          const after=await binding(false);
          if(!sameBinding(before,after))fail('OFFLINE_BINDING_CHANGED');
          if(JSON.stringify(family)!==JSON.stringify(lastAudit.family.map(p=>[p.pid,p.start,p.exe]).sort((a,b)=>a[0]-b[0])))fail('OFFLINE_FAMILY_CHANGED');
          const exposure=validateAcceptanceObservation(observation,entries);
          if(exposure==='NONLOOPBACK_OBSERVED')fail('EXTERNAL_NETWORK_SOCKET_OBSERVED');
          if(exposure!=='NONE_OBSERVED')fail('INTERNET_SOCKET_UNCLASSIFIED');
          if(control?.schema!=='offline-route-control-v1'||control.loopbackOnly!==true||control.result!=='NO_ROUTE')fail('OFFLINE_CONTROL_UNAVAILABLE');
          return {inside:'NO_ROUTE',routes:'LOOPBACK_IPV4_IPV6',proxy:'NONE_OBSERVED',inet:'NO_NONLOOPBACK_OBSERVED',localIpc:'UNKNOWN',hostIpcRelay:'NOT_MEASURED'};
        },
        async close(){
          if(auxiliary.size)fail('LOCK_HELPER_CLOSE_UNKNOWN');
          await phase('close-start');
          const native=scope.listeners?.[1];
          const nativeState=async()=>{
            if(!native)return 'UNKNOWN';
            try{const text=await readFile(`/proc/${native.pid}/stat`,'utf8');const start=text.slice(text.lastIndexOf(')')+2).trim().split(/\s+/)[19];const inode=(await stat(`/proc/${native.pid}`,{bigint:true})).ino.toString();return start===native.start&&inode===nativeInode?'PRESENT':'UNKNOWN'}
            catch(error){return error?.code==='ENOENT'?'ABSENT':'UNKNOWN'}
          };
          const observeCapabilityApp=async()=>{
            if(!capabilityAppAnchor)return 'UNKNOWN';
            try{
              const text=await readFile(`/proc/${appPid}/stat`,'utf8'),fields=text.slice(text.lastIndexOf(')')+2).trim().split(/\s+/);
              const inode=(await stat(`/proc/${appPid}`,{bigint:true})).ino.toString();
              if(fields[19]!==scope.app.start||inode!==capabilityAppAnchor.inode||await processStart(appPid)!==scope.app.start)return 'UNKNOWN';
              if(fields[0]==='Z')return 'ZOMBIE';
              if(['X','x'].includes(fields[0]))return 'EXITED';
              return ['R','S','D','T','t','W','K','P','I'].includes(fields[0])?'RUNNING':'UNKNOWN';
            }catch(error){return error?.code==='ENOENT'?'ABSENT':'UNKNOWN'}
          };
          let receipt;
          try{receipt=await settleOwnedDriver({
            ordinaryCapability:!!capabilityAppAnchor,
            closeApp:async diagnostic=>{
              if(!native)fail('DRIVER_IDENTITY_UNAVAILABLE');
              const current=validateBinding(await binding(false),artifactSha256);
              if(!current.foreground||current.appPid!==appPid||current.windowId!==windowId||current.targetId!==targetId)fail('FOREGROUND_LOST');
              if(diagnostic){diagnostic.identity='VERIFIED';diagnostic.stage='GESTURE';diagnostic.gesture='ATTEMPTED'}
              try{await exec('/usr/bin/xdotool',['key','Alt+F4'],{timeout:3000,maxBuffer:1024});if(diagnostic)diagnostic.gesture='RETURNED'}
              catch(error){if(diagnostic)diagnostic.gesture=Number.isInteger(error?.code)?'FAILED':'UNKNOWN';throw error}
              if(diagnostic)diagnostic.stage='APP_WAIT';
              await waitUntil(async()=>!await exists(appPid),10000);
            },
            observeApp:observeCapabilityApp,
            recoverApp:async()=>{
              if(!capabilityAppAnchor||await processStart(capabilityAppAnchor.parent)!==capabilityAppAnchor.parentStart)fail('APP_IDENTITY_CHANGED');
              return signalHelper(['--wrapper',String(appPid),scope.app.start,capabilityAppAnchor.inode,String(capabilityAppAnchor.parent),artifact,artifactSha256]);
            },
            waitApp:async()=>{let state='UNKNOWN';for(let i=0;i<50;i++){state=await observeCapabilityApp();if(state==='ABSENT'||state==='UNKNOWN')return state;await delay(100)}return state},
            deleteSession:async()=>{
              const current=await ownedLoopbackListeners(child.pid,ports[0],ports[1],nativeDriverSha256);
              if(!sameListenerReceipts(current,scope.listeners))fail('DRIVER_IDENTITY_UNAVAILABLE');
              return request(ports[0],'DELETE',base);
            },
            signalDriver:()=>signalWrapper(),
            state:()=>({exitObserved:exited,exitCode,exitSignal,closeObserved:closed,closeCode,closeSignal,stdoutEof,stderrEof}),
            waitDriver:()=>Promise.race([close,delay(5000)]),nativeState,
            recoverNative:driverExited=>signalHelper([String(native.pid),native.start,nativeInode,String(child.pid),scope.driverStart,driverExited?'1':'0',nativeDriverSha256]),
            waitNative:async()=>{for(let i=0;i<50;i++){const value=await nativeState();if(value!=='PRESENT')return value;await delay(100)}return 'PRESENT'},
            waitZero:async()=>{try{await waitUntil(async()=>sameInventory(baseline,await namespaceInventory()),5000);return true}catch{return false}},
            finalize:async()=>{if(custody){const owned=custody;custody=null;await owned.finish();await waitUntil(async()=>sameInventory(baseline,await namespaceInventory()),5000)}await phase('close-done')}
          })}catch(error){
            if(error?.ordinaryCloseTrace&&settingsDirty){
              if(error.ordinaryCloseTrace.fixtureSettlement==='CLOSED')try{await restoreSettings();error.ordinaryCloseTrace.settingsRestore='RESTORED'}catch{error.ordinaryCloseTrace.settingsRestore='UNKNOWN';error.ordinaryCloseTrace.fixtureSettlement='UNKNOWN'}
              else error.ordinaryCloseTrace.settingsRestore='UNKNOWN';
            }
            if(error?.ordinaryCloseTrace)Object.freeze(error.ordinaryCloseTrace);
            throw error;
          }
          const changed=settingsDirty,trace=receipt.ordinaryCloseTrace,completed=trace?.stage==='COMPLETE';if(changed&&completed)trace.stage='SETTINGS_RESTORE';
          try{await restoreSettings();if(trace&&changed){trace.settingsRestore='RESTORED';if(completed)trace.stage='COMPLETE'}}
          catch{const error=new CapabilityUnavailable('XSETTINGS_RESTORE_UNKNOWN');error.closeTrace=receipt.closeTrace;if(trace)error.ordinaryCloseTrace=Object.freeze({...trace,settingsRestore:'UNKNOWN',fixtureSettlement:'UNKNOWN'});throw error}
          if(trace)Object.freeze(trace);
          active=false;return receipt;
        }
      };
    }catch(error){
      // Diagnostic startup recovery is distinct from the normal coldReopen close gesture.
      // A DELETE response alone never establishes process or stream closure.
      let disposition=await recoverStartup({sessionId,mark:phase,
        deleteSession:async id=>{if(['ordinary','offline-diagnostic','offline-acceptance'].includes(mode))await ownedLoopbackListeners(child.pid,ports[0],ports[1],nativeDriverSha256);return request(ports[0],'DELETE',`/session/${encodeURIComponent(id)}`,undefined,5000)},
        signalDriver:()=>{if(exited)return false;return signalWrapper()},
        waitDriver:async()=>{await Promise.race([close,delay(5000)]);return exited&&closed&&stdoutEof&&stderrEof},
        waitZero:async()=>{await waitUntil(async()=>sameInventory(baseline,await namespaceInventory()),5000);return true}});
      if(custody){const owned=custody;custody=null;try{await owned.finish()}catch{disposition='unknown'}}
      if(disposition==='closed')try{await restoreSettings()}catch{disposition='unknown'}
      if(disposition==='closed')active=false;
      const reported=new CapabilityUnavailable(error?.code||'OWNER_START_FAILED',disposition);
      if(error?.socketDiagnostic)reported.socketDiagnostic=error.socketDiagnostic;
      if(error?.socketObservation)reported.socketObservation=error.socketObservation;
      throw reported;
    }
  };
}
