// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalDraftReview } from './goal-draft-review';
import { createDraftAdapter, type DraftReceipt } from './local-goal-drafts';
import { mountApp } from './main';
import { createGoalAdapter, type Invoke } from './local-goals';
import { createSearchAdapter } from './local-search';
const pending: DraftReceipt = {
  version: 1,
  requestId: '2250f33c-1d3d-41de-8625-467ae2f927ef',
  goalId: 'a506a4ff-fd90-4c79-8ddb-1a11953f1003',
  title: 'Original',
  aim: 'Working locally',
  status: 'pending',
};
const final = { ...pending, title: 'Edited title', aim: 'First\nSecond', status: 'confirmed' as const };
const root = document.createElement('main');
function byText(text: string) {
  const result = [...root.querySelectorAll('button')].find((b) => b.textContent === text);
  if (!result) throw new Error('Missing button ' + text);
  return result;
}
const flush = async () => {
  for (let turn = 0; turn < 12; turn++) await Promise.resolve();
};
afterEach(() => {
  root.replaceChildren();
  root.remove();
  vi.useRealTimers();
});
it('recovers the exact edited saved goal from an unanswered confirmation in the normal desktop route', async () => {
  document.body.append(root);
  vi.useFakeTimers();
  const native = vi.fn<Invoke>().mockImplementation(async (command) => {
    if (command === 'read_pending_goal_draft') return pending;
    if (command === 'confirm_goal_draft') return new Promise(() => {});
    if (command === 'check_goal_draft') return final;
    throw new Error('unexpected command');
  });
  const goalNative = vi.fn<Invoke>().mockImplementation(async (command) => {
    if (command === 'get_today') return { recentGoal: null };
    if (command === 'get_goal')
      return {
        id: pending.goalId,
        title: final.title,
        aim: final.aim,
        createdAt: '2026-11-29T13:40:00.123Z',
      };
    throw new Error('unexpected');
  });
  const search = vi.fn<Invoke>().mockImplementation(async (command) => {
    if (command === 'get_goal_search') return { status: 'absent' };
    if (command === 'return_to_goal_search') return { goalId: final.goalId, checkpoint: null, attempts: [] };
    throw new Error('Unexpected search command');
  });
  const app = mountApp(root, {
    entrance: false,
    draftAdapter: createDraftAdapter(native, 20),
    adapter: createGoalAdapter(goalNative),
    searchAdapter: createSearchAdapter(search),
  });
  try {
    await flush();
    byText('Review goal draft').click();
    await flush();
    expect(root.textContent).toContain(pending.requestId);
    expect(root.textContent).toContain(pending.goalId);
    root.querySelector<HTMLInputElement>('form input')!.value = ' Edited title ';
    root.querySelector('textarea')!.value = 'First\nSecond';
    byText('Confirm and save goal').click();
    await vi.advanceTimersByTimeAsync(21);
    expect(native).toHaveBeenCalledWith('confirm_goal_draft', {
      input: { requestId: pending.requestId, goalId: pending.goalId, title: final.title, aim: final.aim },
    });
    expect(byText('Check this request')).toBe(document.activeElement);
    byText('Check this request').click();
    await flush();
    expect(native).toHaveBeenCalledWith('check_goal_draft', { requestId: pending.requestId });
    for (const field of [final.requestId, final.goalId, final.title, final.aim])
      expect(root.textContent).toContain(field);
    expect(root.querySelector('.goal-aim')?.textContent).toBe('Aim First\nSecond');
    byText('Open saved goal').click();
    await flush();
    expect(goalNative).toHaveBeenCalledWith('get_goal', { input: { id: final.goalId } });
    expect(root.textContent).toContain('Search');
    expect(root.textContent).toContain(final.title);
    expect(search).toHaveBeenCalledTimes(2);
    expect(search).toHaveBeenCalledWith('get_goal_search', { input: { goalId: final.goalId } });
    expect(search).toHaveBeenCalledWith('return_to_goal_search', { goalId: final.goalId, command: { kind: 'read' } });
    expect(native.mock.calls.filter(([cmd]) => cmd === 'confirm_goal_draft')).toHaveLength(1);
  } finally {
    app.dispose();
  }
});
it('keeps an unavailable read separate from empty and rejects a different identity on recovery', async () => {
  document.body.append(root);
  const responses = vi
    .fn<Invoke>()
    .mockResolvedValueOnce(pending)
    .mockRejectedValueOnce(new Error('unknown'))
    .mockResolvedValueOnce({ ...final, goalId: '783a6085-9d8c-4a3b-9742-660366315384' })
    .mockResolvedValueOnce(final);
  const open = vi.fn();
  const review = mountGoalDraftReview(root, createDraftAdapter(responses), vi.fn(), open, {
    requestId: null,
  });
  try {
    await flush();
    byText('Confirm and save goal').click();
    await flush();
    byText('Check this request').click();
    await flush();
    expect(root.textContent).toContain('Couldn’t check');
    expect(root.textContent).not.toContain('Open saved goal');
    byText('Try checking again').click();
    await flush();
    byText('Open saved goal').click();
    expect(open).toHaveBeenCalledWith(final.goalId);
  } finally {
    review.dispose();
  }
});
it('does not send invalid fields and declines only the original selection', async () => {
  document.body.append(root);
  const native = vi
    .fn<Invoke>()
    .mockResolvedValueOnce(pending)
    .mockResolvedValueOnce({ ...pending, status: 'declined' });
  const review = mountGoalDraftReview(root, createDraftAdapter(native), vi.fn(), vi.fn(), {
    requestId: null,
  });
  try {
    await flush();
    const title = root.querySelector<HTMLInputElement>('form input')!;
    title.value = ' ';
    byText('Confirm and save goal').click();
    await flush();
    expect(title).toBe(document.activeElement);
    expect(native).toHaveBeenCalledTimes(1);
    byText('Decline draft').click();
    await flush();
    expect(native).toHaveBeenCalledWith('decline_goal_draft', {
      input: { requestId: pending.requestId, goalId: pending.goalId },
    });
    expect(root.textContent).toContain('Draft declined.');
    expect(root.textContent).not.toContain('Open saved goal');
  } finally {
    review.dispose();
  }
});
it('bounds all four native calls, including both readbacks', async () => {
  vi.useFakeTimers();
  const adapter = createDraftAdapter(() => new Promise(() => {}), 10);
  const outcomes = Promise.allSettled([
    adapter.pending(),
    adapter.check(pending.requestId),
    adapter.confirm(final),
    adapter.decline(pending),
  ]);
  await vi.advanceTimersByTimeAsync(11);
  expect((await outcomes).map((r) => r.status)).toEqual(['rejected', 'rejected', 'rejected', 'rejected']);
});

