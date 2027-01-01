// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createManualListings } from './local-manual-listings';
import { createBrowserInbox } from './browser-listings';
import { createVacancyAdapter } from './vacancy-reads';
import { mountApp } from './main';
import { createGoalAdapter, isGoalId } from './local-goals';
import type { Goal, GoalAdapter, ReadResult, SaveResult } from './local-goals';
import { createSearchAdapter, type SearchIntent } from './local-search';
import type { ConfirmationResult, Fact, ReadResult as ProfileReadResult } from './local-profile-facts';
import type { DirectionOutcome, WritingPreferenceAdapter } from './writing-preference-view-contract';
import { activateWritingControl, availableVisit, holdWritingOpen, initialDirection, visibleButton, writingPreferenceFixture } from './writing-preference-parent.test-fixture';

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
  const listSavedGoals = vi.fn<GoalAdapter['listSavedGoals']>().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } });
  return { today, get, create, listSavedGoals, adapter: { today, get, create, listSavedGoals } };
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

describe('Desktop header identity', () => {
  it('renders the decorative mark in a 32 by 32 CSS pixel square', () => {
    mount(mocks().adapter);
    const mark = root.querySelector<HTMLImageElement>('.app-header .brand img')!;
    expect(mark.getAttribute('alt')).toBe('');
    expect(mark.width).toBe(32);
    expect(mark.height).toBe(32);
  });

  it('exposes the visible product name as a paragraph beside the separate workspace navigation', () => {
    mount(mocks().adapter);
    const header = root.querySelector('header')!;
    const brand = header.querySelector('.brand')!;
    expect(brand.querySelectorAll('p')).toHaveLength(1);
    expect(brand.querySelector('p')?.textContent).toBe('Kareero');
    expect(brand.textContent).toBe('Kareero');
    expect(brand.querySelector('button, a, [tabindex]')).toBeNull();
    const navigation = header.querySelector('nav[aria-label="Workspace"]')!;
    expect(Array.from(navigation.querySelectorAll('button'), button => button.textContent)).toEqual(['Today', 'Settings']);
    expect(navigation.querySelector('[aria-current="page"]')).toBe(byAction('today'));
  });
});

describe('writing preferences from personal Settings', () => {
  function start(adapter?: WritingPreferenceAdapter) {
    const m = mocks();
    const profile = { list: vi.fn(async () => ({ ok: true as const, value: [] as Fact[] })), get: vi.fn(), confirm: vi.fn(), check: vi.fn() };
    // The explicit, typed capability is passed through a variable so this
    // regression can compile before the production parent accepts it.
    const options = { adapter: m.adapter, entrance: false, makeId: () => id, profileAdapter: profile, writingPreferences: adapter };
    dispose = mountApp(root, options).dispose;
    return { m, profile };
  }

  it('keeps ordinary Settings available without a writing capability', async () => {
    start(); await flush();
    const opener = activateWritingControl(root, 'Settings'); await flush();
    expect(visibleButton(root, 'Writing preferences')).toBeUndefined();
    expect(visibleButton(root, 'Career documents')).toBeDefined();
    activateWritingControl(root, 'Back'); await flush();
    expect(document.activeElement).toBe(opener);
    expect(root.querySelector('[data-action="create"]')).toBeTruthy();
  });

  it('opens the actual Settings child by keyboard, reads its source and restores Settings and its own return', async () => {
    const api = writingPreferenceFixture(); start(api.adapter); await flush();
    const nav = activateWritingControl(root, 'Settings'); await flush();
    activateWritingControl(root, 'Writing preferences'); await flush();
    const page = root.querySelector('section.writing-preferences')!;
    expect(page.querySelector('h1')?.textContent).toBe('Writing preferences');
    expect(page.textContent).toContain(initialDirection.text);
    expect(page.textContent).toContain('Example applicant');
    activateWritingControl(page as HTMLElement, 'View source'); await flush();
    expect(api.source).toHaveBeenCalledExactlyOnceWith('visit-1', initialDirection.id);
    expect(page.textContent).toContain(initialDirection.text);
    activateWritingControl(page as HTMLElement, 'Back to writing preferences');
    expect(document.activeElement?.textContent).toBe('View source');
    activateWritingControl(page as HTMLElement, 'Back to Settings'); await flush();
    expect(root.querySelector('section.writing-preferences')).toBeNull();
    expect(document.activeElement).toBe(visibleButton(root, 'Writing preferences'));
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    expect(api.open).toHaveBeenCalledTimes(1); expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
    activateWritingControl(root, 'Back'); await flush();
    expect(document.activeElement).toBe(nav);
  });

  it('asks before Today removes writing that was typed and not saved', async () => {
    const api = writingPreferenceFixture(); start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences'); await flush();
    activateWritingControl(root, 'Edit direction');
    const textarea = root.querySelector<HTMLTextAreaElement>('.writing-preferences textarea')!;
    textarea.value = 'Use a different opening.'; textarea.dispatchEvent(new Event('input', { bubbles: true }));
    activateWritingControl(root, 'Today'); await flush();
    expect(root.querySelector('.writing-preferences textarea')).toBe(textarea);
    expect(document.activeElement).toBe(visibleButton(root, 'Keep editing'));
    activateWritingControl(root, 'Keep editing'); await flush();
    expect(document.activeElement).toBe(textarea);
    expect(textarea.value).toBe('Use a different opening.');
    activateWritingControl(root, 'Today'); await flush();
    activateWritingControl(root, 'Discard unsaved wording'); await flush();
    expect(root.querySelector('section.writing-preferences')).toBeNull();
    expect(byAction('today').getAttribute('aria-current')).toBe('page');
    expect(api.commit).not.toHaveBeenCalled();
  });

  it('preserves external focus and reading position on a local Settings return', async () => {
    const api = writingPreferenceFixture(); start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences'); await flush();
    const back = visibleButton(root, 'Back to Settings')!;
    const outside = document.body.appendChild(document.createElement('button'));
    const page = document.scrollingElement ?? document.documentElement;
    const position = [page.scrollTop, page.scrollLeft] as const;
    try {
      outside.focus(); page.scrollTop = 241; page.scrollLeft = 13;
      back.click(); await flush();
      expect(root.querySelector('main h1')?.textContent).toBe('Settings');
      expect(visibleButton(root, 'Writing preferences')).toBeDefined();
      expect(document.activeElement).toBe(outside);
      expect([page.scrollTop, page.scrollLeft]).toEqual([241, 13]);
      expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    } finally { outside.remove(); [page.scrollTop, page.scrollLeft] = position; }
  });

  it('cancels an unanswered Settings open synchronously on local Back', async () => {
    const api = writingPreferenceFixture(), held = holdWritingOpen('before admission');
    api.open.mockImplementationOnce(held.open); start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences');
    const liveBeforeBack = held.signal()?.aborted;
    activateWritingControl(root, 'Back to Settings');
    expect(held.trace).toEqual(['open', 'retired']);
    expect(liveBeforeBack).toBe(false); expect(held.signal()?.aborted).toBe(true);
    expect(root.querySelector('section.writing-preferences')).toBeNull();
    expect(document.activeElement).toBe(visibleButton(root, 'Writing preferences'));
    expect(api.retire).not.toHaveBeenCalled(); expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
    // The adapter deliberately never delivers this opening reply.
  });

  it.each(['before admission', 'after admission'] as const)('cancels a Settings open %s before its protected result can be delivered', async phase => {
    const api = writingPreferenceFixture(), held = holdWritingOpen(phase);
    api.open.mockImplementationOnce(held.open); start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences'); await flush();
    const liveBeforeDeparture = held.signal()?.aborted;
    activateWritingControl(root, 'Today');
    const retiredBeforeReply = held.signal()?.aborted;
    await flush();
    const before = root.querySelector('main')?.textContent, focus = document.activeElement;
    held.release(); await flush();
    expect(root.querySelector('main')?.textContent).toBe(before); expect(document.activeElement).toBe(focus);
    expect(root.textContent).not.toContain(initialDirection.text);
    expect(held.trace).toEqual(phase === 'before admission' ? ['open', 'retired', 'skipped admission', 'withheld']
      : ['open', 'admitted', 'retired', 'cleanup', 'withheld']);
    expect(liveBeforeDeparture).toBe(false); expect(retiredBeforeReply).toBe(true);
    expect(api.open).toHaveBeenCalledTimes(1); expect(api.retire).not.toHaveBeenCalled();
    expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
  });

  it('retires a late Settings open without exposing the first applicant on a fresh same-name visit', async () => {
    const api = writingPreferenceFixture(); start(api.adapter); await flush();
    const old = deferred<Awaited<ReturnType<WritingPreferenceAdapter['open']>>>();
    const newer = { ...initialDirection, id: 'other-revision', text: 'Use plain wording.' };
    api.open.mockReturnValueOnce(old.promise).mockResolvedValueOnce(availableVisit('new-visit', newer));
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences');
    const oldSignal = api.open.mock.calls[0][0], liveBeforeBack = oldSignal?.aborted;
    activateWritingControl(root, 'Back to Settings'); await flush();
    const retiredBeforeReply = oldSignal?.aborted;
    activateWritingControl(root, 'Writing preferences'); await flush();
    const newSignal = api.open.mock.calls[1][0];
    const focus = document.activeElement, before = root.querySelector('section.writing-preferences')?.textContent;
    expect(before).toContain(newer.text);
    old.resolve(availableVisit('old-visit')); await flush();
    expect(root.querySelector('section.writing-preferences')?.textContent).toBe(before);
    expect(root.textContent).not.toContain(initialDirection.text);
    expect(document.activeElement).toBe(focus);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('old-visit');
    const newLiveAfterOld = newSignal?.aborted;
    dispose!(); dispose = undefined;
    expect(api.retire.mock.calls).toEqual([['old-visit'], ['new-visit']]);
    expect(oldSignal).toBeInstanceOf(AbortSignal); expect(newSignal).toBeInstanceOf(AbortSignal);
    expect(newSignal).not.toBe(oldSignal);
    expect([liveBeforeBack, retiredBeforeReply, newLiveAfterOld, newSignal?.aborted]).toEqual([false, true, false, true]);
  });

  it.each(['source', 'commit'] as const)('leaves Settings during a pending %s without accepting its late delivery', async effect => {
    const api = writingPreferenceFixture(); start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences'); await flush();
    let finish!: () => void;
    if (effect === 'source') {
      const late = deferred<Awaited<ReturnType<WritingPreferenceAdapter['source']>>>();
      api.source.mockReturnValueOnce(late.promise);
      activateWritingControl(root, 'View source');
      finish = () => late.resolve({ kind: 'available', visit: 'visit-1', revision: initialDirection });
    } else {
      const late = deferred<DirectionOutcome>(); api.commit.mockReturnValueOnce(late.promise);
      activateWritingControl(root, 'Edit direction');
      const textarea = root.querySelector<HTMLTextAreaElement>('.writing-preferences textarea')!;
      textarea.value = 'Use a different opening.'; textarea.dispatchEvent(new Event('input', { bubbles: true }));
      activateWritingControl(root, 'Review direction'); activateWritingControl(root, 'Save direction');
      const change = api.commit.mock.calls[0][1];
      const revision = { ...initialDirection, id: 'late-revision', text: change.text };
      finish = () => late.resolve({ kind: 'settled', visit: 'visit-1', receipt: { change, revision }, snapshot: { current: revision, previous: [initialDirection], pending: null } });
    }
    const signal = api.open.mock.calls[0][0];
    activateWritingControl(root, 'Today'); await flush();
    const focus = document.activeElement, before = root.querySelector('main')?.textContent;
    finish(); await flush();
    expect(root.querySelector('main')?.textContent).toBe(before);
    expect(document.activeElement).toBe(focus);
    expect(root.textContent).not.toContain(initialDirection.text);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    expect(api[effect]).toHaveBeenCalledTimes(1); expect(api.check).not.toHaveBeenCalled();
    expect(signal?.aborted).toBe(true);
  });

  it.each(['unavailable', 'failed'] as const)('uses the ordinary Career profile route for a %s writing open', async outcome => {
    const api = writingPreferenceFixture();
    if (outcome === 'unavailable') api.open.mockResolvedValueOnce({ kind: 'unavailable' });
    else api.open.mockRejectedValueOnce(new Error('Opening interrupted'));
    const { profile } = start(api.adapter); await flush();
    activateWritingControl(root, 'Settings'); activateWritingControl(root, 'Writing preferences'); await flush();
    expect(root.querySelector('section.writing-preferences')?.textContent).toMatch(/unavailable/i);
    activateWritingControl(root, 'Open Career profile'); await flush();
    expect(root.querySelector('main h1')?.textContent).toBe('Career profile');
    expect(profile.list).toHaveBeenCalledTimes(1); expect(profile.confirm).not.toHaveBeenCalled(); expect(api.commit).not.toHaveBeenCalled();
    activateWritingControl(root, 'Back to Today'); await flush();
    expect(document.activeElement).toBe(byAction('open-profile'));
    expect(root.querySelector('section.writing-preferences')).toBeNull();
    expect(api.open.mock.calls[0][0]?.aborted).toBe(true);
    expect(api.retire).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled(); expect(api.open).toHaveBeenCalledTimes(1);
  });
});

describe('Career documents navigation', () => {
  it('opens the local library and history, returns focus to Settings and reads again on remount', async () => {
    const call = vi.fn(async (command: string) => {
      if (command === 'list_career_documents') return { documents: [], nextBefore: null };
      if (command === 'list_history_drafts') return { drafts: [], nextBefore: null };
      if (command === 'abandon_career_document_selection') return;
      throw new Error('Unexpected native call');
    });
    dispose = mountApp(root, { adapter: mocks().adapter, careerDocumentsInvoke: call, entrance: false }).dispose;
    await flush();
    byAction('settings').click();
    const open = byAction('open-career-documents');
    open.focus();
    open.click();
    expect(document.activeElement?.textContent).toBe('Career documents');
    await flush();
    expect(root.textContent).toContain('Imported application history');
    expect(root.querySelector<HTMLButtonElement>('[data-document-focus="choose"]')?.disabled).toBe(false);
    root.querySelector<HTMLButtonElement>('[data-document-focus="back"]')!.click();
    expect(document.activeElement).toBe(byAction('open-career-documents'));
    await flush();
    byAction('open-career-documents').click();
    await flush();
    byAction('today').click();
    await flush();
    expect(root.textContent).not.toContain('Imported application history');
    expect(call.mock.calls.map(([command]) => command)).toEqual([
      'list_career_documents', 'list_history_drafts', 'abandon_career_document_selection',
      'list_career_documents', 'list_history_drafts', 'abandon_career_document_selection',
    ]);
  });

  it('keeps history review available while classification recovery is pending', async () => {
    const fileVersionId = '123e4567-e89b-42d3-a456-426614174030';
    const previewToken = '123e4567-e89b-42d3-a456-426614174031';
    const rowId = '1'.repeat(64);
    const contentDigest = 'a'.repeat(64);
    const mappingDigest = 'b'.repeat(64);
    const counts = { accepted: 1, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0,
      applications: 0, contacts: 0, unknownKind: 1, reviewKind: 0 };
    const draft = { operationId: id, fileVersionId, contentDigest, mappingDigest, ...counts,
      filename: 'synthetic-history.json', state: 'draft_only' };
    const row = { rowId, recordKind: 'unknown', outcome: 'reported', stagedState: 'review_required',
      sourceAuthority: 'synthetic', postingId: 'published-role' };
    const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      const input = args?.input as { action?: string } | undefined;
      if (command === 'list_career_documents') return { documents: [], nextBefore: null };
      if (command === 'list_history_drafts') return { drafts: [draft], nextBefore: null };
      if (command === 'manage_history_draft' && input?.action === 'status') return { version: 1, status: 'draft_only', draftId: id };
      if (command === 'manage_history_draft' && input?.action === 'review') {
        return { version: 1, status: 'review', draftId: id, fileVersionId, contentDigest, mappingDigest,
          previewToken, expiresAt: Math.floor(Date.now() / 1000) + 60, rows: [row] };
      }
      throw new Error('Unexpected native call');
    });
    const historyControl = (key: string) => root.querySelector<HTMLButtonElement>(`[data-history-draft-focus="${key}"]`)!;
    dispose = mountApp(root, { adapter: mocks().adapter, careerDocumentsInvoke: call, entrance: false }).dispose;
    await flush();
    byAction('settings').click();
    byAction('open-career-documents').click();
    await flush();
    historyControl(`open-${id}`).click();
    await flush();
    historyControl('review').click();
    await flush();
    expect(root.textContent).toContain('published-role');
    expect(historyControl('classify')).toBeNull();
    expect(call.mock.calls).toEqual([
      ['list_career_documents', { input: { before: null } }],
      ['list_history_drafts', { input: { before: null } }],
      ['manage_history_draft', { input: { version: 1, draftId: id, action: 'status' } }],
      ['manage_history_draft', { input: { version: 1, draftId: id, action: 'review' } }],
    ]);
  });
});

