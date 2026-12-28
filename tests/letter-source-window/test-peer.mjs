import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { TextEncoder } from 'node:util';

const source = readFileSync(new URL('./peer.js', import.meta.url), 'utf8');
function peer(kind = 'campaign', revision = 'current') {
  const context = { window: { letterCase: { source: kind, revision } }, TextEncoder };
  runInNewContext(source, context);
  return { context, run: code => runInNewContext(code, context) };
}
test('first reverse keeps final cancellation and intervening focus or movement', () => {
  const context = { window: { letterCase: { source: 'campaign', revision: 'current' } },
    document: {}, TextEncoder, requestAnimationFrame() {}, scrollX: 0, scrollY: 0 };
  runInNewContext(source.replace('  let returning;', '  window.watch = watchReturn; return;'), context);
  const check = {}, review = {}, press = { defaultPrevented: false };
  const tab = { code: 'Tab', defaultPrevented: false };
  const direct = context.window.watch(press, check, review);
  press.defaultPrevented = true;
  direct.key(tab);
  assert.deepEqual({ ...direct.result() }, { mouse: true, tab: false, focus: 'check', moved: false });
  direct.transition('focusout', check);
  direct.transition('focusin', review);
  tab.defaultPrevented = true;
  assert.deepEqual({ ...direct.result() }, { mouse: true, tab: true, focus: 'review', moved: false });
  for (const owner of [check, {}]) {
    const changed = context.window.watch(press, check, review);
    changed.key(tab);
    changed.transition('focusout', check);
    changed.transition('focusin', owner);
    changed.transition('focusout', owner);
    changed.transition('focusin', review);
    context.scrollY++;
    changed.sample();
    context.scrollY--;
    changed.sample();
    assert.deepEqual({ ...changed.result() }, { mouse: true, tab: true, focus: 'transient', moved: true });
  }
});

const start = `
const invoke = window.__TAURI_INTERNALS__.invoke;
const id = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const goalId = id(203), campaignId = id(201), assessmentId = id(202), contextId = id(204);
await invoke('get_today');
await invoke('open_saved_goal_entry', {input:{id:goalId}});
window.__TAURI_INTERNALS__.transformCallback(() => {}, false);
await invoke('plugin:event|listen', {event:'local-search-completed', target:{kind:'WebviewWindow',label:'main'}, handler:41});
await invoke('list_goal_campaign_shortlist', {goalId,includeRetainedPanta:true});
await invoke('get_goal_browser_listings', {goalId});
await invoke('list_goal_manual_listings', {goalId,afterListingId:null});
await invoke('list_goal_vacancies', {input:{goalId}});
await invoke('get_goal_search', {input:{goalId}});
await invoke('return_to_goal_search', {goalId,command:{kind:'read'}});
let row;
if (window.letterCase.source === 'panta') {
  window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener('local-search-completed',51);
  await invoke('plugin:event|unlisten',{event:'local-search-completed',eventId:51});
  await invoke('get_goal_agent_session',{input:{goalId}});
  await invoke('get_goal_agent_choices',{input:{goalId}});
  const list=await invoke('manage_goal_packet_candidate',{input:{version:1,action:'list',goalId,before:null}});
  const item=list.candidates[0];
  row=await invoke('manage_goal_packet_candidate',{input:{version:1,action:'adopt_panta',goalId,contextId,assessmentId,candidateDigest:item.candidateDigest}});

} else {
  const item=await invoke('manage_goal_packet_candidate',{input:{version:1,action:'get',goalId,campaignId,assessmentId}});
  row=await invoke('manage_goal_packet_candidate',{input:{version:1,action:'adopt',goalId,campaignId,assessmentId,candidateDigest:item.candidateDigest}});
}
await invoke('list_career_documents',{input:{before:null}});
await invoke('list_campaign_document_packets',{input:{goalId,before:null}});
if (window.letterCase.source === 'panta') {
  await invoke('manage_goal_packet_candidate',{input:{version:1,action:'get_panta',goalId,contextId,assessmentId}});
}
const facts=(await invoke('list_profile_facts')).facts;
await invoke('list_career_documents',{input:{before:null}});
await invoke('list_campaign_materials',{input:{goalId,before:null}});
const context=window.letterCase.source === 'panta' ? {pantaContextId:contextId,assessmentId,selection:row.selection} : {campaignId,assessmentId,selection:row.selection};
await invoke('read_campaign_cv_draft',{input:{context,draftId:undefined}});
function request(i) { const f=facts[i]; return {input:{action:'check_letter_inputs',request:{...context,kind:'letter',language:window.letterCase.source === 'panta' ? 'fr-CH' : 'it',facts:[{id:f.id,revision:f.revision,wording:f.contribution}],narrative:null},publication:row.eligibility.observationRevision}}; }
`;
async function setup(p) { await p.run(`(async()=>{${start} globalThis.testInvoke=invoke; globalThis.testRequest=request;})()`); }
const value = (p, expr) => JSON.parse(JSON.stringify(p.run(expr)));

