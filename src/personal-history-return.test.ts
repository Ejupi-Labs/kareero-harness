// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import { openPersonGoal } from './retained-search-entry';

const id = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;
const goal: Goal = { id: id(1), title: 'Coastal survey', aim: null, createdAt: '2026-03-01T10:00:00.000Z' };
const campaignId = id(2), assessmentId = id(3), namesakeId = id(4), parent = id(5), child = id(6), restored = id(7);
const command = 'return_from_personal_application_history';
const ordinary = 'return_from_prior_application_history';
const reference = { goalTitle: goal.title, title: 'Field surveyor', organization: null,
  sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/42' };
const base: CampaignShortlist['eligible'][number] = {
  campaignId, assessmentId, title: reference.title, organization: reference.organization,
  sourceUrl: reference.sourceUrl, location: null, sourceHost: 'boards.greenhouse.io',
  disposition: 'eligible', rank: 1, findings: [], holds: [], unresolvedCitations: [],
};
const namesake = { ...base, assessmentId: namesakeId, sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/41' };
const shortlist: CampaignShortlist = { goalId: goal.id, eligible: [namesake, base], otherDecisions: [] };
const full = { goalId: goal.id, campaignId, assessmentId, posting: reference, activeCount: 2, withdrawnCount: 1,
  latest: { reportedChannel: 'email', applicationDate: '2024-02-29' }, unsettled: true };

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
});

type Override = (name: string, args?: Record<string, unknown>) => unknown;

function native(reply: Promise<unknown>, mode: 'personal' | 'combined' | 'unavailable' = 'personal', override?: Override) {
  const operations = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as { entry: string; row?: { campaignId: string; assessmentId: string } };
    const replaced = override?.(name, args);
    if (replaced !== undefined) return replaced;
    if (name === 'open_saved_goal_entry') return { goal, entry: parent };
    if (name === 'enter_prior_application_history' && input.entry === parent
        && input.row?.campaignId === campaignId && input.row.assessmentId === assessmentId) return child;
    if (name === 'read_prior_application_posting' && input.entry === child) return reference;
    if (name === 'read_prior_application_history' && input.entry === child && mode === 'combined') {
      return { posting: reference, reports: [], attempts: [], continuation: null };
    }
    if (name === 'read_personal_application_reports' && input.entry === child && mode === 'personal') {
      return { kind: 'available', posting: reference, originals: [], reports: [] };
    }
    if (name === command && input.entry === child) return reply;
    if (name === ordinary && input.entry === child) return restored;
    if (name === 'leave_saved_goal_entry') return;
    throw new Error('Unavailable');
  });
  return operations;
}

async function mounted(reply: Promise<unknown>, mode?: 'combined' | 'unavailable',
  fresh: Promise<CampaignShortlist> = Promise.resolve(shortlist), override?: Override) {
  const call = native(reply, mode, override);
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected goal write'); },
  };
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn(async () => shortlist).mockResolvedValueOnce(shortlist).mockImplementationOnce(() => fresh);
  dispose = mountApp(host, { adapter, readCampaignShortlist: read, retainedInvoke: call, entrance: false, campaignEmailHistory: false,
    careerDocumentsInvoke: vi.fn(async () => { throw new Error('Document unavailable'); }) }).dispose;
  const find = (selector: string) => host.querySelector<HTMLButtonElement>(selector);
  const history = (row = base) => find(`[aria-label^="Application history"][aria-label$="${row.sourceUrl}"]`);
  const back = () => [...host.querySelectorAll<HTMLButtonElement>('button')]
    .find(button => button.textContent === 'Back to Campaign shortlist');
  const summary = () => host.querySelector<HTMLElement>('.personal-history-summary');
  const openGoal = async () => {
    await vi.waitFor(() => expect(find('[data-action="open-recent"]')).toBeTruthy());
    find('[data-action="open-recent"]')!.click();
    await vi.waitFor(() => expect(history()).toBeTruthy());
  };
  await openGoal();
  expect(summary()).toBeNull();
  history()!.click();
  await vi.waitFor(() => expect(call.mock.calls.some(([name]) => name ===
    (mode === 'combined' ? 'read_prior_application_history' : 'read_personal_application_reports'))).toBe(true));
  // Let the settled History render (or its refusal) set its Back behavior.
  await vi.waitFor(() => expect(host.querySelector('[aria-busy="true"]')).toBeNull());
  return { call, host, history, back, summary, read, openGoal, today: () => find('[data-action="today"]')! };
}