describe('Opening the goal editor with Enter', () => {
  function key(target: EventTarget, code: string, init: KeyboardEventInit = {}, type = 'keydown') {
    const event = new KeyboardEvent(type, { code, key: 'Enter', bubbles: true, cancelable: true, ...init });
    return target.dispatchEvent(event);
  }

  function open(action: 'create' | 'resume', code: string) {
    const button = byAction(action);
    button.focus();
    expect(key(button, code)).toBe(true);
    button.click();
  }

  for (const code of ['Enter', 'NumpadEnter']) {
    it.each(['create', 'resume', 'uncertain'] as const)('isolates a held ' + code + ' opening %s from submit and replay', async state => {
      const m = mocks();
      m.create.mockResolvedValueOnce({ ok: false, code: 'save_outcome_unknown' }).mockResolvedValueOnce({ ok: true, value: goal });
      mount(m.adapter); await flush();
      if (state !== 'create') {
        byAction('create').click();
        setField('goal-title', ' Research work ');
        setField('goal-aim', goal.aim!);
        if (state === 'uncertain') { saveButton().click(); await flush(); }
        byAction('back-editor').click(); await flush();
      }
      open(state === 'create' ? 'create' : 'resume', code);
      const target = document.activeElement!;
      expect(target).toBe(state === 'uncertain' ? saveButton() : root.querySelector('#goal-title'));
      const submits = vi.fn();
      root.addEventListener('submit', submits);
      // jsdom does not run the default Enter action. Model it only when the key was accepted.
      for (let i = 0; i < 6; i++) {
        if (key(target, code, { repeat: true })) saveButton().click();
      }
      await flush();
      expect(submits).not.toHaveBeenCalled();
      expect(m.create).toHaveBeenCalledTimes(state === 'uncertain' ? 1 : 0);
      expect(root.querySelector('#title-error')?.hasAttribute('hidden')).toBe(true);
      key(target, code, {}, 'keyup');
      expect(submits).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(target);
      if (key(target, code)) saveButton().click();
      await flush();
      expect(submits).toHaveBeenCalledTimes(1);
      if (state === 'create') expect(root.querySelector('#title-error')?.textContent).toBe('Enter a goal title.');
      else expect(m.create.mock.calls.map(([input]) => input)).toEqual(
        Array(state === 'uncertain' ? 2 : 1).fill({ id, title: goal.title, aim: goal.aim }));
    });

    it('follows the same held ' + code + ' across focus and preserves unrelated keys, composition and another press', async () => {
      const m = mocks();
      mount(m.adapter); await flush();
      open('create', code);
      const title = document.activeElement!;
      const other = code === 'Enter' ? 'NumpadEnter' : 'Enter';
      expect(key(title, other)).toBe(true);
      key(title, other, {}, 'keyup');
      key(title, 'ShiftLeft', { key: 'Shift' }, 'keyup');
      expect(key(title, code, { repeat: true, isComposing: true })).toBe(true);
      expect(key(title, 'Space', { key: ' ', repeat: true })).toBe(true);
      saveButton().focus();
      expect(key(saveButton(), code, { repeat: true })).toBe(false);
      const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
      aim.focus();
      expect(key(aim, code)).toBe(true);
      expect(key(aim, code, { repeat: true })).toBe(true);
      expect(m.create).not.toHaveBeenCalled();
    });
  }

  it.each(['release', 'blur', 'leave', 'dispose'] as const)('retires the physical opener after %s', async why => {
    const m = mocks();
    mount(m.adapter); await flush();
    open('create', 'Enter');
    expect(key(document.activeElement!, 'Enter', { repeat: true })).toBe(false);
    if (why === 'release') key(document, 'Enter', {}, 'keyup');
    if (why === 'blur') window.dispatchEvent(new Event('blur'));
    if (why === 'leave') {
      byAction('back-editor').click(); await flush(); byAction('resume').click();
    }
    if (why === 'dispose') {
      dispose!(); mount(m.adapter); await flush(); byAction('create').click();
    }
    expect(key(document.activeElement!, 'Enter', { repeat: true })).toBe(true);
  });

  it('leaves a pointer opening and a deliberate pointer submit alone', async () => {
    const m = mocks();
    mount(m.adapter); await flush();
    byAction('create').click();
    expect(key(document.activeElement!, 'Enter', { repeat: true })).toBe(true);
    saveButton().click();
    expect(root.querySelector('#title-error')?.textContent).toBe('Enter a goal title.');
    byAction('back-editor').click(); await flush();
    open('resume', 'Enter');
    setField('goal-title', goal.title);
    m.create.mockResolvedValueOnce({ ok: true, value: goal });
    saveButton().click(); await flush();
    expect(m.create).toHaveBeenCalledTimes(1);
  });
});

describe('Seeing a field explanation after submitting a goal', () => {
  function measure(field: 'title' | 'aim', size: 'group' | 'pair' | 'ring') {
    const control = root.querySelector<HTMLInputElement | HTMLTextAreaElement>('#goal-' + field)!;
    const context = control.closest<HTMLElement>('[data-focus-context]')!;
    const reason = root.querySelector<HTMLElement>('#' + field + '-error')!;
    const bottom = window.innerHeight;
    const bounds = (top: number, height: number) => new DOMRect(30, top, 400, height);
    vi.spyOn(control, 'getBoundingClientRect').mockReturnValue(bounds(bottom - 68, 80));
    vi.spyOn(context, 'getBoundingClientRect').mockImplementation(() =>
      size === 'group' ? bounds(bottom - 212, reason.hidden ? 224 : 315) : bounds(-150, bottom + 350));
    vi.spyOn(reason, 'getBoundingClientRect').mockImplementation(() =>
      reason.hidden ? new DOMRect() : bounds(bottom + 21, size === 'ring' ? bottom : 74));
    return { control, reason };
  }

  it.each(['group', 'pair', 'ring'] as const)('shows the largest fitting %s on a deliberate Enter in the title', async size => {
    const m = mocks();
    mount(m.adapter); await flush(); byAction('create').click();
    const { control, reason } = measure('title', size);
    const focus = vi.spyOn(control, 'focus');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
      await flush();
      expect(reason.hidden).toBe(false);
      expect(document.activeElement).toBe(control);
      expect(focus).not.toHaveBeenCalled();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(scroll).toHaveBeenCalledWith({ top: { group: 113, pair: 105, ring: 22 }[size], behavior: 'instant' });
      setField('goal-title', goal.title);
      expect(reason.hidden).toBe(true);
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(m.create).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); }
  });

  it('reveals the aim with its reason when moving from Save and the entire group is too tall', async () => {
    const m = mocks();
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', goal.title); setField('goal-aim', 'x'.repeat(2001));
    saveButton().focus(); await flush();
    const { control, reason } = measure('aim', 'pair');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      saveButton().click(); await flush();
      expect(document.activeElement).toBe(control);
      expect(reason.hidden).toBe(false);
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(scroll).toHaveBeenCalledWith({ top: 105, behavior: 'instant' });
    } finally { scroll.mockRestore(); }
  });

  it.each(['unchanged', 'caret', 'range', 'wheel', 'refocused', 'other', 'back'] as const)(
    'checks current ownership before revealing a delayed title refusal (%s)', async action => {
      const m = mocks(); const pending = deferred<SaveResult>();
      m.create.mockReturnValue(pending.promise);
      mount(m.adapter); await flush(); byAction('create').click();
      setField('goal-title', goal.title);
      const title = root.querySelector<HTMLInputElement>('#goal-title')!;
      title.setSelectionRange(4, 4);
      root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit(); await flush();
      if (action === 'caret') title.setSelectionRange(2, 2);
      if (action === 'range') title.setSelectionRange(2, 6, 'backward');
      if (action === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 72 }));
      if (action === 'back' || action === 'refocused') byAction('back-editor').focus();
      if (action === 'other') root.querySelector<HTMLTextAreaElement>('#goal-aim')!.focus();
      if (action === 'refocused') title.focus();
      await flush();
      const before = [title.selectionStart, title.selectionEnd, title.selectionDirection];
      const active = document.activeElement;
      const { reason } = measure('title', 'group');
      const focus = vi.spyOn(title, 'focus');
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        pending.resolve({ ok: false, code: 'validation', field: 'title' }); await flush();
        expect(reason.textContent).toBe('Check the goal title and try again.');
        expect(reason.hidden).toBe(false);
        expect(document.activeElement).toBe(action === 'back' ? byAction('back-editor') : active);
        expect([title.selectionStart, title.selectionEnd, title.selectionDirection]).toEqual(before);
        expect(focus).not.toHaveBeenCalled();
        if (action === 'unchanged') expect(scroll).toHaveBeenCalledWith({ top: 113, behavior: 'instant' });
        else expect(scroll).not.toHaveBeenCalled();
      } finally { scroll.mockRestore(); }
    },
  );
});

describe('Reading a long field during a pending goal save', () => {
  for (const origin of ['title', 'save']) {
    for (const field of ['title', 'aim'] as const) {
      it.each(['unchanged', 'title', 'aim'] as const)(
        'submitting from ' + origin + ' and refusing ' + field + ' respects the later position within %s',
        async changed => {
          const m = mocks(); const pending = deferred<SaveResult>();
          m.create.mockReturnValue(pending.promise);
          mount(m.adapter); await flush(); byAction('create').click();
          setField('goal-title', 'Research in the city '.repeat(8));
          setField('goal-aim', 'Review the next saved application.\n'.repeat(32));
          const title = root.querySelector<HTMLInputElement>('#goal-title')!;
          const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
          title.setSelectionRange(10, 10);
          if (origin === 'save') saveButton().focus();
          root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
          await flush();
          expect(aim.readOnly && title.readOnly).toBe(true);
          if (changed === 'title') { title.scrollLeft = 214; title.dispatchEvent(new Event('scroll')); }
          if (changed === 'aim') { aim.scrollTop = 198; aim.dispatchEvent(new Event('scroll')); }
          const target = field === 'title' ? title : aim;
          const view = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
          vi.spyOn(target, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, window.innerHeight + 20, 200, 80));
          try {
            pending.resolve({ ok: false, code: 'validation', field }); await flush();
            const key = changed === 'unchanged' ? field : origin;
            expect(document.activeElement).toBe(root.querySelector(`[data-focus="${key}"]`));
            expect(target.getAttribute('aria-invalid')).toBe('true');
            expect(title.scrollLeft).toBe(changed === 'title' ? 214 : 0);
            expect(aim.scrollTop).toBe(changed === 'aim' ? 198 : 0);
            expect(aim.readOnly || title.readOnly).toBe(false);
            expect(view.mock.calls.length).toBe(changed === 'unchanged' ? 1 : 0);
            expect(m.create).toHaveBeenCalledTimes(1);
          } finally { view.mockRestore(); }
        },
      );
    }
  }

  it('keeps the scrolled lines at the same height when a reason appears above them', async () => {
    const m = mocks(); const pending = deferred<SaveResult>();
    m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', goal.title); setField('goal-aim', 'Stock count\n'.repeat(100));
    const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
    const reason = root.querySelector<HTMLElement>('#title-error')!;
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit(); await flush();
    aim.scrollTop = 601;
    aim.dispatchEvent(new WheelEvent('wheel', { deltaY: 105 }));
    vi.spyOn(aim, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10, reason.hidden ? 160 : 246, 410, 144));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      pending.resolve({ ok: false, code: 'validation', field: 'title' }); await flush();
      expect(scroll).toHaveBeenCalledWith({ top: 86, behavior: 'instant' });
      expect(aim.scrollTop).toBe(601);
      expect(document.activeElement?.id).toBe('goal-title');
    } finally { scroll.mockRestore(); }
  });
});

describe('Goal field position when a browser reveals the caret after the reply', () => {
  it.each([
    'start', 'end', 'page-caret', 'other-page', 'wheel', 'touchstart', 'pointerdown', 'keydown', 'blur',
    'resize', 'selection', 'other-offset', 'new-focus', 'input', 'new-save', 'leave', 'dispose',
    'early-aim-scroll', 'late-aim-scroll', 'early-aim-selection', 'late-aim-selection',
  ])('settles just the old caret and yields to later activity (%s)', async action => {
    const m = mocks(); const pending = deferred<SaveResult>();
    m.create.mockReturnValueOnce(pending.promise).mockReturnValueOnce(deferred<SaveResult>().promise);
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', 'Field research '.repeat(11));
    setField('goal-aim', 'Review entries.\n'.repeat(46));
    const title = root.querySelector<HTMLInputElement>('#goal-title')!;
    const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
    const caret = action === 'end' ? title.value.length : 0;
    title.setSelectionRange(caret, caret);
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit(); await flush();
    const page = action === 'page-caret' || action === 'other-page';
    if (page) aim.scrollTop = 188;
    else title.scrollLeft = 184;
    const steps = new Map<number, FrameRequestCallback>();
    let serial = 0;
    function frame() {
      const queued = Array.from(steps.values()); steps.clear();
      queued.forEach(fn => fn(48));
    }
    const request = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(fn => {
      steps.set(++serial, fn); return serial;
    });
    const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(key => { steps.delete(key); });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    let pageY = 608;
    const y = vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => pageY);
    Object.defineProperties(title, { scrollWidth: { value: 940 }, clientWidth: { value: 220 } });
    title.style.paddingTop = '19.2px';
    title.style.borderTop = '2px solid';
    vi.spyOn(title, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, (page ? -163.28125 : 120) + 608 - pageY, 220, 90));
    vi.spyOn(aim, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, 226 + 608 - pageY, 220, 144));
    try {
      pending.resolve({ ok: false, code: 'validation', field: 'title' }); await flush();
      const readAim = () => {
        if (action.endsWith('-aim-scroll')) {
          aim.scrollTop = 619;
          aim.dispatchEvent(new Event('scroll'));
        }
        if (action.endsWith('-aim-selection')) {
          aim.setSelectionRange(4, 17, 'backward');
          aim.dispatchEvent(new Event('selectionchange'));
        }
      };
      if (action.startsWith('early-')) readAim();
      frame();
      if (action.startsWith('late-')) readAim();
      if (['wheel', 'touchstart', 'pointerdown', 'keydown', 'blur', 'resize'].includes(action)) {
        window.dispatchEvent(new Event(action));
      }
      if (action === 'selection') title.setSelectionRange(1, 4, 'backward');
      if (action === 'new-focus') aim.focus();
      if (action === 'input') setField('goal-title', goal.title);
      if (action === 'new-save') saveButton().click();
      if (action === 'leave') byAction('back-editor').click();
      if (action === 'dispose') { dispose!(); dispose = undefined; }
      if (page) pageY = action === 'page-caret' ? 467 : 816;
      else title.scrollLeft = action === 'end' ? 720 : action === 'other-offset' ? 110 : 0;
      frame(); await flush();
      if (action === 'start' || action === 'end') expect(title.scrollLeft).toBe(184);
      else if (!page) expect(title.scrollLeft).toBe(action === 'other-offset' ? 110 : 0);
      if (action.endsWith('-aim-scroll')) expect(aim.scrollTop).toBe(619);
      if (action.endsWith('-aim-selection')) expect([aim.selectionStart, aim.selectionEnd, aim.selectionDirection]).toEqual([4, 17, 'backward']);
      if (action === 'page-caret') expect(scroll).toHaveBeenCalledWith({ top: 608, behavior: 'instant' });
      else expect(scroll).not.toHaveBeenCalled();
      expect(steps.size).toBe(0);
    } finally { y.mockRestore(); scroll.mockRestore(); request.mockRestore(); cancel.mockRestore(); }
  });

  it('keeps the active aim in place when both partly visible fields have moved', async () => {
    const m = mocks(); const pending = deferred<SaveResult>();
    m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', goal.title); setField('goal-aim', 'Handover.\n'.repeat(44));
    const title = root.querySelector<HTMLInputElement>('#goal-title')!;
    const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
    const reason = root.querySelector<HTMLElement>('#title-error')!;
    saveButton().click(); await flush();
    aim.focus(); await flush();
    title.scrollLeft = 214; aim.scrollTop = 602;
    vi.spyOn(title, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -10, 500, 60));
    vi.spyOn(aim, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, reason.hidden ? 214 : 265, 500, 130));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      pending.resolve({ ok: false, code: 'validation', field: 'title' }); await flush();
      expect(document.activeElement).toBe(aim);
      expect(aim.scrollTop).toBe(602);
      expect(scroll).toHaveBeenCalledWith({ top: 51, behavior: 'instant' });
    } finally { scroll.mockRestore(); }
  });
});