test('campaign requires explicit release and returns one exact local count', async () => {
  const p=peer(); await setup(p);
  const result=p.run("testInvoke('review_campaign_material',testRequest(0))");
  assert.deepEqual(value(p,'window.letterProof.snapshot()').pending,true);
  p.run('window.letterProof.release()');
  assert.deepEqual(JSON.parse(JSON.stringify(await result)),{status:'checked',factCount:1,selectedBytes:69});
  assert.deepEqual(value(p,'window.letterProof.snapshot()').checks,1);
  await assert.rejects(p.run("testInvoke('review_campaign_material',testRequest(0))"));
  assert.equal(value(p,'window.letterProof.snapshot()').failed,true);
});

test('Panta rechecks original publication, refuses large fact then checks corrected fact', async () => {
  const p=peer('panta'); await setup(p);
  let result=p.run("testInvoke('review_campaign_material',testRequest(0))");
  p.run('window.letterProof.release()');
  assert.deepEqual(JSON.parse(JSON.stringify(await result)),{status:'fact_size'});
  result=p.run("testInvoke('review_campaign_material',testRequest(1))");
  p.run('window.letterProof.release()');
  assert.deepEqual(JSON.parse(JSON.stringify(await result)),{status:'checked',factCount:1,selectedBytes:87});
  assert.equal(value(p,'window.letterProof.snapshot()').checks,2);
  assert.equal(value(p,'window.letterProof.snapshot()').calls.filter(x=>x==='manage_goal_packet_candidate').length,3);
});

test('baseline refuses check; wrong publication, source and reordered fact fail closed', async () => {
  for (const [kind,revision,expression] of [
    ['campaign','before',"testRequest(0)"],
    ['campaign','current',"({...testRequest(0),input:{...testRequest(0).input,publication:{}}})"],
    ['campaign','current',"({...testRequest(0),input:{...testRequest(0).input,request:{...testRequest(0).input.request,language:'fr-CH'}}})"],
    ['panta','current','testRequest(1)'],
  ]) {
    const p=peer(kind,revision); await setup(p);
    await assert.rejects(p.run(`testInvoke('review_campaign_material',${expression})`));
    assert.equal(value(p,'window.letterProof.snapshot()').failed,true);
  }
});

test('extra commands and checks while pending are refused', async () => {
  const p=peer(); await setup(p);
  p.run("testInvoke('review_campaign_material',testRequest(0))");
  await assert.rejects(p.run("testInvoke('review_campaign_material',testRequest(0))"));
  assert.equal(value(p,'window.letterProof.snapshot()').failed,true);
  const q=peer(); await setup(q);
  await assert.rejects(q.run("testInvoke('generate_campaign_material',{})"));
  assert.equal(value(q,'window.letterProof.snapshot()').failed,true);
});

test('bootstrap rejects unknown or preexisting bridge and premature adoption', async () => {
  assert.throws(()=>peer('unknown'));
  assert.throws(()=>runInNewContext(source,{window:{letterCase:{source:'campaign',revision:'current'},letterProof:{}},TextEncoder}));
  const p=peer();
  await assert.rejects(p.run("window.__TAURI_INTERNALS__.invoke('manage_goal_packet_candidate',{input:{action:'adopt'}})"));
  assert.equal(value(p,'window.letterProof.snapshot()').failed,true);
});

test('a live document cannot check automatically without its trusted activation', async () => {
  const p = peer();
  await setup(p);
  p.run('globalThis.document = {}');
  await assert.rejects(p.run("testInvoke('review_campaign_material',testRequest(0))"));
  assert.equal(value(p,'window.letterProof.snapshot()').checks, 0);
});

