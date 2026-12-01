// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createGoalAdapter } from './local-goals';
import type { Goal, GoalAdapter, ReadResult, SaveResult } from './local-goals';
import type { ConfirmationResult, Fact, ReadResult as ProfileReadResult } from './local-profile-facts';

const id = '123e4567-e89b-42d3-a456-426614174000';
const goal: Goal = { id, title: 'Research work', aim: 'First\nSecond', createdAt: '2026-11-29T13:40:00.123456Z' };
const deferred = <T>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
};
const flush = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };
let root: HTMLElement;
let dispose: (() => void) | undefined;

function mocks() {
  const today = vi.fn<GoalAdapter['today']>().mockResolvedValue({ ok: true, value: null });
  const get = vi.fn<GoalAdapter['get']>().mockResolvedValue({ ok: true, value: goal });
  const create = vi.fn<GoalAdapter['create']>();
  return { today, get, create, adapter: { today, get, create } };
}
function byAction(action: string): HTMLButtonElement {
  const button = root.querySelector<HTMLButtonElement>(`[data-action="${action}"]`);
  if (!button) throw new Error(`Missing action ${action}`);
  return button;
}
function saveButton(): HTMLButtonElement {
  const button = root.querySelector<HTMLButtonElement>('[data-focus="save"]');
  if (!button) throw new Error('Missing save action');
  return button;
}
function setField(id: string, value: string) {
  const field = root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`#${id}`)!;
  field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
}
function mount(adapter: GoalAdapter) {
  const instance = mountApp(root, { adapter, makeId: () => id, entrance: false });
  dispose = instance.dispose;
}

beforeEach(() => { root = document.createElement('div'); document.body.append(root); });
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); });

