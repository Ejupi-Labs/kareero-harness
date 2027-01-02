// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createEmployerExclusionOption } from './excluded-employers-native';
import { createCompanyNotePort } from './private-experience-native';
import type { ExclusionScope, ExclusionSelector } from './excluded-employers-port';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import { RetainedSearchEntry, type SavedGoalFeatureEntry } from './retained-search-entry';

const handle = <Kind extends string>(serial: number) =>
  `123e4567-e89b-42d3-a456-${String(serial).padStart(12, '0')}` as ExclusionSelector<Kind>;

const goalEntry = handle(1);
const companyEntry = handle(2);
const evidence = handle(3);
const exclusion = { review: handle<'exclusion-review'>(4), original: handle<'original'>(5) };
const reinstatement = { review: handle<'reinstatement-review'>(6), original: handle<'original'>(7) };
const decision = handle<'decision-row'>(8);
const cursor = handle<'shelf-page'>(9);
const employer = { name: 'Alder Works', officialDomain: 'alder.example', officialCue: 'Alder Rail Division' };
const owner = { account: 'Local account', applicant: 'Synthetic applicant', goal: 'Rail systems' };
const active = {
  state: 'active', employer, scope: 'this-goal', committedAt: '2026-12-19T13:01:00Z',
} as const;
const closed = { ...active, state: 'closed', closedAt: '2026-12-22T13:01:00.123456789Z' } as const;
const shelf = {
  status: 'available', owner,
  decisions: [{ ...active, selector: decision, applicableCoverage: ['this-goal'] }],
  originals: [{ kind: 'exclusion', employer, scope: 'this-goal', selector: exclusion.original }],
  next: cursor,
};
const ready = { status: 'ready', owner, employer, ...exclusion, applicableCoverage: [] };
const command = 'visit_employer_decisions';
const input = (entry: string, action: string, data = {}) => ({ input: { entry, action, ...data } });
let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: () => void;
  const promise = new Promise<T>((settle, fail) => {
    resolve = settle;
    reject = () => fail(new Error('Lost native reply'));
  });
  return { promise, resolve, reject };
}

function child(): SavedGoalFeatureEntry<'followed_companies'> {
  return {
    feature: 'followed_companies',
    useCurrent: work => work(companyEntry),
    returnToParent: () => undefined,
    close() {},
  };
}

function goal(handleValue: string = goalEntry) {
  return new RetainedSearchEntry(vi.fn(), handle(20), Promise.resolve(handleValue));
}

it('dispatches only frozen selectors and explicit scope, keeps passive Check after a lost reply and blocks a second submit', async () => {
  const confirm = deferred<unknown>();
  const call = vi.fn<Invoke>().mockResolvedValueOnce({ status: 'verified', employer })
    .mockResolvedValueOnce(ready).mockReturnValueOnce(confirm.promise)
    .mockResolvedValueOnce({ status: 'excluded', decision: active, applicableCoverage: ['this-goal'] });
  const port = createEmployerExclusionOption(call).forSavedCompany(child());
  const view = new AbortController().signal;
  expect(await port.identifySavedEmployer(evidence, view)).toEqual({ status: 'verified', employer });
  expect(await port.reviewSavedEmployer(evidence, view)).toEqual(ready);
  const pending = port.confirmExclusion(exclusion.review, 'this-goal', view);
  const repeated = port.confirmExclusion(exclusion.review, 'all-goals', view);
  await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(3));
  confirm.reject();
  await expect(pending).resolves.toEqual({ status: 'not-confirmed' });
  await expect(repeated).resolves.toEqual({ status: 'not-confirmed' });
  expect(await port.checkOriginal(exclusion.original, view)).toEqual({
    status: 'excluded', decision: active, applicableCoverage: ['this-goal'],
  });
  expect(call.mock.calls).toEqual([
    [command, input(companyEntry, 'identify', { evidence })],
    [command, input(companyEntry, 'review-exclusion', { evidence })],
    [command, input(companyEntry, 'confirm-exclusion', { review: exclusion.review, scope: 'this-goal' })],
    [command, input(companyEntry, 'check', { original: exclusion.original })],
  ]);
});

