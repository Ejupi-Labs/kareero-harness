// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCandidateReview } from './campaign-candidate-review';
import { newCriterion, newMatching, prepareMatching } from './campaign-matching';
import type { RowPacketMount } from './campaign-packet-row';
import type { Invoke } from './local-goals';
import { createOnlineDiscovery, type CandidateState } from './local-online-discovery';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const scope = { goalId: id(1), campaignId: id(2), expectedRevision: 4, operationId: id(3), recordKey: 'a'.repeat(64) };
const reviewDigest = 'b'.repeat(64);
const connection = { id: id(4), generation: id(5), model: 'review-model' };
const fact = { id: id(6), revision: id(7), kind: 'project' as const, contribution: 'I inspected valves.',
  source: 'Inspection log', confirmedAt: '2026-01-01T12:00:00.000Z' };
const matching = prepareMatching({ ...newMatching(), enabled: true, interpretation: 'review',
  criteria: [{ ...newCriterion(), accepted: 'Inspection' }], selectedFacts: [{ id: fact.id, revision: fact.revision }] }, connection)!;
const row = { title: 'Inspector', sourceUrl: 'https://work.example/jobs/5', apiUrl: null, stage: 'pending_source',
  reason: 'source_read_pending', verificationId: null, assessmentId: null, rank: null };
const other = { ...row, sourceUrl: 'https://work.example/jobs/6', stage: 'blocked', reason: 'unsupported_source' };
const eligible = { ...row, stage: 'eligible', reason: 'eligible', verificationId: id(8), assessmentId: id(9), rank: 7 };
const expiresAt = Math.floor(Date.now() / 1000) + 3600;
const snapshot = (changes: Partial<CandidateState> = {}) => ({ version: 1, ...scope, authorized: false, hasMatching: true,
  reviewDigest, matching, expiresAt, candidates: [row, other], shortlist: [], status: 'progressed', ...changes });
const result = snapshot({ candidates: [eligible, other], shortlist: [id(9)], status: 'shortlisted', authorized: true });
const review = 'Review candidate processing', approve = 'Approve candidate processing', resume = 'Continue approved processing';
const leave = 'Back to saved results', prepare = 'Prepare application', check = 'Check candidate status';
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
const { goalId, ...binding } = scope;
function request(step: string) {
  return ['goal_campaign_search', { input: { goalId, action: 'recorded_candidates',
    request: { version: 1, ...binding, step, ...(step === 'advance_candidates' ? { reviewDigest } : {}) } } }];
}

it('rejects mixed or malformed scopes before sending and preserves the original unscoped envelope', async () => {
  const call = vi.fn<Invoke>();
  const { candidates } = createOnlineDiscovery(call);
  for (const change of [{ recordKey: undefined }, { recordKey: 'A'.repeat(64) }, { recordKey: null }, { operationId: 'invalid' },
    { expectedRevision: 0 }, { expectedRevision: 1.5 }, { step: 'advance_candidates' }, { reviewDigest }, { sourceUrl: row.sourceUrl }]) {
    await expect(candidates('candidate_status', { ...scope, ...change } as typeof scope)).rejects.toThrow();
  }
  await expect(candidates('advance_candidates', scope)).rejects.toThrow();
  await expect(candidates('advance_candidates', scope, 'bad')).rejects.toThrow();
  await expect(candidates('review_candidates', scope, reviewDigest)).rejects.toThrow();
  expect(call).not.toHaveBeenCalled();
  const { recordKey, ...legacy } = binding;
  const { recordKey: _, ...reply } = snapshot();
  call.mockResolvedValueOnce(reply);
  await candidates('candidate_status', { goalId, ...legacy });
  expect(call.mock.calls).toEqual([['goal_campaign_search', { input: { goalId, action: 'candidate_status',
    request: { version: 1, ...legacy } } }]]);
});

