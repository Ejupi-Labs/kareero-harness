import {spawn,execFile} from 'node:child_process';
import {readFile,readlink,readdir,mkdir,realpath} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {promisify} from 'node:util';
import http from 'node:http';
import {join,basename} from 'node:path';
import {CapabilityUnavailable,fail} from './binding.mjs';
import {progress} from './progress.mjs';
const exec=promisify(execFile),delay=ms=>new Promise(r=>setTimeout(r,ms));
const hash=async p=>createHash('sha256').update(await readFile(p)).digest('hex');
const allowedScenario=/^[a-zA-Z0-9_-]{1,64}$/;
async function request(port,method,path,body,timeout=5000){
  return new Promise((resolve,reject)=>{
    const bytes=body===undefined?null:Buffer.from(JSON.stringify(body)),chunks=[];let size=0;
    const agent=new http.Agent({keepAlive:false,proxyEnv:{}});
    let settled=false,timer;
    const finish=(error,value)=>{if(settled)return;settled=true;clearTimeout(timer);agent.destroy();if(error)reject(new CapabilityUnavailable(error));else resolve(value)};
    const q=http.request({hostname:'127.0.0.1',port,method,path,agent,headers:bytes?{'content-type':'application/json','content-length':bytes.length}:{}},r=>{
      r.on('data',b=>{size+=b.length;if(size>12*1024*1024){q.destroy();finish('DRIVER_RESPONSE_INVALID')}else chunks.push(b)});
      r.on('error',()=>finish('DRIVER_RESPONSE_INCOMPLETE'));
      r.on('close',()=>{if(!r.complete)finish('DRIVER_RESPONSE_INCOMPLETE')});
      r.on('end',()=>{if(!r.complete){finish('DRIVER_RESPONSE_INCOMPLETE');return}try{const j=JSON.parse(Buffer.concat(chunks));if(r.statusCode<200||r.statusCode>=300||j?.value?.error||!Object.hasOwn(j,'value'))throw Error();finish(null,j.value)}catch{finish('DRIVER_RESPONSE_INVALID')}});
    });timer=setTimeout(()=>{q.destroy();finish('DRIVER_RESPONSE_TIMEOUT')},timeout);
    q.setTimeout(timeout,()=>{q.destroy();finish('DRIVER_RESPONSE_TIMEOUT')});q.on('error',()=>finish('DRIVER_TRANSPORT_FAILED'));if(bytes)q.write(bytes);q.end();
  });
}
async function exists(pid){try{await readFile(`/proc/${pid}/stat`);return true}catch(e){if(e.code==='ENOENT')return false;throw e}}
async function processStart(pid){
  try{const stat=await readFile(`/proc/${pid}/stat`,'utf8'),tail=stat.slice(stat.lastIndexOf(')')+2).trim().split(/\s+/),start=tail[19];
    if(!/^\d+$/.test(start||''))fail('PID_INVENTORY_UNAVAILABLE');return start;
  }catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('PID_INVENTORY_UNAVAILABLE')}
}
// /proc is mounted after entry into the exclusive, fixture-owned PID namespace.
// Unknown, disappearing or reused identities cannot establish an empty scope.
async function namespaceInventory(){
  let names;try{names=await readdir('/proc')}catch{fail('PID_INVENTORY_UNAVAILABLE')}
  const result=new Map();for(const name of names.filter(n=>/^\d+$/.test(n)))result.set(Number(name),await processStart(name));
  return result;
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
async function windowFor(pid){
  const {stdout}=await exec('/usr/bin/xdotool',['search','--onlyvisible','--pid',String(pid)],{timeout:3000,maxBuffer:4096});
  const ids=stdout.trim().split(/\s+/).filter(Boolean);if(ids.length!==1||!/^\d+$/.test(ids[0]))fail('WINDOW_ID_UNAVAILABLE');return ids[0];
}
async function foreground(id){const {stdout}=await exec('/usr/bin/xdotool',['getwindowfocus'],{timeout:3000,maxBuffer:256});return stdout.trim()===id}
async function activeWindow(id){const {stdout}=await exec('/usr/bin/xdotool',['getactivewindow'],{timeout:3000,maxBuffer:256});return stdout.trim()===id}
async function waitUntil(fn,ms){const end=performance.now()+ms;let last;while(performance.now()<end){try{last=await fn();if(last)return last}catch(e){last=e}await delay(100)}if(last instanceof Error)throw last;fail('OWNED_WAIT_TIMEOUT')}
async function restrictedNetwork(pid){
  try {
    const [dev,v4,v6]=await Promise.all(['dev','route','ipv6_route'].map(n=>readFile(`/proc/${pid}/net/${n}`,'utf8')));
    const interfaces=dev.split('\n').slice(2).filter(Boolean).map(s=>s.split(':')[0].trim());
    if(interfaces.some(n=>n!=='lo'))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
    if(v4.trim().split('\n').slice(1).filter(Boolean).some(line=>line.trim().split(/\s+/)[0]!=='lo'))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
    if(v6.trim().split('\n').filter(Boolean).some(line=>line.trim().split(/\s+/).at(-1)!=='lo'))fail('RENDERER_NETWORK_SCOPE_UNAVAILABLE');
  } catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('RENDERER_NETWORK_READBACK_UNAVAILABLE')}
}
async function checkSocketPaths(pid){
  try {
    const [table,...inet]=await Promise.all(['unix','tcp','tcp6','udp','udp6'].map(n=>readFile(`/proc/${pid}/net/${n}`,'utf8')));
    const sockets=new Map(table.split('\n').slice(1).filter(Boolean).map(line=>{const p=line.trim().split(/\s+/);return [p[6],p[7]||'']}));
    const internet=new Set(inet.flatMap(t=>t.split('\n').slice(1).filter(Boolean).map(s=>s.trim().split(/\s+/)[9])));
    for(const name of await readdir(`/proc/${pid}/fd`)){
      let link;try{link=await readlink(`/proc/${pid}/fd/${name}`)}catch(e){if(e.code==='ENOENT')continue;throw e}
      const m=/^socket:\[(\d+)\]$/.exec(link);if(!m)continue;
      // Internet sockets are covered by the process network namespace. An
      // identified pathname Unix socket must be in a masked, private mount.
      if(!sockets.has(m[1])&&!internet.has(m[1]))fail('SOCKET_IDENTITY_UNAVAILABLE');
      const path=sockets.get(m[1]);if(path&& !path.startsWith('@')&&!path.startsWith('/tmp/')&&!path.startsWith('/run/'))fail('BROKER_SOCKET_UNAVAILABLE');
    }
  }catch(e){if(e instanceof CapabilityUnavailable)throw e;fail('BROKER_SOCKET_READBACK_UNAVAILABLE')}
}
async function verifyAuxiliary(entry,work,netId){
  const args=['/usr/bin/python3',join(work,'fixture','db.py'),'lock',join(work,'profiles','core','data','com.ejupilabs.kareero','goals.sqlite3')];
  if(entry.child.exitCode!==null||entry.child.signalCode!==null||entry.closed)fail('LOCK_HELPER_LIFECYCLE_UNKNOWN');
  const p=await processInfo(entry.pid),cmd=(await readFile(`/proc/${entry.pid}/cmdline`,'utf8')).split('\0');
  if(cmd.at(-1)==='')cmd.pop();
  if(p.start!==entry.start||p.ppid!==process.pid||p.uid!==process.getuid()||p.exe!==await realpath('/usr/bin/python3')||p.net!==netId||p.nnp!=='1'||!/^0+$/.test(p.caps||'')||JSON.stringify(cmd)!==JSON.stringify(args))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
  await checkSocketPaths(entry.pid);
}
async function audit(driverPid,artifact,expectedSha,netId,baseline,auxiliary,work){
  const info=[];for(const pid of await tree(driverPid)){try{info.push(await processInfo(pid))}catch(e){if(e.code!=='ENOENT')throw e}}
  const current=await namespaceInventory(),members=new Map(info.map(p=>[p.pid,p.start]));
  for(const entry of auxiliary.values()){
    if(current.get(entry.pid)!==entry.start)fail('LOCK_HELPER_LIFECYCLE_UNKNOWN');
    await verifyAuxiliary(entry,work,netId);
  }
  requireAccountedMembers(current,baseline,members,auxiliary);
  const apps=info.filter(x=>x.exe===artifact);if(apps.length!==1||await hash(`/proc/${apps[0].pid}/exe`)!==expectedSha)fail('APP_IDENTITY_UNAVAILABLE');
  const web=info.filter(x=>['WebKitWebProcess','WebKitNetworkProcess'].includes(basename(x.exe)));
  if(!web.some(x=>basename(x.exe)==='WebKitWebProcess')||!web.some(x=>basename(x.exe)==='WebKitNetworkProcess'))fail('WEBKIT_FAMILY_UNAVAILABLE');
  // Audit the entire observed driver descendant tree, not just named WebKit
  // processes. A child may be more restricted than the outer namespace.
  for(const p of info){
    if(p.uid!==process.getuid()||p.nnp!=='1'||!/^0+$/.test(p.caps||''))fail('PROCESS_BOUNDARY_UNAVAILABLE');
    if((p.pid===apps[0].pid||basename(p.exe)==='WebKitNetworkProcess')&&p.net!==netId)fail('PROCESS_NETWORK_SCOPE_MISMATCH');
    if(p.net!==netId)await restrictedNetwork(p.pid);
    await checkSocketPaths(p.pid);
  }
  // seccomp and a separate mount namespace are positive evidence, not a claim
  // that all possible WebKit sandbox policies were independently audited.
  if(web.filter(p=>basename(p.exe)==='WebKitWebProcess').some(p=>p.seccomp!=='2'||p.mnt===apps[0].mnt))fail('WEBKIT_SANDBOX_UNAVAILABLE');
  return {app:apps[0],web};
}
export function createOwnerFactory({artifact,driver,work,artifactSha256,networkId,media}){
  const profiles=new Map();let active=false,launchCount=0;
  return async function openOwner({scenario,startupMotion}){
    if(!allowedScenario.test(scenario||''))fail('SCENARIO_INVALID','not-launched');
    if(startupMotion!=='system')fail('STARTUP_MOTION_UNAVAILABLE','not-launched');
    if(active)fail('PRIOR_OWNER_ACTIVE','not-launched');
    if(await hash(artifact)!==artifactSha256)fail('ARTIFACT_CHANGED','not-launched');
    let profile=profiles.get(scenario);
    if(!profile){await mkdir(join(work,'profiles'),{recursive:true,mode:0o700});profile=join(work,'profiles',scenario);await mkdir(profile,{mode:0o700});for(const n of ['home','data','config','cache','runtime'])await mkdir(join(profile,n),{mode:0o700});profiles.set(scenario,profile)}
    const env={PATH:'/usr/bin:/bin',HOME:join(profile,'home'),XDG_DATA_HOME:join(profile,'data'),XDG_CONFIG_HOME:join(profile,'config'),XDG_CACHE_HOME:join(profile,'cache'),XDG_RUNTIME_DIR:join(profile,'runtime'),DISPLAY:process.env.DISPLAY,XAUTHORITY:process.env.XAUTHORITY,DBUS_SESSION_BUS_ADDRESS:process.env.DBUS_SESSION_BUS_ADDRESS};
    if(!env.DISPLAY||!env.XAUTHORITY||!env.DBUS_SESSION_BUS_ADDRESS)fail('DISPLAY_OR_SESSION_UNAVAILABLE','not-launched');
    if(++launchCount>16)fail('LAUNCH_LIMIT','not-launched');
    const phase=name=>progress(`owner-${String(launchCount).padStart(2,'0')}-${scenario}-${name}`);
    await phase('start');
    const baseline=await namespaceInventory();
    await phase('baseline-ready');
    const auxiliary=new Map();
    active=true;
    const child=spawn(driver,['--port','4444','--native-port','4445','--native-driver','/usr/bin/WebKitWebDriver'],{env,stdio:['ignore','pipe','pipe']});
    const spawned=new Promise(resolve=>{child.once('spawn',()=>resolve(true));child.once('error',()=>resolve(false))});
    let exited=false,closed=false,stdoutEof=false,stderrEof=false;
    const exit=new Promise(resolve=>{child.once('error',()=>{exited=true;resolve(false)});child.once('exit',()=>{exited=true;resolve(true)})});
    const close=new Promise(resolve=>child.once('close',()=>{closed=true;resolve()}));
    let logBytes=0;for(const [stream,mark] of [[child.stdout,()=>stdoutEof=true],[child.stderr,()=>stderrEof=true]]){stream.on('data',b=>{logBytes+=b.length});stream.once('end',mark)}
    let appPid,windowId,sessionId,targetId;
    try{
      if(!await spawned)fail('DRIVER_SPAWN_FAILED');await phase('driver-spawned');
      await waitUntil(async()=>{if(exited)fail('DRIVER_EXITED');try{await request(4444,'GET','/status');return true}catch{return false}},10000);
      await phase('driver-ready');await phase('session-request');
      const created=await request(4444,'POST','/session',{capabilities:{alwaysMatch:{browserName:'wry','tauri:options':{application:artifact,args:[]}}}},30000);
      sessionId=created?.sessionId;if(typeof sessionId!=='string'||!/^[A-Za-z0-9_-]{1,128}$/.test(sessionId))fail('DRIVER_SESSION_UNAVAILABLE');
      await phase('session-created');
      const scope=await waitUntil(()=>audit(child.pid,artifact,artifactSha256,networkId,baseline,auxiliary,work),15000);
      await phase('audit-passed');
      appPid=scope.app.pid;windowId=await waitUntil(async()=>{try{return await windowFor(appPid)}catch{return null}},5000);
      await exec('/usr/bin/xdotool',['windowactivate','--sync',windowId],{timeout:3000,maxBuffer:1024});
      targetId=await request(4444,'GET',`/session/${sessionId}/window`);
      if(typeof targetId!=='string'||!targetId)fail('WEBVIEW_TARGET_UNAVAILABLE');
      await phase('window-ready');
      const base=`/session/${sessionId}`;
      return {
        port:4444,sessionId,appSha256:artifactSha256,profileId:scenario,
        async bind(){
          const current=await audit(child.pid,artifact,artifactSha256,networkId,baseline,auxiliary,work);
          if(current.app.pid!==appPid||current.app.start!==scope.app.start||await windowFor(appPid)!==windowId)fail('APP_IDENTITY_CHANGED');
          const currentTarget=await request(4444,'GET',base+'/window');
          const doc=await request(4444,'POST',base+'/execute/sync',{script:'return {origin:location.origin,documentUrl:location.href};',args:[]});
          if(currentTarget!==targetId)fail('WEBVIEW_TARGET_CHANGED');
          return {sessionId,appSha256:artifactSha256,appPid,windowId,displayId:process.env.DISPLAY,targetId,profileId:scenario,origin:doc?.origin,documentUrl:doc?.documentUrl,foreground:await foreground(windowId)&&await activeWindow(windowId),monotonicMs:performance.now()};
        },
        async capturePhysical(){
          if(!await foreground(windowId)||!await activeWindow(windowId))fail('X11_FOREGROUND_UNAVAILABLE');
          const proof=async()=>{
            try{const {stdout}=await exec('/usr/bin/python3',[join(work,'fixture','x11-proof.py'),windowId],{timeout:5000,maxBuffer:1024});return JSON.parse(stdout)}
            catch{fail('X11_VISIBILITY_UNAVAILABLE')}
          };
          const before=await proof();
          if(!Number.isSafeInteger(before?.x)||!Number.isSafeInteger(before?.y)||!Number.isSafeInteger(before?.width)||!Number.isSafeInteger(before?.height)||before.x<0||before.y<0||before.width<1||before.height<1||before.width>4096||before.height>4096)fail('X11_GEOMETRY_UNAVAILABLE');
          let png;try{({stdout:png}=await exec('/usr/bin/import',['-window','root','-crop',`${before.width}x${before.height}+${before.x}+${before.y}`,'+repage','-depth','8','PNG32:-'],{timeout:5000,maxBuffer:12*1024*1024,encoding:'buffer'}))}
          catch{fail('X11_CAPTURE_UNAVAILABLE')}
          const after=await proof();
          if(JSON.stringify(before)!==JSON.stringify(after)||!await foreground(windowId)||!await activeWindow(windowId))fail('X11_VISIBILITY_CHANGED');
          return {png,geometry:before};
        },
        async setViewport(width,height){
          if(width!==600||height!==480)fail('VIEWPORT_UNAVAILABLE');
          await exec('/usr/bin/xdotool',['windowsize','--sync',windowId,String(width),String(height)],{timeout:3000,maxBuffer:1024});
          const {stdout}=await exec('/usr/bin/xdotool',['getwindowgeometry','--shell',windowId],{timeout:3000,maxBuffer:1024});
          const w=Number(stdout.match(/^WIDTH=(\d+)$/m)?.[1]),h=Number(stdout.match(/^HEIGHT=(\d+)$/m)?.[1]);
          if(w!==width||h!==height)fail('VIEWPORT_UNAVAILABLE');
          const metrics=await request(4444,'POST',base+'/execute/sync',{script:'return {width:innerWidth,height:innerHeight,dpr:devicePixelRatio};',args:[]});
          if(metrics?.width!==w||metrics?.height!==h||!Number.isFinite(metrics?.dpr)||metrics.dpr<=0)fail('VIEWPORT_SCALE_UNAVAILABLE');
          return {source:'x11',method:'xdotool-windowsize',clientWidth:w,clientHeight:h,devicePixelRatio:metrics.dpr};
        },
        async setMedia(feature,value){
          if(!media?.controller)fail('MEDIA_UNAVAILABLE');
          return media.controller.set(feature,value);
        },
        async registerLockHelper(helper){
          if(scenario!=='core'||auxiliary.size!==0||!helper||!helper.stdout||!helper.stderr||!Number.isSafeInteger(helper.pid)||helper.pid<=0||helper.exitCode!==null||helper.signalCode!==null||
             helper.spawnfile!=='/usr/bin/python3'||JSON.stringify(helper.spawnargs)!==JSON.stringify(['/usr/bin/python3',join(work,'fixture','db.py'),'lock',join(work,'profiles','core','data','com.ejupilabs.kareero','goals.sqlite3')]))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
          const entry={child:helper,pid:helper.pid,start:null,closed:false,stdoutEof:helper.stdout.readableEnded===true,stderrEof:helper.stderr.readableEnded===true};
          helper.once('close',()=>entry.closed=true);helper.stdout.once('end',()=>entry.stdoutEof=true);helper.stderr.once('end',()=>entry.stderrEof=true);
          entry.start=await processStart(helper.pid);
          if(baseline.has(entry.pid))fail('LOCK_HELPER_IDENTITY_UNKNOWN');
          await verifyAuxiliary(entry,work,networkId);
          auxiliary.set(entry.pid,entry);
        },
        async releaseLockHelper(helper){
          const entry=auxiliary.get(helper?.pid);
          if(!entry||entry.child!==helper||!entry.closed||!entry.stdoutEof||!entry.stderrEof||helper.exitCode!==0||helper.signalCode!==null||await exists(entry.pid))fail('LOCK_HELPER_CLOSE_UNKNOWN');
          auxiliary.delete(entry.pid);
        },
        async close(){
          if(auxiliary.size)fail('LOCK_HELPER_CLOSE_UNKNOWN');
          await phase('close-start');
          if(!await foreground(windowId))fail('FOREGROUND_LOST');
          await exec('/usr/bin/xdotool',['key','Alt+F4'],{timeout:3000,maxBuffer:1024});
          await waitUntil(async()=>!await exists(appPid),10000);
          try{await request(4444,'DELETE',base)}catch{/* normal app exit precedes session cleanup */}
          child.kill('SIGTERM');await Promise.race([close,delay(5000)]);
          if(!exited||!closed||!stdoutEof||!stderrEof)fail('DRIVER_CLOSE_UNKNOWN');
          await waitUntil(async()=>sameInventory(baseline,await namespaceInventory()),5000);
          await phase('close-done');
          active=false;return {rootExited:true,ownedProcessesZero:true};
        }
      };
    }catch(error){
      // A session or application may already have started. Do not claim teardown
      // from a driver signal or a missing response; preserve UNKNOWN for caller.
      if(!exited)child.kill('SIGTERM');await Promise.race([close,delay(5000)]);
      throw new CapabilityUnavailable(error?.code||'OWNER_START_FAILED','unknown');
    }
  };
}