it.each([
  [null], [undefined], [['all-goals', 'this-goal']], [['this-goal', 'this-goal']], [['other-goal']], [[, 'all-goals']],
  [Object.assign(['this-goal'], { extra: 'unexpected' })],
  [Object.defineProperty(['this-goal'], '0', { get: () => 'this-goal' })],
])('holds a saved-company review with noncanonical coverage %#', async applicableCoverage => {
  const { applicableCoverage: _coverage, ...withoutCoverage } = ready;
  const reply = applicableCoverage === undefined ? withoutCoverage : { ...ready, applicableCoverage };
  const native = vi.fn<Invoke>().mockResolvedValue(reply);
  const port = createEmployerExclusionOption(native).forSavedCompany(child());
  const view = new AbortController().signal;
  await expect(port.reviewSavedEmployer(evidence, view)).resolves.toEqual({ status: 'unavailable' });
  await expect(port.confirmExclusion(exclusion.review, 'this-goal', view)).resolves.toEqual({ status: 'not-confirmed' });
  expect(native.mock.calls).toEqual([[command, input(companyEntry, 'review-exclusion', { evidence })]]);
});

it('keeps coverage out of identity, held, and reinstatement replies', async () => {
  const native = vi.fn<Invoke>().mockResolvedValueOnce({ status: 'verified', employer, applicableCoverage: [] })
    .mockResolvedValueOnce({ status: 'unavailable', applicableCoverage: [] })
    .mockResolvedValueOnce({ status: 'ready', owner, decision: active, remaining: ['all-goals'],
      ...reinstatement, applicableCoverage: ['this-goal'] });
  const options = createEmployerExclusionOption(native);
  const port = options.forSavedCompany(child());
  const view = new AbortController().signal;
  await expect(port.identifySavedEmployer(evidence, view)).resolves.toEqual({ status: 'unavailable' });
  await expect(port.reviewSavedEmployer(evidence, view)).resolves.toEqual({ status: 'unavailable' });
  await expect(options.forGoal(goal()).reviewReinstatement(decision, view)).resolves.toEqual({ status: 'unavailable' });
});

it('refuses a forged active scope before dispatch and preserves the independently available scope', async () => {
  const applicableCoverage: ExclusionScope[] = ['all-goals'];
  const native = vi.fn<Invoke>().mockResolvedValueOnce({ ...ready, applicableCoverage })
    .mockResolvedValueOnce({ status: 'already-excluded', decision: active, applicableCoverage: ['this-goal', 'all-goals'] });
  const port = createEmployerExclusionOption(native).forSavedCompany(child());
  const view = new AbortController().signal;
  expect(await port.reviewSavedEmployer(evidence, view)).toEqual({ ...ready, applicableCoverage });
  applicableCoverage.length = 0;
  await expect(port.confirmExclusion(exclusion.review, 'all-goals', view)).resolves.toEqual({ status: 'not-confirmed' });
  const outcome = await port.confirmExclusion(exclusion.review, 'this-goal', view);
  expect(outcome).toEqual({ status: 'already-excluded', decision: active, applicableCoverage: ['this-goal', 'all-goals'] });
  expect(native.mock.calls).toEqual([
    [command, input(companyEntry, 'review-exclusion', { evidence })],
    [command, input(companyEntry, 'confirm-exclusion', { review: exclusion.review, scope: 'this-goal' })],
  ]);
});

