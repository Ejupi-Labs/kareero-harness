// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { RetainedSearchEntry, type RetainedHeader } from './retained-search-entry';
import type { RetainedFirst, RetainedResult, RetainedSearchRequests } from './retained-search-requests';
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
const lead = { listingId: 'original-32', title: 'Water engineer', employer: 'River Works',
  locationClass: 'physical_ch', locationText: 'Zürich', employmentType: 'internship', sources: [],
  matchedLocation: null, jobUrl: 'https://river.example/jobs/32' };
const page: RetainedResult = {
  status: 'page', observedMs, receivedAt, snapshotAt: null, interpretedTerms: ['water', 'engineer'],
  echoedQuery: brief.terms, queryTruncated: false, interpretationChanged: false,
  disposition: 'partial', loaded: 5, matched: 1, unresolved: 2, excluded: 1, duplicates: 1, hasMore: true,
  leads: [lead], unresolvedLeads: [{ lead: { ...lead, listingId: 'other-33', employer: 'Hill Works' }, reasons: ['workplace'] }],
};
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
const areas = ['Direct', 'Agent'] as const;
const close: (() => void)[] = [];

afterEach(() => {
  for (const dispose of close.splice(0)) dispose();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function mounted(area: typeof areas[number], override: Partial<RetainedSearchRequests> = {}) {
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
    { requests: tracked, goalTitle: 'A new role by the river' });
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

describe.each(areas)('Keep this search in %s', area => {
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
    if (area === 'Agent') await v.start();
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
    if (area === 'Agent') expect(v.host.querySelector<HTMLInputElement>('[name=terms]')?.value).toBe(brief.terms);
    expect(v.confirm).not.toHaveBeenCalled();
  });

  it.each<[RetainedResult, RegExp]>([
    [{ status: 'unresolvedDebit' }, /whether it was sent is unknown/i],
    [{ status: 'withdrawn', observedMs }, /withdrawn before sending/i],
    [{ status: 'transportFailure', reason: 'timeout', observedMs, wait: { kind: 'indefinite' } }, /handed off for sending/i],
    [{ status: 'responseFailure', reason: 'rateLimited', observedMs, wait: { kind: 'until', deadlineMs: '1800000000000' } },
      /rate limit/i],
  ])('keeps charged read outcomes separate and performs local Check only', async (result, words) => {
    const v = mounted(area, { open: async () => ({ header, result }) });
    await v.preview();
    v.press('Search with Panta');
    await flush();
    expect(v.mainText()).toMatch(words);
    expect(v.mainText()).not.toContain('No matches');
    v.press('Check page 1 result');
    await flush();
    expect(v.open).toHaveBeenCalledTimes(2);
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
