// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createVacancyAdapter, type ReadRequest, type Vacancy, type VacancyResult } from './vacancy-reads';
import { mountVacancySearch } from './vacancy-search';
import { mountApp } from './main';

const goal = '123e4567-e89b-42d3-a456-426614174000';
const otherGoal = '123e4567-e89b-42d3-a456-426614174001';
const at = '2026-11-29T13:40:00.123456Z';
const lead: Vacancy = {
  jobUrl: null, jobOpenKey: null, countries: [],
  listingId: 'data-45', title: 'Environmental internship', employer: null, locationClass: 'physical_ch',
  locationText: 'Basel', employmentType: 'internship', activeInIndex: true,
  sources: [{ postingId: 'posting-1', sourceId: 'original-32', openKey: 'key-92', sourceName: 'Synthetic careers', sourceKind: 'employer',
    sourceUrl: 'https://careers.example.org/jobs/45', linkStatus: 'https', availability: 'uncertain',
    freshness: 'stale', observedOpenAt: at, verifiedOpenAt: null, lastSeenAt: at, publishedAt: null }],
  matchedLocation: { canton: 'BS', basis: 'observation', sourceId: 'original-32', sourceJobId: 'posting-1', sourceUrl: null, locationText: 'Basel' },
};
const brief: ReadRequest = { operation: 'search', goalId: goal, terms: 'environmental', canton: 'BS', location: 'physical_ch', internshipOnly: true };
const fields = [{ name: 'q', value: 'environmental' }, { name: 'region', value: 'BS' },
  { name: 'engagement', value: 'internship' }, { name: 'limit', value: '5' }];
const review = { goalId: goal, reviewId: 'review:1', provider: 'Panta', operation: 'search', retry: false, fields };
const page: VacancyResult = { goalId: goal, readId: 'review:1', status: 'matches', receivedAt: at, leads: [lead],
  hasMore: true, canReadNext: true, canReadDetail: true, canRetry: false, errorCode: null, retryAfterMs: null,
  loaded: 1, excluded: 0, unresolved: 0, duplicates: 0, snapshotAt: null, interpretedTerms: ['environmental'], queryChanged: false, localUpdate: null };
const kept = { goalId: goal, vacancyId: 'saved:1', provider: 'Panta', lead, observedAt: at, lastCheckedAt: at,
  state: 'observed', previousObservation: null, lastCheckErrorCode: null };
const pending = { id: 'a'.repeat(64), goalId: goal, readId: 'review:1', operationId: '123e4567-e89b-42d3-a456-426614174000', lead, reasons: ['workplace'], observedAt: at };

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
function localReplies(): Record<string, unknown> {
  return { list_goal_vacancies: { vacancies: [] }, prepare_vacancy_read: review, dismiss_vacancy_read: true,
    confirm_vacancy_read: page, keep_goal_vacancy: kept, get_goal_vacancy: kept, open_vacancy_source: true,
    keep_pending_vacancy_source: pending, list_pending_vacancy_sources: [pending], remove_pending_vacancy_source: true };
}
function deferred() {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
}
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const cleanups: (() => void)[] = [];
function setup(replies = localReplies(), goalId = goal, root = document.createElement('div')) {
  const call = vi.fn<Call>(async command => {
    if (!Object.hasOwn(replies, command)) throw new Error('Unexpected ' + command);
    return replies[command];
  });
  document.body.append(root);
  const mounted = mountVacancySearch(root, goalId, createVacancyAdapter(call));
  cleanups.push(mounted.dispose);
  const button = (label: string) => {
    const found = Array.from(root.querySelectorAll('button')).find(item => item.textContent === label);
    if (!found) throw new Error('No button ' + label);
    return found;
  };
  return { root, button, call, replies, dispose: mounted.dispose };
}
afterEach(() => {
  for (const dispose of cleanups.splice(0)) dispose();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});
type View = ReturnType<typeof setup>;
function enter(view: View) {
  view.button('Open Panta search').click();
  view.root.querySelector<HTMLInputElement>('[name=terms]')!.value = 'environmental';
  view.root.querySelector<HTMLSelectElement>('[name=canton]')!.value = 'BS';
  view.root.querySelector<HTMLSelectElement>('[name=location]')!.value = 'physical_ch';
  view.root.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked = true;
  view.root.querySelector('form')!.requestSubmit();
}
async function search(view: View) {
  enter(view);
  await flush();
  view.button('Search with Panta').click();
  await flush();
}
const calls = (view: View, name: string) => view.call.mock.calls.filter(([cmd]) => cmd === name);

