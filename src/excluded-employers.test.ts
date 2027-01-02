// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import {
  mountExcludedEmployers, mountSavedEmployerExclusion,
  type ExcludedEmployersPort, type ExclusionOutcome, type ExclusionScope, type ExclusionSelector,
  type SavedEmployerExclusionPort,
} from './excluded-employers';

const selector = <Kind extends string>(value: string) => value as ExclusionSelector<Kind>;
const evidence = 'saved-company-evidence';
const employer = { name: 'Alder', officialDomain: 'alder.example', officialCue: 'Alder Rail Division' };
const namesake = { ...employer, officialCue: 'Alder Hospitality Division' };
const owner = { account: 'Account for River', applicant: 'River Chen', goal: 'Rail systems' };
const exclusion = { review: selector<'exclusion-review'>('rail-review'), original: selector<'original'>('rail-original') };
const ready = { status: 'ready', owner, employer, ...exclusion, applicableCoverage: [] } as const;
const committedAt = '2026-12-19T13:01:00Z';
const closedAt = '2026-12-22T13:01:00Z';
const activeGoal = { employer, scope: 'this-goal', committedAt, state: 'active' } as const;
const closedGoal = { ...activeGoal, state: 'closed', closedAt } as const;
const goalRow = selector<'decision-row'>('rail-goal-row');
const reinstatement = {
  review: selector<'reinstatement-review'>('rail-goal-reinstatement'),
  original: selector<'original'>('rail-goal-reinstatement-original'),
};

let root: HTMLElement;
let current: boolean;
let dispose: (() => void) | undefined;

beforeEach(() => {
  root = document.createElement('main');
  document.body.append(root);
  current = true;
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  root.remove();
  window.getSelection()?.removeAllRanges();
  vi.useRealTimers();
});

