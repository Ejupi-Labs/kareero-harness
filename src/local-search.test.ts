import { afterEach, describe, expect, it, vi } from 'vitest';
import { createSearchAdapter, type SearchIntent } from './local-search';
import type { Goal } from './local-goals';

const goal: Goal = { id:'123e4567-e89b-42d3-a456-426614174000', title:'Environmental data internship', aim:'Use Python to analyze water-quality data', createdAt:'2026-12-01T10:00:00.000Z' };
const other='123e4567-e89b-42d3-a456-426614174001';
const reviewId='opaque-review-one';
let prepSequence=100;
const nextPreparation=()=>`123e4567-e89b-42d3-a456-${String(++prepSequence).padStart(12,'0')}`;
const fixtureInput={title:goal.title,aim:goal.aim};
const intent: SearchIntent = {runId:other,goalId:goal.id,reviewId,tool:'local_listing_fixture_v1',fixtureInput};
const stamp='2026-12-01T09:10:00.000Z';
const observation={fixtureRef:'Local listing fixture / Water Quality Data Intern',title:'Water Quality Data Intern',observedAt:'2026-12-01T09:00:00.000Z',reasons:[{goal:'Environmental data internship',source:'This is an internship.'},{goal:'Use Python to analyze water-quality data',source:'Use Python to analyze water sampling records.'}],location:null,pay:null};
const run={...intent,authorizedAt:stamp,phase:'outcome_saved',connectorEnteredAt:stamp,outcome:{kind:'match',completedAt:stamp,resultCount:1,observation}};
const response={status:'saved',run};
const deferred=<T>()=>{let resolve!:(value:T)=>void;const promise=new Promise<T>(r=>resolve=r);return {promise,resolve};};
afterEach(()=>vi.useRealTimers());

it('reads the original criteria for each history row and rejects a row without its reviewed title',async()=>{
  const original={title:'Earlier internship goal',aim:null,location:'Bern'};
  const row={runId:other,searchId:other,parentRun:null,legacy:true,fenced:false,retryEligible:false,
    fixtureInput:original,lastStep:'outcome_saved',events:[]};
  const call=vi.fn().mockResolvedValue({goalId:goal.id,checkpoint:null,attempts:[row]});
  const adapter=createSearchAdapter(call);
  expect((await adapter.returnTo(goal.id,{kind:'read'})).attempts[0].fixtureInput).toEqual(original);
  call.mockResolvedValue({goalId:goal.id,checkpoint:null,attempts:[{...row,fixtureInput:{aim:null,location:'Bern'}}]});
  await expect(adapter.returnTo(goal.id,{kind:'read'})).rejects.toThrow('Attempt history unavailable');
});

