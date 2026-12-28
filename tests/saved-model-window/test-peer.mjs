import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';

const script = new vm.Script(readFileSync(new URL('./peer.js',import.meta.url),'utf8'));
const check = 'check_saved_local_model';
const trial = 'test_local_letter_model';
const visitId = 'c029e355-51d2-4852-81af-2f75891a274e';
const operationId = '00000000-0000-4000-8000-000000000040';
const request = (action,extra={})=>({input:{version:1,action,visitId,...extra}});

function fixture(source='matched') {
  const window = {modelCase:{source,revision:source==='original'?'before':'current'}};
  let elapsed = 0;
  const context = vm.createContext({window,structuredClone,performance:{now:()=>elapsed}});
  script.runInContext(context);
  const call = (name, args) => {
    context.body = JSON.stringify(args);
    return window.__TAURI_INTERNALS__.invoke(name, args===undefined ? undefined : vm.runInContext('JSON.parse(body)',context));
  };
  async function rows() {
    await call('read_provider_connection_action',{input:{requestId:null}});
    await call('get_provider_catalog_state');
    const saved = await call('list_provider_connections');
    if (source==='departure') {
      assert.deepEqual(saved,[]);
      return [];
    }
    const [one,two] = saved;
    assert.equal(one.model,two.model);
    assert.equal(one.endpoint,'http://127.0.0.1:11434');
    assert.equal(two.endpoint,'http://127.0.0.1:11435');
    assert.notEqual(one.id,two.id);
    assert.notEqual(one.generation,two.generation);
    return [one,two].map(row=>({version:1,connectionId:row.id,generation:row.generation}));
  }
  async function enter() { await call('get_today'); return rows(); }
  return {call,enter,rows,window,...window.modelVisit,advance:ms=>{elapsed+=ms;}};
}

for (const source of ['matched','original']) {
  test('samples final cancellation and detects transient departures for '+source,()=>{
    const {watchReturn}=fixture(source).window.modelVisit;
    const check={}, previous={}, press={defaultPrevented:false}, tab={code:'Tab',defaultPrevented:false};
    let top=10;
    const watch=watchReturn(press,check,previous,()=>[0,top]);
    press.defaultPrevented=true;
    assert.deepEqual(structuredClone(watch.sample()),{mouse:true,tab:null,path:'held',moved:false});
    watch.key(tab);
    tab.defaultPrevented=true;
    assert.deepEqual(structuredClone(watch.sample()),{mouse:true,tab:true,path:'held',moved:false});
    const direct=watchReturn(press,check,previous,()=>[0,top]);
    direct.key({code:'Tab',defaultPrevented:false});
    direct.focus({type:'blur',target:check});
    direct.focus({type:'focus',target:previous});
    top=20;
    assert.deepEqual(structuredClone(direct.sample()),{mouse:true,tab:false,path:'direct',moved:true});
    for (const [monitor,node] of [[watch,check],[direct,previous]]) {
      monitor.focus({type:'blur',target:node});
      monitor.focus({type:'focus',target:node});
      assert.equal(monitor.sample().path,'transient');
    }
  });

  test('holds the intended second row until release for '+source,async()=>{
    const ui=fixture(source);
    const [,input]=await ui.enter();
    let done=false;
    const pending=ui.call(check,{input}).then(answer=>{done=true;return answer;});
    await Promise.resolve();
    assert.equal(done,false);
    ui.advance(400);ui.release();
    const result={status:'evidence_missing',reason:'owner_unverified'};
    assert.deepEqual(structuredClone(await pending),{...input,...result});
    if(source==='matched') {
      const start=ui.call(trial,request('start'));
      const stop=ui.call(trial,request('stop'));
      assert.equal(ui.releaseStop(),true);
      assert.deepEqual(structuredClone(await stop),{version:1,visitId,operationId:null,status:'cancelled'});
      assert.equal(ui.releaseStart(),true);
      assert.deepEqual(structuredClone(await start),{version:1,visitId,operationId:null,status:'busy'});
    }
    assert.deepEqual((await ui.rows())[1],input);
    await assert.rejects(ui.call(check,{input}));
  });
}

for (const source of ['absent','unsupported','foreign']) {
  test('refuses model reads for '+source,async()=>{
    const ui=fixture(source);
    const [,input]=await ui.enter();
    assert.equal(ui.window.__KAREERO_SAVED_MODEL_CHECK__,1);
    assert.equal(ui.window.__KAREERO_LETTER_MODEL_TEST__,source==='absent'?undefined:source==='unsupported'?2:1);
    assert.equal(ui.window.isTauri,source==='foreign'?undefined:true);
    assert.throws(()=>{ui.window.__KAREERO_SAVED_MODEL_CHECK__=1;});
    if(source!=='absent') assert.throws(()=>{ui.window.__KAREERO_LETTER_MODEL_TEST__=1;});
    await assert.rejects(ui.call(check,{input}));
  });
}