function button(label: string, scope: ParentNode = root) {
  const match = Array.from(scope.querySelectorAll('button'))
    .find(control => control.textContent === label && !control.closest('[hidden]'));
  if (!match) throw new Error(`Action is missing: ${label}`);
  return match;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

function selectText(node: Node) {
  const selection = root.ownerDocument.getSelection()!;
  selection.selectAllChildren(node);
  return selection;
}

function savedPort() {
  return {
    identifySavedEmployer: vi.fn<SavedEmployerExclusionPort['identifySavedEmployer']>()
      .mockResolvedValue({ status: 'verified', employer }),
    reviewSavedEmployer: vi.fn<SavedEmployerExclusionPort['reviewSavedEmployer']>()
      .mockResolvedValue(ready),
    confirmExclusion: vi.fn<SavedEmployerExclusionPort['confirmExclusion']>()
      .mockResolvedValue({ status: 'not-confirmed' }),
    checkOriginal: vi.fn<SavedEmployerExclusionPort['checkOriginal']>()
      .mockResolvedValue({ status: 'not-confirmed' }),
  } satisfies SavedEmployerExclusionPort;
}

function mountSaved(port: SavedEmployerExclusionPort) {
  root.innerHTML = '<div><p>Private Follow reason</p><div data-entry></div></div><div data-review></div>';
  const opener = root.querySelector<HTMLElement>('[data-entry]')!;
  const panel = root.querySelector<HTMLElement>('[data-review]')!;
  dispose = mountSavedEmployerExclusion({ opener, panel, evidence, port, current: () => current }).dispose;
  return panel;
}

async function startExclusion() {
  await vi.waitFor(() => expect(button('Exclude employer')).toBeTruthy());
  button('Exclude employer').click();
  await vi.waitFor(() => expect(root.querySelectorAll('input[type="radio"]')).toHaveLength(2));
}

function chooseGoal() {
  const choice = root.querySelector<HTMLInputElement>('input[value="this-goal"]')!;
  choice.focus();
  choice.click();
}

it('opens a passive exact review, starts with neither scope selected and restores its opener on Back', async () => {
  const port = savedPort();
  const panel = mountSaved(port);
  await startExclusion();
  expect(port.identifySavedEmployer.mock.calls[0]?.[0]).toBe(evidence);
  expect(port.reviewSavedEmployer.mock.calls[0]?.[0]).toBe(evidence);
  expect(panel.textContent).toContain(owner.account);
  expect(panel.textContent).toContain(owner.applicant);
  expect(panel.textContent).toContain(employer.officialCue);
  expect(panel.textContent).toContain(owner.goal);
  expect(panel.textContent).toContain('current and future goals');
  expect(panel.textContent).not.toContain('Private Follow reason');
  expect(panel.querySelector(':checked')).toBeNull();
  const confirm = button('Confirm exclusion');
  expect(confirm.getAttribute('aria-disabled')).toBe('true');
  confirm.click();
  expect(port.confirmExclusion).not.toHaveBeenCalled();
  button('Back to saved company').click();
  expect(port.confirmExclusion).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(button('Exclude employer'));
  expect(panel.textContent).toBe('');
});

it('does not open a review for unproved saved evidence or a changed namesake', async () => {
  const port = savedPort();
  port.identifySavedEmployer.mockResolvedValueOnce({ status: 'unavailable' });
  const panel = mountSaved(port);
  await vi.waitFor(() => expect(port.identifySavedEmployer).toHaveBeenCalledOnce());
  await Promise.resolve();
  expect(root.querySelector('button')).toBeNull();
  dispose?.();

  port.reviewSavedEmployer.mockResolvedValueOnce({ ...ready, employer: namesake });
  const replacement = mountSaved(port);
  await vi.waitFor(() => expect(button('Exclude employer')).toBeTruthy());
  button('Exclude employer').click();
  await vi.waitFor(() => expect(replacement.textContent).toContain('Review unavailable'));
  expect(replacement.querySelector('input')).toBeNull();
  expect(replacement.textContent).not.toContain(namesake.officialCue);
  expect(port.confirmExclusion).not.toHaveBeenCalled();
  expect(panel.textContent).toBe('');
});

it.each([
  ['this-goal', 'all-goals'],
  ['all-goals', 'this-goal'],
] as const)('holds %s active while allowing the separate %s scope', async (active, available) => {
  const port = savedPort();
  const coverage: readonly ExclusionScope[] = [active];
  port.reviewSavedEmployer.mockResolvedValueOnce({ ...ready, applicableCoverage: coverage });
  port.confirmExclusion.mockResolvedValueOnce({
    status: 'already-excluded', decision: { ...activeGoal, scope: available }, applicableCoverage: ['this-goal', 'all-goals'],
  });
  const panel = mountSaved(port);
  await startExclusion();
  const existing = panel.querySelector<HTMLInputElement>(`input[value="${active}"]`)!;
  const independent = panel.querySelector<HTMLInputElement>(`input[value="${available}"]`)!;
  const confirm = button('Confirm exclusion');
  expect(existing.disabled).toBe(true);
  expect(existing.closest('label')?.textContent).toContain('Already active');
  expect(independent.disabled).toBe(false);
  // A changed DOM input cannot turn an already active scope into a reviewed choice.
  existing.disabled = false;
  existing.click();
  confirm.click();
  expect(port.confirmExclusion).not.toHaveBeenCalled();
  independent.focus();
  independent.click();
  confirm.click();
  await vi.waitFor(() => expect(panel.textContent).toContain('Already excluded for this scope.'));
  expect(panel.textContent).toContain('Applicable exclusions at readback · This goal · Rail systems and All my goals');
  expect(port.confirmExclusion.mock.calls).toEqual([[exclusion.review, available, expect.any(AbortSignal)]]);
  expect(port.checkOriginal).not.toHaveBeenCalled();
});

it('holds unconfirmed coverage with Back and preserves later focus and text selection', async () => {
  const port = savedPort();
  const reply = deferred<Awaited<ReturnType<SavedEmployerExclusionPort['reviewSavedEmployer']>>>();
  port.reviewSavedEmployer.mockReturnValueOnce(reply.promise);
  const panel = mountSaved(port);
  await vi.waitFor(() => expect(button('Exclude employer')).toBeTruthy());
  button('Exclude employer').click();
  const back = button('Back to saved company');
  back.focus();
  const selection = selectText(panel.querySelector('[data-exclusion-feedback] p')!);
  const selected = selection.toString();
  reply.resolve({ status: 'unavailable' });
  await vi.waitFor(() => expect(panel.textContent).toContain('Active exclusions could not be confirmed.'));
  expect(panel.querySelector('[data-exclusion-coverage]')).toBeNull();
  expect(panel.querySelector('input')).toBeNull();
  expect(panel.querySelector<HTMLButtonElement>('[data-exclusion-action="confirm"]')?.hidden).toBe(true);
  expect(panel.textContent).not.toContain('No active exclusions');
  expect(document.activeElement).toBe(back);
  expect(selection.toString()).toBe(selected);
  back.click();
  expect(port.reviewSavedEmployer.mock.calls[0]?.[1].aborted).toBe(true);
  expect(port.confirmExclusion).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(button('Exclude employer'));
});

it('allows a fresh review after a timely exclusion refusal without replaying the refused choice', async () => {
  const port = savedPort();
  const confirmation = deferred<ExclusionOutcome>();
  const fresh = {
    review: selector<'exclusion-review'>('rail-fresh-review'),
    original: selector<'original'>('rail-fresh-original'),
  };
  port.reviewSavedEmployer.mockResolvedValueOnce(ready)
    .mockResolvedValueOnce({ ...ready, ...fresh, applicableCoverage: ['this-goal'] });
  port.confirmExclusion.mockReturnValueOnce(confirmation.promise)
    .mockResolvedValueOnce({
      status: 'excluded', decision: { ...activeGoal, scope: 'all-goals' }, applicableCoverage: ['this-goal', 'all-goals'],
    });
  const panel = mountSaved(port);
  await startExclusion();
  chooseGoal();
  const confirm = button('Confirm exclusion');
  confirm.click();
  const back = button('Back to saved company');
  back.focus();
  const feedback = panel.querySelector<HTMLElement>('[data-exclusion-feedback]')!;
  const selection = selectText(feedback.querySelector('p')!);
  const selected = selection.toString();
  expect(selected).toContain('Saving exclusion');
  confirmation.resolve({ status: 'refused' });
  await vi.waitFor(() => expect(feedback.textContent).toContain('open Exclude employer again to check which scopes apply now.'));
  expect(feedback.textContent).not.toContain('Applicable exclusions at readback');
  expect(document.activeElement).toBe(back);
  expect(selection.toString()).toBe(selected);
  const check = panel.querySelector<HTMLButtonElement>('[data-exclusion-action="check"]')!;
  expect(check.hidden).toBe(true);
  expect(confirm.getAttribute('aria-disabled')).toBe('true');
  confirm.click();
  check.click();
  expect(port.confirmExclusion).toHaveBeenCalledOnce();
  expect(port.checkOriginal).not.toHaveBeenCalled();
  expect(port.reviewSavedEmployer).toHaveBeenCalledOnce();

  const previous = port.reviewSavedEmployer.mock.calls[0]![1];
  selection.removeAllRanges();
  back.click();
  const opener = button('Exclude employer');
  expect(previous.aborted).toBe(true);
  expect(document.activeElement).toBe(opener);
  expect(opener.getAttribute('aria-disabled')).not.toBe('true');
  expect(panel.textContent).toBe('');
  expect(port.reviewSavedEmployer).toHaveBeenCalledOnce();

  await startExclusion();
  expect(document.activeElement).toBe(panel.querySelector('h2'));
  expect(panel.querySelector(':checked')).toBeNull();
  expect(panel.querySelector<HTMLInputElement>('input[value="this-goal"]')?.disabled).toBe(true);
  expect(port.reviewSavedEmployer.mock.calls[1]?.[0]).toBe(evidence);
  const next = port.reviewSavedEmployer.mock.calls[1]![1];
  expect(next).not.toBe(previous);
  expect(next.aborted).toBe(false);
  expect(port.confirmExclusion).toHaveBeenCalledOnce();
  panel.querySelector<HTMLInputElement>('input[value="all-goals"]')!.click();
  button('Confirm exclusion').click();
  await vi.waitFor(() => expect(panel.textContent).toContain('Exclusion saved'));
  expect(port.confirmExclusion.mock.calls).toEqual([
    [exclusion.review, 'this-goal', previous],
    [fresh.review, 'all-goals', next],
  ]);
  expect(port.checkOriginal).not.toHaveBeenCalled();
});

it('keeps the original review retired when a refusal arrives through Check', async () => {
  const port = savedPort();
  port.checkOriginal.mockResolvedValueOnce({ status: 'refused' });
  const panel = mountSaved(port);
  await startExclusion();
  chooseGoal();
  button('Confirm exclusion').click();
  await vi.waitFor(() => expect(button('Check original decision')).toBeTruthy());
  const check = button('Check original decision');
  check.focus();
  check.click();
  await vi.waitFor(() => expect(panel.textContent).toContain('The original decision was refused.'));
  expect(panel.textContent).not.toContain('open Exclude employer again');
  expect(document.activeElement).toBe(check);
  button('Back to saved company').click();
  const opener = button('Exclude employer');
  expect(document.activeElement).toBe(opener);
  expect(opener.getAttribute('aria-disabled')).toBe('true');
  opener.click();
  expect(port.reviewSavedEmployer).toHaveBeenCalledOnce();
  expect(port.checkOriginal.mock.calls).toEqual([[exclusion.original, expect.any(AbortSignal)]]);
  expect(port.confirmExclusion).toHaveBeenCalledOnce();
});

it('freezes the selected goal, submits once, and checks a lost reply without replay or late focus or selection loss', async () => {
  const port = savedPort();
  const pending = deferred<ExclusionOutcome>();
  port.confirmExclusion.mockReturnValue(pending.promise);
  port.checkOriginal.mockResolvedValue({
    status: 'excluded', decision: closedGoal, applicableCoverage: ['all-goals'],
  });
  const panel = mountSaved(port);
  await startExclusion();
  chooseGoal();
  const confirm = button('Confirm exclusion');
  expect(confirm.getAttribute('aria-label')).toContain(employer.officialCue);
  expect(confirm.getAttribute('aria-label')).toContain(owner.goal);
  confirm.click();
  confirm.click();
  expect(port.confirmExclusion.mock.calls).toEqual([[exclusion.review, 'this-goal', expect.any(AbortSignal)]]);
  const all = panel.querySelector<HTMLInputElement>('input[value="all-goals"]')!;
  all.click();
  expect(all.checked).toBe(false);
  const back = button('Back to saved company');
  back.focus();
  const pendingFeedback = panel.querySelector<HTMLElement>('[role="status"]')!;
  const selection = selectText(pendingFeedback);
  const selected = selection.toString();
  expect(selected).toContain('Saving');
  pending.resolve({ status: 'not-confirmed' });
  await vi.waitFor(() => expect(button('Check original decision')).toBeTruthy());
  expect(document.activeElement).toBe(back);
  expect(selection.toString()).toBe(selected);

  selection.removeAllRanges();
  button('Check original decision').click();
  await vi.waitFor(() => expect(panel.textContent).toContain('Exclusion saved'));
  expect(panel.textContent).toContain('Closed');
  expect(panel.textContent).toContain('All my goals');
  expect(panel.textContent).toContain('Rail systems');
  expect(panel.querySelector(`time[datetime="${committedAt}"]`)).toBeTruthy();
  expect(port.checkOriginal.mock.calls).toEqual([[exclusion.original, expect.any(AbortSignal)]]);
  expect(port.confirmExclusion).toHaveBeenCalledOnce();
});

it('leaves a pending review without exposing a result into a replaced applicant or goal', async () => {
  const port = savedPort();
  const pending = deferred<ExclusionOutcome>();
  port.confirmExclusion.mockReturnValue(pending.promise);
  const panel = mountSaved(port);
  await startExclusion();
  chooseGoal();
  button('Confirm exclusion').click();
  button('Back to saved company').click();
  expect(document.activeElement).toBe(button('Exclude employer'));
  expect(port.confirmExclusion.mock.calls[0]?.[2].aborted).toBe(true);
  current = false;
  pending.resolve({ status: 'excluded', decision: activeGoal, applicableCoverage: ['this-goal'] });
  await Promise.resolve();
  expect(panel.textContent).toBe('');
});

function shelfPort() {
  return {
    readShelf: vi.fn<ExcludedEmployersPort['readShelf']>().mockResolvedValue({
      status: 'available', owner, next: null,
      decisions: [
        { ...activeGoal, selector: goalRow, applicableCoverage: ['this-goal', 'all-goals'] },
        { ...activeGoal, scope: 'all-goals', selector: selector<'decision-row'>('rail-all-row'),
          applicableCoverage: ['this-goal', 'all-goals'] },
        { ...closedGoal, employer: namesake, applicableCoverage: [] },
      ],
      originals: [
        { kind: 'exclusion', employer, scope: 'this-goal', selector: exclusion.original },
      ],
    }),
    reviewReinstatement: vi.fn<ExcludedEmployersPort['reviewReinstatement']>()
      .mockResolvedValue({ status: 'ready', owner, decision: activeGoal, remaining: ['all-goals'], ...reinstatement }),
    confirmReinstatement: vi.fn<ExcludedEmployersPort['confirmReinstatement']>()
      .mockResolvedValue({ status: 'reinstated', decision: closedGoal, applicableCoverage: ['all-goals'] }),
    checkOriginal: vi.fn<ExcludedEmployersPort['checkOriginal']>().mockResolvedValue({
      status: 'excluded', decision: closedGoal, applicableCoverage: ['all-goals'],
    }),
  } satisfies ExcludedEmployersPort;
}

it('cold-reads applicable active and closed decisions, reviews exact reinstatement and names its remaining scope', async () => {
  const port = shelfPort();
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Active decisions'));
  expect(root.textContent).toContain('Closed decisions');
  expect(root.textContent).toContain(namesake.officialCue);
  expect(port.readShelf.mock.calls).toEqual([[null, expect.any(AbortSignal)]]);
  expect(port.confirmReinstatement).not.toHaveBeenCalled();

  const reviews = Array.from(root.querySelectorAll('button')).filter(b => b.textContent === 'Review reinstatement');
  expect(reviews).toHaveLength(2);
  expect(reviews[0].getAttribute('aria-label')).toContain(owner.goal);
  expect(reviews[1].getAttribute('aria-label')).toContain('All my goals');
  reviews[0].click();
  await vi.waitFor(() => expect(button('Confirm reinstatement')).toBeTruthy());
  expect(port.reviewReinstatement.mock.calls).toEqual([[goalRow, expect.any(AbortSignal)]]);
  expect(root.textContent).toContain('An exclusion would remain for All my goals');
  expect(port.confirmReinstatement).not.toHaveBeenCalled();
  button('Cancel').click();
  expect(document.activeElement).toBe(reviews[0]);

  reviews[0].click();
  await vi.waitFor(() => expect(button('Confirm reinstatement')).toBeTruthy());
  button('Confirm reinstatement').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Reinstatement saved'));
  expect(port.confirmReinstatement.mock.calls).toEqual([[reinstatement.review, expect.any(AbortSignal)]]);
  expect(root.textContent).toContain('Applicable exclusions at readback');
  expect(root.textContent).toContain('All my goals');
});

it('recovers the exact retained original from a fresh shelf and distinguishes a later active winner', async () => {
  const port = shelfPort();
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  const opener = button('Excluded employers');
  opener.click();
  await vi.waitFor(() => expect(button('Check this exclusion')).toBeTruthy());
  button('Check this exclusion').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Exclusion saved'));
  expect(port.checkOriginal.mock.calls).toEqual([[exclusion.original, expect.any(AbortSignal)]]);
  expect(port.reviewReinstatement).not.toHaveBeenCalled();
  expect(port.confirmReinstatement).not.toHaveBeenCalled();
  expect(root.textContent).toContain('Closed');
  expect(root.textContent).toContain('Active decisions');
  button('Back to Opportunities').click();
  expect(document.activeElement).toBe(opener);
});

it('presents an unavailable shelf as unavailable and suppresses a late displaced page', async () => {
  const port = shelfPort();
  port.readShelf.mockResolvedValueOnce({ status: 'unavailable' });
  const next = deferred<Awaited<ReturnType<ExcludedEmployersPort['readShelf']>>>();
  port.readShelf.mockReturnValueOnce(next.promise);
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Excluded employers are unavailable'));
  expect(root.textContent).not.toContain('No saved exclusions');
  button('Back to Opportunities').click();
  button('Excluded employers').click();
  button('Back to Opportunities').click();
  next.resolve({ status: 'available', owner, decisions: [], originals: [], next: null });
  await Promise.resolve();
  expect(root.textContent).not.toContain('No saved exclusions');
});

it('shows a recovered exclusion without presenting its recorded state as current during uncertainty', async () => {
  const port = shelfPort();
  port.readShelf.mockResolvedValue({
    status: 'unresolved', owner, next: null,
    originals: [{ kind: 'exclusion', employer, scope: 'this-goal', selector: exclusion.original }],
  });
  port.checkOriginal.mockResolvedValue({
    status: 'excluded', decision: activeGoal, applicableCoverage: ['this-goal'],
  });
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(button('Check this exclusion')).toBeTruthy());
  button('Check this exclusion').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Exclusion saved.'));
  expect(root.textContent).toContain('Active exclusions could not be confirmed.');
  expect(Array.from(root.querySelectorAll('dd'), element => element.textContent)).not.toContain('Active');
  expect(root.textContent).not.toContain('Applicable exclusions at readback');
  expect(port.checkOriginal.mock.calls).toEqual([[exclusion.original, expect.any(AbortSignal)]]);
  expect(port.reviewReinstatement).not.toHaveBeenCalled();
});