it('retires ready and late reviews for the exact cancelled view and makes no confirmation', async () => {
  const incoming = deferred<unknown>();
  const call = vi.fn<Invoke>().mockReturnValueOnce(incoming.promise).mockResolvedValueOnce(null)
    .mockResolvedValueOnce({
      status: 'ready', owner, decision: active, remaining: ['all-goals'], ...reinstatement,
    })
    .mockResolvedValueOnce(null);
  const options = createEmployerExclusionOption(call);
  const company = options.forSavedCompany(child());
  const early = new AbortController();
  const result = company.reviewSavedEmployer(evidence, early.signal);
  await vi.waitFor(() => expect(call).toHaveBeenCalledOnce());
  early.abort();
  expect(await result).toEqual({ status: 'unavailable' });
  incoming.resolve(ready);
  await vi.waitFor(() => expect(call).toHaveBeenCalledTimes(2));

  const port = options.forGoal(goal());
  const later = new AbortController();
  expect((await port.reviewReinstatement(decision, later.signal)).status).toBe('ready');
  later.abort();
  expect(await port.confirmReinstatement(reinstatement.review, later.signal)).toEqual({ status: 'not-confirmed' });
  expect(call.mock.calls).toEqual([
    [command, input(companyEntry, 'review-exclusion', { evidence })],
    [command, input(companyEntry, 'leave-exclusion', { review: exclusion.review })],
    [command, input(goalEntry, 'review-reinstatement', { decision })],
    [command, input(goalEntry, 'leave-reinstatement', { review: reinstatement.review })],
  ]);
});

it('uses the goal entry for a passive page and reinstates the reviewed decision without sending a scope or label', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(shelf).mockResolvedValueOnce({
    status: 'ready', owner, decision: active, remaining: ['all-goals'], ...reinstatement,
  }).mockResolvedValueOnce({ status: 'reinstated', decision: closed, applicableCoverage: ['all-goals'] });
  const port = createEmployerExclusionOption(call).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readShelf(null, view)).toEqual(shelf);
  expect((await port.reviewReinstatement(decision, view)).status).toBe('ready');
  expect(await port.confirmReinstatement(reinstatement.review, view)).toEqual({
    status: 'reinstated', decision: closed, applicableCoverage: ['all-goals'],
  });
  expect(call.mock.calls).toEqual([
    [command, input(goalEntry, 'shelf', { after: null })],
    [command, input(goalEntry, 'review-reinstatement', { decision })],
    [command, input(goalEntry, 'confirm-reinstatement', { review: reinstatement.review })],
  ]);
});

it.each([
  { ...shelf, accountId: handle(99) },
  { ...shelf, decisions: [{ ...shelf.decisions[0], committedAt: '2026-02-31T12:00:00Z' }] },
  { ...shelf, decisions: [{ ...shelf.decisions[0], applicableCoverage: ['this-goal', 'this-goal'] }] },
  { ...shelf, originals: [{ ...shelf.originals[0], selector: exclusion.original.toUpperCase() }] },
  { ...shelf, originals: [{ ...shelf.originals[0], selector: `${exclusion.original}\n` }] },
  { ...shelf, decisions: [{ ...shelf.decisions[0], employer: { ...employer, officialDomain: 'https://alder.example' } }] },
  { ...shelf, decisions: [{ ...shelf.decisions[0], applicableCoverage: ['all-goals'] }] },
])('holds a shelf reply that violates the closed native shape', async response => {
  const call = vi.fn<Invoke>().mockResolvedValue(response);
  const options = createEmployerExclusionOption(call);
  expect(await options.forGoal(goal()).readShelf(null, new AbortController().signal)).toEqual({ status: 'unavailable' });
});

it('accepts only authenticated unresolved shelf pages and checks the exact original passively', async () => {
  const longGoal = { ...owner, goal: '鉄'.repeat(90) };
  const page = { status: 'unresolved', owner: longGoal, originals: shelf.originals, next: cursor };
  const last = { status: 'unresolved', owner: longGoal, originals: [], next: null };
  const call = vi.fn<Invoke>().mockResolvedValueOnce(page).mockResolvedValueOnce({ status: 'not-confirmed' })
    .mockResolvedValueOnce(last);
  const port = createEmployerExclusionOption(call).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readShelf(null, view)).toEqual(page);
  expect(await port.checkOriginal(exclusion.original, view)).toEqual({ status: 'not-confirmed' });
  expect(await port.readShelf(cursor, view)).toEqual(last);
  expect(call.mock.calls).toEqual([
    [command, input(goalEntry, 'shelf', { after: null })],
    [command, input(goalEntry, 'check', { original: exclusion.original })],
    [command, input(goalEntry, 'shelf', { after: cursor })],
  ]);
});