it('can check an earlier confirmed request after restart while another draft is waiting', async () => {
  document.body.append(root);
  const other: DraftReceipt = {
    ...pending, requestId: '4b9e8a7c-261b-46ed-816c-cd01df1f6c68',
    goalId: 'df76f525-8850-48b0-98a6-1271dcbfcc36', title: 'Unrelated waiting draft',
  };
  const read = vi.fn<Invoke>().mockImplementation(async (command, args) => {
    if (command === 'read_pending_goal_draft') return other;
    if (command === 'check_goal_draft' && args?.requestId === final.requestId) return final;
    throw new Error('unexpected operation');
  });
  const open = vi.fn();
  const review = mountGoalDraftReview(root, createDraftAdapter(read), vi.fn(), open, { requestId: null });
  try {
    await flush();
    expect(root.querySelector<HTMLInputElement>('form input')!.value).toBe(other.title);
    root.querySelector('summary')!.click();
    root.querySelector<HTMLInputElement>('details input')!.value = final.requestId;
    byText('Check request').click();
    await flush();
    for (const field of [final.requestId, final.goalId, final.title, final.aim]) expect(root.textContent).toContain(field);
    byText('Open saved goal').click();
    expect(open).toHaveBeenCalledWith(final.goalId);
    byText('Check for another draft').click();
    await flush();
    expect(root.querySelector<HTMLInputElement>('form input')!.value).toBe(other.title);
    expect(read.mock.calls.map(([command]) => command)).toEqual([
      'read_pending_goal_draft', 'check_goal_draft', 'read_pending_goal_draft',
    ]);
  } finally { review.dispose(); }
});

it('asks before leaving while another request hides my edits to the first', async () => {
  document.body.append(root);
  const other = { ...pending, requestId: '8a1f33c0-1d3d-41de-8625-467ae2f927ef', title: 'Other' };
  const back = vi.fn();
  let approve: ((signal: AbortSignal) => unknown) | undefined;
  mountGoalDraftReview(root, { pending: async () => pending, check: async () => other,
    confirm: vi.fn(), decline: vi.fn() } as never, back, vi.fn(), { requestId: null },
  { holdLeave: owner => { approve = owner.approve; return () => {}; } });
  await flush();
  const aim = root.querySelector('textarea')!;
  aim.value = 'My aim';
  aim.dispatchEvent(new Event('input', { bubbles: true }));
  root.querySelector<HTMLInputElement>('details input')!.value = other.requestId;
  byText('Check request').click();
  await flush();
  expect(root.querySelector<HTMLInputElement>('form input')!.value).toBe('Other');
  void approve!(new AbortController().signal);
  expect(byText('Keep editing')).toBeTruthy();
});

function editAim(value: string) {
  const aim = root.querySelector('textarea')!;
  aim.value = value;
  aim.dispatchEvent(new Event('input', { bubbles: true }));
}
function checkRequest(id: string) {
  root.querySelector<HTMLInputElement>('details input')!.value = id;
  byText('Check request').click();
}

