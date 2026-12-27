import { describe, expect, it, vi } from 'vitest';
import { RetainedSearchEntry } from './retained-search-entry';
import { createRetainedSearchRequests } from './retained-search-requests';
import { briefFields, type VacancyBrief } from './vacancy-reads';

const id = (n: number) => `10000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const goal = id(1), direct = id(2), agent = id(3), collection = id(4), consent = id(5), briefId = id(6);
const brief: VacancyBrief = { terms: 'water engineer', canton: 'ZH', location: 'physical_ch', internshipOnly: false };
const nativeBrief = { ...brief, location: 'physical' };
const selection = { collection, originalRead: consent };
const header = { ...selection, briefId, brief: nativeBrief, createdMs: '123' };
const unresolved = { header, result: { status: 'unresolvedDebit' } };
const noEffect = async () => { throw new Error('unexpected command'); };

describe('local retained search request boundary', () => {
  it('uses the exact Direct generation, verified review and one confirmation', async () => {
    const nav = vi.fn(async () => [{ ...selection, briefId, brief: nativeBrief, created: 123 }]);
    const entry = new RetainedSearchEntry(nav, goal, Promise.resolve(direct));
    const native = vi.fn(async (command: string) => {
      if (command === 'probe_retained_panta_history') return 'fresh';
      if (command === 'review_retained_panta_first') return { collection, consent, brief: nativeBrief, fields: briefFields(brief) };
      if (command === 'confirm_retained_panta_first') return 'uncertain';
      if (command === 'open_retained_panta_first') return unresolved;
      throw new Error('unexpected command');
    });
    const requests = createRetainedSearchRequests(entry, native);
    expect(await requests.history()).toBe('fresh');
    expect(await requests.list()).toEqual([{ ...selection, briefId, brief: nativeBrief, created: 123 }]);
    expect(await requests.review(brief)).toEqual({ collection, consent, brief, fields: briefFields(brief) });
    expect(await requests.confirm(consent)).toBe('uncertain');
    await expect(requests.confirm(consent)).rejects.toThrow();
    expect(await requests.open(selection)).toEqual({
      header: { ...selection, briefId, brief: nativeBrief, created: 123 }, result: unresolved.result,
    });
    expect(nav).toHaveBeenCalledExactlyOnceWith('list_retained_panta_collections', { input: { entry: direct } });
    expect(native.mock.calls).toEqual([
      ['probe_retained_panta_history', { input: { entry: direct } }],
      ['review_retained_panta_first', { input: { entry: direct, brief: nativeBrief } }],
      ['confirm_retained_panta_first', { input: { entry: direct, consent } }],
      ['open_retained_panta_first', { input: { entry: direct, ...selection } }],
    ]);
  });

  it('round-trips the native multiple-country workplace selection', async () => {
    const multiple = { ...brief, location: 'multi_country_ch' } as const;
    const nativeMultiple = { ...nativeBrief, location: 'multi_country' };
    const nav = vi.fn(async () => [{ ...selection, briefId, brief: nativeMultiple, created: 123 }]);
    const entry = new RetainedSearchEntry(nav, goal, Promise.resolve(direct));
    const native = vi.fn(async (command: string) => command === 'review_retained_panta_first'
      ? { collection, consent, brief: nativeMultiple, fields: briefFields(multiple) }
      : { ...unresolved, header: { ...header, brief: nativeMultiple } });
    const requests = createRetainedSearchRequests(entry, native);
    expect((await requests.list())[0]?.brief).toEqual(nativeMultiple);
    expect((await requests.review(multiple)).brief).toEqual(multiple);
    expect((await requests.open(selection)).header.brief).toEqual(nativeMultiple);
  });

  it('rejects duplicate review fields and does not permit a consent from a malformed review', async () => {
    const native = vi.fn(async () => ({
      collection, consent, brief: nativeBrief, fields: briefFields(brief).map(() => ({ name: 'q', value: brief.terms })),
    }));
    const requests = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)), native);
    await expect(requests.review(brief)).rejects.toThrow();
    await expect(requests.confirm(consent)).rejects.toThrow();
    expect(native).toHaveBeenCalledTimes(1);
  });

  it.each([
    { ...unresolved, header: { ...header, originalRead: id(7) } },
    { ...unresolved, header: { ...header, createdMs: '0123' } },
    { ...unresolved, result: { status: 'unresolvedDebit', observedMs: '123' } },
    { ...unresolved, result: { status: 'responseFailure', observedMs: '123', reason: 'timeout', wait: { kind: 'none' } } },
  ])('refuses malformed or mismatched first evidence', async reply => {
    const entry = new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct));
    await expect(createRetainedSearchRequests(entry, async () => reply).open(selection)).rejects.toThrow();
  });

  it('reads a partial page with an inert source and distinguishes non-page outcomes and waits', async () => {
    const source = { postingId: 'original', sourceId: null, sourceName: 'Fixture', sourceKind: null,
      sourceUrl: 'https://work.example/job', linkStatus: 'https', availability: 'unknown', freshness: null,
      observedOpenAt: null, verifiedOpenAt: null, lastSeenAt: null, publishedAt: null, active: null, sourceEnabled: true };
    const lead = { listingId: 'job-1', title: 'Water engineer', employer: null, locationClass: 'physical_ch',
      locationText: null, employmentType: null, jobUrl: null, sources: [source], matchedLocation: { canton: 'ZH', basis: 'observation',
        sourceId: 'original', sourceJobId: 'job-1', sourceUrl: source.sourceUrl, locationText: null } };
    const page = { status: 'page', observedMs: '125', receivedAt: '1970-01-01T00:00:00.124Z', snapshotAt: null,
      echoedQuery: brief.terms, interpretedTerms: ['water', 'engineer'], queryTruncated: false, interpretationChanged: false,
      hasMore: false, disposition: 'partial', loaded: 2, matched: 1, excluded: 0, unresolved: 1, duplicates: 0,
      leads: [lead], unresolvedLeads: [] };
    const native = vi.fn(async () => ({ header, result: page }));
    const requests = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)), native);
    expect((await requests.open(selection)).result).toEqual(page);
    const outcomes = [
      { status: 'withdrawn', observedMs: '125' },
      { status: 'transportFailure', observedMs: '125', reason: 'timeout', wait: { kind: 'until', deadlineMs: '10126' } },
      { status: 'responseFailure', observedMs: '125', reason: 'rateLimited', wait: { kind: 'indefinite' } },
    ];
    for (const result of outcomes) {
      // The boundary receives untyped replies, independently of the test fixture's first page.
      const candidate = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)),
        async () => ({ header, result }));
      expect((await candidate.open(selection)).result).toEqual(result);
    }
    for (const result of [
      { ...page, unresolvedLeads: [{ lead, reasons: ['source_status'] }] },
      { ...page, leads: [{ ...lead, sources: [{ ...source, openKey: 'executable' }] }] },
      { ...page, loaded: 3 },
      { ...page, interpretationChanged: true },
      { ...page, receivedAt: '1970-01-01T00:00:00.122999Z' },
      { ...page, receivedAt: '1970-01-01T00:00:00.126Z' },
      { ...page, leads: [{ ...lead, sources: [{ ...source, sourceEnabled: null }] }] },
      { ...page, leads: [], matched: 0, duplicates: 1 },
      { status: 'transportFailure', observedMs: '125', reason: 'timeout', wait: { kind: 'until', deadlineMs: '200' } },
      { status: 'transportFailure', observedMs: '125', reason: 'invalidRequest', wait: { kind: 'none' } },
      { status: 'responseFailure', observedMs: '125', reason: 'invalidResponse', wait: { kind: 'indefinite' } },
      { status: 'responseFailure', observedMs: '125', reason: 'rateLimited', wait: { kind: 'none' } },
      { status: 'responseFailure', observedMs: '125', reason: 'providerUnavailable', wait: { kind: 'until', deadlineMs: '9126' } },
    ]) {
      const candidate = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)),
        async () => ({ header, result }));
      await expect(candidate.open(selection)).rejects.toThrow();
    }
  });

  it('retains the original consent for Check and never rearms it from a replayed review', async () => {
    const reply = { collection, consent, brief: nativeBrief, fields: briefFields(brief) };
    const native = vi.fn(async (command: string) => {
      if (command === 'review_retained_panta_first') return reply;
      if (command === 'confirm_retained_panta_first') return 'uncertain';
      if (command === 'open_retained_panta_first') return unresolved;
      throw new Error('unexpected command');
    });
    const requests = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)), native);
    await requests.review(brief);
    expect(await requests.confirm(consent)).toBe('uncertain');
    await expect(requests.review(brief)).rejects.toThrow();
    await expect(requests.confirm(consent)).rejects.toThrow();
    expect((await requests.open(selection)).header.originalRead).toBe(consent);
    expect(native.mock.calls.filter(([command]) => command === 'confirm_retained_panta_first')).toHaveLength(1);
  });

  it('discards an earlier review that returns after a replacement without consuming the replacement', async () => {
    const earlier = { collection, consent, brief: nativeBrief, fields: briefFields(brief) };
    const replacementBrief = { ...brief, terms: 'civil engineer' };
    const replacement = { collection: id(7), consent: id(8), brief: { ...nativeBrief, terms: 'civil engineer' },
      fields: briefFields(replacementBrief) };
    let complete!: (value: unknown) => void;
    let started!: () => void;
    const began = new Promise<void>(resolve => { started = resolve; });
    const native = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();
    native.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; started(); }))
      .mockResolvedValueOnce(replacement).mockResolvedValueOnce(null);
    const requests = createRetainedSearchRequests(new RetainedSearchEntry(noEffect, goal, Promise.resolve(direct)), native);
    const late = requests.review(brief);
    await began;
    expect((await requests.review(replacementBrief)).consent).toBe(replacement.consent);
    complete(earlier);
    await expect(late).rejects.toThrow();
    await expect(requests.confirm(consent)).rejects.toThrow();
    await expect(requests.dismiss(replacement.consent)).resolves.toBeUndefined();
    expect(native).toHaveBeenLastCalledWith('dismiss_retained_panta_first', { input: { entry: direct, consent: replacement.consent } });
  });

  it('discards late Direct and Agent replies and sends the child generation only', async () => {
    const nav = vi.fn(async command => command === 'enter_agent_panta_search' ? agent : null);
    const parent = new RetainedSearchEntry(nav, goal, Promise.resolve(direct));
    const native = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();
    let complete!: (value: unknown) => void;
    let started!: () => void;
    const began = new Promise<void>(resolve => { started = resolve; });
    native.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; started(); }));
    const original = createRetainedSearchRequests(parent, native);
    const pending = original.history();
    await began;
    const child = parent.move('enter_agent_panta_search')!;
    complete('protected');
    await expect(pending).rejects.toThrow();
    await expect(original.history()).rejects.toThrow();
    const current = createRetainedSearchRequests(child, native);
    native.mockResolvedValueOnce('protected');
    expect(await current.history()).toBe('protected');
    expect(native).toHaveBeenLastCalledWith('probe_retained_panta_history', { input: { entry: agent } });

    let openStarted!: () => void;
    const opening = new Promise<void>(resolve => { openStarted = resolve; });
    native.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; openStarted(); }));
    const late = current.open(selection);
    await opening;
    child.close();
    complete(unresolved);
    await expect(late).rejects.toThrow();
    await expect(current.open(selection)).rejects.toThrow();
    expect(native).toHaveBeenCalledTimes(3);
  });
});
