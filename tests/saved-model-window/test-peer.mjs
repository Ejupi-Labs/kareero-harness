import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';

const script = new vm.Script(readFileSync(new URL('./peer.js',import.meta.url),'utf8'));
const check = 'check_saved_local_model';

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
    const [one,two] = await call('list_provider_connections');
    assert.equal(one.model,two.model);
    assert.equal(one.endpoint,'http://127.0.0.1:11434');
    assert.equal(two.endpoint,'http://127.0.0.1:11435');
    assert.notEqual(one.id,two.id);
    assert.notEqual(one.generation,two.generation);
    return [one,two].map(row=>({version:1,connectionId:row.id,generation:row.generation}));
  }
  async function enter() { await call('get_today'); return rows(); }
  return {call,enter,rows,window,release:window.modelVisit.release,advance:ms=>{elapsed+=ms;}};
}

for (const source of ['matched','stale']) {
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
    const result=source==='stale'?{status:'stale'}:{status:'evidence_missing',reason:'owner_unverified'};
    assert.deepEqual(structuredClone(await pending),{...input,...result});
    assert.deepEqual((await ui.rows())[1],input);
    await assert.rejects(ui.call(check,{input}));
  });
}

for (const source of ['original','absent','unsupported','foreign']) {
  test('refuses model reads for '+source,async()=>{
    const ui=fixture(source);
    const [,input]=await ui.enter();
    assert.equal(ui.window.__KAREERO_SAVED_MODEL_CHECK__,source==='absent'?undefined:source==='unsupported'?2:1);
    assert.equal(ui.window.isTauri,source==='foreign'?undefined:true);
    if(source!=='absent') assert.throws(()=>{ui.window.__KAREERO_SAVED_MODEL_CHECK__=1;});
    await assert.rejects(ui.call(check,{input}));
  });
}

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
