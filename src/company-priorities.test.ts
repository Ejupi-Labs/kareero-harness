// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createEditor } from './company-priorities/editor';
import { mountCompanyPriorities, type CompanyPrioritiesPort, type PriorityView, type Assessment, type JudgmentView, type Passage, type PriorityOutcome } from './company-priorities';

const goalTitle = 'Rail systems';
const goalDetail = 'Saved 5 October 2026 · Workshop maintenance';
const company = 'Alder Works';
const authority = 'Official source · alder.example';
let host: HTMLElement;
let dispose: (() => void) | undefined;

beforeEach(() => {
  host = document.createElement('main');
  document.body.append(host);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  host.remove();
  vi.restoreAllMocks();
});

function button(name: string) {
  const match = [...host.querySelectorAll('button')].filter(candidate => !candidate.closest('[hidden]')
    && (candidate.getAttribute('aria-label') ?? candidate.textContent?.trim()) === name);
  expect(match).toHaveLength(1);
  return match[0]!;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: () => void;
  const promise = new Promise<T>((accept, refuse) => {
    resolve = accept;
    reject = () => refuse(new Error('private native detail'));
  });
  return { promise, resolve, reject };
}

function mount(api: CompanyPrioritiesPort, current = () => true) {
  const onBack = vi.fn();
  const panel = mountCompanyPriorities({ host, api, current, onBack, goalTitle, goalDetail, company, authority });
  dispose = panel.dispose;
  return { ...panel, onBack };
}

function port(read: CompanyPrioritiesPort['read']) {
  return {
    read: vi.fn(read),
    review: vi.fn<CompanyPrioritiesPort['review']>().mockRejectedValue(new Error('unexpected review')),
    save: vi.fn<CompanyPrioritiesPort['save']>().mockRejectedValue(new Error('unexpected save')),
    check: vi.fn<CompanyPrioritiesPort['check']>().mockRejectedValue(new Error('unexpected check')),
    history: vi.fn<CompanyPrioritiesPort['history']>().mockRejectedValue(new Error('unexpected history')),
  };
}

it('opens the comparison on its heading and keeps the selected goal and company visible on failure', async () => {
  const load = deferred<PriorityView>();
  const api = port(() => load.promise);
  const { onBack } = mount(api);
  expect(document.activeElement?.textContent).toBe('Priorities for this goal');
  for (const context of [goalTitle, goalDetail, company, authority]) expect(host.textContent).toContain(context);
  const back = button('Back to company');
  back.focus();
  load.reject();
  await vi.waitFor(() => expect(host.querySelector('[role=status]')?.textContent).toContain('unavailable'));
  expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
  expect(host.textContent).not.toContain('private native detail');
  expect(host.textContent).not.toContain('Unassessed');
  expect(document.activeElement).toBe(back);
  back.click();
  expect(onBack).toHaveBeenCalledTimes(1);
  expect(api.read).toHaveBeenCalledTimes(1);
  expect(api.review).not.toHaveBeenCalled();
  expect(api.save).not.toHaveBeenCalled();
});

it('does not publish a late read after the company visit loses ownership', async () => {
  const load = deferred<PriorityView>();
  let current = true;
  const api = port(() => load.promise);
  const { onBack } = mount(api, () => current);
  current = false;
  const later = document.createElement('button');
  later.textContent = 'New context';
  host.after(later);
  try {
    later.focus();
    load.reject();
    await load.promise.catch(() => undefined);
    expect(document.activeElement).toBe(later);
    expect(host.querySelector('[role=status]')?.textContent).not.toContain('unavailable');
    expect(onBack).not.toHaveBeenCalled();
  } finally {
    later.remove();
  }
});

const at = 1791190800;
const requestId = 'c91daa52-79d7-46c1-8c3d-de4f3fa53bf8';
const timing: Passage = {
  description: 'Platform shifts briefing', sourceType: 'Interview', url: 'https://alder.example/shifts',
  quote: '<b>Morning shifts</b>\nare announced on Friday.', accessed: '2026-10-05', published: null, team: 'Platform',
};
const official: Passage = {
  ...timing, team: null, description: 'Alder Works · Official website', sourceType: 'Official website',
  url: 'https://alder.example/working-here', quote: 'Remote work is agreed with the team.',
};
const support: JudgmentView = {
  id: 's1', criterion: 'shifts', direction: 'supports', passage: timing, official: false,
  at, status: 'active', statusAt: null,
};
const opposed: JudgmentView = {
  ...support, id: 's2', direction: 'opposes',
  passage: { ...timing, quote: 'Friday changes usually arrive on Monday.' },
};
const general: JudgmentView = {
  ...support, id: 's3', criterion: 'remote', official: true, passage: official,
};
const empty: Assessment = {
  criteriaRevision: 0, criteriaEffectiveAt: null, evidenceRevision: 0, attention: null, criteria: [],
  components: { favorable: 0, contrary: 0, conflicting: 0, unknown: 0 },
};
const assessed: Assessment = {
  criteriaRevision: 1, criteriaEffectiveAt: at, evidenceRevision: 3, attention: 1,
  components: { favorable: 3, contrary: 2, conflicting: 1, unknown: 2 },
  criteria: [
    { criterion: { id: 'remote', team: null, text: 'Remote work', importance: 3 }, outcome: 'favorable', judgments: [general] },
    { criterion: { id: 'calls', team: 'Support', text: 'Quiet work', importance: 2 }, outcome: 'contrary',
      judgments: [{ ...opposed, id: 's4', criterion: 'calls', passage: { ...opposed.passage, team: 'Support' } }] },
    { criterion: { id: 'shifts', team: 'Platform', text: 'Predictable shifts', importance: 1 },
      outcome: 'conflicting', judgments: [support, opposed] },
    { criterion: { id: 'travel', team: 'Platform', text: 'Travel', importance: 2 }, outcome: 'unknown', judgments: [] },
  ],
};

