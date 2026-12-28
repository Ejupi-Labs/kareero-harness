import { expect, vi } from 'vitest';
import type { DirectionRevision, DirectionSnapshot, WritingPreferenceAdapter } from './writing-preference-view-contract';

export const initialDirection: DirectionRevision = {
  id: 'writing-revision-one', state: 'current', text: 'Use short sentences.\nKeep the numbers.', languages: ['it', 'fr-CH'], confirmedAt: '2026-03-05T12:00:00Z',
};
export const revisedDirection = 'Keep the greeting formal.';
type OpenReply = Awaited<ReturnType<WritingPreferenceAdapter['open']>>;

export function availableVisit(visit: string, revision = initialDirection): Awaited<ReturnType<WritingPreferenceAdapter['open']>> {
  return { kind: 'available', visit, applicantLabel: 'Example applicant', snapshot: { current: revision, previous: [], pending: null } };
}

export function writingPreferenceFixture() {
  let visits = 0;
  let snapshot: DirectionSnapshot = { current: initialDirection, previous: [], pending: null };
  const revisions = new Map([[initialDirection.id, initialDirection]]);
  // An optional signal lets these regressions observe the future argument
  // through the existing adapter interface, while its absence remains visible.
  const open = vi.fn<(signal?: AbortSignal) => Promise<OpenReply>>(async () => ({ kind: 'available', visit: `visit-${++visits}`, applicantLabel: 'Example applicant', snapshot }));
  const current = vi.fn<WritingPreferenceAdapter['current']>(async visit => ({ kind: 'available', visit, snapshot }));
  const commit = vi.fn<WritingPreferenceAdapter['commit']>(async (visit, change) => {
    const revision: DirectionRevision = { id: `writing-revision-${revisions.size + 1}`, state: change.action === 'withdraw' ? 'withdrawn' : 'current',
      text: change.text, languages: change.languages, confirmedAt: '2026-03-06T12:00:00Z' };
    revisions.set(revision.id, revision);
    snapshot = { current: revision, previous: snapshot.current ? [snapshot.current, ...snapshot.previous] : snapshot.previous, pending: null };
    return { kind: 'settled', visit, receipt: { change, revision }, snapshot };
  });
  const check = vi.fn<WritingPreferenceAdapter['check']>(async (visit, change) => ({ kind: 'unconfirmed', visit, change }));
  const source = vi.fn<WritingPreferenceAdapter['source']>(async (visit, id) => {
    const revision = revisions.get(id);
    return revision ? { kind: 'available', visit, revision } : { kind: 'unavailable', visit };
  });
  const retire = vi.fn<WritingPreferenceAdapter['retire']>();
  const setUp = vi.fn<WritingPreferenceAdapter['setUp']>(async () => ({ kind: 'unavailable' }));
  const finishSave = vi.fn<WritingPreferenceAdapter['finishSave']>(async () => ({ kind: 'unavailable' }));
  const adapter: WritingPreferenceAdapter = { open, setUp, finishSave, current, commit, check, source, retire };
  return { adapter, open, setUp, finishSave, current, commit, check, source, retire };
}

/** Synthetic admission and release barriers, with no native or storage effect. */
export function holdWritingOpen(phase: 'before admission' | 'after admission') {
  const trace: string[] = [];
  let signal: AbortSignal | undefined, admitted = false;
  let resolve!: (value: OpenReply) => void;
  const result = new Promise<OpenReply>(done => { resolve = done; });
  function admit() { admitted = true; trace.push('admitted'); }
  function open(lifetime?: AbortSignal) {
    signal = lifetime;
    trace.push('open');
    if (signal?.aborted) trace.push('retired');
    else signal?.addEventListener('abort', () => trace.push('retired'), { once: true });
    if (phase === 'after admission' && !signal?.aborted) admit();
    return result;
  }
  function release() {
    if (!admitted && !signal?.aborted) admit();
    if (!admitted) trace.push('skipped admission');
    else trace.push('cleanup');
    if (signal?.aborted) { trace.push('withheld'); resolve({ kind: 'unavailable' }); }
    else { trace.push('delivered'); resolve(availableVisit('held-visit')); }
  }
  return { open, release, trace, signal: () => signal };
}

export function visibleButton(host: HTMLElement, name: string) {
  return [...host.querySelectorAll('button')].find(button => (button.getAttribute('aria-label') ?? button.textContent?.trim()) === name &&
    !button.closest('[hidden], [inert], [aria-hidden="true"]'));
}

export function activateWritingControl(host: HTMLElement, name: string) {
  const control = visibleButton(host, name);
  expect(control, name).toBeDefined();
  control!.focus();
  const key = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
  // jsdom has no native keyboard click; apply it to the actual focused button.
  if (control!.dispatchEvent(new KeyboardEvent('keydown', key)) && document.activeElement === control) control!.click();
  (document.activeElement ?? control!).dispatchEvent(new KeyboardEvent('keyup', key));
  return control!;
}