it('keeps unresolved originals and earlier pages checkable after return without claiming an empty policy', async () => {
  const port = shelfPort();
  const after = selector<'shelf-page'>('earlier-originals');
  const longGoal = { ...owner, goal: '鉄'.repeat(90) };
  port.readShelf
    .mockResolvedValueOnce({
      status: 'unresolved', owner: longGoal, next: after, originals: [
        { kind: 'exclusion', employer, scope: 'this-goal', selector: exclusion.original },
      ],
    })
    .mockResolvedValueOnce({
      status: 'unresolved', owner: longGoal, next: null, originals: [
        { kind: 'reinstatement', employer: namesake, scope: 'this-goal', selector: reinstatement.original },
      ],
    })
    .mockResolvedValueOnce({ status: 'unresolved', owner: longGoal, originals: [], next: null });
  port.checkOriginal.mockResolvedValueOnce({ status: 'not-confirmed' }).mockResolvedValueOnce({
    status: 'reinstated', decision: { ...closedGoal, employer: namesake }, applicableCoverage: [],
  });
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(button('Check this exclusion')).toBeTruthy());
  expect(button('Check this exclusion').getAttribute('aria-label')).toContain(longGoal.goal);
  expect(root.textContent).toContain('Active exclusions could not be confirmed.');
  button('Check this exclusion').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Not confirmed. Check the original decision'));
  button('Load earlier originals').click();
  await vi.waitFor(() => expect(button('Check this reinstatement')).toBeTruthy());
  button('Check this reinstatement').click();
  await vi.waitFor(() => expect(root.textContent).toContain('Reinstatement saved.'));
  expect(port.checkOriginal.mock.calls.map(([original]) => original)).toEqual([exclusion.original, reinstatement.original]);
  expect(port.readShelf.mock.calls.map(([cursor]) => cursor)).toEqual([null, after]);
  expect(root.textContent).toContain('Active exclusions could not be confirmed.');
  expect(root.textContent).not.toContain('Applicable exclusions at readback');
  expect(root.querySelector('[data-exclusion-action="reinstate"]')).toBeNull();
  expect(port.reviewReinstatement).not.toHaveBeenCalled();
  expect(port.confirmReinstatement).not.toHaveBeenCalled();

  const back = button('Back to Opportunities');
  back.click();
  const opener = button('Excluded employers');
  expect(document.activeElement).toBe(opener);
  opener.click();
  await vi.waitFor(() => expect(port.readShelf).toHaveBeenCalledTimes(3));
  await vi.waitFor(() => expect(root.textContent).toContain('Active exclusions could not be confirmed.'));
  expect(root.textContent).not.toContain('No saved exclusions');
  expect(root.querySelector('[data-exclusion-action="original"]')).toBeNull();
});

