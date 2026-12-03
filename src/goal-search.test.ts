// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createGoalSearch } from './goal-search';
import type { Goal } from './local-goals';
import type { PrepareResult, SearchAdapter, SearchIntent, SearchResult, SearchReview, WithdrawResult } from './local-search';

const ids = ['123e4567-e89b-42d3-a456-426614174000','123e4567-e89b-42d3-a456-426614174001','123e4567-e89b-42d3-a456-426614174002','123e4567-e89b-42d3-a456-426614174003','123e4567-e89b-42d3-a456-426614174004','123e4567-e89b-42d3-a456-426614174005'];
const goal: Goal = { id:ids[0], title:'Environmental data internship', aim:'Use Python to analyze water-quality data', createdAt:'2026-12-01T09:00:00.000Z' };
const other: Goal = { ...goal, id:ids[1], title:'Explore GIS internships' };
const stamp = '2026-12-01T09:00:00.000Z';
const flush = async () => { for (let i=0;i<12;i++) await Promise.resolve(); };
const deferred = <T,>() => { let resolve!: (value:T)=>void; const promise=new Promise<T>(r=>{resolve=r;}); return {promise,resolve}; };
const reviewed = (): SearchReview => ({ reviewId:'review-token', goalId:goal.id, tool:'local_listing_fixture_v1', fixtureInput:{title:goal.title,aim:goal.aim} });
function saved(intent: SearchIntent, status: 'saved' | 'observed_save_unconfirmed' = 'saved'): SearchResult {
  return {status,run:{...intent,authorizedAt:stamp,phase:status === 'saved' ? 'outcome_saved' : 'dispatch_claimed',connectorEnteredAt:stamp,outcome:{kind:'match',completedAt:stamp,resultCount:1,observation:{fixtureRef:'Local listing fixture / Water Quality Data Intern',title:'Water Quality Data Intern',observedAt:stamp,location:null,pay:null,reasons:[{goal:'Internship',source:'This is an internship.'},{goal:'Python and water',source:'Use Python to analyze water sampling records.'}]}}}};
}
let root: HTMLElement;
let instance: ReturnType<typeof createGoalSearch>;
function action(name:string) { const el=root.querySelector<HTMLButtonElement>(`[data-search-action="${name}"]`); if (!el) throw new Error('Missing '+name); return el; }
function field(name:string,value:string) { const el=root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`#search-${name}`)!; el.value=value; el.dispatchEvent(new Event('input',{bubbles:true})); }
function setup() {
  const adapter: SearchAdapter = {
    prepare:vi.fn<SearchAdapter['prepare']>(async (_goal,decision) => decision === 'needs_location' ? {status:'clarification',question:'Which city or region should I use for “near campus”, or should I leave location open?'} : {status:'review',review:reviewed()}),
    withdraw:vi.fn<SearchAdapter['withdraw']>(async()=>({status:'withdrawn'})),
    start:vi.fn<SearchAdapter['start']>(async intent=>saved(intent)),
    get:vi.fn<SearchAdapter['get']>(async()=>({status:'absent'})),
  };
  const announce=vi.fn<(message:string)=>void>();
  let prepareIndex=3;
  instance=createGoalSearch({adapter,announce,makeId:()=>ids[2],makePrepareId:()=>ids[prepareIndex++],deadlineMs:10});instance.mount(root,goal);
  return {adapter,announce};
}
async function review() { action('open').click();action('prepare').click();await flush(); }
beforeEach(()=>{root=document.createElement('main');document.body.append(root);});
afterEach(()=>{instance?.dispose();document.body.replaceChildren();vi.useRealTimers();});