describe('Today and goal editor', () => {
  it.each(['insertText', 'insertFromPaste', 'insertCompositionText'])(
    'retires the corrected title explanation on %s and preserves the same field and selection',
    async inputType => {
      const m = mocks();
      const makeId = vi.fn(() => id);
      dispose = mountApp(root, { adapter: m.adapter, makeId, entrance: false }).dispose;
      await flush();
      byAction('create').focus();
      byAction('create').click();
      const title = root.querySelector<HTMLInputElement>('#goal-title')!;
      const submit = saveButton();
      const live = root.querySelector<HTMLElement>('[role="status"]')!;
      const explanation = root.querySelector<HTMLElement>('#title-error')!;
      expect(document.activeElement).toBe(title);
      expect(title.getAttribute('aria-describedby')).toBe('title-hint');
      expect(explanation.hidden).toBe(true);
      expect(makeId).not.toHaveBeenCalled();
      expect(m.create).not.toHaveBeenCalled();
      submit.click();
      setField('goal-aim', 'Review lab openings');
      expect(live.textContent).toBe('Enter a goal title.');
      expect(title.getAttribute('aria-invalid')).toBe('true');
      title.value = '  Materials research in Winterthur  ';
      title.setSelectionRange(2, 20, 'backward');
      title.scrollLeft = 8;
      title.dispatchEvent(new InputEvent('input', { bubbles: true, inputType, isComposing: inputType === 'insertCompositionText' }));
      expect(title.getAttribute('aria-describedby')).toBe('title-hint');
      expect(title.hasAttribute('aria-invalid')).toBe(false);
      expect(explanation.hidden).toBe(true);
      expect(explanation.textContent).toBe('');
      expect(live.textContent).toBe('');
      expect(document.activeElement).toBe(title);
      expect(saveButton()).toBe(submit);
      expect([title.selectionStart, title.selectionEnd, title.selectionDirection, title.scrollLeft]).toEqual([2, 20, 'backward', 8]);
      byAction('back-editor').click(); await flush(); byAction('resume').click();
      const resumed = root.querySelector<HTMLInputElement>('#goal-title')!;
      expect(resumed.value).toBe(title.value);
      expect(resumed.hasAttribute('aria-invalid')).toBe(false);
      expect(resumed.getAttribute('aria-describedby')).toBe('title-hint');
      expect(makeId).not.toHaveBeenCalled();
      expect(m.create).not.toHaveBeenCalled();
      m.create.mockReturnValueOnce(deferred<SaveResult>().promise);
      root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
      expect(makeId).toHaveBeenCalledTimes(1);
      expect(m.create).toHaveBeenCalledExactlyOnceWith({ id, title: 'Materials research in Winterthur', aim: 'Review lab openings' });
    },
  );

  it('updates the flagged aim independently of an invalid title without announcing every edit', async () => {
    const m = mocks();
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', 'Research work');
    setField('goal-aim', 'a'.repeat(2001));
    saveButton().click();
    const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
    const title = root.querySelector<HTMLInputElement>('#goal-title')!;
    const live = root.querySelector('[role="status"]')!;
    const error = root.querySelector<HTMLElement>('#aim-error')!;
    expect(live.textContent).toBe('Use 2,000 characters or fewer for the aim.');
    setField('goal-title', '');
    expect(error.hidden).toBe(false);
    expect(aim.getAttribute('aria-invalid')).toBe('true');
    setField('goal-aim', 'a'.repeat(2010));
    expect(error.textContent).toBe('Use 2,000 characters or fewer for the aim.');
    setField('goal-aim', 'line one\0line two');
    expect(error.textContent).toBe('Remove null characters from the aim.');
    expect(aim.getAttribute('aria-describedby')).toBe('aim-hint aim-error');
    expect(title.hasAttribute('aria-invalid')).toBe(false);
    expect(live.textContent).toBe('');
    aim.value = 'x\n'.repeat(900);
    aim.scrollTop = 188;
    aim.setSelectionRange(384, 404, 'backward');
    aim.dispatchEvent(new Event('input', { bubbles: true }));
    expect(aim.hasAttribute('aria-invalid')).toBe(false);
    expect(error.hidden).toBe(true);
    expect(aim.getAttribute('aria-describedby')).toBe('aim-hint');
    expect(document.activeElement).toBe(aim);
    expect([aim.selectionStart, aim.selectionEnd, aim.selectionDirection, aim.scrollTop]).toEqual([384, 404, 'backward', 188]);
    expect(live.textContent).toBe('');
    saveButton().click();
    expect(live.textContent).toBe('Enter a goal title.');
    expect(document.activeElement).toBe(title);
    expect(m.create).not.toHaveBeenCalled();
  });

  it('retains a native field refusal on identical input and checks a new value locally', async () => {
    const m = mocks();
    m.create.mockResolvedValueOnce({ ok: false, code: 'validation', field: 'title' });
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', 'Research work');
    saveButton().click(); await flush();
    const error = root.querySelector<HTMLElement>('#title-error')!;
    setField('goal-aim', 'A new aim');
    setField('goal-title', 'Research work');
    expect(error.textContent).toBe('Check the goal title and try again.');
    setField('goal-title', '  ');
    expect(error.textContent).toBe('Enter a goal title.');
    setField('goal-title', 'z'.repeat(201));
    expect(error.textContent).toBe('Use 200 characters or fewer for the goal title.');
    setField('goal-title', 'New title');
    expect(error.hidden).toBe(true);
    expect(m.create).toHaveBeenCalledTimes(1);
    m.create.mockReturnValueOnce(deferred<SaveResult>().promise);
    saveButton().click();
    expect(m.create).toHaveBeenLastCalledWith({ id, title: 'New title', aim: 'A new aim' });
  });

  it('does not erase a later announcement when the title is corrected on resume', async () => {
    const m = mocks();
    mount(m.adapter); await flush(); byAction('create').click();
    saveButton().click();
    const live = root.querySelector('[role="status"]')!;
    const notice = 'Earlier goals are available.';
    live.textContent = notice;
    byAction('back-editor').click(); await flush(); byAction('resume').click();
    expect(live.textContent).toBe(notice);
    setField('goal-title', 'A corrected title');
    expect(root.querySelector('#goal-title')!.hasAttribute('aria-invalid')).toBe(false);
    expect(live.textContent).toBe(notice);
    expect(m.create).not.toHaveBeenCalled();
  });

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


describe('Earlier saved goals', () => {
  const earlierGoal = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001', aim: 'Use Python to analyze water-quality data' };

  it('opens the named same-title goal by exact ID and keeps the recent shortcut', async () => {
    const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: goal });
    m.get.mockImplementation(async (requested) => ({ ok: true, value: requested === goal.id ? goal : earlierGoal }));
    m.listSavedGoals.mockResolvedValue({ ok: true, value: { goals: [goal, earlierGoal], nextGoalId: null } });
    mount(m.adapter);
    await flush();
    expect(m.listSavedGoals).not.toHaveBeenCalled();
    const picker = byAction('toggle-earlier-goals');
    picker.focus();
    picker.click();
    await flush();
    expect(document.activeElement).toBe(byAction('toggle-earlier-goals'));
    const earlier = byAction('open-earlier-goal');
    expect(earlier.textContent).toBe('Open ' + goal.title);
    const contextId = earlier.getAttribute('aria-describedby')!;
    expect(document.getElementById(contextId)?.textContent).toContain('Saved goal 2');
    expect(root.querySelectorAll('[data-action="open-earlier-goal"]')).toHaveLength(1);
    earlier.focus();
    earlier.click();
    await flush();
    expect(m.get).toHaveBeenLastCalledWith(earlierGoal.id);
    expect(root.querySelector('.goal-aim')?.textContent).toBe(earlierGoal.aim);
    expect(document.activeElement?.textContent).toBe(earlierGoal.title);
    byAction('back-detail').click();
    await flush();
    expect(document.activeElement).toBe(byAction('open-earlier-goal'));
    expect(root.querySelector('.saved-goal')?.textContent).toContain('Most recent goal');
    byAction('open-recent').click();
    await flush();
    expect(m.get.mock.calls).toEqual([[earlierGoal.id], [goal.id]]);
    expect(root.querySelector('.goal-aim')?.textContent).toBe(goal.aim);
  });

  it('keeps the most recent shortcut available if the optional list fails', async () => {
    const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValue({ ok: false, code: 'store_unavailable' });
    mount(m.adapter);
    await flush();
    byAction('toggle-earlier-goals').click();
    await flush();
    expect(root.textContent).toContain('Can’t check earlier goals right now.');
    byAction('open-recent').click();
    await flush();
    expect(m.get).toHaveBeenCalledOnce();
    expect(m.get).toHaveBeenCalledWith(goal.id);
    expect(root.querySelector('.goal-aim')?.textContent).toBe(goal.aim);
  });

  it('ignores a late selector failure after opening another view', async () => {
    const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: goal });
    const page = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.listSavedGoals.mockReturnValue(page.promise);
    mount(m.adapter);
    await flush();
    byAction('toggle-earlier-goals').click();
    byAction('open-recent').click();
    await flush();
    page.resolve({ ok: false, code: 'store_unavailable' });
    await flush();
    expect(document.activeElement?.textContent).toBe(goal.title);
    expect(root.textContent).not.toContain('Can’t check earlier goals right now.');
    byAction('back-detail').click();
    expect(byAction('toggle-earlier-goals').getAttribute('aria-expanded')).toBe('false');
  });
});

describe('Seeing the earlier goals after opening them', () => {
  const earlierGoals = Array.from({ length: 20 }, (_, index) => ({
    ...goal, id: '123e4567-e89b-42d3-a456-4266141741' + String(index).padStart(2, '0'), title: 'Earlier work ' + index,
  }));
  const some = (count: number) => ({ ok: true as const, value: { goals: [goal, ...earlierGoals.slice(0, count)], nextGoalId: null } });
  const failed = { ok: false as const, code: 'store_unavailable' as const };
  const top = 700, rowHeight = 100, noteHeight = 24, feedbackHeight = 120;
  let page = 0;

  /** The button rests on the lower edge, and each answer starts under it. */
  function layout() {
    page = 0;
    vi.stubGlobal('scrollY', 0);
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const place = (y: number, height: number) => new DOMRect(30, y - page, 400, height);
      if (this.dataset.focus === 'toggle-earlier-goals') return place(top, 48);
      const rows = Array.from(root.querySelectorAll('[data-saved-row]'));
      const row = this.closest('[data-saved-row]');
      if (row) return place(top + 60 + rows.indexOf(row) * rowHeight, rowHeight);
      if (this.matches('.earlier-actions > .feedback, .earlier-actions > .feedback *')) return place(top + 60, feedbackHeight);
      if (this.matches('.earlier-actions > *')) return place(top + 60 + rows.length * rowHeight, noteHeight);
      return new DOMRect();
    });
    return vi.spyOn(window, 'scrollTo').mockImplementation(((to: ScrollToOptions) => {
      page = to.top!;
      vi.stubGlobal('scrollY', page);
    }) as typeof window.scrollTo);
  }
  const bottom = (height: number) => top + 60 + height + 10 - window.innerHeight;

  async function open(result: ReturnType<typeof some> | typeof failed, press = (toggle: HTMLElement) => { toggle.focus(); toggle.click(); }) {
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal });
    const pending = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.listSavedGoals.mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush();
    const scroll = layout();
    press(byAction('toggle-earlier-goals'));
    await flush();
    return { m, scroll, answer: async () => { pending.resolve(result); await flush(); } };
  }

  afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

  it.each([
    ['the empty answer', some(0), noteHeight],
    ['a short list', some(2), 2 * rowHeight],
    ['a failed read with its retry', failed, feedbackHeight],
  ] as const)('shows %s under the button', async (_, result, height) => {
    const { answer } = await open(result);
    // The waiting line is already in view.
    expect(page).toBe(bottom(noteHeight));
    await answer();
    expect(page).toBe(bottom(height));
    expect(document.activeElement).toBe(byAction('toggle-earlier-goals'));
    expect(document.activeElement?.textContent).toBe('Hide earlier goals');
  });

  it('shows as many whole goals as fit with the button', async () => {
    const { answer } = await open(some(20));
    await answer();
    const fitting = Math.floor((window.innerHeight - 20 - 60) / rowHeight);
    expect(fitting).toBeLessThan(20);
    expect(page).toBe(bottom(fitting * rowHeight));
    expect(page).toBeLessThanOrEqual(top - 10);
  });

  it('shows the answer after a pointer press which leaves the page focused', async () => {
    const { answer } = await open(some(0), toggle => toggle.click());
    expect(document.activeElement).toBe(document.body);
    await answer();
    expect(page).toBe(bottom(noteHeight));
  });

  it('returns to the button with the empty answer after a retry', async () => {
    const { m, answer } = await open(failed);
    await answer();
    m.listSavedGoals.mockResolvedValueOnce(some(0));
    page = 0; vi.stubGlobal('scrollY', 0);
    const retry = byAction('retry-earlier-goals'); retry.focus(); await flush();
    page = 0; vi.stubGlobal('scrollY', 0);
    retry.click(); await flush();
    expect(document.activeElement).toBe(byAction('toggle-earlier-goals'));
    expect(page).toBe(bottom(noteHeight));
  });

  it('leaves the page still when the answer is already in view', async () => {
    const { answer, scroll } = await open(some(2));
    page = 300; vi.stubGlobal('scrollY', 300);
    scroll.mockClear();
    await answer();
    expect(scroll).not.toHaveBeenCalled();
  });

  it.each(['scroll', 'focus', 'close'] as const)('leaves a later %s alone when the answer arrives', async action => {
    const { answer, scroll } = await open(some(20));
    if (action === 'scroll') window.dispatchEvent(new WheelEvent('wheel', { deltaY: -120 }));
    if (action === 'focus') byAction('browser-inbox').focus();
    if (action === 'close') byAction('toggle-earlier-goals').click();
    await flush();
    scroll.mockClear();
    await answer();
    expect(scroll).not.toHaveBeenCalled();
  });

  it('goes to the first added goal and not back to the button when more are shown', async () => {
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValueOnce({ ok: true, value: { goals: [goal, earlierGoals[0]!], nextGoalId: earlierGoals[0]!.id } })
      .mockResolvedValueOnce({ ok: true, value: { goals: [earlierGoals[1]!], nextGoalId: null } });
    mount(m.adapter); await flush(); byAction('toggle-earlier-goals').click(); await flush();
    layout();
    const more = byAction('load-earlier-goals'); more.focus(); more.click(); await flush();
    expect((document.activeElement as HTMLElement).dataset.goalId).toBe(earlierGoals[1]!.id);
    expect(page).toBe(bottom(2 * rowHeight));
  });
});

