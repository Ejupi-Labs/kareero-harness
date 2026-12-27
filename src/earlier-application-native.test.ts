// @vitest-environment jsdom
import { expect, it, vi } from 'vitest';
import { createEmployerExclusionOption } from './excluded-employers-native';
import type { ExclusionSelector } from './excluded-employers-port';
import type { Invoke } from './local-goals';
import { RetainedSearchEntry } from './retained-search-entry';

const id = <K extends string>(n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}` as ExclusionSelector<K>;
const entry = id(1), activeHistory = id<'application-history'>(2), closedHistory = id<'application-history'>(3);
const decision = id<'decision-row'>(4), cursor = id<'shelf-page'>(5), note = id(6), original = id(7);
const employer = { name: 'Alder', officialDomain: 'alder.example', officialCue: 'Rail Division' };
const owner = { account: 'Account', applicant: 'Applicant', goal: 'Rail systems' };
const committedAt = '2026-12-19T13:01:00.123456789Z';
const active = { state: 'active', employer, scope: 'this-goal', committedAt,
  selector: decision, applicableCoverage: ['this-goal'], history: activeHistory };
const closed = { state: 'closed', employer, scope: 'this-goal', committedAt,
  closedAt: '2026-12-22T13:01:00Z', applicableCoverage: [], history: closedHistory };
const shelf = (decisions: unknown[] = [active, closed], next: string | null = null) =>
  ({ status: 'available', owner, decisions, originals: [], next });
const accepted = (history: string, acceptedAt = '2026-12-19T13:01:00.123456788Z') =>
  ({ status: 'accepted', history, title: 'Rail engineer', acceptedAt });
const unavailable = { status: 'unavailable' };
const goal = () => new RetainedSearchEntry(vi.fn(), id(20), Promise.resolve(entry));
const request = (action: string, fields = {}) => ['visit_employer_decisions', { input: { entry, action, ...fields } }];

function deferred() {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
}

it('borrows the real goal child and reads separate active and closed originals only after shelf admission', async () => {
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf())
    .mockResolvedValueOnce(accepted(activeHistory)).mockResolvedValueOnce(accepted(closedHistory));
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(unavailable);
  expect(invoke).not.toHaveBeenCalled();
  expect(await port.readShelf(null, view)).toEqual(shelf());
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(accepted(activeHistory));
  expect(await port.readEarlierApplication!(closedHistory, view)).toEqual(accepted(closedHistory));
  expect(await port.readEarlierApplication!(decision as unknown as typeof activeHistory, view)).toEqual(unavailable);
  expect(invoke.mock.calls).toEqual([request('shelf', { after: null }),
    request('earlier-application', { history: activeHistory }), request('earlier-application', { history: closedHistory })]);
});

it.each([
  ['2026-12-19T13:01:00.123456789Z', false], ['2026-12-19T13:01:00.123456790Z', false],
  ['2026-12-19T13:01:00.123456788Z', true], ['2026-12-19T13:00:59.999999999Z', true],
  ['2026-02-31T13:00:00Z', false], ['2026-12-19T13:01:00+00:00', false],
])('uses strict UTC nanosecond order for %s', async (time, valid) => {
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf()).mockResolvedValueOnce(accepted(activeHistory, time));
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  await port.readShelf(null, view);
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(valid ? accepted(activeHistory, time) : unavailable);
});

it('preserves all four hundred Unicode scalars of an original title', async () => {
  const full = { ...accepted(activeHistory), title: '\u{10400}'.repeat(400) };
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf()).mockResolvedValueOnce(full);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  await port.readShelf(null, view);
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(full);
});

it.each([
  { ...accepted(activeHistory), extra: 'private' }, { ...accepted(activeHistory), history: closedHistory },
  { ...accepted(activeHistory), title: 'x'.repeat(401) }, { ...accepted(activeHistory), title: ' role' },
  { ...accepted(activeHistory), title: 'role\nprivate' }, { ...accepted(activeHistory), acceptedAt: null },
  { status: 'unavailable', extra: 'private' }, null, [],
])('withholds malformed or crossed read replies %#', async reply => {
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf()).mockResolvedValueOnce(reply);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  await port.readShelf(null, view);
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(unavailable);
});

it.each([
  shelf([{ ...active, note: activeHistory }]), shelf([{ ...active, history: decision }]),
  shelf([{ ...active, history: cursor }], cursor),
  { ...shelf(), originals: [{ kind: 'exclusion', employer, scope: 'this-goal', selector: activeHistory }] },
  shelf([{ ...active, unexpected: 'private' }]), shelf(Array.from({ length: 33 }, () => active)),
])('refuses same-page selector overload or invalid shelf %#', async page => {
  const invoke = vi.fn<Invoke>().mockResolvedValue(page);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readShelf(null, view)).toEqual(unavailable);
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(unavailable);
  expect(invoke).toHaveBeenCalledOnce();
});

it.each([
  shelf([{ ...closed, history: note }]), shelf([{ ...closed, history: cursor }]),
  shelf([{ ...closed, history: original }]), shelf([{ ...closed, note: activeHistory, history: closedHistory }]),
])('refuses cross-page history and note, cursor or original selector reuse %#', async second => {
  const first = { ...shelf([{ ...active, note }], cursor), originals: [{ kind: 'exclusion', employer, scope: 'this-goal', selector: original }] };
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce(second);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readShelf(null, view)).toEqual(first);
  expect(await port.readShelf(cursor, view)).toEqual(unavailable);
  expect(await port.readEarlierApplication!(closedHistory, view)).toEqual(unavailable);
});

it('invalidates an in-flight reply on shelf reset and does not authorize either retired selector', async () => {
  const late = deferred();
  const fresh = id<'application-history'>(30);
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf()).mockReturnValueOnce(late.promise)
    .mockResolvedValueOnce(shelf([{ ...active, history: fresh }])).mockResolvedValueOnce(accepted(fresh));
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const view = new AbortController().signal;
  await port.readShelf(null, view);
  const pending = port.readEarlierApplication!(activeHistory, view);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
  expect(await port.readShelf(null, view)).toEqual(shelf([{ ...active, history: fresh }]));
  late.resolve(accepted(activeHistory));
  expect(await pending).toEqual(unavailable);
  expect(await port.readEarlierApplication!(activeHistory, view)).toEqual(unavailable);
  expect(await port.readEarlierApplication!(fresh, view)).toEqual(accepted(fresh));
});

it('retires the shelf owner on abort and withholds an already-dispatched late reply', async () => {
  const late = deferred();
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf()).mockReturnValueOnce(late.promise);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const shelfView = new AbortController(), readView = new AbortController();
  await port.readShelf(null, shelfView.signal);
  const pending = port.readEarlierApplication!(activeHistory, readView.signal);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
  shelfView.abort();
  late.resolve(accepted(activeHistory));
  expect(await pending).toEqual(unavailable);
  expect(await port.readEarlierApplication!(activeHistory, readView.signal)).toEqual(unavailable);
  expect(invoke).toHaveBeenCalledTimes(2);
});

it('keeps note and application capabilities separate and honors the read view abort', async () => {
  const late = deferred();
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(shelf([{ ...active, note }])).mockReturnValueOnce(late.promise);
  const port = createEmployerExclusionOption(invoke).forGoal(goal());
  const shelfView = new AbortController(), readView = new AbortController();
  await port.readShelf(null, shelfView.signal);
  expect(await port.readEarlierApplication!(note as unknown as typeof activeHistory, readView.signal)).toEqual(unavailable);
  expect(await port.privateExperience!.open({ kind: 'history', note: activeHistory }, readView.signal)).toEqual(unavailable);
  const pending = port.readEarlierApplication!(activeHistory, readView.signal);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
  readView.abort();
  expect(await pending).toEqual(unavailable);
  late.resolve(accepted(activeHistory));
  expect(invoke).toHaveBeenCalledTimes(2);
});