describe('goal search lifecycle',()=>{
  it('does not prepare or dispatch on mount, and needs separate clarification and authorization',async()=>{
    const m=setup();await flush();expect(m.adapter.prepare).not.toHaveBeenCalled();expect(m.adapter.start).not.toHaveBeenCalled();
    action('open').click();field('brief','Find internships near campus');action('prepare').click();await flush();
    expect(root.textContent).toContain('Which city or region');expect(m.adapter.start).not.toHaveBeenCalled();
    action('open-location').click();await flush();expect(root.textContent).toContain('Local listing fixture');expect(root.textContent).toContain('Open · no location filter');
    action('run').click();await flush();expect(m.adapter.start).toHaveBeenCalledTimes(1);expect(root.textContent).toContain('Water Quality Data Intern');
    const links=root.querySelectorAll<HTMLAnchorElement>('a[href^="#search-evidence-"]');expect(links).toHaveLength(2);expect(links[0].hash).not.toBe(links[1].hash);expect(root.querySelector(links[0].hash)?.textContent).toContain('internship');expect(links[0].getAttribute('aria-label')).toContain('This is an internship.');
    const time=root.querySelector('time')!;expect(time.dateTime).toBe(stamp);expect(time.textContent).toBe('1 December 2026, 09:00 UTC');expect(root.textContent?.match(/Local listing fixture/g)).toHaveLength(1);
    expect(root.textContent).toContain('Location: Unknown');expect(root.textContent).toContain('Pay: Unknown');
  });
  it('with no review allows immediate navigation, then disables a review synchronously and shares withdrawal',async()=>{
    const m=setup();await flush();expect(instance.beforeLeave()).toBe(true);await review();
    const waiting=deferred<WithdrawResult>();vi.mocked(m.adapter.withdraw).mockReturnValueOnce(waiting.promise);
    const first=instance.beforeLeave(), second=instance.beforeLeave();expect(action('run').getAttribute('aria-disabled')).toBe('true');action('run').click();
    expect(m.adapter.start).not.toHaveBeenCalled();expect(m.adapter.withdraw).toHaveBeenCalledTimes(1);
    waiting.resolve({status:'withdrawn'});expect(await first).toBe(true);expect(await second).toBe(true);
  });
  it('fences the exact preparation without awaiting a late review and ignores that response',async()=>{
    const m=setup();await flush();const waiting=deferred<PrepareResult>();vi.mocked(m.adapter.prepare).mockReturnValueOnce(waiting.promise);
    action('open').click();action('prepare').click();const leaving=instance.beforeLeave();expect(m.adapter.withdraw).toHaveBeenCalledWith({goalId:goal.id,preparationId:ids[3]});expect(await leaving).toBe(true);
    instance.unmount();instance.mount(root,other);await flush();waiting.resolve({status:'review',review:reviewed()});await flush();expect(root.textContent).not.toContain('Review search');expect(m.adapter.start).not.toHaveBeenCalled();
  });
  it('retries the same exact retirement after timeout without assuming it succeeded',async()=>{
    vi.useFakeTimers();const m=setup();await flush();await review();const waiting=deferred<WithdrawResult>();vi.mocked(m.adapter.withdraw).mockReturnValueOnce(waiting.promise);
    const first=instance.beforeLeave();await vi.advanceTimersByTimeAsync(11);expect(await first).toBe(false);const second=instance.beforeLeave();expect(m.adapter.withdraw).toHaveBeenCalledTimes(2);
    expect(vi.mocked(m.adapter.withdraw).mock.calls[0][0]).toEqual(vi.mocked(m.adapter.withdraw).mock.calls[1][0]);expect(await second).toBe(true);waiting.resolve({status:'withdrawn'});await flush();expect(instance.beforeLeave()).toBe(true);
  });
  it('does not let a superseded retirement waiter leave a newly prepared review',async()=>{
    vi.useFakeTimers();const m=setup();await flush();await review();const old=deferred<WithdrawResult>(), retry=deferred<WithdrawResult>();
    vi.mocked(m.adapter.withdraw).mockReturnValueOnce(old.promise).mockReturnValueOnce(retry.promise);
    const first=instance.beforeLeave();await vi.advanceTimersByTimeAsync(11);expect(await first).toBe(false);const second=instance.beforeLeave();
    old.resolve({status:'withdrawn'});await flush();action('open').click();action('prepare').click();await flush();expect(root.textContent).toContain('Review search');
    retry.resolve({status:'withdrawn'});expect(await second).toBe(false);expect(action('run').getAttribute('aria-disabled')).not.toBe('true');expect(m.adapter.start).not.toHaveBeenCalled();
  });
  it('does not allow a stale or unknown withdrawal to authorize leaving',async()=>{
    const m=setup();await flush();await review();vi.mocked(m.adapter.withdraw).mockResolvedValueOnce({status:'stale'}).mockResolvedValueOnce({status:'unavailable'});
    expect(await instance.beforeLeave()).toBe(false);expect(await instance.beforeLeave()).toBe(false);expect(m.adapter.start).not.toHaveBeenCalled();
  });
  it('clears an unavailable preparation by its retained goal and preparation identity',async()=>{
    const m=setup();await flush();vi.mocked(m.adapter.prepare).mockResolvedValueOnce({status:'unavailable'});
    action('open').click();action('prepare').click();await flush();expect(root.textContent).toContain('could not be cleared');
    expect(await instance.beforeLeave()).toBe(true);expect(m.adapter.withdraw).toHaveBeenCalledWith({goalId:goal.id,preparationId:ids[3]});expect(m.adapter.start).not.toHaveBeenCalled();
  });
  it('disables the focused clearing retry and shows progress until the withdrawal settles',async()=>{
    const m=setup();await flush();vi.mocked(m.adapter.prepare).mockResolvedValueOnce({status:'unavailable'});
    action('open').click();action('prepare').click();await flush();
    const waiting=deferred<WithdrawResult>();vi.mocked(m.adapter.withdraw).mockReturnValueOnce(waiting.promise);
    const retry=action('retry-retirement');retry.focus();retry.click();
    const clearing=action('retry-retirement');
    expect(clearing.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(clearing);
    expect(root.textContent).toContain('Clearing the previous review…');
    expect(root.textContent).not.toContain('could not be cleared');
    clearing.click();expect(m.adapter.withdraw).toHaveBeenCalledTimes(1);
    waiting.resolve({status:'unavailable'});await flush();
    expect(action('retry-retirement').getAttribute('aria-disabled')).toBeNull();
    expect(document.activeElement).toBe(action('retry-retirement'));
    expect(root.textContent).toContain('could not be cleared');
  });
  it('does not steal focus when a preparation completes after focus left the component',async()=>{
    const m=setup();await flush();const waiting=deferred<PrepareResult>();vi.mocked(m.adapter.prepare).mockReturnValueOnce(waiting.promise);
    action('open').click();action('prepare').focus();action('prepare').click();const outside=document.createElement('button');document.body.append(outside);outside.focus();
    waiting.resolve({status:'review',review:reviewed()});await flush();expect(root.textContent).toContain('Review search');expect(document.activeElement).toBe(outside);
  });
  it('pins one request and keeps a late result out of another goal and its live region',async()=>{
    const m=setup();await flush();await review();const waiting=deferred<SearchResult>();vi.mocked(m.adapter.start).mockReturnValueOnce(waiting.promise);
    action('run').click();const intent=vi.mocked(m.adapter.start).mock.calls[0][0];expect(m.adapter.start).toHaveBeenCalledTimes(1);
    vi.mocked(m.adapter.withdraw).mockResolvedValueOnce({status:'already_admitted'});expect(await instance.beforeLeave()).toBe(true);instance.unmount();instance.mount(root,other);await flush();
    const outside=document.createElement('button');document.body.append(outside);outside.focus();m.announce.mockClear();waiting.resolve(saved(intent));await flush();
    expect(root.textContent).not.toContain('Water Quality Data Intern');expect(m.announce).not.toHaveBeenCalled();expect(document.activeElement).toBe(outside);expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
  it('retains observed evidence if an exact check is absent or mismatches the observed result',async()=>{
    const m=setup();await flush();await review();vi.mocked(m.adapter.start).mockImplementationOnce(async intent=>saved(intent,'observed_save_unconfirmed'));
    action('run').click();await flush();expect(root.textContent).toContain('save is unconfirmed');
    const intent=vi.mocked(m.adapter.start).mock.calls[0][0];vi.mocked(m.adapter.get).mockResolvedValueOnce({status:'absent'});
    action('check').click();await flush();expect(root.textContent).toContain('save is unconfirmed');expect(m.adapter.get).toHaveBeenLastCalledWith(goal.id,intent.runId,intent);
    const changed=saved(intent);changed.run!.outcome!.observation!.fixtureRef='different';vi.mocked(m.adapter.get).mockResolvedValueOnce(changed);
    action('check').click();await flush();expect(root.textContent).toContain('save is unconfirmed');expect(root.textContent).not.toContain('different');
    vi.mocked(m.adapter.get).mockResolvedValueOnce({status:'pending',run:{...intent,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}});action('check').click();await flush();
    expect(root.textContent).toContain('save is unconfirmed');expect(root.textContent).toContain('Water Quality Data Intern');expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
  it('shows a late exact saved result after the same goal is reopened',async()=>{
    const m=setup();await flush();await review();const waiting=deferred<SearchResult>();vi.mocked(m.adapter.start).mockReturnValueOnce(waiting.promise);
    action('run').click();const intent=vi.mocked(m.adapter.start).mock.calls[0][0];vi.mocked(m.adapter.withdraw).mockResolvedValueOnce({status:'already_admitted'});
    expect(await instance.beforeLeave()).toBe(true);instance.unmount();vi.mocked(m.adapter.get).mockResolvedValueOnce({status:'pending',run:{...intent,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}});instance.mount(root,goal);await flush();
    expect(root.textContent).toContain('Search is in progress');waiting.resolve(saved(intent));await flush();expect(root.textContent).toContain('Water Quality Data Intern');expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
  it('keeps a late successful retirement usable after its first wait timed out',async()=>{
    vi.useFakeTimers();const m=setup();await flush();await review();const waiting=deferred<WithdrawResult>();vi.mocked(m.adapter.withdraw).mockReturnValueOnce(waiting.promise);
    const leave=instance.beforeLeave();await vi.advanceTimersByTimeAsync(11);expect(await leave).toBe(false);waiting.resolve({status:'withdrawn'});await flush();
    expect(root.textContent).toContain('previous review was cleared');expect(action('open')).toBeTruthy();expect(instance.beforeLeave()).toBe(true);
  });
  it('fences the retained preparation after a stale review and a known no-start',async()=>{
    const m=setup();await flush();await review();vi.mocked(m.adapter.start).mockResolvedValueOnce({status:'not_started'});
    action('run').click();await flush();expect(root.textContent).toContain('not started');
    vi.mocked(m.adapter.withdraw).mockResolvedValueOnce({status:'stale'}).mockResolvedValueOnce({status:'withdrawn'});
    action('open').click();await flush();expect(m.adapter.withdraw).toHaveBeenNthCalledWith(1,{reviewId:'review-token'});expect(root.textContent).toContain('could not be cleared');
    action('retry-retirement').click();await flush();expect(m.adapter.withdraw).toHaveBeenNthCalledWith(2,{goalId:goal.id,preparationId:ids[3]});
    action('open').click();action('prepare').click();await flush();expect(root.textContent).toContain('Review search');expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
  it('does not replace the active brief or its caret when initial discovery finishes',async()=>{
    const m=setup();await flush();instance.unmount();const waiting=deferred<SearchResult>();vi.mocked(m.adapter.get).mockReturnValueOnce(waiting.promise);instance.mount(root,goal);
    action('open').click();field('brief','Find internships near campus');const input=root.querySelector<HTMLTextAreaElement>('#search-brief')!;input.focus();input.setSelectionRange(5,5);
    waiting.resolve(saved({...reviewed(),runId:ids[2]}));await flush();expect(root.querySelector('#search-brief')).toBe(input);expect(document.activeElement).toBe(input);expect(input.selectionStart).toBe(5);expect(input.value).toBe('Find internships near campus');
  });
  it('does not turn a failed search into a zero-result claim',async()=>{
    const m=setup();await flush();await review();vi.mocked(m.adapter.start).mockImplementationOnce(async intent=>({status:'saved',run:{...intent,authorizedAt:stamp,phase:'outcome_saved',outcome:{kind:'failed',completedAt:stamp}}}));
    action('run').click();await flush();expect(root.textContent).toContain('Search failed');expect(root.textContent).not.toContain('0 opportunities');
  });
  it('keeps the reviewed location note read-only until preparation settles',async()=>{
    const m=setup();await flush();const waiting=deferred<PrepareResult>();vi.mocked(m.adapter.prepare).mockReturnValueOnce(waiting.promise);
    action('open').click();field('brief','Find internships near campus');action('prepare').click();
    expect(root.querySelector<HTMLTextAreaElement>('#search-brief')!.readOnly).toBe(true);
    field('brief','different location');waiting.resolve({status:'clarification',question:'Which city or region should I use for “near campus”, or should I leave location open?'});await flush();
    action('open-location').click();await flush();expect(root.textContent).toContain('Find internships near campus');expect(root.textContent).not.toContain('different location');
  });
  it('links a location validation error to its field and withholds unresolved extra criteria',async()=>{
    const m=setup();await flush();action('open').click();field('brief','remote work near campus');action('prepare').click();
    expect(m.adapter.prepare).not.toHaveBeenCalled();expect(root.textContent).toContain('cannot be used');
    field('brief','near campus');action('prepare').click();await flush();action('required').click();
    const input=root.querySelector<HTMLInputElement>('#search-location')!;expect(input.getAttribute('aria-invalid')).toBe('true');expect(input.getAttribute('aria-describedby')).toContain('search-location-error');expect(root.querySelector('#search-location-error')?.textContent).toContain('Enter a city');
  });
  it('automatically reads the exact pending run through completion without redispatch',async()=>{
    vi.useFakeTimers();const m=setup();await flush();await review();let intent!:SearchIntent;
    vi.mocked(m.adapter.start).mockImplementationOnce(async input=>{intent=input;return {status:'pending',run:{...input,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}};});
    vi.mocked(m.adapter.get).mockImplementation(async (_id,runId)=>runId ? saved(intent) : {status:'absent'});
    action('run').click();await flush();expect(root.textContent).toContain('Search is in progress');expect(root.textContent).not.toContain('Starting the search');
    await vi.advanceTimersByTimeAsync(500);await flush();expect(m.adapter.get).toHaveBeenLastCalledWith(goal.id,intent.runId,intent);expect(root.textContent).toContain('Water Quality Data Intern');expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
  it('does not poll unconfirmed evidence and ignores an older pending read after a saved result',async()=>{
    vi.useFakeTimers();const m=setup();await flush();await review();let intent!:SearchIntent;
    vi.mocked(m.adapter.start).mockImplementationOnce(async input=>{intent=input;return {status:'pending',run:{...input,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}};});
    const older=deferred<SearchResult>();vi.mocked(m.adapter.get).mockReturnValueOnce(older.promise).mockImplementationOnce(async()=>saved(intent));
    action('run').click();await flush();await vi.advanceTimersByTimeAsync(500);action('check').click();await flush();expect(root.textContent).toContain('Saved on this device');
    older.resolve({status:'pending',run:{...intent,authorizedAt:stamp,phase:'dispatch_claimed',connectorEnteredAt:stamp}});await flush();expect(root.textContent).toContain('Saved on this device');expect(root.textContent).not.toContain('Search is in progress');
    const calls=vi.mocked(m.adapter.get).mock.calls.length;await vi.advanceTimersByTimeAsync(1000);expect(m.adapter.get).toHaveBeenCalledTimes(calls);expect(m.adapter.start).toHaveBeenCalledTimes(1);
  });
});