it('asks before "Open saved goal" drops my edits to another request', async () => {
  document.body.append(root);
  const earlier = { ...final, requestId: '4b9e8a7c-261b-46ed-816c-cd01df1f6c68' };
  const open = vi.fn();
  const review = mountGoalDraftReview(root, { pending: async () => pending, check: async () => earlier,
    confirm: vi.fn(), decline: vi.fn() } as never, vi.fn(), open, { requestId: null });
  try {
    await flush();
    editAim('My aim');
    checkRequest(earlier.requestId);
    await flush();
    byText('Open saved goal').click();
    expect(open).not.toHaveBeenCalled();
    byText('Keep editing').click();
    expect(document.activeElement).toBe(byText('Return to your edited request'));
    byText('Open saved goal').click();
    byText('Discard unsaved wording').click();
    expect(open).toHaveBeenCalledWith(earlier.goalId);
  } finally { review.dispose(); }
});

it.each(['a failed check', 'another waiting request'] as const)('returns to my edited request after %s', async shown => {
  document.body.append(root);
  const other = { ...pending, requestId: '8a1f33c0-1d3d-41de-8625-467ae2f927ef', title: 'Other' };
  const review = mountGoalDraftReview(root, { pending: async () => pending,
    check: async (id: string) => {
      if (id === pending.requestId) return pending;
      if (shown === 'a failed check') throw new Error('not found');
      return other;
    }, confirm: vi.fn(), decline: vi.fn() } as never, vi.fn(), vi.fn(), { requestId: null });
  try {
    await flush();
    expect(root.textContent).not.toContain('Return to your edited request');
    editAim('My aim');
    checkRequest(other.requestId);
    await flush();
    byText('Return to your edited request').click();
    await flush();
    expect(root.querySelector('textarea')!.value).toBe('My aim');
    expect(root.textContent).not.toContain('Return to your edited request');
  } finally { review.dispose(); }
});

const second = { ...pending, requestId: '8a1f33c0-1d3d-41de-8625-467ae2f927ef',
  goalId: 'df76f525-8850-48b0-98a6-1271dcbfcc36', title: 'Second' };

it('asks about another request while a decision is being saved, and a late reply leaves the question', async () => {
  document.body.append(root);
  let reply: (value: unknown) => void = () => {};
  let approve: ((signal: AbortSignal) => unknown) | undefined;
  const review = mountGoalDraftReview(root, { pending: async () => pending, check: async () => second,
    confirm: () => new Promise(resolve => { reply = resolve; }), decline: vi.fn() } as never, vi.fn(), vi.fn(),
    { requestId: null }, { holdLeave: owner => { approve = owner.approve; return () => {}; } });
  try {
    await flush();
    editAim('My aim');
    checkRequest(second.requestId);
    await flush();
    editAim('Second aim');
    byText('Confirm and save goal').click();
    void approve!(new AbortController().signal);
    byText('Keep editing').click();
    expect(document.activeElement).toBe(root.querySelector('h1'));
    const answer = approve!(new AbortController().signal) as Promise<unknown>;
    reply({ ...second, status: 'confirmed' });
    await flush();
    expect(document.activeElement).toBe(byText('Keep editing'));
    byText('Discard unsaved wording').click();
    expect(await answer).toBeTruthy();
  } finally { review.dispose(); }
});

it('returns to my edited request when no draft is waiting', async () => {
  document.body.append(root);
  const earlier = { ...final, requestId: second.requestId };
  let waiting: DraftReceipt | null = pending;
  const review = mountGoalDraftReview(root, { pending: async () => waiting,
    check: async (id: string) => id === pending.requestId ? pending : earlier,
    confirm: vi.fn(), decline: vi.fn() } as never, vi.fn(), vi.fn(), { requestId: null });
  try {
    await flush();
    editAim('My aim');
    checkRequest(earlier.requestId);
    await flush();
    waiting = null;
    byText('Check for another draft').click();
    await flush();
    expect(root.textContent).toContain('No CLI goal draft is waiting.');
    byText('Return to your edited request').click();
    await flush();
    expect(root.querySelector('textarea')!.value).toBe('My aim');
  } finally { review.dispose(); }
});

it('names each request on its button when several are edited', async () => {
  document.body.append(root);
  const third = { ...pending, requestId: '4b9e8a7c-261b-46ed-816c-cd01df1f6c68' };
  const rows = [pending, second, third];
  const review = mountGoalDraftReview(root, { pending: async () => pending,
    check: async (id: string) => rows.find(row => row.requestId === id)!,
    confirm: vi.fn(), decline: vi.fn() } as never, vi.fn(), vi.fn(), { requestId: null });
  try {
    await flush();
    editAim('First aim');
    checkRequest(second.requestId);
    await flush();
    editAim('Second aim');
    checkRequest(third.requestId);
    await flush();
    expect(root.textContent).toContain('Return to your edited request ' + pending.requestId);
    byText('Return to your edited request ' + second.requestId).click();
    await flush();
    expect(root.querySelector('textarea')!.value).toBe('Second aim');
  } finally { review.dispose(); }
});