it('shows only the returned namesake with the exact current public occurrence and preserves its invoker', async () => {
  const pending = deferred<unknown>();
  const fresh = deferred<CampaignShortlist>();
  const view = await mounted(pending.promise, undefined, fresh.promise);
  view.back()!.click();
  await vi.waitFor(() => expect(view.call).toHaveBeenCalledWith(command, { input: { entry: child } }));
  pending.resolve({ entry: restored, summary: full });
  expect(view.summary()).toBeNull();
  fresh.resolve({ ...shortlist, eligible: [namesake, { ...base, organization: undefined }] });
  await vi.waitFor(() => expect(view.summary()).toBeTruthy());
  const action = view.history()!;
  expect(view.summary()?.nextElementSibling).toBe(action.parentElement);
  expect(view.summary()?.textContent).toContain('Reported by you');
  expect(view.summary()?.textContent).toContain('Email');
  expect(view.summary()?.textContent).toContain('2024-02-29');
  expect(view.summary()?.textContent).toContain('1 more current report');
  expect(view.summary()?.textContent).toContain('1 withdrawn report');
  expect(view.summary()?.textContent).toContain('Check');
  expect(view.history(namesake)?.closest('li')?.querySelector('.personal-history-summary')).toBeNull();
  expect(action.previousElementSibling?.textContent).toBe('Prepare application');
  expect(document.activeElement).toBe(action);
  expect(view.call.mock.calls.filter(([name]) => name === command || name === ordinary)).toEqual([[command, { input: { entry: child } }]]);
  view.today().click();
  await view.openGoal();
  expect(view.summary()).toBeNull();
});

it('clears the first offer’s private cue when opening and returning from the other offer’s packet', async () => {
  const view = await mounted(Promise.resolve({ entry: restored, summary: full }));
  view.back()!.click();
  await vi.waitFor(() => expect(view.summary()).toBeTruthy());
  const summary = view.summary()!;
  const originalHistory = view.history()!;
  const otherHistory = view.history(namesake)!;
  const otherPrepare = otherHistory.previousElementSibling as HTMLButtonElement;
  const accessibleName = originalHistory.getAttribute('aria-label');
  expect(document.activeElement).toBe(originalHistory);
  expect(summary.nextElementSibling).toBe(originalHistory.parentElement);
  expect(summary.hasAttribute('data-focus-identity')).toBe(true);
  expect(summary.id).not.toBe('');
  expect(originalHistory.getAttribute('aria-describedby')).toBe(summary.id);
  expect(otherHistory.hasAttribute('aria-describedby')).toBe(false);
  expect(otherPrepare.textContent).toBe('Prepare application');

  otherPrepare.focus();
  otherPrepare.click();
  const backToCandidates = () => [...view.host.querySelectorAll<HTMLButtonElement>('button')]
    .find(button => button.textContent === 'Back to candidates');
  await vi.waitFor(() => expect(backToCandidates()).toBeTruthy());
  expect(view.summary()).toBeNull();
  expect(originalHistory.hasAttribute('aria-describedby')).toBe(false);

  backToCandidates()!.focus();
  backToCandidates()!.click();
  expect(view.history()).toBe(originalHistory);
  expect(originalHistory.getAttribute('aria-label')).toBe(accessibleName);
  expect(originalHistory.hasAttribute('aria-describedby')).toBe(false);
  expect(view.summary()).toBeNull();
  expect(document.activeElement).toBe(otherPrepare);
  expect(view.call.mock.calls.filter(([name]) => name === command || name === ordinary))
    .toEqual([[command, { input: { entry: child } }]]);
});