it('withdraws old decisions, originals and a review when paging becomes unresolved', async () => {
  const port = shelfPort();
  const settledCursor = selector<'shelf-page'>('settled-later-page');
  const unresolvedCursor = selector<'shelf-page'>('unresolved-later-page');
  const later = deferred<Awaited<ReturnType<ExcludedEmployersPort['readShelf']>>>();
  const oldCheck = deferred<ExclusionOutcome>();
  const settled = {
    status: 'available', owner, next: settledCursor,
    decisions: [{ ...activeGoal, selector: goalRow, applicableCoverage: ['this-goal'] }],
    originals: [{ kind: 'exclusion', employer, scope: 'this-goal', selector: exclusion.original }],
  } as const;
  port.readShelf.mockResolvedValueOnce(settled).mockReturnValueOnce(later.promise)
    .mockResolvedValueOnce({ ...settled, next: null });
  port.checkOriginal.mockReturnValueOnce(oldCheck.promise);
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(button('Review reinstatement')).toBeTruthy());
  const oldOriginal = button('Check this exclusion');
  oldOriginal.click();
  button('Load earlier decisions').click();
  button('Review reinstatement').click();
  await vi.waitFor(() => expect(button('Confirm reinstatement')).toBeTruthy());
  const oldConfirm = button('Confirm reinstatement');
  oldConfirm.focus();
  later.resolve({
    status: 'unresolved', owner, next: unresolvedCursor, originals: [
      { kind: 'reinstatement', employer: namesake, scope: 'this-goal', selector: reinstatement.original },
    ],
  });
  await vi.waitFor(() => expect(button('Check this reinstatement')).toBeTruthy());
  expect(port.reviewReinstatement.mock.calls[0]?.[1].aborted).toBe(true);
  expect(port.checkOriginal.mock.calls[0]?.[1].aborted).toBe(true);
  expect(document.activeElement).toBe(root.querySelector('h2'));
  expect(root.querySelector('[data-exclusion-action="reinstate"]')).toBeNull();
  expect(root.querySelector('[data-exclusion-action="confirm"]')).toBeNull();
  oldConfirm.click();
  oldOriginal.click();
  oldCheck.resolve({ status: 'excluded', decision: activeGoal, applicableCoverage: ['this-goal'] });
  expect(port.confirmReinstatement).not.toHaveBeenCalled();
  expect(port.checkOriginal).toHaveBeenCalledOnce();

  button('Load earlier originals').click();
  await vi.waitFor(() => expect(port.readShelf).toHaveBeenCalledTimes(3));
  await vi.waitFor(() => expect(root.textContent).toContain('Reopen Excluded employers'));
  expect(root.textContent).toContain('Active exclusions could not be confirmed.');
  expect(root.textContent).not.toContain(employer.officialCue);
  expect(root.textContent).not.toContain('Exclusion saved.');
  expect(root.querySelector('[data-exclusion-action="reinstate"]')).toBeNull();
});