it.each([
  { status: 'unresolved', owner, originals: shelf.originals, next: null, decisions: [] },
  { status: 'unresolved', owner, originals: shelf.originals, next: null, pending: true },
  { status: 'unavailable', owner, originals: shelf.originals, next: null },
  { status: 'unresolved', owner: { ...owner, goal: '鉄'.repeat(201) }, originals: [], next: null },
  { status: 'unresolved', owner: { ...owner, account: '鉄'.repeat(90) }, originals: [], next: null },
  { status: 'unresolved', owner: { ...owner, applicant: '鉄'.repeat(90) }, originals: [], next: null },
])('holds malformed unresolved shelf projections without disclosing originals', async response => {
  const call = vi.fn<Invoke>().mockResolvedValue(response);
  const port = createEmployerExclusionOption(call).forGoal(goal());
  expect(await port.readShelf(null, new AbortController().signal)).toEqual({ status: 'unavailable' });
});

it('holds noncanonical entry or evidence selectors and hides results after departing the retained entry', async () => {
  const late = deferred<unknown>();
  const call = vi.fn<Invoke>().mockReturnValue(late.promise);
  const options = createEmployerExclusionOption(call);
  expect(await options.forGoal(goal(goalEntry.toUpperCase())).readShelf(null, new AbortController().signal))
    .toEqual({ status: 'unavailable' });
  expect(await options.forSavedCompany(child()).identifySavedEmployer('not-a-selector', new AbortController().signal))
    .toEqual({ status: 'unavailable' });
  expect(call).not.toHaveBeenCalled();
  const retained = goal();
  const read = options.forGoal(retained).readShelf(null, new AbortController().signal);
  await vi.waitFor(() => expect(call).toHaveBeenCalledOnce());
  retained.close();
  late.resolve(shelf);
  expect(await read).toEqual({ status: 'unavailable' });
});

it('retires a late review when the owning child is withdrawn before the reply without reusing its entry', async () => {
  const late = deferred<unknown>();
  const call = vi.fn<Invoke>().mockReturnValueOnce(late.promise).mockResolvedValueOnce(null);
  const departed: SavedGoalFeatureEntry<'followed_companies'> = {
    ...child(),
    useCurrent(work) {
      void work(companyEntry).catch(() => {});
      return Promise.resolve(null);
    },
  };
  const port = createEmployerExclusionOption(call).forSavedCompany(departed);
  expect(await port.reviewSavedEmployer(evidence, new AbortController().signal))
    .toEqual({ status: 'unavailable' });
  late.resolve(ready);
  await vi.waitFor(() => expect(call.mock.calls).toEqual([
    [command, input(companyEntry, 'review-exclusion', { evidence })],
    [command, input(companyEntry, 'leave-exclusion', { review: exclusion.review })],
  ]));
});

it('holds a goal that departs before borrowing and during synchronous request binding', async () => {
  const opening = deferred<string>();
  const unbound = new RetainedSearchEntry(vi.fn(), handle(20), opening.promise);
  const reply = deferred<unknown>();
  const bound = goal();
  const native = vi.fn<Invoke>(() => {
    bound.close();
    return reply.promise;
  });
  const options = createEmployerExclusionOption(native);

  const first = options.forGoal(unbound).readShelf(null, new AbortController().signal);
  unbound.close();
  opening.resolve(goalEntry);
  expect(await first).toEqual({ status: 'unavailable' });
  expect(native).not.toHaveBeenCalled();

  const second = options.forGoal(bound).readShelf(null, new AbortController().signal);
  expect(await second).toEqual({ status: 'unavailable' });
  expect(native.mock.calls).toEqual([[command, input(goalEntry, 'shelf', { after: null })]]);
  reply.resolve(shelf);
});

