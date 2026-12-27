// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { RetainedSearchEntry, type RetainedHeader } from './retained-search-entry';
import { createRetainedSearchRequests, type RetainedFirst, type RetainedResult, type RetainedSearchRequests } from './retained-search-requests';
import type { RetainedSearchActions } from './retained-search-actions';
import type { RetainedDestinationChecks } from './retained-destination-checks';
import { briefFields, createVacancyAdapter, type VacancyBrief } from './vacancy-reads';
import { mountVacancySearch } from './vacancy-search';

const id = (n: number) => '87000000-0000-4000-8000-' + String(n).padStart(12, '0');
const consent = id(2), collection = id(3);
const brief: VacancyBrief = { terms: 'water engineer', canton: 'ZH', location: 'physical_ch', internshipOnly: true };
const selection = { collection, originalRead: consent };
const header: RetainedHeader = {
  ...selection, briefId: id(4), created: Date.UTC(2026, 8, 24, 10, 0),
  brief: { ...brief, location: 'physical' },
};
const grant = { consent, collection, brief, fields: briefFields(brief) };
const receivedAt = '2026-09-24T10:01:00Z';
const observedMs = String(Date.parse(receivedAt));
const source = { postingId: 'original', sourceId: null, sourceName: 'River Works', sourceKind: null,
  sourceUrl: 'https://river.example/jobs/32', linkStatus: 'https' as const, availability: 'unknown' as const,
  freshness: null, observedOpenAt: null, verifiedOpenAt: null, lastSeenAt: null, publishedAt: null,
  active: null, sourceEnabled: true };
const lead = { listingId: 'original-32', title: 'Water engineer', employer: 'River Works',
  locationClass: 'physical_ch', locationText: 'Zürich', employmentType: 'internship', sources: [source],
  matchedLocation: { canton: 'ZH', basis: 'observation', sourceId: 'original', sourceJobId: 'original-32',
    sourceUrl: source.sourceUrl, locationText: null }, jobUrl: 'https://river.example/jobs/32' };
const page: RetainedResult = {
  status: 'page', observedMs, receivedAt, snapshotAt: null, interpretedTerms: ['water', 'engineer'],
  echoedQuery: brief.terms, queryTruncated: false, interpretationChanged: false,
  disposition: 'partial', loaded: 5, matched: 1, unresolved: 2, excluded: 1, duplicates: 1, hasMore: true,
  leads: [lead], unresolvedLeads: [{ lead: { ...lead, listingId: 'other-33', employer: 'Hill Works',
    sources: [{ ...source, sourceName: 'Hill Works', sourceUrl: 'https://hill.example/jobs/33' }],
    jobUrl: null, locationClass: 'unknown', matchedLocation: null }, reasons: ['workplace', 'region'] }],
};
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
const areas = ['Direct', 'Agent'] as const;
const close: (() => void)[] = [];

