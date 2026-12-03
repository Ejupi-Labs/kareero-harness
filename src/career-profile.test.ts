// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCareerProfile } from './career-profile';
import { createProfileAdapter } from './local-profile-facts';
import type { ConfirmationIntent, ConfirmationResult, Fact, ProfileAdapter } from './local-profile-facts';
const ids=['123e4567-e89b-42d3-a456-426614174000','123e4567-e89b-42d3-a456-426614174001','123e4567-e89b-42d3-a456-426614174002'];
const stamp='2026-11-29T13:40:00.123Z';
const flush=async()=>{for(let i=0;i<8;i++) await Promise.resolve();};
const deferred=<T>()=>{let resolve!:(v:T)=>void;const promise=new Promise<T>(r=>{resolve=r;});return {promise,resolve};};
let root: HTMLElement;
let instance: ReturnType<typeof createCareerProfile>;
function action(name:string) { const el=Array.from(root.querySelectorAll<HTMLButtonElement>('[data-profile-action]')).find(e=>e.dataset.profileAction===name); if(!el) throw new Error('Missing '+name); return el; }
function field(name:string,value:string) { const el=root.querySelector<HTMLInputElement | HTMLTextAreaElement>('#profile-'+name)!; el.value=value; el.dispatchEvent(new Event('input',{bubbles:true})); }
function submit() { root.querySelector<HTMLFormElement>('#profile-form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true})); }
function setup() {
  let records:Fact[]=[]; let cursor=0;
  const list=vi.fn<ProfileAdapter['list']>(async()=>({ok:true,value:[...records]}));
  const get=vi.fn<ProfileAdapter['get']>(async id=>({ok:true,value:records.find(f=>f.id===id)??null}));
  const confirm=vi.fn<ProfileAdapter['confirm']>(async (input:ConfirmationIntent)=>{
    const fact:Fact={id:input.factId??input.requestId,revision:input.requestId,kind:input.kind,contribution:input.contribution,source:input.source,confirmedAt:stamp};
    records=[fact,...records.filter(f=>f.id!==fact.id)];
    return {outcome:'committed',receipt:{requestId:input.requestId,factId:fact.id,baseRevision:input.expectedRevision,resultRevision:input.requestId,confirmedAt:stamp},currentFact:fact};
  });
  const check=vi.fn<ProfileAdapter['check']>().mockResolvedValue({outcome:'no_receipt',baseMatches:true,currentFact:null});
  const announce=vi.fn<(message:string)=>void>();
  const adapter={list,get,confirm,check}; instance=createCareerProfile({adapter,makeId:()=>ids[cursor++],deadlineMs:10,onBack:vi.fn(),announce}); instance.mount(root);
  return {adapter,list,get,confirm,check,announce,records:()=>records};
}
beforeEach(()=>{root=document.createElement('main');document.body.append(root);});
afterEach(()=>{instance?.dispose();document.body.replaceChildren();vi.useRealTimers();});

describe('career profile',()=>{
  it('reviews normalized project text and preserves both source and independently added employment',async()=>{
    const m=setup();await flush();action('add').click(); expect(document.activeElement?.id).toBe('profile-contribution');
    field('contribution','  Built a map\nfor a team  '); submit(); expect(document.activeElement?.id).toBe('profile-source'); expect(m.confirm).not.toHaveBeenCalled();
    field('source','Course report'); submit(); expect(root.textContent).toContain('Built a map\nfor a team'); expect(root.textContent).toContain('Course report'); expect(root.textContent).toContain('Not yet confirmed');
    action('confirm').click();await flush();expect(root.textContent).toContain('Confirmed by you');expect(m.records()).toHaveLength(1);expect(action('add')).toBeTruthy();
    action('add').click();const kind=root.querySelector<HTMLSelectElement>('#profile-kind')!;kind.value='employment';kind.dispatchEvent(new Event('change',{bubbles:true}));field('contribution','Trained colleagues');field('source','Onboarding notes');submit();action('confirm').click();await flush();
    expect(m.records().map(f=>f.kind)).toEqual(['employment','project']); expect(root.textContent).toContain('Course report'); expect(root.textContent).toContain('Onboarding notes');
    action('edit:'+ids[1]).click();await flush();expect(m.get).toHaveBeenCalledWith(ids[1]);field('contribution','Changed training');submit();action('decline').click();expect(m.records()[0].contribution).toBe('Trained colleagues');expect(m.records()[1].source).toBe('Course report');
  });
  it('renders literal source text and preserves raw leading newlines through edit and review',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','\nHello\nWorld');field('source','<img src=x>');submit(); expect(root.querySelector('img')).toBeNull();expect(root.textContent).toContain('<img src=x>');
    action('edit-draft').click();expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('\nHello\nWorld'); expect(m.confirm).not.toHaveBeenCalled();
  });
  it('reconfirms one fact by its current base without changing the other',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Project');field('source','Project source');submit();action('confirm').click();await flush();
    action('add').click();const kind=root.querySelector<HTMLSelectElement>('#profile-kind')!;kind.value='employment';kind.dispatchEvent(new Event('change',{bubbles:true}));field('contribution','Employment');field('source','Employment source');submit();action('confirm').click();await flush();
    action('edit:'+ids[1]).click();await flush();field('contribution','Revised employment');submit();action('confirm').click();await flush();
    expect(m.confirm.mock.calls[2][0]).toMatchObject({requestId:ids[2],factId:ids[1],expectedRevision:ids[1],contribution:'Revised employment'});
    expect(m.records()).toHaveLength(2);expect(m.records().find(f=>f.id===ids[0])).toMatchObject({revision:ids[0],source:'Project source'});
    expect(m.records().find(f=>f.id===ids[1])).toMatchObject({revision:ids[2],source:'Employment source'});
  });
  it('declines a suggestion against a confirmed fact without a write',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Original');field('source','Evidence');submit();action('confirm').click();await flush();const original=m.records()[0];
    expect(instance.injectSuggestion({kind:'project',contribution:'Suggestion',source:'Another source'},original)).toBe(true);
    expect(root.textContent).toContain('Proposed by a test fixture');action('decline').click();expect(m.confirm).toHaveBeenCalledTimes(1);expect(m.records()[0]).toEqual(original);
  });
  it('distinguishes an unavailable profile from an empty one and offers retry',async()=>{
    const m=setup();await flush();m.list.mockResolvedValueOnce({ok:false}).mockResolvedValueOnce({ok:true,value:[]}); instance.unmount(); instance.mount(root); await flush();
    expect(root.textContent).toContain('Career profile could not be refreshed');expect(root.textContent).not.toContain('No confirmed facts yet');action('retry-list').click();await flush();expect(root.textContent).toContain('No confirmed facts yet');
  });
  it('uses the same unconfirmed review for a synthetic suggestion and decline writes nothing',async()=>{
    const m=setup();await flush();expect(instance.injectSuggestion({kind:'project',contribution:'Mapped water use',source:'Campus project'})).toBe(true);
    expect(root.textContent).toContain('Proposed by a test fixture');expect(root.textContent).toContain('Campus project');action('edit-draft').click();field('source','Updated source');submit();action('decline').click();
    expect(m.confirm).not.toHaveBeenCalled();expect(m.records()).toEqual([]);
  });
  it('keeps the original invoke alive and requires a post-settlement negative check before retry',async()=>{
    vi.useFakeTimers();const m=setup();await flush();const pending=deferred<ConfirmationResult>();m.confirm.mockReturnValueOnce(pending.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);expect(root.textContent).toContain('can’t yet confirm');
    action('check').click();await flush();expect(root.textContent).toContain('still unresolved');expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    pending.resolve({outcome:'failure',code:'save_not_written',settled:true});await flush();action('check').click();await flush();expect(action('retry-save')).toBeTruthy();
    action('retry-save').click();await flush();expect(m.confirm).toHaveBeenCalledTimes(2);expect(m.confirm.mock.calls[0][0]).toEqual(m.confirm.mock.calls[1][0]);expect(root.textContent).toContain('Confirmed by you');
  });
  it('does not use a check started before the original invocation settled to authorize retry',async()=>{
    vi.useFakeTimers();const m=setup();await flush();const pending=deferred<ConfirmationResult>();const checking=deferred<Awaited<ReturnType<ProfileAdapter['check']>>>();
    m.confirm.mockReturnValueOnce(pending.promise);m.check.mockReturnValueOnce(checking.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);action('check').click();
    pending.resolve({outcome:'failure',code:'save_not_written',settled:true});await flush();checking.resolve({outcome:'no_receipt',baseMatches:true,currentFact:null});await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();action('check').click();await flush();expect(action('retry-save')).toBeTruthy();
  });
  it('keeps focus outside the profile if the person moved it while a check completed',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_not_written',settled:true});
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();
    const pending=deferred<Awaited<ReturnType<ProfileAdapter['check']>>>();m.check.mockReturnValueOnce(pending.promise);action('check').focus();action('check').click();
    const outside=document.createElement('button');document.body.append(outside);outside.focus();pending.resolve({outcome:'no_receipt',baseMatches:true,currentFact:null});await flush();expect(document.activeElement).toBe(outside);
  });
  it('lets a settled validation failure return the untouched raw draft for correction',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'validation',field:'source',settled:true});
    action('add').click();field('contribution','  Built a map  ');field('source','  Course  ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('rejected without writing');action('repair').click();
    expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('  Built a map  ');
    expect(root.querySelector<HTMLInputElement>('#profile-source')!.value).toBe('  Course  ');expect(document.activeElement?.id).toBe('profile-source');
  });
  it('uses an exact recovered receipt while showing a newer current fact',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});
    action('add').click();field('contribution','Original');field('source','Course');submit();action('confirm').click();await flush();
    m.check.mockResolvedValueOnce({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[1],kind:'project',contribution:'Newer',source:'Course',confirmedAt:stamp}});
    m.list.mockResolvedValueOnce({ok:true,value:[{id:ids[0],revision:ids[1],kind:'project',contribution:'Newer',source:'Course',confirmedAt:stamp}]});
    action('check').click();await flush();expect(root.textContent).toContain('A newer confirmed revision');expect(root.textContent).toContain('Newer');
  });
  it.each(['success','known','unknown'] as const)('keeps keyboard focus through waiting and %s',async mode=>{
    const m=setup();await flush();const pending=deferred<ConfirmationResult>();m.confirm.mockReturnValueOnce(pending.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').focus();action('confirm').click();
    expect(document.activeElement?.getAttribute('data-profile-action')).toBe('wait');expect(document.activeElement?.getAttribute('aria-disabled')).toBe('true');
    if(mode==='success') pending.resolve({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}});
    else pending.resolve({outcome:'failure',code:mode==='known'?'save_not_written':'save_outcome_unknown',settled:mode==='known'});
    await flush();expect(document.activeElement?.getAttribute('data-focus')).toBe(mode==='success'?'profile-heading':'confirmation-action');
  });
  it('keeps the specifically verified fact visible when its list refresh fails',async()=>{
    const m=setup();await flush();m.list.mockResolvedValueOnce({ok:false});action('add').click();field('contribution','Verified map');field('source','Report');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('Career profile could not be refreshed');expect(root.textContent).toContain('Verified map');expect(root.textContent).toContain('Other facts have not been refreshed');expect(action('add')).toBeTruthy();
  });
  it('withholds a second deliberate retry of the same intent',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValue({outcome:'failure',code:'save_not_written',settled:true});
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();action('retry-save').click();await flush();action('check').click();await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(root.textContent).toContain('already been retried');expect(m.confirm).toHaveBeenCalledTimes(2);
  });
  it('makes saved fact edits unavailable while a retained draft owns the profile',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Existing');field('source','Evidence');submit();action('confirm').click();await flush();
    action('add').click();field('contribution','Unfinished');action('back-list').click();await flush();
    const disabled=action('edit:'+ids[0]);expect(disabled.disabled).toBe(true);expect(disabled.getAttribute('aria-describedby')).toBe('profile-draft-hint');
    expect(root.querySelector('#profile-draft-hint')?.textContent).toContain('Resume it to finish or discard it');disabled.click();expect(m.get).not.toHaveBeenCalled();
    action('resume').click();action('discard-edit').click();expect(action('edit:'+ids[0]).disabled).toBe(false);expect(root.textContent).toContain('Draft discarded');expect(document.activeElement?.getAttribute('data-focus')).toBe('add');
  });
  it('keeps the edit unavailable during conflict recovery and explains how to resume',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Existing');field('source','Evidence');submit();action('confirm').click();await flush();
    action('edit:'+ids[0]).click();await flush();field('contribution','Changed');submit();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'request_conflict',settled:true});action('confirm').click();await flush();
    action('back-list').click();await flush();expect(action('edit:'+ids[0]).disabled).toBe(true);expect(action('resume').textContent).toContain('Resume');
    expect(root.querySelector('#profile-draft-hint')?.textContent).toContain('save needs attention');
  });
  it('announces validation, unknown and verified save through its host callback only',async()=>{
    const m=setup();await flush();action('add').click();submit();expect(m.announce).toHaveBeenLastCalledWith('Enter what you did.');
    field('contribution','Built a map');field('source','Course');submit();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});action('confirm').click();await flush();
    expect(m.announce).toHaveBeenLastCalledWith(expect.stringContaining('can’t confirm'));expect(root.querySelector('[role="status"]')).toBeNull();
    m.check.mockResolvedValueOnce({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}});
    action('check').click();await flush();expect(m.announce).toHaveBeenLastCalledWith('Confirmed by you and saved on this device.');expect(root.querySelector('[role="status"]')).toBeNull();
  });
  it('uses the actual adapter to retry an exact pre-worker no-write only after checking the base',async()=>{
    const inputs:ConfirmationIntent[]=[];let checks=0;
    const invoke=vi.fn(async (command:string,args?:Record<string,unknown>):Promise<unknown>=>{
      if(command==='list_profile_facts') return {facts:[]};
      if(command==='check_profile_confirmation'){checks++;return {outcome:'no_receipt',baseMatches:true,currentFact:null};}
      if(command==='confirm_profile_fact'){
        const input=args!.input as ConfirmationIntent;inputs.push(input);if(inputs.length===1) throw {code:'save_not_written'};
        return {outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}};
      }
      throw new Error('unexpected command');
    });
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','  Built a map  ');field('source',' Course ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('The save did not write');expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    action('check').click();await flush();expect(checks).toBe(1);action('retry-save').click();await flush();expect(inputs).toHaveLength(2);expect(inputs[1]).toEqual(inputs[0]);
  });
  it('uses the actual adapter to repair an exact generic native validation rejection',async()=>{
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{if(command==='list_profile_facts')return {facts:[]};if(command==='confirm_profile_fact')throw {code:'validation'};throw new Error('unexpected');});
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','  Draft  ');field('source',' Course ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('rejected without writing');action('repair').click();expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('  Draft  ');expect(document.activeElement?.id).toBe('profile-contribution');
  });
  it('never promotes a timed-out invocation or a JavaScript Error to settled no-write',async()=>{
    vi.useFakeTimers();let reject!: (error:unknown)=>void;const pending=new Promise<unknown>((_,fail)=>{reject=fail;});
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{if(command==='list_profile_facts')return {facts:[]};if(command==='confirm_profile_fact')return pending;if(command==='check_profile_confirmation')return {outcome:'no_receipt',baseMatches:true,currentFact:null};throw new Error('unexpected');});
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],deadlineMs:10,onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','Draft');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    reject(Object.assign(new Error('transport'),{code:'save_not_written'}));await flush();action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(invoke.mock.calls.filter(([name])=>name==='confirm_profile_fact')).toHaveLength(1);
  });
  it.each(['wrong-receipt-id','occupied-base'] as const)('withholds a retry through the actual adapter for %s',async mode=>{
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{
      if(command==='list_profile_facts')return {facts:[]};
      if(command==='confirm_profile_fact')throw mode==='wrong-receipt-id' ? {code:'save_not_written',settledRequestId:ids[1]} : {code:'save_not_written'};
      if(command==='check_profile_confirmation')return mode==='wrong-receipt-id' ? {outcome:'no_receipt',baseMatches:true,currentFact:null} : {outcome:'no_receipt',baseMatches:false,currentFact:{id:ids[0],revision:ids[1],kind:'project',contribution:'Other saved work',source:'Other source',confirmedAt:stamp}};
      throw new Error('unexpected');
    });
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','Draft');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(invoke.mock.calls.filter(([name])=>name==='confirm_profile_fact')).toHaveLength(1);
  });
  it('does not retry after an uncorrelated transport failure or unchanged base alone',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(m.confirm).toHaveBeenCalledTimes(1);
    action('back-list').click();await flush();expect(root.textContent).toContain('Resume and check draft');
  });
});