it.each(['confirmed', 'changed'] as const)('uses the controlled Direct entry and observes %s saved evidence', async checkStatus => {
  const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
  const goal: Goal = { id: id(1), title: owner.goal, aim: null, createdAt: '2026-12-19T13:01:00.000Z' };
  const company = { company: id(20), name: employer.name, officialDomain: employer.officialDomain, qualifier: employer.officialCue };
  const source = {
    name: company.name, officialDomain: company.officialDomain, qualifier: company.qualifier,
    publisher: company.name, sourceUrl: 'https://alder.example/rail', finalUrl: 'https://alder.example/rail',
    observedAt: 1_700_000_000, publisherDate: null, excerpt: 'Alder Rail Division is a separate organization.', channel: null,
  };
  const saved = savedPort();
  const shelf = shelfPort();
  const call = vi.fn<Invoke>(async command => {
    switch (command) {
      case 'open_saved_goal_entry': return { goal, entry: id(2) };
      case 'enter_followed_companies': return id(3);
      case 'return_from_followed_companies': return id(4);
      case 'read_followed_companies_shelf': return { status: 'available', companies: [company] };
      case 'read_followed_company': return {
        company, evidence: id(21), reason: 'Existing private reason', original: source, current: source,
        checkStatus, history: [], more: null,
      };
      default: return null;
    }
  });
  const forGoal = vi.fn(() => shelf);
  const forSavedCompany = vi.fn(() => saved);
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    get: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: vi.fn(),
  };
  dispose = mountApp(root, {
    adapter, retainedInvoke: call, entrance: false, employerExclusion: { forGoal, forSavedCompany },
  }).dispose;

  const goalControl = async (name: string) => {
    const selector = `[data-action="${name}"]`;
    await vi.waitFor(() => expect(root.querySelector(selector)).toBeTruthy());
    return root.querySelector<HTMLButtonElement>(selector)!;
  };
  (await goalControl('open-recent')).click();
  await vi.waitFor(() => expect(root.querySelector('.saved-opportunities [data-exclusion-action="open"]')).toBeTruthy());
  expect(button('Excluded employers', root.querySelector('.saved-opportunities')!)).toBeTruthy();
  const parent = forGoal.mock.calls.length;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(shelf.readShelf).toHaveBeenCalledOnce());
  button('Back to Opportunities').click();
  (await goalControl('open-followed-companies')).click();
  const row = `[data-company-row="${company.company}"]`;
  await vi.waitFor(() => expect(root.querySelector(row)).toBeTruthy());
  root.querySelector<HTMLButtonElement>(row)!.click();
  await vi.waitFor(() => expect(root.querySelector('[data-company-reason]')?.textContent).toBe('Existing private reason'));

  if (checkStatus === 'confirmed') {
    await startExclusion();
    expect(saved.identifySavedEmployer.mock.calls).toEqual([[id(21), expect.any(AbortSignal)]]);
    expect(saved.reviewSavedEmployer.mock.calls).toEqual([[id(21), expect.any(AbortSignal)]]);
    expect(root.querySelector('[data-company-exclusion-review]')?.textContent).not.toContain('Existing private reason');
    button('Back to saved company').click();
  } else {
    expect(root.querySelector('[data-exclusion-action="exclude"]')).toBeNull();
    expect(saved.identifySavedEmployer).not.toHaveBeenCalled();
  }
  expect(saved.confirmExclusion).not.toHaveBeenCalled();
  expect(forSavedCompany).toHaveBeenCalledOnce();
  expect(call.mock.calls.map(([command]) => command).filter(command => /exclusion|exclude|official|check_saved/.test(command)))
    .toEqual([]);
  (await goalControl('back-from-followed-companies')).click();
  await vi.waitFor(() => expect(button('Excluded employers')).toBeTruthy());
  expect(forGoal.mock.calls.length).toBeGreaterThan(parent);
});

