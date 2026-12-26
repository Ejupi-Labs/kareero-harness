import { describe, expect, it, vi } from 'vitest';
import { RetainedSearchEntry } from './retained-search-entry';
import { createRetainedSearchActions } from './retained-search-actions';
import type { Invoke } from './local-goals';

const id = (n: number) => `10000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const goal = id(1), owner = id(2), child = id(3), display = id(4);
const selection = { collection: id(5), originalRead: id(6) };
const nativeBrief = { terms: 'water engineer', canton: null, location: 'physical', internshipOnly: false };
const header = { ...selection, briefId: id(7), brief: nativeBrief, createdMs: '123' };
const source = { postingId: 'original', sourceId: null, sourceName: 'Fixture', sourceKind: null,
  sourceUrl: null, linkStatus: 'missing', availability: 'unknown', freshness: null,
  observedOpenAt: null, verifiedOpenAt: null, lastSeenAt: null, publishedAt: null, active: null, sourceEnabled: true };
const lead = { listingId: 'match', title: 'Water engineer', employer: null, locationClass: 'physical_ch',
  locationText: null, employmentType: null, jobUrl: null, sources: [source], matchedLocation: null };
const unresolved = { ...lead, listingId: 'unresolved', sources: [{ ...source, sourceEnabled: null }] };
const result = { status: 'page', observedMs: '125', receivedAt: '1970-01-01T00:00:00.124Z', snapshotAt: null,
  echoedQuery: nativeBrief.terms, interpretedTerms: ['water', 'engineer'], queryTruncated: false, interpretationChanged: false,
  hasMore: false, disposition: 'partial', loaded: 2, matched: 1, excluded: 0, unresolved: 1, duplicates: 0,
  leads: [lead], unresolvedLeads: [{ lead: unresolved, reasons: ['source_status'] }] };
const matched = { operation: id(8), kind: 'saveMatch', listingId: 'match' } as const;
const pending = { operation: id(9), kind: 'keepSource', listingId: 'unresolved' } as const;
const first = { header, result, display, canForget: true, actions: [matched, pending] };
const removal = { operation: id(10), goalTitle: 'Water research', brief: nativeBrief, scope: { ...selection, pages: 1 } };
const navigation: Invoke = async command => command === 'enter_agent_panta_search' ? child : null;
const fixture = (invoke: Invoke) => {
  const parent = new RetainedSearchEntry(navigation, goal, Promise.resolve(owner));
  return { parent, actions: createRetainedSearchActions(parent, invoke) };
};

describe('deliberate retained display adapter', () => {
  it('uses the exact display and native row once, then checks the exact removal after uncertain confirmation', async () => {
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce('saved').mockResolvedValueOnce(removal)
      .mockResolvedValueOnce('uncertain').mockResolvedValueOnce('confirmed');
    const { actions } = fixture(invoke);
    expect((await actions.display(selection)).header.created).toBe(123);
    const save = actions.keep(display, matched);
    await expect(actions.keep(display, matched)).rejects.toThrow();
    expect(await save).toBe('saved');
    expect(await actions.reviewForget(display)).toEqual(removal);
    await expect(actions.keep(display, pending)).rejects.toThrow();
    await expect(actions.cancelForget(display, matched.operation)).rejects.toThrow();
    expect(await actions.confirmForget(display, removal.operation)).toBe('uncertain');
    await expect(actions.confirmForget(display, removal.operation)).rejects.toThrow();
    await expect(actions.dismiss(display)).rejects.toThrow();
    expect(await actions.checkForget({ ...selection, operation: removal.operation })).toBe('confirmed');
    expect(invoke.mock.calls).toEqual([
      ['display_retained_panta_first', { input: { entry: owner, ...selection } }],
      ['keep_retained_panta_row', { input: { entry: owner, display, operation: matched.operation, kind: 'saveMatch' } }],
      ['review_retained_panta_forget', { input: { entry: owner, display } }],
      ['confirm_retained_panta_forget', { input: { entry: owner, display, operation: removal.operation } }],
      ['check_retained_panta_forget', { input: { entry: owner, ...selection, operation: removal.operation } }],
    ]);
  });

  it.each([
    { ...first, header: { ...header, originalRead: id(11) } },
    { ...first, actions: [{ ...matched, kind: 'keepSource' }, pending] },
    { ...first, actions: [matched, { ...pending, operation: matched.operation }] },
    { ...first, actions: [matched] },
    { ...first, actions: [{ ...matched, sourceUrl: 'https://work.example/' }, pending] },
    { ...first, result: { status: 'unresolvedDebit' } },
    { ...first, result: { ...result, receivedAt: '1970-01-01T00:00:00.122Z' } },
  ])('refuses corrupt displays without opening a passive result', async reply => {
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(reply);
    const { actions } = fixture(invoke);
    await expect(actions.display(selection)).rejects.toThrow();
    await expect(actions.keep(display, matched)).rejects.toThrow();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('rejects crossed or late review replies and leaves only the replacement display current', async () => {
    const replacement = { ...first, display: id(12),
      actions: [{ ...matched, operation: id(13) }, { ...pending, operation: id(14) }] };
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first);
    let resolveReview!: (value: unknown) => void;
    let reviewStarted!: () => void;
    const began = new Promise<void>(resolve => { reviewStarted = resolve; });
    invoke.mockImplementationOnce(() => new Promise(resolve => { resolveReview = resolve; reviewStarted(); }));
    invoke.mockResolvedValueOnce(replacement).mockResolvedValueOnce({
      ...removal, scope: { ...removal.scope, originalRead: id(15) },
    });
    const { actions } = fixture(invoke);
    await actions.display(selection);
    const late = actions.reviewForget(display);
    await began;
    await actions.display(selection);
    resolveReview(removal);
    await expect(late).rejects.toThrow();
    await expect(actions.dismiss(display)).rejects.toThrow();
    await expect(actions.keep(replacement.display, matched)).rejects.toThrow();
    await expect(actions.reviewForget(replacement.display)).rejects.toThrow();
    await expect(actions.confirmForget(replacement.display, removal.operation)).rejects.toThrow();
    expect(invoke).toHaveBeenCalledTimes(4);
  });

  it('rejects a wrong-kind write acknowledgement and keeps the submitted action spent', async () => {
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce('sourceKept');
    const { actions } = fixture(invoke);
    await actions.display(selection);
    await expect(actions.keep(display, matched)).rejects.toThrow();
    await expect(actions.keep(display, matched)).rejects.toThrow();
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it('retires a matching released or opening display only after confirmed removal', async () => {
    const reference = { ...selection, operation: removal.operation };
    for (const alreadyReleased of [true, false]) {
      let finish!: (value: unknown) => void;
      let started!: () => void;
      const began = new Promise<void>(resolve => { started = resolve; });
      const invoke = vi.fn<Invoke>();
      if (alreadyReleased) invoke.mockResolvedValueOnce(first);
      else invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; started(); }));
      invoke.mockResolvedValueOnce('confirmed');
      const { actions } = fixture(invoke);
      const opening = actions.display(selection);
      if (alreadyReleased) await opening;
      else await began;
      expect(await actions.checkForget(reference)).toBe('confirmed');
      if (!alreadyReleased) {
        finish(first);
        await expect(opening).rejects.toThrow();
      }
      await expect(actions.keep(display, matched)).rejects.toThrow();
      await expect(actions.reviewForget(display)).rejects.toThrow();
      expect(invoke).toHaveBeenCalledTimes(2);
    }
  });

  it.each(['confirmed', 'uncertain'] as const)('leaves an unrelated display intact on a %s receipt', async status => {
    const otherSelection = { collection: id(15), originalRead: id(16) };
    const other = { ...first, header: { ...header, ...otherSelection } };
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(other).mockResolvedValueOnce(status).mockResolvedValueOnce('saved');
    const { actions } = fixture(invoke);
    await actions.display(otherSelection);
    expect(await actions.checkForget({ ...selection, operation: removal.operation })).toBe(status);
    expect(await actions.keep(display, matched)).toBe('saved');
  });

  it('keeps the matching display on an uncertain receipt and discards a late Keep after positive removal', async () => {
    let finish!: (value: unknown) => void;
    let started!: () => void;
    const began = new Promise<void>(resolve => { started = resolve; });
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce('uncertain')
      .mockImplementationOnce(() => new Promise(resolve => { finish = resolve; started(); }))
      .mockResolvedValueOnce('confirmed');
    const { actions } = fixture(invoke);
    await actions.display(selection);
    const reference = { ...selection, operation: removal.operation };
    expect(await actions.checkForget(reference)).toBe('uncertain');
    const keep = actions.keep(display, matched);
    await began;
    expect(await actions.checkForget(reference)).toBe('confirmed');
    finish('saved');
    await expect(keep).rejects.toThrow();
  });

  it.each(['review', 'cancel'] as const)('keeps writes blocked after disputed %s until Back and a new explicit display', async phase => {
    const replacement = { ...first, display: id(12),
      actions: [{ ...matched, operation: id(13) }, { ...pending, operation: id(14) }] };
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first);
    if (phase === 'review') invoke.mockResolvedValueOnce({ ...removal, scope: { ...removal.scope, pages: 2 } });
    else invoke.mockResolvedValueOnce(removal).mockRejectedValueOnce(new Error('Lost Cancel acknowledgement'));
    invoke.mockResolvedValueOnce(null).mockResolvedValueOnce(replacement).mockResolvedValueOnce('saved');
    const { actions } = fixture(invoke);
    await actions.display(selection);
    if (phase === 'review') await expect(actions.reviewForget(display)).rejects.toThrow();
    else {
      await actions.reviewForget(display);
      await expect(actions.cancelForget(display, removal.operation)).rejects.toThrow();
    }
    await expect(actions.keep(display, matched)).rejects.toThrow();
    await expect(actions.reviewForget(display)).rejects.toThrow();
    await actions.dismiss(display);
    const next = await actions.display(selection);
    await expect(actions.keep(display, matched)).rejects.toThrow();
    expect(await actions.keep(next.display, next.actions[0]!)).toBe('saved');
  });

  it('does not request unindexed Forget and discards a replacement display that arrives after leaving the child', async () => {
    const invoke = vi.fn<Invoke>().mockResolvedValueOnce({ ...first, canForget: false }).mockResolvedValueOnce(null);
    const { parent } = fixture(invoke);
    const entry = parent.move('enter_agent_panta_search')!;
    const actions = createRetainedSearchActions(entry, invoke);
    expect((await actions.display(selection)).canForget).toBe(false);
    await expect(actions.reviewForget(display)).rejects.toThrow();
    await actions.dismiss(display);
    expect(invoke).toHaveBeenLastCalledWith('dismiss_retained_panta_display', { input: { entry: child, display } });
    let finish!: (value: unknown) => void;
    let started!: () => void;
    const began = new Promise<void>(resolve => { started = resolve; });
    invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; started(); }));
    const late = actions.display(selection);
    await began;
    entry.close();
    finish({ ...first, display: id(12) });
    await expect(late).rejects.toThrow();
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});