describe('goal search adapter',()=>{
  it('prepares exact saved goal and open location without dispatch or location filter',async()=>{
    const call=vi.fn().mockResolvedValue({status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput});
    const adapter=createSearchAdapter(call);
    const preparationId=nextPreparation();
    expect(await adapter.prepare(goal,'open',preparationId)).toEqual({status:'review',review:{reviewId,goalId:goal.id,tool:intent.tool,fixtureInput}});
    expect(call).toHaveBeenCalledOnce();expect(call).toHaveBeenCalledWith('prepare_goal_search',{input:{goalId:goal.id,locationDecision:'open',preparationId}});
  });
  it('accepts only the exact clarification and sends no invented draft or fixture data',async()=>{
    const question='Which city or region should I use for “near campus”, or should I leave location open?';
    const call=vi.fn().mockResolvedValue({status:'clarification',question});
    const preparationId=nextPreparation();
    expect(await createSearchAdapter(call).prepare(goal,'needs_location',preparationId)).toEqual({status:'clarification',question});
    expect(call).toHaveBeenCalledWith('prepare_goal_search',{input:{goalId:goal.id,locationDecision:'needs_location',preparationId}});
    call.mockResolvedValueOnce({status:'clarification',question:'Other question'});
    expect(await createSearchAdapter(call).prepare(goal,'needs_location',nextPreparation())).toEqual({status:'unavailable'});
  });
  it('withholds altered review, unsupported fields, changed goal and unreviewed location',async()=>{
    const values=[{status:'review',reviewId,goalId:other,tool:intent.tool,fixtureInput}, {status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput:{...fixtureInput,location:'Zurich'}}, {status:'review',reviewId,goalId:goal.id,tool:'other',fixtureInput}, {status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput,extra:true}];
    const call=vi.fn();const adapter=createSearchAdapter(call);
    for (const value of values) {call.mockResolvedValueOnce(value);expect(await adapter.prepare(goal,'open',nextPreparation())).toEqual({status:'unavailable'});}
    expect(call).toHaveBeenCalledTimes(values.length);
  });
  it('requires an exact explicitly reviewed required location',async()=>{
    const call=vi.fn().mockResolvedValue({status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput:{...fixtureInput,location:'Zurich'}});const a=createSearchAdapter(call);
    expect((await a.prepare(goal,{required:'Zurich'},nextPreparation())).status).toBe('review');
    expect(await a.prepare(goal,{required:'Geneva'},nextPreparation())).toEqual({status:'unavailable'});
    expect(await a.prepare(goal,{required:' Zurich '},nextPreparation())).toEqual({status:'unavailable'});expect(call).toHaveBeenCalledTimes(2);
  });
  it('keeps prepare, withdrawal and start promises alive across an elapsed UI deadline',async()=>{
    vi.useFakeTimers();const pending=deferred<unknown>();const call=vi.fn().mockReturnValue(pending.promise);const a=createSearchAdapter(call,5);
    const prepare=a.prepare(goal,'open',nextPreparation());let settled=false;void prepare.then(()=>settled=true);await vi.advanceTimersByTimeAsync(500);expect(settled).toBe(false);
    pending.resolve({status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput});expect((await prepare).status).toBe('review');
    const startPending=deferred<unknown>();call.mockReturnValueOnce(startPending.promise);const started=a.start(intent);let startSettled=false;void started.then(()=>startSettled=true);await vi.advanceTimersByTimeAsync(500);expect(startSettled).toBe(false);startPending.resolve(response);expect((await started).status).toBe('saved');
    const withdrawPending=deferred<unknown>();call.mockReturnValueOnce(withdrawPending.promise);const withdrawn=a.withdraw({reviewId});let withdrawSettled=false;void withdrawn.then(()=>withdrawSettled=true);await vi.advanceTimersByTimeAsync(500);expect(withdrawSettled).toBe(false);withdrawPending.resolve({status:'withdrawn'});expect((await withdrawn).status).toBe('withdrawn');
  });
  it('pins the saved goal and required location while preparation is outstanding',async()=>{
    const pending=deferred<unknown>();const call=vi.fn().mockReturnValue(pending.promise);const a=createSearchAdapter(call);
    const saved={...goal};const decision={required:'Zurich'};const preparationId=nextPreparation();const result=a.prepare(saved,decision,preparationId);
    saved.title='Changed';decision.required='Geneva';
    pending.resolve({status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput:{...fixtureInput,location:'Zurich'}});
    expect((await result).status).toBe('review');
    expect(call).toHaveBeenCalledWith('prepare_goal_search',{input:{goalId:goal.id,locationDecision:{required:'Zurich'},preparationId}});
  });
  it('distinguishes withdrawal, admission, stale and unknown without inferring completion',async()=>{
    const call=vi.fn();const a=createSearchAdapter(call);
    for(const status of ['withdrawn','already_admitted','stale'] as const) {call.mockResolvedValueOnce({status});expect(await a.withdraw({reviewId})).toEqual({status});}
    call.mockResolvedValueOnce({status:'withdrawn',extra:true});expect(await a.withdraw({reviewId})).toEqual({status:'unavailable'});
    call.mockRejectedValueOnce({code:'withdrawn'});expect(await a.withdraw({reviewId})).toEqual({status:'unavailable'});
  });
  it('uses one canonical preparation ID and never issues a second prepare for it',async()=>{
    const pending=deferred<unknown>();const call=vi.fn().mockReturnValue(pending.promise);const a=createSearchAdapter(call);const preparationId=nextPreparation();
    const first=a.prepare(goal,'open',preparationId);
    expect(await a.prepare(goal,'open',preparationId)).toEqual({status:'unavailable'});
    expect(await a.prepare({...goal,id:other},'open',preparationId)).toEqual({status:'unavailable'});
    expect(await a.prepare(goal,'open','invalid')).toEqual({status:'unavailable'});
    expect(call).toHaveBeenCalledOnce();expect(call).toHaveBeenCalledWith('prepare_goal_search',{input:{goalId:goal.id,locationDecision:'open',preparationId}});
    pending.resolve({status:'review',reviewId,goalId:goal.id,tool:intent.tool,fixtureInput});expect((await first).status).toBe('review');
    expect(await a.prepare(goal,'open',preparationId)).toEqual({status:'unavailable'});expect(call).toHaveBeenCalledOnce();
  });
  it('withdraws by the exact known review or exact goal and preparation and rejects mixed targets',async()=>{
    const call=vi.fn().mockResolvedValue({status:'withdrawn'});const a=createSearchAdapter(call);const preparationId=nextPreparation();
    expect(await a.withdraw({reviewId})).toEqual({status:'withdrawn'});
    expect(call).toHaveBeenLastCalledWith('withdraw_goal_search_review',{input:{reviewId}});
    expect(await a.withdraw({goalId:goal.id,preparationId})).toEqual({status:'withdrawn'});
    expect(call).toHaveBeenLastCalledWith('withdraw_goal_search_review',{input:{goalId:goal.id,preparationId}});
    for (const target of [{reviewId,goalId:goal.id,preparationId},{goalId:other,preparationId:'bad'},{preparationId},{goalId:goal.id}] as never[]) expect(await a.withdraw(target)).toEqual({status:'unavailable'});
    expect(call).toHaveBeenCalledTimes(2);
  });
  it('allows exact retirement retry while the original receipt is still unresolved',async()=>{
    const first=deferred<unknown>();const call=vi.fn().mockReturnValueOnce(first.promise).mockResolvedValueOnce({status:'withdrawn'});
    const a=createSearchAdapter(call);const target={goalId:goal.id,preparationId:nextPreparation()};
    const old=a.withdraw(target);const retry=a.withdraw(target);
    expect(await retry).toEqual({status:'withdrawn'});expect(call).toHaveBeenCalledTimes(2);
    expect(call.mock.calls[0]).toEqual(call.mock.calls[1]);
    first.resolve({status:'withdrawn'});expect(await old).toEqual({status:'withdrawn'});
  });
  it('pins the exact intent before awaiting a single start invocation',async()=>{
    const delayed=deferred<unknown>();const call=vi.fn().mockReturnValue(delayed.promise);const a=createSearchAdapter(call);const mutable:SearchIntent={...intent,fixtureInput:{...fixtureInput}};
    const result=a.start(mutable);mutable.fixtureInput.title='changed';delayed.resolve(response);
    expect(await result).toEqual(response);expect(call).toHaveBeenCalledOnce();expect(call).toHaveBeenCalledWith('start_goal_search',{input:intent});
  });
  it('rejects altered, cross-goal, cross-run or partial outcomes without attributing them',async()=>{
    const call=vi.fn();const a=createSearchAdapter(call);
    const bad=[{status:'saved',run:{...run,goalId:other}},{status:'saved',run:{...run,runId:goal.id}},{status:'saved',run:{...run,reviewId:'other'}},{status:'saved',run:{...run,fixtureInput:{...fixtureInput,aim:'other'}}},{status:'saved',run:{...run,outcome:{...run.outcome,resultCount:0}}},{status:'saved',run:{...run,outcome:{...run.outcome,observation:{...observation,reasons:[observation.reasons[0],observation.reasons[0]]}}}},{status:'saved',run:{...run,phase:'dispatch_claimed'}},{status:'saved',run:{...run,extra:true}}];
    for(const value of bad){call.mockResolvedValueOnce(value);expect(await a.start(intent)).toEqual({status:'unavailable'});}
  });
  it('shows zero only for completed empty and omits counts on failure',async()=>{
    const call=vi.fn();const a=createSearchAdapter(call);
    for(const outcome of [{kind:'empty',completedAt:stamp,resultCount:0},{kind:'failed',completedAt:stamp},{kind:'interrupted',completedAt:stamp}]){call.mockResolvedValueOnce({status:'saved',run:{...run,outcome}});expect((await a.start(intent)).status).toBe('saved');}
    call.mockResolvedValueOnce({status:'saved',run:{...run,outcome:{kind:'failed',completedAt:stamp,resultCount:0}}});expect(await a.start(intent)).toEqual({status:'unavailable'});
  });
  it('requires exact goal, run and original immutable request on recovery reads',async()=>{
    const call=vi.fn().mockResolvedValue(response);const a=createSearchAdapter(call);
    expect(await a.get(goal.id)).toEqual(response);expect(call).toHaveBeenLastCalledWith('get_goal_search',{input:{goalId:goal.id}});
    expect(await a.get(goal.id,other,intent)).toEqual(response);expect(call).toHaveBeenLastCalledWith('get_goal_search',{input:{goalId:goal.id,runId:other}});
    const count=call.mock.calls.length;expect(await a.get(goal.id,other)).toEqual({status:'unavailable'});expect(call).toHaveBeenCalledTimes(count);
    call.mockResolvedValueOnce({status:'saved',run:{...run,reviewId:'other'}});expect(await a.get(goal.id,other,intent)).toEqual({status:'unavailable'});
  });
  it('rejects a claimed match when the required location has no fixture evidence',async()=>{
    const required:SearchIntent={...intent,fixtureInput:{...fixtureInput,location:'Zurich'}};
    const call=vi.fn().mockResolvedValue({status:'saved',run:{...run,fixtureInput:required.fixtureInput}});
    expect(await createSearchAdapter(call).start(required)).toEqual({status:'unavailable'});
  });
  it('binds both evidence links to the exact reviewed goal while allowing multiline aims',async()=>{
    const multiline='Use Python to analyze\nwater-quality data';
    const submitted:SearchIntent={...intent,fixtureInput:{title:goal.title,aim:multiline}};
    const evidence={...observation,observedAt:'2026-12-01T09:00:00Z',reasons:[observation.reasons[0],{goal:multiline,source:'Use Python to analyze water sampling records.'}]};
    const saved={status:'saved',run:{...run,fixtureInput:submitted.fixtureInput,outcome:{...run.outcome,observation:evidence}}};
    const call=vi.fn().mockResolvedValueOnce(saved).mockResolvedValueOnce({status:'saved',run:{...saved.run,outcome:{...saved.run.outcome,observation:{...evidence,reasons:[evidence.reasons[0],{...evidence.reasons[1],goal:'unreviewed'}]}}}});
    const a=createSearchAdapter(call);expect((await a.start(submitted)).status).toBe('saved');expect(await a.start(submitted)).toEqual({status:'unavailable'});
  });
  it('requires an entry witness for pending or observed and saved outcomes',async()=>{
    const call=vi.fn();const a=createSearchAdapter(call);
    const {connectorEnteredAt,...withoutEntry}=run;
    for (const value of [{status:'saved',run:withoutEntry},{status:'pending',run:{...withoutEntry,phase:'dispatch_claimed',outcome:undefined}},{status:'observed_save_unconfirmed',run:{...withoutEntry,phase:'dispatch_claimed'}}]) {
      if (value.status==='pending') delete (value.run as {outcome?:unknown}).outcome;
      call.mockResolvedValueOnce(value);expect(await a.start(intent)).toEqual({status:'unavailable'});
    }
  });
  it('recognizes a settled refusal only for Start or a check for the original intent',async()=>{
    const call=vi.fn().mockResolvedValue({status:'not_started'});const a=createSearchAdapter(call);
    expect(await a.start(intent)).toEqual({status:'not_started'});expect(await a.get(goal.id)).toEqual({status:'unavailable'});
    expect(await a.get(goal.id,intent.runId,intent)).toEqual({status:'not_started'});
    expect(await a.historical!(goal.id,intent.runId)).toEqual({status:'unavailable'});
    call.mockRejectedValueOnce({status:'not_started'});expect(await a.start(intent)).toEqual({status:'unavailable'});
  });
  it('bounds read-only status while leaving absent distinct from failure',async()=>{
    vi.useFakeTimers();const call=vi.fn().mockResolvedValueOnce({status:'absent'}).mockReturnValueOnce(new Promise(()=>{}));const a=createSearchAdapter(call,10);
    expect(await a.get(goal.id)).toEqual({status:'absent'});const pending=a.get(goal.id);await vi.advanceTimersByTimeAsync(11);expect(await pending).toEqual({status:'unavailable'});
  });
});