describe('Saved-goal search routing', () => {
  const searchGoal: Goal = { ...goal, title: 'Environmental data internship', aim: 'Use Python to analyze water-quality data' };
  const recentGoal: Goal = { ...searchGoal, id: '123e4567-e89b-42d3-a456-426614174001', aim: 'Explore spatial analysis' };
  const runId = '123e4567-e89b-42d3-a456-426614174002';
  const reviewId = '123e4567-e89b-42d3-a456-426614174003';
  const observedAt = '2026-12-01T09:00:00.000Z';
  const completedAt = '2026-12-01T09:01:00.000Z';
  const tool = 'local_listing_fixture_v1';
  const fixtureInput = { title: searchGoal.title, aim: searchGoal.aim };

  function nativeMatch(intent: SearchIntent) {
    return { status: 'saved', run: {
      ...intent, authorizedAt: observedAt, phase: 'outcome_saved', connectorEnteredAt: observedAt,
      outcome: { kind: 'match', completedAt, resultCount: 1, observation: {
        fixtureRef: 'Local listing fixture / Water Quality Data Intern', title: 'Water Quality Data Intern', observedAt,
        reasons: [
          { goal: searchGoal.title, source: 'This is an internship.' },
          { goal: searchGoal.aim!, source: 'Use Python to analyze water sampling records.' },
        ], location: null, pay: null,
      } },
    } };
  }

  function searchAction(name: string): HTMLButtonElement {
    const control = Array.from(root.querySelectorAll<HTMLButtonElement>('button[data-search-action]'))
      .find((button) => button.dataset.searchAction === name);
    if (!control) throw new Error('Missing search action ' + name);
    return control;
  }

  function configuredGoals() {
    const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: recentGoal });
    m.get.mockImplementation(async (requested) => ({ ok: true, value: requested === searchGoal.id ? searchGoal : recentGoal }));
    m.listSavedGoals.mockResolvedValue({ ok: true, value: { goals: [recentGoal, searchGoal], nextGoalId: null } });
    return m;
  }

  async function openEarlier() {
    byAction('toggle-earlier-goals').click();
    await flush();
    byAction('open-earlier-goal').click();
    await flush();
  }

  it('keeps late evidence off the same-title goal and restores only the originating run', async () => {
    const m = configuredGoals();
    const starting = deferred<unknown>();
    let committed: { status: string; run: Record<string, unknown> } | null = null;
    const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if(command==='return_to_goal_search')return {goalId:args?.goalId,checkpoint:null,attempts:[]};
      const input = args?.input as { goalId?: string; runId?: string } | undefined;
      if (command === 'get_goal_search') return input?.goalId === searchGoal.id && committed ? committed : { status: 'absent' };
      if (command === 'prepare_goal_search') return { status: 'review', reviewId, goalId: searchGoal.id, tool, fixtureInput };
      if (command === 'start_goal_search') return starting.promise;
      if (command === 'withdraw_goal_search_review') return { status: 'already_admitted' };
      throw new Error('Unexpected search command ' + command);
    });
    const searchAdapter = createSearchAdapter(call);
    const open = () => { dispose = mountApp(root, { adapter: m.adapter, searchAdapter, makeId: () => runId, entrance: false }).dispose; };
    open();
    await flush();
    await openEarlier();
    expect(call.mock.calls.map(([command]) => command)).toEqual(['get_goal_search','return_to_goal_search']);
    searchAction('open').click();
    searchAction('prepare').click();
    await vi.waitFor(() => expect(searchAction('run').disabled).toBe(false));
    const run = searchAction('run');
    run.focus();
    run.click();
    run.click();
    const starts = () => call.mock.calls.filter(([command]) => command === 'start_goal_search');
    const intent: SearchIntent = { reviewId, runId, goalId: searchGoal.id, tool, fixtureInput };
    expect(starts()).toEqual([['start_goal_search', { input: intent }]]);
    byAction('back-detail').click();
    await vi.waitFor(() => expect(byAction('open-recent')).toBeInstanceOf(HTMLButtonElement));
    byAction('open-recent').click();
    await flush();
    expect(root.querySelector('.goal-aim')?.textContent).toBe(recentGoal.aim);
    const focused = document.activeElement;
    const live = root.querySelector('[role="status"]');
    const announcement = live?.textContent;
    committed = nativeMatch(intent);
    starting.resolve(committed);
    await flush();
    expect(document.activeElement).toBe(focused);
    expect(live?.textContent).toBe(announcement);
    expect(root.textContent).not.toContain('Water Quality Data Intern');
    expect(root.textContent).not.toContain('Search is in progress');

    byAction('back-detail').click();
    await flush();
    const earlier = byAction('open-earlier-goal');
    earlier.focus();
    earlier.click();
    await vi.waitFor(() => expect(root.textContent).toContain('Water Quality Data Intern'));
    expect(root.querySelector('.goal-aim')?.textContent).toBe(searchGoal.aim);
    expect(call.mock.calls.filter(([name])=>name==='get_goal_search').at(-1)).toEqual(['get_goal_search', {input:{goalId:searchGoal.id,runId}}]);
    expect(root.querySelectorAll('.goal-search a[href^="#"]')).toHaveLength(2);
    expect(root.textContent).toContain('Location: Unknown');
    expect(root.textContent).toContain('Pay: Unknown');

    dispose?.();
    open();
    await flush();
    await openEarlier();
    await vi.waitFor(() => expect(root.textContent).toContain('Water Quality Data Intern'));
    expect(call.mock.calls.filter(([name])=>name==='get_goal_search').at(-1)).toEqual(['get_goal_search', {input:{goalId:searchGoal.id}}]);
    expect(starts()).toHaveLength(1);
  });

  it('retires the exact review before changing the route and blocks its old Run search', async () => {
    const m = configuredGoals();
    const withdrawal = deferred<unknown>();
    const call = vi.fn(async (command: string,args?:Record<string,unknown>) => {
      if(command==='return_to_goal_search')return {goalId:args?.goalId,checkpoint:null,attempts:[]};
      if (command === 'get_goal_search') return { status: 'absent' };
      if (command === 'prepare_goal_search') return { status: 'review', reviewId, goalId: searchGoal.id, tool, fixtureInput };
      if (command === 'withdraw_goal_search_review') return withdrawal.promise;
      throw new Error('Unexpected search command ' + command);
    });
    dispose = mountApp(root, { adapter: m.adapter, searchAdapter: createSearchAdapter(call), entrance: false }).dispose;
    await flush();
    await openEarlier();
    searchAction('open').click();
    searchAction('prepare').click();
    await vi.waitFor(() => expect(searchAction('run').disabled).toBe(false));
    const stale = searchAction('run');
    byAction('back-detail').click();
    expect(root.querySelector('h1')?.textContent).toBe(searchGoal.title);
    expect(searchAction('run').getAttribute('aria-disabled')).toBe('true');
    stale.click();
    searchAction('run').click();
    expect(call.mock.calls.map(([command]) => command)).not.toContain('start_goal_search');
    withdrawal.resolve({ status: 'withdrawn' });
    await vi.waitFor(() => expect(root.querySelector('h1')?.textContent).toBe('Today'));
    expect(call).toHaveBeenLastCalledWith('withdraw_goal_search_review', { input: { reviewId } });
  });

  it('shows a completed result after a pending start by reading the same run without another action', async () => {
    vi.useFakeTimers();
    try {
      const m = configuredGoals();
      const intent: SearchIntent = { reviewId, runId, goalId: searchGoal.id, tool, fixtureInput };
      const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
        if(command==='return_to_goal_search')return {goalId:args?.goalId,checkpoint:null,attempts:[]};
        const input = args?.input as { goalId?: string; runId?: string } | undefined;
        if (command === 'get_goal_search') return input?.runId === runId ? nativeMatch(intent) : { status: 'absent' };
        if (command === 'prepare_goal_search') return { status: 'review', reviewId, goalId: searchGoal.id, tool, fixtureInput };
        if (command === 'start_goal_search') {
          return { status: 'pending', run: { ...intent, authorizedAt: observedAt, phase: 'dispatch_claimed', connectorEnteredAt: observedAt } };
        }
        throw new Error('Unexpected search command ' + command);
      });
      dispose = mountApp(root, { adapter: m.adapter, searchAdapter: createSearchAdapter(call), makeId: () => runId, entrance: false }).dispose;
      await flush();
      await openEarlier();
      searchAction('open').click();
      searchAction('prepare').click();
      await flush();
      searchAction('run').click();
      await flush();
      expect(root.textContent).toContain('Search is in progress');
      expect(root.textContent).not.toContain('Starting the search…');
      await vi.advanceTimersByTimeAsync(2_000);
      expect(root.textContent).toContain('Water Quality Data Intern');
      expect(root.textContent).not.toContain('Search is in progress');
      expect(call.mock.calls.filter(([name])=>name==='get_goal_search').at(-1)).toEqual(['get_goal_search', {input:{goalId:searchGoal.id,runId}}]);
      expect(call.mock.calls.filter(([command]) => command === 'start_goal_search')).toHaveLength(1);
    } finally { vi.useRealTimers(); }
  });

  it('recovers Back after an uncertain retirement without waiting for or honoring the old preparation', async () => {
    const m = configuredGoals();
    const firstPreparation = deferred<unknown>();
    const preparationIds: string[] = [];
    const replacementReview = '123e4567-e89b-42d3-a456-426614174004';
    let retirements = 0;
    const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if(command==='return_to_goal_search')return {goalId:args?.goalId,checkpoint:null,attempts:[]};
      const input = args?.input as { goalId?: string; preparationId?: string; reviewId?: string } | undefined;
      if (command === 'get_goal_search') return { status: 'absent' };
      if (command === 'prepare_goal_search') {
        expect(input?.goalId).toBe(searchGoal.id);
        const preparationId = input?.preparationId;
        if (!isGoalId(preparationId)) throw new Error('Expected the canonical preparationId wire value');
        preparationIds.push(preparationId);
        if (preparationIds.length === 1) return firstPreparation.promise;
        return { status: 'review', reviewId: replacementReview, goalId: searchGoal.id, tool, fixtureInput };
      }
      if (command === 'withdraw_goal_search_review') {
        if (input?.reviewId === replacementReview) return { status: 'withdrawn' };
        expect(input).toEqual({ goalId: searchGoal.id, preparationId: preparationIds[0] });
        if (++retirements === 1) throw new Error('Unconfirmed retirement reply');
        return { status: 'withdrawn' };
      }
      throw new Error('Unexpected search command ' + command);
    });
    dispose = mountApp(root, { adapter: m.adapter, searchAdapter: createSearchAdapter(call), entrance: false }).dispose;
    await flush();
    await openEarlier();
    searchAction('open').click();
    searchAction('prepare').click();
    byAction('back-detail').click();
    await vi.waitFor(() => expect(searchAction('retry-retirement').textContent).toBe('Try clearing review'));
    expect(root.querySelector('h1')?.textContent).toBe(searchGoal.title);
    expect(root.querySelector('[data-search-action="run"]')).toBeNull();
    searchAction('retry-retirement').click();
    await vi.waitFor(() => expect(retirements).toBe(2));
    await flush();
    byAction('back-detail').click();
    await vi.waitFor(() => expect(root.querySelector('h1')?.textContent).toBe('Today'));
    byAction('open-earlier-goal').click();
    await flush();
    searchAction('open').click();
    searchAction('prepare').click();
    await vi.waitFor(() => expect(searchAction('run')).toBeInstanceOf(HTMLButtonElement));
    expect(preparationIds[1]).not.toBe(preparationIds[0]);
    firstPreparation.resolve({ status: 'review', reviewId, goalId: searchGoal.id, tool, fixtureInput });
    await flush();
    byAction('back-detail').click();
    await vi.waitFor(() => expect(root.querySelector('h1')?.textContent).toBe('Today'));
    expect(call).toHaveBeenLastCalledWith('withdraw_goal_search_review', { input: { reviewId: replacementReview } });
    expect(call.mock.calls.some(([command]) => command === 'start_goal_search')).toBe(false);
  });
});