describe('Today and goal editor', () => {
  it('offers Create while loading; blank validation keeps aim and focuses the linked error', async () => {
    const pending = deferred<ReadResult<null>>();
    const m = mocks(); m.today.mockReturnValue(pending.promise);
    mount(m.adapter);
    expect(root.textContent).toContain('Checking saved goals');
    byAction('create').click();
    expect(document.activeElement?.id).toBe('goal-title');
    setField('goal-aim', 'first\nsecond');
    saveButton().click();
    expect(m.create).not.toHaveBeenCalled();
    expect(document.activeElement?.id).toBe('goal-title');
    expect(root.querySelector('#goal-title')?.getAttribute('aria-invalid')).toBe('true');
    expect(root.querySelector('#goal-title')?.getAttribute('aria-describedby')).toContain('title-error');
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Enter a goal title.');
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).value).toBe('first\nsecond');
    pending.resolve({ ok: true, value: null });
    await flush();
    expect(root.querySelector('#goal-form')).not.toBeNull();
  });

  it('prevents parallel saves and shows confirmed multiline data only after the reply', async () => {
    const pending = deferred<SaveResult>();
    const m = mocks(); m.create.mockReturnValue(pending.promise);
    m.today.mockResolvedValueOnce({ ok: true, value: null }).mockResolvedValue({ ok: true, value: goal });
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', '  Research work  '); setField('goal-aim', ' First\nSecond ');
    saveButton().focus(); saveButton().click(); saveButton().click();
    expect(m.create).toHaveBeenCalledTimes(1);
    expect(m.create).toHaveBeenCalledWith({ id, title: 'Research work', aim: 'First\nSecond' });
    expect(root.textContent).toContain('Saving…');
    expect(root.textContent).not.toContain('Goal saved on this device');
    pending.resolve({ ok: true, value: goal }); await flush();
    expect(root.textContent).toContain('Goal saved on this device');
    expect(root.querySelector('[role="status"]')?.textContent).toBe('Goal saved on this device');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('open-saved');
    byAction('open-saved').click(); await flush();
    expect(m.get).toHaveBeenCalledWith(id);
    expect(root.textContent).toContain('First\nSecond');
    byAction('back-detail').click(); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('open-recent');
    expect(root.textContent).toContain('Research work');
  });

  it('retains a title-only draft and reuses its id after a definitive no-write and edits', async () => {
    const m = mocks();
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_not_written' }).mockResolvedValueOnce({ ok: true, value: { ...goal, title: 'New title', aim: null } });
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', ' Research work '); setField('goal-aim', '  ');
    saveButton().focus(); saveButton().click(); await flush();
    expect(root.textContent).toContain('Couldn’t save this goal. Your entries are still here.');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('save');
    expect((root.querySelector('#goal-title') as HTMLInputElement).value).toBe(' Research work ');
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).value).toBe('  ');
    setField('goal-title', ' New title '); saveButton().click(); await flush();
    expect(m.create.mock.calls[1][0]).toEqual({ id, title: 'New title', aim: null });
    expect(root.textContent).toContain('Goal saved on this device');
  });

  it('keeps uncertainty sticky, preserves raw values across Today, and replays the exact payload', async () => {
    const m = mocks();
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockResolvedValueOnce({ ok: false, code: 'save_not_written' }).mockResolvedValueOnce({ ok: true, value: goal });
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', ' Research work '); setField('goal-aim', ' First\nSecond ');
    saveButton().focus(); saveButton().click(); await flush();
    expect(root.textContent).toContain('can’t confirm');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('save');
    expect((root.querySelector('#goal-title') as HTMLInputElement).readOnly).toBe(true);
    byAction('back-editor').click(); await flush();
    expect(byAction('resume').textContent).toBe('Resume and check draft');
    expect(root.querySelector('[data-action="create"]')).toBeNull();
    byAction('resume').click();
    expect((root.querySelector('#goal-title') as HTMLInputElement).value).toBe(' Research work ');
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).value).toBe(' First\nSecond ');
    saveButton().click(); await flush();
    expect(root.textContent).toContain('can’t confirm');
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).readOnly).toBe(true);
    saveButton().click(); await flush();
    expect(m.create).toHaveBeenCalledTimes(3);
    expect(m.create.mock.calls.map(([arg]) => arg)).toEqual(Array(3).fill({ id, title: 'Research work', aim: 'First\nSecond' }));
    expect(root.textContent).toContain('Goal saved on this device');
  });

  it('retains a leading newline through failure, uncertainty, navigation and exact replay', async () => {
    const m = mocks();
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_not_written' }).mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockResolvedValueOnce({ ok: true, value: goal });
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', ' Research work '); setField('goal-aim', '\nFirst\nSecond ');
    saveButton().click(); await flush();
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).value).toBe('\nFirst\nSecond ');
    saveButton().click(); await flush();
    byAction('back-editor').click(); await flush(); byAction('resume').click();
    expect((root.querySelector('#goal-aim') as HTMLTextAreaElement).value).toBe('\nFirst\nSecond ');
    saveButton().click(); await flush();
    expect(m.create.mock.calls.map(([input]) => input)).toEqual(Array(3).fill({ id, title: 'Research work', aim: 'First\nSecond' }));
  });

  it.each(['save_not_written', 'save_outcome_unknown'] as const)('moves focus from an implicit title submit to retry on %s', async (code) => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    const title = root.querySelector<HTMLInputElement>('#goal-title')!; title.focus();
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
    pending.resolve({ ok: false, code }); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('save');
  });

  it('preserves deliberate focus movement after an implicit title submit', async () => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    root.querySelector<HTMLInputElement>('#goal-title')!.focus();
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
    byAction('back-editor').focus(); pending.resolve({ ok: false, code: 'save_outcome_unknown' }); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-editor');
  });

  it('does not reclaim title focus after a deliberate departure and return', async () => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    root.querySelector<HTMLInputElement>('#goal-title')!.focus();
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
    byAction('back-editor').focus(); root.querySelector<HTMLInputElement>('#goal-title')!.focus();
    pending.resolve({ ok: false, code: 'save_not_written' }); await flush();
    expect(document.activeElement?.id).toBe('goal-title');
  });

  it('does not replace a conflicting draft without explicit discard confirmation', async () => {
    const m = mocks(); m.create.mockResolvedValue({ ok: false, code: 'request_conflict' });
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().click(); await flush();
    expect(root.textContent).toContain('conflicts with a saved record');
    byAction('back-editor').click(); await flush();
    expect(root.querySelector('[data-action="create"]')).toBeNull();
    byAction('ask-discard').click();
    expect(root.textContent).toContain('not a saved goal');
    byAction('confirm-discard').click(); await flush();
    expect(byAction('create')).toBeTruthy();
  });

  it('keeps a conflicted uncertain draft reachable with a valid focus target', async () => {
    const m = mocks();
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockResolvedValueOnce({ ok: false, code: 'request_conflict' });
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().focus(); saveButton().click(); await flush(); saveButton().click(); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-editor');
    byAction('back-editor').click(); await flush(); byAction('resume').click();
    expect(root.textContent).toContain('conflicts with a saved record');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-editor');
    expect(root.querySelector('[data-focus="save"]')).toBeNull();
  });

  it('focuses Back when a focused save receives an id validation failure', async () => {
    const m = mocks(); m.create.mockResolvedValue({ ok: false, code: 'validation', field: 'id' });
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().focus(); saveButton().click(); await flush();
    expect(root.querySelector('[data-focus="save"]')).toBeNull();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-editor');
  });

  it('preserves deliberately moved focus when a conflicting save completes', async () => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().focus(); saveButton().click(); root.querySelector<HTMLInputElement>('#goal-title')!.focus();
    pending.resolve({ ok: false, code: 'request_conflict' }); await flush();
    expect(document.activeElement?.id).toBe('goal-title');
  });

  it('does not steal deliberate focus when an asynchronous failure returns', async () => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().focus(); saveButton().click(); byAction('back-editor').focus();
    pending.resolve({ ok: false, code: 'save_not_written' }); await flush();
    expect(root.textContent).toContain('Your entries are still here');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-editor');
  });

  it('reports unavailable reads without presenting an empty store, then retries', async () => {
    const m = mocks(); m.today.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' }).mockResolvedValueOnce({ ok: true, value: null });
    mount(m.adapter); await flush();
    expect(root.textContent).toContain('Can’t check saved goals');
    expect(root.textContent).not.toContain('No saved goals yet');
    byAction('retry-today').click(); await flush();
    expect(root.textContent).toContain('No saved goals yet');
  });

  it('keeps Today retry focus through loading and repeated failed reads', async () => {
    const pending = deferred<ReadResult<null>>(); const m = mocks();
    m.today.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' }).mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush();
    byAction('retry-today').focus(); byAction('retry-today').click();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('retry-today');
    pending.resolve({ ok: false, code: 'store_unavailable' }); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('retry-today');
  });

  it('does not steal focus if the user moves away during a Today retry', async () => {
    const pending = deferred<ReadResult<null>>(); const m = mocks();
    m.today.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' }).mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush(); byAction('retry-today').focus(); byAction('retry-today').click();
    byAction('create').focus(); pending.resolve({ ok: false, code: 'store_unavailable' }); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('create');
  });

  it('keeps authoritative newer recency when an older uncertain replay succeeds', async () => {
    const newer = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001', title: 'Newer goal', createdAt: '2026-11-30T13:40:00.123456Z' };
    const pending = deferred<SaveResult>(); const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: newer });
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work'); setField('goal-aim', 'First\nSecond');
    saveButton().click(); await flush(); saveButton().click(); byAction('back-editor').click(); await flush();
    byAction('open-recent').focus(); pending.resolve({ ok: true, value: goal }); await flush();
    const latest = root.querySelector('[data-action="open-recent"]')?.closest('article');
    expect(latest?.textContent).toContain('Most recent goal');
    expect(latest?.textContent).toContain('Newer goal');
    expect(byAction('open-confirmed').closest('article')?.textContent).toContain('Research work');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('open-recent');
  });

  it('does not discard an in-flight authoritative Today read when an older replay confirms', async () => {
    const newer = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001', title: 'Newer goal', createdAt: '2026-11-30T13:40:00.123456Z' };
    const pendingSave = deferred<SaveResult>(); const pendingRead = deferred<ReadResult<Goal>>(); const m = mocks();
    m.today.mockResolvedValueOnce({ ok: true, value: newer }).mockReturnValueOnce(pendingRead.promise).mockResolvedValue({ ok: true, value: newer });
    m.create.mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockReturnValueOnce(pendingSave.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work'); setField('goal-aim', 'First\nSecond');
    saveButton().click(); await flush(); saveButton().click(); byAction('back-editor').click();
    pendingSave.resolve({ ok: true, value: goal }); await flush();
    expect(m.today).toHaveBeenCalledTimes(2);
    pendingRead.resolve({ ok: true, value: newer }); await flush();
    expect(m.today).toHaveBeenCalledTimes(3);
    expect(byAction('open-recent').closest('article')?.textContent).toContain('Newer goal');
    expect(byAction('open-confirmed').closest('article')?.textContent).toContain('Research work');
  });

  it('exposes a retry when an identified goal cannot be opened', async () => {
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal });
    m.get.mockResolvedValueOnce({ ok: false, code: 'goal_not_found' }).mockResolvedValueOnce({ ok: true, value: goal });
    mount(m.adapter); await flush(); byAction('open-recent').click(); await flush();
    expect(root.textContent).toContain('could not be found');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('retry-detail');
    byAction('retry-detail').click(); await flush();
    expect(root.textContent).toContain('Research work');
  });

  it('uses separate ids for two deliberate creates with the same title', async () => {
    const nextId = '123e4567-e89b-42d3-a456-426614174001';
    const m = mocks(); m.create.mockImplementation(async (input) => ({ ok: true, value: { ...input, createdAt: goal.createdAt } }));
    const instance = mountApp(root, { adapter: m.adapter, makeId: vi.fn().mockReturnValueOnce(id).mockReturnValueOnce(nextId), entrance: false });
    dispose = instance.dispose;
    await flush(); byAction('create').click(); setField('goal-title', 'Research work'); saveButton().click(); await flush();
    byAction('back-editor').click(); await flush(); byAction('create').click(); setField('goal-title', 'Research work'); saveButton().click(); await flush();
    expect(m.create.mock.calls.map(([input]) => input.id)).toEqual([id, nextId]);
  });

  it('ignores a stale detail result after leaving and reopening the same id', async () => {
    const first = deferred<ReadResult<Goal>>(); const second = deferred<ReadResult<Goal>>();
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal }); m.get.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    mount(m.adapter); await flush(); byAction('open-recent').click(); byAction('back-detail').click(); await flush(); byAction('open-recent').click();
    first.resolve({ ok: true, value: { ...goal, title: 'Stale' } }); await flush();
    expect(root.textContent).toContain('Loading saved goal');
    expect(root.textContent).not.toContain('Stale');
    second.resolve({ ok: true, value: goal }); await flush();
    expect(root.textContent).toContain('Research work');
  });

  it('keeps a later detail route and deliberately moved focus when a save completes', async () => {
    const pending = deferred<SaveResult>();
    const previous = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001', title: 'Earlier goal' };
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: previous }); m.get.mockResolvedValue({ ok: true, value: previous }); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work'); setField('goal-aim', 'First\nSecond');
    saveButton().focus(); saveButton().click(); byAction('back-editor').click(); await flush(); byAction('open-recent').click(); await flush();
    byAction('back-detail').focus();
    pending.resolve({ ok: true, value: goal }); await flush();
    expect(root.textContent).toContain('Earlier goal');
    expect(document.activeElement?.getAttribute('data-focus')).toBe('back-detail');
  });

  it('moves the owned resume focus to the confirmed goal when a save finishes on Today', async () => {
    const pending = deferred<SaveResult>(); const m = mocks(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title', 'Research work'); setField('goal-aim', 'First\nSecond');
    saveButton().click(); byAction('back-editor').click(); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('resume');
    pending.resolve({ ok: true, value: goal }); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('open-confirmed');
    expect(root.textContent).toContain('Goal saved on this device');
  });

  it('makes a malformed successful native response an uncertain, replayable draft', async () => {
    const call = vi.fn(async (command: string) => command === 'get_today' ? { recentGoal: null } : { ...goal, id: 'invalid' });
    mount(createGoalAdapter(call)); await flush(); byAction('create').click(); setField('goal-title', 'Research work');
    saveButton().focus(); saveButton().click(); await flush();
    expect(root.textContent).toContain('can’t confirm');
    expect(root.textContent).not.toContain('Goal saved on this device');
    expect((root.querySelector('#goal-title') as HTMLInputElement).readOnly).toBe(true);
    expect(saveButton().textContent).toBe('Check and try again');
  });
});