it.each([
  { summary: null, message: 'Personal history unavailable' },
  { summary: { ...full, latest: null, activeCount: 0, withdrawnCount: 0, unsettled: false }, message: 'No personal reports recorded' },
  { summary: { ...full, latest: null, activeCount: 0, withdrawnCount: 20, unsettled: false }, message: '20 withdrawn reports' },
  { summary: { ...full, latest: null, activeCount: 0, withdrawnCount: 0, unsettled: true }, message: 'Check' },
  { summary: { ...full, latest: { reportedChannel: 'unknown', applicationDate: null }, activeCount: 20, withdrawnCount: 0, unsettled: false },
    message: 'Unknown' },
])('uses limited row copy for $message', async ({ summary, message }) => {
  const view = await mounted(Promise.resolve({ entry: restored, summary }));
  view.back()!.click();
  await vi.waitFor(() => expect(view.summary()?.textContent).toContain(message));
  if (message !== 'No personal reports recorded') expect(view.summary()?.textContent).not.toContain('No personal reports recorded');
});

it.each([
  { name: 'duplicate occurrence', eligible: [namesake, base, base] },
  { name: 'superseded occurrence', eligible: [namesake, { ...base, assessmentId: id(8) }] },
  { name: 'substituted reference', eligible: [namesake, { ...base, organization: 'Another organization' }] },
])('suppresses a valid response after a $name', async ({ eligible }) => {
  const view = await mounted(Promise.resolve({ entry: restored, summary: full }), undefined,
    Promise.resolve({ ...shortlist, eligible }));
  view.back()!.click();
  await vi.waitFor(() => expect(view.history(namesake)).toBeTruthy());
  expect(view.summary()).toBeNull();
  expect(view.call.mock.calls.filter(([name]) => name === command)).toHaveLength(1);
});

it.each([
  { name: 'mixed applicant goal', summary: { ...full, goalId: id(8) } },
  { name: 'mixed selected row', summary: { ...full, assessmentId: namesakeId } },
  { name: 'foreign public reference', summary: { ...full, posting: { ...reference, sourceUrl: namesake.sourceUrl } } },
  { name: 'omitted organization', summary: { ...full, posting: { goalTitle: goal.title, title: base.title, sourceUrl: base.sourceUrl } } },
  { name: 'impossible count', summary: { ...full, activeCount: 20 } },
  { name: 'invalid calendar day', summary: { ...full, latest: { reportedChannel: 'email', applicationDate: '2025-02-29' } } },
  { name: 'unrecognized channel', summary: { ...full, latest: { reportedChannel: 'website', applicationDate: null } } },
  { name: 'report reference', summary: { ...full, reportId: id(9) } },
  { name: 'extra reply field', summary: full, extra: true },
])('never renders a response with $name', async ({ summary, extra }) => {
  const view = await mounted(Promise.resolve({ entry: restored, summary, ...(extra ? { requestId: id(9) } : {}) }));
  view.back()!.click();
  await vi.waitFor(() => expect(view.history()).toBeTruthy());
  expect(view.summary()).toBeNull();
  expect(view.call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: restored } });
});

it.each(['combined', 'unavailable'] as const)('uses the ordinary UUID return for %s History', async mode => {
  const view = await mounted(Promise.resolve({ entry: restored, summary: full }), mode);
  view.back()!.click();
  await vi.waitFor(() => expect(view.history()).toBeTruthy());
  expect(view.call).toHaveBeenCalledWith(ordinary, { input: { entry: child } });
  expect(view.call.mock.calls.some(([name]) => name === command)).toBe(false);
  expect(view.summary()).toBeNull();
});

it('retires a late restored object after navigation and does not request another summary', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(pending.promise);
  view.back()!.click();
  await vi.waitFor(() => expect(view.call).toHaveBeenCalledWith(command, { input: { entry: child } }));
  view.today().click();
  pending.resolve({ entry: restored, summary: full });
  await vi.waitFor(() => expect(view.call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: restored } }));
  expect(view.summary()).toBeNull();
  expect(view.call.mock.calls.filter(([name]) => name === command || name === ordinary)).toHaveLength(1);
});

it('abandons History without ever requesting a summary', async () => {
  const view = await mounted(Promise.resolve({ entry: restored, summary: full }));
  view.today().click();
  await vi.waitFor(() => expect(view.call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: child } }));
  expect(view.call.mock.calls.some(([name]) => name === command || name === ordinary)).toBe(false);
});