it('binds every echoed field and the exact ranked, verified shortlist', async () => {
  const call = vi.fn<Invoke>();
  const { candidates } = createOnlineDiscovery(call);
  for (const change of [{ recordKey: undefined }, { recordKey: 'd'.repeat(64) }, { goalId: id(12) }, { campaignId: id(13) },
    { operationId: id(14) }, { expectedRevision: 5 }, { reviewDigest: 'c'.repeat(64) }, { status: 'review' }, { extra: true },
    { candidates: [{ ...eligible, verificationId: null }] }, { shortlist: [] }, { shortlist: [id(9), id(9)] },
    { candidates: [eligible, { ...eligible, assessmentId: id(10), verificationId: id(11), rank: 8 }], shortlist: [id(9), id(10)] }]) {
    call.mockResolvedValueOnce({ ...result, ...change });
    await expect(candidates('advance_candidates', scope, reviewDigest)).rejects.toThrow();
  }
  expect(call.mock.calls.every(([, args]) => (args?.input as { action: string }).action === 'recorded_candidates')).toBe(true);
});

const visits: { dispose(): void }[] = [];
afterEach(() => {
  for (const visit of visits.splice(0)) visit.dispose();
  vi.restoreAllMocks();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
});
function mount(call: Invoke, metadata: Parameters<typeof mountCandidateReview>[8] = { matching, facts: [fact] },
  connections = [connection]) {
  const host = document.body.appendChild(document.createElement('div'));
  const back = vi.fn(), shortlist = vi.fn();
  const open = vi.fn<RowPacketMount>((panel, _reference, restore) => {
    const close = document.createElement('button');
    close.textContent = 'Return to candidates';
    close.onclick = restore;
    panel.append(close);
    close.focus();
    return { dispose() { close.remove(); } };
  });
  const visit = mountCandidateReview(host, scope, createOnlineDiscovery(call), back, shortlist, true, connections, open, metadata);
  visits.push(visit);
  const buttons = (label: string) => [...host.querySelectorAll('button')].filter(b => b.textContent === label);
  const button = (label: string) => { expect(buttons(label)).toHaveLength(1); return buttons(label)[0]; };
  return { host, buttons, button, back, shortlist, open, visit };
}

it('requires a decision at every step and returns from only the eligible namesake without reading other runs', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(snapshot()).mockResolvedValueOnce(snapshot({ status: 'review' }))
    .mockResolvedValueOnce(snapshot({ authorized: true })).mockResolvedValueOnce(result);
  const view = mount(call);
  await flush();
  expect(call.mock.calls).toEqual([request('candidate_status')]);
  for (const line of ['OpenAI · review-model', connection.generation, fact.contribution, fact.source, fact.revision,
    'Model proposals require review.', 'Maximum interpretations: 1', row.sourceUrl, other.sourceUrl]) {
    expect(view.host.textContent).toContain(line);
  }
  for (const label of [review, approve, resume]) {
    const control = view.button(label);
    expect(control.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', repeat: true }))).toBe(false);
    control.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 }));
    const count = call.mock.calls.length;
    control.click();
    control.click();
    await flush();
    control.click();
    expect(call).toHaveBeenCalledTimes(count + 1);
  }
  expect(call.mock.calls).toEqual([request('candidate_status'), request('review_candidates'),
    request('advance_candidates'), request('advance_candidates')]);
  const opener = view.button(prepare);
  expect(opener.closest('li')?.textContent).toContain(row.sourceUrl);
  opener.click();
  expect(view.open.mock.calls[0][1]).toEqual({ goalId, campaignId: scope.campaignId, assessmentId: id(9) });
  view.button('Return to candidates').click();
  expect(view.button(prepare)).toBe(opener);
  expect(document.activeElement).toBe(opener);
  view.button(leave).click();
  opener.click();
  expect(view.open).toHaveBeenCalledTimes(1);
  expect(view.back).toHaveBeenCalledOnce();
  expect(view.shortlist).not.toHaveBeenCalled();
  expect(call).toHaveBeenCalledTimes(4);
});