describe('Career profile entry', () => {
  it('restarts an interrupted edit lookup after returning to Career profile and ignores the obsolete result', async () => {
    const m=mocks(); const id2='123e4567-e89b-42d3-a456-426614174001';
    const first:Fact={id,revision:id,kind:'project',contribution:'First fact',source:'First source',confirmedAt:'2026-11-29T13:40:00.123Z'};
    const second:Fact={id:id2,revision:id2,kind:'employment',contribution:'Second fact',source:'Second source',confirmedAt:'2026-11-29T13:40:00.123Z'};
    const old=deferred<ProfileReadResult<Fact | null>>();const current=deferred<ProfileReadResult<Fact | null>>();
    const get=vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise);
    const profile={list:vi.fn().mockResolvedValue({ok:true,value:[first,second]}),get,confirm:vi.fn(),check:vi.fn()};
    const app=mountApp(root,{adapter:m.adapter,profileAdapter:profile,entrance:false});dispose=app.dispose;await flush();
    byAction('open-profile').click();await flush();
    const edit=(key:string)=>root.querySelector<HTMLButtonElement>(`[data-profile-action="edit:${key}"]`)!;
    edit(id).focus();edit(id).click();expect(edit(id).getAttribute('aria-disabled')).toBe('true');expect(document.activeElement).toBe(edit(id));
    expect(edit(id2).getAttribute('aria-disabled')).toBe('true');edit(id2).click();expect(get).toHaveBeenCalledTimes(1);
    expect(root.querySelector('#profile-edit-busy')?.textContent).toContain('Other edits');
    root.querySelector<HTMLButtonElement>('[data-profile-action="back"]')!.click();await flush();byAction('open-profile').click();await flush();
    expect(root.querySelector('#profile-edit-busy')).toBeNull();expect(edit(id2).getAttribute('aria-disabled')).toBeNull();
    edit(id2).focus();edit(id2).click();expect(get).toHaveBeenCalledTimes(2);
    old.resolve({ok:true,value:first});await flush();expect(root.querySelector('#profile-form')).toBeNull();expect(edit(id2).getAttribute('aria-disabled')).toBe('true');
    current.resolve({ok:true,value:second});await flush();
    expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')?.value).toBe('Second fact');expect(document.activeElement?.id).toBe('profile-contribution');
  });
  it('keeps a pinned confirmation alive when navigating through Today', async () => {
    const m=mocks();const pending=deferred<ConfirmationResult>();let saved:Fact[]=[];
    const profile={list:vi.fn(async()=>({ok:true as const,value:saved})),get:vi.fn(),confirm:vi.fn().mockReturnValue(pending.promise),check:vi.fn()};
    const app=mountApp(root,{adapter:m.adapter,profileAdapter:profile,makeId:()=>id,entrance:false});dispose=app.dispose;await flush();
    byAction('open-profile').click();await flush();
    const act=(name:string)=>root.querySelector<HTMLButtonElement>(`[data-profile-action="${name}"]`)!;
    act('add').click();setField('profile-contribution','Pending fact');setField('profile-source','Evidence');
    root.querySelector<HTMLFormElement>('#profile-form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));act('confirm').click();
    const pinned=profile.confirm.mock.calls[0][0];act('back-list').click();await flush();act('back').click();await flush();byAction('open-profile').click();await flush();
    expect(root.textContent).toContain('Resume and check draft');act('resume').click();expect(root.textContent).toContain('Saving');expect(profile.confirm).toHaveBeenCalledTimes(1);
    const fact:Fact={id,revision:id,kind:'project',contribution:'Pending fact',source:'Evidence',confirmedAt:'2026-11-29T13:40:00.123Z'};saved=[fact];
    pending.resolve({outcome:'committed',receipt:{requestId:id,factId:id,baseRevision:null,resultRevision:id,confirmedAt:fact.confirmedAt},currentFact:fact});await flush();
    expect(profile.confirm).toHaveBeenCalledTimes(1);expect(profile.confirm.mock.calls[0][0]).toEqual(pinned);expect(root.textContent).toContain('Pending fact');
  });
  it('announces a profile save result through the same mounted shell live region', async () => {
    const m=mocks(); const profile={list:vi.fn().mockResolvedValue({ok:true,value:[]}),get:vi.fn(),confirm:vi.fn().mockResolvedValue({outcome:'failure',code:'save_outcome_unknown',settled:false}),check:vi.fn()};
    const app=mountApp(root,{adapter:m.adapter,profileAdapter:profile,entrance:false});dispose=app.dispose;await flush();
    const live=root.querySelector<HTMLElement>('[aria-live="polite"]')!;byAction('open-profile').click();await flush();
    root.querySelector<HTMLButtonElement>('[data-profile-action="add"]')!.click();setField('profile-contribution','Project work');setField('profile-source','Course notes');
    root.querySelector<HTMLFormElement>('#profile-form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));
    root.querySelector<HTMLButtonElement>('[data-profile-action="confirm"]')!.click();await flush();
    expect(root.querySelector('[aria-live="polite"]')).toBe(live);expect(live.textContent).toContain('can’t confirm');expect(root.querySelectorAll('[role="status"]').length).toBe(1);
  });
  it('is available while goals load and returns focus to Today even when profile storage is unavailable', async () => {
    const m=mocks(); const pending=deferred<ReadResult<null>>();m.today.mockReturnValue(pending.promise);
    const profile={list:vi.fn().mockResolvedValue({ok:false}),get:vi.fn(),confirm:vi.fn(),check:vi.fn()};
    const app=mountApp(root,{adapter:m.adapter,profileAdapter:profile,entrance:false});dispose=app.dispose;
    byAction('open-profile').click();await flush();
    expect(root.textContent).toContain('Career profile could not be refreshed');expect(root.textContent).not.toContain('No confirmed facts yet');
    root.querySelector<HTMLButtonElement>('[data-profile-action="back"]')!.click();await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('open-profile');expect(root.textContent).toContain('Checking saved goals');
    pending.resolve({ok:true,value:null});await flush();expect(byAction('create')).toBeTruthy();
  });
});