describe('Career profile entry', () => {
  it('reaches the name and contact details and keeps typed words across Today', async () => {
    const read = vi.fn(async () => ({ state: 'none' as const }));
    dispose = mountApp(root, { adapter: mocks().adapter, contactDetailsAdapter: { read, save: vi.fn() }, entrance: false }).dispose;
    await flush();
    byAction('open-profile').click(); await flush();
    const open = () => root.querySelector<HTMLButtonElement>('[data-profile-action="contact-details"]')!;
    open().click(); await flush();
    const name = () => root.querySelector<HTMLInputElement>('#contact-name')!;
    name().value = 'Rowan'; name().dispatchEvent(new Event('input', { bubbles: true }));
    byAction('today').click(); await flush();
    expect(root.querySelector('h1')?.textContent).toBe('Today');
    byAction('open-profile').click(); await flush();
    expect(open().textContent).toBe('Resume contact details');
    open().click(); await flush();
    expect(name().value).toBe('Rowan');
    expect(read).toHaveBeenCalledOnce();
  });
  it('names the standalone Career profile return to Today and restores its home control', async () => {
    mount(mocks().adapter); await flush();
    byAction('open-profile').click(); await flush();
    const back = root.querySelector<HTMLButtonElement>('[data-profile-action="back"]')!;
    expect(back.textContent).toBe('Back to Today');
    back.click(); await flush();
    expect(root.querySelector('h1')?.textContent).toBe('Today');
    expect(document.activeElement).toBe(byAction('open-profile'));
  });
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

describe('The next action on Today', () => {
  const older = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' };
  function primary() {
    const actions = root.querySelectorAll('main .button-primary');
    expect(actions).toHaveLength(1);
    return actions[0];
  }
  const order = () => Array.from(root.querySelectorAll('main button'), el => el.getAttribute('data-action'));

  function handoffFixture() {
    const m = mocks();
    const older = { ...goal, id: '123e4567-e89b-42d3-a456-426614174030' };
    const first = {
      commitReceiptId: '123e4567-e89b-42d3-a456-426614174031', operationId: '123e4567-e89b-42d3-a456-426614174032',
      payloadSha256: 'a'.repeat(64), payload: { title: 'Research associate', employer: 'Linden Field Lab', observedAt: goal.createdAt,
        schemaVersion: 1 as const, excerpt: null, source: { kind: 'odoo-recruitment', origin: 'https://linden.example', originalUrl: 'https://linden.example/jobs/5', listingId: '5' } },
    };
    const second = { ...first, operationId: '123e4567-e89b-42d3-a456-426614174033', commitReceiptId: '123e4567-e89b-42d3-a456-426614174034',
      payloadSha256: 'b'.repeat(64), payload: { ...first.payload, title: 'Field technician' } };
    const pending = vi.fn<() => Promise<typeof first | null>>().mockResolvedValue(first);
    const assign = vi.fn(), forGoal = vi.fn(async () => []), externalSearch = vi.fn(), readAgentChoices = vi.fn(async () => ({ models: [], accounts: [] }));
    const start = () => { dispose = mountApp(root, { adapter: m.adapter, entrance: false, makeId: () => id,
      inboxAdapter: { pending, assign, forGoal }, searchAdapter: createSearchAdapter(externalSearch), readAgentChoices }).dispose; };
    const action = (name: string) => {
      const button = [...root.querySelectorAll<HTMLButtonElement>('main button')].find(node => node.textContent === name);
      if (!button) throw new Error('Expected action ' + name);
      return button;
    };
    const assertNoAmbient = () => {
      expect(pending).not.toHaveBeenCalled(); expect(assign).not.toHaveBeenCalled(); expect(forGoal).not.toHaveBeenCalled();
      expect(m.get).not.toHaveBeenCalled(); expect(m.create).not.toHaveBeenCalled();
      expect(externalSearch).not.toHaveBeenCalled(); expect(readAgentChoices).not.toHaveBeenCalled();
    };
    return { ...m, older, first, second, pending, assign, forGoal, externalSearch, readAgentChoices, start, action, assertNoAmbient };
  }
  const precedes = (first: Node, second: Node) => !!(first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING);
  function handoffContext() {
    const button = byAction('browser-inbox');
    expect(root.querySelectorAll('[data-action="browser-inbox"]')).toHaveLength(1);
    expect(button.textContent).toBe('Browser inbox');
    expect(button.getAttribute('aria-label') ?? button.textContent).toBe('Browser inbox');
    const explanation = document.getElementById(button.getAttribute('aria-describedby')!);
    if (!explanation) throw new Error('Missing Browser inbox explanation');
    expect.soft(explanation.textContent).toMatch(/check/i);
    expect.soft(explanation.textContent).toMatch(/this device/i);
    expect.soft(explanation.textContent).toMatch(/link.*goal/i);
    expect.soft(explanation.textContent).toMatch(/choose|decide|you can/i);
    expect.soft(explanation.textContent).not.toMatch(/listing has arrived|inbox is empty|no browser listing|application (?:sent|submitted)/i);
    expect(button.closest('[data-focus-context]')?.contains(explanation)).toBe(true);
    const section = button.closest('section')!;
    expect(section.querySelector('h2')?.textContent).toBe('Saved work');
    expect(section.querySelector('button')).toBe(button);
    expect(section.contains(byAction('listings'))).toBe(true);
    expect(section.contains(byAction('applications'))).toBe(true);
    return { button, explanation };
  }

  it.each(['first use', 'saved', 'held draft', 'uncertain draft'] as const)('places the handoff after the one current decision and before other goals for %s', async state => {
    const m = handoffFixture();
    if (state !== 'first use') m.today.mockResolvedValue({ ok: true, value: goal });
    if (state === 'uncertain draft') m.create.mockResolvedValue({ ok: false, code: 'save_outcome_unknown' });
    m.start(); await flush();
    if (state.endsWith('draft')) {
      byAction('create').click(); setField('goal-title', 'Field research');
      if (state === 'uncertain draft') { saveButton().click(); await flush(); }
      byAction('back-editor').click(); await flush();
    }
    const expected = state === 'first use' ? 'create' : state === 'saved' ? 'open-recent' : 'resume';
    expect(primary()).toBe(byAction(expected));
    if (state === 'uncertain draft') expect(primary().textContent).toBe('Resume and check draft');
    const { button } = handoffContext();
    expect.soft(precedes(primary(), button)).toBe(true);
    const history = root.querySelector('[data-action="toggle-earlier-goals"]');
    if (history) expect.soft(precedes(button, history)).toBe(true);
    const create = root.querySelector('[data-action="create"]');
    if (create && create !== primary()) expect.soft(precedes(button, create)).toBe(true);
    if (history) expect.soft(precedes(history, byAction('open-profile'))).toBe(true);
    expect(m.create).toHaveBeenCalledTimes(state === 'uncertain draft' ? 1 : 0);
    expect(m.pending).not.toHaveBeenCalled(); expect(m.assign).not.toHaveBeenCalled(); expect(m.forGoal).not.toHaveBeenCalled();
    expect(m.get).not.toHaveBeenCalled(); expect(m.externalSearch).not.toHaveBeenCalled(); expect(m.readAgentChoices).not.toHaveBeenCalled();
  });

  it.each(['success', 'failure and retry'] as const)('keeps the original handoff and copied explanation through a late goal read (%s)', async outcome => {
    const m = handoffFixture(); const read = deferred<ReadResult<Goal>>();
    m.today.mockReturnValueOnce(read.promise); m.start();
    const { button, explanation } = handoffContext(); button.focus();
    const text = explanation.firstChild!; const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 1, text, 7);
    const copied = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset, selection.toString()];
    m.assertNoAmbient();
    read.resolve(outcome === 'success' ? { ok: true, value: goal } : { ok: false, code: 'store_unavailable' }); await flush();
    expect(byAction('browser-inbox')).toBe(button); expect(document.activeElement).toBe(button);
    expect(document.getElementById(button.getAttribute('aria-describedby')!)).toBe(explanation);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset, selection.toString()]).toEqual(copied);
    m.assertNoAmbient(); expect(m.today).toHaveBeenCalledTimes(1);
    if (outcome === 'failure and retry') {
      const retry = byAction('retry-today'); expect.soft(precedes(retry, button)).toBe(true);
      expect(root.textContent).not.toContain('No saved goals yet');
      selection.removeAllRanges(); retry.focus(); m.today.mockResolvedValueOnce({ ok: true, value: goal }); retry.click(); await flush();
      expect(byAction('browser-inbox')).toBe(button); expect(document.getElementById(button.getAttribute('aria-describedby')!)).toBe(explanation);
      expect(m.today).toHaveBeenCalledTimes(2);
    } else selection.removeAllRanges();
    expect(primary()).toBe(byAction('open-recent')); m.assertNoAmbient();
  });

  it('keeps expanded goal history and its page retry after the handoff and restores the exact earlier goal', async () => {
    const m = handoffFixture(); const oldest = { ...goal, id: '123e4567-e89b-42d3-a456-426614174035' };
    m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValueOnce({ ok: true, value: { goals: [goal, m.older], nextGoalId: m.older.id } })
      .mockResolvedValueOnce({ ok: false, code: 'store_unavailable' })
      .mockResolvedValueOnce({ ok: true, value: { goals: [oldest], nextGoalId: null } });
    m.get.mockResolvedValue({ ok: true, value: m.older }); m.start(); await flush();
    const { button, explanation } = handoffContext();
    byAction('toggle-earlier-goals').click(); await flush();
    byAction('load-earlier-goals').click(); await flush();
    expect.soft(precedes(button, byAction('retry-earlier-goals'))).toBe(true);
    byAction('retry-earlier-goals').click(); await flush();
    const rows = [...root.querySelectorAll<HTMLButtonElement>('[data-action="open-earlier-goal"]')];
    expect(rows.map(row => row.dataset.goalId)).toEqual([m.older.id, oldest.id]);
    for (const row of rows) expect.soft(precedes(button, row)).toBe(true);
    expect(byAction('browser-inbox')).toBe(button); expect(document.getElementById(button.getAttribute('aria-describedby')!)).toBe(explanation);
    expect(m.listSavedGoals.mock.calls).toEqual([[undefined], [m.older.id], [m.older.id]]); m.assertNoAmbient();
    rows[0].focus(); rows[0].click(); await flush();
    expect(m.get).toHaveBeenCalledExactlyOnceWith(m.older.id);
    byAction('back-detail').click(); await flush();
    expect(document.activeElement).toBe(byAction('open-earlier-goal'));
    expect((document.activeElement as HTMLElement).dataset.goalId).toBe(m.older.id);
    expect(m.pending).not.toHaveBeenCalled(); expect(m.assign).not.toHaveBeenCalled();
  });

  it('checks a changed waiting listing only on deliberate entry and gives distinct empty and unavailable retry answers', async () => {
    const m = handoffFixture(); m.start(); await flush(); m.assertNoAmbient();
    const first = byAction('browser-inbox'); first.focus(); first.click(); await flush();
    expect(root.querySelector('main > h1')?.textContent).toContain('Browser inbox');
    expect(root.textContent).toContain(m.first.payload.title); expect(m.pending).toHaveBeenCalledTimes(1);
    m.action('Review later').click(); await flush();
    expect(document.activeElement).toBe(byAction('browser-inbox')); expect(m.pending).toHaveBeenCalledTimes(1);
    m.pending.mockResolvedValueOnce(m.second); byAction('browser-inbox').click(); await flush();
    expect(root.textContent).toContain(m.second.payload.title); expect(root.textContent).not.toContain(m.first.payload.title);
    m.action('Review later').click(); await flush(); expect(document.activeElement).toBe(byAction('browser-inbox'));
    m.pending.mockResolvedValueOnce(null).mockRejectedValueOnce(new Error('Fixture inbox unavailable')).mockResolvedValueOnce(m.first);
    byAction('browser-inbox').click(); await flush(); expect(root.textContent).toContain('No browser listing is waiting for review.');
    m.action('Check again').click(); await flush(); expect(root.textContent).toContain('Kareero could not read the inbox.');
    expect(root.textContent).not.toContain('No browser listing is waiting for review.');
    m.action('Check again').click(); await flush(); expect(root.textContent).toContain(m.first.payload.title);
    m.action('Review later').click(); await flush(); expect(document.activeElement).toBe(byAction('browser-inbox'));
    expect(m.pending).toHaveBeenCalledTimes(5); expect(m.assign).not.toHaveBeenCalled(); expect(m.forGoal).not.toHaveBeenCalled();
    expect(m.get).not.toHaveBeenCalled(); expect(m.listSavedGoals).not.toHaveBeenCalled(); expect(m.create).not.toHaveBeenCalled();
    expect(m.externalSearch).not.toHaveBeenCalled(); expect(m.readAgentChoices).not.toHaveBeenCalled();
  });

  it('keeps the first question and the unrequested browser handoff in place while checking for goals', async () => {
    const m = handoffFixture(); const read = deferred<ReadResult<null>>();
    m.today.mockReturnValueOnce(read.promise); m.start();
    const create = byAction('create');
    const question = root.querySelector('.goal-choices h2')!;
    const example = question.nextElementSibling!;
    const { button, explanation } = handoffContext();
    expect(question.textContent).toBe('What work would you like to find?');
    expect(example.textContent).toBe('A title is enough. Try “Materials research”.');
    expect(precedes(example, create)).toBe(true);
    expect(precedes(create, button)).toBe(true);
    expect(root.textContent).not.toContain('No saved goals yet');
    expect(root.textContent).toContain('Checking saved goals');
    m.assertNoAmbient();
    read.resolve({ ok: true, value: null }); await flush();
    expect(primary()).toBe(create);
    expect(root.querySelector('.goal-choices h2')).toBe(question);
    expect(root.querySelector('.goal-read-state')?.textContent).toContain('No saved goals yet.');
    expect(byAction('browser-inbox')).toBe(button);
    expect(document.getElementById(button.getAttribute('aria-describedby')!)).toBe(explanation);
    expect(explanation.textContent).toBe('Check for a listing sent to this device. You choose whether to link it to a goal.');
    m.assertNoAmbient();
  });

  it('explains a title-only start and keeps the header and optional destinations in place', async () => {
    const m = mocks(); mount(m.adapter);
    const header = root.querySelector('header')!;
    const artwork = root.querySelector('.entrance');
    await flush();
    expect(primary()).toBe(byAction('create'));
    expect(byAction('create').parentElement?.parentElement?.textContent).toContain('A title is enough');
    for (const name of ['open-profile', 'open-goal-draft', 'compare-directions', 'listings', 'browser-inbox', 'applications']) {
      expect(order().indexOf(name)).toBeGreaterThan(order().indexOf('create'));
    }
    byAction('create').click();
    const field = root.querySelector<HTMLInputElement>('#goal-title')!;
    expect(document.activeElement).toBe(field);
    expect(field.labels?.[0].textContent).toBe('Goal title');
    byAction('back-editor').click(); await flush();
    expect(root.querySelector('header')).toBe(header);
    expect(root.querySelector('.entrance')).toBe(artwork);
    expect(header.querySelector('img')?.getAttribute('width')).toBe('32');
    expect(header.querySelector('[aria-current]')).toBe(byAction('today'));
  });

  it('opens a saved goal before setup, marks its time and keeps a held draft first on return', async () => {
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal }); mount(m.adapter); await flush();
    expect(primary()).toBe(byAction('open-recent'));
    expect(order()[0]).toBe('open-recent');
    const row = primary().closest('article')!;
    expect(row.querySelector('time')?.dateTime).toBe(goal.createdAt);
    expect(row.textContent).toContain('UTC');
    expect(primary().getAttribute('aria-label')).toContain(goal.title);
    byAction('create').click();
    setField('goal-title', 'Materials research in Winterthur');
    byAction('back-editor').click(); await flush();
    expect(primary()).toBe(byAction('resume'));
    expect(order()[0]).toBe('resume');
    expect(primary().closest('article')?.textContent).toContain('Materials research in Winterthur');
    expect(order()).toContain('open-recent');
    expect(m.create).not.toHaveBeenCalled();
  });

  it('identifies an unconfirmed save and discloses replay without retrying on Resume', async () => {
    const m = mocks(); m.create.mockResolvedValue({ ok: false, code: 'save_outcome_unknown' });
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', ' Materials research '); saveButton().click(); await flush();
    byAction('back-editor').click(); await flush();
    expect(primary().textContent).toBe('Resume and check draft');
    expect(primary().closest('article')?.textContent).toContain('Materials research');
    expect(root.textContent).not.toContain('No saved goals yet');
    primary().closest('button')!.click();
    expect(document.activeElement).toBe(saveButton());
    expect(saveButton().closest('section')?.textContent).toContain('same request');
    expect(m.create).toHaveBeenCalledTimes(1);
  });

  it('keeps a saved title beside Open and avoids exposing a second active form', async () => {
    const m = mocks(); m.create.mockResolvedValue({ ok: true, value: { ...goal, aim: null } });
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', goal.title); saveButton().focus(); saveButton().click(); await flush();
    const next = byAction('open-saved');
    const receipt = next.closest('article')!;
    expect(receipt.textContent).toContain(goal.title);
    expect(receipt.textContent).toContain('Goal saved on this device');
    expect(document.activeElement).toBe(next);
    expect(root.querySelector('[type="submit"]')).toBeNull();
    expect(root.querySelector('input:not([readonly])')).toBeNull();
  });

  it('names lookalike rows by time and identity, retaining the page cursor after failure', async () => {
    const oldest = { ...goal, id: '123e4567-e89b-42d3-a456-426614174002' };
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValueOnce({ok:true, value:{goals:[goal, older], nextGoalId: older.id}})
      .mockResolvedValueOnce({ok:false, code:'store_unavailable'})
      .mockResolvedValueOnce({ok:true, value:{goals:[oldest], nextGoalId:null}});
    mount(m.adapter); await flush();
    byAction('toggle-earlier-goals').click(); await flush();
    byAction('load-earlier-goals').focus(); byAction('load-earlier-goals').click(); await flush();
    expect(byAction('open-earlier-goal').dataset.goalId).toBe(older.id);
    byAction('retry-earlier-goals').focus(); byAction('retry-earlier-goals').click(); await flush();
    expect(m.listSavedGoals.mock.calls).toEqual([[undefined], [older.id], [older.id]]);
    const rows = [...root.querySelectorAll<HTMLButtonElement>('[data-action="open-earlier-goal"]')];
    expect(rows).toHaveLength(2);
    expect(document.activeElement).toBe(rows[1]);
    const names = rows.map(row => row.getAttribute('aria-label'));
    expect(new Set(names).size).toBe(2);
    for (const name of names) expect(name).toContain('Open ' + goal.title);
    expect(m.get).not.toHaveBeenCalled();
  });

  it('preserves the exact focused shortcut while a late recent-goal read settles', async () => {
    const m = mocks(); const read = deferred<ReadResult<Goal>>();
    m.today.mockReturnValueOnce(read.promise); mount(m.adapter);
    const button = byAction('browser-inbox'); button.focus();
    read.resolve({ ok: true, value: goal }); await flush();
    expect(document.activeElement).toBe(button);
    expect(primary()).toBe(byAction('open-recent'));
    expect(m.get).not.toHaveBeenCalled();
  });
});