it.each(['this-goal', 'all-goals'] as const)('recovers a timed-out %s exclusion through its original Check', async scope => {
  const port = savedPort();
  const confirmReply = deferred<ExclusionOutcome>();
  const checkReply = deferred<ExclusionOutcome>();
  port.confirmExclusion.mockReturnValue(confirmReply.promise);
  port.checkOriginal.mockReturnValueOnce(checkReply.promise).mockResolvedValueOnce({
    status: 'excluded', decision: { ...activeGoal, scope }, applicableCoverage: [scope],
  });
  const panel = mountSaved(port);
  await startExclusion();
  panel.querySelector<HTMLInputElement>(`input[value="${scope}"]`)!.click();

  vi.useFakeTimers();
  const confirm = button('Confirm exclusion');
  confirm.click();
  await vi.advanceTimersByTimeAsync(14_999);
  expect(panel.querySelector('[data-exclusion-action="check"]')?.hasAttribute('hidden')).toBe(true);
  await vi.advanceTimersByTimeAsync(1);
  const check = button('Check original decision');
  expect(check.getAttribute('aria-disabled')).not.toBe('true');
  expect(panel.textContent).toContain('Not confirmed');
  check.focus();
  check.click();
  await vi.advanceTimersByTimeAsync(15_000);
  expect(check.getAttribute('aria-disabled')).not.toBe('true');
  expect(panel.textContent).toContain('Not confirmed');

  confirmReply.resolve({ status: 'refused' });
  checkReply.resolve({ status: 'not-applied' });
  await Promise.resolve();
  expect(panel.textContent).not.toContain('refused');
  expect(panel.textContent).not.toContain('had no effect');
  expect(document.activeElement).toBe(check);

  check.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(panel.textContent).toContain('Exclusion saved');
  expect(port.confirmExclusion.mock.calls).toEqual([[exclusion.review, scope, expect.any(AbortSignal)]]);
  expect(port.checkOriginal.mock.calls).toEqual([
    [exclusion.original, expect.any(AbortSignal)],
    [exclusion.original, expect.any(AbortSignal)],
  ]);
  button('Back to saved company').click();
  const opener = button('Exclude employer');
  expect(opener.getAttribute('aria-disabled')).toBe('true');
  opener.click();
  expect(port.reviewSavedEmployer).toHaveBeenCalledOnce();
});

