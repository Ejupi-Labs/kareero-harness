// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createGoalSearch } from './goal-search';
import { type Goal } from './local-goals';
import { type LocationDecision,type SearchAdapter,type SearchIntent,type SearchResult,type SearchReturn } from './local-search';

const goal:Goal={id:'11111111-1111-4111-8111-111111111111',title:'Environmental data internship',aim:'Use Python to analyze water-quality data',createdAt:'2026-12-01T10:00:00Z'};
const runId='22222222-2222-4222-8222-222222222222', checkpointId='33333333-3333-4333-8333-333333333333';
const stamp='2026-12-01T10:00:00Z';
const intent:SearchIntent={goalId:goal.id,runId,reviewId:'44444444-4444-4444-8444-444444444444',tool:'local_listing_fixture_v1',fixtureInput:{title:goal.title,aim:goal.aim}};
const inProgress:SearchResult={status:'pending',run:{...intent,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}};
const completed:SearchResult={status:'saved',run:{...intent,authorizedAt:stamp,phase:'outcome_saved',connectorEnteredAt:stamp,outcome:{kind:'empty',completedAt:stamp,resultCount:0}}};
const flush=async()=>{for(let n=0;n<16;n++)await Promise.resolve();};

function fixture(){
  let store:SearchReturn={goalId:goal.id,checkpoint:null,attempts:[]};
  let outcome:SearchResult={status:'absent'};
  const adapter:SearchAdapter={
    get:vi.fn(async()=>outcome),
    withdraw:vi.fn(async()=>({status:'withdrawn' as const})),
    prepare:vi.fn(async(_goal,decision:LocationDecision)=>{
      return {status:'review' as const,review:{...intent,reviewId:crypto.randomUUID(),fixtureInput:{title:goal.title,aim:goal.aim,...(typeof decision==='object'?{location:decision.required}:{})}}};
    }),
    start:vi.fn(async authorized=>{
      store={...store,checkpoint:null,attempts:[{runId,searchId:checkpointId,parentRun:null,fenced:false,retryEligible:false,legacy:false,fixtureInput:authorized.fixtureInput,lastStep:'connector_entered',events:[{kind:'authorized',recordedAt:stamp}]}]};
      outcome={status:'pending',run:{...inProgress.run!,...authorized}};return outcome;
    }),
    returnTo:vi.fn(async(id,command)=>{
      expect(id).toBe(goal.id);
      if(command.kind==='decide'){
        expect(command.expected).toEqual(store.checkpoint?.version??null);
        const fixtureInput={...intent.fixtureInput,...(typeof command.decision==='object' ? {location:command.decision.required} : {})};
        store={...store,checkpoint:{goalId:id,version:{checkpointId,revision:(store.checkpoint?.version.revision??0)+1},decision:command.decision,parentRun:null,fixtureInput}};
      }
      if(command.kind==='discard')store={...store,checkpoint:null};
      if(command.kind==='stopWaiting'){
        const row=store.attempts.find(a=>a.runId===command.runId);
        if(!row)throw new Error('Attempt unconfirmed');
        if(!row.events.some(e=>e.kind==='stopped_waiting'))row.events.push({kind:'stopped_waiting',recordedAt:stamp});
      }
      if(command.kind==='retry'){
        const row=store.attempts.find(a=>a.runId===command.runId && a.retryEligible);
        if(!row||store.checkpoint)throw new Error('Attempt unavailable');
        store={...store,checkpoint:{goalId:id,version:{checkpointId,revision:1},decision:'open',parentRun:row.runId,fixtureInput:intent.fixtureInput}};
      }
      return structuredClone(store);
    }),
    historical:vi.fn(async()=>outcome),
  };
  return {adapter,finish(){outcome={status:'saved',run:{...completed.run!,reviewId:outcome.run!.reviewId}};},fail(){
    const predecessor='55555555-5555-4555-8555-555555555555';
    outcome={status:'saved',run:{...intent,runId:predecessor,phase:'outcome_saved',authorizedAt:stamp,connectorEnteredAt:stamp,outcome:{kind:'failed',completedAt:stamp}}};
    store={goalId:goal.id,checkpoint:null,attempts:[{runId:predecessor,searchId:checkpointId,parentRun:null,fenced:false,retryEligible:true,legacy:false,fixtureInput:intent.fixtureInput,lastStep:'outcome_saved',events:[{kind:'outcome_saved',recordedAt:stamp}]}]};
    return predecessor;
  }};
}
let controller:ReturnType<typeof createGoalSearch>|undefined;
function mount(adapter:SearchAdapter){
  const detail=document.createElement('section');detail.className='detail';
  const heading=document.createElement('h1');heading.dataset.focus='detail-heading';heading.tabIndex=-1;heading.textContent=goal.title;
  const host=document.createElement('div');detail.append(heading,host);document.body.replaceChildren(detail);
  controller=createGoalSearch({adapter,announce:()=>{},makeId:()=>runId});
  controller.mount(host,goal);
  const control=(name:string)=>{const b=host.querySelector<HTMLButtonElement>('[data-search-action="'+name+'"]');expect(b).not.toBeNull();return b!;};
  return {host,heading,control,click:async(name:string)=>{control(name).click();await flush();}};
}
afterEach(()=>{controller?.dispose();document.body.replaceChildren(); vi.useRealTimers();});
it('returns from a cold mount to the original unanswered question and the chosen city without dispatch',async()=>{
  const {adapter}=fixture();let app=mount(adapter);await flush();
  await app.click('open');const note=app.host.querySelector<HTMLTextAreaElement>('#search-brief')!;
  note.value='Find internships near campus';note.dispatchEvent(new Event('input',{bubbles:true}));await app.click('prepare');
  expect(app.host.textContent).toContain('Choose a location');expect(adapter.start).not.toHaveBeenCalled();
  controller!.dispose();app=mount(adapter);await flush();await app.click('resume');
  const city=app.host.querySelector<HTMLInputElement>('#search-location')!;city.value='Bern';city.dispatchEvent(new Event('input',{bubbles:true}));
  await app.click('required');expect(app.host.textContent).toContain('Location: Bern');expect(adapter.start).not.toHaveBeenCalled();
  controller!.dispose();app=mount(adapter);await flush();expect(app.host.textContent).toContain('Last confirmed decision · Location: Bern');
  await app.click('resume');expect(adapter.prepare).toHaveBeenLastCalledWith(goal,{required:'Bern'},expect.any(String),{checkpointId,revision:2});
  expect(adapter.start).not.toHaveBeenCalled();await app.click('run');expect(adapter.start).toHaveBeenCalledTimes(1);
});
it('stops waiting on the original goal heading while keeping a late result available on explicit return',async()=>{
  vi.useFakeTimers();const setup=fixture();const app=mount(setup.adapter);await flush();await app.click('open');await app.click('prepare');await app.click('run');
  await app.click('stop');expect(document.activeElement).toBe(app.heading);expect(setup.adapter.returnTo).toHaveBeenCalledWith(goal.id,{kind:'stopWaiting',runId});
  setup.finish();await vi.advanceTimersByTimeAsync(2000);expect(document.activeElement).toBe(app.heading);
  expect(app.host.textContent).toContain('You left the waiting view');expect(app.host.textContent).toContain('Stop waiting was saved for this attempt');expect(app.host.textContent).not.toContain('0 opportunities');
  await app.click('check');expect(app.host.textContent).toContain('0 opportunities');expect(setup.adapter.start).toHaveBeenCalledTimes(1);
  controller!.dispose();const cold=mount(setup.adapter);await flush();
  expect(cold.host.textContent).toContain('Stop waiting was saved for this attempt');expect(cold.host.textContent).toContain('0 opportunities');
});
it('keeps the focused Stop waiting control usable across an unchanged pending refresh',async()=>{
  vi.useFakeTimers();const setup=fixture();const app=mount(setup.adapter);await flush();
  await app.click('open');await app.click('prepare');await app.click('run');await flush();
  const history=app.host.querySelector<HTMLDetailsElement>('details')!;
  history.open=true;
  const stop=app.control('stop');stop.focus();expect(document.activeElement).toBe(stop);
  await vi.advanceTimersByTimeAsync(500);await flush();
  expect(stop.isConnected).toBe(true);
  expect(document.activeElement).toBe(stop);
  expect(history.open).toBe(true);
  stop.click();await flush();
  expect(setup.adapter.returnTo).toHaveBeenCalledWith(goal.id,{kind:'stopWaiting',runId});
  expect(setup.adapter.start).toHaveBeenCalledTimes(1);
});
it('retires the prior Stop control when the same attempt has completed',async()=>{
  vi.useFakeTimers();const setup=fixture();const app=mount(setup.adapter);await flush();
  await app.click('open');await app.click('prepare');await app.click('run');await flush();
  const stop=app.control('stop');setup.finish();await vi.advanceTimersByTimeAsync(500);await flush();
  expect(stop.isConnected).toBe(false);
  expect(app.host.querySelector('[data-search-action="stop"]')).toBeNull();
  stop.click();await flush();
  expect(setup.adapter.returnTo).not.toHaveBeenCalledWith(goal.id,{kind:'stopWaiting',runId});
  expect(app.host.textContent).toContain('0 opportunities');
});
it('keeps focus and exact check available after a never-settling stop and a rejected repeated save',async()=>{
  vi.useFakeTimers(); const setup=fixture(); const app=mount(setup.adapter);await flush();
  await app.click('open');await app.click('prepare');await app.click('run');
  const normal=setup.adapter.returnTo!;let mode:'waiting'|'rejected'|'accepted'='waiting';
  setup.adapter.returnTo=async(goal,command)=>{
    if(command.kind==='stopWaiting' && mode==='waiting')return new Promise(()=>{});
    if(command.kind==='stopWaiting' && mode==='rejected')throw new Error('Write unavailable');
    return normal(goal,command);
  };
  await app.click('stop');expect(document.activeElement).toBe(app.heading);expect(app.host.textContent).toContain('Checking whether Stop');
  expect(app.control('check').getAttribute('aria-disabled')).not.toBe('true');expect(app.host.textContent).not.toContain('Stop waiting was saved for this attempt');
  await vi.advanceTimersByTimeAsync(10_001);expect(app.host.textContent).toContain('could not confirm whether Stop');
  mode='rejected';await app.click('save-stop');expect(app.host.textContent).toContain('could not confirm whether Stop');
  mode='accepted';await app.click('save-stop');expect(app.host.textContent).toContain('Stop waiting was saved for this attempt');
  expect(setup.adapter.start).toHaveBeenCalledTimes(1);
});
it('retains the original review for leaving after Stop cannot record an unadmitted attempt',async()=>{
  const {adapter}=fixture();
  adapter.start=vi.fn(async()=>({status:'unresolved' as const}));
  const app=mount(adapter);await flush();
  await app.click('open');await app.click('prepare');await app.click('run');await app.click('stop');
  const [submitted]=vi.mocked(adapter.start).mock.calls[0];
  expect(app.host.textContent).toContain('could not confirm whether Stop waiting was saved');
  expect(document.activeElement).toBe(app.heading);
  expect(await controller!.beforeLeave()).toBe(true);
  expect(adapter.withdraw).toHaveBeenCalledWith({reviewId:submitted.reviewId});
  expect(adapter.start).toHaveBeenCalledTimes(1);
});
it('reopens the saved decision after Check proves that the original attempt never started',async()=>{
  const {adapter}=fixture();
  adapter.start=vi.fn(async()=>({status:'unresolved' as const}));
  const app=mount(adapter);await flush();
  await app.click('open');
  const note=app.host.querySelector<HTMLTextAreaElement>('#search-brief')!;
  note.value='near campus';note.dispatchEvent(new Event('input',{bubbles:true}));
  await app.click('prepare');await app.click('open-location');await app.click('run');await app.click('stop');
  const [submitted]=vi.mocked(adapter.start).mock.calls[0];
  vi.mocked(adapter.get).mockResolvedValueOnce({status:'not_started'});
  await app.click('check');
  expect(adapter.get).toHaveBeenLastCalledWith(goal.id,submitted.runId,submitted);
  expect(app.host.textContent).toContain('This search was not started');
  expect(app.host.textContent).not.toContain('Stop waiting was saved');
  expect(app.host.textContent).not.toContain('0 opportunities');
  await app.click('resume');
  expect(app.host.textContent).toContain('Nothing is searched until you choose Run search');
  expect(adapter.prepare).toHaveBeenCalledTimes(2);
  expect(adapter.start).toHaveBeenCalledTimes(1);
});
it('detaches an outstanding start and keeps a late completed result available without stealing focus',async()=>{
  const setup=fixture();let settle!:()=>void;
  const start=setup.adapter.start;setup.adapter.start=async input=>{
    await new Promise<void>(resolve=>{settle=resolve;});await start(input);setup.finish();return setup.adapter.get(goal.id);
  };
  const app=mount(setup.adapter);await flush();await app.click('open');await app.click('prepare');await app.click('run');
  await app.click('stop');expect(document.activeElement).toBe(app.heading);expect(app.host.textContent).toContain('could not confirm');
  settle();await flush();expect(app.host.textContent).not.toContain('0 opportunities');expect(document.activeElement).toBe(app.heading);
  await app.click('check');expect(app.host.textContent).toContain('0 opportunities');expect(app.host.textContent).not.toContain('Stop waiting was saved for this attempt');
});
it('leaves moved focus alone when an earlier history lookup returns late',async()=>{
  const setup=fixture();const previous=setup.fail();
  let finish!:()=>void;setup.adapter.historical=async()=>{
    await new Promise<void>(resolve=>{finish=resolve;});return setup.adapter.get(goal.id,previous);
  };
  const app=mount(setup.adapter);await flush();
  expect(app.host.textContent).toContain('Original location: Open');expect(app.host.textContent).toContain('Last confirmed step: Outcome saved');
  await app.click('history');app.heading.focus();finish();await flush();expect(document.activeElement).toBe(app.heading);
});
it('binds the summary and Stop control to the active run when history also contains a newer fenced run',async()=>{
  const {adapter}=fixture();
  const newer='66666666-6666-4666-8666-666666666666';
  adapter.get=async()=>({...inProgress,run:{...inProgress.run!,fixtureInput:{...intent.fixtureInput,location:'Bern'}}});
  adapter.returnTo=vi.fn(async()=>({goalId:goal.id,checkpoint:null,attempts:[
    {runId,searchId:checkpointId,parentRun:null,fixtureInput:{...intent.fixtureInput,location:'Bern'},lastStep:'connector_entered',fenced:false,retryEligible:false,legacy:false,events:[]},
    {runId:newer,searchId:newer,parentRun:null,fixtureInput:{title:'Outreach',aim:'Meet local organisers',location:'Lugano'},lastStep:'authorized',fenced:true,retryEligible:true,legacy:false,events:[]},
  ]}));
  const app=mount(adapter);await flush();
  expect(app.host.textContent).toContain('Original location: Bern. Last confirmed step: Fixture entered');
  expect(app.host.textContent).toContain('Search is in progress');
  const newerRow=app.host.querySelector(`button[data-run="${newer}"]`)!.closest('li')!;
  expect(newerRow.textContent).toContain('Original title: Outreach');
  expect(newerRow.textContent).toContain('Original aim: Meet local organisers');
  expect(app.host.querySelector('[data-search-action="retry"]')).toBeNull();
  await app.click('stop');
  expect(adapter.returnTo).toHaveBeenLastCalledWith(goal.id,{kind:'stopWaiting',runId});
});
it('renders an earlier outcome under its selected row and ignores a delayed selection for a different run',async()=>{
  const {adapter}=fixture();
  const other='77777777-7777-4777-8777-777777777777';
  adapter.get=async()=>completed;
  adapter.returnTo=async()=>({goalId:goal.id,checkpoint:null,attempts:[other,runId].map(id=>({
    runId:id,searchId:id,parentRun:null,fenced:false,retryEligible:false,legacy:true,fixtureInput:intent.fixtureInput,lastStep:'outcome_saved',events:[],
  }))});
  let release!:(result:SearchResult)=>void;
  adapter.historical=async(_goal,id)=>id===other ? new Promise(resolve=>{release=resolve;}) : completed;
  const app=mount(adapter);await flush();
  const select=async(id:string)=>{app.host.querySelector<HTMLButtonElement>(`[data-search-action="history"][data-run="${id}"]`)!.click();await flush();};
  await select(other);await select(runId);
  release({status:'saved',run:{...completed.run!,runId:other,outcome:{kind:'failed',completedAt:stamp}}});await flush();
  expect(app.host.textContent).not.toContain('Search failed');
  const row=()=>app.host.querySelector(`[data-search-action="history"][data-run="${other}"]`)!.closest('li')!;
  expect(row().textContent).not.toContain('0 opportunities');
  adapter.historical=async()=>({status:'saved',run:{...completed.run!,runId:other,outcome:{kind:'failed',completedAt:stamp}}});
  await select(other);
  expect(row().textContent).toContain('Search failed');
  // An otherwise valid response for a different attempt cannot label this row.
  adapter.historical=async()=>completed;await select(other);
  expect(row().textContent).toContain('could not be checked');
  expect(row().textContent).not.toContain('0 opportunities');
  adapter.historical=async()=>({status:'saved',run:{...completed.run!,runId:other,fixtureInput:{...intent.fixtureInput,aim:'Changed aim'}}});
  await select(other);expect(row().textContent).toContain('could not be checked');
});
it('keeps Stop waiting available for a newly submitted child with only its fenced predecessor in cached history',async()=>{
  const setup=fixture();const predecessor=setup.fail();
  const normal=setup.adapter.returnTo!;
  setup.adapter.returnTo=async(goal,command)=>{
    const result=await normal(goal,command);
    const previous=result.attempts.find(row=>row.runId===predecessor);
    if(previous)previous.fenced=true;
    return result;
  };
  setup.adapter.start=vi.fn(()=>new Promise<SearchResult>(()=>{}));
  const app=mount(setup.adapter);await flush();
  await app.click('retry');await app.click('run');
  expect(app.host.textContent).not.toContain('The previous attempt ended');
  expect(app.host.querySelector('[data-search-action="resume"]')).toBeNull();
  expect(app.host.querySelector('[data-search-action="retry"]')).toBeNull();
  await app.click('stop');
  expect(app.host.textContent).toContain('You left the waiting view');
  expect(app.host.textContent).toContain('could not confirm whether Stop waiting was saved');
  expect(setup.adapter.start).toHaveBeenCalledTimes(1);
});
it('permits declining a retry and requires a new review and explicit start from the same failed attempt',async()=>{
  const setup=fixture();const predecessor=setup.fail();
  const app=mount(setup.adapter);await flush();
  expect(app.host.textContent).toContain('Search failed');
  await app.click('retry');expect(setup.adapter.returnTo).toHaveBeenCalledWith(goal.id,{kind:'retry',runId:predecessor});
  expect(app.host.textContent).toContain('Review search');expect(setup.adapter.start).not.toHaveBeenCalled();
  await app.click('back');await app.click('discard');expect(setup.adapter.start).not.toHaveBeenCalled();
  await app.click('retry');await app.click('run');
  expect(setup.adapter.start).toHaveBeenCalledTimes(1);
  expect(setup.adapter.start).toHaveBeenCalledWith(expect.objectContaining({goalId:goal.id,runId,fixtureInput:intent.fixtureInput}));
  expect(runId).not.toBe(predecessor);
});