describe('choosing a destination for a browser listing from the desktop', () => {
  const other = { ...goal, id: '123e4567-e89b-42d3-a456-426614174030', title: 'Ocean monitoring' };
  function action(label: string) {
    const match = [...root.querySelectorAll('button')].find(button => button.textContent === label);
    if (!match) throw new Error('Expected ' + label);
    return match;
  }
  function key(type: 'keydown' | 'keyup', code: 'Enter' | 'NumpadEnter' | 'ShiftLeft', options: { repeat?: boolean; shiftKey?: boolean } = {}) {
    const active = document.activeElement!;
    const event = new KeyboardEvent(type, { bubbles: true, cancelable: true, code, key: code === 'ShiftLeft' ? 'Shift' : 'Enter', ...options });
    if (active.dispatchEvent(event) && type === 'keydown' && event.key === 'Enter' && active instanceof HTMLButtonElement) active.click();
    return event.defaultPrevented;
  }
  async function open(from: 'Today' | 'goal' | 'session', held?: 'Enter' | 'NumpadEnter') {
    const m = mocks();
    m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValue({ ok: true, value: { goals: [goal, other], nextGoalId: null } });
    const assign = vi.fn();
    const pending = vi.fn(async () => ({
      commitReceiptId: '123e4567-e89b-42d3-a456-426614174002', operationId: '123e4567-e89b-42d3-a456-426614174003',
      payloadSha256: 'a'.repeat(64), payload: {
        title: 'Research associate', employer: 'Linden Field Lab', observedAt: goal.createdAt,
        schemaVersion: 1 as const, excerpt: 'Document the results of research on reusable packaging.',
        source: { kind: 'odoo-recruitment', origin: 'https://linden.example', originalUrl: 'https://linden.example/jobs/research-5', listingId: '5' },
      },
    }));
    const mutate = vi.fn();
    dispose = mountApp(root, {
      adapter: m.adapter, entrance: false, makeId: () => id, readAgentChoices: async () => ({ models: [], accounts: [] }),
      inboxAdapter: { pending, assign, forGoal: async () => [] },
      agentAdapter: {
        read: async () => ({ ok: true, value: {
          goalId: id, revision: 1, plan: [], events: [], turns: [], applications: [], vacancies: [],
          context: { note: '', selectedVacancyId: null, selectedVacancy: null }, packet: null, assessment: null,
        } }),
        mutate, readManualListing: vi.fn(),
      },
    }).dispose;
    await flush();
    let opener: HTMLButtonElement;
    if (from === 'Today') opener = byAction('browser-inbox');
    else {
      byAction('open-recent').click(); await flush(); await flush();
      if (from === 'goal') opener = action('Review browser inbox');
      else {
        byAction('open-agent').click(); await flush();
        setField('agent-saved-terms', 'packaging');
        action('Choose a source').click();
        opener = action('Open Browser Inbox');
      }
    }
    opener.focus();
    const focusedWindow = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      if (held) expect(key('keydown', held)).toBe(false);
      else opener.click();
      await flush();
      expect(document.activeElement).toBe(root.querySelector('main > h1'));
    } finally { focusedWindow.mockRestore(); }
    m.listSavedGoals.mockClear(); m.get.mockClear();
    return { ...m, assign, pending, mutate };
  }

  it.each((['Today', 'goal', 'session'] as const).flatMap(from =>
    (['Enter', 'NumpadEnter'] as const).map(code => ({ from, code }))))(
    'blocks the held $code that opened Browser inbox from $from across both Shift edges', async ({ from, code }) => {
      const view = await open(from, code);
      const choose = action('Choose a goal');
      choose.focus();
      for (const edge of ['keydown', 'keyup'] as const) {
        expect(key(edge, 'ShiftLeft')).toBe(false);
        expect(key('keydown', code)).toBe(true);
        expect(document.activeElement).toBe(choose);
      }
      expect(view.listSavedGoals).not.toHaveBeenCalled();
      expect(view.get).not.toHaveBeenCalled();
      expect(view.pending).toHaveBeenCalledTimes(1);
      expect(root.querySelector('#browser-listing-goal')).toBeNull();
      expect(key('keyup', code)).toBe(false);
      expect(key('keydown', code)).toBe(false);
      await flush();
      expect(root.querySelector('#browser-listing-goal')).not.toBeNull();
      expect(view.assign).not.toHaveBeenCalled();
      expect(view.pending).toHaveBeenCalledTimes(1);
    },
  );

  it.each((['Review later', 'Back'] as const).flatMap(exit => (['Enter', 'NumpadEnter'] as const).flatMap(code =>
    (['repeat', 'Shift down', 'Shift up'] as const).map(edge => ({ exit, code, edge })))))
    ('holds one $code exit through $exit and $edge without reopening Today’s inbox', async ({ exit, code, edge }) => {
      const m = await open('Today');
      if (exit === 'Back') { action('Choose a goal').click(); await flush(); }
      const button = action(exit); button.focus();
      // Dispatch the same default activation a native button would receive if the key is not cancelled.
      expect(key('keydown', code)).toBe(false); await flush();
      const returned = byAction('browser-inbox');
      expect(document.activeElement).toBe(returned); expect(m.pending).toHaveBeenCalledTimes(1);
      if (edge !== 'repeat') {
        expect(key('keydown', 'ShiftLeft', { shiftKey: true })).toBe(false);
        if (edge === 'Shift up') expect(key('keyup', 'ShiftLeft')).toBe(false);
      }
      // A release from the other Enter key is not the release of this held gesture.
      expect(key('keyup', code === 'Enter' ? 'NumpadEnter' : 'Enter')).toBe(false);
      expect.soft(key('keydown', code, { repeat: edge === 'repeat', shiftKey: edge === 'Shift down' })).toBe(true);
      await flush();
      expect.soft(m.pending).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(returned);
      expect(root.querySelector('#browser-listing-goal')).toBeNull();
      expect(m.assign).not.toHaveBeenCalled(); expect(m.mutate).not.toHaveBeenCalled();
      expect(m.listSavedGoals).toHaveBeenCalledTimes(exit === 'Back' ? 1 : 0);
      if (edge === 'Shift down') expect(key('keyup', 'ShiftLeft')).toBe(false);
      expect(key('keyup', code)).toBe(false);
      expect(key('keydown', code)).toBe(false); await flush();
      expect(m.pending).toHaveBeenCalledTimes(2);
      expect(root.querySelector('main > h1')?.textContent).toContain('Browser inbox');
      expect(m.assign).not.toHaveBeenCalled(); expect(m.mutate).not.toHaveBeenCalled();
    },
  );

  it.each(['pointer', 'Space', 'cancelled Enter', 'composing Enter'] as const)('does not arm exit continuation from %s', async input => {
    const m = await open('Today'), exit = action('Review later'); exit.focus();
    if (input === 'pointer') exit.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    else if (input === 'Space') {
      expect(exit.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }))).toBe(true);
    } else if (input === 'cancelled Enter') {
      exit.addEventListener('keydown', event => event.preventDefault(), { once: true });
      expect(key('keydown', 'Enter')).toBe(true); expect(m.pending).toHaveBeenCalledTimes(1);
    } else {
      expect(exit.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', isComposing: true,
        bubbles: true, cancelable: true }))).toBe(true);
    }
    // The test drives the exit explicitly after the non-Return or cancelled event.
    exit.click(); await flush();
    expect(document.activeElement).toBe(byAction('browser-inbox'));
    expect(key('keydown', 'Enter', { repeat: true })).toBe(false); await flush();
    expect(m.pending).toHaveBeenCalledTimes(2); expect(m.assign).not.toHaveBeenCalled();
  });

  it.each(['other Return', 'modifier flag alone', 'pointer intent', 'focus departure', 'window blur', 'document hidden', 'navigation', 'disposal'] as const)
    ('releases or bypasses returned inbox ownership for %s', async input => {
      const m = await open('Today'), exit = action('Review later'); exit.focus();
      expect(key('keydown', 'Enter')).toBe(false); await flush();
      let returned = byAction('browser-inbox'); expect(document.activeElement).toBe(returned);
      if (input === 'pointer intent') returned.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      if (input === 'focus departure') { byAction('listings').focus(); returned.focus(); }
      if (input === 'window blur') window.dispatchEvent(new Event('blur'));
      if (input === 'document hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        try { document.dispatchEvent(new Event('visibilitychange')); } finally { hidden.mockRestore(); }
      }
      if (input === 'navigation') { byAction('settings').click(); byAction('today').click(); await flush(); returned = byAction('browser-inbox'); returned.focus(); }
      if (input === 'disposal') {
        dispose?.(); dispose = undefined;
        dispose = mountApp(root, { adapter: m.adapter, entrance: false, makeId: () => id,
          inboxAdapter: { pending: m.pending, assign: m.assign, forGoal: async () => [] } }).dispose;
        await flush(); returned = byAction('browser-inbox'); returned.focus();
      }
      expect(key('keydown', input === 'other Return' ? 'NumpadEnter' : 'Enter', {
        repeat: !['other Return', 'modifier flag alone'].includes(input), shiftKey: input === 'modifier flag alone',
      })).toBe(false);
      await flush(); expect(m.pending).toHaveBeenCalledTimes(2);
      expect(m.assign).not.toHaveBeenCalled(); expect(m.mutate).not.toHaveBeenCalled();
    });

  it('does not cancel the held key on an unrelated Today action', async () => {
    const m = await open('Today'), exit = action('Review later'); exit.focus();
    expect(key('keydown', 'Enter')).toBe(false); await flush();
    expect(document.activeElement).toBe(byAction('browser-inbox'));
    byAction('settings').focus();
    expect(key('keydown', 'Enter', { repeat: true })).toBe(false); await flush();
    expect(root.querySelector('main h1')?.textContent).toBe('Settings');
    expect(m.pending).toHaveBeenCalledTimes(1); expect(m.assign).not.toHaveBeenCalled();
  });

  it('does not cancel composition or Space on the restored inbox', async () => {
    const m = await open('Today'), exit = action('Review later'); exit.focus();
    expect(key('keydown', 'Enter')).toBe(false); await flush();
    const restored = byAction('browser-inbox'); expect(document.activeElement).toBe(restored);
    expect(restored.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true,
      isComposing: true, bubbles: true, cancelable: true }))).toBe(true);
    expect(restored.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }))).toBe(true);
    expect(m.pending).toHaveBeenCalledTimes(1);
    // Simulate the native Space activation at keyup.
    expect(restored.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true, cancelable: true }))).toBe(true);
    restored.click(); await flush(); expect(m.pending).toHaveBeenCalledTimes(2); expect(m.assign).not.toHaveBeenCalled();
  });

  it.each(['Today', 'goal', 'session'] as const)('keeps the destination and return scoped to %s', async from => {
    const m = await open(from);
    action('Choose a goal').click(); await flush();
    const choice = root.querySelector<HTMLSelectElement>('#browser-listing-goal')!;
    expect([...choice.options].map(row => row.value)).toEqual(from === 'session' ? ['', id] : ['', id, other.id]);
    expect(choice.value).toBe('');
    expect(action('Link to selected goal').disabled).toBe(true);
    expect(m.get.mock.calls).toEqual(from === 'session' ? [[id]] : []);
    expect(m.listSavedGoals).toHaveBeenCalledTimes(from === 'session' ? 0 : 1);
    action('Back').click(); await flush(); await flush();
    if (from === 'session') {
      expect(document.activeElement).toBe(action('Open Browser Inbox'));
      expect(root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('packaging');
    } else expect(document.activeElement).toBe(from === 'Today' ? byAction('browser-inbox') : action('Review browser inbox'));
    expect(m.assign).not.toHaveBeenCalled();
    expect(m.mutate).not.toHaveBeenCalled();
  });

  it.each(['unavailable', 'different goal'])('refuses to widen the Agent chooser after %s', async outcome => {
    const m = await open('session');
    m.get.mockResolvedValueOnce(outcome === 'unavailable'
      ? { ok: false, code: 'store_unavailable' } : { ok: true, value: other });
    action('Choose a goal').click(); await flush();
    expect(root.textContent).toContain('could not confirm the goal');
    expect(root.textContent).not.toContain(other.title);
    expect(root.querySelector('#browser-listing-goal')).toBeNull();
    expect(root.textContent).not.toContain('Link to selected goal');
    expect(action('Check goal again')).toBe(document.activeElement);
    expect(m.listSavedGoals).not.toHaveBeenCalled();
    expect(m.assign).not.toHaveBeenCalled();
    expect(m.mutate).not.toHaveBeenCalled();
  });
});

describe('Workspace reading position', () => {
  it('returns from a receipt to the saved goal when the current read confirms it', async () => {
    const m = mocks();
    m.today.mockResolvedValueOnce({ ok: true, value: null }).mockResolvedValue({ ok: true, value: goal });
    m.create.mockResolvedValue({ ok: true, value: goal });
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', goal.title);
    saveButton().focus(); saveButton().click(); await flush();
    byAction('back-editor').click(); await flush();
    expect(document.activeElement).toBe(byAction('open-recent'));
  });

  it('retains the earlier row position on Back and starts each deliberate entry at the top', async () => {
    const before = Object.getOwnPropertyDescriptor(document, 'scrollingElement');
    Object.defineProperty(document, 'scrollingElement', { value: document.documentElement, configurable: true });
    try {
      const m = mocks();
      m.today.mockResolvedValue({ ok: true, value: { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' } });
      m.listSavedGoals.mockResolvedValue({ ok: true, value: { goals: [goal], nextGoalId: null } });
      mount(m.adapter); await flush();
      byAction('toggle-earlier-goals').click(); await flush();
      document.documentElement.scrollTop = 85;
      byAction('open-earlier-goal').click(); await flush();
      expect(document.documentElement.scrollTop).toBe(0);
      document.documentElement.scrollTop = 940;
      byAction('back-detail').click(); await flush();
      expect(document.activeElement).toBe(byAction('open-earlier-goal'));
      expect(document.documentElement.scrollTop).toBe(85);
      byAction('create').click();
      expect(document.documentElement.scrollTop).toBe(0);
    } finally {
      document.documentElement.scrollTop = 0;
      if (before) Object.defineProperty(document, 'scrollingElement', before);
      else Reflect.deleteProperty(document, 'scrollingElement');
    }
  });

  it('clears the focused outline at the lower edge and cancels a reveal after a later focus', async () => {
    const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      const m = mocks(); mount(m.adapter); await flush();
      const settings = byAction('settings');
      const create = byAction('create');
      vi.spyOn(create, 'getBoundingClientRect').mockReturnValue(new DOMRect(40, window.innerHeight - 48, 100, 48));
      create.focus(); settings.focus(); await flush();
      expect(scrollTo).not.toHaveBeenCalled();
      create.focus(); await flush();
      expect(scrollTo).toHaveBeenCalledTimes(1);
      expect(scrollTo).toHaveBeenCalledWith({ top: 10, behavior: 'instant' });
    } finally { scrollTo.mockRestore(); }
  });
});

describe('Later input while saving and refreshing goals', () => {
  async function saveWhileReading() {
    const m = mocks();
    const save = deferred<SaveResult>(); m.create.mockReturnValue(save.promise);
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', goal.title); setField('goal-aim', goal.aim!);
    return { m, save };
  }

  it.each(['backward', 'forward'] as const)('keeps the same Aim field and %s range after a confirmed save', async direction => {
    const { save } = await saveWhileReading();
    saveButton().focus(); saveButton().click();
    const aim = root.querySelector<HTMLTextAreaElement>('#goal-aim')!;
    aim.focus(); aim.setSelectionRange(1, 9, direction);
    save.resolve({ ok: true, value: goal }); await flush();
    expect(document.activeElement).toBe(aim);
    expect(aim.readOnly).toBe(true);
    expect([aim.selectionStart, aim.selectionEnd, aim.selectionDirection]).toEqual([1, 9, direction]);
    expect(root.querySelector('[type="submit"]')).toBeNull();
    expect(byAction('open-saved').closest('article')?.textContent).toContain('Goal saved on this device');
  });

  it.each<SaveResult>([
    { ok: true, value: goal }, { ok: false, code: 'save_not_written' },
    { ok: false, code: 'save_outcome_unknown' }, { ok: false, code: 'validation', field: 'title' },
  ])('respects later selection in the originating title on $code', async result => {
    const { save } = await saveWhileReading();
    const field = root.querySelector<HTMLInputElement>('#goal-title')!;
    field.focus(); field.setSelectionRange(3, 3);
    root.querySelector<HTMLFormElement>('#goal-form')!.requestSubmit();
    field.setSelectionRange(2, 8, 'backward');
    save.resolve(result); await flush();
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    if (!result.ok && result.code === 'validation') expect(field.getAttribute('aria-invalid')).toBe('true');
  });

  it.each([true, false])('leaves Settings in place and the editor resumable after save success = %s', async ok => {
    const { save, m } = await saveWhileReading();
    saveButton().focus(); saveButton().click(); byAction('settings').focus(); byAction('settings').click();
    const destination = byAction('open-career-documents');
    destination.focus();
    save.resolve(ok ? { ok: true, value: goal } : { ok: false, code: 'save_not_written' }); await flush();
    expect(document.activeElement).toBe(destination);
    byAction('back-settings').click(); await flush();
    expect(root.querySelector('main h1')).not.toBeNull();
    if (ok) expect(document.activeElement).toBe(byAction('open-saved'));
    else expect(root.querySelector<HTMLInputElement>('#goal-title')?.value).toBe(goal.title);
    expect(m.create).toHaveBeenCalledOnce();
  });

  it('does not rebind focus to a different saved record after an asynchronous refresh', async () => {
    const earlier = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' };
    const { save, m } = await saveWhileReading();
    m.today.mockResolvedValueOnce({ ok: true, value: earlier }).mockResolvedValue({ ok: true, value: goal });
    saveButton().focus(); saveButton().click(); byAction('back-editor').click(); await flush();
    byAction('open-recent').focus();
    save.resolve({ ok: true, value: goal }); await flush();
    expect(document.activeElement).toBe(byAction('toggle-earlier-goals'));
    expect(m.get).not.toHaveBeenCalled();
  });

  it('announces a fresh retry and a successful empty read in place of the old failure', async () => {
    const m = mocks(); const next = deferred<ReadResult<Goal | null>>();
    m.today.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' }).mockReturnValueOnce(next.promise);
    mount(m.adapter); await flush();
    const status = root.querySelector('[role="status"]')!;
    expect(status.textContent).toContain('Can’t check');
    byAction('retry-today').focus(); byAction('retry-today').click();
    expect(status.textContent).toContain('Checking saved goals');
    next.resolve({ ok: true, value: null }); await flush();
    expect(status.textContent).toContain('No saved goals yet.');
  });

  it('keeps the reading position after a later scroll during an earlier-goal request', async () => {
    const m = mocks(); m.today.mockResolvedValue({ ok: true, value: goal });
    const earlier = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' };
    const oldest = { ...goal, id: '123e4567-e89b-42d3-a456-426614174002' };
    const pending = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.listSavedGoals.mockResolvedValueOnce({ok:true, value:{goals:[goal, earlier], nextGoalId:earlier.id}})
      .mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush(); byAction('toggle-earlier-goals').click(); await flush();
    byAction('load-earlier-goals').focus(); byAction('load-earlier-goals').click(); await flush();
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, 1150, 90, 48));
    try {
      window.dispatchEvent(new WheelEvent('wheel', { deltaY: -420 }));
      pending.resolve({ok:true, value:{goals:[oldest], nextGoalId:null}}); await flush();
      expect(scroll).not.toHaveBeenCalled();
      expect(root.querySelectorAll('[data-action="open-earlier-goal"]')).toHaveLength(2);
    } finally { bounds.mockRestore(); scroll.mockRestore(); }
  });
});

describe('Independent keyboard and reading choices', () => {
  const previous = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' };
  const oldest = { ...goal, id: '123e4567-e89b-42d3-a456-426614174002' };

  it.each([true, false])('keeps keyboard focus when a scrolled-away Save disappears (accepted = %s)', async accepted => {
    const m = mocks(); const pending = deferred<SaveResult>(); m.create.mockReturnValue(pending.promise);
    mount(m.adapter); await flush();
    byAction('create').click(); setField('goal-title', goal.title);
    saveButton().focus(); saveButton().click(); await flush();
    window.dispatchEvent(new WheelEvent('wheel', {deltaY: -183}));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      pending.resolve(accepted ? {ok:true,value:goal} : {ok:false,code:'request_conflict'}); await flush();
      expect(document.activeElement).toBe(byAction(accepted ? 'open-saved' : 'back-editor'));
      expect(scroll).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); }
  });

  it.each(['open-recent', 'open-earlier-goal'])('preserves the later selected date beside %s while appending a page', async action => {
    const m = mocks(); m.today.mockResolvedValue({ok:true,value:goal});
    const pending = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.listSavedGoals.mockResolvedValueOnce({ok:true,value:{goals:[goal,previous],nextGoalId:previous.id}})
      .mockReturnValueOnce(pending.promise);
    mount(m.adapter); await flush(); byAction('toggle-earlier-goals').click(); await flush();
    byAction('load-earlier-goals').focus(); byAction('load-earlier-goals').click();
    const time = byAction(action).parentNode!.querySelector('time')!.firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(time, 6, time, 1);
    const text = selection.toString();
    pending.resolve({ok:true,value:{goals:[oldest],nextGoalId:null}}); await flush();
    expect(root.querySelectorAll('[data-action="open-earlier-goal"]')).toHaveLength(2);
    expect(time.isConnected).toBe(true);
    expect(selection.toString()).toBe(text);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusOffset]).toEqual([time, 6, 1]);
    selection.removeAllRanges();
  });

  it('excludes the independently confirmed item from the earlier list when recency is unavailable', async () => {
    const m = mocks();
    m.today.mockResolvedValueOnce({ok:true,value:null}).mockResolvedValue({ok:false,code:'store_unavailable'});
    m.create.mockResolvedValue({ok:true,value:goal});
    m.listSavedGoals.mockResolvedValue({ok:true,value:{goals:[goal],nextGoalId:null}});
    mount(m.adapter); await flush(); byAction('create').click(); setField('goal-title',goal.title);
    saveButton().focus(); saveButton().click(); await flush();
    byAction('back-editor').click(); await flush(); byAction('toggle-earlier-goals').click(); await flush();
    expect(byAction('open-confirmed').dataset.goalId).toBe(goal.id);
    expect(root.querySelector('[data-action="open-earlier-goal"]')).toBeNull();
    expect(root.querySelector('[role="status"]')?.textContent).toBe('No earlier goals to open.');
  });

  it('retires loading feedback on leaving a pending page, even when its read later fails', async () => {
    const m = mocks(); m.today.mockResolvedValue({ok:true,value:goal});
    const pending = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.listSavedGoals.mockReturnValue(pending.promise);
    mount(m.adapter); await flush(); byAction('toggle-earlier-goals').click();
    const status = root.querySelector('[role="status"]')!;
    expect(status.textContent).toContain('Checking earlier goals');
    byAction('create').click(); pending.resolve({ok:false,code:'store_unavailable'}); await flush();
    expect(status.textContent).not.toContain('earlier goals');
    expect(document.activeElement?.id).toBe('goal-title');
  });
});