describe('Swiss vacancy review and local goal references', () => {
  it('explicitly retains an unresolved source and reopens it locally without making it a saved vacancy', async () => {
    vi.spyOn(crypto, 'randomUUID').mockReturnValueOnce('123e4567-e89b-42d3-a456-426614174000')
      .mockReturnValueOnce('223e4567-e89b-42d3-a456-426614174000');
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }], canReadDetail: false };
    await search(view);
    view.button('Keep source to verify').click(); await flush();
    expect(calls(view, 'keep_pending_vacancy_source')[0][1]).toEqual({ input: { goalId: goal, readId: 'review:1', listingId: lead.listingId, operationId: pending.operationId } });
    expect(calls(view, 'keep_goal_vacancy')).toHaveLength(0);
    view.button('Back to saved vacancies').click(); await flush();
    view.button('Sources to verify').click(); await flush();
    expect(view.root.textContent).toContain('have not been verified');
    view.button('Open source listing').click(); await flush();
    expect(calls(view, 'open_vacancy_source').at(-1)?.[1]).toEqual({ input: { goalId: goal,
      observation: { kind: 'pending', pendingId: pending.id }, sourceKey: 'key-92' } });
    view.button('Remove source').click(); await flush();
    expect(calls(view, 'remove_pending_vacancy_source')[0][1]).toEqual({ input: { goalId: goal, pendingId: pending.id } });
    expect(view.root.textContent).toContain('No sources kept');
    view.button('Back to search results').click(); await flush();
    view.replies.keep_pending_vacancy_source = { ...pending, id: 'b'.repeat(64), operationId: '223e4567-e89b-42d3-a456-426614174000' };
    view.button('Keep source to verify').click(); await flush();
    expect(calls(view, 'keep_pending_vacancy_source')[1][1]).toEqual({ input: { goalId: goal, readId: 'review:1', listingId: lead.listingId,
      operationId: '223e4567-e89b-42d3-a456-426614174000' } });
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });
  it('reuses the keep operation after an uncertain response', async () => {
    const uuid = vi.spyOn(crypto, 'randomUUID').mockReturnValue('123e4567-e89b-42d3-a456-426614174000');
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }], canReadDetail: false };
    await search(view);
    let reject!: (e: Error) => void;
    view.replies.keep_pending_vacancy_source = new Promise((_, no) => { reject = no; });
    view.button('Keep source to verify').click(); await flush(); reject(new Error('synthetic response lost')); await flush();
    view.replies.keep_pending_vacancy_source = pending;
    view.button('Keep source to verify').click(); await flush();
    const keeps = calls(view, 'keep_pending_vacancy_source');
    expect(keeps).toHaveLength(2); expect(keeps[0][1]).toEqual(keeps[1][1]);
    expect(uuid).toHaveBeenCalledTimes(1); expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });
  it('allows a new deliberate keep after a removed operation is confirmed following a lost remove reply', async () => {
    vi.spyOn(crypto, 'randomUUID').mockReturnValueOnce('123e4567-e89b-42d3-a456-426614174000')
      .mockReturnValueOnce('223e4567-e89b-42d3-a456-426614174000');
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }], canReadDetail: false };
    await search(view); view.button('Keep source to verify').click(); await flush();
    view.button('Back to saved vacancies').click(); await flush(); view.button('Sources to verify').click(); await flush();
    let rejectRemove!: (e: unknown) => void;
    view.replies.remove_pending_vacancy_source = new Promise((_, reject) => { rejectRemove = reject; });
    view.button('Remove source').click(); await flush(); rejectRemove({ code: 'store_unavailable' }); await flush();
    view.button('Back to search results').click(); await flush();
    let rejectKeep!: (e: unknown) => void;
    view.replies.keep_pending_vacancy_source = new Promise((_, reject) => { rejectKeep = reject; });
    view.button('Keep source to verify').click(); await flush(); rejectKeep({ code: 'source_removed' }); await flush();
    expect(view.root.textContent).toContain('That keep operation was removed');
    view.replies.keep_pending_vacancy_source = { ...pending, id: 'b'.repeat(64), operationId: '223e4567-e89b-42d3-a456-426614174000' };
    view.button('Keep source to verify').click(); await flush();
    const keeps = calls(view, 'keep_pending_vacancy_source');
    expect(keeps).toHaveLength(3); expect(keeps[0][1]).toEqual(keeps[1][1]);
    expect(keeps[2][1]).toEqual({ input: { goalId: goal, readId: 'review:1', listingId: lead.listingId,
      operationId: '223e4567-e89b-42d3-a456-426614174000' } });
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });
  it('closes a definitively rejected already-kept operation before a new deliberate click', async () => {
    vi.spyOn(crypto, 'randomUUID').mockReturnValueOnce('123e4567-e89b-42d3-a456-426614174000')
      .mockReturnValueOnce('223e4567-e89b-42d3-a456-426614174000');
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }], canReadDetail: false };
    await search(view);
    let reject!: (e: unknown) => void;
    view.replies.keep_pending_vacancy_source = new Promise((_, no) => { reject = no; });
    view.button('Keep source to verify').click(); await flush(); reject({ code: 'source_already_kept' }); await flush();
    expect(view.root.textContent).toContain('Another request had already kept this source. Check Sources to verify for its current state.');
    view.replies.keep_pending_vacancy_source = { ...pending, id: 'b'.repeat(64), operationId: '223e4567-e89b-42d3-a456-426614174000' };
    view.button('Keep source to verify').click(); await flush();
    const keeps = calls(view, 'keep_pending_vacancy_source');
    expect(keeps).toHaveLength(2); expect(keeps[0][1]).not.toEqual(keeps[1][1]);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });
  it('shows an unresolved row and its bound source without making it eligible to save or use', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }], canReadDetail: false };
    await search(view);
    expect(view.root.textContent).toContain('Sources to check');
    expect(view.root.textContent).toContain('not confirmed matches');
    expect(view.root.textContent).toContain(lead.title);
    expect(view.root.textContent).not.toContain('Save with this goal');
    expect(view.root.textContent).not.toContain('Use in agent session');
    expect(view.root.textContent).not.toContain('Review detail request');
    expect(calls(view, 'open_vacancy_source')).toHaveLength(0);
    view.button('Open source listing').click(); await flush();
    expect(calls(view, 'open_vacancy_source')).toEqual([['open_vacancy_source', { input: {
      goalId: goal, observation: { kind: 'read', readId: 'review:1', listingId: lead.listingId }, sourceKey: 'key-92',
    } }]]);
    expect(calls(view, 'keep_goal_vacancy')).toHaveLength(0);
  });
  it('rejects forged unresolved results and never offers missing or unsafe source links', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'partial', leads: [], unresolved: 1,
      unresolvedLeads: [{ lead: { ...lead, sources: [{ ...lead.sources[0], sourceUrl: null, linkStatus: 'missing' }] },
        reasons: ['workplace'] }], canReadDetail: false };
    await search(view);
    expect(view.root.textContent).toContain('Sources to check');
    expect(view.root.textContent).toContain('Missing');
    expect(view.root.textContent).not.toContain('Open source listing');
    expect(calls(view, 'open_vacancy_source')).toHaveLength(0);
    const adapter = createVacancyAdapter(vi.fn(async () => ({ ...page, status: 'matches', unresolved: 1,
      unresolvedLeads: [{ lead, reasons: ['workplace'] }] })));
    await expect(adapter.confirm({ ...review, provider: 'Panta', operation: 'search' })).rejects.toThrow();
  });
  it('enters from a confirmed saved goal and clears its pending consent on return to Today', async () => {
    const root = document.createElement('div');
    document.body.append(root);
    const heldGoal = { id: goal, title: 'Private saved title', aim: 'Private aim', createdAt: at };
    const native = vi.fn<Call>(async cmd => localReplies()[cmd]);
    const { dispose } = mountApp(root, {
      entrance: false, adapter: {
        today: async () => ({ ok: true, value: heldGoal }), get: async () => ({ ok: true, value: heldGoal }),
        listSavedGoals: async () => ({ ok: true, value: { goals: [heldGoal], nextGoalId: null } }),
        create: async () => { throw new Error('Unexpected save'); },
      }, vacancyAdapter: createVacancyAdapter(native),
    });
    cleanups.push(dispose);
    await flush();
    expect(native).not.toHaveBeenCalled();
    root.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await flush();
    expect(root.textContent).toContain(heldGoal.title);
    const launch = Array.from(root.querySelectorAll('button')).find(b => b.textContent === 'Open Panta search')!;
    launch.click();
    const terms = root.querySelector<HTMLInputElement>('[name=terms]')!;
    expect(terms.value).toBe('');
    terms.value = 'environmental'; root.querySelector<HTMLSelectElement>('[name=canton]')!.value = 'BS';
    root.querySelector<HTMLSelectElement>('[name=location]')!.value = 'physical_ch';
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked = true;
    root.querySelector('form')!.requestSubmit(); await flush();
    expect(root.textContent).toContain('Review your Panta request');
    root.querySelector<HTMLButtonElement>('[data-action=back-detail]')!.click(); await flush();
    expect(native.mock.calls.map(([cmd]) => cmd)).toEqual(['list_goal_vacancies','prepare_vacancy_read','dismiss_vacancy_read']);
    expect(JSON.stringify(native.mock.calls)).not.toContain('Private');
    expect(root.querySelector('h1')?.textContent).toBe('Today');
  });
  it('reviews only manually chosen values and allows local dismissal with no provider read', async () => {
    const view = setup();
    await flush();
    expect(view.call.mock.calls).toEqual([['list_goal_vacancies', { input: { goalId: goal } }]]);
    enter(view); await flush();
    expect(calls(view, 'prepare_vacancy_read')).toEqual([['prepare_vacancy_read', { input: brief }]]);
    for (const value of ['Panta', 'environmental', 'Basel-Stadt (BS)', 'physical_ch', 'internship', '5']) {
      expect(view.root.textContent).toContain(value);
    }
    expect(view.root.querySelector('dl')?.textContent).not.toContain('physical_ch');
    expect(view.root.textContent).toContain('Applied locally, not sent to Panta: work location');
    expect(view.root.textContent).toContain('Listings without sufficient workplace evidence remain unresolved');
    expect(document.activeElement?.textContent).toBe('Review your Panta request');
    view.button('Keep working locally').click();
    await flush();
    expect(calls(view, 'dismiss_vacancy_read')).toEqual([['dismiss_vacancy_read', { input: { goalId: goal, reviewId: 'review:1' } }]]);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(0);
  });

  it('dismisses an obsolete initial provider preview before any provider read', async () => {
    const view = setup();
    view.replies.prepare_vacancy_read = { ...review, fields: [
      { name: 'q', value: 'environmental' }, { name: 'limit', value: '5' },
      { name: 'canton', value: 'BS' }, { name: 'location_class', value: 'physical_ch' },
      { name: 'contract_type', value: 'internship' },
    ] };
    enter(view); await flush();
    expect(view.root.textContent).toContain('could not verify');
    expect(view.root.textContent).not.toContain('Search with Panta');
    expect(calls(view, 'dismiss_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(0);
  });

  it('checks evidence, keeps the selected reference, and reopens it locally under the same goal', async () => {
    const view = setup(); await search(view);
    expect(calls(view, 'confirm_vacancy_read')[0]).toEqual(['confirm_vacancy_read', { input: { goalId: goal, reviewId: 'review:1' } }]);
    expect(view.root.textContent).toContain('Synthetic careers');
    expect(view.root.textContent).toContain('uncertain');
    expect(view.root.textContent).toContain('Verified openUnknown');
    expect(view.root.textContent).toContain('original-32');
    expect(view.root.querySelector('a')).toBeNull();
    view.button('Save with this goal').click(); await flush();
    expect(calls(view, 'keep_goal_vacancy')[0][1]).toEqual({ input: { goalId: goal, readId: 'review:1', listingId: 'data-45' } });
    view.replies.list_goal_vacancies = { vacancies: [kept] };
    view.button('Back to saved vacancies').click(); await flush();
    view.button('Open Environmental internship').click(); await flush();
    expect(calls(view, 'get_goal_vacancy')).toHaveLength(0);
    const savedSource = view.root.querySelector<HTMLButtonElement>('.saved-group > button')!;
    if (savedSource.getAttribute('aria-expanded') === 'false') savedSource.click();
    view.button('Open Environmental internship').click(); await flush();
    expect(calls(view, 'get_goal_vacancy')[0][1]).toEqual({ input: { goalId: goal, vacancyId: 'saved:1' } });
    expect(view.root.textContent).toContain('Saved evidence from');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('requires a separate grant for one detail and retains the original timestamps on a missing detail', async () => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = { ...review, reviewId: 'review:2', operation: 'detail', fields: [{ name: 'id', value: lead.listingId }] };
    view.button('Review detail request').click(); await flush();
    expect(view.root.textContent).toContain('Panta listing ID');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    view.replies.confirm_vacancy_read = { ...page, readId: 'review:2', status: 'failed', errorCode: 'missing_detail',
      leads: [], canReadDetail: false, canReadNext: false, hasMore: false, loaded: null, excluded: null, unresolved: null, duplicates: null };
    view.button('Read details with Panta').click(); await flush();
    expect(view.root.textContent).toContain('Its current availability is unknown');
    expect(view.root.textContent).toContain('Previously received');
    expect(view.root.textContent).toContain(at);
    expect(view.root.querySelector('article')?.textContent).toContain(lead.title);
  });

  it('opens only the selected evidence on explicit action and keeps keyboard focus and copy fallback on handler failure', async () => {
    const view = setup(); await search(view);
    view.root.querySelector('details')!.open = true;
    const open = view.button('Open source listing'); open.focus();
    expect(calls(view, 'open_vacancy_source')).toHaveLength(0);
    view.replies.open_vacancy_source = false;
    open.click(); await flush();
    expect(calls(view, 'open_vacancy_source')).toEqual([['open_vacancy_source', { input: {
      goalId: goal, observation: { kind: 'read', readId: 'review:1', listingId: lead.listingId }, sourceKey: 'key-92',
    } }]]);
    expect(view.root.textContent).toContain('copy the link instead');
    expect(document.activeElement).toBe(open);
    expect(view.button('Copy link')).toBeDefined();
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'keep_goal_vacancy')).toHaveLength(0);

    view.replies.list_goal_vacancies = { vacancies: [kept] };
    view.button('Back to saved vacancies').click(); await flush();
    const savedSource = view.root.querySelector<HTMLButtonElement>('.saved-group > button')!;
    if (savedSource.getAttribute('aria-expanded') === 'false') savedSource.click();
    view.button('Open Environmental internship').click(); await flush();
    expect(calls(view, 'open_vacancy_source')).toHaveLength(1);
    view.root.querySelector('details')!.open = true;
    view.replies.open_vacancy_source = true;
    view.button('Open source listing').click(); await flush();
    expect(calls(view, 'open_vacancy_source').at(-1)?.[1]).toEqual({ input: {
      goalId: goal, observation: { kind: 'saved', vacancyId: kept.vacancyId }, sourceKey: 'key-92',
    } });
    expect(view.root.textContent).toContain('Link sent to your browser');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('withholds unusable original links and renders returned strings as inert text', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, leads: [{ ...lead, title: '<img src=x>', sources: [
      { ...lead.sources[0], sourceUrl: 'https://127.0.0.1/post', linkStatus: 'https' },
      { ...lead.sources[0], sourceUrl: null, linkStatus: 'missing' },
    ] }] };
    await search(view);
    expect(view.root.textContent).toContain('<img src=x>');
    expect(view.root.textContent).toContain('Unavailable for opening');
    expect(view.root.textContent).toContain('Missing');
    expect(view.root.querySelector('img, a')).toBeNull();
    expect(view.root.textContent).not.toContain('Open source listing');
    expect(calls(view, 'open_vacancy_source')).toHaveLength(0);
  });

  it('deduplicates a next page and requires the original filters and a new positive offset in its preview', async () => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = { ...review, reviewId: 'review:2', operation: 'next_page', fields: [...fields, { name: 'offset', value: '5' }] };
    view.button('Review next page').click(); await flush();
    expect(view.root.textContent).toContain('Starting offset5');
    expect(view.root.textContent).toContain('Applied locally, not sent to Panta: work location');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    view.replies.confirm_vacancy_read = { ...page, readId: 'review:2', duplicates: 1, canReadNext: false, canReadDetail: false, hasMore: false };
    view.button('Read next page with Panta').click(); await flush();
    expect(view.root.querySelectorAll('article')).toHaveLength(1);
    expect(view.root.textContent).toContain('1 duplicates');
    expect(view.root.textContent).not.toContain('Review next page');
  });

  it('refuses obsolete continuation fields without confirming a second read', async () => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = { ...review, reviewId: 'review:2', operation: 'next_page', fields: [
      { name: 'q', value: 'environmental' }, { name: 'limit', value: '5' },
      { name: 'canton', value: 'BS' }, { name: 'offset', value: '5' },
    ] };
    view.button('Review next page').click(); await flush();
    expect(view.root.textContent).toContain('could not verify');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'dismiss_vacancy_read').at(-1)?.[1]).toEqual({ input: { goalId: goal, reviewId: 'review:2' } });
  });

  it('rejects another read from the same goal after consent', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, readId: 'earlier-consent' };
    await search(view);
    expect(view.root.textContent).toContain('could not verify');
    expect(view.root.textContent).not.toContain(lead.title);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'keep_goal_vacancy')).toHaveLength(0);
  });

  it('leaves silent native reads unconfirmed and never repeats the provider request', async () => {
    vi.useFakeTimers();
    try {
      const view = setup();
      const delayed = deferred();
      view.replies.confirm_vacancy_read = delayed.promise;
      await search(view);
      await vi.advanceTimersByTimeAsync(20_000);
      expect(view.root.textContent).toContain('could not confirm');
      expect(view.root.textContent).not.toContain('No listings returned');
      delayed.resolve(page);
      await flush();
      expect(view.root.textContent).not.toContain(lead.title);
      expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    } finally { vi.useRealTimers(); }
  });

  it('rejects a changed or foreign preview without sending anything', async () => {
    const view = setup();
    view.replies.prepare_vacancy_read = { ...review, fields: [...fields, { name: 'profile', value: 'unreviewed data' }] };
    enter(view); await flush();
    expect(view.root.textContent).not.toContain('unreviewed data');
    expect(view.root.textContent).toContain('could not verify');
    expect(calls(view, 'dismiss_vacancy_read')).toHaveLength(1);
    view.replies.prepare_vacancy_read = { ...review, goalId: otherGoal };
    view.root.querySelector('form')!.requestSubmit(); await flush();
    expect(calls(view, 'dismiss_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(0);
  });

  it('separates provider holds, preserves a brief, and requires an explicit same-fields retry', async () => {
    const view = setup();
    const until = Date.now() - 1;
    view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: 'rate_limited', retryAfterMs: until,
      leads: [], hasMore: false, canReadNext: false, canReadDetail: false, canRetry: true, loaded: null, excluded: null, unresolved: null, duplicates: null };
    await search(view);
    expect(view.root.textContent).toContain(new Date(until).toISOString());
    view.replies.prepare_vacancy_read = { ...review, retry: true, reviewId: 'retry:1' };
    view.button('Review retry').click(); await flush();
    expect(view.root.textContent).toContain('Applied locally, not sent to Panta: work location');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'prepare_vacancy_read').at(-1)?.[1]).toEqual({ input: { goalId: goal, fromReadId: 'review:1', operation: 'retry' } });
    view.button('Edit search').click();
    expect(view.root.querySelector<HTMLInputElement>('[name=terms]')?.value).toBe('environmental');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it.each(['reply', 'refused command'])('says nothing was sent only when a storage failure in a %s is certain about it', async form => {
    const unsent = 'Nothing was sent to Panta and none of your request allowance was used. Choose Edit search to review it and confirm again.';
    for (const code of ['store_unavailable_not_sent', 'store_unavailable']) {
      const view = setup();
      view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: code, leads: [], hasMore: false,
        canReadNext: false, canReadDetail: false, loaded: null, excluded: null, unresolved: null, duplicates: null };
      if (form === 'refused command') view.call.mockImplementation(async command => {
        if (command === 'confirm_vacancy_read') throw { code };
        return view.replies[command];
      });
      await search(view);
      expect(view.root.textContent?.includes(unsent)).toBe(code === 'store_unavailable_not_sent');
      expect(view.root.textContent?.includes('could not confirm the local operation')).toBe(code === 'store_unavailable');
      view.dispose();
      view.root.remove();
    }
  });

  it('displays only the closed recognized provider diagnostic', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: 'invalid_brief',
      leads: [], hasMore: false, canReadNext: false, canReadDetail: false,
      loaded: null, excluded: null, unresolved: null, duplicates: null,
      providerDiagnostic: { bodyState: 'parsed', code: 'invalid_request', parameter: 'limit' } };
    await search(view);
    expect(view.root.textContent).toContain('Panta reported an invalid request. Panta identified the result limit.');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('shows no parameter for an unrecognized provider diagnostic', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: 'invalid_brief',
      leads: [], hasMore: false, canReadNext: false, canReadDetail: false,
      loaded: null, excluded: null, unresolved: null, duplicates: null,
      providerDiagnostic: { bodyState: 'parsed', code: 'other', parameter: 'unknown' } };
    await search(view);
    expect(view.root.textContent).toContain('Panta did not provide a recognized error code');
    expect(view.root.textContent).not.toContain('identified the result limit');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('refuses a diagnostic with additional free-form provider content', async () => {
    const view = setup();
    view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: 'invalid_brief',
      leads: [], hasMore: false, canReadNext: false, canReadDetail: false,
      loaded: null, excluded: null, unresolved: null, duplicates: null,
      providerDiagnostic: { bodyState: 'parsed', code: 'invalid_request', parameter: 'limit', message: 'synthetic secret' } };
    await search(view);
    expect(view.root.textContent).toContain('could not verify');
    expect(view.root.textContent).not.toContain('synthetic secret');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('enables a local retry review only when the absolute hold expires without dispatching', async () => {
    vi.useFakeTimers();
    try {
      const view = setup();
      view.replies.confirm_vacancy_read = { ...page, status: 'failed', errorCode: 'rate_limited',
        retryAfterMs: Date.now() + 61_000, leads: [], hasMore: false, canReadNext: false, canReadDetail: false,
        canRetry: true, loaded: null, excluded: null, unresolved: null, duplicates: null };
      await search(view);
      const retry = view.button('Review retry');
      expect(retry.disabled).toBe(true);
      vi.advanceTimersByTime(60_999); expect(retry.disabled).toBe(true);
      vi.advanceTimersByTime(1); expect(retry.disabled).toBe(false);
      expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
      expect(calls(view, 'prepare_vacancy_read')).toHaveLength(1);
    } finally { vi.useRealTimers(); }
  });

  it('retains the previous dated observation after an unavailable check and distinguishes an unconfirmed local update', async () => {
    const view = setup();
    await search(view);
    view.replies.prepare_vacancy_read = { ...review, operation: 'detail', reviewId: 'detail:1', fields: [{ name: 'id', value: lead.listingId }] };
    view.button('Review detail request').click(); await flush();
    view.replies.confirm_vacancy_read = { ...page, status: 'detail', readId: 'detail:1', hasMore: false, canReadNext: false, canReadDetail: false,
      leads: [{ ...lead, countries: [{ countryCode: 'CH', eligibilityType: 'eligible', evidence: 'Swiss remote residence supported', updatedAt: at }] }],
      localUpdate: 'unconfirmed', excluded: null, duplicates: null, unresolved: null };
    view.button('Read details with Panta').click(); await flush();
    expect(view.root.textContent).toContain('could not confirm the update');
    expect(view.root.textContent).toContain('Swiss remote residence supported');
    expect(view.root.textContent).not.toContain('null excluded');
    const old = '2026-11-28T13:40:00Z';
    const snapshot = { ...kept, state: 'unavailable', lastCheckErrorCode: 'missing_detail', lastCheckedAt: '2026-12-01T10:00:00Z',
      previousObservation: { lead: { ...lead, title: 'Environmental field work' }, observedAt: old } };
    view.replies.list_goal_vacancies = { vacancies: [snapshot] }; view.replies.get_goal_vacancy = snapshot;
    view.button('Back to saved vacancies').click(); await flush();
    const savedSource = view.root.querySelector<HTMLButtonElement>('.saved-group > button')!;
    if (savedSource.getAttribute('aria-expanded') === 'false') savedSource.click();
    view.button('Open Environmental internship').click(); await flush();
    expect(view.root.textContent).toContain(old);
    expect(view.root.textContent).toContain('Environmental field work');
    expect(view.root.textContent).toContain('last check was unavailable');
    expect(view.root.textContent).toContain('Last check2026-12-01T10:00:00Z');
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(2);
  });

  it.each([
    ['empty', 'No listings returned', { loaded: 0, excluded: 0, unresolved: 0 }],
    ['filtered_out', 'did not meet', { loaded: 3, excluded: 3, unresolved: 0 }],
    ['partial', 'search is incomplete', { loaded: 3, excluded: 1, unresolved: 2 }],
  ] as const)('shows a distinct %s disposition', async (status, copy, counts) => {
    const view = setup(); view.replies.confirm_vacancy_read = { ...page, status, ...counts, leads: [], hasMore: false, canReadNext: false, canReadDetail: false };
    await search(view); expect(view.root.textContent).toContain(copy);
  });

  it('ignores a late reply after editing a pending request and retains the new local draft', async () => {
    const view = setup(); const slow = deferred();
    view.replies.confirm_vacancy_read = slow.promise;
    enter(view); await flush(); view.button('Search with Panta').click();
    view.button('Edit search').click(); const input = view.root.querySelector<HTMLInputElement>('[name=terms]')!;
    input.value = 'service delivery'; input.focus();
    slow.resolve(page); await flush();
    expect(input.value).toBe('service delivery');
    expect(document.activeElement).toBe(input);
    expect(view.root.textContent).not.toContain(lead.title);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('dismisses the late prepared token for a departed goal without writing into the next goal', async () => {
    const a = setup(); const slow = deferred();
    a.replies.prepare_vacancy_read = slow.promise;
    enter(a); a.dispose();
    const b = setup(localReplies(), otherGoal, a.root); await flush();
    slow.resolve(review); await flush();
    expect(calls(a, 'dismiss_vacancy_read')).toEqual([['dismiss_vacancy_read', { input: { goalId: goal, reviewId: review.reviewId } }]]);
    expect(b.root.querySelector('.saved-group > button')?.getAttribute('aria-label')).toBe('Panta search references, None saved');
    expect(calls(b, 'confirm_vacancy_read')).toHaveLength(0);
  });

  it('rejects another goal’s stored reference and never treats an unreadable shelf as empty', async () => {
    const view = setup({ ...localReplies(), list_goal_vacancies: { vacancies: [{ ...kept, goalId: otherGoal }] } });
    await flush();
    expect(view.root.textContent).toContain('could not check');
    expect(view.root.textContent).not.toContain(lead.title);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(0);
  });
});

describe('goal-scoped Panta references', () => {
  const source = {
    authority: 'example', tenant: 'coastal', postingId: 'inv-41', verificationId: otherGoal,
    responseSha256: '1'.repeat(64), contentSha256: '2'.repeat(64), textSha256: '3'.repeat(64),
  };
  const officialLead = (time: string) => {
    const jobUrl = 'https://careers.example.org/inv-41';
    return {
      ...lead, title: 'Official laboratory placement', listingId: 'a'.repeat(64), jobUrl,
      employmentType: null, activeInIndex: null, locationClass: 'unknown', matchedLocation: null,
      sources: [{
        sourceName: source.authority, sourceId: source.tenant, postingId: source.postingId,
        sourceKind: 'official', sourceUrl: jobUrl, openKey: null, linkStatus: 'verified',
        availability: 'open', observedOpenAt: time, verifiedOpenAt: time, lastSeenAt: time,
        freshness: null, publishedAt: null, active: null, sourceEnabled: null,
      }],
    };
  };
  const official = { ...kept, provider: 'official_campaign', lead: officialLead(at),
    vacancyId: '9'.repeat(64), officialSource: source };
  const before = '2026-10-08T11:23:48Z';
  const changed = { ...official, state: 'changed', previousObservation: { lead: officialLead(before), observedAt: before } };
  const other = { ...kept, vacancyId: 'saved:2', lead: { ...lead, listingId: 'data-46' } };
  const read = (...vacancies: unknown[]) => createVacancyAdapter(async () => ({ vacancies })).list(goal);

  it('projects a validated mixed response in source order and keeps individual reads Panta-only', async () => {
    expect(await read(kept)).toEqual([kept]);
    expect(await read(official)).toEqual([]);
    expect(await read(other, changed, kept)).toEqual([other, kept]);
    const adapter = createVacancyAdapter(async () => official);
    await expect(adapter.get(goal, official.vacancyId)).rejects.toThrow();
    await expect(adapter.keep(goal, 'review:1', official.lead.listingId)).rejects.toThrow();
    const view = setup({ ...localReplies(), list_goal_vacancies: { vacancies: [official] } });
    await flush();
    expect(view.root.querySelector('.saved-group > button')?.getAttribute('aria-label')).toBe('Panta search references, None saved');
    expect(view.root.textContent).toContain('Save a reference from Panta search');
    expect(view.root.textContent).not.toContain('Campaign shortlist');
    expect(view.root.textContent).not.toContain(official.lead.title);
    expect(view.call.mock.calls.map(([name]) => name)).toEqual(['list_goal_vacancies']);
  });

  it('makes the whole Panta group unavailable on malformed or crossed evidence', async () => {
    for (const row of [
      { ...official, goalId: otherGoal }, { ...kept, goalId: otherGoal }, { ...official, provider: 'another' },
      { ...official, officialSource: undefined }, { ...kept, officialSource: source },
      ...['verificationId', 'authority', 'postingId', 'tenant', 'textSha256', 'contentSha256', 'responseSha256']
        .map(field => ({ ...official, officialSource: { ...source, [field]: '' } })),
      { ...official, vacancyId: kept.vacancyId }, { ...official, lead }, { ...official, state: 'changed' },
      { ...official, lastCheckedAt: before }, { ...official, lastCheckErrorCode: 'unavailable' },
      { ...official, officialSource: { ...source, tenant: 'elsewhere' } },
      { ...changed, previousObservation: { lead, observedAt: before } },
      { ...changed, previousObservation: { lead: official.lead, observedAt: at } },
      { ...official, lead: { ...official.lead, sources: [] } },
      { ...official, lead: { ...official.lead, sources: [{ ...official.lead.sources[0], openKey: 'wrong' }] } },
      { ...other, observedAt: 'tomorrow' }, { ...other, state: 'unexpected' }, { ...other, previousObservation: {} },
      { ...other, lead: { ...lead, sources: official.lead.sources } }, kept,
    ]) await expect(read(kept, row)).rejects.toThrow();
    const view = setup({ ...localReplies(), list_goal_vacancies: { vacancies: [kept, { ...official, goalId: otherGoal }] } });
    await flush();
    expect(view.root.querySelector('.saved-group > button')?.textContent).toMatch(/Panta search references.*unavailable/i);
    expect(view.root.textContent).not.toContain(lead.title);
    view.replies.list_goal_vacancies = { vacancies: [other, official, kept] };
    const group = view.root.querySelector('.saved-group')!;
    const toggle = group.querySelector<HTMLButtonElement>(':scope > button')!;
    toggle.click();
    expect(group.textContent).not.toContain('None saved');
    expect(group.textContent).not.toContain('Campaign shortlist');
    const retry = view.button('Check references again');
    expect(retry.getAttribute('aria-label')).toBe('Check references again for Panta search');
    retry.focus();
    retry.click(); retry.click();
    await flush();
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(toggle.textContent).toContain('2 saved');
    expect(group.querySelectorAll('.saved-rows button')).toHaveLength(2);
    expect(group.querySelector('.saved-rows button')?.getAttribute('aria-label')).toContain('Panta search reference');
    expect(calls(view, 'list_goal_vacancies')).toHaveLength(2);
    const actions = Array.from(group.querySelectorAll('.saved-rows button'));
    expect(actions).toHaveLength(2);
    expect(actions[0].getAttribute('aria-label')).toContain('Open ' + lead.title);
    expect(actions[0].getAttribute('aria-label')).toContain('Panta');
    expect(actions[0].getAttribute('aria-label')).not.toBe(actions[1].getAttribute('aria-label'));
    expect(group.textContent).toContain(kept.vacancyId);
    expect(group.textContent).not.toContain(official.lead.title);
  });

  it('checks the native observation chronology without rounding sub-millisecond changes', async () => {
    const earlier = '2026-11-29T13:40:00.123455999Z';
    const after = '2026-11-29T13:40:00.123456001Z';
    const invalid = '2026-02-31T11:00:00Z';
    const prior = { lead: { ...lead, title: 'Earlier placement' }, observedAt: earlier };
    for (const valid of [
      { ...kept, previousObservation: prior },
      { ...kept, state: 'changed', previousObservation: prior },
      { ...kept, state: 'inactive', lead: { ...lead, activeInIndex: false } },
      { ...kept, state: 'unavailable', lastCheckedAt: after, lastCheckErrorCode: 'missing_detail' },
    ]) expect(await read(official, valid)).toEqual([valid]);
    for (const bad of [
      { ...kept, state: 'unavailable', lastCheckedAt: earlier, lastCheckErrorCode: 'missing_detail' },
      { ...kept, state: 'unavailable', lastCheckedAt: after },
      { ...kept, state: 'changed' }, { ...kept, lastCheckErrorCode: 'missing_detail' },
      { ...kept, state: 'inactive' }, { ...kept, lead: { ...lead, activeInIndex: false } },
      { ...kept, lastCheckedAt: earlier }, { ...kept, lastCheckedAt: after },
      { ...kept, previousObservation: { ...prior, observedAt: after } },
      { ...kept, previousObservation: { ...prior, observedAt: at } },
      { ...kept, observedAt: invalid, lastCheckedAt: invalid },
      { ...official, observedAt: invalid, lastCheckedAt: invalid, lead: officialLead(invalid) },
    ]) await expect(read(other, bad)).rejects.toThrow();
  });

  it('leaves an unfinished request alone when the earlier local list returns', async () => {
    const late = deferred();
    const view = setup({ ...localReplies(), list_goal_vacancies: late.promise });
    view.button('Open Panta search').click();
    const field = view.root.querySelector<HTMLInputElement>('[name=terms]')!;
    field.focus();
    field.value = 'coastal trials'; field.setSelectionRange(3, 8);
    late.resolve({ vacancies: [kept] });
    await flush();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe('coastal trials');
    expect(field.selectionStart).toBe(3);
    expect(field.selectionEnd).toBe(8);
    expect(view.root.textContent).not.toContain(lead.title);
    expect(calls(view, 'prepare_vacancy_read')).toHaveLength(0);
  });
});

it('keeps the complete chosen location readable beside the native control before review', async () => {
  const view = setup(); await flush();
  view.button('Open Panta search').click();
  const location = view.root.querySelector<HTMLSelectElement>('[name=location]')!;
  location.value = 'physical_ch';
  location.dispatchEvent(new Event('change'));
  const label = location.selectedOptions[0].textContent!;
  expect(location.parentElement!.querySelector('p')?.textContent).toContain(label);
  expect(view.root.querySelector('[name=terms]')!.closest('[data-focus-context]')?.textContent).toContain('Role terms');
  expect(calls(view, 'prepare_vacancy_read')).toHaveLength(0);
});

describe('follow-up review in the open search', () => {
  const nextFields = [...fields, { name: 'offset', value: '7' }];
  const nextReview = { ...review, reviewId: 'page:2', operation: 'next_page', fields: nextFields };
  const detailReview = { ...review, reviewId: 'detail:2', operation: 'detail', fields: [{ name: 'id', value: lead.listingId }] };
  const secondAt = '2026-11-29T13:42:00.123456Z';
  const unresolved = { ...lead, listingId: 'unresolved-1', title: 'Unresolved field work' };
  const second = { ...lead, listingId: 'data-46', title: 'New research internship' };
  const initial = { ...page, status: 'partial', unresolved: 1, loaded: 2,
    unresolvedLeads: [{ lead: unresolved, reasons: ['workplace'] }] };

  it('returns from page and detail previews without spending a read and retires the original controls', async () => {
    const view = setup(); view.replies.confirm_vacancy_read = initial; await search(view);
    expect(view.root.textContent).toContain('one remaining distinct operation');
    const oldPageTrigger = view.button('Review next page');
    view.replies.prepare_vacancy_read = nextReview;
    oldPageTrigger.focus(); oldPageTrigger.click(); await flush();
    const oldConfirm = view.button('Read next page with Panta');
    const oldBack = view.button('Back to search results');
    expect(view.root.textContent).toContain('Starting offset7');
    oldBack.click(); await flush();
    expect(document.activeElement).toBe(view.button('Review next page'));
    expect(view.root.textContent).toContain(lead.title);
    expect(view.root.textContent).toContain(unresolved.title);
    view.replies.prepare_vacancy_read = detailReview;
    view.button('Review detail request').click(); await flush();
    oldConfirm.click(); oldBack.click(); oldPageTrigger.click(); await flush();
    expect(view.button('Read details with Panta')).toBeTruthy();
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    expect(calls(view, 'prepare_vacancy_read')).toHaveLength(3);
    expect(calls(view, 'dismiss_vacancy_read')).toEqual([['dismiss_vacancy_read', { input: { goalId: goal, reviewId: nextReview.reviewId } }]]);
    view.button('Back to search results').click(); await flush();
    expect(document.activeElement).toBe(view.button('Review detail request'));
    expect(calls(view, 'dismiss_vacancy_read').at(-1)?.[1]).toEqual({ input: { goalId: goal, reviewId: detailReview.reviewId } });
    view.button('Save with this goal').click(); await flush();
    expect(calls(view, 'keep_goal_vacancy').at(-1)?.[1]).toEqual({ input: { goalId: goal, readId: page.readId, listingId: lead.listingId } });
  });

  it('cancels a pending preview and dismisses its late identifier without stealing the replacement review', async () => {
    const view = setup(); await search(view);
    const slow = deferred();
    view.replies.prepare_vacancy_read = slow.promise;
    view.button('Review next page').click();
    view.button('Back to search results').click();
    view.replies.prepare_vacancy_read = detailReview;
    view.button('Review detail request').click(); await flush();
    const confirm = view.button('Read details with Panta'); confirm.focus();
    slow.resolve(nextReview); await flush();
    expect(document.activeElement).toBe(confirm);
    expect(calls(view, 'dismiss_vacancy_read')).toEqual([['dismiss_vacancy_read', { input: { goalId: goal, reviewId: nextReview.reviewId } }]]);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });

  it('counts completed pages separately from combined observations and uses original read for overlapping rows', async () => {
    const view = setup(); view.replies.confirm_vacancy_read = initial; await search(view);
    view.replies.prepare_vacancy_read = nextReview;
    view.button('Review next page').click(); await flush();
    view.replies.confirm_vacancy_read = { ...page, readId: nextReview.reviewId, receivedAt: secondAt, leads: [{ ...lead, title: 'Later overlapping version' }, second],
      loaded: 2, hasMore: true, canReadNext: false, canReadDetail: false, duplicates: 1 };
    view.button('Read next page with Panta').click(); await flush();
    expect(view.root.textContent).toContain('2 pages read');
    expect(view.root.textContent).toContain('Latest page');
    expect(view.root.textContent).toContain('2 matching leads');
    expect(view.root.textContent).toContain('Panta reported another page');
    expect(view.root.textContent).toContain(lead.title);
    expect(view.root.textContent).not.toContain('Later overlapping version');
    const original = [...view.root.querySelectorAll('article')].find(row => row.textContent?.includes(lead.title))!;
    const added = [...view.root.querySelectorAll('article')].find(row => row.textContent?.includes(second.title))!;
    expect(original.textContent).toContain(at);
    expect(added.textContent).toContain(secondAt);
    expect(view.root.textContent).toContain(unresolved.title);
    [...original.querySelectorAll('button')].find(b => b.textContent === 'Save with this goal')!.click(); await flush();
    expect(calls(view, 'keep_goal_vacancy').at(-1)?.[1]).toEqual({ input: { goalId: goal, readId: page.readId, listingId: lead.listingId } });
    expect(view.root.textContent).not.toContain('Review next page');
  });

  it('keeps the first page and its reported time on a failed second read and returns to the retry control', async () => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = nextReview;
    view.button('Review next page').click(); await flush();
    view.replies.confirm_vacancy_read = { ...page, readId: nextReview.reviewId, status: 'failed', receivedAt: secondAt,
      errorCode: 'timeout', leads: [], canReadNext: false, canReadDetail: false, canRetry: true,
      loaded: null, excluded: null, unresolved: null, duplicates: null };
    view.button('Read next page with Panta').click(); await flush();
    expect(view.root.textContent).toContain('1 page read');
    expect(view.root.textContent).toContain('Latest page');
    expect(view.root.textContent).toContain(at);
    expect(view.root.textContent).toContain(lead.title);
    view.replies.prepare_vacancy_read = { ...nextReview, reviewId: 'retry:2', retry: true };
    view.button('Review retry').click(); await flush();
    view.button('Back to search results').click(); await flush();
    expect(document.activeElement).toBe(view.button('Review retry'));
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(2);
  });
});