it.each<{ coverage: ExclusionScope[]; displayed: string[] }>([
  { coverage: [], displayed: [] },
  { coverage: ['this-goal'], displayed: ['This goal · Rail systems'] },
  { coverage: ['all-goals'], displayed: ['All my goals'] },
  { coverage: ['this-goal', 'all-goals'], displayed: ['This goal · Rail systems', 'All my goals'] },
])('mounts current coverage in the controlled Direct review and retires it on return: $coverage', async ({ coverage, displayed }) => {
  const target: Goal = { id: handle(20), title: owner.goal, aim: null, createdAt: '2026-12-19T13:01:00.000Z' };
  const company = { company: handle(21), name: employer.name, officialDomain: employer.officialDomain, qualifier: employer.officialCue };
  const source = {
    name: company.name, officialDomain: company.officialDomain, qualifier: company.qualifier,
    publisher: company.name, sourceUrl: 'https://alder.example/rail', finalUrl: 'https://alder.example/rail',
    observedAt: 1_700_000_000, publisherDate: null, excerpt: 'Alder Rail publishes separately.', channel: null,
  };
  const retained = vi.fn<Invoke>(async name => {
    switch (name) {
      case 'open_saved_goal_entry': return { goal: target, entry: goalEntry };
      case 'enter_followed_companies': return companyEntry;
      case 'read_followed_companies_shelf': return { status: 'available', companies: [company] };
      case 'read_followed_company': return {
        company, evidence, reason: 'Existing private reason', original: source, current: source,
        checkStatus: 'confirmed', history: [], more: null,
      };
      default: return null;
    }
  });
  const native = vi.fn<Invoke>().mockResolvedValueOnce(shelf).mockResolvedValueOnce({ status: 'verified', employer })
    .mockResolvedValueOnce({ ...ready, applicableCoverage: coverage }).mockResolvedValueOnce(null);
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: target }),
    get: vi.fn().mockResolvedValue({ ok: true, value: target }),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: vi.fn(),
  };
  const root = document.createElement('main');
  document.body.append(root);
  dispose = mountApp(root, {
    adapter, retainedInvoke: retained, entrance: false, employerExclusion: createEmployerExclusionOption(native),
  }).dispose;
  async function click(selector: string) {
    await vi.waitFor(() => expect(root.querySelector(selector), selector).toBeTruthy());
    root.querySelector<HTMLButtonElement>(selector)!.click();
  }
  await click('[data-action="open-recent"]');
  await click('[data-exclusion-action="open"]');
  await vi.waitFor(() => expect(root.querySelector('[data-exclusion-decisions]')?.textContent).toContain(employer.name));
  await click('[data-exclusion-action="return"]');
  await click('[data-action="open-followed-companies"]');
  await click(`[data-company-row="${company.company}"]`);
  expect(root.querySelector('[data-exclusion-coverage]')).toBeNull();
  await click('[data-exclusion-action="exclude"]');
  const panel = root.querySelector('[data-company-exclusion-review]')!;
  await vi.waitFor(() => expect(panel.querySelectorAll('input[type="radio"]')).toHaveLength(2));
  const summary = panel.querySelector('[data-exclusion-coverage]')!;
  expect(summary.textContent).toContain('Read when this review opened.');
  expect(Array.from(summary.querySelectorAll('li'), item => item.textContent)).toEqual(displayed);
  expect(summary.textContent?.includes('No active exclusions for this employer apply to this goal.')).toBe(!coverage.length);
  expect(panel.textContent).not.toContain('Existing private reason');
  expect(panel.querySelector(':checked')).toBeNull();
  for (const scope of ['this-goal', 'all-goals'] as const) {
    const choice = panel.querySelector<HTMLInputElement>(`input[value="${scope}"]`)!;
    expect(choice.disabled).toBe(coverage.includes(scope));
  }
  const confirm = panel.querySelector<HTMLButtonElement>('[data-exclusion-action="confirm"]')!;
  if (coverage.length === 2) {
    expect(confirm.hidden).toBe(true);
    expect(panel.textContent).toContain('Open Excluded employers from Opportunities');
    expect(panel.textContent).toContain('reinstating one leaves the other in effect');
  } else {
    expect(confirm.getAttribute('aria-disabled')).toBe('true');
  }
  expect(document.activeElement).toBe(panel.querySelector('h2'));
  expect(panel.querySelector('[data-exclusion-action="back"]')?.textContent).toBe('Back to saved company');
  await click('[data-exclusion-action="back"]');
  await vi.waitFor(() => expect(native).toHaveBeenCalledTimes(4));
  expect(native.mock.calls).toEqual([
    [command, input(goalEntry, 'shelf', { after: null })],
    [command, input(companyEntry, 'identify', { evidence })],
    [command, input(companyEntry, 'review-exclusion', { evidence })],
    [command, input(companyEntry, 'leave-exclusion', { review: exclusion.review })],
  ]);
  expect(document.activeElement).toBe(root.querySelector('[data-exclusion-action="exclude"]'));
});