it.each([false, true])('withholds processing on incomplete disclosure, already authorized = %s', async authorized => {
  for (const [plan, facts, connections] of [
    [null, [fact], [connection]], [{ ...matching, unknownEvidence: 'skip' }, [fact], [connection]],
    [matching, null, [connection]], [matching, [{ ...fact, revision: id(10) }], [connection]],
    [matching, [fact, fact], [connection]], [matching, [fact], []],
    [matching, [fact], [{ ...connection, generation: id(11) }]], [matching, [fact], [connection, connection]],
  ] as const) {
    const call = vi.fn<Invoke>().mockResolvedValueOnce(snapshot({ authorized }));
    const view = mount(call, { matching: plan, facts: facts && [...facts] }, [...connections]);
    await flush();
    for (const label of [review, approve, resume]) expect(view.buttons(label)).toHaveLength(0);
    expect(view.host.textContent).toContain('could not be verified');
    view.button(leave).click();
    expect(call.mock.calls).toEqual([request('candidate_status')]);
  }
});

it('stops a previously displayed decision if its disclosure changes before activation', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(snapshot({ authorized: true }));
  const connections = [{ ...connection }];
  const view = mount(call, { matching, facts: [fact] }, connections);
  await flush();
  expect(call).toHaveBeenCalledTimes(1);
  connections[0].generation = id(10);
  view.button(resume).click();
  await flush();
  expect(call).toHaveBeenCalledTimes(1);
  expect(view.host.textContent).toContain('refresh the recorded run');
});

it('allows a verified shortlist entry from a prior separate assessment without a campaign matching plan', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce({ ...result, matching: null, hasMatching: false });
  const view = mount(call, { matching: null, facts: null }, []);
  await flush();
  expect(view.host.textContent).toContain('cannot assess new matches');
  view.button(prepare).click();
  expect(view.open.mock.calls[0][1]).toEqual({ goalId, campaignId: scope.campaignId, assessmentId: id(9) });
  expect(call.mock.calls).toEqual([request('candidate_status')]);
});

it.each(['lost', 'record', 'digest', 'source'])('retires all earlier decisions on a %s change without replay', async cause => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(snapshot({ authorized: true }));
  if (cause === 'lost') call.mockRejectedValueOnce(Error());
  else call.mockResolvedValueOnce(snapshot(cause === 'record' ? { recordKey: 'd'.repeat(64) }
    : cause === 'digest' ? { reviewDigest: 'f'.repeat(64) }
    : { candidates: [{ ...row, sourceUrl: row.sourceUrl + '1' }, other] }));
  const view = mount(call);
  await flush();
  const prior = view.button(resume), refresh = view.button(check);
  prior.click();
  await flush();
  prior.click();
  refresh.click();
  expect(view.host.textContent).toContain('refresh the recorded run');
  expect(view.host.textContent).not.toContain(row.sourceUrl);
  view.button(leave).click();
  expect(call.mock.calls).toEqual([request('candidate_status'), request('advance_candidates')]);
});

function deferred() {
  let finish!: (value: unknown) => void;
  const reply = new Promise<unknown>(resolve => { finish = resolve; });
  return { finish, reply };
}

it('keeps selected progress and later Back focus until the user finishes reading', async () => {
  const { finish, reply } = deferred();
  const view = mount(vi.fn<Invoke>().mockReturnValueOnce(reply));
  view.button(leave).focus();
  const selection = document.getSelection()!;
  selection.selectAllChildren(view.host.querySelector('[role=status]')!);
  finish(snapshot());
  await flush();
  expect(selection.toString()).toBe('Reading candidate status…');
  expect(view.buttons(review)).toHaveLength(0);
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  expect(view.button(review)).toBeTruthy();
  expect(document.activeElement).toBe(view.button(leave));
});

it('keeps Back ahead of progress and every result when a full page arrives', async () => {
  const { finish, reply } = deferred();
  const view = mount(vi.fn<Invoke>().mockReturnValueOnce(reply));
  const back = view.button(leave), notice = view.host.querySelector('[role=status]')!;
  back.focus();
  expect(back.nextElementSibling).toBe(notice);
  finish(snapshot({ candidates: Array.from({ length: 20 }, (_, i) =>
    ({ ...row, sourceUrl: 'https://work.example/jobs/' + i })) }));
  await flush();
  expect(view.host.querySelectorAll('ol > li')).toHaveLength(20);
  expect(view.host.querySelector('.recorded-candidate-steps > button')).toBe(back);
  expect(back.nextElementSibling).toBe(notice);
  expect(document.activeElement).toBe(back);
});