test('rejects duplicate lookup and adoption without the typed lookup', async () => {
  const lookup = "await invoke('manage_goal_packet_candidate',{input:{version:1,action:'get',goalId,campaignId,assessmentId}})";
  for (const replacement of ["{candidateDigest:'a'.repeat(64)}", lookup + ';' + lookup]) {
    const p = peer();
    await assert.rejects(p.run(`(async()=>{${start.replace(lookup,replacement)}})()`));
    assert.equal(value(p,'window.letterProof.snapshot()').failed, true);
  }
});

test('refuses operation IDs, altered source bindings, sparse facts, extra wording and wrong revisions', async () => {
  for (const change of ["r.operationId = 'extra'", "r.selection.postingIndex++", "delete r.facts[0]",
      "r.facts[0].wording += ' changed'", "r.facts[0].revision = r.facts[0].id", "r.facts.extra = true",
      "r.pantaContextId = r.campaignId", "a.input.publication.identity.postingId = '43'"]) {
    const p = peer();
    await setup(p);
    await assert.rejects(p.run(`(async()=>{const a=testRequest(0), r=a.input.request; ${change};
      await testInvoke('review_campaign_material',a)})()`));
    assert.equal(value(p,'window.letterProof.snapshot()').failed,true);
  }
});

test('rounded fact probes keep original samples and never shift a center or edge', () => {
  const fixture = { window: { letterCase: { source: 'campaign', revision: 'before' } }, TextEncoder };
  runInNewContext(source.replace("if (typeof document === 'undefined') return;",
    'globalThis.probes = probePoints; return;'), fixture);
  const corners = ['TopLeft','TopRight','BottomLeft','BottomRight'].map(c => 'border'+c+'Radius');
  for (const scale of [16,32]) {
    const radius = scale * .4, size = scale * 1.2;
    const style = {transform:'none',clipPath:'none',...Object.fromEntries(corners.map(c=>[c,radius+'px']))};
    const bounds = {left:0,top:0,right:size,bottom:size};
    const {original,adjusted} = fixture.probes(bounds,style,true);
    assert.equal(original.length,9);
    for (const i of [1,3,4,5,7]) assert.deepEqual(original[i],adjusted[i]);
    const distance = ([x,y]) => Math.hypot(radius-Math.min(x,size-x),radius-Math.min(y,size-y));
    for (const i of [0,2,6,8]) {
      assert.ok(distance(original[i]) > radius);
      assert.ok(distance(adjusted[i]) < radius);
    }
    for (const key of corners) assert.equal(fixture.probes(bounds,{...style,[key]:undefined},true),null);
    const plain = fixture.probes(bounds,style,false);
    assert.deepEqual(plain.adjusted,original);
  }
});

test('only unavailable hints join the exact source explanation on the focused check', () => {
  const fixture = { window: { letterCase: { source: 'campaign', revision: 'current' } },
    TextEncoder, document:{}, requestAnimationFrame() {} };
  runInNewContext(source.replace('  function targets() {',
    'globalThis.related = namesSources; globalThis.labels = messages; return; function targets() {'),fixture);
  const description = {id:'sources',children:[],
    textContent:'Counts original contributions, the selected excerpt, job title and employer. No model is contacted.'};
  const check = {textContent:'Check model draft inputs',children:[]};
  const status = {tagName:'P',id:'sources-status',children:[],getAttribute:()=>null,hasAttribute:()=>false};
  for (const [text,kind] of fixture.labels) {
    status.textContent = text;
    const hint = ['language','fact'].includes(kind);
    check.getAttribute = () => hint ? 'sources sources-status' : 'sources';
    assert.equal(fixture.related(check,description,status),true);
    for (const mutation of [{id:'detached'}, {children:[{}]}, {getAttribute:()=> 'off'}, {hasAttribute:()=>true}])
      assert.equal(fixture.related(check,description,{...status,...mutation}),false);
    assert.equal(fixture.related(check,{...description,textContent:'Counts original contributions.'},status),false);
    check.getAttribute = () => hint ? 'sources' : 'sources sources-status';
    assert.equal(fixture.related(check,description,status),false);
  }
  assert.equal(fixture.labels.get('Use it for Italian or fr-CH for Swiss French.'),'language');
  assert.equal(fixture.labels.get('Checking sources on this device…'),'pending');
  for (const count of [69,87]) assert.equal(fixture.labels.get('1 confirmed fact · '+count+
    ' of 12,288 UTF-8 bytes. Text fits. Model, full request and token limit still unchecked.'),'checked-'+count);
});