test('only the two current trial visits can issue the installed test command',async()=>{
  assert.throws(()=>fixture('stale'));
  for(const source of ['original','absent','unsupported','foreign']) {
    const ui=fixture(source);
    const [,input]=await ui.enter();
    if(source==='original') {
      assert.equal(ui.window.__KAREERO_LETTER_MODEL_TEST__,undefined);
      const pending=ui.call(check,{input});
      ui.release();
      await pending;
    }
    await assert.rejects(ui.call(trial,request('start')));
  }
});

async function departing() {
  const ui=fixture('departure');
  await ui.enter();
  const start=ui.call(trial,request('start'));
  const stop=ui.call(trial,request('stop'));
  await ui.rows();
  return {...ui,start,stop};
}

test('one retirement on reopen holds Status until the bound cancellation and releases Start last',async()=>{
  const ui=await departing();
  let started=false,stopped=false,read=false;
  void ui.start.then(()=>{started=true;});
  void ui.stop.then(()=>{stopped=true;});
  ui.advance(1200);
  assert.equal(stopped,false);
  assert.equal(ui.releaseStop(),true);
  assert.deepEqual(structuredClone(await ui.stop),{version:1,visitId,operationId,status:'stopping'});
  ui.advance(500);
  const status=ui.call(trial,request('status',{operationId})).then(value=>{read=true;return value;});
  await Promise.resolve();
  assert.equal(read,false);
  assert.equal(ui.releaseStatus(),true);
  assert.deepEqual(structuredClone(await status),{version:1,visitId,operationId,status:'cancelled'});
  assert.equal(started,false);
  assert.equal(ui.releaseStart(),true);
  assert.deepEqual(structuredClone(await ui.start),{version:1,visitId,operationId,status:'checking'});
  assert.throws(ui.releaseStart);
});

test('rejects crossed visits, operation fields on Stop, aliases, optional authority and stale calls',async()=>{
  for (const body of [request('start',{visitId:'other'}),request('start',{visitId:visitId.toUpperCase()}),
    request('start',{visitId:operationId}),request('start',{operationId}),request('start',{prompt:'unexpected'}),
    request('stop'),{...request('start'),other:true}]) {
    const ui=fixture('departure');
    await ui.enter();
    await assert.rejects(ui.call(trial,body));
  }
  for(const [command,body] of [['stop',request('stop')],[trial,request('start')],[trial,request('stop',{operationId})],
    [trial,request('stop',{visitId:operationId})],[trial,request('stop',{version:2})],[trial,request('status',{operationId})]]) {
    const ui=fixture('departure');
    await ui.enter();
    void ui.call(trial,request('start'));
    await assert.rejects(ui.call(command,body));
  }
  for(const body of [request('status'),request('status',{operationId:visitId}),request('status',{operationId,visitId:operationId}),
    request('status',{operationId,extra:true}),request('stop')]) {
    const ui=await departing();
    ui.releaseStop();
    ui.advance(500);
    await assert.rejects(ui.call(trial,body));
  }
});

test('rejects premature, expired, repeated and out-of-order releases and reads',async()=>{
  for(const name of ['releaseStart','releaseStop','releaseStatus']) assert.throws(fixture('departure')[name]);
  const late=fixture('departure');
  await late.enter();
  void late.call(trial,request('start'));
  late.advance(5000);
  await assert.rejects(late.call(trial,request('stop')));
  for(const mode of ['start','status','late','repeat','early','before','skipped','late status','duplicate']) {
    const ui=await departing();
    const read=()=>ui.call(trial,request('status',{operationId}));
    if(mode==='start') assert.throws(ui.releaseStart);
    else if(mode==='status') assert.throws(ui.releaseStatus);
    else if(mode==='late') { ui.advance(5000); assert.throws(ui.releaseStop); }
    else if(mode==='before') { ui.advance(500); await assert.rejects(read()); }
    else {
      ui.releaseStop();
      if(mode==='repeat') assert.throws(ui.releaseStop);
      else if(mode==='early') { ui.advance(499); await assert.rejects(read()); }
      else if(mode==='skipped') assert.throws(ui.releaseStart);
      else {
        ui.advance(500);
        void read();
        if(mode==='late status') { ui.advance(5000); assert.throws(ui.releaseStatus); }
        else await assert.rejects(read());
      }
    }
  }
});

test('rejects crossed ports, ids, generations, extra data and repeated reads',async()=>{
  for (const change of [(a)=>a,(a,b)=>({...b,generation:a.generation}), (a,b)=>({...b,port:11435}),
    (a,b)=>({...b,connectionId:a.connectionId}), (a,b)=>({...b,version:2}),()=>null]) {
    const ui=fixture();
    const rows=await ui.enter();
    await assert.rejects(ui.call(check,{input:change(...rows)}));
    await assert.rejects(ui.call(check,{input:rows[1]}));
  }
  const ui=fixture();
  const [,input]=await ui.enter();
  void ui.call(check,{input});
  await assert.rejects(ui.call(check,{input}));
  assert.throws(ui.release);
});