it.each(['host', 'window'])('retires a reply received behind a hidden %s after releasing the selection', async cause => {
  const { finish, reply } = deferred();
  const call = vi.fn<Invoke>().mockReturnValueOnce(reply);
  const view = mount(call);
  const notice = view.host.querySelector('[role=status]')!;
  const back = view.button(leave);
  back.focus();
  const selection = document.getSelection()!;
  selection.selectAllChildren(notice);
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(cause === 'window');
  if (cause === 'host') view.host.hidden = true;
  else document.dispatchEvent(new Event('visibilitychange'));
  finish(result);
  await flush();
  expect(notice.textContent).toBe('Reading candidate status…');
  expect(view.host.textContent).not.toContain(row.sourceUrl);
  if (cause === 'host') view.host.hidden = false;
  else {
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
  }
  await flush();
  expect(selection.toString()).toBe('Reading candidate status…');
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  expect(notice.textContent).toContain('review was interrupted');
  expect(document.activeElement).toBe(back);
  expect(view.buttons(prepare)).toHaveLength(0);
  expect(view.button(check).getAttribute('aria-disabled')).toBe('true');
  view.button(check).click();
  back.click();
  expect(view.back).toHaveBeenCalledOnce();
  expect(call.mock.calls).toEqual([request('candidate_status')]);
});

it.each([review, approve, resume, prepare])('explains expiration before allowing %s to act', async label => {
  const clock = vi.spyOn(Date, 'now').mockReturnValue((expiresAt - 1) * 1000);
  const call = vi.fn<Invoke>().mockResolvedValueOnce(label === prepare ? result : snapshot({ authorized: label === resume }))
    .mockResolvedValueOnce(snapshot({ status: 'review' }));
  const view = mount(call);
  await flush();
  if (label === approve) {
    view.button(review).click();
    await flush();
  }
  const control = view.button(label);
  const count = call.mock.calls.length;
  clock.mockReturnValue(expiresAt * 1000);
  control.click();
  expect(control.getAttribute('aria-disabled')).toBe('true');
  expect(view.button(check).getAttribute('aria-disabled')).toBe('true');
  expect(view.host.querySelector('[role=status]')?.textContent).toContain('authorization has expired');
  control.click();
  view.button(check).click();
  expect(view.open).not.toHaveBeenCalled();
  expect(call).toHaveBeenCalledTimes(count);
  view.button(leave).click();
  expect(view.back).toHaveBeenCalledOnce();
});

it('does not replace a later focused comparison while checking status', async () => {
  const { finish, reply } = deferred();
  const view = mount(vi.fn<Invoke>().mockResolvedValueOnce(snapshot()).mockReturnValueOnce(reply));
  await flush();
  view.button(check).click();
  const summary = view.host.querySelector('summary')!;
  summary.focus();
  finish(result);
  await flush();
  expect(document.activeElement).toBe(summary);
  expect(view.buttons(prepare)).toHaveLength(0);
  view.button(leave).focus();
  await flush();
  expect(view.button(prepare)).toBeTruthy();
  expect(document.activeElement).toBe(view.button(leave));
});

it.each(['hidden', 'back', 'disposed'])('rejects late replies when the host is %s', async cause => {
  const { finish, reply } = deferred();
  const call = vi.fn<Invoke>().mockResolvedValueOnce(snapshot()).mockReturnValueOnce(reply);
  const view = mount(call);
  await flush();
  const control = view.button(review);
  control.click();
  if (cause === 'hidden') view.host.hidden = true;
  if (cause === 'back') view.button(leave).click();
  if (cause === 'disposed') view.visit.dispose();
  finish(snapshot({ status: 'review' }));
  await flush();
  view.host.hidden = false;
  control.click();
  expect(view.buttons(approve)).toHaveLength(0);
  expect(call.mock.calls).toEqual([request('candidate_status'), request('review_candidates')]);
});