it('keeps focus and selected text where the reader moved while the private response was pending', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(pending.promise);
  view.back()!.click();
  await vi.waitFor(() => expect(view.call).toHaveBeenCalledWith(command, { input: { entry: child } }));
  const elsewhere = view.today();
  elsewhere.focus();
  document.getSelection()!.selectAllChildren(elsewhere);
  pending.resolve({ entry: restored, summary: full });
  await vi.waitFor(() => expect(view.summary()).toBeTruthy());
  expect(document.activeElement).toBe(elsewhere);
  expect(document.getSelection()?.toString()).toBe('Today');
});

it('retires an object issued after transfer timeout while suppressing the private reply', async () => {
  vi.useFakeTimers();
  const pending = deferred<unknown>();
  const call = native(pending.promise);
  const opened = openPersonGoal(goal.id, call);
  await opened.goal;
  const history = opened.entry.openApplicationHistory({ campaignId, assessmentId })!;
  expect(await history.useCurrent(async entry => entry)).toBe(child);
  const returned = history.returnToParent(true)!;
  const result = returned.takePersonalHistoryReturn();
  await vi.advanceTimersByTimeAsync(10_001);
  expect(await result).toBeUndefined();
  pending.resolve({ entry: restored, summary: full });
  await vi.advanceTimersByTimeAsync(0);
  expect(call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: restored } });
  expect(call.mock.calls.filter(([name]) => name === command || name === ordinary)).toHaveLength(1);
});

const applied = { reportId: id(10), origin: 'applicant_reported', revision: 1, savedAt: '2026-03-01T10:00:00Z',
  changedAt: '2026-03-01T10:00:00Z', withdrawn: false, reportedChannel: 'email', applicationDate: '2024-02-29' };
const appliedOriginal = { reportedChannel: applied.reportedChannel, applicationDate: applied.applicationDate,
  requestId: id(11), saveNumber: 1, state: 'committed_original',
  receipt: { kind: 'committed_original', posting: reference, requestId: id(11), report: applied } };

it.each(['back', 'today', 'settings'] as const)(
  'asks before an unsaved employer response is lost through %s', async exit => {
    const view = await mounted(deferred<unknown>().promise, undefined, undefined, (name, args) => {
      if (name === 'read_personal_application_reports') return { kind: 'available', posting: reference,
        reports: [applied], originals: [appliedOriginal], newReport: 'offered' };
      const input = args?.input as { identity: unknown; expectedRevision: number };
      if (name === 'offer_prior_application_report_response') return { posting: reference, identity: input.identity,
        expectedRevision: input.expectedRevision, expectedSequence: 0, requestId: id(12) };
    });
    const button = (label: string) => [...view.host.querySelectorAll<HTMLButtonElement>('button')]
      .find(node => node.textContent === label && !node.closest('[hidden]'))!;
    await vi.waitFor(() => expect(button('Record a response')).toBeTruthy());
    button('Record a response').click();
    await vi.waitFor(() => expect(view.host.querySelector('textarea')).toBeTruthy());
    await vi.waitFor(() => expect(view.host.querySelector('form[aria-busy]')).toBeNull());
    const note = view.host.querySelector('textarea')!;
    note.value = 'Prepare a short site survey plan.';
    note.dispatchEvent(new Event('input', { bubbles: true }));
    const leave = () => exit === 'back' ? view.back()!.click()
      : exit === 'today' ? view.today().click()
        : view.host.querySelector<HTMLButtonElement>('[data-action="settings"]')!.click();
    leave();
    expect(note.isConnected).toBe(true);
    expect(document.activeElement?.textContent).toBe('Leave this response?');
    button('Keep editing').click();
    expect(note.value).toBe('Prepare a short site survey plan.');
    leave();
    button('Discard response').click();
    expect(note.isConnected).toBe(false);
    leave();
    await vi.waitFor(() => expect(view.host.textContent).not.toContain('Reported by you'));
    expect(view.call.mock.calls.some(([name]) => name === 'save_prior_application_report_response')).toBe(false);
  });