it('keeps visible workspace focus on resize but respects a later deliberate reading position', async () => {
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  try {
    const m = mocks(); mount(m.adapter); await flush();
    const target = byAction('create');
    const bounds = vi.spyOn(target, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, 150, 130, 48));
    target.focus(); await flush();
    bounds.mockReturnValue(new DOMRect(20, window.innerHeight + 40, 130, 48));
    window.dispatchEvent(new Event('resize')); await flush();
    expect(scroll).toHaveBeenCalledWith({ top: 98, behavior: 'instant' });
    scroll.mockClear();
    window.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }));
    window.dispatchEvent(new Event('scroll'));
    window.dispatchEvent(new Event('resize')); await flush();
    expect(scroll).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(target);
  } finally { scroll.mockRestore(); }
});

it('starts all three saved sources independently and keeps a later selection through another source settling', async () => {
  const { adapter, today, get } = mocks();
  const saved = { ...goal, aim: null };
  today.mockResolvedValue({ ok: true, value: saved });
  get.mockResolvedValue({ ok: true, value: saved });
  const manualRead = deferred<unknown>();
  const pantaRead = deferred<unknown>();
  const browser = vi.fn(async () => { throw new Error('Unavailable on this device'); });
  const manual = vi.fn(async () => manualRead.promise);
  const panta = vi.fn(async () => pantaRead.promise);
  dispose = mountApp(root, {
    adapter, entrance: false, inboxAdapter: createBrowserInbox(browser),
    manualListingsAdapter: createManualListings(manual), vacancyAdapter: createVacancyAdapter(panta),
  }).dispose;
  await flush();
  byAction('open-recent').click();
  await flush(); await flush();
  expect(root.querySelector('h1')?.textContent).toBe(goal.title);
  expect(root.textContent).not.toContain('No aim added');
  expect(root.textContent).toContain('Saved opportunities');
  expect(root.textContent).toContain('Search saved vacancies');
  expect(root.textContent).toContain('Local example');
  expect(browser.mock.calls).toEqual([['get_goal_browser_listings', { goalId: id }]]);
  expect(manual.mock.calls).toEqual([['list_goal_manual_listings', { goalId: id, afterListingId: null }]]);
  expect(panta.mock.calls).toEqual([['list_goal_vacancies', { input: { goalId: id } }]]);
  const toggles = Array.from(root.querySelectorAll<HTMLButtonElement>('.saved-group > button'));
  const group = (name: string) => toggles.find(node => node.textContent?.includes(name))!;
  const targetIds = toggles.map(toggle => toggle.getAttribute('aria-controls'));
  expect(toggles).toHaveLength(3);
  expect(new Set(targetIds).size).toBe(3);
  const controlled = (toggle: HTMLButtonElement) => {
    const id = toggle.getAttribute('aria-controls')!;
    const matches = [...document.querySelectorAll<HTMLElement>('[id]')].filter(node => node.id === id);
    expect(matches).toHaveLength(1);
    expect(matches[0]).toBe(toggle.closest('.saved-group')!.querySelector('.saved-rows'));
    return matches[0];
  };
  const exposed = (area: Element) => [...area.querySelectorAll<HTMLElement>(
    'button, a[href], input, select, textarea, [tabindex]',
  )].filter(node => node.tabIndex >= 0 && !node.closest('[hidden]') && !node.matches(':disabled'));
  const sources = root.querySelector('.saved-opportunities')!;
  for (const toggle of toggles) {
    expect(toggle).toBeInstanceOf(HTMLButtonElement);
    expect(toggle.type).toBe('button');
    expect(toggle.tabIndex).toBe(0);
    expect(toggle.querySelector('button, a, input, select, textarea, [tabindex]')).toBeNull();
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(controlled(toggle).hidden).toBe(true);
    const group = toggle.closest('.saved-group')!;
    const status = group.querySelector('[role="status"]')!;
    expect(status.getAttribute('aria-atomic')).toBe('true');
    expect(controlled(toggle).contains(status)).toBe(false);
  }
  expect(exposed(sources).filter(node => node.closest('.saved-group'))).toEqual(toggles);
  const received = group('From your browser');
  expect(received.getAttribute('aria-label')).toBe('From your browser, Linked listings unavailable');
  const pantaToggle = group('Panta search references');
  expect(pantaToggle.getAttribute('aria-label')).toBe('Panta search references, Checking saved references…');
  received.focus();
  received.click();
  expect(received.getAttribute('aria-expanded')).toBe('true');
  expect(controlled(received).hidden).toBe(false);
  expect(exposed(received.closest('.saved-group')!)).toEqual([
    received, controlled(received).querySelector('button[aria-label="Check again for linked browser listings"]'),
  ]);
  expect(document.activeElement).toBe(received);
  expect(pantaToggle.getAttribute('aria-expanded')).toBe('false');
  const entered = group('Entered manually');
  entered.click();
  manualRead.resolve({ listings: [{ listingId: id, goalId: id, title: 'Water research placement', employer: null,
    excerpt: null, enteredAt: goal.createdAt, url: 'https://example.org/local' }], nextAfterListingId: null });
  await flush(); await flush();
  expect(entered.textContent).toContain('1 linked');
  expect(entered.getAttribute('aria-label')).toBe('Entered manually, 1 linked');
  const manualRows = controlled(entered);
  const article = manualRows.querySelector('article')!;
  entered.focus();
  entered.click();
  expect(entered.getAttribute('aria-expanded')).toBe('false');
  expect(manualRows.hidden).toBe(true);
  expect(exposed(entered.closest('.saved-group')!)).toEqual([entered]);
  expect(manualRows.querySelector('article')).toBe(article);
  expect(document.activeElement).toBe(entered);
  entered.click();
  expect(controlled(entered)).toBe(manualRows);
  expect(manualRows.hidden).toBe(false);
  const title = article.querySelector('h3')!;
  const range = document.createRange();
  range.selectNodeContents(title);
  const selection = document.getSelection()!;
  byAction('open-agent').focus();
  selection.removeAllRanges();
  selection.addRange(range);
  pantaRead.resolve({ vacancies: [] });
  await flush(); await flush();
  expect(entered.getAttribute('aria-expanded')).toBe('true');
  expect(selection.toString()).toBe('Water research placement');
  expect(document.activeElement).toBe(byAction('open-agent'));
  const references = group('Panta search references');
  expect(references.getAttribute('aria-label')).toBe('Panta search references, None saved');
  expect(references.getAttribute('aria-expanded')).toBe('false');
  expect(controlled(references).hidden).toBe(true);
  references.focus();
  references.click();
  expect(references.getAttribute('aria-expanded')).toBe('true');
  expect(controlled(references).hidden).toBe(false);
  expect(received.getAttribute('aria-expanded')).toBe('true');
  expect(entered.getAttribute('aria-expanded')).toBe('true');
  expect(document.activeElement).toBe(references);
  expect(references.closest('.saved-group')!.textContent).toContain('For assessed vacancies, see Campaign shortlist.');
  expect(references.closest('.saved-group')!.querySelector('.saved-rows button')).toBeNull();
  expect(received.textContent).toMatch(/unavailable/i);
  expect(browser).toHaveBeenCalledTimes(1);
  expect(manual).toHaveBeenCalledTimes(1);
  expect(panta).toHaveBeenCalledTimes(1);
});