describe('open-search review keyboard custody and empty continuation', () => {
  const followUp = { ...review, reviewId: 'page:2', operation: 'next_page', fields: [...fields, { name: 'offset', value: '7' }] };
  function edge(target: HTMLElement, type: 'keydown' | 'keyup', key: string, repeat = false) {
    return target.dispatchEvent(new KeyboardEvent(type, { key, code: key === ' ' ? 'Space' : 'Enter',
      repeat, bubbles: true, cancelable: true }));
  }
  it('describes an empty second page without claiming the earlier search contains no matches', async () => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = followUp;
    view.button('Review next page').click(); await flush();
    view.replies.confirm_vacancy_read = { ...page, readId: followUp.reviewId, status: 'empty', leads: [], loaded: 0,
      hasMore: false, canReadNext: false, canReadDetail: false };
    view.button('Read next page with Panta').click(); await flush();
    expect(view.root.textContent).toContain('No listings returned on the latest page');
    expect(view.root.textContent).not.toContain('No listings returned for this search');
    expect(view.root.textContent).toContain(lead.title);
    expect(view.root.textContent).toContain('2 pages read');
    expect(view.root.textContent).toContain('1 matching lead kept in view');
  });

  it.each(['Enter', ' '])('holds %s through Back restoration and requires a newly pressed key for another review', async key => {
    const view = setup(); await search(view);
    view.replies.prepare_vacancy_read = followUp;
    view.button('Review next page').click(); await flush();
    const back = view.button('Back to search results');
    back.focus();
    expect(edge(back, 'keydown', key)).toBe(true);
    // jsdom does not implement native button activation; represent that
    // activation once, then probe the remainder of the same held press.
    back.click(); await flush();
    const restored = view.button('Review next page');
    expect(document.activeElement).toBe(restored);
    expect(edge(restored, 'keydown', key, true)).toBe(false);
    const released = edge(restored, 'keyup', key);
    if (key === ' ') expect(released).toBe(false);
    expect(calls(view, 'prepare_vacancy_read')).toHaveLength(2);
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
    view.replies.prepare_vacancy_read = { ...followUp, reviewId: 'page:3' };
    expect(edge(restored, 'keydown', key)).toBe(true);
    expect(edge(restored, 'keyup', key)).toBe(true);
    restored.click(); await flush();
    expect(view.button('Read next page with Panta')).toBeTruthy();
    expect(calls(view, 'prepare_vacancy_read')).toHaveLength(3);
  });

  it('does not focus the new review if the waiting reader moved to a different workspace control', async () => {
    const view = setup(); await search(view);
    const slow = deferred(); view.replies.prepare_vacancy_read = slow.promise;
    view.button('Review next page').click();
    const outside = document.body.appendChild(document.createElement('button'));
    outside.textContent = 'Other workspace action'; outside.focus();
    slow.resolve(followUp); await flush();
    expect(document.activeElement).toBe(outside);
    expect(view.button('Read next page with Panta')).toBeTruthy();
    expect(calls(view, 'confirm_vacancy_read')).toHaveLength(1);
  });
});