function view(assessment = empty): PriorityView {
  return {
    assessment, official: { passage: official, outcome: 'confirmed', observedAt: at },
    comparison: [
      { label: 'Alder Works', authorityUrl: 'https://alder.example/working-here', attention: assessment.attention, components: assessment.components },
      { label: 'Alder Works', authorityUrl: 'https://other-alder.example', attention: null, components: empty.components },
    ],
  };
}

function field(name: string) {
  const match = [...host.querySelectorAll('label')].filter(candidate => !candidate.closest('[hidden]')
    && candidate.textContent?.startsWith(name));
  expect(match).toHaveLength(1);
  return match[0]!.control as HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
}

function change(name: string, value: string) {
  const input = field(name);
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  input.dispatchEvent(new Event('change', { bubbles: true }));
  return input;
}

async function opened(api: ReturnType<typeof port>) {
  const panel = mount(api);
  await vi.waitFor(() => button('Set priorities'));
  return panel;
}

it('previews goal-wide changes, preserves the draft on cancel, and checks a lost save only once per deliberate check', async () => {
  const api = port(async () => view());
  api.review.mockResolvedValue({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  const reply = deferred<PriorityOutcome>();
  api.save.mockReturnValue(reply.promise);
  api.check.mockResolvedValueOnce({ kind: 'unresolved' }).mockResolvedValueOnce({ kind: 'saved', view: view(assessed) });
  await opened(api);
  expect(host.textContent).toContain('Unassessed');
  button('Set priorities').click();
  change('Priority 1', 'Predictable shifts');
  change('Importance 1', '2');
  button('Review changes').click();
  await vi.waitFor(() => expect(host.textContent).toContain('Earlier builds cannot open'));
  expect(host.textContent).toContain('all followed companies in this goal');
  expect(api.review).toHaveBeenLastCalledWith({
    kind: 'criteria', criteria: [{ text: 'Predictable shifts', team: null, importance: 2 }],
  });
  expect(api.save).not.toHaveBeenCalled();
  button('Back to editing').click();
  expect(field('Priority 1').value).toBe('Predictable shifts');
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  button('Save reviewed change').click();
  expect(button('Save reviewed change').getAttribute('aria-disabled')).toBe('true');
  expect(button('Save reviewed change').disabled).toBe(false);
  button('Save reviewed change').click();
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
  reply.reject();
  await vi.waitFor(() => button('Check save'));
  button('Check save').click();
  await vi.waitFor(() => expect(host.textContent).toContain('still unconfirmed'));
  button('Check save').click();
  await vi.waitFor(() => expect(host.textContent).toContain('Change saved.'));
  expect(api.check.mock.calls).toEqual([[requestId], [requestId]]);
  expect(api.save).toHaveBeenCalledTimes(1);
});

it('preserves edits on failed review and asks the original departure to keep or discard them', async () => {
  const api = port(async () => view());
  const { leave } = await opened(api);
  button('Set priorities').click();
  const input = change('Priority 1', 'Predictable shifts');
  button('Review changes').click();
  await vi.waitFor(() => expect(host.textContent).toContain('could not review'));
  expect(field('Priority 1')).toBe(input);
  const continueLeaving = vi.fn();
  leave(continueLeaving);
  button('Keep editing').click();
  expect(field('Priority 1').value).toBe('Predictable shifts');
  expect(continueLeaving).not.toHaveBeenCalled();
  leave(continueLeaving);
  button('Discard changes').click();
  expect(continueLeaving).toHaveBeenCalledTimes(1);
  expect(api.save).not.toHaveBeenCalled();
});

it('shows exact scoped accounts and wider context, and treats namesakes and zero balances separately', async () => {
  const original = view(assessed);
  original.comparison.splice(1, 0,
    { label: 'Alder Lab', authorityUrl: 'https://alder-lab.example', attention: 0, components: assessed.components });
  const api = port(async () => original);
  await opened(api);
  expect(host.textContent).toContain('Attention balance +1');
  for (const [label, value] of Object.entries(assessed.components)) {
    const term = [...host.querySelectorAll('dt')].find(element => element.textContent?.toLowerCase() === label);
    expect(term?.nextElementSibling?.textContent).toBe(String(value));
  }
  change('View priorities', 'team:Platform');
  expect(host.textContent).toContain('General context');
  expect(host.textContent).not.toContain('Quiet work');
  expect(host.textContent).toContain('Question: What do we know about Travel?');
  expect(host.querySelector('blockquote')?.textContent).toBe(timing.quote);
  expect(host.querySelector('blockquote b')).toBeNull();
  expect(host.textContent).toContain('Publication date unavailable');
  expect(host.querySelector('a[href]')).toBeNull();
  button('Compare followed companies').click();
  for (const entry of original.comparison) expect(host.textContent).toContain(entry.authorityUrl);
  expect(host.textContent).toContain('3 followed companies');
  expect(host.textContent).toContain('Attention balance 0');
  expect(host.textContent).toContain('Unassessed');
  expect(api.read).toHaveBeenCalledTimes(1);
  expect(api.review).not.toHaveBeenCalled();
});

it('shows the source type limit and associates the visible hint with the personal citation field', async () => {
  const api = port(async () => view(assessed));
  await opened(api);
  button('Record evidence').click();
  change('Criterion', 'shifts');

  const sourceType = field('Source type');
  const descriptions = (sourceType.getAttribute('aria-describedby') ?? '').split(/\s+/)
    .map(id => document.getElementById(id))
    .filter(node => node && host.contains(node) && !node.closest('[hidden], [aria-hidden="true"]'));
  expect(descriptions.map(node => node?.textContent).join(' ')).toMatch(/\b80 characters\b/i);
  expect(api.review).not.toHaveBeenCalled();
});

it('keeps an overlong personal source intact and reviews the same statement after a scalar-count correction', async () => {
  const api = port(async () => view(assessed));
  api.review.mockResolvedValue({ requestId, firstSave: false, assessment: assessed, comparison: view(assessed).comparison });
  await opened(api);
  button('Record evidence').click();
  const sourceType = '📚' + 'a'.repeat(79);
  const overlong = sourceType + 'b';
  const description = '📚' + 'd'.repeat(159);
  change('Criterion', 'shifts');
  change('Direction', 'supports');
  change('Attributed team', 'Platform');
  change('Source description', description);
  change('Source type', overlong);
  change('Public HTTPS citation', timing.url);
  change('Quotation', timing.quote);
  change('Consulted on', timing.accessed);
  button('Review changes').click();

  expect(api.review).not.toHaveBeenCalled();
  await vi.waitFor(() => {
    expect(host.querySelector('[role="alert"], [role="status"]')?.textContent)
      .toMatch(/source type.*80 characters/i);
  });
  expect(field('Source type').value).toBe(overlong);
  expect(field('Source description').value).toBe(description);
  expect(field('Criterion').value).toBe('shifts');
  expect(field('Attributed team').value).toBe('Platform');
  for (const context of [goalTitle, company]) expect(host.textContent).toContain(context);

  change('Source type', sourceType);
  button('Review changes').click();
  await vi.waitFor(() => expect(api.review).toHaveBeenCalledExactlyOnceWith({
    kind: 'add', criterion: 'shifts', direction: 'supports',
    source: { kind: 'personal', ...timing, sourceType, description },
  }));
  expect(api.save).not.toHaveBeenCalled();
});

it('requires explicit team attribution instead of promoting the official excerpt, then allows a deliberate correction', async () => {
  const api = port(async () => view(assessed));
  await opened(api);
  button('Record evidence').click();
  change('Criterion', 'shifts');
  expect(host.querySelector('option[value=official]')).toBeNull();
  expect(field('Attributed team').value).toBe('');
  change('Attributed team', 'Platform');
  change('Source description', timing.description);
  change('Source type', timing.sourceType);
  change('Public HTTPS citation', timing.url);
  change('Quotation', timing.quote);
  change('Consulted on', timing.accessed);
  button('Review changes').click();
  expect(api.review).not.toHaveBeenCalled();
  expect(host.textContent).toContain('Choose the direction of the evidence.');
  change('Direction', 'supports');
  button('Review changes').click();
  await vi.waitFor(() => expect(api.review).toHaveBeenCalledExactlyOnceWith({
    kind: 'add', criterion: 'shifts', direction: 'supports', source: { kind: 'personal', ...timing },
  }));
  await vi.waitFor(() => expect(host.textContent).toContain('could not review'));
  button('Cancel editing').click();
  button('Discard changes').click();
  button('Correct statement 1 for Predictable shifts · Platform (team)').click();
  expect(field('Quotation').value).toBe(timing.quote);
  expect(host.querySelector('option[value=official]')).toBeNull();
});

it('keeps historical passages dated and read-only and can resume the exact pending operation after remount', async () => {
  const api = port(async () => ({ ...view(assessed), pendingRequestId: requestId }));
  api.history.mockResolvedValue({ after: null, entries: [{
    position: 2, at, kind: 'withdraw', assessment: assessed,
    evidence: [{ ...support, status: 'withdrawn', statusAt: at }],
  }] });
  api.check.mockResolvedValue({ kind: 'absent' });
  mount(api);
  await vi.waitFor(() => button('Check save'));
  button('Check save').click();
  await vi.waitFor(() => expect(host.textContent).toContain('No change was saved'));
  button('View history').click();
  await vi.waitFor(() => expect(host.textContent).toContain('Statement withdrawn'));
  expect(host.textContent).toContain(timing.quote);
  expect(host.textContent).toContain(timing.accessed);
  expect(host.textContent).toContain('Withdrawn');
  expect(host.querySelector('button[aria-label^="Correct statement"]')).toBeNull();
  button('Back to current priorities').click();
  expect(host.textContent).toContain('Attention balance +1');
  expect(api.check).toHaveBeenCalledExactlyOnceWith(requestId);
  expect(api.save).not.toHaveBeenCalled();
});

it('keeps criterion identity on a reweight and retires a stale review without a second write', async () => {
  const api = port(async () => view(assessed));
  const revised = { ...assessed, attention: 0, criteriaRevision: 2,
    components: { ...assessed.components, contrary: 3 } };
  api.review.mockResolvedValue({ requestId, firstSave: false, assessment: revised, comparison: view(revised).comparison });
  api.save.mockResolvedValue({ kind: 'stale' });
  await opened(api);
  button('Set priorities').click();
  change('Importance 2', '3');
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  expect(host.textContent).toContain('Attention balance 0');
  expect(host.textContent).not.toContain('Earlier builds cannot open');
  expect(api.review).toHaveBeenLastCalledWith({
    kind: 'criteria',
    criteria: assessed.criteria.map(({ criterion }, index) => index === 1 ? { ...criterion, importance: 3 } : criterion),
  });
  button('Save reviewed change').click();
  await vi.waitFor(() => expect(host.textContent).toContain('original review is stale'));
  expect(field('Importance 2').value).toBe('3');
  button('Review changes').click();
  expect(api.review).toHaveBeenCalledTimes(1);
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
  expect(api.check).not.toHaveBeenCalled();
  change('Priority 2', 'Focused work');
  button('Read current priorities').click();
  await vi.waitFor(() => expect(host.querySelector('[role=status]')?.textContent).toBe(''));
  expect(field('Importance 2').value).toBe('3');
  expect(field('Priority 2').value).toBe('Focused work');
});

it('withdraws only the explicitly reviewed statement and keeps a restored editor on verified absence', async () => {
  const api = port(async () => view(assessed));
  api.review.mockResolvedValue({ requestId, firstSave: false, assessment: assessed, comparison: view(assessed).comparison });
  api.save.mockResolvedValue({ kind: 'unresolved' });
  api.check.mockResolvedValue({ kind: 'absent' });
  await opened(api);
  button('Withdraw statement 2 for Predictable shifts · Platform (team)').click();
  expect(host.textContent).toContain(opposed.passage.quote);
  expect(host.textContent).not.toContain(timing.quote);
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  expect(api.review).toHaveBeenCalledExactlyOnceWith({ kind: 'withdraw', judgment: opposed.id });
  button('Save reviewed change').click();
  await vi.waitFor(() => button('Check save'));
  button('Check save').click();
  await vi.waitFor(() => expect(host.textContent).toContain('No change was saved'));
  expect(button('Review changes').disabled).toBe(false);
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
  expect(api.check).toHaveBeenCalledExactlyOnceWith(requestId);
});

it('keeps later keyboard focus and refuses a superseded review response', async () => {
  const api = port(async () => view());
  const first = deferred<Awaited<ReturnType<CompanyPrioritiesPort['review']>>>();
  api.review.mockReturnValue(first.promise);
  await opened(api);
  button('Set priorities').click();
  const input = change('Priority 1', 'Predictable shifts');
  button('Review changes').focus();
  button('Review changes').click();
  input.focus();
  change('Priority 1', 'Weekday shifts');
  if (input instanceof HTMLSelectElement) throw new Error('Expected editable priority wording');
  input.setSelectionRange(2, 6, 'backward');
  first.resolve({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  await vi.waitFor(() => expect(host.textContent).toContain('draft changed'));
  expect(document.activeElement).toBe(input);
  expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([2, 6, 'backward']);
  expect([...host.querySelectorAll('button')].map(control => control.textContent)).not.toContain('Save reviewed change');
  expect(api.save).not.toHaveBeenCalled();
});

it('explains first use and the numerical weights and does not review an empty first revision', async () => {
  const api = port(async () => view());
  await opened(api);
  expect(host.textContent).toContain('Set priorities, then Record evidence');
  expect(host.textContent).toContain('Compare followed companies');
  expect(host.textContent).toContain('favorable weight minus contrary weight');
  expect(host.textContent).toContain('Conflicting and unknown weights count on neither side.');
  button('Set priorities').click();
  for (const weight of ['1 · Useful', '2 · Important', '3 · Essential to investigate']) {
    expect(field('Importance 1').textContent).toContain(weight);
  }
  button('Remove priority 1').click();
  button('Review changes').click();
  expect(api.review).not.toHaveBeenCalled();
  expect(host.textContent).toContain('Add at least one priority');
});

it('keeps a changed official observation out of a stale draft until deliberate reconciliation', async () => {
  const api = port(async () => view(assessed));
  const later = { ...official, quote: 'Remote work now needs separate approval.' };
  api.read.mockResolvedValueOnce(view(assessed)).mockResolvedValueOnce({
    ...view({ ...assessed, criteriaRevision: 2 }),
    official: { passage: later, outcome: 'confirmed', observedAt: at + 50 },
  });
  api.review.mockResolvedValue({ requestId, firstSave: false, assessment: assessed, comparison: view(assessed).comparison });
  api.save.mockResolvedValue({ kind: 'stale' });
  await opened(api);
  button('Record evidence').click();
  change('Criterion', 'remote');
  change('Evidence source', 'official');
  change('Direction', 'supports');
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  button('Save reviewed change').click();
  await vi.waitFor(() => button('Read current priorities'));
  change('Direction', 'opposes');
  button('Read current priorities').click();
  await vi.waitFor(() => button('Reconcile draft with current priorities'));
  expect(field('Direction').value).toBe('opposes');
  expect(field('Evidence source').value).toBe('official');
  button('Review changes').click();
  expect(api.review).toHaveBeenCalledTimes(1);
  expect(host.textContent).toContain(official.quote);
  expect(host.textContent).toContain(later.quote);
  button('Reconcile draft with current priorities').click();
  expect(field('Direction').value).toBe('opposes');
  expect(field('Evidence source').value).toBe('');
  selectedCaption(field('Criterion') as HTMLSelectElement, 'Remote work · General');
  expect([...(field('Evidence source') as HTMLSelectElement).selectedOptions].map(option => option.value)).toEqual(['']);
  expect(host.textContent).toContain('Choose the evidence source again');
});

it('makes the next save action reachable only from focus and reading position the person still owns', async () => {
  for (const followup of ['check', 'saved', 'later-focus', 'later-scroll'] as const) {
    const api = port(async () => view());
    const reply = deferred<PriorityOutcome>();
    api.save.mockReturnValue(reply.promise);
    api.review.mockResolvedValue({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
    await opened(api);
    button('Set priorities').click();
    change('Priority 1', 'Predictable shifts');
    button('Review changes').click();
    await vi.waitFor(() => button('Save reviewed change'));
    const save = button('Save reviewed change');
    const back = button('Back to company');
    save.focus();
    save.click();
    expect(document.activeElement).toBe(save);
    if (followup === 'later-focus') back.focus();
    if (followup === 'later-scroll') window.dispatchEvent(new Event('wheel'));
    const saved = followup === 'saved';
    reply.resolve(saved ? { kind: 'saved', view: view(assessed) } : { kind: 'unresolved' });
    const next = await vi.waitFor(() => button(saved ? 'View saved priorities' : 'Check save'));
    expect(document.activeElement).toBe(followup === 'later-focus' ? back : followup === 'later-scroll' ? save : next);
    dispose?.();
    dispose = undefined;
  }
});

it('distinguishes a team named General and offers only relevant criteria in a filtered editor', async () => {
  const assessment = { ...assessed, criteria: [...assessed.criteria, {
    criterion: { id: 'named-general', team: 'General', text: 'Day shift', importance: 2 as const },
    outcome: 'unknown' as const, judgments: [],
  }] };
  const api = port(async () => view(assessment));
  api.review.mockResolvedValue({
    requestId, firstSave: false, assessment, comparison: view(assessment).comparison,
  });
  await opened(api);
  const scope = field('View priorities') as HTMLSelectElement;
  expect([...scope.options].map(item => item.label)).toEqual([
    'All priorities', 'General', 'Support (team)', 'Platform (team)', 'General (team)',
  ]);
  change('View priorities', 'team:Platform');
  button('Record evidence').click();
  const options = [...(field('Criterion') as HTMLSelectElement).options].map(item => item.value);
  expect(options).toEqual(['', 'shifts', 'travel']);
  change('Criterion', 'shifts');
  change('Direction', 'supports');
  change('Attributed team', 'Platform');
  change('Source description', timing.description);
  change('Source type', timing.sourceType);
  change('Public HTTPS citation', timing.url);
  change('Quotation', timing.quote);
  change('Consulted on', timing.accessed);
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  expect(host.querySelector('.company-priority-review')?.textContent).toContain('Predictable shifts · Platform (team)');
});

async function interruptedDraft(timing: 'early' | 'delayed' | 'failed') {
  const api = port(async () => view(assessed));
  const later = { ...official, quote: 'Remote work now needs separate approval.' };
  const reread = {
    ...view({
      ...assessed, criteriaRevision: 2, criteriaEffectiveAt: at + 50,
      criteria: [...assessed.criteria, {
        criterion: { id: 'later', text: 'Weekend coverage', team: null, importance: 1 as const },
        outcome: 'unknown' as const, judgments: [],
      }],
    }),
    official: { passage: later, outcome: 'confirmed' as const, observedAt: at + 50 },
  };
  const load = deferred<PriorityView>();
  api.read.mockResolvedValueOnce(view(assessed)).mockReturnValueOnce(load.promise).mockResolvedValue(reread);
  if (timing === 'early') load.resolve(reread);
  api.review.mockResolvedValue({ requestId, firstSave: false, assessment: assessed, comparison: view(assessed).comparison });
  api.save.mockResolvedValue({ kind: 'stale' });
  await opened(api);
  button('Record evidence').click();
  change('Criterion', 'remote');
  change('Evidence source', 'official');
  change('Direction', 'supports');
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  button('Save reviewed change').click();
  await vi.waitFor(() => button('Read current priorities'));
  button('Read current priorities').click();
  return { api, load, reread, later };
}

it('uses the verified reread for the next editor when the original draft is discarded', async () => {
  const { api, later } = await interruptedDraft('early');
  await vi.waitFor(() => button('Reconcile draft with current priorities'));
  button('Cancel editing').click();
  button('Keep editing').click();
  expect(field('Evidence source').value).toBe('official');
  expect(field('Direction').value).toBe('supports');
  button('Cancel editing').click();
  button('Discard changes').click();
  expect(document.activeElement?.textContent).toBe('Current priorities and evidence');
  expect(host.textContent).toContain('Priority revision 2');
  expect(host.textContent).not.toContain('Reconcile this draft');
  button('Set priorities').click();
  expect(field('Priority 5').value).toBe('Weekend coverage');
  button('Cancel editing').click();
  button('Record evidence').click();
  change('Criterion', 'remote');
  change('Evidence source', 'official');
  expect(host.textContent).toContain(later.quote);
  expect(host.textContent).not.toContain(official.quote);
  expect(api.read).toHaveBeenCalledTimes(2);
  expect(api.review).toHaveBeenCalledTimes(1);
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
});

it.each(['delayed', 'failed'] as const)('requires a new read after discarding a draft with a %s reread', async timing => {
  const { api, load, reread, later } = await interruptedDraft(timing);
  if (timing === 'failed') {
    load.reject();
    await vi.waitFor(() => expect(host.textContent).toContain('Current priorities are unavailable'));
  }
  button('Cancel editing').click();
  button('Discard changes').click();
  if (timing === 'delayed') {
    load.resolve(reread);
    await load.promise;
  }
  expect(host.textContent).not.toContain('Set priorities');
  expect(host.textContent).not.toContain('Record evidence');
  expect(host.textContent).not.toContain(official.quote);
  expect(api.read).toHaveBeenCalledTimes(2);
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
  expect(document.activeElement).toBe(button('Read current priorities'));
  button('Read current priorities').click();
  await vi.waitFor(() => button('Set priorities'));
  expect(host.textContent).toContain(later.quote);
  button('Set priorities').click();
  expect(field('Priority 5').value).toBe('Weekend coverage');
  expect(api.read).toHaveBeenCalledTimes(3);
  expect(api.review).toHaveBeenCalledTimes(1);
});

function visibleChoice(name: string, rows: number, labels: string[], selected: string) {
  const list = field(name) as HTMLSelectElement;
  expect(list).toBeInstanceOf(HTMLSelectElement);
  expect(list.size).toBe(rows);
  expect(list.multiple).toBe(false);
  expect(list.id).not.toBe('');
  expect([...host.querySelectorAll('[id]')].filter(node => node.id === list.id)).toHaveLength(1);
  expect([...(list.labels ?? [])].map(label => [label.htmlFor, label.textContent?.trim()])).toEqual([[list.id, name]]);
  expect([...list.options].map(option => option.label)).toEqual(labels);
  expect([...list.selectedOptions].map(option => option.value)).toEqual([selected]);
  return list;
}

function selectedCaption(list: HTMLSelectElement, value: string) {
  const ids = list.getAttribute('aria-describedby')?.split(/\s+/) ?? [];
  const matches = ids.map(id => document.getElementById(id))
    .filter(node => node?.textContent?.trim() === value);
  expect(matches).toHaveLength(1);
  const caption = matches[0]!;
  expect(list.contains(caption)).toBe(false);
  expect(caption.closest('label, [hidden]')).toBeNull();
}

it('shows separately named scope and weight choices and preserves them through row edits and review', async () => {
  const api = port(async () => view());
  api.review.mockResolvedValue({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  await opened(api);
  button('Set priorities').click();
  const scopes = ['General', 'Named team'];
  const weights = ['1 · Useful', '2 · Important', '3 · Essential to investigate'];
  visibleChoice('Scope 1', 2, scopes, 'general');
  visibleChoice('Importance 1', 3, weights, '1');
  change('Priority 1 wording', 'Company information');
  change('Importance 1', '3');
  button('Add priority').click();
  expect(document.activeElement).toBe(field('Priority 2 wording'));
  visibleChoice('Scope 2', 2, scopes, 'general');
  visibleChoice('Importance 2', 3, weights, '1');
  change('Priority 2 wording', 'Predictable shifts');
  change('Scope 2', 'team');
  change('Team name 2', 'Platform');
  change('Importance 2', '2');
  button('Move priority 2 earlier').click();
  expect(document.activeElement).toBe(field('Priority 1 wording'));
  expect(field('Priority 1 wording').value).toBe('Predictable shifts');
  expect(field('Team name 1').value).toBe('Platform');
  visibleChoice('Scope 1', 2, scopes, 'team');
  visibleChoice('Importance 1', 3, weights, '2');
  visibleChoice('Scope 2', 2, scopes, 'general');
  visibleChoice('Importance 2', 3, weights, '3');
  button('Remove priority 2').click();
  expect(document.activeElement).toBe(field('Priority 1 wording'));
  expect(api.review).not.toHaveBeenCalled();
  button('Review changes').click();
  await vi.waitFor(() => button('Save reviewed change'));
  expect(api.review).toHaveBeenCalledExactlyOnceWith({
    kind: 'criteria', criteria: [{ text: 'Predictable shifts', team: 'Platform', importance: 2 }],
  });
  visibleChoice('Scope 1', 2, scopes, 'team');
  visibleChoice('Importance 1', 3, weights, '2');
  expect(api.save).not.toHaveBeenCalled();
});

it('keeps bounded choice lists and their readable selected text synchronized without a review or save', async () => {
  const wording = 'A predictable timetable with enough notice to arrange transport for all ordinary shift changes';
  const team = 'Platform operations and accessibility coordination';
  const assessment = { ...assessed, criteria: assessed.criteria.map(item => ({
    ...item, criterion: { ...item.criterion,
      ...(item.criterion.id === 'remote' ? { text: wording } : {}),
      ...(item.criterion.team === 'Platform' ? { team } : {}),
    },
  })) };
  const api = port(async () => view(assessment));
  await opened(api);
  const filters = ['All priorities', 'General', 'Support (team)', team + ' (team)'];
  const filter = visibleChoice('View priorities', 4, filters, 'all');
  selectedCaption(filter, 'All priorities');
  change('View priorities', 'team:' + team);
  selectedCaption(filter, team + ' (team)');
  button('Compare followed companies').click();
  button('Back to current priorities').click();
  selectedCaption(visibleChoice('View priorities', 4, filters, 'team:' + team), team + ' (team)');
  change('View priorities', 'all');

  button('Record evidence').click();
  const criteria = ['Choose criterion', wording + ' · General', 'Quiet work · Support (team)',
    'Predictable shifts · ' + team + ' (team)', 'Travel · ' + team + ' (team)'];
  const criterion = visibleChoice('Criterion', 4, criteria, '');
  selectedCaption(criterion, 'Choose criterion');
  visibleChoice('Direction', 3, ['Choose direction', 'Supports this priority', 'Works against it'], '');
  const personal = ['Choose evidence source', 'Personal quotation'];
  visibleChoice('Evidence source', 2, personal, 'personal');
  change('Criterion', 'remote');
  selectedCaption(criterion, wording + ' · General');
  visibleChoice('Evidence source', 3, [...personal, 'Saved official observation'], 'personal');
  change('Evidence source', 'official');
  change('Criterion', 'shifts');
  selectedCaption(criterion, 'Predictable shifts · ' + team + ' (team)');
  visibleChoice('Evidence source', 2, personal, '');
  expect(api.review).not.toHaveBeenCalled();
  expect(api.save).not.toHaveBeenCalled();
});

it('names the focused priorities form and associates each wording and team control outside its label', async () => {
  const api = port(async () => view());
  await opened(api);
  button('Set priorities').click();
  const form = host.querySelector<HTMLFormElement>('form.company-priority-editor')!;
  const heading = form.querySelector('h4')!;
  expect(document.activeElement).toBe(heading);
  expect(form.getAttribute('aria-labelledby')).toBe(heading.id);
  expect(heading.textContent).toBe('Set priorities');
  const first = field('Priority 1 wording');
  const tabbable = [...form.querySelectorAll<HTMLElement>('input, select, textarea, button')]
    .filter(node => !node.closest('[hidden]') && !(node as HTMLInputElement).disabled && node.tabIndex >= 0);
  expect(tabbable[0]).toBe(first);
  const assertLabel = (name: string) => {
    const control = field(name);
    expect(control.id).not.toBe('');
    const labels = [...(control.labels ?? [])];
    expect(labels).toHaveLength(1);
    expect(labels[0].htmlFor).toBe(control.id);
    expect(labels[0].contains(control)).toBe(false);
    expect(labels[0].parentElement).toBe(control.parentElement);
    expect(labels[0].textContent?.trim()).toBe(name);
    const activated = vi.fn(); control.addEventListener('click', activated, { once: true });
    labels[0].click(); expect(activated).toHaveBeenCalledOnce();
    return control;
  };
  assertLabel('Priority 1 wording');
  change('Priority 1 wording', 'Company information');
  change('Scope 1', 'team');
  assertLabel('Team name 1');
  change('Team name 1', 'Platform');
  button('Add priority').click();
  assertLabel('Priority 2 wording');
  change('Priority 2 wording', 'Predictable shifts');
  button('Move priority 2 earlier').click();
  expect(field('Priority 1 wording').value).toBe('Predictable shifts');
  expect(field('Team name 2').value).toBe('Platform');
  const ids = [...form.querySelectorAll<HTMLElement>('[id]')].map(node => node.id);
  expect(new Set(ids).size).toBe(ids.length);
  button('Review changes').click();
  await vi.waitFor(() => expect(api.review).toHaveBeenCalledTimes(1));
  expect(api.save).not.toHaveBeenCalled();
});

it('keeps evidence labels and the source hint associated with their own fields', async () => {
  const api = port(async () => view(assessed));
  await opened(api);
  button('Record evidence').click();
  const form = host.querySelector<HTMLFormElement>('form.company-priority-editor')!;
  const heading = form.querySelector('h4')!;
  expect(document.activeElement).toBe(heading);
  expect(form.getAttribute('aria-labelledby')).toBe(heading.id);
  for (const name of ['Source description', 'Source type', 'Public HTTPS citation', 'Quotation', 'Consulted on', 'Published on (optional)']) {
    const control = field(name);
    const labels = [...(control.labels ?? [])];
    expect(labels).toHaveLength(1);
    expect(labels[0].htmlFor).toBe(control.id);
    expect(labels[0].parentElement).toBe(control.parentElement);
    expect(labels[0].contains(control)).toBe(false);
  }
  const source = field('Source type');
  const hint = document.getElementById(source.getAttribute('aria-describedby')!);
  expect(hint?.textContent).toBe('Use up to 80 characters.');
  expect(api.review).not.toHaveBeenCalled();
});

it('keeps form and field associations distinct across simultaneous editors', () => {
  const hooks = { review: vi.fn(), cancel: vi.fn(), invalid: vi.fn() };
  const first = createEditor(document, { kind: 'criteria', criteria: [] }, null, hooks);
  const second = createEditor(document, { kind: 'criteria', criteria: [] }, null, hooks);
  host.append(first.element, second.element);
  const firstInput = first.element.querySelector<HTMLInputElement>('input')!;
  const secondInput = second.element.querySelector<HTMLInputElement>('input')!;
  expect(first.heading.id).not.toBe(second.heading.id);
  expect(first.element.getAttribute('aria-labelledby')).toBe(first.heading.id);
  expect(second.element.getAttribute('aria-labelledby')).toBe(second.heading.id);
  expect(firstInput.id).not.toBe(secondInput.id);
  expect(firstInput.labels?.[0]?.control).toBe(firstInput);
  expect(secondInput.labels?.[0]?.control).toBe(secondInput);
});

it('attaches one named complete review with its parent status ready and preserves later focus across repeat reviews', async () => {
  const api = port(async () => view());
  const first = deferred<Awaited<ReturnType<CompanyPrioritiesPort['review']>>>();
  const second = deferred<Awaited<ReturnType<CompanyPrioritiesPort['review']>>>();
  const saving = deferred<PriorityOutcome>();
  api.review.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  api.save.mockReturnValue(saving.promise);
  await opened(api);
  button('Set priorities').click();
  change('Priority 1 wording', 'Company information');
  change('Importance 1', '3');
  button('Add priority').click();
  change('Priority 2 wording', 'Predictable shifts');
  change('Scope 2', 'team');
  change('Team name 2', 'Platform');
  change('Importance 2', '2');
  // Adding a row rebuilds the list. Review must preserve the controls that submit both rows.
  const wording = field('Priority 1 wording');
  expect(wording.value).toBe('Company information');
  const form = host.querySelector<HTMLFormElement>('form.company-priority-editor')!;
  const slot = form.nextElementSibling!.nextElementSibling!;
  const replace = slot.replaceChildren.bind(slot);
  const attach = vi.spyOn(slot, 'replaceChildren').mockImplementation((...nodes) => {
    const candidate = nodes[0];
    if (candidate instanceof HTMLElement && candidate.matches('section.company-priority-review')) {
      expect(host.querySelector('[role="status"]')?.textContent).toBe('The reviewed change is ready.');
      expect(candidate.textContent).toContain('Save reviewed change');
      expect(candidate.textContent).toContain('Unassessed companies');
    }
    replace(...nodes);
  });
  const submitted = [
    { text: 'Company information', team: null, importance: 3 },
    { text: 'Predictable shifts', team: 'Platform', importance: 2 },
  ] as const;
  const review = button('Review changes');
  review.focus();
  review.click();
  review.click();
  expect(api.review).toHaveBeenCalledTimes(1);
  expect(api.review).toHaveBeenCalledWith({ kind: 'criteria', criteria: submitted });
  const back = button('Back to company');
  back.focus();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
  scroll.mockClear();
  const proposal: Assessment = {
    ...empty, criteriaRevision: 1, criteriaEffectiveAt: at,
    components: { ...empty.components, unknown: 5 },
    criteria: submitted.map((row, index) => ({
      criterion: { id: 'priority-' + index, ...row }, outcome: 'unknown', judgments: [],
    })),
  };
  const comparison = view(proposal).comparison.map(row => ({ ...row, components: proposal.components }));
  const response = { requestId, firstSave: true, assessment: proposal, comparison };
  first.resolve(response);
  const firstSave = await vi.waitFor(() => button('Save reviewed change'));
  expect(document.activeElement).toBe(back);
  expect(scroll).not.toHaveBeenCalled();
  const region = firstSave.closest('section')!;
  const heading = region.querySelector('h4')!;
  expect(heading.textContent).toBe('Review priority changes');
  expect(heading.id).not.toBe('');
  expect(region.getAttribute('aria-labelledby')).toBe(heading.id);
  expect(document.querySelectorAll(`[id="${heading.id}"]`)).toHaveLength(1);
  const status = host.querySelectorAll('[role="status"]');
  expect(status).toHaveLength(1);
  expect(status[0]!.textContent).toBe('The reviewed change is ready.');
  expect(status[0]!.parentElement).toBe(region.closest('.company-priorities'));
  expect(region.contains(status[0]!)).toBe(false);
  const proposed = region.querySelector(':scope > h5')!;
  expect(proposed.textContent).toBe('Proposed priorities');
  const list = region.querySelector(':scope > ol')!;
  expect(list.getAttribute('aria-labelledby')).toBe(proposed.id);
  expect(document.getElementById(proposed.id)).toBe(proposed);
  expect([...list.querySelectorAll(':scope > li > p')].map(row => row.textContent)).toEqual([
    'Company information · General · Essential to investigate',
    'Predictable shifts · Platform (team) · Important',
  ]);
  const preview = region.querySelector(':scope > section[aria-labelledby]')!;
  const assessmentTitle = preview.querySelector(':scope > h5')!;
  expect(assessmentTitle.textContent).toBe('Proposed assessment');
  expect(assessmentTitle.id).not.toBe(proposed.id);
  expect(preview.getAttribute('aria-labelledby')).toBe(assessmentTitle.id);
  expect(document.getElementById(assessmentTitle.id)).toBe(assessmentTitle);
  expect([...preview.querySelectorAll('.company-priority-assessment li > h6')].map(item => item.textContent))
    .toEqual(submitted.map(item => item.text));
  const questions = preview.querySelectorAll('.company-priority-assessment li');
  expect(questions).toHaveLength(2);
  submitted.forEach((item, index) => {
    const row = questions[index]!;
    expect(row.textContent).toContain('Question: What do we know about ' + item.text + '?');
    expect(row.textContent).toContain(index === 0
      ? 'General · Essential to investigate · Unknown' : 'Platform (team) · Important · Unknown');
  });
  expect(preview.contains(firstSave)).toBe(false);
  for (const text of [goalTitle, company, 'Earlier builds cannot open this company shelf after the first save.',
    'These changes affect all followed companies in this goal.', '2 followed companies · 0 of 2 assessed',
    'https://alder.example/working-here', 'https://other-alder.example']) expect(region.textContent).toContain(text);
  expect(host.querySelector('form.company-priority-editor')).toBe(form);
  expect(field('Priority 1 wording')).toBe(wording);
  expect(wording.value).toBe('Company information');
  expect(field('Team name 2').value).toBe('Platform');
  expect(api.save).not.toHaveBeenCalled();
  const originalId = heading.id;
  button('Back to editing').click();
  expect(region.isConnected).toBe(false);
  expect(document.activeElement).toBe(review);
  expect(field('Priority 1 wording')).toBe(wording);
  review.click();
  expect(api.review).toHaveBeenCalledTimes(2);
  second.resolve(response);
  const nextSave = await vi.waitFor(() => button('Save reviewed change'));
  const nextRegion = nextSave.closest('section')!;
  const nextHeading = nextRegion.querySelector('h4')!;
  expect(nextHeading.id).not.toBe(originalId);
  expect(nextRegion.getAttribute('aria-labelledby')).toBe(nextHeading.id);
  expect(document.activeElement).toBe(nextHeading);
  expect(host.querySelectorAll('.company-priority-review')).toHaveLength(1);
  expect(attach.mock.calls.filter(([node]) => node instanceof HTMLElement && node.matches('section.company-priority-review'))).toHaveLength(2);
  nextSave.click();
  nextSave.click();
  expect(api.save).toHaveBeenCalledExactlyOnceWith(requestId);
});

it('does not attach a completed review after the company owner changes', async () => {
  const api = port(async () => view());
  const reply = deferred<Awaited<ReturnType<CompanyPrioritiesPort['review']>>>();
  api.review.mockReturnValue(reply.promise);
  let current = true;
  mount(api, () => current);
  await vi.waitFor(() => button('Set priorities'));
  button('Set priorities').click();
  change('Priority 1 wording', 'Company information');
  button('Review changes').click();
  current = false;
  reply.resolve({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  await reply.promise;
  await Promise.resolve();
  expect(host.querySelector('.company-priority-review')).toBeNull();
  expect(api.save).not.toHaveBeenCalled();
});

it('does not move the review initiator or scroll after deliberate movement while the review is pending', async () => {
  const api = port(async () => view());
  const reply = deferred<Awaited<ReturnType<CompanyPrioritiesPort['review']>>>();
  api.review.mockReturnValue(reply.promise);
  await opened(api);
  button('Set priorities').click();
  change('Priority 1 wording', 'Company information');
  const initiator = button('Review changes');
  initiator.focus();
  initiator.click();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
  scroll.mockClear();
  window.dispatchEvent(new Event('wheel'));
  reply.resolve({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  await vi.waitFor(() => button('Save reviewed change'));
  expect(document.activeElement).toBe(initiator);
  expect(scroll).not.toHaveBeenCalled();
  expect(api.save).not.toHaveBeenCalled();
});

it('retires the named review when an original priority is edited', async () => {
  const api = port(async () => view());
  api.review.mockResolvedValue({ requestId, firstSave: true, assessment: assessed, comparison: view(assessed).comparison });
  await opened(api);
  button('Set priorities').click();
  const original = change('Priority 1 wording', 'Company information');
  button('Review changes').click();
  const save = await vi.waitFor(() => button('Save reviewed change'));
  const review = save.closest('section')!;
  change('Priority 1 wording', 'Company information updated');
  expect(field('Priority 1 wording')).toBe(original);
  expect(review.isConnected).toBe(false);
  expect(host.querySelector('.company-priority-review')).toBeNull();
  save.click();
  expect(api.save).not.toHaveBeenCalled();
});
