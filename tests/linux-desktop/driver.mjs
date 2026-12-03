import http from 'node:http';
import { CapabilityUnavailable, fail, validateBinding, sameBinding, requireClose, decodeWebDriverEnvelope, protocolError } from './binding.mjs';

// The owner must provide an actual driver session, foreground/XID evidence,
// artifact and profile identity, and tracked normal shutdown. It is not a mock.
export function createDriver({openOwner,inputPolicy='normal'}) {
  if (typeof openOwner !== 'function') fail('OWNER_UNAVAILABLE','not-launched');
  if(!['normal','create-review','create-observe'].includes(inputPolicy))fail('INPUT_POLICY_INVALID','not-launched');
  return async function startSession({scenario,startupMotion='system'} = {}) {
    if (typeof scenario !== 'string' || !/^[a-zA-Z0-9_-]{1,64}$/.test(scenario)) fail('SCENARIO_INVALID','not-launched');
    if(['create-review','create-observe'].includes(inputPolicy)&&scenario!=='narrow-keyboard-layout')fail('SCENARIO_INVALID','not-launched');
    if (!['system','reduce'].includes(startupMotion)) fail('STARTUP_MOTION_UNSUPPORTED','not-launched');
    const startSessionAt=performance.now();
    const owner = await openOwner({scenario,startupMotion});
    const startSessionMs=performance.now()-startSessionAt;
    if (!owner || typeof owner.bind !== 'function' || typeof owner.close !== 'function') fail('OWNER_INVALID');
    let closed = false,timedPending=false,timedInvalid=false,anchor=null,createTabs=0,createTabReturned=false,createCaptureAttempted=false;
    const timing={bindCount:0,bindTotalMs:0,bindMaxMs:0,captureMs:0,inputMs:0};let timingValid=true;
    for(const [key,value] of Object.entries({startSessionMs,...owner.startupTiming})){
      if(['startSessionMs','sessionRequestMs','initialAuditMs'].includes(key)&&Number.isFinite(value)&&value>=0&&value<=120000)timing[key]=value;
    }
    const base = `/session/${encodeURIComponent(owner.sessionId)}`;
    const agent = new http.Agent({keepAlive:false, proxyEnv:{}});
    async function call(method,path,body) {
      if (closed) fail('SESSION_CLOSED');
      return new Promise((resolve,reject) => {
        const payload = body === undefined ? null : Buffer.from(JSON.stringify(body));
        const operation=path==='/execute/sync'?'EXECUTE_SYNC':path==='/actions'?'ACTIONS':'OTHER';
        let settled=false,timer,status=null,requestFinished=false,responseReceived=false,responseComplete=false;
        const finish=(code,value,classification,webdriverError)=>{if(settled)return;settled=true;clearTimeout(timer);if(code)reject(protocolError(code,{client:'DRIVER',operation,classification,status,webdriverError,requestFinished,responseReceived,responseComplete}));else resolve(value)};
        const req = http.request({hostname:'127.0.0.1',port:owner.port,method,path:base+path,agent,
          headers:payload?{'content-type':'application/json','content-length':payload.length}:{}}, response => {
          responseReceived=true;status=response.statusCode;
          let bytes=0;const chunks=[];
          response.on('data',part => { bytes += part.length; if(bytes>12*1024*1024){req.destroy();finish('DRIVER_RESPONSE_INVALID',null,'OVERSIZE')} else chunks.push(part); });
          response.on('error',()=>finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE'));
          response.on('close',()=>{if(!response.complete)finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE')});
          response.on('end',() => {
            if(!response.complete){finish('DRIVER_RESPONSE_INCOMPLETE',null,'INCOMPLETE');return}
            responseComplete=true;
            try{finish(null,decodeWebDriverEnvelope(status,Buffer.concat(chunks)))}
            catch(error){finish('DRIVER_RESPONSE_INVALID',null,error?.responseClass||'INVALID_ENVELOPE',error?.webdriverError)}
          });
        });
        req.once('finish',()=>requestFinished=true);
        timer=setTimeout(()=>{req.destroy();finish('DRIVER_RESPONSE_TIMEOUT',null,'TIMEOUT')},5000);
        req.setTimeout(5000,()=>{req.destroy();finish('DRIVER_RESPONSE_TIMEOUT',null,'TIMEOUT')});req.on('error',()=>finish('DRIVER_TRANSPORT_FAILED',null,'TRANSPORT'));
        if(payload)req.write(payload);req.end();
      });
    }
    async function bind(fast=false) {
      if(closed)fail('SESSION_CLOSED');
      const start=performance.now();
      try{
        const b=validateBinding(await (fast?owner.bindTimed():owner.bind()),owner.appSha256);
        if(b.sessionId!==owner.sessionId||b.profileId!==scenario)fail('SESSION_CHANGED');
        if(anchor&&!sameBinding(anchor,b))fail('BINDING_CHANGED');
        if(!anchor){if(fast)fail('TIMED_BINDING_UNAVAILABLE');anchor=b}
        if(!fast){if(timedInvalid)fail('TIMED_EVIDENCE_INVALID');timedPending=false}
        return b;
      }catch(error){if(fast||timedPending)timedInvalid=true;throw error;
      }finally{
        const elapsed=performance.now()-start;
        if(!Number.isFinite(elapsed)||elapsed<0||elapsed>120000||++timing.bindCount>1000)timingValid=false;
        else{timing.bindTotalMs+=elapsed;timing.bindMaxMs=Math.max(timing.bindMaxMs,elapsed)}
      }
    }
    function guardError(error,stage,primary,operationReturned=false){
      const result=error instanceof CapabilityUnavailable?error:new CapabilityUnavailable('GUARD_UNAVAILABLE');
      result.guardStage=stage;
      if(operationReturned)result.operationReturned=true;
      if(primary instanceof CapabilityUnavailable){result.primaryCode=primary.code;if(primary.protocol)result.primaryProtocol=primary.protocol}
      return result;
    }
    async function guarded(fn,options) {
      const fast=options!==undefined;
      if(fast&&(!options||Object.keys(options).join()!=='guard'||options.guard!=='timed'||!['create-during-entrance','reduce-during-entrance'].includes(scenario)||typeof owner.bindTimed!=='function'||timedInvalid))fail('TIMED_BINDING_UNAVAILABLE');
      if(fast)timedPending=true;
      let before;try{before=await bind(fast)}catch(error){throw guardError(error,'BEFORE_BIND')}
      let value,error;
      try{value=await fn();}catch(e){error=e;}
      let after;try{after=await bind(fast)}catch(guard){throw guardError(guard,'AFTER_BIND',error,!error)}
      if(!sameBinding(before,after)){if(fast)timedInvalid=true;throw guardError(new CapabilityUnavailable('BINDING_CHANGED'),'AFTER_BIND',error,!error)}
      if(error){const guardedError=guardError(error,'REQUEST');guardedError.bindingBefore=before;guardedError.bindingAfter=after;throw guardedError}return {value,before,after};
    }
    return Object.freeze({
      startupMotionEvidence:owner.startupMotionEvidence,
      startupMotionSetup:owner.startupMotionSetup,
      bind:()=>bind(false),
      timing(){
        if(!timingValid||Object.values(timing).some(n=>!Number.isFinite(n)||n<0||n>120000))fail('TIMING_UNAVAILABLE');
        return {...timing};
      },
      // Only reviewed read-only observations and passive event witnesses belong here.
      async observeRenderer(script,args=[]) {
        if(typeof script!=='string'||script.length>32768||!Array.isArray(args))fail('OBSERVATION_INVALID');
        return (await guarded(()=>call('POST','/execute/sync',{script,args}))).value;
      },
      async observeRendererBound(script,args=[],options) {
        if(typeof script!=='string'||script.length>32768||!Array.isArray(args))fail('OBSERVATION_INVALID');
        const result=await guarded(()=>call('POST','/execute/sync',{script,args}),options);
        return {value:result.value,bindingBefore:result.before,bindingAfter:result.after};
      },
      async capture(options) {
        if(inputPolicy==='create-observe')fail('INPUT_POLICY_INVALID');
        if(inputPolicy==='create-review'){
          if(options!==undefined||!createTabReturned||createCaptureAttempted)fail('INPUT_POLICY_INVALID');
          createCaptureAttempted=true;
        }
        const start=performance.now();
        try{
        const metricScript='return {width:window.innerWidth,height:window.innerHeight,dpr:window.devicePixelRatio};';
        const r=await guarded(async()=>{
          const metrics=await call('POST','/execute/sync',{script:metricScript,args:[]});
          if(typeof owner.capturePhysical!=='function')fail('X11_CAPTURE_UNAVAILABLE');
          const physical=await owner.capturePhysical();
          const after=await call('POST','/execute/sync',{script:metricScript,args:[]});
          return {metrics,physical,after};
        },options);
        try{
        const {metrics,physical,after}=r.value;
        const png=physical?.png;
        if(!Buffer.isBuffer(png))fail('CAPTURE_INVALID');
        if(png.length<24||!png.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')))fail('CAPTURE_INVALID');
        const pixelWidth=png.readUInt32BE(16),pixelHeight=png.readUInt32BE(20);
        if(!Number.isFinite(metrics?.width)||!Number.isFinite(metrics?.height)||!Number.isFinite(metrics?.dpr)||
           metrics.width<=0||metrics.height<=0||metrics.width!==after?.width||metrics.height!==after?.height||metrics.dpr!==after?.dpr||
           pixelWidth!==physical?.geometry?.width||pixelHeight!==physical?.geometry?.height||
           Math.abs(pixelWidth-metrics.width*metrics.dpr)>1||Math.abs(pixelHeight-metrics.height*metrics.dpr)>1)fail('CAPTURE_GEOMETRY_UNAVAILABLE');
        if(!['owned-client-composited','owned-content-child'].includes(physical?.compositor))fail('CAPTURE_SURFACE_UNAVAILABLE');
        return {png,bindingBefore:r.before,bindingAfter:r.after,geometry:{cssWidth:metrics.width,cssHeight:metrics.height,pixelWidth,pixelHeight,surfaceKind:physical.compositor}};
        }catch(error){const guardedError=guardError(error,'REQUEST');guardedError.bindingBefore=r.before;guardedError.bindingAfter=r.after;throw guardedError}
        }finally{timing.captureMs+=performance.now()-start}
      },
      async startupPaintSample(){
        if(scenario!=='reduced-startup'||!anchor)fail('STARTUP_SAMPLE_GUARD_FAILED');
        let r;try{r=await guarded(async()=>{if(typeof owner.startupPaintSample!=='function')fail('STARTUP_SAMPLE_UNAVAILABLE');const physical=await owner.startupPaintSample();const metrics=await call('POST','/execute/sync',{script:'return {width:window.innerWidth,height:window.innerHeight,dpr:window.devicePixelRatio};',args:[]});return {physical,metrics}})}
        catch(error){if(error?.code==='STARTUP_SAMPLE_UNAVAILABLE'&&['BEFORE_BIND','AFTER_BIND'].includes(error.guardStage))error.code='STARTUP_SAMPLE_GUARD_FAILED';throw error}
        try{
        const {physical,metrics}=r.value,png=physical?.png,c=physical?.coverage;
        if(!Buffer.isBuffer(png)||png.length<24||!png.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex'))||!Number.isFinite(metrics?.width)||metrics.width<=0||!Number.isFinite(metrics?.height)||metrics.height<=0||!Number.isFinite(metrics?.dpr)||metrics.dpr<=0)fail('STARTUP_SAMPLE_UNAVAILABLE');
        const pixelWidth=png.readUInt32BE(16),pixelHeight=png.readUInt32BE(20);
        if(pixelWidth!==physical?.geometry?.width||pixelHeight!==physical?.geometry?.height||Math.abs(pixelWidth-metrics.width*metrics.dpr)>1||Math.abs(pixelHeight-metrics.height*metrics.dpr)>1||!['owned-client-composited','owned-content-child'].includes(physical?.compositor)||!c||Object.keys(c).sort().join()!=='armedBeforeLaunch,elapsedFromSessionRequestMs,sampleCount,samplePhase,source'||c.source!=='x11-root-prelaunch-sampled'||c.armedBeforeLaunch!==true||!Number.isSafeInteger(c.sampleCount)||c.sampleCount<1||c.sampleCount>8||!Number.isFinite(c.elapsedFromSessionRequestMs)||c.elapsedFromSessionRequestMs<0||c.elapsedFromSessionRequestMs>30000||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(c.samplePhase))fail('STARTUP_SAMPLE_UNAVAILABLE');
        return {png,bindingBefore:r.before,bindingAfter:r.after,geometry:{cssWidth:metrics.width,cssHeight:metrics.height,pixelWidth,pixelHeight,surfaceKind:physical.compositor},coverage:c};
        }catch(error){const guardedError=guardError(error,'REQUEST');guardedError.bindingBefore=r.before;guardedError.bindingAfter=r.after;throw guardedError}
      },
      // These bindings bracket retrieval, not the earlier passive captures.
      async startupPaintCandidates(){
        if(scenario!=='reduced-startup'||!anchor)fail('STARTUP_SAMPLE_GUARD_FAILED');
        let r;try{r=await guarded(async()=>{if(typeof owner.startupPaintCandidates!=='function')fail('STARTUP_SAMPLE_UNAVAILABLE');const observed=await owner.startupPaintCandidates();const metrics=await call('POST','/execute/sync',{script:'return {width:window.innerWidth,height:window.innerHeight,dpr:window.devicePixelRatio};',args:[]});return {observed,metrics}})}
        catch(error){if(error?.code==='STARTUP_SAMPLE_UNAVAILABLE'&&['BEFORE_BIND','AFTER_BIND'].includes(error.guardStage))error.code='STARTUP_SAMPLE_GUARD_FAILED';throw error}
        try{
          const {observed,metrics}=r.value;
          const countKeys=['APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'];
          if(!observed||observed.armedBeforeLaunch!==true||!Number.isSafeInteger(observed.attempts)||observed.attempts<1||observed.attempts>120||!observed.counts||Object.keys(observed.counts).sort().join()!==[...countKeys].sort().join()||countKeys.some(k=>!Number.isSafeInteger(observed.counts[k])||observed.counts[k]<0)||countKeys.reduce((n,k)=>n+observed.counts[k],0)!==observed.attempts||!Array.isArray(observed.candidates)||observed.candidates.length>3||observed.counts.ELIGIBLE!==observed.candidates.length||!Number.isFinite(metrics?.width)||metrics.width<=0||!Number.isFinite(metrics?.height)||metrics.height<=0||!Number.isFinite(metrics?.dpr)||metrics.dpr<=0)fail('STARTUP_SAMPLE_UNAVAILABLE');
          let previous=-1;
          const candidates=observed.candidates.map(item=>{
            const png=item?.png;if(!Buffer.isBuffer(png)||png.length<24||!png.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')))fail('STARTUP_SAMPLE_UNAVAILABLE');
            const pixelWidth=png.readUInt32BE(16),pixelHeight=png.readUInt32BE(20);
            if(pixelWidth!==item.geometry?.width||pixelHeight!==item.geometry?.height||Math.abs(pixelWidth-metrics.width*metrics.dpr)>1||Math.abs(pixelHeight-metrics.height*metrics.dpr)>1||!['owned-client-composited','owned-content-child'].includes(item.compositor)||!Number.isFinite(item.elapsedStartMs)||!Number.isFinite(item.elapsedEndMs)||item.elapsedStartMs<0||item.elapsedStartMs<previous||item.elapsedEndMs<item.elapsedStartMs||item.elapsedEndMs>30000||!['BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'].includes(item.samplePhase))fail('STARTUP_SAMPLE_UNAVAILABLE');
            previous=item.elapsedEndMs;
            return {png,geometry:{cssWidth:metrics.width,cssHeight:metrics.height,pixelWidth,pixelHeight,dpr:metrics.dpr,surfaceKind:item.compositor},elapsedStartMs:item.elapsedStartMs,elapsedEndMs:item.elapsedEndMs,samplePhase:item.samplePhase};
          });
          return {bindingBefore:r.before,bindingAfter:r.after,coverage:{source:'x11-root-prelaunch-sampled',armedBeforeLaunch:true,attempts:observed.attempts,counts:observed.counts},candidates};
        }catch(error){const guardedError=guardError(error,'REQUEST');guardedError.bindingBefore=r.before;guardedError.bindingAfter=r.after;throw guardedError}
      },
      async input(actions,options) {
        const start=performance.now();
        try{
        if(!Array.isArray(actions)||!actions.length||actions.length>4)fail('INPUT_INVALID');
        if(['create-review','create-observe'].includes(inputPolicy)){
          const source=actions[0],items=source?.actions;
          if(options!==undefined||createCaptureAttempted||createTabs>=6||actions.length!==1||!source||Object.keys(source).sort().join()!=='actions,id,type'||source.type!=='key'||source.id!=='desktop-keyboard'||!Array.isArray(items)||items.length!==2||items[0]?.type!=='keyDown'||items[1]?.type!=='keyUp'||items.some(a=>Object.keys(a).sort().join()!=='type,value'||a.value!=='\uE004'))fail('INPUT_POLICY_INVALID');
          createTabReturned=false;createTabs++;
          const r=await guarded(()=>call('POST','/actions',{actions}));createTabReturned=true;return {bindingBefore:r.before,bindingAfter:r.after};
        }
        const wheel=actions.some(s=>s?.type==='wheel');
        if(wheel){
          const s=actions[0],a=s?.actions?.[0];
          if(options!==undefined||!['minimum-keyboard-layout','narrow-keyboard-layout'].includes(scenario)||actions.length!==1||!s||Object.keys(s).sort().join()!=='actions,id,type'||s.type!=='wheel'||s.id!=='desktop-wheel'||!Array.isArray(s.actions)||s.actions.length!==1||!a||Object.keys(a).sort().join()!=='deltaX,deltaY,duration,origin,type,x,y'||a.type!=='scroll'||a.origin!=='viewport'||a.deltaX!==0||a.duration!==0||![a.x,a.y,a.deltaY].every(Number.isSafeInteger)||a.x<0||a.y<0||Math.abs(a.deltaY)<1||Math.abs(a.deltaY)>480)fail('INPUT_INVALID');
          const r=await guarded(async()=>{const viewport=await call('POST','/execute/sync',{script:'return {width:window.innerWidth,height:window.innerHeight};',args:[]});if(!Number.isFinite(viewport?.width)||!Number.isFinite(viewport?.height)||a.x>=viewport.width||a.y>=viewport.height)fail('INPUT_INVALID');try{return await call('POST','/actions',{actions})}catch(error){if(error?.protocol?.classification==='HTTP_ERROR'&&['UNSUPPORTED_OPERATION','UNKNOWN_COMMAND'].includes(error.protocol.webdriverError)){const classified=new CapabilityUnavailable(error.protocol.webdriverError);classified.protocol=error.protocol;throw classified}throw error}});
          return {bindingBefore:r.before,bindingAfter:r.after};
        }
        if(actions.some(s=>!s||!['pointer','key'].includes(s.type)||!Array.isArray(s.actions)||s.actions.length>64))fail('INPUT_INVALID');
        const r=await guarded(()=>call('POST','/actions',{actions}),options);return {bindingBefore:r.before,bindingAfter:r.after};
        }finally{timing.inputMs+=performance.now()-start}
      },
      async setMedia(feature,value) {
        if(typeof owner.setMedia!=='function')fail('MEDIA_UNAVAILABLE');
        const r=await guarded(()=>owner.setMedia(feature,value));
        if(r.value?.source!=='gtk-xsettings'||!Number.isFinite(r.value.appliedMonotonicMs)||r.value.appliedMonotonicMs<r.before.monotonicMs||r.value.appliedMonotonicMs>r.after.monotonicMs)fail('MEDIA_RECEIPT_INVALID');
        return r.value;
      },
      async setMediaBound(feature,value,options) {
        if(typeof owner.setMedia!=='function')fail('MEDIA_UNAVAILABLE');
        if(options!==undefined&&scenario!=='reduce-during-entrance')fail('TIMED_BINDING_UNAVAILABLE');
        const r=await guarded(()=>owner.setMedia(feature,value),options);
        if(r.value?.source!=='gtk-xsettings'||!Number.isFinite(r.value.appliedMonotonicMs)||r.value.appliedMonotonicMs<r.before.monotonicMs||r.value.appliedMonotonicMs>r.after.monotonicMs){if(options!==undefined)timedInvalid=true;fail('MEDIA_RECEIPT_INVALID')}
        return {value:r.value,bindingBefore:r.before,bindingAfter:r.after};
      },
      async registerLockHelper(child) {
        if(closed||typeof owner.registerLockHelper!=='function')fail('LOCK_HELPER_IDENTITY_UNKNOWN');
        return owner.registerLockHelper(child);
      },
      async releaseLockHelper(child) {
        if(closed||typeof owner.releaseLockHelper!=='function')fail('LOCK_HELPER_CLOSE_UNKNOWN');
        return owner.releaseLockHelper(child);
      },
      async offlineCheckpoint() {
        if(closed||typeof owner.offlineCheckpoint!=='function')fail('OFFLINE_CHECK_UNAVAILABLE');
        return owner.offlineCheckpoint();
      },
      async setViewport(width,height) {
        if(!Number.isSafeInteger(width)||!Number.isSafeInteger(height)||width<1||height<1||width>10000||height>10000)fail('VIEWPORT_INVALID');
        if(typeof owner.setViewport!=='function')fail('VIEWPORT_UNAVAILABLE');
        const r=await guarded(()=>owner.setViewport(width,height));
        if(!r.value||typeof r.value.source!=='string'||typeof r.value.method!=='string'||
           !Number.isFinite(r.value.clientWidth)||!Number.isFinite(r.value.clientHeight))fail('VIEWPORT_UNAVAILABLE');
        return r.value;
      },
      async setTextScale(setting) {
        if(setting!=='gtk-xft-192'||typeof owner.setTextScale!=='function')fail('TEXT_SCALE_UNAVAILABLE');
        return (await guarded(()=>owner.setTextScale(setting))).value;
      },
      async close() {
        if(closed)fail('SESSION_CLOSED');
        if(timedPending&&!timedInvalid){try{await bind(false)}catch{timedInvalid=true}}
        // The owner closes the actual app normally before ending driver/session.
        const receipt=await owner.close();closed=true;agent.destroy();requireClose(receipt);
        return {...receipt,timedEvidence:timedInvalid?'INVALID':'VALID'};
      }
    });
  };
}