describe('Reading saved opportunity results from the keyboard', () => {
  async function unavailableSources(readGate?: Promise<void>) {
    const { adapter, today, get } = mocks();
    today.mockResolvedValue({ ok: true, value: goal });
    const unavailable = async () => { throw new Error('Unavailable on this device'); };
    const browser = vi.fn(unavailable);
    const manual = vi.fn<() => Promise<unknown>>(unavailable);
    const panta = vi.fn<() => Promise<unknown>>(unavailable);
    const mutate = vi.fn();
    const shortlist = vi.fn(unavailable);
    dispose = mountApp(root, {
      adapter, entrance: false, inboxAdapter: createBrowserInbox(browser),
      manualListingsAdapter: createManualListings(manual), vacancyAdapter: createVacancyAdapter(panta),
      readCampaignShortlist: shortlist,
      readAgentChoices: async () => ({ models: [], accounts: [] }),
      agentAdapter: {
        read: async () => {
          if (readGate) await readGate;
          return { ok: true, value: {
            goalId: id, revision: 1, plan: [], events: [], turns: [], applications: [], vacancies: [],
            context: { note: '', selectedVacancyId: null, selectedVacancy: null }, packet: null, assessment: null,
          } };
        },
        mutate, readManualListing: vi.fn(),
      },
    }).dispose;
    await flush(); byAction('open-recent').click(); await flush(); await flush();
    for (const toggle of root.querySelectorAll<HTMLButtonElement>('.saved-group > button')) toggle.click();
    return { browser, manual, panta, shortlist, get, mutate };
  }

  it('keeps continuation ahead of the aim and saved groups even if every source fails', async () => {
    await unavailableSources();
    const header = root.querySelector('.goal-heading')!;
    const actions = header.nextElementSibling!;
    expect(actions.getAttribute('role')).toBe('group');
    expect(actions.getAttribute('aria-label')).toBe('Continue this goal');
    const buttons = [...actions.querySelectorAll('button')];
    expect(buttons.map(b => b.textContent)).toEqual([
      'Open agent session', 'Search saved vacancies', 'Document review history',
    ]);
    expect(buttons[0].classList.contains('button-primary')).toBe(true);
    for (const button of buttons) {
      expect(root.querySelectorAll('button[data-action="' + button.dataset.action + '"]')).toHaveLength(1);
      expect(button.disabled).toBe(false);
    }
    const aim = actions.nextElementSibling!;
    expect(aim.textContent).toBe(goal.aim);
    expect(aim.nextElementSibling?.classList.contains('saved-opportunities')).toBe(true);
    expect(root.querySelectorAll('.saved-group')).toHaveLength(3);
    expect(root.querySelector('.listing-entry button')).not.toBeNull();
  });

  it('starts on the saved query and only submits a deliberate local search for this goal', async () => {
    const gate = deferred<void>();
    const { mutate } = await unavailableSources(gate.promise);
    const targets: EventTarget[] = [];
    root.addEventListener('focusin', event => targets.push(event.target!));
    byAction('open-saved-search').click();
    await flush();
    const terms = root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    expect(targets).toEqual([terms]);
    expect(document.activeElement).toBe(terms);
    expect(terms.value).toBe('');
    setField(terms.id, 'water quality');
    const press = (options: KeyboardEventInit) =>
      terms.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', ...options }));
    press({ code: 'Enter' });
    gate.resolve();
    await flush(); await flush();
    expect(document.activeElement).toBe(terms);
    expect(terms.value).toBe('water quality');
    press({ code: 'Enter', repeat: true });
    press({ code: 'NumpadEnter', repeat: true });
    press({ code: 'Enter', isComposing: true });
    expect(mutate).not.toHaveBeenCalled();
    mutate.mockResolvedValueOnce({ ok: false, code: 'unconfirmed' });
    press({ code: 'NumpadEnter' });
    await flush();
    expect(mutate).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ goalId: id, expectedRevision: 1 }),
      { command: 'update_goal_agent_session', action: { kind: 'search_saved_vacancies', terms: 'water quality' } },
    );
  });

  it.each(['Enter', 'NumpadEnter'])('does not turn a held %s on the goal into a search', async code => {
    const { mutate } = await unavailableSources();
    const open = byAction('open-saved-search');
    open.focus();
    const key = (type: 'keydown' | 'keyup', key = 'Enter') => document.activeElement!.dispatchEvent(
      new KeyboardEvent(type, { key, code: key === 'Enter' ? code : 'ShiftLeft', bubbles: true, cancelable: true }),
    );
    key('keydown');
    open.click(); await flush(); await flush();
    expect(document.activeElement?.id).toBe('agent-saved-terms');
    setField('agent-saved-terms', 'research');
    key('keydown', 'Shift');
    // WebKit can deliver a held Return without its repeat flag after a modifier changes.
    expect(key('keydown')).toBe(false);
    expect(mutate).not.toHaveBeenCalled();
    key('keyup');
    key('keyup', 'Shift');
    mutate.mockResolvedValueOnce({ ok: false, code: 'unconfirmed' });
    key('keydown');
    await flush();
    expect(mutate).toHaveBeenCalledTimes(1);
  });

  it('remembers the last departure and exact groups across document review and a retried search return', async () => {
    const { get, mutate } = await unavailableSources();
    const groups = () => [...root.querySelectorAll<HTMLButtonElement>('.saved-group > button')];
    const back = async () => {
      [...root.querySelectorAll('button')].find(button => button.textContent === 'Back to goal')!.click();
      await flush(); await flush();
    };
    const restoredClick = vi.fn();
    const watchClick = (event: Event) => {
      if ((event.target as Element).closest('.saved-group > button')) restoredClick();
    };
    root.addEventListener('click', watchClick, true);
    groups()[1].click();
    byAction('open-material-history').click(); await flush();
    await back();
    expect(document.activeElement).toBe(byAction('open-material-history'));
    expect(root.querySelector('h1')?.textContent).toBe(goal.title);
    expect(groups().map(group => group.getAttribute('aria-expanded') === 'true')).toEqual([true, false, true]);
    expect([...root.querySelectorAll<HTMLElement>('.saved-group > .saved-rows')].map(body => body.hidden))
      .toEqual([false, true, false]);
    expect(restoredClick).toHaveBeenCalledTimes(1);
    groups()[0].click();
    groups()[1].click();
    byAction('open-saved-search').click(); await flush(); await flush();
    get.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
    await back();
    expect(document.activeElement).toBe(byAction('retry-detail'));
    expect(root.querySelector('[data-action="open-saved-search"]')).toBeNull();
    byAction('retry-detail').click(); await flush(); await flush();
    expect(document.activeElement).toBe(byAction('open-saved-search'));
    expect(groups().map(group => group.getAttribute('aria-expanded') === 'true')).toEqual([false, true, true]);
    byAction('open-agent').click(); await flush(); await flush();
    expect(document.activeElement).toBe(root.querySelector('.agent-heading h1'));
    await back();
    expect(document.activeElement).toBe(byAction('open-agent'));
    expect(groups().map(group => group.getAttribute('aria-expanded') === 'true')).toEqual([false, true, true]);
    expect(root.querySelector('h1')?.textContent).toBe(goal.title);
    expect([...root.querySelectorAll<HTMLElement>('.saved-group > .saved-rows')].map(body => body.hidden))
      .toEqual([true, false, false]);
    expect(restoredClick).toHaveBeenCalledTimes(3);
    root.removeEventListener('click', watchClick, true);
    expect(mutate).not.toHaveBeenCalled();
  });

  it.each([true, false])('keeps expansion choices on a return from Agent with a failed goal read of %s', async retry => {
    const { get, browser, manual, panta, shortlist, mutate } = await unavailableSources();
    const groups = () => [...root.querySelectorAll<HTMLButtonElement>('.saved-group > button')];
    groups()[1].click();
    byAction('open-agent').click(); await flush(); await flush();
    setField('agent-saved-terms', 'water quality');
    if (retry) get.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
    const back = [...root.querySelectorAll('button')].find(button => button.textContent === 'Back to goal')!;
    back.click(); await flush(); await flush();
    if (retry) {
      expect(document.activeElement).toBe(byAction('retry-detail'));
      byAction('retry-detail').click(); await flush(); await flush();
    }
    expect(document.activeElement).toBe(byAction('open-agent'));
    expect(groups().map(group => group.getAttribute('aria-expanded') === 'true')).toEqual([true, false, true]);
    for (const read of [browser, manual, panta, shortlist]) expect(read).toHaveBeenCalledTimes(2);
    expect(mutate).not.toHaveBeenCalled();
  });

  for (const [source, selector] of [
    ['browser', '.browser-shelf'], ['manual', '.manual-shelf'],
    ['panta', '.panta-shelf'], ['shortlist', '.goal-shortlist'],
  ] as const) {
    it.each(['above', 'below'] as const)(`shows the ${source} recovery action arriving from %s without another read`, async edge => {
      const reads = await unavailableSources();
      const area = root.querySelector<HTMLElement>(selector + ' :is(.saved-group, .campaign-shortlist)')!;
      const retry = area.querySelector<HTMLButtonElement>(source === 'shortlist' ? 'button' : '.saved-rows button')!;
      const forward = edge === 'above';
      // Measured lower edge on a doubled-text desktop. A large group cannot fit as a unit.
      const bounds = (top: number, height: number) => new DOMRect(30, top, 400, height);
      vi.spyOn(retry, 'getBoundingClientRect').mockReturnValue(bounds(forward ? window.innerHeight - 95.734375 : 14, 96));
      vi.spyOn(area, 'getBoundingClientRect').mockReturnValue(
        forward ? bounds(-200, window.innerHeight + 260) : bounds(-130, 265));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        retry.focus(); await flush();
        expect(document.activeElement).toBe(retry);
        expect(scroll).toHaveBeenCalledTimes(1);
        expect(scroll).toHaveBeenCalledWith({ top: forward ? 11 : -140, behavior: 'instant' });
        expect(reads[source]).toHaveBeenCalledTimes(1);
      } finally { scroll.mockRestore(); }
    });
  }

  it('keeps the short failure text with the focused check when the whole source is too tall', async () => {
    await unavailableSources();
    const area = root.querySelector<HTMLElement>('.panta-shelf .saved-group')!;
    const detail = area.querySelector<HTMLElement>('.saved-rows')!;
    const retry = detail.querySelector('button')!;
    vi.spyOn(area, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, -840, 500, 1010));
    vi.spyOn(detail, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, -78, 500, 248));
    vi.spyOn(retry, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, 52, 400, 96));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      retry.focus(); await flush();
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -88, behavior: 'instant' });
    } finally { scroll.mockRestore(); }
  });

  it.each(['waiting', 'press', 'returned focus'] as const)(
    'uses the shortlist heading once without starting another reveal on resize after %s', async mode => {
      const { shortlist } = await unavailableSources();
      const hold = deferred<void>();
      shortlist.mockImplementationOnce(async () => { await hold.promise; throw new Error('Unavailable'); });
      const area = root.querySelector<HTMLElement>('.campaign-shortlist')!;
      const retry = area.querySelector('button')!;
      const heading = area.querySelector('h2')!;
      retry.focus(); await flush(); retry.click(); await flush();
      expect(document.activeElement).toBe(heading);
      if (mode === 'press') root.querySelector('h1')!.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
      if (mode === 'returned focus') { byAction('open-agent').focus(); heading.focus(); await flush(); }
      const bounds = vi.spyOn(heading, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, window.innerHeight - 15, 400, 50));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        hold.resolve(); await flush(); await flush();
        expect(area.textContent).toContain('could not open the saved shortlist');
        window.dispatchEvent(new Event('resize')); await flush();
        expect(document.activeElement).toBe(heading);
        expect(scroll).not.toHaveBeenCalled();
        expect(shortlist).toHaveBeenCalledTimes(2);
      } finally { bounds.mockRestore(); scroll.mockRestore(); }
    },
  );

  it.each(['press', 'returned focus', 'scroll round trip'] as const)(
    'leaves a passive keyboard destination after a later %s during a reference check', async change => {
      const { panta } = await unavailableSources();
      const pending = deferred<unknown>();
      panta.mockReturnValueOnce(pending.promise);
      const shelf = root.querySelector<HTMLElement>('.panta-shelf')!;
      const retry = shelf.querySelector<HTMLButtonElement>('.saved-rows button')!;
      retry.focus(); await flush(); retry.click();
      if (change === 'press') root.querySelector('h1')!.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
      if (change === 'returned focus') { byAction('open-agent').focus(); retry.focus(); await flush(); }
      if (change === 'scroll round trip') {
        vi.stubGlobal('scrollY', 90); window.dispatchEvent(new Event('scroll'));
        vi.stubGlobal('scrollY', 0); window.dispatchEvent(new Event('scroll'));
      }
      const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect')
        .mockReturnValue(new DOMRect(30, window.innerHeight + 110, 400, 96));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        pending.resolve({ vacancies: [] }); await flush(); await flush();
        expect(document.activeElement).toBe(shelf.querySelector('.saved-group > button'));
        window.dispatchEvent(new Event('resize')); await flush();
        expect(scroll).not.toHaveBeenCalled();
        expect(panta).toHaveBeenCalledTimes(2);
      } finally { bounds.mockRestore(); scroll.mockRestore(); vi.unstubAllGlobals(); }
    },
  );

  it.each([
    'clipped', 'still visible', 'already clipped', 'held press', 'mouse focus', 'pointer focus',
    'different pointer release', 'matching release', 'cancelled', 'window blur',
  ] as const)(
    'preserves a later control when a reply changes the height above it and the result is %s', async situation => {
      const { panta } = await unavailableSources();
      const pending = deferred<unknown>();
      panta.mockReturnValueOnce(pending.promise);
      const shelf = root.querySelector<HTMLElement>('.panta-shelf')!;
      const retry = shelf.querySelector<HTMLButtonElement>('.saved-rows button')!;
      const target = [...root.querySelectorAll('button')].find(button => button.textContent === 'Open Panta search')!;
      retry.focus(); await flush(); retry.click();
      if (situation === 'mouse focus') target.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
      if (['pointer focus', 'different pointer release', 'matching release', 'cancelled', 'window blur'].includes(situation)) {
        target.dispatchEvent(new PointerEvent('pointerdown', { pointerId: 7, button: 0, bubbles: true }));
        target.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
      }
      target.focus(); await flush();
      if (situation === 'window blur') window.dispatchEvent(new Event('blur'));
      if (situation === 'cancelled') window.dispatchEvent(new PointerEvent('pointercancel', { pointerId: 7 }));
      if (situation.endsWith('release')) {
        window.dispatchEvent(new PointerEvent('pointerup', { pointerId: situation === 'matching release' ? 7 : 9 }));
      }
      const top = situation === 'already clipped' ? 3 : 55;
      const shift = situation === 'still visible' ? 42 : window.innerHeight;
      vi.stubGlobal('scrollY', 80);
      const bounds = vi.spyOn(target, 'getBoundingClientRect').mockImplementation(() =>
        new DOMRect(30, top + (retry.isConnected ? 0 : shift), 300, 56));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        if (situation === 'held press') root.querySelector('h1')!.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
        pending.resolve({ vacancies: [] }); await flush(); await flush();
        expect(document.activeElement).toBe(target);
        if (['clipped', 'matching release', 'cancelled', 'window blur'].includes(situation)) {
          expect(scroll).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ top: 80 + shift }));
        } else expect(scroll).not.toHaveBeenCalled();
        expect(panta).toHaveBeenCalledTimes(2);
      } finally { scroll.mockRestore(); bounds.mockRestore(); vi.unstubAllGlobals(); }
    },
  );

  it.each([
    ['own summary', false], ['own summary', true], ['browser anchoring', false],
    ['browser anchoring', true], ['workspace correction', false], ['workspace correction', true],
  ] as const)('reveals a taller retry after %s unless the reader scrolled (%s)', async (mode, moved) => {
    const { manual, browser } = await unavailableSources();
    const other = deferred<void>();
    const sibling = root.querySelector<HTMLElement>('.browser-shelf .saved-group')!;
    if (mode !== 'own summary') {
      browser.mockImplementationOnce(async () => { await other.promise; throw new Error('Second browser read'); });
      sibling.querySelector<HTMLButtonElement>('.saved-rows button')!.click(); await flush();
      expect(sibling.dataset.state).toBe('checking');
    }
    const listing = { listingId: id, goalId: id, title: 'Field technician', employer: null, excerpt: null,
      enteredAt: goal.createdAt, url: 'https://example.org/field' };
    manual.mockResolvedValueOnce({ listings: [listing], nextAfterListingId: id });
    const group = root.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    const pagination = () => group.querySelector<HTMLButtonElement>('.saved-pagination button')!;
    pagination().click(); await flush(); await flush();
    const listingActions = group.querySelectorAll<HTMLButtonElement>('.saved-actions button');
    expect([...listingActions].map(action => action.textContent)).toEqual([
      'Assess for this goal', 'Prepare application packet',
    ]);
    const more = pagination();
    expect(more.textContent).toBe('Load more linked listings');
    more.focus(); await flush();
    const page = deferred<unknown>();
    manual.mockReturnValueOnce(page.promise);
    vi.stubGlobal('innerHeight', 480);
    const rootScroll = Object.getOwnPropertyDescriptor(document, 'scrollingElement');
    Object.defineProperty(document, 'scrollingElement', { value: document.documentElement, configurable: true });
    const setScroll = (top: number) => {
      vi.stubGlobal('scrollY', top);
      document.documentElement.scrollTop = top;
    };
    setScroll(1564);
    const shift = mode === 'workspace correction' ? 352 : 45;
    const anchored = 1564 + shift;
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this === more) {
        const taller = mode === 'own summary' ? group.dataset.state === 'checking' : sibling.dataset.state !== 'checking';
        if (taller && mode !== 'workspace correction') setScroll(anchored);
        return new DOMRect(20, 373 + (taller ? anchored : 1564) - window.scrollY, 400, 96);
      }
      if (group.contains(this) && this.tagName === 'BUTTON') return new DOMRect(20, 373 + anchored - window.scrollY, 400, 140);
      return new DOMRect();
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((arg: number | ScrollToOptions) => {
      if (typeof arg === 'object' && arg.top !== undefined) setScroll(arg.top);
    });
    try {
      more.click();
      other.resolve(); await flush(); await flush();
      expect(more.getBoundingClientRect().top).toBe(373);
      expect(window.scrollY).toBe(anchored);
      window.dispatchEvent(new Event('scroll'));
      scroll.mockClear();
      if (moved) window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
      page.resolve(null); await flush(); await flush();
      expect(document.activeElement).toBe(pagination());
      expect(document.activeElement?.textContent).toBe('Try reading linked listings again');
      if (moved) expect(scroll).not.toHaveBeenCalled();
      else expect(scroll).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ top: anchored + 43 }));
      expect(manual).toHaveBeenCalledTimes(3);
      expect(browser).toHaveBeenCalledTimes(mode === 'own summary' ? 1 : 2);
    } finally {
      bounds.mockRestore(); scroll.mockRestore(); vi.unstubAllGlobals();
      document.documentElement.scrollTop = 0;
      if (rootScroll) Object.defineProperty(document, 'scrollingElement', rootScroll);
      else Reflect.deleteProperty(document, 'scrollingElement');
    }
  });

  it('respects a later scroll and selection when the retry replaces its own button', async () => {
    const { panta } = await unavailableSources();
    const pending = deferred<unknown>();
    panta.mockReturnValueOnce(pending.promise);
    const shelf = root.querySelector<HTMLElement>('.panta-shelf')!;
    const retry = shelf.querySelector<HTMLButtonElement>('.saved-rows button')!;
    retry.focus(); await flush(); retry.click();
    window.dispatchEvent(new WheelEvent('wheel', { deltaY: 210 }));
    const selection = document.getSelection()!;
    const title = root.querySelector('h1')!;
    selection.selectAllChildren(title);
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockReturnValue(new DOMRect(30, window.innerHeight + 150, 400, 96));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      pending.resolve({ vacancies: [] }); await flush(); await flush();
      expect(shelf.textContent).toContain('None saved');
      expect(document.activeElement).toBe(shelf.querySelector('.saved-group > button'));
      expect(selection.toString()).toBe(goal.title);
      window.dispatchEvent(new Event('resize')); await flush();
      expect(scroll).not.toHaveBeenCalled();
      expect(panta).toHaveBeenCalledTimes(2);
    } finally { selection.removeAllRanges(); bounds.mockRestore(); scroll.mockRestore(); }
  });
});

describe('Returning to a pending control before it disappears', () => {
  it.each([true, false])('provides a keyboard destination after returning to Save (accepted = %s)', async accepted => {
    const m = mocks();
    const held = deferred<SaveResult>();
    m.create.mockReturnValue(held.promise);
    mount(m.adapter); await flush(); byAction('create').click();
    setField('goal-title', goal.title);
    saveButton().focus(); saveButton().click(); await flush();
    byAction('back-editor').focus(); saveButton().focus(); await flush();
    held.resolve(accepted ? { ok: true, value: goal } : { ok: false, code: 'request_conflict' });
    await flush();
    expect(document.activeElement).toBe(byAction(accepted ? 'open-saved' : 'back-editor'));
    expect(m.create).toHaveBeenCalledTimes(1);
  });

  it.each(['page', 'failed', 'collapsed'])('retains a meaningful destination and retires progress on a %s continuation', async ending => {
    const m = mocks();
    const prior = { ...goal, id: '123e4567-e89b-42d3-a456-426614174001' };
    const older = { ...goal, id: '123e4567-e89b-42d3-a456-426614174002' };
    const held = deferred<Awaited<ReturnType<GoalAdapter['listSavedGoals']>>>();
    m.today.mockResolvedValue({ ok: true, value: goal });
    m.listSavedGoals.mockResolvedValueOnce({ ok: true, value: { goals: [goal, prior], nextGoalId: prior.id } })
      .mockReturnValueOnce(held.promise);
    mount(m.adapter); await flush();
    byAction('toggle-earlier-goals').click(); await flush();
    byAction('load-earlier-goals').focus(); byAction('load-earlier-goals').click(); await flush();
    byAction('open-earlier-goal').focus();
    if (ending === 'collapsed') {
      byAction('toggle-earlier-goals').focus(); byAction('toggle-earlier-goals').click();
      expect(root.querySelector('[role="status"]')?.textContent).not.toContain('Checking earlier goals');
    } else byAction('load-earlier-goals').focus();
    held.resolve(ending === 'failed' ? { ok: false, code: 'store_unavailable' } :
      { ok: true, value: { goals: [older], nextGoalId: null } });
    await flush();
    expect(root.querySelector('[role="status"]')?.textContent).not.toContain('Checking earlier goals');
    const target = ending === 'page' ? 'earlier-goal-' + older.id :
      ending === 'failed' ? 'retry-earlier-goals' : 'toggle-earlier-goals';
    expect(document.activeElement?.getAttribute('data-focus')).toBe(target);
  });

  it('handles focus returning to a Today retry during the local read', async () => {
    const m = mocks(); const held = deferred<Awaited<ReturnType<GoalAdapter['today']>>>();
    m.today.mockResolvedValueOnce({ok:false,code:'store_unavailable'}).mockReturnValueOnce(held.promise);
    mount(m.adapter); await flush();
    byAction('retry-today').focus(); byAction('retry-today').click();
    byAction('create').focus(); byAction('retry-today').focus(); await flush();
    held.resolve({ ok: true, value: goal }); await flush();
    expect(document.activeElement).toBe(byAction('open-recent'));
  });

  it('honors a scrollbar or assistive scroll with no wheel, touch or keyboard event when resized', async () => {
    const m = mocks(); mount(m.adapter); await flush();
    const target = byAction('create');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const y = vi.spyOn(window, 'scrollY', 'get').mockReturnValue(0);
    const bounds = vi.spyOn(target, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, 120, 130, 48));
    try {
      target.focus(); await flush(); scroll.mockClear();
      y.mockReturnValue(480);
      bounds.mockReturnValue(new DOMRect(20, -360, 130, 48));
      window.dispatchEvent(new Event('scroll'));
      window.dispatchEvent(new Event('resize')); await flush();
      expect(scroll).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(target);
    } finally { y.mockRestore(); scroll.mockRestore(); }
  });
});

it('keeps the original native goal through material History and returns keyboard focus', async () => {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
  const m = mocks();
  m.today.mockResolvedValue({ ok: true, value: goal });
  const direct = '123e4567-e89b-42d3-a456-426614179001';
  const history = '123e4567-e89b-42d3-a456-426614179002';
  const returned = '123e4567-e89b-42d3-a456-426614179003';
  const retained = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'open_saved_goal_entry') return { goal, entry: direct };
    if (command === 'move_saved_materials_entry') return JSON.stringify(args).includes('open_history') ? history : returned;
    return [];
  });
  try {
    dispose = mountApp(root, { adapter: m.adapter, retainedInvoke: retained, entrance: false,
      careerDocumentsInvoke: async () => ({ reviews: [], nextBefore: null }) }).dispose;
    await flush();
    byAction('open-recent').click(); await flush(); await flush();
    byAction('open-material-history').click(); await flush();
    expect(retained).toHaveBeenCalledWith('move_saved_materials_entry', { input: { entry: direct, step: 'open_history' } });
    const back = Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Back to goal')!;
    back.click(); await flush(); await flush();
    expect(retained).toHaveBeenCalledWith('move_saved_materials_entry', { input: { entry: history, step: 'return_to_goal' } });
    expect(retained.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(1);
    expect(document.activeElement).toBe(byAction('open-material-history'));
  } finally { Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__'); }
});