it('recovers a timed-out reinstatement through Check without resubmitting its exact closure', async () => {
  const port = shelfPort();
  const confirmReply = deferred<ExclusionOutcome>();
  port.confirmReinstatement.mockReturnValue(confirmReply.promise);
  port.checkOriginal.mockResolvedValueOnce({
    status: 'reinstated', decision: closedGoal, applicableCoverage: ['all-goals'],
  });
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(button('Review reinstatement')).toBeTruthy());
  button('Review reinstatement').click();
  await vi.waitFor(() => expect(button('Confirm reinstatement')).toBeTruthy());

  vi.useFakeTimers();
  const confirm = button('Confirm reinstatement');
  confirm.click();
  await vi.advanceTimersByTimeAsync(15_000);
  const check = button('Check original decision');
  expect(root.textContent).toContain('Not confirmed');
  confirm.click();
  check.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(root.textContent).toContain('Reinstatement saved');
  confirmReply.resolve({ status: 'refused' });
  await Promise.resolve();
  expect(root.textContent).not.toContain('refused');
  expect(port.confirmReinstatement.mock.calls).toEqual([[reinstatement.review, expect.any(AbortSignal)]]);
  expect(port.checkOriginal.mock.calls).toEqual([[reinstatement.original, expect.any(AbortSignal)]]);
});