afterEach(() => {
  for (const dispose of close.splice(0)) dispose();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function mounted(area: typeof areas[number], override: Partial<RetainedSearchRequests> = {}, rowActions?: RetainedSearchActions,
  destinationChecks?: RetainedDestinationChecks) {
  const ordinary = vi.fn(async (command: string) => {
    if (command === 'list_goal_vacancies') return { vacancies: [] };
    if (command === 'prepare_vacancy_read') return {
      reviewId: id(30), goalId: id(1), provider: 'Panta', operation: 'search', retry: false, fields: briefFields(brief),
    };
    return true;
  });
  const api: RetainedSearchRequests = {
    history: async () => 'protected', review: async () => grant, list: async () => [header],
    open: async () => ({ header, result: page }), dismiss: async () => {}, confirm: async () => 'settled', ...override,
  };
  const tracked = {
    history: vi.fn(api.history), review: vi.fn(api.review), list: vi.fn(api.list),
    open: vi.fn(api.open), dismiss: vi.fn(api.dismiss), confirm: vi.fn(api.confirm),
  };
  const host = document.createElement('div');
  document.body.append(host);
  const entry = new RetainedSearchEntry(async () => null, id(1), Promise.resolve(id(77)));
  const agent = area === 'Agent' ? { initial: 'brief' as const, onUseSaved: vi.fn() } : undefined;
  const screen = mountVacancySearch(host, id(1), createVacancyAdapter(ordinary), agent, undefined, entry,
    { requests: tracked, rowActions, destinationChecks, goalTitle: 'A new role by the river' });
  close.push(screen.dispose);
  const visible = (el: HTMLElement) => !el.closest('[hidden]');
  const buttons = (name: string) => [...host.querySelectorAll('button')].filter(el => visible(el) && el.textContent === name);
  const button = (name: string) => {
    const matches = buttons(name);
    expect(matches, name).toHaveLength(1);
    return matches[0]!;
  };
  const press = (name: string) => { const item = button(name); item.focus(); item.click(); return item; };
  const opt = () => host.querySelector<HTMLInputElement>('input[name="retain"]');
  async function start() {
    if (!agent) press('Open Panta search');
    await flush();
    host.querySelector<HTMLInputElement>('[name=terms]')!.value = brief.terms;
    host.querySelector<HTMLSelectElement>('[name=canton]')!.value = 'ZH';
    host.querySelector<HTMLSelectElement>('[name=location]')!.value = 'physical_ch';
    host.querySelector<HTMLInputElement>('input[type=checkbox]:not([name=retain])')!.checked = true;
  }
  async function review() {
    await start();
    expect(opt()?.checked).toBe(false);
    opt()!.click();
    press('Review search');
    await flush();
  }
  const mainText = () => [...host.querySelectorAll<HTMLElement>('.retained-search-view')].filter(visible)
    .map(item => item.textContent).join('');
  return { ...tracked, ...screen, host, ordinary, button, buttons, press, opt, start, preview: review, mainText };
}

function explicitChoice(host: HTMLElement, name: string) {
  const labels = [...host.querySelectorAll('label')].filter(label => label.textContent?.trim() === name);
  expect(labels, name).toHaveLength(1);
  const label = labels[0]!;
  const input = label.control;
  expect(input).toBeInstanceOf(HTMLInputElement);
  if (!(input instanceof HTMLInputElement)) throw new Error('Missing checkbox for ' + name);
  expect(input.type).toBe('checkbox');
  expect(input.id).not.toBe('');
  expect(label.htmlFor).toBe(input.id);
  expect(label.parentElement).toBe(input.parentElement);
  expect(label.querySelector('input, button, select, textarea, a[href]')).toBeNull();
  expect([...(input.labels ?? [])]).toEqual([label]);
  expect(host.contains(input)).toBe(true);
  return { label, input, row: label.parentElement! };
}

function choicePolicy(input: HTMLInputElement) {
  const id = input.getAttribute('aria-describedby');
  expect(id).toBeTruthy();
  const matches = [...input.ownerDocument.querySelectorAll<HTMLElement>('[id]')].filter(node => node.id === id);
  expect(matches).toHaveLength(1);
  expect(matches[0]!.closest('[hidden], [inert]')).toBeNull();
  return matches[0]!;
}

describe.each(areas)('Keep this search in %s', area => {
  it('operates each visible label independently across pending history and review', async () => {
    let finish!: (value: 'protected') => void;
    const history = new Promise<'protected'>(resolve => { finish = resolve; });
    const v = mounted(area, { history: () => history });
    if (area === 'Direct') v.press('Open Panta search');
    await flush();
    const filter = explicitChoice(v.host, 'Internships only');
    const keep = explicitChoice(v.host, 'Keep this search on this device');
    const policy = choicePolicy(keep.input);
    expect(filter.input.id).not.toBe(keep.input.id);
    expect(filter.label.closest('[hidden], [inert]')).toBeNull();
    expect(filter.input.disabled).toBe(false);
    expect(keep.row.closest('[hidden], [inert]')).not.toBeNull();
    expect(keep.input.disabled).toBe(true);
    expect(keep.input.checked).toBe(false);
    expect(policy.textContent).toMatch(/checking whether searches can be kept/i);
    expect(keep.row.contains(policy)).toBe(false);
    filter.input.focus();
    keep.input.focus();
    keep.label.click();
    expect(document.activeElement).toBe(filter.input);
    expect(keep.input.checked).toBe(false);
    expect(filter.input.checked).toBe(false);
    filter.label.click();
    expect(filter.input.checked).toBe(true);
    expect(keep.input.checked).toBe(false);
    finish('protected');
    await flush();

    expect(document.activeElement).toBe(filter.input);
    expect(keep.row.closest('[hidden], [inert]')).toBeNull();
    expect(keep.input.disabled).toBe(false);
    expect(choicePolicy(keep.input)).toBe(policy);
    expect(policy.textContent).toMatch(/keep the terms, filters and results/i);
    keep.label.click();
    expect([filter.input.checked, keep.input.checked]).toEqual([true, true]);
    filter.label.click();
    expect([filter.input.checked, keep.input.checked]).toEqual([false, true]);
    filter.label.click();
    expect([filter.input.checked, keep.input.checked]).toEqual([true, true]);
    expect(v.review).not.toHaveBeenCalled();
    expect(v.confirm).not.toHaveBeenCalled();

    v.host.querySelector<HTMLInputElement>('[name=terms]')!.value = brief.terms;
    v.host.querySelector<HTMLSelectElement>('[name=canton]')!.value = 'ZH';
    v.host.querySelector<HTMLSelectElement>('[name=location]')!.value = 'physical_ch';
    v.press('Review search');
    await flush();
    expect(v.review).toHaveBeenCalledExactlyOnceWith(brief);
    expect(v.confirm).not.toHaveBeenCalled();
    expect(v.ordinary.mock.calls.some(([command]) => command === 'prepare_vacancy_read')).toBe(false);
  });

  it('clears consent on reentry and keeps a late eligible response out of an unavailable form', async () => {
    let deliverOld!: (value: 'protected') => void;
    let failCurrent!: (reason: Error) => void;
    const old = new Promise<'protected'>(resolve => { deliverOld = resolve; });
    const unavailable = new Promise<'protected'>((_, reject) => { failCurrent = reject; });
    const v = mounted(area, { history: vi.fn<RetainedSearchRequests['history']>()
      .mockResolvedValueOnce('protected').mockReturnValueOnce(old).mockReturnValueOnce(unavailable) });
    await v.start();
    explicitChoice(v.host, 'Keep this search on this device').label.click();
    expect(v.opt()?.checked).toBe(true);

    v.press('Keep working locally');
    v.press('Open Panta search');
    await flush();
    const retired = explicitChoice(v.host, 'Keep this search on this device');
    expect(retired.input.checked).toBe(false);
    expect(retired.input.disabled).toBe(true);
    v.press('Keep working locally');
    v.press('Open Panta search');
    await flush();
    const current = explicitChoice(v.host, 'Keep this search on this device');
    expect(retired.input.isConnected).toBe(false);
    deliverOld('protected');
    await flush();
    expect(current.row.closest('[hidden], [inert]')).not.toBeNull();
    expect(current.input.disabled).toBe(true);
    expect(current.input.checked).toBe(false);
    expect(choicePolicy(current.input).textContent).toMatch(/checking whether searches can be kept/i);

    failCurrent(Error('History unavailable'));
    await flush();
    expect(current.row.closest('[hidden], [inert]')).not.toBeNull();
    expect(current.input.disabled).toBe(true);
    expect(choicePolicy(current.input).textContent).toMatch(/could not check search history/i);
    const filter = explicitChoice(v.host, 'Internships only');
    expect(filter.input.checked).toBe(false);
    filter.label.click();
    expect(filter.input.checked).toBe(true);
    expect(current.input.checked).toBe(false);
    expect(v.review).not.toHaveBeenCalled();
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('explains first use before consent and leaves an unchecked request ordinary', async () => {
    const v = mounted(area, { history: async () => 'fresh' });
    await v.start();
    expect(v.host.textContent).toContain('Keep this search on this device');
    expect(v.host.textContent).toMatch(/older versions/i);
    expect(v.host.textContent).toMatch(/upgrade/i);
    expect(v.opt()?.checked).toBe(false);
    v.press('Review search');
    await flush();
    expect(v.ordinary.mock.calls.some(([command]) => command === 'prepare_vacancy_read')).toBe(true);
    expect(v.review).not.toHaveBeenCalled();
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it.each(['ordinary', 'unavailable'] as const)('leaves normal search available for %s history', async kind => {
    const v = mounted(area, { history: async () => {
      if (kind === 'unavailable') throw new Error('inaccessible');
      return kind;
    } });
    await v.start();
    expect(v.opt()?.disabled ?? true).toBe(true);
    expect(v.host.textContent).toMatch(kind === 'ordinary' ? /upgrade/i : /could not check/i);
    v.press('Review search');
    await flush();
    expect(v.ordinary.mock.calls.some(([command]) => command === 'prepare_vacancy_read')).toBe(true);
    expect(v.review).not.toHaveBeenCalled();
  });

  it('edits the original terms, retires only that consent and never confirms by accident', async () => {
    const v = mounted(area);
    await v.preview();
    expect(v.review).toHaveBeenCalledExactlyOnceWith(brief);
    expect(v.mainText()).toContain('A new role by the river');
    expect(v.mainText()).toMatch(/only on this device/i);
    expect(v.mainText()).toContain('Physical workplace in Switzerland');
    expect(v.mainText()).toContain('water engineer');
    const obsolete = v.button('Search with Panta');
    v.press('Edit search');
    obsolete.click();
    await flush();
    expect(v.dismiss).toHaveBeenCalledExactlyOnceWith(consent);
    expect(v.host.querySelector<HTMLInputElement>('[name=terms]')?.value).toBe(brief.terms);
    expect(v.confirm).not.toHaveBeenCalled();
    expect(v.ordinary.mock.calls.every(([command]) => command === 'list_goal_vacancies')).toBe(true);
  });

  it('checks one exact result after a lost reply and keeps historical links inert', async () => {
    const v = mounted(area, { confirm: async () => { throw new Error('no reply'); } });
    await v.preview();
    const confirm = v.press('Search with Panta');
    confirm.click();
    await flush();
    expect(v.confirm).toHaveBeenCalledExactlyOnceWith(consent);
    expect(v.open).toHaveBeenCalledExactlyOnceWith(selection);
    expect(v.mainText()).toContain('River Works');
    expect(v.mainText()).toContain('Hill Works');
    expect(v.mainText()).toMatch(/workplace evidence/i);
    expect(v.mainText()).toMatch(/another page/i);
    expect(v.host.querySelector('.retained-search-view a')).toBeNull();
    expect(v.ordinary.mock.calls.every(([command]) => command === 'list_goal_vacancies')).toBe(true);
  });

  it('returns to the same entry in a list of matching titles without erasing the unfinished search', async () => {
    const peer = { ...header, collection: id(5), originalRead: id(6), created: header.created + 1 };
    const v = mounted(area, { list: async () => [peer, header] });
    await v.start();
    const terms = v.host.querySelector<HTMLInputElement>('[name=terms]')!;
    terms.value = 'water engineer in Basel';
    terms.setSelectionRange(3, 8, 'backward');
    const canton = v.host.querySelector<HTMLSelectElement>('[name=canton]')!;
    canton.value = 'BS';
    const location = v.host.querySelector<HTMLSelectElement>('[name=location]')!;
    location.value = 'remote_ch_eligible';
    v.opt()!.click();
    const shelf = v.press('Retained Panta searches');
    await flush();
    const items = v.buttons('Open search');
    expect(items).toHaveLength(2);
    expect(items[0]!.getAttribute('aria-label')).not.toBe(items[1]!.getAttribute('aria-label'));
    items[1]!.focus();
    items[1]!.click();
    await flush();
    expect(v.open).toHaveBeenCalledExactlyOnceWith(selection);
    v.press('Back to retained searches');
    expect(document.activeElement).toBe(items[1]);
    v.press('Back to search');
    expect(document.activeElement).toBe(shelf);
    expect(v.host.querySelector('[name=terms]')).toBe(terms);
    expect([terms.value, terms.selectionStart, terms.selectionEnd, terms.selectionDirection])
      .toEqual(['water engineer in Basel', 3, 8, 'backward']);
    expect([canton.value, location.value, v.opt()?.checked]).toEqual(['BS', 'remote_ch_eligible', true]);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it.each<[RetainedResult, RegExp]>([
    [{ status: 'unresolvedDebit' }, /whether it was sent is unknown/i],
    [{ status: 'withdrawn', observedMs }, /withdrawn before sending/i],
    [{ status: 'transportFailure', reason: 'timeout', observedMs, wait: { kind: 'until', deadlineMs: String(Number(observedMs) + 10_001) } }, /handed off for sending/i],
    [{ status: 'responseFailure', reason: 'rateLimited', observedMs, wait: { kind: 'until', deadlineMs: String(Number(observedMs) + 60_001) } },
      /rate limit/i],
  ])('keeps charged read outcomes separate and performs local Check only', async (result, words) => {
    const v = mounted(area, { open: async () => ({ header, result }) });
    await v.preview();
    v.press('Search with Panta');
    await flush();
    expect(v.mainText()).toMatch(words);
    if (result.status === 'transportFailure') expect(v.mainText()).toContain('10:01:10.001');
    const notice = v.host.querySelector('.vacancy-notice[role=status]')!;
    expect(notice.textContent).toContain(collection);
    expect(notice.textContent).toMatch(words);
    expect(v.mainText()).not.toContain('No matches');
    v.press('Check page 1 result');
    await flush();
    expect(v.open).toHaveBeenCalledTimes(2);
    expect(document.activeElement?.textContent ?? '').not.toMatch(words);
    expect(v.mainText().match(new RegExp(words.source, 'ig'))).toHaveLength(1);
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.host.querySelectorAll('.vacancy-notice[role=status]')).toHaveLength(1);
  });

  it('rejects a crossed collection instead of presenting it or offering another send', async () => {
    const v = mounted(area, { open: async () => ({ header: { ...header, collection: id(7) }, result: page }) });
    await v.preview();
    v.press('Search with Panta');
    await flush();
    expect(v.mainText()).toMatch(/could not verify/i);
    expect(v.mainText()).not.toContain('River Works');
    expect(v.buttons('Search with Panta')).toHaveLength(0);
    expect(v.confirm).toHaveBeenCalledTimes(1);
  });

  it('joins the native field and result decoder to the mounted consent', async () => {
    const native = vi.fn(async (command: string) => {
      if (command === 'probe_retained_panta_history') return 'protected';
      if (command === 'review_retained_panta_first') return { ...grant, brief: header.brief };
      if (command === 'confirm_retained_panta_first') return 'uncertain';
      if (command === 'open_retained_panta_first') {
        const { created, ...identity } = header;
        return { header: { ...identity, createdMs: String(created) }, result: page };
      }
      throw new Error('unexpected command');
    });
    const entry = new RetainedSearchEntry(native, id(1), Promise.resolve(id(77)));
    const v = mounted(area, createRetainedSearchRequests(entry, native));
    await v.preview();
    expect(v.mainText()).toContain('GET request to https://withpanta.com/api/v1/jobs');
    v.press('Search with Panta');
    await flush();
    await flush();
    expect(v.mainText()).toContain('River Works');
    expect(v.mainText()).toContain('Snapshot time unknown');
    expect(v.mainText()).toContain('Hill Works');
    expect(v.mainText()).toMatch(/1 unresolved without enough detail/);
    expect(native.mock.calls.map(([command]) => command)).toEqual([
      'probe_retained_panta_history', 'review_retained_panta_first', 'confirm_retained_panta_first', 'open_retained_panta_first',
    ]);
  });

  it('keeps a late review off the restored form and retires only that choice', async () => {
    let finish!: (value: typeof grant) => void;
    const pending = new Promise<typeof grant>(resolve => { finish = resolve; });
    const v = mounted(area, { review: () => pending });
    await v.preview();
    v.press('Back to search');
    const terms = v.host.querySelector<HTMLInputElement>('[name=terms]')!;
    terms.value = 'architect';
    terms.focus();
    terms.setSelectionRange(2, 5);
    finish(grant);
    await flush();
    expect(document.activeElement).toBe(terms);
    expect([terms.value, terms.selectionStart, terms.selectionEnd]).toEqual(['architect', 2, 5]);
    expect(v.buttons('Search with Panta')).toHaveLength(0);
    expect(v.dismiss).toHaveBeenCalledExactlyOnceWith(consent);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('refuses to confirm a review whose local filter changed', async () => {
    const v = mounted(area, { review: async () => ({ ...grant, brief: { ...brief, location: null } }) });
    await v.preview();
    expect(v.buttons('Search with Panta')).toHaveLength(0);
    expect(v.dismiss).toHaveBeenCalledExactlyOnceWith(consent);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('checks a missing acknowledgement once more and reports a verified empty page', async () => {
    const first = { header, result: { status: 'unresolvedDebit' } as const };
    const empty = { ...page, disposition: 'empty' as const, loaded: 0, matched: 0, unresolved: 0, excluded: 0,
      duplicates: 0, leads: [], unresolvedLeads: [], hasMore: false };
    let reads = 0;
    const v = mounted(area, { confirm: async () => 'uncertain',
      open: async () => ++reads === 1 ? first : { header, result: empty } });
    await v.preview();
    v.press('Search with Panta');
    await flush();
    expect(v.mainText()).toMatch(/whether it was sent is unknown/i);
    const check = v.press('Check page 1 result');
    check.click();
    await flush();
    expect(v.mainText()).toMatch(/returned no listings on page 1/i);
    expect(v.open.mock.calls).toEqual([[selection], [selection]]);
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.buttons('Check page 1 result')).toHaveLength(0);
  });

  it('keeps a pending send bound to the departed view', async () => {
    let finish!: (value: 'settled') => void;
    const pending = new Promise<'settled'>(resolve => { finish = resolve; });
    const v = mounted(area, { confirm: () => pending });
    await v.preview();
    const send = v.press('Search with Panta');
    send.click();
    v.press('Back to search');
    finish('settled');
    await flush();
    expect(v.confirm).toHaveBeenCalledExactlyOnceWith(consent);
    expect(v.open).not.toHaveBeenCalled();
    expect(v.dismiss).not.toHaveBeenCalled();
    expect(v.mainText()).toBe('');
    expect(v.opt()?.checked).toBe(false);
  });


  function withActions(overrides: Partial<RetainedSearchActions> = {}, records = [header],
    destinationChecks?: RetainedDestinationChecks) {
    const handle = id(52), operation = id(53);
    const save = { kind: 'saveMatch' as const, listingId: lead.listingId, operation: id(54) };
    const keep = { kind: 'keepSource' as const, listingId: 'other-33', operation: id(55) };
    const displayed = { header, result: page, display: handle, canForget: true, actions: [save, keep] };
    const api: RetainedSearchActions = {
      display: async () => displayed, dismiss: async () => {},
      keep: async (_, action) => action.kind === 'saveMatch' ? 'saved' : 'sourceKept',
      reviewForget: async () => ({ operation, goalTitle: 'A new role by the river', brief: header.brief,
        scope: { ...selection, pages: 1 } }),
      cancelForget: async () => {}, confirmForget: async () => 'confirmed', checkForget: async () => 'confirmed',
      ...overrides,
    };
    const rowActions = { display: vi.fn(api.display), dismiss: vi.fn(api.dismiss), keep: vi.fn(api.keep),
      reviewForget: vi.fn(api.reviewForget), cancelForget: vi.fn(api.cancelForget),
      confirmForget: vi.fn(api.confirmForget), checkForget: vi.fn(api.checkForget) };
    const v = mounted(area, { list: async () => records }, rowActions, destinationChecks);
    const openOriginal = async () => {
      v.press('Retained Panta searches');
      await flush();
      const items = v.buttons('Open search');
      items[0]!.focus();
      items[0]!.click();
      await flush();
      return items;
    };
    return { v, rowActions, handle, operation, openOriginal, displayed, save, keep };
  }

  it('names each result from its own title on first read and deliberate reopen', async () => {
    const { v, rowActions } = withActions();
    const titles = () => {
      const articles = [...v.host.querySelectorAll<HTMLElement>('article.retained-listing')];
      expect(articles).toHaveLength(2);
      const headings = articles.map((article, index) => {
        const heading = article.querySelector(':scope > h4')!;
        expect(heading.textContent).toBe('Water engineer');
        expect(heading.closest('[hidden], [inert]')).toBeNull();
        expect(article.textContent).toContain(index === 0 ? 'River Works' : 'Hill Works');
        expect(heading.id).not.toBe('');
        expect(heading.id).not.toMatch(/Water|engineer|Works|original|other|87000000/i);
        expect(article.getAttribute('aria-labelledby')).toBe(heading.id);
        expect(document.getElementById(heading.id)).toBe(heading);
        expect([...document.querySelectorAll('[id]')].filter(node => node.id === heading.id)).toEqual([heading]);
        expect(article.hasAttribute('tabindex')).toBe(false);
        return heading;
      });
      expect(headings[0]!.id).not.toBe(headings[1]!.id);
      return headings;
    };

    await v.preview();
    v.press('Search with Panta');
    await flush();
    const first = titles();
    expect(rowActions.display).not.toHaveBeenCalled();
    expect(v.buttons('Save with this goal')).toHaveLength(0);
    v.press('Open retained search');
    await flush();
    const [match, source] = titles();
    expect(first.every(heading => !heading.isConnected)).toBe(true);
    expect(v.button('Save with this goal').closest('article')).toBe(match!.parentElement);
    expect(v.button('Keep source to verify').closest('article')).toBe(source!.parentElement);
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(rowActions.display).toHaveBeenCalledExactlyOnceWith(selection);
    expect(rowActions.keep).not.toHaveBeenCalled();
  });

  it('uses deliberate Open for each exact row, keeping source verification distinct from Save', async () => {
    const { v, rowActions, handle, openOriginal, save, keep } = withActions();
    const [opening] = await openOriginal();
    expect(rowActions.display).toHaveBeenCalledExactlyOnceWith(selection);
    expect(v.open).not.toHaveBeenCalled();
    const match = v.button('Save with this goal'), pending = v.button('Keep source to verify');
    expect(match.closest('article')?.textContent).toContain('River Works');
    expect(pending.closest('article')?.textContent).toContain('Hill Works');
    expect(match.closest('article')?.textContent).not.toContain('Keep source to verify');
    expect(v.mainText()).toMatch(/check.*after.*forget/i);
    const heldEnter = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    match.dispatchEvent(heldEnter);
    expect(heldEnter.defaultPrevented).toBe(true);
    match.focus();
    match.click();
    match.click();
    await flush();
    expect(match.closest('article')?.textContent).toMatch(/saved with this goal/i);
    expect(document.activeElement).toBe(match);
    pending.click();
    await flush();
    expect(pending.closest('article')?.textContent).toMatch(/kept.*verify/i);
    expect(rowActions.keep.mock.calls).toEqual([[handle, save], [handle, keep]]);
    v.press('Back to retained searches');
    await flush();
    expect(rowActions.dismiss).toHaveBeenCalledExactlyOnceWith(handle);
    expect(document.activeElement).toBe(opening);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('does not turn a lost Save reply into a retry or a verified vacancy', async () => {
    const { v, rowActions, openOriginal } = withActions({ keep: async () => { throw new Error('lost'); } });
    await openOriginal();
    const save = v.press('Save with this goal');
    await flush();
    expect(save.closest('article')?.textContent).toMatch(/could not confirm/i);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    save.click();
    expect(rowActions.keep).toHaveBeenCalledTimes(1);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('does not mint row actions during a passive check after confirmation', async () => {
    const { v, rowActions } = withActions();
    await v.preview();
    v.press('Search with Panta');
    await flush();
    expect(v.open).toHaveBeenCalledExactlyOnceWith(selection);
    expect(v.buttons('Save with this goal')).toHaveLength(0);
    expect(rowActions.display).not.toHaveBeenCalled();
    v.press('Open retained search');
    await flush();
    expect(rowActions.display).toHaveBeenCalledExactlyOnceWith(selection);
    expect(v.button('Save with this goal')).toBeTruthy();
    expect(v.confirm).toHaveBeenCalledTimes(1);
  });

  it('refuses a disputed display without making a passive request or a second choice', async () => {
    const { v, rowActions, openOriginal } = withActions({ display: async () => { throw new Error('unavailable'); } });
    await openOriginal();
    expect(v.mainText()).toMatch(/could not verify/i);
    expect(rowActions.keep).not.toHaveBeenCalled();
    expect(v.open).not.toHaveBeenCalled();
    expect(v.buttons('Check page 1 result')).toHaveLength(0);
    expect(v.buttons('Forget retained search')).toHaveLength(0);
  });

  it('blocks writes during removal and restores the original action after cancellation', async () => {
    const { v, rowActions, handle, operation, openOriginal } = withActions();
    await openOriginal();
    const save = v.button('Save with this goal');
    const trigger = v.press('Forget retained search');
    save.click();
    await flush();
    expect(v.mainText()).toContain('Only page 1');
    expect(rowActions.keep).not.toHaveBeenCalled();
    expect(rowActions.reviewForget).toHaveBeenCalledExactlyOnceWith(handle);
    v.press('Cancel');
    await flush();
    expect(rowActions.cancelForget).toHaveBeenCalledExactlyOnceWith(handle, operation);
    expect(document.activeElement).toBe(trigger);
    save.click();
    await flush();
    expect(rowActions.keep).toHaveBeenCalledTimes(1);
    expect(rowActions.confirmForget).not.toHaveBeenCalled();
  });

  it('purges the exact display and its original card before an uncertain removal and returns to the next row', async () => {
    const peer = { ...header, collection: id(8), originalRead: id(9), created: header.created + 1 };
    const { v, rowActions, handle, operation, openOriginal } = withActions({ confirmForget: async () => 'uncertain' },
      [header, peer]);
    const [first, second] = await openOriginal();
    const stale = v.button('Keep source to verify');
    v.press('Forget retained search');
    await flush();
    const remove = v.press('Confirm removal');
    expect(first?.isConnected).toBe(false);
    expect(second?.isConnected).toBe(true);
    expect(v.mainText()).not.toContain('River Works');
    remove.click();
    stale.click();
    await flush();
    expect(rowActions.confirmForget).toHaveBeenCalledExactlyOnceWith(handle, operation);
    expect(rowActions.keep).not.toHaveBeenCalled();
    v.press('Check removal');
    await flush();
    expect(rowActions.checkForget).toHaveBeenCalledExactlyOnceWith({ ...selection, operation });
    expect(v.buttons('Open search')).toEqual([second]);
    expect(document.activeElement).toBe(second);
    expect(rowActions.dismiss).not.toHaveBeenCalled();
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it('keeps an uncertain removal check local after a deliberate return to the shelf', async () => {
    const { v, rowActions, operation, openOriginal } = withActions({ confirmForget: async () => 'uncertain' });
    await openOriginal();
    v.press('Forget retained search');
    await flush();
    v.press('Confirm removal');
    await flush();
    v.press('Back to retained searches');
    expect(v.buttons('Open search')).toHaveLength(0);
    expect(v.mainText()).not.toContain('water engineer');
    v.press('Check removal');
    await flush();
    expect(rowActions.checkForget).toHaveBeenCalledExactlyOnceWith({ ...selection, operation });
    expect(v.buttons('Check removal')).toHaveLength(0);
    expect(v.mainText()).toMatch(/No searches kept/i);
    expect(document.activeElement?.textContent).toBe('Retained Panta searches');
  });

  it('preserves a pending removal Check when the reopened shelf finishes loading', async () => {
    const peer = { ...header, collection: id(8), originalRead: id(9), created: header.created + 1 };
    const { v, rowActions, operation, openOriginal } = withActions({ confirmForget: async () => 'uncertain' });
    let finishList!: (records: RetainedHeader[]) => void;
    const pendingList = new Promise<RetainedHeader[]>(resolve => { finishList = resolve; });
    let finishCheck!: (status: 'confirmed') => void;
    const pendingCheck = new Promise<'confirmed'>(resolve => { finishCheck = resolve; });
    rowActions.checkForget.mockReturnValueOnce(pendingCheck);

    await openOriginal();
    v.press('Forget retained search');
    await flush();
    v.press('Confirm removal');
    await flush();
    v.press('Back to retained searches');
    v.press('Back to search');
    v.list.mockReturnValueOnce(pendingList);
    v.press('Retained Panta searches');
    const notice = v.host.querySelector('.vacancy-notice[role=status]')!;
    const control = v.press('Check removal');
    expect(notice.textContent).toBe('Checking removal on this device…');

    finishList([header, peer]);
    await flush();
    expect(v.button('Open search').getAttribute('aria-label')).toContain(peer.collection);
    expect(notice.textContent).toBe('Checking removal on this device…');
    expect(document.activeElement).toBe(control);
    finishCheck('confirmed');
    await flush();
    expect(notice.textContent).toBe('Retained search removed.');
    expect(rowActions.checkForget).toHaveBeenCalledExactlyOnceWith({ ...selection, operation });
    expect(v.buttons('Check removal')).toHaveLength(0);
  });

  it.each(['removal', 'saved item', 'acknowledgement', 'review'] as const)(
    'keeps the newer %s announcement and both results visible', async latest => {
      const match = id(86);
      const consent = id(87);
      let finishRemoval!: (value: 'confirmed') => void;
      const removal = new Promise<'confirmed'>(resolve => { finishRemoval = resolve; });
      let finishMatch!: (value: 'saved') => void;
      const saved = new Promise<'saved'>(resolve => { finishMatch = resolve; });
      let finishAck!: () => void;
      const ack = new Promise<void>(resolve => { finishAck = resolve; });
      const checks: RetainedDestinationChecks = {
        list: vi.fn<RetainedDestinationChecks['list']>().mockResolvedValue([{ operation: match, kind: 'saveMatch' }]),
        check: vi.fn<RetainedDestinationChecks['check']>(() =>
          latest === 'acknowledgement' || latest === 'review' ? Promise.resolve('saved') : saved),
        review: vi.fn<RetainedDestinationChecks['review']>().mockResolvedValue({ operation: match, consent, status: 'saved' }),
        ack: vi.fn(() => ack), cancel: vi.fn(async () => {}),
      };
      const { v, rowActions, operation, openOriginal } = withActions({
        confirmForget: async () => 'uncertain', checkForget: () => removal,
      }, [header], checks);
      await openOriginal();
      v.press('Forget retained search');
      await flush();
      v.press('Confirm removal');
      await flush();
      v.press('Back to retained searches');
      v.press('Check saved items');
      await flush();
      if (latest === 'acknowledgement' || latest === 'review') {
        v.press('Check');
        await flush();
        if (latest === 'acknowledgement') {
          v.press('Remove check reference');
          await flush();
        }
      } else if (latest === 'removal') v.press('Check');

      v.press('Check removal');
      if (latest === 'review') v.press('Remove check reference');
      if (latest === 'saved item') v.press('Check');
      if (latest === 'acknowledgement') v.press('Confirm removal of check reference');
      if (latest === 'removal') finishRemoval('confirmed');
      else if (latest === 'saved item') finishMatch('saved');
      else if (latest === 'acknowledgement') finishAck();
      await flush();
      const notice = v.host.querySelector('.vacancy-notice[role=status]')!;
      const announcement = notice.textContent;
      const focus = document.activeElement;
      expect(announcement).toContain(latest === 'removal' ? 'Retained search removed.' :
        latest === 'saved item' ? 'currently saved' : latest === 'review' ? 'Review the check reference' : 'Check reference removed.');
      if (latest === 'removal') finishMatch('saved');
      else finishRemoval('confirmed');
      await flush();
      expect(notice.textContent).toBe(announcement);
      expect(document.activeElement).toBe(focus);
      expect(v.host.querySelector('.retained-receipts')?.textContent).toContain(operation);
      expect(v.host.querySelector('.retained-receipts')?.textContent).toContain('Retained search removed.');
      const itemStatus = v.host.querySelector('.retained-destinations')?.textContent;
      if (latest === 'acknowledgement') expect(itemStatus).not.toContain(match);
      else expect(itemStatus).toContain(match);
      expect(itemStatus).toContain(latest === 'acknowledgement' ? 'Check reference removed.' : 'currently saved');
      expect(rowActions.checkForget).toHaveBeenCalledExactlyOnceWith({ ...selection, operation });
      expect(checks.check).toHaveBeenCalledExactlyOnceWith(match);
      if (latest === 'review') {
        v.press('Check saved items');
        await flush();
        expect(notice.textContent).toBe('');
      }
    },
  );

  it('settles the first removal if focus moves to another receipt while the check is pending', async () => {
    const peer = { ...header, collection: id(8), originalRead: id(9), created: header.created + 1 };
    const { v, rowActions, displayed, operation, openOriginal } = withActions({ confirmForget: async () => 'uncertain' },
      [header, peer]);
    let finish!: (value: 'confirmed') => void;
    const pending = new Promise<'confirmed'>(resolve => { finish = resolve; });
    rowActions.checkForget.mockImplementationOnce(() => pending);
    await openOriginal();
    async function remove() {
      v.press('Forget retained search');
      await flush();
      v.press('Confirm removal');
      await flush();
      v.press('Back to retained searches');
    }
    await remove();
    rowActions.display.mockResolvedValueOnce({ ...displayed, display: id(61), header: peer });
    rowActions.reviewForget.mockResolvedValueOnce({ operation: id(62), goalTitle: 'A new role by the river',
      brief: peer.brief, scope: { collection: peer.collection, originalRead: peer.originalRead, pages: 1 } });
    v.press('Open search');
    await flush();
    await remove();
    const [first, second] = v.buttons('Check removal');
    first!.focus();
    first!.click();
    second!.focus();
    second!.click();
    expect(second!.getAttribute('aria-disabled')).toBe('true');
    expect(second!.textContent).toMatch(/unavailable/i);
    expect(rowActions.checkForget).toHaveBeenCalledExactlyOnceWith({ ...selection, operation });
    finish('confirmed');
    await flush();
    expect(first!.isConnected).toBe(false);
    expect(document.activeElement).toBe(second);
    expect(v.buttons('Check removal')).toEqual([second]);
    expect(second!.hasAttribute('aria-disabled')).toBe(false);
    second!.click();
    await flush();
    expect(rowActions.checkForget).toHaveBeenLastCalledWith({
      collection: peer.collection, originalRead: peer.originalRead, operation: id(62),
    });
    expect(v.mainText()).toMatch(/No searches kept/i);
    expect(document.activeElement?.textContent).toBe('Retained Panta searches');
  });

  it('keeps a later deliberate focus while removing the only open row', async () => {
    let finish!: (value: 'confirmed') => void;
    const pending = new Promise<'confirmed'>(resolve => { finish = resolve; });
    const { v, openOriginal } = withActions({ confirmForget: () => pending });
    await openOriginal();
    v.press('Forget retained search');
    await flush();
    v.press('Confirm removal');
    const outside = document.createElement('button');
    document.body.append(outside);
    outside.focus();
    finish('confirmed');
    await flush();
    expect(document.activeElement).toBe(outside);
    expect(v.mainText()).not.toContain('River Works');
    expect(v.buttons('Open search')).toHaveLength(0);
  });

  it('drops a later result after Back without stealing the new focus', async () => {
    let finish!: (value: RetainedFirst) => void;
    const delayed = new Promise<RetainedFirst>(resolve => { finish = resolve; });
    const v = mounted(area, { open: async () => delayed });
    const origin = v.press('Retained Panta searches');
    await flush();
    v.press('Open search');
    v.press('Back to retained searches');
    v.press('Back to search');
    finish({ header, result: page });
    await flush();
    expect(document.activeElement).toBe(origin);
    expect(v.host.textContent).not.toContain('River Works');
    expect(v.confirm).not.toHaveBeenCalled();
  });
});

it('keeps both checkbox labels and descriptions owned by their form with Direct and Agent mounted together', async () => {
  const direct = mounted('Direct'), agent = mounted('Agent');
  await direct.start();
  await agent.start();
  const filter = explicitChoice(direct.host, 'Internships only'), peerFilter = explicitChoice(agent.host, 'Internships only');
  const keep = explicitChoice(direct.host, 'Keep this search on this device'), peerKeep = explicitChoice(agent.host, 'Keep this search on this device');
  expect(new Set([filter.input.id, peerFilter.input.id, keep.input.id, peerKeep.input.id]).size).toBe(4);
  expect(direct.host.contains(choicePolicy(keep.input))).toBe(true);
  expect(agent.host.contains(choicePolicy(peerKeep.input))).toBe(true);
  peerFilter.label.click();
  keep.label.click();
  expect([filter.input.checked, peerFilter.input.checked, keep.input.checked, peerKeep.input.checked]).toEqual([true, false, true, false]);
  expect(direct.review).not.toHaveBeenCalled();
  expect(agent.review).not.toHaveBeenCalled();
});

it.each(areas)('keeps the newer destination outcome during a late %s library response', async area => {
  const operation = id(86);
  const consent = id(87);
  for (const failed of [false, true]) {
    let finish!: (value: RetainedHeader[]) => void;
    let refuse!: (error: Error) => void;
    const library = new Promise<RetainedHeader[]>((resolve, reject) => { finish = resolve; refuse = reject; });
    const kind = failed ? 'keepSource' as const : 'saveMatch' as const;
    const result = failed ? 'sourceKept' as const : 'saved' as const;
    const api: RetainedDestinationChecks = {
      list: vi.fn(async () => [{ operation, kind }]),
      check: vi.fn(async () => result),
      review: vi.fn(async () => ({ operation, consent, status: result })),
      ack: vi.fn(async () => {}), cancel: vi.fn(async () => {}),
    };
    const screen = mounted(area, {
      history: async () => { if (failed) throw new Error('Provider history unavailable'); return 'ordinary'; },
      list: () => library,
    }, undefined, api);
    await flush();
    screen.press('Retained Panta searches');
    await flush();
    screen.press('Check saved items');
    await flush();
    screen.press('Check');
    await flush();
    expect(api.check).toHaveBeenCalledExactlyOnceWith(operation);
    expect(screen.host.querySelector('.retained-destinations li')?.textContent).toContain(failed ? 'still kept' : 'currently saved');
    if (failed) {
      screen.press('Remove check reference');
      await flush();
      screen.press('Keep check reference');
      await flush();
      expect(api.cancel).toHaveBeenCalledExactlyOnceWith(operation, consent);
    }
    const messages = () => [...screen.host.querySelectorAll('[role=status]')].map(node => node.textContent);
    expect(messages().join(' ')).toContain(failed ? 'Removal cancelled' : operation);
    const previous = messages();
    if (failed) refuse(new Error('Provider history unavailable'));
    else finish([]);
    await flush();
    expect(messages()).toEqual(previous);
    expect(screen.mainText()).toContain(failed ? 'could not check the retained searches' : 'No searches kept');
    expect(screen.open).not.toHaveBeenCalled();
    expect(screen.confirm).not.toHaveBeenCalled();
    screen.dispose();
    screen.host.remove();
  }
});