describe('physical Tab reveal for open-search actions', () => {
  function tabTo(target: HTMLElement) {
    document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Tab', code: 'Tab', bubbles: true, cancelable: true,
    }));
    target.focus();
    target.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
  }
  function clipped(button: HTMLButtonElement) {
    // Set the measured longhands explicitly in the DOM test environment.
    button.style.outlineWidth = '3px';
    button.style.outlineStyle = 'solid';
    button.style.outlineOffset = '3px';
    expect(getComputedStyle(button).outlineWidth).toBe('3px');
    expect(getComputedStyle(button).outlineOffset).toBe('3px');
    vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(
      new DOMRect(30, window.innerHeight - 51, 200, 48));
  }
  it('reveals the full ring after native Tab without replacing or refocusing the action', async () => {
    const view = setup(); await search(view);
    const next = view.button('Review next page');
    clipped(next);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const queue: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { queue.push(callback); return queue.length; });
    tabTo(next);
    expect(document.activeElement).toBe(next);
    expect(queue.length).toBeGreaterThanOrEqual(1);
    expect(scroll).not.toHaveBeenCalled();
    for (const callback of queue.splice(0)) callback(0);
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 7, behavior: 'instant' });
    expect(document.activeElement).toBe(next);
    expect(calls(view, 'prepare_vacancy_read')).toHaveLength(1);
  });

  it.each(['outside', 'wheel', 'visible'])('does not reposition a later %s reading choice', async scenario => {
    const view = setup(); await search(view);
    const next = view.button('Review next page');
    if (scenario !== 'visible') clipped(next);
    else vi.spyOn(next, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, 50, 200, 48));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const queue: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { queue.push(callback); return queue.length; });
    let outside: HTMLButtonElement | undefined;
    tabTo(next);
    if (scenario === 'outside') {
      outside = document.body.appendChild(document.createElement('button'));
      outside.focus();
    } else if (scenario === 'wheel') {
      next.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 100 }));
    }
    for (const callback of queue.splice(0)) callback(0);
    expect(scroll).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(outside ?? next);
  });
});