test('rejects early or late release, lookup, writes and out-of-order setup',async()=>{
  assert.throws(fixture().release);
  for(const name of ['list_provider_models','configure_provider_connection','list_provider_connections',check]) {
    await assert.rejects(fixture().call(name));
  }
  const ui=fixture();
  const [,input]=await ui.enter();
  void ui.call(check,{input});
  ui.advance(9000);
  assert.throws(ui.release);
});

test('requires the named trial, complete isolated-use notice, native controls and adjacent live status',()=>{
  const {trialPanel}=fixture();
  const element=(tagName,textContent='',...children)=>({
    tagName,textContent,children,attrs:{},hidden:false,
    getAttribute(key){return this.attrs[key]??null;},
    hasAttribute(key){return Object.hasOwn(this.attrs,key);},
    get firstElementChild(){return this.children[0];},
  });
  const heading=element('H3','Try Qwen3 4B for cover letters');
  heading.id='letter-model-heading';
  const notice=element('P','Loads local files in isolation, uses up to 5 GiB of memory and stops automatically. No applicant text or saved server is used.');
  notice.id='letter-model-notice';
  const summary=element('SUMMARY','Installation instructions');
  const setup=element('P','On Linux ARM64, allow 7 GiB of free memory. Create letter-models/qwen3-4b inside Kareero’s local data folder, usually ~/.local/share/com.ejupilabs.kareero.');
  const files=element('P','Place Qwen3-4B-Q4_K_M.gguf and the extracted llama-b12648 folder from the llama.cpp Ubuntu ARM64 build there. Kareero won’t download these files.');
  const details=element('DETAILS','',summary,setup,files);
  details.open=false;
  const start=element('BUTTON','Test Qwen3 on this computer'),stop=element('BUTTON','Stop test');
  for(const node of [start,stop]) Object.assign(node,{tabIndex:0,type:'button'});
  start.attrs={'aria-disabled':'false','aria-describedby':notice.id};
  stop.attrs['aria-disabled']='true';
  stop.hidden=true;
  const status=element('P');
  status.attrs={role:'status','aria-live':'polite','aria-atomic':'true'};
  const wrapper=element('DIV','',status);
  wrapper.className='letter-model-answer';
  const group=element('DIV','',start,stop,wrapper);
  group.className='letter-model-controls';
  const panel=element('SECTION','',heading,notice,details,group);
  panel.attrs['aria-labelledby']=heading.id;
  const card={lastElementChild:panel};
  panel.parentElement=card;
  const read=(active=start)=>trialPanel(panel,card,active,node=>!node.hidden);
  assert.equal(read().trial,'ready');
  for(const [object,key,value] of [[heading,'textContent','Other'],[notice,'textContent','Loads local files.'],
    [files,'textContent','Other model'],[notice,'hidden',true],[details,'open',true],[start,'hidden',true],
    [start.attrs,'aria-describedby','wrong'],[stop,'hidden',false],[status.attrs,'role','other'],
    [status.attrs,'aria-atomic','false'],[status,'textContent','Passed'],[panel,'parentElement',{}]]) {
    const old=object[key];
    object[key]=value;
    assert.equal(read(),null);
    object[key]=old;
  }
  start.attrs['aria-disabled']='true';
  stop.attrs['aria-disabled']='false';
  stop.hidden=false;
  status.textContent='Checking the installation…';
  assert.equal(read().trial,'checking');
  stop.attrs['aria-disabled']='true';
  status.textContent='Stopping the test…';
  assert.equal(read(stop).trial,'stopping');
  start.attrs['aria-disabled']='false';
  status.textContent='Test cancelled. You can keep writing manually.';
  assert.equal(read(stop).trial,'cancelled');
  assert.equal(read(),null);
  stop.hidden=true;
  assert.equal(read().trial,'cancelled');
  wrapper.children.push(element('P'));
  assert.equal(read(),null);
});

test('requires both indexed references and both exact labels inside each header',()=>{
  const {indexedHeader} = fixture().window.modelVisit;
  for (const index of [0,1]) {
    const id = 'saved-model-label-'+index, note = {id:'saved-model-use-'+index,children:[]};
    const row = {getAttribute:key=>key==='aria-labelledby' ? id : null};
    const button = {getAttribute:key=>key==='aria-describedby' ? id+' '+note.id : null};
    const model = {tagName:'STRONG',textContent:'sample-model',children:[]};
    const port = {tagName:'SPAN',textContent:'Port '+(11434+index),children:[]};
    const header = {parentElement:row,id,children:[model,port],textContent:'sample-model '+port.textContent};
    const valid = () => indexedHeader(row,header,note,button,index);
    assert.equal(valid(),true);
    row.detachedLabel = model;
    header.children = [port];
    assert.equal(valid(),false);
    header.children = [model,port];
    header.parentElement = {};
    assert.equal(valid(),false);
    header.parentElement = row;
    header.id = 'saved-model-label-'+(1-index);
    assert.equal(valid(),false);
    header.id = id;
    port.textContent = 'Port '+(11435-index);
    header.textContent = 'sample-model '+port.textContent;
    assert.equal(valid(),false);
  }
});