it('offers another passive Check when a cold original read times out', async () => {
  const port = shelfPort();
  const first = deferred<ExclusionOutcome>();
  port.checkOriginal.mockReturnValueOnce(first.promise);
  dispose = mountExcludedEmployers(root, port, () => current).dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(button('Check this exclusion')).toBeTruthy());

  vi.useFakeTimers();
  const check = button('Check this exclusion');
  check.click();
  await vi.advanceTimersByTimeAsync(15_000);
  expect(root.textContent).toContain('Not confirmed');
  expect(check.getAttribute('aria-disabled')).not.toBe('true');
  check.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(root.textContent).toContain('Exclusion saved');
  first.resolve({ status: 'refused' });
  await Promise.resolve();
  expect(root.textContent).not.toContain('refused');
  expect(port.confirmReinstatement).not.toHaveBeenCalled();
  expect(port.checkOriginal.mock.calls).toEqual([
    [exclusion.original, expect.any(AbortSignal)],
    [exclusion.original, expect.any(AbortSignal)],
  ]);
});

it('describes both confirmations with their own visible account and applicant summary', async () => {
  const exclusionPanel = mountSaved(savedPort());
  const disposeExclusion = dispose!;
  await startExclusion();

  const shelfPanel = document.createElement('div');
  root.append(shelfPanel);
  const shelf = mountExcludedEmployers(shelfPanel, shelfPort(), () => current);
  dispose = () => { disposeExclusion(); shelf.dispose(); };
  button('Excluded employers', shelfPanel).click();
  await vi.waitFor(() => expect(button('Review reinstatement', shelfPanel)).toBeTruthy());
  button('Review reinstatement', shelfPanel).click();
  await vi.waitFor(() => expect(button('Confirm reinstatement', shelfPanel)).toBeTruthy());

  const confirmExclusion = button('Confirm exclusion', exclusionPanel);
  const confirmReinstatement = button('Confirm reinstatement', shelfPanel);
  const exclusionOwner = document.getElementById(confirmExclusion.getAttribute('aria-describedby') ?? '');
  const reinstatementOwner = document.getElementById(confirmReinstatement.getAttribute('aria-describedby') ?? '');
  expect(exclusionOwner?.closest('[hidden]')).toBeNull();
  expect(reinstatementOwner?.closest('[hidden]')).toBeNull();
  expect(exclusionPanel.contains(exclusionOwner)).toBe(true);
  expect(shelfPanel.contains(reinstatementOwner)).toBe(true);
  expect(exclusionOwner?.id).not.toBe(reinstatementOwner?.id);
  for (const summary of [exclusionOwner, reinstatementOwner]) {
    expect(summary?.textContent).toContain(owner.account);
    expect(summary?.textContent).toContain(owner.applicant);
  }
});

it('opens notes for exact active and closed rows and requires discard before returning', async () => {
  const port = shelfPort();
  const closedNote = 'closed-private-note';
  const activeNote = 'active-private-note';
  port.readShelf.mockResolvedValueOnce({
    status: 'available', owner, originals: [], next: null,
    decisions: [
      { ...activeGoal, selector: goalRow, note: activeNote, applicableCoverage: ['this-goal'] },
      { ...closedGoal, note: closedNote, applicableCoverage: [] },
      { ...closedGoal, employer: namesake, applicableCoverage: [] },
    ],
  });
  const retained = '<b>' + 'Synthetic'.repeat(120) + '</b>';
  const open = vi.fn<NonNullable<ExcludedEmployersPort['privateExperience']>['open']>()
    .mockResolvedValueOnce({ status: 'ready', editor: 'closed-editor', text: retained })
    .mockResolvedValueOnce({ status: 'ready', editor: 'active-editor', text: null });
  const shelf = mountExcludedEmployers(root, {
    ...port, privateExperience: {
      open, save: vi.fn(), remove: vi.fn(), check: vi.fn(), recover: vi.fn(),
    },
  }, () => current);
  dispose = shelf.dispose;
  button('Excluded employers').click();
  await vi.waitFor(() => expect(root.querySelectorAll('.private-experience')).toHaveLength(2));
  expect(open).not.toHaveBeenCalled();
  const active = root.querySelector('[data-exclusion-group="active"]')!;
  const closed = root.querySelector('[data-exclusion-group="closed"]')!;
  button('Open private note', closed).click();
  await vi.waitFor(() => expect(button('Edit note', closed)).toBeTruthy());
  expect(closed.querySelector('.private-experience-text')?.textContent).toBe(retained);
  expect(closed.querySelector('.private-experience-text b')).toBeNull();
  expect(open.mock.calls[0]?.[0]).toEqual({ kind: 'history', note: closedNote });
  button('Open private note', active).click();
  await vi.waitFor(() => expect(button('Add note', active)).toBeTruthy());
  button('Add note', active).click();
  const draft = active.querySelector('textarea')!;
  draft.value = 'Private draft on an active exclusion';
  draft.dispatchEvent(new Event('input'));
  button('Back to Opportunities').click();
  expect(root.querySelector('[data-exclusion-shelf]')?.hasAttribute('hidden')).toBe(false);
  button('Discard changes', active).click();
  button('Back to Opportunities').click();
  expect(document.activeElement).toBe(button('Excluded employers'));
  expect(root.textContent).not.toContain(retained);
  expect(port.reviewReinstatement).not.toHaveBeenCalled();
});