it('uses a separate native command and preserves passive Check after a timed-out note Save', async () => {
  vi.useFakeTimers();
  try {
    const editor = handle(30);
    const fresh = handle(31);
    const call = vi.fn<Invoke>().mockResolvedValueOnce({ status: 'ready', editor, text: null })
      .mockImplementationOnce(() => new Promise(() => {}))
      .mockResolvedValueOnce({ status: 'ready', editor: fresh, text: 'Synthetic private note' });
    const port = createEmployerExclusionOption(call).forSavedCompany(child()).privateExperience!;
    const view = new AbortController().signal;
    expect(await port.open({ kind: 'company', evidence }, view)).toEqual({ status: 'ready', editor, text: null });
    expect(await port.remove(editor, new AbortController().signal)).toEqual({ status: 'unavailable' });
    const pending = port.save(editor, 'Synthetic private note', view);
    await vi.advanceTimersByTimeAsync(60_000);
    await expect(pending).resolves.toEqual({ status: 'not-confirmed' });
    expect(await port.save(editor, 'Synthetic private note', view)).toEqual({ status: 'unavailable' });
    expect(await port.check(editor, view)).toEqual({ status: 'ready', editor: fresh, text: 'Synthetic private note' });
    expect(call.mock.calls).toEqual([
      ['visit_private_experience', input(companyEntry, 'open-company', { evidence })],
      ['visit_private_experience', input(companyEntry, 'save', { editor, location: 'company', text: 'Synthetic private note' })],
      ['visit_private_experience', input(companyEntry, 'check', { editor, location: 'company' })],
    ]);
  } finally { vi.useRealTimers(); }
});

it('validates history note selectors across the shelf and withholds malformed private replies', async () => {
  const selector = handle(40);
  const closedNote = handle(41);
  const withNotes = { ...shelf, decisions: [
    { ...shelf.decisions[0], note: selector },
    { ...closed, applicableCoverage: [], note: closedNote },
  ] };
  const editor = handle(42);
  const call = vi.fn<Invoke>().mockResolvedValueOnce({
    ...withNotes, decisions: [{ ...shelf.decisions[0], note: exclusion.original }],
  }).mockResolvedValueOnce(withNotes)
    .mockResolvedValueOnce({ status: 'ready', editor, text: 'Synthetic private note', extra: 'unexpected' })
    .mockResolvedValueOnce({ status: 'ready', editor, text: null });
  const port = createEmployerExclusionOption(call).forGoal(goal());
  const view = new AbortController().signal;
  expect(await port.readShelf(null, view)).toEqual({ status: 'unavailable' });
  expect(await port.privateExperience!.open({ kind: 'history', note: selector }, view))
    .toEqual({ status: 'unavailable' });
  expect(await port.readShelf(null, view)).toEqual(withNotes);
  expect(await port.privateExperience!.open({ kind: 'history', note: selector }, view))
    .toEqual({ status: 'unavailable' });
  expect(await port.privateExperience!.open({ kind: 'history', note: closedNote }, view))
    .toEqual({ status: 'ready', editor, text: null });
  expect(call.mock.calls.slice(2)).toEqual([
    ['visit_private_experience', input(goalEntry, 'open-history', { note: selector })],
    ['visit_private_experience', input(goalEntry, 'open-history', { note: closedNote })],
  ]);
});

it('accepts text only on authorized reads and projects recorded writes from the approved input', async () => {
  const opening = handle(50);
  const saved = handle(51);
  const removed = handle(52);
  const text = 'Synthetic note';
  const recorded = (editor: string) => ({ status: 'recorded', editor });
  const call = vi.fn<Invoke>().mockResolvedValueOnce(recorded(opening))
    .mockResolvedValueOnce({ status: 'ready', editor: opening, text: null })
    .mockResolvedValueOnce(recorded(saved))
    .mockResolvedValueOnce(recorded(removed))
    .mockResolvedValueOnce({ status: 'ready', editor: handle(53), text })
    .mockResolvedValueOnce(recorded(handle(54)));
  const port = createEmployerExclusionOption(call).forSavedCompany(child()).privateExperience!;
  const view = new AbortController().signal;
  expect(await port.open({ kind: 'company', evidence }, view)).toEqual({ status: 'unavailable' });
  expect(await port.open({ kind: 'company', evidence }, view)).toEqual({ status: 'ready', editor: opening, text: null });
  expect(await port.save(opening, text, view)).toEqual({ status: 'ready', editor: saved, text });
  expect(await port.remove(saved, view)).toEqual({ status: 'ready', editor: removed, text: null });
  expect(await port.save(removed, text, view)).toEqual({ status: 'not-confirmed' });
  expect(await port.check(removed, view)).toEqual({ status: 'not-confirmed' });
  expect(call).toHaveBeenCalledTimes(6);
});

it.each(['goal', 'company'] as const)('keeps a private draft through top-level %s navigation until explicit discard', async kind => {
  const target: Goal = { id: handle(20), title: owner.goal, aim: null, createdAt: '2026-12-19T13:01:00.000Z' };
  const company = { company: handle(21), name: employer.name, officialDomain: employer.officialDomain, qualifier: employer.officialCue };
  const source = {
    name: company.name, officialDomain: company.officialDomain, qualifier: company.qualifier,
    publisher: company.name, sourceUrl: 'https://alder.example/rail', finalUrl: 'https://alder.example/rail',
    observedAt: 1_700_000_000, publisherDate: null, excerpt: 'Alder Rail publishes separately.', channel: null,
  };
  const retained = vi.fn<Invoke>(async name => {
    switch (name) {
      case 'open_saved_goal_entry': return { goal: target, entry: goalEntry };
      case 'enter_followed_companies': return companyEntry;
      case 'read_followed_companies_shelf': return { status: 'available', companies: [company] };
      case 'read_followed_company': return {
        company, evidence, reason: 'Existing reason', original: source, current: source,
        checkStatus: 'confirmed', history: [], more: null,
      };
      default: return null;
    }
  });
  const note = handle(22);
  const ownEditor = handle(23);
  const mutation = deferred<unknown>();
  const native = vi.fn<Invoke>(async (commandName, args) => {
    const request = args?.input as { action?: string } | undefined;
    if (commandName === 'visit_private_experience') {
      return request?.action === 'save' ? mutation.promise : { status: 'ready', editor: ownEditor, text: null };
    }
    if (request?.action === 'identify') return { status: 'verified', employer };
    return { ...shelf, decisions: shelf.decisions.map(row => ({ ...row, note })), next: null };
  });
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: target }),
    get: vi.fn().mockResolvedValue({ ok: true, value: target }),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: vi.fn(),
  };
  const root = document.createElement('main');
  document.body.append(root);
  dispose = mountApp(root, {
    adapter, retainedInvoke: retained, entrance: false, employerExclusion: createEmployerExclusionOption(native),
  }).dispose;
  async function press(find: () => HTMLButtonElement | undefined | null) {
    await vi.waitFor(() => expect(find()).toBeTruthy());
    find()!.click();
  }
  const action = (name: string) => () => root.querySelector<HTMLButtonElement>(name);
  const label = (name: string) => () => [...root.querySelectorAll('button')].find(button => button.textContent === name);
  await press(action('[data-action="open-recent"]'));
  if (kind === 'company') {
    await press(action('[data-action="open-followed-companies"]'));
    await press(action(`[data-company-row="${company.company}"]`));
  } else {
    await press(action('[data-exclusion-action="open"]'));
  }
  await press(label('Open private note'));
  await press(label('Add note'));
  const draft = root.querySelector('textarea')!;
  draft.value = 'Synthetic unfinished note';
  draft.dispatchEvent(new Event('input'));
  const leave = kind === 'company'
    ? action('[data-action="back-from-followed-companies"]') : action('[data-action="today"]');
  await press(leave);
  await press(label('Keep editing'));
  expect(root.querySelector('textarea')?.value).toBe('Synthetic unfinished note');
  await press(label('Save note'));
  await vi.waitFor(() => expect(native).toHaveBeenCalledWith(
    'visit_private_experience', input(kind === 'company' ? companyEntry : goalEntry, 'save', {
      editor: ownEditor, location: kind === 'company' ? 'company' : 'history', text: draft.value,
    }),
  ));
  await press(leave);
  expect(root.querySelector('textarea')?.value).toBe('Synthetic unfinished note');
  mutation.resolve({ status: 'invalid' });
  await vi.waitFor(() => expect(label('Save note')()?.disabled).toBe(false));
  await press(leave);
  await press(label('Discard changes'));
  await press(leave);
  expect(root.querySelector('.private-experience')).toBeNull();
});

it('refuses history and extra selectors in the ordinary note adapter', async () => {
  const editor = handle(70);
  const call = vi.fn<Invoke>().mockResolvedValue({ status: 'ready', editor, text: null });
  const port = createCompanyNotePort(call, work => work(companyEntry), document, vi.fn());
  const view = new AbortController().signal;
  expect(await port.open({ kind: 'history', note: evidence }, view)).toEqual({ status: 'unavailable' });
  const extraTarget = { kind: 'company', evidence, note: decision } as const;
  expect(await port.open(extraTarget, view)).toEqual({ status: 'unavailable' });
  expect(await port.save(editor, 'Unauthorized note', view)).toEqual({ status: 'unavailable' });
  expect(call).not.toHaveBeenCalled();
  expect(await port.open({ kind: 'company', evidence }, view)).toEqual({ status: 'ready', editor, text: null });
  expect(call.mock.calls).toEqual([
    ['visit_company_note', { input: { entry: companyEntry, action: 'open-company', evidence } }],
  ]);
  expect(await port.remove(editor, new AbortController().signal)).toEqual({ status: 'unavailable' });
  expect(call).toHaveBeenCalledTimes(1);
});

it('passes on that an expired note editor wrote nothing and retires it', async () => {
  const editor = handle(70);
  const call = vi.fn<Invoke>()
    .mockResolvedValueOnce({ status: 'ready', editor, text: null })
    .mockResolvedValue({ status: 'expired' });
  const port = createCompanyNotePort(call, work => work(companyEntry), document, vi.fn());
  const view = new AbortController().signal;
  await port.open({ kind: 'company', evidence }, view);
  expect(await port.save(editor, 'Synthetic experience', view)).toEqual({ status: 'expired' });
  expect(await port.check(editor, view)).toEqual({ status: 'unavailable' });
  expect(call).toHaveBeenCalledTimes(2);
});

it('asks for one stopped save action through the note command and passes on the state it finds', async () => {
  const editor = handle(70);
  const call = vi.fn<Invoke>()
    .mockResolvedValueOnce({ status: 'set-up-again' })
    .mockResolvedValueOnce({ status: 'ready', editor, text: null })
    .mockResolvedValueOnce({ status: 'finish-save' })
    .mockResolvedValueOnce({ status: 'recorded', editor })
    .mockRejectedValueOnce('unavailable')
    .mockRejectedValueOnce('busy');
  const port = createCompanyNotePort(call, work => work(companyEntry), document, vi.fn());
  const view = new AbortController().signal;
  const target = { kind: 'company', evidence } as const;
  expect(await port.open(target, view)).toEqual({ status: 'set-up-again' });
  expect(await port.recover('set-up', target, view)).toEqual({ status: 'ready', editor, text: null });
  expect(await port.recover('finish', target, view)).toEqual({ status: 'finish-save' });
  expect(await port.recover('set-up', target, view)).toEqual({ status: 'not-confirmed' });
  expect(await port.recover('set-up', target, view)).toEqual({ status: 'not-confirmed' });
  // A command which was never started is not one without an answer.
  expect(await port.recover('finish', target, view)).toEqual({ status: 'busy' });
  expect(call.mock.calls).toEqual(['open-company', 'set-up', 'finish-save', 'set-up', 'set-up', 'finish-save'].map(action =>
    ['visit_company_note', { input: { entry: companyEntry, action, evidence } }]));
});
